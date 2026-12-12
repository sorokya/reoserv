use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::{Duration, Instant};

use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use super::{Command, Connection, Db, DbTransaction, IntoDbRequest};

#[derive(Debug, Clone)]
pub struct DbHandle {
    primary: Arc<[UnboundedSender<Command>]>,
    background: Arc<[UnboundedSender<Command>]>,
    primary_next: Arc<AtomicUsize>,
    background_next: Arc<AtomicUsize>,
    route_background: bool,
}

impl DbHandle {
    #[allow(dead_code)]
    pub fn new(connection: Connection) -> Self {
        let senders = spawn_lane("primary", vec![connection]);
        Self {
            primary: senders.clone(),
            background: senders,
            primary_next: Arc::new(AtomicUsize::new(0)),
            background_next: Arc::new(AtomicUsize::new(0)),
            route_background: false,
        }
    }

    pub fn new_pool(primary: Vec<Connection>, background: Vec<Connection>) -> Self {
        assert!(
            !primary.is_empty(),
            "database pool requires at least one primary connection"
        );

        let primary = spawn_lane("primary", primary);
        let background = if background.is_empty() {
            primary.clone()
        } else {
            spawn_lane("background", background)
        };

        Self {
            primary,
            background,
            primary_next: Arc::new(AtomicUsize::new(0)),
            background_next: Arc::new(AtomicUsize::new(0)),
            route_background: false,
        }
    }

    /// Returns a handle that routes commands to the background lane.
    #[allow(dead_code)]
    pub fn background(&self) -> DbHandle {
        let mut handle = self.clone();
        handle.route_background = true;
        handle
    }

    fn sender(&self) -> &UnboundedSender<Command> {
        let (senders, next) = if self.route_background {
            (&self.background, &self.background_next)
        } else {
            (&self.primary, &self.primary_next)
        };

        let index = next.fetch_add(1, Ordering::Relaxed) % senders.len();
        &senders[index]
    }

    fn send(&self, command: Command) {
        let _ = self.sender().send(command);
    }

    pub async fn execute<Q>(&self, query: &Q) -> anyhow::Result<()>
    where
        Q: IntoDbRequest + ?Sized,
    {
        self.execute_returning_id(query).await.map(|_| ())
    }

    /// Executes a statement and returns the insert id produced by that same statement.
    pub async fn execute_returning_id<Q>(&self, query: &Q) -> anyhow::Result<Option<u64>>
    where
        Q: IntoDbRequest + ?Sized,
    {
        let (resp_tx, resp_rx) = tokio::sync::oneshot::channel();
        self.send(Command::Execute(query.to_db_request(), resp_tx));
        resp_rx.await?
    }

    /// Runs a unit of work inside a single transaction on the database actor.
    pub async fn transaction(&self, transaction: Box<dyn DbTransaction>) -> anyhow::Result<()> {
        let (resp_tx, resp_rx) = tokio::sync::oneshot::channel();
        self.send(Command::Transaction(transaction, resp_tx));
        resp_rx.await?
    }

    pub async fn query<Q>(&self, query: &Q) -> anyhow::Result<Vec<crate::db::Row>>
    where
        Q: IntoDbRequest + ?Sized,
    {
        let (resp_tx, resp_rx) = tokio::sync::oneshot::channel();
        self.send(Command::Query(query.to_db_request(), resp_tx));
        resp_rx.await?
    }

    pub async fn query_map<Q, T, F>(&self, query: &Q, map_fn: F) -> anyhow::Result<Vec<T>>
    where
        Q: IntoDbRequest + ?Sized,
        F: Fn(crate::db::Row) -> T,
    {
        let rows = self.query(query).await?;
        Ok(rows.into_iter().map(map_fn).collect())
    }

    pub async fn try_query_map<Q, T, F>(&self, query: &Q, map_fn: F) -> anyhow::Result<Vec<T>>
    where
        Q: IntoDbRequest + ?Sized,
        F: Fn(crate::db::Row) -> anyhow::Result<T>,
    {
        let rows = self.query(query).await?;
        rows.into_iter()
            .map(map_fn)
            .collect::<anyhow::Result<Vec<T>>>()
    }

    pub async fn query_one<Q>(&self, query: &Q) -> anyhow::Result<Option<crate::db::Row>>
    where
        Q: IntoDbRequest + ?Sized,
    {
        let rows = self.query(query).await?;
        Ok(rows.into_iter().next())
    }

    pub async fn query_string<Q>(&self, query: &Q) -> anyhow::Result<Option<String>>
    where
        Q: IntoDbRequest + ?Sized,
    {
        let row = self.query_one(query).await?;
        Ok(row.and_then(|r| r.get_string(0)))
    }

    pub async fn query_int<Q>(&self, query: &Q) -> anyhow::Result<Option<i32>>
    where
        Q: IntoDbRequest + ?Sized,
    {
        let row = self.query_one(query).await?;
        Ok(row.and_then(|r| r.get_int(0)))
    }

    #[allow(dead_code)]
    pub async fn query_date<Q>(&self, query: &Q) -> anyhow::Result<Option<chrono::NaiveDateTime>>
    where
        Q: IntoDbRequest + ?Sized,
    {
        let row = self.query_one(query).await?;
        Ok(row.and_then(|r| r.get_date(0)))
    }
}

fn spawn_lane(lane: &str, connections: Vec<Connection>) -> Arc<[UnboundedSender<Command>]> {
    let mut senders = Vec::with_capacity(connections.len());

    for (index, connection) in connections.into_iter().enumerate() {
        let (tx, rx) = mpsc::unbounded_channel();
        spawn_db_actor(lane, index, rx, connection);
        senders.push(tx);
    }

    senders.into()
}

fn spawn_db_actor(
    lane: &str,
    index: usize,
    rx: UnboundedReceiver<Command>,
    connection: Connection,
) {
    if matches!(connection, Connection::Sqlite(_)) {
        let name = format!("db-sqlite-{}-{}", lane, index);
        std::thread::Builder::new()
            .name(name)
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("failed to build SQLite database runtime");
                runtime.block_on(run_db(Db::new(rx, connection)));
            })
            .expect("failed to spawn SQLite database thread");
    } else {
        tokio::spawn(run_db(Db::new(rx, connection)));
    }
}

#[tracing::instrument(name = "db", skip_all)]
async fn run_db(mut db: Db) {
    while let Some(command) = db.rx.recv().await {
        let name = command.name();
        let start = Instant::now();
        db.handle_command(command).await;
        let elapsed = start.elapsed();
        if elapsed > Duration::from_millis(50) {
            tracing::warn!(
                command = name,
                elapsed_ms = elapsed.as_millis() as u64,
                "Slow db command"
            );
        }
    }
}
