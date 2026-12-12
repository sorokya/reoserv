use config::{Config, ConfigError, File};
use eolib::rng::Rng;
use evalexpr::{
    ContextWithMutableFunctions, DefaultNumericTypes, Function, HashMapContext, Value, context_map,
    eval_float_with_context,
};

use crate::utils::rand_unit_float;

pub mod elements;

#[derive(Debug, Deserialize)]
pub struct ClassFormulas {
    pub damage: String,
    pub accuracy: String,
    pub evade: String,
    pub defense: String,
}

#[derive(Debug, Deserialize)]
pub struct Formulas {
    #[serde(default = "default_formulas_hp")]
    pub hp: String,
    #[serde(default = "default_formulas_tp")]
    pub tp: String,
    #[serde(default = "default_formulas_sp")]
    pub sp: String,
    #[serde(default = "default_formulas_max_weight")]
    pub max_weight: String,
    #[serde(default = "default_formulas_hit_rate")]
    pub hit_rate: String,
    #[serde(default = "default_formulas_damage")]
    pub damage: String,
    #[serde(default = "default_formulas_npc_hit_rate")]
    pub npc_hit_rate: String,
    #[serde(default = "default_formulas_spell_hit_rate")]
    pub spell_hit_rate: String,
    #[serde(default = "default_formulas_party_exp_share")]
    pub party_exp_share: String,
    #[serde(default)]
    pub classes: Vec<ClassFormulas>,
}

fn default_formulas_hp() -> String {
    "base_hp + floor((level + 10.0) / 10.0) * con * 1.25".to_string()
}
fn default_formulas_tp() -> String {
    "base_tp + floor(floor((level + 10.0) / 10.0) * int * 1.25) + floor(floor((level + 10.0) / 10.0) * wis * 0.75)".to_string()
}
fn default_formulas_sp() -> String {
    "base_sp + 2.0 * floor((level + 10.0) / 10.0) * floor((con + 1.0) / 3.0)".to_string()
}
fn default_formulas_max_weight() -> String {
    "70.0 + str".to_string()
}
fn default_formulas_hit_rate() -> String {
    "hit_curve(accuracy, target_evade, 0.9) / 100.0".to_string()
}
fn default_formulas_damage() -> String {
    "max(1.0, armor_pen(floor((min_damage + max_damage) / 2.0), target_armor, 0.8) * max(1.0, min_damage) * 0.01 + spread)".to_string()
}
fn default_formulas_npc_hit_rate() -> String {
    "if(target_sitting, 1.0, armor_pen(accuracy, target_evade, 0.9) / 100.0)".to_string()
}
fn default_formulas_spell_hit_rate() -> String {
    "armor_pen(accuracy, target_evade, 0.9) / 100.0".to_string()
}
fn default_formulas_party_exp_share() -> String {
    "max(1.0, floor(if(exp > 3 && members > 2, exp + floor(exp / members), exp) / members))"
        .to_string()
}

impl Default for Formulas {
    fn default() -> Self {
        Self {
            hp: default_formulas_hp(),
            tp: default_formulas_tp(),
            sp: default_formulas_sp(),
            max_weight: default_formulas_max_weight(),
            hit_rate: default_formulas_hit_rate(),
            damage: default_formulas_damage(),
            npc_hit_rate: default_formulas_npc_hit_rate(),
            spell_hit_rate: default_formulas_spell_hit_rate(),
            party_exp_share: default_formulas_party_exp_share(),
            classes: vec![],
        }
    }
}

impl Formulas {
    pub fn new() -> Result<Self, ConfigError> {
        let s = Config::builder()
            .add_source(File::with_name("config/Formulas.ron"))
            .add_source(File::with_name("config/Formulas.local.ron").required(false))
            .build()?;

        s.try_deserialize()
    }

    pub fn reload() -> Result<Self, ConfigError> {
        Self::new()
    }
}

/// The hit chance of an attack, 20 to 80, 50 when accuracy equals evade.
///
/// This is `Game::Combat_CalcHitRate` from the original server
/// (`.verity/src/game/Gamecontrol.cpp:69-94`).
fn hit_curve(accuracy: f64, evade: f64, factor: f64) -> f64 {
    let mut result = 50.0;
    if accuracy < evade {
        let mut low_limit = evade;
        low_limit -= low_limit * factor;
        if low_limit < 0.0 {
            low_limit = 0.0;
        }
        let accuracy_shortfall = evade - accuracy;
        let low_span = evade - low_limit;
        let low_rating = accuracy_shortfall / low_span * 30.0;
        if accuracy < low_limit {
            result = 20.0;
        } else {
            result -= low_rating;
        }
    }
    if accuracy > evade {
        let mut high_limit = evade;
        high_limit = high_limit * factor + high_limit + 1.0;
        let accuracy_excess = accuracy - evade;
        let high_span = high_limit - evade;
        let high_rating = accuracy_excess / high_span * 30.0;
        if accuracy > high_limit {
            result = 80.0;
        } else {
            result += high_rating;
        }
    }
    // The original returns an int, truncating the fraction.
    result.trunc()
}

/// How much of a hit gets through armor, 10 to 90, 50 when the damage equals
/// the armor.
///
/// This is `Game::Combat_CalcArmorPen` from the original server
/// (`.verity/src/game/Gamecontrol.cpp:26-50`).
fn armor_pen(avg_dmg: f64, armor: f64, factor: f64) -> f64 {
    let mut result = 50.0;
    if avg_dmg < armor {
        let mut low_limit = armor;
        low_limit -= low_limit * factor;
        if low_limit < 0.0 {
            low_limit = 0.0;
        }
        let damage_shortfall = armor - avg_dmg;
        let low_span = armor - low_limit;
        let low_rating = damage_shortfall / low_span * 40.0;
        if avg_dmg < low_limit {
            result = 10.0;
        } else {
            result -= low_rating;
        }
    }
    if avg_dmg > armor {
        let mut high_limit = armor;
        high_limit = high_limit * factor + high_limit + 1.0;
        let damage_excess = avg_dmg - armor;
        let high_span = high_limit - armor;
        let high_rating = damage_excess / high_span * 40.0;
        if avg_dmg > high_limit {
            result = 90.0;
        } else {
            result += high_rating;
        }
    }
    // The original returns an int, truncating the fraction.
    result.trunc()
}

/// Makes `hit_curve` and `armor_pen` available to formulas.
pub fn register_functions(context: &mut HashMapContext<DefaultNumericTypes>) {
    let _ = context.set_function(
        "hit_curve".into(),
        Function::new(|argument| {
            let args = argument.as_fixed_len_tuple(3)?;
            Ok(Value::Float(hit_curve(
                args[0].as_number()?,
                args[1].as_number()?,
                args[2].as_number()?,
            )))
        }),
    );
    let _ = context.set_function(
        "armor_pen".into(),
        Function::new(|argument| {
            let args = argument.as_fixed_len_tuple(3)?;
            Ok(Value::Float(armor_pen(
                args[0].as_number()?,
                args[1].as_number()?,
                args[2].as_number()?,
            )))
        }),
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombatKind {
    /// A player hitting a player or an npc.
    Physical,
    /// An npc hitting a player.
    Npc,
    /// Spell damage.
    Spell,
}

#[derive(Debug, Clone, Copy)]
pub struct DamageInput {
    pub min_damage: i32,
    pub max_damage: i32,
    pub accuracy: i32,
    pub target_evade: i32,
    pub target_armor: i32,
    pub target_sitting: bool,
}

impl Formulas {
    fn hit_rate_formula(&self, kind: CombatKind) -> &str {
        match kind {
            CombatKind::Physical => &self.hit_rate,
            CombatKind::Npc => &self.npc_hit_rate,
            CombatKind::Spell => &self.spell_hit_rate,
        }
    }
}

/// Rolls the original's `random(max_damage - min_damage + 2)` spread.
pub fn roll_spread(rng: &mut Rng, min_damage: i32, max_damage: i32) -> f64 {
    let count = max_damage - min_damage + 2;
    if count <= 1 {
        0.0
    } else {
        // eolib's `rand_range` end is inclusive, so this covers 0..=count - 1.
        rng.rand_range(0..(count as u32 - 1)) as f64
    }
}

fn build_context(input: &DamageInput, spread: f64) -> Option<HashMapContext<DefaultNumericTypes>> {
    let mut context: HashMapContext<DefaultNumericTypes> = match context_map! {
        "min_damage" => float input.min_damage,
        "max_damage" => float input.max_damage,
        "spread" => float spread,
        "accuracy" => float input.accuracy,
        "target_evade" => float input.target_evade,
        "target_armor" => float input.target_armor,
        "target_sitting" => input.target_sitting,
    } {
        Ok(context) => context,
        Err(e) => {
            tracing::error!("Failed to generate formula context: {}", e);
            return None;
        }
    };
    register_functions(&mut context);
    Some(context)
}

fn evaluate_hit_rate(formulas: &Formulas, kind: CombatKind, input: &DamageInput) -> f64 {
    let context = match build_context(input, 0.0) {
        Some(context) => context,
        None => return 0.0,
    };

    match eval_float_with_context(formulas.hit_rate_formula(kind), &context) {
        Ok(hit_rate) => hit_rate,
        Err(e) => {
            tracing::error!("Failed to calculate hit rate: {}", e);
            0.0
        }
    }
}

fn evaluate_damage(
    formulas: &Formulas,
    input: &DamageInput,
    spread: f64,
    element_mult: f64,
    critical: bool,
) -> i32 {
    let context = match build_context(input, spread) {
        Some(context) => context,
        None => return 0,
    };

    let mut damage = match eval_float_with_context(&formulas.damage, &context) {
        Ok(amount) => amount.floor() as i32,
        Err(e) => {
            tracing::error!("Failed to calculate damage: {}", e);
            return 0;
        }
    };

    // The original always deals at least one damage on a hit.
    damage = damage.max(1);

    // The original multiplies the int damage by the element and truncates
    // before applying the critical bonus.
    damage = (element_mult * damage as f64) as i32;

    // A hit in the back (or, for npcs, a hit on a full hp npc) does half again.
    if critical {
        damage += damage / 2;
    }

    damage
}

/// Calculates a hit and its damage from pre-rolled random values, so the
/// result is deterministic.
#[cfg(test)]
pub fn calculate_damage_with_rolls(
    formulas: &Formulas,
    kind: CombatKind,
    input: &DamageInput,
    spread: f64,
    hit_roll: f64,
    element_mult: f64,
    critical: bool,
) -> i32 {
    if evaluate_hit_rate(formulas, kind, input) < hit_roll {
        return 0;
    }

    evaluate_damage(formulas, input, spread, element_mult, critical)
}

/// Rolls the hit and damage randoms with the supplied engine rng.
pub fn calculate_damage(
    formulas: &Formulas,
    kind: CombatKind,
    input: &DamageInput,
    rng: &mut Rng,
    element_mult: f64,
    critical: bool,
) -> i32 {
    let hit_roll = rand_unit_float(rng);

    if evaluate_hit_rate(formulas, kind, input) < hit_roll {
        return 0;
    }

    let spread = roll_spread(rng, input.min_damage, input.max_damage);
    evaluate_damage(formulas, input, spread, element_mult, critical)
}

#[cfg(test)]
mod tests {
    use super::*;
    use evalexpr::{DefaultNumericTypes, HashMapContext, context_map, eval_float_with_context};

    fn party_exp_share(exp: i32, members: i32) -> i32 {
        let formula = Formulas::default().party_exp_share;
        let context: HashMapContext<DefaultNumericTypes> = context_map! {
            "members" => float members as f32,
            "exp" => float exp as f32,
        }
        .expect("valid context");

        eval_float_with_context(&formula, &context).expect("valid formula") as i32
    }

    #[test]
    fn party_exp_share_matches_original_integer_math() {
        // Expected values are the original C++ result from
        // Packets::Party_ShareExp (Packets.cpp:8889-8910).
        let cases = [
            (2, 1, 1),
            (2, 3, 1),
            (2, 4, 2),
            (2, 10, 5),
            (2, 900, 450),
            (3, 1, 1),
            (3, 3, 1),
            (3, 4, 1),
            (3, 10, 4),
            (3, 900, 400),
            (4, 1, 1),
            (4, 3, 1),
            (4, 4, 1),
            (4, 10, 3),
            (4, 900, 281),
            (9, 1, 1),
            (9, 3, 1),
            (9, 4, 1),
            (9, 10, 1),
            (9, 900, 111),
        ];

        for (members, exp, expected) in cases {
            assert_eq!(
                party_exp_share(exp, members),
                expected,
                "exp {exp} shared between {members} members"
            );
        }
    }

    #[test]
    fn hit_curve_matches_original() {
        // Expected values are from Game::Combat_CalcHitRate
        // (Gamecontrol.cpp:69-94).
        let cases = [
            ((0.0, 100.0, 0.9), 20.0),
            ((10.0, 100.0, 0.9), 20.0),
            ((55.0, 100.0, 0.9), 35.0),
            ((100.0, 100.0, 0.9), 50.0),
            ((109.0, 100.0, 0.9), 52.0),
            ((191.0, 100.0, 0.9), 80.0),
            ((1000.0, 0.0, 0.9), 80.0),
        ];

        for ((accuracy, evade, factor), expected) in cases {
            assert_eq!(
                hit_curve(accuracy, evade, factor),
                expected,
                "accuracy {accuracy} vs evade {evade}"
            );
        }
    }

    #[test]
    fn armor_pen_matches_original() {
        // Expected values are from Game::Combat_CalcArmorPen
        // (Gamecontrol.cpp:26-50).
        let cases = [
            ((10.0, 100.0, 0.8), 10.0),
            ((50.0, 100.0, 0.8), 25.0),
            ((100.0, 100.0, 0.8), 50.0),
            ((150.0, 100.0, 0.8), 74.0),
            ((200.0, 100.0, 0.8), 90.0),
            ((0.0, 0.0, 0.8), 50.0),
        ];

        for ((avg_damage, armor, factor), expected) in cases {
            assert_eq!(
                armor_pen(avg_damage, armor, factor),
                expected,
                "damage {avg_damage} vs armor {armor}"
            );
        }
    }

    #[test]
    fn damage_matches_original_roll() {
        let formulas = Formulas::default();
        let input = DamageInput {
            min_damage: 10,
            max_damage: 20,
            accuracy: 100,
            target_evade: 100,
            target_armor: 100,
            target_sitting: false,
        };

        // hit_curve(100, 100, 0.9) is 50, so 0.4 hits.
        // armor_pen(15, 100, 0.8) is 10; 10 * 10 * 0.01 + 5 = 6.
        assert_eq!(
            calculate_damage_with_rolls(
                &formulas,
                CombatKind::Physical,
                &input,
                5.0,
                0.4,
                1.0,
                false
            ),
            6
        );

        // Crit is applied after the formula: 6 + 6 / 2 = 9.
        assert_eq!(
            calculate_damage_with_rolls(
                &formulas,
                CombatKind::Physical,
                &input,
                5.0,
                0.4,
                1.0,
                true
            ),
            9
        );

        // A miss deals nothing.
        assert_eq!(
            calculate_damage_with_rolls(
                &formulas,
                CombatKind::Physical,
                &input,
                5.0,
                0.6,
                1.0,
                false
            ),
            0
        );
    }

    #[test]
    fn element_multiplies_before_the_critical_bonus() {
        let formulas = Formulas::default();
        let input = DamageInput {
            min_damage: 10,
            max_damage: 20,
            accuracy: 100,
            target_evade: 100,
            target_armor: 100,
            target_sitting: false,
        };

        // The formula rolls 6. A 1.5 element multiplier makes 9, and the
        // critical bonus is then applied to that: 9 + 9 / 2 = 13.
        assert_eq!(
            calculate_damage_with_rolls(
                &formulas,
                CombatKind::Physical,
                &input,
                5.0,
                0.4,
                1.5,
                false
            ),
            9
        );
        assert_eq!(
            calculate_damage_with_rolls(
                &formulas,
                CombatKind::Physical,
                &input,
                5.0,
                0.4,
                1.5,
                true
            ),
            13
        );

        // The original truncates the multiplied int: 6 * 1.19 = 7.14 -> 7.
        assert_eq!(
            calculate_damage_with_rolls(
                &formulas,
                CombatKind::Physical,
                &input,
                5.0,
                0.4,
                1.19,
                false
            ),
            7
        );
    }

    #[test]
    fn damage_has_a_minimum_of_one() {
        let formulas = Formulas::default();
        let input = DamageInput {
            min_damage: 0,
            max_damage: 0,
            accuracy: 100,
            target_evade: 100,
            target_armor: 0,
            target_sitting: false,
        };

        // armor_pen(0, 0, 0.8) is 50; 50 * 1 * 0.01 + 0 = 0.5, rounded up to 1.
        assert_eq!(
            calculate_damage_with_rolls(
                &formulas,
                CombatKind::Physical,
                &input,
                0.0,
                0.4,
                1.0,
                false
            ),
            1
        );
    }

    #[test]
    fn npc_hit_rate_hits_a_seated_target() {
        let formulas = Formulas::default();
        let input = DamageInput {
            min_damage: 10,
            max_damage: 10,
            accuracy: 0,
            target_evade: 100,
            target_armor: 0,
            target_sitting: true,
        };

        assert_eq!(
            calculate_damage_with_rolls(&formulas, CombatKind::Npc, &input, 0.0, 0.99, 1.0, false),
            9
        );
    }

    #[test]
    fn seeded_rolls_are_deterministic() {
        let formulas = Formulas::default();
        let input = DamageInput {
            min_damage: 10,
            max_damage: 20,
            accuracy: 100,
            target_evade: 100,
            target_armor: 100,
            target_sitting: false,
        };

        let mut rng = Rng::new(1234);
        let first = calculate_damage(
            &formulas,
            CombatKind::Physical,
            &input,
            &mut rng,
            1.0,
            false,
        );
        let mut rng = Rng::new(1234);
        let second = calculate_damage(
            &formulas,
            CombatKind::Physical,
            &input,
            &mut rng,
            1.0,
            false,
        );

        assert_eq!(first, second);
    }
}
