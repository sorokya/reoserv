use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::net::{
        PacketAction, PacketFamily,
        server::{
            AdminInteractReplyServerPacket, AdminInteractReplyServerPacketMessageTypeData,
            AdminInteractReplyServerPacketMessageTypeDataReport, AdminMessageType,
        },
    },
};

use super::super::World;
use crate::{SETTINGS, db::insert_params, utils::capitalize};

impl World {
    pub fn report_player(&self, player_id: i32, reportee_name: String, message: String) {
        let profile = match self.players.get(&player_id).and_then(|entry| {
            entry
                .profile
                .as_ref()
                .map(|profile| (profile.id, profile.name.clone()))
        }) {
            Some(profile) => profile,
            None => return,
        };

        self.notify_report_to_online_admins(&profile.1, &message, &reportee_name);

        self.add_report_to_admin_board(profile.0, profile.1, message, reportee_name);
    }

    fn notify_report_to_online_admins(
        &self,
        player_name: &str,
        message: &str,
        reportee_name: &str,
    ) {
        let packet = AdminInteractReplyServerPacket {
            message_type: AdminMessageType::Report,
            message_type_data: Some(AdminInteractReplyServerPacketMessageTypeData::Report(
                AdminInteractReplyServerPacketMessageTypeDataReport {
                    player_name: player_name.to_owned(),
                    message: message.to_owned(),
                    reportee_name: reportee_name.to_owned(),
                },
            )),
        };

        let mut writer = EoWriter::new();

        if let Err(e) = packet.serialize(&mut writer) {
            tracing::error!("Failed to serialize AdminInteractReplyServerPacket: {}", e);
            return;
        }

        let buf = writer.to_byte_array();

        for entry in self.players.values() {
            if let Some(profile) = &entry.profile
                && profile.name != player_name
                && i32::from(profile.admin_level) >= 1
            {
                entry.handle.send_buf(
                    PacketAction::Reply,
                    PacketFamily::AdminInteract,
                    buf.clone(),
                );
            }
        }
    }

    fn add_report_to_admin_board(
        &self,
        character_id: i32,
        player_name: String,
        message: String,
        reportee_name: String,
    ) {
        let db = self.db.clone();
        tokio::spawn(async move {
            if let Err(e) = db
                .execute(&insert_params(
                    include_str!("../../../sql/create_board_post.sql"),
                    &[
                        ("board_id", &SETTINGS.load().board.admin_board),
                        ("character_id", &character_id),
                        (
                            "subject",
                            &format!(
                                "[Report] {} reports {}",
                                capitalize(&player_name),
                                capitalize(&reportee_name)
                            ),
                        ),
                        ("body", &message),
                    ],
                ))
                .await
            {
                tracing::error!("Failed to add report to admin board: {}", e);
            }
        });
    }
}
