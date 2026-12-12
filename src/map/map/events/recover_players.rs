use std::time::{Duration, Instant};

use eolib::protocol::net::{
    PacketAction, PacketFamily,
    server::{RecoverPlayerServerPacket, SitState},
};

use crate::SETTINGS;

use super::super::Map;

fn recovery_interval_ms(recover_rate: i32, tick_rate: i32) -> u64 {
    recover_rate.max(0) as u64 * tick_rate.max(0) as u64
}

fn recovery_interval() -> Duration {
    let settings = SETTINGS.load();
    Duration::from_millis(recovery_interval_ms(
        settings.world.recover_rate,
        settings.world.tick_rate,
    ))
}

fn recovery_due(now: Instant, next_recover_at: Option<Instant>) -> bool {
    next_recover_at.is_none_or(|next| now >= next)
}

impl Map {
    pub fn recover_players(&mut self) {
        let now = Instant::now();
        let interval = recovery_interval();

        for character in self.characters.values_mut() {
            if !recovery_due(now, character.next_recover_at) {
                continue;
            }

            let divisor = match character.sit_state {
                SitState::Floor => 5,
                _ => 10,
            };

            let original_hp = character.hp;
            if character.hp < character.max_hp {
                character.hp += (character.max_hp / divisor) + 1;

                if character.hp > character.max_hp {
                    character.hp = character.max_hp;
                }
            }

            if character.tp < character.max_tp {
                character.tp += (character.max_tp / divisor) + 1;

                if character.tp > character.max_tp {
                    character.tp = character.max_tp;
                }
            }

            character.next_recover_at = Some(now + interval);

            if let Some(player) = character.player.as_ref() {
                player.send(
                    PacketAction::Player,
                    PacketFamily::Recover,
                    &RecoverPlayerServerPacket {
                        hp: character.hp,
                        tp: character.tp,
                    },
                );

                if original_hp != character.hp {
                    player.update_party_hp(character.get_hp_percentage());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{recovery_due, recovery_interval_ms};

    #[test]
    fn recovery_is_due_only_at_or_after_the_next_time() {
        let now = Instant::now();
        assert!(!recovery_due(now, Some(now + Duration::from_secs(1))));
        assert!(recovery_due(now, Some(now)));
        assert!(recovery_due(now, Some(now - Duration::from_secs(1))));
        assert!(recovery_due(now, None));
    }

    #[test]
    fn the_default_recovery_interval_is_the_original_minute() {
        assert_eq!(recovery_interval_ms(488, 125), 61_000);
    }
}
