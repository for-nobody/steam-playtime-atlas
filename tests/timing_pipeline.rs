#![cfg(windows)]
#![allow(
    dead_code,
    reason = "The timing integration target imports internal production modules"
)]

#[path = "../src/collection/mod.rs"]
pub mod collection;
#[path = "../src/storage/mod.rs"]
mod storage;
#[path = "../src/timing/mod.rs"]
mod timing;
pub use steam_playtime_atlas::lifecycle;
pub(crate) use storage::{domain, schema};
pub(crate) use timing::clock;
#[path = "support/cli.rs"]
mod cli;
#[path = "support/fixtures.rs"]
pub mod fixtures;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "support/clock.rs"]
mod synthetic_clock;
#[path = "support/timing_store.rs"]
mod timing_store;
#[path = "support/storage.rs"]
mod vault;
#[path = "support/writer.rs"]
mod writer;

use clock::{Evidence, ZoneEvidence};
use collection::app_names::NameInputs;
use collection::dual_logs::{ReadLimits, ReadStatus};
use collection::local_path::PathIssue;
use collection::log_events::{AppIdentity, Observation};
use collection::pipeline::{CollectionIssue, Coverage};
use domain::{EndReason, MIN_UTC_MICROS, TimeSource};
use fixtures::{Fixture, Scenario};
use schema::history::{AliasEdit, AppPolicyEdit};
use schema::runtime::writer::CollectionStage;
use schema::{Store, StoreIssue};
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::{self, BufRead, BufReader, Read};
use std::num::NonZeroU16;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use synthetic_clock::{SyntheticRules, z};
use timing::commit::Context;
use timing::days::{Calendar, LocalDate, Period};
use timing::pipeline::{
    Query, Statistics, SyncIssue, SyncOptions, SyncResult, query, sync, sync_and_query,
};
use timing::snapshot::{Span, TimeValue, Uncertainty};
use timing::totals::Filters;
use timing_store::ARCHIVE_UTC;
use vault::Fixture as Vault;
use writer::{APP, CURRENT, count, image, offsets};

const SECOND: i64 = 1_000_000;
const HOUR: i64 = 3600 * SECOND;
const REMOVE: &[u8] = b"[2032-01-02 21:02:00] Remove 81000101 from running list\r\n";

fn source(fixture: &Fixture) -> io::Result<PathBuf> {
    fixture.sandbox.path("Steam Root")
}
fn options<'a>(
    vault: &'a Path,
    source: &'a Path,
    names: &'a NameInputs,
    id: u8,
) -> SyncOptions<'a> {
    SyncOptions {
        local_app_data: vault,
        source: Some(source),
        names,
        limits: ReadLimits::default(),
        request: [id; 16],
        max_batches: NonZeroU16::new(30).unwrap(),
    }
}
fn calendar() -> Calendar {
    Calendar {
        shared: vec![Period::fixed(
            Span::new(MIN_UTC_MICROS, clock::UTC_END).unwrap(),
            600,
        )],
        ..Calendar::default()
    }
}
fn query_args<'a>(
    calendar: &'a Calendar,
    filters: &'a Filters,
    live: &'a BTreeMap<[u8; 16], i64>,
) -> Query<'a> {
    Query {
        cutoff_utc: ARCHIVE_UTC,
        filters,
        calendar,
        live,
        page_size: 128,
    }
}
fn stats(vault: &Vault, coverage: Option<Coverage>) -> Statistics {
    query(
        &vault.parent(),
        coverage,
        &query_args(&calendar(), &Filters::default(), &BTreeMap::new()),
    )
    .unwrap()
}
fn run(vault: &Vault, root: &Path, id: u8) -> SyncResult {
    sync(
        &options(&vault.parent(), root, &NameInputs::default(), id),
        &timing_store::context(),
        || false,
    )
    .unwrap()
}

#[test]
fn g01_pair_commit_and_summarize() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::G01)?;
    let before = fixture.sandbox.snapshot()?;
    let root = source(&fixture)?;
    let vault = Vault::new()?;
    drop(vault.initial());
    let first = sync_and_query(
        &options(&vault.parent(), &root, &NameInputs::default(), 1),
        &timing_store::context(),
        &query_args(&calendar(), &Filters::default(), &BTreeMap::new()),
        || false,
    )
    .unwrap();
    assert_eq!(first.committed.sources.map(|source| source.lines), [3, 3]);
    assert_eq!(
        first.committed.sources.map(|source| source.observations),
        [2, 3]
    );
    assert_eq!(first.committed.sources.map(|source| source.other), [1, 0]);
    assert_eq!(
        first
            .committed
            .sources
            .map(|source| source.committed_offset),
        [Some(233), Some(216)]
    );
    assert_eq!(first.committed.coverage, Some(Coverage::Complete));
    assert_eq!(first.committed.new_originals, 1);
    assert_eq!(first.committed.reviews, 0);
    let initial = first.statistics.unwrap();
    assert_eq!(initial.view.archived.len(), 1);
    assert!(initial.view.open.is_empty());
    let original = &initial.view.archived[0];
    let (start, end) = (
        original.row.values.start.as_ref().unwrap(),
        original.row.values.end.as_ref().unwrap(),
    );
    assert_eq!(
        [start.local.unwrap().time.hour, end.local.unwrap().time.hour],
        [20, 21]
    );
    assert_eq!(
        clock::civil_clock(start.utc_micros.unwrap())
            .unwrap()
            .time
            .hour,
        10
    );
    assert_eq!(
        clock::civil_clock(end.utc_micros.unwrap())
            .unwrap()
            .time
            .hour,
        11
    );
    assert!(original.row.values.end_reason == EndReason::Unknown);
    assert_eq!(initial.global.micros, HOUR);
    assert_eq!(initial.apps[&APP].micros, HOUR);
    assert_eq!(
        initial.dates.global.days[&LocalDate {
            year: 2032,
            month: 1,
            day: 2
        }]
            .micros,
        HOUR
    );
    println!(
        "G01 timing_first lines=6 observations=5 other=1 previous=233 current=216 originals=1 open=0 reviews=0 app_s=3600 day_s=3600 global_s=3600"
    );
    let reopened = stats(&vault, Some(Coverage::Complete));
    assert_eq!(reopened.global.micros, HOUR);
    assert_eq!(reopened.view.archived[0].row.id, original.row.id);
    assert_eq!(initial.view.version, reopened.view.version);
    println!(
        "G01 timing_reopen originals=1 version={} global_s=3600",
        reopened.view.version
    );
    for request in 2..5 {
        let outcome = run(&vault, &root, request);
        assert_eq!(outcome.sources.map(|source| source.observations), [0, 0]);
        assert_eq!(
            outcome.sources.map(|source| source.committed_offset),
            [Some(233), Some(216)]
        );
        assert_eq!(outcome.new_originals, 0);
        assert_eq!(
            outcome.committed_version,
            Some(reopened.view.version as i64)
        );
    }
    let mut store = Store::open_read_only(&vault.parent()).unwrap();
    assert_eq!(count(&mut store, "revisions"), 0);
    assert_eq!(count(&mut store, "sessions"), 1);
    assert_eq!(count(&mut store, "write_requests"), 1);
    println!(
        "G01 timing_repeat runs=3 new_observations=0 new_originals=0 previous=233 current=216 revisions=0"
    );
    assert!(fixture.sandbox.snapshot()? == before);
    fixture.sandbox.check_sentinel()?;
    Ok(())
}

#[test]
fn m4g_03_assumptions_and_missing_time_do_not_masquerade_as_observed_utc() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::G01)?;
    let root = source(&fixture)?;
    let zone = z();
    for assumed in [false, true] {
        let vault = Vault::new()?;
        drop(vault.initial());
        let context = Context {
            rules: SyntheticRules,
            archive_utc: ARCHIVE_UTC,
            time_evidence: |_: &Observation| Evidence {
                utc: None,
                offset: None,
                source: TimeSource::Observed,
                zone: assumed.then_some(ZoneEvidence {
                    zone: &zone,
                    confirmed: false,
                }),
            },
        };
        sync(
            &options(&vault.parent(), &root, &NameInputs::default(), 1),
            &context,
            || false,
        )
        .unwrap();
        let result = stats(&vault, None);
        assert_eq!(result.view.archived.len(), 1);
        assert_eq!(result.global.micros, 0);
        let record = &result.view.archived[0];
        assert!(record.row.values.start.as_ref().unwrap().local.is_some());
        assert!(record.row.values.end.as_ref().unwrap().local.is_some());
        if assumed {
            assert!(matches!(record.time, TimeValue::Estimated(Some(_))));
        } else {
            assert_eq!(record.time, TimeValue::Unknown(Uncertainty::UtcUnresolved));
        }
    }
    println!("M4G-03 unknown=1 estimated=1 start_and_end_retained=true formal_seconds=0");
    Ok(())
}

#[test]
fn m4g_04_missing_empty_and_partial_sources_are_distinct() -> io::Result<()> {
    for scenario in [
        Scenario::F00,
        Scenario::F00Empty,
        Scenario::F01,
        Scenario::F02,
        Scenario::F03,
    ] {
        let mut fixture = Fixture::new(scenario)?;
        fixture
            .sandbox
            .write("Steam Root/steam.exe", b"synthetic client marker")?;
        let root = source(&fixture)?;
        let vault = Vault::new()?;
        drop(vault.initial());
        let summary = run(&vault, &root, 1);
        let result = stats(&vault, summary.coverage);
        match scenario {
            Scenario::F00 => assert_eq!(summary.coverage, Some(Coverage::Unavailable)),
            Scenario::F00Empty => {
                assert_eq!(summary.sources[1].last.unwrap().status, ReadStatus::Empty)
            }
            Scenario::F01 => {
                assert_eq!(
                    summary.sources.map(|part| part.committed_offset),
                    [Some(54), Some(123)]
                );
                assert_eq!(result.global.micros, HOUR);
                let blocked = OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(fixture.sandbox.path(CURRENT)?)?;
                let partial = run(&vault, &root, 2);
                assert_eq!(
                    partial.sources[1].last.unwrap().status,
                    ReadStatus::Unavailable(PathIssue::SharingConflict)
                );
                assert_eq!(stats(&vault, partial.coverage).global.micros, HOUR);
                drop(blocked);
            }
            Scenario::F02 => assert_eq!(result.view.open.len(), 1),
            Scenario::F03 => assert_eq!(
                result.view.archived[0].time,
                TimeValue::Unknown(Uncertainty::MissingStart)
            ),
            _ => unreachable!(),
        }
    }
    println!("M4G-04 missing=1 empty=1 complete=1 open=1 missing_start=1 sharing_denied=1");
    Ok(())
}

#[test]
fn m4g_05_bounded_sync_handles_tails_rotation_cancellation_and_query_failure() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F04)?;
    let root = source(&fixture)?;
    let vault = Vault::new()?;
    drop(vault.initial());
    let parent = vault.parent();
    let names = NameInputs::default();
    let mut opts = options(&parent, &root, &names, 1);
    opts.limits = ReadLimits::new(16, 1024, 1).unwrap();
    let first = sync(&opts, &timing_store::context(), || false).unwrap();
    assert_eq!(first.batches, 2);
    assert_eq!(first.sources[1].committed_offset, Some(54));
    assert_eq!(
        first.sources[1].last.unwrap().status,
        ReadStatus::WaitingForLineEnd
    );
    fixture.advance()?;
    fixture.sandbox.append(CURRENT, REMOVE)?;
    opts.request = [2; 16];
    assert!(matches!(
        sync(&opts, &timing_store::context(), || true)
            .err()
            .unwrap()
            .reason,
        SyncIssue::Store(StoreIssue::Cancelled)
    ));
    let mut read = Store::open_read_only(&parent).unwrap();
    assert_eq!(offsets(&mut read), [None, Some(54)]);
    drop(read);
    let cal = calendar();
    let filters = Filters::default();
    let live = BTreeMap::new();
    let mut broken = query_args(&cal, &filters, &live);
    broken.page_size = 0;
    let wrote = sync_and_query(&opts, &timing_store::context(), &broken, || false).unwrap();
    assert_eq!(wrote.committed.new_originals, 1);
    assert!(wrote.statistics.is_err());
    assert_eq!(stats(&vault, None).global.micros, HOUR);

    let mut rotated = Fixture::new(Scenario::F05)?;
    let rotation_root = source(&rotated)?;
    let library = Vault::new()?;
    drop(library.initial());
    run(&library, &rotation_root, 1);
    rotated.advance()?;
    let summary = run(&library, &rotation_root, 2);
    assert_eq!(summary.reviews, 1);
    assert_eq!(
        summary.sources.map(|part| part.committed_offset),
        [Some(54), Some(177)]
    );
    let mut reopened = Store::open_read_only(&library.parent()).unwrap();
    assert_eq!(count(&mut reopened, "pending_reviews"), 1);
    println!(
        "M4G-05 tail_offset=54 small_batches=2 cancel_preserved=true separate_query_s=3600 reopened_review=1"
    );
    Ok(())
}

#[test]
fn m4g_06_multiple_libraries_and_uninstall_preserve_identity() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::G01Libraries)?;
    let root = source(&fixture)?;
    let vault = Vault::new()?;
    drop(vault.initial());
    let other = AppIdentity::Steam(81_000_102);
    let text = b"[2032-01-02 21:00:00] AppID 81000102 adding PID 4192\r\n\
               [2032-01-02 22:00:00] Remove 81000102 from running list\r\n";
    fixture.sandbox.append(CURRENT, text)?;
    run(&vault, &root, 1);
    let initial = stats(&vault, None);
    assert_eq!(initial.apps.len(), 2);
    assert_eq!(initial.view.archived.len(), 2);
    assert_eq!(
        initial.view.archived[0].display_name(),
        initial.view.archived[1].display_name()
    );
    let mut store = Store::open_write(&vault.parent()).unwrap();
    store
        .set_alias(AliasEdit {
            request: [30; 16],
            app: APP,
            alias: Some("XXGame A"),
        })
        .unwrap();
    store
        .append_app_policy(AppPolicyEdit {
            request: [31; 16],
            app: other,
            expected_version: 0,
            excluded: true,
            reason: None,
        })
        .unwrap();
    drop(store);
    fixture.sandbox.rename(
        "Steam Root/steamapps/appmanifest_81000101.acf",
        "Steam Root/steamapps/retired_a",
    )?;
    fixture.sandbox.rename(
        "库 B/steamapps/appmanifest_81000101.acf",
        "库 B/steamapps/retired_b",
    )?;
    run(&vault, &root, 2);
    let updated = stats(&vault, None);
    assert_eq!(updated.view.archived.len(), 2);
    assert!(
        updated
            .view
            .archived
            .iter()
            .any(|row| row.row.app == APP && row.display_name() == "XXGame A")
    );
    assert!(
        updated
            .view
            .archived
            .iter()
            .any(|row| row.row.app == other && row.row.presentation.excluded)
    );
    assert_eq!(updated.global.micros, HOUR);
    println!("M4G-06 distinct_apps=2 originals=2 alias_preserved=true excluded_preserved=true");
    Ok(())
}

#[test]
fn m4g_07_ingest_does_not_retain_source_or_commandline_markers() -> io::Result<()> {
    for scenario in [Scenario::F07, Scenario::G01Marked] {
        let fixture = Fixture::new(scenario)?;
        let before = fixture.sandbox.snapshot()?;
        let vault = Vault::new()?;
        drop(vault.initial());
        let root = source(&fixture)?;
        let result = run(&vault, &root, 1);
        assert_eq!(result.sources[0].other + result.sources[1].other, 1);
        let mut s = Store::open_read_only(&vault.parent()).unwrap();
        let marker = fixture.marker.as_ref().unwrap();
        assert!(before.values().any(|bytes| {
            bytes
                .windows(marker.len())
                .any(|window| window == marker.as_bytes())
        }));
        assert!(!format!("{:?}", image(&mut s)).contains(marker));
        assert!(fixture.sandbox.snapshot()? == before);
        fixture.sandbox.check_sentinel()?;
        vault.0.check_sentinel()?;
    }
    println!("M4G-07 positive_controls=2 structured_hits=0 unchanged_sources=2");
    Ok(())
}

const WORKER_PHASE: &str = "ATLAS_TIMING_TEST_PHASE";
const WORKER_SOURCE: &str = "ATLAS_TIMING_TEST_SOURCE";

#[test]
fn timing_pipeline_worker() -> io::Result<()> {
    let Ok(phase) = std::env::var(WORKER_PHASE) else {
        return Ok(());
    };
    let root = PathBuf::from(std::env::var_os(WORKER_SOURCE).ok_or(io::ErrorKind::InvalidInput)?);
    let parent =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::InvalidInput)?);
    let temporary = sandbox::temporary_parent()?;
    assert!(
        root.starts_with(&temporary)
            && root.ends_with("Steam Root")
            && parent.starts_with(&temporary)
            && parent.ends_with("LocalAppData")
    );
    let mut store = Store::open_write(&parent).unwrap();
    let base = store.collection_base().unwrap();
    let plan = timing_store::plan(&mut store, &base, &root, 7, ReadLimits::default()).unwrap();
    let _ = store.test_commit_collection(&plan.batch, |stage| {
        if (phase == "before" && stage == CollectionStage::Receipt)
            || (phase == "after" && stage == CollectionStage::Committed)
        {
            eprintln!("TIMING_BARRIER");
            let _ = io::stdin().lock().read_exact(&mut [0u8]);
        }
        Ok(())
    });
    Ok(())
}

struct Worker(Child);
impl Drop for Worker {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

#[test]
fn m4g_08_genuine_worker_interruption_keeps_whole_batches() -> io::Result<()> {
    for phase in ["before", "after"] {
        let fixture = Fixture::new(Scenario::G01)?;
        let root = source(&fixture)?;
        let vault = Vault::new()?;
        drop(vault.initial());
        let mut child = Worker(
            Command::new(std::env::current_exe()?)
                .args(["--exact", "timing_pipeline_worker", "--nocapture"])
                .env(WORKER_PHASE, phase)
                .env(WORKER_SOURCE, &root)
                .env("LOCALAPPDATA", vault.parent())
                .stdin(Stdio::piped())
                .stderr(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()?,
        );
        let err = child.0.stderr.take().unwrap();
        let (send, recv) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                if line == "TIMING_BARRIER" {
                    let _ = send.send(());
                    break;
                }
            }
        });
        recv.recv_timeout(Duration::from_secs(10))
            .expect("native worker barrier");
        child.0.kill()?;
        assert!(!child.0.wait()?.success());
        let result = run(&vault, &root, 1);
        assert_eq!(result.new_originals, usize::from(phase == "before"));
        let current = stats(&vault, None);
        assert_eq!(current.view.archived.len(), 1);
        assert_eq!(current.global.micros, HOUR);
        assert_eq!(
            result.sources.map(|part| part.committed_offset),
            [Some(233), Some(216)]
        );
    }
    println!("M4G-08 stopped_children=2 before_new=1 after_new=0 mixed=0");
    Ok(())
}

#[test]
fn m4g_09_cli_remains_separate_and_explicit_source_does_not_fall_back() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::G01)?;
    let work = fixture.sandbox.path("work")?;
    let user = fixture.sandbox.path("LocalAppData")?;
    for (args, code, stderr) in [
        (&[][..], 3, "NOT_IMPLEMENTED\n"),
        (&["--once"], 3, "NOT_IMPLEMENTED\n"),
        (&["--tray"], 3, "NOT_IMPLEMENTED\n"),
        (&["--report"], 3, "NOT_IMPLEMENTED\n"),
        (&["--dashboard"], 3, "NOT_IMPLEMENTED\n"),
        (&["--verify"], 1, "VERIFY_NOT_INITIALIZED\n"),
        (&["--version"], 0, ""),
        (&["--once", "--tray"], 2, "INVALID_ARGUMENT\n"),
    ] {
        let output = cli::run_cli(&work, &user, args)?;
        assert_eq!(output.status.code(), Some(code));
        assert_eq!(output.stderr, stderr.as_bytes());
        if code == 0 {
            assert_eq!(
                output.stdout,
                concat!("PlaytimeAtlas ", env!("CARGO_PKG_VERSION"), "\n").as_bytes()
            );
        } else {
            assert!(output.stdout.is_empty());
        }
    }
    let vault = Vault::new()?;
    drop(vault.initial());
    let missing = work.join("missing_synthetic_source");
    let failure = sync(
        &options(&vault.parent(), &missing, &NameInputs::default(), 1),
        &timing_store::context(),
        || false,
    )
    .err()
    .unwrap();
    assert!(
        matches!(failure.reason,SyncIssue::Collection(CollectionIssue::NoClient(reasons)) if reasons.len()==1)
    );
    assert_eq!(failure.committed.batches, 0);
    assert_eq!(stats(&vault, None).view.archived.len(), 0);
    println!("M4G-09 cli_checks=8 missing_explicit_no_fallback=true");
    Ok(())
}
