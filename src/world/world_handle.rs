use chrono::{DateTime, Utc};
use eolib::protocol::net::{PartyRequestType, server::PartyExpShare};
use std::{
    collections::HashMap,
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;

use crate::{
    character::Character,
    deep::DialogLine,
    player::{ClientState, PartyRequest, PlayerHandle},
    utils::REQUEST_TIMEOUT,
};

use super::{
    Command, Party, PlayerIdAllocator, PlayerProfile,
    kill_counters::{count_kill, kill_count_key},
    world::World,
};

#[derive(Debug, Clone)]
pub struct WorldHandle {
    tx: mpsc::UnboundedSender<Command>,
    pub is_alive: bool,
    tick_pending: Arc<AtomicBool>,
    player_id_allocator: Arc<PlayerIdAllocator>,
    party_members: Arc<RwLock<HashMap<i32, Vec<i32>>>>,
    kill_counters: Arc<RwLock<HashMap<String, i32>>>,
}

impl WorldHandle {
    pub fn new(
        db: crate::db::DbHandle,
        saver: crate::character_saver::CharacterSaverHandle,
    ) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let tick_pending = Arc::new(AtomicBool::new(false));
        let player_id_allocator = Arc::new(PlayerIdAllocator::new());
        let party_members = Arc::new(RwLock::new(HashMap::new()));
        let kill_counters = Arc::new(RwLock::new(HashMap::new()));
        let world = World::new(
            rx,
            db,
            saver,
            tick_pending.clone(),
            player_id_allocator.clone(),
            party_members.clone(),
            kill_counters.clone(),
        );
        tokio::spawn(run_world(world));

        Self {
            tx,
            is_alive: true,
            tick_pending,
            player_id_allocator,
            party_members,
            kill_counters,
        }
    }

    pub fn player_id_allocator(&self) -> Arc<PlayerIdAllocator> {
        self.player_id_allocator.clone()
    }

    /// The party members of an online player, read synchronously so map
    /// handlers do not have to wait on the world actor.
    pub fn get_party_member_ids(&self, player_id: i32) -> Vec<i32> {
        self.party_members
            .read()
            .map(|cache| cache.get(&player_id).cloned().unwrap_or_default())
            .unwrap_or_default()
    }

    /// The day's kill count for a character, read synchronously so map handlers
    /// and player commands do not wait on the world actor.
    pub fn get_kill_count(&self, name: &str) -> i32 {
        self.kill_counters
            .read()
            .map(|counters| counters.get(&kill_count_key(name)).copied().unwrap_or(0))
            .unwrap_or(0)
    }

    /// Counts one kill toward the day's limit and returns the experience it
    /// earns, using the same shared table the world clears at midnight.
    pub fn record_kill(&self, name: &str, max_kills: i32, experience: i32) -> i32 {
        if max_kills <= 0 {
            return experience;
        }

        let key = kill_count_key(name);
        let mut counters = match self.kill_counters.write() {
            Ok(counters) => counters,
            Err(_) => return experience,
        };
        let count = counters.entry(key).or_insert(0);
        count_kill(count, max_kills, experience)
    }

    pub fn accept_party_request(
        &self,
        player_id: i32,
        target_player_id: i32,
        request_type: PartyRequestType,
    ) {
        let _ = self.tx.send(Command::AcceptPartyRequest {
            player_id,
            target_player_id,
            request_type,
        });
    }

    pub fn add_logged_in_account(&self, account_id: i32) {
        let _ = self.tx.send(Command::AddLoggedInAccount { account_id });
    }

    pub fn add_pending_login(&self, account_id: i32) {
        let _ = self.tx.send(Command::AddPendingLogin { account_id });
    }

    pub fn remove_pending_login(&self, account_id: i32) {
        let _ = self.tx.send(Command::RemovePendingLogin { account_id });
    }

    pub fn add_character(
        &self,
        player_id: i32,
        name: String,
        guild_tag: Option<String>,
        hdid: String,
    ) {
        let _ = self.tx.send(Command::AddCharacter {
            player_id,
            name,
            guild_tag,
            hdid,
        });
    }

    pub fn add_guild_member(&self, player_id: i32, guild_tag: String) {
        let _ = self.tx.send(Command::AddGuildMember {
            player_id,
            guild_tag,
        });
    }

    pub async fn add_connection(&self, ip: &str) -> Result<(), String> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::AddConnection {
            ip: ip.to_string(),
            respond_to: tx,
        });
        rx.await
            .map_err(|_| "Failed to add connection. Channel closed".to_string())
    }

    /// Fire-and-forget: block an IP for sending malformed traffic. Callers in the
    /// player actor must not wait on the world.
    pub fn block_ip_for_malformed_packet(&self, ip: &str) {
        let _ = self
            .tx
            .send(Command::BlockIpForMalformedPacket { ip: ip.to_string() });
    }

    pub fn add_player(&self, player_id: i32, player: PlayerHandle) -> Result<(), String> {
        self.tx
            .send(Command::AddPlayer { player_id, player })
            .map_err(|_| "Failed to add player. Channel closed".to_string())
    }

    pub fn ban_player(
        &self,
        victim_name: String,
        duration: String,
        admin_name: String,
        silent: bool,
    ) {
        let _ = self.tx.send(Command::BanPlayer {
            victim_name,
            duration,
            admin_name,
            silent,
        });
    }

    pub fn broadcast_admin_message_from_player(&self, player_id: i32, message: String) {
        let _ = self
            .tx
            .send(Command::BroadcastAdminMessageFromPlayer { player_id, message });
    }

    pub fn broadcast_announcement_from_player(&self, player_id: i32, message: String) {
        let _ = self
            .tx
            .send(Command::BroadcastAnnouncementFromPlayer { player_id, message });
    }

    pub fn broadcast_global_message_from_player(&self, player_id: i32, message: String) {
        let _ = self
            .tx
            .send(Command::BroadcastGlobalMessageFromPlayer { player_id, message });
    }

    pub fn broadcast_party_message(&self, player_id: i32, message: String) {
        let _ = self
            .tx
            .send(Command::BroadcastPartyMessage { player_id, message });
    }

    pub fn broadcast_guild_message_from_player(&self, player_id: i32, message: String) {
        let _ = self
            .tx
            .send(Command::BroadcastGuildMessageFromPlayer { player_id, message });
    }

    pub fn disband_guild(&self, guild_tag: String) {
        let _ = self.tx.send(Command::DisbandGuild { guild_tag });
    }

    pub fn drop_player(
        &self,
        player_id: i32,
        ip: String,
        account_id: i32,
        character_name: &Option<String>,
        guild_tag: &Option<String>,
    ) {
        let _ = self.tx.send(Command::DropPlayer {
            player_id,
            ip,
            account_id,
            character_name: character_name.clone(),
            guild_tag: guild_tag.clone(),
        });
    }

    pub fn find_player(&self, player_id: i32, name: String) {
        let _ = self.tx.send(Command::FindPlayer { player_id, name });
    }

    pub fn free_player(&self, victim_name: String) {
        let _ = self.tx.send(Command::FreePlayer { victim_name });
    }

    pub fn freeze_player(&self, victim_name: String, admin_name: String) {
        let _ = self.tx.send(Command::FreezePlayer {
            victim_name,
            admin_name,
        });
    }

    pub async fn get_character_by_name(
        &self,
        name: &str,
    ) -> Result<Box<Character>, Box<dyn std::error::Error + Send + Sync>> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::GetCharacterByName {
            name: name.to_owned(),
            respond_to: tx,
        });
        match timeout(REQUEST_TIMEOUT, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err("Failed to get character by name. Channel closed".into()),
            Err(_) => Err("Timed out waiting for get character by name".into()),
        }
    }

    pub async fn get_connection_count(&self) -> Result<i32, String> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::GetConnectionCount { respond_to: tx });
        timeout(REQUEST_TIMEOUT, rx)
            .await
            .map_err(|_| "Timed out waiting for connection count".to_string())?
            .map_err(|_| "Failed to get connection count. Channel closed".to_string())
    }

    pub async fn get_ip_connection_count(&self, ip: &str) -> Result<i32, String> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::GetIpConnectionCount {
            ip: ip.to_string(),
            respond_to: tx,
        });
        timeout(REQUEST_TIMEOUT, rx)
            .await
            .map_err(|_| "Timed out waiting for IP connection count".to_string())?
            .map_err(|_| "Failed to get IP connection count. Channel closed".to_string())
    }

    pub async fn get_ip_last_connect(&self, ip: &str) -> Result<Option<DateTime<Utc>>, String> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::GetIpLastConnect {
            ip: ip.to_string(),
            respond_to: tx,
        });
        timeout(REQUEST_TIMEOUT, rx)
            .await
            .map_err(|_| "Timed out waiting for IP last connect".to_string())?
            .map_err(|_| "Failed to get IP last connect. Channel closed".to_string())
    }

    pub async fn is_ip_blocked(&self, ip: &str) -> Result<bool, String> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::IsIpBlocked {
            ip: ip.to_string(),
            respond_to: tx,
        });
        timeout(REQUEST_TIMEOUT, rx)
            .await
            .map_err(|_| "Timed out waiting for IP block check".to_string())?
            .map_err(|_| "Failed to check if IP is blocked. Channel closed".to_string())
    }

    pub async fn get_start_time(&self) -> Result<i64, String> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::GetStartTime { respond_to: tx });
        timeout(REQUEST_TIMEOUT, rx)
            .await
            .map_err(|_| "Timed out waiting for start time".to_string())?
            .map_err(|_| "Failed to get start time. Channel closed".to_string())
    }

    pub async fn get_player(&self, player_id: i32) -> Result<Option<PlayerHandle>, String> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::GetPlayer {
            player_id,
            respond_to: tx,
        });
        timeout(REQUEST_TIMEOUT, rx)
            .await
            .map_err(|_| "Timed out waiting for get player".to_string())?
            .map_err(|_| "Failed to get player. Channel closed".to_string())
    }

    pub async fn get_player_count(&self) -> Result<i32, String> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::GetPlayerCount { respond_to: tx });
        timeout(REQUEST_TIMEOUT, rx)
            .await
            .map_err(|_| "Timed out waiting for player count".to_string())?
            .map_err(|_| "Failed to get player count. Channel closed".to_string())
    }

    pub async fn get_player_party(&self, player_id: i32) -> Result<Option<Party>, String> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::GetPlayerParty {
            player_id,
            respond_to: tx,
        });
        timeout(REQUEST_TIMEOUT, rx)
            .await
            .map_err(|_| "Timed out waiting for player party".to_string())?
            .map_err(|_| "Failed to get player party. Channel closed".to_string())
    }

    pub async fn is_logged_in(&self, account_id: i32) -> Result<bool, String> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::IsLoggedIn {
            account_id,
            respond_to: tx,
        });
        timeout(REQUEST_TIMEOUT, rx)
            .await
            .map_err(|_| "Timed out waiting for login check".to_string())?
            .map_err(|_| "Failed to check if logged in. Channel closed".to_string())
    }

    pub fn jail_player(&self, victim_name: String, admin_name: String) {
        let _ = self.tx.send(Command::JailPlayer {
            victim_name,
            admin_name,
        });
    }

    pub fn kick_player(&self, victim_name: String, admin_name: String, silent: bool) {
        let _ = self.tx.send(Command::KickPlayer {
            victim_name,
            admin_name,
            silent,
        });
    }

    pub async fn load_maps(&self) -> Result<(), String> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::LoadMapFiles {
            world: self.clone(),
            respond_to: tx,
        });
        rx.await
            .map_err(|_| "Failed to load maps. Channel closed".to_string())
    }

    pub fn mute_player(&self, victim_name: String, admin_name: String) {
        let _ = self.tx.send(Command::MutePlayer {
            victim_name,
            admin_name,
        });
    }

    pub fn quake(&self, map_id: i32, magnitude: i32) {
        let _ = self.tx.send(Command::Quake {
            map_id: Some(map_id),
            magnitude,
        });
    }

    pub fn quake_all(&self, magnitude: i32) {
        let _ = self.tx.send(Command::Quake {
            map_id: None,
            magnitude,
        });
    }

    pub fn report_player(&self, player_id: i32, reportee_name: String, message: String) {
        let _ = self.tx.send(Command::ReportPlayer {
            player_id,
            reportee_name,
            message,
        });
    }

    pub fn request_party_list(&self, player_id: i32) {
        let _ = self.tx.send(Command::RequestPartyList { player_id });
    }

    pub fn remove_guild_member(&self, player_id: i32, guild_tag: String) {
        let _ = self.tx.send(Command::RemoveGuildMember {
            player_id,
            guild_tag,
        });
    }

    pub fn remove_party_member(&self, player_id: i32, target_player_id: i32) {
        let _ = self.tx.send(Command::RemovePartyMember {
            player_id,
            target_player_id,
        });
    }

    pub fn request_player_info(&self, player_id: i32, victim_name: String) {
        let _ = self.tx.send(Command::RequestPlayerInfo {
            player_id,
            victim_name,
        });
    }

    pub fn request_player_inventory(&self, player_id: i32, victim_name: String) {
        let _ = self.tx.send(Command::RequestPlayerInventory {
            player_id,
            victim_name,
        });
    }

    pub fn request_player_name_list(&self, player_id: i32) {
        let _ = self.tx.send(Command::RequestPlayerNameList { player_id });
    }

    pub fn request_player_list(&self, player_id: i32) {
        let _ = self.tx.send(Command::RequestPlayerList { player_id });
    }

    pub fn reload_map(&self, map_id: i32) {
        let _ = self.tx.send(Command::ReloadMap { map_id });
    }

    pub fn save(&self) {
        let _ = self.tx.send(Command::Save);
    }

    pub fn send_admin_message(&self, player_id: i32, message: String) {
        let _ = self
            .tx
            .send(Command::SendAdminMessage { player_id, message });
    }

    pub fn send_admin_interact_lines(&self, player_id: i32, lines: Vec<DialogLine>) {
        let _ = self
            .tx
            .send(Command::SendAdminInteractLines { player_id, lines });
    }

    pub fn send_private_message(&self, player_id: i32, to: String, message: String) {
        let _ = self.tx.send(Command::SendPrivateMessage {
            player_id,
            to,
            message,
        });
    }

    pub fn set_character_property(&self, property: String, name: String, value: String) {
        let _ = self.tx.send(Command::SetCharacterProperty {
            name,
            property,
            value,
        });
    }

    pub fn set_player_state(&self, player_id: i32, state: ClientState) {
        let _ = self.tx.send(Command::SetPlayerState { player_id, state });
    }

    pub fn set_player_party_request(&self, player_id: i32, request: PartyRequest) {
        let _ = self
            .tx
            .send(Command::SetPlayerPartyRequest { player_id, request });
    }

    pub fn update_player_profile(&self, player_id: i32, profile: PlayerProfile) {
        let _ = self
            .tx
            .send(Command::UpdatePlayerProfile { player_id, profile });
    }

    pub fn show_captcha(&self, victim_name: String, experience: i32) {
        let _ = self.tx.send(Command::ShowCaptcha {
            victim_name,
            experience,
        });
    }

    pub async fn shutdown(&self) -> Result<(), String> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Command::Shutdown { respond_to: tx });
        timeout(Duration::from_secs(60), rx)
            .await
            .map_err(|_| "Timed out waiting for shutdown".to_string())?
            .map_err(|_| "Failed to shutdown. Channel closed".to_string())
    }

    pub fn tick(&self) {
        if self
            .tick_pending
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let _ = self.tx.send(Command::Tick);
        }
    }

    pub fn toggle_global(&self, admin_name: String) {
        let _ = self.tx.send(Command::ToggleGlobal { admin_name });
    }

    pub fn unfreeze_player(&self, victim_name: String, admin_name: String) {
        let _ = self.tx.send(Command::UnfreezePlayer {
            victim_name,
            admin_name,
        });
    }

    pub fn update_party_hp(&self, player_id: i32, hp_percentage: i32) {
        let _ = self.tx.send(Command::UpdatePartyHP {
            player_id,
            hp_percentage,
        });
    }

    pub fn update_party_exp(&self, player_id: i32, exp_gains: Vec<PartyExpShare>) {
        let _ = self.tx.send(Command::UpdatePartyExp {
            player_id,
            exp_gains,
        });
    }
}

#[tracing::instrument(name = "world", skip_all)]
async fn run_world(mut world: World) {
    loop {
        if let Some(command) = world.rx.recv().await {
            let name = command.name();
            let start = Instant::now();
            world.handle_command(command).await;
            let elapsed = start.elapsed();
            if elapsed > Duration::from_millis(50) {
                tracing::warn!(
                    command = name,
                    elapsed_ms = elapsed.as_millis() as u64,
                    "Slow world command"
                );
            }
        }
    }
}
