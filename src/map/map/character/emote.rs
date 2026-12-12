use eolib::protocol::{
    Emote,
    net::{PacketAction, PacketFamily, server::EmotePlayerServerPacket},
};

use super::super::Map;

impl Map {
    pub fn emote(&self, player_id: i32, emote: Emote) {
        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        if character.hidden || !is_allowed_emote(emote) {
            return;
        }

        self.send_packet_near_player(
            player_id,
            PacketAction::Player,
            PacketFamily::Emote,
            &EmotePlayerServerPacket { player_id, emote },
        );
    }

    pub fn emote_include_player(&self, player_id: i32, emote: Emote) {
        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        if character.hidden {
            return;
        }

        self.send_packet_near(
            &character.coords,
            PacketAction::Player,
            PacketFamily::Emote,
            EmotePlayerServerPacket { player_id, emote },
        );
    }
}

// The original broadcasts emotes 1 to 10 and 14 only.
fn is_allowed_emote(emote: Emote) -> bool {
    let id = i32::from(emote);

    id <= 10 || id == 14
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_original_emote_ids_are_allowed() {
        for id in 0..=10 {
            assert!(is_allowed_emote(Emote::from(id)));
        }

        // 11 (drunk), 12 (trade) and 13 (level up) are not accepted
        for id in 11..=13 {
            assert!(!is_allowed_emote(Emote::from(id)));
        }

        assert!(is_allowed_emote(Emote::from(14)));
        assert!(!is_allowed_emote(Emote::from(15)));
    }
}
