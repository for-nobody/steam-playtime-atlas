use super::reviews::{PendingReview, apply_reviews};
use super::{RuntimeWrite, StoreIssue};
use crate::collection::dual_logs::ReadPosition;
use crate::collection::incremental::checkpoint::{Checkpoint, Slot};
use crate::collection::incremental::{AcceptedBatch, CursorState, ReviewReason};
use rusqlite::{Connection, Error as SqlError, Row, params};

use super::super::database_state;

pub(in super::super) fn restore(db: &Connection) -> Result<CursorState, StoreIssue> {
    let header = database_state(db)?;
    let checkpoint = read_slots(db, header.cursor_version, header.generation).map_err(|error| {
        match StoreIssue::from(error) {
            StoreIssue::Busy => StoreIssue::Busy,
            _ => StoreIssue::CursorCorrupt,
        }
    })?;
    CursorState::restore(header.cursor_format, checkpoint).map_err(StoreIssue::CursorNeedsReview)
}

fn read_slots(db: &Connection, version: u64, generation: u64) -> rusqlite::Result<Checkpoint> {
    let mut slots = [None, None];
    let mut statement = db.prepare(
        "SELECT role,generation,volume_id,file_id,byte_offset,next_line,last_length,
                boundary_version,first_digest,last_digest,waiting_first,waiting_last,review_until,review_reason
         FROM source_cursors",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let role = row.get::<_, u8>(0)?;
        let slot = slots
            .get_mut(usize::from(role))
            .ok_or(SqlError::InvalidQuery)?;
        if slot.is_some() {
            return Err(SqlError::InvalidQuery);
        }
        *slot = Some(read_slot(row)?);
    }
    Ok(Checkpoint {
        version,
        generation,
        slots,
    })
}

fn read_slot(row: &Row<'_>) -> rusqlite::Result<Slot> {
    let waiting = match (row.get(10)?, row.get(11)?) {
        (None, None) => None,
        (Some(first), Some(last)) => Some((first, last)),
        _ => return Err(SqlError::InvalidQuery),
    };
    Ok(Slot {
        generation: u64::from_be_bytes(row.get(1)?),
        volume: u64::from_be_bytes(row.get(2)?),
        file: row.get(3)?,
        position: ReadPosition {
            offset: u64::from_be_bytes(row.get(4)?),
            next_line: u64::from_be_bytes(row.get(5)?),
        },
        last_length: u64::from_be_bytes(row.get(6)?),
        boundary_version: row.get(7)?,
        first: row.get(8)?,
        last: row.get(9)?,
        waiting,
        review_until: u64::from_be_bytes(row.get(12)?),
        review_reason: decode_reason(row.get(13)?)?,
    })
}

pub(super) fn decode_reason(reason: i64) -> rusqlite::Result<ReviewReason> {
    match reason {
        1 => Ok(ReviewReason::Overlap),
        2 => Ok(ReviewReason::ChangedHistory),
        _ => Err(SqlError::InvalidQuery),
    }
}

pub(super) fn encode_reason(reason: ReviewReason) -> i64 {
    match reason {
        ReviewReason::Overlap => 1,
        ReviewReason::ChangedHistory => 2,
    }
}

impl RuntimeWrite<'_> {
    /// Stage a candidate previously accepted against the supplied M2 baseline.
    /// The collection writer also has to account for its non-disputed observations.
    pub(crate) fn stage_checkpoint(
        mut self,
        base: &CursorState,
        accepted: &AcceptedBatch,
        reviews: &[PendingReview],
    ) -> Result<Self, StoreIssue> {
        if &self.confirmed_cursor()? != base {
            return Err(StoreIssue::StaleCursor);
        }
        let candidate = &accepted.state;
        if base.version().checked_add(1) != Some(candidate.version()) {
            return Err(StoreIssue::InvalidInput);
        }
        if apply_reviews(&self.tx, &accepted.sources, reviews)? {
            self.business_changed = true;
        }
        if !base.same_progress(candidate) {
            stage_slots(&self.tx, base.checkpoint(), candidate.checkpoint())?;
        }
        Ok(self)
    }
}

fn stage_slots(db: &Connection, previous: Checkpoint, next: Checkpoint) -> Result<(), StoreIssue> {
    if next.generation < previous.generation {
        return Err(StoreIssue::InvalidInput);
    }
    for (role, (old, new)) in [0u8, 1]
        .into_iter()
        .zip(previous.slots.into_iter().zip(next.slots))
    {
        if old == new {
            continue;
        }
        let slot = new.ok_or(StoreIssue::InvalidInput)?;
        if old.is_some_and(|old| {
            old.generation == slot.generation && slot.position.offset < old.position.offset
        }) {
            return Err(StoreIssue::InvalidInput);
        }
        let (waiting_first, waiting_last) = slot.waiting.unzip();
        db.execute(
            "INSERT INTO source_cursors VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
             ON CONFLICT(role) DO UPDATE SET
               generation=excluded.generation,volume_id=excluded.volume_id,file_id=excluded.file_id,
               byte_offset=excluded.byte_offset,next_line=excluded.next_line,last_length=excluded.last_length,
               boundary_version=excluded.boundary_version,first_digest=excluded.first_digest,last_digest=excluded.last_digest,
               waiting_first=excluded.waiting_first,waiting_last=excluded.waiting_last,
               review_until=excluded.review_until,review_reason=excluded.review_reason",
            params![
                role, slot.generation.to_be_bytes(), slot.volume.to_be_bytes(), slot.file,
                slot.position.offset.to_be_bytes(), slot.position.next_line.to_be_bytes(),
                slot.last_length.to_be_bytes(), slot.boundary_version, slot.first, slot.last,
                waiting_first, waiting_last, slot.review_until.to_be_bytes(), encode_reason(slot.review_reason),
            ],
        )?;
    }
    if db.execute(
        "UPDATE runtime_state SET cursor_version=?1,generation=?2 WHERE singleton=1",
        params![next.version.to_be_bytes(), next.generation.to_be_bytes()],
    )? != 1
    {
        return Err(StoreIssue::InvalidMetadata);
    }
    Ok(())
}
