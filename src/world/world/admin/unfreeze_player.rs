use eolib::protocol::net::{PacketAction, PacketFamily, server::WalkOpenServerPacket};

use crate::LANG;

use super::super::World;

impl World {
    pub fn unfreeze_player(&mut self, victim_name: String, admin_name: String) {
        let player = match self.players.handle_by_name(&victim_name) {
            Some(player) => player,
            None => return,
        };

        player.send(
            PacketAction::Open,
            PacketFamily::Walk,
            &WalkOpenServerPacket::new(),
        );

        self.broadcast_server_message(&get_lang_string!(
            &LANG.load().announce_unfreeze,
            victim = victim_name,
            name = admin_name
        ));
    }
}
