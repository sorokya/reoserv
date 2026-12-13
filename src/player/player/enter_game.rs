use eolib::protocol::net::{
    PacketAction, PacketFamily,
    server::{
        SitState, WelcomeCode, WelcomeReplyServerPacket, WelcomeReplyServerPacketWelcomeCodeData,
        WelcomeReplyServerPacketWelcomeCodeDataEnterGame,
    },
};
use std::{io::Cursor, path::Path};
use tokio::io::{AsyncBufReadExt, AsyncReadExt};

use crate::{errors::WrongSessionIdError, map::registry, player::ClientState, utils::is_deep};

use super::Player;

impl Player {
    pub async fn enter_game(&mut self, session_id: i32) -> bool {
        let actual_session_id = match self.take_session_id() {
            Ok(session_id) => session_id,
            Err(e) => {
                self.close(format!("Error getting session id: {}", e)).await;
                return false;
            }
        };

        if actual_session_id != session_id {
            self.close(format!(
                "{}",
                WrongSessionIdError::new(actual_session_id, session_id)
            ))
            .await;
            return false;
        }

        let mut character = match self.character.take() {
            Some(character) => character,
            None => {
                self.close("Player attempted to enter game with no character selected".to_string())
                    .await;
                return false;
            }
        };

        let map = match registry::get_map(character.map_id) {
            Some(map) => map,
            None => {
                self.close(format!(
                    "Error getting map: Map not found: {}",
                    character.map_id
                ))
                .await;
                return false;
            }
        };

        self.map = Some(map.clone());
        self.set_state(ClientState::InGame);

        let items = character.items.clone();
        let spells = character.spells.clone();
        let weight = character.get_weight();

        if let Ok(Some(relog_coords)) = map.get_relog_coords().await {
            character.coords = relog_coords;
            character.sit_state = SitState::Stand;
        }

        character.is_deep = is_deep(&self.version);

        if let Err(e) = map.enter(Box::new(character.clone()), None).await {
            self.character = Some(character);
            self.map = Some(map);
            self.close(format!("Failed to enter map: {}", e)).await;
            return false;
        }

        let nearby_info = match map.get_nearby_info(self.id).await {
            Ok(nearby_info) => nearby_info,
            Err(e) => {
                self.character = Some(character);
                self.map = Some(map);
                self.close(format!("Failed to get nearby info: {}", e))
                    .await;
                return false;
            }
        };

        let _ = self
            .bus
            .send(
                PacketAction::Reply,
                PacketFamily::Welcome,
                WelcomeReplyServerPacket {
                    welcome_code: WelcomeCode::EnterGame,
                    welcome_code_data: Some(WelcomeReplyServerPacketWelcomeCodeData::EnterGame(
                        WelcomeReplyServerPacketWelcomeCodeDataEnterGame {
                            news: get_news().await,
                            weight,
                            items,
                            spells,
                            nearby: nearby_info,
                        },
                    )),
                },
            )
            .await;
        true
    }
}

async fn get_news() -> [String; 9] {
    match tokio::fs::File::open(Path::new("data/news.txt")).await {
        Ok(mut file) => {
            let mut buf: Vec<u8> = Vec::new();
            if let Err(e) = file.read_to_end(&mut buf).await {
                tracing::error!("Failed to read data/news.txt: {}", e);
                return Default::default();
            }
            let cursor = Cursor::new(buf);
            let mut lines = cursor.lines();
            let mut news = [
                String::default(),
                String::default(),
                String::default(),
                String::default(),
                String::default(),
                String::default(),
                String::default(),
                String::default(),
                String::default(),
            ];
            for entry in &mut news {
                if let Ok(Some(line)) = lines.next_line().await {
                    *entry = line
                }
            }
            news
        }
        Err(e) => {
            tracing::error!("Failed to open data/news.txt: {}", e);
            [
                String::default(),
                String::default(),
                String::default(),
                String::default(),
                String::default(),
                String::default(),
                String::default(),
                String::default(),
                String::default(),
            ]
        }
    }
}
