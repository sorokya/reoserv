//! Elemental damage, ported from the original server's
//! `Game::Combat_CalcElementMult` and `Game::Combat_ElementScore`
//! (`.verity/src/game/Gamecontrol.cpp:92-117`).

use eolib::protocol::r#pub::Element;

/// The original's `ELEMENT_COUNT`. Resistance arrays are 1-based for elements,
/// so slot 0 is unused.
pub const ELEMENT_COUNT: usize = 7;

/// The original's `Game::Combat_ElementScore` (Gamecontrol.cpp:108-117).
///
/// The attack power and the target value are each capped at 100, then the
/// result is integer arithmetic with a minimum of 15.
pub fn element_score(atk_power: i32, target_value: i32) -> i32 {
    let atk_power = atk_power.min(100);
    let target_value = target_value.min(100);
    let score = (atk_power + atk_power + target_value) / 3;
    score / 3 + 15
}

/// The original's `Game::Combat_CalcElementMult` (Gamecontrol.cpp:92-106).
///
/// `element_power` is the original's `element.y` and `atk_power` and
/// `target_value` are the resistance slots passed to it. Dark is the odd
/// element that adds a flat bonus rather than using `element_score`.
pub fn element_mult(
    element_kind: i32,
    element_power: i32,
    atk_power: i32,
    target_value: i32,
) -> f64 {
    let mut result = 1.0;
    if element_kind > 0 {
        if element_kind == 2 {
            result = (atk_power + element_power / 10 + 8) as f64;
        } else if target_value > 0 {
            result = element_score(element_power + atk_power, target_value) as f64;
        }
    }
    if result > 1.0 {
        result = result / 100.0 + 1.0;
    }
    result
}

/// The `element_resistances` slot that holds an element's own power.
pub fn attack_slot(element_kind: i32) -> Option<usize> {
    match element_kind {
        1..=6 => Some(element_kind as usize),
        _ => None,
    }
}

/// The `element_resistances` slot an element is checked against.
///
/// This is the exact per-element mapping used in every original call site:
/// light/dark, earth/fire, wind/earth, water/wind and fire/water.
pub fn defense_slot(element_kind: i32) -> Option<usize> {
    match element_kind {
        1 => Some(2), // light -> dark
        2 => Some(1), // dark -> light
        3 => Some(6), // earth -> fire
        4 => Some(3), // wind -> earth
        5 => Some(4), // water -> wind
        6 => Some(5), // fire -> water
        _ => None,
    }
}

/// The value the original stores in `element_weakness_damage_table[slot]`.
///
/// The table is zeroed and only its `element_weakness` slot is filled
/// (Mapcontrol.cpp:940-943).
pub fn npc_weakness_damage(weakness: Element, weakness_damage: i32, slot: usize) -> i32 {
    let weakness_kind = i32::from(weakness);
    if weakness_kind > 0
        && (weakness_kind as usize) < ELEMENT_COUNT
        && slot == weakness_kind as usize
    {
        weakness_damage
    } else {
        0
    }
}

fn multiplier_for(
    element: Element,
    element_power: i32,
    attacker_resistances: &[i32; ELEMENT_COUNT],
    target_slot_value: impl Fn(usize) -> i32,
) -> f64 {
    let element_kind = i32::from(element);
    let (attack, defense) = match (attack_slot(element_kind), defense_slot(element_kind)) {
        (Some(attack), Some(defense)) => (attack, defense),
        _ => return 1.0,
    };

    element_mult(
        element_kind,
        element_power,
        attacker_resistances[attack],
        target_slot_value(defense),
    )
}

/// A player weapon hit against another player (Packets.cpp:9185-9205).
///
/// The original zeroes the weapon's `element_damage` before this call.
pub fn weapon_mult_vs_player(
    element: Element,
    attacker_resistances: &[i32; ELEMENT_COUNT],
    target_resistances: &[i32; ELEMENT_COUNT],
) -> f64 {
    multiplier_for(element, 0, attacker_resistances, |slot| {
        target_resistances[slot]
    })
}

/// A player weapon hit against an npc (Packets.cpp:9318-9345).
///
/// The original zeroes the weapon's `element_damage` before this call.
pub fn weapon_mult_vs_npc(
    element: Element,
    attacker_resistances: &[i32; ELEMENT_COUNT],
    weakness: Element,
    weakness_damage: i32,
) -> f64 {
    multiplier_for(element, 0, attacker_resistances, |slot| {
        npc_weakness_damage(weakness, weakness_damage, slot)
    })
}

/// A spell against another player (Packets.cpp:9660-9683).
pub fn spell_mult_vs_player(
    element: Element,
    element_power: i32,
    caster_resistances: &[i32; ELEMENT_COUNT],
    target_resistances: &[i32; ELEMENT_COUNT],
) -> f64 {
    multiplier_for(element, element_power, caster_resistances, |slot| {
        target_resistances[slot]
    })
}

/// A spell against an npc (Packets.cpp:9778-9803).
pub fn spell_mult_vs_npc(
    element: Element,
    element_power: i32,
    caster_resistances: &[i32; ELEMENT_COUNT],
    weakness: Element,
    weakness_damage: i32,
) -> f64 {
    multiplier_for(element, element_power, caster_resistances, |slot| {
        npc_weakness_damage(weakness, weakness_damage, slot)
    })
}

/// An npc hitting a player (Npccontrol.cpp:425-449).
///
/// The original builds an element with `y = 0` and passes the npc's weakness
/// damage from the table's own slot.
pub fn npc_mult_vs_player(
    weakness: Element,
    weakness_damage: i32,
    target_resistances: &[i32; ELEMENT_COUNT],
) -> f64 {
    let element_kind = i32::from(weakness);
    let defense = match defense_slot(element_kind) {
        Some(defense) => defense,
        None => return 1.0,
    };

    element_mult(
        element_kind,
        0,
        npc_weakness_damage(weakness, weakness_damage, element_kind as usize),
        target_resistances[defense],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn element_score_matches_original_integer_math() {
        // Expected values are from Game::Combat_ElementScore
        // (Gamecontrol.cpp:108-117). Each input is capped at 100.
        let cases = [
            ((0, 0), 15),
            ((30, 60), 28),
            ((100, 100), 48),
            ((150, 200), 48),
            ((60, 30), 31),
        ];

        for ((atk_power, target_value), expected) in cases {
            assert_eq!(
                element_score(atk_power, target_value),
                expected,
                "attack {atk_power} against {target_value}"
            );
        }
    }

    #[test]
    fn element_mult_matches_original() {
        // Expected values are from Game::Combat_CalcElementMult
        // (Gamecontrol.cpp:92-106).
        let cases = [
            // No element adds nothing.
            ((0, 100, 100, 100), 1.0),
            // A missing target value leaves a non-dark element at 1.0.
            ((1, 0, 100, 0), 1.0),
            // Earth, power 0, attack 10 vs target 20: score(10, 20) is 19.
            ((3, 0, 10, 20), 1.19),
            // Light, power 25, attack 5 vs target 99: score(30, 99) is 32.
            ((1, 25, 5, 99), 1.32),
            // Dark adds 8 plus a tenth of its power instead.
            ((2, 0, 5, 0), 1.13),
            ((2, 15, 5, 0), 1.14),
        ];

        for ((kind, power, atk_power, target_value), expected) in cases {
            let actual = element_mult(kind, power, atk_power, target_value);
            assert!(
                (actual - expected).abs() < 1e-9,
                "element {kind} power {power} attack {atk_power} target {target_value}: {actual} != {expected}"
            );
        }
    }

    #[test]
    fn resistance_slots_match_original_per_element_mapping() {
        let cases = [
            (1, 1, 2),
            (2, 2, 1),
            (3, 3, 6),
            (4, 4, 3),
            (5, 5, 4),
            (6, 6, 5),
        ];

        for (kind, attack, defense) in cases {
            assert_eq!(attack_slot(kind), Some(attack));
            assert_eq!(defense_slot(kind), Some(defense));
        }

        assert_eq!(attack_slot(0), None);
        assert_eq!(attack_slot(7), None);
        assert_eq!(defense_slot(0), None);
        assert_eq!(defense_slot(7), None);
    }

    #[test]
    fn weapon_helpers_use_the_original_attack_and_defense_slots() {
        let attacker = [0, 1, 2, 3, 4, 5, 6];
        let target = [0, 10, 20, 30, 40, 50, 60];
        let cases = [
            (Element::Light, 1.17),
            (Element::Dark, 1.10),
            (Element::Earth, 1.22),
            (Element::Wind, 1.19),
            (Element::Water, 1.20),
            (Element::Fire, 1.21),
        ];

        for (element, expected) in cases {
            let actual = weapon_mult_vs_player(element, &attacker, &target);
            assert!(
                (actual - expected).abs() < 1e-9,
                "{element:?}: {actual} != {expected}"
            );
        }

        // Earth checks the npc weakness table's fire slot, where this npc's
        // weakness damage is stored.
        assert!(
            (weapon_mult_vs_npc(Element::Earth, &attacker, Element::Fire, 100) - 1.26).abs() < 1e-9
        );
        // Fire checks the water slot, which this npc leaves at zero.
        assert_eq!(
            weapon_mult_vs_npc(Element::Fire, &attacker, Element::Fire, 100),
            1.0
        );
    }

    #[test]
    fn npc_attack_uses_its_weakness_damage_against_the_opposing_slot() {
        // Light weakness, damage 10, against the target's dark slot (20):
        // element_score(10, 20) is 19.
        let target = [0, 0, 20, 0, 0, 0, 0];
        assert!((npc_mult_vs_player(Element::Light, 10, &target) - 1.19).abs() < 1e-9);

        // Dark uses its flat bonus: 10 + 8 = 18.
        let target = [0, 20, 0, 0, 0, 0, 0];
        assert!((npc_mult_vs_player(Element::Dark, 10, &target) - 1.18).abs() < 1e-9);
    }

    #[test]
    fn npc_weakness_table_only_fills_the_weakness_slot() {
        assert_eq!(npc_weakness_damage(Element::Fire, 42, 6), 42);
        assert_eq!(npc_weakness_damage(Element::Fire, 42, 5), 0);
        assert_eq!(npc_weakness_damage(Element::None, 42, 0), 0);
    }
}
