#![cfg(windows)]
#![allow(
    dead_code,
    reason = "The worker tests import internal production modules"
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
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "support/storage.rs"]
mod vault;

use collection::dual_logs::ReadLimits;
use collection::log_events::LogRole;
use resident::scheduler::WindowsBackend;
use resident::{Action, Control, Coverage, Phase, Reply, Wake, Worker};
use schema::Store;
use std::io;
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const P: &str = "Steam Root/logs/gameprocess_log.previous.txt";
const C: &str = "Steam Root/logs/gameprocess_log.txt";
const ADD: &[u8] = b"[2032-01-02 20:00:00] AppID 81000101 adding PID 4101\r\n";
const STOP: &[u8] = b"[2032-01-02 21:00:00] AppID 81000101 no longer tracking PID 4101\r\n";
const REMOVE: &[u8] = b"[2032-01-02 21:00:00] Remove 81000101 from running list\r\n";

fn wait(mut check: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !check() {
        assert!(Instant::now() < until, "scheduler did not settle");
        thread::sleep(Duration::from_millis(10));
    }
}

fn position(parent: &Path) -> Option<u64> {
    Store::open_read_only(parent)
        .and_then(|mut store| store.restore_cursor())
        .ok()
        .and_then(|state| {
            state
                .cursor(LogRole::Current)
                .map(|cursor| cursor.position.offset)
        })
}

#[test]
fn limits_yield_to_control_and_sleep_until_the_half_line_changes() -> io::Result<()> {
    let mut fixture = vault::Fixture::new()?;
    fixture.0.write(P, b"")?;
    fixture.0.write(C, b"")?;
    let parent = fixture.parent();
    let source = fixture.0.path("Steam Root")?;
    let mut backend = WindowsBackend::new(parent.clone(), Some(source));
    backend.fixed_offset = Some(600);
    backend.limits = ReadLimits::new(512, 4096, 1).unwrap();
    let (changed, changes) = mpsc::channel();
    let control = Control::new(move || {
        let _ = changed.send(());
    });
    let worker = Worker::spawn(control.clone(), backend)?;
    wait(|| control.snapshot().last_complete.is_some());
    let queued = control.notices();
    for _ in 0..512 {
        queued.post(Wake {
            files: true,
            ..Wake::default()
        });
    }
    fixture.0.append(C, &[ADD, &STOP[..48]].concat())?;
    wait(|| position(&parent) == Some(ADD.len() as u64) && !control.snapshot().busy);
    // The first batch can publish an idle snapshot with a continuation
    // queued. Require 400 ms of uninterrupted quiet after that work drains.
    let version = control.snapshot().committed.unwrap().version;
    let deadline = Instant::now() + Duration::from_secs(2);
    let pending = loop {
        assert!(Instant::now() < deadline, "half-line caused repeated scans");
        let state = control.snapshot();
        assert_eq!(state.committed.unwrap().version, version);
        if changes.recv_timeout(Duration::from_millis(400)) == Err(mpsc::RecvTimeoutError::Timeout)
            && !state.busy
        {
            assert_eq!(control.snapshot(), state);
            break state;
        }
    };
    assert_eq!(position(&parent), Some(ADD.len() as u64));
    assert_eq!(pending.coverage, Coverage::Partial);
    assert_eq!(control.submit(11, Action::Pause), Reply::Accepted);
    wait(|| control.snapshot().phase == Phase::Paused);
    assert!(!queued.post(Wake {
        clock: true,
        ..Wake::default()
    }));
    assert!(!control.notices().post(Wake {
        clock: true,
        ..Wake::default()
    }));
    fixture.0.append(C, &STOP[48..])?;
    assert_eq!(position(&parent), Some(ADD.len() as u64));
    assert_eq!(control.submit(12, Action::Resume), Reply::Accepted);
    wait(|| position(&parent) == Some((ADD.len() + STOP.len()) as u64));
    assert_eq!(
        Store::open_read_only(&parent)
            .unwrap()
            .resident_counts()
            .unwrap()
            .1[0],
        1
    );
    fixture.0.append(C, REMOVE)?;
    wait(|| position(&parent) == Some((ADD.len() + STOP.len() + REMOVE.len()) as u64));
    assert_eq!(control.submit(13, Action::Exit), Reply::Accepted);
    wait(|| control.snapshot().phase == Phase::Stopped);
    assert_eq!(worker.join(), Ok(()));
    let store = Store::open_read_only(&parent).unwrap();
    assert_eq!(store.resident_counts().unwrap().1, [0; 5]);
    Ok(())
}
