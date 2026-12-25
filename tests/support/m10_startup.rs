//! Real foreground dispatch and IPC. Only the browser launch is captured.
use super::*;
use domain::{Endpoint, Game, NameOrigin, Precision, TimeSource};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use timing::clock;
#[path = "m11_batch.rs"]
mod m11_batch;
#[path = "m11_entry.rs"]
mod m11_entry;
#[path = "v01.rs"]
mod v01;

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
    let mut b = if kind == "missing" {
        WindowsBackend::new(f.parent(), Some(f.0.path("Steam Root")?.join("absent"))).with_reports()
    } else {
        backend(f)
    };
    if kind == "fallback" {
        // Exercise both the listener failure and the browser handoff failure.
        b.fail_bind = Store::open_read_only(&f.parent())
            .unwrap()
            .display()
            .unwrap()
            .guide
            == 0;
        b.fail_browser = !b.fail_bind;
    }
    let (tx, rx) = mpsc::channel();
    b.launch = Some(tx);
    let rounds = Arc::new(AtomicUsize::new(0));
    b.rounds = Some(rounds.clone());
    let root = f.parent();
    let started = Instant::now();
    let worker = thread::spawn(move || resident::foreground(&root, b));
    let url = rx.recv_timeout(LIMIT).expect("missing launch");
    let dispatch = started.elapsed().as_millis();
    let target = lifecycle::data_directory(&f.parent()).join(report::publish::NAME);
    assert!(target.is_file());
    let mut db = Store::open_read_only(&f.parent()).unwrap();
    let before = writer::count(&mut db, "revisions");
    let history = writer::image(&mut db);
    let display = db.display().unwrap();
    drop(db);
    let host = if kind == "fallback" {
        assert!(url.starts_with("file:") && url.ends_with("#readonly"));
        until(|| worker.is_finished());
        None
    } else {
        let (host, _) = url
            .strip_prefix("http://")
            .unwrap()
            .split_once("/#")
            .unwrap();
        assert!(host.starts_with("127.0.0.1:") && listening(host));
        if kind == "full" {
            assert_eq!(before, 0);
        }
        if matches!(kind, "full" | "v01" | "browse") {
            resident::foreground(&f.parent(), backend(f)).unwrap();
            assert!(rx.try_recv().is_err());
        }
        Some(host)
    };
    let mut child = Command::new("node")
        .arg("tests/report/startup.cjs")
        .current_dir(sandbox::test_source()?)
        .stdin(Stdio::piped())
        .spawn()?;
    writeln!(
        child.stdin.take().unwrap(),
        "{}",
        json!({"url":url,"kind":kind,"lang":lang,"file":target,"dispatch":dispatch,"host":started.elapsed().as_millis()})
    )?;
    assert!(child.wait()?.success(), "startup {kind}, language {lang}");
    until(|| worker.is_finished());
    assert_eq!(worker.join().unwrap(), Ok(()));
    assert!(host.is_none_or(|host| !listening(host)));
    let mut db = Store::open_read_only(&f.parent()).unwrap();
    let n = writer::count(&mut db, "revisions");
    match kind {
        "p3" => {
            let mut key = [0; 16];
            key[..2].copy_from_slice(&321_u16.to_be_bytes());
            assert_eq!(n, before + 1);
            let revision = db.revision(key, 1).unwrap();
            let (version, values) = db.current_session(key).unwrap();
            assert_eq!(version, 1);
            assert!(revision.before.start == values.start && revision.before.end.is_none());
            assert_eq!(
                values.end.unwrap().utc_micros.unwrap() - values.start.unwrap().utc_micros.unwrap(),
                465 * clock::MINUTE
            );
        }
        "welcome" | "large" | "undated" | "zero" => {
            let expected = match kind {
                "welcome" => 18,
                "large" => 10001,
                "zero" => 1,
                _ => 3,
            };
            assert_eq!(n, expected);
            assert_eq!(db.display().unwrap().guide, 3);
            assert_eq!(
                writer::count(&mut db, "review_batches"),
                if kind == "large" { 2 } else { 1 }
            );
        }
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
        "empty" | "missing" | "browse" | "v01" | "fallback" => {
            assert!(writer::image(&mut db) == history);
            assert_eq!(display.guide, db.display().unwrap().guide);
            assert_eq!(display.boundary, db.display().unwrap().boundary);
        }
        "close" => assert_eq!(n, before),
        _ => panic!("unknown launch scenario"),
    }
    assert_eq!(rounds.load(Ordering::SeqCst), 1);
    assert!(rx.try_recv().is_err());
    println!(
        "S13 {kind} language={lang} sync=1 launches=1 dispatch_ms={dispatch} revisions={n} closed=true"
    );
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
        launch(&f, "browse", lang)?;
        if lang == 1 {
            launch(&f, "missing", lang)?;
        }
    }
    Ok(())
}
#[test]
fn m10e_remaining() -> io::Result<()> {
    let (f, _clean) = input()?;
    launch(&f, "empty", 1)?;
    let mut db = Store::open_write(&f.parent()).unwrap();
    assert_eq!(db.display().unwrap().guide, 0);
    db.language(1).unwrap();
    seed(&mut db);
    drop(db);
    for kind in ["close", "later", "partial", "resume", "browse"] {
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
    launch(&f, "fallback", 1)?;
    assert_eq!(
        Store::open_read_only(&f.parent())
            .unwrap()
            .display()
            .unwrap()
            .guide,
        1
    );
    launch(&f, "off", 1)?;
    launch(&f, "browse", 1)?;
    launch(&f, "fallback", 1)?;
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
    let browse = editor_call(host, "guide", json!({"state":2}), Some(&auth))?;
    assert!(auth["token"] != browse["token"] && auth["csrf"] != browse["csrf"]);
    let snapshot = editor_call(host, "snapshot", json!({}), Some(&browse))?;
    assert_eq!(snapshot["mode"], "browse");
    assert_eq!(snapshot["restricted"], false);
    assert_eq!(control.snapshot().phase, Phase::Paused);
    assert!(!control.snapshot().listening);
    let start = Instant::now();
    editor_call(host, "close", json!({}), Some(&browse))?;
    until(|| !listening(host));
    println!(
        "S13 tray paused guide_to_browse=1 close_ms={}",
        start.elapsed().as_millis()
    );
    assert_eq!(control.snapshot().phase, Phase::Paused);
    assert!(before == state());
    control.submit(43, Action::Exit);
    worker.join().unwrap();
    Ok(())
}

#[test]
fn m11a_processed_v01_opens_once_and_cancels_without_revisions() -> io::Result<()> {
    let (f, _clean) = input()?;
    let mut w = f.initial();
    w.insert_game(&Game {
        app: writer::APP,
        known_name: Some(("XXGame A".into(), NameOrigin::Manifest)),
        alias: None,
    })
    .unwrap();
    v01::seed(&mut w);
    w.language(1).unwrap();
    w.guide(1).unwrap();
    w.guide(3).unwrap();
    assert_eq!(writer::count(&mut w, "sessions"), 328);
    assert_eq!(writer::count(&mut w, "open_sessions"), 1);
    drop(w);
    launch(&f, "v01", 1)?;
    launch(&f, "p3", 1)
}

#[test]
fn m11a_browsing_releases_acquisition_and_coalesces_foregrounds() -> io::Result<()> {
    let (f, _clean) = input()?;
    // An incomplete history is still browsable. It must not consume the
    // future opportunity to review estimates from a later sync.
    let mut db = f.initial();
    db.insert_game(&Game {
        app: writer::APP,
        known_name: Some(("XXGame A".into(), NameOrigin::Manifest)),
        alias: None,
    })
    .unwrap();
    let mut incomplete = writer::original(writer::SESSION);
    incomplete.values.completeness = domain::Completeness::MissingEnd;
    incomplete.values.end = None;
    db.append_original(&incomplete).unwrap();
    drop(db);
    let root = f.parent();
    let mut b = backend(&f);
    let (tx, rx) = mpsc::channel();
    b.launch = Some(tx);
    let rounds = Arc::new(AtomicUsize::new(0));
    b.rounds = Some(rounds.clone());
    let worker = thread::spawn(move || resident::foreground(&root, b));
    let url = rx.recv_timeout(LIMIT).expect("missing launch");
    let (host, auth) = redeem(&url)?;
    let snapshot = || editor_call(host, "snapshot", json!({}), Some(&auth));
    let first = snapshot()?;
    assert_eq!(first["mode"], "browse");
    assert_eq!(first["restricted"], false);
    assert_eq!(first["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(first["data"]["sessions"][0]["state"], "MissingEnd");
    assert!(listening(host));
    let read = || Store::open_read_only(&f.parent()).unwrap();
    let before = writer::image(&mut read());
    f.0.append(C, &[START_1, STOP_1, REMOVE_1].concat())?;
    let clients: Vec<_> = (0..3)
        .map(|_| {
            let root = f.parent();
            let client = backend(&f);
            thread::spawn(move || resident::foreground(&root, client))
        })
        .collect();
    for client in clients {
        assert_eq!(client.join().unwrap(), Ok(()));
    }
    assert_eq!(snapshot()?["sessions"].as_array().unwrap().len(), 1);
    assert!(writer::image(&mut read()) == before);
    assert_eq!(read().display().unwrap().guide, 0);
    assert_eq!(rounds.load(Ordering::SeqCst), 1);
    assert!(rx.try_recv().is_err());
    editor_call(host, "close", json!({}), Some(&auth))?;
    until(|| worker.is_finished());
    worker.join().unwrap().unwrap();
    assert!(!listening(host));
    assert_eq!(rounds.load(Ordering::SeqCst), 1);
    assert!(rx.try_recv().is_err());

    // The same input becomes visible to the next explicit one-shot sync.
    resident::short(&f.parent(), false, Some(f.0.path("Steam Root")?)).unwrap();
    assert_eq!(writer::count(&mut read(), "sessions"), 2);
    assert_eq!(read().display().unwrap().guide, 0);
    assert!(!listening(host));
    println!("M11A P1 simultaneous=3 sync=1 launches=1 changes_during_browse=0 silent_sync_new=1");
    Ok(())
}

#[test]
fn m11a_no_snapshot_does_not_rebuild_on_fallback() -> io::Result<()> {
    use resident::Backend;
    let (f, clean) = input()?;
    drop(f.initial());
    let (tx, rx) = mpsc::channel();
    let mut b = backend(&f);
    b.launch = Some(tx);
    b.fail_bind = true;
    assert_eq!(
        b.open_review(&Control::new(|| {}), true),
        Err(resident::Issue::Publication)
    );
    assert!(!clean.0.exists());
    assert!(rx.try_recv().is_err() && !b.editing());
    Ok(())
}

fn estimates(w: &mut Store, kind: &str) {
    let data: serde_json::Value =
        serde_json::from_str(include_str!("../../docs/design/M11/welcome.json")).unwrap();
    let mut rows = Vec::new();
    let games: Vec<_> = data["games"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(n, name)| {
            let app = if n == 0 {
                writer::APP
            } else {
                collection::log_events::AppIdentity::Steam(81000101 + n as u32)
            };
            w.insert_game(&Game {
                app,
                known_name: Some((name.as_str().unwrap().into(), NameOrigin::Manifest)),
                alias: None,
            })
            .unwrap();
            app
        })
        .collect();
    let point = |minutes: i64| {
        let utc = 1_797_202_800_000_000 + minutes * clock::MINUTE;
        Endpoint {
            local: Some(clock::civil_clock(utc + 600 * clock::MINUTE).unwrap()),
            utc_micros: Some(utc),
            offset_minutes: Some(600),
            source: TimeSource::Estimated,
            precision: Precision::Second,
            zone: Some((
                domain::ZoneKind::Windows,
                "E. Australia Standard Time".into(),
            )),
            daylight: None,
        }
    };
    let mut add = |g: usize, a, b| {
        let id = (rows.len() + 1) as u128;
        let mut row = writer::original(id.to_le_bytes());
        row.dedup_key[..16].copy_from_slice(&id.to_le_bytes());
        row.app = games[g];
        row.values.start = Some(point(a));
        row.values.end = Some(point(b));
        rows.push(row);
    };
    match kind {
        "welcome" => {
            for (d, day) in data["minutesByDay"].as_array().unwrap().iter().enumerate() {
                let mut start = d as i64 * 1440;
                for (g, v) in day.as_array().unwrap().iter().enumerate() {
                    let n = v.as_i64().unwrap();
                    if n > 0 {
                        add(g, start, start + n);
                        start += n;
                    }
                }
            }
        }
        "zero" => add(0, 0, 0),
        "large" => {
            for n in 0..10001 {
                add(0, n, n + 1);
            }
        }
        _ => unreachable!(),
    }
    assert_eq!(w.test_report_batch(&rows).unwrap(), rows.len());
}
#[test]
fn m11b_welcome() -> io::Result<()> {
    for (n, kind) in ["welcome", "welcome", "welcome", "undated", "zero"]
        .into_iter()
        .enumerate()
    {
        let (f, _clean) = input()?;
        let mut w = f.initial();
        if kind == "undated" {
            seed(&mut w);
        } else {
            estimates(&mut w, kind);
        }
        let lang = (n % 4 + 1) as u8;
        w.language(lang).unwrap();
        drop(w);
        launch(&f, kind, lang)?;
    }
    Ok(())
}
#[test]
fn m11b_large() -> io::Result<()> {
    let (f, _clean) = input()?;
    let mut w = f.initial();
    estimates(&mut w, "large");
    w.language(1).unwrap();
    drop(w);
    launch(&f, "large", 1)
}
