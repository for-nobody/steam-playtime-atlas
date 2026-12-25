//! The receiver belongs to the instance's single writer. No user or network
//! wait inside a transaction. A receipt describes this request, not the head.
use super::{Change, Plan};
use crate::storage::schema::{Store, StoreIssue, history::*};
use std::{
    path::Path,
    sync::{
        Mutex,
        mpsc::{self, Receiver, SyncSender},
    },
};

pub(crate) fn channel<T>() -> (SyncSender<T>, Receiver<T>) {
    mpsc::sync_channel(8)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Receipt {
    pub version: i64,
    pub object: Option<i64>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Outcome {
    Queued,
    Executing,
    Saved(Receipt),
    Rejected(StoreIssue),
    Uncertain,
}
pub(crate) struct Ticket {
    plan: Plan,
    id: RequestId,
    state: Mutex<Outcome>,
    #[cfg(test)]
    pub gate: fn(RevisionStage),
}
impl Ticket {
    pub(crate) fn new(plan: Plan, id: RequestId) -> Self {
        Self {
            plan,
            id,
            state: Mutex::new(Outcome::Queued),
            #[cfg(test)]
            gate: |_| {},
        }
    }
    pub(crate) fn status(&self) -> Outcome {
        *self.state.lock().unwrap()
    }
    fn set(&self, result: Outcome) -> Outcome {
        *self.state.lock().unwrap() = result;
        result
    }

    fn run(&self, w: &mut Store, guard: &Guard<'_>) -> Result<Receipt, StoreIssue> {
        let p = &self.plan;
        let request = self.id;
        let app = p.app;
        let reason = p.reason.as_deref();
        let expected_revision = p.parent;
        let (version, object) = match &p.change {
            Change::Review(batch) => w.apply_review(
                request,
                batch,
                reason,
                guard,
                #[cfg(test)]
                |_| Ok(()),
            )?,
            Change::Alias(alias) => (
                w.set_alias_inner(
                    AliasEdit {
                        request,
                        app,
                        alias: alias.as_deref(),
                    },
                    Some(guard),
                )?,
                None,
            ),
            Change::Policy(excluded) => (
                w.append_app_policy_inner(
                    AppPolicyEdit {
                        request,
                        app,
                        expected_version: p.parent,
                        excluded: *excluded,
                        reason,
                    },
                    Some(guard),
                )?,
                Some(p.parent + 1),
            ),
            Change::Decide(id, action) => {
                let d = w.decide_suggestion_inner(
                    DecisionEdit {
                        request,
                        suggestion: *id,
                        expected_revision,
                        action: *action,
                    },
                    Some(guard),
                    #[cfg(test)]
                    self.gate,
                )?;
                (d.data_version, d.revision.or(Some(p.parent)))
            }
            action => {
                let change = match action {
                    Change::Replace(v) => RevisionChange::Replace(v),
                    Change::Undo => RevisionChange::Undo,
                    Change::Exclude(value) => RevisionChange::SetExcluded(*value),
                    _ => return Err(StoreIssue::InvalidInput),
                };
                let r = w.append_revision_inner(
                    RevisionEdit {
                        request,
                        session: p.session.ok_or(StoreIssue::InvalidInput)?,
                        expected_revision,
                        change,
                        reason,
                    },
                    Some(guard),
                    #[cfg(test)]
                    self.gate,
                )?;
                (r.data_version, Some(r.revision))
            }
        };
        Ok(Receipt { version, object })
    }

    fn guard<'a>(
        &'a self,
        lookup: bool,
        authorized: &'a dyn Fn() -> bool,
        fresh: &'a dyn Fn() -> bool,
    ) -> Guard<'a> {
        Guard {
            device: self.plan.device,
            version: self.plan.version,
            alias: self.plan.alias.as_deref(),
            lookup,
            authorized,
            fresh,
        }
    }

    // Called on the serial receiver, once the grant has been matched to the ticket.
    pub(crate) fn execute(
        &self,
        parent: &Path,
        authorized: &dyn Fn() -> bool,
        fresh: &dyn Fn() -> bool,
    ) -> Outcome {
        if !authorized() {
            return self.set(Outcome::Rejected(StoreIssue::Cancelled));
        }
        self.set(Outcome::Executing);
        let result = Store::open_write(parent)
            .and_then(|mut w| self.run(&mut w, &self.guard(false, authorized, fresh)));
        let outcome = match result {
            Ok(r) => Outcome::Saved(r),
            Err(
                StoreIssue::CommitUncertain
                | StoreIssue::StorageIo
                | StoreIssue::Query
                | StoreIssue::StorageFull,
            ) => {
                // Drop the questionable connection before any recovery or lookup.
                self.set(Outcome::Uncertain);
                return self.verify(parent, authorized);
            }
            Err(e) => Outcome::Rejected(e),
        };
        self.set(outcome)
    }

    pub(crate) fn verify(&self, parent: &Path, authorized: &dyn Fn() -> bool) -> Outcome {
        if !authorized() {
            return Outcome::Rejected(StoreIssue::Cancelled);
        }
        let known = self.status();
        if matches!(
            known,
            Outcome::Queued | Outcome::Executing | Outcome::Rejected(_)
        ) {
            return known;
        }
        let result = Store::open_read_only(parent)
            .and_then(|mut r| self.run(&mut r, &self.guard(true, authorized, &|| false)));
        match result {
            Ok(r) => self.set(Outcome::Saved(r)),
            Err(StoreIssue::NotFound) if known == Outcome::Uncertain => {
                self.set(Outcome::Rejected(StoreIssue::NotFound))
            }
            Err(StoreIssue::Cancelled) => Outcome::Rejected(StoreIssue::Cancelled),
            _ => Outcome::Uncertain,
        }
    }
}
