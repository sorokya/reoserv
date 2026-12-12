use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use eolib::protocol::net::{PacketAction, PacketFamily, Version, server::GuildReplyServerPacket};
use eolib::rng::Rng;
use tokio::{
    sync::mpsc::{self, UnboundedReceiver},
    task::JoinHandle,
};

use crate::{
    SETTINGS, character::Character, character_saver::CharacterSaverHandle,
    errors::InvalidStateError, map::MapHandle, utils::new_seeded_rng, world::WorldHandle,
};

use super::{
    Captcha, ClientState, Command, PartyRequest, WarpSession,
    packet_bus::{IncomingFrame, Outgoing, PacketBus, PlayerConnection},
};

/// Per-player chat token buckets, refilled lazily after the configured window.
///
/// The counters live in the player actor so spending a token never needs a
/// round-trip to the map or world actor.
#[derive(Debug)]
pub struct ChatBudget {
    pub(crate) local_tokens: i32,
    pub(crate) global_tokens: i32,
    pub(crate) window_start: Instant,
}

pub struct Player {
    pub id: i32,
    pub span: tracing::Span,
    pub rx: UnboundedReceiver<Command>,
    pub packets: mpsc::Receiver<IncomingFrame>,
    pub reader_task: JoinHandle<()>,
    pub writer: mpsc::Sender<Outgoing>,
    pub writer_task: JoinHandle<()>,
    pub bus: PacketBus,
    pub world: WorldHandle,
    pub map: Option<MapHandle>,
    account_id: i32,
    db: crate::db::DbHandle,
    saver: CharacterSaverHandle,
    pub state: ClientState,
    ip: String,
    pub connected_at: DateTime<Utc>,
    pub closed: bool,
    login_attempts: i32,
    character: Option<Character>,
    character_id: Option<i32>,
    character_name: Option<String>,
    guild_tag: Option<String>,
    session_id: Option<i32>,
    interact_npc_index: Option<i32>,
    interact_player_id: Option<i32>,
    board_id: Option<i32>,
    chest_index: Option<usize>,
    warp_session: Option<WarpSession>,
    trading: bool,
    trade_accepted: bool,
    sleep_cost: Option<i32>,
    party_request: PartyRequest,
    ping_ticks: i32,
    guild_create_members: Vec<i32>,
    version: Version,
    email_pin: Option<String>,
    captcha: Option<Captcha>,
    timestamp: i32,
    spell_id: Option<i32>,
    spell_expected_timestamp: Option<i32>,
    rng: Rng,
    drop_budget: DropBudget,
    chat_budget: ChatBudget,
}

struct DropBudget {
    remaining: i32,
    window_start: Instant,
}

impl Default for DropBudget {
    fn default() -> Self {
        Self {
            remaining: -1,
            window_start: Instant::now(),
        }
    }
}

impl DropBudget {
    fn try_consume(&mut self, now: Instant, budget: i32, window: Duration) -> bool {
        if budget <= 0 {
            return true;
        }

        if self.remaining < 0 || now.duration_since(self.window_start) >= window {
            self.remaining = budget;
            self.window_start = now;
        }

        if self.remaining > 0 {
            self.remaining -= 1;
            true
        } else {
            false
        }
    }
}

mod account;
mod arena_die;
mod cancel_trade;
mod close;
mod die;
mod enter_game;
mod generate_session_id;
mod get_ban_duration;
mod get_file;
mod get_welcome_request_data;
mod handlers;
#[macro_use]
mod guild;
mod generate_email_pin;
mod history;
mod ping;
mod quest_action;
mod request_warp;
mod send_server_message;
mod show_captcha;
mod take_session_id;
mod tick;
mod update_captcha;
mod update_chest_content;

impl Player {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: i32,
        connection: PlayerConnection,
        ip: String,
        connected_at: DateTime<Utc>,
        rx: UnboundedReceiver<Command>,
        world: WorldHandle,
        db: crate::db::DbHandle,
        saver: CharacterSaverHandle,
    ) -> Self {
        let PlayerConnection {
            packets,
            reader_task,
            writer,
            writer_task,
            writer_closed: _,
            server_enryption_multiple,
            is_websocket,
        } = connection;

        let span = tracing::info_span!(
            "player_session",
            player_id = id,
            ip = %ip,
            character_id = tracing::field::Empty,
            character_name = tracing::field::Empty,
            admin_level = tracing::field::Empty,
        );
        let chat_budget = {
            let settings = SETTINGS.load();
            ChatBudget {
                local_tokens: settings.chat.local_budget,
                global_tokens: settings.chat.global_budget,
                window_start: Instant::now(),
            }
        };

        Self {
            id,
            span,
            packets,
            reader_task,
            writer: writer.clone(),
            writer_task,
            bus: PacketBus::new(writer, server_enryption_multiple, is_websocket),
            connected_at,
            rx,
            world,
            db,
            saver,
            map: None,
            closed: false,
            account_id: 0,
            state: ClientState::Uninitialized,
            login_attempts: 0,
            ip,
            character: None,
            character_id: None,
            character_name: None,
            guild_tag: None,
            warp_session: None,
            session_id: None,
            interact_npc_index: None,
            interact_player_id: None,
            board_id: None,
            chest_index: None,
            trading: false,
            trade_accepted: false,
            sleep_cost: None,
            party_request: PartyRequest::None,
            ping_ticks: 0,
            guild_create_members: Vec::new(),
            version: Version::default(),
            email_pin: None,
            captcha: None,
            timestamp: 0,
            spell_id: None,
            spell_expected_timestamp: None,
            rng: new_seeded_rng(),
            drop_budget: DropBudget::default(),
            chat_budget,
        }
    }

    pub fn record_character(&self, character: &Character) {
        self.span.record("character_id", character.id);
        self.span.record("character_name", character.name.as_str());
        self.span
            .record("admin_level", i32::from(character.admin_level));
    }

    pub fn set_state(&mut self, state: ClientState) {
        self.state = state;
        self.world.set_player_state(self.id, state);
    }

    pub async fn handle_command(&mut self, command: Command) {
        match command {
            Command::AddGuildCreationPlayer { player_id, name } => {
                self.add_guild_creation_player(player_id, name).await
            }
            Command::ArenaDie { spawn_coords } => self.arena_die(spawn_coords).await,
            Command::CancelTrade => self.cancel_trade().await,
            Command::Close(reason) => self.close(reason).await,
            Command::Die => self.die().await,
            Command::GenerateSessionId { respond_to } => {
                let _ = respond_to.send(self.generate_session_id());
            }
            Command::GetCharacter { respond_to } => {
                if let Some(character) = self.character.as_ref() {
                    let _ = respond_to.send(Ok(Box::new(character.to_owned())));
                } else if let Some(map) = self.map.as_ref() {
                    // Don't block the player actor on a busy map: fetch the character from
                    // the map in a detached task and answer the caller when it comes back.
                    let map = map.to_owned();
                    let player_id = self.id;
                    let state = self.state;
                    tokio::spawn(async move {
                        match map.get_character(player_id).await {
                            Ok(Some(character)) => {
                                let _ = respond_to.send(Ok(character));
                            }
                            Ok(None) => {
                                let _ = respond_to
                                    .send(Err(InvalidStateError::new(ClientState::InGame, state)));
                            }
                            Err(e) => {
                                tracing::warn!("Failed to get character: {}", e);
                                let _ = respond_to
                                    .send(Err(InvalidStateError::new(ClientState::InGame, state)));
                            }
                        }
                    });
                } else {
                    let _ = respond_to
                        .send(Err(InvalidStateError::new(ClientState::InGame, self.state)));
                }
            }
            Command::GetMap { respond_to } => {
                if let Some(map) = self.map.as_ref() {
                    let _ = respond_to.send(Ok(map.to_owned()));
                } else {
                    let _ = respond_to
                        .send(Err(InvalidStateError::new(ClientState::InGame, self.state)));
                }
            }
            Command::GetPlayerId { respond_to } => {
                let _ = respond_to.send(self.id);
            }
            Command::GetInteractPlayerId { respond_to } => {
                let _ = respond_to.send(self.interact_player_id);
            }
            Command::IsTradeAccepted { respond_to } => {
                let _ = respond_to.send(self.trade_accepted);
            }
            Command::QuestAction { action, args } => self.quest_action(action, args).await,
            Command::RequestWarp {
                map_id,
                coords,
                local,
                animation,
            } => self.request_warp(map_id, coords, local, animation).await,
            Command::SendGuildReply(reply_code) => {
                let _ = self
                    .bus
                    .send(
                        PacketAction::Reply,
                        PacketFamily::Guild,
                        GuildReplyServerPacket {
                            reply_code,
                            reply_code_data: None,
                        },
                    )
                    .await;
            }
            Command::SendServerMessage(message) => self.send_server_message(&message).await,
            Command::SetBoardId(board_id) => {
                self.board_id = Some(board_id);
            }
            Command::SetChestIndex(index) => {
                self.chest_index = Some(index);
            }
            Command::SetInteractNpcIndex(index) => {
                self.interact_npc_index = Some(index);
            }
            Command::SetInteractPlayerId(id) => {
                self.interact_player_id = id;
            }
            Command::SetPartyRequest(request) => {
                self.party_request = request;
                self.world.set_player_party_request(self.id, request);
            }
            Command::SetSleepCost(cost) => {
                self.sleep_cost = Some(cost);
            }
            Command::SetTradeAccepted(accepted) => {
                self.trade_accepted = accepted;
            }
            Command::SetTrading(trading) => {
                self.trading = trading;
            }
            Command::ShowCaptcha { experience } => self.show_captcha(experience).await,
            Command::Tick => self.tick().await,
            Command::UpdateChestContent { chest_index, buf } => {
                self.update_chest_content(chest_index, buf).await;
            }
            Command::UpdatePartyHP { hp_percentage } => {
                if self.state == ClientState::InGame {
                    self.world.update_party_hp(self.id, hp_percentage);
                }
            }
            Command::UpdateGuildTag(guild_tag) => {
                self.guild_tag = guild_tag;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DropBudget;
    use std::time::{Duration, Instant};

    #[test]
    fn drop_budget_allows_initial_budget_then_refuses() {
        let start = Instant::now();
        let mut budget = DropBudget {
            remaining: -1,
            window_start: start,
        };

        for _ in 0..3 {
            assert!(budget.try_consume(start, 3, Duration::from_secs(60)));
        }
        assert!(!budget.try_consume(start, 3, Duration::from_secs(60)));
    }

    #[test]
    fn drop_budget_refills_after_window() {
        let start = Instant::now();
        let mut budget = DropBudget {
            remaining: -1,
            window_start: start,
        };

        assert!(budget.try_consume(start, 1, Duration::from_secs(60)));
        assert!(!budget.try_consume(start, 1, Duration::from_secs(60)));

        let refilled = start + Duration::from_secs(60);
        assert!(budget.try_consume(refilled, 1, Duration::from_secs(60)));
        assert!(!budget.try_consume(refilled, 1, Duration::from_secs(60)));
    }

    #[test]
    fn drop_budget_zero_is_unlimited() {
        let start = Instant::now();
        let mut budget = DropBudget {
            remaining: -1,
            window_start: start,
        };

        for _ in 0..1000 {
            assert!(budget.try_consume(start, 0, Duration::from_secs(60)));
        }
    }
}
