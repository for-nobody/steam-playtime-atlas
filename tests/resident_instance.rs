#![cfg(windows)]
#![allow(
    dead_code,
    reason = "The process fixture imports the internal encrypted store"
)]

#[path = "../src/collection/mod.rs"]
pub mod collection;
#[path = "../src/storage/mod.rs"]
mod storage;
pub use steam_playtime_atlas::lifecycle;
pub(crate) use storage::schema;
#[path = "support/commit_worker.rs"]
mod commit_worker;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "support/storage.rs"]
mod vault;

use collection::dual_logs::identify;
use collection::incremental::Sha256;
use collection::local_path::LocalDirectory;
use commit_worker::{ChildRun, checked_worker_roots, park};
use schema::Store;
use std::fs;
use std::io;
use std::io::Write;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};
use steam_playtime_atlas::resident::instance::{
    Claim, Issue as InstanceIssue, Request, Response, Scope,
};
use steam_playtime_atlas::resident::{
    Action, Backend, Cancel, Control, Coverage, Issue, Notices, Phase, Reply, Report, Settings,
    Wake, Worker,
};

const CHILD: &str = "ATLAS_M6_INSTANCE_TEST";
const WAIT: Duration = Duration::from_secs(4);

struct Idle;

impl Backend for Idle {
    fn initialize(&mut self, _: &Cancel) -> Result<Option<Settings>, Issue> {
        Ok(None)
    }
    fn monitor(&mut self, _: Notices, _: &Cancel) -> Result<bool, Issue> {
        Ok(true)
    }
    fn sync(&mut self, _: Wake, _: &Cancel) -> Report {
        Report {
            listening: true,
            coverage: Coverage::Complete,
            committed: None,
            attempted_utc: None,
            pending: None,
            live: 0,
            more: false,
            error: None,
        }
    }
    fn pause(&mut self) {}
}

fn until(mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !check() {
        assert!(Instant::now() < deadline, "instance test deadline");
        thread::sleep(Duration::from_millis(5));
    }
}

fn start() -> (Control, Worker) {
    let control = Control::new(|| {});
    let worker = Worker::spawn(control.clone(), Idle).unwrap();
    control.set_icon(true);
    until(|| control.snapshot().phase == Phase::Ready);
    (control, worker)
}

fn stop(control: &Control, worker: Worker) {
    assert_eq!(control.submit(900, Action::Exit), Reply::Accepted);
    until(|| control.snapshot().phase == Phase::Stopped);
    assert_eq!(worker.join(), Ok(()));
}

fn child(fixture: &vault::Fixture, action: &str) -> io::Result<ChildRun> {
    ChildRun::spawn(
        &fixture.parent(),
        &fixture.0.path("work")?,
        "instance_worker",
        &[(CHILD, action)],
    )
}

#[test]
fn instance_worker() -> io::Result<()> {
    let Some(action) = std::env::var_os(CHILD) else {
        return Ok(());
    };
    let work = std::env::current_dir()?;
    let local = std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::InvalidInput)?;
    let local = Path::new(&local);
    checked_worker_roots(&work, local)?;
    let scope = Scope::open(local).unwrap();
    match action.to_str() {
        Some(action) if action.starts_with("race-") => {
            let slot: u8 = action[5..]
                .parse()
                .map_err(|_| io::ErrorKind::InvalidInput)?;
            if slot >= 8 {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            until(|| work.join("start").is_file());
            match scope.claim().unwrap() {
                Claim::Owner(owner) => {
                    drop(Store::initialize(local).expect("one owner must initialize"));
                    let (control, worker) = start();
                    let _server = owner.listen(control.clone()).unwrap();
                    until(|| work.join("finish").is_file());
                    stop(&control, worker);
                    println!("M6B RESULT owner=1 served=1");
                }
                Claim::Occupied => {
                    assert_eq!(
                        scope.forward(Request::ConfirmTray, 1, WAIT),
                        Ok(Response::Ready)
                    );
                    fs::write(work.join(format!("follower-{slot}")), b"ready")?;
                    println!("M6B RESULT owner=0 served=0");
                }
            }
        }
        Some("park") => {
            let Claim::Owner(_owner) = scope.claim().unwrap() else {
                panic!("missing owner")
            };
            drop(Store::initialize(local).unwrap());
            park("M6B PARK");
        }
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    }
    Ok(())
}

#[test]
fn m6b_01_eight_processes_share_one_owner_and_store() -> io::Result<()> {
    let mut fixture = vault::Fixture::new()?;
    let mut workers = Vec::new();
    for slot in 0..8 {
        fixture.0.write(&format!("work/follower-{slot}"), b"")?;
        workers.push(child(&fixture, &format!("race-{slot}"))?);
    }
    fixture.0.write("work/start", b"start")?;
    let scope = Scope::open(&fixture.parent()).unwrap();
    assert_eq!(
        scope.forward(Request::ConfirmTray, 1, WAIT),
        Ok(Response::Ready)
    );
    // Let all seven independently submitted requests finish before releasing the owner.
    until(|| {
        (0..8)
            .filter(|slot| {
                let path = fixture.0.path(&format!("work/follower-{slot}")).unwrap();
                fs::read(path).is_ok_and(|bytes| bytes == b"ready")
            })
            .count()
            == 7
    });
    fixture.0.write("work/finish", b"stop")?;
    let mut owners = 0;
    for worker in workers {
        owners += usize::from(worker.finish("M6B RESULT ")?.contains("owner=1"));
    }
    assert_eq!(owners, 1);
    assert_eq!(
        Store::open_read_only(&fixture.parent())
            .unwrap()
            .state()
            .unwrap()
            .data_version,
        0
    );
    Ok(())
}

#[test]
fn m6b_02_early_calls_and_nonresponsive_owner_cannot_claim() -> io::Result<()> {
    let fixture = vault::Fixture::new()?;
    let scope = Scope::open(&fixture.parent()).unwrap();
    let Claim::Owner(owner) = scope.claim().unwrap() else {
        panic!("missing owner")
    };
    let parent = fixture.parent();
    thread::scope(|threads| {
        let retry = threads.spawn(|| {
            let follower = Scope::open(&parent).unwrap();
            assert!(matches!(follower.claim(), Ok(Claim::Occupied)));
            assert_eq!(
                follower.forward(Request::ConfirmTray, 1, Duration::ZERO),
                Err(InstanceIssue::Unconfirmed)
            );
            follower.forward(Request::ConfirmTray, 1, WAIT)
        });
        thread::sleep(Duration::from_millis(100));
        let (control, worker) = start();
        let _server = owner.listen(control.clone()).unwrap();
        assert_eq!(retry.join().unwrap(), Ok(Response::Ready));
        stop(&control, worker);
    });
    Ok(())
}

#[test]
fn m6b_03_path_spellings_share_the_kernel_owner_but_roots_are_independent() -> io::Result<()> {
    let fixture = vault::Fixture::new()?;
    let other = vault::Fixture::new()?;
    let scope = Scope::open(&fixture.parent()).unwrap();
    let _owner = scope.claim().unwrap();
    let same = fixture.parent().with_file_name("localappdata");
    let isolated = other.parent();
    thread::scope(|threads| {
        threads
            .spawn(|| {
                assert!(matches!(
                    Scope::open(&same).unwrap().claim(),
                    Ok(Claim::Occupied)
                ));
                assert!(matches!(
                    Scope::open(&isolated).unwrap().claim(),
                    Ok(Claim::Owner(_))
                ));
            })
            .join()
            .unwrap();
    });
    Ok(())
}

#[test]
fn m6b_05_and_06_forwarding_receipts_and_pause_are_independent() -> io::Result<()> {
    let fixture = vault::Fixture::new()?;
    let scope = Scope::open(&fixture.parent()).unwrap();
    let Claim::Owner(owner) = scope.claim().unwrap() else {
        panic!("missing owner")
    };
    let (control, worker) = start();
    let _server = owner.listen(control.clone()).unwrap();
    assert_eq!(
        scope.forward(Request::Sync, 15, WAIT),
        Ok(Response::Accepted)
    );
    until(|| control.reply(15, Action::Sync) == Some(Reply::Completed));
    assert_eq!(
        scope.forward(Request::Sync, 15, WAIT),
        Ok(Response::Completed)
    );
    control.submit(16, Action::Pause);
    until(|| control.snapshot().phase == Phase::Paused);
    assert_eq!(
        scope.forward(Request::ConfirmTray, 17, WAIT),
        Ok(Response::Ready)
    );
    assert_eq!(scope.forward(Request::Sync, 18, WAIT), Ok(Response::Paused));
    assert_eq!(control.snapshot().phase, Phase::Paused);
    stop(&control, worker);
    assert_eq!(
        scope.forward(Request::ConfirmTray, 19, WAIT),
        Ok(Response::Stopping)
    );
    Ok(())
}

#[test]
fn m6b_07_abandoned_owner_reopens_the_same_pair() -> io::Result<()> {
    let fixture = vault::Fixture::new()?;
    let mut worker = child(&fixture, "park")?;
    worker.barrier("M6B PARK")?;
    let scope = Scope::open(&fixture.parent()).unwrap();
    assert!(matches!(scope.claim(), Ok(Claim::Occupied)));
    let device = Store::open_read_only(&fixture.parent())
        .unwrap()
        .state()
        .unwrap()
        .device_id;
    worker.abort()?;
    let Claim::Owner(_owner) = scope.claim().unwrap() else {
        panic!("missing successor")
    };
    assert_eq!(
        Store::open_write(&fixture.parent())
            .unwrap()
            .state()
            .unwrap()
            .device_id,
        device
    );
    Ok(())
}

#[test]
fn malformed_and_disconnected_clients_do_not_dispatch_commands() -> io::Result<()> {
    let fixture = vault::Fixture::new()?;
    let parent = fixture.parent();
    let scope = Scope::open(&parent).unwrap();
    let Claim::Owner(owner) = scope.claim().unwrap() else {
        panic!("missing owner")
    };
    let (control, worker) = start();
    let _server = owner.listen(control.clone()).unwrap();
    let directory = LocalDirectory::open(&parent).unwrap();
    let (volume, identity) = identify(directory.handle()).unwrap().parts();
    let sid = storage::access::current_sid().unwrap();
    let mut scope_bytes = b"SteamPlaytimeAtlas resident owner v1\0".to_vec();
    scope_bytes.extend(volume.to_le_bytes());
    scope_bytes.extend(identity);
    scope_bytes.extend(sid.as_bytes());
    let digest = Sha256::new()
        .and_then(|hash| hash.digest(&scope_bytes))
        .unwrap();
    let label = digest.iter().fold(String::new(), |mut label, byte| {
        use std::fmt::Write as _;
        write!(&mut label, "{byte:02x}").unwrap();
        label
    });
    let pipe = format!(r"\\.\pipe\PlaytimeAtlas-{label}");
    for case in 0..5u128 {
        let id = 1000 + case;
        let mut payload = vec![0u8; 24];
        payload[..4].copy_from_slice(b"SPA\x01");
        payload[4] = 2;
        payload[8..].copy_from_slice(&id.to_le_bytes());
        match case {
            0 => payload[3] = 20,
            1 => payload.resize(400, 0),
            2 => payload[4] = 99,
            3 => payload.truncate(12),
            _ => payload.clear(),
        }
        let deadline = Instant::now() + WAIT;
        let mut client = loop {
            match fs::OpenOptions::new().read(true).write(true).open(&pipe) {
                Ok(client) => break client,
                Err(error) if error.raw_os_error() == Some(231) && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => {
                    return Err(io::Error::other(
                        "isolated malformed client failed to connect",
                    ));
                }
            }
        };
        let _ = client.write_all(&payload);
        drop(client);
        assert_eq!(
            scope.forward(Request::ConfirmTray, id, WAIT),
            Ok(Response::Ready),
            "listener did not recover after isolated case {case}"
        );
        assert_eq!(control.reply(id, Action::Sync), None);
    }
    stop(&control, worker);
    Ok(())
}
