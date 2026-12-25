use super::native::{Event, IO_PENDING, Overlapped, WaitForSingleObject};
use super::{Action, Control, Phase, Reply};
use crate::collection::dual_logs::{FileIdentity, identify};
use crate::collection::incremental::Sha256;
use crate::collection::local_path::LocalDirectory;
use crate::storage::access::{
    SecurityAttributes, attributes, current_sid, descriptor, process_sid,
};
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::File;
use std::io;
use std::marker::PhantomData;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const FRAME: usize = 24;
const MAGIC: [u8; 4] = *b"SPA\x01";
const PEER_TIMEOUT: Duration = Duration::from_millis(350);
const OVERLAPPED: u32 = 0x4000_0000;
const INVALID_HANDLE: RawHandle = -1isize as RawHandle;
const ERROR_NO_DATA: i32 = 232;
const ERROR_PIPE_CONNECTED: i32 = 535;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Issue {
    Scope,
    Access,
    Occupied,
    Unconfirmed,
    Peer,
    Protocol,
    Transport,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Request {
    ConfirmTray = 1,
    Sync = 2,
    Refresh = 3,
    Rebuild = 4,
    RefreshReceipt = 5,
    RebuildReceipt = 6,
    OpenEditor = 7,
    EditorReceipt = 8,
    Foreground = 9,
    ForegroundReceipt = 10,
    // Read-only probe for the launch prompt. No queue entry or receipt.
    Status = 11,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Response {
    Ready = 1,
    Pending = 2,
    Accepted = 3,
    Completed = 4,
    Busy = 5,
    Partial = 6,
    Paused = 7,
    Stopping = 8,
    Failed = 9,
    PublicationFailed = 10,
    DataFailed = 11,
    BrowserFailed = 12,
}

pub struct Scope {
    endpoint: Endpoint,
    _parent: LocalDirectory,
    _ancestors: Vec<LocalDirectory>,
}

#[derive(Clone)]
struct Endpoint {
    mutex: Vec<u16>,
    pipe: Vec<u16>,
    sid: String,
    session: u32,
    image: FileIdentity,
}

pub enum Claim<'scope> {
    Owner(Owner<'scope>),
    Occupied,
}

pub struct Owner<'scope> {
    _lock: Lock,
    endpoint: Endpoint,
    _scope: &'scope Scope,
}

struct Lock {
    mutex: OwnedHandle,
    // Windows mutex ownership belongs to the acquiring thread.
    _thread: PhantomData<Rc<()>>,
}

impl Drop for Lock {
    fn drop(&mut self) {
        unsafe { ReleaseMutex(self.mutex.as_raw_handle()) };
    }
}

impl Scope {
    pub fn open(local_data_parent: &Path) -> Result<Self, Issue> {
        let (parent, ancestors) =
            LocalDirectory::pin(local_data_parent).map_err(|_| Issue::Scope)?;
        let (volume, id) = identify(parent.handle()).ok_or(Issue::Scope)?.parts();
        let sid = current_sid().map_err(|_| Issue::Access)?;
        let mut bytes = b"SteamPlaytimeAtlas resident owner v1\0".to_vec();
        bytes.extend(volume.to_le_bytes());
        bytes.extend(id);
        bytes.extend(sid.as_bytes());
        let digest = Sha256::new()
            .and_then(|hash| hash.digest(&bytes))
            .map_err(|_| Issue::Scope)?;
        let mut suffix = String::with_capacity(64);
        for byte in digest {
            write!(&mut suffix, "{byte:02x}").expect("writing to String cannot fail");
        }
        let image = image_id(&std::env::current_exe().map_err(|_| Issue::Access)?)?;
        let mut session = 0;
        if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) } == 0 {
            return Err(Issue::Access);
        }
        Ok(Self {
            endpoint: Endpoint {
                mutex: wide(&format!(r"Global\PlaytimeAtlas-resident-{suffix}")),
                pipe: wide(&format!(r"\\.\pipe\PlaytimeAtlas-{suffix}")),
                sid,
                session,
                image,
            },
            _parent: parent,
            _ancestors: ancestors,
        })
    }

    pub fn claim(&self) -> Result<Claim<'_>, Issue> {
        Ok(match self.try_lock(&self.endpoint.mutex)? {
            Some(lock) => Claim::Owner(Owner {
                _lock: lock,
                endpoint: self.endpoint.clone(),
                _scope: self,
            }),
            None => Claim::Occupied,
        })
    }

    // A separate name deliberately grants no ability to listen or write.
    pub(super) fn chooser_lock(&self) -> Result<Option<impl Drop>, Issue> {
        let mut name = self.endpoint.mutex.clone();
        name.pop();
        name.extend(wide("-chooser"));
        self.try_lock(&name)
    }

    fn try_lock(&self, name: &[u16]) -> Result<Option<Lock>, Issue> {
        let endpoint = &self.endpoint;
        let security = descriptor(&format!("O:{0}D:P(A;;0x00100001;;;{0})", endpoint.sid))
            .map_err(|_| Issue::Access)?;
        let handle =
            unsafe { CreateMutexExW(&attributes(&security), name.as_ptr(), 0, 0x0010_0001) };
        if handle.is_null() {
            return Err(Issue::Access);
        }
        let mutex = unsafe { OwnedHandle::from_raw_handle(handle) };
        match unsafe { WaitForSingleObject(handle, 0) } {
            0 | 128 => Ok(Some(Lock {
                mutex,
                _thread: PhantomData,
            })),
            258 => Ok(None),
            _ => Err(Issue::Access),
        }
    }

    pub fn forward(
        &self,
        request: Request,
        id: u128,
        timeout: Duration,
    ) -> Result<Response, Issue> {
        let deadline = Instant::now() + timeout.min(Duration::from_secs(5));
        loop {
            match self.endpoint.exchange(request, id) {
                Ok(Response::Pending) | Err(Issue::Unconfirmed) if Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(25));
                }
                Ok(Response::Pending) => return Err(Issue::Unconfirmed),
                other => return other,
            }
        }
    }
}

impl Owner<'_> {
    pub fn listen(&self, control: Control) -> Result<Server<'_>, Issue> {
        let endpoint = self.endpoint.clone();
        let pipe = endpoint.create_pipe()?;
        let stop = Arc::new(Event::new().map_err(|_| Issue::Transport)?);
        let event = Event::new().map_err(|_| Issue::Transport)?;
        let quit = Arc::clone(&stop);
        let join = thread::Builder::new()
            .name("atlas-ipc".into())
            .spawn(move || endpoint.serve(pipe, control, &event, &quit))
            .map_err(|_| Issue::Transport)?;
        Ok(Server {
            stop,
            join: Some(join),
            _owner: self,
        })
    }
}

pub struct Server<'owner> {
    stop: Arc<Event>,
    join: Option<JoinHandle<()>>,
    _owner: &'owner Owner<'owner>,
}

impl Drop for Server<'_> {
    fn drop(&mut self) {
        self.stop.signal();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Endpoint {
    fn create_pipe(&self) -> Result<OwnedHandle, Issue> {
        let security =
            descriptor(&format!("O:{0}D:P(A;;GA;;;{0})", self.sid)).map_err(|_| Issue::Access)?;
        checked_handle(unsafe {
            CreateNamedPipeW(
                self.pipe.as_ptr(),
                3 | OVERLAPPED | 0x0008_0000,
                4 | 2 | 8, // message mode, message reads, reject remote clients
                1,
                256,
                256,
                0,
                &attributes(&security),
            )
        })
        .map_err(|_| Issue::Access)
    }

    fn peer(&self, handle: RawHandle, client: bool) -> Result<OwnedHandle, Issue> {
        let mut pid = 0;
        let has_pid = unsafe {
            if client {
                GetNamedPipeClientProcessId(handle, &mut pid)
            } else {
                GetNamedPipeServerProcessId(handle, &mut pid)
            }
        };
        if has_pid == 0 || pid == 0 {
            return Err(Issue::Peer);
        }
        let mut session = 0;
        if unsafe { ProcessIdToSessionId(pid, &mut session) } == 0 {
            return Err(Issue::Peer);
        }
        if self.session != session {
            return Err(Issue::Occupied);
        }
        let process =
            checked_handle(unsafe { OpenProcess(0x0010_1000, 0, pid) }).map_err(|_| Issue::Peer)?;
        let raw = process.as_raw_handle();
        if process_sid(raw).map_err(|_| Issue::Peer)? != self.sid {
            return Err(Issue::Peer);
        }
        let mut path = vec![0u16; 32_768];
        let mut len = path.len() as u32;
        if unsafe { QueryFullProcessImageNameW(raw, 0, path.as_mut_ptr(), &mut len) } == 0 {
            return Err(Issue::Peer);
        }
        let actual = OsString::from_wide(&path[..len as usize]);
        if image_id(Path::new(&actual))? != self.image || !alive(raw) {
            return Err(Issue::Peer);
        }
        Ok(process)
    }

    fn exchange(&self, request: Request, id: u128) -> Result<Response, Issue> {
        let pipe = checked_handle(unsafe {
            CreateFileW(
                self.pipe.as_ptr(),
                0x0012_0183,
                0,
                null(),
                3,
                OVERLAPPED | 0x0011_0000, // identification-only SQOS
                null_mut(),
            )
        })
        .map_err(|error| match error.raw_os_error() {
            Some(2 | 231) => Issue::Unconfirmed,
            Some(5) => Issue::Access,
            _ => Issue::Transport,
        })?;
        let raw = pipe.as_raw_handle();
        let peer = self.peer(raw, false)?;
        let mode = 2;
        if unsafe { SetNamedPipeHandleState(raw, &mode, null(), null()) } == 0 {
            return Err(Issue::Transport);
        }
        let event = Event::new().map_err(|_| Issue::Transport)?;
        let port = Port {
            raw,
            event: &event,
            stop: None,
        };
        let message = frame(request as u8, id);
        port.write(&message).map_err(|_| Issue::Transport)?;
        let mut answer = [0u8; FRAME];
        if port
            .read(&mut answer, PEER_TIMEOUT)
            .map_err(|_| Issue::Unconfirmed)?
            != FRAME as u32
            || !alive(peer.as_raw_handle())
        {
            return Err(Issue::Protocol);
        }
        let (kind, received_id) = decode(&answer).ok_or(Issue::Protocol)?;
        if received_id != id {
            return Err(Issue::Protocol);
        }
        match kind {
            1 => Ok(Response::Ready),
            2 => Ok(Response::Pending),
            3 => Ok(Response::Accepted),
            4 => Ok(Response::Completed),
            5 => Ok(Response::Busy),
            6 => Ok(Response::Partial),
            7 => Ok(Response::Paused),
            8 => Ok(Response::Stopping),
            9 => Ok(Response::Failed),
            10 => Ok(Response::PublicationFailed),
            11 => Ok(Response::DataFailed),
            12 => Ok(Response::BrowserFailed),
            _ => Err(Issue::Protocol),
        }
    }

    fn serve(&self, pipe: OwnedHandle, control: Control, event: &Event, stop: &Event) {
        let raw = pipe.as_raw_handle();
        let port = Port {
            raw,
            event,
            stop: Some(stop),
        };
        while !stop.signaled() {
            let mut operation = Overlapped::new(event);
            let connected = match unsafe { ConnectNamedPipe(raw, &mut operation) } {
                0 => {
                    let error = io::Error::last_os_error();
                    match error.raw_os_error() {
                        Some(ERROR_PIPE_CONNECTED) => Ok(0),
                        Some(IO_PENDING) => operation.wait(raw, Some(stop), None),
                        _ => Err(error),
                    }
                }
                _ => Ok(0),
            };
            if let Err(error) = connected {
                // The previous client closed before the listener accepted it.
                if error.raw_os_error() == Some(ERROR_NO_DATA)
                    && unsafe { DisconnectNamedPipe(raw) } != 0
                {
                    continue;
                }
                break;
            }
            if !stop.signaled()
                && let Ok(peer) = self.peer(raw, true)
                && let Ok((response, id)) = dispatch(&port, &control, &peer)
                && port.write(&frame(response as u8, id)).is_ok()
            {
                // DisconnectNamedPipe discards unread data. Wait briefly for
                // the client to read the response and close its side first.
                let _ = port.read(&mut [0], PEER_TIMEOUT);
            }
            unsafe { DisconnectNamedPipe(raw) };
        }
    }
}

fn dispatch(
    port: &Port<'_>,
    control: &Control,
    peer: &OwnedHandle,
) -> Result<(Response, u128), Issue> {
    let mut bytes = [0; FRAME];
    if port
        .read(&mut bytes, PEER_TIMEOUT)
        .map_err(|_| Issue::Transport)?
        != FRAME as u32
        || !alive(peer.as_raw_handle())
        || port.stop.is_some_and(Event::signaled)
    {
        return Err(Issue::Protocol);
    }
    let (kind, id) = decode(&bytes).ok_or(Issue::Protocol)?;
    let snapshot = control.snapshot();
    let ready = (snapshot.icon || matches!(kind, 7..=10))
        && matches!(
            snapshot.phase,
            Phase::Ready | Phase::Pausing | Phase::Paused | Phase::Resuming
        );
    let response = match kind {
        11 if matches!(snapshot.phase, Phase::Paused | Phase::Pausing) => Response::Paused,
        11 => Response::Ready,
        1..=10 if matches!(snapshot.phase, Phase::Stopping | Phase::Stopped) => Response::Stopping,
        1..=10 if !ready => Response::Pending,
        1 => Response::Ready,
        2..=10 => {
            let action = match kind {
                2 => Action::Sync,
                3 | 5 => Action::Refresh,
                4 | 6 => Action::Rebuild,
                9 | 10 => Action::Foreground,
                _ => Action::OpenEditor,
            };
            let reply = if matches!(kind, 5 | 6 | 8 | 10) {
                control.reply(id, action).unwrap_or(Reply::Conflict)
            } else {
                control.submit(id, action)
            };
            match reply {
                Reply::Accepted => Response::Accepted,
                Reply::Completed | Reply::Unchanged => Response::Completed,
                Reply::Partial => Response::Partial,
                Reply::Busy => Response::Busy,
                Reply::Paused => Response::Paused,
                Reply::Stopping => Response::Stopping,
                Reply::Failed(super::Issue::Publication) => Response::PublicationFailed,
                Reply::Failed(super::Issue::ReportData) => Response::DataFailed,
                Reply::Failed(super::Issue::Browser) => Response::BrowserFailed,
                Reply::Failed(super::Issue::Busy) => Response::Busy,
                Reply::Conflict | Reply::Failed(_) => Response::Failed,
            }
        }
        _ => return Err(Issue::Protocol),
    };
    Ok((response, id))
}

fn frame(kind: u8, id: u128) -> [u8; FRAME] {
    let mut message = [0; FRAME];
    message[..4].copy_from_slice(&MAGIC);
    message[4] = kind;
    message[8..].copy_from_slice(&id.to_le_bytes());
    message
}

fn decode(bytes: &[u8; FRAME]) -> Option<(u8, u128)> {
    (bytes[..4] == MAGIC && bytes[5..8] == [0; 3]).then(|| {
        (
            bytes[4],
            u128::from_le_bytes(bytes[8..].try_into().unwrap()),
        )
    })
}

struct Port<'a> {
    raw: RawHandle,
    event: &'a Event,
    stop: Option<&'a Event>,
}

impl Port<'_> {
    fn read(&self, bytes: &mut [u8], timeout: Duration) -> io::Result<u32> {
        self.perform(timeout, |raw, count, operation| unsafe {
            ReadFile(
                raw,
                bytes.as_mut_ptr(),
                bytes.len() as u32,
                count,
                operation,
            )
        })
    }

    fn write(&self, bytes: &[u8]) -> io::Result<()> {
        let written = self.perform(PEER_TIMEOUT, |raw, count, operation| unsafe {
            WriteFile(raw, bytes.as_ptr(), bytes.len() as u32, count, operation)
        })?;
        if written == bytes.len() as u32 {
            Ok(())
        } else {
            Err(io::ErrorKind::WriteZero.into())
        }
    }

    fn perform(
        &self,
        timeout: Duration,
        transfer: impl FnOnce(RawHandle, &mut u32, &mut Overlapped) -> i32,
    ) -> io::Result<u32> {
        let mut operation = Overlapped::new(self.event);
        let mut count = 0;
        if transfer(self.raw, &mut count, &mut operation) != 0 {
            return Ok(count);
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(IO_PENDING) {
            operation.wait(self.raw, self.stop, Some(timeout))
        } else {
            Err(error)
        }
    }
}

fn checked_handle(raw: RawHandle) -> io::Result<OwnedHandle> {
    if raw.is_null() || raw == INVALID_HANDLE {
        Err(io::Error::last_os_error())
    } else {
        Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
    }
}

fn alive(process: RawHandle) -> bool {
    unsafe { WaitForSingleObject(process, 0) == 258 }
}

fn image_id(path: &Path) -> Result<FileIdentity, Issue> {
    let directory =
        LocalDirectory::open(path.parent().ok_or(Issue::Peer)?).map_err(|_| Issue::Peer)?;
    let file: File = directory
        .open_file(path.file_name().ok_or(Issue::Peer)?)
        .map_err(|_| Issue::Peer)?;
    identify(&file).ok_or(Issue::Peer)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[allow(dead_code, reason = "Only the library registers this test")]
    pub(crate) fn accepts_next_client_after_early_disconnect() -> io::Result<()> {
        let parent =
            std::env::temp_dir().join(format!("atlas-ipc-reconnect-{}", std::process::id()));
        std::fs::create_dir(&parent)?;
        let result = (|| {
            let scope =
                Scope::open(&parent).map_err(|issue| io::Error::other(format!("{issue:?}")))?;
            let Claim::Owner(_owner) = scope.claim().unwrap() else {
                panic!("missing isolated pipe owner");
            };
            let control = Control::new(|| {});
            control.update(|state| {
                state.snapshot.phase = Phase::Ready;
                state.snapshot.icon = true;
            });
            let event = Event::new()?;
            let stop = Event::new()?;
            let pipe = scope.endpoint.create_pipe().unwrap();
            let name = OsString::from_wide(&scope.endpoint.pipe[..scope.endpoint.pipe.len() - 1]);
            drop(
                std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(name)?,
            );
            Ok::<_, io::Error>(thread::scope(|threads| {
                let endpoint = &scope.endpoint;
                let event = &event;
                let stopped = &stop;
                threads.spawn(move || endpoint.serve(pipe, control, event, stopped));
                let reply = scope.forward(Request::ConfirmTray, 1, Duration::from_secs(4));
                stop.signal();
                reply
            }))
        })();
        std::fs::remove_dir(&parent)?;
        assert_eq!(result?, Ok(Response::Ready));
        Ok(())
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexExW(
        attributes: *const SecurityAttributes,
        name: *const u16,
        flags: u32,
        access: u32,
    ) -> RawHandle;
    fn ReleaseMutex(mutex: RawHandle) -> i32;
    fn CreateNamedPipeW(
        name: *const u16,
        open_mode: u32,
        pipe_mode: u32,
        instances: u32,
        out_size: u32,
        in_size: u32,
        timeout: u32,
        attributes: *const SecurityAttributes,
    ) -> RawHandle;
    fn ConnectNamedPipe(pipe: RawHandle, operation: *mut Overlapped) -> i32;
    fn DisconnectNamedPipe(pipe: RawHandle) -> i32;
    fn CreateFileW(
        path: *const u16,
        access: u32,
        share: u32,
        attributes: *const SecurityAttributes,
        disposition: u32,
        flags: u32,
        template: RawHandle,
    ) -> RawHandle;
    fn GetNamedPipeClientProcessId(pipe: RawHandle, pid: *mut u32) -> i32;
    fn GetNamedPipeServerProcessId(pipe: RawHandle, pid: *mut u32) -> i32;
    fn SetNamedPipeHandleState(
        pipe: RawHandle,
        mode: *const u32,
        max_count: *const u32,
        timeout: *const u32,
    ) -> i32;
    fn ReadFile(
        file: RawHandle,
        bytes: *mut u8,
        capacity: u32,
        count: *mut u32,
        operation: *mut Overlapped,
    ) -> i32;
    fn WriteFile(
        file: RawHandle,
        bytes: *const u8,
        capacity: u32,
        count: *mut u32,
        operation: *mut Overlapped,
    ) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> RawHandle;
    fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32;
    fn QueryFullProcessImageNameW(
        process: RawHandle,
        flags: u32,
        path: *mut u16,
        size: *mut u32,
    ) -> i32;
}
