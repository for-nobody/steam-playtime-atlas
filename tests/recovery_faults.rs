#![cfg(windows)]
#![allow(
    dead_code,
    reason = "The recovery interruption target imports internal production modules"
)]

#[path = "../src/collection/mod.rs"]
pub mod collection;
#[path = "../src/recovery/mod.rs"]
mod recovery;
#[path = "../src/storage/mod.rs"]
mod storage;
#[path = "../src/timing/mod.rs"]
mod timing;
pub use steam_playtime_atlas::lifecycle;
pub(crate) use storage::{domain, engine, schema};
pub(crate) use timing::clock;
#[path = "support/recovery_cases.rs"]
mod cases;
#[path = "support/commit_worker.rs"]
mod commit_worker;
#[path = "support/fixtures.rs"]
mod fixtures;
#[path = "support/recovery_child.rs"]
mod recovery_child;
#[path = "support/recovery_store.rs"]
mod recovery_store;
#[path = "support/recovery_vfs.rs"]
mod recovery_vfs;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "support/clock.rs"]
mod synthetic_clock;
#[path = "support/timing_store.rs"]
mod timing_store;
#[path = "support/storage.rs"]
mod vault;

use collection::app_names::NameInputs;
use collection::dual_logs::ReadLimits;
use collection::incremental::CursorState;
use collection::log_events::LogRole;
use commit_worker::{ChildRun, park};
use domain::{Completeness, EndReason};
use recovery_store::{CURRENT, Case, SESSION, STOP, binding, late_from, recover_from, scan_source};
use schema::history::{Decision, DecisionEdit, RevisionChange, RevisionEdit, RevisionStage};
use schema::runtime::writer::{CollectionReceipt, CollectionResolution, CollectionStage};
use schema::{Store, StoreIssue};
use std::collections::BTreeMap;
use std::io;
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use timing::days::Calendar;
use timing::pipeline::{Query, SyncOptions};
use timing::totals::Filters;

const WORKER: &str = "ATLAS_M5_FAULT_TEST";
const PHASE: &str = "ATLAS_M5_FAULT_PHASE";
const MARKER: &str = "ATLAS_M5_FAULT_MARKER";
const REQUEST: u8 = 63;
const ACCEPT: [u8; 16] = [64; 16];
const UNDO: [u8; 16] = [65; 16];

#[derive(Clone, Debug, Eq, PartialEq)]
struct Image {
    open: u64,
    originals: usize,
    revision: i64,
    suggestions: u64,
    decisions: u64,
    receipts: u64,
    version: u64,
    positions: [u64; 2],
    formal: i64,
}

impl Image {
    fn read(local: &Path, store: &mut Store) -> Self {
        let stats = timing::pipeline::query(
            local,
            None,
            &Query {
                cutoff_utc: timing_store::ARCHIVE_UTC,
                filters: &Filters::default(),
                calendar: &Calendar::default(),
                live: &BTreeMap::new(),
                page_size: 64,
            },
        )
        .unwrap();
        let version = stats.view.version;
        let cursor = store.restore_cursor().unwrap();
        let conn = store.test_connection();
        let count = |sql| {
            u64::try_from(conn.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap())
                .expect("nonnegative SQLite row count")
        };
        Self {
            open: count("SELECT count(*) FROM open_sessions"),
            originals: stats.view.archived.len(),
            revision: stats
                .view
                .archived
                .iter()
                .find(|row| row.row.id == SESSION)
                .map_or(0, |row| row.row.revision),
            suggestions: count("SELECT count(*) FROM recovery_suggestions"),
            decisions: count("SELECT count(*) FROM suggestion_decisions"),
            receipts: count("SELECT count(*) FROM write_requests"),
            version,
            positions: positions(&cursor),
            formal: stats.global.micros / 1_000_000,
        }
    }

    fn summary(&self) -> String {
        format!(
            "reopen open={} originals={} revision={} suggestions={} decisions={} receipts={} version={} previous={} current={} formal={}",
            self.open,
            self.originals,
            self.revision,
            self.suggestions,
            self.decisions,
            self.receipts,
            self.version,
            self.positions[0],
            self.positions[1],
            self.formal,
        )
    }

    fn compare(&self, expected: &Self) -> Result<(), &'static str> {
        for (equal, field) in [
            (self.open == expected.open, "open"),
            (self.originals == expected.originals, "originals"),
            (self.revision == expected.revision, "revision"),
            (self.suggestions == expected.suggestions, "suggestions"),
            (self.decisions == expected.decisions, "decisions"),
            (self.receipts == expected.receipts, "receipts"),
            (self.version == expected.version, "version"),
            (self.positions == expected.positions, "positions"),
            (self.formal == expected.formal, "formal"),
        ] {
            if !equal {
                return Err(field);
            }
        }
        Ok(())
    }
}

fn positions(cursor: &CursorState) -> [u64; 2] {
    [LogRole::Previous, LogRole::Current]
        .map(|role| cursor.cursor(role).map_or(0, |entry| entry.position.offset))
}

fn seed(case: &mut Case, mode: &str) -> io::Result<Image> {
    if mode == "idle" {
        case.seed_open();
    } else {
        case.corrected(false);
    }
    timing::pipeline::sync(
        &SyncOptions {
            local_app_data: &case.vault.parent(),
            source: Some(&case.root()),
            names: &NameInputs::default(),
            limits: ReadLimits::default(),
            request: [60; 16],
            max_batches: NonZeroU16::new(2).unwrap(),
        },
        &timing_store::context(),
        || false,
    )
    .unwrap();
    if mode != "idle" {
        case.source.sandbox.append(CURRENT, STOP)?;
    }
    if matches!(mode, "accept" | "undo") {
        let base = case.store.collection_base().unwrap();
        let plan = recovery_store::late(case, &base, REQUEST);
        case.store.commit_collection(&plan, || false).unwrap();
    }
    if mode == "undo" {
        accept(&mut case.store, Decision::Accept, ACCEPT, None);
    }
    Ok(Image::read(&case.vault.parent(), &mut case.store))
}

fn accept(store: &mut Store, action: Decision, request: [u8; 16], phase: Option<&str>) {
    let suggestion = store.suggestions_after(SESSION, None, 1).unwrap().entries[0].id;
    let edit = DecisionEdit {
        request,
        suggestion,
        expected_revision: 1,
        action,
    };
    let receipt = match phase {
        Some(phase) => store.test_decide_suggestion(edit, |stage| revision_barrier(stage, phase)),
        None => store.decide_suggestion(edit),
    }
    .unwrap();
    assert_eq!(receipt.revision, (action == Decision::Accept).then_some(2));
}

fn undo(store: &mut Store, phase: Option<&str>) {
    let edit = RevisionEdit {
        request: UNDO,
        session: SESSION,
        expected_revision: 2,
        change: RevisionChange::Undo,
        reason: None,
    };
    let receipt = match phase {
        Some(phase) => store.test_append_revision(edit, |stage| revision_barrier(stage, phase)),
        None => store.append_revision(edit),
    }
    .unwrap();
    assert_eq!(receipt.revision, 3);
}

fn revision_barrier(stage: RevisionStage, phase: &str) {
    if matches!(
        (stage, phase),
        (RevisionStage::Receipt, "receipt") | (RevisionStage::Committed, "committed")
    ) {
        park(phase);
    }
}

fn collection_barrier(stage: CollectionStage, phase: &str) -> Result<(), StoreIssue> {
    if matches!(
        (stage, phase),
        (CollectionStage::Change(0), "first")
            | (CollectionStage::Receipt, "receipt")
            | (CollectionStage::Committed, "committed")
    ) {
        park(phase);
    }
    Ok(())
}

fn launch(case: &Case, mode: &str, phase: &str) -> io::Result<ChildRun> {
    launch_at(
        &case.vault.parent(),
        &case.source.sandbox.path("work")?,
        mode,
        phase,
    )
}

fn launch_at(local: &Path, work: &Path, mode: &str, phase: &str) -> io::Result<ChildRun> {
    ChildRun::spawn(
        local,
        work,
        "m5_fault_worker",
        &[(WORKER, mode), (PHASE, phase)],
    )
}

#[test]
fn m5_fault_worker() -> io::Result<()> {
    let Ok(mode) = std::env::var(WORKER) else {
        return Ok(());
    };
    let phase = std::env::var(PHASE).map_err(io::Error::other)?;
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::InvalidInput)?);
    let root = commit_worker::checked_worker_roots(&std::env::current_dir()?, &local)?;
    let mut store = Store::open_write(&local).expect("reopen isolated encrypted store");
    if mode == "privacy" {
        let marker = std::env::var(MARKER).map_err(io::Error::other)?;
        assert!(std::env::args().any(|argument| argument == marker));
        let number = synthetic_fault(&format!("{marker}-event"));
        println!("privacy argv=1 event_rejected={number}");
        return Ok(());
    }
    if mode == "native" {
        return native_park(&mut store, &root);
    }
    if mode == "read" {
        let row = Image::read(&local, &mut store);
        drop(store);
        schema::verification::verify_read_only(&local).unwrap();
        println!("{}", row.summary());
        return Ok(());
    }
    store.test_cache_spill().unwrap();
    let base = store.collection_base().unwrap();
    match mode.as_str() {
        "idle" => {
            let bounds = [binding(base.device(), 1), binding(base.device(), 2)];
            let batch = recover_from(&root, &base, &bounds, REQUEST);
            if phase == "before" {
                park(&phase);
            }
            store
                .test_commit_recovery(&batch, |stage| collection_barrier(stage, &phase))
                .unwrap();
        }
        "late" => {
            let batch = late_from(&mut store, &root, &base, REQUEST);
            store
                .test_commit_collection(&batch, |stage| collection_barrier(stage, &phase))
                .unwrap();
        }
        "accept" => accept(&mut store, Decision::Accept, ACCEPT, Some(&phase)),
        "undo" => undo(&mut store, Some(&phase)),
        _ => return Err(io::Error::other("unknown test mode")),
    }
    Ok(())
}

#[test]
fn recovery_process_worker() -> io::Result<()> {
    recovery_child::worker()
}

fn native_park(store: &mut Store, root: &Path) -> io::Result<()> {
    use domain::{Endpoint, Precision, TimeSource};
    use recovery::planning::{self, OpenChange, Scene};
    use recovery::process::{Claim, Creation, FileTime, Observer, Owner, Windows};
    use schema::runtime::{OpenProcess, OpenSession, OpenState};
    let fixture = root.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut child = recovery_child::Controlled::ready_at(
        &fixture.join("work"),
        &fixture.join("LocalAppData"),
        "game",
    )?;
    let mut observer = Observer::new(Windows, cases::BOOT, 1).unwrap();
    let raw_birth = FileTime(recovery_child::native_times(child.handle())?.0);
    let device = store.state().unwrap().device_id;
    let owner = Owner {
        device,
        session: SESSION,
        app: recovery_store::APP,
        account: None,
    };
    let bound = observer
        .bind(Claim {
            owner,
            boot: cases::BOOT,
            pid: child.pid(),
            ordinal: 1,
            creation: Creation::Verified(raw_birth),
        })
        .unwrap();
    let initial = Endpoint {
        local: None,
        utc_micros: Some(bound.identity.created_utc),
        offset_minutes: None,
        zone: None,
        daylight: None,
        precision: Precision::Microsecond,
        source: TimeSource::Observed,
    };
    store
        .test_runtime_write()
        .unwrap()
        .stage_open(&OpenSession {
            id: SESSION,
            app: owner.app,
            account: owner.account,
            state: OpenState::Tracking,
            start: Some(initial),
            end_candidate: None,
            last_reliable: None,
            processes: [(
                OpenProcess {
                    pid: child.pid(),
                    instance: 1,
                },
                Some(bound.identity.created_utc),
            )]
            .into_iter()
            .collect(),
        })
        .unwrap()
        .commit()
        .unwrap();
    child.command("EXIT 0")?;
    assert!(child.wait()?.success());
    let reading = observer
        .read(bound, std::time::Duration::ZERO, None)
        .unwrap();
    let checked_utc = observer.now().unwrap();
    let read = reading.evidence(bound, checked_utc).unwrap().unwrap();
    let base = store.collection_base().unwrap();
    let sources = scan_source(root, &base);
    let planned = planning::idle(
        &sources,
        &Scene {
            owner,
            boot: cases::BOOT,
            checked_utc,
            following_boot: None,
            bindings: &[bound],
            reads: &[read],
            roster_known: true,
            primary: Some(bound.identity),
            tracker_interrupted: true,
            incidents: &[],
            incident_gap: None,
            observed_stop: None,
        },
    )
    .unwrap();
    let OpenChange::Archive(values) = planned.change else {
        panic!("native proof did not plan an archive")
    };
    assert_eq!(
        values.end.unwrap().utc_micros,
        Some(recovery_child::equivalent_micros(
            recovery_child::native_times(child.handle())?.1
        ))
    );
    park("native");
    drop((child, observer));
    Ok(())
}

fn synthetic_fault(marker: &str) -> u8 {
    use recovery::events::{Issue, Metadata, Purpose, Query, Scalar, Window, decode};
    let occurred = cases::utc(&cases::d(22, 8));
    let hit = decode(
        Query {
            purpose: Purpose::Application,
            window: Window::new(occurred, occurred + 1_000_000).unwrap(),
            boot: cases::BOOT,
        },
        Metadata {
            provider: "Application Error",
            channel: "Application",
            id: 1000,
            version: 0,
            number: 3,
            recorded: recovery::process::FileTime(
                u64::try_from(116_444_736_000_000_000 + occurred * 10).unwrap(),
            ),
        },
        Scalar::Text(marker),
        Scalar::Null,
    );
    match hit {
        Err(Issue::Malformed) => 1,
        _ => panic!("marked event input did not reach the native decoder contract"),
    }
}

fn recover_after_interruption(
    case: Case,
    mode: &str,
    barrier: &str,
    expected: &Image,
) -> io::Result<(Case, u64)> {
    let Case {
        store,
        source,
        vault,
    } = case;
    drop(store);
    let frozen = source.sandbox.snapshot()?;
    let work = source.sandbox.path("work")?;
    let local = vault.parent();
    let directory = lifecycle::data_directory(&local);
    let original_key = std::fs::read(directory.join("playtime.key"))?;
    let journal = directory.join("playtime.db-journal");
    let mut child = launch_at(&local, &work, mode, barrier)?;
    child.barrier(barrier)?;
    child.abort()?;
    let bytes = match std::fs::metadata(&journal) {
        Ok(file) => file.len(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error),
    };
    let report = launch_at(&local, &work, "read", "independent")?.finish("reopen ")?;
    assert_eq!(report, expected.summary());
    let mut case = Case {
        store: Store::open_write(&local).unwrap(),
        source,
        vault,
    };
    assert_eq!(
        Image::read(&local, &mut case.store).compare(expected),
        Ok(())
    );
    assert_eq!(case.source.sandbox.snapshot()?, frozen);
    assert_eq!(std::fs::read(directory.join("playtime.key"))?, original_key);
    assert!(!journal.exists() || std::fs::metadata(journal)?.len() == 0);
    Ok((case, bytes))
}

#[test]
fn m5g_01_genuine_before_commit_interruptions_reopen_old_state() -> io::Result<()> {
    let mut checkpoints = 0;
    let mut with_journal = 0;
    for mode in ["idle", "late"] {
        for barrier in ["first", "receipt"] {
            let mut case = Case::new()?;
            let before = seed(&mut case, mode)?;
            let cursor = case.store.restore_cursor().unwrap();
            let (mut case, bytes) = recover_after_interruption(case, mode, barrier, &before)?;
            with_journal += usize::from(bytes > 0);
            checkpoints += 1;
            assert_eq!(case.store.restore_cursor().unwrap(), cursor);
        }
    }
    assert!(with_journal > 0);
    println!(
        "M5G-01 hit={checkpoints} killed={checkpoints} independent_reopens={checkpoints} nonempty_journals={with_journal} mixed=0"
    );
    Ok(())
}

#[test]
fn m5g_02_genuine_after_commit_interruptions_reopen_new_state() -> io::Result<()> {
    for mode in ["idle", "late"] {
        let mut case = Case::new()?;
        let before = seed(&mut case, mode)?;
        let cursor = case.store.restore_cursor().unwrap();
        let mut after = before;
        after.receipts += 1;
        after.version += 1;
        if mode == "idle" {
            after.open = 0;
            after.originals = 1;
            after.formal = 7260;
        } else {
            after.suggestions = 1;
            after.positions[1] += STOP.len() as u64;
        }
        let (mut case, _) = recover_after_interruption(case, mode, "committed", &after)?;
        if mode == "idle" {
            assert_eq!(case.store.restore_cursor().unwrap(), cursor);
            let (revision, original) = case.store.current_session(SESSION).unwrap();
            assert_eq!(revision, 0);
            assert!(original.completeness == Completeness::Complete);
        } else {
            let base = case.store.collection_base().unwrap();
            assert!(
                scan_source(&case.root(), &base)
                    .observations()
                    .next()
                    .is_none()
            );
            assert_eq!(
                case.store
                    .suggestions_after(SESSION, None, 8)
                    .unwrap()
                    .entries
                    .len(),
                1
            );
        }
    }
    println!("M5G-02 hit=2 killed=2 independent_reopens=2 archived=1 proposals=1 mixed=0");
    Ok(())
}

#[test]
fn m5g_04_accept_and_undo_survive_before_and_after_barriers() -> io::Result<()> {
    for mode in ["accept", "undo"] {
        for barrier in ["receipt", "committed"] {
            let mut case = Case::new()?;
            let before = seed(&mut case, mode)?;
            let mut accepted = before.clone();
            accepted.version += 1;
            accepted.receipts += 1;
            accepted.revision += 1;
            if mode == "accept" {
                accepted.formal = 7680;
                accepted.decisions = 1;
            } else {
                accepted.formal = 7800;
            }
            let expected = if barrier == "receipt" {
                &before
            } else {
                &accepted
            };
            let (mut case, _) = recover_after_interruption(case, mode, barrier, expected)?;
            for _ in 0..3 {
                if mode == "accept" {
                    accept(&mut case.store, Decision::Accept, ACCEPT, None);
                } else {
                    undo(&mut case.store, None);
                }
            }
            let values = Image::read(&case.vault.parent(), &mut case.store);
            assert_eq!(values.compare(&accepted), Ok(()));
            let v1 = case.store.revision(SESSION, 1).unwrap();
            assert_eq!(v1.parent, 0);
            assert!(v1.before.completeness == Completeness::MissingEnd);
            assert!(v1.before.end.is_none());
            assert_eq!(case.store.revision(SESSION, 2).unwrap().parent, 1);
            if mode == "undo" {
                assert_eq!(case.store.revision(SESSION, 3).unwrap().parent, 2);
            }
        }
    }
    println!(
        "M5G-04 hit=4 killed=4 independent_reopens=4 repeated_requests=12 accepted_s=7680 undone_s=7800 mixed=0"
    );
    Ok(())
}

#[test]
fn m5g_03_lost_proof_and_independently_replayable_input() -> io::Result<()> {
    use recovery::planning::{self, OpenChange, Scene};
    let mut case = Case::new()?;
    let before = seed(&mut case, "idle")?;
    let initial_cursor = case.store.restore_cursor().unwrap();
    let (mut case, _) = recover_after_interruption(case, "idle", "before", &before)?;
    let root = case.root();
    let base = case.store.collection_base().unwrap();
    let candidate = scan_source(&root, &base);
    let lost = Scene {
        owner: binding(base.device(), 1).owner,
        boot: cases::BOOT,
        checked_utc: cases::utc(&cases::d(22, 2)),
        following_boot: None,
        bindings: &[],
        reads: &[],
        roster_known: false,
        primary: None,
        tracker_interrupted: true,
        incidents: &[],
        incident_gap: None,
        observed_stop: None,
    };
    let pending = planning::idle(&candidate, &lost).unwrap();
    assert!(matches!(pending.change, OpenChange::Keep));
    let idle = schema::runtime::recovery::RecoveryCommit::bind(
        &base,
        [pending.into_update().unwrap()],
        [67; 16],
        timing_store::ARCHIVE_UTC,
    )
    .unwrap();
    assert!(matches!(
        case.store.commit_recovery(&idle, || false),
        Ok(CollectionReceipt::Unchanged(_))
    ));
    assert_eq!(Image::read(&case.vault.parent(), &mut case.store), before);
    assert_eq!(case.store.restore_cursor().unwrap(), initial_cursor);

    let mut actual = Case::new()?;
    timing_store::submit(
        &mut actual.store,
        &actual.source.sandbox.path("Steam Root")?,
        60,
    );
    let live_cursor = actual.store.restore_cursor().unwrap();
    let mut writer = launch(&actual, "native", "native")?;
    writer.barrier("native")?;
    writer.abort()?;
    let report = launch(&actual, "read", "independent")?.finish("reopen ")?;
    actual.reopen();
    let pending = Image::read(&actual.vault.parent(), &mut actual.store);
    assert_eq!(report, pending.summary());
    assert_eq!((pending.open, pending.originals, pending.formal), (1, 0, 0));
    assert_eq!(actual.store.restore_cursor().unwrap(), live_cursor);

    // A separate controlled replay provides its original, still available evidence.
    let mut replay_case = Case::new()?;
    seed(&mut replay_case, "idle")?;
    let base = replay_case.store.collection_base().unwrap();
    let bounds = [binding(base.device(), 1), binding(base.device(), 2)];
    let plan = recover_from(&replay_case.root(), &base, &bounds, REQUEST);
    let receipt = replay_case.store.commit_recovery(&plan, || false).unwrap();
    let CollectionReceipt::Applied(version) = receipt else {
        panic!("eligible recovery did not commit")
    };
    for _ in 0..3 {
        replay_case.reopen();
        assert_eq!(
            replay_case.store.commit_recovery(&plan, || false),
            Ok(CollectionReceipt::Replay(version))
        );
    }
    let restored = Image::read(&replay_case.vault.parent(), &mut replay_case.store);
    assert_eq!(
        (restored.open, restored.originals, restored.formal),
        (0, 1, 7260)
    );
    println!(
        "M5G-03 killed_before_commit=2 lost_native_proof_open={} replay_count=3 new_archived={} formal_s={}",
        pending.open, restored.originals, restored.formal
    );
    Ok(())
}

#[test]
fn m5g_05_engine_errors_lock_and_uncertain_outcomes() -> io::Result<()> {
    use recovery_vfs::{Fault, Vfs};
    for fault in [Fault::Full, Fault::Write, Fault::Sync] {
        let vfs = Vfs::install();
        let mut case = Case::new()?;
        let old = seed(&mut case, "idle")?;
        let base = case.store.collection_base().unwrap();
        let bounds = [binding(base.device(), 1), binding(base.device(), 2)];
        let batch = recover_from(&case.root(), &base, &bounds, REQUEST);
        vfs.arm(fault);
        let failure = case.store.commit_recovery(&batch, || false).unwrap_err();
        assert!(matches!(
            failure,
            StoreIssue::StorageFull | StoreIssue::StorageIo | StoreIssue::CommitUncertain
        ));
        assert_eq!(vfs.hit(), Some(fault));
        let Case {
            store,
            source,
            vault,
        } = case;
        drop(store);
        drop(vfs);
        let mut case = Case {
            store: Store::open_write(&vault.parent()).unwrap(),
            source,
            vault,
        };
        assert_eq!(Image::read(&case.vault.parent(), &mut case.store), old);
        assert_eq!(
            case.store.resolve_recovery(&batch),
            Ok(CollectionResolution::Retry)
        );
        println!("M5G-05 vfs={fault:?} returned={failure:?} reopened=Retry");
        assert!(matches!(
            case.store.commit_recovery(&batch, || false),
            Ok(CollectionReceipt::Applied(_))
        ));
        let local = case.vault.parent();
        schema::verification::verify_read_only(&local).unwrap();
        let bytes = std::fs::read(lifecycle::data_directory(&local).join("playtime.db"))?;
        assert!(!bytes.starts_with(b"SQLite format 3\0"));
    }
    let mut case = Case::new()?;
    let old = seed(&mut case, "late")?;
    let base = case.store.collection_base().unwrap();
    let batch = recovery_store::late(&mut case, &base, REQUEST);
    let mut other = Store::open_write(&case.vault.parent()).unwrap();
    other
        .test_connection()
        .busy_timeout(std::time::Duration::from_millis(50))
        .unwrap();
    case.store
        .test_connection()
        .execute_batch("BEGIN IMMEDIATE")
        .unwrap();
    assert_eq!(
        other.commit_collection(&batch, || false),
        Err(StoreIssue::Busy)
    );
    case.store
        .test_connection()
        .execute_batch("ROLLBACK")
        .unwrap();
    assert_eq!(Image::read(&case.vault.parent(), &mut other), old);
    for committed in [false, true] {
        let mut case = Case::new()?;
        let before = seed(&mut case, "late")?;
        let base = case.store.collection_base().unwrap();
        let batch = recovery_store::late(&mut case, &base, REQUEST);
        let target = if committed {
            CollectionStage::Committed
        } else {
            CollectionStage::Receipt
        };
        let unknown = case.store.test_commit_collection(&batch, |stage| {
            if stage == target {
                Err(StoreIssue::CommitUncertain)
            } else {
                Ok(())
            }
        });
        assert_eq!(unknown, Err(StoreIssue::CommitUncertain));
        assert_eq!(
            case.store.resolve_collection(&batch),
            Err(StoreIssue::CommitUncertain)
        );
        case.reopen();
        if committed {
            assert!(matches!(
                case.store.resolve_collection(&batch),
                Ok(CollectionResolution::Committed(_))
            ));
        } else {
            assert_eq!(Image::read(&case.vault.parent(), &mut case.store), before);
            assert_eq!(
                case.store.resolve_collection(&batch),
                Ok(CollectionResolution::Retry)
            );
            case.store.commit_collection(&batch, || false).unwrap();
        }
        let after = Image::read(&case.vault.parent(), &mut case.store);
        assert_eq!(after.suggestions, 1);
        assert_eq!(after.formal, 7800);
        assert_eq!(after.positions[1], STOP.len() as u64);
        assert_eq!(after.receipts, before.receipts + 1);
    }
    println!(
        "M5G-05 native_vfs_full=1 native_vfs_write=1 native_vfs_sync=1 writer_busy=1 uncertain_retry=1 uncertain_committed=1 mixed=0"
    );
    Ok(())
}

#[test]
fn m5g_06_stale_reviews_and_cursors_cannot_overwrite_newer_business() -> io::Result<()> {
    use schema::history::{Suggestion, SuggestionStatus};
    let mut case = Case::new()?;
    seed(&mut case, "accept")?;
    let local = case.vault.parent();
    let proposal = case
        .store
        .suggestions_after(SESSION, None, 1)
        .unwrap()
        .entries[0]
        .id;
    let mut correction = case.store.current_session(SESSION).unwrap().1;
    correction.end = Some(cases::d(22, 11));
    let go = std::sync::Barrier::new(3);
    std::thread::scope(|scope| {
        let editor = scope.spawn(|| {
            let mut writer = Store::open_write(&local).unwrap();
            go.wait();
            writer
                .append_revision(RevisionEdit {
                    request: [70; 16],
                    session: SESSION,
                    expected_revision: 1,
                    change: RevisionChange::Replace(&correction),
                    reason: None,
                })
                .map(|receipt| receipt.revision)
        });
        let approver = scope.spawn(|| {
            let mut writer = Store::open_write(&local).unwrap();
            go.wait();
            writer
                .decide_suggestion(DecisionEdit {
                    request: [71; 16],
                    suggestion: proposal,
                    expected_revision: 1,
                    action: Decision::Accept,
                })
                .map(|receipt| receipt.revision.unwrap())
        });
        go.wait();
        let (first, second) = (editor.join().unwrap(), approver.join().unwrap());
        assert!(matches!(
            (first, second),
            (Ok(2), Err(StoreIssue::StaleParent)) | (Err(StoreIssue::StaleParent), Ok(2))
        ));
    });
    assert_eq!(case.store.current_session(SESSION).unwrap().0, 2);

    let mut rejected = Case::new()?;
    seed(&mut rejected, "accept")?;
    accept(&mut rejected.store, Decision::Reject, [72; 16], None);
    let old = Image::read(&rejected.vault.parent(), &mut rejected.store);
    for _ in 0..3 {
        rejected.reopen();
        let base = rejected.store.collection_base().unwrap();
        assert!(rejected.scan(&base).observations().next().is_none());
        assert_eq!(
            rejected
                .store
                .suggestions_after(SESSION, None, 1)
                .unwrap()
                .entries[0]
                .status,
            SuggestionStatus::Rejected
        );
        assert_eq!(
            Image::read(&rejected.vault.parent(), &mut rejected.store),
            old
        );
    }

    let page = rejected.store.suggestions_after(SESSION, None, 4).unwrap();
    let original = &page.entries[0];
    assert_eq!(original.rule_version, recovery::rules::RULE_VERSION);
    let next_id = rejected
        .store
        .add_suggestion(Suggestion {
            id: [73; 16],
            session: SESSION,
            basis_revision: original.basis_revision,
            rule_version: original.rule_version + 1,
            candidate: &original.candidate,
        })
        .unwrap();
    let revised = rejected.store.suggestions_after(SESSION, None, 4).unwrap();
    assert_eq!(revised.current_revision, 1);
    assert_eq!(revised.entries.len(), 2);
    assert!(
        revised
            .entries
            .iter()
            .any(|item| item.id == original.id && item.status == SuggestionStatus::Rejected)
    );
    assert!(revised.entries.iter().any(|item| item.id == next_id
        && item.rule_version == original.rule_version + 1
        && item.status == SuggestionStatus::Pending));
    assert_eq!(
        Image::read(&rejected.vault.parent(), &mut rejected.store).formal,
        old.formal
    );

    let mut cursor_case = Case::new()?;
    seed(&mut cursor_case, "idle")?;
    let base = cursor_case.store.collection_base().unwrap();
    let bounds = [binding(base.device(), 1), binding(base.device(), 2)];
    let plan = recover_from(&cursor_case.root(), &base, &bounds, REQUEST);
    cursor_case
        .source
        .sandbox
        .append(CURRENT, b"XXGame unrelated synthetic line\r\n")?;
    timing_store::submit(
        &mut cursor_case.store,
        &cursor_case.source.sandbox.path("Steam Root")?,
        62,
    );
    assert_eq!(
        cursor_case.store.commit_recovery(&plan, || false),
        Err(StoreIssue::StaleCursor)
    );

    let mut stale = Case::new()?;
    seed(&mut stale, "late")?;
    let base = stale.store.collection_base().unwrap();
    let plan = recovery_store::late(&mut stale, &base, REQUEST);
    let mut edited = stale.store.current_session(SESSION).unwrap().1;
    edited.end = Some(cases::d(22, 9));
    stale
        .store
        .append_revision(RevisionEdit {
            request: [68; 16],
            session: SESSION,
            expected_revision: 1,
            change: RevisionChange::Replace(&edited),
            reason: None,
        })
        .unwrap();
    assert_eq!(
        stale.store.commit_collection(&plan, || false),
        Err(StoreIssue::StaleBusiness)
    );
    assert_eq!(stale.store.restore_cursor().unwrap(), *base.cursor());
    println!(
        "M5G-06 concurrent_winners=1 stale_parents=1 stale_cursor=1 stale_business=1 rejected_reopens=3 repeated_suggestions=0 rule_versions=2 auto_accept=0"
    );
    Ok(())
}

#[test]
fn m5g_07_markers_stay_outside_business_and_child_diagnostics() -> io::Result<()> {
    let mut case = Case::new()?;
    let old = seed(&mut case, "late")?;
    let marker = format!("sample-{}-m5g", std::process::id());
    let source_line = format!(
        "unknown XXGame {marker}-log X:\\{marker}-path\\XXGame.exe --private={marker}-command\r\n"
    );
    case.source
        .sandbox
        .append(CURRENT, source_line.as_bytes())?;
    let frozen = case.source.sandbox.snapshot()?;
    assert!(frozen.values().any(|bytes| {
        bytes
            .windows(marker.len())
            .any(|part| part == marker.as_bytes())
    }));
    let base = case.store.collection_base().unwrap();
    let late = recovery_store::late(&mut case, &base, REQUEST);
    assert!(matches!(
        case.store.commit_collection(&late, || false),
        Ok(CollectionReceipt::Applied(_))
    ));
    let response = ChildRun::spawn_with_args(
        &case.vault.parent(),
        &case.source.sandbox.path("work")?,
        "m5_fault_worker",
        &[
            (WORKER, "privacy"),
            (PHASE, "independent"),
            (MARKER, &marker),
        ],
        &["--skip", &marker],
    )?
    .finish_without("privacy ", Some(&marker))?;
    assert_eq!(response, "privacy argv=1 event_rejected=1");
    let conn = case.store.test_connection();
    let leaked: i64 = conn.query_row(
        "SELECT (SELECT count(*) FROM games WHERE instr(coalesce(known_name,'') || coalesce(alias,''), ?1)>0) +
                (SELECT count(*) FROM revisions WHERE instr(coalesce(reason,''), ?1)>0) +
                (SELECT count(*) FROM time_points WHERE instr(coalesce(zone_name,''), ?1)>0)",
        [&marker], |row| row.get(0),
    ).unwrap();
    assert_eq!(leaked, 0);
    let after = Image::read(&case.vault.parent(), &mut case.store);
    assert_eq!(after.suggestions, old.suggestions + 1);
    assert_eq!(
        after.positions[1],
        old.positions[1] + STOP.len() as u64 + source_line.len() as u64
    );
    assert_eq!(case.source.sandbox.snapshot()?, frozen);
    assert!(case.source.sandbox.check_sentinel().is_ok());
    assert!(case.vault.0.check_sentinel().is_ok());
    assert!(
        std::fs::read_dir(case.source.sandbox.path("work")?)?
            .next()
            .is_none()
    );
    let local = case.vault.parent();
    schema::verification::verify_read_only(&local).unwrap();
    let work = case.source.sandbox.path("work")?;
    // Exercise the real read-only entry and the diagnostic path against this store.
    let bad = format!("--{marker}-diagnostic");
    for (option, code) in [("--report", 0), (bad.as_str(), 2)] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_PlaytimeAtlas"))
            .env("LOCALAPPDATA", &local)
            .current_dir(&work)
            .arg(option)
            .output()?;
        assert_eq!(out.status.code(), Some(code));
        for bytes in [&out.stdout, &out.stderr] {
            assert!(!bytes.windows(marker.len()).any(|v| v == marker.as_bytes()));
        }
    }
    let file = lifecycle::data_directory(&local).join("Dashboard.html");
    let text = std::fs::read_to_string(&file)?;
    assert!(!text.contains(&marker) && text.ends_with("</html>"));
    std::fs::remove_file(file)?;
    assert_eq!(case.source.sandbox.snapshot()?, frozen);
    println!(
        "M5G-07 log_marker=1 argv_marker=1 event_marker=1 protected_matches={leaked} changed_sources=0 residual_children=0"
    );
    Ok(())
}

#[test]
fn m5g_08_comparator_rejects_four_bad_results() -> io::Result<()> {
    let mut case = Case::new()?;
    let good = seed(&mut case, "accept")?;
    let mut bad = good.clone();
    bad.suggestions = 0;
    assert_eq!(bad.compare(&good), Err("suggestions"));
    bad = good.clone();
    bad.formal = 9000;
    assert_eq!(bad.compare(&good), Err("formal"));
    bad = good.clone();
    bad.originals += 1;
    bad.formal *= 2;
    assert_eq!(bad.compare(&good), Err("originals"));
    let mut missed = launch(&case, "read", "no-stage")?;
    assert!(missed.barrier("expected-stage").is_err());
    drop(missed);
    assert_eq!(
        Image::read(&case.vault.parent(), &mut case.store).compare(&good),
        Ok(())
    );

    // A boot observation supplies a run boundary without a game endpoint.
    let mut old = Case::new()?;
    seed(&mut old, "idle")?;
    let base = old.store.collection_base().unwrap();
    let bound = binding(base.device(), 1);
    let at = cases::utc(&cases::point(3, 9, 0));
    let next = cases::NEXT_BOOT;
    let plan = recovery::planning::idle(
        &old.scan(&base),
        &recovery::planning::Scene {
            owner: bound.owner,
            boot: cases::BOOT,
            checked_utc: at,
            following_boot: Some(recovery::events::BootAnchor {
                id: next,
                recorded_utc: at,
            }),
            bindings: &[],
            reads: &[],
            roster_known: false,
            primary: None,
            tracker_interrupted: false,
            incidents: &[recovery::rules::Incident {
                kind: recovery::rules::IncidentKind::UncleanBoot,
                association: recovery::rules::Association::Boot(cases::BOOT),
                occurred_utc: None,
                recorded_utc: at,
                read_utc: at,
                recorded_boot: next,
            }],
            incident_gap: None,
            observed_stop: None,
        },
    )
    .unwrap();
    let recovery::planning::OpenChange::Archive(values) = plan.change else {
        panic!("missing end archive")
    };
    assert!(values.end.is_none() && values.end_reason == EndReason::SystemInterrupted);
    println!(
        "M5G-08 rejected_suggestion=1 rejected_boot_time=1 rejected_double_count=1 rejected_missing_barrier=1 healthy=1"
    );
    Ok(())
}
