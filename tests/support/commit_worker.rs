use crate::sandbox::{SENTINEL, check_directory, plain_metadata, temporary_parent};
use std::fs;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(15);

pub(crate) fn checked_worker_roots(work: &Path, local: &Path) -> io::Result<PathBuf> {
    let source = work.parent().ok_or_else(invalid_root)?;
    let temporary = temporary_parent()?;
    for root in [source, local.parent().ok_or_else(invalid_root)?] {
        let owner = root.parent().ok_or_else(invalid_root)?;
        if !root.ends_with("隔离 case")
            || owner.parent() != Some(temporary.as_path())
            || !owner
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("atlas-fixture-"))
        {
            return Err(invalid_root());
        }
        check_directory(root)?;
        let sentinel = owner.join("sentinel");
        if !plain_metadata(&sentinel)?.is_file() || fs::read(sentinel)? != SENTINEL {
            return Err(invalid_root());
        }
    }
    if !work.ends_with("work") || !local.ends_with("LocalAppData") {
        return Err(invalid_root());
    }
    check_directory(work)?;
    check_directory(local)?;
    let root = source.join("Steam Root");
    check_directory(&root)?;
    Ok(root)
}

fn invalid_root() -> io::Error {
    io::ErrorKind::InvalidInput.into()
}

pub(crate) struct ChildRun(Child);

impl ChildRun {
    pub(crate) fn spawn(
        local_app_data: &Path,
        work: &Path,
        test: &str,
        environment: &[(&str, &str)],
    ) -> io::Result<Self> {
        Self::spawn_with_args(local_app_data, work, test, environment, &[])
    }

    pub(crate) fn spawn_with_args(
        local_app_data: &Path,
        work: &Path,
        test: &str,
        environment: &[(&str, &str)],
        args: &[&str],
    ) -> io::Result<Self> {
        Ok(Self(
            Command::new(std::env::current_exe()?)
                .args(["--exact", test, "--nocapture"])
                .args(args)
                .envs(environment.iter().copied())
                .env("LOCALAPPDATA", local_app_data)
                .current_dir(work)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?,
        ))
    }

    pub(crate) fn barrier(&mut self, expected: &str) -> io::Result<()> {
        let mut stream = BufReader::new(self.0.stderr.take().unwrap());
        let (send, receive) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut line = String::new();
            let result = stream.read_line(&mut line).map(|_| line);
            let _ = send.send(result);
            let _ = io::copy(&mut stream, &mut io::sink());
        });
        let line = receive
            .recv_timeout(LIMIT)
            .map_err(|_| io::Error::other("child did not reach the barrier"))??;
        if line.trim_end() != expected || self.0.try_wait()?.is_some() {
            return Err(io::Error::other(
                "child did not reach the expected live barrier",
            ));
        }
        Ok(())
    }

    pub(crate) fn abort(mut self) -> io::Result<()> {
        self.0.kill()?;
        assert!(!self.wait()?.success(), "worker did not terminate");
        Ok(())
    }

    fn wait(&mut self) -> io::Result<std::process::ExitStatus> {
        let until = Instant::now() + LIMIT;
        loop {
            if let Some(status) = self.0.try_wait()? {
                return Ok(status);
            }
            assert!(Instant::now() < until, "recovery child timeout");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub(crate) fn finish(self, expected: &str) -> io::Result<String> {
        self.finish_without(expected, None)
    }

    pub(crate) fn finish_without(
        mut self,
        expected: &str,
        marker: Option<&str>,
    ) -> io::Result<String> {
        let status = self.wait()?;
        let mut output = String::new();
        self.0.stdout.take().unwrap().read_to_string(&mut output)?;
        let mut err = String::new();
        if let Some(mut stderr) = self.0.stderr.take() {
            stderr.read_to_string(&mut err)?;
        }
        assert!(
            status.success() && err.is_empty() && output.contains("1 passed; 0 failed"),
            "recovery child failed"
        );
        assert!(marker.is_none_or(|marker| !output.contains(marker)));
        let row = output
            .lines()
            .find(|line| line.starts_with(expected))
            .expect("missing child result");
        assert!(
            row.bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b" =-_".contains(&byte))
        );
        Ok(row.to_owned())
    }
}

impl Drop for ChildRun {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

pub(crate) fn park(tag: &str) {
    eprintln!("{tag}");
    let mut byte = [0];
    io::stdin()
        .lock()
        .read_exact(&mut byte)
        .expect("test cancellation socket closed");
    assert_eq!(byte, *b"R");
}
