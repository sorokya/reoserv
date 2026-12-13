use eolib::protocol::Coords;
use eolib::protocol::net::server::{
    WelcomeCode, WelcomeReplyServerPacket, WelcomeReplyServerPacketWelcomeCodeData,
};
use eolib::protocol::net::{PacketAction, PacketFamily};

use crate::SETTINGS;
use crate::character::Character;
use crate::errors::DataNotFoundError;
use crate::map::registry;
use crate::player::ClientState;

use super::super::Player;

impl Player {
    pub async fn select_character(&mut self, character_id: i32) -> bool {
        if self.state != ClientState::LoggedIn {
            return true;
        }

        let player = match self.world.get_player(self.id).await {
            Ok(Some(player)) => player,
            Ok(None) => return false,
            Err(e) => {
                tracing::warn!("Failed to get player: {}", e);
                return false;
            }
        };

        let player_count = match self.world.get_player_count().await {
            Ok(player_count) => player_count,
            Err(e) => {
                tracing::warn!("Failed to get player count: {}", e);
                let _ = self
                    .bus
                    .send(
                        PacketAction::Reply,
                        PacketFamily::Welcome,
                        WelcomeReplyServerPacket {
                            welcome_code: WelcomeCode::ServerBusy,
                            welcome_code_data: None,
                        },
                    )
                    .await;

                return true;
            }
        };
        if player_count > SETTINGS.load().server.max_players
            && !crate::connection_log::is_reserved_ip(
                &self.ip,
                &SETTINGS.load().server.reserved_ips,
            )
        {
            let _ = self
                .bus
                .send(
                    PacketAction::Reply,
                    PacketFamily::Welcome,
                    WelcomeReplyServerPacket {
                        welcome_code: WelcomeCode::ServerBusy,
                        welcome_code_data: None,
                    },
                )
                .await;

            return true;
        }

        let mut character = match Character::load(&self.db, character_id).await {
            Ok(character) => character,
            Err(e) => {
                self.close(format!("Failed to load character {}: {}", character_id, e))
                    .await;
                return false;
            }
        };

        if character.account_id != self.account_id {
            self.close(format!(
                "Player {} attempted to login to character ({}) belonging to another account: {}",
                self.account_id, character.name, character.account_id
            ))
            .await;
            return false;
        }

        self.character_id = Some(character_id);
        self.character_name = Some(character.name.clone());
        self.guild_tag = character.guild_tag.clone();
        character.player_id = Some(self.id);
        character.player = Some(player);
        character.usage_ticks = SETTINGS.load().world.usage_rate;

        character.calculate_stats();

        if character.map_id == 0 {
            character.map_id = character.get_spawn_map();
            character.coords = character.get_spawn_coords();
        }

        if registry::get_map(character.map_id).is_none() {
            if registry::get_map(SETTINGS.load().rescue.map).is_some() {
                character.map_id = SETTINGS.load().rescue.map;
                character.coords = Coords {
                    x: SETTINGS.load().rescue.x,
                    y: SETTINGS.load().rescue.y,
                };
            } else {
                self.close(format!(
                    "Rescue map not found! {}",
                    DataNotFoundError::new("map".to_string(), SETTINGS.load().rescue.map,)
                ))
                .await;
                return false;
            }
        }

        // boxed in on all four sides: move to the rescue spot, as the original
        if let Some(map) = registry::get_map(character.map_id) {
            match map.count_open_neighbors(character.coords).await {
                Ok(0) => {
                    character.map_id = SETTINGS.load().rescue.map;
                    character.coords = Coords {
                        x: SETTINGS.load().rescue.x,
                        y: SETTINGS.load().rescue.y,
                    };
                }
                Ok(_) => {}
                Err(e) => tracing::warn!("Failed to count open neighbors: {}", e),
            }
        }

        let select_character = match self.get_welcome_request_data(&character).await {
            Ok(select_character) => select_character,
            Err(e) => {
                self.close(format!("Error getting welcome request data: {}", e))
                    .await;
                return false;
            }
        };

        self.world.add_character(
            self.id,
            character.name.clone(),
            character.guild_tag.clone(),
            self.hdid.clone().unwrap_or_default(),
        );

        self.record_character(&character);
        self.character = Some(character);
        self.set_state(ClientState::EnteringGame);

        let _ = self
            .bus
            .send(
                PacketAction::Reply,
                PacketFamily::Welcome,
                WelcomeReplyServerPacket {
                    welcome_code: WelcomeCode::SelectCharacter,
                    welcome_code_data: Some(
                        WelcomeReplyServerPacketWelcomeCodeData::SelectCharacter(select_character),
                    ),
                },
            )
            .await;

        true
    }
}
