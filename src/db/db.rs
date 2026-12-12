use tokio::sync::mpsc::UnboundedReceiver;

use crate::db::Connection;

use super::{Command, DbRequest};

#[derive(Debug)]
pub struct Db {
    pub rx: UnboundedReceiver<Command>,
    connection: Connection,
    transaction_active: bool,
}

mod execute;
mod query;
mod transaction;

impl Db {
    pub fn new(rx: UnboundedReceiver<Command>, connection: Connection) -> Self {
        Self {
            rx,
            connection,
            transaction_active: false,
        }
    }

    pub async fn handle_command(&mut self, command: Command) {
        match command {
            Command::Execute(query, resp_tx) => {
                let result = match query {
                    DbRequest::Raw(query) => self.execute_returning_id(&query).await,
                    DbRequest::Prepared(query) => self.execute_prepared_returning_id(&query).await,
                };
                let _ = resp_tx.send(result);
            }
            Command::Query(query, resp_tx) => {
                let result = match query {
                    DbRequest::Raw(query) => self.query(&query).await,
                    DbRequest::Prepared(query) => self.query_prepared(&query).await,
                };
                let _ = resp_tx.send(result);
            }
            Command::Transaction(transaction, resp_tx) => {
                let result = self.run_transaction(transaction).await;
                let _ = resp_tx.send(result);
            }
        }
    }

    pub(super) async fn with_transaction_rollback<T>(
        &mut self,
        result: anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                self.rollback_if_transaction_active().await;
                Err(error)
            }
        }
    }

    pub(super) async fn rollback_if_transaction_active(&mut self) {
        if self.transaction_active {
            if let Err(error) = self.execute_inner("ROLLBACK").await {
                tracing::error!("Failed to rollback transaction: {}", error);
            }
            self.transaction_active = false;
        }
    }

    pub(super) async fn reconnect_mysql(&mut self) -> anyhow::Result<()> {
        if self.transaction_active {
            // The server rolls back uncommitted work when the connection drops. Do not retry the
            // statement on a fresh connection, or the rest of the transaction would silently run
            // in autocommit mode.
            self.transaction_active = false;
            anyhow::bail!("MySQL connection closed during transaction");
        }

        if let crate::db::Connection::Mysql(ref mut mysql) = self.connection {
            tracing::warn!("MySQL connection closed, reconnecting...");
            mysql.conn = mysql_async::Conn::from_url(mysql.url.clone()).await?;
        }
        Ok(())
    }
}

pub(super) fn is_mysql_connection_closed(e: &anyhow::Error) -> bool {
    if let Some(mysql_err) = e.downcast_ref::<mysql_async::Error>() {
        match mysql_err {
            mysql_async::Error::Driver(mysql_async::DriverError::ConnectionClosed) => true,
            mysql_async::Error::Io(io_err) => {
                let msg = io_err.to_string().to_lowercase();
                msg.contains("connection closed")
                    || msg.contains("connection to the server is closed")
            }
            _ => false,
        }
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use crate::db::{Connection, Db, DbHandle, DbTransaction, TransactionFuture, insert_params};

    struct InsertRows {
        prefix: String,
        rows: usize,
    }

    impl DbTransaction for InsertRows {
        fn run<'a>(self: Box<Self>, db: &'a mut Db) -> TransactionFuture<'a> {
            Box::pin(async move {
                for index in 0..self.rows {
                    let tag = format!("{}-{}", self.prefix, index);
                    db.execute_prepared(&insert_params(
                        "INSERT INTO test_rows (tag) VALUES (:tag)",
                        &[("tag", &tag)],
                    ))
                    .await?;
                }

                Ok(())
            })
        }
    }

    struct FailingTransaction;

    impl DbTransaction for FailingTransaction {
        fn run<'a>(self: Box<Self>, db: &'a mut Db) -> TransactionFuture<'a> {
            Box::pin(async move {
                db.execute("INSERT INTO test_rows (tag) VALUES ('failing')")
                    .await?;
                Err(anyhow::anyhow!("transaction failed"))
            })
        }
    }

    #[test]
    fn test_db_creation() {
        let (_, rx) = tokio::sync::mpsc::unbounded_channel();
        let connection = Connection::Sqlite(rusqlite::Connection::open_in_memory().unwrap());
        let db = Db::new(rx, connection);
        assert!(!db.transaction_active);
    }

    #[tokio::test]
    async fn test_db_transaction_rollback() {
        let (_, rx) = tokio::sync::mpsc::unbounded_channel();
        let connection = Connection::Sqlite(rusqlite::Connection::open_in_memory().unwrap());
        let mut db = Db::new(rx, connection);
        db.execute("CREATE TABLE test (id INTEGER PRIMARY KEY)")
            .await
            .unwrap();
        db.execute("INSERT INTO test (id) VALUES (1)")
            .await
            .unwrap();
        db.start_transaction().await.unwrap();
        db.execute("INSERT INTO test (id) VALUES (2)")
            .await
            .unwrap();
        db.rollback_transaction().await.unwrap();

        let row = db.query("SELECT COUNT(1) FROM test").await.unwrap();
        assert_eq!(row[0].columns[0], crate::db::row::SqlValue::Int(1));
        assert!(!db.transaction_active);
    }

    #[tokio::test]
    async fn test_db_transaction_commit() {
        let (_, rx) = tokio::sync::mpsc::unbounded_channel();
        let connection = Connection::Sqlite(rusqlite::Connection::open_in_memory().unwrap());
        let mut db = Db::new(rx, connection);
        db.execute("CREATE TABLE test (id INTEGER PRIMARY KEY)")
            .await
            .unwrap();
        db.execute("INSERT INTO test (id) VALUES (1)")
            .await
            .unwrap();
        db.start_transaction().await.unwrap();
        db.execute("INSERT INTO test (id) VALUES (2)")
            .await
            .unwrap();
        db.commit_transaction().await.unwrap();

        let row = db.query("SELECT COUNT(1) FROM test").await.unwrap();
        assert_eq!(row[0].columns[0], crate::db::row::SqlValue::Int(2));
        assert!(!db.transaction_active);
    }

    #[tokio::test]
    async fn test_db_transaction_error_handling() {
        let (_, rx) = tokio::sync::mpsc::unbounded_channel();
        let connection = Connection::Sqlite(rusqlite::Connection::open_in_memory().unwrap());
        let mut db = Db::new(rx, connection);
        db.execute("CREATE TABLE test (id INTEGER PRIMARY KEY)")
            .await
            .unwrap();
        db.start_transaction().await.unwrap();
        let result = db.execute("INSERT INTO test (id) VALUES ('invalid')").await;
        assert!(result.is_err());
        assert!(!db.transaction_active);

        let row = db.query("SELECT COUNT(1) FROM test").await.unwrap();
        assert_eq!(row[0].columns[0], crate::db::row::SqlValue::Int(0));
    }

    #[tokio::test]
    async fn execute_returning_id_matches_inserted_row() {
        let db = DbHandle::new(Connection::Sqlite(
            rusqlite::Connection::open_in_memory().unwrap(),
        ));
        db.execute(
            "CREATE TABLE test_rows (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT UNIQUE)",
        )
        .await
        .unwrap();

        let mut handles = Vec::new();
        for task in 0..16 {
            let db = db.clone();
            handles.push(tokio::spawn(async move {
                let name = format!("name-{task}");
                let id = db
                    .execute_returning_id(&insert_params(
                        "INSERT INTO test_rows (name) VALUES (:name)",
                        &[("name", &name)],
                    ))
                    .await
                    .unwrap()
                    .unwrap();

                (id, name)
            }));
        }

        for handle in handles {
            let (id, name) = handle.await.unwrap();
            let row = db
                .query_one(&insert_params(
                    "SELECT id FROM test_rows WHERE name = :name",
                    &[("name", &name)],
                ))
                .await
                .unwrap()
                .unwrap();

            assert_eq!(row.get_int(0).unwrap() as u64, id);
        }
    }

    #[tokio::test]
    async fn concurrent_transactions_do_not_interleave() {
        let db = DbHandle::new(Connection::Sqlite(
            rusqlite::Connection::open_in_memory().unwrap(),
        ));
        db.execute("CREATE TABLE test_rows (id INTEGER PRIMARY KEY AUTOINCREMENT, tag TEXT)")
            .await
            .unwrap();

        let mut handles = Vec::new();
        for task in 0..8 {
            let db = db.clone();
            handles.push(tokio::spawn(async move {
                db.transaction(Box::new(InsertRows {
                    prefix: format!("tx{task}"),
                    rows: 5,
                }))
                .await
            }));
        }

        for handle in handles {
            handle.await.unwrap().unwrap();
        }

        let count = db
            .query_int("SELECT COUNT(1) FROM test_rows")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(count, 40);
    }

    #[tokio::test]
    async fn transaction_body_rolls_back_on_error() {
        let db = DbHandle::new(Connection::Sqlite(
            rusqlite::Connection::open_in_memory().unwrap(),
        ));
        db.execute("CREATE TABLE test_rows (id INTEGER PRIMARY KEY AUTOINCREMENT, tag TEXT)")
            .await
            .unwrap();

        let result = db.transaction(Box::new(FailingTransaction)).await;
        assert!(result.is_err());

        let count = db
            .query_int("SELECT COUNT(1) FROM test_rows")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(count, 0);
    }
}
