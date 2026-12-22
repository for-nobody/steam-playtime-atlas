use super::{Store, StoreIssue, request};
use crate::collection::incremental::CursorState;
use rusqlite::Transaction;

#[path = "runtime/cursors.rs"]
mod cursors;
#[path = "runtime/games.rs"]
mod games;
#[path = "runtime/open.rs"]
mod open;
#[path = "runtime/reviews.rs"]
mod reviews;

#[allow(
    unused_imports,
    reason = "Typed storage entry points for the collection writer"
)]
pub(crate) use open::{OpenProcess, OpenSession, OpenState};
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

    pub(crate) fn runtime_write(&mut self) -> Result<RuntimeWrite<'_>, StoreIssue> {
        Ok(RuntimeWrite {
            tx: self.write_transaction()?,
            business_changed: false,
        })
    }
}

impl RuntimeWrite<'_> {
    pub(crate) fn confirmed_cursor(&self) -> Result<CursorState, StoreIssue> {
        cursors::restore(&self.tx)
    }

    pub(crate) fn commit(self) -> Result<(), StoreIssue> {
        if self.business_changed {
            request::advance_version(&self.tx)?;
        }
        self.tx.commit()?;
        Ok(())
    }
}
