use eolib::protocol::net::{
    PacketAction, PacketFamily,
    server::{
        InitInitServerPacket, InitInitServerPacketReplyCodeData,
        InitInitServerPacketReplyCodeDataPlayersList, InitReply, OnlinePlayer, PlayersList,
    },
};

use crate::SETTINGS;
use crate::utils::pad_string;

use super::World;

impl World {
    pub fn request_player_list(&self, player_id: i32) {
        let player = match self.players.get(&player_id) {
            Some(entry) => &entry.handle,
            None => return,
        };

        let mut players = Vec::with_capacity(self.players.len());

        for (online_player_id, entry) in self.players.iter() {
            let profile = match &entry.profile {
                Some(profile) => profile,
                None => continue,
            };

            if SETTINGS.load().admin.hides_online(profile.hidden) {
                continue;
            }

            let in_party = self
                .parties
                .iter()
                .any(|p| p.leader == *online_player_id || p.members.contains(online_player_id));

            players.push(OnlinePlayer {
                name: profile.name.clone(),
                title: profile.title.clone().unwrap_or_default(),
                level: profile.level,
                icon: profile.get_icon(in_party),
                class_id: profile.class,
                guild_tag: pad_string(&profile.guild_tag.clone().unwrap_or_default(), 3),
            });
        }

        player.send(
            PacketAction::Init,
            PacketFamily::Init,
            &InitInitServerPacket {
                reply_code: InitReply::PlayersList,
                reply_code_data: Some(InitInitServerPacketReplyCodeData::PlayersList(
                    InitInitServerPacketReplyCodeDataPlayersList {
                        players_list: PlayersList { players },
                    },
                )),
            },
        );
    }
}
