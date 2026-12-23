#[cfg(test)]
use super::request;
use super::{Store, StoreIssue};
use crate::collection::incremental::CursorState;
use rusqlite::Transaction;

#[path = "runtime/cursors.rs"]
mod cursors;
pub(super) use cursors::restore as restore_cursor_in;
#[path = "runtime/games.rs"]
mod games;
#[path = "runtime/open.rs"]
mod open;
#[path = "runtime/recovery.rs"]
pub(crate) mod recovery;
pub(super) use open::{has_open, read_all as read_open_in};
#[path = "runtime/reviews.rs"]
mod reviews;
#[path = "runtime/writer.rs"]
pub(crate) mod writer;

#[allow(
    unused_imports,
    reason = "Typed storage entry points for the collection writer"
)]
pub(crate) use open::{MAX_PROCESSES, OpenProcess, OpenSession, OpenState};
#[allow(
    unused_imports,
    reason = "Typed storage entry points for the collection writer"
)]
pub(crate) use reviews::PendingReview;

/// Each fallible write consumes the handle. An error drops the transaction,
/// including everything staged by earlier operations on the same handle.
pub(crate) struct RuntimeWrite<'db> {
    tx: Transaction<'db>,
    business_changed: bool,
}

impl Store {
    pub(crate) fn restore_cursor(&mut self) -> Result<CursorState, StoreIssue> {
        let tx = self.database.connection.transaction()?;
        let state = cursors::restore(&tx)?;
        tx.commit()?;
        Ok(state)
    }

    #[cfg(test)]
    pub(crate) fn test_runtime_write(&mut self) -> Result<RuntimeWrite<'_>, StoreIssue> {
        Ok(RuntimeWrite::new(self.write_transaction()?))
    }
}

impl RuntimeWrite<'_> {
    pub(crate) fn confirmed_cursor(&self) -> Result<CursorState, StoreIssue> {
        cursors::restore(&self.tx)
    }

    #[cfg(test)]
    pub(crate) fn commit(self) -> Result<(), StoreIssue> {
        if self.business_changed {
            request::advance_version(&self.tx)?;
        }
        self.tx.commit()?;
        Ok(())
    }
}

impl<'db> RuntimeWrite<'db> {
    fn new(tx: Transaction<'db>) -> Self {
        Self {
            tx,
            business_changed: false,
        }
    }
}
