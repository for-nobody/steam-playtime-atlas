//! Synthetic Win32 dispatch. Keep production shell, login registration and
//! desktop actions outside the test. All listeners and vaults here are real.
use super::*;
use resident::{
    Destination, Issue,
    chooser::{Choice, decide},
    settings::{LaunchPreference, preference},
};
use std::cell::Cell;

#[test]
fn m11g_standalone_process_reclaims_last_tab() -> io::Result<()> {
    const KEY: &str = "ATLAS_TEST_M11_DISCONNECT";
    let Some(case) = std::env::var_os(KEY) else {
        let (f, _clean) = input()?;
        drop(f.initial());
        for case in ["close", "timeout"] {
            let child = commit_worker::ChildRun::spawn(
                &f.parent(),
                &f.0.path("work")?,
                "m10_startup::m11_entry::m11g_standalone_process_reclaims_last_tab",
                &[(KEY, case)],
            )?;
            let line = child.finish("M11G")?;
            let (_, started) = line.rsplit_once('=').unwrap();
            let exited = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis();
            println!(
                "M11G P6 {case} tabs=2 first_close_kept_other=1 final_listeners=0 process_exit_ms={}",
                exited - started.parse::<u128>().unwrap()
            );
        }
        return Ok(());
    };
    let parent = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
    let root = commit_worker::checked_worker_roots(&std::env::current_dir()?, &parent)?;
    let mut backend = WindowsBackend::new(parent.clone(), Some(root)).with_reports();
    let (send, launch) = mpsc::channel();
    let (clock, receive) = mpsc::channel();
    backend.launch = Some(send);
    backend.test_clock = Some(clock);
    let owner = parent.clone();
    let worker = thread::spawn(move || resident::foreground(&owner, backend));
    let url = launch.recv_timeout(LIMIT).unwrap();
    let (host, browse) = redeem(&url)?;
    assert_eq!(browse["mode"], "browse");
    resident::dashboard(&parent).unwrap();
    let url = launch.recv_timeout(LIMIT).unwrap();
    let (second, other) = redeem(&url)?;
    assert_eq!(host, second);
    assert_eq!(other["mode"], "explicit");
    editor_call(host, "close", json!({}), Some(&other))?;
    let shift = receive.recv_timeout(LIMIT).unwrap();
    if case == "timeout" {
        shift.store(599_000, Ordering::SeqCst);
        let check = editor_call(host, "snapshot", json!({"check":true}), Some(&browse))?;
        assert!(check["remaining"].as_u64().unwrap() <= 1000);
    }
    assert!(listening(host) && !worker.is_finished());
    let began = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    if case == "timeout" {
        // No final /close request. The clock advance includes sleep time.
        shift.store(600_000, Ordering::SeqCst);
    } else {
        assert_eq!(case, "close");
        editor_call(host, "close", json!({}), Some(&browse))?;
    }
    until(|| worker.is_finished());
    worker.join().unwrap().unwrap();
    assert!(!listening(host));
    assert!(matches!(
        Scope::open(&parent).unwrap().claim(),
        Ok(Claim::Owner(_))
    ));
    println!("M11G start={began}");
    Ok(())
}

#[test]
fn m11g_choice_without_writer_and_read_only_report() -> io::Result<()> {
    let (f, clean) = input()?;
    let parent = f.parent();
    assert_eq!(preference(&parent), Ok(LaunchPreference::App));
    let absent = f.0.snapshot()?;
    assert_eq!(
        decide(&parent, |_, _| Ok(Choice::Cancel), |_| panic!()),
        Ok(false)
    );
    assert!(absent == f.0.snapshot()?);
    let mut db = f.initial();
    seed(&mut db);
    db.language(3).unwrap();
    db.set_launch_mode(2).unwrap();
    drop(db);
    let before = f.0.snapshot()?;
    // The production parser reaches run_default exclusively for DefaultLaunch.
    // Explicit arguments (including the login command's --tray) take their own
    // branches even when the stored default is Ask.
    use steam_playtime_atlas::{Mode, parse_mode};
    assert_eq!(parse_mode([]), Ok(Mode::DefaultLaunch));
    for (arg, expected) in [
        ("--tray", Mode::Tray),
        ("--once", Mode::Once),
        ("--report", Mode::Report),
        ("--dashboard", Mode::Dashboard),
        ("--verify", Mode::Verify),
        ("--help", Mode::Help),
        ("--version", Mode::Version),
    ] {
        assert_eq!(parse_mode([arg.into()]), Ok(expected));
    }
    assert!(parse_mode(["--unknown".into()]).is_err());
    assert!(parse_mode(["--tray".into(), "--once".into()]).is_err());
    let opens = Cell::new(0);
    let open = |uri: &str| {
        assert!(uri.starts_with("file:///") && uri.ends_with("/Dashboard.html"));
        opens.set(opens.get() + 1);
        true
    };
    for choice in [Choice::Cancel, Choice::App, Choice::Offline] {
        let next = match choice {
            Choice::Cancel => Ok(false),
            Choice::App => Ok(true),
            Choice::Offline => Err(Issue::Publication),
        };
        assert_eq!(
            decide(
                &parent,
                |language, paused| {
                    assert_eq!((language, paused), (2, false));
                    let path = parent.clone();
                    thread::spawn(move || {
                        // The chooser owns neither the writer nor a listener.
                        let scope = Scope::open(&path).unwrap();
                        let Claim::Owner(_owner) = scope.claim().unwrap() else {
                            panic!("unexpected writer")
                        };
                        assert_eq!(
                            decide(&path, |_, _| panic!("second window"), |_| panic!()),
                            Ok(false)
                        );
                    })
                    .join()
                    .unwrap();
                    Ok(choice)
                },
                open
            ),
            next
        );
        assert_eq!(opens.get(), 0);
        assert!(!clean.0.exists() && before == f.0.snapshot()?);
    }
    resident::short(&parent, true, None).unwrap();
    let original = f.0.snapshot()?;
    assert_eq!(decide(&parent, |_, _| Ok(Choice::Offline), open), Ok(false));
    assert_eq!(opens.get(), 1);
    assert_eq!(
        decide(&parent, |_, _| Ok(Choice::Offline), |_| false),
        Err(Issue::Browser)
    );
    assert!(original == f.0.snapshot()?);
    fs::write(&clean.0, b"unverified candidate")?;
    let corrupt = f.0.snapshot()?;
    assert_eq!(
        decide(&parent, |_, _| Ok(Choice::Offline), open),
        Err(Issue::Publication)
    );
    assert!(corrupt == f.0.snapshot()?);
    assert_eq!(preference(&parent), Ok(LaunchPreference::Ask));
    assert_eq!(
        Store::open_read_only(&parent)
            .unwrap()
            .display()
            .unwrap()
            .guide,
        0
    );
    assert_eq!(opens.get(), 1);
    println!(
        "M11G P8 duplicate_choices=0 writer_free=3 open_app=1 offline=1 missing=1 invalid=1 browser_failed=1 file_changes=0"
    );
    Ok(())
}

#[test]
fn m11g_paused_tray_destinations_and_close_all() -> io::Result<()> {
    let (f, _clean) = input()?;
    let parent = f.parent();
    let mut db = f.initial();
    seed(&mut db);
    db.language(1).unwrap();
    drop(db);
    let scope = Scope::open(&parent).unwrap();
    let Claim::Owner(owner) = scope.claim().unwrap() else {
        panic!("owner")
    };
    let control = Control::new(|| {});
    control.set_icon(true);
    let _pipe = owner.listen(control.clone()).unwrap();
    let (tx, rx) = mpsc::channel();
    let rounds = Arc::new(AtomicUsize::new(0));
    let mut b = backend(&f);
    b.launch = Some(tx);
    b.rounds = Some(rounds.clone());
    let worker = Worker::spawn(control.clone(), b)?;
    until(|| control.snapshot().last_complete.is_some());
    let send = |id, action| {
        assert_eq!(control.submit(id, action), Reply::Accepted);
        until(|| control.reply(id, action) == Some(Reply::Completed));
    };
    send(1, Action::Pause);
    let before = rounds.load(Ordering::SeqCst);
    let read = || Store::open_read_only(&parent).unwrap();
    let state = read().state().unwrap();
    for (id, mode) in [(2, 1), (3, 0), (4, 2)] {
        send(id, Action::LaunchMode(mode));
        assert_eq!(read().launch_mode().unwrap(), mode);
        let setting = control.snapshot().settings.unwrap();
        assert_eq!(
            (setting.ask, setting.prefer_tray, setting.launch_at_login),
            (mode == 2, mode == 1, false)
        );
    }
    let prompt = |choice| {
        decide(
            &parent,
            |_, paused| {
                assert!(paused);
                Ok(choice)
            },
            |uri| uri.starts_with("file:///"),
        )
    };
    assert_eq!(prompt(Choice::Cancel), Ok(false));
    assert_eq!(prompt(Choice::Offline), Ok(false));
    assert!(rx.try_recv().is_err());
    if prompt(Choice::App).unwrap() {
        let root = parent.clone();
        let client = backend(&f);
        thread::spawn(move || resident::foreground(&root, client))
            .join()
            .unwrap()
            .unwrap();
    } else {
        panic!("application was not dispatched")
    }
    let url = rx.recv_timeout(LIMIT).unwrap();
    let (host, grant) = redeem(&url)?;
    assert_eq!(grant["mode"], "guide");
    assert_eq!(control.snapshot().phase, Phase::Paused);
    editor_call(host, "close", json!({}), Some(&grant))?;
    until(|| !listening(host));
    assert!(rx.try_recv().is_err());
    let guide = read().display().unwrap();
    assert_eq!(guide.guide, 1);
    let mut urls = Vec::new();
    for (id, destination) in [
        (10, Destination::Overview),
        (11, Destination::Records),
        (12, Destination::Pending),
        (13, Destination::Diagnostics),
    ] {
        send(id, Action::Browse(destination));
        urls.push(rx.recv_timeout(LIMIT).unwrap());
    }
    let host = urls[0]
        .strip_prefix("http://")
        .unwrap()
        .split_once("/#")
        .unwrap()
        .0;
    assert!(listening(host));
    let mut child = Command::new("node")
        .arg("tests/report/entry.cjs")
        .current_dir(sandbox::test_source()?)
        .stdin(Stdio::piped())
        .spawn()?;
    writeln!(child.stdin.take().unwrap(), "{}", json!({"pages":urls}))?;
    assert!(child.wait()?.success());
    until(|| !listening(host));
    assert_eq!(control.snapshot().phase, Phase::Paused);
    send(14, Action::Rebuild);
    send(15, Action::Browse(Destination::Records));
    let first = rx.recv_timeout(LIMIT).unwrap();
    let (host, browse) = redeem(&first)?;
    send(16, Action::OpenEditor);
    let second = rx.recv_timeout(LIMIT).unwrap();
    let (other, explicit) = redeem(&second)?;
    assert_eq!(host, other);
    assert_eq!(browse["mode"], "browse");
    assert_eq!(explicit["mode"], "explicit");
    control.end_editing();
    until(|| !listening(host));
    assert!(read().state().unwrap() == state);
    assert_eq!(read().display().unwrap(), guide);
    assert_eq!(read().launch_mode().unwrap(), 2);
    assert_eq!(rounds.load(Ordering::SeqCst), before);
    assert_eq!(control.snapshot().phase, Phase::Paused);
    assert!(!control.snapshot().listening && rx.try_recv().is_err());
    control.submit(17, Action::Exit);
    worker.join().unwrap();
    println!(
        "M11G paused=1 choice_app=1 destinations=4 rebuild=1 sync_delta=0 revision_delta=0 revoke_all=2 listeners=0"
    );
    Ok(())
}
