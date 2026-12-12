use std::time::{Duration, Instant};

use tokio::sync::mpsc::{self, UnboundedSender};

use super::{Command, Connection, Db, DbTransaction, IntoDbRequest};

#[derive(Debug, Clone)]
pub struct DbHandle {
    tx: UnboundedSender<Command>,
}

impl DbHandle {
    pub fn new(connection: Connection) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let db = Db::new(rx, connection);
        tokio::spawn(run_db(db));
        Self { tx }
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
        let _ = self
            .tx
            .send(Command::Execute(query.to_db_request(), resp_tx));
        resp_rx.await?
    }

    /// Runs a unit of work inside a single transaction on the database actor.
    pub async fn transaction(&self, transaction: Box<dyn DbTransaction>) -> anyhow::Result<()> {
        let (resp_tx, resp_rx) = tokio::sync::oneshot::channel();
        let _ = self.tx.send(Command::Transaction(transaction, resp_tx));
        resp_rx.await?
    }

    pub async fn query<Q>(&self, query: &Q) -> anyhow::Result<Vec<crate::db::Row>>
    where
        Q: IntoDbRequest + ?Sized,
    {
        let (resp_tx, resp_rx) = tokio::sync::oneshot::channel();
        let _ = self.tx.send(Command::Query(query.to_db_request(), resp_tx));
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

#[tracing::instrument(name = "db", skip_all)]
async fn run_db(mut db: Db) {
    loop {
        if let Some(command) = db.rx.recv().await {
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
}
