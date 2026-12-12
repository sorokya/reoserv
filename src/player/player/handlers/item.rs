use std::time::{Duration, Instant};

use eolib::{
    data::{EoReader, EoSerialize},
    protocol::net::{
        PacketAction,
        client::{
            ItemDropClientPacket, ItemGetClientPacket, ItemJunkClientPacket, ItemUseClientPacket,
        },
    },
};

use crate::{SETTINGS, deep::ItemReportClientPacket};

use super::super::Player;

impl Player {
    fn item_drop(&mut self, reader: EoReader) {
        if self.map.is_none() {
            return;
        }

        let drop = match ItemDropClientPacket::deserialize(&reader) {
            Ok(drop) => drop,
            Err(e) => {
                tracing::error!("Error deserializing ItemDropClientPacket {}", e);
                return;
            }
        };

        if self.trading {
            return;
        }

        let settings = SETTINGS.load();
        if !self.drop_budget.try_consume(
            Instant::now(),
            settings.ground_items.drop_budget,
            Duration::from_secs(settings.ground_items.budget_window.max(0) as u64),
        ) {
            return;
        }

        if let Some(map) = &self.map {
            map.drop_item(self.id, drop.item, drop.coords);
        }
    }

    fn item_get(&mut self, reader: EoReader) {
        if let Some(map) = &self.map {
            let get = match ItemGetClientPacket::deserialize(&reader) {
                Ok(get) => get,
                Err(e) => {
                    tracing::error!("Error deserializing ItemGetClientPacket {}", e);
                    return;
                }
            };

            map.get_item(self.id, get.item_index);
        }
    }

    fn item_junk(&mut self, reader: EoReader) {
        if let Some(map) = &self.map {
            let junk = match ItemJunkClientPacket::deserialize(&reader) {
                Ok(junk) => junk,
                Err(e) => {
                    tracing::error!("Error deserializing ItemJunkClientPacket {}", e);
                    return;
                }
            };

            if self.trading {
                return;
            }

            map.junk_item(self.id, junk.item.id, junk.item.amount);
        }
    }

    fn item_use(&mut self, reader: EoReader) {
        if let Some(map) = &self.map {
            let packet = match ItemUseClientPacket::deserialize(&reader) {
                Ok(packet) => packet,
                Err(e) => {
                    tracing::error!("Error deserializing ItemUseClientPacket {}", e);
                    return;
                }
            };

            map.use_item(self.id, packet.item_id);
        }
    }

    fn item_report(&mut self, reader: EoReader) {
        if let Some(map) = &self.map {
            let packet = match ItemReportClientPacket::deserialize(&reader) {
                Ok(packet) => packet,
                Err(e) => {
                    tracing::error!("Error deserializing ItemReportClientPacket: {}", e);
                    return;
                }
            };

            if packet.title.chars().count() > SETTINGS.load().character.max_title_length {
                return;
            }

            map.use_title_item(self.id, packet.item_id, packet.title);
        }
    }

    pub fn handle_item(&mut self, action: PacketAction, reader: EoReader) {
        // Prevent interacting with items when trading
        if self.trading {
            return;
        }

        match action {
            PacketAction::Drop => self.item_drop(reader),
            PacketAction::Get => self.item_get(reader),
            PacketAction::Junk => self.item_junk(reader),
            PacketAction::Use => self.item_use(reader),
            PacketAction::Report => self.item_report(reader),
            _ => tracing::error!("Unhandled packet Item_{:?}", action),
        }
    }
}
