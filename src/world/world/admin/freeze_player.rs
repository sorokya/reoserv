use eolib::protocol::net::{PacketAction, PacketFamily, server::WalkCloseServerPacket};

use crate::LANG;

use super::super::World;

impl World {
    pub fn freeze_player(&mut self, victim_name: String, admin_name: String) {
        if self.deny_admin_target(&admin_name, &victim_name, false) {
            return;
        }

        let player = match self.players.handle_by_name(&victim_name) {
            Some(player) => player,
            None => return,
        };

        player.send(
            PacketAction::Close,
            PacketFamily::Walk,
            &WalkCloseServerPacket::new(),
        );

        self.broadcast_server_message(&get_lang_string!(
            &LANG.load().announce_freeze,
            victim = victim_name,
            name = admin_name
        ));
    }
}
