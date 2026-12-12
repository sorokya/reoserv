use std::time::Duration;

use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::net::{PacketAction, PacketFamily, server::MessageCloseServerPacket},
};
use tokio::sync::oneshot;

use super::World;

/// Upper bound on how long shutdown waits for players' writer tasks to drain.
const WRITER_DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

impl World {
    pub async fn shutdown(&mut self, respond_to: oneshot::Sender<()>) {
        // (a) Persist characters before telling clients to disconnect. Player tasks save
        // again when their connections close, but the runtime may exit before those saves
        // finish.
        self.save_all().await;

        let packet = MessageCloseServerPacket::new();
        let mut writer = EoWriter::new();

        if let Err(e) = packet.serialize(&mut writer) {
            tracing::error!("Failed to serialize MessageCloseServerPacket: {}", e);
            let _ = respond_to.send(());
            return;
        }

        let buf = writer.to_byte_array();
        let players = self
            .players
            .values()
            .map(|entry| entry.handle.clone())
            .collect::<Vec<_>>();

        // (b) Enqueue the close packet for every player first, then ask each player to
        // close. The player actor enqueues `Outgoing::Close` only after it finishes
        // closing, so the writer always sends the packet before it shuts down.
        let sends = players.iter().map(|handle| {
            handle.send_buf_await(PacketAction::Close, PacketFamily::Message, buf.clone())
        });
        let results = futures::future::join_all(sends).await;
        for result in results {
            if let Err(e) = result {
                tracing::error!("Failed to send shutdown packet to player: {}", e);
            }
        }

        for handle in &players {
            handle.close("Server shutting down".to_string());
        }

        // (c) Wait for each writer to drain `Outgoing::Close` and exit. Bound the whole
        // wait so one stuck client cannot stall shutdown.
        let writers_closed = async {
            let waits = players.iter().map(|handle| handle.wait_closed());
            futures::future::join_all(waits).await;
        };

        if tokio::time::timeout(WRITER_DRAIN_TIMEOUT, writers_closed)
            .await
            .is_err()
        {
            tracing::warn!("Timed out waiting for player writers to drain during shutdown");
        }

        let _ = respond_to.send(());
    }
}
