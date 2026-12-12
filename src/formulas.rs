use config::{Config, ConfigError, File};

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
    "if(target_sitting, 1.0, min(0.8, max(0.5, if(accuracy + target_evade == 0.0, 0.5, accuracy / (target_evade * 2.0)))))".to_string()
}
fn default_formulas_damage() -> String {
    "if(critical, 1.5, 1.0) * max(1, if(damage >= target_armor * 2.0, damage, damage * math::pow((damage / (target_armor * 2.0), 2.0))))".to_string()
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
}
