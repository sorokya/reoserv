use chrono::Timelike;

use crate::{SETTINGS, world::ONE_SECOND};

use super::World;

impl World {
    pub async fn tick(&mut self) {
        // The original clears the day's kill counts just before midnight, by the
        // wall clock, then waits for the flag to fall again after midnight.
        let reset_kill_counters = if SETTINGS.load().world.max_kills > 0 {
            let now = chrono::Local::now();
            let time_ms = i64::from(now.num_seconds_from_midnight()) * 1000
                + i64::from(now.nanosecond() / 1_000_000);
            kill_counters_due(&mut self.kill_counters_cleared, time_ms)
        } else {
            false
        };

        if reset_kill_counters && let Ok(mut counters) = self.kill_counters.write() {
            counters.clear();
        }

        let maps = match self.maps {
            Some(ref maps) => maps.values(),
            None => return,
        };

        if SETTINGS.load().auto_pickup.enabled {
            self.auto_pickup_ticks += 1;
        }

        self.second_ticks += 1;
        self.npc_act_ticks += 1;
        self.item_spawn_ticks += 1;
        self.npc_recover_ticks += 1;
        self.quake_ticks += 1;
        self.spike_ticks += 1;
        self.drain_ticks += 1;

        if self.second_ticks >= ONE_SECOND {
            for entry in self.players.values() {
                entry.handle.tick();
            }
        }

        for map in maps {
            if self.npc_act_ticks >= SETTINGS.load().npcs.act_rate {
                map.act_npcs();
            }

            if self.auto_pickup_ticks >= SETTINGS.load().auto_pickup.rate
                && SETTINGS.load().auto_pickup.enabled
            {
                map.timed_auto_pickup();
            }

            if self.second_ticks >= ONE_SECOND {
                map.spawn_npcs();
                map.timed_warp_suck();
                map.timed_door_close();
                map.timed_wedding();
                map.timed_evacuate();
                map.timed_arena();
                if SETTINGS.load().jukebox.track_timer > 0 {
                    map.jukebox_timer();
                }
                map.timed_drop_protection();
                map.timed_cleanup();
                map.timed_usage();
                map.timed_profile_sync();
                // Each player's own counters, as the original's once-a-second pass.
                map.timed_player_counters();
            }

            if self.item_spawn_ticks >= SETTINGS.load().world.chest_spawn_rate {
                map.spawn_items();
            }

            if self.npc_recover_ticks >= SETTINGS.load().world.npc_recover_rate {
                map.recover_npcs();
            }

            if self.quake_ticks >= SETTINGS.load().world.quake_rate {
                map.timed_quake();
            }

            if self.spike_ticks >= SETTINGS.load().world.spike_rate {
                map.timed_spikes();
            }

            if self.drain_ticks >= SETTINGS.load().world.drain_rate {
                map.timed_drain();
            }
        }

        if self.second_ticks >= ONE_SECOND {
            self.second_ticks = 0;
        }

        if self.auto_pickup_ticks >= SETTINGS.load().auto_pickup.rate
            && SETTINGS.load().auto_pickup.enabled
        {
            self.auto_pickup_ticks = 0;
        }

        if self.npc_act_ticks >= SETTINGS.load().npcs.act_rate {
            self.npc_act_ticks = 0;
        }

        if self.item_spawn_ticks >= SETTINGS.load().world.chest_spawn_rate {
            self.item_spawn_ticks = 0;
        }

        if self.npc_recover_ticks >= SETTINGS.load().world.npc_recover_rate {
            self.npc_recover_ticks = 0;
        }

        if self.quake_ticks >= SETTINGS.load().world.quake_rate {
            self.quake_ticks = 0;
        }

        if self.spike_ticks >= SETTINGS.load().world.spike_rate {
            self.spike_ticks = 0;
        }

        if self.drain_ticks >= SETTINGS.load().world.drain_rate {
            self.drain_ticks = 0;
        }
    }
}

/// The original's midnight check (`Packets::Game_Tick`): true once, just before
/// midnight, and not again until the flag falls after midnight.
pub(crate) fn kill_counters_due(cleared: &mut bool, time_ms: i64) -> bool {
    let stamp = time_ms / 10 + 100;

    if !*cleared {
        if stamp > 8_620_000 {
            *cleared = true;
            return true;
        }
    } else if stamp < 100_000 {
        *cleared = false;
    }

    false
}

#[cfg(test)]
mod tests {
    use super::kill_counters_due;

    // stamp = time_ms / 10 + 100, so the original's "stamp > 8620000" first
    // holds at 86,199,010 ms (23:56:39.010).
    const CLEARS_AT: i64 = 86_199_010;
    // "stamp < 100000" first holds at 998,999 ms after midnight (00:16:38.999).
    const FLAG_FALLS_AT: i64 = 998_999;
    const EXACTLY_AT_FALL_BOUNDARY: i64 = 999_000;

    #[test]
    fn clears_once_before_midnight() {
        let mut cleared = false;

        assert!(!kill_counters_due(&mut cleared, CLEARS_AT - 10));
        assert!(!cleared);

        assert!(kill_counters_due(&mut cleared, CLEARS_AT));
        assert!(cleared);

        // It does not clear again on a later tick.
        assert!(!kill_counters_due(&mut cleared, CLEARS_AT + 1_000));
        assert!(cleared);
    }

    #[test]
    fn the_flag_falls_after_midnight() {
        let mut cleared = true;

        assert!(!kill_counters_due(&mut cleared, EXACTLY_AT_FALL_BOUNDARY));
        assert!(cleared);

        assert!(!kill_counters_due(&mut cleared, FLAG_FALLS_AT));
        assert!(!cleared);
    }
}
