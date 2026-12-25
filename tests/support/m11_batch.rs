//! Exercise everyday selection through the foreground owner and real loopback
//! editor. The launch URL stays on the private handoff, never in test output.
use super::*;

fn point(seconds: i64, source: TimeSource) -> Endpoint {
    // 17 December 2026 at 09:00 in UTC+10, the start of W18's two-day slice.
    let utc = 1_797_462_000_000_000 + seconds * 1_000_000;
    Endpoint {
        local: Some(clock::civil_clock(utc + 600 * clock::MINUTE).unwrap()),
        utc_micros: Some(utc),
        offset_minutes: Some(600),
        source,
        precision: Precision::Second,
        zone: Some((
            domain::ZoneKind::Windows,
            "E. Australia Standard Time".into(),
        )),
        daylight: None,
    }
}

fn extra_rows(db: &mut Store, short: bool) {
    let mut rows = Vec::new();
    for (i, name) in ["XXGame A", "XXGame B", "XXGame C", "XXGame D"]
        .into_iter()
        .enumerate()
    {
        db.insert_game(&Game {
            app: collection::log_events::AppIdentity::Steam(81_000_101 + i as u32),
            known_name: Some((name.into(), NameOrigin::Manifest)),
            alias: None,
        })
        .unwrap();
    }
    // Keep W18 starts in minutes, change only the six durations to seconds.
    for (game, start, seconds) in [
        (0, 0, 75),
        (1, 75, 90),
        (2, 165, 45),
        (0, 1440, 150),
        (1, 1590, 75),
        (3, 1665, 30),
    ] {
        let mut row = writer::original([rows.len() as u8 + 1; 16]);
        row.app = collection::log_events::AppIdentity::Steam(81_000_101 + game);
        row.values.start = Some(point(start * 60, TimeSource::Estimated));
        row.values.end = Some(point(start * 60 + seconds, TimeSource::Estimated));
        rows.push(row);
    }
    if short {
        // Nine newer excluded records keep some candidates off the first page
        // even after the one-minute filter. None overlaps a candidate.
        for n in 0..9 {
            let mut row = writer::original([n + 7; 16]);
            let start = (1440 + 420 + 2 * i64::from(n)) * 60;
            row.values.start = Some(point(start, TimeSource::Observed));
            row.values.end = Some(point(start + 90, TimeSource::Observed));
            row.values.excluded = true;
            rows.push(row);
        }
    } else {
        rows[1].values.start.as_mut().unwrap().source = TimeSource::Observed;
        rows[1].values.end.as_mut().unwrap().source = TimeSource::Observed;
        rows[2].values.excluded = true;
        rows[3].values.end = None;
        rows[3].values.completeness = domain::Completeness::MissingEnd;
        rows[4].values.completeness = domain::Completeness::Conflict;
        rows[5].values.start.as_mut().unwrap().utc_micros = None;
        db.test_runtime_write()
            .unwrap()
            .stage_open(&writer::open([88; 16]))
            .unwrap()
            .commit()
            .unwrap();
    }
    assert_eq!(db.test_report_batch(&rows).unwrap(), rows.len());
}

fn run(kind: &'static str) -> io::Result<()> {
    let (f, target) = input()?;
    let mut db = f.initial();
    match kind {
        "mixed" | "short" => extra_rows(&mut db, kind == "short"),
        "large" => estimates(&mut db, "large"),
        _ => estimates(&mut db, "welcome"),
    }
    db.language(1).unwrap();
    if kind != "locales" {
        db.guide(1).unwrap();
        db.guide(4).unwrap();
    }
    drop(db);
    let mut b = backend(&f);
    let (tx, rx) = mpsc::channel();
    b.launch = Some(tx);
    let root = f.parent();
    let worker = thread::spawn(move || resident::foreground(&root, b));
    let url = rx
        .recv_timeout(Duration::from_secs(60))
        .expect("foreground launch");
    let explicit = if kind == "locales" {
        resident::dashboard(&f.parent()).unwrap();
        Some(rx.recv_timeout(LIMIT).expect("explicit launch"))
    } else {
        None
    };
    let mut db = Store::open_read_only(&f.parent()).unwrap();
    let receipts = |db: &mut Store| {
        [
            "revisions",
            "review_members",
            "review_batches",
            "write_requests",
        ]
        .map(|table| writer::count(db, table))
    };
    let before = receipts(&mut db);
    assert_eq!(&before[..3], &[0, 0, 0]);
    drop(db);
    let mut child = Command::new("node")
        .arg("tests/report/m11-batch.cjs")
        .current_dir(sandbox::test_source()?)
        .stdin(Stdio::piped())
        .spawn()?;
    writeln!(
        child.stdin.take().unwrap(),
        "{}",
        json!({"kind":kind,"url":url,"explicit":explicit,"file":target.0})
    )?;
    assert!(child.wait()?.success(), "batch {kind}");
    until(|| worker.is_finished());
    assert_eq!(worker.join().unwrap(), Ok(()));
    assert!(rx.try_recv().is_err());

    let mut db = Store::open_read_only(&f.parent()).unwrap();
    let (n, batches) = match kind {
        "large" => (10001, 2),
        "short" => (4, 1),
        "mixed" => (1, 1),
        _ => (0, 0),
    };
    assert_eq!(receipts(&mut db), [n, n, batches, before[3] + n]);
    if kind == "short" || kind == "mixed" {
        let expected: &[u8] = if kind == "short" { &[1, 2, 4, 5] } else { &[1] };
        for id in 1..=if kind == "short" { 15 } else { 6 } {
            let (revision, _) = db.current_session([id; 16]).unwrap();
            assert_eq!(revision, i64::from(expected.contains(&id)), "record {id}");
        }
    }
    println!("M11 batch {kind} revisions={n} receipts_delta={n} groups={batches}");
    Ok(())
}

#[test]
fn m11j1_mixed() -> io::Result<()> {
    run("mixed")
}

#[test]
fn m11j1_daily() -> io::Result<()> {
    run("daily")
}

#[test]
fn m11j1_short() -> io::Result<()> {
    run("short")
}

#[test]
fn m11j1_locales() -> io::Result<()> {
    run("locales")
}

#[test]
fn m11j1_large() -> io::Result<()> {
    run("large")
}
