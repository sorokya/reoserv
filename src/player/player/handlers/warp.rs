use eolib::{
    data::{EoReader, EoSerialize},
    protocol::{
        Coords,
        net::{
            PacketAction, PacketFamily,
            client::{FileType, WarpAcceptClientPacket, WarpTakeClientPacket},
            server::{
                SitState, WarpAgreeServerPacket, WarpAgreeServerPacketWarpTypeData,
                WarpAgreeServerPacketWarpTypeDataMapSwitch, WarpEffect, WarpType,
            },
        },
    },
};

use crate::{SETTINGS, errors::WrongSessionIdError, map::registry};

use super::super::Player;

impl Player {
    async fn warp_accept(&mut self, reader: EoReader) {
        let accept = match WarpAcceptClientPacket::deserialize(&reader) {
            Ok(accept) => accept,
            Err(e) => {
                tracing::error!("Error deserializing WarpAcceptClientPacket {}", e);
                return;
            }
        };

        let warp_session = match &self.warp_session {
            Some(warp_session) => warp_session,
            None => {
                return;
            }
        };

        let actual_session_id = match self.session_id {
            Some(session_id) => session_id,
            None => return,
        };

        if actual_session_id != accept.session_id {
            tracing::error!(
                "Warp error: {}",
                WrongSessionIdError::new(actual_session_id, accept.session_id,)
            );
            return;
        }

        if accept.map_id != warp_session.map_id {
            tracing::warn!(
                "Warp error: accepted map {} does not match warp map {}",
                accept.map_id,
                warp_session.map_id
            );
            return;
        }

        if let Some(current_map) = &self.map {
            let character = match current_map
                .leave(self.id, warp_session.animation, self.interact_player_id)
                .await
            {
                Ok(character) => character,
                Err(e) => {
                    self.close(format!("Failed to leave map: {}", e)).await;
                    return;
                }
            };

            self.interact_npc_index = None;
            self.chest_index = None;
            self.board_id = None;
            self.character = Some(character);
            self.trading = false;
            self.trade_accepted = false;
            self.interact_player_id = None;
        }

        let mut character = match &self.character {
            Some(character) => character.to_owned(),
            None => {
                tracing::error!("Warp error: expected character to be Some!");
                return;
            }
        };

        // Leaving the old map is what LeaveMap rules see, before the map id changes
        // (Packets.cpp:8379). A local warp to the same map does not leave it, and
        // map 0 is only the internal holding map used during a respawn.
        if character.map_id > 0 && character.map_id != warp_session.map_id {
            character.left_map();
        }

        character.map_id = warp_session.map_id;
        character.coords = warp_session.coords;
        character.sit_state = SitState::Stand;

        self.character = None;

        let agree = if warp_session.local {
            let current_map = match self.map.as_ref() {
                Some(current_map) => current_map,
                None => {
                    tracing::error!("Warp error: expected map to be Some!");
                    return;
                }
            };

            if let Err(e) = current_map
                .enter(Box::new(character.clone()), warp_session.animation)
                .await
            {
                self.character = Some(character);
                self.close(format!("Failed to enter map: {}", e)).await;
                return;
            }

            let nearby_info = match current_map.get_nearby_info(self.id).await {
                Ok(nearby_info) => nearby_info,
                Err(e) => {
                    self.character = Some(character);
                    self.close(format!("Failed to get nearby info: {}", e))
                        .await;
                    return;
                }
            };

            WarpAgreeServerPacket {
                warp_type: WarpType::Local,
                warp_type_data: None,
                nearby: nearby_info,
            }
        } else if let Some(new_map) = registry::get_map(warp_session.map_id) {
            if let Err(e) = new_map
                .enter(Box::new(character.clone()), warp_session.animation)
                .await
            {
                self.character = Some(character);
                self.close(format!("Failed to enter map: {}", e)).await;
                return;
            }

            let nearby_info = match new_map.get_nearby_info(self.id).await {
                Ok(nearby_info) => nearby_info,
                Err(e) => {
                    self.character = Some(character);
                    self.map = Some(new_map);
                    self.close(format!("Failed to get nearby info: {}", e))
                        .await;
                    return;
                }
            };
            self.map = Some(new_map);

            WarpAgreeServerPacket {
                warp_type: WarpType::MapSwitch,
                warp_type_data: Some(WarpAgreeServerPacketWarpTypeData::MapSwitch(
                    WarpAgreeServerPacketWarpTypeDataMapSwitch {
                        map_id: warp_session.map_id,
                        warp_effect: warp_session.animation.unwrap_or(WarpEffect::None),
                    },
                )),
                nearby: nearby_info,
            }
        } else {
            character.map_id = SETTINGS.load().rescue.map;
            character.coords = Coords {
                x: SETTINGS.load().rescue.x,
                y: SETTINGS.load().rescue.y,
            };

            let map = match registry::get_map(SETTINGS.load().rescue.map) {
                Some(map) => map,
                None => {
                    tracing::error!("Rescue map not found! {}", SETTINGS.load().rescue.map);
                    self.character = Some(character);
                    return;
                }
            };

            if let Err(e) = map
                .enter(Box::new(character.clone()), warp_session.animation)
                .await
            {
                self.character = Some(character);
                self.close(format!("Failed to enter map: {}", e)).await;
                return;
            }

            let nearby_info = match map.get_nearby_info(self.id).await {
                Ok(nearby_info) => nearby_info,
                Err(e) => {
                    self.character = Some(character);
                    self.map = Some(map);
                    self.close(format!("Failed to get nearby info: {}", e))
                        .await;
                    return;
                }
            };
            self.map = Some(map);

            WarpAgreeServerPacket {
                warp_type: WarpType::MapSwitch,
                warp_type_data: Some(WarpAgreeServerPacketWarpTypeData::MapSwitch(
                    WarpAgreeServerPacketWarpTypeDataMapSwitch {
                        map_id: SETTINGS.load().rescue.map,
                        warp_effect: warp_session.animation.unwrap_or(WarpEffect::None),
                    },
                )),
                nearby: nearby_info,
            }
        };

        let _ = self
            .bus
            .send(PacketAction::Agree, PacketFamily::Warp, agree)
            .await;
    }

    async fn warp_take(&mut self, reader: EoReader) {
        let take = match WarpTakeClientPacket::deserialize(&reader) {
            Ok(take) => take,
            Err(e) => {
                tracing::error!("Error deserializing WarpTakeClientPacket {}", e);
                return;
            }
        };

        self.get_file(FileType::Emf, take.session_id, None, true)
            .await;
    }

    pub async fn handle_warp(&mut self, action: PacketAction, reader: EoReader) {
        match action {
            PacketAction::Accept => self.warp_accept(reader).await,
            PacketAction::Take => self.warp_take(reader).await,
            _ => tracing::error!("Unhandled packet Warp_{:?}", action),
        }
    }
}
