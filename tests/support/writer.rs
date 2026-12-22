use crate::collection::app_names::NameInputs;
use crate::collection::dual_logs::ReadLimits;
use crate::collection::log_events::{AppIdentity, LocalTimestamp, LogRole};
use crate::domain::{
    Completeness, Confidence, EndReason, Endpoint, LocalClock, OriginalSession, Precision,
    SessionValues, TimeSource,
};
use crate::schema::Store;
use crate::schema::runtime::writer::{
    CollectionBase, CollectionCandidate, CollectionChange, CollectionCommit,
};
use crate::schema::runtime::{OpenProcess, OpenSession, OpenState};
use rusqlite::types::Value;
use std::collections::BTreeMap;
use std::path::Path;

pub const APP: AppIdentity = AppIdentity::Steam(81_000_101);
pub const SESSION: [u8; 16] = [11; 16];
pub const CURRENT: &str = "Steam Root/logs/gameprocess_log.txt";
pub const PREVIOUS: &str = "Steam Root/logs/gameprocess_log.previous.txt";
pub const START: &[u8] = b"[2032-01-02 20:00:00] AppID 81000101 adding PID 4101\r\n";

pub fn scan<'base>(source: &Path, base: &'base CollectionBase) -> CollectionCandidate<'base> {
    base.scan(
        Some(source),
        ReadLimits::default(),
        &NameInputs::default(),
        || false,
    )
    .expect("synthetic collection")
}

pub fn plan<'base>(
    source: &Path,
    base: &'base CollectionBase,
    request: u8,
    change: Option<CollectionChange>,
) -> CollectionCommit<'base> {
    let candidate = scan(source, base);
    let mut results = candidate.results();
    if let Some(change) = change {
        let claims: Vec<_> = candidate.observations().collect();
        results.apply(&claims, change).expect("synthetic result");
    }
    candidate
        .bind([request; 16], results, Vec::new())
        .expect("synthetic bound request")
}

pub fn point(hour: u8) -> Endpoint {
    Endpoint {
        local: Some(LocalClock {
            time: LocalTimestamp {
                year: 2032,
                month: 1,
                day: 2,
                hour,
                minute: 0,
                second: 0,
            },
            microsecond: 0,
        }),
        utc_micros: None,
        offset_minutes: None,
        zone: None,
        daylight: None,
        precision: Precision::Second,
        source: TimeSource::Observed,
    }
}

pub fn open(id: [u8; 16]) -> OpenSession {
    OpenSession {
        id,
        app: APP,
        account: None,
        state: OpenState::Tracking,
        start: Some(point(20)),
        end_candidate: None,
        last_reliable: Some(point(20)),
        processes: BTreeMap::from([(
            OpenProcess {
                pid: 4101,
                instance: 1,
            },
            None,
        )]),
    }
}

pub fn original(id: [u8; 16]) -> OriginalSession {
    OriginalSession {
        id,
        app: APP,
        account: None,
        dedup_key: [id[0]; 32],
        archived_utc_micros: 1_956_706_800_000_000,
        values: SessionValues {
            start: Some(point(20)),
            end: Some(point(21)),
            last_reliable: None,
            completeness: Completeness::Complete,
            end_reason: EndReason::Unknown,
            reason_confidence: Confidence::Unknown,
            excluded: false,
        },
    }
}

pub fn offsets(store: &mut Store) -> [Option<u64>; 2] {
    let cursor = store.restore_cursor().expect("persisted cursor");
    [LogRole::Previous, LogRole::Current]
        .map(|role| cursor.cursor(role).map(|slot| slot.position.offset))
}

pub fn count(store: &mut Store, table: &str) -> i64 {
    store
        .test_connection()
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .expect("fixture count")
}

pub fn image(store: &mut Store) -> Vec<Vec<Vec<Value>>> {
    let db = store.test_connection();
    [
        ("runtime_state", "singleton"),
        ("games", "app_id"),
        ("time_points", "point_id"),
        ("session_values", "value_id"),
        ("sessions", "history_seq"),
        ("revisions", "session_id,revision_no"),
        ("open_sessions", "open_id"),
        ("open_processes", "open_id,pid,instance_no"),
        ("pending_reviews", "review_id"),
        ("source_cursors", "role"),
        ("write_requests", "request_id"),
    ]
    .into_iter()
    .map(|(table, order)| {
        let mut stmt = db
            .prepare(&format!("SELECT * FROM {table} ORDER BY {order}"))
            .unwrap();
        let columns = stmt.column_count();
        stmt.query_map([], |row| {
            (0..columns).map(|column| row.get(column)).collect()
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
    })
    .collect()
}
