use chrono::{DateTime, Utc};
use eolib::protocol::net::{PartyRequestType, server::PartyExpShare};
use tokio::sync::oneshot;

use crate::{
    character::Character,
    deep::DialogLine,
    map::MapHandle,
    player::{ClientState, PartyRequest, PlayerHandle},
};

use super::{Party, PlayerProfile, WorldHandle};

#[derive(Debug)]
pub enum Command {
    AcceptPartyRequest {
        player_id: i32,
        target_player_id: i32,
        request_type: PartyRequestType,
    },
    AddCharacter {
        player_id: i32,
        name: String,
        guild_tag: Option<String>,
    },
    AddGuildMember {
        player_id: i32,
        guild_tag: String,
    },
    AddConnection {
        ip: String,
        respond_to: oneshot::Sender<()>,
    },
    AddLoggedInAccount {
        account_id: i32,
    },
    AddPendingLogin {
        account_id: i32,
    },
    RemovePendingLogin {
        account_id: i32,
    },
    AddPlayer {
        respond_to: oneshot::Sender<()>,
        player_id: i32,
        player: PlayerHandle,
    },
    BanPlayer {
        victim_name: String,
        admin_name: String,
        duration: String,
        silent: bool,
    },
    BroadcastAdminMessageFromPlayer {
        player_id: i32,
        message: String,
    },
    BroadcastAnnouncementFromPlayer {
        player_id: i32,
        message: String,
    },
    BroadcastGlobalMessageFromPlayer {
        player_id: i32,
        message: String,
    },
    BroadcastPartyMessage {
        player_id: i32,
        message: String,
    },
    BroadcastGuildMessageFromPlayer {
        player_id: i32,
        message: String,
    },
    DisbandGuild {
        guild_tag: String,
    },
    DropPlayer {
        player_id: i32,
        ip: String,
        account_id: i32,
        character_name: Option<String>,
        guild_tag: Option<String>,
        respond_to: oneshot::Sender<()>,
    },
    FindPlayer {
        player_id: i32,
        name: String,
    },
    FreePlayer {
        victim_name: String,
    },
    FreezePlayer {
        victim_name: String,
        admin_name: String,
    },
    GetCharacterByName {
        name: String,
        respond_to:
            oneshot::Sender<Result<Box<Character>, Box<dyn std::error::Error + Sync + Send>>>,
    },
    GetConnectionCount {
        respond_to: oneshot::Sender<i32>,
    },
    GetIpConnectionCount {
        ip: String,
        respond_to: oneshot::Sender<i32>,
    },
    GetIpLastConnect {
        ip: String,
        respond_to: oneshot::Sender<Option<DateTime<Utc>>>,
    },
    GetMap {
        map_id: i32,
        respond_to: oneshot::Sender<Result<MapHandle, Box<dyn std::error::Error + Send + Sync>>>,
    },
    GetNextPlayerId {
        respond_to: oneshot::Sender<i32>,
    },
    GetPlayer {
        player_id: i32,
        respond_to: oneshot::Sender<Option<PlayerHandle>>,
    },
    GetPlayerCount {
        respond_to: oneshot::Sender<i32>,
    },
    GetPlayerParty {
        player_id: i32,
        respond_to: oneshot::Sender<Option<Party>>,
    },
    GetStartTime {
        respond_to: oneshot::Sender<i64>,
    },
    IsLoggedIn {
        account_id: i32,
        respond_to: oneshot::Sender<bool>,
    },
    JailPlayer {
        victim_name: String,
        admin_name: String,
    },
    KickPlayer {
        victim_name: String,
        admin_name: String,
        silent: bool,
    },
    LoadMapFiles {
        world: WorldHandle,
        respond_to: oneshot::Sender<()>,
    },
    MutePlayer {
        victim_name: String,
        admin_name: String,
    },
    Quake {
        magnitude: i32,
    },
    ReportPlayer {
        player_id: i32,
        reportee_name: String,
        message: String,
    },
    RequestPartyList {
        player_id: i32,
    },
    RequestPlayerInfo {
        player_id: i32,
        victim_name: String,
    },
    RequestPlayerList {
        player_id: i32,
    },
    RequestPlayerNameList {
        player_id: i32,
    },
    RequestPlayerInventory {
        player_id: i32,
        victim_name: String,
    },
    RemoveGuildMember {
        player_id: i32,
        guild_tag: String,
    },
    RemovePartyMember {
        player_id: i32,
        target_player_id: i32,
    },
    ReloadMap {
        map_id: i32,
    },
    Save,
    SendAdminMessage {
        player_id: i32,
        message: String,
    },
    SendAdminInteractLines {
        player_id: i32,
        lines: Vec<DialogLine>,
    },
    SendPrivateMessage {
        player_id: i32,
        to: String,
        message: String,
    },
    SetPlayerState {
        player_id: i32,
        state: ClientState,
    },
    SetPlayerPartyRequest {
        player_id: i32,
        request: PartyRequest,
    },
    UpdatePlayerProfile {
        player_id: i32,
        profile: PlayerProfile,
    },
    SetCharacterProperty {
        name: String,
        property: String,
        value: String,
    },
    ShowCaptcha {
        victim_name: String,
        experience: i32,
    },
    Shutdown {
        respond_to: oneshot::Sender<()>,
    },
    Tick,
    ToggleGlobal {
        admin_name: String,
    },
    UnfreezePlayer {
        victim_name: String,
        admin_name: String,
    },
    UpdatePartyHP {
        player_id: i32,
        hp_percentage: i32,
    },
    UpdatePartyExp {
        player_id: i32,
        exp_gains: Vec<PartyExpShare>,
    },
}

impl Command {
    pub fn name(&self) -> &'static str {
        match self {
            Command::AcceptPartyRequest { .. } => "AcceptPartyRequest",
            Command::AddCharacter { .. } => "AddCharacter",
            Command::AddGuildMember { .. } => "AddGuildMember",
            Command::AddConnection { .. } => "AddConnection",
            Command::AddLoggedInAccount { .. } => "AddLoggedInAccount",
            Command::AddPendingLogin { .. } => "AddPendingLogin",
            Command::RemovePendingLogin { .. } => "RemovePendingLogin",
            Command::AddPlayer { .. } => "AddPlayer",
            Command::BanPlayer { .. } => "BanPlayer",
            Command::BroadcastAdminMessageFromPlayer { .. } => "BroadcastAdminMessageFromPlayer",
            Command::BroadcastAnnouncementFromPlayer { .. } => "BroadcastAnnouncementFromPlayer",
            Command::BroadcastGlobalMessageFromPlayer { .. } => "BroadcastGlobalMessageFromPlayer",
            Command::BroadcastPartyMessage { .. } => "BroadcastPartyMessage",
            Command::BroadcastGuildMessageFromPlayer { .. } => "BroadcastGuildMessageFromPlayer",
            Command::DisbandGuild { .. } => "DisbandGuild",
            Command::DropPlayer { .. } => "DropPlayer",
            Command::FindPlayer { .. } => "FindPlayer",
            Command::FreePlayer { .. } => "FreePlayer",
            Command::FreezePlayer { .. } => "FreezePlayer",
            Command::GetCharacterByName { .. } => "GetCharacterByName",
            Command::GetConnectionCount { .. } => "GetConnectionCount",
            Command::GetIpConnectionCount { .. } => "GetIpConnectionCount",
            Command::GetIpLastConnect { .. } => "GetIpLastConnect",
            Command::GetMap { .. } => "GetMap",
            Command::GetNextPlayerId { .. } => "GetNextPlayerId",
            Command::GetPlayer { .. } => "GetPlayer",
            Command::GetPlayerCount { .. } => "GetPlayerCount",
            Command::GetPlayerParty { .. } => "GetPlayerParty",
            Command::GetStartTime { .. } => "GetStartTime",
            Command::IsLoggedIn { .. } => "IsLoggedIn",
            Command::JailPlayer { .. } => "JailPlayer",
            Command::KickPlayer { .. } => "KickPlayer",
            Command::LoadMapFiles { .. } => "LoadMapFiles",
            Command::MutePlayer { .. } => "MutePlayer",
            Command::Quake { .. } => "Quake",
            Command::ReportPlayer { .. } => "ReportPlayer",
            Command::RequestPartyList { .. } => "RequestPartyList",
            Command::RequestPlayerInfo { .. } => "RequestPlayerInfo",
            Command::RequestPlayerList { .. } => "RequestPlayerList",
            Command::RequestPlayerNameList { .. } => "RequestPlayerNameList",
            Command::RequestPlayerInventory { .. } => "RequestPlayerInventory",
            Command::RemoveGuildMember { .. } => "RemoveGuildMember",
            Command::RemovePartyMember { .. } => "RemovePartyMember",
            Command::ReloadMap { .. } => "ReloadMap",
            Command::Save => "Save",
            Command::SendAdminMessage { .. } => "SendAdminMessage",
            Command::SendAdminInteractLines { .. } => "SendAdminInteractLines",
            Command::SendPrivateMessage { .. } => "SendPrivateMessage",
            Command::SetPlayerState { .. } => "SetPlayerState",
            Command::SetPlayerPartyRequest { .. } => "SetPlayerPartyRequest",
            Command::UpdatePlayerProfile { .. } => "UpdatePlayerProfile",
            Command::SetCharacterProperty { .. } => "SetCharacterProperty",
            Command::ShowCaptcha { .. } => "ShowCaptcha",
            Command::Shutdown { .. } => "Shutdown",
            Command::Tick => "Tick",
            Command::ToggleGlobal { .. } => "ToggleGlobal",
            Command::UnfreezePlayer { .. } => "UnfreezePlayer",
            Command::UpdatePartyHP { .. } => "UpdatePartyHP",
            Command::UpdatePartyExp { .. } => "UpdatePartyExp",
        }
    }
}
