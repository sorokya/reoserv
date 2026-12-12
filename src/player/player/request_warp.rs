use eolib::{
    data::SHORT_MAX,
    protocol::{
        Coords,
        net::{
            PacketAction, PacketFamily,
            server::{
                WarpEffect, WarpRequestServerPacket, WarpRequestServerPacketWarpTypeData,
                WarpRequestServerPacketWarpTypeDataMapSwitch, WarpType,
            },
        },
    },
};

use crate::{map::registry, player::WarpSession};

use super::Player;

impl Player {
    pub async fn request_warp(
        &mut self,
        map_id: i32,
        coords: Coords,
        local: bool,
        animation: Option<WarpEffect>,
    ) {
        let session_id = {
            let session_id = self.rng.rand_range(10..SHORT_MAX as u32 - 1) as i32;
            self.session_id = Some(session_id);
            session_id
        };

        let warp_session = WarpSession {
            map_id,
            coords,
            local,
            animation,
        };

        self.warp_session = Some(warp_session);

        let _ = self
            .bus
            .send(
                PacketAction::Request,
                PacketFamily::Warp,
                if local {
                    WarpRequestServerPacket {
                        warp_type: WarpType::Local,
                        map_id,
                        session_id,
                        warp_type_data: None,
                    }
                } else {
                    match registry::get_map(map_id) {
                        Some(map) => {
                            let (map_rid, map_file_size) = match map.get_rid_and_size().await {
                                Ok(size) => size,
                                Err(e) => {
                                    tracing::warn!("Failed to get rid and size: {}", e);
                                    return;
                                }
                            };
                            WarpRequestServerPacket {
                                warp_type: WarpType::MapSwitch,
                                map_id,
                                session_id,
                                warp_type_data: Some(
                                    WarpRequestServerPacketWarpTypeData::MapSwitch(
                                        WarpRequestServerPacketWarpTypeDataMapSwitch {
                                            map_rid,
                                            map_file_size,
                                        },
                                    ),
                                ),
                            }
                        }
                        None => {
                            tracing::warn!("Map not found: {}", map_id);
                            return;
                        }
                    }
                },
            )
            .await;
    }
}
