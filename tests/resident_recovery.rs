#![cfg(windows)]
#![allow(
    dead_code,
    reason = "The native process target imports internal recovery modules"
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
#[path = "support/recovery_child.rs"]
mod recovery_child;
#[path = "support/sandbox.rs"]
pub mod sandbox;

use collection::log_events::AppIdentity;
use recovery::process::{
    Claim, Creation, FileTime, Observer, Owner, ProcessSource, Reading, Windows,
};
use recovery::rules::BootId;
use std::io;
use std::sync::{Arc, mpsc};
use std::time::Duration;

#[test]
fn recovery_process_worker() -> io::Result<()> {
    recovery_child::worker()
}

fn owner() -> Owner {
    Owner {
        device: [1; 16],
        session: [2; 16],
        app: AppIdentity::Steam(81000101),
        account: None,
    }
}

fn now() -> i64 {
    Windows.now().and_then(FileTime::utc).unwrap()
}

#[test]
fn native_once_wait_releases_callbacks_and_preserves_exit_filetime() -> io::Result<()> {
    let root = sandbox::Sandbox::new()?;
    let mut child = recovery_child::Controlled::ready(&root, "game")?;
    let (created, _) = recovery_child::native_times(child.handle())?;
    let (send, ready) = mpsc::channel();
    let mut observer = Observer::new(Windows, BootId(1), 1024).unwrap();
    observer.set_exit_notice(Arc::new(move |bound| {
        let _ = send.send(bound);
    }));
    let bound = observer
        .bind(Claim {
            owner: owner(),
            boot: BootId(1),
            pid: child.pid(),
            ordinal: 1,
            creation: Creation::Verified(FileTime(created)),
        })
        .expect("verified controlled child");
    child.command("EXIT 7")?;
    assert_eq!(child.wait()?.code(), Some(7));
    assert!(ready.recv_timeout(Duration::from_secs(5)).unwrap() == bound);
    let Reading::Exited { exit, first: true } = observer.read(bound, Duration::ZERO, None).unwrap()
    else {
        panic!("missing exit signal")
    };
    let (_, actual) = recovery_child::native_times(child.handle())?;
    assert_eq!(exit.time, FileTime(actual));
    assert_eq!(exit.code, Some(7));
    assert!(ready.recv_timeout(Duration::from_millis(50)).is_err());
    assert!(observer.release(bound));
    assert_eq!(observer.len(), 0);
    drop(child);
    root.cleanup()
}

#[test]
fn continuous_add_separates_old_witnessed_boundary_from_notice_freshness() -> io::Result<()> {
    let root = sandbox::Sandbox::new()?;
    let mut child = recovery_child::Controlled::ready(&root, "game")?;
    let (created, _) = recovery_child::native_times(child.handle())?;
    let creation = FileTime(created).utc().unwrap();
    let add = creation.div_euclid(1_000_000) * 1_000_000 + 1_000_000;
    while now() < add {
        std::thread::sleep(Duration::from_millis(10));
    }
    let notice = now();
    let old = add - 61_000_000;
    let mut observer = Observer::new(Windows, BootId(1), 1024).unwrap();
    let claim = Claim {
        owner: owner(),
        boot: BootId(1),
        pid: child.pid(),
        ordinal: 1,
        creation: Creation::LiveAdd {
            witnessed_after_utc: old,
            add_utc: add,
        },
    };
    assert!(observer.bind(claim).is_err());
    for (boundary, notification, logged) in [
        (creation + 1, notice, add),
        (old, add - 1, add),
        (old, notice, add - 16_000_000),
    ] {
        assert!(
            observer
                .bind(Claim {
                    creation: Creation::ContinuousAdd {
                        witnessed_after_utc: boundary,
                        notice_utc: notification,
                        add_utc: logged,
                    },
                    ..claim
                })
                .is_err()
        );
    }
    let bound = observer
        .bind(Claim {
            creation: Creation::ContinuousAdd {
                witnessed_after_utc: old,
                notice_utc: notice,
                add_utc: add,
            },
            ..claim
        })
        .expect("fresh Add backed by a continuous observation");
    assert!(matches!(
        observer.read(bound, Duration::ZERO, None),
        Ok(Reading::Alive(_))
    ));
    assert!(observer.release(bound));
    child.command("EXIT 0")?;
    assert!(child.wait()?.success());
    drop(child);
    root.cleanup()
}
