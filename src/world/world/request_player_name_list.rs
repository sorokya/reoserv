use eolib::protocol::net::{
    PacketAction, PacketFamily,
    server::{
        InitInitServerPacket, InitInitServerPacketReplyCodeData,
        InitInitServerPacketReplyCodeDataPlayersListFriends, InitReply, PlayersListFriends,
    },
};

use super::World;
use crate::SETTINGS;

impl World {
    pub fn request_player_name_list(&self, player_id: i32) {
        let player = match self.players.get(&player_id) {
            Some(entry) => &entry.handle,
            None => return,
        };

        let mut players = Vec::with_capacity(self.players.len());

        for entry in self.players.values() {
            if let Some(profile) = &entry.profile
                && !SETTINGS.load().admin.hides_online(profile.hidden)
            {
                players.push(profile.name.clone());
            }
        }

        let packet = InitInitServerPacket {
            reply_code: InitReply::PlayersListFriends,
            reply_code_data: Some(InitInitServerPacketReplyCodeData::PlayersListFriends(
                InitInitServerPacketReplyCodeDataPlayersListFriends {
                    players_list: PlayersListFriends { players },
                },
            )),
        };

        player.send(PacketAction::Init, PacketFamily::Init, &packet);
    }
}
