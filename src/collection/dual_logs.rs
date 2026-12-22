use super::local_path::{LocalDirectory, PathIssue};
use super::log_events::{LineClassification, LogRole, Observation, SourceLine, parse_log_line};
use super::steam_discovery::{CURRENT_LOG, LOG_DIRECTORY, PREVIOUS_LOG};
use std::collections::BTreeMap;
use std::ffi::{OsStr, c_void};
use std::fmt;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::os::windows::io::{AsRawHandle, RawHandle};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReadPosition {
    pub offset: u64,
    pub next_line: u64,
}

impl Default for ReadPosition {
    fn default() -> Self {
        Self {
            offset: 0,
            next_line: 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReadLimits {
    block_bytes: usize,
    line_bytes: usize,
    batch_lines: usize,
}

impl Default for ReadLimits {
    fn default() -> Self {
        Self {
            block_bytes: 16 * 1024,
            line_bytes: 64 * 1024,
            batch_lines: 512,
        }
    }
}

impl ReadLimits {
    pub(crate) fn remaining(self, used: usize) -> Option<Self> {
        let batch_lines = self.batch_lines.saturating_sub(used);
        (batch_lines != 0).then_some(Self {
            batch_lines,
            ..self
        })
    }

    pub fn new(block_bytes: usize, line_bytes: usize, batch_lines: usize) -> Option<Self> {
        ((1..=64 * 1024).contains(&block_bytes)
            && (1..=1024 * 1024).contains(&line_bytes)
            && (1..=4096).contains(&batch_lines))
        .then_some(Self {
            block_bytes,
            line_bytes,
            batch_lines,
        })
    }
}

#[repr(C)]
#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub struct FileIdentity {
    volume: u64,
    id: [u8; 16],
}

impl FileIdentity {
    #[allow(dead_code, reason = "Used by the Windows storage cursor codec")]
    pub(crate) fn from_parts(volume: u64, id: [u8; 16]) -> Self {
        Self { volume, id }
    }

    pub(crate) fn parts(self) -> (u64, [u8; 16]) {
        (self.volume, self.id)
    }
}

impl fmt::Debug for FileIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FileIdentity")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FileSnapshot {
    pub length: u64,
    pub identity: Option<FileIdentity>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadStatus {
    Unavailable(PathIssue),
    Empty,
    Complete,
    BatchLimit,
    WaitingForLineEnd,
    UnsupportedEncoding,
    Interrupted,
    InvalidPosition,
    Cancelled,
}

#[derive(Debug)]
pub struct LogBatch {
    pub role: LogRole,
    pub snapshot: Option<FileSnapshot>,
    pub status: ReadStatus,
    pub next: ReadPosition,
    pub inspected_end: u64,
    pub complete_lines: usize,
    pub oversized_lines: usize,
    pub classifications: BTreeMap<LineClassification, usize>,
    pub observations: Vec<Observation>,
    pub max_buffered_line_bytes: usize,
}

impl LogBatch {
    pub(crate) fn new(
        role: LogRole,
        snapshot: Option<FileSnapshot>,
        next: ReadPosition,
        status: ReadStatus,
    ) -> Self {
        Self {
            role,
            snapshot,
            status,
            next,
            inspected_end: next.offset,
            complete_lines: 0,
            oversized_lines: 0,
            classifications: BTreeMap::new(),
            observations: Vec::new(),
            max_buffered_line_bytes: 0,
        }
    }
}

pub struct LogFile {
    pub(crate) file: File,
    role: LogRole,
    snapshot: FileSnapshot,
}

impl LogFile {
    pub fn open(logs: &LocalDirectory, role: LogRole) -> Result<Self, PathIssue> {
        let name = match role {
            LogRole::Previous => PREVIOUS_LOG,
            LogRole::Current => CURRENT_LOG,
        };
        let file = logs.open_file(OsStr::new(name))?;
        let snapshot = FileSnapshot {
            length: file.metadata()?.len(),
            identity: identify(&file),
        };
        Ok(Self {
            file,
            role,
            snapshot,
        })
    }

    pub fn snapshot(&self) -> FileSnapshot {
        self.snapshot
    }

    pub fn read(
        &mut self,
        position: ReadPosition,
        limits: ReadLimits,
        cancelled: impl FnMut() -> bool,
    ) -> LogBatch {
        read_snapshot(
            &mut self.file,
            self.role,
            self.snapshot,
            position,
            limits,
            cancelled,
        )
    }
}

pub fn open_logs(root: &LocalDirectory) -> [Result<LogFile, PathIssue>; 2] {
    let logs = root.open_directory(OsStr::new(LOG_DIRECTORY));
    [LogRole::Previous, LogRole::Current].map(|role| match &logs {
        Ok(logs) => LogFile::open(logs, role),
        Err(issue) => Err(*issue),
    })
}

pub fn read_logs(
    root: &LocalDirectory,
    positions: [ReadPosition; 2],
    limits: ReadLimits,
    mut cancelled: impl FnMut() -> bool,
) -> [LogBatch; 2] {
    let [previous, current] = open_logs(root);
    [
        (LogRole::Previous, previous, positions[0]),
        (LogRole::Current, current, positions[1]),
    ]
    .map(|(role, source, position)| match source {
        Ok(mut source) => source.read(position, limits, &mut cancelled),
        Err(issue) => LogBatch::new(role, None, position, ReadStatus::Unavailable(issue)),
    })
}

/// Reads up to the length recorded when the source handle was opened.
pub fn read_snapshot(
    source: &mut (impl Read + Seek),
    role: LogRole,
    snapshot: FileSnapshot,
    position: ReadPosition,
    limits: ReadLimits,
    mut cancelled: impl FnMut() -> bool,
) -> LogBatch {
    let mut batch = LogBatch::new(role, Some(snapshot), position, ReadStatus::Complete);
    if position.offset > snapshot.length
        || position.next_line == 0
        || (position.offset == 0) != (position.next_line == 1)
    {
        batch.status = ReadStatus::InvalidPosition;
        return batch;
    }
    if cancelled() {
        batch.status = ReadStatus::Cancelled;
        return batch;
    }
    if snapshot.length == 0 {
        batch.status = ReadStatus::Empty;
        return batch;
    }
    if let Err(status) = prepare(source, snapshot.length, position.offset) {
        batch.status = status;
        return batch;
    }
    let mut input = BufReader::with_capacity(
        limits.block_bytes,
        source.take(snapshot.length - position.offset),
    );
    let mut line = Vec::with_capacity(limits.line_bytes);
    let mut oversized = false;
    while batch.inspected_end < snapshot.length {
        if cancelled() {
            batch.status = ReadStatus::Cancelled;
            break;
        }
        if batch.complete_lines == limits.batch_lines {
            batch.status = ReadStatus::BatchLimit;
            break;
        }
        let Ok(block) = input.fill_buf() else {
            batch.status = ReadStatus::Interrupted;
            break;
        };
        if block.is_empty() {
            batch.status = ReadStatus::Interrupted;
            break;
        }
        let ending = block.iter().position(|&byte| byte == b'\n');
        let content = ending.unwrap_or(block.len());
        if line.len() + content > limits.line_bytes {
            oversized = true;
        }
        if !oversized {
            line.extend_from_slice(&block[..content]);
            batch.max_buffered_line_bytes = batch.max_buffered_line_bytes.max(line.len());
        }
        let consumed = content + usize::from(ending.is_some());
        batch.inspected_end += consumed as u64;
        input.consume(consumed);
        if ending.is_some() {
            let Some(next_line) = batch.next.next_line.checked_add(1) else {
                batch.status = ReadStatus::InvalidPosition;
                break;
            };
            if oversized {
                batch.oversized_lines += 1;
            } else {
                consume_line(&mut batch, &line);
            }
            batch.complete_lines += 1;
            batch.next = ReadPosition {
                offset: batch.inspected_end,
                next_line,
            };
            oversized = false;
            line.clear();
        }
    }
    if batch.status == ReadStatus::Complete && batch.next.offset < batch.inspected_end {
        batch.status = ReadStatus::WaitingForLineEnd;
    }
    batch
}

fn consume_line(batch: &mut LogBatch, line: &[u8]) {
    let start = batch.next.offset;
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let line = if start == 0 {
        line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(line)
    } else {
        line
    };
    let source = SourceLine {
        role: batch.role,
        bytes: start..batch.inspected_end,
        number: batch.next.next_line,
    };
    match parse_log_line(line, source) {
        Ok(event) => batch.observations.push(event),
        Err(class) => *batch.classifications.entry(class).or_default() += 1,
    }
}

fn prepare(source: &mut (impl Read + Seek), length: u64, offset: u64) -> Result<(), ReadStatus> {
    if offset == 0 {
        let mut prefix = [0u8; 4];
        let prefix = &mut prefix[..length.min(4) as usize];
        source
            .seek(SeekFrom::Start(0))
            .map_err(|_| ReadStatus::Interrupted)?;
        source
            .read_exact(prefix)
            .map_err(|_| ReadStatus::Interrupted)?;
        if prefix.starts_with(b"\xff\xfe")
            || prefix.starts_with(b"\xfe\xff")
            || prefix.starts_with(b"\0\0\xfe\xff")
        {
            return Err(ReadStatus::UnsupportedEncoding);
        }
        source
            .seek(SeekFrom::Start(0))
            .map_err(|_| ReadStatus::Interrupted)?;
    } else {
        let mut boundary = [0u8];
        source
            .seek(SeekFrom::Start(offset - 1))
            .map_err(|_| ReadStatus::Interrupted)?;
        source
            .read_exact(&mut boundary)
            .map_err(|_| ReadStatus::Interrupted)?;
        if boundary != *b"\n" {
            return Err(ReadStatus::InvalidPosition);
        }
    }
    Ok(())
}

pub(crate) fn identify(file: &File) -> Option<FileIdentity> {
    let mut identity = FileIdentity {
        volume: 0,
        id: [0; 16],
    };
    // SAFETY: FileIdInfo writes a FILE_ID_INFO into the specified buffer. The file
    // handle is valid and the Rust representation has the native field layout.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            18,
            (&mut identity as *mut FileIdentity).cast(),
            size_of::<FileIdentity>() as u32,
        )
    };
    (ok != 0).then_some(identity)
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetFileInformationByHandleEx(
        file: RawHandle,
        class: u32,
        data: *mut c_void,
        length: u32,
    ) -> i32;
}
