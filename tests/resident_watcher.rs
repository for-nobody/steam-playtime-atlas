#![cfg(windows)]

#[path = "support/fixtures.rs"]
pub mod fixtures;
#[path = "support/sandbox.rs"]
pub mod sandbox;

use fixtures::{Fixture, Scenario};
use std::fs;
use std::io;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use steam_playtime_atlas::collection::local_path::LocalDirectory;
use steam_playtime_atlas::collection::steam_discovery::{CURRENT_LOG, PREVIOUS_LOG};
use steam_playtime_atlas::resident::watcher::{Change, Watch, classify};

const CURRENT: &str = "Steam Root/logs/gameprocess_log.txt";
const PREVIOUS: &str = "Steam Root/logs/gameprocess_log.previous.txt";

fn directory(fixture: &Fixture) -> LocalDirectory {
    LocalDirectory::open(&fixture.sandbox.path("Steam Root/logs").unwrap()).unwrap()
}

fn watch(fixture: &Fixture) -> (Watch, Receiver<Change>) {
    let directory = directory(fixture);
    let root = LocalDirectory::open(&fixture.sandbox.path("Steam Root").unwrap()).unwrap();
    let (send, receive) = channel();
    let watch = Watch::start(&root, move |change| {
        let _ = send.send(change);
    })
    .unwrap();
    assert!(watch.matches(&directory));
    (watch, receive)
}

fn files(receive: &Receiver<Change>) {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        match receive
            .recv_timeout(end.saturating_duration_since(Instant::now()))
            .unwrap()
        {
            Change::Files => return,
            Change::Recheck => continue,
            Change::Lost => panic!("native log watch disconnected"),
        }
    }
}

#[test]
fn m6c_01_and_02_actual_append_create_and_rotation_are_observed() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F00)?;
    let (watch, receive) = watch(&fixture);
    fixture.sandbox.write(CURRENT, b"prefix")?;
    files(&receive);
    fixture.sandbox.append(CURRENT, b" suffix\n")?;
    files(&receive);
    fixture.sandbox.rename(CURRENT, PREVIOUS)?;
    files(&receive);
    fixture.sandbox.write(CURRENT, b"next\n")?;
    files(&receive);
    assert_eq!(
        fs::read(fixture.sandbox.path(PREVIOUS)?)?,
        b"prefix suffix\n"
    );
    assert_eq!(fs::read(fixture.sandbox.path(CURRENT)?)?, b"next\n");
    drop(watch);
    fixture.cleanup()
}

#[test]
fn m6c_03_unrelated_files_do_not_schedule_a_sync() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F00)?;
    let (watch, receive) = watch(&fixture);
    fixture
        .sandbox
        .write("Steam Root/logs/unrelated.txt", b"synthetic")?;
    fixture.sandbox.create_dir("Steam Root/another-directory")?;
    fixture.sandbox.write(
        "Steam Root/another-directory/gameprocess_log.txt",
        b"synthetic unrelated directory",
    )?;
    assert!(receive.recv_timeout(Duration::from_millis(100)).is_err());
    fixture.sandbox.write(PREVIOUS, b"history\n")?;
    files(&receive);
    fixture.sandbox.append(PREVIOUS, b"continued\n")?;
    files(&receive);
    fixture.sandbox.write(CURRENT, b"\n")?;
    files(&receive);
    drop(watch);
    fixture.cleanup()
}

fn record(action: u32, name: &str) -> Vec<u8> {
    let mut bytes = vec![0; 4];
    bytes.extend(action.to_le_bytes());
    bytes.extend(((name.encode_utf16().count() * 2) as u32).to_le_bytes());
    bytes.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
    bytes
}

#[test]
fn m6c_04_and_05_decode_exact_names_and_promote_untrusted_records_to_rechecks() {
    assert_eq!(
        classify(&record(4, &CURRENT_LOG.to_ascii_uppercase())),
        Some(Change::Files)
    );
    assert_eq!(classify(&record(5, PREVIOUS_LOG)), Some(Change::Files));
    assert_eq!(classify(&record(2, &format!("{CURRENT_LOG}.tmp"))), None);
    assert_eq!(classify(&[]), Some(Change::Recheck));
    assert_eq!(classify(&record(5, "..\\sample")), Some(Change::Recheck));
    assert_eq!(classify(&record(10, CURRENT_LOG)), Some(Change::Recheck));
    let mut bad = record(1, CURRENT_LOG);
    bad[0] = 3;
    assert_eq!(classify(&bad), Some(Change::Recheck));
    let mut bad = record(1, CURRENT_LOG);
    bad[12..14].copy_from_slice(&0xd800u16.to_le_bytes());
    assert_eq!(classify(&bad), Some(Change::Recheck));
    let mut chained = record(4, "unrelated");
    chained.resize(chained.len().next_multiple_of(4), 0);
    let offset = (chained.len() as u32).to_le_bytes();
    chained[..4].copy_from_slice(&offset);
    chained.extend(record(5, CURRENT_LOG));
    assert_eq!(classify(&chained), Some(Change::Files));
}

#[test]
fn m6c_06_subscriptions_detect_different_directories_and_can_rearm() -> io::Result<()> {
    let first = Fixture::new(Scenario::F00)?;
    let mut second = Fixture::new(Scenario::F00)?;
    let (previous, old) = watch(&first);
    assert!(!previous.matches(&directory(&second)));
    drop(previous);
    let (next, new) = watch(&second);
    second.sandbox.write(CURRENT, b"once\n")?;
    files(&new);
    assert!(old.try_recv().is_err());
    drop(next);
    second.cleanup()?;
    first.cleanup()
}

#[test]
fn m6c_07_cancel_drains_pending_or_completed_native_reads() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F00)?;
    fixture.sandbox.write(CURRENT, b"")?;
    for _ in 0..12 {
        let (watch, _) = watch(&fixture);
        fixture.sandbox.append(CURRENT, b"\n")?;
        drop(watch);
    }
    assert_eq!(fs::read(fixture.sandbox.path(CURRENT)?)?, [b'\n'; 12]);
    fixture.cleanup()
}
