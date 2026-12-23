use crate::collection::log_events::{Action, LogRole, SourceLine, parse_log_line};
use crate::recovery::process::{GetProcessTimes, RawFileTime};
use crate::sandbox::{
    Sandbox, check_directory, packaged_temporary_parent, plain_metadata, temporary_parent,
};
use std::fs::OpenOptions;
use std::io::{self, BufRead, BufReader, Write};
use std::os::windows::io::{AsRawHandle, RawHandle};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const WORKER: &str = "ATLAS_TEST_RECOVERY_PROCESS";
pub const CURRENT: &str = "Steam Root/logs/gameprocess_log.txt";
pub const TIMEOUT: Duration = Duration::from_secs(12);

pub struct Controlled {
    child: Child,
    input: Option<ChildStdin>,
    events: Receiver<String>,
    reader: Option<JoinHandle<()>>,
}

impl Controlled {
    pub fn ready(sandbox: &Sandbox, role: &str) -> io::Result<Self> {
        Self::ready_at(&sandbox.path("work")?, &sandbox.path("LocalAppData")?, role)
    }

    pub(crate) fn ready_at(work: &Path, local: &Path, role: &str) -> io::Result<Self> {
        let mut child = Command::new(std::env::current_exe()?)
            .args(["--exact", "recovery_process_worker", "--nocapture"])
            .env(WORKER, role)
            .env("LOCALAPPDATA", local)
            .current_dir(work)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let input = child.stdin.take();
        let lines = BufReader::new(child.stderr.take().expect("piped events"));
        let (sender, events) = mpsc::channel();
        let reader = thread::spawn(move || {
            for line in lines.lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let driver = Self {
            child,
            input,
            events,
            reader: Some(reader),
        };
        driver.expect("READY")?;
        Ok(driver)
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn handle(&self) -> RawHandle {
        self.child.as_raw_handle()
    }

    pub fn command(&mut self, command: &str) -> io::Result<()> {
        let input = self.input.as_mut().expect("worker input open");
        writeln!(input, "{command}")?;
        input.flush()
    }

    pub fn expect(&self, event: &str) -> io::Result<()> {
        match self.events.recv_timeout(TIMEOUT) {
            Ok(message) if message == event => Ok(()),
            _ => Err(io::Error::other(
                "worker did not reach the expected barrier",
            )),
        }
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        if unsafe { WaitForSingleObject(self.handle(), TIMEOUT.as_millis() as u32) } != 0 {
            return Err(io::Error::other("worker did not exit before the deadline"));
        }
        self.child.wait()
    }
}

impl Drop for Controlled {
    fn drop(&mut self) {
        drop(self.input.take());
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

pub fn worker() -> io::Result<()> {
    let Ok(role) = std::env::var(WORKER) else {
        return Ok(());
    };
    let work = std::env::current_dir()?;
    let root = work.parent().ok_or_else(invalid_root)?;
    let parent = root.parent().ok_or_else(invalid_root)?;
    let guest_worker = std::env::var("ATLAS_M5_PHASE").as_deref() == Ok("Arm")
        && parent
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("atlas-fixture-m5h-"));
    let temporary = if guest_worker {
        packaged_temporary_parent()?
    } else {
        temporary_parent()?
    };
    if !work.ends_with("work")
        || !parent
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("atlas-fixture-"))
        || parent.parent() != Some(temporary.as_path())
        || std::env::var_os("LOCALAPPDATA").as_deref()
            != Some(root.join("LocalAppData").as_os_str())
    {
        return Err(invalid_root());
    }
    check_directory(parent)?;
    check_directory(root)?;
    check_directory(&work)?;
    let test_fault = role == "fault"
        && std::env::var("ATLAS_M5_CASE").as_deref() == Ok("AppFault")
        && std::env::var("ATLAS_M5_PHASE").as_deref() == Ok("Arm")
        && parent.file_name().is_some_and(|name| {
            name.to_string_lossy()
                .starts_with("atlas-fixture-m5h-appfault-")
        });
    if !matches!(role.as_str(), "writer" | "game") && !test_fault {
        return Err(io::Error::other("invalid worker role"));
    }
    eprintln!("READY");
    for command in io::stdin().lock().lines() {
        let command = command?;
        match command.as_str() {
            "EXIT 0" => return Ok(()),
            "EXIT 7" if role == "game" => std::process::exit(7),
            "FAULT" if test_fault => std::process::abort(),
            _ if role == "writer" => append(root, &command)?,
            _ => return Err(io::Error::other("invalid worker command")),
        }
    }
    Ok(())
}

fn invalid_root() -> io::Error {
    io::Error::other("worker requires an owned synthetic test root")
}

fn append(root: &Path, command: &str) -> io::Result<()> {
    let line = command.strip_prefix("ADD ").ok_or_else(invalid_root)?;
    let source = SourceLine {
        role: LogRole::Current,
        bytes: 0..line.len() as u64,
        number: 1,
    };
    if !parse_log_line(line.as_bytes(), source)
        .is_ok_and(|observation| matches!(observation.action, Action::Add { .. }))
    {
        return Err(io::Error::other("invalid synthetic Add"));
    }
    check_directory(&root.join("Steam Root"))?;
    check_directory(&root.join("Steam Root/logs"))?;
    let file = root.join(CURRENT);
    if !plain_metadata(&file)?.is_file() {
        return Err(invalid_root());
    }
    let mut target = OpenOptions::new().append(true).open(file)?;
    target.write_all(line.as_bytes())?;
    target.write_all(b"\r\n")?;
    target.flush()?;
    eprintln!("WRITTEN");
    Ok(())
}

// Independent reference from the parent's original process creation handle.
pub fn native_times(handle: RawHandle) -> io::Result<(u64, u64)> {
    let mut created = RawFileTime::default();
    let mut exited = RawFileTime::default();
    let mut kernel = RawFileTime::default();
    let mut user = RawFileTime::default();
    if unsafe { GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) } == 0 {
        return Err(io::Error::other("reference time read failed"));
    }
    let wide = |time: RawFileTime| u64::from(time.high) * 4_294_967_296 + u64::from(time.low);
    Ok((wide(created), wide(exited)))
}

pub fn equivalent_micros(ticks: u64) -> i64 {
    let units = i128::from(ticks / 10);
    i64::try_from(units - 11_644_473_600_000_000).expect("native test reference range")
}

pub fn handle_count() -> io::Result<u32> {
    let mut count = 0;
    if unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) } == 0 {
        return Err(io::Error::other("reference handle count failed"));
    }
    Ok(count)
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn WaitForSingleObject(handle: RawHandle, millis: u32) -> u32;
    fn GetCurrentProcess() -> RawHandle;
    fn GetProcessHandleCount(process: RawHandle, count: *mut u32) -> i32;
}
