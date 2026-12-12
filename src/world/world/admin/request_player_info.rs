use eolib::protocol::net::{
    PacketAction, PacketFamily,
    server::{
        AdminInteractTellServerPacket, BigCoords, CharacterBaseStats, CharacterElementalStats,
        CharacterSecondaryStatsInfoLookup, CharacterStatsInfoLookup,
    },
};

use super::super::World;

impl World {
    // TODO: Work when player offline
    pub fn request_player_info(&mut self, player_id: i32, name: String) {
        if self.deny_admin_target_by_id(player_id, &name, true) {
            return;
        }

        let player = match self.players.get(&player_id) {
            Some(entry) => entry.handle.clone(),
            None => return,
        };

        let target = match self.players.handle_by_name(&name) {
            Some(player) => player,
            None => return,
        };

        tokio::spawn(async move {
            let character = match target.get_character().await {
                Ok(character) => character,
                Err(e) => {
                    tracing::error!("Failed to get character: {}", e);
                    return;
                }
            };

            player.send(
                PacketAction::Tell,
                PacketFamily::AdminInteract,
                &AdminInteractTellServerPacket {
                    name,
                    usage: character.usage,
                    exp: character.experience,
                    level: character.level,
                    map_id: character.map_id,
                    map_coords: BigCoords {
                        x: character.coords.x,
                        y: character.coords.y,
                    },
                    stats: CharacterStatsInfoLookup {
                        hp: character.hp,
                        max_hp: character.max_hp,
                        tp: character.tp,
                        max_tp: character.max_tp,
                        base_stats: CharacterBaseStats {
                            str: character.adj_strength,
                            intl: character.adj_intelligence,
                            wis: character.adj_wisdom,
                            agi: character.adj_agility,
                            con: character.adj_constitution,
                            cha: character.adj_charisma,
                        },
                        secondary_stats: CharacterSecondaryStatsInfoLookup {
                            min_damage: character.min_damage,
                            max_damage: character.max_damage,
                            accuracy: character.accuracy,
                            evade: character.evasion,
                            armor: character.armor,
                        },
                        elemental_stats: CharacterElementalStats {
                            light: character.element_resistances[1],
                            dark: character.element_resistances[2],
                            fire: character.element_resistances[6],
                            water: character.element_resistances[5],
                            earth: character.element_resistances[3],
                            wind: character.element_resistances[4],
                        },
                    },
                    gold_bank: character.gold_bank,
                    weight: character.get_weight(),
                },
            );
        });
    }
}
