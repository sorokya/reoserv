use eolib::protocol::net::{
    PacketAction, PacketFamily,
    server::{PlayersNet242ServerPacket, PlayersPingServerPacket},
};

use crate::SETTINGS;

use super::World;

impl World {
    pub fn find_player(&self, player_id: i32, name: String) {
        let player = match self.players.get(&player_id) {
            Some(entry) => &entry.handle,
            None => return,
        };

        let hidden = self
            .players
            .player_id_by_name(&name)
            .and_then(|player_id| self.players.get(&player_id))
            .and_then(|entry| entry.profile.as_ref())
            .is_some_and(|profile| SETTINGS.load().admin.hides_online(profile.hidden));

        if self.players.has_character(&name) && !hidden {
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
