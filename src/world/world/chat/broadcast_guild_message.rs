use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::net::{PacketAction, PacketFamily, server::TalkRequestServerPacket},
};

use super::super::World;

impl World {
    /// Broadcasts a guild chat message on behalf of the player with the given player id.
    ///
    /// The guild tag and character name are read from the world's player directory. Players
    /// without a guild are ignored, matching the old behaviour.
    pub fn broadcast_guild_message_from_player(&self, player_id: i32, message: &str) {
        let profile = match self
            .players
            .get(&player_id)
            .and_then(|entry| entry.profile.as_ref())
        {
            Some(profile) => profile,
            None => return,
        };

        let guild_tag = match &profile.guild_tag {
            Some(guild_tag) => guild_tag.clone(),
            None => return,
        };

        self.broadcast_guild_message(
            Some(player_id),
            guild_tag,
            profile.name.clone(),
            message.to_string(),
        );
    }

    pub fn broadcast_guild_message(
        &self,
        player_id: Option<i32>,
        guild_tag: String,
        name: String,
        message: String,
    ) {
        if let Some(members) = self.guilds.get(&guild_tag) {
            let packet = TalkRequestServerPacket {
                player_name: name,
                message,
            };

            let mut writer = EoWriter::new();

            if let Err(e) = packet.serialize(&mut writer) {
                tracing::error!("Error serializing TalkRequestServerPacket: {}", e);
                return;
            }

            let buf = writer.to_byte_array();

            members
                .iter()
                .filter(|member_id| player_id != Some(**member_id))
                .for_each(|member_id| {
                    if let Some(entry) = self.players.get(member_id) {
                        entry.handle.send_buf(
                            PacketAction::Request,
                            PacketFamily::Talk,
                            buf.clone(),
                        );
                    }
                });
        }
    }
}
