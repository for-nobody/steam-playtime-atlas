use super::{
    BOUNDARY_VERSION, Cursor, CursorState, FileIdentity, Fingerprint, ReadPosition, ReviewReason,
};

pub(crate) const FORMAT: u32 = 1;

pub(crate) struct Checkpoint {
    pub(crate) version: u64,
    pub(crate) generation: u64,
    pub(crate) slots: [Option<Slot>; 2],
}

#[derive(PartialEq, Eq)]
pub(crate) struct Slot {
    pub(crate) generation: u64,
    pub(crate) volume: u64,
    pub(crate) file: [u8; 16],
    pub(crate) position: ReadPosition,
    pub(crate) last_length: u64,
    pub(crate) boundary_version: u8,
    pub(crate) first: [u8; 32],
    pub(crate) last: [u8; 32],
    pub(crate) waiting: Option<([u8; 32], [u8; 32])>,
    pub(crate) review_until: u64,
    pub(crate) review_reason: ReviewReason,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RestoreIssue {
    Format,
    BoundaryVersion,
    Generation,
    Position,
    PendingBoundary,
}

impl CursorState {
    pub(crate) fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            version: self.version,
            generation: self.generation,
            slots: self.cursors.each_ref().map(|slot| {
                slot.as_ref().map(|cursor| {
                    let (volume, file) = cursor.identity.parts();
                    Slot {
                        generation: cursor.generation,
                        volume,
                        file,
                        position: cursor.position,
                        last_length: cursor.last_length,
                        boundary_version: cursor.fingerprint.version,
                        first: cursor.fingerprint.first,
                        last: cursor.fingerprint.last,
                        waiting: cursor.waiting_tail.map(|tail| (tail.first, tail.last)),
                        review_until: cursor.review_until,
                        review_reason: cursor.review_reason,
                    }
                })
            }),
        }
    }

    pub(crate) fn restore(format: u32, checkpoint: Checkpoint) -> Result<Self, RestoreIssue> {
        if format != FORMAT {
            return Err(RestoreIssue::Format);
        }
        if checkpoint.version == 0 && checkpoint.generation != 0 {
            return Err(RestoreIssue::Generation);
        }
        let [previous, current] = checkpoint.slots;
        let cursors = [previous, current].map(|slot| {
            slot.map(|slot| slot.restore(checkpoint.generation))
                .transpose()
        });
        let [previous, current] = cursors;
        let cursors = [previous?, current?];
        if let [Some(previous), Some(current)] = &cursors
            && previous.generation == current.generation
            && previous.identity != current.identity
        {
            return Err(RestoreIssue::Generation);
        }
        Ok(Self {
            version: checkpoint.version,
            generation: checkpoint.generation,
            cursors,
        })
    }

    pub(crate) fn same_progress(&self, next: &Self) -> bool {
        // M2 can reserve a version and generation for inputs it cannot read.
        // Only an actual slot change adopts the candidate counters.
        self.cursors == next.cursors
    }
}

impl Slot {
    fn restore(self, global_generation: u64) -> Result<Cursor, RestoreIssue> {
        if self.boundary_version != BOUNDARY_VERSION {
            return Err(RestoreIssue::BoundaryVersion);
        }
        if self.generation == 0 || self.generation > global_generation {
            return Err(RestoreIssue::Generation);
        }
        if self.position.next_line == 0
            || (self.position.offset == 0) != (self.position.next_line == 1)
            || self.position.next_line - 1 > self.position.offset
            || self.position.offset > self.last_length
            || self.review_until > self.last_length
        {
            return Err(RestoreIssue::Position);
        }
        if self.waiting.is_some() && self.position.offset == self.last_length {
            return Err(RestoreIssue::PendingBoundary);
        }
        Ok(Cursor {
            generation: self.generation,
            position: self.position,
            last_length: self.last_length,
            identity: FileIdentity::from_parts(self.volume, self.file),
            fingerprint: Fingerprint {
                version: self.boundary_version,
                first: self.first,
                last: self.last,
            },
            waiting_tail: self.waiting.map(|(first, last)| Fingerprint {
                version: self.boundary_version,
                first,
                last,
            }),
            review_until: self.review_until,
            review_reason: self.review_reason,
        })
    }
}
