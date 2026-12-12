use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use bytes::Bytes;
use chrono::{DateTime, Utc};
use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::{
        Coords,
        net::{
            PacketAction, PacketFamily,
            server::{GuildReply, WarpEffect},
        },
    },
};
use eoplus::Arg;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::timeout;

use crate::{
    character::Character,
    map::MapHandle,
    utils::{LONG_REQUEST_TIMEOUT, REQUEST_TIMEOUT},
    world::WorldHandle,
};

use super::{
    Command, PartyRequest, Socket,
    packet_bus::{IncomingFrame, Outgoing, PlayerConnection},
    player::Player,
};

#[derive(Debug, Clone)]
pub struct PlayerHandle {
    tx: mpsc::UnboundedSender<Command>,
    writer: mpsc::Sender<Outgoing>,
    writer_closed: watch::Receiver<bool>,
    slow_consumer: Arc<AtomicBool>,
}

impl PlayerHandle {
    #[cfg(test)]
    pub(crate) fn test_handle() -> Self {
        let (tx, _rx) = mpsc::unbounded_channel();
        let (writer, _writer_rx) = mpsc::channel(1);
        let (_writer_closed_tx, writer_closed) = watch::channel(false);
        Self {
            tx,
            writer,
            writer_closed,
            slow_consumer: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn new(
        id: i32,
        socket: Socket,
        ip: String,
        connected_at: DateTime<Utc>,
        world: WorldHandle,
        db: crate::db::DbHandle,
        saver: crate::character_saver::CharacterSaverHandle,
    ) -> (Self, UnstartedPlayer) {
        let connection = PlayerConnection::new(socket);
        let writer = connection.writer.clone();
        let writer_closed = connection.writer_closed.clone();

        let (tx, rx) = mpsc::unbounded_channel();
        let player = Player::new(id, connection, ip, connected_at, rx, world, db, saver);

        (
            Self {
                tx,
                writer,
                writer_closed,
                slow_consumer: Arc::new(AtomicBool::new(false)),
            },
            UnstartedPlayer { player },
        )
    }

    /// Waits until the writer task has finished (after draining `Outgoing::Close`).
    pub async fn wait_closed(&self) {
        let mut writer_closed = self.writer_closed.clone();
        let _ = writer_closed.wait_for(|closed| *closed).await;
    }

    pub fn add_guild_creation_player(&self, player_id: i32, name: String) {
        let _ = self
            .tx
            .send(Command::AddGuildCreationPlayer { player_id, name });
    }

    pub fn arena_die(&self, spawn_coords: Coords) {
        let _ = self.tx.send(Command::ArenaDie { spawn_coords });
    }

    pub fn cancel_trade(&self) {
        let _ = self.tx.send(Command::CancelTrade);
    }

    pub fn close(&self, reason: String) {
        let _ = self.tx.send(Command::Close(reason));
    }

    pub fn die(&self) {
        let _ = self.tx.send(Command::Die);
    }

    pub async fn generate_session_id(
        &self,
    ) -> Result<i32, Box<dyn std::error::Error + Send + Sync>> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::GenerateSessionId { respond_to: tx });
        rx.await
            .map_err(|_| -> Box<dyn std::error::Error + Send + Sync> {
                "Failed to generate session id. Channel closed".into()
            })
    }

    pub async fn get_character(
        &self,
    ) -> Result<Box<Character>, Box<dyn std::error::Error + Send + Sync>> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::GetCharacter { respond_to: tx });
        match timeout(REQUEST_TIMEOUT, rx).await {
            Ok(Ok(Ok(character))) => Ok(character),
            Ok(Ok(Err(e))) => Err(Box::new(e)),
            Ok(Err(_)) => Err("Failed to get character. Channel closed".into()),
            Err(_) => Err("Timed out waiting for get character".into()),
        }
    }

    pub async fn get_map(&self) -> Result<MapHandle, Box<dyn std::error::Error + Send + Sync>> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::GetMap { respond_to: tx });
        match timeout(REQUEST_TIMEOUT, rx).await {
            Ok(Ok(Ok(map))) => Ok(map),
            Ok(Ok(Err(e))) => Err(Box::new(e)),
            Ok(Err(_)) => Err("Failed to get map. Channel closed".into()),
            Err(_) => Err("Timed out waiting for get map".into()),
        }
    }

    pub async fn get_player_id(&self) -> Result<i32, Box<dyn std::error::Error + Send + Sync>> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::GetPlayerId { respond_to: tx });
        match timeout(REQUEST_TIMEOUT, rx).await {
            Ok(Ok(player_id)) => Ok(player_id),
            Ok(Err(_)) => Err("Failed to get player id. Channel closed".into()),
            Err(_) => Err("Timed out waiting for get player id".into()),
        }
    }

    pub async fn get_interact_player_id(
        &self,
    ) -> Result<Option<i32>, Box<dyn std::error::Error + Send + Sync>> {
        let (tx, rx) = oneshot::channel();
        let _ = self
            .tx
            .send(Command::GetInteractPlayerId { respond_to: tx });
        match timeout(REQUEST_TIMEOUT, rx).await {
            Ok(Ok(id)) => Ok(id),
            Ok(Err(_)) => Err("Failed to get interact player id. Channel closed".into()),
            Err(_) => Err("Timed out waiting for get interact player id".into()),
        }
    }

    pub async fn is_trade_accepted(
        &self,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::IsTradeAccepted { respond_to: tx });
        match timeout(REQUEST_TIMEOUT, rx).await {
            Ok(Ok(accepted)) => Ok(accepted),
            Ok(Err(_)) => Err("Failed to check if trade accepted. Channel closed".into()),
            Err(_) => Err("Timed out waiting for trade accepted check".into()),
        }
    }

    pub fn quest_action(&self, action: String, args: Vec<Arg>) {
        let _ = self.tx.send(Command::QuestAction { action, args });
    }

    pub fn request_warp(
        &self,
        map_id: i32,
        coords: Coords,
        local: bool,
        animation: Option<WarpEffect>,
    ) {
        let _ = self.tx.send(Command::RequestWarp {
            map_id,
            coords,
            local,
            animation,
        });
    }

    pub fn send_guild_reply(&self, guild_reply: GuildReply) {
        let _ = self.tx.send(Command::SendGuildReply(guild_reply));
    }

    pub fn send_server_message(&self, message: &str) {
        let _ = self.tx.send(Command::SendServerMessage(message.to_owned()));
    }

    pub fn send_buf(&self, action: PacketAction, family: PacketFamily, buf: Bytes) {
        // Framing and encryption happen in the writer task; just enqueue the
        // shared payload so broadcasting stays cheap in the sender's context.
        match self.writer.try_send(Outgoing::Packet {
            action,
            family,
            data: buf,
        }) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => self.close_slow_consumer(),
            Err(mpsc::error::TrySendError::Closed(_)) => {}
        }
    }

    pub async fn send_buf_await(
        &self,
        action: PacketAction,
        family: PacketFamily,
        buf: Bytes,
    ) -> Result<(), String> {
        match timeout(
            LONG_REQUEST_TIMEOUT,
            self.writer.send(Outgoing::Packet {
                action,
                family,
                data: buf,
            }),
        )
        .await
        {
            Ok(Ok(())) => Ok(()),
            Ok(Err(_)) => Err("Failed to send packet. Channel closed".to_string()),
            Err(_) => {
                self.close_slow_consumer();
                Err("Timed out waiting for send packet".to_string())
            }
        }
    }

    fn close_slow_consumer(&self) {
        if !self.slow_consumer.swap(true, Ordering::Relaxed) {
            tracing::warn!("player command queue is full, closing connection as a slow consumer");
            self.close("slow consumer".to_string());
        }
    }

    pub fn send<T>(&self, action: PacketAction, family: PacketFamily, packet: &T)
    where
        T: EoSerialize,
    {
        let mut writer = EoWriter::new();

        if let Err(e) = packet.serialize(&mut writer) {
            tracing::error!("Failed to serialize packet: {}", e);
            return;
        }

        self.send_buf(action, family, writer.to_byte_array());
    }

    pub fn set_board_id(&self, board_id: i32) {
        let _ = self.tx.send(Command::SetBoardId(board_id));
    }

    pub fn set_chest_index(&self, index: usize) {
        let _ = self.tx.send(Command::SetChestIndex(index));
    }

    pub fn set_interact_npc_index(&self, index: i32) {
        let _ = self.tx.send(Command::SetInteractNpcIndex(index));
    }

    pub fn set_interact_player_id(&self, id: Option<i32>) {
        let _ = self.tx.send(Command::SetInteractPlayerId(id));
    }

    pub fn set_party_request(&self, request: PartyRequest) {
        let _ = self.tx.send(Command::SetPartyRequest(request));
    }

    pub fn set_sleep_cost(&self, cost: i32) {
        let _ = self.tx.send(Command::SetSleepCost(cost));
    }

    pub fn set_trade_accepted(&self, accepted: bool) {
        let _ = self.tx.send(Command::SetTradeAccepted(accepted));
    }

    pub fn set_trading(&self, trading: bool) {
        let _ = self.tx.send(Command::SetTrading(trading));
    }

    pub fn show_captcha(&self, experience: i32) {
        let _ = self.tx.send(Command::ShowCaptcha { experience });
    }

    pub fn tick(&self) {
        let _ = self.tx.send(Command::Tick);
    }

    pub fn update_chest_content(&self, chest_index: usize, buf: Bytes) {
        let _ = self
            .tx
            .send(Command::UpdateChestContent { chest_index, buf });
    }

    pub fn update_party_hp(&self, hp_percentage: i32) {
        let _ = self.tx.send(Command::UpdatePartyHP { hp_percentage });
    }

    pub fn update_guild_tag(&self, guild_tag: &Option<String>) {
        let _ = self.tx.send(Command::UpdateGuildTag(guild_tag.clone()));
    }
}

/// A player actor that has been built but not yet started. Register its handle with the
/// world (`WorldHandle::add_player`) before calling [`UnstartedPlayer::start`]: the actor's
/// `drop_player` on disconnect then always reaches the world after the `add_player`, so a
/// connection that closes immediately cannot leave a stale directory entry or leak its id.
#[must_use = "the player actor only runs once `start` is called"]
pub struct UnstartedPlayer {
    player: Player,
}

impl UnstartedPlayer {
    pub fn start(self) {
        tokio::spawn(run_player(self.player));
    }
}

async fn run_player(mut player: Player) {
    let span = player.span.clone();
    let _enter = span.enter();

    loop {
        tokio::select! {
            result = player.packets.recv() => match result {
                Some(IncomingFrame::Frame(raw)) => match player.bus.process_frame(raw) {
                    Ok(packet) => player.handle_packet(packet).await,
                    // process_frame only fails on malformed framing.
                    Err(e) => player.close_malformed(format!("{}", e)).await,
                },
                Some(IncomingFrame::Error(e)) => {
                    match e.kind() {
                        std::io::ErrorKind::BrokenPipe => {
                            player.close("Closed by peer".to_string()).await;
                        },
                        // A bad packet length or over-long frame is malformed traffic.
                        std::io::ErrorKind::InvalidData => {
                            player.close_malformed(format!("{}", e)).await;
                        },
                        _ => {
                            player.close(format!("{}", e)).await;
                        }
                    }
                },
                None => {
                    player.close("Closed by peer".to_string()).await;
                }
            },
            Some(command) = player.rx.recv() => {
                player.handle_command(command).await;
            }
        }

        if player.closed {
            break;
        }

        if player.bus.overflowed {
            player.close("slow consumer".to_string()).await;
            break;
        }
    }

    player.reader_task.abort();

    match player.writer.try_send(Outgoing::Close) {
        Ok(()) => {}
        Err(mpsc::error::TrySendError::Full(_)) => {
            // The client is not reading and the queue is full, so there is no
            // room for Close. Give the writer a short grace period to drain,
            // then abort it rather than leaking the connection.
            let writer_task = player.writer_task;
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                writer_task.abort();
            });
        }
        Err(mpsc::error::TrySendError::Closed(_)) => {}
    }
}
