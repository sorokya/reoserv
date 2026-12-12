use std::path::{Path, PathBuf};

use chrono::{NaiveDateTime, TimeZone, Utc};
use eolib::protocol::{Coords, Direction};
use tokio::sync::oneshot;

use crate::{
    character_saver::CharacterSnapshot,
    map::{Item, chest::ChestItem, npc::NpcOpponent},
};

use super::super::Map;

impl Map {
    pub fn save(&mut self, respond_to: oneshot::Sender<()>) {
        let snapshots = self
            .characters
            .values()
            .cloned()
            .map(CharacterSnapshot::new)
            .collect::<Vec<_>>();

        if self.id == 0 {
            self.saver.save(snapshots, Some(respond_to));
            return;
        }

        let save_data = MapSaveData {
            rid: self.file.rid,
            items: self
                .items
                .iter()
                .map(|item| SavedItem {
                    index: item.index,
                    id: item.id,
                    amount: item.amount,
                    x: item.coords.x,
                    y: item.coords.y,
                    owner: item.owner,
                    owner_account_id: item.owner_account_id,
                    ticks: item.protected_ticks,
                })
                .collect(),
            npcs: self
                .npcs
                .iter()
                .map(|npc| SavedNpc {
                    index: npc.index,
                    x: npc.coords.x,
                    y: npc.coords.y,
                    direction: i32::from(npc.direction),
                    hp: npc.hp,
                    alive: npc.alive,
                    ticks: npc.spawn_ticks,
                    opponents: npc
                        .opponents
                        .iter()
                        .map(|opp| SavedNpcOpponent {
                            id: opp.player_id,
                            damage: opp.damage_dealt,
                            ticks: opp.bored_ticks,
                        })
                        .collect(),
                })
                .collect(),
            chest_items: self
                .chests
                .iter()
                .flat_map(|chest| {
                    chest.items.iter().map(|item| SavedChestItem {
                        x: chest.coords.x,
                        y: chest.coords.y,
                        slot: item.slot,
                        id: item.item_id,
                        amount: item.amount,
                    })
                })
                .collect(),
            chest_spawns: self
                .chests
                .iter()
                .flat_map(|chest| {
                    chest.spawns.iter().map(|spawn| SavedChestSpawn {
                        x: chest.coords.x,
                        y: chest.coords.y,
                        slot: spawn.slot,
                        taken: spawn.last_taken.naive_utc(),
                    })
                })
                .collect(),
        };

        let save_path = Path::new("data/map_saves").join(format!("{:05}.json", self.id));
        let save_contents = serde_json::to_string(&save_data).unwrap_or_default();

        let (save_tx, save_rx) = oneshot::channel();
        self.saver.save(snapshots, Some(save_tx));

        tokio::spawn(async move {
            write_save_file(save_path, save_contents).await;

            if save_rx.await.is_err() {
                tracing::error!("Failed to wait for character saves");
            }

            let _ = respond_to.send(());
        });
    }

    pub async fn load(&mut self) {
        let save_path = Path::new("data/map_saves").join(format!("{:05}.json", self.id));
        let data = match tokio::fs::read_to_string(save_path).await {
            Ok(data) => data,
            Err(_) => return, // No save file, nothing to load
        };

        let save_data: MapSaveData = match serde_json::from_str(&data) {
            Ok(data) => data,
            Err(e) => {
                tracing::error!("Failed to deserialize map save data: {}", e);
                return;
            }
        };

        if save_data.rid != self.file.rid {
            return;
        }

        self.spawn_npcs();

        for saved_item in save_data.items {
            self.items.push(Item {
                index: saved_item.index,
                id: saved_item.id,
                amount: saved_item.amount,
                coords: Coords {
                    x: saved_item.x,
                    y: saved_item.y,
                },
                owner: saved_item.owner,
                owner_account_id: saved_item.owner_account_id,
                protected_ticks: saved_item.ticks,
            });
        }

        for saved_npc in save_data.npcs {
            if let Some(npc) = self
                .npcs
                .iter_mut()
                .find(|npc| npc.index == saved_npc.index)
            {
                npc.coords = Coords {
                    x: saved_npc.x,
                    y: saved_npc.y,
                };
                npc.direction = Direction::from(saved_npc.direction);
                npc.hp = saved_npc.hp;
                npc.alive = saved_npc.alive;
                npc.spawn_ticks = saved_npc.ticks;
                npc.opponents = saved_npc
                    .opponents
                    .into_iter()
                    .map(|opp| NpcOpponent {
                        player_id: opp.id,
                        damage_dealt: opp.damage,
                        bored_ticks: opp.ticks,
                    })
                    .collect();
            }
        }

        for saved_chest_item in save_data.chest_items {
            if let Some(chest) = self.chests.iter_mut().find(|chest| {
                chest.coords.x == saved_chest_item.x && chest.coords.y == saved_chest_item.y
            }) {
                chest.items.push(ChestItem {
                    slot: saved_chest_item.slot,
                    item_id: saved_chest_item.id,
                    amount: saved_chest_item.amount,
                });
            }
        }

        for saved_chest_spawn in save_data.chest_spawns {
            if let Some(chest) = self.chests.iter_mut().find(|chest| {
                chest.coords.x == saved_chest_spawn.x && chest.coords.y == saved_chest_spawn.y
            }) && let Some(spawn) = chest
                .spawns
                .iter_mut()
                .find(|spawn| spawn.slot == saved_chest_spawn.slot)
            {
                match Utc.from_local_datetime(&saved_chest_spawn.taken) {
                    chrono::offset::LocalResult::Single(dt) => spawn.last_taken = dt,
                    _ => {
                        tracing::error!(
                            "Failed to convert saved chest spawn last_taken to DateTime<Utc>"
                        );
                    }
                }
            }
        }
    }
}

async fn write_save_file(path: PathBuf, contents: String) {
    if let Some(parent) = path.parent()
        && let Err(e) = tokio::fs::create_dir_all(parent).await
    {
        tracing::error!("Failed to create map_saves directory: {}", e);
        return;
    }

    if let Err(e) = tokio::fs::write(path, contents).await {
        tracing::error!("Failed to write map save file: {}", e);
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct MapSaveData {
    rid: [i32; 2],
    items: Vec<SavedItem>,
    npcs: Vec<SavedNpc>,
    chest_items: Vec<SavedChestItem>,
    chest_spawns: Vec<SavedChestSpawn>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedItem {
    index: i32,
    id: i32,
    amount: i32,
    x: i32,
    y: i32,
    owner: i32,
    #[serde(default)]
    owner_account_id: i32,
    ticks: i32,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedNpc {
    index: i32,
    x: i32,
    y: i32,
    direction: i32,
    hp: i32,
    alive: bool,
    ticks: i32,
    opponents: Vec<SavedNpcOpponent>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedNpcOpponent {
    id: i32,
    damage: i32,
    ticks: i32,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedChestItem {
    x: i32,
    y: i32,
    slot: i32,
    id: i32,
    amount: i32,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedChestSpawn {
    x: i32,
    y: i32,
    slot: i32,
    taken: NaiveDateTime,
}
