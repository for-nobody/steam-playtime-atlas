#![cfg(windows)]
#![allow(
    dead_code,
    reason = "The isolated product driver imports internal production modules"
)]

#[path = "../src/collection/mod.rs"]
pub mod collection;
#[path = "../src/recovery/mod.rs"]
mod recovery;
#[path = "../src/report/mod.rs"]
mod report;
#[path = "../src/resident.rs"]
mod resident;
#[path = "../src/storage/mod.rs"]
mod storage;
#[path = "../src/timing/mod.rs"]
mod timing;
pub use steam_playtime_atlas::lifecycle;
pub(crate) use storage::schema;
#[path = "support/commit_worker.rs"]
mod commit_worker;
#[path = "support/recovery_child.rs"]
mod recovery_child;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "support/storage.rs"]
mod vault;

use collection::log_events::LogRole;
use resident::instance::{Claim, Request, Response, Scope};
use resident::scheduler::WindowsBackend;
use resident::{Action, Control, Phase, Reply, Worker};
use schema::Store;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};
use timing::days::{Calendar, Period};
use timing::pipeline::{self, Query};
use timing::snapshot::Span;
use timing::totals::Filters;

const P: &str = "Steam Root/logs/gameprocess_log.previous.txt";
const C: &str = "Steam Root/logs/gameprocess_log.txt";
const CONTROL: &str = "ATLAS_M6_PRODUCT_TEST";
const LIMIT: Duration = Duration::from_secs(15);
const START_1: &[u8] = b"[2032-01-02 20:00:00] AppID 81000101 adding PID 4101\r\n";
const STOP_1: &[u8] = b"[2032-01-02 21:00:00] AppID 81000101 no longer tracking PID 4101\r\n";
const REMOVE_1: &[u8] = b"[2032-01-02 21:00:00] Remove 81000101 from running list\r\n";
const START_2: &[u8] = b"[2032-01-02 21:10:00] AppID 81000101 adding PID 4102\r\n";
const STOP_2: &[u8] = b"[2032-01-02 21:40:00] AppID 81000101 no longer tracking PID 4102\r\n";
const REMOVE_2: &[u8] = b"[2032-01-02 21:40:00] Remove 81000101 from running list\r\n";

fn until(mut ready: impl FnMut() -> bool) {
    let end = Instant::now() + LIMIT;
    while !ready() {
        assert!(Instant::now() < end, "resident operation timed out");
        thread::sleep(Duration::from_millis(15));
    }
}

#[test]
fn resident_test_process() -> io::Result<()> {
    if std::env::var(CONTROL).as_deref() != Ok("isolated") {
        return Ok(());
    }
    let work = std::env::current_dir()?;
    let local = std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::InvalidInput)?;
    let parent = Path::new(&local);
    let source = commit_worker::checked_worker_roots(&work, parent)?;
    let scope = Scope::open(parent).unwrap();
    let Claim::Owner(owner) = scope.claim().unwrap() else {
        panic!("isolated owner missing")
    };
    let control = Control::new(|| {});
    control.set_icon(true);
    let _ipc = owner.listen(control.clone()).unwrap();
    let mut backend = WindowsBackend::new(parent.to_path_buf(), Some(source));
    backend.fixed_offset = Some(600);
    if std::env::var("ATLAS_TEST_REPORTS").as_deref() == Ok("yes") {
        backend = backend.with_reports();
    }
    let worker = Worker::spawn(control.clone(), backend)?;
    until(|| {
        control.snapshot().phase == Phase::Ready && control.snapshot().last_complete.is_some()
    });
    eprintln!("M6 READY");
    for (index, line) in io::stdin().lock().lines().enumerate() {
        let action = match line?.as_str() {
            "pause" => Action::Pause,
            "resume" => Action::Resume,
            "sync" => Action::Sync,
            "exit" => Action::Exit,
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        };
        let id = index as u128 + 1;
        assert_eq!(control.submit(id, action), Reply::Accepted);
        until(|| {
            control
                .reply(id, action)
                .is_some_and(|reply| reply != Reply::Accepted)
        });
        assert_eq!(control.reply(id, action), Some(Reply::Completed));
        eprintln!("M6 COMPLETE");
        if action == Action::Exit {
            break;
        }
    }
    assert_eq!(worker.join(), Ok(()));
    Ok(())
}

struct Driver {
    child: Child,
    status: Receiver<String>,
}

impl Driver {
    fn start(fixture: &vault::Fixture) -> io::Result<Self> {
        Self::start_mode(fixture, false)
    }
    fn start_mode(fixture: &vault::Fixture, reports: bool) -> io::Result<Self> {
        let mut child = Command::new(std::env::current_exe()?)
            .args(["--exact", "resident_test_process", "--nocapture"])
            .env(CONTROL, "isolated")
            .env("ATLAS_TEST_REPORTS", if reports { "yes" } else { "no" })
            .env("LOCALAPPDATA", fixture.parent())
            .current_dir(fixture.0.path("work")?)
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        let errors = child.stderr.take().unwrap();
        let (send, status) = mpsc::channel();
        thread::spawn(move || {
            for row in BufReader::new(errors).lines().map_while(Result::ok) {
                let _ = send.send(row);
            }
        });
        let run = Self { child, status };
        run.expect("M6 READY")?;
        Ok(run)
    }

    fn expect(&self, expected: &str) -> io::Result<()> {
        let row = self
            .status
            .recv_timeout(LIMIT)
            .map_err(|_| io::ErrorKind::TimedOut)?;
        if row != expected {
            return Err(io::Error::other("unexpected resident test response"));
        }
        Ok(())
    }

    fn call(&mut self, command: &str) -> io::Result<()> {
        let input = self.child.stdin.as_mut().unwrap();
        writeln!(input, "{command}")?;
        input.flush()?;
        self.expect("M6 COMPLETE")
    }

    fn stop(mut self) -> io::Result<()> {
        self.call("exit")?;
        let mut exit = None;
        until(|| {
            exit = self.child.try_wait().unwrap();
            exit.is_some()
        });
        assert!(exit.unwrap().success());
        Ok(())
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn check(
    fixture: &vault::Fixture,
    label: &str,
    expected: (u64, u64, usize, usize, i64),
) -> (u64, [u8; 16]) {
    let (length, committed, archived, open, seconds) = expected;
    let parent = fixture.parent();
    let mut store = Store::open_read_only(&parent).unwrap();
    let cursor = store.restore_cursor().unwrap();
    let previous = cursor.cursor(LogRole::Previous).unwrap().position.offset;
    let current = cursor.cursor(LogRole::Current).unwrap().position.offset;
    let actual_length = fs::metadata(fixture.0.path(C).unwrap()).unwrap().len();
    let state = store.state().unwrap();
    let statistics = pipeline::query(
        &parent,
        None,
        &Query {
            cutoff_utc: 2_100_000_000_000_000,
            filters: &Filters::default(),
            calendar: &Calendar {
                shared: vec![Period::fixed(
                    Span::new(1_900_000_000_000_000, 2_100_000_000_000_000).unwrap(),
                    600,
                )],
                ..Calendar::default()
            },
            live: &BTreeMap::new(),
            page_size: 16,
        },
    )
    .unwrap();
    assert_eq!(state.data_version, statistics.view.version);
    assert_eq!(previous, 0);
    assert_eq!(actual_length, length);
    assert_eq!(current, committed);
    assert_eq!(statistics.view.archived.len(), archived);
    assert_eq!(statistics.view.open.len(), open);
    let elapsed = statistics.global.micros / 1_000_000;
    assert_eq!(elapsed, seconds);
    let app = statistics
        .apps
        .values()
        .map(|item| item.micros)
        .sum::<i64>()
        / 1_000_000;
    let daily = statistics
        .dates
        .global
        .days
        .values()
        .map(|item| item.micros)
        .sum::<i64>()
        / 1_000_000;
    assert_eq!((app, daily), (seconds, seconds));
    println!(
        "L01 {label} p={previous} c_length={actual_length} c_offset={current} archived={} open={} global_s={elapsed} app_s={app} day_s={daily}",
        statistics.view.archived.len(),
        statistics.view.open.len()
    );
    (state.data_version, state.device_id)
}

fn wait_offset(parent: &Path, expected: u64) {
    until(|| {
        Store::open_read_only(parent)
            .and_then(|mut store| store.restore_cursor())
            .ok()
            .and_then(|state| {
                state
                    .cursor(LogRole::Current)
                    .map(|cursor| cursor.position.offset)
            })
            == Some(expected)
    });
}

#[test]
fn l01_pause_resume_and_reopen() -> io::Result<()> {
    let mut fixture = vault::Fixture::new()?;
    fixture.0.write(P, b"")?;
    fixture.0.write(C, b"")?;
    let mut writer = Driver::start(&fixture)?;
    fixture.0.append(C, &[START_1, STOP_1, REMOVE_1].concat())?;
    wait_offset(&fixture.parent(), 177);
    let first = check(&fixture, "initial", (177, 177, 1, 0, 3600));
    writer.call("pause")?;
    fixture.0.append(C, &[START_2, &STOP_2[..48]].concat())?;
    let scope = Scope::open(&fixture.parent()).unwrap();
    assert_eq!(
        scope.forward(Request::ConfirmTray, 200, LIMIT),
        Ok(Response::Ready)
    );
    assert_eq!(
        scope.forward(Request::Sync, 201, LIMIT),
        Ok(Response::Paused)
    );
    drop(scope);
    assert_eq!(check(&fixture, "paused", (279, 177, 1, 0, 3600)), first);
    writer.call("resume")?;
    wait_offset(&fixture.parent(), 231);
    check(&fixture, "resumed", (279, 231, 1, 1, 3600));
    fixture.0.append(C, &STOP_2[48..])?;
    wait_offset(&fixture.parent(), 297);
    check(&fixture, "candidate", (297, 297, 1, 1, 3600));
    fixture.0.append(C, REMOVE_2)?;
    wait_offset(&fixture.parent(), 354);
    let final_state = check(&fixture, "closed", (354, 354, 2, 0, 5400));
    writer.stop()?;
    let mut reopened = Driver::start(&fixture)?;
    for _ in 0..3 {
        reopened.call("sync")?;
    }
    reopened.stop()?;
    assert_eq!(
        check(&fixture, "reopened", (354, 354, 2, 0, 5400)),
        final_state
    );
    assert_eq!(final_state.1, first.1);
    Ok(())
}

#[test]
fn formal_tray_rejects_an_invalid_local_data_root_before_discovery() -> io::Result<()> {
    let mut fixture = vault::Fixture::new()?;
    fixture
        .0
        .write("work/not-a-directory", b"synthetic invariant")?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_PlaytimeAtlas"))
        .arg("--tray")
        .env("LOCALAPPDATA", fixture.0.path("work/not-a-directory")?)
        .current_dir(fixture.0.path("work")?)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let end = Instant::now() + LIMIT;
    while child.try_wait()?.is_none() {
        if Instant::now() >= end {
            child.kill()?;
            child.wait()?;
            return Err(io::ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output()?;
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(output.stderr, b"EXECUTION_FAILED\n");
    assert_eq!(
        fs::read(fixture.0.path("work/not-a-directory")?)?,
        b"synthetic invariant"
    );
    Ok(())
}

#[test]
fn recovery_process_worker() -> io::Result<()> {
    recovery_child::worker()
}

#[test]
fn native_process_exit_wakes_the_worker_without_a_log_change() -> io::Result<()> {
    use recovery::process::FileTime;
    use timing::clock::civil_clock;
    let mut fixture = vault::Fixture::new()?;
    fixture.0.write(P, b"")?;
    fixture.0.write(C, b"")?;
    let writer = Driver::start(&fixture)?;
    let idle = Instant::now();
    thread::sleep(Duration::from_secs(61));
    let mut game = recovery_child::Controlled::ready(&fixture.0, "game")?;
    let (created, _) = recovery_child::native_times(game.handle())?;
    let start_second = FileTime(created).utc().unwrap().div_euclid(1_000_000) + 1;
    until(|| resident::live::now().unwrap() >= start_second * 1_000_000);
    let local = civil_clock((start_second + 600 * 60) * 1_000_000)
        .unwrap()
        .time;
    let row = format!(
        "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] AppID 81000101 adding PID {}\r\n",
        local.year,
        local.month,
        local.day,
        local.hour,
        local.minute,
        local.second,
        game.pid()
    );
    fixture.0.append(C, row.as_bytes())?;
    let offset = row.len() as u64;
    wait_offset(&fixture.parent(), offset);
    let before = Store::open_read_only(&fixture.parent())
        .unwrap()
        .collection_base()
        .unwrap();
    assert_eq!(before.open().len(), 1);
    assert!(before.open()[0].processes.values().any(Option::is_some));
    let id = before.open()[0].id;
    game.command("EXIT 0")?;
    assert!(game.wait()?.success());
    let (_, native_exit) = recovery_child::native_times(game.handle())?;
    let expected = FileTime(native_exit).utc().unwrap();
    until(|| {
        let Ok(store) = Store::open_read_only(&fixture.parent()) else {
            return false;
        };
        store.current_session(id).is_ok()
    });
    let mut store = Store::open_read_only(&fixture.parent()).unwrap();
    let (_, outcome) = store.current_session(id).unwrap();
    assert_eq!(outcome.end.unwrap().utc_micros, Some(expected));
    assert_eq!(
        store
            .restore_cursor()
            .unwrap()
            .cursor(LogRole::Current)
            .unwrap()
            .position
            .offset,
        offset
    );
    assert_eq!(fs::read(fixture.0.path(C)?)?, row.as_bytes());
    writer.stop()?;
    println!(
        "M6H PROCESS idle_s={} archived=1 new_observations=0 cursor_unchanged=1 reference_exit=1",
        idle.elapsed().as_secs()
    );
    Ok(())
}

#[test]
fn m7i_short_and_rebuild_are_isolated() -> io::Result<()> {
    use report::publish::{NAME, open_with};
    let mut f = vault::Fixture::new()?;
    let parent = f.parent();
    let target = lifecycle::data_directory(&parent).join(NAME);
    let source = f.0.path("Steam Root")?;
    let once = || resident::short(&parent, false, Some(source.clone())).unwrap();
    let state = || {
        Store::open_read_only(&parent)
            .unwrap()
            .state()
            .unwrap()
            .data_version
    };
    assert_eq!(
        resident::short(&parent, true, None),
        Err(resident::Issue::ReportData)
    );
    assert!(!target.parent().unwrap().exists());
    f.0.write(P, b"")?;
    f.0.write(C, START_1)?;
    once();
    let first = state();
    once();
    once();
    assert_eq!(first, state());
    f.0.append(C, &STOP_1[..38])?;
    once();
    assert_eq!(first, state());
    f.0.append(C, &[&STOP_1[38..], REMOVE_1].concat())?;
    let product = || {
        Command::new(env!("CARGO_BIN_EXE_PlaytimeAtlas"))
            .arg("--report")
            .env("LOCALAPPDATA", &parent)
            .current_dir(&parent)
            .output()
    };
    let before = fs::read(&target)?;
    let out = product()?;
    assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
    assert_eq!(state(), first);
    assert_ne!(fs::read(&target)?, before);
    once();
    let second = state();
    assert!(second > first);
    f.0.rename(P, "Steam Root/logs/old.txt")?;
    f.0.rename(C, P)?;
    f.0.write(C, b"")?;
    once();
    let (_, counts) = Store::open_read_only(&parent)
        .unwrap()
        .resident_counts()
        .unwrap();
    assert_eq!(counts[0], 0);
    let calls = std::cell::Cell::new(0);
    assert_eq!(
        open_with(&parent, true, |uri| {
            assert!(uri.starts_with("file:///") && uri.ends_with("/Dashboard.html#pending"));
            calls.set(calls.get() + 1);
            false
        }),
        Err(resident::Issue::Browser)
    );
    assert_eq!(calls.get(), 1);
    let old = fs::read(&target)?;
    fs::write(
        &target,
        b"<!doctype html><!--PlaytimeAtlas format-1--><script>1</script>",
    )?;
    assert_eq!(
        open_with(&parent, false, |_| panic!()),
        Err(resident::Issue::Publication)
    );
    fs::write(&target, &old)?;
    use rusqlite::hooks::{AuthContext, Authorization};
    let mut store = Store::open_write(&parent).unwrap();
    let db = store.test_connection();
    db.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)
        .unwrap();
    db.execute_batch("PRAGMA user_version=2").unwrap();
    drop(store);
    let failure = product()?;
    assert_eq!(failure.status.code(), Some(1));
    assert_eq!(failure.stderr, b"REPORT_DATA_FAILED\n");
    assert!(fs::read(&target)? == old);
    fs::remove_file(target)?;
    Ok(())
}

#[test]
fn m7i_pipe_waits_for_publication_and_honors_pause() -> io::Result<()> {
    use resident::Issue;
    use std::os::windows::fs::OpenOptionsExt;
    let mut f = vault::Fixture::new()?;
    f.0.write(P, b"")?;
    f.0.write(C, &[START_1, STOP_1, REMOVE_1].concat())?;
    let parent = f.parent();
    let target = lifecycle::data_directory(&parent).join(report::publish::NAME);
    let mut writer = Driver::start_mode(&f, true)?;
    until(|| target.exists());
    let request =
        |rebuild| resident::short(&parent, rebuild, Some(f.0.path("Steam Root").unwrap()));
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&target)?;
    assert_eq!(request(true), Err(Issue::Publication));
    drop(lock);
    request(true).unwrap();
    request(false).unwrap();
    writer.call("pause")?;
    assert_eq!(request(false), Err(Issue::Paused));
    request(true).unwrap();
    let scope = Scope::open(&parent).unwrap();
    let id = 400001;
    assert_eq!(
        scope.forward(Request::Rebuild, id, LIMIT),
        Ok(Response::Accepted)
    );
    until(|| scope.forward(Request::RebuildReceipt, id, LIMIT) == Ok(Response::Completed));
    let old = fs::read(&target)?;
    assert_eq!(
        scope.forward(Request::Rebuild, id, LIMIT),
        Ok(Response::Completed)
    );
    assert_eq!(
        scope.forward(Request::Refresh, id, LIMIT),
        Ok(Response::Failed)
    );
    assert!(fs::read(&target)? == old);
    drop(scope);
    writer.stop()?;
    fs::remove_file(target)?;
    Ok(())
}

#[test]
fn m7i_unavailable_and_single_log_recover() -> io::Result<()> {
    let mut f = vault::Fixture::new()?;
    let parent = f.parent();
    let file = lifecycle::data_directory(&parent).join(report::publish::NAME);
    let source = f.0.path("Steam Root")?;
    let missing = source.join("absent");
    let once = |dir: &Path| resident::short(&parent, false, Some(dir.to_owned())).unwrap();
    let doc = || fs::read_to_string(&file).unwrap();
    once(&missing);
    assert!(doc().contains(r#""coverage":"Unavailable""#));
    f.0.write(C, &[START_1, STOP_1, REMOVE_1].concat())?;
    once(&source);
    assert!(doc().contains(r#""coverage":"Partial""#));
    let version = || {
        Store::open_read_only(&parent)
            .unwrap()
            .state()
            .unwrap()
            .data_version
    };
    let before = version();
    once(&missing);
    assert_eq!(before, version());
    assert!(doc().contains(r#""coverage":"Unavailable""#));
    once(&source);
    assert_eq!(version(), before);
    assert!(!doc().contains(r#""state":"Formal""#));
    fs::remove_file(file)?;
    Ok(())
}
