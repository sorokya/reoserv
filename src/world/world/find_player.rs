use eolib::protocol::net::{
    PacketAction, PacketFamily,
    server::{PlayersNet242ServerPacket, PlayersPingServerPacket},
};

use super::World;

impl World {
    pub fn find_player(&self, player_id: i32, name: String) {
        let player = match self.players.get(&player_id) {
            Some(entry) => &entry.handle,
            None => return,
        };

        if self.players.has_character(&name) {
            player.send(
                PacketAction::Net242,
                PacketFamily::Players,
                &PlayersNet242ServerPacket { name },
            );
        } else {
            player.send(
                PacketAction::Ping,
                PacketFamily::Players,
                &PlayersPingServerPacket { name },
            );
        }
    }
}
