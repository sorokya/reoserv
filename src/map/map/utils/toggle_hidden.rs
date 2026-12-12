use eolib::protocol::{
    AdminLevel,
    net::{
        PacketAction, PacketFamily,
        server::{
            AdminInteractAgreeServerPacket, AdminInteractRemoveServerPacket, NearbyInfo,
            PlayersAgreeServerPacket,
        },
    },
};

use crate::world::PlayerProfile;

use super::super::Map;

impl Map {
    pub fn toggle_hidden(&mut self, player_id: i32) {
        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        if i32::from(character.admin_level) < i32::from(AdminLevel::Guardian) {
            return;
        }

        if character.hidden {
            character.hidden = false;

            let character = match self.characters.get(&player_id) {
                Some(character) => character,
                None => return,
            };

            self.send_packet_near(
                &character.coords,
                PacketAction::Agree,
                PacketFamily::Players,
                PlayersAgreeServerPacket {
                    nearby: NearbyInfo {
                        characters: vec![character.to_map_info()],
                        ..Default::default()
                    },
                },
            );

            self.send_packet_near(
                &character.coords,
                PacketAction::Agree,
                PacketFamily::AdminInteract,
                AdminInteractAgreeServerPacket { player_id },
            );
        } else {
            character.hidden = true;

            let character = match self.characters.get(&player_id) {
                Some(character) => character,
                None => return,
            };

            self.send_packet_near(
                &character.coords,
                PacketAction::Remove,
                PacketFamily::AdminInteract,
                AdminInteractRemoveServerPacket { player_id },
            );
        }

        // The original sets hide_online with hidden; publish it at once so the
        // online lists and whispers see the change without waiting for the sync.
        if let Some(character) = self.characters.get(&player_id) {
            let profile = PlayerProfile::from_character(character, self.id);
            self.profile_cache.insert(player_id, profile.clone());
            self.world.update_player_profile(player_id, profile);
        }
    }
}
