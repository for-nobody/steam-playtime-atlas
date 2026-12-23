use super::{
    Batch, Event, Issue, MAX_RECORDS, Metadata, Provider, Purpose, Query, Scalar, Window, decode,
    event_types,
};
use crate::recovery::process::FileTime;
use crate::timing::clock::civil_clock;
use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::ptr;
use std::time::{Duration, Instant};

const PAGE: usize = 16;
const MAX_RECORD_BYTES: usize = 64 * 1024;
const MAX_TEXT_UNITS: usize = 256;
const WAIT_SLICE: Duration = Duration::from_millis(100);
const SYSTEM_PROPERTIES: usize = 18;
const PROVIDER: usize = 0;
const EVENT_ID: usize = 2;
const TIME_CREATED: usize = 8;
const RECORD_ID: usize = 9;
const CHANNEL: usize = 14;
const VERSION: usize = 17;
const FAULT: &[&str] = &[
    "Event/EventData/Data[@Name='ProcessId']",
    "Event/EventData/Data[@Name='ProcessCreationTime']",
];

type Raw = *mut c_void;

struct Handle(Raw);

impl Handle {
    fn take(raw: Raw) -> Option<Self> {
        if raw.is_null() {
            return None;
        }
        #[cfg(test)]
        OPEN.with(|count| count.set(count.get() + 1));
        Some(Self(raw))
    }

    fn context(fields: &[&str]) -> Result<Self, Issue> {
        let paths: Vec<_> = fields.iter().map(|field| wide(field)).collect();
        let pointers: Vec<_> = paths.iter().map(|path| path.as_ptr()).collect();
        Self::take(unsafe { EvtCreateRenderContext(pointers.len() as u32, pointers.as_ptr(), 0) })
            .ok_or_else(last_error)
    }

    fn system_context() -> Result<Self, Issue> {
        const SYSTEM_VALUES: u32 = 1;
        Self::take(unsafe { EvtCreateRenderContext(0, ptr::null(), SYSTEM_VALUES) })
            .ok_or_else(last_error)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let closed = unsafe { EvtClose(self.0) };
        #[cfg(test)]
        if closed != 0 {
            OPEN.with(|count| count.set(count.get() - 1));
        }
        #[cfg(not(test))]
        let _ = closed;
    }
}

#[cfg(test)]
thread_local! { static OPEN: std::cell::Cell<i32> = const { std::cell::Cell::new(0) }; }

#[cfg(test)]
pub(crate) fn owned_handles() -> i32 {
    OPEN.with(std::cell::Cell::get)
}

pub(crate) struct Windows;

impl Provider for Windows {
    fn read(&self, query: Query, deadline: Instant, cancelled: &mut dyn FnMut() -> bool) -> Batch {
        let mut batch = Batch::default();
        batch.issue = read(query, deadline, cancelled, &mut batch).err();
        batch
    }
}

fn read(
    query: Query,
    deadline: Instant,
    cancelled: &mut dyn FnMut() -> bool,
    batch: &mut Batch,
) -> Result<(), Issue> {
    remaining(deadline, cancelled)?;
    let criteria = wide(&xpath(query)?);
    let channel = wide(query.purpose.channel().name());
    const CHANNEL_FORWARD: u32 = 1 | 0x100;
    let source = Handle::take(unsafe {
        EvtQuery(
            ptr::null_mut(),
            channel.as_ptr(),
            criteria.as_ptr(),
            CHANNEL_FORWARD,
        )
    })
    .ok_or_else(last_error)?;
    let header = Handle::system_context()?;
    let fault = (query.purpose == Purpose::Application)
        .then(|| Handle::context(FAULT))
        .transpose()?;
    let mut processed = 0;
    loop {
        let millis = remaining(deadline, cancelled)?
            .min(WAIT_SLICE)
            .as_millis()
            .max(1) as u32;
        let requested = PAGE.min(MAX_RECORDS - processed + 1);
        let mut raw_events = [ptr::null_mut(); PAGE];
        let mut returned = 0;
        let success = unsafe {
            EvtNext(
                source.0,
                requested as u32,
                raw_events.as_mut_ptr(),
                millis,
                0,
                &mut returned,
            )
        };
        let error = if success == 0 {
            io::Error::last_os_error().raw_os_error()
        } else {
            None
        };
        // Own every supplied handle before handling an error or returning midway through a page.
        let page: Vec<_> = raw_events.into_iter().filter_map(Handle::take).collect();
        if success == 0 {
            return match error {
                Some(259) => Ok(()), // ERROR_NO_MORE_ITEMS
                error => Err(error_kind(error)),
            };
        }
        if returned == 0 || page.len() != returned as usize || page.len() > requested {
            return Err(Issue::Malformed);
        }
        for handle in page {
            remaining(deadline, cancelled)?;
            if processed == MAX_RECORDS {
                return Err(Issue::Limited);
            }
            processed += 1;
            match record(query, &handle, &header, fault.as_ref()) {
                Ok(Some(event)) => batch.records.push(event),
                Ok(None) => {}
                Err(Issue::Malformed) => batch.malformed += 1,
                Err(issue) => return Err(issue),
            }
        }
    }
}

fn remaining(deadline: Instant, cancelled: &mut dyn FnMut() -> bool) -> Result<Duration, Issue> {
    if cancelled() {
        return Err(Issue::Cancelled);
    }
    deadline
        .checked_duration_since(Instant::now())
        .filter(|time| !time.is_zero())
        .ok_or(Issue::Timeout)
}

fn xpath(query: Query) -> Result<String, Issue> {
    let window = Window::new(query.window.start, query.window.end)?;
    // Use whole-second bounds for the native comparison and enforce the
    // requested microsecond range on each decoded record.
    let second = crate::storage::domain::MICROS_PER_SECOND;
    let start = window.start.div_euclid(second) * second;
    let end = (window.end + second - 1).div_euclid(second) * second;
    let predicates = event_types(query.purpose)
        .iter()
        .map(|item| format!("(Provider[@Name='{}'] and EventID={})", item.0, item.1))
        .collect::<Vec<_>>()
        .join(" or ");
    Ok(format!(
        "*[System[({predicates}) and TimeCreated[@SystemTime >= '{}' and @SystemTime < '{}']]]",
        utc_text(start)?,
        utc_text(end)?
    ))
}

fn utc_text(utc: i64) -> Result<String, Issue> {
    let point = civil_clock(utc).map_err(|_| Issue::InvalidWindow)?;
    let t = point.time;
    Ok(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:06}0Z",
        t.year, t.month, t.day, t.hour, t.minute, t.second, point.microsecond
    ))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn record(
    query: Query,
    event: &Handle,
    header: &Handle,
    fault: Option<&Handle>,
) -> Result<Option<Event>, Issue> {
    let fields = Values::render(header, event, SYSTEM_PROPERTIES)?;
    let provider = fields.text(PROVIDER)?;
    let channel = fields.text(CHANNEL)?;
    let id = u16::try_from(fields.number(EVENT_ID, 6)?).map_err(|_| Issue::Malformed)?;
    let metadata = Metadata {
        provider: &provider,
        channel: &channel,
        id,
        version: if fields.field(VERSION)? >> 32 == 0 {
            0
        } else {
            u8::try_from(fields.number(VERSION, 4)?).map_err(|_| Issue::Malformed)?
        },
        number: fields.number(RECORD_ID, 10)?,
        recorded: FileTime(fields.number(TIME_CREATED, 17)?),
    };
    if let Some(fault) =
        fault.filter(|_| id == 1000 && provider == "Application Error" && metadata.version == 0)
    {
        let fields = Values::render(fault, event, FAULT.len())?;
        let pid = fields.scalar(0)?;
        let created = fields.scalar(1)?;
        decode(query, metadata, pid.borrow(), created.borrow())
    } else {
        decode(query, metadata, Scalar::Null, Scalar::Null)
    }
}

enum Value {
    Null,
    Number(u64),
    Text(String),
}

impl Value {
    fn borrow(&self) -> Scalar<'_> {
        match self {
            Self::Null => Scalar::Null,
            Self::Number(number) => Scalar::Number(*number),
            Self::Text(text) => Scalar::Text(text),
        }
    }
}

// EVT_VARIANT is two aligned 64-bit words: the union, then Count and Type.
struct Values {
    data: Vec<u64>,
    used: usize,
}

impl Values {
    fn render(context: &Handle, event: &Handle, expected: usize) -> Result<Self, Issue> {
        let mut bytes = 0;
        let mut count = 0;
        const EVENT_VALUES: u32 = 0;
        let ok = unsafe {
            EvtRender(
                context.0,
                event.0,
                EVENT_VALUES,
                0,
                ptr::null_mut(),
                &mut bytes,
                &mut count,
            )
        };
        if ok == 0 && io::Error::last_os_error().raw_os_error() != Some(122) {
            return Err(last_error());
        }
        if bytes as usize > MAX_RECORD_BYTES {
            return Err(Issue::Limited);
        }
        if (bytes as usize) < expected * 2 * size_of::<u64>() {
            return Err(Issue::Malformed);
        }
        let mut data = vec![0u64; (bytes as usize).div_ceil(size_of::<u64>())];
        let mut used = 0;
        if unsafe {
            EvtRender(
                context.0,
                event.0,
                EVENT_VALUES,
                bytes,
                data.as_mut_ptr().cast(),
                &mut used,
                &mut count,
            )
        } == 0
        {
            return Err(last_error());
        }
        if used > bytes || count as usize != expected {
            return Err(Issue::Malformed);
        }
        data.truncate((used as usize).div_ceil(size_of::<u64>()));
        Ok(Self {
            data,
            used: used as usize,
        })
    }

    fn field(&self, index: usize) -> Result<u64, Issue> {
        self.data
            .get(index * 2 + 1)
            .copied()
            .ok_or(Issue::Malformed)
    }

    fn number(&self, index: usize, kind: u64) -> Result<u64, Issue> {
        if self.field(index)? >> 32 != kind {
            return Err(Issue::Malformed);
        }
        let data = self.data[index * 2];
        Ok(match kind {
            4 => data & u64::from(u8::MAX),
            6 => data & u64::from(u16::MAX),
            8 | 20 => data & u64::from(u32::MAX),
            _ => data,
        })
    }

    fn text(&self, index: usize) -> Result<String, Issue> {
        let address = usize::try_from(self.number(index, 1)?).map_err(|_| Issue::Malformed)?;
        let base = self.data.as_ptr().addr();
        let end = base + self.used;
        if !(base..end).contains(&address) || !address.is_multiple_of(size_of::<u16>()) {
            return Err(Issue::Malformed);
        }
        let pointer = self
            .data
            .as_ptr()
            .cast::<u8>()
            .wrapping_add(address - base)
            .cast::<u16>();
        let units = ((end - address) / size_of::<u16>()).min(MAX_TEXT_UNITS + 1);
        let text = unsafe { std::slice::from_raw_parts(pointer, units) };
        let end = text
            .iter()
            .position(|&unit| unit == 0)
            .ok_or(Issue::Malformed)?;
        String::from_utf16(&text[..end]).map_err(|_| Issue::Malformed)
    }

    fn scalar(&self, index: usize) -> Result<Value, Issue> {
        let kind = self.field(index)? >> 32;
        match kind {
            0 => Ok(Value::Null),
            1 => self.text(index).map(Value::Text),
            4 | 6 | 8 | 10 | 17 | 20 | 21 => self.number(index, kind).map(Value::Number),
            _ => Err(Issue::Malformed),
        }
    }
}

fn last_error() -> Issue {
    error_kind(io::Error::last_os_error().raw_os_error())
}

fn error_kind(error: Option<i32>) -> Issue {
    match error {
        Some(5) => Issue::AccessDenied,
        Some(15007) => Issue::MissingChannel,
        Some(1460) => Issue::Timeout,
        Some(122) => Issue::Limited,
        Some(15011) => Issue::Stale,
        Some(13 | 15005) => Issue::Malformed,
        Some(1223) => Issue::Cancelled,
        _ => Issue::Failed,
    }
}

#[link(name = "wevtapi")]
unsafe extern "system" {
    fn EvtQuery(session: Raw, path: *const u16, query: *const u16, flags: u32) -> Raw;
    fn EvtNext(
        query: Raw,
        size: u32,
        events: *mut Raw,
        millis: u32,
        flags: u32,
        returned: *mut u32,
    ) -> i32;
    fn EvtCreateRenderContext(count: u32, names: *const *const u16, flags: u32) -> Raw;
    fn EvtRender(
        context: Raw,
        event: Raw,
        flags: u32,
        bytes: u32,
        buffer: Raw,
        used: *mut u32,
        properties: *mut u32,
    ) -> i32;
    fn EvtClose(object: Raw) -> i32;
}
