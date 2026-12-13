use std::{cmp, collections::HashMap};

use eolib::protocol::{
    Coords, Direction,
    net::{
        PacketAction, PacketFamily,
        server::{
            NpcPlayerServerPacket, NpcUpdateAttack, NpcUpdateChat, NpcUpdatePosition,
            PlayerKilledState, SitState,
        },
    },
    r#pub::{EnfRecord, NpcType},
};
use eolib::rng::Rng;

use crate::{
    FORMULAS, NPC_DB, SETTINGS, TALK_DB,
    character::Character,
    formulas::{CombatKind, DamageInput, calculate_damage, elements},
    map::Npc,
    utils::{get_distance, get_next_coords, in_range},
};

use super::super::Map;

impl Map {
    fn act_npc_talk(&mut self, index: i32, npc_id: i32) -> Option<NpcUpdateChat> {
        let talk_db = TALK_DB.load();
        let talk_record = talk_db.npcs.iter().find(|record| record.npc_id == npc_id)?;

        let npc = self.npcs.iter_mut().find(|npc| npc.index == index)?;

        if !npc.alive || npc.talk_ticks < SETTINGS.load().npcs.talk_rate {
            return None;
        }

        npc.talk_ticks = 0;

        let roll = self.rng.rand_range(0..100) as i32;
        if roll <= talk_record.rate {
            let message_index =
                self.rng
                    .rand_range(0..talk_record.messages.len() as u32 - 1) as usize;
            Some(NpcUpdateChat {
                npc_index: index,
                message: talk_record.messages[message_index].message.to_owned(),
            })
        } else {
            None
        }
    }

    fn act_npc_move_chase(
        &mut self,
        index: i32,
        npc_id: i32,
        npc_type: NpcType,
    ) -> Option<NpcUpdatePosition> {
        let target_coords = match self.npc_get_chase_target_coords(index, npc_id) {
            Some(target_coords) => target_coords,
            None => {
                if npc_type == NpcType::Passive {
                    return self.act_npc_move_idle(index);
                } else {
                    return None;
                }
            }
        };

        let npc_coords = self.npcs.iter().find_map(|npc| {
            if npc.index == index {
                Some(npc.coords)
            } else {
                None
            }
        })?;

        let x_delta = npc_coords.x - target_coords.x;
        let y_delta = npc_coords.y - target_coords.y;

        let mut direction = if x_delta.abs() > y_delta.abs() {
            if x_delta < 0 {
                Direction::Right
            } else {
                Direction::Left
            }
        } else if y_delta < 0 {
            Direction::Down
        } else {
            Direction::Up
        };

        let new_coords = get_next_coords(&npc_coords, direction, self.file.width, self.file.height);

        if self.is_tile_walkable_npc(&new_coords) && !self.is_tile_occupied(&new_coords) {
            let npc = self.npcs.iter_mut().find(|npc| npc.index == index)?;
            npc.direction = direction;
            npc.coords = new_coords;
            npc.act_ticks = 0;
            Some(NpcUpdatePosition {
                npc_index: index,
                coords: npc.coords,
                direction: npc.direction,
            })
        } else {
            if matches!(direction, Direction::Up | Direction::Down) {
                direction = if x_delta < 0 {
                    Direction::Right
                } else {
                    Direction::Left
                };
            }
            let new_coords =
                get_next_coords(&npc_coords, direction, self.file.width, self.file.height);

            if self.is_tile_walkable_npc(&new_coords) && !self.is_tile_occupied(&new_coords) {
                let npc = self.npcs.iter_mut().find(|npc| npc.index == index)?;
                npc.direction = direction;
                npc.coords = new_coords;
                npc.act_ticks = 0;
                Some(NpcUpdatePosition {
                    npc_index: index,
                    coords: npc.coords,
                    direction: npc.direction,
                })
            } else {
                direction = Direction::from(self.rng.rand_range(0..3) as i32);

                let new_coords =
                    get_next_coords(&npc_coords, direction, self.file.width, self.file.height);

                if self.is_tile_walkable_npc(&new_coords) && !self.is_tile_occupied(&new_coords) {
                    let npc = self.npcs.iter_mut().find(|npc| npc.index == index)?;
                    npc.direction = direction;
                    npc.coords = new_coords;
                    npc.act_ticks = 0;
                    Some(NpcUpdatePosition {
                        npc_index: index,
                        coords: npc.coords,
                        direction: npc.direction,
                    })
                } else {
                    None
                }
            }
        }
    }

    fn npc_get_chase_target_coords(&mut self, index: i32, npc_id: i32) -> Option<Coords> {
        match self.npc_get_chase_target_player_id(index, npc_id) {
            Some(player_id) => self
                .characters
                .get(&player_id)
                .map(|character| character.coords),
            None => None,
        }
    }

    fn npc_chase_target_counts(&self, exclude_index: i32) -> HashMap<i32, i32> {
        let mut counts = HashMap::new();

        for npc in self
            .npcs
            .iter()
            .filter(|npc| npc.alive && npc.index != exclude_index)
        {
            if let Some(player_id) = npc.chase_target_id {
                *counts.entry(player_id).or_insert(0) += 1;
            }
        }

        counts
    }

    fn npc_get_chase_target_player_id(&mut self, index: i32, npc_id: i32) -> Option<i32> {
        let npc_db = NPC_DB.load();
        let npc_data = npc_db.npcs.get(npc_id as usize - 1)?;

        let (npc_coords, current_target, opponents) = {
            let npc = self.npcs.iter().find(|npc| npc.index == index)?;
            (npc.coords, npc.chase_target_id, npc.opponents.clone())
        };

        let candidates: Vec<ChaseCandidate> = self
            .characters
            .iter()
            .filter(|(_, character)| !character.hidden && !character.captcha_open)
            .map(|(player_id, character)| ChaseCandidate {
                player_id: *player_id,
                coords: character.coords,
            })
            .collect();

        let chaser_counts = self.npc_chase_target_counts(index);

        let preferred_target = opponents
            .iter()
            .filter(|opponent| {
                candidates
                    .iter()
                    .any(|candidate| candidate.player_id == opponent.player_id)
            })
            .max_by_key(|opponent| opponent.damage_dealt)
            .map(|opponent| opponent.player_id);

        let settings = SETTINGS.load();
        let can_acquire = npc_data.r#type == NpcType::Aggressive || !opponents.is_empty();

        let selected = select_chase_target(
            npc_coords,
            current_target,
            preferred_target,
            &candidates,
            &chaser_counts,
            TargetRules {
                acquire_distance: settings.npcs.aggro_distance,
                keep_distance: settings.npcs.chase_distance,
                max_chasers: settings.npcs.max_chasers,
                can_acquire,
            },
        );

        let selected = match selected {
            Some(selected) => {
                let party_members = self.world.get_party_member_ids(selected);
                substitute_party_member(
                    npc_coords,
                    selected,
                    &candidates,
                    &party_members,
                    &chaser_counts,
                    settings.npcs.max_chasers,
                )
            }
            None => {
                if let Some(npc) = self.npcs.iter_mut().find(|npc| npc.index == index) {
                    npc.chase_target_id = None;
                }
                return None;
            }
        };

        if let Some(npc) = self.npcs.iter_mut().find(|npc| npc.index == index) {
            npc.chase_target_id = Some(selected);
        }

        Some(selected)
    }

    fn npc_get_attack_target_player_id(&mut self, index: i32, npc_id: i32) -> Option<i32> {
        let chase_target_id = self
            .npcs
            .iter()
            .find(|npc| npc.index == index)?
            .chase_target_id;

        let target_player_id =
            chase_target_id.or_else(|| self.npc_get_chase_target_player_id(index, npc_id))?;

        let target_coords = {
            let character = self.characters.get(&target_player_id)?;
            if character.hidden || character.captcha_open {
                return None;
            }
            character.coords
        };

        let npc_coords = self.npcs.iter().find(|npc| npc.index == index)?.coords;

        let adjacent_tiles = self.get_adjacent_tiles(&npc_coords);
        if adjacent_tiles.iter().any(|coords| coords == &target_coords) {
            Some(target_player_id)
        } else {
            None
        }
    }

    fn act_npc_move_idle(&mut self, index: i32) -> Option<NpcUpdatePosition> {
        let (direction, coords) = self.npcs.iter().find_map(|npc| {
            if npc.index == index {
                Some((npc.direction, npc.coords))
            } else {
                None
            }
        })?;

        // Logic ripped from EOServ..
        let action = self.rng.rand_range(1..10) as i32;

        if action == 10 {
            let idle_for =
                self.rng.rand_range(1..4) as i32 * 1000 / SETTINGS.load().world.tick_rate;
            self.npcs
                .iter_mut()
                .find(|npc| npc.index == index)?
                .walk_idle_for = Some(idle_for);
            return None;
        }

        let new_direction = if (7..=9).contains(&action) {
            Direction::from(self.rng.rand_range(0..3) as i32)
        } else {
            direction
        };

        let new_coords = get_next_coords(&coords, new_direction, self.file.width, self.file.height);

        if let Some(npc) = self.npcs.iter_mut().find(|npc| npc.index == index) {
            npc.direction = new_direction;
            npc.act_ticks = 0;
            npc.walk_idle_for = None;
        }

        if self.is_tile_walkable_npc(&new_coords) && !self.is_tile_occupied(&new_coords) {
            if let Some(npc) = self.npcs.iter_mut().find(|npc| npc.index == index) {
                npc.coords = new_coords;
            }

            Some(NpcUpdatePosition {
                npc_index: index,
                coords: new_coords,
                direction: new_direction,
            })
        } else {
            None
        }
    }

    fn act_npc_move(
        &mut self,
        index: i32,
        npc_id: i32,
        act_rate: i32,
        act_ticks: i32,
    ) -> Option<NpcUpdatePosition> {
        let (walk_idle_for, has_opponent, has_chase_target) = {
            {
                let npc = self.npcs.iter().find(|npc| npc.index == index)?;
                (
                    npc.walk_idle_for.unwrap_or(0),
                    !npc.opponents.is_empty(),
                    npc.chase_target_id.is_some(),
                )
            }
        };

        let idle_rate = act_rate + walk_idle_for;

        let npc_db = NPC_DB.load();
        let npc_data = npc_db.npcs.get(npc_id as usize - 1)?;

        if npc_data.r#type == NpcType::Aggressive || has_opponent {
            self.act_npc_move_chase(index, npc_id, npc_data.r#type)
        } else {
            if has_chase_target
                && let Some(npc) = self.npcs.iter_mut().find(|npc| npc.index == index)
            {
                npc.chase_target_id = None;
            }

            if act_ticks >= idle_rate {
                self.act_npc_move_idle(index)
            } else {
                None
            }
        }
    }

    fn act_npc_attack(&mut self, index: i32, npc_id: i32) -> Option<NpcUpdateAttack> {
        let target_player_id = self.npc_get_attack_target_player_id(index, npc_id)?;

        let (damage, direction) = {
            let character = self.characters.get(&target_player_id)?;

            let npc = self.npcs.iter().find(|npc| npc.index == index)?;

            let npc_db = NPC_DB.load();
            let npc_data = npc_db.npcs.get(npc_id as usize - 1)?;

            let xdiff = npc.coords.x - character.coords.x;
            let ydiff = npc.coords.y - character.coords.y;

            let direction = match (xdiff, ydiff) {
                (0, 1) => Direction::Up,
                (0, -1) => Direction::Down,
                (1, 0) => Direction::Left,
                (-1, 0) => Direction::Right,
                (0, 0) => npc.direction,
                _ => return None,
            };

            (
                get_damage_amount(&mut self.rng, npc, npc_data, character),
                direction,
            )
        };

        let (killed_state, hp_percentage) = {
            let character = self.characters.get_mut(&target_player_id)?;

            character.hp -= damage;

            let hp_percentage = character.get_hp_percentage();

            if damage > 0 {
                character
                    .player
                    .as_ref()
                    .unwrap()
                    .update_party_hp(hp_percentage);
            }

            let killed_state = if character.hp == 0 {
                PlayerKilledState::Killed
            } else {
                PlayerKilledState::Alive
            };

            (killed_state, hp_percentage)
        };

        if let Some(npc) = self.npcs.iter_mut().find(|npc| npc.index == index) {
            npc.direction = direction;
            npc.act_ticks = 0;

            if killed_state == PlayerKilledState::Killed {
                npc.opponents
                    .retain(|opponent| opponent.player_id != target_player_id);
            }
        }

        Some(NpcUpdateAttack {
            npc_index: index,
            killed: killed_state,
            direction,
            player_id: target_player_id,
            damage,
            hp_percentage,
        })
    }

    fn act_npc(
        &mut self,
        index: i32,
    ) -> (
        Option<NpcUpdatePosition>,
        Option<NpcUpdateChat>,
        Option<NpcUpdateAttack>,
    ) {
        let (npc_id, spawn_type, act_ticks) =
            match self.npcs.iter_mut().find(|npc| npc.index == index) {
                Some(npc) => {
                    if !npc.alive {
                        return (None, None, None);
                    } else {
                        for opponent in npc.opponents.iter_mut() {
                            opponent.bored_ticks += SETTINGS.load().npcs.act_rate;
                        }

                        npc.act_ticks += SETTINGS.load().npcs.act_rate;
                        npc.talk_ticks += SETTINGS.load().npcs.act_rate;
                        (npc.id, npc.spawn_type, npc.act_ticks)
                    }
                }
                None => return (None, None, None),
            };

        let act_rate = match spawn_type {
            0 => SETTINGS.load().npcs.speed_0,
            1 => SETTINGS.load().npcs.speed_1,
            2 => SETTINGS.load().npcs.speed_2,
            3 => SETTINGS.load().npcs.speed_3,
            4 => SETTINGS.load().npcs.speed_4,
            5 => SETTINGS.load().npcs.speed_5,
            6 => SETTINGS.load().npcs.speed_6,
            // The original treats every spawn type of 7 or above like type 7
            _ => SETTINGS.load().npcs.speed_7,
        };

        let talk_update = self.act_npc_talk(index, npc_id);

        if act_rate == 0 || act_ticks == 0 || act_ticks < act_rate {
            (None, talk_update, None)
        } else {
            self.drop_opponents(index);
            let attack_update = self.act_npc_attack(index, npc_id);
            let pos_update = if attack_update.is_some() {
                None
            } else {
                self.act_npc_move(index, npc_id, act_rate, act_ticks)
            };
            (pos_update, talk_update, attack_update)
        }
    }

    fn drop_opponents(&mut self, index: i32) {
        let npc = match self.npcs.iter_mut().find(|npc| npc.index == index) {
            Some(npc) => npc,
            None => return,
        };

        npc.opponents
            .retain(|o| o.bored_ticks < SETTINGS.load().npcs.bored_timer);
    }

    #[tracing::instrument(name = "act_npcs", skip_all, level = "debug")]
    pub fn act_npcs(&mut self) {
        if self.npcs.is_empty()
            || SETTINGS.load().npcs.freeze_on_empty_map && self.characters.is_empty()
        {
            return;
        }

        if !self.npcs_initialized {
            self.npcs_initialized = true;
            for (spawn_index, spawn) in self.file.npcs.iter().enumerate() {
                let npcs = {
                    self.npcs
                        .iter()
                        .filter(|npc| npc.spawn_index == Some(spawn_index) && npc.id == spawn.id)
                        .map(|npc| npc.index)
                        .collect::<Vec<i32>>()
                        .clone()
                };

                for (spawn_index, index) in npcs.iter().enumerate() {
                    let npc = self
                        .npcs
                        .iter_mut()
                        .find(|npc| npc.index == *index)
                        .unwrap();
                    npc.act_ticks = 0;
                    npc.talk_ticks = -60 * spawn_index as i32;
                }
            }
        }

        let mut attack_updates: Vec<NpcUpdateAttack> = Vec::with_capacity(self.npcs.len());
        let mut position_updates: Vec<NpcUpdatePosition> = Vec::with_capacity(self.npcs.len());
        let mut talk_updates: Vec<NpcUpdateChat> = Vec::with_capacity(self.npcs.len());

        let indexes = self.npcs.iter().map(|npc| npc.index).collect::<Vec<i32>>();
        for index in indexes {
            let (move_update, chat_updatee, attack_update) = self.act_npc(index);
            if let Some(attack_update) = attack_update {
                attack_updates.push(attack_update);
            }
            if let Some(move_update) = move_update {
                position_updates.push(move_update);
            }
            if let Some(chat_update) = chat_updatee {
                talk_updates.push(chat_update);
            }
        }

        if !position_updates.is_empty() || !attack_updates.is_empty() || !talk_updates.is_empty() {
            let characters = self.characters.keys().copied().collect::<Vec<_>>();

            for player_id in characters {
                let coords = match self.characters.get(&player_id) {
                    Some(character) => character.coords,
                    None => continue,
                };

                let in_range_npc_indexes: Vec<i32> = self
                    .npcs
                    .iter()
                    .filter(|npc| in_range(&coords, &npc.coords))
                    .map(|npc| npc.index)
                    .collect();

                let position_updates_in_rage: Vec<NpcUpdatePosition> = position_updates
                    .iter()
                    .filter(|update| in_range_npc_indexes.contains(&update.npc_index))
                    .cloned()
                    .collect();

                let talk_updates_in_range: Vec<NpcUpdateChat> = talk_updates
                    .iter()
                    .filter(|update| in_range_npc_indexes.contains(&update.npc_index))
                    .cloned()
                    .collect();

                let attack_updates_in_range: Vec<NpcUpdateAttack> = attack_updates
                    .iter()
                    .filter(|update| in_range_npc_indexes.contains(&update.npc_index))
                    .cloned()
                    .collect();

                if !position_updates_in_rage.is_empty()
                    || !talk_updates_in_range.is_empty()
                    || !attack_updates_in_range.is_empty()
                {
                    let packet = NpcPlayerServerPacket {
                        positions: position_updates_in_rage,
                        attacks: attack_updates_in_range,
                        chats: talk_updates_in_range,
                        hp: None,
                        tp: None,
                    };

                    let player = match self.characters.get(&player_id) {
                        Some(character) => match character.player {
                            Some(ref player) => player,
                            None => continue,
                        },
                        None => continue,
                    };

                    player.send(PacketAction::Player, PacketFamily::Npc, &packet);

                    let player_died = packet.attacks.iter().any(|update| {
                        update.player_id == player_id && update.killed == PlayerKilledState::Killed
                    });

                    if player_died {
                        player.die();
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct ChaseCandidate {
    player_id: i32,
    coords: Coords,
}

#[derive(Clone, Copy)]
struct TargetRules {
    acquire_distance: i32,
    keep_distance: i32,
    max_chasers: i32,
    can_acquire: bool,
}

fn candidate_coords(candidates: &[ChaseCandidate], player_id: i32) -> Option<Coords> {
    candidates
        .iter()
        .find(|candidate| candidate.player_id == player_id)
        .map(|candidate| candidate.coords)
}

fn chaser_slot_available(
    player_id: i32,
    chaser_counts: &HashMap<i32, i32>,
    max_chasers: i32,
) -> bool {
    max_chasers <= 0 || chaser_counts.get(&player_id).copied().unwrap_or(0) < max_chasers
}

// Acquire a target within 11 steps and keep an existing one until it is 16 away.
// An existing chase is not dropped for the per-player chaser limit, but a new
// one is only taken while fewer than two NPCs already chase that player.
fn select_chase_target(
    npc_coords: Coords,
    current_target: Option<i32>,
    preferred_target: Option<i32>,
    candidates: &[ChaseCandidate],
    chaser_counts: &HashMap<i32, i32>,
    rules: TargetRules,
) -> Option<i32> {
    if let Some(current_target) = current_target
        && let Some(coords) = candidate_coords(candidates, current_target)
        && get_distance(&npc_coords, &coords) <= rules.keep_distance
    {
        return Some(current_target);
    }

    if let Some(preferred_target) = preferred_target
        && let Some(coords) = candidate_coords(candidates, preferred_target)
        && get_distance(&npc_coords, &coords) <= rules.keep_distance
        && chaser_slot_available(preferred_target, chaser_counts, rules.max_chasers)
    {
        return Some(preferred_target);
    }

    if !rules.can_acquire {
        return None;
    }

    let mut best: Option<(i32, i32)> = None;
    for candidate in candidates {
        let distance = get_distance(&npc_coords, &candidate.coords);
        if distance > rules.acquire_distance
            || !chaser_slot_available(candidate.player_id, chaser_counts, rules.max_chasers)
        {
            continue;
        }

        // The original takes the last of equally distant players.
        if best.is_none_or(|(_, best_distance)| distance <= best_distance) {
            best = Some((candidate.player_id, distance));
        }
    }

    best.map(|(player_id, _)| player_id)
}

fn substitute_party_member(
    npc_coords: Coords,
    target_player_id: i32,
    candidates: &[ChaseCandidate],
    party_members: &[i32],
    chaser_counts: &HashMap<i32, i32>,
    max_chasers: i32,
) -> i32 {
    let mut target = target_player_id;
    let target_coords = match candidate_coords(candidates, target) {
        Some(coords) => coords,
        None => return target,
    };

    let mut distance = get_distance(&npc_coords, &target_coords);
    if distance <= 1 {
        return target;
    }

    for member_id in party_members {
        let member_id = *member_id;
        if member_id == target {
            continue;
        }

        if let Some(coords) = candidate_coords(candidates, member_id) {
            let member_distance = get_distance(&npc_coords, &coords);
            if member_distance <= distance
                && chaser_slot_available(member_id, chaser_counts, max_chasers)
            {
                distance = member_distance;
                target = member_id;
            }
        }
    }

    target
}

fn get_damage_amount(rng: &mut Rng, npc: &Npc, npc_data: &EnfRecord, character: &Character) -> i32 {
    let formulas = FORMULAS.load();

    // The npc hits from behind when it faces the same way as the player.
    let critical = npc.direction == character.direction;

    let input = DamageInput {
        min_damage: npc_data.min_damage,
        max_damage: npc_data.max_damage,
        accuracy: npc_data.accuracy,
        target_evade: character.evasion,
        target_armor: character.armor,
        target_sitting: character.sit_state != SitState::Stand,
    };

    let element_mult = elements::npc_mult_vs_player(
        npc_data.element_weakness,
        npc_data.element_weakness_damage,
        &character.element_resistances,
    );

    cmp::min(
        calculate_damage(
            &formulas,
            CombatKind::Npc,
            &input,
            rng,
            element_mult,
            critical,
        ),
        character.hp,
    )
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use eolib::protocol::Coords;

    use super::{ChaseCandidate, TargetRules, select_chase_target, substitute_party_member};

    fn candidate(player_id: i32, x: i32, y: i32) -> ChaseCandidate {
        ChaseCandidate {
            player_id,
            coords: Coords { x, y },
        }
    }

    fn chasers(entries: &[(i32, i32)]) -> HashMap<i32, i32> {
        entries.iter().copied().collect()
    }

    fn rules() -> TargetRules {
        TargetRules {
            acquire_distance: 11,
            keep_distance: 16,
            max_chasers: 2,
            can_acquire: true,
        }
    }

    #[test]
    fn a_new_target_is_acquired_within_eleven_tiles() {
        let npc_coords = Coords { x: 0, y: 0 };
        let inside = vec![candidate(7, 11, 0)];
        let outside = vec![candidate(7, 12, 0)];

        assert_eq!(
            select_chase_target(npc_coords, None, None, &inside, &HashMap::new(), rules(),),
            Some(7)
        );
        assert_eq!(
            select_chase_target(npc_coords, None, None, &outside, &HashMap::new(), rules(),),
            None
        );
    }

    #[test]
    fn an_existing_chase_is_kept_to_sixteen_tiles() {
        let npc_coords = Coords { x: 0, y: 0 };
        let kept = vec![candidate(7, 16, 0)];
        let lost = vec![candidate(7, 17, 0)];

        assert_eq!(
            select_chase_target(npc_coords, Some(7), None, &kept, &HashMap::new(), rules(),),
            Some(7)
        );
        assert_eq!(
            select_chase_target(npc_coords, Some(7), None, &lost, &HashMap::new(), rules(),),
            None
        );
    }

    #[test]
    fn a_closer_party_member_replaces_the_target() {
        let npc_coords = Coords { x: 0, y: 0 };
        let candidates = vec![candidate(7, 10, 0), candidate(8, 3, 0)];

        assert_eq!(
            substitute_party_member(npc_coords, 7, &candidates, &[7, 8], &HashMap::new(), 2,),
            8
        );
    }

    #[test]
    fn only_two_npcs_may_chase_one_player() {
        let npc_coords = Coords { x: 0, y: 0 };
        let candidates = vec![candidate(7, 5, 0), candidate(8, 8, 0)];

        assert_eq!(
            select_chase_target(
                npc_coords,
                None,
                None,
                &candidates,
                &chasers(&[(7, 2)]),
                rules(),
            ),
            Some(8)
        );
        assert_eq!(
            select_chase_target(
                npc_coords,
                None,
                None,
                &candidates,
                &chasers(&[(7, 2), (8, 2)]),
                rules(),
            ),
            None
        );
    }

    #[test]
    fn the_highest_damage_opponent_is_preferred_over_the_nearest_player() {
        let npc_coords = Coords { x: 0, y: 0 };
        let candidates = vec![candidate(7, 10, 0), candidate(8, 2, 0)];

        assert_eq!(
            select_chase_target(
                npc_coords,
                None,
                Some(7),
                &candidates,
                &HashMap::new(),
                rules(),
            ),
            Some(7)
        );
    }
}
