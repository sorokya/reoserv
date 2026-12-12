use std::{sync::atomic::Ordering, time::Instant};

use crate::map::MapHandle;

use super::World;

impl World {
    pub fn save_async(&mut self) {
        if self
            .save_in_progress
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            tracing::warn!("Skipping periodic save: previous save is still in progress");
            return;
        }

        let maps = match self.maps.as_ref() {
            Some(maps) => maps,
            None => {
                self.save_in_progress.store(false, Ordering::Release);
                return;
            }
        };

        let map_handles = maps.values().cloned().collect::<Vec<MapHandle>>();
        let save_in_progress = self.save_in_progress.clone();
        let save_finished = self.save_finished.clone();

        tokio::spawn(async move {
            let start = Instant::now();
            let saves = map_handles.iter().map(|map| map.save_async());
            let results = futures::future::join_all(saves).await;

            for result in results {
                if let Err(e) = result {
                    tracing::error!("Failed to save map: {}", e);
                }
            }

            save_in_progress.store(false, Ordering::Release);
            save_finished.notify_one();

            tracing::info!(
                maps = map_handles.len(),
                duration_ms = start.elapsed().as_millis() as u64,
                "Saved all maps"
            );
        });
    }

    /// Saves every map and waits for the character saver to drain. This is the shutdown path,
    /// so it is allowed to block the world actor until everything is durable.
    pub async fn save_all(&mut self) {
        // A periodic save may still be running in its own task. Wait for it before taking our
        // snapshots so it cannot enqueue older map snapshots after the final flush below.
        while self.save_in_progress.load(Ordering::Acquire) {
            self.save_finished.notified().await;
        }

        if let Some(maps) = self.maps.as_ref() {
            let map_handles = maps.values().cloned().collect::<Vec<MapHandle>>();
            let saves = map_handles.iter().map(|map| map.save_async());
            let results = futures::future::join_all(saves).await;

            for result in results {
                if let Err(e) = result {
                    tracing::error!("Failed to save map: {}", e);
                }
            }
        }

        if let Err(e) = self.saver.flush().await {
            tracing::error!("Failed to flush character saves: {}", e);
        }
    }
}
