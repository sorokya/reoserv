use eolib::protocol::net::{PacketAction, PacketFamily};

use crate::deep::{AdminInteractAddServerPacket, DialogLine};

use super::super::World;

impl World {
    /// Sends a drop lookup dialog to the player with the given player id.
    ///
    /// The world already holds a handle for every online player, so the player actor no longer
    /// has to ask the map for a full character clone just to reply to itself.
    pub fn send_admin_interact_lines(&self, player_id: i32, lines: Vec<DialogLine>) {
        let entry = match self.players.get(&player_id) {
            Some(entry) => entry,
            None => return,
        };

        entry.handle.send(
            PacketAction::Add,
            PacketFamily::AdminInteract,
            &AdminInteractAddServerPacket { lines },
        );
    }
}
