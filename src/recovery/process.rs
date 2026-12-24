use super::rules::{BootId, ProcessIdentity, ProcessRead, ProcessState, Unavailable};
use crate::storage::domain::{Endpoint, Precision, TimeSource};
pub(crate) use crate::storage::schema::runtime::recovery::Owner;
use crate::timing::clock::utc_in_range;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{NonNull, null_mut};
use std::sync::Arc;
use std::time::Duration;

const UNIX_EPOCH_TICKS: i128 = 116_444_736_000_000_000;
const MAX_LIVE_WINDOW_MICROS: i64 = 15_000_000;
const MAX_WAIT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct FileTime(pub(crate) u64);

impl FileTime {
    pub(crate) fn from_parts(high: u32, low: u32) -> Self {
        Self((u64::from(high) << 32) | u64::from(low))
    }

    pub(crate) fn utc(self) -> Result<i64, Issue> {
        let micros = (i128::from(self.0) - UNIX_EPOCH_TICKS).div_euclid(10);
        i64::try_from(micros)
            .ok()
            .filter(|&micros| utc_in_range(micros))
            .ok_or(Issue::TimeRange)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Issue {
    AccessDenied,
    Gone,
    Unverified,
    DifferentBoot,
    IdentityMismatch,
    Capacity,
    OpenFailed,
    ReadFailed,
    WaitFailed,
    WaitLimit,
    TimeRange,
    CancelFailed,
}

impl Issue {
    pub(crate) fn unavailable(self) -> Unavailable {
        match self {
            Self::AccessDenied => Unavailable::AccessDenied,
            Self::Gone => Unavailable::Gone,
            Self::DifferentBoot | Self::IdentityMismatch => Unavailable::IdentityMismatch,
            Self::Unverified => Unavailable::NotChecked,
            _ => Unavailable::Incomplete,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Creation {
    /// A source boundary witnessed before this live Add. Historical imports cannot use it.
    LiveAdd {
        witnessed_after_utc: i64,
        add_utc: i64,
    },
    /// The caller verified a continuously monitored source and a fresh Add.
    ContinuousAdd {
        witnessed_after_utc: i64,
        notice_utc: i64,
        add_utc: i64,
    },
    /// Creation obtained independently for this instance, at the original FILETIME resolution.
    Verified(FileTime),
    Unverified,
}

#[derive(Clone, Copy)]
pub(crate) struct Claim {
    pub(crate) owner: Owner,
    pub(crate) boot: BootId,
    pub(crate) pid: u32,
    pub(crate) ordinal: u64,
    pub(crate) creation: Creation,
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Bound {
    pub(crate) owner: Owner,
    pub(crate) identity: ProcessIdentity,
    pub(crate) creation: FileTime,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Exit {
    pub(crate) time: FileTime,
    pub(crate) code: Option<u32>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Reading {
    Alive(i64),
    Exited { exit: Exit, first: bool },
    Cancelled,
}

impl Reading {
    pub(crate) fn evidence(
        self,
        bound: Bound,
        read_utc: i64,
    ) -> Result<Option<ProcessRead>, Issue> {
        let (at, source, exited) = match self {
            Self::Alive(at) => (at, TimeSource::Observed, false),
            Self::Exited { exit, .. } => (exit.time.utc()?, TimeSource::Recovered, true),
            Self::Cancelled => return Ok(None),
        };
        if !(at..=crate::storage::domain::MAX_UTC_MICROS).contains(&read_utc) {
            return Err(Issue::TimeRange);
        }
        let point = Endpoint {
            local: None,
            utc_micros: Some(at),
            offset_minutes: None,
            zone: None,
            daylight: None,
            precision: Precision::Microsecond,
            source,
        };
        Ok(Some(ProcessRead {
            identity: bound.identity,
            read_utc,
            state: if exited {
                ProcessState::Exited(point)
            } else {
                ProcessState::Alive(point)
            },
        }))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Times {
    pub(crate) creation: FileTime,
    pub(crate) exit: FileTime,
}

#[derive(Clone, Copy)]
pub(crate) enum Signal {
    Pending,
    Exited,
    Cancelled,
}

pub(crate) trait ProcessSource {
    type Handle;

    fn open(&self, pid: u32) -> Result<Self::Handle, Issue>;
    fn times(&self, handle: &Self::Handle) -> Result<Times, Issue>;
    fn wait(
        &self,
        handle: &Self::Handle,
        millis: u32,
        cancel: Option<&Cancellation>,
    ) -> Result<Signal, Issue>;
    fn code(&self, handle: &Self::Handle) -> Option<u32>;
    fn now(&self) -> Result<FileTime, Issue>;

    fn exit_notice(
        &self,
        _handle: &Self::Handle,
        _notice: ExitNotice,
    ) -> Result<Option<ExitWait>, Issue> {
        Ok(None)
    }
}

struct Watch<H> {
    // Unregister and drain the callback before closing the observed process.
    wait: Option<ExitWait>,
    handle: H,
    exit: Option<Exit>,
}

pub(crate) struct Observer<S: ProcessSource> {
    source: S,
    boot: BootId,
    limit: usize,
    watches: BTreeMap<Bound, Watch<S::Handle>>,
    notice: Option<Arc<dyn Fn(Bound) + Send + Sync>>,
}

impl<S: ProcessSource> Observer<S> {
    pub(crate) fn new(source: S, boot: BootId, limit: usize) -> Result<Self, Issue> {
        let maximum = usize::from(crate::storage::schema::runtime::MAX_PROCESSES);
        if !(1..=maximum).contains(&limit) {
            return Err(Issue::Capacity);
        }
        Ok(Self {
            source,
            boot,
            limit,
            watches: BTreeMap::new(),
            notice: None,
        })
    }

    pub(crate) fn now(&self) -> Result<i64, Issue> {
        self.source.now()?.utc()
    }

    pub(crate) fn len(&self) -> usize {
        self.watches.len()
    }

    pub(crate) fn set_exit_notice(&mut self, notify: Arc<dyn Fn(Bound) + Send + Sync>) {
        self.notice = Some(notify);
    }

    pub(crate) fn bind(&mut self, claim: Claim) -> Result<Bound, Issue> {
        if claim.boot != self.boot {
            return Err(Issue::DifferentBoot);
        }
        if claim.pid == 0 || matches!(claim.creation, Creation::Unverified) {
            return Err(Issue::Unverified);
        }
        if let Some(bound) = self
            .watches
            .keys()
            .find(|bound| bound.owner == claim.owner && bound.identity.ordinal == claim.ordinal)
        {
            if bound.identity.pid == claim.pid
                && matches_creation(claim.creation, bound.creation, self.now()?)?
            {
                return Ok(*bound);
            }
            return Err(Issue::IdentityMismatch);
        }
        if self.watches.len() >= self.limit {
            return Err(Issue::Capacity);
        }
        let handle = self.source.open(claim.pid)?;
        let creation = self.source.times(&handle)?.creation;
        if !matches_creation(claim.creation, creation, self.now()?)? {
            return Err(Issue::IdentityMismatch);
        }
        if self
            .watches
            .keys()
            .any(|bound| bound.identity.pid == claim.pid && bound.creation == creation)
        {
            return Err(Issue::IdentityMismatch);
        }
        let bound = Bound {
            owner: claim.owner,
            identity: ProcessIdentity {
                boot: claim.boot,
                pid: claim.pid,
                ordinal: claim.ordinal,
                created_utc: creation.utc()?,
            },
            creation,
        };
        let wait = self
            .notice
            .as_ref()
            .map(|notify| {
                self.source.exit_notice(
                    &handle,
                    ExitNotice {
                        bound,
                        notify: Arc::clone(notify),
                    },
                )
            })
            .transpose()?
            .flatten();
        self.watches.insert(
            bound,
            Watch {
                wait,
                handle,
                exit: None,
            },
        );
        Ok(bound)
    }

    pub(crate) fn read(
        &mut self,
        bound: Bound,
        timeout: Duration,
        cancel: Option<&Cancellation>,
    ) -> Result<Reading, Issue> {
        if timeout > MAX_WAIT {
            return Err(Issue::WaitLimit);
        }
        let watch = self.watches.get_mut(&bound).ok_or(Issue::Unverified)?;
        if let Some(exit) = watch.exit {
            return Ok(Reading::Exited { exit, first: false });
        }
        // Capture a conservative lower bound before checking the handle's signal.
        let at = self.source.now()?.utc()?;
        if at < bound.identity.created_utc {
            return Err(Issue::TimeRange);
        }
        match self
            .source
            .wait(&watch.handle, timeout.as_millis() as u32, cancel)?
        {
            Signal::Pending => Ok(Reading::Alive(at)),
            Signal::Cancelled => Ok(Reading::Cancelled),
            Signal::Exited => {
                let times = self.source.times(&watch.handle)?;
                if times.creation != bound.creation {
                    return Err(Issue::IdentityMismatch);
                }
                if times.exit < times.creation || times.exit.utc()? > self.source.now()?.utc()? {
                    return Err(Issue::TimeRange);
                }
                let exit = Exit {
                    time: times.exit,
                    code: self.source.code(&watch.handle),
                };
                watch.exit = Some(exit);
                watch.wait = None;
                Ok(Reading::Exited { exit, first: true })
            }
        }
    }

    pub(crate) fn release(&mut self, bound: Bound) -> bool {
        self.watches.remove(&bound).is_some()
    }
}

fn matches_creation(proof: Creation, creation: FileTime, read_utc: i64) -> Result<bool, Issue> {
    let created = creation.utc()?;
    Ok(match proof {
        Creation::Verified(expected) => expected == creation && created <= read_utc,
        Creation::LiveAdd {
            witnessed_after_utc,
            add_utc,
        } => {
            utc_in_range(witnessed_after_utc)
                && utc_in_range(add_utc)
                && witnessed_after_utc <= created
                // Require birth by the start of the logged second. A process born
                // in that second could have replaced the one named by the Add.
                && created <= add_utc
                && witnessed_after_utc <= add_utc
                && add_utc <= read_utc
                && read_utc - witnessed_after_utc <= MAX_LIVE_WINDOW_MICROS
        }
        Creation::ContinuousAdd {
            witnessed_after_utc,
            notice_utc,
            add_utc,
        } => {
            utc_in_range(witnessed_after_utc)
                && utc_in_range(add_utc)
                && witnessed_after_utc <= created
                && created <= add_utc
                && add_utc <= notice_utc
                && notice_utc <= read_utc
                && read_utc - add_utc <= MAX_LIVE_WINDOW_MICROS
        }
        Creation::Unverified => false,
    })
}

pub(crate) struct Cancellation(OwnedHandle);

impl Cancellation {
    pub(crate) fn new() -> Result<Self, Issue> {
        let handle = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if handle.is_null() {
            return Err(Issue::CancelFailed);
        }
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(handle) }))
    }

    pub(crate) fn stop(&self) -> Result<(), Issue> {
        if unsafe { SetEvent(self.0.as_raw_handle()) } == 0 {
            Err(Issue::CancelFailed)
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Windows;

pub(crate) struct ExitNotice {
    bound: Bound,
    notify: Arc<dyn Fn(Bound) + Send + Sync>,
}

pub(crate) struct ExitWait {
    handle: NonNull<c_void>,
    _notice: Box<ExitNotice>,
}

// The thread-pool wait and its context can be disarmed and drained from the
// worker that owns the process handle. The callback never owns this guard.
unsafe impl Send for ExitWait {}

impl ExitWait {
    fn register(process: RawHandle, notice: ExitNotice) -> Result<Self, Issue> {
        let mut notice = Box::new(notice);
        let wait = unsafe {
            CreateThreadpoolWait(
                exit_ready,
                (&mut *notice as *mut ExitNotice).cast(),
                null_mut(),
            )
        };
        let handle = NonNull::new(wait).ok_or(Issue::WaitFailed)?;
        unsafe { SetThreadpoolWait(wait, process, std::ptr::null()) };
        Ok(Self {
            handle,
            _notice: notice,
        })
    }
}

impl Drop for ExitWait {
    fn drop(&mut self) {
        let handle = self.handle.as_ptr();
        unsafe {
            SetThreadpoolWait(handle, null_mut(), std::ptr::null());
            WaitForThreadpoolWaitCallbacks(handle, 1);
            CloseThreadpoolWait(handle);
        }
    }
}

unsafe extern "system" fn exit_ready(
    _instance: *mut c_void,
    context: *mut c_void,
    _wait: *mut c_void,
    result: u32,
) {
    if result == 0 {
        let notice = unsafe { &*context.cast::<ExitNotice>() };
        let _ = catch_unwind(AssertUnwindSafe(|| (notice.notify)(notice.bound)));
    }
}

impl ProcessSource for Windows {
    type Handle = OwnedHandle;

    fn exit_notice(
        &self,
        handle: &OwnedHandle,
        notice: ExitNotice,
    ) -> Result<Option<ExitWait>, Issue> {
        ExitWait::register(handle.as_raw_handle(), notice).map(Some)
    }

    fn open(&self, pid: u32) -> Result<Self::Handle, Issue> {
        const RIGHTS: u32 = 0x0010_0000 | 0x1000; // SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION
        let handle = unsafe { OpenProcess(RIGHTS, 0, pid) };
        if handle.is_null() {
            return Err(match io::Error::last_os_error().raw_os_error() {
                Some(5) => Issue::AccessDenied,
                Some(87 | 1168) => Issue::Gone,
                _ => Issue::OpenFailed,
            });
        }
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    fn times(&self, handle: &Self::Handle) -> Result<Times, Issue> {
        let mut creation = RawFileTime::default();
        let mut exit = RawFileTime::default();
        let mut kernel = RawFileTime::default();
        let mut user = RawFileTime::default();
        if unsafe {
            GetProcessTimes(
                handle.as_raw_handle(),
                &mut creation,
                &mut exit,
                &mut kernel,
                &mut user,
            )
        } == 0
        {
            return Err(Issue::ReadFailed);
        }
        Ok(Times {
            creation: creation.into(),
            exit: exit.into(),
        })
    }

    fn wait(
        &self,
        handle: &Self::Handle,
        millis: u32,
        cancel: Option<&Cancellation>,
    ) -> Result<Signal, Issue> {
        const TIMEOUT: u32 = 0x102;
        let process = handle.as_raw_handle();
        let (status, process_index) = if let Some(cancel) = cancel {
            let handles = [cancel.0.as_raw_handle(), process];
            (
                unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, millis) },
                1,
            )
        } else {
            (unsafe { WaitForSingleObject(process, millis) }, 0)
        };
        match status {
            TIMEOUT => Ok(Signal::Pending),
            index if index == process_index => Ok(Signal::Exited),
            0 => Ok(Signal::Cancelled),
            _ => Err(Issue::WaitFailed),
        }
    }

    fn code(&self, handle: &Self::Handle) -> Option<u32> {
        let mut code = 0;
        (unsafe { GetExitCodeProcess(handle.as_raw_handle(), &mut code) } != 0).then_some(code)
    }

    fn now(&self) -> Result<FileTime, Issue> {
        let mut value = RawFileTime::default();
        unsafe { GetSystemTimePreciseAsFileTime(&mut value) };
        Ok(value.into())
    }
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct RawFileTime {
    pub(crate) low: u32,
    pub(crate) high: u32,
}

impl From<RawFileTime> for FileTime {
    fn from(value: RawFileTime) -> Self {
        Self::from_parts(value.high, value.low)
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateThreadpoolWait(
        callback: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void, u32),
        context: *mut c_void,
        environment: *mut c_void,
    ) -> *mut c_void;
    fn SetThreadpoolWait(wait: *mut c_void, handle: RawHandle, timeout: *const RawFileTime);
    fn WaitForThreadpoolWaitCallbacks(wait: *mut c_void, cancel_pending: i32);
    fn CloseThreadpoolWait(wait: *mut c_void);
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> RawHandle;
    pub(crate) fn GetProcessTimes(
        process: RawHandle,
        creation: *mut RawFileTime,
        exit: *mut RawFileTime,
        kernel: *mut RawFileTime,
        user: *mut RawFileTime,
    ) -> i32;
    fn WaitForSingleObject(handle: RawHandle, millis: u32) -> u32;
    fn WaitForMultipleObjects(
        count: u32,
        handles: *const RawHandle,
        wait_all: i32,
        millis: u32,
    ) -> u32;
    fn GetExitCodeProcess(handle: RawHandle, code: *mut u32) -> i32;
    fn GetSystemTimePreciseAsFileTime(value: *mut RawFileTime);
    fn CreateEventW(
        security: *const c_void,
        manual: i32,
        initial: i32,
        name: *const u16,
    ) -> RawHandle;
    fn SetEvent(event: RawHandle) -> i32;
}
