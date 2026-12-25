//! The product executable owns every application launch. An isolated local
//! source and a private browser handoff replace the OS defaults. The test
//! checks the actual encrypted result only after the product has exited.
use super::*;
use collection::incremental::Sha256;
use serde_json::json;
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;

const LOG: &[u8] = b"[2024-06-10 14:00:00] AppID 81000101 adding PID 99410001\r\n\
    [2024-06-10 15:30:00] AppID 81000101 no longer tracking PID 99410001\r\n\
    [2024-06-10 15:30:00] Remove 81000101 from running list\r\n";
// Added after first-run import, with ten minutes of overlap between games.
const EXTRA: &[u8] = b"[2024-06-11 09:00:00] AppID 81000102 adding PID 99410002\r\n\
    [2024-06-11 09:10:00] AppID 81000103 adding PID 99410003\r\n\
    [2024-06-11 09:20:00] AppID 81000102 no longer tracking PID 99410002\r\n\
    [2024-06-11 09:20:00] Remove 81000102 from running list\r\n\
    [2024-06-11 09:40:00] AppID 81000103 no longer tracking PID 99410003\r\n\
    [2024-06-11 09:40:00] Remove 81000103 from running list\r\n";

struct Product {
    exe: PathBuf,
    _pin: fs::File,
}
impl Product {
    fn selected() -> io::Result<Self> {
        let (exe, expected) = match (
            std::env::var_os("ATLAS_M11_SMOKE_EXE"),
            std::env::var_os("ATLAS_M11_SMOKE_SHA256"),
        ) {
            (None, None) => (product_executable()?, None),
            (Some(file), Some(digest)) => {
                let path = PathBuf::from(file);
                assert!(path.is_absolute() && path.ends_with("unpacked/PlaytimeAtlas.exe"));
                (path, Some(digest.into_string().unwrap()))
            }
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        };
        sandbox::check_directory(exe.parent().unwrap())?;
        assert!(sandbox::plain_metadata(&exe)?.is_file());
        let pin = fs::OpenOptions::new().read(true).share_mode(1).open(&exe)?;
        let image = fs::read(&exe)?;
        let digest = Sha256::new().unwrap().digest(&image).unwrap();
        // Never attempt a no-argument launch with a stale executable which
        // might ignore the isolated profile and discover the normal client.
        for name in [
            "ATLAS_ISOLATED_ROOT",
            "ATLAS_ISOLATED_STEAM",
            "ATLAS_ISOLATED_PIPE",
        ] {
            assert!(
                image
                    .windows(name.len())
                    .any(|part| part == name.as_bytes()),
                "missing profile support"
            );
        }
        use std::fmt::Write as _;
        let mut hex = String::with_capacity(64);
        for byte in digest {
            write!(&mut hex, "{byte:02x}").unwrap();
        }
        if let Some(wanted) = &expected {
            assert_eq!(&hex, wanted);
        }
        println!("M11 product unpacked={} sha256={hex}", expected.is_some());
        Ok(Self { exe, _pin: pin })
    }

    fn command(&self, f: &vault::Fixture) -> io::Result<Command> {
        let mut cmd = Command::new(&self.exe);
        cmd.current_dir(f.0.path("work")?)
            .env("LOCALAPPDATA", f.parent())
            .env_remove("ATLAS_ISOLATED_ROOT")
            .env_remove("ATLAS_ISOLATED_STEAM")
            .env_remove("ATLAS_ISOLATED_PIPE")
            .env_remove("ATLAS_M11_SMOKE_EXE")
            .env_remove("ATLAS_M11_SMOKE_SHA256")
            .env_remove("ATLAS_TEST_M11_SAMPLE")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Ok(cmd)
    }

    fn run(&self, f: &vault::Fixture, flag: &str, stdout: &str) -> io::Result<()> {
        assert!(matches!(flag, "--version" | "--verify" | "--report"));
        let output = self.command(f)?.arg(flag).output()?;
        assert!(output.status.success() && output.stderr.is_empty());
        assert!(output.stdout == stdout.as_bytes());
        f.0.check_sentinel()
    }

    fn open(&self, f: &vault::Fixture, case: &str) -> io::Result<(Process, io::PipeReader)> {
        let (rx, tx) = io::pipe()?;
        let mut cmd = self.command(f)?;
        cmd.env("ATLAS_ISOLATED_ROOT", f.0.root())
            .env("ATLAS_ISOLATED_STEAM", f.0.path("Steam Root")?)
            .env("ATLAS_ISOLATED_PIPE", "stdin");
        if case == "no-pipe" {
            drop(tx);
        } else {
            cmd.stdin(Stdio::from(tx));
        }
        match case {
            "missing" => {
                cmd.env_remove("ATLAS_ISOLATED_STEAM");
            }
            "overlap" => {
                cmd.env("ATLAS_ISOLATED_STEAM", f.parent());
            }
            "wrong-root" => {
                cmd.env("ATLAS_ISOLATED_ROOT", f.0.path("work")?);
            }
            "no-pipe" | "app" | "ask" => {}
            _ => unreachable!(),
        }
        Ok((Process(cmd.spawn()?), rx))
    }

    fn reject(&self, f: &vault::Fixture, case: &str) -> io::Result<()> {
        let before = f.0.snapshot()?;
        let (process, mut rx) = self.open(f, case)?;
        process.finish(false, || true)?;
        assert_eq!(rx.read(&mut [0])?, 0);
        assert!(before == f.0.snapshot()?);
        f.0.check_sentinel()
    }
}

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

impl Process {
    fn finish(mut self, success: bool, done: impl Fn() -> bool) -> io::Result<u128> {
        let mut end = Instant::now() + Duration::from_secs(90);
        let status = loop {
            if let Some(code) = self.0.try_wait()? {
                break code;
            }
            if done() {
                end = end.min(Instant::now() + LIMIT);
            }
            if Instant::now() >= end {
                return Err(io::ErrorKind::TimedOut.into());
            }
            thread::sleep(Duration::from_millis(5));
        };
        let stopped = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis();
        let mut stderr = Vec::new();
        self.0.stderr.take().unwrap().read_to_end(&mut stderr)?;
        assert_eq!(self.0.stdout.take().unwrap().read(&mut [0])?, 0);
        if success {
            assert!(status.success() && stderr.is_empty());
        } else {
            assert!(status.code() == Some(1) && stderr == b"EXECUTION_FAILED\n");
        }
        Ok(stopped)
    }
}

struct Page(PathBuf);
impl Drop for Page {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn browser(input: serde_json::Value) -> io::Result<Vec<u8>> {
    let mut child = Command::new("node")
        .arg("tests/report/m11-smoke.cjs")
        .current_dir(sandbox::test_source()?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    writeln!(child.stdin.take().unwrap(), "{input}")?;
    let output = child.wait_with_output()?;
    assert!(output.status.success(), "isolated product browser");
    Ok(output.stdout)
}

fn launch(exe: &Product, f: &vault::Fixture, page: &Page, mode: &str) -> io::Result<()> {
    let start = Instant::now();
    let (process, pipe) = exe.open(f, "app")?;
    let pid = process.0.id();
    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || {
        let mut input = BufReader::new(pipe).take(4096);
        let mut line = String::new();
        if input.read_line(&mut line).is_ok() && line.ends_with('\n') && input.limit() > 0 {
            let _ = tx.send((line, input));
        }
    });
    let (line, mut input) = rx.recv_timeout(LIMIT).expect("isolated browser handoff");
    let dispatch = start.elapsed().as_millis();
    reader.join().unwrap();
    let url = line.trim_end();
    let (host, _) = url
        .strip_prefix("http://")
        .unwrap()
        .split_once("/#")
        .unwrap();
    let addr: std::net::SocketAddrV4 = host.parse().unwrap();
    assert!(addr.ip() == &std::net::Ipv4Addr::LOCALHOST);
    assert_eq!(listeners(pid, 2), vec![(addr.ip().octets(), addr.port())]);
    assert!(listeners(pid, 23).is_empty());
    let cfg = json!({"mode":mode, "url":url, "file":page.0,"pid":pid});
    let ui = thread::spawn(move || browser(cfg));
    let stopped = process.finish(true, || ui.is_finished())?;
    let elapsed = ui.join().unwrap()?;
    let closed: u128 = std::str::from_utf8(&elapsed)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(listeners(pid, 2).is_empty() && listeners(pid, 23).is_empty());
    assert_eq!(input.read(&mut [0])?, 0);
    println!(
        "P7 mode={mode} closed_ms={} listening=0 dispatch_ms={dispatch} launches=1",
        stopped - closed
    );
    let expected = if matches!(mode, "batch" | "revert") {
        [LOG, EXTRA].concat()
    } else {
        LOG.to_vec()
    };
    assert_eq!(fs::read(f.0.path(C)?)?, expected);
    Ok(())
}

fn verify_batch(db: &mut Store, undo: bool) {
    use domain::TimeSource::{Estimated, UserConfirmed};
    use schema::history::Operation::{Replace, Undo};
    const GROUP: &str =
        "SELECT action,reverses,members,result_version FROM review_batches WHERE batch_no=?";
    const MEMBERS: &str = "SELECT session_id FROM review_members WHERE batch_no=? AND revision_no=? ORDER BY session_id";
    let version = i64::try_from(db.state().unwrap().data_version).unwrap();
    let mut members = Vec::new();
    for batch in 2..=2 + i64::from(undo) {
        let actual: (i64, Option<i64>, i64, i64) = db
            .test_connection()
            .query_row(GROUP, [batch], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .unwrap();
        let expected = if batch == 2 {
            (1, None, 2, version - i64::from(undo))
        } else {
            (3, Some(2), 2, version)
        };
        assert_eq!(actual, expected);
        let ids = db
            .test_connection()
            .prepare(MEMBERS)
            .unwrap()
            .query_map([batch, batch - 1], |r| r.get::<_, [u8; 16]>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(ids.len(), 2);
        if batch == 2 {
            members = ids;
        } else {
            assert!(ids == members);
        }
    }
    for id in members {
        let (head, current) = db.current_session(id).unwrap();
        assert_eq!(head, 1 + i64::from(undo));
        let first = db.revision(id, 1).unwrap();
        assert_eq!(first.operation, Replace);
        for endpoint in [&first.before.start, &first.before.end] {
            assert!(endpoint.as_ref().unwrap().source == Estimated);
        }
        for endpoint in [&first.after.start, &first.after.end] {
            assert!(endpoint.as_ref().unwrap().source == UserConfirmed);
        }
        if undo {
            let second = db.revision(id, 2).unwrap();
            assert_eq!(second.operation, Undo);
            assert!(second.before == first.after && second.after == first.before);
            assert!(current == first.before);
        } else {
            assert!(current == first.after);
        }
    }
}

fn verify_store(f: &vault::Fixture, mode: &str) -> u64 {
    let mut db = Store::open_read_only(&f.parent()).unwrap();
    assert_eq!(db.display().unwrap().guide, 3);
    assert_eq!(db.launch_mode().unwrap(), 0);
    assert_eq!(db.resident_preferences().unwrap(), (false, false));
    let saved = mode == "save";
    let extra = match mode {
        "save" | "undo" => 0,
        "batch" => 1,
        "revert" => 2,
        _ => unreachable!(),
    };
    assert_eq!(
        writer::count(&mut db, "sessions"),
        if extra > 0 { 3 } else { 1 }
    );
    assert_eq!(writer::count(&mut db, "review_batches"), 1 + extra);
    assert_eq!(writer::count(&mut db, "review_members"), 1 + 2 * extra);
    let rev = if saved { 2 } else { 3 };
    assert_eq!(writer::count(&mut db, "revisions"), rev + 2 * extra);
    if extra > 0 {
        verify_batch(&mut db, extra == 2);
    }
    let id = db
        .test_connection()
        .query_row(
            "SELECT session_id FROM review_members WHERE batch_no=1",
            [],
            |r| r.get::<_, [u8; 16]>(0),
        )
        .unwrap();
    let (head, current) = db.current_session(id).unwrap();
    assert_eq!(head, rev);
    let initial = db.revision(id, 1).unwrap();
    let edit = db.revision(id, 2).unwrap();
    assert!(initial.after == edit.before);
    assert!(initial.before.start.unwrap().source == domain::TimeSource::Estimated);
    assert_eq!(edit.operation, schema::history::Operation::Replace);
    if saved {
        assert!(current == edit.after);
    } else {
        let undo = db.revision(id, 3).unwrap();
        assert_eq!(undo.operation, schema::history::Operation::Undo);
        assert!(undo.before == edit.after);
        assert!(current == initial.after);
    }
    let micros =
        current.end.unwrap().utc_micros.unwrap() - current.start.unwrap().utc_micros.unwrap();
    assert_eq!(
        micros,
        (if saved { 120 } else { 90 }) * timing::clock::MINUTE
    );
    db.state().unwrap().data_version
}

fn cycle(exe: &Product, f: &mut vault::Fixture, page: &Page, batch: bool) -> io::Result<()> {
    let data = lifecycle::data_directory(&f.parent());
    let (modes, copy, offline) = if batch {
        (["batch", "revert"], "work/confirmed.html", "batch-offline")
    } else {
        (["save", "undo"], "work/saved.html", "offline")
    };
    let mut versions = Vec::new();
    for mode in modes {
        launch(exe, f, page, mode)?;
        let before = verify_store(f, mode);
        versions.push(before);
        let encrypted = fs::read(data.join("playtime.db"))?;
        assert!(!encrypted.starts_with(b"SQLite format 3\0"));
        assert!(data.join("playtime.key").is_file());
        exe.run(f, "--verify", "VERIFY_OK\n")?;
        // Removing just our synthetic report proves the CLI recreated it.
        fs::remove_file(&page.0)?;
        exe.run(f, "--report", "")?;
        assert_eq!(verify_store(f, mode), before);
        assert!(fs::read(data.join("playtime.db"))? == encrypted);
        let published = fs::read(&page.0)?;
        if mode == modes[0] {
            f.0.write(copy, &published)?;
        }
        println!(
            "M11 product {mode} verify=ok rebuild_bytes={} version={before}",
            published.len()
        );
    }
    assert_eq!(versions[1], versions[0] + 1);
    let copy = f.0.path(copy)?;
    let reply = browser(json!({"mode":offline, "file":page.0, "copy":copy, "versions":versions}))?;
    assert!(reply.is_empty());
    assert_eq!(verify_store(f, modes[1]), versions[1]);
    f.0.check_sentinel()
}

#[test]
fn isolated_product() -> io::Result<()> {
    let exe = Product::selected()?;
    let mut f = vault::Fixture::new()?;
    f.0.write(P, b"")?;
    f.0.write(C, LOG)?;
    let data = lifecycle::data_directory(&f.parent());
    let page = Page(data.join(report::publish::NAME));
    exe.run(
        &f,
        "--version",
        concat!("PlaytimeAtlas ", env!("CARGO_PKG_VERSION"), "\n"),
    )?;
    assert!(!data.exists());
    for case in ["missing", "no-pipe", "overlap", "wrong-root"] {
        exe.reject(&f, case)?;
        assert!(!data.exists());
    }
    cycle(&exe, &mut f, &page, false)?;
    f.0.append(C, EXTRA)?;
    cycle(&exe, &mut f, &page, true)?;
    println!("M11J1 smoke eligible=2,0,2 members=2 undo=2 offline=2");
    Store::open_write(&f.parent())
        .unwrap()
        .set_launch_mode(2)
        .unwrap();
    exe.reject(&f, "ask")?;
    assert_eq!(
        Store::open_read_only(&f.parent())
            .unwrap()
            .launch_mode()
            .unwrap(),
        2
    );
    println!(
        "M11 smoke EXE=version,verify,report,import,browse,save,undo,close offline=2 rejected=5"
    );
    Ok(())
}
