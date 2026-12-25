//! Private control pipe for the test driver. No URL, headers, or payloads on argv.
use super::*;
use report::{
    publish::Publisher,
    server::{Launch, Server},
};
use std::os::windows::fs::OpenOptionsExt;
use std::sync::mpsc;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    time::Instant,
};

fn driver(case: &str) -> io::Result<()> {
    let ui = case == "ui";
    let (mut fixture, mut db) = if ui { v01()? } else { basic()? };
    db.language(1).unwrap();
    let parent = fixture.parent();
    let mut publisher = Publisher::default();
    let target = publisher
        .publish(&parent, request(&evidence(&db), &calendar()), true)
        .unwrap();
    struct ReportGuard(std::path::PathBuf);
    impl Drop for ReportGuard {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let _guard = ReportGuard(target.clone());
    let old_page = fs::read(&target)?;
    let before = audit(&mut db);
    let copy = if ui {
        fixture.0.write("work/previous.html", &old_page)?;
        fixture.0.path("work/previous.html")?
    } else {
        target.clone()
    };
    let mut locked_before = None;
    let mut committed = None;
    let mut barrier = None;
    let mut observations = 0;
    let (server, first) = Server::launch(|| {}, Launch::Explicit).unwrap();
    let mut child = Command::new("node")
        .arg("tests/report/editor.cjs")
        .arg(case)
        .current_dir(crate::sandbox::test_source()?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let start = Instant::now();
    let mut held = None;
    let mut lock = None;
    let mut phase = String::new();
    let mut done = false;
    let mut frozen = None;
    let result = (|| -> io::Result<()> {
        writeln!(
            input,
            "{}",
            serde_json::json!({"url":first,"file":target,"copy":copy})
        )?;
        loop {
            if start.elapsed() > Duration::from_secs(if ui { 80 } else { 40 }) {
                break;
            }
            if let Ok(event) = rx.try_recv() {
                let response = match event.as_str() {
                    "open" => server.issue_as(Launch::Explicit).unwrap(),
                    "limit" => {
                        assert!(server.issue_as(Launch::Explicit).is_err());
                        "ok".into()
                    }
                    "hold" => {
                        frozen = Some(audit(&mut db));
                        "ok".into()
                    }
                    "release" => {
                        frozen = None;
                        "ok".into()
                    }
                    "cancelled" | "stale" => {
                        let expected = if event == "stale" {
                            barrier.as_ref().unwrap()
                        } else {
                            &before
                        };
                        assert!(&audit(&mut db) == expected);
                        observations += 1;
                        "ok".into()
                    }
                    "v1" | "v2" | "undo" => {
                        numeric(&event, &reread(&mut db, 321));
                        let n = match event.as_str() {
                            "v1" => 1,
                            "v2" => 2,
                            _ => 3,
                        };
                        assert_eq!(
                            writer::count(&mut db, "revisions"),
                            before.0[5].len() as i64 + n
                        );
                        assert_eq!(
                            writer::count(&mut db, "write_requests"),
                            before.0[10].len() as i64 + n
                        );
                        observations += 1;
                        "ok".into()
                    }
                    "race" => {
                        assert_eq!(reread(&mut db, 321).duration, Some(27901 * SECOND));
                        barrier = Some(audit(&mut db));
                        "ok".into()
                    }
                    "suggest1" | "suggest2" => {
                        let row = read(&mut db)
                            .rows
                            .into_iter()
                            .find(|r| r.row.id == id(321))
                            .unwrap()
                            .row;
                        let end = resolve(
                            local(2032, 3, 27, 2, if event == "suggest1" { 10 } else { 20 }),
                            Precision::Second,
                            Evidence {
                                utc: None,
                                offset: Some(600),
                                zone: None,
                                source: TimeSource::Observed,
                            },
                            &SyntheticRules,
                        )
                        .unwrap()
                        .endpoint;
                        db.add_suggestion(Suggestion {
                            id: id(if event == "suggest1" { 1501 } else { 1502 }),
                            session: id(321),
                            basis_revision: row.revision,
                            rule_version: if event == "suggest1" { 1 } else { 2 },
                            candidate: &amended(&row.values, end),
                        })
                        .unwrap();
                        "ok".into()
                    }
                    "lock" => {
                        assert_eq!(writer::count(&mut db, "suggestion_decisions"), 2);
                        assert_eq!(reread(&mut db, 321).duration, Some(4800 * SECOND));
                        locked_before =
                            Some((fs::read(&target)?, writer::count(&mut db, "revisions")));
                        observations += 1;
                        lock = Some(
                            fs::OpenOptions::new()
                                .read(true)
                                .share_mode(1)
                                .open(&target)?,
                        );
                        "ok".into()
                    }
                    "unlock" => {
                        let (ref page, n) = *locked_before.as_ref().unwrap();
                        assert!(&fs::read(&target)? == page);
                        assert_eq!(writer::count(&mut db, "revisions"), n + 1);
                        assert_eq!(reread(&mut db, 321).duration, Some(5400 * SECOND));
                        committed = Some(audit(&mut db));
                        drop(lock.take());
                        "ok".into()
                    }
                    "done" => {
                        done = true;
                        break;
                    }
                    "stop" => {
                        server.stop();
                        "ok".into()
                    }
                    s if s.starts_with("phase ") => {
                        if s[6..]
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                        {
                            phase = s[6..].into();
                        }
                        "ok".into()
                    }
                    s if s.starts_with("advance ") => {
                        server.advance(s[8..].parse().unwrap());
                        "ok".into()
                    }
                    _ => return Err(io::Error::other("unknown test event")),
                };
                writeln!(input, "{response}")?;
            }
            if child.try_wait()?.is_some_and(|status| !status.success()) {
                break;
            }
            if frozen.is_some() {
                if held.is_none()
                    && let Some(job) = server.next(Duration::from_millis(4))
                {
                    held = Some(job);
                    writeln!(input, "held")?;
                }
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            if let Some(job) = held
                .take()
                .or_else(|| server.next(Duration::from_millis(5)))
            {
                let ev = evidence(&db);
                server.process(job, &parent, request(&ev, &calendar()), 1, || {
                    publisher
                        .publish(&parent, request(&evidence(&db), &calendar()), true)
                        .is_ok()
                });
            }
        }
        Ok(())
    })();
    drop(input);
    let deadline = Instant::now() + Duration::from_secs(3);
    while child.try_wait()?.is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    if child.try_wait()?.is_none() {
        child.kill()?;
    }
    let status = child.wait()?;
    reader.join().unwrap();
    drop(lock);
    let latest = fs::read(&target)?;
    fs::remove_file(&target)?;
    result?;
    assert!(done && status.success(), "driver {case} last phase {phase}");
    assert!(!server.active());
    if case == "c1" {
        assert_eq!(writer::count(&mut db, "revisions"), 1);
        assert_eq!(writer::count(&mut db, "write_requests"), 1);
        assert_eq!(reread(&mut db, 1).duration, Some(10800 * SECOND));
        assert_ne!(old_page, latest);
    } else if ui {
        assert_eq!(observations, 6);
        assert!(committed == Some(audit(&mut db)));
        assert!(latest != locked_before.unwrap().0 && fs::read(copy)? == old_page);
        assert!(before.0[9] == image(&mut db)[9]);
        assert!(
            latest
                == report::render::document(&report::render::payload(&read(&mut db).report))
                    .as_bytes()
        );
        println!(
            "M8D-02 verified v0-v3 race decisions=2 cursors=unchanged M8D-03 verified locked rebuild=1"
        );
    } else {
        assert!(before == audit(&mut db) && old_page == latest);
    }
    println!(
        "driver {case} verified {phase} wall_ms={}",
        start.elapsed().as_millis()
    );
    Ok(())
}
#[test]
fn m8c_01_grants() -> io::Result<()> {
    driver("c1")
}
#[test]
fn m8c_02_boundary() -> io::Result<()> {
    driver("c2")
}
#[test]
fn m8c_03_limits() -> io::Result<()> {
    for case in ["c3", "idle", "maximum", "all"] {
        driver(case)?;
    }
    Ok(())
}
#[test]
fn m8d_02_03_browser() -> io::Result<()> {
    driver("ui")
}
