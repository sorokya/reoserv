use eolib::protocol::{
    net::{
        CharItem, PacketAction, PacketFamily,
        server::{ShopCraftItem, ShopOpenServerPacket, ShopTradeItem},
    },
    r#pub::NpcType,
};

use crate::{NPC_DB, SHOP_DB, utils::in_client_range};

use super::super::Map;

impl Map {
    pub fn open_shop(&mut self, player_id: i32, npc_index: i32, session_id: i32) {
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

        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        if !in_client_range(&character.coords, &npc.coords) {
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

        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        let player = match character.player.as_ref() {
            Some(player) => player,
            None => return,
        };

        player.set_interact_npc_index(npc_index);

        // TODO: stupid that I have to map over the shop data here
        // they should be compatible in protocol
        player.send(
            PacketAction::Open,
            PacketFamily::Shop,
            &ShopOpenServerPacket {
                session_id,
                shop_name: shop.name.clone(),
                trade_items: shop
                    .trades
                    .iter()
                    .map(|trade| ShopTradeItem {
                        item_id: trade.item_id,
                        buy_price: trade.buy_price,
                        sell_price: trade.sell_price,
                        max_buy_amount: trade.max_amount,
                    })
                    .collect(),
                craft_items: shop
                    .crafts
                    .iter()
                    .map(|craft| ShopCraftItem {
                        item_id: craft.item_id,
                        ingredients: [
                            CharItem {
                                id: craft.ingredients[0].item_id,
                                amount: craft.ingredients[0].amount,
                            },
                            CharItem {
                                id: craft.ingredients[1].item_id,
                                amount: craft.ingredients[1].amount,
                            },
                            CharItem {
                                id: craft.ingredients[2].item_id,
                                amount: craft.ingredients[2].amount,
                            },
                            CharItem {
                                id: craft.ingredients[3].item_id,
                                amount: craft.ingredients[3].amount,
                            },
                        ],
                    })
                    .collect(),
            },
        );
    }
}
