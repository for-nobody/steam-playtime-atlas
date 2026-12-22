use super::dual_logs::{
    FileIdentity, FileSnapshot, LogBatch, LogFile, ReadLimits, ReadPosition, ReadStatus, open_logs,
};
use super::local_path::{LocalDirectory, PathIssue};
use super::log_events::{LogRole, Observation};
use std::ffi::c_void;
use std::fmt;
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::ptr::{null, null_mut};

const WINDOW: usize = 512;
const BOUNDARY_VERSION: u8 = 1;
const ROLES: [LogRole; 2] = [LogRole::Previous, LogRole::Current];

#[allow(
    dead_code,
    reason = "Collection-only test hosts do not link the storage codec"
)]
#[path = "incremental/checkpoint.rs"]
pub(crate) mod checkpoint;

#[derive(Clone, Copy, Eq, PartialEq)]
struct Fingerprint {
    version: u8,
    first: [u8; 32],
    last: [u8; 32],
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Fingerprint")
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cursor {
    pub generation: u64,
    pub position: ReadPosition,
    pub last_length: u64,
    identity: FileIdentity,
    fingerprint: Fingerprint,
    waiting_tail: Option<Fingerprint>,
    review_until: u64,
    review_reason: ReviewReason,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CursorState {
    version: u64,
    generation: u64,
    cursors: [Option<Cursor>; 2],
}

impl CursorState {
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn cursor(&self, role: LogRole) -> Option<&Cursor> {
        self.cursors[if role == LogRole::Previous { 0 } else { 1 }].as_ref()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReconcileReason {
    Initial,
    Unchanged,
    Continued,
    Renamed,
    Recreated,
    Truncated,
    BoundaryChanged,
    SamePhysicalSource,
    PreviousBatchPending,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewReason {
    Overlap,
    ChangedHistory,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReviewRange {
    pub bytes: Range<u64>,
    pub reason: ReviewReason,
}

#[derive(Debug)]
pub struct ReconciledSource {
    pub batch: LogBatch,
    pub reason: ReconcileReason,
    pub generation: Option<u64>,
    pub from: ReadPosition,
    pub review: Option<ReviewRange>,
    pub coverage_unknown: bool,
    pub boundary_bytes_read: u64,
}

impl ReconciledSource {
    pub fn new_observations(&self) -> impl Iterator<Item = &Observation> {
        self.batch.observations.iter().filter(|event| {
            self.review
                .as_ref()
                .is_none_or(|range| !range.bytes.contains(&event.source.bytes.start))
        })
    }
}

#[derive(Debug)]
pub struct AcceptedBatch {
    pub state: CursorState,
    pub sources: [ReconciledSource; 2],
}

#[derive(Debug)]
pub struct PreparedBatch {
    base: CursorState,
    candidate: AcceptedBatch,
}

impl PreparedBatch {
    pub fn sources(&self) -> &[ReconciledSource; 2] {
        &self.candidate.sources
    }

    pub fn accept(
        self,
        confirmed: &CursorState,
        retain_review: bool,
    ) -> Result<AcceptedBatch, AcceptIssue> {
        self.accepted_against(confirmed, retain_review)?;
        Ok(self.candidate)
    }

    pub(crate) fn accepted_against(
        &self,
        confirmed: &CursorState,
        retain_review: bool,
    ) -> Result<&AcceptedBatch, AcceptIssue> {
        if &self.base != confirmed {
            return Err(AcceptIssue::StaleBase);
        }
        if !retain_review
            && self
                .candidate
                .sources
                .iter()
                .any(|source| source.review.is_some())
        {
            return Err(AcceptIssue::ReviewRequired);
        }
        Ok(&self.candidate)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AcceptIssue {
    StaleBase,
    ReviewRequired,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScanIssue {
    Cancelled,
    IdentityUnavailable,
    ChangedDuringRead,
    BoundaryUnavailable,
    StateLimit,
}

pub trait LogInput {
    fn snapshot(&self) -> FileSnapshot;
    fn read_batch(
        &mut self,
        position: ReadPosition,
        limits: ReadLimits,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> LogBatch;
    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> io::Result<()>;
}

impl LogInput for LogFile {
    fn snapshot(&self) -> FileSnapshot {
        self.snapshot()
    }
    fn read_batch(
        &mut self,
        position: ReadPosition,
        limits: ReadLimits,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> LogBatch {
        self.read(position, limits, cancelled)
    }
    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.read_exact(buffer)
    }
}

pub fn reconcile_logs(
    root: &LocalDirectory,
    confirmed: &CursorState,
    limits: ReadLimits,
    cancelled: impl FnMut() -> bool,
) -> Result<PreparedBatch, ScanIssue> {
    reconcile_with(confirmed, limits, || open_logs(root), cancelled)
}

struct OpenCheck {
    snapshot: Result<FileSnapshot, PathIssue>,
    full: Option<Fingerprint>,
    base: Option<(u64, Fingerprint)>,
    bytes_read: u64,
}

struct ScanContext<'a> {
    confirmed: &'a CursorState,
    hash: &'a Sha256,
    limits: ReadLimits,
}

pub fn reconcile_with<T: LogInput>(
    confirmed: &CursorState,
    limits: ReadLimits,
    mut open: impl FnMut() -> [Result<T, PathIssue>; 2],
    mut cancelled: impl FnMut() -> bool,
) -> Result<PreparedBatch, ScanIssue> {
    if cancelled() {
        return Err(ScanIssue::Cancelled);
    }
    let mut inputs = open();
    let hash = Sha256::new()?;
    let mut checks = Vec::with_capacity(2);
    for input in &mut inputs {
        let mut bytes_read = 0;
        let (snapshot, full) = match input {
            Ok(input) => {
                let snapshot = input.snapshot();
                if snapshot.identity.is_none() {
                    return Err(ScanIssue::IdentityUnavailable);
                }
                let full = fingerprint(input, snapshot.length, &hash, &mut bytes_read)?;
                (Ok(snapshot), Some(full))
            }
            Err(issue) => (Err(*issue), None),
        };
        checks.push(OpenCheck {
            snapshot,
            full,
            base: None,
            bytes_read,
        });
    }
    let mut next = confirmed.clone();
    next.version = next.version.checked_add(1).ok_or(ScanIssue::StateLimit)?;
    let context = ScanContext {
        confirmed,
        hash: &hash,
        limits,
    };
    let [previous, current] = &mut inputs;
    let [p_check, c_check] = checks.as_mut_slice() else {
        unreachable!()
    };

    let mut p = reconcile_source(previous, p_check, 0, &context, &mut next, 0, &mut cancelled)?;
    let remaining = limits.remaining(p.batch.complete_lines);
    let mut c = if c_check.snapshot.is_ok()
        && (p.batch.status == ReadStatus::BatchLimit || remaining.is_none())
    {
        let mut pending = untouched(1, c_check, confirmed, ReconcileReason::PreviousBatchPending);
        // The current file was opened so the end-of-batch verification still checks its identity.
        pending.batch.status = ReadStatus::BatchLimit;
        pending
    } else if same_file(p_check, c_check) {
        if p_check.snapshot != c_check.snapshot {
            return Err(ScanIssue::ChangedDuringRead);
        }
        next.cursors[1] = next.cursors[0].clone();
        let mut shared = untouched(1, c_check, &next, ReconcileReason::SamePhysicalSource);
        shared.batch.status = p.batch.status;
        shared.coverage_unknown = p.coverage_unknown;
        shared
    } else {
        let mut overlap = 0;
        if let (Ok(previous), Ok(current)) = (previous, &mut *current) {
            let previous_end = p.batch.next.offset;
            if previous_end > 0 && existing_cursor(current.snapshot(), confirmed).is_none() {
                overlap = shared_boundary(
                    previous,
                    previous_end,
                    current,
                    &mut p_check.bytes_read,
                    &mut c_check.bytes_read,
                )?;
            }
        }
        let current_context = ScanContext {
            limits: remaining.unwrap_or(limits),
            ..context
        };
        reconcile_source(
            current,
            c_check,
            1,
            &current_context,
            &mut next,
            overlap,
            &mut cancelled,
        )?
    };
    if cancelled() {
        return Err(ScanIssue::Cancelled);
    }
    let mut reopened = open();
    for (index, (check, current)) in checks.iter_mut().zip(&mut reopened).enumerate() {
        let snap = current
            .as_ref()
            .map(LogInput::snapshot)
            .map_err(|issue| *issue);
        match (check.snapshot, snap) {
            (Err(old), Err(new)) if old == new => continue,
            (Ok(before), Ok(after))
                if before.identity == after.identity && before.length <= after.length => {}
            _ => return Err(ScanIssue::ChangedDuringRead),
        }
        let source = current.as_mut().map_err(|_| ScanIssue::ChangedDuringRead)?;
        let before = check.snapshot.map_err(|_| ScanIssue::ChangedDuringRead)?;
        verify_fingerprint(
            source,
            before.length,
            check.full.unwrap(),
            &hash,
            &mut check.bytes_read,
        )?;
        if let Some((offset, digest)) = check.base.filter(|(offset, _)| *offset != before.length) {
            verify_fingerprint(source, offset, digest, &hash, &mut check.bytes_read)?;
        }
        let outcome = [&p, &c][index];
        if outcome.reason == ReconcileReason::PreviousBatchPending
            || outcome.batch.status == ReadStatus::UnsupportedEncoding
        {
            continue;
        }
        if let Some(cursor) = next.cursors[index]
            .as_ref()
            .filter(|cursor| Some(cursor.identity) == before.identity)
        {
            let offset = cursor.position.offset;
            if offset != before.length && check.base.is_none_or(|(base, _)| offset != base) {
                verify_fingerprint(
                    source,
                    offset,
                    cursor.fingerprint,
                    &hash,
                    &mut check.bytes_read,
                )?;
            }
        }
    }
    p.boundary_bytes_read = checks[0].bytes_read;
    c.boundary_bytes_read = checks[1].bytes_read;
    p.coverage_unknown |= confirmed.cursors[0].as_ref().is_some_and(|old| {
        old.position.offset < old.last_length
            && p.generation != Some(old.generation)
            && c.generation != Some(old.generation)
    });
    Ok(PreparedBatch {
        base: confirmed.clone(),
        candidate: AcceptedBatch {
            state: next,
            sources: [p, c],
        },
    })
}

fn existing_cursor(snapshot: FileSnapshot, state: &CursorState) -> Option<(usize, &Cursor)> {
    let id = snapshot.identity?;
    state
        .cursors
        .iter()
        .enumerate()
        .filter_map(|(index, cursor)| {
            cursor
                .as_ref()
                .filter(|cursor| cursor.identity == id)
                .map(|cursor| (index, cursor))
        })
        .max_by_key(|(_, cursor)| (cursor.generation, cursor.position.offset))
}

fn same_file(a: &OpenCheck, b: &OpenCheck) -> bool {
    matches!((a.snapshot, b.snapshot), (Ok(a), Ok(b)) if a.identity.is_some() && a.identity == b.identity)
}

fn untouched(
    index: usize,
    check: &OpenCheck,
    state: &CursorState,
    reason: ReconcileReason,
) -> ReconciledSource {
    let cursor = state.cursors[index].as_ref();
    let from = cursor.map_or_else(ReadPosition::default, |cursor| cursor.position);
    let status = match check.snapshot {
        Ok(_) => ReadStatus::Complete,
        Err(issue) => ReadStatus::Unavailable(issue),
    };
    ReconciledSource {
        batch: LogBatch::new(ROLES[index], check.snapshot.ok(), from, status),
        reason,
        from,
        generation: cursor.map(|cursor| cursor.generation),
        review: None,
        coverage_unknown: matches!(status, ReadStatus::Unavailable(_)),
        boundary_bytes_read: 0,
    }
}

fn reconcile_source(
    input: &mut Result<impl LogInput, PathIssue>,
    check: &mut OpenCheck,
    index: usize,
    context: &ScanContext<'_>,
    next: &mut CursorState,
    overlap: u64,
    cancelled: &mut dyn FnMut() -> bool,
) -> Result<ReconciledSource, ScanIssue> {
    let ScanContext {
        confirmed,
        hash,
        limits,
    } = *context;
    let Ok(input) = input else {
        return Ok(untouched(
            index,
            check,
            confirmed,
            ReconcileReason::Unavailable,
        ));
    };
    let snapshot = input.snapshot();
    let identity = snapshot.identity.ok_or(ScanIssue::IdentityUnavailable)?;
    let existing = existing_cursor(snapshot, confirmed);
    let mut reason = if confirmed.cursors[index].is_some() {
        ReconcileReason::Recreated
    } else {
        ReconcileReason::Initial
    };
    let mut resume = None;
    if let Some((old_index, old)) = existing {
        if snapshot.length < old.last_length || snapshot.length < old.position.offset {
            reason = ReconcileReason::Truncated;
        } else {
            let offset = old.position.offset;
            let boundary = if offset == snapshot.length {
                check.full.unwrap()
            } else {
                fingerprint(input, offset, hash, &mut check.bytes_read)?
            };
            if boundary == old.fingerprint {
                check.base = Some((offset, boundary));
                reason = if old_index != index
                    && confirmed.cursors[index]
                        .as_ref()
                        .is_none_or(|cursor| cursor.generation != old.generation)
                {
                    ReconcileReason::Renamed
                } else if offset == snapshot.length {
                    ReconcileReason::Unchanged
                } else {
                    ReconcileReason::Continued
                };
                resume = Some(old);
            } else {
                reason = ReconcileReason::BoundaryChanged;
            }
        }
    }
    let from = resume.map_or_else(ReadPosition::default, |old| old.position);
    let generation = if let Some(old) = resume {
        old.generation
    } else {
        next.generation = next
            .generation
            .checked_add(1)
            .ok_or(ScanIssue::StateLimit)?;
        next.generation
    };
    let lost_current = reason == ReconcileReason::Recreated
        && index == 1
        && confirmed.cursors[1].as_ref().is_some_and(|old| {
            next.cursors[0]
                .as_ref()
                .is_none_or(|p| p.generation != old.generation)
        });
    let changed_history = lost_current
        || matches!(
            reason,
            ReconcileReason::Truncated | ReconcileReason::BoundaryChanged
        )
        || (reason == ReconcileReason::Recreated && index == 0);
    let (review_until, review_reason) = if let Some(old) = resume {
        (old.review_until, old.review_reason)
    } else if changed_history {
        (snapshot.length, ReviewReason::ChangedHistory)
    } else {
        (overlap, ReviewReason::Overlap)
    };
    let batch = if let Some(old) = resume.filter(|old| {
        old.waiting_tail.is_some()
            && old.waiting_tail == check.full
            && old.last_length == snapshot.length
    }) {
        if reason == ReconcileReason::Continued {
            reason = ReconcileReason::Unchanged;
        }
        LogBatch::new(
            ROLES[index],
            Some(snapshot),
            old.position,
            ReadStatus::WaitingForLineEnd,
        )
    } else {
        input.read_batch(from, limits, cancelled)
    };
    if batch.status == ReadStatus::Cancelled {
        return Err(ScanIssue::Cancelled);
    }
    if batch.status == ReadStatus::InvalidPosition {
        return Err(ScanIssue::ChangedDuringRead);
    }
    let offset = batch.next.offset;
    let coverage_unknown = changed_history
        || from.offset < review_until
        || matches!(
            batch.status,
            ReadStatus::Interrupted | ReadStatus::UnsupportedEncoding
        );
    let end_review = offset.min(review_until);
    let review = (end_review > from.offset).then_some(ReviewRange {
        bytes: from.offset..end_review,
        reason: review_reason,
    });
    if batch.status != ReadStatus::UnsupportedEncoding {
        let fingerprint = if offset == snapshot.length {
            check.full.unwrap()
        } else {
            fingerprint(input, offset, hash, &mut check.bytes_read)?
        };
        let waiting_tail = if batch.status == ReadStatus::WaitingForLineEnd {
            check.full
        } else {
            None
        };
        next.cursors[index] = Some(Cursor {
            identity,
            generation,
            position: batch.next,
            last_length: snapshot.length,
            fingerprint,
            waiting_tail,
            review_until,
            review_reason,
        });
    }
    Ok(ReconciledSource {
        batch,
        reason,
        generation: Some(generation),
        from,
        review,
        coverage_unknown,
        boundary_bytes_read: 0,
    })
}

fn shared_boundary(
    previous: &mut impl LogInput,
    previous_end: u64,
    current: &mut impl LogInput,
    previous_bytes: &mut u64,
    current_bytes: &mut u64,
) -> Result<u64, ScanIssue> {
    let mut tail = [0; WINDOW + 1];
    let start = previous_end.saturating_sub(tail.len() as u64);
    let tail = &mut tail[..(previous_end - start) as usize];
    read_boundary(previous, start, tail, previous_bytes)?;
    let mut head = [0; WINDOW];
    let head = &mut head[..current.snapshot().length.min(WINDOW as u64) as usize];
    read_boundary(current, 0, head, current_bytes)?;
    let starts = (0..tail.len()).filter(|&index| {
        if index == 0 {
            start == 0
        } else {
            tail[index - 1] == b'\n'
        }
    });
    Ok(starts
        .map(|index| &tail[index..])
        .find(|suffix| head.starts_with(suffix) && suffix.last() == Some(&b'\n'))
        .map_or(0, |overlap| overlap.len() as u64))
}

fn verify_fingerprint(
    input: &mut impl LogInput,
    offset: u64,
    expected: Fingerprint,
    hash: &Sha256,
    bytes_read: &mut u64,
) -> Result<(), ScanIssue> {
    if fingerprint(input, offset, hash, bytes_read).is_ok_and(|actual| actual == expected) {
        Ok(())
    } else {
        Err(ScanIssue::ChangedDuringRead)
    }
}

fn fingerprint(
    input: &mut impl LogInput,
    end: u64,
    hash: &Sha256,
    bytes_read: &mut u64,
) -> Result<Fingerprint, ScanIssue> {
    let mut window = [0; WINDOW];
    let size = end.min(WINDOW as u64);
    let window = &mut window[..size as usize];
    read_boundary(input, 0, window, bytes_read)?;
    let first = hash.digest(window)?;
    let last = if end > size {
        read_boundary(input, end - size, window, bytes_read)?;
        hash.digest(window)?
    } else {
        first
    };
    Ok(Fingerprint {
        version: BOUNDARY_VERSION,
        first,
        last,
    })
}

fn read_boundary(
    input: &mut impl LogInput,
    offset: u64,
    buffer: &mut [u8],
    bytes_read: &mut u64,
) -> Result<(), ScanIssue> {
    if !buffer.is_empty() {
        input
            .read_at(offset, buffer)
            .map_err(|_| ScanIssue::BoundaryUnavailable)?;
        *bytes_read += buffer.len() as u64;
    }
    Ok(())
}

pub(crate) struct Sha256(*mut c_void);

impl Sha256 {
    pub(crate) fn new() -> Result<Self, ScanIssue> {
        let name = [83u16, 72, 65, 50, 53, 54, 0];
        let mut handle = null_mut();
        // SAFETY: the algorithm name is a terminated UTF-16 string and handle is writable.
        let status = unsafe { BCryptOpenAlgorithmProvider(&mut handle, name.as_ptr(), null(), 0) };
        if status == 0 && !handle.is_null() {
            Ok(Self(handle))
        } else {
            Err(ScanIssue::BoundaryUnavailable)
        }
    }

    pub(crate) fn digest(&self, bytes: &[u8]) -> Result<[u8; 32], ScanIssue> {
        let length = u32::try_from(bytes.len()).map_err(|_| ScanIssue::BoundaryUnavailable)?;
        let mut output = [0; 32];
        // SAFETY: the SHA-256 handle is live and the input and output sizes describe
        // the bounded readable and writable slices. This is an unkeyed digest.
        let status = unsafe {
            BCryptHash(
                self.0,
                null(),
                0,
                bytes.as_ptr(),
                length,
                output.as_mut_ptr(),
                32,
            )
        };
        if status == 0 {
            Ok(output)
        } else {
            Err(ScanIssue::BoundaryUnavailable)
        }
    }
}

impl Drop for Sha256 {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by Self and released once.
        unsafe { BCryptCloseAlgorithmProvider(self.0, 0) };
    }
}

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptOpenAlgorithmProvider(
        handle: *mut *mut c_void,
        algorithm: *const u16,
        implementation: *const u16,
        flags: u32,
    ) -> i32;
    fn BCryptHash(
        handle: *mut c_void,
        secret: *const u8,
        secret_len: u32,
        input: *const u8,
        input_len: u32,
        output: *mut u8,
        output_len: u32,
    ) -> i32;
    fn BCryptCloseAlgorithmProvider(handle: *mut c_void, flags: u32) -> i32;
}
