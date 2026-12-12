use std::time::Instant;

use eolib::protocol::{
    AdminLevel, Coords, Direction,
    map::MapTileSpec,
    net::{
        PacketAction, PacketFamily,
        server::{SitState, WalkPlayerServerPacket, WalkReplyServerPacket},
    },
};

use crate::{
    SETTINGS,
    map::QUERY_RADIUS,
    utils::{get_next_coords, in_client_range},
};

use super::super::Map;

const GHOST_WALK_TOKENS: i32 = 2;
const GHOST_TOKEN_REFILL_SECS: u64 = 13;
const GHOST_PASS_COOLDOWN_SECS: u64 = 7;

impl Map {
    pub fn walk(
        &mut self,
        player_id: i32,
        action: PacketAction,
        direction: Direction,
        client_coords: Coords,
    ) {
        if !matches!(
            action,
            PacketAction::Player | PacketAction::Spec | PacketAction::Admin
        ) {
            return;
        }

        if !matches!(
            direction,
            Direction::Down | Direction::Left | Direction::Up | Direction::Right
        ) {
            return;
        }

        let (coords, current_direction, admin_level, sit_state, hidden, player) =
            match self.characters.get(&player_id) {
                Some(character) => (
                    character.coords,
                    character.direction,
                    character.admin_level,
                    character.sit_state,
                    character.hidden,
                    character.player.clone(),
                ),
                None => return,
            };

        let admin_level = i32::from(admin_level);

        if action == PacketAction::Admin && admin_level < i32::from(AdminLevel::GameMaster) {
            return;
        }

        let now = Instant::now();

        if action == PacketAction::Spec {
            let character = match self.characters.get_mut(&player_id) {
                Some(character) => character,
                None => return,
            };

            if !consume_ghost_token(
                &mut character.ghost_walk_tokens,
                &mut character.ghost_token_refill_at,
                now,
            ) {
                return;
            }
        }

        // a step onto their own tile only turns them
        if client_coords == coords {
            if direction != current_direction && sit_state == SitState::Stand {
                if let Some(character) = self.characters.get_mut(&player_id) {
                    character.direction = direction;
                }

                if !hidden {
                    let walk_packet = WalkPlayerServerPacket {
                        player_id,
                        direction,
                        coords,
                    };

                    self.send_packet_near_player(
                        player_id,
                        PacketAction::Player,
                        PacketFamily::Walk,
                        &walk_packet,
                    );
                }
            }

            return;
        }

        // the client is too far from where the server has them, or they are seated: a refresh
        if sit_state != SitState::Stand || coord_delta_too_large(coords, client_coords) {
            self.request_refresh(player_id);
            return;
        }

        let previous_coords = coords;
        let coords = get_next_coords(&coords, direction, self.file.width, self.file.height);

        // map bounds always apply
        if coords == previous_coords || !self.is_in_bounds(coords) {
            return;
        }

        let can_pass_blocks =
            action == PacketAction::Admin && admin_level >= i32::from(AdminLevel::GameMaster);

        // .. an npc in the way blocks a normal step
        if action == PacketAction::Player
            && self
                .npcs
                .iter()
                .any(|npc| npc.alive && npc.coords == coords)
        {
            self.request_refresh(player_id);
            return;
        }

        // .. a player in the way blocks a normal step; a ghost step needs a token and a cooldown
        if self.is_player_at(&coords) {
            if action == PacketAction::Player {
                self.request_refresh(player_id);
                return;
            }

            if admin_level < i32::from(AdminLevel::Guardian) {
                let allowed = match self.characters.get_mut(&player_id) {
                    Some(character) => ghost_pass_allowed(&mut character.last_ghost_pass_at, now),
                    None => return,
                };

                if !allowed {
                    return;
                }

                if self.get_tile(&coords) == Some(MapTileSpec::Arena) {
                    self.request_refresh(player_id);
                    return;
                }
            }
        }

        let mut blocked = !self.is_tile_walkable(&coords);

        // .. a closed door blocks every step but an admin step
        if let Some(warp) = self.get_warp(&coords)
            && warp.door > 0
            && !self
                .doors
                .iter()
                .any(|door| door.coords == coords && door.open)
        {
            blocked = true;
        }

        if blocked && !can_pass_blocks {
            return;
        }

        // apply the step only after every check has passed
        if let Some(character) = self.characters.get_mut(&player_id) {
            character.direction = direction;
            character.entered_coord();
            character.warp_suck_ticks = SETTINGS.load().world.warp_suck_rate;
        }

        self.set_character_coords(player_id, coords);

        let warp = match self.get_warp(&coords) {
            Some(warp)
                if warp.door == 0
                    || self
                        .doors
                        .iter()
                        .any(|door| door.coords == coords && door.open) =>
            {
                Some(warp)
            }
            _ => None,
        };

        if let Some(warp) = warp {
            let character = match self.characters.get(&player_id) {
                Some(character) => character,
                None => return,
            };

            let player = match character.player.as_ref() {
                Some(player) => player,
                None => return,
            };

            if warp.level_required > character.level {
                return;
            }

            player.request_warp(
                warp.destination_map,
                warp.destination_coords,
                character.map_id == warp.destination_map,
                None,
            );

            return;
        }

        let packet = {
            let mut packet = WalkReplyServerPacket::default();

            let mut player_ids = Vec::new();
            self.nearby_character_ids(&coords, QUERY_RADIUS, &mut player_ids);

            for other_id in player_ids.iter() {
                let Some(character) = self.characters.get(other_id) else {
                    continue;
                };

                if *other_id != player_id
                    && !character.hidden
                    && in_client_range(&coords, &character.coords)
                    && !in_client_range(&previous_coords, &character.coords)
                {
                    packet.player_ids.push(*other_id);
                }
            }
            for item in self.items.iter() {
                if in_client_range(&coords, &item.coords)
                    && !in_client_range(&previous_coords, &item.coords)
                {
                    packet.items.push(item.to_map_info());
                }
            }
            for npc in self.npcs.iter() {
                if npc.alive
                    && in_client_range(&coords, &npc.coords)
                    && !in_client_range(&previous_coords, &npc.coords)
                {
                    packet.npc_indexes.push(npc.index);
                }
            }
            packet
        };

        player
            .as_ref()
            .unwrap()
            .send(PacketAction::Reply, PacketFamily::Walk, &packet);

        if !hidden {
            let walk_packet = WalkPlayerServerPacket {
                player_id,
                direction,
                coords,
            };

            self.send_packet_near_player(
                player_id,
                PacketAction::Player,
                PacketFamily::Walk,
                &walk_packet,
            );

            if let Some(tile) = self.get_tile(&coords)
                && matches!(tile, MapTileSpec::Spikes | MapTileSpec::HiddenSpikes)
            {
                self.spike_damage(player_id)
            }
        }

        if coords != client_coords {
            self.request_refresh(player_id);
        }
    }
}

fn coord_delta_too_large(server_coords: Coords, client_coords: Coords) -> bool {
    let delta = server_coords.x + server_coords.y - (client_coords.x + client_coords.y);

    !(-3..=3).contains(&delta)
}

fn consume_ghost_token(tokens: &mut i32, last_refill: &mut Option<Instant>, now: Instant) -> bool {
    let should_refill = match *last_refill {
        Some(last_refill) => now.duration_since(last_refill).as_secs() >= GHOST_TOKEN_REFILL_SECS,
        None => {
            *last_refill = Some(now);
            false
        }
    };

    if should_refill {
        *tokens = GHOST_WALK_TOKENS;
        *last_refill = Some(now);
    }

    if *tokens > 0 {
        *tokens -= 1;
        true
    } else {
        false
    }
}

fn ghost_pass_allowed(last_pass: &mut Option<Instant>, now: Instant) -> bool {
    let allowed = match *last_pass {
        Some(last_pass) => now.duration_since(last_pass).as_secs() >= GHOST_PASS_COOLDOWN_SECS,
        None => true,
    };

    *last_pass = Some(now);

    allowed
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn coords(x: i32, y: i32) -> Coords {
        Coords { x, y }
    }

    #[test]
    fn coord_delta_of_three_or_less_is_allowed() {
        assert!(!coord_delta_too_large(coords(10, 10), coords(10, 10)));
        assert!(!coord_delta_too_large(coords(10, 10), coords(7, 10)));
        assert!(!coord_delta_too_large(coords(7, 10), coords(10, 10)));
    }

    #[test]
    fn coord_delta_beyond_three_is_rejected() {
        assert!(coord_delta_too_large(coords(10, 10), coords(6, 10)));
        assert!(coord_delta_too_large(coords(6, 10), coords(10, 10)));
        assert!(coord_delta_too_large(coords(10, 10), coords(8, 8)));
    }

    #[test]
    fn ghost_token_without_refill_time_starts_empty() {
        let now = Instant::now();
        let mut tokens = 0;
        let mut last_refill = None;

        assert!(!consume_ghost_token(&mut tokens, &mut last_refill, now));
        assert_eq!(last_refill, Some(now));
    }

    #[test]
    fn ghost_tokens_refill_to_two_every_thirteen_seconds() {
        let start = Instant::now();
        let mut tokens = 0;
        let mut last_refill = Some(start);

        assert!(!consume_ghost_token(
            &mut tokens,
            &mut last_refill,
            start + Duration::from_secs(12)
        ));

        assert!(consume_ghost_token(
            &mut tokens,
            &mut last_refill,
            start + Duration::from_secs(13)
        ));
        assert_eq!(tokens, 1);

        assert!(consume_ghost_token(
            &mut tokens,
            &mut last_refill,
            start + Duration::from_secs(13)
        ));
        assert_eq!(tokens, 0);

        assert!(!consume_ghost_token(
            &mut tokens,
            &mut last_refill,
            start + Duration::from_secs(25)
        ));

        assert!(consume_ghost_token(
            &mut tokens,
            &mut last_refill,
            start + Duration::from_secs(26)
        ));
        assert_eq!(tokens, 1);
    }

    #[test]
    fn ghost_pass_has_a_seven_second_cooldown() {
        let start = Instant::now();
        let mut last_pass = Some(start);

        assert!(!ghost_pass_allowed(
            &mut last_pass,
            start + Duration::from_secs(6)
        ));
        // even a refused pass refreshes the timestamp
        assert!(!ghost_pass_allowed(
            &mut last_pass,
            start + Duration::from_secs(12)
        ));
        assert!(!ghost_pass_allowed(
            &mut last_pass,
            start + Duration::from_secs(18)
        ));
        assert!(ghost_pass_allowed(
            &mut last_pass,
            start + Duration::from_secs(25)
        ));
    }
}
