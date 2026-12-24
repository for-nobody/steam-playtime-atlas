use super::native::{Event, IO_PENDING, Overlapped};
use crate::collection::dual_logs::{FileIdentity, identify};
use crate::collection::local_path::LocalDirectory;
use crate::collection::steam_discovery::{CURRENT_LOG, LOG_DIRECTORY, PREVIOUS_LOG};
use std::ffi::OsStr;
use std::io;
use std::os::windows::io::{AsRawHandle, RawHandle};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::sync_channel;
use std::thread::{self, JoinHandle};
use std::time::Duration;

const BUFFER_WORDS: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Change {
    Files,
    Recheck,
    Lost,
}

#[derive(Default)]
struct State {
    epoch: AtomicU64,
    active: AtomicBool,
}

pub struct Watch {
    directory: FileIdentity,
    state: Arc<State>,
    quit: Arc<Event>,
    join: Option<JoinHandle<()>>,
}

impl Watch {
    /// The supplied Steam client root has already passed local and reparse checks.
    pub fn start(
        root: &LocalDirectory,
        mut changed: impl FnMut(Change) + Send + 'static,
    ) -> io::Result<Self> {
        let name = OsStr::new(LOG_DIRECTORY);
        let directory = root
            .open_directory(name)
            .map_err(|_| io::ErrorKind::NotFound)?;
        let identity = identify(directory.handle()).ok_or(io::ErrorKind::InvalidData)?;
        let reopened = root
            .open_notify_directory(name)
            .map_err(|issue| io::Error::other(format!("{issue:?}")))?;
        if identify(reopened.handle()) != Some(identity) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let quit = Arc::new(Event::new()?);
        let event = Event::new()?;
        let stop = Arc::clone(&quit);
        let state = Arc::new(State::default());
        let thread_state = Arc::clone(&state);
        let (send, receive) = sync_channel(1);
        let join = thread::Builder::new()
            .name("atlas-log-watch".into())
            .spawn(move || {
                let mut buffer = [0u32; BUFFER_WORDS];
                let mut ready = Some(send);
                let raw = reopened.handle().as_raw_handle();
                let mut previous = None;
                while !stop.signaled() {
                    let mut operation = Overlapped::new(&event);
                    let queued = unsafe {
                        ReadDirectoryChangesW(
                            raw,
                            buffer.as_mut_ptr().cast(),
                            size_of_val(&buffer) as u32,
                            0,
                            0x1 | 0x8 | 0x10,
                            null_mut(),
                            &mut operation,
                            null(),
                        )
                    };
                    if queued == 0 {
                        let error = io::Error::last_os_error();
                        if error.raw_os_error() != Some(IO_PENDING) {
                            if let Some(ready) = ready.take() {
                                let _ = ready.send(Err(error));
                            }
                            break;
                        }
                    }
                    if let Some(ready) = ready.take() {
                        thread_state.active.store(true, Ordering::Release);
                        let _ = ready.send(Ok(()));
                    }
                    // Windows buffers subsequent changes on this same handle. Arm
                    // before delivering the preceding notification to the worker.
                    if let Some(change) = previous.take()
                        && catch_unwind(AssertUnwindSafe(|| changed(change))).is_err()
                    {
                        stop.signal();
                        let _ = operation.wait(raw, Some(&stop), None);
                        break;
                    }
                    match operation.wait(raw, Some(&stop), None) {
                        Ok(count) if !stop.signaled() => {
                            let bytes = unsafe {
                                std::slice::from_raw_parts(
                                    buffer.as_ptr().cast::<u8>(),
                                    size_of_val(&buffer),
                                )
                            };
                            previous = bytes
                                .get(..count as usize)
                                .map_or(Some(Change::Recheck), classify);
                        }
                        Err(error) if error.raw_os_error() == Some(1022) && !stop.signaled() => {
                            previous = Some(Change::Recheck);
                        }
                        _ => break,
                    }
                    if previous == Some(Change::Recheck) {
                        thread_state.epoch.fetch_add(1, Ordering::AcqRel);
                    }
                }
                thread_state.active.store(false, Ordering::Release);
                if !stop.signaled() {
                    thread_state.epoch.fetch_add(1, Ordering::AcqRel);
                    changed(Change::Lost);
                }
            })?;
        let watch = Self {
            directory: identity,
            state,
            quit,
            join: Some(join),
        };
        receive
            .recv_timeout(Duration::from_secs(3))
            .map_err(|_| io::ErrorKind::TimedOut)??;
        Ok(watch)
    }

    pub fn matches(&self, directory: &LocalDirectory) -> bool {
        self.epoch().is_some() && identify(directory.handle()) == Some(self.directory)
    }

    pub fn epoch(&self) -> Option<u64> {
        self.state
            .active
            .load(Ordering::Acquire)
            .then(|| self.state.epoch.load(Ordering::Acquire))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.quit.signal();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Classify FILE_NOTIFY_INFORMATION without trusting offsets or terminators.
pub fn classify(bytes: &[u8]) -> Option<Change> {
    match target_changed(bytes) {
        None => Some(Change::Recheck),
        Some(true) => Some(Change::Files),
        Some(false) => None,
    }
}

fn target_changed(mut remaining: &[u8]) -> Option<bool> {
    let mut relevant = false;
    loop {
        let next = field(remaining, 0)? as usize;
        let action = field(remaining, 4)?;
        let length = field(remaining, 8)? as usize;
        let end = 12usize.checked_add(length)?;
        if !(1..=5).contains(&action) || length == 0 || !length.is_multiple_of(2) {
            return None;
        }
        let raw = remaining.get(12..end)?;
        let parts = raw
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes);
        let name: String = char::decode_utf16(parts).collect::<Result<_, _>>().ok()?;
        if name.contains(['\0', '/', '\\']) {
            return None;
        }
        relevant |=
            name.eq_ignore_ascii_case(CURRENT_LOG) || name.eq_ignore_ascii_case(PREVIOUS_LOG);
        if next == 0 {
            return (remaining.len() - end < 4).then_some(relevant);
        }
        if !next.is_multiple_of(4) || next < end || next - end >= 4 {
            return None;
        }
        remaining = remaining.get(next..)?;
    }
}

fn field(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn ReadDirectoryChangesW(
        directory: RawHandle,
        buffer: *mut u8,
        length: u32,
        subtree: i32,
        filter: u32,
        bytes: *mut u32,
        operation: *mut Overlapped,
        completion: *const (),
    ) -> i32;
}
