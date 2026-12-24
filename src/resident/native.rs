use std::ffi::c_void;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::ptr::{null, null_mut};
use std::time::Duration;

pub(super) const INFINITE: u32 = u32::MAX;
pub(super) const IO_PENDING: i32 = 997;

pub(super) struct Event(OwnedHandle);

impl Event {
    pub(super) fn new() -> io::Result<Self> {
        let handle = unsafe { CreateEventW(null(), 1, 0, null()) };
        if handle.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(unsafe { OwnedHandle::from_raw_handle(handle) }))
        }
    }

    pub(super) fn raw(&self) -> RawHandle {
        self.0.as_raw_handle()
    }

    pub(super) fn signal(&self) {
        unsafe { SetEvent(self.raw()) };
    }

    pub(super) fn reset(&self) {
        unsafe { ResetEvent(self.raw()) };
    }

    pub(super) fn signaled(&self) -> bool {
        unsafe { WaitForSingleObject(self.raw(), 0) == 0 }
    }
}

#[repr(C)]
pub(super) struct Overlapped {
    internal: usize,
    transferred: usize,
    offset: u64,
    event: RawHandle,
}

impl Overlapped {
    pub(super) fn new(event: &Event) -> Self {
        event.reset();
        Self {
            internal: 0,
            transferred: 0,
            offset: 0,
            event: event.raw(),
        }
    }

    pub(super) fn result(&mut self, handle: RawHandle) -> io::Result<u32> {
        let mut bytes = 0;
        if unsafe { GetOverlappedResult(handle, self, &mut bytes, 1) } == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(bytes)
        }
    }

    pub(super) fn wait(
        &mut self,
        handle: RawHandle,
        stop: Option<&Event>,
        timeout: Option<Duration>,
    ) -> io::Result<u32> {
        let handles = [self.event, stop.map_or(null_mut(), Event::raw)];
        let millis = timeout.map_or(INFINITE, |duration| {
            duration.as_millis().min(u128::from(INFINITE - 1)) as u32
        });
        let wait = unsafe {
            WaitForMultipleObjects(1 + u32::from(stop.is_some()), handles.as_ptr(), 0, millis)
        };
        if wait == 0 {
            return self.result(handle);
        }
        let issue = match wait {
            1 => io::ErrorKind::Interrupted.into(),
            258 => io::ErrorKind::TimedOut.into(),
            _ => io::Error::last_os_error(),
        };
        // CancelIoEx can race normal completion. Drain the original operation
        // even if it reports that there is nothing left to cancel.
        unsafe { CancelIoEx(handle, self) };
        let _ = self.result(handle);
        Err(issue)
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateEventW(
        attributes: *const c_void,
        manual_reset: i32,
        initial_state: i32,
        name: *const u16,
    ) -> RawHandle;
    fn SetEvent(event: RawHandle) -> i32;
    fn ResetEvent(event: RawHandle) -> i32;
    pub(super) fn WaitForSingleObject(handle: RawHandle, milliseconds: u32) -> u32;
    fn WaitForMultipleObjects(
        count: u32,
        handles: *const RawHandle,
        wait_all: i32,
        milliseconds: u32,
    ) -> u32;
    fn CancelIoEx(handle: RawHandle, operation: *mut Overlapped) -> i32;
    fn GetOverlappedResult(
        handle: RawHandle,
        operation: *mut Overlapped,
        bytes: *mut u32,
        wait: i32,
    ) -> i32;
}
