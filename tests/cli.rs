use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process;

#[path = "support/cli.rs"]
mod cli;
use cli::run_cli;

// Own only a freshly created directory. Unexpected contents are left for inspection.
struct EmptyDir(PathBuf);

impl EmptyDir {
    fn create(parent: &Path, label: &str) -> io::Result<Self> {
        let mut index = 0;
        loop {
            let path = parent.join(format!("atlas-cli-{}-{label}-{index}", process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => index += 1,
                Err(error) => return Err(error),
            }
        }
    }

    fn is_empty(&self) -> io::Result<bool> {
        Ok(fs::read_dir(&self.0)?.next().transpose()?.is_none())
    }
}

impl Drop for EmptyDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

fn isolated_dirs() -> io::Result<(EmptyDir, EmptyDir)> {
    let temp = std::env::temp_dir();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).canonicalize()?;
    assert!(
        !temp.canonicalize()?.starts_with(repo),
        "test temp directory must be outside the repository"
    );
    Ok((
        EmptyDir::create(&temp, "work")?,
        EmptyDir::create(&temp, "localappdata")?,
    ))
}

#[test]
fn help_is_read_only() -> io::Result<()> {
    let (work, data) = isolated_dirs()?;
    let out = run_cli(&work.0, &data.0, &["--help"])?;
    assert!(out.status.success() && out.stderr.is_empty());
    let help = String::from_utf8(out.stdout).unwrap();
    for arg in [
        "--once",
        "--tray",
        "--report",
        "--dashboard",
        "--verify",
        "--help",
        "--version",
    ] {
        assert!(help.contains(arg));
    }
    assert!(work.is_empty()? && data.is_empty()?);
    Ok(())
}

#[test]
fn version_exits_without_creating_files() -> io::Result<()> {
    let (work, user_data) = isolated_dirs()?;
    assert_eq!(env!("CARGO_PKG_VERSION"), "1.1.1");
    let expected = "PlaytimeAtlas 1.1.1\n";
    for _ in 0..2 {
        assert!(work.is_empty()?);
        let output = run_cli(&work.0, &user_data.0, &["--version"])?;
        assert_eq!(output.status.code(), Some(0));
        assert!(output.stdout == expected.as_bytes());
        assert!(output.stderr.is_empty());
        assert!(work.is_empty()? && user_data.is_empty()?);
    }
    Ok(())
}

#[cfg(windows)]
#[test]
fn verify_missing_library_does_not_initialize_it() -> io::Result<()> {
    let (work, data) = isolated_dirs()?;
    let output = run_cli(&work.0, &data.0, &["--verify"])?;
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(output.stderr, b"VERIFY_NOT_INITIALIZED\n");
    assert!(work.is_empty()? && data.is_empty()?);
    Ok(())
}

#[test]
fn unimplemented_and_invalid_requests_have_no_side_effects() -> io::Result<()> {
    let (work, user_data) = isolated_dirs()?;
    let input = work.0.join("synthetic-input.txt");
    let contents = b"XXGame\r\n";
    fs::write(&input, contents)?;
    let original = fs::metadata(&input)?.permissions();
    let mut read_only = original.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&input, read_only)?;

    let pending: &[&[&str]] = &[
        #[cfg(not(windows))]
        &[],
        #[cfg(not(windows))]
        &["--once"],
        #[cfg(not(windows))]
        &["--tray"],
        #[cfg(not(windows))]
        &["--dashboard"],
        #[cfg(not(windows))]
        &["--report"],
    ];
    let invalid: &[&[&str]] = &[
        &["--once", "--tray"],
        &["--verify", "--once"],
        &["--verify", "--verify"],
        &["--once", "--once"],
        &["--version", "--bad"],
        &["--report", "extra"],
        &[""],
        &["--ONCE"],
        &["--once=1"],
        &["--test-host"],
        &["--unknown-private-sample"],
        &["position"],
    ];
    for (cases, code, stderr) in [
        #[cfg(windows)]
        (
            &[&[][..], &["--once"], &["--tray"]][..],
            1,
            "EXECUTION_FAILED\n",
        ),
        #[cfg(windows)]
        (
            &[&["--report"][..], &["--dashboard"]][..],
            1,
            "REPORT_DATA_FAILED\n",
        ),
        (pending, 3, "NOT_IMPLEMENTED\n"),
        (invalid, 2, "INVALID_ARGUMENT\n"),
    ] {
        for (index, args) in cases.iter().enumerate() {
            let output = run_cli(&work.0, &user_data.0, args)?;
            assert_eq!(output.status.code(), Some(code), "case {index}");
            assert!(output.stdout.is_empty(), "code {code}, case {index}");
            assert!(
                output.stderr == stderr.as_bytes(),
                "code {code}, case {index}"
            );
            assert_eq!(fs::read_dir(&work.0)?.count(), 1);
            assert!(fs::metadata(&input)?.permissions().readonly());
            assert!(fs::read(&input)? == contents);
        }
    }
    fs::set_permissions(&input, original)?;
    fs::remove_file(input)?;
    Ok(())
}

#[cfg(windows)]
#[test]
fn invalid_utf16_is_rejected_without_echoing_input() -> io::Result<()> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    let (work, user_data) = isolated_dirs()?;
    let output = run_cli(&work.0, &user_data.0, &[OsString::from_wide(&[0xd800])])?;
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(output.stderr == b"INVALID_ARGUMENT\n");
    assert!(work.is_empty()?);
    Ok(())
}
