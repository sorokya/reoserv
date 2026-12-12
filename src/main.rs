// Avoid musl's default allocator due to lackluster performance
// https://nickb.dev/blog/default-musl-allocator-considered-harmful-to-performance
#[cfg(target_env = "musl")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[macro_use]
extern crate serde_derive;

use std::{collections::HashMap, time::Duration};

use arc_swap::ArcSwap;
use chrono::Utc;
use eolib::protocol::r#pub::{
    Ecf, Eif, Enf, Esf,
    server::{DropFile, InnFile, ShopFile, SkillMasterFile, TalkFile},
};
use eoplus::Quest;
use once_cell::sync::Lazy;

#[macro_use]
mod utils;
mod arenas;
mod character;
mod character_saver;
mod config_watcher;
mod db;
mod deep;
use arenas::Arenas;
mod commands;
use commands::Commands;
mod player_commands;
use player::Socket;
use player_commands::PlayerCommands;
mod connection_log;
mod formulas;
use formulas::Formulas;
mod emails;
mod errors;
mod lang;
mod map;
mod observability;
mod player;
mod settings;
use settings::Settings;
mod packet_rate_limits;
use packet_rate_limits::PacketRateLimits;
mod global_drops;
use global_drops::GlobalDrops;
mod word_filter;
use word_filter::WordFilter;
mod sln;
use sln::ping_sln;
mod world;

use tokio::{net::TcpListener, signal, time};
use tokio_tungstenite::accept_async;
use world::WorldHandle;

use crate::{
    db::{Connection, DbHandle},
    emails::Emails,
    lang::Lang,
    player::PlayerHandle,
    utils::{
        load_class_file, load_drop_file, load_inn_file, load_item_file, load_npc_file, load_quests,
        load_shop_file, load_skill_master_file, load_spell_file, load_talk_file,
    },
};

static SETTINGS: Lazy<ArcSwap<Settings>> =
    Lazy::new(|| ArcSwap::from_pointee(Settings::new().expect("Failed to load settings")));

static ARENAS: Lazy<ArcSwap<Arenas>> =
    Lazy::new(|| ArcSwap::from_pointee(Arenas::new().expect("Failed to load arenas")));

static PACKET_RATE_LIMITS: Lazy<ArcSwap<PacketRateLimits>> = Lazy::new(|| {
    ArcSwap::from_pointee(PacketRateLimits::new().expect("Failed to load packet rate limits!"))
});

static COMMANDS: Lazy<ArcSwap<Commands>> =
    Lazy::new(|| ArcSwap::from_pointee(Commands::new().expect("Failed to load commands!")));

static PLAYER_COMMANDS: Lazy<ArcSwap<PlayerCommands>> = Lazy::new(|| {
    ArcSwap::from_pointee(PlayerCommands::new().expect("Failed to load player commands!"))
});

static FORMULAS: Lazy<ArcSwap<Formulas>> =
    Lazy::new(|| ArcSwap::from_pointee(Formulas::new().expect("Failed to load formulas!")));

static LANG: Lazy<ArcSwap<Lang>> =
    Lazy::new(|| ArcSwap::from_pointee(Lang::new().expect("Failed to load lang!")));

static EMAILS: Lazy<ArcSwap<Emails>> =
    Lazy::new(|| ArcSwap::from_pointee(Emails::new().expect("Failed to load emails!")));

static GLOBAL_DROPS: Lazy<ArcSwap<GlobalDrops>> =
    Lazy::new(|| ArcSwap::from_pointee(GlobalDrops::new().expect("Failed to load global drops!")));

static WORD_FILTER: Lazy<ArcSwap<WordFilter>> =
    Lazy::new(|| ArcSwap::from_pointee(WordFilter::new().expect("Failed to load word filter!")));

static CLASS_DB: Lazy<ArcSwap<Ecf>> =
    Lazy::new(|| ArcSwap::from_pointee(load_class_file().expect("Failed to load ECF file!")));

static DROP_DB: Lazy<ArcSwap<DropFile>> =
    Lazy::new(|| ArcSwap::from_pointee(load_drop_file().expect("Failed to load Drop file!")));

static INN_DB: Lazy<ArcSwap<InnFile>> =
    Lazy::new(|| ArcSwap::from_pointee(load_inn_file().expect("Failed to load Inn file!")));

static ITEM_DB: Lazy<ArcSwap<Eif>> =
    Lazy::new(|| ArcSwap::from_pointee(load_item_file().expect("Failed to load EIF file!")));

static NPC_DB: Lazy<ArcSwap<Enf>> =
    Lazy::new(|| ArcSwap::from_pointee(load_npc_file().expect("Failed to load ENF file!")));

static SHOP_DB: Lazy<ArcSwap<ShopFile>> =
    Lazy::new(|| ArcSwap::from_pointee(load_shop_file().expect("Failed to load Shop file!")));

static SKILL_MASTER_DB: Lazy<ArcSwap<SkillMasterFile>> = Lazy::new(|| {
    ArcSwap::from_pointee(load_skill_master_file().expect("Failed to load Skill Master file!"))
});

static SPELL_DB: Lazy<ArcSwap<Esf>> =
    Lazy::new(|| ArcSwap::from_pointee(load_spell_file().expect("Failed to load ESF file!")));

static TALK_DB: Lazy<ArcSwap<TalkFile>> =
    Lazy::new(|| ArcSwap::from_pointee(load_talk_file().expect("Failed to load Talk file!")));

static QUEST_DB: Lazy<ArcSwap<HashMap<i32, Quest>>> =
    Lazy::new(|| ArcSwap::from_pointee(load_quests()));

static EXP_TABLE: Lazy<ArcSwap<[i32; 254]>> = Lazy::new(|| ArcSwap::from_pointee(load_exp_table()));

const SQLITE_MAX_POOL_SIZE: usize = 4;

async fn build_db_connections(
    settings: &settings::Database,
    count: usize,
) -> anyhow::Result<Vec<Connection>> {
    let count = count.max(1);

    match settings.driver.as_str() {
        "mysql" => {
            let url = format!(
                "mysql://{}:{}@{}:{}/{}",
                settings.username, settings.password, settings.host, settings.port, settings.name
            );
            let mut connections = Vec::with_capacity(count);

            for _ in 0..count {
                let conn = mysql_async::Conn::from_url(&url).await?;
                connections.push(Connection::Mysql(crate::db::MysqlConnection {
                    conn,
                    url: url.clone(),
                }));
            }

            Ok(connections)
        }
        "sqlite" => {
            // SQLite serializes writes, so a large primary pool only adds contention.
            let count = count.min(SQLITE_MAX_POOL_SIZE);
            let path = format!("{}.db", settings.name);
            let mut connections = Vec::with_capacity(count);

            for _ in 0..count {
                let conn = rusqlite::Connection::open(&path)?;
                configure_sqlite_connection(&conn)?;
                connections.push(Connection::Sqlite(conn));
            }

            Ok(connections)
        }
        other => anyhow::bail!("Unsupported database driver: {}", other),
    }
}

fn configure_sqlite_connection(connection: &rusqlite::Connection) -> anyhow::Result<()> {
    connection.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 5000;",
    )?;
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    crate::observability::init_tracing();

    println!(
        " ▖▄  ▄▖  ▄▖  ▄▖  ▄▖  ▖▄ ▗ ▗
 ▛ ▘▐▘▐ ▐▘▜ ▐ ▝ ▐▘▐  ▛ ▘▝▖▞
 ▌  ▐▀▀ ▐ ▐  ▀▚ ▐▀▀  ▌   ▙▌
 ▌  ▝▙▞ ▝▙▛ ▝▄▞ ▝▙▞  ▌   ▐   v{}
\nThe rust powered endless online server\n",
        include_str!("../VERSION.txt")
    );

    let db = {
        let settings = SETTINGS.load();
        DbHandle::new_pool(
            build_db_connections(&settings.database, settings.database.pool_size).await?,
            build_db_connections(&settings.database, settings.database.background_pool_size)
                .await?,
        )
    };

    crate::db::run_startup_migrations(&db, SETTINGS.load().database.driver.as_str()).await?;

    if let Some(row) = db
        .query_one(
            "SELECT (SELECT COUNT(1) FROM accounts),
	   (SELECT COUNT(1) FROM characters),
	   (SELECT COUNT(1) FROM characters WHERE admin_level > 0),
	   (SELECT COUNT(1) FROM guilds);",
        )
        .await?
    {
        tracing::info!("Accounts: {}", row.get_int(0).unwrap_or(0));
        tracing::info!(
            "Characters: {} (Admins: {})",
            row.get_int(1).unwrap_or(0),
            row.get_int(2).unwrap_or(0)
        );
        tracing::info!("Guilds: {}", row.get_int(3).unwrap_or(0));
    }

    let class_db = CLASS_DB.load();
    let item_db = ITEM_DB.load();
    let npc_db = NPC_DB.load();
    let spell_db = SPELL_DB.load();
    let quest_db = QUEST_DB.load();
    tracing::info!("Classes: {}", class_db.classes.len());
    tracing::info!("Items: {}", item_db.items.len());
    tracing::info!("NPCs: {}", npc_db.npcs.len());
    tracing::info!("Skills: {}", spell_db.skills.len());
    tracing::info!("Quests: {}", quest_db.len());

    let saver = character_saver::CharacterSaverHandle::new(db.background());
    let world = WorldHandle::new(db.clone(), saver.clone());
    let player_id_allocator = world.player_id_allocator();
    {
        let world = world.clone();
        if let Err(e) = world.load_maps().await {
            anyhow::bail!("Failed to load maps: {}", e);
        }
    }

    let mut tick_interval = time::interval(Duration::from_millis(
        SETTINGS.load().world.tick_rate as u64,
    ));
    tick_interval.set_missed_tick_behavior(time::MissedTickBehavior::Skip);
    let tick_world = world.clone();
    tokio::spawn(async move {
        loop {
            tick_interval.tick().await;
            tick_world.tick();
        }
    });

    if SETTINGS.load().server.save_rate > 0 {
        let mut save_interval = time::interval(Duration::from_secs(
            SETTINGS.load().server.save_rate as u64 * 60,
        ));
        let save_world = world.clone();
        tokio::spawn(async move {
            loop {
                save_interval.tick().await;
                save_world.save();
            }
        });
    }

    if SETTINGS.load().sln.enabled {
        let mut sln_interval =
            time::interval(Duration::from_secs(SETTINGS.load().sln.rate as u64 * 60));
        tokio::spawn(async move {
            loop {
                sln_interval.tick().await;
                ping_sln().await;
            }
        });
    }

    let tcp_listener = TcpListener::bind(format!(
        "{}:{}",
        SETTINGS.load().server.host,
        SETTINGS.load().server.port
    ))
    .await
    .unwrap();
    tracing::info!(
        "listening at {}:{}",
        SETTINGS.load().server.host,
        SETTINGS.load().server.port
    );

    let mut websocket_listener = None;
    if !SETTINGS.load().server.websocket_port.is_empty() {
        websocket_listener = Some(
            TcpListener::bind(format!(
                "{}:{}",
                SETTINGS.load().server.host,
                SETTINGS.load().server.websocket_port
            ))
            .await
            .unwrap(),
        );

        tracing::info!(
            "listening for websockets at {}:{}",
            SETTINGS.load().server.host,
            SETTINGS.load().server.websocket_port
        );
    }

    let server_world = world.clone();
    let server_db = db.clone();
    let server_saver = saver.clone();
    let server_player_id_allocator = player_id_allocator.clone();
    tokio::spawn(async move {
        #[allow(clippy::while_immutable_condition)]
        while server_world.is_alive {
            let (socket, addr) = match tcp_listener.accept().await {
                Ok(connection) => connection,
                Err(e) => {
                    tracing::error!("Failed to accept connection: {}", e);
                    continue;
                }
            };
            let ip = addr.ip().to_string();
            let now = Utc::now();

            let player_count = match server_world.get_connection_count().await {
                Ok(player_count) => player_count,
                Err(e) => {
                    tracing::warn!("Failed to get connection count: {}", e);
                    continue;
                }
            };
            if player_count >= SETTINGS.load().server.max_connections {
                tracing::warn!("{} has been disconnected because the server is full", addr);
                continue;
            }

            // Check reconnect rate limiting
            match server_world.get_ip_last_connect(&ip).await {
                Ok(Some(last_connect)) => {
                    let time_since_last_connect = now - last_connect;
                    if SETTINGS.load().server.ip_reconnect_limit != 0
                        && time_since_last_connect.num_seconds()
                            < SETTINGS.load().server.ip_reconnect_limit.into()
                    {
                        tracing::warn!(
                            "{} has been disconnected because it reconnected too quickly",
                            addr
                        );
                        continue;
                    }
                }
                Ok(None) => {
                    // First connection from this IP, allow it
                }
                Err(e) => {
                    tracing::warn!("Failed to check last connect time for {}: {}", ip, e);
                    // Continue anyway - we have other rate limiting checks
                }
            }

            let num_of_connections = match server_world.get_ip_connection_count(&ip).await {
                Ok(num_of_connections) => num_of_connections,
                Err(e) => {
                    tracing::warn!("Failed to get IP connection count: {}", e);
                    continue;
                }
            };
            if SETTINGS.load().server.max_connections_per_ip != 0
                && num_of_connections >= SETTINGS.load().server.max_connections_per_ip
            {
                tracing::warn!(
                    "{} has been disconnected because there are already {} connections from {}",
                    addr,
                    num_of_connections,
                    ip
                );
                continue;
            }

            if let Err(e) = server_world.add_connection(&ip).await {
                tracing::warn!("Failed to add connection: {}", e);
                continue;
            }

            let player_id = match server_player_id_allocator.allocate() {
                Some(player_id) => player_id,
                None => {
                    tracing::warn!("{} has been disconnected because the server is full", addr);
                    server_world.drop_player(0, ip, 0, &None, &None);
                    continue;
                }
            };

            let (player, unstarted_player) = PlayerHandle::new(
                player_id,
                Socket::Standard(socket),
                ip.clone(),
                now,
                server_world.clone(),
                server_db.clone(),
                server_saver.clone(),
            );
            let player_handle = player.clone();
            if let Err(e) = server_world.add_player(player_id, player) {
                tracing::warn!("Failed to add player: {}", e);
                unstarted_player.start();
                player_handle.close("Failed to add player".to_string());
                server_player_id_allocator.release(player_id);
                server_world.drop_player(player_id, ip, 0, &None, &None);
                continue;
            }

            // Start the actor only after the world has the add_player queued (see UnstartedPlayer).
            unstarted_player.start();

            let connection_count = match server_world.get_connection_count().await {
                Ok(count) => count,
                Err(e) => {
                    tracing::warn!("Failed to get connection count: {}", e);
                    continue;
                }
            };

            tracing::info!(
                "connection accepted ({}) {}/{}",
                addr,
                connection_count,
                SETTINGS.load().server.max_connections
            );
        }
    });

    if let Some(websocket_listener) = websocket_listener {
        let websocket_world = world.clone();
        let websocket_saver = saver.clone();
        let websocket_player_id_allocator = player_id_allocator.clone();
        tokio::spawn(async move {
            #[allow(clippy::while_immutable_condition)]
            while websocket_world.is_alive {
                let (socket, addr) = match websocket_listener.accept().await {
                    Ok(connection) => connection,
                    Err(e) => {
                        tracing::error!("Failed to accept websocket connection: {}", e);
                        continue;
                    }
                };
                let websocket = match accept_async(socket).await {
                    Ok(ws) => ws,
                    Err(e) => {
                        tracing::error!("Failed to accept websocket: {}", e);
                        continue;
                    }
                };

                let ip = addr.ip().to_string();
                let now = Utc::now();

                let player_count = match websocket_world.get_connection_count().await {
                    Ok(player_count) => player_count,
                    Err(e) => {
                        tracing::warn!("Failed to get connection count: {}", e);
                        continue;
                    }
                };
                if player_count >= SETTINGS.load().server.max_connections {
                    tracing::warn!("{} has been disconnected because the server is full", addr);
                    continue;
                }

                // Check reconnect rate limiting
                match websocket_world.get_ip_last_connect(&ip).await {
                    Ok(Some(last_connect)) => {
                        let time_since_last_connect = now - last_connect;
                        if SETTINGS.load().server.ip_reconnect_limit != 0
                            && time_since_last_connect.num_seconds()
                                < SETTINGS.load().server.ip_reconnect_limit.into()
                        {
                            tracing::warn!(
                                "{} has been disconnected because it reconnected too quickly",
                                addr
                            );
                            continue;
                        }
                    }
                    Ok(None) => {
                        // First connection from this IP, allow it
                    }
                    Err(e) => {
                        tracing::warn!("Failed to check last connect time for {}: {}", ip, e);
                        // Continue anyway - we have other rate limiting checks
                    }
                }

                let num_of_connections = match websocket_world.get_ip_connection_count(&ip).await {
                    Ok(num_of_connections) => num_of_connections,
                    Err(e) => {
                        tracing::warn!("Failed to get IP connection count: {}", e);
                        continue;
                    }
                };
                if SETTINGS.load().server.max_connections_per_ip != 0
                    && num_of_connections >= SETTINGS.load().server.max_connections_per_ip
                {
                    tracing::warn!(
                        "{} has been disconnected because there are already {} connections from {}",
                        addr,
                        num_of_connections,
                        ip
                    );
                    continue;
                }

                if let Err(e) = websocket_world.add_connection(&ip).await {
                    tracing::warn!("Failed to add connection: {}", e);
                    continue;
                }

                let player_id = match websocket_player_id_allocator.allocate() {
                    Some(player_id) => player_id,
                    None => {
                        tracing::warn!("{} has been disconnected because the server is full", addr);
                        websocket_world.drop_player(0, ip, 0, &None, &None);
                        continue;
                    }
                };

                let (player, unstarted_player) = PlayerHandle::new(
                    player_id,
                    Socket::Web(websocket),
                    ip.clone(),
                    now,
                    websocket_world.clone(),
                    db.clone(),
                    websocket_saver.clone(),
                );
                let player_handle = player.clone();
                if let Err(e) = websocket_world.add_player(player_id, player) {
                    tracing::warn!("Failed to add player: {}", e);
                    unstarted_player.start();
                    player_handle.close("Failed to add player".to_string());
                    websocket_player_id_allocator.release(player_id);
                    websocket_world.drop_player(player_id, ip, 0, &None, &None);
                    continue;
                }

                // Start the actor only after the world has the add_player queued (see UnstartedPlayer).
                unstarted_player.start();

                let connection_count = match websocket_world.get_connection_count().await {
                    Ok(count) => count,
                    Err(e) => {
                        tracing::warn!("Failed to get connection count: {}", e);
                        continue;
                    }
                };

                tracing::info!(
                    "websocket connection accepted ({}) {}/{}",
                    addr,
                    connection_count,
                    SETTINGS.load().server.max_connections
                );
            }
        });
    }

    tracing::debug!("Config file watchers started");
    config_watcher::spawn_dir_watcher("config".into(), &SETTINGS, Settings::reload, "Settings");
    config_watcher::spawn_dir_watcher("config".into(), &ARENAS, Arenas::reload, "Arenas");
    config_watcher::spawn_dir_watcher(
        "config".into(),
        &PACKET_RATE_LIMITS,
        PacketRateLimits::reload,
        "PacketRateLimits",
    );
    config_watcher::spawn_dir_watcher("config".into(), &COMMANDS, Commands::reload, "Commands");
    config_watcher::spawn_dir_watcher(
        "config".into(),
        &PLAYER_COMMANDS,
        PlayerCommands::reload,
        "PlayerCommands",
    );
    config_watcher::spawn_dir_watcher("config".into(), &FORMULAS, Formulas::reload, "Formulas");
    config_watcher::spawn_dir_watcher("config".into(), &EMAILS, Emails::reload, "Emails");
    config_watcher::spawn_dir_watcher(
        "config".into(),
        &GLOBAL_DROPS,
        GlobalDrops::reload,
        "GlobalDrops",
    );
    config_watcher::spawn_dir_watcher(
        "config".into(),
        &WORD_FILTER,
        WordFilter::reload,
        "WordFilter",
    );
    config_watcher::spawn_lang_watcher(&LANG);
    config_watcher::spawn_map_watcher(world.clone());

    tokio::select! {
        ctrl_c = signal::ctrl_c() => if let Err(err) = ctrl_c {
            tracing::error!("Unable to listen for shutdown signal: {}", err);
        },
        close = close() => if let Err(err) = close {
            tracing::error!("Unable to listen for shutdown signal: {}", err);
        }
    }

    tracing::info!("Shutting down server...");
    if let Err(e) = world.shutdown().await {
        tracing::error!("Failed to shut down cleanly: {}", e);
    }

    Ok(())
}

#[cfg(windows)]
async fn close() -> anyhow::Result<()> {
    let mut close_stream = signal::windows::ctrl_close()?;
    close_stream.recv().await;
    Ok(())
}

#[cfg(unix)]
async fn close() -> anyhow::Result<()> {
    let mut stream = signal::unix::signal(signal::unix::SignalKind::terminate())?;
    let _ = stream.recv().await;
    Ok(())
}

fn load_exp_table() -> [i32; 254] {
    let mut exp_table = [0; 254];

    for (i, exp) in exp_table.iter_mut().enumerate() {
        *exp = ((i as f64).powf(3.0) * 133.1).round() as i32;
    }

    exp_table
}
