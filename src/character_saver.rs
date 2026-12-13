use std::{
    collections::HashMap,
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

use tokio::sync::{mpsc, oneshot};

use crate::{
    character::{Character, SaveCharactersTransaction},
    db::DbHandle,
};

const SAVE_BATCH_SIZE: usize = 100;

static NEXT_SNAPSHOT_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone)]
pub struct CharacterSnapshot {
    pub seq: u64,
    pub character: Character,
}

impl CharacterSnapshot {
    pub fn new(character: Character) -> Self {
        Self {
            seq: NEXT_SNAPSHOT_SEQ.fetch_add(1, Ordering::SeqCst),
            character,
        }
    }
}

enum PriorityCommand {
    Save {
        snapshot: CharacterSnapshot,
        respond_to: oneshot::Sender<Result<(), String>>,
    },
}

enum BulkCommand {
    Save {
        snapshots: Vec<CharacterSnapshot>,
        respond_to: Option<oneshot::Sender<()>>,
    },
    Flush {
        respond_to: oneshot::Sender<()>,
    },
}

#[derive(Debug, Clone)]
pub struct CharacterSaverHandle {
    priority_tx: mpsc::UnboundedSender<PriorityCommand>,
    bulk_tx: mpsc::UnboundedSender<BulkCommand>,
}

impl CharacterSaverHandle {
    pub fn new(db: DbHandle) -> Self {
        let (priority_tx, priority_rx) = mpsc::unbounded_channel();
        let (bulk_tx, bulk_rx) = mpsc::unbounded_channel();
        let saver = CharacterSaver::new(priority_rx, bulk_rx, db);
        tokio::spawn(run_saver(saver));

        Self {
            priority_tx,
            bulk_tx,
        }
    }

    pub fn save(&self, snapshots: Vec<CharacterSnapshot>, respond_to: Option<oneshot::Sender<()>>) {
        let _ = self.bulk_tx.send(BulkCommand::Save {
            snapshots,
            respond_to,
        });
    }

    pub async fn save_one(&self, character: Character) -> Result<(), String> {
        let snapshot = CharacterSnapshot::new(character);
        let (tx, rx) = oneshot::channel();

        if self
            .priority_tx
            .send(PriorityCommand::Save {
                snapshot,
                respond_to: tx,
            })
            .is_err()
        {
            return Err("Failed to save character. Channel closed".to_string());
        }

        match rx.await {
            Ok(result) => result,
            Err(_) => Err("Failed to save character. Channel closed".to_string()),
        }
    }

    pub async fn flush(&self) -> Result<(), String> {
        let (tx, rx) = oneshot::channel();
        let _ = self.bulk_tx.send(BulkCommand::Flush { respond_to: tx });
        rx.await
            .map_err(|_| "Failed to flush character saves. Channel closed".to_string())
    }
}

struct CharacterSaver {
    priority_rx: mpsc::UnboundedReceiver<PriorityCommand>,
    bulk_rx: mpsc::UnboundedReceiver<BulkCommand>,
    db: DbHandle,
    last_written: HashMap<i32, u64>,
}

impl CharacterSaver {
    fn new(
        priority_rx: mpsc::UnboundedReceiver<PriorityCommand>,
        bulk_rx: mpsc::UnboundedReceiver<BulkCommand>,
        db: DbHandle,
    ) -> Self {
        Self {
            priority_rx,
            bulk_rx,
            db,
            last_written: HashMap::new(),
        }
    }

    async fn handle_priority(&mut self, command: PriorityCommand) {
        match command {
            PriorityCommand::Save {
                snapshot,
                respond_to,
            } => {
                let result = self.write_snapshot(&snapshot).await;
                let _ = respond_to.send(result);
            }
        }
    }

    async fn handle_bulk(&mut self, command: BulkCommand) {
        match command {
            BulkCommand::Save {
                snapshots,
                respond_to,
            } => {
                self.save(snapshots).await;

                if let Some(respond_to) = respond_to {
                    let _ = respond_to.send(());
                }
            }
            BulkCommand::Flush { respond_to } => {
                // Bulk saves are processed sequentially, so everything queued before this flush
                // has already been written by the time we handle it.
                let _ = respond_to.send(());
            }
        }
    }

    async fn drain_priority(&mut self) {
        while let Ok(command) = self.priority_rx.try_recv() {
            self.handle_priority(command).await;
        }
    }

    async fn save(&mut self, snapshots: Vec<CharacterSnapshot>) {
        let total = snapshots.len();
        let start = Instant::now();

        let (creates, pending) = filter_snapshots(snapshots, &self.last_written);
        let mut written = 0usize;

        for snapshot in &creates {
            if self.write_snapshot(snapshot).await.is_ok() {
                written += 1;
            }
        }

        for batch in pending.chunks(SAVE_BATCH_SIZE) {
            // A priority save may have written a newer version of some characters while this
            // bulk save was waiting, so drain it before writing the next batch.
            self.drain_priority().await;

            let batch = batch
                .iter()
                .filter(|snapshot| self.should_write(snapshot))
                .collect::<Vec<_>>();

            if batch.is_empty() {
                continue;
            }

            let characters = batch
                .iter()
                .map(|snapshot| snapshot.character.clone())
                .collect::<Vec<_>>();

            match self
                .db
                .transaction(Box::new(SaveCharactersTransaction::new(characters)))
                .await
            {
                Ok(()) => {
                    written += batch.len();

                    for snapshot in batch {
                        self.last_written
                            .insert(snapshot.character.id, snapshot.seq);
                    }
                }
                Err(e) => {
                    tracing::error!(
                        characters = batch.len(),
                        "Failed to save character batch, falling back to individual saves: {}",
                        e
                    );

                    for snapshot in batch {
                        if !self.should_write(snapshot) {
                            continue;
                        }

                        if self.write_snapshot(snapshot).await.is_ok() {
                            written += 1;
                        }
                    }
                }
            }
        }

        let elapsed_ms = start.elapsed().as_millis() as u64;
        if total <= 1 {
            tracing::debug!(
                characters = written,
                requested = total,
                elapsed_ms,
                "Character save complete"
            );
        } else {
            tracing::info!(
                characters = written,
                requested = total,
                elapsed_ms,
                "Character save complete"
            );
        }
    }

    fn should_write(&self, snapshot: &CharacterSnapshot) -> bool {
        let character_id = snapshot.character.id;

        character_id <= 0
            || self
                .last_written
                .get(&character_id)
                .is_none_or(|last_seq| snapshot.seq > *last_seq)
    }

    async fn write_snapshot(&mut self, snapshot: &CharacterSnapshot) -> Result<(), String> {
        if !self.should_write(snapshot) {
            return Ok(());
        }

        let mut character = snapshot.character.clone();
        let character_id = character.id;

        match character.save(&self.db).await {
            Ok(()) => {
                if character.id > 0 {
                    self.last_written.insert(character.id, snapshot.seq);
                }

                Ok(())
            }
            Err(e) => {
                tracing::error!(character_id, "Failed to save character: {}", e);
                Err(e.to_string())
            }
        }
    }
}

fn filter_snapshots(
    snapshots: Vec<CharacterSnapshot>,
    last_written: &HashMap<i32, u64>,
) -> (Vec<CharacterSnapshot>, Vec<CharacterSnapshot>) {
    let mut creates = Vec::new();
    let mut pending: Vec<CharacterSnapshot> = Vec::new();
    let mut pending_indexes: HashMap<i32, usize> = HashMap::new();

    for snapshot in snapshots {
        let character_id = snapshot.character.id;

        if character_id <= 0 {
            creates.push(snapshot);
            continue;
        }

        if last_written
            .get(&character_id)
            .is_some_and(|last_seq| snapshot.seq <= *last_seq)
        {
            continue;
        }

        match pending_indexes.get(&character_id) {
            Some(&index) => {
                if snapshot.seq > pending[index].seq {
                    pending[index] = snapshot;
                }
            }
            None => {
                pending_indexes.insert(character_id, pending.len());
                pending.push(snapshot);
            }
        }
    }

    (creates, pending)
}

#[tracing::instrument(name = "character_saver", skip_all)]
async fn run_saver(mut saver: CharacterSaver) {
    loop {
        tokio::select! {
            biased;

            Some(command) = saver.priority_rx.recv() => {
                saver.handle_priority(command).await;
            }
            Some(command) = saver.bulk_rx.recv() => {
                saver.handle_bulk(command).await;
            }
            else => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        character::Character,
        db::{Connection, DbHandle, insert_params, run_startup_migrations},
    };

    fn create_test_db() -> DbHandle {
        DbHandle::new(Connection::Sqlite(
            rusqlite::Connection::open_in_memory().unwrap(),
        ))
    }

    async fn migrated_db() -> DbHandle {
        let db = create_test_db();
        run_startup_migrations(&db, "sqlite").await.unwrap();

        db.execute(
            "INSERT INTO accounts (id, name, password_hash, email, real_name, location, computer, hdid) \
             VALUES (1, 'tester', 'hash', 'test@example.com', 'Test', 'Here', 'PC', 1)",
        )
        .await
        .unwrap();

        db
    }

    async fn insert_character(db: &DbHandle, id: i32, name: &str) {
        db.execute(&insert_params(
            "INSERT INTO characters (id, account_id, name) VALUES (:id, 1, :name)",
            &[("id", &id), ("name", &name)],
        ))
        .await
        .unwrap();
    }

    fn character(id: i32, hp: i32) -> Character {
        Character {
            id,
            account_id: 1,
            name: format!("character-{id}"),
            hp,
            ..Default::default()
        }
    }

    async fn save_and_wait(saver: &CharacterSaverHandle, snapshots: Vec<CharacterSnapshot>) {
        let (tx, rx) = oneshot::channel();
        saver.save(snapshots, Some(tx));
        rx.await.unwrap();
    }

    #[test]
    fn filter_skips_stale_and_keeps_newest_snapshot_per_character() {
        let mut last_written = HashMap::new();
        last_written.insert(1, 10);

        let snapshots = vec![
            CharacterSnapshot {
                seq: 5,
                character: character(1, 5),
            },
            CharacterSnapshot {
                seq: 11,
                character: character(1, 11),
            },
            CharacterSnapshot {
                seq: 12,
                character: character(1, 12),
            },
            CharacterSnapshot {
                seq: 3,
                character: character(2, 3),
            },
        ];

        let (creates, pending) = filter_snapshots(snapshots, &last_written);

        assert!(creates.is_empty());
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0].character.id, 1);
        assert_eq!(pending[0].seq, 12);
        assert_eq!(pending[1].character.id, 2);
        assert_eq!(pending[1].seq, 3);
    }

    #[test]
    fn snapshots_are_batched_by_save_batch_size() {
        let snapshots = (0..250)
            .map(|_| CharacterSnapshot::new(Character::default()))
            .collect::<Vec<_>>();

        let lengths = snapshots
            .chunks(SAVE_BATCH_SIZE)
            .map(|batch| batch.len())
            .collect::<Vec<_>>();

        assert_eq!(lengths, vec![100, 100, 50]);
    }

    #[tokio::test]
    async fn saver_skips_stale_snapshots_and_batches_characters() {
        let db = migrated_db().await;
        insert_character(&db, 1, "one").await;
        insert_character(&db, 2, "two").await;
        let saver = CharacterSaverHandle::new(db.clone());

        save_and_wait(
            &saver,
            vec![CharacterSnapshot {
                seq: 100,
                character: character(1, 100),
            }],
        )
        .await;

        // This snapshot was taken before the one above and must not overwrite it.
        save_and_wait(
            &saver,
            vec![CharacterSnapshot {
                seq: 50,
                character: character(1, 5),
            }],
        )
        .await;

        let hp = db
            .query_int("SELECT hp FROM characters WHERE id = 1")
            .await
            .unwrap();
        assert_eq!(hp, Some(100));

        // Two snapshots in one message are written in a single batch transaction.
        save_and_wait(
            &saver,
            vec![
                CharacterSnapshot {
                    seq: 200,
                    character: character(1, 200),
                },
                CharacterSnapshot {
                    seq: 201,
                    character: character(2, 201),
                },
            ],
        )
        .await;

        let one = db
            .query_int("SELECT hp FROM characters WHERE id = 1")
            .await
            .unwrap();
        let two = db
            .query_int("SELECT hp FROM characters WHERE id = 2")
            .await
            .unwrap();

        assert_eq!(one, Some(200));
        assert_eq!(two, Some(201));

        saver.flush().await.unwrap();
    }

    #[tokio::test]
    async fn priority_save_wins_over_queued_stale_bulk_snapshot() {
        let db = migrated_db().await;
        insert_character(&db, 1, "one").await;
        let saver = CharacterSaverHandle::new(db.clone());

        // Queue a bulk save with an older snapshot of character 1, then interleave a priority
        // save with a newer snapshot of the same character.
        let old_snapshot = CharacterSnapshot::new(character(1, 100));
        let (bulk_tx, bulk_rx) = oneshot::channel();
        saver.save(vec![old_snapshot], Some(bulk_tx));

        let priority_saver = saver.clone();
        let priority =
            tokio::spawn(async move { priority_saver.save_one(character(1, 999)).await });

        priority.await.unwrap().unwrap();
        bulk_rx.await.unwrap();

        let hp = db
            .query_int("SELECT hp FROM characters WHERE id = 1")
            .await
            .unwrap();
        assert_eq!(hp, Some(999));
    }
}
