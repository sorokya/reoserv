use eolib::protocol::{
    Coords, Direction,
    map::MapType,
    net::{
        PacketAction, PacketFamily,
        server::{
            ArenaAcceptServerPacket, ArenaSpecServerPacket, AttackPlayerServerPacket,
            AvatarReplyServerPacket, RecoverPlayerServerPacket, SitState,
        },
    },
    r#pub::{ItemSubtype, NpcType},
};

use crate::{
    ITEM_DB, NPC_DB, SETTINGS,
    character::Character,
    formulas::{CombatKind, DamageInput, elements},
    map::map::ArenaPlayer,
    utils::{get_distance, get_next_coords},
};

use super::super::Map;

enum AttackTarget {
    Npc(i32),
    Player(i32),
}

impl Map {
    pub async fn attack(&mut self, player_id: i32, direction: Direction) {
        let reply = AttackPlayerServerPacket {
            player_id,
            direction,
        };

        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        if !can_attack(character) {
            return;
        }

        if character.sit_state != SitState::Stand {
            return;
        }

        if !character.hidden {
            self.send_packet_near_player(
                player_id,
                PacketAction::Player,
                PacketFamily::Attack,
                &reply,
            );
        }

        let party_player_ids = match self.world.get_player_party(player_id).await {
            Ok(Some(party)) => party.members,
            Ok(None) => Vec::new(),
            Err(e) => {
                tracing::error!("Failed to get player party: {}", e);
                Vec::new()
            }
        };

        match self.get_attack_target(player_id, direction, &party_player_ids) {
            Some(AttackTarget::Npc(npc_index)) => {
                self.attack_npc(player_id, npc_index, direction, &party_player_ids)
                    .await
            }
            Some(AttackTarget::Player(target_player_id)) => {
                self.attack_player(player_id, target_player_id, direction)
            }
            None => {}
        };
    }

    fn get_attack_target(
        &self,
        player_id: i32,
        direction: Direction,
        party_player_ids: &[i32],
    ) -> Option<AttackTarget> {
        let attacker = self.characters.get(&player_id)?;

        let range = if self
            .arena_players
            .iter()
            .any(|arena_player| arena_player.player_id == player_id)
        {
            1
        } else {
            get_weapon_range(attacker)
        };

        let mut target_coords: Vec<Coords> = Vec::with_capacity(range as usize);
        for _ in 0..range {
            let next_coords = get_next_coords(
                if target_coords.is_empty() {
                    &attacker.coords
                } else {
                    target_coords.last().unwrap()
                },
                direction,
                self.file.width,
                self.file.height,
            );

            if !self.is_tile_walkable(&next_coords) {
                break;
            }

            if !target_coords.contains(&next_coords) {
                target_coords.push(next_coords);
            }
        }

        target_coords.retain(|c| c != &attacker.coords);

        let is_pk_map = self.file.r#type == MapType::Pk;

        // On a pk map players in reach are chosen before any npc, even when an
        // npc stands on an earlier tile (or on the same tile).
        if is_pk_map {
            for coords in &target_coords {
                if let Some((target_player_id, _)) =
                    self.characters.iter().find(|(_, character)| {
                        !character.hidden
                            && character.coords == *coords
                            && !party_player_ids.contains(&character.player_id.unwrap())
                    })
                {
                    return Some(AttackTarget::Player(*target_player_id));
                }
            }
        }

        for coords in target_coords {
            if let Some(npc) = self
                .npcs
                .iter()
                .find(|npc| npc.alive && npc.coords == coords)
            {
                return Some(AttackTarget::Npc(npc.index));
            }

            if !is_pk_map
                && let Some((target_player_id, _)) =
                    self.characters.iter().find(|(_, character)| {
                        !character.hidden
                            && character.coords == coords
                            && !party_player_ids.contains(&character.player_id.unwrap())
                    })
                && self
                    .arena_players
                    .iter()
                    .any(|arena_player| arena_player.player_id == player_id)
                && self
                    .arena_players
                    .iter()
                    .any(|arena_player| arena_player.player_id == *target_player_id)
            {
                return Some(AttackTarget::Player(*target_player_id));
            }
        }

        None
    }

    async fn attack_npc(
        &mut self,
        player_id: i32,
        npc_index: i32,
        direction: Direction,
        party_player_ids: &[i32],
    ) {
        let attacker = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        let (is_boss, is_alive, damage_dealt, opponents, protected) = {
            let npc = match self.npcs.iter_mut().find(|npc| npc.index == npc_index) {
                Some(npc) => npc,
                None => return,
            };

            let npc_db = NPC_DB.load();
            let npc_data = match npc_db.npcs.get(npc.id as usize - 1) {
                Some(npc_data) => npc_data,
                None => return,
            };

            if !matches!(npc_data.r#type, NpcType::Passive | NpcType::Aggressive) {
                return;
            }

            let protected = npc_data.behavior_id == 0
                && !npc.opponents.is_empty()
                && !npc
                    .opponents
                    .iter()
                    .any(|o| o.player_id == player_id || party_player_ids.contains(&o.player_id));

            let damage_dealt = if protected {
                0
            } else {
                let critical = npc.direction == attacker.direction || npc.hp == npc.max_hp;
                let input = DamageInput {
                    min_damage: attacker.min_damage,
                    max_damage: attacker.max_damage,
                    accuracy: attacker.accuracy,
                    target_evade: npc_data.evade,
                    target_armor: npc_data.armor,
                    target_sitting: false,
                };

                let element_mult = elements::weapon_mult_vs_npc(
                    attacker.weapon_element(),
                    &attacker.element_resistances,
                    npc_data.element_weakness,
                    npc_data.element_weakness_damage,
                );

                npc.damage(
                    &mut self.rng,
                    player_id,
                    &input,
                    element_mult,
                    CombatKind::Physical,
                    critical,
                )
            };

            (
                npc.boss,
                npc.alive,
                damage_dealt,
                npc.opponents.clone(),
                protected,
            )
        };

        if !protected && is_boss {
            self.npcs.iter_mut().filter(|n| n.child).for_each(|child| {
                opponents.iter().for_each(|opponent| {
                    if let Some(child_opponent) = child
                        .opponents
                        .iter_mut()
                        .find(|o| o.player_id == opponent.player_id)
                    {
                        child_opponent.bored_ticks = 0;
                        if child_opponent.player_id == player_id {
                            child_opponent.damage_dealt += damage_dealt;
                        }
                    } else {
                        child.opponents.push(opponent.clone());
                    }
                });
            });
        }

        if is_alive {
            self.attack_npc_reply(
                player_id,
                npc_index,
                direction,
                damage_dealt,
                None,
                protected,
            );
        } else {
            self.attack_npc_killed_reply(player_id, npc_index, damage_dealt, None)
                .await;
        }
    }

    fn attack_player(&mut self, player_id: i32, target_player_id: i32, direction: Direction) {
        if self.arena_players.iter().any(|p| p.player_id == player_id) {
            return self.attack_player_arena(player_id, target_player_id, direction);
        }

        if self.file.r#type == MapType::Pk {
            self.attack_player_pk(player_id, target_player_id, direction);
        }
    }

    fn attack_player_arena(&mut self, player_id: i32, target_player_id: i32, direction: Direction) {
        if !self
            .arena_players
            .iter()
            .any(|p| p.player_id == target_player_id)
        {
            return;
        }

        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        let target_character = match self.characters.get(&target_player_id) {
            Some(character) => character,
            None => return,
        };

        if get_distance(&character.coords, &target_character.coords) > 1 {
            return;
        }

        let arena_player = self
            .arena_players
            .iter_mut()
            .find(|p| p.player_id == player_id)
            .unwrap();

        arena_player.kills += 1;

        let arena_player = arena_player.to_owned();

        if let Some(player) = target_character.player.as_ref() {
            player.arena_die(Coords {
                x: self.file.relog_x,
                y: self.file.relog_y,
            });
        }

        self.arena_players
            .retain(|p| p.player_id != target_player_id);

        if self.arena_players.len() == 1 {
            if let Some(player) = character.player.as_ref() {
                player.arena_die(Coords {
                    x: self.file.relog_x,
                    y: self.file.relog_y,
                });
            }

            return self.arena_end(
                &arena_player,
                character.name.to_owned(),
                target_character.name.to_owned(),
            );
        }

        self.send_packet_all(
            PacketAction::Spec,
            PacketFamily::Arena,
            ArenaSpecServerPacket {
                player_id,
                direction,
                kills_count: arena_player.kills,
                killer_name: character.name.to_owned(),
                victim_name: target_character.name.to_owned(),
            },
        );
    }

    fn arena_end(&mut self, arena_player: &ArenaPlayer, winner_name: String, target_name: String) {
        self.arena_players.clear();

        self.send_packet_all(
            PacketAction::Accept,
            PacketFamily::Arena,
            ArenaAcceptServerPacket {
                winner_name: winner_name.to_owned(),
                kills_count: arena_player.kills,
                killer_name: winner_name,
                victim_name: target_name,
            },
        );
    }

    fn attack_player_pk(&mut self, player_id: i32, target_player_id: i32, direction: Direction) {
        let target_resistances = match self.characters.get(&target_player_id) {
            Some(character) => character.element_resistances,
            None => return,
        };

        let (coords, accuracy, min_damage, max_damage, element_mult) =
            match self.characters.get(&player_id) {
                Some(character) => (
                    character.coords,
                    character.accuracy,
                    character.min_damage,
                    character.max_damage,
                    elements::weapon_mult_vs_player(
                        character.weapon_element(),
                        &character.element_resistances,
                        &target_resistances,
                    ),
                ),
                None => return,
            };

        let target_character = match self.characters.get_mut(&target_player_id) {
            Some(character) => character,
            None => return,
        };

        if target_character.hidden || target_character.captcha_open {
            return;
        }

        // A hit in the back does half again.
        let critical = target_character.direction == direction;

        let damage_dealt = target_character.damage(
            &mut self.rng,
            min_damage,
            max_damage,
            accuracy,
            element_mult,
            critical,
            CombatKind::Physical,
        );

        let target_character = match self.characters.get(&target_player_id) {
            Some(character) => character,
            None => return,
        };

        let packet = AvatarReplyServerPacket {
            player_id,
            victim_id: target_player_id,
            damage: damage_dealt,
            direction,
            hp_percentage: target_character.get_hp_percentage(),
            dead: target_character.hp == 0,
        };

        self.send_packet_near(&coords, PacketAction::Reply, PacketFamily::Avatar, packet);

        let killed = target_character.hp == 0;

        if let Some(player) = target_character.player.as_ref() {
            if killed {
                player.die();
            }

            player.send(
                PacketAction::Player,
                PacketFamily::Recover,
                &RecoverPlayerServerPacket {
                    hp: target_character.hp,
                    tp: target_character.tp,
                },
            );

            player.update_party_hp(target_character.get_hp_percentage());
        }

        // Only the attacker gets the player kill credit (Packets.cpp:9238).
        if killed && let Some(attacker) = self.characters.get_mut(&player_id) {
            attacker.killed_player();
        }
    }
}

fn can_attack(character: &Character) -> bool {
    let settings = SETTINGS.load();

    if settings.items.soft_weight_cap {
        if is_over_soft_weight_limit(character.weight, character.max_weight) {
            return false;
        }
    } else if settings.combat.enforce_weight && character.weight > character.max_weight {
        return false;
    }

    let weapon = character.equipment.weapon;
    let shield = character.equipment.shield;

    if weapon == 0 {
        return true;
    }

    let item_db = ITEM_DB.load();

    // A configured entry overrides the item file, otherwise every bow (the
    // ranged subtype) needs arrows in the shield slot, as in the original.
    let requires_arrows = match SETTINGS
        .load()
        .combat
        .weapon_ranges
        .iter()
        .find(|s| s.weapon == weapon)
    {
        Some(config) => config.arrows,
        None => item_db
            .items
            .get(weapon as usize - 1)
            .is_some_and(|data| data.subtype == ItemSubtype::Ranged),
    };

    if !requires_arrows {
        return true;
    }

    if shield <= 0 {
        return false;
    }

    item_db
        .items
        .get(shield as usize - 1)
        .is_some_and(|data| data.subtype == ItemSubtype::Arrows)
}

// The original allows a couple of weight points over the maximum before an
// attack is refused (weight_max + 2 < weight_current).
pub(super) fn is_over_soft_weight_limit(weight: i32, max_weight: i32) -> bool {
    weight > max_weight + 2
}

fn get_weapon_range(character: &Character) -> i32 {
    let weapon = character.equipment.weapon;
    if weapon == 0 {
        return 1;
    }

    // A configured entry overrides the weapon graphic's reach.
    if let Some(config) = SETTINGS
        .load()
        .combat
        .weapon_ranges
        .iter()
        .find(|s| s.weapon == weapon)
    {
        return config.range;
    }

    let item_db = ITEM_DB.load();
    match item_db.items.get(weapon as usize - 1) {
        Some(data) => weapon_range_for_graphic(data.spec1),
        None => 1,
    }
}

// The weapon's doll graphic decides its reach in the original: bows,
// crossbows, guns and scavenger bows reach 6 tiles, the two instruments do
// not hit at all, and everything else reaches 1 tile.
fn weapon_range_for_graphic(graphic_id: i32) -> i32 {
    match graphic_id {
        42 | 43 | 58 | 73 => 6,
        49 | 50 => 0,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::{is_over_soft_weight_limit, weapon_range_for_graphic};

    #[test]
    fn soft_weight_limit_allows_two_points_over() {
        assert!(!is_over_soft_weight_limit(102, 100));
        assert!(is_over_soft_weight_limit(103, 100));
        assert!(!is_over_soft_weight_limit(100, 100));
    }

    #[test]
    fn bows_crossbows_guns_and_scav_bows_reach_six() {
        for graphic_id in [42, 43, 58, 73] {
            assert_eq!(weapon_range_for_graphic(graphic_id), 6);
        }
    }

    #[test]
    fn instruments_do_not_reach() {
        for graphic_id in [49, 50] {
            assert_eq!(weapon_range_for_graphic(graphic_id), 0);
        }
    }

    #[test]
    fn other_weapons_reach_one() {
        for graphic_id in [0, 1, 41, 44, 57, 59, 72, 74] {
            assert_eq!(weapon_range_for_graphic(graphic_id), 1);
        }
    }
}
