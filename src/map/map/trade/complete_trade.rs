use std::cmp;

use eolib::protocol::{
    Emote,
    net::{
        PacketAction, PacketFamily,
        server::{TradeItemData, TradeUseServerPacket},
    },
};

use crate::SETTINGS;

use super::super::Map;

impl Map {
    pub fn complete_trade(&mut self, player_id: i32, partner_id: i32) {
        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        let trade_items = character.trade_items.clone();

        let partner_character = match self.characters.get(&partner_id) {
            Some(partner_character) => partner_character,
            None => return,
        };

        let partner_trade_items = partner_character.trade_items.clone();

        let has_all_offered_items = trade_items
            .iter()
            .all(|item| item.amount >= 1 && character.get_item_amount(item.id) >= item.amount)
            && partner_trade_items.iter().all(|item| {
                item.amount >= 1 && partner_character.get_item_amount(item.id) >= item.amount
            });

        if !has_all_offered_items {
            self.cancel_trade(player_id, partner_id);
            return;
        }

        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        character.trade_items.clear();
        for item in &trade_items {
            character.remove_item(item.id, item.amount);
        }

        let character = match self.characters.get_mut(&partner_id) {
            Some(character) => character,
            None => return,
        };

        for item in &trade_items {
            let amount = cmp::min(
                SETTINGS.load().limits.max_item - character.get_item_amount(item.id),
                item.amount,
            );
            character.add_item(item.id, amount);
        }

        let character = match self.characters.get_mut(&partner_id) {
            Some(character) => character,
            None => return,
        };

        character.trade_items.clear();
        for item in &partner_trade_items {
            character.remove_item(item.id, item.amount);
        }

        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        for item in &partner_trade_items {
            let amount = cmp::min(
                SETTINGS.load().limits.max_item - character.get_item_amount(item.id),
                item.amount,
            );
            character.add_item(item.id, amount);
        }

        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        let partner_character = match self.characters.get(&partner_id) {
            Some(character) => character,
            None => return,
        };

        if let Some(player) = character.player.as_ref() {
            player.set_trading(false);
            player.set_trade_accepted(false);

            player.send(
                PacketAction::Use,
                PacketFamily::Trade,
                &TradeUseServerPacket {
                    trade_data: [
                        TradeItemData {
                            player_id: partner_id,
                            items: partner_trade_items.clone(),
                        },
                        TradeItemData {
                            player_id,
                            items: trade_items.clone(),
                        },
                    ],
                },
            );
        }

        if let Some(partner) = partner_character.player.as_ref() {
            partner.set_trading(false);
            partner.set_trade_accepted(false);

            partner.send(
                PacketAction::Use,
                PacketFamily::Trade,
                &TradeUseServerPacket {
                    trade_data: [
                        TradeItemData {
                            player_id,
                            items: trade_items.clone(),
                        },
                        TradeItemData {
                            player_id: partner_id,
                            items: partner_trade_items.clone(),
                        },
                    ],
                },
            );
        }

        self.emote_include_player(player_id, Emote::Trade);
        self.emote_include_player(partner_id, Emote::Trade);
    }
}
