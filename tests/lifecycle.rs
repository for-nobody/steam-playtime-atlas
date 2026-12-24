// Injected lifecycle only. Product report modes are tested in resident_product and cli.
#[path = "support/host.rs"]
pub mod host;

use host::fixtures::{Fixture, Scenario};
use host::{DATA, Fault, paths, prepared, runtime};
use std::cell::RefCell;
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;
use steam_playtime_atlas::lifecycle::{RunPaths, data_directory, launch};

fn check(
    fixture: &Fixture,
    injected: RunPaths,
    option: Option<&str>,
    fault: Fault,
    code: u8,
    expected: &[&str],
) -> io::Result<()> {
    let sandbox = &fixture.sandbox;
    let before = sandbox.snapshot()?;
    let events = RefCell::new(Vec::new());
    let record = |event| events.borrow_mut().push(event);
    let instance = runtime(sandbox.root(), injected, fault, &record, || {
        Err(io::ErrorKind::BrokenPipe.into())
    });
    let result = launch(option.map(OsString::from), false, Some(instance));
    assert_eq!(result.exit_code, code);
    let diagnostic = match code {
        0 => "",
        1 => "EXECUTION_FAILED\n",
        2 => "INVALID_ARGUMENT\n",
        3 => "NOT_IMPLEMENTED\n",
        _ => panic!("unexpected code"),
    };
    assert!(result.stderr == diagnostic);
    assert_eq!(result.stdout.is_empty(), option != Some("--version"));
    assert_eq!(events.into_inner(), expected);
    assert!(sandbox.snapshot()? == before);
    sandbox.check_sentinel()
}

#[test]
fn only_a_successful_default_refresh_requests_a_snapshot() -> io::Result<()> {
    let fixture = prepared(Scenario::F01)?;
    let root = fixture.sandbox.root();
    check(
        &fixture,
        paths(root),
        None,
        Fault::None,
        0,
        &["INIT", "ACQUIRE", "WORK", "OPEN", "RELEASE"],
    )?;
    check(
        &fixture,
        paths(root),
        Some("--once"),
        Fault::None,
        0,
        &["INIT", "ACQUIRE", "WORK", "RELEASE"],
    )?;
    fixture.cleanup()
}

#[test]
fn dispatch_can_return_without_initializing() -> io::Result<()> {
    let fixture = prepared(Scenario::F01)?;
    for (option, code) in [
        ("--version", 0),
        ("--test-host", 2),
        ("--dashboard", 3),
        ("--report", 3),
    ] {
        check(
            &fixture,
            paths(fixture.sandbox.root()),
            Some(option),
            Fault::None,
            code,
            &[],
        )?;
    }
    fixture.cleanup()
}

#[test]
fn failures_release_only_acquired_handles() -> io::Result<()> {
    let fixture = prepared(Scenario::F01)?;
    let root = fixture.sandbox.root();
    check(
        &fixture,
        paths(root),
        None,
        Fault::Startup,
        1,
        &["INIT", "ACQUIRE", "RELEASE"],
    )?;
    for option in [None, Some("--once"), Some("--tray")] {
        check(
            &fixture,
            paths(root),
            option,
            Fault::Work,
            1,
            &["INIT", "ACQUIRE", "WORK", "RELEASE"],
        )?;
    }
    // A disconnected stop pipe is a failure, never a successful shutdown.
    check(
        &fixture,
        paths(root),
        Some("--tray"),
        Fault::None,
        1,
        &["INIT", "ACQUIRE", "WORK", "READY", "WAIT", "RELEASE"],
    )?;
    fixture.cleanup()
}

#[test]
fn queued_stops_are_consumed_once_and_the_receiver_is_retired() -> io::Result<()> {
    let fixture = prepared(Scenario::F01)?;
    let root = fixture.sandbox.root();
    let before = fixture.sandbox.snapshot()?;
    let events = RefCell::new(Vec::new());
    let (tx, rx) = mpsc::channel();
    let record = |event| {
        events.borrow_mut().push(event);
        if event == "READY" {
            tx.send(()).unwrap();
            tx.send(()).unwrap();
        }
    };
    let stop = move || {
        rx.recv_timeout(Duration::from_secs(10))
            .map_err(io::Error::other)
    };
    let instance = runtime(root, paths(root), Fault::None, &record, stop);
    let result = launch([], true, Some(instance));
    assert_eq!(result.exit_code, 0);
    assert!(tx.send(()).is_err());
    assert_eq!(
        events.into_inner(),
        [
            "INIT", "ACQUIRE", "WORK", "READY", "WAIT", "STOP", "RELEASE"
        ]
    );
    assert!(fixture.sandbox.snapshot()? == before);
    fixture.sandbox.check_sentinel()?;
    fixture.cleanup()
}

#[test]
fn invalid_or_missing_paths_never_fall_back() -> io::Result<()> {
    assert!(data_directory(Path::new("user")) == Path::new("user/SteamPlaytimeAtlas"));
    let mut fixture = Fixture::new(Scenario::F01)?;
    let reject =
        |fixture: &Fixture, injected| check(fixture, injected, None, Fault::None, 1, &["INIT"]);
    reject(&fixture, paths(fixture.sandbox.root()))?; // missing data directory
    fixture.sandbox.write(DATA, b"occupied")?;
    reject(&fixture, paths(fixture.sandbox.root()))?;
    fixture.cleanup()?;

    let fixture = prepared(Scenario::F01)?;
    let root = fixture.sandbox.root();
    reject(&fixture, paths(&root.join("missing")))?;
    reject(&fixture, paths(root.parent().unwrap()))?;
    let mut injected = paths(root);
    injected.source = root.join("../Steam Root");
    reject(&fixture, injected)?;
    let mut injected = paths(root);
    injected.work = root.join("..");
    reject(&fixture, injected)?;
    let mut injected = paths(root);
    injected.data = root.join("work");
    reject(&fixture, injected)?;
    fixture.cleanup()
}
