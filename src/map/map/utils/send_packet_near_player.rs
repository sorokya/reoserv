use bytes::Bytes;
use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::net::{PacketAction, PacketFamily},
};

use crate::{map::QUERY_RADIUS, utils::in_range};

use super::super::Map;

impl Map {
    pub fn send_packet_near_player<T>(
        &self,
        player_id: i32,
        action: PacketAction,
        family: PacketFamily,
        packet: &T,
    ) where
        T: EoSerialize,
    {
        let mut writer = EoWriter::new();

        if let Err(e) = packet.serialize(&mut writer) {
            tracing::error!("Failed to serialize packet: {}", e);
            return;
        }

        self.send_buf_near_player(player_id, action, family, writer.to_byte_array());
    }

    pub fn send_buf_near_player(
        &self,
        player_id: i32,
        action: PacketAction,
        family: PacketFamily,
        buf: Bytes,
    ) {
        let target_coords = match self.characters.get(&player_id) {
            Some(target) => target.coords,
            None => return,
        };

        let mut player_ids = Vec::new();
        self.nearby_character_ids(&target_coords, QUERY_RADIUS, &mut player_ids);

        for player in player_ids.iter().filter_map(|other_id| {
            if *other_id == player_id {
                return None;
            }

            let character = self.characters.get(other_id)?;

            if in_range(&character.coords, &target_coords) {
                character.player.as_ref()
            } else {
                None
            }
        }) {
            player.send_buf(action, family, buf.clone());
        }
    }
}
