use eolib::protocol::net::{
    PacketAction, PacketFamily,
    server::{TalkReply, TalkReplyServerPacket, TalkTellServerPacket},
};

use crate::player::PlayerHandle;

use super::super::World;

impl World {
    pub fn send_private_message(&self, player_id: i32, to: &str, message: &str) {
        let (from_name, player) = match self.players.get(&player_id) {
            Some(entry) => match &entry.profile {
                Some(profile) => (profile.name.clone(), entry.handle.clone()),
                None => return,
            },
            None => return,
        };

        match self.players.handle_by_name(to) {
            Some(target) => send_private_message(&from_name, &target, message),
            None => send_player_not_found(&player, to),
        }
    }
}

fn send_private_message(from: &str, to: &PlayerHandle, message: &str) {
    to.send(
        PacketAction::Tell,
        PacketFamily::Talk,
        &TalkTellServerPacket {
            message: message.to_string(),
            player_name: from.to_string(),
        },
    );
}

fn send_player_not_found(player: &PlayerHandle, to: &str) {
    player.send(
        PacketAction::Reply,
        PacketFamily::Talk,
        &TalkReplyServerPacket {
            reply_code: TalkReply::NotFound,
            name: to.to_string(),
        },
    );
}
