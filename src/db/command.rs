use std::{future::Future, pin::Pin};

use tokio::sync::oneshot;

use crate::db::{Db, DbRequest, Row};

pub type TransactionFuture<'a> = Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + 'a>>;

/// A unit of work that the database actor executes inside a single transaction.
///
/// The actor runs the whole body before handling another command, so statements from different
/// transactions can never interleave on the shared connection.
pub trait DbTransaction: Send + 'static {
    fn run<'a>(self: Box<Self>, db: &'a mut Db) -> TransactionFuture<'a>;
}

pub enum Command {
    Execute(DbRequest, oneshot::Sender<anyhow::Result<Option<u64>>>),
    Query(DbRequest, oneshot::Sender<anyhow::Result<Vec<Row>>>),
    Transaction(Box<dyn DbTransaction>, oneshot::Sender<anyhow::Result<()>>),
}

impl Command {
    pub fn name(&self) -> &'static str {
        match self {
            Command::Execute(..) => "Execute",
            Command::Query(..) => "Query",
            Command::Transaction(..) => "Transaction",
        }
    }
}
