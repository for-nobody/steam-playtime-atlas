#![cfg(windows)]

#[path = "support/cli.rs"]
mod cli;
#[path = "support/fixtures.rs"]
pub mod fixtures;
#[path = "support/sandbox.rs"]
pub mod sandbox;

use fixtures::{Fixture, Scenario};
use std::fs::{self, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use steam_playtime_atlas::Response;
use steam_playtime_atlas::collection::app_names::{NameInputs, NameSource};
use steam_playtime_atlas::collection::dual_logs::{ReadLimits, ReadStatus};
use steam_playtime_atlas::collection::incremental::{AcceptIssue, CursorState, ReviewReason};
use steam_playtime_atlas::collection::local_path::PathIssue;
use steam_playtime_atlas::collection::log_events::{
    AppIdentity, LineClassification, LogRole, Observation,
};
use steam_playtime_atlas::collection::pipeline::{
    AcceptedCollection, CollectionIssue, Coverage, PreparedCollection, collect_discovered,
    collect_local,
};
use steam_playtime_atlas::collection::steam_discovery::{
    CandidateSource, DiscoveryIssue, inspect_client, select_candidate,
};
use steam_playtime_atlas::lifecycle::{Host, RunPaths, Runtime, data_directory, launch};

const CURRENT: &str = "Steam Root/logs/gameprocess_log.txt";
const APP: AppIdentity = AppIdentity::Steam(81000101);

#[derive(Default)]
struct Receiver {
    initial: CursorState,
    last: Option<AcceptedCollection>,
}

impl Receiver {
    fn state(&self) -> &CursorState {
        self.last
            .as_ref()
            .map_or(&self.initial, |value| &value.batch.state)
    }

    fn accept(
        &mut self,
        prepared: PreparedCollection,
        retain_review: bool,
    ) -> Result<(), AcceptIssue> {
        let accepted = prepared.accept(self.state(), retain_review)?;
        self.last = Some(accepted);
        Ok(())
    }

    fn last(&self) -> &AcceptedCollection {
        self.last.as_ref().expect("missing accepted batch")
    }
}

#[derive(Clone, Copy)]
enum Receive {
    Accept,
    AcceptReview,
    Reject,
    Cancel,
}

struct CollectionHost<'a> {
    root: &'a Path,
    source: &'a Path,
    receiver: &'a mut Receiver,
    names: &'a NameInputs,
    limits: ReadLimits,
    receive: Receive,
    discover: bool,
}

impl Host for CollectionHost<'_> {
    fn initialize(&mut self, paths: &RunPaths) -> io::Result<()> {
        if paths.source != self.source
            || paths.work != self.root.join("work")
            || paths.data != data_directory(&self.root.join("LocalAppData"))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(())
    }

    fn refresh(&mut self) -> io::Result<()> {
        let cancelled = || matches!(self.receive, Receive::Cancel);
        let prepared = (if self.discover {
            let source = select_candidate(
                None,
                |candidate| match candidate {
                    CandidateSource::UserRegistry => Err(DiscoveryIssue::NoCandidate),
                    CandidateSource::InstallRegistry32 => Ok(self.source.to_path_buf()),
                    _ => panic!("test fallback accessed an uncontrolled candidate"),
                },
                inspect_client,
            );
            collect_discovered(
                source,
                self.receiver.state(),
                self.limits,
                self.names,
                cancelled,
            )
        } else {
            collect_local(
                Some(self.source),
                self.receiver.state(),
                self.limits,
                self.names,
                cancelled,
            )
        })
        .map_err(|_| io::Error::other("collection failed"))?;
        if matches!(self.receive, Receive::Reject) {
            return Err(io::Error::other("injected rejection before acceptance"));
        }
        self.receiver
            .accept(prepared, matches!(self.receive, Receive::AcceptReview))
            .map_err(|_| io::Error::other("batch not accepted"))
    }

    fn open_snapshot(&mut self) -> io::Result<()> {
        Err(io::Error::other("unexpected report request"))
    }
    fn ready(&mut self) -> io::Result<()> {
        Err(io::Error::other("unexpected resident mode"))
    }
    fn wait_for_stop(&mut self) -> io::Result<()> {
        Err(io::Error::other("unexpected wait"))
    }
}

fn run(
    fixture: &Fixture,
    receiver: &mut Receiver,
    names: &NameInputs,
    limits: ReadLimits,
    receive: Receive,
    discover: bool,
) -> io::Result<Response> {
    let root = fixture.sandbox.root();
    let source = fixture.sandbox.path("Steam Root")?;
    let paths = RunPaths {
        source: source.clone(),
        work: fixture.sandbox.path("work")?,
        data: data_directory(&fixture.sandbox.path("LocalAppData")?),
    };
    let host = CollectionHost {
        root,
        source: &source,
        receiver,
        names,
        limits,
        receive,
        discover,
    };
    let response = launch(
        ["--once".into()],
        false,
        Some(Runtime {
            paths,
            host: Box::new(host),
        }),
    );
    assert!(response.stdout.is_empty());
    assert!(
        fs::read_dir(fixture.sandbox.path("LocalAppData")?)?
            .next()
            .is_none()
    );
    Ok(response)
}

fn counts(accepted: &AcceptedCollection) -> (usize, usize, usize) {
    accepted
        .batch
        .sources
        .iter()
        .fold((0, 0, 0), |(lines, events, other), source| {
            (
                lines + source.batch.complete_lines,
                events + source.new_observations().count(),
                other
                    + source
                        .batch
                        .classifications
                        .get(&LineClassification::Other)
                        .copied()
                        .unwrap_or(0),
            )
        })
}

fn offsets(receiver: &Receiver) -> (u64, u64) {
    let position = |role| {
        receiver
            .state()
            .cursor(role)
            .map_or(0, |cursor| cursor.position.offset)
    };
    (position(LogRole::Previous), position(LogRole::Current))
}

fn events(accepted: &AcceptedCollection) -> impl Iterator<Item = &Observation> {
    accepted
        .batch
        .sources
        .iter()
        .flat_map(|source| source.new_observations())
}

#[test]
fn g01_collect_and_resume() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::G01)?;
    let limits = ReadLimits::default();
    let names = NameInputs::default();
    let mut receiver = Receiver::default();
    assert_eq!(
        run(
            &fixture,
            &mut receiver,
            &names,
            limits,
            Receive::Accept,
            false
        )?
        .exit_code,
        0
    );
    let first = counts(receiver.last());
    let first_offsets = offsets(&receiver);
    let first_events: Vec<_> = events(receiver.last()).cloned().collect();
    assert_eq!(first, (6, 5, 1));
    assert_eq!(first_offsets, (233, 216));
    assert_eq!(receiver.last().details.coverage, Coverage::Complete);
    assert_eq!(receiver.last().details.source, CandidateSource::Explicit);
    assert_eq!(
        run(
            &fixture,
            &mut receiver,
            &names,
            limits,
            Receive::Accept,
            false
        )?
        .exit_code,
        0
    );
    let resumed = counts(receiver.last());
    let resumed_offsets = offsets(&receiver);
    assert_eq!(resumed, (0, 0, 0));
    assert_eq!(resumed_offsets, first_offsets);
    let mut cold = Receiver::default();
    assert_eq!(
        run(&fixture, &mut cold, &names, limits, Receive::Accept, true)?.exit_code,
        0
    );
    let cold_counts = counts(cold.last());
    let cold_offsets = offsets(&cold);
    assert_eq!(cold_counts, first);
    assert_eq!(cold_offsets, first_offsets);
    assert_eq!(
        cold.last().details.source,
        CandidateSource::InstallRegistry32
    );
    assert_eq!(cold.last().details.rejected_candidates.len(), 1);
    assert!(events(cold.last()).eq(&first_events));
    for (phase, (lines, observations, other), (previous, current)) in [
        ("first", first, first_offsets),
        ("resume", resumed, resumed_offsets),
        ("cold", cold_counts, cold_offsets),
    ] {
        println!(
            "G01 {phase} lines={lines} observations={observations} other={other} previous={previous} current={current}"
        );
    }
    fixture.sandbox.check_sentinel()?;
    fixture.cleanup()
}

#[test]
fn single_line_batches_match_unbatched_observation_order() -> io::Result<()> {
    for scenario in [Scenario::F01, Scenario::G01] {
        let fixture = Fixture::new(scenario)?;
        let names = NameInputs::default();
        let mut all = Receiver::default();
        let mut one_at_a_time = Receiver::default();
        assert_eq!(
            run(
                &fixture,
                &mut all,
                &names,
                ReadLimits::default(),
                Receive::Accept,
                false
            )?
            .exit_code,
            0
        );
        let mut collected = Vec::new();
        let limits = ReadLimits::new(7, 4096, 1).unwrap();
        for _ in 0..10 {
            assert_eq!(
                run(
                    &fixture,
                    &mut one_at_a_time,
                    &names,
                    limits,
                    Receive::Accept,
                    false
                )?
                .exit_code,
                0
            );
            let batch = one_at_a_time.last();
            assert!(counts(batch).0 <= 1);
            collected.extend(events(batch).cloned());
            if batch.details.coverage != Coverage::MoreBatches {
                break;
            }
        }
        assert!(events(all.last()).eq(&collected));
        assert_eq!(offsets(&one_at_a_time), offsets(&all));
        assert_eq!(one_at_a_time.last().details.coverage, Coverage::Complete);
        fixture.cleanup()?;
    }
    Ok(())
}

#[test]
fn coverage_distinguishes_missing_empty_tail_and_a_denied_generation() -> io::Result<()> {
    let names = NameInputs::default();
    let limits = ReadLimits::default();
    let missing = ReadStatus::Unavailable(PathIssue::Missing);
    for (scenario, coverage, expected, observed) in [
        (Scenario::F00, Coverage::Unavailable, [missing, missing], 0),
        (
            Scenario::F00Empty,
            Coverage::Partial,
            [missing, ReadStatus::Empty],
            0,
        ),
        (
            Scenario::F02,
            Coverage::Partial,
            [ReadStatus::Complete, missing],
            1,
        ),
        (
            Scenario::F03,
            Coverage::Partial,
            [missing, ReadStatus::Complete],
            2,
        ),
    ] {
        let mut fixture = Fixture::new(scenario)?;
        fixture
            .sandbox
            .write("Steam Root/steam.exe", b"synthetic layout evidence")?;
        let mut receiver = Receiver::default();
        assert_eq!(
            run(
                &fixture,
                &mut receiver,
                &names,
                limits,
                Receive::Accept,
                false
            )?
            .exit_code,
            0
        );
        let result = receiver.last();
        assert_eq!(result.details.coverage, coverage);
        assert_eq!(
            result
                .batch
                .sources
                .each_ref()
                .map(|source| source.batch.status),
            expected
        );
        assert_eq!(counts(result).1, observed);
        fixture.cleanup()?;
    }
    let mut fixture = Fixture::new(Scenario::F00)?;
    let no_client = collect_local(
        Some(&fixture.sandbox.path("work")?),
        &CursorState::default(),
        limits,
        &names,
        || false,
    );
    assert!(matches!(no_client, Err(CollectionIssue::NoClient(_))));
    fixture.sandbox.write(CURRENT, b"unfinished")?;
    let mut receiver = Receiver::default();
    assert_eq!(
        run(
            &fixture,
            &mut receiver,
            &names,
            limits,
            Receive::Accept,
            false
        )?
        .exit_code,
        0
    );
    assert_eq!(
        receiver.last().batch.sources[1].batch.status,
        ReadStatus::WaitingForLineEnd
    );
    assert_eq!(offsets(&receiver), (0, 0));
    fixture.cleanup()?;

    let fixture = Fixture::new(Scenario::F01)?;
    let mut receiver = Receiver::default();
    assert_eq!(
        run(
            &fixture,
            &mut receiver,
            &names,
            limits,
            Receive::Accept,
            false
        )?
        .exit_code,
        0
    );
    let lock = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(fixture.sandbox.path(CURRENT)?)?;
    assert_eq!(
        run(
            &fixture,
            &mut receiver,
            &names,
            limits,
            Receive::Accept,
            false
        )?
        .exit_code,
        0
    );
    assert_eq!(
        receiver.last().batch.sources[1].batch.status,
        ReadStatus::Unavailable(PathIssue::SharingConflict)
    );
    assert_eq!(receiver.last().details.coverage, Coverage::Partial);
    assert_eq!(offsets(&receiver), (54, 123));
    drop(lock);
    fixture.cleanup()
}

#[test]
fn completing_a_tail_rotating_and_restarting_are_distinct() -> io::Result<()> {
    let names = NameInputs::default();
    let limits = ReadLimits::default();
    let mut fixture = Fixture::new(Scenario::F04)?;
    let mut receiver = Receiver::default();
    assert_eq!(
        run(
            &fixture,
            &mut receiver,
            &names,
            limits,
            Receive::Accept,
            false
        )?
        .exit_code,
        0
    );
    assert_eq!(offsets(&receiver), (0, 54));
    fixture.advance()?;
    assert_eq!(
        run(
            &fixture,
            &mut receiver,
            &names,
            limits,
            Receive::Accept,
            false
        )?
        .exit_code,
        0
    );
    assert_eq!(counts(receiver.last()).1, 1);
    assert_eq!(offsets(&receiver), (0, 120));
    fixture.cleanup()?;

    let mut fixture = Fixture::new(Scenario::F05)?;
    let mut receiver = Receiver::default();
    assert_eq!(
        run(
            &fixture,
            &mut receiver,
            &names,
            limits,
            Receive::Accept,
            false
        )?
        .exit_code,
        0
    );
    fixture.advance()?;
    assert_eq!(
        run(
            &fixture,
            &mut receiver,
            &names,
            limits,
            Receive::Accept,
            false
        )?
        .exit_code,
        1
    );
    assert_eq!(offsets(&receiver), (0, 54));
    assert_eq!(
        run(
            &fixture,
            &mut receiver,
            &names,
            limits,
            Receive::AcceptReview,
            false
        )?
        .exit_code,
        0
    );
    let [p, c] = &receiver.last().batch.sources;
    assert!(p.batch.observations.is_empty());
    assert_eq!(c.review.as_ref().unwrap().reason, ReviewReason::Overlap);
    assert_eq!(c.new_observations().count(), 2);
    assert_eq!(offsets(&receiver), (54, 177));
    fixture.sandbox.append(
        CURRENT,
        b"[2032-01-02 21:00:00] AppID 81000101 adding PID 4101\r\n",
    )?;
    assert_eq!(
        run(
            &fixture,
            &mut receiver,
            &names,
            limits,
            Receive::Accept,
            false
        )?
        .exit_code,
        0
    );
    assert_eq!(counts(receiver.last()).1, 1);
    assert!(receiver.last().batch.sources[1].review.is_none());
    fixture.cleanup()
}

#[test]
fn rejected_cancelled_and_stale_batches_leave_one_confirmed_state() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::G01)?;
    let names = NameInputs::default();
    let limits = ReadLimits::new(7, 4096, 1).unwrap();
    let mut receiver = Receiver::default();
    assert_eq!(
        run(
            &fixture,
            &mut receiver,
            &names,
            limits,
            Receive::Accept,
            false
        )?
        .exit_code,
        0
    );
    assert_eq!(offsets(&receiver), (114, 0));
    let source = fixture.sandbox.path("Steam Root")?;
    let stale = collect_local(Some(&source), receiver.state(), limits, &names, || false).unwrap();
    for receive in [Receive::Reject, Receive::Cancel] {
        assert_eq!(
            run(&fixture, &mut receiver, &names, limits, receive, false)?.exit_code,
            1
        );
        assert_eq!(offsets(&receiver), (114, 0));
        assert_eq!(receiver.state().version(), 1);
        assert_eq!(counts(receiver.last()).1, 1);
    }
    assert_eq!(
        run(
            &fixture,
            &mut receiver,
            &names,
            limits,
            Receive::Accept,
            false
        )?
        .exit_code,
        0
    );
    assert_eq!(offsets(&receiver), (189, 0));
    assert_eq!(counts(receiver.last()).1, 1);
    assert_eq!(receiver.accept(stale, true), Err(AcceptIssue::StaleBase));
    assert_eq!(offsets(&receiver), (189, 0));
    assert_eq!(receiver.state().version(), 2);
    fixture.cleanup()
}

#[test]
fn names_change_independently_of_identity_order_and_time() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::G01Libraries)?;
    let mut names = NameInputs::default();
    let limits = ReadLimits::default();
    let mut first = Receiver::default();
    assert_eq!(
        run(&fixture, &mut first, &names, limits, Receive::Accept, false)?.exit_code,
        0
    );
    assert_eq!(
        first.last().details.libraries.as_ref().unwrap().libraries,
        2
    );
    assert_eq!(
        first.last().details.names.as_ref().unwrap().apps[&APP].source,
        NameSource::Manifest
    );
    fixture.sandbox.rename(
        "Steam Root/steamapps/appmanifest_81000101.acf",
        "Steam Root/steamapps/uninstalled",
    )?;
    fixture.sandbox.rename(
        "库 B/steamapps/appmanifest_81000101.acf",
        "库 B/steamapps/uninstalled",
    )?;
    let mut missing = Receiver::default();
    assert_eq!(
        run(
            &fixture,
            &mut missing,
            &names,
            limits,
            Receive::Accept,
            false
        )?
        .exit_code,
        0
    );
    assert_eq!(
        missing.last().details.names.as_ref().unwrap().apps[&APP].source,
        NameSource::Placeholder
    );
    assert!(events(first.last()).eq(events(missing.last())));
    names.known_names.insert(APP, "XXGame old".into());
    let mut known = Receiver::default();
    assert_eq!(
        run(&fixture, &mut known, &names, limits, Receive::Accept, false)?.exit_code,
        0
    );
    assert_eq!(
        known.last().details.names.as_ref().unwrap().apps[&APP].source,
        NameSource::KnownName
    );
    assert!(events(first.last()).eq(events(known.last())));
    fixture.cleanup()
}

#[test]
fn privacy_and_cleanup_survive_unknown_lines_and_receiver_faults() -> io::Result<()> {
    for scenario in [Scenario::F07, Scenario::G01Marked] {
        let fixture = Fixture::new(scenario)?;
        let original = fixture.sandbox.snapshot()?;
        let marker = fixture.marker.as_deref().expect("missing privacy control");
        assert!(original.values().any(|value| {
            value
                .windows(marker.len())
                .any(|part| part == marker.as_bytes())
        }));
        let limits = ReadLimits::default();
        let names = NameInputs::default();
        let mut receiver = Receiver::default();
        let failed = run(
            &fixture,
            &mut receiver,
            &names,
            limits,
            Receive::Reject,
            false,
        )?;
        assert_eq!(failed.exit_code, 1);
        assert!(receiver.last.is_none());
        assert_eq!(offsets(&receiver), (0, 0));
        assert!(failed.stderr == "EXECUTION_FAILED\n");
        let result = run(
            &fixture,
            &mut receiver,
            &names,
            limits,
            Receive::Accept,
            false,
        )?;
        assert_eq!(result.exit_code, 0);
        let debug = format!("{:?}", receiver.last());
        assert!(
            !debug.contains(marker) && !debug.contains(&*fixture.sandbox.root().to_string_lossy())
        );
        assert!(
            fixture.sandbox.snapshot()? == original,
            "source data changed"
        );
        fixture.sandbox.check_sentinel()?;
        fixture.cleanup()?;
    }
    Ok(())
}

#[test]
fn official_binary_stays_unconnected_to_the_test_receiver() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::G01)?;
    let before = fixture.sandbox.snapshot()?;
    let work = fixture.sandbox.path("work")?;
    let local_data = fixture.sandbox.path("LocalAppData")?;
    for (args, code) in [
        (&[][..], if cfg!(windows) { 1 } else { 3 }),
        (&["--once"][..], if cfg!(windows) { 1 } else { 3 }),
        (&["--version"][..], 0),
        (&["--collect-synthetic"][..], 2),
    ] {
        let output = cli::run_cli(&work, &local_data, args)?;
        assert_eq!(output.status.code(), Some(code));
        if code == 0 {
            assert!(output.stderr.is_empty());
        } else {
            assert!(output.stdout.is_empty());
        }
    }
    assert!(
        fixture.sandbox.snapshot()? == before,
        "production entry changed the fixture"
    );
    fixture.sandbox.check_sentinel()?;
    fixture.cleanup()
}
