use eolib::{
    packet::{generate_sequence_start, get_ping_sequence_bytes},
    protocol::net::{PacketAction, PacketFamily, server::ConnectionPlayerServerPacket},
};

use crate::player::ClientState;

use super::Player;

impl Player {
    pub async fn ping(&mut self) {
        if self.state == ClientState::Uninitialized {
            return;
        }

        if ping_timed_out(self.bus.missed_pings) {
            self.close(format!(
                "player {} connection closed: ping timeout",
                self.id
            ))
            .await;
        } else {
            self.bus.upcoming_sequence_start = generate_sequence_start();
            let sequence_bytes = get_ping_sequence_bytes(self.bus.upcoming_sequence_start);

            self.bus.missed_pings += 1;
            let _ = self
                .bus
                .send(
                    PacketAction::Player,
                    PacketFamily::Connection,
                    ConnectionPlayerServerPacket {
                        seq1: sequence_bytes[0],
                        seq2: sequence_bytes[1],
                    },
                )
                .await;
        }
    }
}

// The original removes a player only after two pings have gone unanswered.
fn ping_timed_out(missed_pings: i32) -> bool {
    missed_pings > 1
}

#[cfg(test)]
mod tests {
    use super::ping_timed_out;

    #[test]
    fn a_player_is_dropped_after_two_unanswered_pings() {
        assert!(!ping_timed_out(0));
        assert!(!ping_timed_out(1));
        assert!(ping_timed_out(2));
    }
}
