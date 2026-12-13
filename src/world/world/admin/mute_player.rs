use eolib::protocol::net::{PacketAction, PacketFamily, server::TalkSpecServerPacket};

use crate::{LANG, SETTINGS};

use super::super::World;

impl World {
    // TODO: Server side mute?
    // https://github.com/sorokya/reoserv/issues/187
    pub fn mute_player(&mut self, victim_name: String, admin_name: String) {
        if self.deny_admin_target(&admin_name, &victim_name, false) {
            return;
        }

        let player = match self.players.handle_by_name(&victim_name) {
            Some(player) => player,
            None => return,
        };

        // The original tells only the muted player.
        player.send(
            PacketAction::Spec,
            PacketFamily::Talk,
            &TalkSpecServerPacket {
                admin_name: admin_name.to_owned(),
            },
        );

        if !SETTINGS.load().admin.mute_target_only {
            self.broadcast_server_message(&get_lang_string!(
                &LANG.load().announce_mute,
                victim = victim_name,
                name = admin_name
            ));
        }
    }
}
