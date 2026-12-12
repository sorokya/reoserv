use crate::db::{Db, DbTransaction};

impl Db {
    /// Runs `transaction` inside a single transaction on the actor's connection.
    ///
    /// The actor does not handle any other command while this future is running, so the
    /// transaction cannot interleave with another save or query.
    pub async fn run_transaction(
        &mut self,
        transaction: Box<dyn DbTransaction>,
    ) -> anyhow::Result<()> {
        self.start_transaction().await?;

        match transaction.run(self).await {
            Ok(()) => self.commit_transaction().await,
            Err(error) => {
                self.rollback_if_transaction_active().await;
                Err(error)
            }
        }
    }

    pub async fn start_transaction(&mut self) -> anyhow::Result<()> {
        let query = match self.connection {
            crate::db::Connection::Mysql(_) => "START TRANSACTION",
            crate::db::Connection::Sqlite(_) => "BEGIN TRANSACTION",
        };
        self.execute(query).await?;
        self.transaction_active = true;
        Ok(())
    }

    pub async fn commit_transaction(&mut self) -> anyhow::Result<()> {
        if !self.transaction_active {
            return Err(anyhow::anyhow!("No active transaction to commit"));
        }
        self.execute("COMMIT").await?;
        self.transaction_active = false;
        Ok(())
    }

    #[allow(dead_code)]
    pub async fn rollback_transaction(&mut self) -> anyhow::Result<()> {
        if !self.transaction_active {
            return Err(anyhow::anyhow!("No active transaction to rollback"));
        }
        self.execute("ROLLBACK").await?;
        self.transaction_active = false;
        Ok(())
    }
}
