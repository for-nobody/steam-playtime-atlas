#![cfg(windows)]

#[path = "support/fixtures.rs"]
pub mod fixtures;
#[path = "support/sandbox.rs"]
pub mod sandbox;

use fixtures::{Fixture, Scenario};
use std::ffi::OsStr;
use std::fs::OpenOptions;
use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use steam_playtime_atlas::collection::dual_logs::{
    FileSnapshot, LogBatch, LogFile, ReadLimits, ReadPosition, ReadStatus, open_logs, read_logs,
    read_snapshot,
};
use steam_playtime_atlas::collection::local_path::{LocalDirectory, PathIssue};
use steam_playtime_atlas::collection::log_events::{Action, LineClassification as Class, LogRole};

const PREVIOUS: &str = "Steam Root/logs/gameprocess_log.previous.txt";
const CURRENT: &str = "Steam Root/logs/gameprocess_log.txt";
const START: &[u8] = b"[2032-01-02 20:00:00] AppID 81000101 adding PID 4101\r\n";
const STOP: &[u8] = b"[2032-01-02 21:00:00] AppID 81000101 no longer tracking PID 4101\r\n";

fn open_root(fixture: &Fixture) -> io::Result<LocalDirectory> {
    let path = fixture.sandbox.path("Steam Root")?;
    LocalDirectory::open(&path).map_err(|_| io::Error::other("test root rejected"))
}

fn scan(fixture: &Fixture) -> io::Result<[LogBatch; 2]> {
    let root = open_root(fixture)?;
    Ok(read_logs(
        &root,
        [ReadPosition::default(); 2],
        ReadLimits::default(),
        || false,
    ))
}

#[test]
fn missing_and_empty_generations_are_reported_separately() -> io::Result<()> {
    let missing = ReadStatus::Unavailable(PathIssue::Missing);
    for (case, expected) in [
        (Scenario::F00, [(missing, 0), (missing, 0)]),
        (Scenario::F00Empty, [(missing, 0), (ReadStatus::Empty, 0)]),
        (Scenario::F02, [(ReadStatus::Complete, 1), (missing, 0)]),
        (Scenario::F03, [(missing, 0), (ReadStatus::Complete, 2)]),
    ] {
        let fixture = Fixture::new(case)?;
        let [previous, current] = scan(&fixture)?;
        assert_eq!(previous.role, LogRole::Previous);
        assert_eq!(current.role, LogRole::Current);
        for (source, (status, count)) in [previous, current].into_iter().zip(expected) {
            assert_eq!(source.status, status);
            assert_eq!(source.observations.len(), count);
            assert_eq!(source.snapshot.is_none(), status == missing);
            if count == 0 {
                assert_eq!(source.next, ReadPosition::default());
            }
        }
        fixture.cleanup()?;
    }
    Ok(())
}

#[test]
fn f01_and_g01_keep_generation_and_line_order() -> io::Result<()> {
    for (case, offsets, observations, counts) in [
        (Scenario::F01, [54, 123], [1, 2], [1, 2]),
        (Scenario::G01, [233, 216], [2, 3], [3, 3]),
    ] {
        let fixture = Fixture::new(case)?;
        let sources = scan(&fixture)?;
        for (i, source) in sources.iter().enumerate() {
            assert_eq!(source.status, ReadStatus::Complete);
            assert_eq!(source.next.offset, offsets[i]);
            assert_eq!(source.complete_lines, counts[i]);
            assert_eq!(source.observations.len(), observations[i]);
        }
        let mut actions = sources.into_iter().flat_map(|batch| batch.observations);
        let first = actions.next().expect("missing first action");
        assert_eq!(first.action, Action::Add { pid: 4101 });
        assert_eq!(first.source.role, LogRole::Previous);
        if matches!(case, Scenario::G01) {
            let second = actions.next().expect("missing second action");
            assert_eq!(second.action, Action::Add { pid: 4102 });
            assert_eq!(second.time, first.time);
            assert_eq!(second.source.number, 2);
            assert_eq!(
                actions.next().unwrap().action,
                Action::StopTracking {
                    pid: 4101,
                    exit_code: Some(0)
                }
            );
        }
        assert!(matches!(
            actions.next().unwrap().action,
            Action::StopTracking { .. }
        ));
        assert_eq!(
            actions.next().unwrap().action,
            Action::RemoveFromRunningList
        );
        assert!(actions.next().is_none());
        fixture.cleanup()?;
    }
    Ok(())
}

#[test]
fn f04_resume_only_after_the_tail_has_a_line_end() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F04)?;
    let [previous, first] = scan(&fixture)?;
    assert_eq!(first.status, ReadStatus::WaitingForLineEnd);
    assert_eq!(
        (first.inspected_end, first.next.offset, first.complete_lines),
        (102, 54, 1)
    );
    assert!(first.classifications.is_empty());
    fixture.advance()?;
    let root = open_root(&fixture)?;
    let [_, second] = read_logs(
        &root,
        [previous.next, first.next],
        ReadLimits::default(),
        || false,
    );
    assert_eq!(second.status, ReadStatus::Complete);
    assert_eq!((second.next.offset, second.complete_lines), (120, 1));
    assert_eq!(
        second.observations[0].action,
        Action::StopTracking {
            pid: 4101,
            exit_code: None
        }
    );
    assert_eq!(second.observations[0].source.bytes, 54..120);
    assert_eq!(second.observations[0].source.number, 2);
    let [_, done] = read_logs(
        &root,
        [previous.next, second.next],
        ReadLimits::default(),
        || false,
    );
    assert_eq!(done.next, second.next);
    assert!(done.observations.is_empty());
    drop(root);
    fixture.cleanup()
}

#[test]
fn bom_multibyte_and_line_endings_are_independent_of_block_size() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F00)?;
    let mut previous = [b"\xef\xbb\xbf".as_slice(), START].concat();
    previous.extend_from_slice(b"incomplete multibyte \xe4\r");
    let utf8 = "[2032-01-02 20:00:00] AppID 81000101 adding PID 4102 as a tracked process 中文\r\n"
        .as_bytes();
    let mut current = [utf8, &STOP[..64], b"\n", b"\xef\xbb\xbf", START].concat();
    current.extend_from_slice(STOP);
    fixture.sandbox.write(PREVIOUS, &previous)?;
    fixture.sandbox.write(CURRENT, &current)?;
    let root = open_root(&fixture)?;
    for size in [1, 2, 7, 16 * 1024] {
        let limits = ReadLimits::new(size, 1024, 32).unwrap();
        let [p, c] = read_logs(&root, [ReadPosition::default(); 2], limits, || false);
        assert_eq!(p.status, ReadStatus::WaitingForLineEnd);
        assert_eq!(p.next.offset, 57);
        assert_eq!(p.observations[0].source.bytes, 0..57);
        assert_eq!(p.inspected_end, 80);
        assert_eq!(c.status, ReadStatus::Complete);
        assert_eq!(c.next.offset, 270);
        assert_eq!(c.complete_lines, 4);
        assert_eq!(c.classifications.get(&Class::Other), Some(&1));
        assert_eq!(c.observations.len(), 3);
        assert_eq!(c.observations[0].action, Action::Add { pid: 4102 });
        assert_eq!(c.observations[0].source.bytes, 0..82);
        assert_eq!(c.observations[1].source.bytes, 82..147);
        assert_eq!(c.observations[2].source.number, 4);
    }
    drop(root);
    fixture.cleanup()
}

fn snapshot(length: usize) -> FileSnapshot {
    FileSnapshot {
        length: length as u64,
        identity: None,
    }
}

#[test]
fn malformed_and_long_lines_are_bounded_and_classified() {
    let long = vec![b'x'; 5000];
    let bytes = [b"\n\xff\n".as_slice(), &long, b"\nother\n", START, &long].concat();
    let end = bytes.len() - long.len();
    for size in [1, 2, 7, 16 * 1024] {
        let limited = ReadLimits::new(size, 64, 16).unwrap();
        let result = read_snapshot(
            &mut Cursor::new(&bytes),
            LogRole::Previous,
            snapshot(bytes.len()),
            ReadPosition::default(),
            limited,
            || false,
        );
        assert_eq!(result.next.offset, end as u64);
        assert_eq!(result.inspected_end, bytes.len() as u64);
        assert_eq!(result.complete_lines, 5);
        assert_eq!(result.observations.len(), 1);
        assert_eq!(result.oversized_lines, 1);
        assert_eq!(result.classifications[&Class::Other], 2);
        assert_eq!(result.classifications[&Class::InvalidEncoding], 1);
        assert_eq!(
            result.complete_lines,
            result.observations.len()
                + result.oversized_lines
                + result.classifications.values().sum::<usize>()
        );
        assert!(result.max_buffered_line_bytes <= 64);
        assert_eq!(result.status, ReadStatus::WaitingForLineEnd);
    }
    for source in [
        b"\xff\xfe[\0\n\0".as_slice(),
        b"\xfe\xff\0[\0\n",
        b"\0\0\xfe\xff\0\0\0\n",
    ] {
        let result = read_snapshot(
            &mut Cursor::new(source),
            LogRole::Current,
            snapshot(source.len()),
            ReadPosition::default(),
            ReadLimits::default(),
            || false,
        );
        assert_eq!(result.status, ReadStatus::UnsupportedEncoding);
        assert_eq!(result.next, ReadPosition::default());
        assert_eq!(result.complete_lines, 0);
    }
    let lines = [START, STOP].concat();
    let result = read_snapshot(
        &mut Cursor::new(&lines),
        LogRole::Current,
        snapshot(lines.len()),
        ReadPosition::default(),
        ReadLimits::new(7, 64, 1).unwrap(),
        || false,
    );
    assert_eq!(result.status, ReadStatus::BatchLimit);
    assert_eq!(result.next.offset, 54);
}

#[test]
fn windows_allows_append_rename_and_recreate_while_reader_is_open() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F05)?;
    let root = open_root(&fixture)?;
    let path = fixture.sandbox.path(CURRENT)?;
    let mut writer = OpenOptions::new().append(true).share_mode(7).open(&path)?;
    let directory = root.open_directory(OsStr::new("logs")).unwrap();
    let mut old =
        LogFile::open(&directory, LogRole::Current).expect("shared append handle prevented a read");
    let identity = old
        .snapshot()
        .identity
        .expect("native file identity not available");
    assert_eq!(old.snapshot().length, 54);
    writer.write_all(b"unknown append\n")?;
    fixture.advance()?;
    let held = old.read(ReadPosition::default(), ReadLimits::default(), || false);
    assert_eq!((held.next.offset, held.complete_lines), (54, 1));
    let [previous, current] = open_logs(&root);
    let mut previous = previous.expect("previous generation missing after rename");
    let mut current = current.expect("new generation missing after recreation");
    assert_eq!(previous.snapshot().identity, Some(identity));
    assert!(current.snapshot().identity.is_some_and(|id| id != identity));
    assert_eq!(previous.snapshot().length, 69);
    assert_eq!(current.snapshot().length, 177);
    let p = previous.read(ReadPosition::default(), ReadLimits::default(), || false);
    let c = current.read(ReadPosition::default(), ReadLimits::default(), || false);
    assert_eq!((p.complete_lines, c.complete_lines), (2, 3));
    assert_eq!(p.observations[0].source.role, LogRole::Previous);
    assert_eq!(c.observations[0].source.role, LogRole::Current);
    drop((writer, old, previous, current, directory, root));
    drop(OpenOptions::new().read(true).share_mode(0).open(&path)?);
    fixture.sandbox.check_sentinel()?;
    fixture.cleanup()
}

struct BrokenRead<'a> {
    bytes: Cursor<&'a [u8]>,
    fail_at: u64,
}

impl Read for BrokenRead<'_> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let remaining = self.fail_at.saturating_sub(self.bytes.position());
        if remaining == 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let allowed = output.len().min(remaining as usize);
        self.bytes.read(&mut output[..allowed])
    }
}

impl Seek for BrokenRead<'_> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.bytes.seek(position)
    }
}

#[test]
fn sharing_failure_interruption_and_cancellation_keep_retry_positions() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::F01)?;
    let path = fixture.sandbox.path(CURRENT)?;
    let lock = OpenOptions::new().read(true).share_mode(0).open(&path)?;
    let [p, c] = scan(&fixture)?;
    assert_eq!(p.observations.len(), 1);
    assert_eq!(
        c.status,
        ReadStatus::Unavailable(PathIssue::SharingConflict)
    );
    assert_eq!(c.next, ReadPosition::default());
    drop(lock);
    let [_, retry] = scan(&fixture)?;
    assert_eq!(retry.observations.len(), 2);
    drop(OpenOptions::new().read(true).share_mode(0).open(&path)?);
    fixture.cleanup()?;

    let bytes = [START, STOP].concat();
    let limits = ReadLimits::new(1, 1024, 10).unwrap();
    let mut broken = BrokenRead {
        bytes: Cursor::new(&bytes),
        fail_at: 58,
    };
    let expected = snapshot(bytes.len());
    let read = read_snapshot(
        &mut broken,
        LogRole::Current,
        expected,
        ReadPosition::default(),
        limits,
        || false,
    );
    assert_eq!(read.status, ReadStatus::Interrupted);
    assert_eq!(
        (read.next.offset, read.inspected_end, read.complete_lines),
        (54, 58, 1)
    );
    let retry = read_snapshot(
        &mut Cursor::new(&bytes),
        LogRole::Current,
        expected,
        read.next,
        limits,
        || false,
    );
    assert_eq!(retry.next.offset, 120);
    let mut cancel_checks = 0;
    let cancelled = read_snapshot(
        &mut Cursor::new(&bytes),
        LogRole::Current,
        expected,
        ReadPosition::default(),
        limits,
        || {
            cancel_checks += 1;
            cancel_checks > 55
        },
    );
    assert_eq!(cancelled.status, ReadStatus::Cancelled);
    assert_eq!(cancelled.next.offset, 54);
    let truncated = read_snapshot(
        &mut Cursor::new(START),
        LogRole::Current,
        expected,
        ReadPosition::default(),
        limits,
        || false,
    );
    assert_eq!(truncated.status, ReadStatus::Interrupted);
    assert_eq!(truncated.next.offset, 54);
    let invalid = read_snapshot(
        &mut Cursor::new(&bytes),
        LogRole::Current,
        expected,
        ReadPosition {
            offset: 53,
            next_line: 2,
        },
        limits,
        || false,
    );
    assert_eq!(invalid.status, ReadStatus::InvalidPosition);
    Ok(())
}

#[test]
fn f07_reads_without_copying_or_exposing_source_data() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::F07)?;
    let before = fixture.sandbox.snapshot()?;
    let marker = fixture.marker.as_deref().expect("missing privacy control");
    let input = &before[Path::new(CURRENT)];
    assert!(
        input
            .windows(marker.len())
            .any(|part| part == marker.as_bytes())
    );
    let sources = scan(&fixture)?;
    assert_eq!(sources[1].classifications.get(&Class::Other), Some(&1));
    assert!(sources[1].observations.is_empty());
    let summary = format!("{sources:?}");
    assert!(!summary.contains(marker), "reader leaked source text");
    assert!(
        !summary.contains(&*fixture.sandbox.root().to_string_lossy()),
        "reader leaked source path"
    );
    assert!(
        fixture.sandbox.snapshot()? == before,
        "reading changed source files"
    );
    fixture.sandbox.check_sentinel()?;
    fixture.cleanup()
}
