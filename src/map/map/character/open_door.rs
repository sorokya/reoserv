use eolib::protocol::{
    Coords,
    net::{
        PacketAction, PacketFamily,
        server::{DoorCloseServerPacket, DoorOpenServerPacket},
    },
    r#pub::ItemType,
};

use crate::{ITEM_DB, utils::in_client_range};

use super::super::Map;

impl Map {
    pub fn open_door(&mut self, player_id: i32, coords: Coords) {
        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        if !in_client_range(&character.coords, &coords) {
            return;
        }

        let player = match character.player.clone() {
            Some(player) => player,
            None => return,
        };

        let door = match self.doors.iter_mut().find(|door| door.coords == coords) {
            Some(door) => door,
            None => return,
        };

        // Key 1 just means it's an unlocked door
        if door.key > 1
            && !character.items.iter().any(|item| {
                let item_db = ITEM_DB.load();
                let item_data = match item_db.items.get(item.id as usize - 1) {
                    Some(item_data) => item_data,
                    None => return false,
                };

                item_data.r#type == ItemType::Key && item_data.spec1 == door.key
            })
        {
            player.send(
                PacketAction::Close,
                PacketFamily::Door,
                &DoorCloseServerPacket { key: door.key },
            );
            return;
        }

        // Opening an already open door starts its close timer over.
        door.open = true;
        door.open_ticks = 0;

        self.send_packet_near(
            &coords,
            PacketAction::Open,
            PacketFamily::Door,
            DoorOpenServerPacket { coords },
        );
    }
}
