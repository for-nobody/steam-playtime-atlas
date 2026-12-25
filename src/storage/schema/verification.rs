use super::super::domain::decode_app;
use super::runtime::restore_cursor_in;
use super::{Endpoint, StoreIssue, bootstrap, bootstrap_issue, valid_text, verify_schema};
use rusqlite::{Connection, Error, ErrorCode};
use std::path::Path;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum VerifyIssue {
    NotInitialized,
    Access,
    Busy,
    RecoveryRequired,
    Unsupported,
    Inconsistent,
    Failed,
}

impl From<StoreIssue> for VerifyIssue {
    fn from(issue: StoreIssue) -> Self {
        match issue {
            StoreIssue::NotInitialized => Self::NotInitialized,
            StoreIssue::Access
            | StoreIssue::IncompleteInitialization
            | StoreIssue::KeyUnavailable
            | StoreIssue::DatabaseUnreadable => Self::Access,
            StoreIssue::Busy => Self::Busy,
            StoreIssue::RecoveryRequired => Self::RecoveryRequired,
            StoreIssue::ForeignDatabase
            | StoreIssue::UnsupportedSchemaVersion
            | StoreIssue::UnsupportedCursorFormat
            | StoreIssue::UnsupportedEnvelope
            | StoreIssue::CipherUnavailable => Self::Unsupported,
            StoreIssue::SchemaObjects
            | StoreIssue::InvalidMetadata
            | StoreIssue::CursorCorrupt
            | StoreIssue::CursorNeedsReview(_) => Self::Inconsistent,
            _ => Self::Failed,
        }
    }
}

impl From<Error> for VerifyIssue {
    fn from(error: Error) -> Self {
        match error {
            Error::SqliteFailure(code, _)
                if code.extended_code.get() == rusqlite::ffi::SQLITE_READONLY_ROLLBACK =>
            {
                Self::RecoveryRequired
            }
            Error::SqliteFailure(code, _) => match code.code {
                ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => Self::Busy,
                ErrorCode::DatabaseCorrupt => Self::Inconsistent,
                _ => Self::Failed,
            },
            _ => Self::Failed,
        }
    }
}

pub(crate) fn verify_read_only(local_app_data: &Path) -> Result<(), VerifyIssue> {
    // This separate connection accepts a fixed set of read-only checks.
    // It never goes through a writer or performs normal-write recovery.
    let mut opened =
        bootstrap::open_existing(local_app_data, true, |_| Ok(true)).map_err(bootstrap_issue)?;
    let db = &mut opened.connection;
    if !db.is_readonly("main")? {
        return Err(VerifyIssue::Failed);
    }
    db.busy_timeout(Duration::from_secs(2))?;
    db.pragma_update(None, "temp_store", "MEMORY")?;
    let snapshot = db.transaction()?;
    verify_schema(&snapshot)?;
    verify_contents(&snapshot)?;
    snapshot.commit()?;
    Ok(())
}

pub(super) fn verify_contents(snapshot: &rusqlite::Transaction<'_>) -> Result<(), VerifyIssue> {
    check_engine(snapshot)?;
    restore_cursor_in(snapshot)?;
    check_endpoints(snapshot)?;
    check_games(snapshot)?;
    for query in BUSINESS_CHECKS {
        if snapshot.query_row(query, [], |row| row.get::<_, bool>(0))? {
            return Err(VerifyIssue::Inconsistent);
        }
    }
    if super::schema_version(snapshot)? == 2 {
        for query in REVIEW_CHECKS {
            if snapshot.query_row(query, [], |row| row.get::<_, bool>(0))? {
                return Err(VerifyIssue::Inconsistent);
            }
        }
    }
    Ok(())
}

const REVIEW_CHECKS:&[&str]=&[
"SELECT EXISTS(SELECT 1 FROM review_batches b WHERE
    b.members<>(SELECT count(*) FROM review_members m WHERE m.batch_no=b.batch_no)
    OR EXISTS(SELECT 1 FROM write_requests WHERE request_id=b.root_id)
    OR (b.action=3 AND NOT EXISTS(SELECT 1 FROM review_batches p WHERE p.batch_no=b.reverses AND p.members=b.members)))",
"SELECT EXISTS(SELECT 1 FROM review_members m JOIN review_batches b USING(batch_no)
    JOIN revisions r USING(session_id,revision_no) JOIN write_requests q USING(request_id)
    WHERE b.result_version<>q.result_data_version OR b.modified<>r.modified_utc_micros
    OR (b.action<>3 AND r.operation<>1)
    OR (b.action=3 AND (r.operation<>2 OR NOT EXISTS(SELECT 1 FROM review_members p WHERE p.batch_no=b.reverses
      AND p.session_id=m.session_id AND p.revision_no=r.parent_no))))",
"SELECT EXISTS(SELECT 1 FROM calendar_segments c JOIN session_values v USING(value_id)
    LEFT JOIN time_points a ON a.point_id=v.start_point LEFT JOIN time_points b ON b.point_id=v.end_point
    WHERE a.utc_micros IS NULL OR b.utc_micros IS NULL OR c.starts<a.utc_micros OR c.ends>b.utc_micros
    OR EXISTS(SELECT 1 FROM calendar_segments d WHERE d.value_id=c.value_id AND d.starts<c.starts AND d.ends>c.starts))",
];

fn check_engine(db: &Connection) -> Result<(), VerifyIssue> {
    let hmac: String = db
        .query_row("PRAGMA cipher_use_hmac", [], |row| row.get(0))
        .map_err(|error| match error {
            Error::QueryReturnedNoRows => VerifyIssue::Unsupported,
            error => error.into(),
        })?;
    if hmac != "1" {
        return Err(VerifyIssue::Unsupported);
    }
    let mut cipher = db.prepare("PRAGMA main.cipher_integrity_check")?;
    // The locked SQLCipher build returns one named column and emits rows
    // only for problems. An unrecognized PRAGMA has no result columns.
    if cipher.column_count() != 1 || cipher.column_name(0)? != "cipher_integrity_check" {
        return Err(VerifyIssue::Unsupported);
    }
    if cipher.query([])?.next()?.is_some() {
        return Err(VerifyIssue::Inconsistent);
    }
    let mut structural = db.prepare("PRAGMA main.integrity_check(1)")?;
    let mut rows = structural.query([])?;
    let first = rows.next()?.ok_or(VerifyIssue::Failed)?;
    if first.get::<_, String>(0)? != "ok" || rows.next()?.is_some() {
        return Err(VerifyIssue::Inconsistent);
    }
    if db
        .prepare("PRAGMA main.foreign_key_check")?
        .query([])?
        .next()?
        .is_some()
    {
        return Err(VerifyIssue::Inconsistent);
    }
    Ok(())
}

fn check_endpoints(db: &Connection) -> Result<(), VerifyIssue> {
    let mut page = db.prepare(
        "SELECT point_id,local_date,local_micros,utc_micros,offset_minutes,zone_kind,zone_name,precision,source,daylight
         FROM time_points WHERE point_id>?1 ORDER BY point_id LIMIT 256",
    )?;
    let mut after = 0i64;
    loop {
        let mut rows = page.query([after])?;
        let previous = after;
        while let Some(row) = rows.next()? {
            after = row.get(0)?;
            match Endpoint::from_row(row, 1) {
                Ok(Some(_)) => {}
                _ => return Err(VerifyIssue::Inconsistent),
            }
        }
        if previous == after {
            return Ok(());
        }
    }
}

fn check_games(db: &Connection) -> Result<(), VerifyIssue> {
    let mut page = db.prepare(
        "SELECT app_id,known_name,alias FROM games WHERE app_id>?1 ORDER BY app_id LIMIT 256",
    )?;
    let mut after = [0u8; 9];
    loop {
        let mut rows = page.query([after])?;
        let previous = after;
        while let Some(row) = rows.next()? {
            after = row.get(0)?;
            if decode_app(after).is_err() {
                return Err(VerifyIssue::Inconsistent);
            }
            for name in [row.get::<_, Option<String>>(1)?, row.get(2)?]
                .into_iter()
                .flatten()
            {
                if !valid_text(&name, 4096) {
                    return Err(VerifyIssue::Inconsistent);
                }
            }
        }
        if previous == after {
            return Ok(());
        }
    }
}

const BUSINESS_CHECKS: &[&str] = &[
    "SELECT EXISTS(
        SELECT 1 FROM session_values v
        JOIN time_points a ON a.point_id=v.start_point
        JOIN time_points b ON b.point_id=v.end_point
        WHERE v.completeness=1 AND a.utc_micros>b.utc_micros
    )",
    // The effective head is the maximum revision. Each row must continue both
    // the previous sequence number and the previous committed value.
    "SELECT EXISTS(
        SELECT 1 FROM revisions r JOIN sessions s ON s.session_id=r.session_id
        JOIN write_requests q ON q.request_id=r.request_id
        LEFT JOIN revisions p ON p.session_id=r.session_id AND p.revision_no=r.parent_no
        LEFT JOIN write_requests pq ON pq.request_id=p.request_id
        WHERE r.before_value IS NOT coalesce(p.after_value,s.original_value)
           OR r.before_value=r.after_value
           OR (p.revision_no IS NOT NULL AND q.result_data_version<=pq.result_data_version)
           OR q.request_kind<>CASE r.operation WHEN 5 THEN 2 ELSE 1 END
           OR (r.operation=2 AND r.after_value IS NOT p.before_value)
           OR (r.operation=3 AND r.after_value<>s.original_value)
           OR (r.operation=5 AND NOT EXISTS(SELECT 1 FROM suggestion_decisions d
                WHERE d.request_id=r.request_id AND d.action=1
                  AND d.session_id=r.session_id AND d.revision_no=r.revision_no))
    )",
    "SELECT EXISTS(
        SELECT 1 FROM suggestion_decisions d
        JOIN recovery_suggestions s ON s.suggestion_id=d.suggestion_id
        JOIN write_requests q ON q.request_id=d.request_id
        LEFT JOIN suggestion_decisions p
            ON p.suggestion_id=d.suggestion_id AND p.decision_no=d.decision_no-1
        LEFT JOIN revisions r ON r.session_id=d.session_id AND r.revision_no=d.revision_no
        WHERE q.request_kind<>2
           OR (d.decision_no>1 AND (p.decision_no IS NULL OR p.action=d.action))
           OR (d.action=1 AND (r.operation IS NOT 5 OR r.request_id IS NOT d.request_id
                OR r.after_value IS NOT s.candidate_value OR r.parent_no IS NOT s.basis_revision_no
                OR r.modified_utc_micros<>d.decided_utc_micros))
    )",
    "SELECT EXISTS(
        SELECT 1 FROM app_policy_history h
        JOIN write_requests q ON q.request_id=h.request_id
        LEFT JOIN app_policy_history p ON p.app_id=h.app_id AND p.version=h.version-1
        LEFT JOIN write_requests pq ON pq.request_id=p.request_id
        WHERE q.request_kind<>3
           OR (h.version=1 AND h.before_excluded<>0)
           OR (h.version>1 AND (p.version IS NULL OR h.before_excluded<>p.after_excluded
                 OR q.result_data_version<=pq.result_data_version))
    )",
    "SELECT EXISTS(
        SELECT 1 FROM write_requests q
        WHERE q.result_data_version>(SELECT data_version FROM runtime_state)
           OR (q.request_kind<>5 AND q.result_data_version=0)
           OR (q.request_kind=1 AND NOT EXISTS(SELECT 1 FROM revisions r WHERE r.request_id=q.request_id))
           OR (q.request_kind=2 AND NOT EXISTS(SELECT 1 FROM suggestion_decisions d WHERE d.request_id=q.request_id))
           OR (q.request_kind=3 AND NOT EXISTS(SELECT 1 FROM app_policy_history p WHERE p.request_id=q.request_id))
    )",
    "SELECT EXISTS(
        SELECT 1 FROM open_sessions o
        WHERE EXISTS(SELECT 1 FROM sessions s WHERE s.session_id=o.open_id)
           OR (SELECT count(*) FROM open_processes p WHERE p.open_id=o.open_id)>1024
    )",
    "SELECT EXISTS(
        SELECT 1 FROM pending_reviews p
        LEFT JOIN sessions s ON s.session_id=p.session_id
        WHERE p.generation>(SELECT generation FROM runtime_state)
           OR p.review_reason NOT IN (1,2) OR p.app_id IS NULL
           OR (p.first_known_point IS NULL AND p.last_known_point IS NULL)
           OR (p.session_id IS NOT NULL AND p.app_id IS NOT s.app_id)
    )",
];
