use crate::{
    SETTINGS, character_saver::CharacterSaverHandle, connection_log::ConnectionLog, map::MapHandle,
};

use super::{Command, Party, PlayerDirectory, PlayerIdAllocator, load_maps::load_maps};
use chrono::Utc;
use std::{
    collections::HashMap,
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::{Notify, mpsc::UnboundedReceiver};

#[derive(Debug)]
pub struct World {
    pub rx: UnboundedReceiver<Command>,
    players: PlayerDirectory,
    accounts: Vec<i32>,
    pending_logins: Vec<i32>,
    guilds: HashMap<String, Vec<i32>>,
    db: crate::db::DbHandle,
    saver: CharacterSaverHandle,
    maps: Option<HashMap<i32, MapHandle>>,
    parties: Vec<Party>,
    party_members: Arc<RwLock<HashMap<i32, Vec<i32>>>>,
    kill_counters: Arc<RwLock<HashMap<String, i32>>>,
    npc_act_ticks: i32,
    item_spawn_ticks: i32,
    npc_recover_ticks: i32,
    quake_ticks: i32,
    spike_ticks: i32,
    drain_ticks: i32,
    second_ticks: i32,
    auto_pickup_ticks: i32,
    global_locked: bool,
    kill_counters_cleared: bool,
    connection_log: ConnectionLog,
    start_time: i64,
    tick_pending: Arc<AtomicBool>,
    save_in_progress: Arc<AtomicBool>,
    save_finished: Arc<Notify>,
    player_id_allocator: Arc<PlayerIdAllocator>,
}

mod add_player;
mod admin;
mod chat;
mod disband_guild;
mod drop_player;
mod find_player;
mod get_character_by_name;
mod party;
mod reload_map;
mod request_player_list;
mod request_player_name_list;
mod save;
mod shutdown;
mod tick;

impl World {
    pub fn new(
        rx: UnboundedReceiver<Command>,
        db: crate::db::DbHandle,
        saver: CharacterSaverHandle,
        tick_pending: Arc<AtomicBool>,
        player_id_allocator: Arc<PlayerIdAllocator>,
        party_members: Arc<RwLock<HashMap<i32, Vec<i32>>>>,
        kill_counters: Arc<RwLock<HashMap<String, i32>>>,
    ) -> Self {
        Self {
            rx,
            db,
            saver,
            players: PlayerDirectory::new(),
            accounts: Vec::new(),
            pending_logins: Vec::new(),
            guilds: HashMap::new(),
            maps: None,
            parties: Vec::new(),
            party_members,
            kill_counters,
            npc_act_ticks: 0,
            item_spawn_ticks: 0,
            npc_recover_ticks: 0,
            quake_ticks: 0,
            spike_ticks: 0,
            drain_ticks: 0,
            second_ticks: 0,
            auto_pickup_ticks: 0,
            global_locked: false,
            kill_counters_cleared: false,
            connection_log: ConnectionLog::new(),
            start_time: Utc::now().timestamp(),
            tick_pending,
            save_in_progress: Arc::new(AtomicBool::new(false)),
            save_finished: Arc::new(Notify::new()),
            player_id_allocator,
        }
    }

    fn rebuild_party_cache(&self) {
        if let Ok(mut cache) = self.party_members.write() {
            cache.clear();
            for party in &self.parties {
                for member_id in &party.members {
                    cache.insert(*member_id, party.members.clone());
                }
            }
        }
    }

    pub async fn handle_command(&mut self, command: Command) {
        match command {
            Command::AcceptPartyRequest {
                player_id,
                target_player_id,
                request_type,
            } => self.accept_party_request(player_id, target_player_id, request_type),

            Command::AddConnection { ip, respond_to } => {
                self.connection_log.add_connection(&ip);
                let settings = SETTINGS.load();
                let retention = i64::from(settings.server.ip_reconnect_limit)
                    .max(i64::from(settings.server.malformed_packet_block));
                self.connection_log.prune_expired(Utc::now(), retention);
                let _ = respond_to.send(());
            }

            Command::BlockIpForMalformedPacket { ip } => {
                let seconds = SETTINGS.load().server.malformed_packet_block;
                if seconds > 0 {
                    self.connection_log.block_malformed(&ip, i64::from(seconds));
                }
            }

            Command::AddLoggedInAccount { account_id } => {
                self.pending_logins.retain(|id| *id != account_id);
                self.accounts.push(account_id);
            }

            Command::AddPendingLogin { account_id } => {
                self.pending_logins.push(account_id);
            }

            Command::RemovePendingLogin { account_id } => {
                self.pending_logins.retain(|id| *id != account_id);
            }

            Command::AddCharacter {
                player_id,
                name,
                guild_tag,
                hdid,
            } => {
                self.players.add_character(player_id, name, hdid);
                if let Some(guild_tag) = guild_tag {
                    match self.guilds.get_mut(&guild_tag) {
                        Some(guild) => {
                            guild.push(player_id);
                        }
                        None => {
                            self.guilds.insert(guild_tag, vec![player_id]);
                        }
                    }
                }
            }

            Command::AddGuildMember {
                player_id,
                guild_tag,
            } => match self.guilds.get_mut(&guild_tag) {
                Some(guild) => {
                    guild.push(player_id);
                }
                None => {
                    self.guilds.insert(guild_tag, vec![player_id]);
                }
            },

            Command::AddPlayer { player_id, player } => self.add_player(player_id, player),

            Command::BroadcastAdminMessageFromPlayer { player_id, message } => {
                self.broadcast_admin_message_from_player(player_id, &message)
            }

            Command::BroadcastAnnouncementFromPlayer { player_id, message } => {
                self.broadcast_announcement_from_player(player_id, &message)
            }

            Command::BroadcastGlobalMessageFromPlayer { player_id, message } => {
                self.broadcast_global_message_from_player(player_id, &message)
            }

            Command::BroadcastPartyMessage { player_id, message } => {
                self.broadcast_party_message(player_id, message);
            }

            Command::BroadcastGuildMessageFromPlayer { player_id, message } => {
                self.broadcast_guild_message_from_player(player_id, &message);
            }

            Command::DisbandGuild { guild_tag } => self.disband_guild(guild_tag),

            Command::DropPlayer {
                player_id,
                ip,
                account_id,
                character_name,
                guild_tag,
            } => self.drop_player(player_id, ip, account_id, character_name, guild_tag),

            Command::GetCharacterByName { name, respond_to } => {
                self.get_character_by_name(&name, respond_to);
            }

            Command::GetConnectionCount { respond_to } => {
                let _ = respond_to.send(self.connection_log.len());
            }

            Command::GetIpConnectionCount { ip, respond_to } => {
                let _ = respond_to.send(self.connection_log.get_num_of_connections(&ip));
            }

            Command::GetIpLastConnect { ip, respond_to } => {
                let _ = respond_to.send(self.connection_log.get_last_connect(&ip));
            }

            Command::IsIpBlocked { ip, respond_to } => {
                let _ = respond_to.send(self.connection_log.is_blocked(&ip));
            }

            Command::GetPlayer {
                player_id,
                respond_to,
            } => {
                let _ = respond_to.send(
                    self.players
                        .get(&player_id)
                        .map(|entry| entry.handle.clone()),
                );
            }

            Command::GetPlayerCount { respond_to } => {
                let _ = respond_to.send(self.players.character_count() as i32);
            }

            Command::GetStartTime { respond_to } => {
                let _ = respond_to.send(self.start_time);
            }

            Command::GetPlayerParty {
                player_id,
                respond_to,
            } => {
                let _ = respond_to.send(self.get_player_party(player_id));
            }

            Command::IsLoggedIn {
                account_id,
                respond_to,
            } => {
                let _ = respond_to.send(
                    self.accounts.contains(&account_id)
                        || self.pending_logins.contains(&account_id),
                );
            }

            Command::LoadMapFiles { world, respond_to } => {
                match load_maps(self.db.to_owned(), self.saver.clone(), world).await {
                    Ok(maps) => {
                        crate::map::registry::set_maps(maps.clone());
                        self.maps = Some(maps);
                        let _ = respond_to.send(());
                    }
                    Err(err) => {
                        tracing::warn!("Failed to load maps: {}", err);
                        let _ = respond_to.send(());
                    }
                }
            }

            Command::RemoveGuildMember {
                player_id,
                guild_tag,
            } => {
                let remaining = match self.guilds.get_mut(&guild_tag) {
                    Some(guild) => {
                        guild.retain(|&id| id != player_id);
                        guild.len()
                    }
                    None => 0,
                };

                if remaining == 0 {
                    self.guilds.remove(&guild_tag);
                }
            }

            Command::RemovePartyMember {
                player_id,
                target_player_id,
            } => self.remove_party_member(player_id, target_player_id),

            Command::ReportPlayer {
                player_id,
                reportee_name,
                message,
            } => self.report_player(player_id, reportee_name, message),

            Command::RequestPartyList { player_id } => self.refresh_party(player_id),

            Command::ReloadMap { map_id } => self.reload_map(map_id).await,

            Command::Save => self.save_async(),

            Command::SendAdminMessage { player_id, message } => {
                self.send_admin_message(player_id, message)
            }

            Command::SendAdminInteractLines { player_id, lines } => {
                self.send_admin_interact_lines(player_id, lines)
            }

            Command::SendPrivateMessage {
                player_id,
                to,
                message,
            } => self.send_private_message(player_id, &to, &message),

            Command::SetPlayerState { player_id, state } => {
                self.players.set_state(player_id, state);
            }

            Command::SetPlayerPartyRequest { player_id, request } => {
                self.players.set_party_request(player_id, request);
            }

            Command::UpdatePlayerProfile { player_id, profile } => {
                self.players.set_profile(player_id, profile);
            }

            Command::SetCharacterProperty {
                name,
                property,
                value,
            } => {
                self.set_character_property(name, property, value);
            }

            Command::ShowCaptcha {
                victim_name,
                experience,
            } => self.show_captcha(victim_name, experience),

            Command::Shutdown { respond_to } => self.shutdown(respond_to).await,

            Command::Tick => {
                self.tick_pending.store(false, Ordering::Release);
                self.tick().await;
            }

            Command::UpdatePartyHP {
                player_id,
                hp_percentage,
            } => self.update_party_hp(player_id, hp_percentage),

            Command::UpdatePartyExp {
                player_id,
                exp_gains,
            } => self.update_party_exp(player_id, exp_gains),

            Command::BanPlayer {
                victim_name,
                admin_name,
                duration,
                silent,
            } => self.ban_player(victim_name, admin_name, duration, silent),

            Command::FindPlayer { player_id, name } => self.find_player(player_id, name),

            Command::FreePlayer { victim_name } => self.free_player(victim_name),

            Command::FreezePlayer {
                victim_name,
                admin_name,
            } => self.freeze_player(victim_name, admin_name),

            Command::JailPlayer {
                victim_name,
                admin_name,
            } => self.jail_player(victim_name, admin_name),

            Command::KickPlayer {
                victim_name,
                admin_name,
                silent,
            } => self.kick_player(victim_name, admin_name, silent),

            Command::MutePlayer {
                victim_name,
                admin_name,
            } => self.mute_player(victim_name, admin_name),

            Command::Quake { map_id, magnitude } => self.quake(map_id, magnitude),

            Command::RequestPlayerInfo {
                player_id,
                victim_name,
            } => self.request_player_info(player_id, victim_name),

            Command::RequestPlayerInventory {
                player_id,
                victim_name,
            } => self.request_player_inventory(player_id, victim_name),

            Command::ToggleGlobal { admin_name } => self.toggle_global(admin_name),

            Command::UnfreezePlayer {
                victim_name,
                admin_name,
            } => self.unfreeze_player(victim_name, admin_name),
            Command::RequestPlayerList { player_id } => self.request_player_list(player_id),
            Command::RequestPlayerNameList { player_id } => {
                self.request_player_name_list(player_id)
            }
        }
    }
}
