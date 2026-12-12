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
    pub fn send_packet_near<T>(
        &self,
        coords: &Coords,
        action: PacketAction,
        family: PacketFamily,
        packet: T,
    ) where
        T: EoSerialize,
    {
        let mut writer = EoWriter::new();

        if let Err(e) = packet.serialize(&mut writer) {
            tracing::error!("Failed to serialize packet: {}", e);
            return;
        }

        self.send_buf_near(coords, action, family, writer.to_byte_array())
    }

    pub fn send_buf_near(
        &self,
        coords: &Coords,
        action: PacketAction,
        family: PacketFamily,
        buf: Bytes,
    ) {
        let mut player_ids = Vec::new();
        self.nearby_character_ids(coords, QUERY_RADIUS, &mut player_ids);

        for player in player_ids.iter().filter_map(|player_id| {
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
