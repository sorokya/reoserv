use std::cmp;

use eolib::protocol::{
    net::{
        Item, PacketAction, PacketFamily,
        server::{ShopSellServerPacket, ShopSoldItem},
    },
    r#pub::NpcType,
};

use crate::{NPC_DB, SETTINGS, SHOP_DB};

use super::super::Map;
use super::{calculate_shop_price, exceeds_shop_transaction_limit};

impl Map {
    pub fn sell_item(&mut self, player_id: i32, npc_index: i32, item: Item) {
        if item.amount <= 0 || item.amount > SETTINGS.load().limits.max_item {
            return;
        }

        if exceeds_shop_transaction_limit(item.amount, SETTINGS.load().limits.max_shop_transaction)
        {
            tracing::warn!(
                "Player {} tried to sell {} of item {} at once",
                player_id,
                item.amount,
                item.id
            );
            return;
        }

        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        let npc = match self.npcs.iter().find(|npc| npc.index == npc_index) {
            Some(npc) => npc,
            None => return,
        };

        let npc_db = NPC_DB.load();
        let npc_data = match npc_db.npcs.get(npc.id as usize - 1) {
            Some(npc_data) => npc_data,
            None => return,
        };

        if npc_data.r#type != NpcType::Shop {
            return;
        }

        let shop_db = SHOP_DB.load();
        let shop = match shop_db
            .shops
            .iter()
            .find(|shop| shop.behavior_id == npc_data.behavior_id)
        {
            Some(shop) => shop,
            None => return,
        };

        let trade = match shop
            .trades
            .iter()
            .find(|trade| trade.item_id == item.id && trade.sell_price > 0)
        {
            Some(trade) => trade,
            None => return,
        };

        let amount = cmp::min(item.amount, character.get_item_amount(item.id));

        if amount == 0 {
            return;
        }

        let amount = cmp::min(amount, trade.max_amount);

        let price = match calculate_shop_price(trade.sell_price, amount) {
            Some(price) => cmp::min(price, SETTINGS.load().limits.max_item),
            None => return,
        };

        character.remove_item(item.id, amount);
        character.add_item(1, price);

        if let Some(player) = character.player.as_ref() {
            player.send(
                PacketAction::Sell,
                PacketFamily::Shop,
                &ShopSellServerPacket {
                    gold_amount: character.get_item_amount(1),
                    sold_item: ShopSoldItem {
                        id: item.id,
                        amount: character.get_item_amount(item.id),
                    },
                    weight: character.get_weight(),
                },
            );
        }
    }
}
