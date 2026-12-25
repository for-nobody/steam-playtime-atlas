//! Real foreground dispatch and IPC. Only the browser launch is captured.
use super::*;
use domain::{Endpoint, Game, NameOrigin, Precision, TimeSource};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use timing::clock;

fn seed(w: &mut Store) {
    let point = |second, source| {
        // Historical activity spanning midnight, well before the report week.
        let utc = 1_718_024_400_000_000i64 + second * 1_000_000i64;
        Endpoint {
            local: Some(clock::civil_clock(utc + 600 * clock::MINUTE).unwrap()),
            utc_micros: Some(utc),
            offset_minutes: Some(600),
            source,
            precision: Precision::Second,
            zone: None,
            daylight: None,
        }
    };
    let games = [
        writer::APP,
        collection::log_events::AppIdentity::Steam(81000102),
    ];
    for (app, name) in games.into_iter().zip(["XXGame A", "XXGame B"]) {
        w.insert_game(&Game {
            app,
            known_name: Some((name.into(), NameOrigin::Manifest)),
            alias: None,
        })
        .unwrap();
    }
    let rows: Vec<_> = [(0i64, 3600i64), (1800, 5400), (2700, 7200), (7200, 7200)]
        .into_iter()
        .enumerate()
        .map(|(i, (a, b))| {
            let mut row = writer::original([i as u8 + 1; 16]);
            row.app = games[i / 2];
            row.values.start = Some(point(
                a,
                if i == 0 {
                    TimeSource::Observed
                } else {
                    TimeSource::Estimated
                },
            ));
            row.values.end = Some(point(
                b,
                match i {
                    0 => TimeSource::Observed,
                    1 => TimeSource::Recovered,
                    _ => TimeSource::Estimated,
                },
            ));
            row
        })
        .collect();
    w.test_report_batch(&rows).unwrap();
}
struct Clean(std::path::PathBuf);
impl Drop for Clean {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn input() -> io::Result<(vault::Fixture, Clean)> {
    let mut f = vault::Fixture::new()?;
    f.0.write(P, b"")?;
    f.0.write(C, b"")?;
    let target = Clean(lifecycle::data_directory(&f.parent()).join(report::publish::NAME));
    Ok((f, target))
}
fn backend(f: &vault::Fixture) -> WindowsBackend {
    WindowsBackend::new(f.parent(), Some(f.0.path("Steam Root").unwrap())).with_reports()
}
fn launch(f: &vault::Fixture, kind: &str, lang: u8) -> io::Result<()> {
    let mut backend = backend(f);
    let (tx, rx) = mpsc::channel();
    backend.launch = Some(tx);
    let rounds = Arc::new(AtomicUsize::new(0));
    backend.rounds = Some(rounds.clone());
    let root = f.parent();
    let worker = thread::spawn(move || resident::foreground(&root, backend));
    let url = rx.recv_timeout(LIMIT).expect("missing launch");
    let target = lifecycle::data_directory(&f.parent()).join(report::publish::NAME);
    assert!(target.is_file());
    if kind == "file" || kind == "fallback" {
        assert!(url.starts_with("file:"));
        assert_eq!(url.ends_with("#readonly"), kind == "fallback");
    } else {
        assert!(url.starts_with("http://127.0.0.1:"));
        let mut db = Store::open_read_only(&f.parent()).unwrap();
        let before = writer::count(&mut db, "revisions");
        if kind == "full" {
            assert_eq!(before, 0);
            resident::foreground(&f.parent(), self::backend(f)).unwrap();
            assert!(rx.try_recv().is_err());
        }
        drop(db);
        let mut child = Command::new("node")
            .arg("tests/report/startup.cjs")
            .current_dir(sandbox::test_source()?)
            .stdin(Stdio::piped())
            .spawn()?;
        writeln!(
            child.stdin.take().unwrap(),
            "{}",
            json!({"url":url,"kind":kind,"lang":lang,"file":target})
        )?;
        assert!(child.wait()?.success(), "startup {kind}, language {lang}");
        until(|| worker.is_finished());
        let mut db = Store::open_read_only(&f.parent()).unwrap();
        let n = writer::count(&mut db, "revisions");
        match kind {
            "full" | "resume" => {
                assert_eq!(n, 3);
                assert_eq!(db.display().unwrap().guide, 3);
                assert_eq!(
                    writer::count(&mut db, "review_batches"),
                    if before == 0 { 1 } else { 2 }
                );
            }
            "partial" => {
                assert_eq!(n, 1);
                assert_eq!(db.display().unwrap().guide, 2);
            }
            "later" => {
                assert_eq!(n, before);
                assert_eq!(db.display().unwrap().guide, 2);
            }
            "off" => {
                assert_eq!(n, before);
                assert_eq!(db.display().unwrap().guide, 4);
            }
            _ => assert_eq!(n, before),
        }
    }
    assert_eq!(worker.join().unwrap(), Ok(()));
    assert_eq!(rounds.load(Ordering::SeqCst), 1);
    assert!(rx.try_recv().is_err());
    println!("S13 {kind} language={lang} sync=1 launches=1");
    Ok(())
}
#[test]
fn m10e_first_foreground() -> io::Result<()> {
    for lang in 1..=4 {
        let (mut f, _clean) = input()?;
        let mut w = if lang == 2 {
            Store::test_initialize_v1(&f.parent()).unwrap()
        } else {
            f.initial()
        };
        seed(&mut w);
        if lang != 2 {
            w.language(lang).unwrap();
        }
        drop(w);
        if lang == 3 {
            resident::short(&f.parent(), false, Some(f.0.path("Steam Root")?)).unwrap();
            resident::short(&f.parent(), true, None).unwrap();
            assert_eq!(
                Store::open_read_only(&f.parent())
                    .unwrap()
                    .display()
                    .unwrap()
                    .guide,
                0
            );
        }
        if lang == 2 {
            let path = lifecycle::data_directory(&f.parent()).join(report::publish::NAME);
            let old = b"<!doctype html><!--PlaytimeAtlas format-1--><title>XXGame A</title>";
            fs::write(&path, old)?;
            f.0.write("work/previous.html", old)?;
            let copy = f.0.path("work/previous.html")?;
            resident::short(&f.parent(), true, None).unwrap();
            assert_eq!(fs::read(&copy)?, old);
            assert_ne!(fs::read(&path)?, old);
        }
        launch(&f, "full", lang)?;
        launch(&f, "file", lang)?;
    }
    Ok(())
}
#[test]
fn m10e_remaining() -> io::Result<()> {
    let (f, _clean) = input()?;
    launch(&f, "file", 1)?;
    let mut db = Store::open_write(&f.parent()).unwrap();
    assert_eq!(db.display().unwrap().guide, 0);
    db.language(1).unwrap();
    seed(&mut db);
    drop(db);
    for kind in ["close", "later", "partial", "resume", "file"] {
        launch(&f, kind, 1)?;
    }
    Ok(())
}
#[test]
fn m10e_fallback_and_dismiss() -> io::Result<()> {
    let (f, _clean) = input()?;
    let mut w = f.initial();
    seed(&mut w);
    w.language(1).unwrap();
    drop(w);
    let mut b = backend(&f);
    assert_eq!(
        b.open_editor_with(&Control::new(|| {}), |_| false),
        Err(resident::Issue::Browser)
    );
    assert!(!b.editing());
    let mut b = backend(&f);
    b.fail_bind = true;
    let (tx, rx) = mpsc::channel();
    b.launch = Some(tx);
    resident::foreground(&f.parent(), b).unwrap();
    assert!(rx.recv_timeout(LIMIT).unwrap().ends_with("#readonly"));
    assert!(rx.try_recv().is_err());
    assert_eq!(
        Store::open_read_only(&f.parent())
            .unwrap()
            .display()
            .unwrap()
            .guide,
        1
    );
    launch(&f, "off", 1)?;
    launch(&f, "file", 1)?;
    Ok(())
}

#[test]
fn m10e_tray_paused() -> io::Result<()> {
    let (f, _clean) = input()?;
    let root = f.parent();
    let mut w = f.initial();
    seed(&mut w);
    drop(w);
    let scope = Scope::open(&root).unwrap();
    let Claim::Owner(owner) = scope.claim().unwrap() else {
        panic!("owner")
    };
    let control = Control::new(|| {});
    control.set_icon(true);
    let _pipe = owner.listen(control.clone()).unwrap();
    let (tx, rx) = mpsc::channel();
    let mut b = backend(&f);
    b.launch = Some(tx);
    let worker = Worker::spawn(control.clone(), b)?;
    until(|| control.snapshot().last_complete.is_some());
    assert!(rx.try_recv().is_err());
    control.submit(41, Action::Pause);
    until(|| control.snapshot().phase == Phase::Paused);
    let display = || Store::open_read_only(&root).unwrap().display().unwrap();
    let state = || Store::open_read_only(&root).unwrap().state().unwrap();
    let before = state();
    assert_eq!(display().guide, 0);
    for n in 1..=4 {
        let action = Action::Language(n);
        control.submit(n.into(), action);
        until(|| control.reply(n.into(), action) == Some(Reply::Completed));
        assert_eq!(display().locale, n);
    }
    assert_eq!(control.submit(42, Action::ReviewHistory), Reply::Accepted);
    let url = rx.recv_timeout(LIMIT).unwrap();
    let (host, auth) = redeem(&url)?;
    assert_eq!(
        editor_call(host, "snapshot", json!({}), Some(&auth))?["restricted"],
        true
    );
    assert_eq!(display().guide, 0);
    let source = backend(&f);
    let client = root.clone();
    thread::spawn(move || resident::foreground(&client, source))
        .join()
        .unwrap()
        .unwrap();
    assert!(rx.try_recv().is_err());
    let start = Instant::now();
    editor_call(host, "guide", json!({"state":2}), Some(&auth))?;
    until(|| !listening(host));
    println!(
        "S13 tray paused guide close_ms={}",
        start.elapsed().as_millis()
    );
    assert_eq!(control.snapshot().phase, Phase::Paused);
    assert!(before == state());
    control.submit(43, Action::Exit);
    worker.join().unwrap();
    Ok(())
}
