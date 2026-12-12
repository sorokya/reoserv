use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::{
        Coords,
        net::{
            PacketAction, PacketFamily,
            server::{EffectAgreeServerPacket, TileEffect},
        },
    },
};

use crate::{map::QUERY_RADIUS, utils::in_client_range};

use super::super::Map;

impl Map {
    pub fn effect_on_coords(&self, coords: &[Coords], effect_id: i32) {
        let packet = EffectAgreeServerPacket {
            effects: coords
                .iter()
                .map(|coords| TileEffect {
                    coords: *coords,
                    effect_id,
                })
                .collect::<Vec<_>>(),
        };

        let mut writer = EoWriter::new();

        if let Err(e) = packet.serialize(&mut writer) {
            tracing::error!("Error serializing EffectAgreeServerPacket: {}", e);
            return;
        }

        let buf = writer.to_byte_array();

        // Characters can be near several of the effect tiles; collect the
        // union of nearby cells so each viewer still gets exactly one packet.
        let mut nearby_ids = Vec::new();
        let mut candidate_ids = Vec::new();
        for coord in coords {
            self.nearby_character_ids(coord, QUERY_RADIUS, &mut nearby_ids);
            candidate_ids.extend_from_slice(&nearby_ids);
        }
        candidate_ids.sort_unstable();
        candidate_ids.dedup();

        for character in candidate_ids
            .iter()
            .filter_map(|id| self.characters.get(id))
        {
            if coords
                .iter()
                .any(|coords| in_client_range(&character.coords, coords))
            {
                let player = match character.player {
                    Some(ref player) => player,
                    None => continue,
                };

                player.send_buf(PacketAction::Agree, PacketFamily::Effect, buf.clone());
            }
        }
    }
}
