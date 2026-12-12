use super::super::{Db, PreparedQuery};
use crate::db::{db::is_mysql_connection_closed, params::sqlite_named_params};

impl Db {
    #[tracing::instrument(name = "db_execute", skip_all, fields(sql = %query), level = "debug")]
    pub async fn execute(&mut self, query: &str) -> anyhow::Result<()> {
        self.execute_returning_id(query).await.map(|_| ())
    }

    #[tracing::instrument(name = "db_execute_prepared", skip_all, level = "debug")]
    pub async fn execute_prepared(&mut self, query: &PreparedQuery) -> anyhow::Result<()> {
        self.execute_prepared_returning_id(query).await.map(|_| ())
    }

    /// Executes a statement and returns the insert id produced by that statement, if any.
    ///
    /// The id is captured on the same connection in the same actor turn as the statement, so
    /// no other command can run between the insert and reading the id.
    pub async fn execute_returning_id(&mut self, query: &str) -> anyhow::Result<Option<u64>> {
        let result = self.execute_inner(query).await;
        self.with_transaction_rollback(result).await
    }

    /// Executes a prepared statement and returns the insert id produced by that statement.
    pub async fn execute_prepared_returning_id(
        &mut self,
        query: &PreparedQuery,
    ) -> anyhow::Result<Option<u64>> {
        let result = self.execute_prepared_inner(query).await;
        self.with_transaction_rollback(result).await
    }

    pub(super) async fn execute_inner(&mut self, query: &str) -> anyhow::Result<Option<u64>> {
        match self.try_execute_inner(query).await {
            Err(e) if is_mysql_connection_closed(&e) => {
                self.reconnect_mysql().await?;
                self.try_execute_inner(query).await
            }
            result => result,
        }
    }

    async fn try_execute_inner(&mut self, query: &str) -> anyhow::Result<Option<u64>> {
        match self.connection {
            crate::db::Connection::Mysql(ref mut mysql) => {
                Self::execute_mysql_raw(&mut mysql.conn, query).await?;
                Ok(mysql.conn.last_insert_id().filter(|id| *id > 0))
            }
            crate::db::Connection::Sqlite(ref mut conn) => {
                Self::execute_sqlite_raw(conn, query)?;
                Ok(nonzero(conn.last_insert_rowid() as u64))
            }
        }
    }

    async fn execute_prepared_inner(
        &mut self,
        query: &PreparedQuery,
    ) -> anyhow::Result<Option<u64>> {
        match self.try_execute_prepared_inner(query).await {
            Err(e) if is_mysql_connection_closed(&e) => {
                self.reconnect_mysql().await?;
                self.try_execute_prepared_inner(query).await
            }
            result => result,
        }
    }

    async fn try_execute_prepared_inner(
        &mut self,
        query: &PreparedQuery,
    ) -> anyhow::Result<Option<u64>> {
        match self.connection {
            crate::db::Connection::Mysql(ref mut mysql) => {
                Self::execute_mysql_prepared(&mut mysql.conn, query).await?;
                Ok(mysql.conn.last_insert_id().filter(|id| *id > 0))
            }
            crate::db::Connection::Sqlite(ref mut conn) => {
                Self::execute_sqlite_prepared(conn, query)?;
                Ok(nonzero(conn.last_insert_rowid() as u64))
            }
        }
    }

    async fn execute_mysql_raw(conn: &mut mysql_async::Conn, query: &str) -> anyhow::Result<()> {
        mysql_async::prelude::Queryable::query_drop(conn, query).await?;
        Ok(())
    }

    async fn execute_mysql_prepared(
        conn: &mut mysql_async::Conn,
        query: &PreparedQuery,
    ) -> anyhow::Result<()> {
        mysql_async::prelude::Queryable::exec_drop(
            conn,
            &query.query,
            query.params.to_mysql_params(),
        )
        .await?;
        Ok(())
    }

    fn execute_sqlite_raw(conn: &mut rusqlite::Connection, query: &str) -> anyhow::Result<()> {
        conn.execute_batch(query)?;
        Ok(())
    }

    fn execute_sqlite_prepared(
        conn: &mut rusqlite::Connection,
        query: &PreparedQuery,
    ) -> anyhow::Result<()> {
        let mut stmt = conn.prepare(&query.query)?;
        let sqlite_values = query.params.to_sqlite_values();
        let named_params = sqlite_named_params(&sqlite_values);
        stmt.execute(named_params.as_slice())?;
        Ok(())
    }
}

fn nonzero(value: u64) -> Option<u64> {
    (value > 0).then_some(value)
}
