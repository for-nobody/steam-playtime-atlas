use super::request::{Content, Kind, Request, now_utc};
use super::{SessionValues, Store, StoreIssue, insert_values, read_values};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

#[path = "actions.rs"]
mod actions;
#[path = "review.rs"]
pub(crate) mod review;
pub(crate) use super::request::RequestId;
pub(super) use actions::stage_suggestion;
#[allow(unused_imports, reason = "Typed entry points for storage callers")]
pub(crate) use actions::{
    AliasEdit, AppPolicy, AppPolicyEdit, Decision, DecisionEdit, DecisionResult, Suggestion,
    SuggestionEntry, SuggestionPage, SuggestionStatus,
};

pub(crate) type SessionId = [u8; 16];

pub(super) fn current_in(
    db: &Connection,
    session: SessionId,
) -> Result<(i64, SessionValues), StoreIssue> {
    let head = Head::load(db, session)?;
    Ok((head.revision, load_values(db, head.value)?))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct RevisionResult {
    pub(crate) revision: i64,
    pub(crate) data_version: i64,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RevisionStage {
    Receipt,
    Committed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i64)]
pub(crate) enum Operation {
    Replace = 1,
    Undo = 2,
    RestoreOriginal = 3,
    SetExcluded = 4,
    AcceptSuggestion = 5,
}

pub(crate) enum RevisionChange<'a> {
    Replace(&'a SessionValues),
    Undo,
    RestoreOriginal,
    SetExcluded(bool),
}

pub(crate) struct RevisionEdit<'a> {
    pub(crate) request: RequestId,
    pub(crate) session: SessionId,
    pub(crate) expected_revision: i64,
    pub(crate) change: RevisionChange<'a>,
    pub(crate) reason: Option<&'a str>,
}

pub(crate) struct Revision {
    pub(crate) parent: i64,
    pub(crate) operation: Operation,
    pub(crate) request: RequestId,
    pub(crate) before: SessionValues,
    pub(crate) after: SessionValues,
    pub(crate) modified_utc_micros: i64,
    pub(crate) reason: Option<String>,
}

struct Head {
    revision: i64,
    original: i64,
    value: i64,
}

impl Head {
    fn load(db: &Connection, session: SessionId) -> Result<Self, StoreIssue> {
        db.query_row(
            "SELECT coalesce(r.revision_no,0), s.original_value, coalesce(r.after_value,s.original_value)
             FROM sessions s LEFT JOIN revisions r ON r.session_id=s.session_id
             WHERE s.session_id=?1 ORDER BY r.revision_no DESC LIMIT 1",
            [session],
            |row| Ok(Self { revision: row.get(0)?, original: row.get(1)?, value: row.get(2)? }),
        )
        .optional()?
        .ok_or(StoreIssue::NotFound)
    }

    fn require_parent(&self, expected: i64) -> Result<(), StoreIssue> {
        if self.revision != expected {
            return Err(StoreIssue::StaleParent);
        }
        Ok(())
    }
}

/// Present only for editor requests. A lookup never takes a write lock.
pub(crate) struct Guard<'a> {
    pub device: [u8; 16],
    pub version: u64,
    pub alias: Option<&'a str>,
    pub lookup: bool,
    pub authorized: &'a dyn Fn() -> bool,
    pub fresh: &'a dyn Fn() -> bool,
}
impl Guard<'_> {
    fn replay(
        guard: Option<&Self>,
        tx: &Transaction<'_>,
        request: &Request,
    ) -> Result<Option<i64>, StoreIssue> {
        if let Some(g) = guard {
            // Linearize admission after any wait for the writer. No network work here.
            if !(g.authorized)() {
                return Err(StoreIssue::Cancelled);
            }
            if super::database_state(tx)?.device_id != g.device {
                return Err(StoreIssue::StaleBusiness);
            }
        }
        let result = request.replay(tx)?;
        if result.is_none() && guard.is_some_and(|g| g.lookup) {
            return Err(StoreIssue::NotFound);
        }
        Ok(result)
    }
    fn check(guard: Option<&Self>, tx: &Transaction<'_>) -> Result<(), StoreIssue> {
        if let Some(g) = guard
            && (!(g.fresh)() || super::database_state(tx)?.data_version != g.version)
        {
            return Err(StoreIssue::StaleBusiness);
        }
        Ok(())
    }
}

impl Store {
    fn edit_transaction(
        &mut self,
        guard: Option<&Guard<'_>>,
    ) -> Result<Transaction<'_>, StoreIssue> {
        if guard.is_some_and(|g| g.lookup) {
            Ok(self.database.connection.transaction()?)
        } else {
            self.write_transaction()
        }
    }

    pub(crate) fn current_session(
        &self,
        session: SessionId,
    ) -> Result<(i64, SessionValues), StoreIssue> {
        current_in(&self.database.connection, session)
    }

    pub(crate) fn revision(&self, session: SessionId, number: i64) -> Result<Revision, StoreIssue> {
        let db = &self.database.connection;
        let (parent, operation, request, before, after, modified_utc_micros, reason) = db
            .query_row(
                "SELECT coalesce(parent_no,0), operation, request_id, before_value, after_value,
                        modified_utc_micros, reason FROM revisions WHERE session_id=?1 AND revision_no=?2",
                params![session, number],
                |row| {
                    let operation = match row.get::<_, i64>(1)? {
                        1 => Operation::Replace,
                        2 => Operation::Undo,
                        3 => Operation::RestoreOriginal,
                        4 => Operation::SetExcluded,
                        5 => Operation::AcceptSuggestion,
                        _ => return Err(rusqlite::Error::InvalidQuery),
                    };
                    Ok((row.get(0)?, operation, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?))
                },
            )
            .optional()?
            .ok_or(StoreIssue::NotFound)?;
        Ok(Revision {
            parent,
            operation,
            request,
            before: load_values(db, before)?,
            after: load_values(db, after)?,
            modified_utc_micros,
            reason,
        })
    }

    pub(crate) fn append_revision(
        &mut self,
        edit: RevisionEdit<'_>,
    ) -> Result<RevisionResult, StoreIssue> {
        self.append_revision_inner(
            edit,
            None,
            #[cfg(test)]
            |_| {},
        )
    }

    #[cfg(test)]
    pub(crate) fn test_append_revision(
        &mut self,
        edit: RevisionEdit<'_>,
        gate: impl FnMut(RevisionStage),
    ) -> Result<RevisionResult, StoreIssue> {
        self.append_revision_inner(edit, None, gate)
    }

    pub(crate) fn append_revision_inner(
        &mut self,
        edit: RevisionEdit<'_>,
        guard: Option<&Guard<'_>>,
        #[cfg(test)] mut gate: impl FnMut(RevisionStage),
    ) -> Result<RevisionResult, StoreIssue> {
        if edit.expected_revision < 0 {
            return Err(StoreIssue::InvalidInput);
        }
        let operation = match edit.change {
            RevisionChange::Replace(_) => Operation::Replace,
            RevisionChange::Undo => Operation::Undo,
            RevisionChange::RestoreOriginal => Operation::RestoreOriginal,
            RevisionChange::SetExcluded(_) => Operation::SetExcluded,
        };
        let mut content = Content::new(b"revision");
        content.bytes(&edit.session);
        content.number(edit.expected_revision);
        content.number(operation as i64);
        match edit.change {
            RevisionChange::Replace(values) => content.values(values)?,
            RevisionChange::SetExcluded(excluded) => content.number(i64::from(excluded)),
            _ => {}
        }
        content.text(edit.reason)?;
        let request = Request::new(edit.request, Kind::Revision, &content)?;
        let tx = self.edit_transaction(guard)?;
        if let Some(data_version) = Guard::replay(guard, &tx, &request)? {
            let revision = tx.query_row(
                "SELECT revision_no FROM revisions WHERE request_id=?1",
                [edit.request],
                |row| row.get(0),
            )?;
            tx.commit()?;
            return Ok(RevisionResult {
                revision,
                data_version,
            });
        }
        let head = Head::load(&tx, edit.session)?;
        head.require_parent(edit.expected_revision)?;
        Guard::check(guard, &tx)?;
        let before = load_values(&tx, head.value)?;
        let after = match edit.change {
            RevisionChange::Replace(values) => {
                if values == &before {
                    return Err(StoreIssue::NoChange);
                }
                insert_values(&tx, values)?
            }
            RevisionChange::Undo if head.revision > 0 => tx.query_row(
                "SELECT before_value FROM revisions WHERE session_id=?1 AND revision_no=?2",
                params![edit.session, head.revision],
                |row| row.get(0),
            )?,
            RevisionChange::Undo => return Err(StoreIssue::NoChange),
            RevisionChange::RestoreOriginal => head.original,
            RevisionChange::SetExcluded(excluded) => {
                if excluded == before.excluded {
                    return Err(StoreIssue::NoChange);
                }
                tx.query_row(
                    "INSERT INTO session_values (start_point,end_point,last_reliable_point,
                        completeness,end_reason,reason_confidence,excluded)
                     SELECT start_point,end_point,last_reliable_point,
                        completeness,end_reason,reason_confidence,?2
                     FROM session_values WHERE value_id=?1 RETURNING value_id",
                    params![head.value, excluded],
                    |row| row.get(0),
                )?
            }
        };
        if after == head.value
            || matches!(operation, Operation::RestoreOriginal) && load_values(&tx, after)? == before
        {
            return Err(StoreIssue::NoChange);
        }
        if operation == Operation::SetExcluded && super::schema_version(&tx)? == 2 {
            tx.execute("INSERT INTO calendar_segments SELECT ?1,starts,ends,minutes FROM calendar_segments WHERE value_id=?2",params![after,head.value])?;
        }
        let data_version = request.record(&tx)?;
        let revision = write_revision(
            &tx,
            NewRevision {
                session: edit.session,
                head,
                after,
                operation,
                request: edit.request,
                reason: edit.reason,
                modified: now_utc()?,
            },
        )?;
        #[cfg(test)]
        gate(RevisionStage::Receipt);
        tx.commit()?;
        #[cfg(test)]
        gate(RevisionStage::Committed);
        Ok(RevisionResult {
            revision,
            data_version,
        })
    }
}

struct NewRevision<'a> {
    session: SessionId,
    head: Head,
    after: i64,
    operation: Operation,
    request: RequestId,
    reason: Option<&'a str>,
    modified: i64,
}

fn write_revision(tx: &Transaction<'_>, row: NewRevision<'_>) -> Result<i64, StoreIssue> {
    let number = row
        .head
        .revision
        .checked_add(1)
        .ok_or(StoreIssue::InvalidMetadata)?;
    tx.execute(
        "INSERT INTO revisions (session_id, revision_no, parent_no, request_id, operation,
            before_value, after_value, modified_utc_micros, reason)
         VALUES (?1,?2,NULLIF(?3,0),?4,?5,?6,?7,?8,?9)",
        params![
            row.session,
            number,
            row.head.revision,
            row.request,
            row.operation as i64,
            row.head.value,
            row.after,
            row.modified,
            row.reason,
        ],
    )?;
    Ok(number)
}

pub(super) fn load_values(db: &Connection, value: i64) -> Result<SessionValues, StoreIssue> {
    Ok(db.query_row(
        "SELECT v.completeness, v.end_reason, v.reason_confidence, v.excluded,
            a.local_date, a.local_micros, a.utc_micros, a.offset_minutes, a.zone_kind, a.zone_name, a.precision, a.source, a.daylight,
            b.local_date, b.local_micros, b.utc_micros, b.offset_minutes, b.zone_kind, b.zone_name, b.precision, b.source, b.daylight,
            c.local_date, c.local_micros, c.utc_micros, c.offset_minutes, c.zone_kind, c.zone_name, c.precision, c.source, c.daylight
         FROM session_values v
         LEFT JOIN time_points a ON a.point_id=v.start_point
         LEFT JOIN time_points b ON b.point_id=v.end_point
         LEFT JOIN time_points c ON c.point_id=v.last_reliable_point
         WHERE v.value_id=?1",
        [value],
        |row| read_values(row, 0),
    )?)
}
