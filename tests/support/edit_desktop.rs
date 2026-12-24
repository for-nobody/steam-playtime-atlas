//! Requires verify-m8 -Desktop on a disposable offline guest. Never launch from cargo test.
use super::*;

// Failed desktop runs must still release the synthetic report before the vault.
struct Cleanup(std::path::PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

struct Product(Child);
impl Drop for Product {
    fn drop(&mut self) {
        if self.0.try_wait().is_ok_and(|v| v.is_none()) {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}
impl Product {
    fn wait(&mut self, expected: i32, limit: u64) {
        let start = Instant::now();
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                assert_eq!(status.code(), Some(expected));
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(limit),
                "desktop step timed out"
            );
            thread::sleep(Duration::from_millis(50));
        }
    }
    fn listeners(&self) -> usize {
        let pid = self.0.id();
        assert!(listeners(pid, 23).is_empty());
        let v4 = listeners(pid, 2);
        for (ip, _) in &v4 {
            assert_eq!(*ip, [127, 0, 0, 1]);
        }
        v4.len()
    }
}

#[test]
#[ignore = "Only the explicitly isolated M8 desktop driver may run this test"]
fn m8d_01_desktop() -> io::Result<()> {
    assert_eq!(
        std::env::var("ATLAS_TEST_M8_DESKTOP").as_deref(),
        Ok("offline-disposable")
    );
    let exe = if option_env!("ATLAS_M8_TEST_LAYOUT") == Some("sealed-v1") {
        product_executable()?
    } else {
        std::path::PathBuf::from(std::env::var_os("CARGO_TARGET_DIR").unwrap())
            .join("release/PlaytimeAtlas.exe")
    };
    let mut fixture = vault::Fixture::new()?;
    let parent = fixture.parent();
    let work = fixture.0.path("work")?;
    let path = lifecycle::data_directory(&parent);
    let report = path.join(report::publish::NAME);
    let _cleanup = Cleanup(report.clone());
    let run = |arg: &str| -> io::Result<Product> {
        Ok(Product(
            Command::new(&exe)
                .arg(arg)
                .current_dir(&work)
                .env("LOCALAPPDATA", &parent)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()?,
        ))
    };
    run("--dashboard")?.wait(1, 5);
    assert!(!path.exists());
    fixture.0.write(P, b"")?;
    fixture.0.write(C, &[START_1, STOP_1, REMOVE_1].concat())?;
    resident::short(&parent, false, Some(fixture.0.path("Steam Root")?)).unwrap();
    let state = || Store::open_read_only(&parent).unwrap().state().unwrap();
    let before = state();
    // Optional independent observation on a guest where the native shell
    // cannot start a browser. Never change a protocol association here.
    if std::env::var("ATLAS_TEST_M8_OBSERVE_FAILURE").as_deref() == Ok("yes") {
        use std::io::Read;
        let mut child = run("--dashboard")?;
        let until = Instant::now() + Duration::from_secs(28);
        while child.0.try_wait()?.is_none() && Instant::now() < until {
            thread::sleep(Duration::from_millis(50));
        }
        match child.0.try_wait()?.and_then(|status| status.code()) {
            Some(1) => {
                let mut category = String::new();
                child
                    .0
                    .stderr
                    .take()
                    .unwrap()
                    .read_to_string(&mut category)?;
                assert!(category.trim() == "BROWSER_FAILED");
                assert_eq!(child.listeners(), 0);
                assert_eq!(state().data_version, before.data_version);
                println!("OBS failure-revoked");
            }
            Some(0) => println!("OBS failure-unavailable"),
            None if child.listeners() == 1 => println!("OBS failure-unavailable"),
            _ => panic!("unexpected launch result"),
        }
        return Ok(());
    }
    for arg in ["--verify", "--report", "--once"] {
        let mut child = run(arg)?;
        let start = Instant::now();
        while child.0.try_wait()?.is_none() {
            assert!(start.elapsed() < Duration::from_secs(8));
            assert_eq!(child.listeners(), 0);
            thread::sleep(Duration::from_millis(10));
        }
        child.wait(0, 1);
    }
    assert_eq!(state().data_version, before.data_version);
    let mut standalone = run("--dashboard")?;
    until(|| standalone.listeners() == 1);
    println!("OBS standalone-open");
    println!("SAMPLE standalone_pid={} listeners=1", standalone.0.id());
    standalone.wait(0, 22);
    assert_eq!(standalone.listeners(), 0);
    assert_eq!(state().data_version, before.data_version);
    let mut tray = run("--tray")?;
    thread::sleep(Duration::from_millis(600));
    run("--tray")?.wait(0, 8);
    assert_eq!(tray.listeners(), 0);
    let mut sync = run("--once")?;
    run("--dashboard")?.wait(0, 10);
    sync.wait(0, 10);
    assert_eq!(tray.listeners(), 1);
    println!("OBS tray-pause-open");
    println!("SAMPLE tray_pid={} listeners=1", tray.0.id());
    let start = Instant::now();
    loop {
        assert!(start.elapsed() < Duration::from_secs(25));
        // Probe paused state only with the existing non-interactive command.
        thread::sleep(Duration::from_secs(2));
        let mut probe = run("--once")?;
        let at = Instant::now();
        while probe.0.try_wait()?.is_none() {
            assert!(at.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(25));
        }
        if probe.0.wait()?.code() == Some(1) {
            use std::io::Read;
            let mut category = String::new();
            probe
                .0
                .stderr
                .take()
                .unwrap()
                .read_to_string(&mut category)?;
            assert!(category.trim() == "SYNC_PAUSED");
            break;
        }
    }
    let paused = state();
    let positions = || {
        let c = Store::open_read_only(&parent)
            .unwrap()
            .restore_cursor()
            .unwrap();
        [LogRole::Previous, LogRole::Current].map(|role| c.cursor(role).unwrap().position.offset)
    };
    let offsets = positions();
    run("--dashboard")?.wait(0, 10);
    assert_eq!(tray.listeners(), 1);
    println!("OBS paused-edit-close-all");
    let start = Instant::now();
    while tray.listeners() != 0 {
        assert!(start.elapsed() < Duration::from_secs(50));
        thread::sleep(Duration::from_millis(100));
    }
    assert!(tray.0.try_wait()?.is_none());
    let after = state();
    assert_eq!(after.cursor_version, paused.cursor_version);
    assert_eq!(offsets, positions());
    assert_eq!(after.data_version, paused.data_version + 1);
    println!("SAMPLE paused_cursor_delta=0 data_version_delta=1 listeners=0");
    println!("OBS tray-exit");
    tray.wait(0, 15);
    assert_eq!(tray.listeners(), 0);
    fs::remove_file(report)?;
    println!("OBS desktop-complete");
    Ok(())
}
