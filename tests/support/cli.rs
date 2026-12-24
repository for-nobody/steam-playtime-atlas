use std::io;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

pub fn run_cli(
    work: &Path,
    user_data: &Path,
    args: &[impl AsRef<std::ffi::OsStr>],
) -> io::Result<Output> {
    assert!(std::fs::read_dir(user_data)?.next().transpose()?.is_none());
    // A non-existing parent fails Scope::open before automatic Steam discovery.
    let protected = cfg!(windows)
        && (args.is_empty()
            || args.len() == 1 && matches!(args[0].as_ref().to_str(), Some("--tray" | "--once")));
    let local = if protected {
        user_data.join("absent")
    } else {
        user_data.to_path_buf()
    };
    if protected {
        assert!(!local.try_exists()?);
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_PlaytimeAtlas"))
        .args(args)
        .current_dir(work)
        .env("LOCALAPPDATA", local)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let deadline = Instant::now() + Duration::from_secs(10);
    while child.try_wait()?.is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            child.wait()?;
            return Err(io::Error::new(io::ErrorKind::TimedOut, "CLI did not exit"));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output()?;
    assert!(std::fs::read_dir(user_data)?.next().transpose()?.is_none());
    Ok(output)
}
