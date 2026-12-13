use bytes::Bytes;
use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::{
        Coords,
        net::{PacketAction, PacketFamily},
    },
};

use crate::{map::QUERY_RADIUS, utils::in_range};

use super::super::Map;

impl Map {
    pub fn send_packet_near_exclude_player<T>(
        &self,
        coords: &Coords,
        exclude_player_id: i32,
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

        let buf = writer.to_byte_array();
        self.send_buf_near_exclude_player(coords, exclude_player_id, action, family, buf);
    }

    pub fn send_buf_near_exclude_player(
        &self,
        coords: &Coords,
        exclude_player_id: i32,
        action: PacketAction,
        family: PacketFamily,
        buf: Bytes,
    ) {
        let mut player_ids = Vec::new();
        self.nearby_character_ids(coords, QUERY_RADIUS, &mut player_ids);

        for player in player_ids.iter().filter_map(|player_id| {
            if *player_id == exclude_player_id {
                return None;
            }

            let character = self.characters.get(player_id)?;

            if in_range(&character.coords, coords) {
                character.player.as_ref()
            } else {
                None
            }
        }) {
            player.send_buf(action, family, buf.clone());
        }
    }
}
