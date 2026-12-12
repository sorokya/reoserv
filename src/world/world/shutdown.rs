use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::net::{PacketAction, PacketFamily, server::MessageCloseServerPacket},
};
use tokio::sync::oneshot;

use super::World;

impl World {
    pub async fn shutdown(&mut self, respond_to: oneshot::Sender<()>) {
        // Persist characters before telling clients to disconnect. Player tasks save again when
        // their connections close, but the runtime may exit before those saves finish.
        self.save_all().await;

        let packet = MessageCloseServerPacket::new();
        let mut writer = EoWriter::new();

        if let Err(e) = packet.serialize(&mut writer) {
            tracing::error!("Failed to serialize MessageCloseServerPacket: {}", e);
            let _ = respond_to.send(());
            return;
        }

        let buf = writer.to_byte_array();
        let sends = self.players.values().map(|entry| {
            entry
                .handle
                .send_buf_await(PacketAction::Close, PacketFamily::Message, buf.clone())
        });
        let results = futures::future::join_all(sends).await;
        for result in results {
            if let Err(e) = result {
                tracing::error!("Failed to send shutdown packet to player: {}", e);
            }
        }

        let _ = respond_to.send(());
    }
}
