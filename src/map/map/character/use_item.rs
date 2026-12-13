use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::{
        Coords,
        net::{
            Item, PacketAction, PacketFamily,
            server::{
                AvatarAgreeServerPacket, AvatarChange, AvatarChangeChangeTypeData,
                AvatarChangeChangeTypeDataEquipment, AvatarChangeChangeTypeDataHairColor,
                AvatarChangeType, AvatarRemoveServerPacket, EffectPlayerServerPacket,
                ItemAcceptServerPacket, ItemAgreeServerPacket, ItemReplyServerPacket,
                ItemReplyServerPacketItemTypeData, ItemReplyServerPacketItemTypeDataCureCurse,
                ItemReplyServerPacketItemTypeDataEffectPotion,
                ItemReplyServerPacketItemTypeDataExpReward,
                ItemReplyServerPacketItemTypeDataHairDye, ItemReplyServerPacketItemTypeDataHeal,
                NearbyInfo, PlayerEffect, PlayersAgreeServerPacket, RecoverAgreeServerPacket,
                TalkServerServerPacket, WarpEffect,
            },
        },
        r#pub::{ItemSpecial, ItemType},
    },
};

use crate::{
    ITEM_DB, SETTINGS, SPELL_DB, character::EquipmentSlot, deep::AVATAR_CHANGE_TYPE_SKIN,
    map::QUERY_RADIUS, utils::in_client_range,
};

use super::super::Map;

impl Map {
    pub fn use_item(&mut self, player_id: i32, item_id: i32) {
        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => {
                return;
            }
        };

        if !character.items.iter().any(|item| item.id == item_id) {
            if let Some(player) = character.player.as_ref() {
                player.send(
                    PacketAction::Agree,
                    PacketFamily::Item,
                    &ItemAgreeServerPacket { item_id },
                );
            }
            return;
        }

        let item_db = ITEM_DB.load();
        let item = match item_db.items.get(item_id as usize - 1) {
            Some(item) => item,
            None => {
                return;
            }
        };

        // The original takes the item out of the inventory before its effect.
        let consume_item = !SETTINGS.load().items.infinite_use_items.contains(&item_id);
        if consume_item {
            character.remove_item(item_id, 1);
        }

        let weight = character.get_weight();

        let mut packet = ItemReplyServerPacket::default();

        match item.r#type {
            ItemType::Heal => {
                character.heal(item.hp);
                character.tp_heal(item.tp);
                packet.item_type_data = Some(ItemReplyServerPacketItemTypeData::Heal(
                    ItemReplyServerPacketItemTypeDataHeal {
                        hp_gain: item.hp,
                        hp: character.hp,
                        tp: character.tp,
                    },
                ));
                packet.item_type = ItemType::Heal;

                if item.hp > 0 {
                    let packet = RecoverAgreeServerPacket {
                        player_id,
                        heal_hp: item.hp,
                        hp_percentage: character.get_hp_percentage(),
                    };

                    if let Some(player) = character.player.as_ref() {
                        player.update_party_hp(character.get_hp_percentage());
                    }

                    self.send_packet_near_player(
                        player_id,
                        PacketAction::Agree,
                        PacketFamily::Recover,
                        &packet,
                    );
                }
            }
            ItemType::Teleport => {
                if character.map_id < 1 {
                    return;
                }

                // A map with no_scroll gives the scroll back unused.
                if !self.file.can_scroll {
                    if consume_item {
                        character.add_item_no_quest_rules(item_id, 1);
                    }
                    return;
                }

                if item.level_requirement > character.level {
                    if let Some(player) = character.player.as_ref() {
                        player.send(
                            PacketAction::Server,
                            PacketFamily::Talk,
                            &TalkServerServerPacket {
                                message: format!(
                                    "The scroll is unreadable, it requires level {}",
                                    item.level_requirement
                                ),
                            },
                        );
                    }
                    if consume_item {
                        character.add_item_no_quest_rules(item_id, 1);
                    }
                    return;
                }

                let (map_id, coords) = {
                    match item.spec1 {
                        0 => (character.get_spawn_map(), character.get_spawn_coords()),
                        _ => (
                            item.spec1,
                            Coords {
                                x: item.spec2,
                                y: item.spec3,
                            },
                        ),
                    }
                };

                if let Some(player) = character.player.as_ref() {
                    player.request_warp(
                        map_id,
                        coords,
                        character.map_id == map_id,
                        Some(WarpEffect::Scroll),
                    );
                }
                packet.item_type = ItemType::Teleport;
            }
            ItemType::Alcohol => {
                packet.item_type = ItemType::Alcohol;
            }
            ItemType::EffectPotion => {
                packet.item_type = ItemType::EffectPotion;
                packet.item_type_data = Some(ItemReplyServerPacketItemTypeData::EffectPotion(
                    ItemReplyServerPacketItemTypeDataEffectPotion {
                        effect_id: item.spec1,
                    },
                ));
                self.send_packet_near_player(
                    player_id,
                    PacketAction::Player,
                    PacketFamily::Effect,
                    &EffectPlayerServerPacket {
                        effects: vec![PlayerEffect {
                            player_id,
                            effect_id: item.spec1,
                        }],
                    },
                );
            }
            ItemType::HairDye => {
                packet.item_type = ItemType::HairDye;
                packet.item_type_data = Some(ItemReplyServerPacketItemTypeData::HairDye(
                    ItemReplyServerPacketItemTypeDataHairDye {
                        hair_color: item.spec1,
                    },
                ));
                character.hair_color = item.spec1;
                let packet = AvatarAgreeServerPacket {
                    change: AvatarChange {
                        player_id,
                        change_type: AvatarChangeType::HairColor,
                        sound: false,
                        change_type_data: Some(AvatarChangeChangeTypeData::HairColor(
                            AvatarChangeChangeTypeDataHairColor {
                                hair_color: item.spec1,
                            },
                        )),
                    },
                };
                self.send_packet_near_player(
                    player_id,
                    PacketAction::Agree,
                    PacketFamily::Avatar,
                    &packet,
                );
            }
            ItemType::ExpReward => {
                packet.item_type = ItemType::ExpReward;
                let leveled_up = character.add_experience(&mut self.rng, item.spec1);
                packet.item_type_data = Some(ItemReplyServerPacketItemTypeData::ExpReward(
                    ItemReplyServerPacketItemTypeDataExpReward {
                        experience: character.experience,
                        level_up: if leveled_up { character.level } else { 0 },
                        stat_points: character.stat_points,
                        skill_points: character.skill_points,
                        max_hp: character.max_hp,
                        max_tp: character.max_tp,
                        max_sp: character.max_sp,
                    },
                ));

                if leveled_up {
                    self.send_packet_near_player(
                        player_id,
                        PacketAction::Accept,
                        PacketFamily::Item,
                        &ItemAcceptServerPacket { player_id },
                    );
                }
            }
            ItemType::Reserved7 => {
                if SPELL_DB.load().skills.len() < item.spec1 as usize {
                    return;
                }

                packet.item_type = ItemType::Reserved7;
                character.add_spell(item.spec1);
            }
            ItemType::CureCurse => {
                let paperdoll = character.get_equipment_array();
                let mut cursed_items: Vec<EquipmentSlot> = Vec::new();
                for (index, item_id) in paperdoll.iter().enumerate() {
                    if *item_id == 0 {
                        continue;
                    }

                    let item_db = ITEM_DB.load();
                    let item = match item_db.items.get(*item_id as usize - 1) {
                        Some(item) => item,
                        None => {
                            continue;
                        }
                    };

                    if item.special == ItemSpecial::Cursed {
                        cursed_items.push(EquipmentSlot::from_index(index).unwrap());
                    }
                }

                if !cursed_items.is_empty() {
                    for slot in cursed_items.iter() {
                        character.destroy_equipment(slot);
                    }

                    character.calculate_stats();
                }

                packet.item_type = ItemType::CureCurse;
                packet.item_type_data = Some(ItemReplyServerPacketItemTypeData::CureCurse(
                    ItemReplyServerPacketItemTypeDataCureCurse {
                        stats: character.get_character_stats_equipment_change(),
                    },
                ));

                let visible_change = cursed_items.iter().any(|slot| slot.is_visible());
                if visible_change {
                    let packet = AvatarAgreeServerPacket {
                        change: AvatarChange {
                            player_id,
                            change_type: AvatarChangeType::Equipment,
                            sound: false,
                            change_type_data: Some(AvatarChangeChangeTypeData::Equipment(
                                AvatarChangeChangeTypeDataEquipment {
                                    equipment: character.get_equipment_change(),
                                },
                            )),
                        },
                    };

                    self.send_packet_near_player(
                        player_id,
                        PacketAction::Agree,
                        PacketFamily::Avatar,
                        &packet,
                    );
                }
            }
            ItemType::Reserved5 => {
                character.skin = item.spec1;
                packet.item_type = ItemType::Reserved5;

                if !character.hidden {
                    let packet = AvatarAgreeServerPacket {
                        change: AvatarChange {
                            sound: false,
                            change_type: AvatarChangeType::Unrecognized(AVATAR_CHANGE_TYPE_SKIN),
                            player_id,
                            change_type_data: None,
                        },
                    };

                    let mut writer = EoWriter::new();

                    if let Err(e) = packet.serialize(&mut writer) {
                        tracing::error!("Failed to serialize AvatarAgreeServerPacket: {}", e);
                        return;
                    }

                    if writer.add_char(character.skin).is_err() {
                        return;
                    }

                    let deep_buf = writer.to_byte_array();

                    let character_coords = character.coords;

                    let packet = AvatarRemoveServerPacket {
                        player_id,
                        warp_effect: None,
                    };

                    let mut writer = EoWriter::new();

                    if let Err(e) = packet.serialize(&mut writer) {
                        tracing::error!("Failed to serialize AvatarRemoveServerPacket: {}", e);
                        return;
                    }

                    let remove_buf = writer.to_byte_array();

                    let packet = PlayersAgreeServerPacket {
                        nearby: NearbyInfo {
                            characters: vec![character.to_map_info()],
                            npcs: Vec::default(),
                            items: Vec::default(),
                        },
                    };

                    let mut writer = EoWriter::new();

                    if let Err(e) = packet.serialize(&mut writer) {
                        tracing::error!("Failed to serialize PlayersAgreeServerPacket: {}", e);
                        return;
                    }

                    let agree_buf = writer.to_byte_array();

                    let mut nearby_ids = Vec::new();
                    self.nearby_character_ids(&character_coords, QUERY_RADIUS, &mut nearby_ids);

                    for (is_deep, player) in nearby_ids.iter().filter_map(|id| {
                        let character = self.characters.get(id)?;

                        if *id != player_id || in_client_range(&character.coords, &character_coords)
                        {
                            character
                                .player
                                .as_ref()
                                .map(|player| (character.is_deep, player))
                        } else {
                            None
                        }
                    }) {
                        if is_deep {
                            player.send_buf(
                                PacketAction::Agree,
                                PacketFamily::Avatar,
                                deep_buf.clone(),
                            );
                        } else {
                            player.send_buf(
                                PacketAction::Remove,
                                PacketFamily::Avatar,
                                remove_buf.clone(),
                            );
                            player.send_buf(
                                PacketAction::Agree,
                                PacketFamily::Players,
                                agree_buf.clone(),
                            );
                        }
                    }
                }
            }
            _ => {
                return;
            }
        }

        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        if let Some(player) = character.player.as_ref() {
            packet.used_item = Item {
                id: item_id,
                amount: match character.items.iter().find(|i| i.id == item_id) {
                    Some(item) => item.amount,
                    None => 0,
                },
            };

            packet.weight = weight;

            let mut writer = EoWriter::new();

            if let Err(e) = packet.serialize(&mut writer) {
                tracing::error!("Failed to serialize ItemReplyServerPacket: {}", e);
                return;
            }

            if (item.r#type == ItemType::Reserved5 || item.r#type == ItemType::Reserved7)
                && writer.add_char(item.spec1).is_err()
            {
                return;
            }

            player.send_buf(
                PacketAction::Reply,
                PacketFamily::Item,
                writer.to_byte_array(),
            );
        }
    }
}
