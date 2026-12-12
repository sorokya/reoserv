use eolib::protocol::net::{PacketAction, PacketFamily, server::RecoverReplyServerPacket};

use super::super::Map;

impl Map {
    pub fn remove_experience(&mut self, player_id: i32, amount: i32) {
        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        // The original only subtracts: no de-level and no floor at zero
        // (Packets.cpp:7089-7095), then sends the experience and karma update.
        character.experience -= amount;

        let player = match character.player {
            Some(ref player) => player,
            None => return,
        };

        player.send(
            PacketAction::Reply,
            PacketFamily::Recover,
            &RecoverReplyServerPacket {
                experience: character.experience,
                karma: character.karma,
                ..Default::default()
            },
        );
    }
}
