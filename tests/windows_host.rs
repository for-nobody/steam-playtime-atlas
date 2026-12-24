// Injected lifecycle only. Product report modes are tested in resident_product and cli.
#![cfg(windows)]

#[path = "support/host.rs"]
pub mod host;

use host::fixtures::{Fixture, Scenario};
use host::{Fault, paths, prepared, runtime, sandbox};
use std::env;
use std::fs::OpenOptions;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};
use steam_playtime_atlas::lifecycle::launch;

const LIMIT: Duration = Duration::from_secs(10);
const IDLE: Duration = Duration::from_secs(2);
const CHILD_CASE: &str = "ATLAS_TEST_CHILD_CASE";
const CURRENT: &str = "Steam Root/logs/gameprocess_log.txt";

// Only this integration test executable understands the parent protocol.
// stderr carries fixed event names. stdout belongs to the Rust test harness.
fn child(case: &str) -> io::Result<()> {
    let work = env::current_dir()?;
    let root = work.parent().unwrap();
    let parent = root.parent().unwrap();
    assert!(parent.parent() == Some(sandbox::temporary_parent()?.as_path()));
    assert!(
        parent
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("atlas-fixture-")
    );
    assert!(root.ends_with("隔离 case") && work.ends_with("work"));
    assert!(env::var_os("LOCALAPPDATA").unwrap() == root.join("LocalAppData"));
    let (arg, fault) = match case {
        "default" => (None, Fault::None),
        "once" => (Some("--once"), Fault::None),
        "startup" => (None, Fault::Startup),
        "fail" => (None, Fault::Work),
        "tray-fail" => (Some("--tray"), Fault::Work),
        "idle" | "early" | "repeat" | "tray" => (Some("--tray"), Fault::None),
        _ => panic!("invalid test case"),
    };
    let record = |event| {
        eprintln!("{event}");
        if event == "READY" && case == "early" {
            // Barrier: stdin must already hold a stop byte before ready() returns.
            // fill_buf leaves it pending for wait_for_stop() on the same stdin.
            assert!(io::stdin().lock().fill_buf().unwrap().first() == Some(&b'S'));
            eprintln!("BUFFERED");
        }
    };
    let stop = || {
        let mut byte = [0];
        io::stdin().lock().read_exact(&mut byte)?;
        assert!(byte == *b"S");
        Ok(())
    };
    let instance = runtime(root, paths(root), fault, &record, stop);
    let result = launch(arg.map(Into::into), false, Some(instance));
    assert!(result.stdout.is_empty());
    assert!(
        result.stderr
            == if result.exit_code == 0 {
                ""
            } else {
                "EXECUTION_FAILED\n"
            }
    );
    eprintln!("RESULT {}", result.exit_code);
    Ok(())
}

// Unwinding (including a missed deadline) cannot strand this particular child.
struct OwnedChild(Child);

impl Drop for OwnedChild {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

#[derive(Default)]
struct Timing {
    ready: Duration,
    stop: Duration,
}

fn run(fixture: &Fixture, case: &str) -> io::Result<Timing> {
    let sandbox = &fixture.sandbox;
    let before = sandbox.snapshot()?;
    let input = sandbox.path(CURRENT)?;
    let reopen = || OpenOptions::new().read(true).share_mode(0).open(&input);
    let mut timing = Timing::default();
    let start = Instant::now();
    let mut owned = OwnedChild(
        Command::new(env::current_exe()?)
            .args([
                "--exact",
                "isolated_launch",
                "--nocapture",
                "--test-threads=1",
            ])
            .current_dir(sandbox.path("work")?)
            .env("LOCALAPPDATA", sandbox.path("LocalAppData")?)
            .env(CHILD_CASE, case)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?,
    );
    let child = &mut owned.0;
    let mut control = child.stdin.take().unwrap();
    let events = BufReader::new(child.stderr.take().unwrap());
    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || {
        for line in events.lines() {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let expect = |expected: &str, deadline: Instant| {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .expect("deadline expired");
        let line = rx
            .recv_timeout(remaining)
            .expect("event timed out or pipe closed")
            .expect("invalid event");
        assert!(line == expected, "{case}: expected {expected}");
    };

    let mut deadline = start + LIMIT;
    expect("INIT", deadline);
    expect("ACQUIRE", deadline);
    if case != "startup" {
        expect("WORK", deadline);
    }
    if case == "default" {
        expect("OPEN", deadline);
    }
    let mut stop_start = None;
    if matches!(case, "idle" | "early" | "repeat" | "tray") {
        expect("READY", deadline);
        timing.ready = start.elapsed();
        assert!(child.try_wait()?.is_none());
        // ERROR_SHARING_VIOLATION proves the child's read handle is still live.
        assert_eq!(reopen().err().and_then(|e| e.raw_os_error()), Some(32));
        if case != "early" {
            expect("WAIT", deadline);
        }
        if case == "idle" {
            let idle = Instant::now();
            assert!(matches!(
                rx.recv_timeout(IDLE),
                Err(RecvTimeoutError::Timeout)
            ));
            assert!(idle.elapsed() >= IDLE && child.try_wait()?.is_none());
            println!("M1D idle_ms={}", idle.elapsed().as_millis());
        }
        let sent = Instant::now();
        stop_start = Some(sent);
        deadline = sent + LIMIT;
        control.write_all(if case == "repeat" { b"SS" } else { b"S" })?;
        if case == "early" {
            expect("BUFFERED", deadline);
            expect("WAIT", deadline);
        }
        expect("STOP", deadline);
    }
    expect("RELEASE", deadline);
    let failed = matches!(case, "startup" | "fail" | "tray-fail");
    expect(if failed { "RESULT 1" } else { "RESULT 0" }, deadline);
    drop(control);

    let exit_deadline = Instant::now() + LIMIT;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        assert!(Instant::now() < exit_deadline, "child exit timed out");
        thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(status.code(), Some(0), "child harness failed");
    if let Some(sent) = stop_start {
        timing.stop = sent.elapsed();
    }
    assert!(
        matches!(
            rx.recv_timeout(exit_deadline.saturating_duration_since(Instant::now())),
            Err(RecvTimeoutError::Disconnected)
        ),
        "extra event or unclosed pipe"
    );
    reader.join().unwrap();
    let mut stdout = String::new();
    child.stdout.take().unwrap().read_to_string(&mut stdout)?;
    for line in stdout.lines().filter(|s| !s.is_empty()) {
        assert!(
            line == "running 1 test"
                || line == "test isolated_launch ... ok"
                || line.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored;")
        );
    }
    assert!(!stdout.contains(&*sandbox.root().to_string_lossy()));
    assert!(!stdout.contains("--") && !stdout.contains(":\\") && !stdout.contains("unknown "));
    if let Some(token) = &fixture.marker {
        assert!(!stdout.contains(token));
    }
    drop(reopen()?);
    assert!(sandbox.snapshot()? == before);
    sandbox.check_sentinel()?;
    Ok(timing)
}

#[test]
fn isolated_launch() -> io::Result<()> {
    if let Ok(case) = env::var(CHILD_CASE) {
        return child(&case);
    }
    let fixture = prepared(Scenario::F01)?;
    for case in ["default", "once", "startup", "fail", "tray-fail"] {
        run(&fixture, case)?;
    }
    fixture.cleanup()?;
    for scenario in [Scenario::F04, Scenario::F07] {
        let fixture = prepared(scenario)?;
        run(&fixture, "default")?;
        run(&fixture, "fail")?;
        fixture.cleanup()?;
    }
    Ok(())
}

#[test]
fn idle_and_buffered_stops() -> io::Result<()> {
    let fixture = prepared(Scenario::F01)?;
    for case in ["idle", "early", "repeat"] {
        run(&fixture, case)?;
    }
    fixture.cleanup()
}

#[test]
fn restart_in_the_same_directory() -> io::Result<()> {
    let fixture = prepared(Scenario::F01)?;
    let mut fastest = Timing {
        ready: Duration::MAX,
        stop: Duration::MAX,
    };
    let mut slowest = Timing::default();
    const ROUNDS: usize = 10;
    for _ in 0..ROUNDS {
        run(&fixture, "once")?;
        let timing = run(&fixture, "tray")?;
        fastest.ready = fastest.ready.min(timing.ready);
        fastest.stop = fastest.stop.min(timing.stop);
        slowest.ready = slowest.ready.max(timing.ready);
        slowest.stop = slowest.stop.max(timing.stop);
    }
    fixture.cleanup()?;
    println!(
        "M1D once={ROUNDS} tray={ROUNDS} min_ready_us={} max_ready_us={} min_stop_to_exit_us={} max_stop_to_exit_us={}",
        fastest.ready.as_micros(),
        slowest.ready.as_micros(),
        fastest.stop.as_micros(),
        slowest.stop.as_micros()
    );
    Ok(())
}
