#![cfg(windows)]

#[path = "../src/storage/access.rs"]
mod access;
#[path = "../src/storage/bootstrap.rs"]
mod bootstrap;
#[path = "../src/collection/mod.rs"]
pub mod collection;
#[path = "../src/storage/domain.rs"]
mod domain;
#[path = "../src/storage/engine.rs"]
mod engine;
#[path = "../src/storage/keys.rs"]
mod keys;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "../src/storage/schema.rs"]
mod schema;
pub use steam_playtime_atlas::lifecycle;

use collection::log_events::{AppIdentity, LocalTimestamp, LogRole, SourceLine, parse_log_line};
use domain::{
    Completeness, Confidence, EndReason, Endpoint, Game, LocalClock, NameOrigin, OriginalSession,
    Precision, SessionValues, TimeSource, ZoneKind,
};
use rusqlite::{Connection, Error as SqlError, params};
use sandbox::{Sandbox, plain_metadata};
use schema::{HISTORY_PAGE_SQL, Store, StoreIssue};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

const APP: AppIdentity = AppIdentity::Steam(81_000_101);
const NOON_UTC: i64 = 1_730_635_200_000_000; // 2024-11-03 12:00:00 UTC

struct Fixture(Sandbox);

impl Fixture {
    fn new() -> io::Result<Self> {
        Ok(Self(Sandbox::new()?))
    }

    fn parent(&self) -> PathBuf {
        self.0
            .path("LocalAppData")
            .expect("synthetic storage parent")
    }

    fn initial(&self) -> Store {
        Store::initialize(&self.parent()).expect("encrypted store initialization")
    }

    fn clean(&self) -> io::Result<()> {
        let root = lifecycle::data_directory(&self.parent());
        match plain_metadata(&root) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Ok(metadata) if metadata.is_dir() => {}
            _ => return Err(io::Error::other("unexpected schema fixture directory")),
        }
        self.0.check_sentinel()?;
        let mut files = Vec::new();
        for entry in fs::read_dir(&root)? {
            let entry = entry?;
            let meta = plain_metadata(&entry.path())?;
            if !meta.is_file()
                || !matches!(
                    entry.file_name().to_str(),
                    Some("playtime.db" | "playtime.key" | "playtime.db-journal")
                )
                || (entry.file_name() == "playtime.db-journal" && meta.len() != 0)
            {
                return Err(io::Error::other("unexpected schema fixture residue"));
            }
            files.push(entry.path());
        }
        for path in files {
            fs::remove_file(path)?;
        }
        fs::remove_dir(root)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let cleaned = self.clean();
        if !std::thread::panicking() {
            cleaned.expect("schema fixture cleanup");
        }
    }
}

fn recorded_game(app: AppIdentity) -> Game {
    Game {
        app,
        known_name: Some(("XXGame".into(), NameOrigin::Manifest)),
        alias: Some("XXGame alias".into()),
    }
}

fn local(hour: u8) -> LocalClock {
    LocalClock {
        time: LocalTimestamp {
            year: 2024,
            month: 11,
            day: 3,
            hour,
            minute: 30,
            second: 0,
        },
        microsecond: 0,
    }
}

fn point(utc_micros: Option<i64>) -> Endpoint {
    Endpoint {
        local: None,
        utc_micros,
        offset_minutes: None,
        zone: None,
        daylight: None,
        precision: Precision::Second,
        source: TimeSource::Observed,
    }
}

fn missing_end(id: u8, app: AppIdentity) -> OriginalSession {
    OriginalSession {
        id: [id; 16],
        app,
        account: None,
        dedup_key: [id; 32],
        archived_utc_micros: NOON_UTC - i64::from(id) * 1_000_000,
        values: SessionValues {
            start: Some(point(Some(NOON_UTC))),
            end: None,
            last_reliable: None,
            completeness: Completeness::MissingEnd,
            end_reason: EndReason::Unknown,
            reason_confidence: Confidence::Unknown,
            excluded: false,
        },
    }
}

fn scalar(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |row| row.get(0))
        .expect("fixture expected scalar")
}

fn counts(store: &mut Store) -> [i64; 4] {
    let db = store.test_connection();
    [
        scalar(db, "SELECT count(*) FROM sessions"),
        scalar(db, "SELECT count(*) FROM session_values"),
        scalar(db, "SELECT count(*) FROM time_points"),
        scalar(
            db,
            "SELECT data_version FROM runtime_state WHERE singleton=1",
        ),
    ]
}

#[test]
fn m3c_01_new_database_has_a_stable_identity_without_reseeding() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let mut store = fixture.initial();
    let initial = store.state().unwrap();
    let cipher_version = store.cipher_version().to_owned();
    assert!(!cipher_version.trim().is_empty());
    assert_eq!(initial.cursor_format, 1);
    assert_eq!(
        (
            initial.data_version,
            initial.cursor_version,
            initial.generation
        ),
        (0, 0, 0)
    );
    let db = store.test_connection();
    assert_eq!(scalar(db, "PRAGMA main.application_id"), 0x5350_4154);
    assert_eq!(scalar(db, "PRAGMA main.user_version"), 1);
    assert_eq!(
        scalar(
            db,
            "SELECT count(*) FROM settings WHERE prefer_tray=0 AND launch_at_login=0"
        ),
        1
    );
    assert_eq!(scalar(db, "SELECT count(*) FROM runtime_state"), 1);
    drop(store);
    let before = fixture.0.snapshot()?;
    let independent = Fixture::new()?;
    assert!(independent.initial().state().unwrap().device_id != initial.device_id);
    for mut opened in [
        Store::open_read_only(&fixture.parent()).unwrap(),
        Store::open_write(&fixture.parent()).unwrap(),
    ] {
        assert!(opened.state().unwrap() == initial);
        assert!(opened.cipher_version() == cipher_version);
        assert_eq!(
            scalar(
                opened.test_connection(),
                "SELECT count(*) FROM runtime_state"
            ),
            1
        );
        assert_eq!(
            scalar(opened.test_connection(), "SELECT count(*) FROM settings"),
            1
        );
    }
    assert_eq!(
        Store::initialize(&fixture.parent()).err(),
        Some(StoreIssue::ExistingDatabase)
    );
    assert!(fixture.0.snapshot()? == before);
    println!(
        "M3C-01 header=valid reopen=2 settings_rows=1 runtime_rows=1 distinct_devices=true snapshot_unchanged=true"
    );
    Ok(())
}

fn assert_rejected(fixture: &Fixture, expected: StoreIssue) -> io::Result<()> {
    let before = fixture.0.snapshot()?;
    let parent = fixture.parent();
    assert_eq!(Store::open_read_only(&parent).err(), Some(expected));
    assert_eq!(Store::open_write(&parent).err(), Some(expected));
    assert_eq!(
        Store::initialize(&parent).err(),
        Some(StoreIssue::ExistingDatabase)
    );
    assert!(fixture.0.snapshot()? == before);
    Ok(())
}

#[test]
fn m3c_02_incompatible_and_interrupted_stores_remain_untouched() -> io::Result<()> {
    let foreign = Fixture::new()?;
    drop(
        bootstrap::initialize(
            &foreign.parent(),
            |tx| {
                tx.execute_batch(
        "CREATE TABLE external_probe(value INTEGER); INSERT INTO external_probe VALUES (23);")
            },
            |_| Ok(true),
        )
        .expect("encrypted foreign fixture"),
    );
    assert_rejected(&foreign, StoreIssue::ForeignDatabase)?;

    for (change, expected) in [
        (
            "PRAGMA user_version=0",
            StoreIssue::UnsupportedSchemaVersion,
        ),
        (
            "PRAGMA user_version=2",
            StoreIssue::UnsupportedSchemaVersion,
        ),
        (
            "DROP INDEX pending_reviews_by_generation",
            StoreIssue::SchemaObjects,
        ),
        (
            "DROP TABLE settings; CREATE TABLE settings(singleton INTEGER PRIMARY KEY, prefer_tray INTEGER,launch_at_login INTEGER) STRICT",
            StoreIssue::SchemaObjects,
        ),
        ("DELETE FROM settings", StoreIssue::InvalidMetadata),
        (
            "UPDATE runtime_state SET cursor_format=2",
            StoreIssue::UnsupportedCursorFormat,
        ),
        (
            "CREATE TABLE unknown_probe(value INTEGER)",
            StoreIssue::SchemaObjects,
        ),
    ] {
        let fixture = Fixture::new()?;
        fixture
            .initial()
            .test_connection()
            .execute_batch(change)
            .expect("controlled incompatibility setup");
        assert_rejected(&fixture, expected)?;
    }
    let interrupted = Fixture::new()?;
    let interrupted_result = bootstrap::initialize(
        &interrupted.parent(),
        |tx| {
            schema::create_schema(tx)?;
            Err(SqlError::InvalidQuery)
        },
        |_| Ok(true),
    );
    assert_eq!(
        interrupted_result.err(),
        Some(bootstrap::BootstrapIssue::Engine(
            engine::EngineIssue::InitializationFailed
        ))
    );
    let before = interrupted.0.snapshot()?;
    let parent = interrupted.parent();
    let reason = Store::open_read_only(&parent)
        .err()
        .expect("interrupted store opened");
    assert!(matches!(
        reason,
        StoreIssue::IncompleteInitialization | StoreIssue::ForeignDatabase
    ));
    assert_rejected(&interrupted, reason)?;
    assert!(interrupted.0.snapshot()? == before);
    let valid = Fixture::new()?;
    drop(valid.initial());
    assert_eq!(
        Store::open_write(&valid.parent())
            .unwrap()
            .state()
            .unwrap()
            .data_version,
        0
    );
    println!(
        "M3C-02 foreign=1 schema_versions=2 catalog_changes=3 metadata=1 cursor_version=1 interrupted=1 intact_control=1"
    );
    Ok(())
}

#[test]
fn m3c_03_constraints_and_history_guards_reject_partial_writes() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let mut store = fixture.initial();
    let original = missing_end(1, APP);
    assert_eq!(
        store.append_original(&original).err(),
        Some(StoreIssue::Query)
    );
    assert_eq!(counts(&mut store), [0, 0, 0, 0]);
    store.insert_game(&recorded_game(APP)).unwrap();
    store.append_original(&original).unwrap();
    let mut duplicate_id = missing_end(1, APP);
    duplicate_id.dedup_key = [2; 32];
    let mut duplicate_key = missing_end(3, APP);
    duplicate_key.dedup_key = original.dedup_key;
    for duplicate in [&duplicate_id, &duplicate_key] {
        assert_eq!(
            store.append_original(duplicate).err(),
            Some(StoreIssue::Query)
        );
        assert_eq!(counts(&mut store), [1, 1, 1, 1]);
    }
    for bad_sql in [
        "INSERT INTO session_values(start_point, completeness, end_reason, reason_confidence, excluded) VALUES (1, 8, 0, 0, 0)",
        "INSERT INTO session_values(start_point, completeness, end_reason, reason_confidence, excluded) VALUES (1, 1, 0, 0, 0)",
        "INSERT INTO session_values(start_point, completeness, end_reason, reason_confidence, excluded) VALUES (1, 3, 2, 0, 0)",
        "INSERT INTO time_points(local_date,local_micros,precision,source) VALUES ('2024-02-30',0,1,1)",
        "INSERT INTO time_points(utc_micros,precision,source) VALUES (1,1,1)",
        "INSERT INTO time_points(utc_micros,zone_kind,precision,source) VALUES (0,1,1,1)",
        "UPDATE sessions SET archived_utc_micros=0",
        "DELETE FROM sessions",
        "INSERT OR REPLACE INTO sessions SELECT * FROM sessions",
        "UPDATE time_points SET utc_micros=0",
        "INSERT OR REPLACE INTO time_points SELECT * FROM time_points WHERE point_id=1",
        "DELETE FROM games",
    ] {
        let tx = store.test_connection().transaction().unwrap();
        tx.execute(
            "INSERT INTO time_points(utc_micros, precision, source) VALUES (0,1,1)",
            [],
        )
        .unwrap();
        assert!(
            tx.execute(bad_sql, []).is_err(),
            "schema accepted a rejected control"
        );
        drop(tx);
        assert_eq!(counts(&mut store), [1, 1, 1, 1]);
    }
    drop(store);
    let mut reopened = Store::open_write(&fixture.parent()).unwrap();
    assert_eq!(
        scalar(reopened.test_connection(), "PRAGMA recursive_triggers"),
        1
    );
    assert_eq!(scalar(reopened.test_connection(), "PRAGMA foreign_keys"), 1);
    assert!(
        reopened
            .history_snapshot()
            .unwrap()
            .page_after(None, 2)
            .unwrap()[0]
            .original
            == original
    );
    println!("M3C-03 foreign_key=1 duplicate_keys=2 guarded_statements=12 partial_writes=0");
    Ok(())
}

#[test]
fn m3c_04_tagged_app_identity_round_trips_without_coercion() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let mut store = fixture.initial();
    let cases = [
        (AppIdentity::Steam(1), "000000000000000001"),
        (AppIdentity::Steam(u32::MAX), "0000000000FFFFFFFF"),
        (
            AppIdentity::UnverifiedUnsigned(u64::from(u32::MAX) + 1),
            "010000000100000000",
        ),
        (
            AppIdentity::UnverifiedUnsigned(i64::MAX as u64 + 1),
            "018000000000000000",
        ),
        (
            AppIdentity::UnverifiedUnsigned(u64::MAX),
            "01FFFFFFFFFFFFFFFF",
        ),
        (
            AppIdentity::UnverifiedNegative(i64::MIN),
            "028000000000000000",
        ),
        (AppIdentity::UnverifiedNegative(-1), "02FFFFFFFFFFFFFFFF"),
    ];
    for (app, _) in cases {
        store.insert_game(&recorded_game(app)).unwrap();
    }
    for app in [
        AppIdentity::Steam(0),
        AppIdentity::UnverifiedUnsigned(1),
        AppIdentity::UnverifiedNegative(0),
    ] {
        assert_eq!(
            store.insert_game(&recorded_game(app)),
            Err(StoreIssue::InvalidInput)
        );
    }
    assert!(
        store
            .test_connection()
            .execute(
                "INSERT INTO games(app_id) VALUES (X'010000000000000001')",
                []
            )
            .is_err()
    );
    drop(store);
    let mut read = Store::open_read_only(&fixture.parent()).unwrap();
    for (app, _) in cases {
        assert!(read.game(app).unwrap() == Some(recorded_game(app)));
    }
    let mut statement = read
        .test_connection()
        .prepare("SELECT hex(app_id),typeof(app_id) FROM games ORDER BY app_id")
        .unwrap();
    let mut rows = statement.query([]).unwrap();
    for (_, expected) in cases {
        let row = rows.next().unwrap().unwrap();
        assert!(row.get::<_, String>(0).unwrap() == expected);
        assert!(row.get::<_, String>(1).unwrap() == "blob");
    }
    assert!(rows.next().unwrap().is_none());
    println!(
        "M3C-04 identities=7 rejected_encodings=4 blob_storage=true duplicate_names_independent=true"
    );
    Ok(())
}

#[test]
fn m3c_05_endpoints_keep_unknown_zero_fold_and_conflict_distinct() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let mut store = fixture.initial();
    store.insert_game(&recorded_game(APP)).unwrap();
    let mut unknown = missing_end(1, APP);
    unknown.values.start = Some(Endpoint {
        local: Some(local(1)),
        source: TimeSource::Unknown,
        ..point(None)
    });

    let mut same_second = missing_end(2, APP);
    same_second.values.end = same_second.values.start.clone();
    same_second.values.completeness = Completeness::Complete;

    let mut fold = missing_end(3, APP);
    fold.account = Some([1; 16]);
    fold.values.start = Some(Endpoint {
        local: Some(local(1)),
        offset_minutes: Some(-240),
        zone: Some((ZoneKind::Windows, "Eastern Standard Time".into())),
        daylight: Some(true),
        ..point(Some(1_730_611_800_000_000))
    });
    fold.values.end = Some(Endpoint {
        local: Some(local(1)),
        offset_minutes: Some(-300),
        zone: Some((ZoneKind::Iana, "America/New_York".into())),
        daylight: Some(false),
        source: TimeSource::Recovered,
        ..point(Some(1_730_615_400_000_000))
    });
    fold.values.completeness = Completeness::Complete;
    fold.values.last_reliable = fold.values.end.clone();

    let mut conflict = missing_end(4, APP);
    conflict.values.start = fold.values.end.clone();
    conflict.values.end = fold.values.start.clone();
    conflict.values.completeness = Completeness::Complete;
    assert_eq!(
        store.append_original(&conflict).err(),
        Some(StoreIssue::Query)
    );
    conflict.values.completeness = Completeness::Conflict;
    conflict.values.excluded = true;
    let mut high_precision = missing_end(5, APP);
    high_precision.values.start = None;
    high_precision.values.end = Some(Endpoint {
        local: Some(LocalClock {
            time: local(1).time,
            microsecond: 125_456,
        }),
        precision: Precision::Microsecond,
        source: TimeSource::UserConfirmed,
        ..point(Some(1_730_611_800_125_456))
    });
    high_precision.values.completeness = Completeness::MissingStart;

    let samples = [&unknown, &same_second, &fold, &conflict, &high_precision];
    for sample in samples {
        store.append_original(sample).unwrap();
    }
    drop(store);
    let mut reopened = Store::open_read_only(&fixture.parent()).unwrap();
    assert_eq!(
        reopened.append_original(&unknown).err(),
        Some(StoreIssue::ReadOnly)
    );
    let actual = reopened
        .history_snapshot()
        .unwrap()
        .page_after(None, 6)
        .unwrap();
    assert_eq!(actual.len(), samples.len());
    assert!(
        actual
            .iter()
            .zip(samples)
            .all(|(row, expected)| &row.original == expected)
    );
    println!(
        "M3C-05 endpoint_roundtrips=5 rejected_reversed_complete=1 missing_and_zero_distinct=true per_endpoint_context=true"
    );
    Ok(())
}

#[test]
fn m3c_06_keyset_pagination_uses_index_and_retains_read_snapshot() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let mut writer = fixture.initial();
    writer.insert_game(&recorded_game(APP)).unwrap();
    for id in 1..=13 {
        writer.append_original(&missing_end(id, APP)).unwrap();
    }
    let details = {
        let explain = format!("EXPLAIN QUERY PLAN {HISTORY_PAGE_SQL}");
        let mut sql = writer.test_connection().prepare(&explain).unwrap();
        sql.query_map([1, 3], |row| row.get::<_, String>(3))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    assert!(
        details
            .iter()
            .any(|line| line.contains("SEARCH s USING INTEGER PRIMARY KEY"))
    );
    assert!(!details.iter().any(|line| line.contains("TEMP B-TREE")));
    writer
        .test_connection()
        .busy_timeout(Duration::from_millis(50))
        .unwrap();
    let mut reader = Store::open_read_only(&fixture.parent()).unwrap();
    let snapshot = reader.history_snapshot().unwrap();
    assert_eq!(snapshot.state.data_version, 13);
    assert_eq!(
        snapshot.page_after(None, 0).err(),
        Some(StoreIssue::InvalidInput)
    );
    assert_eq!(
        snapshot.page_after(None, 257).err(),
        Some(StoreIssue::InvalidInput)
    );
    let first = snapshot.page_after(None, 3).unwrap();
    assert_eq!(
        writer.append_original(&missing_end(14, APP)).err(),
        Some(StoreIssue::Busy)
    );
    let mut ids: Vec<_> = first.iter().map(|row| row.original.id[0]).collect();
    let mut cursor = first.last().map(|row| row.key);
    let mut pages = 1;
    loop {
        let page = snapshot.page_after(cursor, 3).unwrap();
        if page.is_empty() {
            break;
        }
        cursor = page.last().map(|row| row.key);
        ids.extend(page.iter().map(|row| row.original.id[0]));
        pages += 1;
    }
    assert_eq!(ids, (1..=13).collect::<Vec<_>>());
    assert_eq!(pages, 5);
    drop(snapshot);
    assert_eq!(counts(&mut writer), [13, 13, 13, 13]);
    writer.append_original(&missing_end(14, APP)).unwrap();
    let next = reader.history_snapshot().unwrap();
    assert_eq!(next.state.data_version, 14);
    let tail = next.page_after(cursor, 3).unwrap();
    assert_eq!(tail.len(), 1);
    assert_eq!(tail[0].original.id[0], 14);
    println!(
        "M3C-06 pages=5 originals=13 indexed_rowid_seek=true temporary_sort=false busy_rollback=true next_snapshot=14"
    );
    Ok(())
}

#[test]
fn m3c_07_persisted_field_inventory_excludes_source_data() -> io::Result<()> {
    const MARKER: &str = "ATLAS-SYNTHETIC-PERSISTENCE-CONTROL";
    let fixture = Fixture::new()?;
    let source = format!(
        r#"[2024-11-03 01:30:00] AppID 81000101 adding PID 4101 as a tracked process "X:\Synthetic\XXGame.exe" --tag={MARKER}"#
    );
    assert!(source.contains(MARKER));
    let observed = parse_log_line(
        source.as_bytes(),
        SourceLine {
            role: LogRole::Current,
            bytes: 0..source.len() as u64,
            number: 1,
        },
    )
    .expect("controlled source observation");
    let mut store = fixture.initial();
    store.insert_game(&recorded_game(observed.app)).unwrap();
    let mut original = missing_end(1, observed.app);
    original.values.start = Some(Endpoint {
        local: Some(LocalClock {
            time: observed.time,
            microsecond: 0,
        }),
        ..point(None)
    });
    store.append_original(&original).unwrap();
    drop(store);
    let mut store = Store::open_read_only(&fixture.parent()).unwrap();
    let allowed = [
        (
            "app_policy_history",
            "app_id version request_id before_excluded after_excluded modified_utc_micros reason",
        ),
        ("games", "app_id known_name name_source alias"),
        (
            "open_processes",
            "open_id pid instance_no created_utc_micros",
        ),
        (
            "open_sessions",
            "open_id app_id account_id state start_point end_candidate last_reliable_point",
        ),
        (
            "pending_reviews",
            "review_id generation review_reason byte_from byte_to app_id session_id first_known_point last_known_point",
        ),
        (
            "recovery_suggestions",
            "suggestion_id session_id basis_revision_no candidate_value rule_version evidence_key",
        ),
        (
            "revisions",
            "session_id revision_no parent_no request_id operation before_value after_value modified_utc_micros reason",
        ),
        (
            "runtime_state",
            "singleton device_id data_version cursor_format cursor_version generation",
        ),
        (
            "session_values",
            "value_id start_point end_point last_reliable_point completeness end_reason reason_confidence excluded",
        ),
        (
            "sessions",
            "history_seq session_id device_id app_id account_id original_value dedup_key archived_utc_micros",
        ),
        ("settings", "singleton prefer_tray launch_at_login"),
        (
            "source_cursors",
            "role generation volume_id file_id byte_offset next_line last_length boundary_version first_digest last_digest waiting_first waiting_last review_until review_reason",
        ),
        (
            "suggestion_decisions",
            "suggestion_id session_id decision_no action revision_no request_id decided_utc_micros",
        ),
        (
            "time_points",
            "point_id local_date local_micros utc_micros offset_minutes zone_kind zone_name daylight precision source",
        ),
        (
            "write_requests",
            "request_id request_kind content_digest result_data_version",
        ),
    ];
    let db = store.test_connection();
    let tables = {
        let mut query = db
            .prepare("SELECT name FROM main.sqlite_schema WHERE type='table' ORDER BY name")
            .unwrap();
        query
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    assert!(
        tables
            .iter()
            .map(String::as_str)
            .eq(allowed.iter().map(|(table, _)| *table))
    );
    let mut fields = 0;
    for (table, specification) in allowed {
        let mut statement = db
            .prepare("SELECT name,type,hidden FROM pragma_table_xinfo(?1) ORDER BY cid")
            .unwrap();
        let columns = statement
            .query_map([table], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert!(
            columns
                .iter()
                .map(|(name, _, _)| name.as_str())
                .eq(specification.split_ascii_whitespace())
        );
        for (name, kind, hidden) in columns {
            fields += 1;
            assert_eq!(hidden, 0);
            assert!(matches!(kind.as_str(), "TEXT" | "INTEGER" | "BLOB"));
            if kind == "TEXT" || kind == "BLOB" {
                let sql =
                    format!("SELECT count(*) FROM {table} WHERE instr(CAST({name} AS BLOB),?1)>0");
                assert_eq!(
                    db.query_row(&sql, params![MARKER.as_bytes()], |row| row.get::<_, i64>(0))
                        .unwrap(),
                    0
                );
            }
        }
    }
    assert_eq!(scalar(db, "SELECT count(*) FROM sqlite_temp_schema"), 0);
    assert_eq!(scalar(db, "SELECT count(*) FROM sessions"), 1);
    println!(
        "M3C-07 tables=15 fields={fields} source_marker_matches=0 hidden_columns=0 temp_objects=0"
    );
    Ok(())
}
