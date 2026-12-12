use eolib::protocol::net::{
    PacketAction, PacketFamily,
    server::{RecoverPlayerServerPacket, SitState},
};

use crate::{SETTINGS, world::ONE_SECOND};

use super::super::Map;
use super::super::quest::tick_quest_cooldown;

/// The ghost-walk budget refills to this many steps.
pub const GHOST_WALK_TOKENS: i32 = 2;
/// The ghost-walk budget refills once its counter passes this many seconds.
const GHOST_TOKEN_REFILL_SECONDS: i32 = 12;

/// Advances the once-a-second ghost counter; true (and the counter restarts) once it
/// passes 12, i.e. every 13 seconds as in the original.
fn ghost_refill_due(ticks: &mut i32) -> bool {
    *ticks += 1;
    if *ticks > GHOST_TOKEN_REFILL_SECONDS {
        *ticks = 0;
        true
    } else {
        false
    }
}

/// Advances a recovery counter by a second's worth of world ticks; true (and the counter
/// restarts) once `recover_rate` world ticks have passed. A rate of 0 or less never recovers.
fn recovery_due(ticks: &mut i32, recover_rate: i32) -> bool {
    if recover_rate <= 0 {
        return false;
    }

    *ticks += ONE_SECOND;
    if *ticks >= recover_rate {
        *ticks = 0;
        true
    } else {
        false
    }
}

impl Map {
    /// The original's once-a-second pass over each player's own counters
    /// (Packets.cpp Game_Tick): the ghost-walk budget refills every 13 seconds and
    /// HP/TP recover every `recover_rate` world ticks, both counted per player.
    pub fn timed_player_counters(&mut self) {
        let recover_rate = SETTINGS.load().world.recover_rate;

        tick_quest_cooldown(&mut self.quest_cooldown);

        for character in self.characters.values_mut() {
            if ghost_refill_due(&mut character.ghost_token_ticks) {
                character.ghost_walk_tokens = GHOST_WALK_TOKENS;
            }

            if !recovery_due(&mut character.recover_ticks, recover_rate) {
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
    use super::{ghost_refill_due, recovery_due};

    #[test]
    fn ghost_tokens_refill_on_the_thirteenth_second() {
        let mut ticks = 0;
        for _ in 0..12 {
            assert!(!ghost_refill_due(&mut ticks));
        }
        assert!(ghost_refill_due(&mut ticks));
        assert_eq!(ticks, 0);
    }

    #[test]
    fn the_default_recovery_comes_every_61_seconds() {
        let mut ticks = 0;
        for _ in 0..60 {
            assert!(!recovery_due(&mut ticks, 488));
        }
        assert!(recovery_due(&mut ticks, 488));
        assert_eq!(ticks, 0);
    }

    #[test]
    fn a_zero_rate_never_recovers() {
        let mut ticks = 0;
        assert!(!recovery_due(&mut ticks, 0));
        assert_eq!(ticks, 0);
    }
}
