use std::cmp;

use eolib::protocol::net::client::SpellTargetType;
use eolib::protocol::net::server::{
    GroupHealTargetPlayer, SpellReplyServerPacket, SpellTargetGroupServerPacket,
};
use eolib::protocol::{
    map::MapType,
    net::{
        PacketAction, PacketFamily,
        server::{
            AvatarAdminServerPacket, RecoverPlayerServerPacket, SitState,
            SpellTargetOtherServerPacket, SpellTargetSelfServerPacket,
        },
    },
    r#pub::{EsfRecord, NpcType, SkillTargetRestrict, SkillTargetType, SkillType},
};

use crate::utils::in_client_range;
use crate::{
    NPC_DB, SETTINGS, SPELL_DB,
    character::{Character, SpellTarget},
    formulas::{CombatKind, DamageInput, elements},
    map::QUERY_RADIUS,
};

use super::super::Map;
use super::attack::is_over_soft_weight_limit;

impl Map {
    pub async fn cast_spell(&mut self, player_id: i32, spell_id: i32, target: SpellTarget) {
        match self.characters.get(&player_id) {
            Some(character) => {
                if character.sit_state != SitState::Stand || !character.has_spell(spell_id) {
                    return;
                }
                if SETTINGS.load().items.soft_weight_cap
                    && is_over_soft_weight_limit(character.weight, character.max_weight)
                {
                    return;
                }
            }
            None => return,
        }

        let spell_db = SPELL_DB.load();
        let spell_data = match spell_db.skills.get(spell_id as usize - 1) {
            Some(spell_data) => spell_data,
            None => return,
        };

        match spell_data.r#type {
            SkillType::Heal => {
                self.cast_heal_spell(player_id, spell_id, spell_data, target)
                    .await
            }
            SkillType::Attack => {
                self.cast_damage_spell(player_id, spell_id, spell_data, target)
                    .await
            }
            _ => {}
        }
    }

    async fn cast_heal_spell(
        &mut self,
        player_id: i32,
        spell_id: i32,
        spell: &EsfRecord,
        target: SpellTarget,
    ) {
        if spell.target_restrict != SkillTargetRestrict::Friendly {
            return;
        }
        match target {
            SpellTarget::Player => self.cast_heal_self(player_id, spell_id, spell),
            SpellTarget::Group => self.cast_heal_group(player_id, spell_id, spell).await,
            SpellTarget::OtherPlayer(target_player_id) => {
                self.cast_heal_player(player_id, target_player_id, spell_id, spell);
            }
            _ => {}
        }
    }
    fn cast_heal_self(&mut self, player_id: i32, spell_id: i32, spell: &EsfRecord) {
        if spell.target_type != SkillTargetType::SELF {
            return;
        }

        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        if character.tp < spell.tp_cost {
            send_not_enough_tp(character, spell_id);
            return;
        }

        character.tp -= spell.tp_cost;
        let original_hp = character.hp;
        character.hp = cmp::min(character.hp + spell.hp_heal, character.max_hp);

        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        let hp_percentage = character.get_hp_percentage();

        if let Some(player) = character.player.as_ref() {
            player.send(
                PacketAction::TargetSelf,
                PacketFamily::Spell,
                &SpellTargetSelfServerPacket {
                    player_id,
                    spell_id,
                    spell_heal_hp: spell.hp_heal,
                    hp_percentage,
                    hp: Some(character.hp),
                    tp: Some(character.tp),
                },
            );

            if character.hp != original_hp {
                player.update_party_hp(hp_percentage);
            }
        }

        self.send_packet_near_player(
            player_id,
            PacketAction::TargetSelf,
            PacketFamily::Spell,
            &SpellTargetSelfServerPacket {
                player_id,
                spell_id,
                spell_heal_hp: spell.hp_heal,
                hp_percentage,
                hp: None,
                tp: None,
            },
        );
    }

    async fn cast_heal_group(&mut self, player_id: i32, spell_id: i32, spell: &EsfRecord) {
        if spell.target_type != SkillTargetType::Group || spell.hp_heal < 1 {
            return;
        }

        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        if character.tp < spell.tp_cost {
            send_not_enough_tp(character, spell_id);
            return;
        }

        let party = match self.world.get_player_party(player_id).await {
            Ok(party) => party,
            Err(e) => {
                tracing::warn!("Failed to get player party: {}", e);
                return;
            }
        };

        let party_player_ids = match party {
            Some(party) => party.members,
            None => return,
        };

        character.tp -= spell.tp_cost;

        let mut healed_players: Vec<GroupHealTargetPlayer> =
            Vec::with_capacity(party_player_ids.len());

        for party_member_id in party_player_ids {
            let member_character = match self.characters.get_mut(&party_member_id) {
                Some(character) => character,
                None => continue,
            };

            let original_hp = member_character.hp;
            member_character.hp =
                cmp::min(member_character.hp + spell.hp_heal, member_character.max_hp);
            let hp_percentage = member_character.get_hp_percentage();

            if member_character.hp != original_hp
                && let Some(player) = member_character.player.as_ref()
            {
                player.update_party_hp(hp_percentage);
            }

            healed_players.push(GroupHealTargetPlayer {
                player_id: party_member_id,
                hp_percentage,
                hp: member_character.hp,
            });
        }

        // A character only receives this packet if at least one healed party
        // member is in client range, so the union of cells around those
        // members is a complete superset of recipients.
        let healed_coords: Vec<_> = healed_players
            .iter()
            .filter_map(|healed| self.characters.get(&healed.player_id))
            .map(|character| character.coords)
            .collect();
        let mut nearby_ids = Vec::new();
        let mut candidate_ids = Vec::new();
        for coords in &healed_coords {
            self.nearby_character_ids(coords, QUERY_RADIUS, &mut nearby_ids);
            candidate_ids.extend_from_slice(&nearby_ids);
        }
        candidate_ids.sort_unstable();
        candidate_ids.dedup();

        for character in candidate_ids
            .iter()
            .filter_map(|id| self.characters.get(id))
        {
            let player = match character.player.as_ref() {
                Some(player) => player,
                None => continue,
            };

            let in_range_healed_players = healed_players
                .iter()
                .filter_map(|healed| {
                    let healed_character = match self.characters.get(&healed.player_id) {
                        Some(character) => character,
                        None => return None,
                    };

                    if player_id == healed.player_id
                        || in_client_range(&character.coords, &healed_character.coords)
                    {
                        Some(healed.to_owned())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();

            if !in_range_healed_players.is_empty() {
                player.send(
                    PacketAction::TargetGroup,
                    PacketFamily::Spell,
                    &SpellTargetGroupServerPacket {
                        spell_id,
                        caster_id: player_id,
                        caster_tp: character.tp,
                        spell_heal_hp: spell.hp_heal,
                        players: in_range_healed_players,
                    },
                );
            }
        }
    }

    fn cast_heal_player(
        &mut self,
        player_id: i32,
        target_player_id: i32,
        spell_id: i32,
        spell: &EsfRecord,
    ) {
        if spell.target_type != SkillTargetType::Normal {
            return;
        }

        if !self.characters.contains_key(&target_player_id) {
            return;
        }

        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        if character.tp < spell.tp_cost {
            send_not_enough_tp(character, spell_id);
            return;
        }

        character.tp -= spell.tp_cost;

        let target = match self.characters.get_mut(&target_player_id) {
            Some(character) => character,
            None => return,
        };

        let original_hp = target.hp;
        target.hp = cmp::min(target.hp + spell.hp_heal, target.max_hp);
        let hp_percentage = target.get_hp_percentage();

        if target.hp != original_hp {
            target
                .player
                .as_ref()
                .unwrap()
                .update_party_hp(hp_percentage);
        }

        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        let target = match self.characters.get(&target_player_id) {
            Some(character) => character,
            None => return,
        };

        let mut packet = SpellTargetOtherServerPacket {
            victim_id: target_player_id,
            caster_id: player_id,
            target_type: SpellTargetType::Player,
            spell_id,
            spell_heal_hp: spell.hp_heal,
            hp_percentage: target.get_hp_percentage(),
            hp: None,
        };

        self.send_packet_near_player(
            target_player_id,
            PacketAction::TargetOther,
            PacketFamily::Spell,
            &packet,
        );

        if let Some(player) = target.player.as_ref() {
            packet.hp = Some(target.hp);

            player.send(PacketAction::TargetOther, PacketFamily::Spell, &packet);
        }

        if let Some(player) = character.player.as_ref() {
            let packet = RecoverPlayerServerPacket {
                hp: character.hp,
                tp: character.tp,
            };

            player.send(PacketAction::Player, PacketFamily::Recover, &packet);
        }
    }

    async fn cast_damage_spell(
        &mut self,
        player_id: i32,
        spell_id: i32,
        spell_data: &EsfRecord,
        target: SpellTarget,
    ) {
        if spell_data.target_restrict == SkillTargetRestrict::Friendly
            || spell_data.target_type != SkillTargetType::Normal
        {
            return;
        }

        match target {
            SpellTarget::Npc(npc_index) => {
                self.cast_damage_npc(player_id, npc_index, spell_id, spell_data)
                    .await
            }
            SpellTarget::OtherPlayer(target_player_id) => {
                // Refuse what needs no party lookup first: player targets only take
                // damage on a PK map, and never the caster.
                if self.file.r#type != MapType::Pk || target_player_id == player_id {
                    return;
                }

                let party_player_ids = match self.world.get_player_party(player_id).await {
                    Ok(Some(party)) => party.members,
                    Ok(None) => Vec::new(),
                    Err(e) => {
                        tracing::error!("Failed to get player party: {}", e);
                        Vec::new()
                    }
                };

                self.cast_damage_player(
                    player_id,
                    target_player_id,
                    spell_id,
                    spell_data,
                    &party_player_ids,
                )
                .await
            }
            _ => {}
        }
    }

    async fn cast_damage_npc(
        &mut self,
        player_id: i32,
        npc_index: i32,
        spell_id: i32,
        spell_data: &EsfRecord,
    ) {
        let attacker = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        if attacker.tp < spell_data.tp_cost {
            send_not_enough_tp(attacker, spell_id);
            return;
        }

        let direction = attacker.direction;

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

            if !in_client_range(&attacker.coords, &npc.coords) {
                return;
            }

            attacker.tp -= spell_data.tp_cost;

            let party = match self.world.get_player_party(player_id).await {
                Ok(party) => party,
                Err(e) => {
                    tracing::warn!("Failed to get player party: {}", e);
                    None
                }
            };

            let party_player_ids = match party {
                Some(party) => party.members,
                None => Vec::new(),
            };

            let protected = npc_data.behavior_id == 0
                && !npc.opponents.is_empty()
                && !npc
                    .opponents
                    .iter()
                    .any(|o| o.player_id == player_id || party_player_ids.contains(&o.player_id));

            let damage_dealt = if protected {
                0
            } else {
                let input = DamageInput {
                    min_damage: attacker.min_damage + spell_data.min_damage,
                    max_damage: attacker.max_damage + spell_data.max_damage,
                    accuracy: attacker.accuracy,
                    target_evade: npc_data.evade,
                    target_armor: npc_data.armor,
                    target_sitting: false,
                };

                let element_mult = elements::spell_mult_vs_npc(
                    spell_data.element,
                    spell_data.element_power,
                    &attacker.element_resistances,
                    npc_data.element_weakness,
                    npc_data.element_weakness_damage,
                );

                npc.damage(
                    &mut self.rng,
                    player_id,
                    &input,
                    element_mult,
                    CombatKind::Spell,
                    false,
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

        // TODO: Why are we sending this here..?
        if let Some(player) = attacker.player.as_ref() {
            player.send(
                PacketAction::Player,
                PacketFamily::Recover,
                &RecoverPlayerServerPacket {
                    hp: attacker.hp,
                    tp: attacker.tp,
                },
            );
        }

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
                Some(spell_id),
                protected,
            );
        } else {
            self.attack_npc_killed_reply(player_id, npc_index, damage_dealt, Some(spell_id))
                .await;
        }
    }

    async fn cast_damage_player(
        &mut self,
        player_id: i32,
        target_player_id: i32,
        spell_id: i32,
        spell_data: &EsfRecord,
        party_player_ids: &[i32],
    ) {
        let (coords, tp, direction, accuracy, min_damage, max_damage, caster_resistances) =
            match self.characters.get(&player_id) {
                Some(character) => (
                    character.coords,
                    character.tp,
                    character.direction,
                    character.accuracy,
                    character.min_damage,
                    character.max_damage,
                    character.element_resistances,
                ),
                None => return,
            };

        if tp < spell_data.tp_cost {
            if let Some(character) = self.characters.get(&player_id) {
                send_not_enough_tp(character, spell_id);
            }
            return;
        }

        // Player targets only take damage on a PK map, and never the caster
        // or one of their party members.
        if self.file.r#type != MapType::Pk
            || target_player_id == player_id
            || party_player_ids.contains(&target_player_id)
        {
            return;
        }

        let (target_coords, target_resistances) = match self.characters.get(&target_player_id) {
            Some(character) => (character.coords, character.element_resistances),
            None => return,
        };

        if !in_client_range(&coords, &target_coords) {
            return;
        }

        let min_damage = min_damage + spell_data.min_damage;
        let max_damage = max_damage + spell_data.max_damage;

        let element_mult = elements::spell_mult_vs_player(
            spell_data.element,
            spell_data.element_power,
            &caster_resistances,
            &target_resistances,
        );

        let damage_dealt = {
            let target_character = match self.characters.get_mut(&target_player_id) {
                Some(character) => character,
                None => return,
            };

            if target_character.hidden || target_character.captcha_open {
                return;
            }

            // Spells never get the melee back-hit bonus in the original.
            target_character.damage(
                &mut self.rng,
                min_damage,
                max_damage,
                accuracy,
                element_mult,
                false,
                CombatKind::Spell,
            )
        };

        {
            let character = match self.characters.get_mut(&player_id) {
                Some(character) => character,
                None => return,
            };

            character.tp -= spell_data.tp_cost;

            if let Some(player) = character.player.as_ref() {
                player.send(
                    PacketAction::Player,
                    PacketFamily::Recover,
                    &RecoverPlayerServerPacket {
                        hp: character.hp,
                        tp: character.tp,
                    },
                );
            }
        }

        let target_character = match self.characters.get(&target_player_id) {
            Some(character) => character,
            None => return,
        };

        let packet = AvatarAdminServerPacket {
            caster_id: player_id,
            victim_id: target_player_id,
            caster_direction: direction,
            damage: damage_dealt,
            hp_percentage: target_character.get_hp_percentage(),
            victim_died: target_character.hp == 0,
            spell_id,
        };

        self.send_packet_near(
            &target_character.coords,
            PacketAction::Admin,
            PacketFamily::Avatar,
            packet,
        );

        if let Some(player) = target_character.player.as_ref() {
            if target_character.hp == 0 {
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
    }
}

// The original tells the client that it could not pay the spell's TP cost.
fn send_not_enough_tp(character: &Character, spell_id: i32) {
    if let Some(player) = character.player.as_ref() {
        player.send(
            PacketAction::Reply,
            PacketFamily::Spell,
            &SpellReplyServerPacket {
                spell_id,
                hp: character.hp,
                tp: character.tp,
            },
        );
    }
}
