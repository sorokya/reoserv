use chrono::prelude::*;
use eolib::protocol::{
    AdminLevel, Coords, Direction, Gender,
    net::{
        Item, Spell, Weight,
        client::CharacterCreateClientPacket,
        server::{CharacterIcon, EquipmentPaperdoll, SitState},
    },
    r#pub::{Element, ItemType},
};
use eolib::rng::Rng;
use eoplus::{Arg, Rule};
use std::{cmp, time::Instant};

use crate::{
    EXP_TABLE, FORMULAS, ITEM_DB, QUEST_DB, SETTINGS,
    db::DbHandle,
    formulas::{CombatKind, DamageInput, calculate_damage, elements::ELEMENT_COUNT},
    player::PlayerHandle,
};

mod add_bank_item;
mod add_item;
mod calculate_stats;
mod can_hold;
mod create;
mod delete;
mod destroy_equipment;
mod equip;
mod equipment_slot;
mod get_equipment;
mod get_spawn_coords;
mod get_spawn_map;
mod get_stats;
mod load;
mod spawn;
pub use equipment_slot::EquipmentSlot;
mod remove_item;
mod reset;
mod spell_target;
pub use spell_target::SpellTarget;
mod equip_result;
pub use equip_result::EquipResult;
mod to_map_info;
mod unequip;
mod update;
pub use update::SaveCharactersTransaction;

#[derive(Debug, Clone, Default)]
pub struct Character {
    pub player_id: Option<i32>,
    pub player: Option<PlayerHandle>,
    pub is_deep: bool,
    pub id: i32,
    pub account_id: i32,
    pub name: String,
    pub title: Option<String>,
    pub home: String,
    pub fiance: Option<String>,
    pub partner: Option<String>,
    pub admin_level: AdminLevel,
    pub class: i32,
    pub gender: Gender,
    pub skin: i32,
    pub hair_style: i32,
    pub hair_color: i32,
    pub bank_level: i32,
    pub gold_bank: i32,
    pub guild_name: Option<String>,
    pub guild_tag: Option<String>,
    pub guild_rank: Option<i32>,
    pub guild_rank_string: Option<String>,
    pub equipment: EquipmentPaperdoll,
    pub level: i32,
    pub experience: i32,
    pub hp: i32,
    pub max_hp: i32,
    pub tp: i32,
    pub max_tp: i32,
    pub max_sp: i32,
    pub base_hp: i32,
    pub base_tp: i32,
    pub base_sp: i32,
    pub weight: i32,
    pub max_weight: i32,
    pub base_strength: i32,
    pub base_intelligence: i32,
    pub base_wisdom: i32,
    pub base_agility: i32,
    pub base_constitution: i32,
    pub base_charisma: i32,
    pub adj_strength: i32,
    pub adj_intelligence: i32,
    pub adj_wisdom: i32,
    pub adj_agility: i32,
    pub adj_constitution: i32,
    pub adj_charisma: i32,
    pub stat_points: i32,
    pub skill_points: i32,
    pub karma: i32,
    pub usage: i32,
    pub min_damage: i32,
    pub max_damage: i32,
    pub accuracy: i32,
    pub evasion: i32,
    pub armor: i32,
    pub element_resistances: [i32; ELEMENT_COUNT],
    pub map_id: i32,
    pub coords: Coords,
    pub direction: Direction,
    pub sit_state: SitState,
    pub hidden: bool,
    pub items: Vec<Item>,
    pub bank: Vec<Item>,
    pub trade_items: Vec<Item>,
    pub spells: Vec<Spell>,
    pub usage_ticks: i32,
    pub quests: Vec<QuestProgress>,
    pub captcha_open: bool,
    pub warp_suck_ticks: i32,
    pub ghost_walk_tokens: i32,
    /// Seconds since the ghost-walk budget was last refilled.
    pub ghost_token_ticks: i32,
    pub last_ghost_pass_at: Option<Instant>,
    /// World ticks since the last HP/TP recovery, counted from entering the game.
    pub recover_ticks: i32,
    pub auto_pickup_items: Vec<i32>,
}

#[derive(Clone, Debug, Default)]
pub struct QuestProgress {
    pub id: i32,
    pub state: i32,
    pub npc_kills: Vec<(i32, i32)>,
    pub player_kills: i32,
    pub done_at: Option<NaiveDateTime>,
    pub completions: i32,
}

impl QuestProgress {
    pub fn add_npc_kill(&mut self, npc_id: i32) {
        match self.npc_kills.iter_mut().find(|(id, _)| npc_id == *id) {
            Some((_, kills)) => *kills += 1,
            None => self.npc_kills.push((npc_id, 1)),
        }
    }

    pub fn get_npc_kills(&self, npc_id: i32) -> i32 {
        match self.npc_kills.iter().find(|(id, _)| npc_id == *id) {
            Some((_, kills)) => *kills,
            None => 0,
        }
    }

    /// The original starts every quest state's counters at zero
    /// (Packets.cpp:6950-6956).
    pub fn reset_kill_counters(&mut self) {
        self.npc_kills.clear();
        self.player_kills = 0;
    }

    pub fn add_player_kill(&mut self) {
        self.player_kills += 1;
    }
}

/// A KilledPlayers rule's goal is its first argument, unlike KilledNpcs which
/// keeps the npc id first and the goal second (Packets.cpp:6909-6915).
fn player_kill_goal(rule: &Rule) -> Option<i32> {
    match rule.args.first() {
        Some(Arg::Int(goal)) => Some(*goal),
        _ => None,
    }
}

impl Character {
    pub fn from_creation(account_id: i32, create: &CharacterCreateClientPacket) -> Self {
        Character {
            account_id,
            gender: create.gender,
            hair_style: create.hair_style,
            hair_color: create.hair_color,
            skin: create.skin,
            name: create.name.to_lowercase(),
            base_hp: 10,
            base_tp: 10,
            base_sp: 20,
            ..Default::default()
        }
    }

    pub fn get_hp_percentage(&self) -> i32 {
        let percent = (self.hp as f32 / self.max_hp as f32) * 100.0;
        percent.floor() as i32
    }

    pub fn heal(&mut self, amount: i32) -> i32 {
        let amount = cmp::min(amount, self.max_hp - self.hp);
        self.hp += amount;
        amount
    }

    pub fn tp_heal(&mut self, amount: i32) -> i32 {
        let amount = cmp::min(amount, self.max_tp - self.tp);
        self.tp += amount;
        amount
    }

    #[allow(clippy::too_many_arguments)]
    pub fn damage(
        &mut self,
        rng: &mut Rng,
        min_damage: i32,
        max_damage: i32,
        accuracy: i32,
        element_mult: f64,
        critical: bool,
        kind: CombatKind,
    ) -> i32 {
        let input = DamageInput {
            min_damage,
            max_damage,
            accuracy,
            target_evade: self.evasion,
            target_armor: self.armor,
            target_sitting: false,
        };

        let damage = calculate_damage(&FORMULAS.load(), kind, &input, rng, element_mult, critical);

        self.hp -= cmp::min(damage, self.hp);

        damage
    }

    /// The element of the equipped weapon, as the original's
    /// `ItemValues::GetElement` returns it (Itemvalues.cpp:217-228).
    pub fn weapon_element(&self) -> Element {
        if self.equipment.weapon <= 0 {
            return Element::None;
        }

        let item_db = ITEM_DB.load();
        match item_db.items.get(self.equipment.weapon as usize - 1) {
            Some(item) if item.r#type == ItemType::Weapon => item.element,
            _ => Element::None,
        }
    }

    pub fn get_weight(&self) -> Weight {
        Weight {
            current: cmp::min(self.weight, 250),
            max: self.max_weight,
        }
    }

    pub fn get_icon(&self, in_party: bool) -> CharacterIcon {
        match self.admin_level {
            AdminLevel::Guardian | AdminLevel::GameMaster => {
                if in_party {
                    CharacterIcon::GmParty
                } else {
                    CharacterIcon::Gm
                }
            }
            AdminLevel::HighGameMaster => {
                if in_party {
                    CharacterIcon::HgmParty
                } else {
                    CharacterIcon::Hgm
                }
            }
            _ => {
                if in_party {
                    CharacterIcon::Party
                } else {
                    CharacterIcon::Player
                }
            }
        }
    }

    pub fn get_item_amount(&self, item_id: i32) -> i32 {
        match self.items.iter().find(|item| item.id == item_id) {
            Some(item) => item.amount,
            None => 0,
        }
    }

    pub fn get_bank_item_amount(&self, item_id: i32) -> i32 {
        match self.bank.iter().find(|item| item.id == item_id) {
            Some(item) => item.amount,
            None => 0,
        }
    }

    pub fn add_spell(&mut self, spell_id: i32) {
        if !self.has_spell(spell_id) {
            // The original stores newly learned spells at level 0.
            self.spells.push(Spell {
                id: spell_id,
                level: 0,
            });
        }
    }

    pub fn remove_spell(&mut self, spell_id: i32) {
        self.spells.retain(|spell| spell.id != spell_id);
    }

    pub fn has_spell(&self, spell_id: i32) -> bool {
        self.spells.iter().any(|spell| spell.id == spell_id)
    }

    pub fn is_guild_leader(&self) -> bool {
        self.guild_rank == Some(1)
    }

    pub fn get_quest_progress(&self, quest_id: i32) -> QuestProgress {
        match self.quests.iter().find(|q| q.id == quest_id) {
            Some(progress) => progress.to_owned(),
            None => QuestProgress {
                id: quest_id,
                ..Default::default()
            },
        }
    }

    pub fn save_quest_progress(&mut self, quest_id: i32, state: i32) {
        match self.quests.iter_mut().find(|q| q.id == quest_id) {
            Some(progress) => progress.state = state,
            None => self.quests.push(QuestProgress {
                id: quest_id,
                state,
                ..Default::default()
            }),
        }
    }

    pub async fn save(
        &mut self,
        db: &DbHandle,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.id > 0 {
            let transaction = update::SaveCharacterTransaction::new(self.clone());
            db.transaction(Box::new(transaction)).await?;
            Ok(())
        } else {
            self.create(db).await
        }
    }

    /// Replays the original's per-level base HP/TP/SP growth from level 1 to `level`.
    ///
    /// The original drew one of each level's points with `random(2)`; the importer uses
    /// `1` on even levels as a deterministic stand-in, so existing characters are
    /// backfilled the same way.
    pub fn base_stats_for_level(level: i32) -> (i32, i32, i32) {
        let mut base_hp = 10;
        let mut base_tp = 10;
        let mut base_sp = 20;

        for level in 1..=level {
            let random_part = if level % 2 == 0 { 1 } else { 0 };
            base_hp = cmp::min(64000, base_hp + 2 + random_part + level / 10);
            base_tp = cmp::min(64000, base_tp + 2 + random_part);
            base_sp = cmp::min(64000, base_sp + 1 + level / 20);
        }

        (base_hp, base_tp, base_sp)
    }

    /// Grows the base HP/TP/SP by one level, using the given `random(2)` results.
    fn grow_base_stats(&mut self, level: i32, hp_roll: i32, tp_roll: i32) {
        self.base_hp = cmp::min(64000, self.base_hp + 2 + hp_roll + level / 10);
        self.base_tp = cmp::min(64000, self.base_tp + 2 + tp_roll);
        self.base_sp = cmp::min(64000, self.base_sp + 1 + level / 20);
    }

    pub fn add_experience(&mut self, rng: &mut Rng, experience: i32) -> bool {
        self.experience += experience;

        let mut leveled_up = false;

        // TODO: Make this more accurate like official server
        // http://archive.today/brypq
        while self.experience > EXP_TABLE.load()[self.level as usize + 1] {
            self.level += 1;
            self.stat_points += SETTINGS.load().world.stat_points_per_level;
            self.skill_points += SETTINGS.load().world.skill_points_per_level;

            // The original draws a separate `random(2)` for HP and TP, which yields 0 or 1.
            let hp_roll = rng.rand_range(0..1) as i32;
            let tp_roll = rng.rand_range(0..1) as i32;
            self.grow_base_stats(self.level, hp_roll, tp_roll);

            leveled_up = true;
        }

        self.calculate_stats();
        leveled_up
    }

    pub fn talked_to_npc(&mut self, behavior_id: i32, quest_id: i32, action_id: Option<i32>) {
        let mut progressed = false;
        if let Some(progress) = self.quests.iter_mut().find(|q| q.id == quest_id) {
            let quest_db = QUEST_DB.load();
            let quest = match quest_db.get(&progress.id) {
                Some(quest) => quest,
                None => return,
            };

            let state = match quest.states.get(progress.state as usize) {
                Some(state) => state,
                None => return,
            };

            let rule = match state.rules.iter().find(|rule| match action_id {
                Some(action_id) => {
                    if rule.name == "DoneDaily" {
                        let times_per_day = match rule.args.first() {
                            Some(Arg::Int(times_per_day)) => *times_per_day,
                            _ => return false,
                        };

                        let done_at = match progress.done_at {
                            Some(done_at) => done_at,
                            None => return false,
                        };

                        let diff = (Utc::now().naive_utc() - done_at).num_days() as i32;
                        if diff < 1 {
                            progress.completions >= times_per_day
                        } else {
                            progress.completions = 0;
                            progress.done_at = None;
                            false
                        }
                    } else {
                        rule.name == "InputNpc" && rule.args[0] == Arg::Int(action_id)
                    }
                }
                None => rule.name == "TalkedToNpc" && rule.args[0] == Arg::Int(behavior_id),
            }) {
                Some(rule) => rule,
                None => return,
            };

            match quest
                .states
                .iter()
                .position(|state| state.name == rule.goto)
            {
                Some(next_state) => {
                    progress.state = next_state as i32;
                    progressed = true;
                }
                None => return,
            };
        }

        if progressed {
            self.do_quest_actions(quest_id);
        }
    }

    pub fn killed_npc(&mut self, npc_id: i32) {
        let mut quests_progressed = Vec::new();
        let quest_db = QUEST_DB.load();
        for progress in self.quests.iter_mut() {
            let quest = match quest_db.get(&progress.id) {
                Some(quest) => quest,
                None => continue,
            };

            let state = match quest.states.get(progress.state as usize) {
                Some(state) => state,
                None => continue,
            };

            let rule = match state
                .rules
                .iter()
                .find(|rule| rule.name == "KilledNpcs" && rule.args[0] == Arg::Int(npc_id))
            {
                Some(rule) => rule,
                None => continue,
            };

            let required_kills = match rule.args[1] {
                Arg::Int(kills) => kills,
                _ => continue,
            };

            progress.add_npc_kill(npc_id);

            if progress.get_npc_kills(npc_id) >= required_kills {
                match quest
                    .states
                    .iter()
                    .position(|state| state.name == rule.goto)
                {
                    Some(next_state) => {
                        progress.state = next_state as i32;
                        quests_progressed.push(progress.id);
                    }
                    None => return,
                };
            }
        }

        for quest_id in quests_progressed {
            self.do_quest_actions(quest_id);
        }
    }

    pub fn killed_player(&mut self) {
        let mut quests_progressed = Vec::new();
        let quest_db = QUEST_DB.load();
        for progress in self.quests.iter_mut() {
            let quest = match quest_db.get(&progress.id) {
                Some(quest) => quest,
                None => continue,
            };

            let state = match quest.states.get(progress.state as usize) {
                Some(state) => state,
                None => continue,
            };

            let rule = match state.rules.iter().find(|rule| rule.name == "KilledPlayers") {
                Some(rule) => rule,
                None => continue,
            };

            let required_kills = match player_kill_goal(rule) {
                Some(kills) => kills,
                None => continue,
            };

            progress.add_player_kill();

            if progress.player_kills >= required_kills {
                match quest
                    .states
                    .iter()
                    .position(|state| state.name == rule.goto)
                {
                    Some(next_state) => {
                        progress.state = next_state as i32;
                        quests_progressed.push(progress.id);
                    }
                    None => return,
                };
            }
        }

        for quest_id in quests_progressed {
            self.do_quest_actions(quest_id);
        }
    }

    pub fn entered_map(&mut self) {
        if self.last_ghost_pass_at.is_none() {
            self.last_ghost_pass_at = Some(Instant::now());
        }

        let mut quests_progressed = Vec::new();
        let map_id = self.map_id;
        let quest_db = QUEST_DB.load();
        for progress in self.quests.iter_mut() {
            let quest = match quest_db.get(&progress.id) {
                Some(quest) => quest,
                None => continue,
            };

            let state = match quest.states.get(progress.state as usize) {
                Some(state) => state,
                None => continue,
            };

            let rule = match state
                .rules
                .iter()
                .find(|rule| rule.name == "EnterMap" && rule.args[0] == Arg::Int(map_id))
            {
                Some(rule) => rule,
                None => continue,
            };

            match quest
                .states
                .iter()
                .position(|state| state.name == rule.goto)
            {
                Some(next_state) => {
                    progress.state = next_state as i32;
                    quests_progressed.push(progress.id);
                }
                None => return,
            };
        }

        for quest_id in quests_progressed {
            self.do_quest_actions(quest_id);
        }
    }

    /// LeaveMap is checked with the map being left, before the character moves
    /// to the next one (Packets.cpp:8379).
    pub fn left_map(&mut self) {
        let mut quests_progressed = Vec::new();
        let map_id = self.map_id;
        let quest_db = QUEST_DB.load();
        for progress in self.quests.iter_mut() {
            let quest = match quest_db.get(&progress.id) {
                Some(quest) => quest,
                None => continue,
            };

            let state = match quest.states.get(progress.state as usize) {
                Some(state) => state,
                None => continue,
            };

            let rule = match state
                .rules
                .iter()
                .find(|rule| rule.name == "LeaveMap" && rule.args[0] == Arg::Int(map_id))
            {
                Some(rule) => rule,
                None => continue,
            };

            match quest
                .states
                .iter()
                .position(|state| state.name == rule.goto)
            {
                Some(next_state) => {
                    progress.state = next_state as i32;
                    quests_progressed.push(progress.id);
                }
                None => return,
            };
        }

        for quest_id in quests_progressed {
            self.do_quest_actions(quest_id);
        }
    }

    pub fn entered_coord(&mut self) {
        let mut quests_progressed = Vec::new();
        let map_id = self.map_id;
        let coords = self.coords;
        let quest_db = QUEST_DB.load();
        for progress in self.quests.iter_mut() {
            let quest = match quest_db.get(&progress.id) {
                Some(quest) => quest,
                None => continue,
            };

            let state = match quest.states.get(progress.state as usize) {
                Some(state) => state,
                None => continue,
            };

            let rule = match state.rules.iter().find(|rule| {
                rule.name == "EnterCoord"
                    && rule.args[0] == Arg::Int(map_id)
                    && rule.args[1] == Arg::Int(coords.x)
                    && rule.args[2] == Arg::Int(coords.y)
            }) {
                Some(rule) => rule,
                None => continue,
            };

            match quest
                .states
                .iter()
                .position(|state| state.name == rule.goto)
            {
                Some(next_state) => {
                    progress.state = next_state as i32;
                    quests_progressed.push(progress.id);
                }
                None => return,
            };
        }

        for quest_id in quests_progressed {
            self.do_quest_actions(quest_id);
        }
    }

    fn do_quest_actions(&mut self, quest_id: i32) {
        let state = match self
            .quests
            .iter_mut()
            .find(|progress| progress.id == quest_id)
        {
            Some(progress) => {
                // A new state begins: its kill counters start over (Packets.cpp:6950-6956).
                progress.reset_kill_counters();
                progress.state
            }
            None => return,
        };

        let quest_db = QUEST_DB.load();
        let quest = match quest_db.get(&quest_id) {
            Some(quest) => quest,
            None => return,
        };

        let state = match quest.states.get(state as usize) {
            Some(state) => state,
            None => return,
        };

        let player = match self.player {
            Some(ref player) => player,
            None => return,
        };

        for action in state.actions.iter() {
            match action.name.as_str() {
                "AddNpcText" | "AddNpcChat" | "AddNpcInput" => {}
                "End" => {
                    self.quests
                        .iter_mut()
                        .find(|q| q.id == quest_id)
                        .unwrap()
                        .done_at = Some(Utc::now().naive_utc());
                }
                "ResetDaily" => {
                    let progress = self.quests.iter_mut().find(|q| q.id == quest_id).unwrap();
                    if progress.done_at.is_none() {
                        progress.done_at = Some(Utc::now().naive_utc());
                    }
                    progress.completions += 1;
                    progress.state = 0;
                }
                "Reset" => {
                    let progress = self.quests.iter_mut().find(|q| q.id == quest_id).unwrap();
                    if progress.done_at.is_none() {
                        self.quests.retain(|q| q.id != quest_id)
                    } else {
                        progress.state = 0;
                    }
                }
                _ => player.quest_action(action.name.to_owned(), action.args.to_owned()),
            }
        }

        if let Some(rule) = state.rules.iter().find(|rule| rule.name == "Always")
            && let Some(progress) = self.quests.iter_mut().find(|q| q.id == quest_id)
            && let Some(next_state) = quest
                .states
                .iter()
                .position(|state| state.name == rule.goto)
        {
            progress.state = next_state as i32;
            self.do_quest_actions(quest_id);
        }

        if let Some(rule) = state.rules.iter().find(|rule| rule.name == "GotItems")
            && let Some(progress) = self.quests.iter_mut().find(|q| q.id == quest_id)
        {
            let item_id = match rule.args[0] {
                Arg::Int(item_id) => item_id,
                _ => return,
            };

            let amount = match rule.args[1] {
                Arg::Int(amount) => amount,
                _ => return,
            };

            let item = match self.items.iter().find(|i| i.id == item_id) {
                Some(item) => item,
                None => return,
            };

            if item.amount >= amount
                && let Some(next_state) = quest
                    .states
                    .iter()
                    .position(|state| state.name == rule.goto)
            {
                progress.state = next_state as i32;
                self.do_quest_actions(quest_id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use eoplus::{Arg, Rule};

    use super::{Character, QuestProgress, player_kill_goal};

    #[test]
    fn base_growth_matches_original_per_level() {
        let mut character = Character {
            base_hp: 10,
            base_tp: 10,
            base_sp: 20,
            ..Default::default()
        };

        // A level's growth uses the new level: 2 + random(2) + level / 10 for HP,
        // 2 + random(2) for TP and 1 + level / 20 for SP.
        character.grow_base_stats(1, 0, 0);
        assert_eq!(
            (character.base_hp, character.base_tp, character.base_sp),
            (12, 12, 21)
        );

        character.grow_base_stats(2, 1, 1);
        assert_eq!(
            (character.base_hp, character.base_tp, character.base_sp),
            (15, 15, 22)
        );

        character.grow_base_stats(10, 0, 0);
        assert_eq!(
            (character.base_hp, character.base_tp, character.base_sp),
            (18, 17, 23)
        );

        character.grow_base_stats(20, 1, 1);
        assert_eq!(
            (character.base_hp, character.base_tp, character.base_sp),
            (23, 20, 25)
        );

        character.grow_base_stats(100, 0, 1);
        assert_eq!(
            (character.base_hp, character.base_tp, character.base_sp),
            (35, 23, 31)
        );
    }

    #[test]
    fn backfilled_base_stats_replay_levels() {
        // Starting values and the importer's deterministic replay: r = 1 on even levels.
        let cases = [
            (0, (10, 10, 20)),
            (1, (12, 12, 21)),
            (2, (15, 15, 22)),
            (10, (36, 35, 30)),
            (20, (72, 60, 41)),
            (50, (240, 135, 112)),
            (100, (720, 260, 325)),
        ];

        for (level, expected) in cases {
            assert_eq!(
                Character::base_stats_for_level(level),
                expected,
                "level {level}"
            );
        }
    }

    #[test]
    fn quest_state_change_resets_both_kill_counters() {
        let mut progress = QuestProgress {
            id: 1,
            state: 2,
            npc_kills: vec![(5, 3), (6, 1)],
            player_kills: 4,
            ..Default::default()
        };

        progress.reset_kill_counters();

        assert!(progress.npc_kills.is_empty());
        assert_eq!(progress.player_kills, 0);
        assert_eq!(progress.state, 2);
    }

    #[test]
    fn killed_players_goal_is_the_first_argument() {
        let rule = Rule {
            name: "KilledPlayers".to_string(),
            args: vec![Arg::Int(3), Arg::Int(99)],
            goto: "done".to_string(),
        };

        assert_eq!(player_kill_goal(&rule), Some(3));
    }

    #[test]
    fn player_kills_count_towards_the_rule_goal() {
        let mut progress = QuestProgress::default();
        let goal = 3;

        progress.add_player_kill();
        progress.add_player_kill();
        assert!(progress.player_kills < goal);

        progress.add_player_kill();
        assert!(progress.player_kills >= goal);
    }
}
