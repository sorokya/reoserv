use eolib::protocol::net::{
    PacketAction, PacketFamily,
    server::{NearbyInfo, PlayersAgreeServerPacket, WarpEffect},
};
use tokio::sync::oneshot;

use crate::{
    NPC_DB, SETTINGS,
    character::Character,
    deep::{BossPingServerPacket, FAMILY_BOSS},
    utils::in_client_range,
    world::PlayerProfile,
};

use super::super::Map;

impl Map {
    pub fn enter(
        &mut self,
        new_character: Box<Character>,
        warp_animation: Option<WarpEffect>,
        respond_to: oneshot::Sender<()>,
    ) {
        if SETTINGS.load().map.send_hidden_players || !new_character.hidden {
            let mut character_map_info = new_character.to_map_info();
            character_map_info.warp_effect = warp_animation;

            let packet = PlayersAgreeServerPacket {
                nearby: NearbyInfo {
                    characters: vec![character_map_info],
                    ..Default::default()
                },
            };

            self.send_packet_near(
                &new_character.coords,
                PacketAction::Agree,
                PacketFamily::Players,
                packet,
            );
        }

        let mut character = *new_character;

        character.entered_map();

        if character.is_deep
            && let Some(player) = &character.player
        {
            for npc in self.npcs.iter().filter(|npc| {
                let npc_db = NPC_DB.load();
                let npc_data = match npc_db.npcs.get(npc.id as usize - 1) {
                    Some(npc) => npc,
                    None => return false,
                };

                npc.alive && npc_data.boss && in_client_range(&character.coords, &npc.coords)
            }) {
                player.send(
                    PacketAction::Ping,
                    PacketFamily::Unrecognized(FAMILY_BOSS),
                    &BossPingServerPacket {
                        npc_index: npc.index,
                        npc_id: npc.id,
                        hp: npc.hp,
                        hp_percentage: npc.get_hp_percentage(),
                        killed: false,
                    },
                );
            }
        }

        let player_id = character.player_id.unwrap();
        let profile = PlayerProfile::from_character(&character, self.id);

        self.insert_character(player_id, character);
        self.profile_cache.insert(player_id, profile.clone());
        self.world.update_player_profile(player_id, profile);

        let _ = respond_to.send(());
    }
}
