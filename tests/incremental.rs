#![cfg(windows)]

#[path = "support/fixtures.rs"]
pub mod fixtures;
#[path = "support/sandbox.rs"]
pub mod sandbox;

use fixtures::{Fixture, Scenario};
use std::fs;
use std::io;
use steam_playtime_atlas::collection::dual_logs::{
    FileSnapshot, LogBatch, LogFile, ReadLimits, ReadPosition, ReadStatus, open_logs,
};
use steam_playtime_atlas::collection::incremental::{
    AcceptIssue, CursorState, LogInput, PreparedBatch, ReconcileReason, ReviewReason, ScanIssue,
    reconcile_logs, reconcile_with,
};
use steam_playtime_atlas::collection::local_path::{LocalDirectory, PathIssue};
use steam_playtime_atlas::collection::log_events::{Action, LogRole};

const P: &str = "Steam Root/logs/gameprocess_log.previous.txt";
const C: &str = "Steam Root/logs/gameprocess_log.txt";
const START: &[u8] = b"[2032-01-02 20:00:00] AppID 81000101 adding PID 4101\r\n";
const OTHER_START: &[u8] = b"[2032-01-02 20:00:00] AppID 81000101 adding PID 4102\r\n";
const STOP: &[u8] = b"[2032-01-02 20:00:00] AppID 81000101 no longer tracking PID 4101\r\n";
const REMOVE: &[u8] = b"[2032-01-02 20:00:00] Remove 81000101 from running list\r\n";

fn source(fixture: &Fixture) -> io::Result<LocalDirectory> {
    LocalDirectory::open(&fixture.sandbox.path("Steam Root")?)
        .map_err(|_| io::Error::other("test source rejected"))
}

fn scan(root: &LocalDirectory, state: &CursorState) -> PreparedBatch {
    reconcile_logs(root, state, ReadLimits::default(), || false).expect("reconciliation failed")
}

fn position(state: &CursorState, role: LogRole) -> u64 {
    state
        .cursor(role)
        .map_or(0, |cursor| cursor.position.offset)
}

#[test]
fn repeats_read_only_bounded_checks_for_unchanged_data() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::F01)?;
    let root = source(&fixture)?;
    let mut state = CursorState::default();
    let first = scan(&root, &state).accept(&state, false).unwrap();
    assert_eq!(
        first
            .sources
            .iter()
            .map(|source| source.new_observations().count())
            .sum::<usize>(),
        3
    );
    state = first.state;
    for _ in 0..3 {
        let result = scan(&root, &state).accept(&state, false).unwrap();
        assert_eq!(position(&result.state, LogRole::Previous), 54);
        assert_eq!(position(&result.state, LogRole::Current), 123);
        for source in &result.sources {
            assert_eq!(source.reason, ReconcileReason::Unchanged);
            assert!(source.batch.observations.is_empty());
            assert_eq!(source.batch.inspected_end, source.from.offset);
        }
        state = result.state;
    }
    let mut limited = CursorState::default();
    let limits = ReadLimits::new(7, 1024, 1).unwrap();
    for expected in [LogRole::Previous, LogRole::Current, LogRole::Current] {
        let result = reconcile_logs(&root, &limited, limits, || false).unwrap();
        let roles: Vec<_> = result
            .sources()
            .iter()
            .flat_map(|source| source.new_observations().map(|event| event.source.role))
            .collect();
        assert_eq!(roles, [expected]);
        limited = result.accept(&limited, false).unwrap().state;
    }
    assert_eq!(position(&limited, LogRole::Previous), 54);
    assert_eq!(position(&limited, LogRole::Current), 123);
    drop(root);
    fixture.cleanup()?;

    let mut large = Fixture::new(Scenario::F00)?;
    large.sandbox.write(C, &START.repeat(2048))?;
    let root = source(&large)?;
    let initial = CursorState::default();
    let limits = ReadLimits::new(16 * 1024, 1024, 4096).unwrap();
    let first = reconcile_logs(&root, &initial, limits, || false)
        .unwrap()
        .accept(&initial, false)
        .unwrap();
    assert_eq!(first.sources[1].batch.complete_lines, 2048);
    assert_eq!(position(&first.state, LogRole::Current), 110_592);
    let again = reconcile_logs(&root, &first.state, limits, || false).unwrap();
    let unchanged = &again.sources()[1];
    assert_eq!(unchanged.boundary_bytes_read, 2048);
    assert_eq!(unchanged.batch.inspected_end - unchanged.from.offset, 0);
    assert_eq!(unchanged.new_observations().count(), 0);
    drop(root);
    large.cleanup()
}

#[test]
fn f04_held_tail_and_rejected_batch_are_retried_from_the_base() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F04)?;
    let root = source(&fixture)?;
    let initial = CursorState::default();
    let first = scan(&root, &initial).accept(&initial, false).unwrap();
    assert_eq!(position(&first.state, LogRole::Current), 54);
    let waiting = scan(&root, &first.state);
    assert_eq!(
        waiting.sources()[1].batch.status,
        ReadStatus::WaitingForLineEnd
    );
    assert_eq!(waiting.sources()[1].batch.inspected_end, 54);
    fixture.advance()?;
    let rejected = scan(&root, &first.state);
    assert_eq!(rejected.sources()[1].batch.next.offset, 120);
    assert_eq!(rejected.sources()[1].new_observations().count(), 1);
    drop(rejected);
    assert_eq!(position(&first.state, LogRole::Current), 54);
    let accepted = scan(&root, &first.state)
        .accept(&first.state, false)
        .unwrap();
    let new = &accepted.sources[1].batch.observations;
    assert_eq!(new.len(), 1);
    assert_eq!(
        new[0].action,
        Action::StopTracking {
            pid: 4101,
            exit_code: None
        }
    );
    assert_eq!(position(&accepted.state, LogRole::Current), 120);
    let again = scan(&root, &accepted.state)
        .accept(&accepted.state, false)
        .unwrap();
    assert!(again.sources[1].batch.observations.is_empty());
    assert_eq!(position(&again.state, LogRole::Current), 120);
    drop(root);
    fixture.cleanup()
}

#[test]
fn rotation_surfaces_ambiguity_but_physical_aliases_are_only_read_once() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F05)?;
    let root = source(&fixture)?;
    let base = CursorState::default();
    let original = scan(&root, &base).accept(&base, false).unwrap().state;
    let first_generation = original.cursor(LogRole::Current).unwrap().generation;
    fixture.advance()?;
    let prepared = scan(&root, &original);
    let [p, c] = prepared.sources();
    assert_eq!(p.reason, ReconcileReason::Renamed);
    assert_eq!(p.generation, Some(first_generation));
    assert!(p.batch.observations.is_empty());
    assert_eq!(c.reason, ReconcileReason::Recreated);
    assert_ne!(c.generation, Some(first_generation));
    let review = c.review.as_ref().unwrap();
    assert_eq!(review.bytes, 0..54);
    assert_eq!(review.reason, ReviewReason::Overlap);
    assert_eq!(c.new_observations().count(), 2);
    assert_eq!(c.batch.observations.len(), 3);
    assert_eq!(
        prepared.accept(&original, false).unwrap_err(),
        AcceptIssue::ReviewRequired
    );
    assert_eq!(position(&original, LogRole::Previous), 0);
    assert_eq!(position(&original, LogRole::Current), 54);
    let accepted = scan(&root, &original).accept(&original, true).unwrap();
    assert_eq!(position(&accepted.state, LogRole::Previous), 54);
    assert_eq!(position(&accepted.state, LogRole::Current), 177);
    assert_eq!(
        scan(&root, &accepted.state).sources()[1]
            .new_observations()
            .count(),
        0
    );
    drop(root);
    fixture.cleanup()?;

    let mut alias = Fixture::new(Scenario::F00)?;
    alias.sandbox.write(C, START)?;
    let alternate = alias.sandbox.root().join(P);
    fs::hard_link(alias.sandbox.path(C)?, &alternate)?;
    let root = source(&alias)?;
    let prepared = scan(&root, &base).accept(&base, false).unwrap();
    fs::remove_file(alternate)?;
    assert_eq!(prepared.sources[0].new_observations().count(), 1);
    assert_eq!(prepared.sources[1].new_observations().count(), 0);
    assert_eq!(
        prepared.sources[1].reason,
        ReconcileReason::SamePhysicalSource
    );
    assert_eq!(
        prepared.sources[1].generation,
        prepared.sources[0].generation
    );
    drop(root);
    alias.cleanup()
}

#[test]
fn same_second_restarts_and_pid_reuse_stay_distinct() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F00)?;
    fixture.sandbox.write(C, START)?;
    let root = source(&fixture)?;
    let base = CursorState::default();
    let first = scan(&root, &base).accept(&base, false).unwrap();
    fixture
        .sandbox
        .append(C, &[STOP, REMOVE, START, OTHER_START].concat())?;
    let result = scan(&root, &first.state)
        .accept(&first.state, false)
        .unwrap();
    let actions: Vec<_> = result.sources[1]
        .new_observations()
        .map(|event| (event.source.number, event.action))
        .collect();
    assert_eq!(
        actions,
        [
            (
                2,
                Action::StopTracking {
                    pid: 4101,
                    exit_code: None
                }
            ),
            (3, Action::RemoveFromRunningList),
            (4, Action::Add { pid: 4101 }),
            (5, Action::Add { pid: 4102 })
        ]
    );
    assert_eq!(result.sources[1].from.offset, 54);
    drop(root);
    fixture.cleanup()
}

#[test]
fn truncation_recreation_and_changed_boundaries_recheck_the_generation() -> io::Result<()> {
    for (replacement, rename, reason) in [
        (START.to_vec(), false, ReconcileReason::Truncated),
        (
            [START, STOP, REMOVE].concat(),
            true,
            ReconcileReason::Recreated,
        ),
        (
            [OTHER_START, STOP, REMOVE].concat(),
            false,
            ReconcileReason::BoundaryChanged,
        ),
        (
            [START, STOP, OTHER_START, REMOVE].concat(),
            false,
            ReconcileReason::BoundaryChanged,
        ),
    ] {
        let mut fixture = Fixture::new(Scenario::F00)?;
        fixture.sandbox.write(C, &[START, STOP, REMOVE].concat())?;
        let root = source(&fixture)?;
        let initial = CursorState::default();
        let first = scan(&root, &initial).accept(&initial, false).unwrap();
        if rename {
            fixture.sandbox.rename(C, "Steam Root/logs/parked")?;
            fixture.sandbox.write(C, &replacement)?;
        } else {
            fs::write(fixture.sandbox.path(C)?, &replacement)?;
        }
        let changed = scan(&root, &first.state);
        let c = &changed.sources()[1];
        assert_eq!(c.reason, reason);
        assert_eq!(c.from, ReadPosition::default());
        assert_eq!(c.batch.next.offset, replacement.len() as u64);
        assert!(c.coverage_unknown);
        assert_eq!(
            c.review.as_ref().unwrap().reason,
            ReviewReason::ChangedHistory
        );
        assert_eq!(
            changed.accept(&first.state, false).unwrap_err(),
            AcceptIssue::ReviewRequired
        );
        let accepted = scan(&root, &first.state)
            .accept(&first.state, true)
            .unwrap();
        assert_ne!(
            accepted.state.cursor(LogRole::Current).unwrap().generation,
            first.state.cursor(LogRole::Current).unwrap().generation
        );
        drop(root);
        fixture.cleanup()?;
    }
    let mut fixture = Fixture::new(Scenario::F03)?;
    let root = source(&fixture)?;
    let initial = CursorState::default();
    let prior = scan(&root, &initial).accept(&initial, false).unwrap();
    fixture.sandbox.write(P, &START.repeat(2))?;
    fs::write(fixture.sandbox.path(C)?, START)?;
    let limits = ReadLimits::new(7, 1024, 1).unwrap();
    let first = reconcile_logs(&root, &prior.state, limits, || false).unwrap();
    assert_eq!(
        first.sources()[1].reason,
        ReconcileReason::PreviousBatchPending
    );
    let accepted = first.accept(&prior.state, false).unwrap();
    assert_eq!(position(&accepted.state, LogRole::Previous), 54);
    assert_eq!(position(&accepted.state, LogRole::Current), 123);
    drop(root);
    fixture.cleanup()
}

struct TestInput {
    file: LogFile,
    identified: bool,
}

impl LogInput for TestInput {
    fn snapshot(&self) -> FileSnapshot {
        let mut snapshot = self.file.snapshot();
        if !self.identified {
            snapshot.identity = None;
        }
        snapshot
    }
    fn read_batch(
        &mut self,
        position: ReadPosition,
        limits: ReadLimits,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> LogBatch {
        self.file.read_batch(position, limits, cancelled)
    }
    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> io::Result<()> {
        self.file.read_at(offset, buffer)
    }
}

#[test]
fn missing_denied_and_unidentified_sources_do_not_erase_progress() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F01)?;
    let root = source(&fixture)?;
    let initial = CursorState::default();
    let base = scan(&root, &initial).accept(&initial, false).unwrap().state;
    let denied = reconcile_with(
        &base,
        ReadLimits::default(),
        || {
            let [_, current] = open_logs(&root);
            [Err(PathIssue::AccessDenied), current]
        },
        || false,
    )
    .unwrap()
    .accept(&base, false)
    .unwrap();
    assert!(denied.sources[0].coverage_unknown);
    assert_eq!(
        denied.sources[0].batch.status,
        ReadStatus::Unavailable(PathIssue::AccessDenied)
    );
    assert_eq!(position(&denied.state, LogRole::Previous), 54);
    fixture.sandbox.rename(C, "Steam Root/logs/parked")?;
    let absent = scan(&root, &base).accept(&base, false).unwrap();
    assert!(absent.sources[1].coverage_unknown);
    assert_eq!(position(&absent.state, LogRole::Current), 123);
    fixture.sandbox.rename("Steam Root/logs/parked", C)?;
    let unidentified = reconcile_with(
        &base,
        ReadLimits::default(),
        || {
            open_logs(&root).map(|item| {
                item.map(|file| TestInput {
                    file,
                    identified: false,
                })
            })
        },
        || false,
    );
    assert_eq!(unidentified.unwrap_err(), ScanIssue::IdentityUnavailable);
    let found = scan(&root, &absent.state)
        .accept(&absent.state, false)
        .unwrap();
    assert_eq!(found.sources[1].reason, ReconcileReason::Unchanged);
    assert_eq!(found.sources[1].new_observations().count(), 0);
    drop(root);
    fixture.cleanup()
}

#[test]
fn rotation_during_scan_aborts_and_subsequent_stable_read_can_commit() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F05)?;
    let root = source(&fixture)?;
    let base = CursorState::default();
    let mut opens = 0;
    let attempt = reconcile_with(
        &base,
        ReadLimits::default(),
        || {
            opens += 1;
            if opens == 2 {
                fixture.advance().expect("fixture rotation failed");
            }
            open_logs(&root)
        },
        || false,
    );
    assert_eq!(attempt.unwrap_err(), ScanIssue::ChangedDuringRead);
    assert_eq!(opens, 2);
    for _ in 0..2 {
        let mut opens = 0;
        let unstable = reconcile_with(
            &base,
            ReadLimits::default(),
            || {
                opens += 1;
                if opens == 2 {
                    let path = fixture.sandbox.path(C).unwrap();
                    let bytes = fs::read(&path).unwrap();
                    let mut bytes = bytes;
                    bytes[0] ^= 1;
                    fs::write(path, bytes).unwrap();
                }
                open_logs(&root)
            },
            || false,
        );
        assert_eq!(unstable.unwrap_err(), ScanIssue::ChangedDuringRead);
        assert_eq!(opens, 2);
    }
    assert_eq!(position(&base, LogRole::Current), 0);
    let stable = scan(&root, &base).accept(&base, true).unwrap();
    assert_eq!(position(&stable.state, LogRole::Current), 177);
    let cancelled = reconcile_logs(&root, &stable.state, ReadLimits::default(), || true);
    assert_eq!(cancelled.unwrap_err(), ScanIssue::Cancelled);
    drop(root);
    fixture.cleanup()
}

#[test]
fn stale_candidate_is_rejected_before_any_observations_become_effective() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::F01)?;
    let root = source(&fixture)?;
    let base = CursorState::default();
    let stale = scan(&root, &base);
    let accepted = scan(&root, &base).accept(&base, false).unwrap();
    assert_eq!(accepted.state.version(), 1);
    assert_eq!(
        stale.accept(&accepted.state, false).unwrap_err(),
        AcceptIssue::StaleBase
    );
    assert_eq!(position(&accepted.state, LogRole::Previous), 54);
    assert_eq!(position(&accepted.state, LogRole::Current), 123);
    assert_eq!(position(&base, LogRole::Current), 0);
    drop(root);
    fixture.cleanup()
}

#[test]
fn persistent_cursor_size_and_diagnostics_do_not_include_original_contents() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::F07)?;
    let root = source(&fixture)?;
    let base = CursorState::default();
    let marker = fixture.marker.as_deref().expect("missing marker");
    let snapshot = fixture.sandbox.snapshot()?;
    assert!(snapshot.values().any(|bytes| {
        bytes
            .windows(marker.len())
            .any(|window| window == marker.as_bytes())
    }));
    let result = scan(&root, &base).accept(&base, false).unwrap();
    assert_eq!(result.sources[1].batch.complete_lines, 1);
    assert!(result.sources[1].batch.observations.is_empty());
    assert!(size_of::<CursorState>() <= 512);
    let diagnostic = format!("{result:?}");
    assert!(
        !diagnostic.contains(marker)
            && !diagnostic.contains(&*fixture.sandbox.root().to_string_lossy())
    );
    assert!(
        fixture.sandbox.snapshot()? == snapshot,
        "source changed during reconciliation"
    );
    fixture.sandbox.check_sentinel()?;
    drop(root);
    fixture.cleanup()
}
