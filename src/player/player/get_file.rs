use std::ops::Range;

use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::net::{
        PacketAction, PacketFamily,
        client::FileType,
        server::{
            InitInitServerPacket, InitInitServerPacketReplyCodeData,
            InitInitServerPacketReplyCodeDataFileEcf, InitInitServerPacketReplyCodeDataFileEif,
            InitInitServerPacketReplyCodeDataFileEmf, InitInitServerPacketReplyCodeDataFileEnf,
            InitInitServerPacketReplyCodeDataFileEsf, InitInitServerPacketReplyCodeDataWarpMap,
            InitReply, MapFile, PubFile,
        },
    },
};

use crate::{
    CLASS_DB, ITEM_DB, NPC_DB, SPELL_DB, errors::WrongSessionIdError, map::registry,
    player::ClientState,
};

use super::Player;

impl Player {
    pub async fn get_file(
        &mut self,
        file_type: FileType,
        session_id: i32,
        file_id: Option<i32>,
        warp: bool,
    ) -> bool {
        if warp && self.state != ClientState::InGame {
            return true;
        }

        if !warp && self.state != ClientState::EnteringGame {
            return true;
        }

        let actual_session_id = match self.session_id {
            Some(session_id) => session_id,
            None => {
                self.close("No session id".to_string()).await;
                return false;
            }
        };

        if actual_session_id != session_id {
            self.close(format!(
                "{}",
                WrongSessionIdError::new(actual_session_id, session_id,)
            ))
            .await;
            return false;
        }

        let reply: InitInitServerPacket = match file_type {
            FileType::Emf => {
                let map_id = if warp {
                    match self.warp_session {
                        Some(ref warp_session) => warp_session.map_id,
                        None => {
                            self.close("Player requested map with no warp session".to_string())
                                .await;
                            return false;
                        }
                    }
                } else {
                    match self.character {
                        Some(ref character) => character.map_id,
                        None => {
                            self.close(
                                "Player requested map with no character selected".to_string(),
                            )
                            .await;
                            return false;
                        }
                    }
                };

                let mut reply = InitInitServerPacket::new();
                let map = match registry::get_map(map_id) {
                    Some(map) => map,
                    None => {
                        self.close(format!("Requested map {} not found", map_id))
                            .await;
                        return false;
                    }
                };

                let map_content = match map.serialize().await {
                    Ok(content) => content.to_vec(),
                    Err(e) => {
                        self.close(format!("Failed to serialize map: {}", e)).await;
                        return false;
                    }
                };

                reply.reply_code = if warp {
                    InitReply::WarpMap
                } else {
                    InitReply::FileEmf
                };

                reply.reply_code_data = Some(if warp {
                    InitInitServerPacketReplyCodeData::WarpMap(
                        InitInitServerPacketReplyCodeDataWarpMap {
                            map_file: MapFile {
                                content: map_content.clone(),
                            },
                        },
                    )
                } else {
                    InitInitServerPacketReplyCodeData::FileEmf(
                        InitInitServerPacketReplyCodeDataFileEmf {
                            map_file: MapFile {
                                content: map_content,
                            },
                        },
                    )
                });
                reply
            }
            FileType::Eif => {
                let item_db = ITEM_DB.load();
                let Some(file_id) = file_id else {
                    return true;
                };
                let Some(range) = pub_part_range(file_id, item_db.items.len(), 900) else {
                    return true;
                };
                let mut part: eolib::protocol::r#pub::Eif = (*item_db).as_ref().clone();
                part.items = item_db.items[range].to_vec();
                part.total_items_count = item_db.items.len() as i32;
                let mut writer = EoWriter::new();
                part.serialize(&mut writer).unwrap();
                InitInitServerPacket {
                    reply_code: InitReply::FileEif,
                    reply_code_data: Some(InitInitServerPacketReplyCodeData::FileEif(
                        InitInitServerPacketReplyCodeDataFileEif {
                            pub_file: PubFile {
                                file_id,
                                content: writer.to_byte_array().to_vec(),
                            },
                        },
                    )),
                }
            }
            FileType::Enf => {
                let npc_db = NPC_DB.load();
                let Some(file_id) = file_id else {
                    return true;
                };
                let Some(range) = pub_part_range(file_id, npc_db.npcs.len(), 900) else {
                    return true;
                };
                let mut part: eolib::protocol::r#pub::Enf = (*npc_db).as_ref().clone();
                part.npcs = npc_db.npcs[range].to_vec();
                part.total_npcs_count = npc_db.npcs.len() as i32;
                let mut writer = EoWriter::new();
                part.serialize(&mut writer).unwrap();
                InitInitServerPacket {
                    reply_code: InitReply::FileEnf,
                    reply_code_data: Some(InitInitServerPacketReplyCodeData::FileEnf(
                        InitInitServerPacketReplyCodeDataFileEnf {
                            pub_file: PubFile {
                                file_id,
                                content: writer.to_byte_array().to_vec(),
                            },
                        },
                    )),
                }
            }
            FileType::Esf => {
                let spell_db = SPELL_DB.load();
                let Some(file_id) = file_id else {
                    return true;
                };
                let Some(range) = pub_part_range(file_id, spell_db.skills.len(), 900) else {
                    return true;
                };
                let mut part: eolib::protocol::r#pub::Esf = (*spell_db).as_ref().clone();
                part.skills = spell_db.skills[range].to_vec();
                part.total_skills_count = spell_db.skills.len() as i32;
                let mut writer = EoWriter::new();
                part.serialize(&mut writer).unwrap();
                InitInitServerPacket {
                    reply_code: InitReply::FileEsf,
                    reply_code_data: Some(InitInitServerPacketReplyCodeData::FileEsf(
                        InitInitServerPacketReplyCodeDataFileEsf {
                            pub_file: PubFile {
                                file_id,
                                content: writer.to_byte_array().to_vec(),
                            },
                        },
                    )),
                }
            }
            FileType::Ecf => {
                let class_db = CLASS_DB.load();
                let Some(file_id) = file_id else {
                    return true;
                };
                let Some(range) = pub_part_range(file_id, class_db.classes.len(), 250) else {
                    return true;
                };
                let mut part: eolib::protocol::r#pub::Ecf = (*class_db).as_ref().clone();
                part.classes = class_db.classes[range].to_vec();
                part.total_classes_count = class_db.classes.len() as i32;
                let mut writer = EoWriter::new();
                part.serialize(&mut writer).unwrap();
                InitInitServerPacket {
                    reply_code: InitReply::FileEcf,
                    reply_code_data: Some(InitInitServerPacketReplyCodeData::FileEcf(
                        InitInitServerPacketReplyCodeDataFileEcf {
                            pub_file: PubFile {
                                file_id,
                                content: writer.to_byte_array().to_vec(),
                            },
                        },
                    )),
                }
            }
            _ => return false,
        };

        let _ = self
            .bus
            .send(PacketAction::Init, PacketFamily::Init, reply)
            .await;

        true
    }
}

/// The record range of a requested pub-file part.
///
/// The original loads `datNNN` parts by reading at most 900 item/npc/spell
/// records (250 class records) from each file, so a part is one such chunk.
fn pub_part_range(file_id: i32, total: usize, chunk: usize) -> Option<Range<usize>> {
    if file_id < 1 {
        return None;
    }

    let start = (file_id as usize - 1).checked_mul(chunk)?;

    if start >= total {
        return (file_id == 1 && total == 0).then_some(0..0);
    }

    Some(start..(start + chunk).min(total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pub_parts_are_chunked_like_the_original_files() {
        assert_eq!(pub_part_range(1, 950, 900), Some(0..900));
        assert_eq!(pub_part_range(2, 950, 900), Some(900..950));
        assert_eq!(pub_part_range(3, 950, 900), None);
        assert_eq!(pub_part_range(1, 250, 900), Some(0..250));
    }

    #[test]
    fn pub_parts_reject_missing_ids() {
        assert_eq!(pub_part_range(0, 10, 900), None);
        assert_eq!(pub_part_range(-1, 10, 900), None);
        assert_eq!(pub_part_range(1, 0, 900), Some(0..0));
        assert_eq!(pub_part_range(2, 0, 900), None);
    }

    #[test]
    fn a_one_part_pub_serializes_like_the_whole_file() {
        use eolib::{
            data::{EoSerialize, EoWriter},
            protocol::r#pub::{Eif, EifRecord},
        };

        // reoserv computes the count from the loaded records, so the old
        // whole-file serialization and a part-1 copy are byte for byte equal.
        let full = Eif {
            total_items_count: 2,
            items: vec![
                EifRecord {
                    name: "one".to_string(),
                    ..Default::default()
                },
                EifRecord {
                    name: "two".to_string(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let mut writer = EoWriter::new();
        full.serialize(&mut writer).unwrap();
        let full_bytes = writer.to_byte_array();

        let range = pub_part_range(1, full.items.len(), 900).unwrap();
        let mut part = full.clone();
        part.items = full.items[range].to_vec();
        part.total_items_count = full.items.len() as i32;

        let mut writer = EoWriter::new();
        part.serialize(&mut writer).unwrap();

        assert_eq!(writer.to_byte_array(), full_bytes);
    }
}
