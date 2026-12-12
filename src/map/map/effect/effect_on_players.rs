use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::net::{
        PacketAction, PacketFamily,
        server::{EffectPlayerServerPacket, PlayerEffect},
    },
};

use crate::{map::QUERY_RADIUS, utils::in_client_range};

use super::super::Map;

impl Map {
    pub fn effect_on_players(&mut self, player_ids: &[i32], effect_id: i32) {
        let packet = EffectPlayerServerPacket {
            effects: player_ids
                .iter()
                .map(|id| PlayerEffect {
                    player_id: *id,
                    effect_id,
                })
                .collect::<Vec<_>>(),
        };

        let mut writer = EoWriter::new();

        if let Err(e) = packet.serialize(&mut writer) {
            tracing::error!("Error serializing EffectPlayerServerPacket: {}", e);
            return;
        }

        let buf = writer.to_byte_array();

        // Only non-hidden targets make characters eligible to see the effect.
        let target_coords: Vec<_> = player_ids
            .iter()
            .filter_map(|id| self.characters.get(id))
            .filter(|character| !character.hidden)
            .map(|character| character.coords)
            .collect();

        let mut nearby_ids = Vec::new();
        let mut candidate_ids = Vec::new();
        for coords in &target_coords {
            self.nearby_character_ids(coords, QUERY_RADIUS, &mut nearby_ids);
            candidate_ids.extend_from_slice(&nearby_ids);
        }
        candidate_ids.sort_unstable();
        candidate_ids.dedup();

        for character in candidate_ids
            .iter()
            .filter_map(|id| self.characters.get(id))
        {
            if target_coords
                .iter()
                .any(|coords| in_client_range(&character.coords, coords))
            {
                let player = match character.player {
                    Some(ref player) => player,
                    None => continue,
                };

                player.send_buf(PacketAction::Player, PacketFamily::Effect, buf.clone());
            }
        }
    }
}
