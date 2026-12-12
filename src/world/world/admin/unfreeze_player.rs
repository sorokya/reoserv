use eolib::protocol::net::{PacketAction, PacketFamily, server::WalkOpenServerPacket};

use crate::LANG;

use super::super::World;

impl World {
    pub fn unfreeze_player(&mut self, victim_name: String, admin_name: String) {
        let map_id = self.players.player_id_by_name(&victim_name).and_then(|id| {
            self.players
                .get(&id)
                .and_then(|entry| entry.profile.as_ref())
                .map(|profile| profile.map_id)
        });

        let player = match self.players.handle_by_name(&victim_name) {
            Some(player) => player,
            None => return,
        };

        player.send(
            PacketAction::Open,
            PacketFamily::Walk,
            &WalkOpenServerPacket::new(),
        );

        self.broadcast_to_map_and_admins(
            map_id,
            &get_lang_string!(
                &LANG.load().announce_unfreeze,
                victim = victim_name,
                name = admin_name
            ),
        );
    }
}
