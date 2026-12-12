use chrono::Utc;

use crate::{SETTINGS, player::ClientState};

use super::Player;

impl Player {
    #[tracing::instrument(name = "player_tick", skip_all, level = "debug")]
    pub async fn tick(&mut self) {
        {
            // The original refills these with the player's once-a-minute recovery.
            let settings = SETTINGS.load();
            self.local_chat_budget
                .tick(settings.chat.local_budget, settings.chat.budget_window);
            self.global_chat_budget
                .tick(settings.chat.global_budget, settings.chat.budget_window);
            self.drop_budget.tick(
                settings.ground_items.drop_budget,
                settings.ground_items.budget_window,
            );
        }

        self.ping_ticks += 1;

        if self.ping_ticks >= SETTINGS.load().server.ping_rate {
            self.ping().await;
            self.ping_ticks = 0;
        }

        if self.state == ClientState::Uninitialized {
            let time_since_connection = Utc::now() - self.connected_at;
            if time_since_connection.num_seconds() > SETTINGS.load().server.hangup_delay.into() {
                self.close(format!(
                    "Failed to start handshake in {} seconds",
                    SETTINGS.load().server.hangup_delay
                ))
                .await;
            }
        }

        self.bus.log.clean_old_entries();
    }
}
