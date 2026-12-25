//! Local, synthetic measurement only. No Steam discovery or tray launch.
use super::*;

struct Published(std::path::PathBuf);

impl Drop for Published {
    fn drop(&mut self) {
        // Only the report created inside this fixture belongs to this test.
        let _ = fs::remove_file(&self.0);
    }
}

// Both children emit only a bounded status message. Stop only this child on timeout.
fn bounded(cmd: &mut Command, seconds: u64) -> io::Result<std::process::Output> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let limit = Instant::now() + Duration::from_secs(seconds);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return child.wait_with_output(),
            Ok(None) if Instant::now() < limit => thread::sleep(Duration::from_millis(10)),
            status => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(status
                    .err()
                    .unwrap_or_else(|| io::ErrorKind::TimedOut.into()));
            }
        }
    }
}

#[test]
#[ignore = "Run separately in the Release profile for a 60-second resource sample"]
fn record() -> io::Result<()> {
    if cfg!(debug_assertions) {
        return Err(io::Error::other("use the Release profile"));
    }
    if option_env!("ATLAS_M8_TEST_LAYOUT").is_some() {
        return Err(io::Error::other("unpackaged test host required"));
    }
    let mut fixture = vault::Fixture::new()?;
    let parent = fixture.parent();
    let work = fixture.0.path("work")?;
    let page = Published(lifecycle::data_directory(&parent).join(report::publish::NAME));
    fixture.0.write(P, b"")?;
    fixture.0.write(C, &[START_1, STOP_1, REMOVE_1].concat())?;

    let worker = Driver::start_mode(&fixture, true)?;
    until(|| page.0.is_file());
    let version = || {
        Store::open_read_only(&parent)
            .unwrap()
            .state()
            .unwrap()
            .data_version
    };
    let before = version();
    let script = sandbox::test_source()?.join("scripts/measure-m9.ps1");
    let mut sampler = Command::new("powershell.exe");
    sampler
        .args(["-NoProfile", "-NonInteractive", "-File"])
        .arg(script)
        .arg("-ProcessId")
        .arg(worker.child.id().to_string())
        .current_dir(&work);
    let readings = bounded(&mut sampler, 120)?;
    worker.stop()?;
    if !readings.status.success() {
        return Err(io::Error::other(
            "resource counters or PowerShell unavailable",
        ));
    }
    let summary = String::from_utf8_lossy(&readings.stdout);
    let rows: Vec<_> = summary
        .lines()
        .filter(|s| s.starts_with("M9 WORKER "))
        .collect();
    assert_eq!(rows.len(), 3);
    for row in rows {
        println!("{row}");
    }
    assert_eq!(version(), before);

    // The worker is gone. Measure an independent invocation of the product EXE.
    let exe = product_executable()?;
    let size = fs::metadata(&exe)?.len();
    let start = Instant::now();
    let mut product = Command::new(exe);
    product
        .arg("--report")
        .env("LOCALAPPDATA", &parent)
        .current_dir(work);
    let output = bounded(&mut product, 30)?;
    let elapsed = start.elapsed();
    assert!(output.status.success() && output.stdout.is_empty() && output.stderr.is_empty());
    assert_eq!(version(), before);
    let html = fs::metadata(&page.0)?.len();
    assert!(html > 0);
    fixture.0.check_sentinel()?;
    println!(
        "M9 PRODUCT exe_bytes={size} report_us={} html_bytes={html} unchanged=1",
        elapsed.as_micros()
    );
    Ok(())
}
