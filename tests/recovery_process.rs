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
pub(crate) use storage::domain;
pub(crate) use timing::clock;
#[path = "support/recovery_cases.rs"]
mod cases;
#[path = "support/fixtures.rs"]
mod fixtures;
#[path = "support/recovery_child.rs"]
mod recovery_child;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "support/clock.rs"]
mod synthetic_clock;

use cases::{BOOT, NEXT_BOOT, initial, open};
use collection::log_events::{Action, AppIdentity, LogRole, SourceLine, parse_log_line};
use domain::{Endpoint, Precision, TimeSource};
use fixtures::{Fixture, Scenario};
use recovery::process::{
    Bound, Cancellation, Claim, Creation, FileTime, Issue, Observer, Owner, ProcessSource, Reading,
    Signal, Times, Windows,
};
use recovery::rules::{Basis, Disposition, decide};
use recovery_child::{CURRENT, Controlled, TIMEOUT, equivalent_micros, handle_count, native_times};
use std::cell::Cell;
use std::io;
use std::rc::Rc;
use std::sync::Mutex;
use std::time::Duration;

const EPOCH: u64 = 116_444_736_000_000_000;
const OWNER: Owner = Owner {
    device: [1; 16],
    session: [2; 16],
    app: AppIdentity::Steam(81_000_101),
    account: None,
};
static NATIVE: Mutex<()> = Mutex::new(());

#[test]
fn recovery_process_worker() -> io::Result<()> {
    recovery_child::worker()
}

fn claim(pid: u32, ordinal: u64, creation: Creation) -> Claim {
    Claim {
        owner: OWNER,
        boot: BOOT,
        pid,
        ordinal,
        creation,
    }
}

fn add_child(
    observer: &mut Observer<Windows>,
    fixture: &Fixture,
    writer: &mut Controlled,
    ordinal: u64,
) -> io::Result<(Controlled, Bound)> {
    let before = observer.now().expect("native clock before test Add");
    let child = Controlled::ready(&fixture.sandbox, "game")?;
    let mut at = observer
        .now()
        .expect("native clock before writing test Add");
    let next_whole_second = (at.div_euclid(1_000_000) + 1) * 1_000_000;
    let deadline = std::time::Instant::now() + TIMEOUT;
    while at < next_whole_second {
        assert!(
            std::time::Instant::now() < deadline,
            "system time did not advance to test boundary"
        );
        let remaining = u64::try_from(next_whole_second - at).unwrap();
        std::thread::sleep(Duration::from_micros(remaining));
        at = observer.now().expect("native clock for test Add");
    }
    let local = clock::civil_clock(at).expect("valid synthetic clock").time;
    writer.command(&format!(
        "ADD [{:04}-{:02}-{:02} {:02}:{:02}:{:02}] AppID 81000101 adding PID {}",
        local.year,
        local.month,
        local.day,
        local.hour,
        local.minute,
        local.second,
        child.pid()
    ))?;
    writer.expect("WRITTEN")?;
    let file = std::fs::read(fixture.sandbox.path(CURRENT)?)?;
    let line = file
        .split(|&byte| byte == b'\n')
        .rev()
        .find(|line| !line.is_empty())
        .expect("last full Add");
    let text = line.strip_suffix(b"\r").unwrap_or(line);
    let observation = parse_log_line(
        text,
        SourceLine {
            role: LogRole::Current,
            bytes: 0..(text.len() + 2) as u64,
            number: ordinal,
        },
    )
    .expect("synthetic Add parsed");
    let Action::Add { pid } = observation.action else {
        panic!("expected Add");
    };
    let event_utc = clock::civil_micros(domain::LocalClock {
        time: observation.time,
        microsecond: 0,
    })
    .expect("valid Add time");
    let bound = observer
        .bind(claim(
            pid,
            ordinal,
            Creation::LiveAdd {
                witnessed_after_utc: before,
                add_utc: event_utc,
            },
        ))
        .expect("BOUND: fresh Add matches native creation");
    assert_eq!(observation.app, bound.owner.app);
    assert_eq!(bound.identity.pid, child.pid());
    assert_eq!(
        bound.identity.created_utc,
        equivalent_micros(native_times(child.handle())?.0)
    );
    Ok((child, bound))
}

fn native_exit(
    observer: &mut Observer<Windows>,
    child: &mut Controlled,
    bound: Bound,
    code: i32,
) -> io::Result<recovery::process::Exit> {
    child.command(if code == 0 { "EXIT 0" } else { "EXIT 7" })?;
    let reading = observer
        .read(bound, TIMEOUT, None)
        .expect("exit signal from held handle");
    let Reading::Exited { exit, first: true } = reading else {
        panic!("expected first exit");
    };
    assert_eq!(child.wait()?.code(), Some(code));
    let (created, ended) = native_times(child.handle())?;
    assert_eq!(bound.creation, FileTime(created));
    assert_eq!(exit.time, FileTime(ended));
    assert_eq!(exit.time.utc().unwrap(), equivalent_micros(ended));
    assert_eq!(exit.code, Some(u32::try_from(code).unwrap()));
    Ok(exit)
}

#[test]
fn m5b_01_live_add_binds_normal_and_nonzero_exit() -> io::Result<()> {
    let _native = NATIVE.lock().unwrap();
    for code in [0, 7] {
        let fixture = Fixture::new(Scenario::F00Empty)?;
        let mut writer = Controlled::ready(&fixture.sandbox, "writer")?;
        let mut observer = Observer::new(Windows, BOOT, 2).unwrap();
        let (mut child, bound) = add_child(&mut observer, &fixture, &mut writer, 1)?;
        let exit = native_exit(&mut observer, &mut child, bound, code)?;
        assert!(exit.time >= bound.creation);
        assert!(observer.release(bound));
        assert_eq!(observer.len(), 0);
        writer.command("EXIT 0")?;
        assert!(writer.wait()?.success());
        drop((child, writer));
        fixture.cleanup()?;
    }
    println!(
        "M5B-01 native READY/Add/BOUND: 2; exact raw and microsecond matches: 2; exit codes 0/7"
    );
    Ok(())
}

#[test]
fn m5b_02_tracker_exit_does_not_end_the_game() -> io::Result<()> {
    let _native = NATIVE.lock().unwrap();
    let fixture = Fixture::new(Scenario::F00Empty)?;
    let mut writer = Controlled::ready(&fixture.sandbox, "writer")?;
    let mut observer = Observer::new(Windows, BOOT, 2).unwrap();
    let (mut launcher, first) = add_child(&mut observer, &fixture, &mut writer, 1)?;
    let (mut main, last) = add_child(&mut observer, &fixture, &mut writer, 2)?;
    let input = fixture.sandbox.snapshot()?;
    let values = initial(Some(Endpoint {
        local: None,
        utc_micros: Some(first.identity.created_utc),
        offset_minutes: None,
        zone: None,
        daylight: None,
        precision: Precision::Microsecond,
        source: TimeSource::Observed,
    }));
    let roster = [first.identity, last.identity];
    let early = native_exit(&mut observer, &mut launcher, first, 0)?;
    for stop_writer in [false, true] {
        if stop_writer {
            writer.command("EXIT 0")?;
            assert!(writer.wait()?.success());
        }
        let launcher_read = observer.read(first, Duration::ZERO, None).unwrap();
        let main_read = observer.read(last, Duration::ZERO, None).unwrap();
        assert!(matches!(main_read, Reading::Alive(_)));
        let now = observer.now().unwrap();
        let reads = [
            launcher_read.evidence(first, now).unwrap().unwrap(),
            main_read.evidence(last, now).unwrap().unwrap(),
        ];
        let verdict = decide(&recovery::rules::Facts {
            checked_utc: now,
            process_reads: &reads,
            instances: &roster,
            complete_roster: true,
            interrupted_tracker: stop_writer,
            ..open(&values)
        });
        assert_eq!(verdict.disposition, Disposition::Active);
        assert!(verdict.formal.is_none());
    }
    let late = native_exit(&mut observer, &mut main, last, 0)?;
    assert!(late.time >= early.time);
    let now = observer.now().unwrap();
    let reads = [first, last].map(|bound| {
        observer
            .read(bound, Duration::ZERO, None)
            .unwrap()
            .evidence(bound, now)
            .unwrap()
            .unwrap()
    });
    let resolved = decide(&recovery::rules::Facts {
        checked_utc: now,
        process_reads: &reads,
        instances: &roster,
        complete_roster: true,
        interrupted_tracker: true,
        ..open(&values)
    });
    assert_eq!(resolved.basis, Basis::AllProcessesExited);
    let end = resolved.values.end.unwrap().utc_micros.unwrap();
    assert_eq!(end, equivalent_micros(native_times(main.handle())?.1));
    assert_eq!(fixture.sandbox.snapshot()?, input);
    drop((observer, writer, launcher, main));
    fixture.cleanup()?;
    println!(
        "M5B-02 native: 2 matched exits; 2 live checks; closing at the final instance only; sources unchanged"
    );
    Ok(())
}

#[test]
fn m5b_03_timeout_cancel_and_late_read_are_distinct() -> io::Result<()> {
    let _native = NATIVE.lock().unwrap();
    let fixture = Fixture::new(Scenario::F00Empty)?;
    let mut writer = Controlled::ready(&fixture.sandbox, "writer")?;
    let mut observer = Observer::new(Windows, BOOT, 1).unwrap();
    let (mut game, bound) = add_child(&mut observer, &fixture, &mut writer, 1)?;
    assert!(matches!(
        observer.read(bound, Duration::from_millis(10), None),
        Ok(Reading::Alive(_))
    ));
    assert_eq!(
        observer.read(bound, Duration::from_secs(31), None),
        Err(Issue::WaitLimit)
    );
    let cancel = Cancellation::new().unwrap();
    std::thread::scope(|scope| {
        let (ready, go) = std::sync::mpsc::sync_channel(0);
        let stop = &cancel;
        let stopper = scope.spawn(move || {
            go.recv_timeout(TIMEOUT).unwrap();
            stop.stop().unwrap();
        });
        ready.send(()).unwrap();
        assert_eq!(
            observer.read(bound, TIMEOUT, Some(&cancel)),
            Ok(Reading::Cancelled)
        );
        stopper.join().unwrap();
    });
    let exit = native_exit(&mut observer, &mut game, bound, 0)?;
    writer.command("EXIT 0")?;
    assert!(writer.wait()?.success());
    let later = observer.read(bound, Duration::ZERO, None).unwrap();
    assert_eq!(later, Reading::Exited { exit, first: false });
    drop((observer, game, writer, cancel));
    fixture.cleanup()?;
    println!(
        "M5B-03 native: timeout alive, over-limit rejected, cancellation unwound, late exit unchanged"
    );
    Ok(())
}

#[derive(Clone)]
struct Fake(Rc<FakeState>);

struct FakeState {
    now: Cell<FileTime>,
    creation: Cell<FileTime>,
    opens: Cell<usize>,
    owned: Cell<usize>,
    times: Cell<usize>,
    open_issue: Cell<Option<Issue>>,
    read_issue: Cell<Option<Issue>>,
    signal: Cell<Result<Signal, Issue>>,
}

impl Fake {
    fn new() -> Self {
        Self(Rc::new(FakeState {
            now: Cell::new(FileTime(EPOCH + 32_000_000)),
            creation: Cell::new(FileTime(EPOCH + 11_000_001)),
            opens: Cell::new(0),
            owned: Cell::new(0),
            times: Cell::new(0),
            open_issue: Cell::new(None),
            read_issue: Cell::new(None),
            signal: Cell::new(Ok(Signal::Pending)),
        }))
    }
}

struct Handle(Rc<FakeState>);
impl Drop for Handle {
    fn drop(&mut self) {
        self.0.owned.set(self.0.owned.get() - 1);
    }
}

impl ProcessSource for Fake {
    type Handle = Handle;
    fn open(&self, _: u32) -> Result<Handle, Issue> {
        self.0.opens.set(self.0.opens.get() + 1);
        if let Some(issue) = self.0.open_issue.get() {
            return Err(issue);
        }
        self.0.owned.set(self.0.owned.get() + 1);
        Ok(Handle(Rc::clone(&self.0)))
    }
    fn times(&self, _: &Handle) -> Result<Times, Issue> {
        self.0.times.set(self.0.times.get() + 1);
        if let Some(issue) = self.0.read_issue.get() {
            return Err(issue);
        }
        Ok(Times {
            creation: self.0.creation.get(),
            exit: FileTime(EPOCH + 30_000_002),
        })
    }
    fn wait(&self, _: &Handle, _: u32, _: Option<&Cancellation>) -> Result<Signal, Issue> {
        self.0.signal.get()
    }
    fn code(&self, _: &Handle) -> Option<u32> {
        Some(7)
    }
    fn now(&self) -> Result<FileTime, Issue> {
        Ok(self.0.now.get())
    }
}

#[test]
fn m5b_04_rejects_historical_reuse_wrong_boot_and_creation_collision() {
    let fake = Fake::new();
    let mut observer = Observer::new(fake.clone(), BOOT, 2).unwrap();
    let base = claim(81, 9, Creation::Verified(fake.0.creation.get()));
    assert!(matches!(
        observer.bind(Claim {
            creation: Creation::Unverified,
            ..base
        }),
        Err(Issue::Unverified)
    ));
    assert!(matches!(
        observer.bind(Claim {
            boot: NEXT_BOOT,
            ..base
        }),
        Err(Issue::DifferentBoot)
    ));
    assert_eq!(fake.0.opens.get(), 0);
    let near = FileTime(fake.0.creation.get().0 + 1);
    assert_eq!(near.utc(), fake.0.creation.get().utc());
    assert!(matches!(
        observer.bind(Claim {
            creation: Creation::Verified(near),
            ..base
        }),
        Err(Issue::IdentityMismatch)
    ));
    assert!(matches!(
        observer.bind(Claim {
            creation: Creation::LiveAdd {
                witnessed_after_utc: 0,
                add_utc: 1_000_000
            },
            ..base
        }),
        Err(Issue::IdentityMismatch)
    ));
    fake.0.now.set(FileTime(EPOCH + 3600 * 10_000_000));
    assert!(matches!(
        observer.bind(Claim {
            creation: Creation::LiveAdd {
                witnessed_after_utc: 0,
                add_utc: 1_000_000
            },
            ..base
        }),
        Err(Issue::IdentityMismatch)
    ));
    assert_eq!(fake.0.owned.get(), 0);
    println!(
        "M5B-04 injected: unverified, wrong boot, raw creation mismatch, stale live Add rejected"
    );
}

#[test]
fn m5b_05_classifies_access_absence_and_native_failures() {
    let fake = Fake::new();
    let mut observer = Observer::new(fake.clone(), BOOT, 1).unwrap();
    let claim = claim(81, 2, Creation::Verified(fake.0.creation.get()));
    for expected in [Issue::AccessDenied, Issue::Gone] {
        fake.0.open_issue.set(Some(expected));
        assert!(matches!(observer.bind(claim), Err(issue) if issue == expected));
    }
    fake.0.open_issue.set(None);
    fake.0.read_issue.set(Some(Issue::ReadFailed));
    assert!(matches!(observer.bind(claim), Err(Issue::ReadFailed)));
    assert_eq!(fake.0.owned.get(), 0);
    fake.0.read_issue.set(None);
    let bound = observer.bind(claim).unwrap();
    let times_before_wait = fake.0.times.get();
    fake.0.signal.set(Err(Issue::WaitFailed));
    assert_eq!(
        observer.read(bound, Duration::ZERO, None),
        Err(Issue::WaitFailed)
    );
    assert_eq!(fake.0.times.get(), times_before_wait);
    fake.0.signal.set(Ok(Signal::Exited));
    fake.0.read_issue.set(Some(Issue::ReadFailed));
    assert_eq!(
        observer.read(bound, Duration::ZERO, None),
        Err(Issue::ReadFailed)
    );
    assert!(observer.release(bound));
    assert_eq!(fake.0.owned.get(), 0);
    println!(
        "M5B-05 injected: denied, absent, failed creation read, failed wait, failed exit read; owned handles 0"
    );
}

#[test]
fn m5b_06_filetime_checks_epoch_remainder_and_range() {
    for (ticks, expected) in [
        (EPOCH - 10, -1),
        (EPOCH - 1, -1),
        (EPOCH, 0),
        (EPOCH + 1, 0),
        (EPOCH + 9, 0),
        (EPOCH + 10, 1),
    ] {
        assert_eq!(
            FileTime::from_parts((ticks >> 32) as u32, ticks as u32).utc(),
            Ok(expected)
        );
    }
    assert_eq!(FileTime(u64::MAX).utc(), Err(Issue::TimeRange));
    println!("M5B-06 6 epoch checks verified; unsigned maximum classified out of range");
}

#[test]
fn m5b_07_same_process_cannot_fill_two_bindings_or_report_exit_twice() {
    let fake = Fake::new();
    let mut observer = Observer::new(fake.clone(), BOOT, 2).unwrap();
    let original = claim(81, 9, Creation::Verified(fake.0.creation.get()));
    let bound = observer.bind(original).unwrap();
    assert!(
        observer
            .bind(original)
            .is_ok_and(|binding| binding == bound)
    );
    assert_eq!(fake.0.opens.get(), 1);
    assert!(matches!(
        observer.bind(Claim {
            owner: Owner {
                account: Some([8; 16]),
                ..OWNER
            },
            ..original
        }),
        Err(Issue::IdentityMismatch)
    ));
    let Reading::Alive(alive) = observer.read(bound, Duration::ZERO, None).unwrap() else {
        panic!("expected alive");
    };
    fake.0.signal.set(Ok(Signal::Exited));
    let Reading::Exited { exit, first: true } = observer.read(bound, Duration::ZERO, None).unwrap()
    else {
        panic!("first exit");
    };
    let exit_reads = fake.0.times.get();
    fake.0.now.set(FileTime(EPOCH + 45_000_000));
    fake.0.creation.set(FileTime(EPOCH + 40_000_000));
    assert_eq!(
        observer.read(bound, Duration::ZERO, None),
        Ok(Reading::Exited { exit, first: false })
    );
    assert_eq!(fake.0.times.get(), exit_reads);
    assert_eq!(alive, 3_200_000);
    assert!(observer.release(bound));
    let replacement = observer
        .bind(Claim {
            ordinal: 10,
            creation: Creation::Verified(fake.0.creation.get()),
            ..original
        })
        .unwrap();
    assert_eq!(
        observer.read(replacement, Duration::ZERO, None),
        Err(Issue::TimeRange)
    );
    println!(
        "M5B-07 injected: duplicate bind reused; wrong account rejected; one first exit; stale exit rejected"
    );
}

#[test]
fn m5b_08_owned_children_and_native_handles_are_released() -> io::Result<()> {
    let _native = NATIVE.lock().unwrap();
    let fixture = Fixture::new(Scenario::F00Empty)?;
    let before = handle_count()?;
    for ordinal in 1..=12 {
        let mut writer = Controlled::ready(&fixture.sandbox, "writer")?;
        let mut observer = Observer::new(Windows, BOOT, 1).unwrap();
        let (mut child, binding) = add_child(&mut observer, &fixture, &mut writer, ordinal)?;
        assert!(matches!(
            observer.bind(claim(child.pid(), ordinal + 20, Creation::Unverified)),
            Err(Issue::Unverified)
        ));
        assert!(matches!(
            observer.bind(claim(
                child.pid(),
                ordinal + 30,
                Creation::Verified(binding.creation)
            )),
            Err(Issue::Capacity)
        ));
        let cancel = Cancellation::new().unwrap();
        cancel.stop().unwrap();
        assert_eq!(
            observer.read(binding, TIMEOUT, Some(&cancel)),
            Ok(Reading::Cancelled)
        );
        if ordinal % 2 == 0 {
            drop(observer);
            child.command("EXIT 0")?;
            assert!(child.wait()?.success());
        } else {
            native_exit(&mut observer, &mut child, binding, 0)?;
            assert!(observer.release(binding));
        }
        writer.command("EXIT 0")?;
        assert!(writer.wait()?.success());
    }
    let after = handle_count()?;
    assert_eq!(
        after, before,
        "native handle delta after all workers exited"
    );
    fixture.cleanup()?;
    println!(
        "M5B-08 native: 12 rounds, 24 controlled child exits, 12 cancellations, handle delta {}",
        i64::from(after) - i64::from(before)
    );
    Ok(())
}
