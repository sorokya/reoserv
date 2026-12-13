use eolib::{
    data::{EoReader, EoSerialize},
    protocol::net::{
        PacketAction,
        client::{
            SpellRequestClientPacket, SpellTargetGroupClientPacket, SpellTargetOtherClientPacket,
            SpellTargetSelfClientPacket, SpellTargetType,
        },
    },
};

use crate::{SPELL_DB, character::SpellTarget};

use super::super::Player;

impl Player {
    fn spell_request(&mut self, reader: EoReader) {
        if let Some(map) = &self.map {
            let request = match SpellRequestClientPacket::deserialize(&reader) {
                Ok(request) => request,
                Err(e) => {
                    tracing::error!("Error deserializing SpellRequestClientPacket {}", e);
                    return;
                }
            };

            if request.spell_id <= 0 {
                return;
            }

            let spell_db = SPELL_DB.load();
            let spell = match spell_db.skills.get(request.spell_id as usize - 1) {
                Some(spell) => spell,
                None => return,
            };

            self.timestamp = request.timestamp;
            self.spell_id = Some(request.spell_id);
            // The original waits 30 client ticks (hundredths of a second) per
            // unit of cast time before accepting the cast.
            self.spell_expected_timestamp = Some(spell.cast_time * 30 + request.timestamp - 1);

            map.start_spell_chant(self.id, request.spell_id);
        }
    }

    fn spell_target_self(&mut self, reader: EoReader) {
        let target_self = match SpellTargetSelfClientPacket::deserialize(&reader) {
            Ok(packet) => packet,
            Err(e) => {
                tracing::error!("Error deserializing SpellTargetSelfClientPacket {}", e);
                return;
            }
        };

        match self.spell_id {
            Some(spell_id) => {
                if spell_id != target_self.spell_id {
                    return;
                }
            }
            None => return,
        }

        if !self.check_timestamp(target_self.timestamp) {
            return;
        }

        self.timestamp = target_self.timestamp;
        self.spell_id = None;
        self.spell_expected_timestamp = None;

        if let Some(map) = &self.map {
            map.cast_spell(self.id, target_self.spell_id, SpellTarget::Player);
        }
    }

    fn spell_target_other(&mut self, reader: EoReader) {
        let target_other = match SpellTargetOtherClientPacket::deserialize(&reader) {
            Ok(target_other) => target_other,
            Err(e) => {
                tracing::error!("Error deserializing SpellTargetOtherClientPacket {}", e);
                return;
            }
        };

        match self.spell_id {
            Some(spell_id) => {
                if spell_id != target_other.spell_id {
                    return;
                }
            }
            None => return,
        }

        if !self.check_timestamp(target_other.timestamp) {
            return;
        }

        self.timestamp = target_other.timestamp;
        self.spell_id = None;
        self.spell_expected_timestamp = None;

        if let Some(map) = &self.map {
            match target_other.target_type {
                SpellTargetType::Player => map.cast_spell(
                    self.id,
                    target_other.spell_id,
                    SpellTarget::OtherPlayer(target_other.victim_id),
                ),
                SpellTargetType::Npc => map.cast_spell(
                    self.id,
                    target_other.spell_id,
                    SpellTarget::Npc(target_other.victim_id),
                ),
                _ => {}
            }
        }
    }

    fn spell_target_group(&mut self, reader: EoReader) {
        let target_group = match SpellTargetGroupClientPacket::deserialize(&reader) {
            Ok(target_other) => target_other,
            Err(e) => {
                tracing::error!("Error deserializing SpellTargetGroupClientPacket {}", e);
                return;
            }
        };

        match self.spell_id {
            Some(spell_id) => {
                if spell_id != target_group.spell_id {
                    return;
                }
            }
            None => return,
        }

        if !self.check_timestamp(target_group.timestamp) {
            return;
        }

        self.timestamp = target_group.timestamp;
        self.spell_id = None;
        self.spell_expected_timestamp = None;

        if let Some(map) = &self.map {
            map.cast_spell(self.id, target_group.spell_id, SpellTarget::Group);
        }
    }

    fn check_timestamp(&self, timestamp: i32) -> bool {
        match self.spell_expected_timestamp {
            Some(expected) => cast_window_allows(timestamp, expected),
            None => false,
        }
    }

    pub fn handle_spell(&mut self, action: PacketAction, reader: EoReader) {
        match action {
            PacketAction::Request => self.spell_request(reader),
            PacketAction::TargetSelf => self.spell_target_self(reader),
            PacketAction::TargetOther => self.spell_target_other(reader),
            PacketAction::TargetGroup => self.spell_target_group(reader),
            _ => tracing::error!("Unhandled packet Spell_{:?}", action),
        }
    }
}

// The original refuses a cast only while it is too early; a late cast is
// accepted. A target tick that wrapped past midnight is also accepted when the
// expected tick was near the end of the day.
const CLIENT_TICK_WRAP_MIN: i32 = 8_638_000;
const CLIENT_TICK_WRAP_MAX: i32 = 1_000;

fn cast_window_allows(target_tick: i32, expected_tick: i32) -> bool {
    target_tick >= expected_tick
        || (target_tick <= CLIENT_TICK_WRAP_MAX && expected_tick >= CLIENT_TICK_WRAP_MIN)
}

#[cfg(test)]
mod tests {
    use super::cast_window_allows;

    #[test]
    fn cast_at_or_after_expected_tick_is_allowed() {
        assert!(cast_window_allows(1000, 1000));
        assert!(cast_window_allows(5000, 1000));
        // Late casts are not refused by the original.
        assert!(cast_window_allows(8000, 1000));
    }

    #[test]
    fn cast_before_expected_tick_is_refused() {
        assert!(!cast_window_allows(999, 1000));
        assert!(!cast_window_allows(0, 1000));
    }

    #[test]
    fn cast_across_midnight_is_allowed() {
        assert!(cast_window_allows(100, 8_639_000));
        assert!(cast_window_allows(1000, 8_638_000));
    }

    #[test]
    fn cast_is_only_excused_across_midnight_when_both_edges_match() {
        // The target wrapped, but the expected tick was not near midnight.
        assert!(!cast_window_allows(100, 8_637_999));
        // The expected tick is near midnight, but the target did not wrap.
        assert!(!cast_window_allows(1001, 8_639_000));
    }
}
