use eolib::protocol::net::{PacketAction, PacketFamily, server::NpcAgreeServerPacket};

use crate::{
    deep::{BossPingServerPacket, FAMILY_BOSS},
    map::Npc,
    utils::{MAX_NEARBY_NPCS, take_nearest},
};

use super::super::Map;

impl Map {
    pub fn request_npcs(&self, player_id: i32, npc_indexes: Vec<i32>) {
        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        if let Some(player) = character.player.as_ref() {
            let nearby_npcs: Vec<&Npc> = self
                .npcs
                .iter()
                .filter(|npc| npc.alive && npc_indexes.contains(&npc.index))
                .collect();

            let nearby_npcs = take_nearest(
                &character.coords,
                nearby_npcs,
                MAX_NEARBY_NPCS,
                |npc| npc.coords,
                |_| false,
            )
            .into_iter()
            .map(|npc| npc.to_map_info())
            .collect();

            player.send(
                PacketAction::Agree,
                PacketFamily::Npc,
                &NpcAgreeServerPacket { npcs: nearby_npcs },
            );

            if character.is_deep {
                for npc in self
                    .npcs
                    .iter()
                    .filter(|npc| npc.alive && npc.boss && npc_indexes.contains(&npc.index))
                {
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
        }
    }
}
