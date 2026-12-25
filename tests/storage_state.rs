#![cfg(windows)]
#![allow(
    dead_code,
    reason = "The shared storage fixtures cover separate contracts"
)]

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
#[path = "support/fixtures.rs"]
pub mod fixtures;
#[path = "../src/storage/keys.rs"]
mod keys;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "../src/storage/schema.rs"]
mod schema;
#[path = "support/storage.rs"]
mod storage;
pub use steam_playtime_atlas::lifecycle;

use collection::app_names::{LibrarySet, NameInputs, NameSource};
use collection::dual_logs::{ReadLimits, ReadStatus};
use collection::incremental::checkpoint::RestoreIssue;
use collection::incremental::{
    AcceptIssue, AcceptedBatch, CursorState, PreparedBatch, ReconcileReason, ReviewReason,
    reconcile_logs,
};
use collection::local_path::LocalDirectory;
use collection::log_events::{AppIdentity, LocalTimestamp, LogRole};
use domain::{
    Completeness, Confidence, EndReason, Endpoint, LocalClock, NameOrigin, OriginalSession,
    Precision, SessionValues, TimeSource,
};
use fixtures::{Fixture, Scenario};
use rusqlite::{Connection, params};
use schema::history::AliasEdit;
use schema::runtime::{OpenProcess, OpenSession, OpenState, PendingReview};
use schema::{Store, StoreIssue};
use std::collections::BTreeMap;
use std::{fs, io};
use storage::Fixture as Vault;

const APP: AppIdentity = AppIdentity::Steam(81_000_101);
const SECOND: AppIdentity = AppIdentity::Steam(81_000_102);
const PREVIOUS: &str = "Steam Root/logs/gameprocess_log.previous.txt";
const CURRENT: &str = "Steam Root/logs/gameprocess_log.txt";
const SESSION: [u8; 16] = [11; 16];

fn source(fixture: &Fixture) -> io::Result<LocalDirectory> {
    Ok(LocalDirectory::open(&fixture.sandbox.path("Steam Root")?).expect("fixture source"))
}

fn scan(root: &LocalDirectory, baseline: &CursorState) -> PreparedBatch {
    reconcile_logs(root, baseline, ReadLimits::default(), || false).expect("synthetic scan")
}

fn count(db: &Connection, table: &str) -> i64 {
    db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
        row.get(0)
    })
    .unwrap()
}

fn position(base: &CursorState, role: LogRole) -> Option<u64> {
    base.cursor(role).map(|slot| slot.position.offset)
}

fn fresh() -> io::Result<(Vault, Store)> {
    let vault = Vault::new()?;
    let store = vault.initial();
    Ok((vault, store))
}

fn confirm(store: &mut Store, base: &CursorState, batch: &AcceptedBatch) {
    store
        .test_runtime_write()
        .unwrap()
        .stage_checkpoint(base, batch, &[])
        .unwrap()
        .commit()
        .unwrap();
}

fn endpoint(hour: u8, minute: u8) -> Endpoint {
    Endpoint {
        local: Some(LocalClock {
            time: LocalTimestamp {
                year: 2032,
                month: 1,
                day: 2,
                hour,
                minute,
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

fn running() -> OpenSession {
    OpenSession {
        id: SESSION,
        app: APP,
        account: None,
        state: OpenState::Tracking,
        start: Some(endpoint(20, 0)),
        end_candidate: None,
        last_reliable: None,
        processes: BTreeMap::from([(
            OpenProcess {
                pid: 4101,
                instance: u64::MAX,
            },
            None,
        )]),
    }
}

fn archived() -> OriginalSession {
    OriginalSession {
        id: SESSION,
        app: APP,
        account: None,
        dedup_key: [0xA1; 32],
        archived_utc_micros: 0,
        values: SessionValues {
            start: Some(endpoint(20, 0)),
            end: Some(endpoint(21, 0)),
            last_reliable: None,
            completeness: Completeness::Complete,
            end_reason: EndReason::Unknown,
            reason_confidence: Confidence::Unknown,
            excluded: false,
        },
    }
}

#[test]
fn m3e_01_empty_separate_and_shared_slots_round_trip() -> io::Result<()> {
    for (scenario, shared, expected) in [
        (Scenario::F00, false, [None, None]),
        (Scenario::F02, false, [Some(54), None]),
        (Scenario::F03, false, [None, Some(123)]),
        (Scenario::F01, false, [Some(54), Some(123)]),
        (Scenario::F05, true, [Some(54), Some(54)]),
    ] {
        let fixture = Fixture::new(scenario)?;
        if shared {
            fs::hard_link(
                fixture.sandbox.path(CURRENT)?,
                fixture.sandbox.root().join(PREVIOUS),
            )?;
        }
        let root = source(&fixture)?;
        let (vault, mut store) = fresh()?;
        let base = store.restore_cursor().unwrap();
        assert!(base == CursorState::default());
        let first = scan(&root, &base).accept(&base, false).unwrap();
        confirm(&mut store, &base, &first);
        drop(store);
        let mut reader = Store::open_read_only(&vault.parent()).unwrap();
        let restored = reader.restore_cursor().unwrap();
        if expected == [None, None] {
            assert!(restored == base);
        } else {
            assert!(restored == first.state);
        }
        assert_eq!(
            [
                position(&restored, LogRole::Previous),
                position(&restored, LogRole::Current)
            ],
            expected
        );
        assert_eq!(reader.state().unwrap().data_version, 0);
        if shared {
            assert!(restored.cursor(LogRole::Previous) == restored.cursor(LogRole::Current));
        }
        let before = scan(
            &root,
            if expected == [None, None] {
                &base
            } else {
                &first.state
            },
        );
        let after = scan(&root, &restored);
        for (before, after) in before.sources().iter().zip(after.sources()) {
            assert_eq!(
                (
                    before.reason,
                    before.generation,
                    before.batch.status,
                    before.from
                ),
                (
                    after.reason,
                    after.generation,
                    after.batch.status,
                    after.from
                )
            );
            assert!(before.batch.observations == after.batch.observations);
        }
        drop(root);
        if shared {
            fs::remove_file(fixture.sandbox.root().join(PREVIOUS))?;
        }
        fixture.cleanup()?;
    }
    println!(
        "M3E-01 layouts=5 empty=1 previous_only=1 current_only=1 dual=1 shared=1 reopen=5 decision_matches=5"
    );
    Ok(())
}

#[test]
fn m3e_02_g01_three_empty_scans_do_not_write() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::G01)?;
    let root = source(&fixture)?;
    let (vault, mut store) = fresh()?;
    let base = store.restore_cursor().unwrap();
    let first = scan(&root, &base).accept(&base, false).unwrap();
    assert_eq!(
        first
            .sources
            .iter()
            .map(|source| source.new_observations().count())
            .sum::<usize>(),
        5
    );
    store
        .test_runtime_write()
        .unwrap()
        .stage_open(&running())
        .unwrap()
        .stage_archive(&archived())
        .unwrap()
        .stage_checkpoint(&base, &first, &[])
        .unwrap()
        .commit()
        .unwrap();
    let initial = store.state().unwrap();
    assert_eq!((initial.cursor_version, initial.data_version), (1, 1));
    drop(store);
    let before = vault.0.snapshot()?;
    for _ in 0..3 {
        let mut store = Store::open_write(&vault.parent()).unwrap();
        let persisted = store.restore_cursor().unwrap();
        assert!(persisted == first.state);
        assert_eq!(
            [
                position(&persisted, LogRole::Previous),
                position(&persisted, LogRole::Current)
            ],
            [Some(233), Some(216)]
        );
        let next = scan(&root, &persisted).accept(&persisted, false).unwrap();
        assert_eq!(next.state.version(), 2);
        assert!(
            next.sources
                .iter()
                .all(|source| source.batch.observations.is_empty())
        );
        confirm(&mut store, &persisted, &next);
        assert!(store.state().unwrap() == initial);
        let db = store.test_connection();
        assert_eq!(
            (
                count(db, "sessions"),
                count(db, "source_cursors"),
                count(db, "write_requests")
            ),
            (1, 2, 0)
        );
        drop(store);
        assert!(vault.0.snapshot()? == before);
    }
    drop(root);
    fixture.cleanup()?;
    println!(
        "M3E-02 previous=233 current=216 empty_rounds=3 new_observations=0 sessions=1 requests=0 cursor_version=1 data_version=1 files_unchanged=true"
    );
    Ok(())
}

#[test]
fn m3e_03_f04_waiting_tail_resumes_after_reopen() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F04)?;
    let root = source(&fixture)?;
    let (vault, mut store) = fresh()?;
    let base = store.restore_cursor().unwrap();
    let first = scan(&root, &base).accept(&base, false).unwrap();
    assert_eq!(first.sources[1].batch.inspected_end, 102);
    assert_eq!(position(&first.state, LogRole::Current), Some(54));
    assert!(
        first.state.checkpoint().slots[1]
            .as_ref()
            .unwrap()
            .waiting
            .is_some()
    );
    store
        .test_runtime_write()
        .unwrap()
        .stage_open(&running())
        .unwrap()
        .stage_checkpoint(&base, &first, &[])
        .unwrap()
        .commit()
        .unwrap();
    drop(store);
    let mut store = Store::open_write(&vault.parent()).unwrap();
    let base = store.restore_cursor().unwrap();
    assert!(base == first.state);
    let lengths = store
        .test_connection()
        .query_row(
            "SELECT length(waiting_first),length(waiting_last) FROM source_cursors",
            [],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )
        .unwrap();
    assert_eq!(lengths, (32, 32));
    let waiting = scan(&root, &base).accept(&base, false).unwrap();
    assert_eq!(
        waiting.sources[1].batch.status,
        ReadStatus::WaitingForLineEnd
    );
    assert_eq!(waiting.sources[1].batch.inspected_end, 54);
    assert!(waiting.sources[1].batch.observations.is_empty());
    confirm(&mut store, &base, &waiting);
    assert!(store.restore_cursor().unwrap() == base);
    assert!(store.open_session(SESSION).unwrap().unwrap() == running());
    drop(store);
    fixture.advance()?;
    let mut store = Store::open_write(&vault.parent()).unwrap();
    let base = store.restore_cursor().unwrap();
    let advanced = scan(&root, &base).accept(&base, false).unwrap();
    assert_eq!(advanced.sources[1].new_observations().count(), 1);
    assert_eq!(position(&advanced.state, LogRole::Current), Some(120));
    let mut finished = running();
    finished.end_candidate = Some(endpoint(21, 0));
    store
        .test_runtime_write()
        .unwrap()
        .stage_open(&finished)
        .unwrap()
        .stage_checkpoint(&base, &advanced, &[])
        .unwrap()
        .commit()
        .unwrap();
    drop(store);
    let mut reader = Store::open_read_only(&vault.parent()).unwrap();
    let base = reader.restore_cursor().unwrap();
    assert!(base == advanced.state);
    assert!(
        base.checkpoint().slots[1]
            .as_ref()
            .unwrap()
            .waiting
            .is_none()
    );
    assert!(reader.open_session(SESSION).unwrap().unwrap() == finished);
    let db = reader.test_connection();
    assert_eq!(count(db, "source_cursors"), 1);
    let tail: (Option<i64>, Option<i64>) = db
        .query_row(
            "SELECT length(waiting_first),length(waiting_last) FROM source_cursors",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(tail, (None, None));
    drop(root);
    fixture.cleanup()?;
    let fixture = Fixture::new(Scenario::F04)?;
    let root = source(&fixture)?;
    let (_vault, mut store) = fresh()?;
    let base = store.restore_cursor().unwrap();
    let first = scan(&root, &base).accept(&base, false).unwrap();
    confirm(&mut store, &base, &first);
    let base = store.restore_cursor().unwrap();
    fixture.sandbox.append(CURRENT, b"Q")?;
    let tail_change = scan(&root, &base).accept(&base, false).unwrap();
    assert_eq!(position(&tail_change.state, LogRole::Current), Some(54));
    assert!(tail_change.sources[1].batch.observations.is_empty());
    assert!(!base.same_progress(&tail_change.state));
    confirm(&mut store, &base, &tail_change);
    assert!(store.restore_cursor().unwrap() == tail_change.state);
    assert_eq!(
        (
            store.state().unwrap().cursor_version,
            store.state().unwrap().data_version
        ),
        (2, 0)
    );
    drop(root);
    fixture.cleanup()?;
    println!(
        "M3E-03 inspected=102 confirmed=54 waiting_reopen_equal=true unchanged_observations=0 appended_observations=1 resumed=120 tail_cleared=true same_offset_tail_change=1"
    );
    Ok(())
}

#[test]
fn m3e_04_rotation_requires_recoverable_review_before_advancing() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F05)?;
    let root = source(&fixture)?;
    let (vault, mut store) = fresh()?;
    let base = store.restore_cursor().unwrap();
    let first = scan(&root, &base).accept(&base, false).unwrap();
    store
        .test_runtime_write()
        .unwrap()
        .stage_open(&running())
        .unwrap()
        .stage_checkpoint(&base, &first, &[])
        .unwrap()
        .commit()
        .unwrap();
    fixture.advance()?;
    let base = store.restore_cursor().unwrap();
    let prepared = scan(&root, &base);
    assert_eq!(prepared.sources()[0].reason, ReconcileReason::Renamed);
    let source_review = prepared.sources()[1].review.as_ref().unwrap();
    assert_eq!(
        (source_review.bytes.clone(), source_review.reason),
        (0..54, ReviewReason::Overlap)
    );
    let generation = prepared.sources()[1].generation.unwrap();
    assert_eq!(
        prepared.accept(&base, false).err(),
        Some(AcceptIssue::ReviewRequired)
    );
    assert_eq!(
        [
            position(&base, LogRole::Previous),
            position(&base, LogRole::Current)
        ],
        [None, Some(54)]
    );
    let accepted = scan(&root, &base).accept(&base, true).unwrap();
    let mut review = PendingReview {
        id: [51; 16],
        generation,
        reason: ReviewReason::Overlap,
        bytes: 0..54,
        app: APP,
        session: None,
        first_known: None,
        last_known: None,
    };
    let mut changed = running();
    changed.state = OpenState::NeedsReview;
    for supplied in [&[][..], std::slice::from_ref(&review)] {
        let result = store
            .test_runtime_write()
            .unwrap()
            .stage_open(&changed)
            .unwrap()
            .stage_checkpoint(&base, &accepted, supplied);
        assert_eq!(result.err(), Some(StoreIssue::ReviewRequired));
        assert!(store.restore_cursor().unwrap() == base);
        assert!(store.open_session(SESSION).unwrap().unwrap() == running());
        assert_eq!(store.state().unwrap().data_version, 1);
    }
    review.first_known = Some(endpoint(20, 0));
    review.app = SECOND;
    assert_eq!(
        store
            .test_runtime_write()
            .unwrap()
            .stage_checkpoint(&base, &accepted, std::slice::from_ref(&review))
            .err(),
        Some(StoreIssue::ReviewRequired)
    );
    review.app = APP;
    store
        .test_runtime_write()
        .unwrap()
        .stage_open(&changed)
        .unwrap()
        .stage_checkpoint(&base, &accepted, std::slice::from_ref(&review))
        .unwrap()
        .commit()
        .unwrap();
    assert_eq!(
        store
            .test_runtime_write()
            .unwrap()
            .stage_checkpoint(&base, &accepted, std::slice::from_ref(&review))
            .err(),
        Some(StoreIssue::StaleCursor)
    );
    assert_eq!(store.state().unwrap().data_version, 2);
    drop(store);
    drop(root);
    fixture.sandbox.rename(PREVIOUS, "previous-removed")?;
    fixture.sandbox.rename(CURRENT, "current-removed")?;
    let mut reader = Store::open_read_only(&vault.parent()).unwrap();
    let restored = reader.restore_cursor().unwrap();
    assert_eq!(
        [
            position(&restored, LogRole::Previous),
            position(&restored, LogRole::Current)
        ],
        [Some(54), Some(177)]
    );
    let root = source(&fixture)?;
    assert!(
        scan(&root, &restored)
            .sources()
            .iter()
            .all(|source| source.coverage_unknown)
    );
    let pending = reader.pending_reviews(generation, None, 2).unwrap();
    assert_eq!(pending.len(), 1);
    assert!(pending[0] == review);
    assert!(
        reader
            .pending_reviews(generation, Some(review.id), 2)
            .unwrap()
            .is_empty()
    );
    assert!(reader.open_session(SESSION).unwrap().unwrap() == changed);
    drop(root);
    fixture.cleanup()?;
    println!(
        "M3E-04 overlap_start=0 overlap_end=54 refusals=4 stale=1 previous=54 current=177 persisted_reviews=1 missing_sources=2 coverage_unknown=true"
    );
    Ok(())
}

fn seed_wide(db: &Connection) {
    let max = u64::MAX.to_be_bytes();
    db.execute(
        "UPDATE runtime_state SET cursor_version=?1,generation=?1",
        [max],
    )
    .unwrap();
    db.execute(
        "INSERT INTO source_cursors VALUES (1,?1,?1,?2,?3,?1,?1,1,?4,?5,?6,?7,?1,2)",
        params![
            max,
            [0xA2u8; 16],
            (u64::MAX - 1).to_be_bytes(),
            [1u8; 32],
            [2u8; 32],
            [3u8; 32],
            [4u8; 32]
        ],
    )
    .unwrap();
}

#[test]
fn m3e_05_wide_values_and_invalid_restart_inputs() -> io::Result<()> {
    let (vault, store) = fresh()?;
    drop(store);
    let raw = bootstrap::open_existing(&vault.parent(), false, |_| Ok(true)).unwrap();
    seed_wide(&raw.connection);
    drop(raw);
    let mut store = Store::open_read_only(&vault.parent()).unwrap();
    let wide = store.restore_cursor().unwrap();
    let checkpoint = wide.checkpoint();
    let slot = checkpoint.slots[1].as_ref().unwrap();
    assert_eq!(
        (
            checkpoint.version,
            checkpoint.generation,
            slot.generation,
            slot.volume,
            slot.last_length,
            slot.position.offset,
            slot.position.next_line,
            slot.review_until
        ),
        (
            u64::MAX,
            u64::MAX,
            u64::MAX,
            u64::MAX,
            u64::MAX,
            u64::MAX - 1,
            u64::MAX,
            u64::MAX
        )
    );
    assert_eq!(slot.review_reason, ReviewReason::ChangedHistory);
    assert!(
        slot.file == [0xA2; 16]
            && slot.first == [1; 32]
            && slot.last == [2; 32]
            && slot.waiting == Some(([3; 32], [4; 32]))
    );
    assert!(CursorState::restore(1, checkpoint).unwrap() == wide);
    assert_eq!(store.state().unwrap().data_version, 0);
    for (sql, expected) in [
        (
            "UPDATE source_cursors SET first_digest=zeroblob(31)",
            StoreIssue::CursorCorrupt,
        ),
        (
            "UPDATE source_cursors SET file_id=zeroblob(15)",
            StoreIssue::CursorCorrupt,
        ),
        (
            "UPDATE source_cursors SET last_length=zeroblob(7)",
            StoreIssue::CursorCorrupt,
        ),
        (
            "UPDATE source_cursors SET review_reason=9",
            StoreIssue::CursorCorrupt,
        ),
        (
            "UPDATE source_cursors SET role=2",
            StoreIssue::CursorCorrupt,
        ),
        (
            "UPDATE source_cursors SET waiting_last=NULL",
            StoreIssue::CursorCorrupt,
        ),
        (
            "UPDATE source_cursors SET boundary_version=2",
            StoreIssue::CursorNeedsReview(RestoreIssue::BoundaryVersion),
        ),
        (
            "UPDATE runtime_state SET generation=zeroblob(8)",
            StoreIssue::CursorNeedsReview(RestoreIssue::Generation),
        ),
        (
            "UPDATE source_cursors SET generation=zeroblob(8)",
            StoreIssue::CursorNeedsReview(RestoreIssue::Generation),
        ),
        (
            "UPDATE source_cursors SET next_line=zeroblob(8)",
            StoreIssue::CursorNeedsReview(RestoreIssue::Position),
        ),
        (
            "UPDATE source_cursors SET byte_offset=last_length",
            StoreIssue::CursorNeedsReview(RestoreIssue::PendingBoundary),
        ),
    ] {
        let (fixture, store) = fresh()?;
        drop(store);
        let control = bootstrap::open_existing(&fixture.parent(), false, |_| Ok(true)).unwrap();
        seed_wide(&control.connection);
        control
            .connection
            .pragma_update(None, "ignore_check_constraints", true)
            .unwrap();
        assert_eq!(control.connection.execute(sql, []).unwrap(), 1);
        drop(control);
        let before = fixture.0.snapshot()?;
        for mut opened in [
            Store::open_read_only(&fixture.parent()).unwrap(),
            Store::open_write(&fixture.parent()).unwrap(),
        ] {
            assert_eq!(opened.restore_cursor().err(), Some(expected));
        }
        assert!(fixture.0.snapshot()? == before);
    }
    let (fixture, store) = fresh()?;
    drop(store);
    let control = bootstrap::open_existing(&fixture.parent(), false, |_| Ok(true)).unwrap();
    control
        .connection
        .execute("UPDATE runtime_state SET cursor_format=2", [])
        .unwrap();
    drop(control);
    let before = fixture.0.snapshot()?;
    assert_eq!(
        Store::open_read_only(&fixture.parent()).err(),
        Some(StoreIssue::UnsupportedCursorFormat)
    );
    assert_eq!(
        Store::open_write(&fixture.parent()).err(),
        Some(StoreIssue::UnsupportedCursorFormat)
    );
    assert!(fixture.0.snapshot()? == before);
    println!(
        "M3E-05 wide_fields=8 malformed=6 boundary_version=1 generation=2 position=1 pending_boundary=1 format=1 readonly_and_write_checked=true snapshots_unchanged=true"
    );
    Ok(())
}

#[test]
fn m3e_06_names_keep_identity_provenance_and_aliases_separate() -> io::Result<()> {
    let (vault, mut store) = fresh()?;
    let fixture = Fixture::new(Scenario::F06)?;
    let root = source(&fixture)?;
    let libraries = LibrarySet::discover(&root);
    let first = libraries.resolve([APP, SECOND], &NameInputs::default());
    assert_eq!(first.apps.len(), 2);
    assert_eq!(libraries.discovery.libraries, 2);
    assert!(
        first
            .apps
            .values()
            .all(|entry| entry.source == NameSource::Manifest && entry.text == "XXGame")
    );
    store
        .test_runtime_write()
        .unwrap()
        .stage_names(&first)
        .unwrap()
        .commit()
        .unwrap();
    drop(libraries);
    drop(root);
    fixture.cleanup()?;

    let mut fixture = Fixture::new(Scenario::G01Libraries)?;
    let root = source(&fixture)?;
    let libraries = LibrarySet::discover(&root);
    let initial = store.state().unwrap().data_version;
    let first = libraries.resolve([APP, SECOND], &store.name_inputs([APP, SECOND]).unwrap());
    store
        .test_runtime_write()
        .unwrap()
        .stage_names(&first)
        .unwrap()
        .commit()
        .unwrap();
    assert_eq!(store.state().unwrap().data_version, initial);
    let main = "Steam Root/steamapps/appmanifest_81000101.acf";
    fixture
        .sandbox
        .rename(main, "Steam Root/steamapps/uninstalled")?;
    fixture.sandbox.write(
        main,
        br#""AppState" { "appid" "81000101" "name" "XXGame transient" }"#,
    )?;
    let conflict = libraries.resolve([APP], &NameInputs::default());
    assert!(conflict.apps[&APP].conflicting_manifests);
    store
        .test_runtime_write()
        .unwrap()
        .stage_names(&conflict)
        .unwrap()
        .commit()
        .unwrap();
    assert!(
        store.game(APP).unwrap().unwrap().known_name
            == Some(("XXGame".into(), NameOrigin::Manifest))
    );
    fixture
        .sandbox
        .rename(main, "Steam Root/steamapps/transient-removed")?;
    fixture.sandbox.rename(
        "库 B/steamapps/appmanifest_81000101.acf",
        "库 B/steamapps/uninstalled",
    )?;
    let unknown = AppIdentity::UnverifiedUnsigned(u64::MAX);
    let placeholder = libraries.resolve([APP, unknown], &NameInputs::default());
    assert!(
        placeholder
            .apps
            .values()
            .all(|entry| entry.source == NameSource::Placeholder)
    );
    store
        .test_runtime_write()
        .unwrap()
        .stage_names(&placeholder)
        .unwrap()
        .commit()
        .unwrap();
    assert!(store.game(unknown).unwrap().is_none());
    store
        .set_alias(AliasEdit {
            request: [31; 16],
            app: APP,
            alias: Some("XXGame local alias"),
        })
        .unwrap();
    drop(store);
    let mut store = Store::open_write(&vault.parent()).unwrap();
    let baseline = store.restore_cursor().unwrap();
    let local_path = fixture.sandbox.path("Steam Root")?;
    let prepared = collection::pipeline::collect_local(
        Some(&local_path),
        &baseline,
        ReadLimits::default(),
        &store.name_inputs([APP, SECOND]).unwrap(),
        || false,
    )
    .unwrap();
    assert_eq!(
        prepared.details.names.as_ref().unwrap().apps[&APP].source,
        NameSource::Alias
    );
    assert_eq!(
        prepared
            .sources()
            .iter()
            .map(|input| input.batch.observations.len())
            .sum::<usize>(),
        5
    );
    store
        .test_runtime_write()
        .unwrap()
        .stage_names(prepared.details.names.as_ref().unwrap())
        .unwrap()
        .commit()
        .unwrap();
    let game = store.game(APP).unwrap().unwrap();
    assert!(
        game.known_name == Some(("XXGame".into(), NameOrigin::Manifest))
            && game.alias.as_deref() == Some("XXGame local alias")
    );
    assert!(store.game(SECOND).unwrap().unwrap().alias.is_none());
    store
        .set_alias(AliasEdit {
            request: [32; 16],
            app: APP,
            alias: None,
        })
        .unwrap();
    let fallback = libraries.resolve([APP, SECOND], &store.name_inputs([APP, SECOND]).unwrap());
    assert_eq!(fallback.apps[&APP].source, NameSource::KnownName);
    assert!(&fallback.apps[&APP].text == "XXGame");
    assert_eq!(fallback.apps[&SECOND].source, NameSource::Manifest);
    let mut verified = NameInputs::default();
    verified
        .verified_cache
        .insert(unknown, "XXGame cache".into());
    let report = libraries.resolve([unknown], &verified);
    store
        .test_runtime_write()
        .unwrap()
        .stage_names(&report)
        .unwrap()
        .commit()
        .unwrap();
    drop(store);
    let mut reader = Store::open_read_only(&vault.parent()).unwrap();
    let names = reader.name_inputs([APP, SECOND, unknown]).unwrap();
    assert!(
        names
            .verified_cache
            .get(&unknown)
            .is_some_and(|name| name == "XXGame cache")
    );
    assert_eq!(names.known_names.len(), 2);
    assert!(names.aliases.is_empty());
    assert!(
        reader.game(unknown).unwrap().unwrap().known_name
            == Some(("XXGame cache".into(), NameOrigin::VerifiedCache))
    );
    drop(libraries);
    drop(root);
    fixture.cleanup()?;
    println!(
        "M3E-06 same_name_ids=2 libraries=2 alias_reopen=1 retained_fallback=1 verified_fallback=1 manifest_conflict_ignored=1 placeholders_ignored=2 observations=5"
    );
    Ok(())
}

#[test]
fn m3e_07_open_state_and_handoff_are_atomic() -> io::Result<()> {
    let (vault, mut store) = fresh()?;
    let initial = running();
    store
        .test_runtime_write()
        .unwrap()
        .stage_open(&initial)
        .unwrap()
        .commit()
        .unwrap();
    let same = store.state().unwrap();
    store
        .test_runtime_write()
        .unwrap()
        .stage_open(&initial)
        .unwrap()
        .commit()
        .unwrap();
    assert!(store.state().unwrap() == same);
    drop(store);
    let mut store = Store::open_write(&vault.parent()).unwrap();
    assert!(store.open_session(SESSION).unwrap().unwrap() == initial);
    let mut edited = running();
    edited.state = OpenState::NeedsReview;
    edited.last_reliable = Some(endpoint(20, 15));
    edited.processes.insert(
        OpenProcess {
            pid: 4101,
            instance: 2,
        },
        Some(0),
    );
    store
        .test_runtime_write()
        .unwrap()
        .stage_open(&edited)
        .unwrap()
        .commit()
        .unwrap();
    edited.last_reliable = Some(endpoint(20, 30));
    edited.end_candidate = Some(endpoint(21, 0));
    store
        .test_runtime_write()
        .unwrap()
        .stage_open(&edited)
        .unwrap()
        .commit()
        .unwrap();
    assert_eq!(count(store.test_connection(), "time_points"), 3);
    let opened = store.open_sessions_page(None, 1).unwrap();
    assert_eq!(opened.len(), 1);
    assert!(opened[0] == edited);
    assert!(
        store
            .open_sessions_page(Some(SESSION), 1)
            .unwrap()
            .is_empty()
    );
    let mut conflict = running();
    conflict.app = SECOND;
    assert_eq!(
        store
            .test_runtime_write()
            .unwrap()
            .stage_open(&conflict)
            .err(),
        Some(StoreIssue::Conflict)
    );
    let mut invalid = archived();
    invalid.values.end = None;
    assert_eq!(
        store
            .test_runtime_write()
            .unwrap()
            .stage_archive(&invalid)
            .err(),
        Some(StoreIssue::Query)
    );
    assert_eq!(count(store.test_connection(), "sessions"), 0);
    assert_eq!(count(store.test_connection(), "session_values"), 0);
    assert_eq!(count(store.test_connection(), "time_points"), 3);
    store.test_connection().commit_hook(Some(|| true)).unwrap();
    assert_eq!(
        store
            .test_runtime_write()
            .unwrap()
            .stage_archive(&archived())
            .unwrap()
            .commit(),
        Err(StoreIssue::Query)
    );
    drop(store);
    let mut store = Store::open_write(&vault.parent()).unwrap();
    assert!(store.open_session(SESSION).unwrap().unwrap() == edited);
    assert_eq!(store.state().unwrap().data_version, 3);
    assert_eq!(count(store.test_connection(), "sessions"), 0);
    assert_eq!(count(store.test_connection(), "open_processes"), 2);
    assert_eq!(count(store.test_connection(), "time_points"), 3);
    store
        .test_runtime_write()
        .unwrap()
        .stage_archive(&archived())
        .unwrap()
        .commit()
        .unwrap();
    drop(store);
    let mut store = Store::open_write(&vault.parent()).unwrap();
    assert!(store.open_session(SESSION).unwrap().is_none());
    assert_eq!(count(store.test_connection(), "open_processes"), 0);
    assert_eq!(count(store.test_connection(), "time_points"), 2);
    let originals = store
        .history_snapshot()
        .unwrap()
        .page_after(None, 2)
        .unwrap();
    assert_eq!(originals.len(), 1);
    assert!(originals[0].original == archived());
    assert_eq!(store.state().unwrap().data_version, 4);
    assert_eq!(
        store
            .test_runtime_write()
            .unwrap()
            .stage_open(&edited)
            .err(),
        Some(StoreIssue::Conflict)
    );
    println!(
        "M3E-07 open_reopened=1 process_instances=2 updates=2 identity_conflict=1 constraint_rollback=1 commit_rollback=1 original_rows=1 open_rows=0 process_rows=0 orphan_points=0"
    );
    Ok(())
}

#[test]
fn m3e_08_marked_inputs_and_repeated_apps_leave_only_bounded_state() -> io::Result<()> {
    let mut total_slots = 0;
    for scenario in [Scenario::F07, Scenario::G01Marked] {
        let fixture = Fixture::new(scenario)?;
        let marker = fixture.marker.as_ref().unwrap();
        let raw_source = fixture.sandbox.snapshot()?;
        assert!(raw_source.values().any(|bytes| {
            bytes
                .windows(marker.len())
                .any(|bytes| bytes == marker.as_bytes())
        }));
        let root = source(&fixture)?;
        let (vault, mut store) = fresh()?;
        let base = store.restore_cursor().unwrap();
        let first = scan(&root, &base).accept(&base, false).unwrap();
        assert!(!format!("{first:?}").contains(marker));
        confirm(&mut store, &base, &first);
        let mut provided = NameInputs::default();
        provided.verified_cache.insert(APP, "XXGame".into());
        let libraries = LibrarySet::discover(&root);
        let report = libraries.resolve(std::iter::repeat_n(APP, 12_000), &provided);
        assert_eq!(report.apps.len(), 1);
        store
            .test_runtime_write()
            .unwrap()
            .stage_names(&report)
            .unwrap()
            .commit()
            .unwrap();
        let state = store.state().unwrap();
        assert_eq!((state.cursor_version, state.data_version), (1, 1));
        let readback = store.name_inputs(std::iter::repeat_n(APP, 12_000)).unwrap();
        assert_eq!(readback.verified_cache.len(), 1);
        for _ in 0..4 {
            let base = store.restore_cursor().unwrap();
            let next = scan(&root, &base).accept(&base, false).unwrap();
            assert!(!format!("{next:?}").contains(marker));
            confirm(&mut store, &base, &next);
            store
                .test_runtime_write()
                .unwrap()
                .stage_names(&report)
                .unwrap()
                .commit()
                .unwrap();
        }
        assert!(store.state().unwrap() == state);
        let db = store.test_connection();
        total_slots += count(db, "source_cursors");
        assert_eq!(count(db, "games"), 1);
        for empty in [
            "sessions",
            "revisions",
            "write_requests",
            "open_sessions",
            "open_processes",
            "pending_reviews",
            "time_points",
            "session_values",
        ] {
            assert_eq!(count(db, empty), 0);
        }
        let raw = bootstrap::open_existing(&vault.parent(), true, |_| Ok(true)).unwrap();
        let db = &raw.connection;
        let tables = {
            let mut statement = db
                .prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'")
                .unwrap();
            statement
                .query_map([], |row| row.get::<_, String>(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        assert_eq!(tables.len(), 21);
        // The v3 preferences singleton must not introduce a free-form field
        // that could retain input from the collector.
        assert_eq!(count(db, "interface_settings"), 1);
        let non_integer: i64 = db
            .query_row(
                "SELECT count(*) FROM pragma_table_info('interface_settings') WHERE type <> 'INTEGER'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(non_integer, 0);
        for table in tables {
            let mut columns = db
                .prepare("SELECT name FROM pragma_table_info(?1) WHERE type IN ('TEXT','BLOB')")
                .unwrap();
            for column in columns
                .query_map([&table], |row| row.get::<_, String>(0))
                .unwrap()
            {
                let column = column.unwrap();
                let found = db
                    .query_row(
                        &format!(
                            "SELECT count(*) FROM {table} WHERE instr(CAST({column} AS BLOB),?1)>0"
                        ),
                        [marker.as_bytes()],
                        |row| row.get::<_, i64>(0),
                    )
                    .unwrap();
                assert_eq!(found, 0);
            }
        }
        drop(raw);
        drop(store);
        assert!(fixture.sandbox.snapshot()? == raw_source);
        for bytes in vault.0.snapshot()?.values() {
            assert!(
                !bytes
                    .windows(marker.len())
                    .any(|bytes| bytes == marker.as_bytes())
            );
        }
        drop(libraries);
        drop(root);
        fixture.cleanup()?;
    }
    assert_eq!(total_slots, 3);
    println!(
        "M3E-08 marker_controls=2 repeated_apps_per_fixture=12000 slots_total=3 games_per_fixture=1 empty_scan_rounds=8 raw_marker_matches=0 diagnostic_matches=0 source_snapshots_equal=true"
    );
    Ok(())
}
