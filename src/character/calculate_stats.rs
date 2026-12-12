use std::cmp;

use evalexpr::{DefaultNumericTypes, HashMapContext, context_map, eval_float_with_context};

use crate::{CLASS_DB, FORMULAS, ITEM_DB, formulas::elements::ELEMENT_COUNT};

use super::Character;

impl Character {
    pub fn calculate_stats(&mut self) {
        let original_hp = self.hp;
        let original_max_hp = self.max_hp;

        let class_db = CLASS_DB.load();
        let formulas = FORMULAS.load();
        let item_db = ITEM_DB.load();

        let class = &class_db.classes[(self.class - 1) as usize];

        self.adj_strength = self.base_strength + class.str;
        self.adj_intelligence = self.base_intelligence + class.intl;
        self.adj_wisdom = self.base_wisdom + class.wis;
        self.adj_agility = self.base_agility + class.agi;
        self.adj_constitution = self.base_constitution + class.con;
        self.adj_charisma = self.base_charisma + class.cha;

        self.weight = 0;
        self.min_damage = 0;
        self.max_damage = 0;
        self.accuracy = 0;
        self.evasion = 0;
        self.armor = 0;
        self.element_resistances = [0; ELEMENT_COUNT];

        let mut equip_hp = 0;
        let mut equip_tp = 0;

        for item in &self.items {
            if item.id == 0 {
                continue;
            }

            let record = &item_db.items[(item.id - 1) as usize];
            self.weight += record.weight * item.amount;
        }

        let equipment_items = vec![
            self.equipment.boots,
            self.equipment.accessory,
            self.equipment.gloves,
            self.equipment.belt,
            self.equipment.armor,
            self.equipment.necklace,
            self.equipment.hat,
            self.equipment.shield,
            self.equipment.weapon,
            self.equipment.ring[0],
            self.equipment.ring[1],
            self.equipment.armlet[0],
            self.equipment.armlet[1],
            self.equipment.bracer[0],
            self.equipment.bracer[1],
        ];

        for item_id in equipment_items {
            if item_id == 0 {
                continue;
            }

            let item = &item_db.items[(item_id - 1) as usize];
            self.weight += item.weight;
            equip_hp += item.hp;
            equip_tp += item.tp;
            self.min_damage += item.min_damage;
            self.max_damage += item.max_damage;
            self.accuracy += item.accuracy;
            self.evasion += item.evade;
            self.armor += item.armor;
            self.adj_strength += item.str;
            self.adj_intelligence += item.intl;
            self.adj_wisdom += item.wis;
            self.adj_agility += item.agi;
            self.adj_constitution += item.con;
            self.adj_charisma += item.cha;

            // The original adds each equipped item's element damage to the
            // resistance slot of its element (Packets.cpp:8484-8850).
            let element_slot = i32::from(item.element);
            if element_slot >= 0 && (element_slot as usize) < ELEMENT_COUNT {
                self.element_resistances[element_slot as usize] += item.element_damage;
            }
        }

        let context: HashMapContext<DefaultNumericTypes> = match context_map! {
            "base_str" => int self.base_strength,
            "base_int" => int self.base_intelligence,
            "base_wis" => int self.base_wisdom,
            "base_agi" => int self.base_agility,
            "base_con" => int self.base_constitution,
            "base_cha" => int self.base_charisma,
            "base_hp" => int self.base_hp,
            "base_tp" => int self.base_tp,
            "base_sp" => int self.base_sp,
            "str" => int self.adj_strength,
            "int" => int self.adj_intelligence,
            "wis" => int self.adj_wisdom,
            "agi" => int self.adj_agility,
            "con" => int self.adj_constitution,
            "cha" => int self.adj_charisma,
            "level" => int self.level,
        } {
            Ok(context) => context,
            Err(e) => {
                tracing::error!("Failed to generate formula context: {}", e);
                return;
            }
        };

        let max_hp = match eval_float_with_context(&formulas.hp, &context) {
            Ok(max_hp) => max_hp.floor() as i32,
            Err(e) => {
                tracing::error!("Failed to calculate max_hp: {}", e);
                self.base_hp
            }
        };

        let max_tp = match eval_float_with_context(&formulas.tp, &context) {
            Ok(max_tp) => max_tp.floor() as i32,
            Err(e) => {
                tracing::error!("Failed to calculate max_tp: {}", e);
                self.base_tp
            }
        };

        let max_sp = match eval_float_with_context(&formulas.sp, &context) {
            Ok(max_sp) => max_sp.floor() as i32,
            Err(e) => {
                tracing::error!("Failed to calculate max_sp: {}", e);
                self.base_sp
            }
        };

        // The original adds the equipment bonuses after the formula and caps the total.
        self.max_hp = cmp::min(max_hp + equip_hp, 64000);
        self.max_tp = cmp::min(max_tp + equip_tp, 64000);
        self.max_sp = cmp::min(max_sp, 64000);

        self.max_weight = match eval_float_with_context(&formulas.max_weight, &context) {
            Ok(max_weight) => cmp::min(max_weight.floor() as i32, 250),
            Err(e) => {
                tracing::error!("Failed to calculate max_weight: {}", e);
                70
            }
        };

        let class_formulas = &formulas.classes[class.stat_group as usize];
        let damage = match eval_float_with_context(&class_formulas.damage, &context) {
            Ok(damage) => damage.floor() as i32,
            Err(e) => {
                tracing::error!("Failed to calculate damage: {}", e);
                1
            }
        };

        self.min_damage += damage;
        self.max_damage += damage;

        self.accuracy += match eval_float_with_context(&class_formulas.accuracy, &context) {
            Ok(accuracy) => accuracy.floor() as i32,
            Err(e) => {
                tracing::error!("Failed to calculate accuracy: {}", e);
                0
            }
        };

        self.armor += match eval_float_with_context(&class_formulas.defense, &context) {
            Ok(armor) => armor.floor() as i32,
            Err(e) => {
                tracing::error!("Failed to calculate armor: {}", e);
                0
            }
        };

        self.evasion += match eval_float_with_context(&class_formulas.evade, &context) {
            Ok(evasion) => evasion.floor() as i32,
            Err(e) => {
                tracing::error!("Failed to calculate evasion: {}", e);
                0
            }
        };

        if self.min_damage == 0 {
            self.min_damage = 1;
        }

        if self.max_damage == 0 {
            self.max_damage = 1;
        }

        if self.hp > self.max_hp {
            self.hp = self.max_hp;
        }

        if self.tp > self.max_tp {
            self.tp = self.max_tp;
        }

        if self.hp != original_hp || self.max_hp != original_max_hp {
            self.player
                .as_ref()
                .unwrap()
                .update_party_hp(self.get_hp_percentage());
        }
    }
}

#[cfg(test)]
mod tests {
    use evalexpr::{DefaultNumericTypes, HashMapContext, context_map, eval_float_with_context};

    use crate::formulas::Formulas;

    fn max_stats(
        level: i32,
        con: i32,
        int: i32,
        wis: i32,
        base_hp: i32,
        base_tp: i32,
        base_sp: i32,
    ) -> (i32, i32, i32) {
        let formulas = Formulas::default();
        let context: HashMapContext<DefaultNumericTypes> = context_map! {
            "level" => int level,
            "con" => int con,
            "int" => int int,
            "wis" => int wis,
            "base_hp" => int base_hp,
            "base_tp" => int base_tp,
            "base_sp" => int base_sp,
        }
        .expect("valid context");

        (
            eval_float_with_context(&formulas.hp, &context)
                .expect("valid hp formula")
                .floor() as i32,
            eval_float_with_context(&formulas.tp, &context)
                .expect("valid tp formula")
                .floor() as i32,
            eval_float_with_context(&formulas.sp, &context)
                .expect("valid sp formula")
                .floor() as i32,
        )
    }

    #[test]
    fn max_stats_match_original_calculate_hp_tp_sp() {
        // Expected values are the original C++ result from Player::CalculateHP_TP_SP
        // (Player.cpp:169-198).
        assert_eq!(max_stats(10, 10, 7, 5, 25, 22, 24), (50, 46, 36));
        assert_eq!(max_stats(1, 5, 5, 5, 10, 10, 20), (16, 19, 24));
        assert_eq!(max_stats(37, 20, 6, 9, 90, 60, 40), (190, 117, 96));
    }
}
