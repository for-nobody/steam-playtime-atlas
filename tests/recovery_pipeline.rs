#![cfg(windows)]
#![allow(
    dead_code,
    reason = "The recovery integration target imports internal production modules"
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
pub(crate) use storage::{domain, schema};
pub(crate) use timing::clock;
#[path = "support/fixtures.rs"]
mod fixtures;
#[path = "support/recovery_child.rs"]
mod recovery_child;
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
use collection::log_events::{AppIdentity, LocalTimestamp, LogRole};
use domain::{Completeness, Confidence, EndReason, LocalClock, MIN_UTC_MICROS, TimeSource};
use fixtures::{Fixture, Scenario};
use recovery::events::{self, Batch, Provider, Scope, Trigger};
use recovery::pipeline::{Checked, Recovery, Run};
use recovery::process::{self, Cancellation, FileTime, Issue, ProcessSource, Signal, Times};
use recovery::rules::{BootId, Unavailable};
use schema::runtime::writer::CollectionBase;
use schema::{Store, StoreIssue};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io;
use std::num::NonZeroU16;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use timing::days::{Calendar, Period};
use timing::pipeline::{Query, Statistics, SyncOptions};
use timing::snapshot::{OpenValue, Span};
use timing::totals::Filters;

const P: &str = "Steam Root/logs/gameprocess_log.previous.txt";
const C: &str = recovery_child::CURRENT;
const APP: AppIdentity = AppIdentity::Steam(81_000_101);
const FIRST: u32 = 4101;
const LAST: u32 = 4102;
const SECOND: i64 = 1_000_000;
const BOOT: BootId = BootId(51);

fn utc(hour: u8, minute: u8, second: u8) -> i64 {
    date_utc(2, hour, minute, second)
}

fn date_utc(day: u8, hour: u8, minute: u8, second: u8) -> i64 {
    clock::civil_micros(LocalClock {
        time: LocalTimestamp {
            year: 2032,
            month: 1,
            day,
            hour,
            minute,
            second,
        },
        microsecond: 0,
    })
    .unwrap()
}

fn raw(utc: i64) -> FileTime {
    FileTime(u64::try_from(utc + 11_644_473_600_000_000).unwrap() * 10)
}

#[derive(Default)]
struct Processes {
    utc: Cell<i64>,
    times: RefCell<BTreeMap<u32, Times>>,
    inaccessible: Cell<Option<Issue>>,
}

impl Processes {
    fn create(&self, pid: u32, creation: i64) {
        self.times.borrow_mut().insert(
            pid,
            Times {
                creation: raw(creation),
                exit: FileTime(0),
            },
        );
    }
    fn exit(&self, pid: u32, ended: i64) {
        self.times.borrow_mut().get_mut(&pid).unwrap().exit = raw(ended);
    }
}

impl ProcessSource for &Processes {
    type Handle = u32;

    fn open(&self, pid: u32) -> Result<Self::Handle, Issue> {
        if let Some(issue) = self.inaccessible.get() {
            return Err(issue);
        }
        self.times
            .borrow()
            .contains_key(&pid)
            .then_some(pid)
            .ok_or(Issue::Gone)
    }
    fn times(&self, handle: &u32) -> Result<Times, Issue> {
        self.times.borrow().get(handle).copied().ok_or(Issue::Gone)
    }
    fn wait(&self, handle: &u32, _: u32, _: Option<&Cancellation>) -> Result<Signal, Issue> {
        if let Some(issue) = self.inaccessible.get() {
            return Err(issue);
        }
        Ok(if self.times(handle)?.exit.0 == 0 {
            Signal::Pending
        } else {
            Signal::Exited
        })
    }
    fn code(&self, _: &u32) -> Option<u32> {
        Some(0)
    }
    fn now(&self) -> Result<FileTime, Issue> {
        Ok(raw(self.utc.get()))
    }
}

#[derive(Default)]
struct Events {
    records: RefCell<Vec<events::Event>>,
    issue: Cell<Option<events::Issue>>,
    reads: Cell<usize>,
}

impl Provider for &Events {
    fn read(&self, query: events::Query, _: Instant, _: &mut dyn FnMut() -> bool) -> Batch {
        self.reads.set(self.reads.get() + 1);
        Batch {
            records: self
                .records
                .borrow()
                .iter()
                .copied()
                .filter(|record| {
                    events::event_types(query.purpose)
                        .iter()
                        .any(|event| event.2 == record.kind)
                        && query.window.contains(record.recorded.utc().unwrap())
                })
                .collect(),
            issue: self.issue.get(),
            malformed: 0,
        }
    }
}

struct Inputs {
    logs: Fixture,
    vault: vault::Fixture,
    source: PathBuf,
    local: PathBuf,
    names: NameInputs,
}

impl Inputs {
    fn new() -> io::Result<Self> {
        let mut logs = Fixture::new(Scenario::F00Empty)?;
        logs.sandbox.write(P, b"")?;
        let vault = vault::Fixture::new()?;
        drop(vault.initial());
        Ok(Self {
            source: logs.sandbox.path("Steam Root")?,
            local: vault.parent(),
            logs,
            vault,
            names: NameInputs::default(),
        })
    }

    fn options(&self, request: u8) -> SyncOptions<'_> {
        SyncOptions {
            local_app_data: &self.local,
            source: Some(&self.source),
            names: &self.names,
            limits: ReadLimits::default(),
            request: [request; 16],
            max_batches: NonZeroU16::new(8).unwrap(),
        }
    }

    fn base(&self) -> CollectionBase {
        Store::open_write(&self.local)
            .unwrap()
            .collection_base()
            .unwrap()
    }

    fn stats(&self, checked: &Checked) -> Statistics {
        let calendar = Calendar {
            shared: vec![Period::fixed(
                Span::new(MIN_UTC_MICROS, clock::UTC_END).unwrap(),
                600,
            )],
            ..Calendar::default()
        };
        timing::pipeline::query(
            &self.local,
            checked.committed.coverage,
            &checked.query(&Query {
                cutoff_utc: checked.checked_utc,
                filters: &Filters::default(),
                live: &BTreeMap::new(),
                calendar: &calendar,
                page_size: 128,
            }),
        )
        .unwrap()
    }
}

fn run(
    driver: &mut Recovery<impl ProcessSource, impl Provider>,
    input: &Inputs,
    request: u8,
    interrupted: bool,
) -> Checked {
    driver
        .sync(
            &input.options(request),
            &timing_store::context(),
            &Run {
                trigger: Trigger::Healthy,
                tracker_interrupted: interrupted,
                previous_boot: None,
                scope: &Scope::default(),
            },
            || false,
        )
        .unwrap()
}

fn add(hour: u8, minute: u8, app: u32, pid: u32) -> String {
    format!("[2032-01-02 {hour:02}:{minute:02}:00] AppID {app} adding PID {pid}\r\n")
}

fn stop(hour: u8, minute: u8, app: u32, pid: u32) -> String {
    format!(
        "[2032-01-02 {hour:02}:{minute:02}:00] AppID {app} no longer tracking PID {pid}, exit code -7\r\n"
    )
}

fn remove(hour: u8, minute: u8, app: u32) -> String {
    format!("[2032-01-02 {hour:02}:{minute:02}:00] Remove {app} from running list\r\n")
}

fn start(
    driver: &mut Recovery<&Processes, &Events>,
    input: &Inputs,
    process: &Processes,
    hour: u8,
    minute: u8,
    pids: &[u32],
) -> io::Result<Checked> {
    let at = utc(hour - 10, minute, 0);
    process.utc.set(at - 3 * SECOND);
    run(driver, input, 1, false);
    for &pid in pids {
        process.create(pid, at - SECOND);
        input
            .logs
            .sandbox
            .append(P, add(hour, minute, 81_000_101, pid).as_bytes())?;
    }
    process.utc.set(at + SECOND);
    Ok(run(driver, input, 2, false))
}

fn record(
    kind: events::Kind,
    number: u64,
    at: i64,
    faulted: Option<(u32, FileTime)>,
) -> events::Event {
    events::Event {
        kind,
        number,
        recorded: raw(at),
        faulted,
        occurred_utc: None,
    }
}

#[test]
fn r02_recover_exit_and_reopen() -> io::Result<()> {
    let input = Inputs::new()?;
    let process = Processes::default();
    let events = Events::default();
    let mut driver = Recovery::new(&process, &events, BOOT, 8).unwrap();
    let start = utc(10, 0, 0);
    process.utc.set(start - 3 * SECOND);
    run(&mut driver, &input, 1, false);
    process.create(FIRST, start - 2 * SECOND);
    process.create(LAST, start - SECOND);
    input.logs.sandbox.append(
        P,
        (add(20, 0, 81_000_101, FIRST) + &add(20, 0, 81_000_101, LAST)).as_bytes(),
    )?;
    process.utc.set(start + SECOND);
    let opened = run(&mut driver, &input, 2, false);
    let open = input.base();
    let [session] = open.open() else {
        panic!("expected one open")
    };
    let id = session.id;
    let cursor = open.cursor().clone();
    let p = cursor.cursor(LogRole::Previous).unwrap();
    let c = cursor.cursor(LogRole::Current).unwrap();
    assert_eq!(
        opened
            .committed
            .sources
            .map(|source| source.new_observations),
        [2, 0]
    );
    assert_eq!(session.processes.len(), 2);
    assert!(session.processes.values().all(Option::is_some));
    let open_view = input.stats(&opened);
    assert!(open_view.view.archived.is_empty());
    assert_eq!(open_view.view.open.len(), 1);
    assert!(matches!(
        open_view.view.open[0].time,
        OpenValue::Provisional(_)
    ));
    println!(
        "M5F-R02 open opens={} processes={} archived={} p_generation={} p_offset={} c_generation={} c_offset={}",
        open_view.view.open.len(),
        session.processes.len(),
        open_view.view.archived.len(),
        p.generation,
        p.position.offset,
        c.generation,
        c.position.offset
    );

    let frozen = input.logs.sandbox.snapshot()?;
    process.utc.set(utc(11, 30, 0));
    assert_eq!(
        input
            .stats(&run(&mut driver, &input, 3, true))
            .global
            .micros,
        0
    );
    assert_eq!(events.reads.get(), 0);
    process.exit(FIRST, utc(11, 50, 0));
    process.utc.set(utc(11, 50, 1));
    let first_exit = run(&mut driver, &input, 4, true);
    assert_eq!(input.stats(&first_exit).global.micros, 0);
    assert_eq!(input.base().open()[0].processes.len(), 2);
    assert!(first_exit.live.contains_key(&id));
    assert_eq!(first_exit.committed.new_originals, 0);

    let end = utc(12, 1, 0);
    process.exit(LAST, end);
    process.utc.set(utc(12, 1, 1));
    let recovered = run(&mut driver, &input, 5, true);
    let observations: usize = recovered
        .committed
        .sources
        .iter()
        .map(|source| source.new_observations)
        .sum();
    let stats = input.stats(&recovered);
    let [stored] = stats.view.archived.as_slice() else {
        panic!("expected one archived session")
    };
    let first = stored.row.values.start.as_ref().unwrap();
    let last = stored.row.values.end.as_ref().unwrap();
    let first_civil = first.local.unwrap().time;
    let last_civil = clock::civil_clock(last.utc_micros.unwrap() + 10 * 3600 * SECOND)
        .unwrap()
        .time;
    let expected_date = timing::days::LocalDate {
        year: 2032,
        month: 1,
        day: 2,
    };
    let day = stats.dates.global.days[&expected_date].micros;
    assert_eq!(
        (
            first_civil.hour,
            first_civil.minute,
            last_civil.hour,
            last_civil.minute
        ),
        (20, 0, 22, 1)
    );
    assert_eq!(
        (first.utc_micros, last.utc_micros),
        (Some(start), Some(end))
    );
    assert!(last.source == TimeSource::Recovered);
    assert_eq!(observations, 0);
    assert_eq!(
        (
            recovered.committed.new_originals,
            recovered.committed.recovered,
            recovered.committed.suggestions
        ),
        (1, 1, 0)
    );
    assert!(stats.view.open.is_empty());
    assert_eq!(
        (stats.global.micros, stats.apps[&APP].micros, day),
        (7260 * SECOND, 7260 * SECOND, 7260 * SECOND)
    );
    assert_eq!(stored.row.id, id);
    let unchanged = input.base().cursor() == &cursor;
    assert!(unchanged);
    println!(
        "M5F-R02 recovered observations={observations} new_archived={} archived={} opens={} suggestions={} global_s={} app_s={} day_s={} cursor_unchanged={}",
        recovered.committed.new_originals,
        stats.view.archived.len(),
        stats.view.open.len(),
        recovered.committed.suggestions,
        stats.global.micros / SECOND,
        stats.apps[&APP].micros / SECOND,
        day / SECOND,
        u8::from(unchanged)
    );
    driver.release();
    drop(driver);
    let mut reopened = Recovery::new(&process, &events, BOOT, 8).unwrap();
    let mut replays = 0;
    let mut new = 0;
    let mut reopened_view = stats;
    for request in 6..=8 {
        let replay = run(&mut reopened, &input, request, true);
        new += replay.committed.new_originals;
        assert_eq!(
            replay.committed.committed_version,
            recovered.committed.committed_version
        );
        reopened_view = input.stats(&replay);
        assert_eq!(reopened_view.view.archived.len(), 1);
        assert_eq!(reopened_view.view.archived[0].row.id, id);
        assert!(reopened_view.view.open.is_empty());
        assert_eq!(input.base().cursor(), &cursor);
        assert_eq!(reopened_view.global.micros, 7260 * SECOND);
        replays += 1;
    }
    assert_eq!(new, 0);
    println!(
        "M5F-R02 reopened archived={} opens={} replays={replays} new_archived={new} global_s={} cursor_unchanged={}",
        reopened_view.view.archived.len(),
        reopened_view.view.open.len(),
        reopened_view.global.micros / SECOND,
        u8::from(input.base().cursor() == &cursor)
    );
    assert_eq!(input.logs.sandbox.snapshot()?, frozen);
    input.logs.cleanup()
}

#[test]
fn recovery_process_worker() -> io::Result<()> {
    recovery_child::worker()
}

#[test]
fn m5f_02_native_two_instances_survive_writer_exit() -> io::Result<()> {
    use recovery_child::{Controlled, equivalent_micros, native_times};

    let input = Inputs::new()?;
    let mut writer = Controlled::ready(&input.logs.sandbox, "writer")?;
    let mut driver = Recovery::new(process::Windows, events::windows::Windows, BOOT, 8).unwrap();
    run(&mut driver, &input, 1, false);
    let mut first = Controlled::ready(&input.logs.sandbox, "game")?;
    let mut last = Controlled::ready(&input.logs.sandbox, "game")?;
    let clock = || process::Windows.now().unwrap().utc().unwrap();
    let add_utc = (clock().div_euclid(SECOND) + 1) * SECOND;
    let deadline = Instant::now() + recovery_child::TIMEOUT;
    while clock() < add_utc {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(15));
    }
    let local = timing::clock::civil_clock(add_utc + 10 * 3600 * SECOND)
        .unwrap()
        .time;
    for pid in [first.pid(), last.pid()] {
        writer.command(&format!(
            "ADD [{:04}-{:02}-{:02} {:02}:{:02}:{:02}] AppID 81000101 adding PID {pid}",
            local.year, local.month, local.day, local.hour, local.minute, local.second
        ))?;
        writer.expect("WRITTEN")?;
    }
    let first_creation = equivalent_micros(native_times(first.handle())?.0);
    let last_creation = equivalent_micros(native_times(last.handle())?.0);
    let opened = run(&mut driver, &input, 2, false);
    assert_eq!(
        opened.committed.sources.map(|part| part.new_observations),
        [0, 2]
    );
    let open = input.base();
    let [session] = open.open() else {
        panic!("one native session")
    };
    assert_eq!(session.processes.len(), 2);
    for (process, creation) in &session.processes {
        let expected = if process.pid == first.pid() {
            first_creation
        } else {
            assert_eq!(process.pid, last.pid());
            last_creation
        };
        assert_eq!(*creation, Some(expected));
    }
    let cursor = open.cursor().clone();
    let frozen = input.logs.sandbox.snapshot()?;
    writer.command("EXIT 0")?;
    assert!(writer.wait()?.success());
    first.command("EXIT 0")?;
    assert!(first.wait()?.success());
    let interim = run(&mut driver, &input, 3, true);
    assert_eq!(interim.committed.new_originals, 0);
    assert!(interim.live.contains_key(&session.id));
    last.command("EXIT 0")?;
    assert!(last.wait()?.success());
    let exact = equivalent_micros(native_times(last.handle())?.1);
    let recovery = run(&mut driver, &input, 4, true);
    assert_eq!(recovery.committed.recovered, 1);
    assert_eq!(
        recovery.committed.sources.map(|part| part.new_observations),
        [0, 0]
    );
    let stats = input.stats(&recovery);
    assert!(stats.view.open.is_empty());
    let [archived] = stats.view.archived.as_slice() else {
        panic!("native recovery archive")
    };
    assert_eq!(archived.row.id, session.id);
    assert_eq!(
        archived.row.values.end.as_ref().unwrap().utc_micros,
        Some(exact)
    );
    assert_eq!(stats.global.micros, exact - add_utc);
    assert_eq!(input.base().cursor(), &cursor);
    assert_eq!(input.logs.sandbox.snapshot()?, frozen);
    driver.release();
    drop((first, last, writer, driver));
    println!(
        "M5F-02 native validated creations=2 last_exit_matches=1 active_after_first_exit=1 cursor_changes=0"
    );
    input.logs.cleanup()
}

#[test]
fn m5f_03_application_events_before_and_after_v0() -> io::Result<()> {
    use events::Kind::{ApplicationError, ErrorReport};
    use schema::history::SuggestionStatus;
    let end = utc(12, 0, 0);
    for early in [true, false] {
        let input = Inputs::new()?;
        let process = Processes::default();
        let events = Events::default();
        let mut driver = Recovery::new(&process, &events, BOOT, 8).unwrap();
        start(&mut driver, &input, &process, 20, 0, &[FIRST])?;
        let creation = (&process).times(&FIRST).unwrap().creation;
        let correct = record(ApplicationError, 53, end, Some((FIRST, creation)));
        events.records.borrow_mut().extend([
            record(ErrorReport, 51, end, Some((FIRST, creation))),
            record(
                ApplicationError,
                52,
                end,
                Some((FIRST, FileTime(creation.0 + 1))),
            ),
        ]);
        if early {
            events.records.borrow_mut().push(correct);
        }
        process.exit(FIRST, end);
        process.utc.set(end + SECOND);
        input.logs.sandbox.append(
            C,
            (stop(22, 0, 81_000_101, FIRST) + &remove(22, 0, 81_000_101)).as_bytes(),
        )?;
        let committed = run(&mut driver, &input, 3, false);
        let stats = input.stats(&committed);
        let row = &stats.view.archived[0].row;
        assert_eq!(row.revision, 0);
        assert_eq!(stats.global.micros, 7200 * SECOND);
        assert!(row.values.end.as_ref().unwrap().source == TimeSource::Observed);
        assert!(row.values.start.as_ref().unwrap().source == TimeSource::Observed);
        assert!(
            row.values.end_reason
                == if early {
                    EndReason::ProcessCrash
                } else {
                    EndReason::Unknown
                }
        );
        assert!(
            row.values.reason_confidence
                == if early {
                    Confidence::Confirmed
                } else {
                    Confidence::Unknown
                }
        );
        if !early {
            events.records.borrow_mut().push(correct);
        }
        let cursor = input.base().cursor().clone();
        for id in [4, 5] {
            let res = driver
                .sync(
                    &input.options(id),
                    &timing_store::context(),
                    &Run {
                        trigger: Trigger::Requested,
                        tracker_interrupted: false,
                        previous_boot: None,
                        scope: &Scope::default(),
                    },
                    || false,
                )
                .unwrap();
            assert_eq!(res.committed.suggestions, usize::from(!early && id == 4));
            assert_eq!(input.stats(&res).global.micros, 7200 * SECOND);
            assert_eq!(input.base().cursor(), &cursor);
        }
        let mut db = Store::open_read_only(&input.local).unwrap();
        let page = db.suggestions_after(row.id, None, 8).unwrap();
        assert_eq!(page.entries.len(), usize::from(!early));
        assert_eq!(page.current_revision, 0);
        if let Some(suggestion) = page.entries.first() {
            assert_eq!(suggestion.status, SuggestionStatus::Pending);
            assert!(suggestion.candidate.end_reason == EndReason::ProcessCrash);
            assert!(suggestion.candidate.end == row.values.end);
        }
        input.logs.cleanup()?;
    }
    println!(
        "M5F-03 observed_end=2 formal_each_s=7200 early_crash_v0=1 late_pending=1 duplicate_suggestions=0"
    );
    Ok(())
}

#[test]
fn m5f_04_missing_sides_reboots_and_unavailable_evidence() -> io::Result<()> {
    let boot_at = date_utc(2, 23, 0, 0);
    let next = BootId(90);
    for scenario in [3, 6, 12] {
        let input = Inputs::new()?;
        let process = Processes::default();
        let events = Events::default();
        let mut old = Recovery::new(&process, &events, BOOT, 8).unwrap();
        start(&mut old, &input, &process, 20, 0, &[FIRST])?;
        let lower = if scenario == 3 {
            utc(13, 42, 0)
        } else {
            utc(12, 0, 0)
        };
        process.utc.set(lower);
        run(&mut old, &input, 3, false);
        old.release();
        let original = input.base().open()[0].id;
        let old_anchor = events::BootAnchor {
            id: BOOT,
            recorded_utc: utc(8, 0, 0),
        };
        events
            .records
            .borrow_mut()
            .push(record(events::Kind::Boot, next.0, boot_at, None));
        if scenario == 3 {
            let mut unexpected =
                record(events::Kind::UnexpectedShutdown, 91, boot_at + SECOND, None);
            unexpected.occurred_utc = Some(utc(13, 46, 0));
            events.records.borrow_mut().extend([
                unexpected,
                record(events::Kind::UncleanBoot, 92, boot_at + SECOND, None),
            ]);
        } else if scenario == 12 {
            events.records.borrow_mut().extend([
                record(events::Kind::ShutdownRequested, 85, lower + SECOND, None),
                record(events::Kind::ShutdownStarted, 86, lower + 2 * SECOND, None),
            ]);
        }
        let mut driver = Recovery::new(&process, &events, next, 8).unwrap();
        process.utc.set(boot_at + 3 * SECOND);
        let scope = Scope {
            prior_shutdown: Some(events::Query {
                purpose: events::Purpose::PriorShutdown,
                window: events::Window::new(lower, lower + 30 * SECOND).unwrap(),
                boot: BOOT,
            }),
            following_boot: Some(events::Query {
                purpose: events::Purpose::FollowingBoot,
                window: events::Window::new(boot_at, boot_at + 4 * SECOND).unwrap(),
                boot: next,
            }),
            application: None,
        };
        if scenario == 6 {
            input.logs.sandbox.append(
                C,
                b"[2032-01-03 09:00:01] AppID 81000101 adding PID 4102\r\n",
            )?;
        }
        let run = Run {
            trigger: Trigger::BootBoundary,
            tracker_interrupted: scenario == 6,
            previous_boot: Some(old_anchor),
            scope: &scope,
        };
        let checked = driver
            .sync(&input.options(4), &timing_store::context(), &run, || false)
            .unwrap();
        let stats = input.stats(&checked);
        assert_eq!(stats.view.archived.len(), 1);
        assert_eq!(stats.view.open.len(), usize::from(scenario == 6));
        assert_eq!(stats.view.archived[0].row.id, original);
        let stored = &stats.view.archived[0].row.values;
        assert!(stored.completeness == Completeness::MissingEnd && stored.end.is_none());
        assert_eq!(
            stored.last_reliable.as_ref().unwrap().utc_micros,
            Some(lower)
        );
        assert!(
            stored.end_reason
                == match scenario {
                    3 => EndReason::SystemInterrupted,
                    12 => EndReason::SystemShutdown,
                    _ => EndReason::Unknown,
                }
        );
        assert_eq!(stats.global.micros, 0);
        if scenario == 6 {
            assert_ne!(stats.view.open[0].row.id, original);
        }
        let replay = driver
            .sync(&input.options(5), &timing_store::context(), &run, || false)
            .unwrap();
        assert_eq!(replay.committed.new_originals, 0);
        assert_eq!(input.stats(&replay).view.archived.len(), 1);
        input.logs.cleanup()?;
    }

    let orphan = Inputs::new()?;
    let process = Processes::default();
    let events = Events::default();
    process.utc.set(utc(12, 0, 1));
    orphan.logs.sandbox.append(
        C,
        (stop(22, 0, 81_000_101, FIRST) + &remove(22, 0, 81_000_101)).as_bytes(),
    )?;
    let mut driver = Recovery::new(&process, &events, BOOT, 8).unwrap();
    let recovered = run(&mut driver, &orphan, 1, false);
    let stats = orphan.stats(&recovered);
    assert_eq!(stats.view.archived.len(), 1);
    assert!(stats.view.archived[0].row.values.completeness == Completeness::MissingStart);
    assert_eq!(stats.global.micros, 0);
    orphan.logs.cleanup()?;

    for world_end in [utc(11, 0, 0), utc(13, 0, 0)] {
        let input = Inputs::new()?;
        let process = Processes::default();
        let events = Events::default();
        let mut driver = Recovery::new(&process, &events, BOOT, 8).unwrap();
        start(&mut driver, &input, &process, 20, 0, &[FIRST])?;
        process.utc.set(utc(10, 30, 0));
        run(&mut driver, &input, 3, false);
        let recorded = input.base();
        process.exit(FIRST, world_end);
        process.utc.set(utc(13, 30, 0));
        process.inaccessible.set(Some(Issue::AccessDenied));
        events.issue.set(Some(events::Issue::AccessDenied));
        let scope = Scope {
            application: Some(events::Query {
                purpose: events::Purpose::Application,
                window: events::Window::new(utc(12, 0, 0), utc(14, 0, 0)).unwrap(),
                boot: BOOT,
            }),
            ..Scope::default()
        };
        let blocked = driver
            .sync(
                &input.options(4),
                &timing_store::context(),
                &Run {
                    trigger: Trigger::Requested,
                    tracker_interrupted: false,
                    previous_boot: None,
                    scope: &scope,
                },
                || false,
            )
            .unwrap();
        let [open] = recorded.open() else {
            panic!("one pending scene")
        };
        let pending = &blocked.pending[&open.id];
        assert_eq!(pending.process, Some(Unavailable::AccessDenied));
        assert_eq!(pending.events, Some(Unavailable::AccessDenied));
        assert!(blocked.live.is_empty());
        assert_eq!(blocked.committed.new_originals, 0);
        assert_eq!(input.base().cursor(), recorded.cursor());
        assert_eq!(input.base().data_version(), recorded.data_version());
        assert!(input.base().open()[0].last_reliable == open.last_reliable);
        driver.release();
        let mut restart = Recovery::new(&process, &events, BOOT, 8).unwrap();
        process.inaccessible.set(None);
        process.create(FIRST, utc(13, 5, 0));
        process.exit(FIRST, utc(13, 10, 0));
        let reused = run(&mut restart, &input, 5, false);
        assert_eq!(
            reused.pending[&open.id].process,
            Some(Unavailable::NotChecked)
        );
        assert_eq!(input.stats(&reused).global.micros, 0);
        assert_eq!(input.base().data_version(), recorded.data_version());
        input.logs.cleanup()?;
    }
    println!(
        "M5F-04 missing_start=1 missing_end=3, retained_bounds=3, uncertain_end_worlds=2 hidden, reused_pids_accepted=0"
    );
    Ok(())
}

#[test]
fn late_stop_and_remove_keep_one_archive_and_unblock_following_sessions() -> io::Result<()> {
    let stop_line = stop(21, 0, 81_000_101, FIRST);
    let remove_line = remove(21, 0, 81_000_101);
    for split in [false, true] {
        let input = Inputs::new()?;
        let process = Processes::default();
        let events = Events::default();
        let mut driver = Recovery::new(&process, &events, BOOT, 8).unwrap();
        start(&mut driver, &input, &process, 20, 0, &[FIRST])?;
        process.exit(FIRST, utc(11, 0, 0) + 34_858);
        process.utc.set(utc(11, 5, 0));
        let retired = run(&mut driver, &input, 3, false);
        let original = input.stats(&retired);
        assert_eq!(original.view.archived.len(), 1);
        assert_eq!(original.global.micros, 3600 * SECOND + 34_858);
        let version = input.base().data_version();
        input.logs.sandbox.append(C, stop_line.as_bytes())?;
        if split {
            let single = run(&mut driver, &input, 4, false);
            assert_eq!(
                single.committed.sources[1].committed_offset,
                Some(stop_line.len() as u64)
            );
            assert_eq!(input.base().data_version(), version);
            run(&mut driver, &input, 5, false);
        }
        input.logs.sandbox.append(C, remove_line.as_bytes())?;
        let end = run(&mut driver, &input, 6, false);
        let offset = stop_line.len() + remove_line.len();
        assert_eq!(
            end.committed.sources[1].committed_offset,
            Some(offset as u64)
        );
        assert_eq!(
            (end.committed.new_originals, end.committed.suggestions),
            (0, 0)
        );
        assert_eq!(input.base().data_version(), version);
        assert_eq!(input.stats(&end).global.micros, original.global.micros);
        let next = add(21, 1, 81_000_102, LAST)
            + &stop(21, 2, 81_000_102, LAST)
            + &remove(21, 2, 81_000_102);
        input.logs.sandbox.append(C, next.as_bytes())?;
        let result = run(&mut driver, &input, 7, false);
        assert_eq!(
            result.committed.sources[1].committed_offset,
            Some((offset + next.len()) as u64)
        );
        assert_eq!(result.committed.new_originals, 1);
        let mut reopened = Recovery::new(&process, &events, BOOT, 8).unwrap();
        let replay = run(&mut reopened, &input, 8, false);
        let stats = input.stats(&replay);
        assert_eq!(replay.committed.new_originals, 0);
        assert_eq!(stats.view.archived.len(), 2);
        assert_eq!(stats.apps[&APP].micros, original.global.micros);
        assert_eq!(stats.global.micros, original.global.micros + 60 * SECOND);
        input.logs.cleanup()?;
    }
    Ok(())
}

#[test]
fn late_pair_at_batch_limit_retries_without_losing_the_verified_stop() -> io::Result<()> {
    let input = Inputs::new()?;
    let process = Processes::default();
    let events = Events::default();
    let mut driver = Recovery::new(&process, &events, BOOT, 8).unwrap();
    start(&mut driver, &input, &process, 20, 0, &[FIRST])?;
    process.exit(FIRST, utc(11, 0, 0));
    process.utc.set(utc(11, 30, 0));
    run(&mut driver, &input, 3, false);
    let stop_line = stop(21, 0, 81_000_101, FIRST);
    let mut tail = stop_line.clone() + &remove(21, 0, 81_000_101);
    for minute in 1..=12 {
        let app = 81_000_101 + u32::from(minute);
        tail += &add(21, minute, app, LAST);
        tail += &stop(21, minute + 1, app, LAST);
        tail += &remove(21, minute + 1, app);
    }
    input.logs.sandbox.append(C, tail.as_bytes())?;
    let scene = Run {
        trigger: Trigger::Healthy,
        tracker_interrupted: false,
        previous_boot: None,
        scope: &Scope::default(),
    };
    let mut options = input.options(4);
    options.limits = ReadLimits::new(1024, 1024, 1).unwrap();
    options.max_batches = NonZeroU16::MIN;
    let first = driver
        .sync(&options, &timing_store::context(), &scene, || false)
        .unwrap();
    assert!(first.committed.more_batches);
    assert_eq!(
        first.committed.sources[1].committed_offset,
        Some(stop_line.len() as u64)
    );
    let checkpoint = input.base();
    let mut cold = Recovery::new(&process, &events, BOOT, 8).unwrap();
    let unproven = cold.sync(&input.options(5), &timing_store::context(), &scene, || {
        false
    });
    assert!(matches!(unproven, Err(ref error) if matches!(
        error.reason, timing::pipeline::SyncIssue::Plan(timing::commit::PlanIssue::PossibleLateEvidence)
    )));
    assert_eq!(input.base().cursor(), checkpoint.cursor());

    // Abort after the matching Remove but before its batch can commit.
    let seen = Cell::new(0);
    let context = timing_store::context();
    let evidence = context.time_evidence;
    let tracked = timing::commit::Context {
        time_evidence: |event: &collection::log_events::Observation| {
            seen.set(seen.get() + 1);
            evidence(event)
        },
        rules: context.rules,
        archive_utc: context.archive_utc,
    };
    let cancelled = driver.sync_resident(&input.options(6), &tracked, &scene, || seen.get() > 0);
    assert!(matches!(cancelled, Err(ref error) if matches!(
        error.reason, timing::pipeline::SyncIssue::Store(StoreIssue::Cancelled)
    )));
    assert_eq!(seen.get(), 1);
    assert_eq!(input.base().cursor(), checkpoint.cursor());
    let retry = run(&mut driver, &input, 7, false);
    assert_eq!(
        retry.committed.sources[1].committed_offset,
        Some(tail.len() as u64)
    );
    assert_eq!(
        (retry.committed.new_originals, retry.committed.suggestions),
        (12, 0)
    );
    let stats = input.stats(&retry);
    assert_eq!(stats.view.archived.len(), 13);
    assert_eq!(stats.global.micros, (3600 + 12 * 60) * SECOND);
    input.logs.cleanup()
}

#[test]
fn late_remove_requires_an_adjacent_verified_stop() -> io::Result<()> {
    let pair_end = remove(21, 0, 81_000_101);
    let stop_line = stop(21, 0, 81_000_101, FIRST);
    for tail in [
        pair_end.clone(),
        stop_line.clone() + &remove(21, 1, 81_000_101),
        stop_line.clone() + "unrelated\r\n" + &pair_end,
        stop_line.clone() + &pair_end + &pair_end,
        stop(21, 0, 81_000_101, LAST) + &pair_end,
        stop(21, 1, 81_000_101, FIRST) + &remove(21, 1, 81_000_101),
    ] {
        let input = Inputs::new()?;
        let process = Processes::default();
        let events = Events::default();
        let mut driver = Recovery::new(&process, &events, BOOT, 8).unwrap();
        start(&mut driver, &input, &process, 20, 0, &[FIRST])?;
        process.exit(FIRST, utc(11, 0, 0));
        process.utc.set(utc(11, 2, 0));
        run(&mut driver, &input, 3, false);
        let before = input.base();
        input.logs.sandbox.append(C, tail.as_bytes())?;
        let result = driver.sync(
            &input.options(4),
            &timing_store::context(),
            &Run {
                trigger: Trigger::Healthy,
                tracker_interrupted: false,
                previous_boot: None,
                scope: &Scope::default(),
            },
            || false,
        );
        assert!(matches!(result, Err(ref error) if matches!(
            error.reason, timing::pipeline::SyncIssue::Plan(timing::commit::PlanIssue::PossibleLateEvidence)
        )));
        assert_eq!(input.base().cursor(), before.cursor());
        assert_eq!(input.base().data_version(), before.data_version());
        input.logs.cleanup()?;
    }
    Ok(())
}

#[test]
fn m5f_05_late_signal_preserves_manual_revision_and_parallel_union() -> io::Result<()> {
    use schema::history::{Decision, DecisionEdit, RevisionChange, RevisionEdit, SuggestionStatus};
    let input = Inputs::new()?;
    let process = Processes::default();
    let events = Events::default();
    let mut driver = Recovery::new(&process, &events, BOOT, 8).unwrap();
    start(&mut driver, &input, &process, 20, 0, &[FIRST])?;
    process.inaccessible.set(Some(Issue::ReadFailed));
    process.utc.set(utc(12, 0, 1));
    input
        .logs
        .sandbox
        .append(C, remove(22, 0, 81_000_101).as_bytes())?;
    let initial = run(&mut driver, &input, 3, true);
    let v0 = input.stats(&initial);
    let id = v0.view.archived[0].row.id;
    let mut v1 = v0.view.archived[0].row.values.clone();
    let mut manual = v1.end.clone().unwrap();
    manual.utc_micros = Some(utc(12, 10, 0));
    manual.local.as_mut().unwrap().time.minute = 10;
    manual.source = TimeSource::UserConfirmed;
    v1.end = Some(manual);
    process.exit(FIRST, utc(12, 8, 0));
    process.utc.set(utc(12, 8, 1));
    let mut db = Store::open_write(&input.local).unwrap();
    let edited = db
        .append_revision(RevisionEdit {
            request: [80; 16],
            session: id,
            expected_revision: 0,
            change: RevisionChange::Replace(&v1),
            reason: None,
        })
        .unwrap();
    assert_eq!(edited.revision, 1);
    drop(db);
    process.inaccessible.set(None);
    process.utc.set(utc(12, 15, 1));
    let next = add(22, 5, 81_000_102, LAST)
        + &stop(22, 8, 81_000_101, FIRST)
        + &remove(22, 8, 81_000_101)
        + &stop(22, 15, 81_000_102, LAST)
        + &remove(22, 15, 81_000_102);
    input.logs.sandbox.append(C, next.as_bytes())?;
    let old_cursor = input.base().cursor().clone();
    let mut reopened = Recovery::new(&process, &events, BOOT, 8).unwrap();
    let ambiguous = reopened.sync(
        &input.options(4),
        &timing_store::context(),
        &Run {
            trigger: Trigger::Healthy,
            tracker_interrupted: false,
            previous_boot: None,
            scope: &Scope::default(),
        },
        || false,
    );
    assert!(matches!(ambiguous, Err(ref error) if matches!(
        error.reason, timing::pipeline::SyncIssue::Plan(timing::commit::PlanIssue::PossibleLateEvidence)
    )));
    assert_eq!(input.base().cursor(), &old_cursor);
    let late = run(&mut driver, &input, 5, false);
    assert_eq!(
        (late.committed.new_originals, late.committed.suggestions),
        (1, 1)
    );
    let pending = input.stats(&late);
    assert_eq!(
        (
            pending.apps[&APP].micros,
            pending.global.micros,
            pending.repeated_micros
        ),
        (7800 * SECOND, 8100 * SECOND, 300 * SECOND)
    );
    assert_eq!(
        pending.apps[&AppIdentity::Steam(81_000_102)].micros,
        600 * SECOND
    );
    let mut db = Store::open_write(&input.local).unwrap();
    let page = db.suggestions_after(id, None, 8).unwrap();
    assert_eq!(page.current_revision, 1);
    let [proposal] = page.entries.as_slice() else {
        panic!("one late suggestion")
    };
    assert_eq!(proposal.status, SuggestionStatus::Pending);
    assert_eq!(
        proposal.candidate.end.as_ref().unwrap().utc_micros,
        Some(utc(12, 8, 0))
    );
    let accepted = db
        .decide_suggestion(DecisionEdit {
            request: [81; 16],
            suggestion: proposal.id,
            expected_revision: 1,
            action: Decision::Accept,
        })
        .unwrap();
    assert_eq!(accepted.revision, Some(2));
    drop(db);
    let replay = run(&mut reopened, &input, 6, false);
    let accepted = input.stats(&replay);
    assert_eq!(
        (replay.committed.new_originals, replay.committed.suggestions),
        (0, 0)
    );
    assert_eq!(
        (
            accepted.apps[&APP].micros,
            accepted.global.micros,
            accepted.repeated_micros
        ),
        (7680 * SECOND, 8100 * SECOND, 180 * SECOND)
    );
    println!(
        "M5F-05 pending_a_s={} accepted_a_s={} union_s={} new_suggestions={}",
        pending.apps[&APP].micros / SECOND,
        accepted.apps[&APP].micros / SECOND,
        accepted.global.micros / SECOND,
        late.committed.suggestions
    );
    input.logs.cleanup()?;

    let ambiguous = Inputs::new()?;
    let mut cold = Recovery::new(&process, &events, BOOT, 8).unwrap();
    let history = add(20, 0, 81_000_101, FIRST)
        + &remove(20, 30, 81_000_101)
        + &add(21, 0, 81_000_101, FIRST)
        + &remove(21, 30, 81_000_101);
    ambiguous.logs.sandbox.append(C, history.as_bytes())?;
    let initial = run(&mut cold, &ambiguous, 1, false);
    assert_eq!(ambiguous.stats(&initial).view.archived.len(), 2);
    let cursor = ambiguous.base().cursor().clone();
    ambiguous
        .logs
        .sandbox
        .append(C, stop(22, 8, 81_000_101, FIRST).as_bytes())?;
    let rejected = cold.sync(
        &ambiguous.options(2),
        &timing_store::context(),
        &Run {
            trigger: Trigger::Healthy,
            tracker_interrupted: false,
            previous_boot: None,
            scope: &Scope::default(),
        },
        || false,
    );
    assert!(matches!(rejected, Err(ref error) if matches!(
        error.reason, timing::pipeline::SyncIssue::Plan(timing::commit::PlanIssue::PossibleLateEvidence)
    )));
    assert_eq!(ambiguous.base().cursor(), &cursor);
    let still_two = ambiguous.stats(&initial);
    let mut readonly = Store::open_read_only(&ambiguous.local).unwrap();
    for row in &still_two.view.archived {
        assert!(
            readonly
                .suggestions_after(row.row.id, None, 8)
                .unwrap()
                .entries
                .is_empty()
        );
    }
    assert_eq!(still_two.view.archived.len(), 2);
    ambiguous.logs.cleanup()
}

#[test]
fn m5f_06_provisional_conflict_and_sleep_day_allocation() -> io::Result<()> {
    let input = Inputs::new()?;
    let process = Processes::default();
    let events = Events::default();
    let mut driver = Recovery::new(&process, &events, BOOT, 8).unwrap();
    start(&mut driver, &input, &process, 20, 0, &[FIRST, LAST])?;
    process.exit(FIRST, utc(11, 0, 0));
    process.utc.set(utc(11, 5, 0));
    let checked = run(&mut driver, &input, 3, false);
    let stats = input.stats(&checked);
    let OpenValue::Provisional(span) = stats.view.open[0].time else {
        panic!("fresh liveness")
    };
    assert_eq!(span.end - span.start, 3900 * SECOND);
    assert_eq!(stats.global.micros, 0);
    process.inaccessible.set(Some(Issue::AccessDenied));
    process.utc.set(utc(11, 6, 0));
    let lost = input.stats(&run(&mut driver, &input, 4, false));
    assert!(matches!(lost.view.open[0].time, OpenValue::Pending));
    assert_eq!(
        lost.view.open[0]
            .row
            .last_reliable
            .as_ref()
            .unwrap()
            .utc_micros,
        Some(utc(11, 5, 0))
    );
    process.inaccessible.set(None);
    process.utc.set(utc(11, 10, 0));
    run(&mut driver, &input, 5, false);
    input
        .logs
        .sandbox
        .append(C, remove(21, 0, 81_000_101).as_bytes())?;
    let conflict = run(&mut driver, &input, 6, false);
    let stats = input.stats(&conflict);
    assert_eq!(conflict.committed.conflicts, 1);
    assert!(stats.view.archived[0].row.values.completeness == Completeness::Conflict);
    assert_eq!(stats.global.micros, 0);
    input.logs.cleanup()?;

    let sleeping = Inputs::new()?;
    let mut resumed = Recovery::new(&process, &events, BOOT, 8).unwrap();
    start(&mut resumed, &sleeping, &process, 21, 30, &[FIRST])?;
    process.utc.set(utc(12, 0, 0));
    run(&mut resumed, &sleeping, 3, false);
    process.utc.set(utc(17, 0, 0));
    for request in 4..=5 {
        let awake = run(&mut resumed, &sleeping, request, false);
        assert_eq!(awake.committed.new_originals, 0);
        assert_eq!(sleeping.base().open().len(), 1);
    }
    process.exit(FIRST, utc(18, 30, 0));
    process.utc.set(utc(18, 30, 1));
    sleeping.logs.sandbox.append(C, b"[2032-01-03 04:30:00] AppID 81000101 no longer tracking PID 4101\r\n[2032-01-03 04:30:00] Remove 81000101 from running list\r\n")?;
    let closed = sleeping.stats(&run(&mut resumed, &sleeping, 6, false));
    assert_eq!(closed.view.archived.len(), 1);
    let days: Vec<_> = closed
        .dates
        .global
        .days
        .values()
        .map(|day| day.micros / SECOND)
        .collect();
    assert_eq!(days, [9000, 16200]);
    assert_eq!(closed.global.micros, 25200 * SECOND);
    println!(
        "M5F-06 provisional_s={} cleared=1 formal_conflict_s={} sleep_s={} first_day_s={} second_day_s={}",
        (span.end - span.start) / SECOND,
        stats.global.micros / SECOND,
        closed.global.micros / SECOND,
        days[0],
        days[1]
    );
    sleeping.logs.cleanup()
}

#[test]
fn m5f_07_budget_tail_rotation_cancel_and_query_retry() -> io::Result<()> {
    use collection::dual_logs::ReadStatus;
    use timing::pipeline::{QueryIssue, SyncIssue};
    let mut input = Inputs::new()?;
    let process = Processes::default();
    let events = Events::default();
    let mut driver = Recovery::new(&process, &events, BOOT, 8).unwrap();
    let begin = utc(10, 0, 0);
    process.utc.set(begin - 2 * SECOND);
    run(&mut driver, &input, 1, false);
    process.create(FIRST, begin - SECOND);
    process.utc.set(begin + SECOND);
    input
        .logs
        .sandbox
        .append(C, add(20, 0, 81_000_101, FIRST).as_bytes())?;
    run(&mut driver, &input, 2, false);
    let terminal = stop(21, 0, 81_000_101, FIRST);
    let (part, tail) = terminal.as_bytes().split_at(30);
    input.logs.sandbox.append(C, part)?;
    process.exit(FIRST, utc(11, 0, 0));
    process.utc.set(utc(11, 0, 1));
    let half = run(&mut driver, &input, 3, true);
    assert_eq!(half.committed.new_originals, 0);
    assert_eq!(
        half.committed.sources[1].last.unwrap().status,
        ReadStatus::WaitingForLineEnd
    );
    let scene = input.base();
    assert_eq!(scene.open().len(), 1);
    let id = scene.open()[0].id;
    assert_eq!(half.pending[&id].logs, Some(Unavailable::Incomplete));
    input.logs.sandbox.append(C, tail)?;
    input
        .logs
        .sandbox
        .rename(P, "Steam Root/logs/synthetic-prior.saved")?;
    input.logs.sandbox.rename(C, P)?;
    input
        .logs
        .sandbox
        .write(C, remove(21, 0, 81_000_101).as_bytes())?;
    let frozen = input.logs.sandbox.snapshot()?;
    let run_opts = Run {
        trigger: Trigger::Healthy,
        tracker_interrupted: true,
        previous_boot: None,
        scope: &Scope::default(),
    };
    let mut budget = input.options(4);
    budget.max_batches = NonZeroU16::new(1).unwrap();
    budget.limits = ReadLimits::new(64, 1024, 1).unwrap();
    let paused = driver
        .sync(&budget, &timing_store::context(), &run_opts, || false)
        .unwrap();
    assert!(paused.committed.more_batches);
    assert_eq!(paused.committed.new_originals, 0);
    let safe = input.base();
    assert_eq!(safe.open().len(), 1);
    let aborted = driver.sync(
        &input.options(5),
        &timing_store::context(),
        &run_opts,
        || true,
    );
    assert!(
        matches!(aborted, Err(error) if matches!(error.reason, SyncIssue::Store(StoreIssue::Cancelled)))
    );
    assert_eq!(input.base().cursor(), safe.cursor());
    let mut reopened = Recovery::new(&process, &events, BOOT, 8).unwrap();
    let invalid = Query {
        cutoff_utc: utc(11, 1, 0),
        filters: &Filters::default(),
        calendar: &Calendar::default(),
        live: &BTreeMap::new(),
        page_size: 0,
    };
    let finished = reopened
        .sync_and_query(
            &input.options(6),
            &timing_store::context(),
            &run_opts,
            &invalid,
            || false,
        )
        .unwrap();
    assert_eq!(finished.committed.new_originals, 1);
    assert!(matches!(
        finished.statistics,
        Err(QueryIssue::Store(StoreIssue::InvalidInput))
    ));
    let confirmed = input.base();
    let current = timing::pipeline::query(
        &input.local,
        finished.committed.coverage,
        &Query {
            page_size: 16,
            ..invalid
        },
    )
    .unwrap();
    assert_eq!(current.view.archived.len(), 1);
    assert_eq!(current.view.archived[0].row.id, id);
    assert_eq!(current.global.micros, 3600 * SECOND);
    assert_eq!(input.base().cursor(), confirmed.cursor());
    assert_eq!(input.base().data_version(), confirmed.data_version());
    let again = run(&mut reopened, &input, 7, false);
    assert_eq!(again.committed.new_originals, 0);
    assert_eq!(input.logs.sandbox.snapshot()?, frozen);
    println!(
        "M5F-07 incomplete_writes=0 more_batches=1 cancelled=1 query_retry_archived={} current_s={}",
        current.view.archived.len(),
        current.global.micros / SECOND
    );
    input.logs.cleanup()
}

#[test]
fn m5f_08_explicit_root_and_release_cli_are_isolated() -> io::Result<()> {
    use collection::pipeline::CollectionIssue;
    use std::process::Command;
    use timing::pipeline::SyncIssue;
    let input = Inputs::new()?;
    let process = Processes::default();
    let events = Events::default();
    process.utc.set(utc(10, 0, 0));
    let mut driver = Recovery::new(&process, &events, BOOT, 8).unwrap();
    let marked = Fixture::new(Scenario::G01Marked)?;
    let marker = marked.marker.as_ref().unwrap();
    let guarded = marked.sandbox.snapshot()?;
    let baseline = input.base();
    let missing = input.source.join("synthetic-absent");
    let mut options = input.options(1);
    options.source = Some(&missing);
    let result = driver.sync(
        &options,
        &timing_store::context(),
        &Run {
            trigger: Trigger::Healthy,
            tracker_interrupted: false,
            previous_boot: None,
            scope: &Scope::default(),
        },
        || false,
    );
    assert!(matches!(result, Err(error) if error.committed.batches == 0
        && matches!(error.reason, SyncIssue::Collection(CollectionIssue::NoClient(ref reasons)) if reasons.len() == 1)));
    assert_eq!(input.base().cursor(), baseline.cursor());
    let work = marked.sandbox.path("work")?;
    let directory = lifecycle::data_directory(&input.local);
    let database = directory.join("playtime.db");
    let key = directory.join("playtime.key");
    let before = [std::fs::read(&database)?, std::fs::read(&key)?];
    let invalid = marked.invalid_argument().unwrap();
    for (args, code) in [
        (&[][..], 1),
        (&["--once"], 1),
        // Never wait on a live desktop session here. See verify-m8 for bounded success.
        (&["--dashboard"], 1),
        (&["--report"], 0),
        (&["--version"], 0),
        (&["--verify"], 0),
        (&[invalid.as_str()], 2),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_PlaytimeAtlas"))
            .args(args)
            .env(
                "LOCALAPPDATA",
                if code == 1 {
                    input.local.join("absent")
                } else {
                    input.local.clone()
                },
            )
            .current_dir(&work)
            .output()?;
        assert_eq!(output.status.code(), Some(code));
        for bytes in [output.stdout, output.stderr] {
            assert!(
                !bytes
                    .windows(marker.len())
                    .any(|window| window == marker.as_bytes())
            );
        }
    }
    std::fs::remove_file(directory.join("Dashboard.html"))?;
    assert_eq!(marked.sandbox.snapshot()?, guarded);
    assert_eq!([std::fs::read(&database)?, std::fs::read(&key)?], before);
    println!("M5F-08 cli_cases=8 explicit_missing=1 changed_db_files=0 leaked_markers=0");
    marked.cleanup()?;
    input.logs.cleanup()
}
