//! Typed review operation shared by one-session and multi-session confirmations.
use super::super::super::domain::{Completeness, TimeSource};
use super::super::{HistorySnapshot, database_state, request::advance_version, schema_version};
use super::*;
use std::collections::BTreeMap;

pub(crate) type Segment = (i64, i64, i16);
pub(crate) type Segments = BTreeMap<(SessionId, i64), Vec<Segment>>;
pub(crate) fn eligibility(v: &SessionValues, game_excluded: bool) -> &'static str {
    if game_excluded || v.excluded {
        return "excluded";
    }
    if v.completeness != Completeness::Complete {
        return "incomplete";
    }
    let (Some(a), Some(b)) = (&v.start, &v.end) else {
        return "incomplete";
    };
    let Some((start, end)) = a.utc_micros.zip(b.utc_micros) else {
        return "unresolved";
    };
    if start > end {
        return "conflict";
    }
    for p in [a, b] {
        if p.source == TimeSource::Unknown {
            return "unreliable";
        }
        if let (Some(c), Some(m), Some(u)) = (p.local, p.offset_minutes, p.utc_micros) {
            let t = c.time;
            let years = i64::from(t.year) - 1;
            let leap = t.year.is_multiple_of(4)
                && (!t.year.is_multiple_of(100) || t.year.is_multiple_of(400));
            let days = years * 365 + years / 4 - years / 100 + years / 400 - 719162
                + [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][usize::from(t.month) - 1]
                + i64::from(t.month > 2 && leap)
                + i64::from(t.day)
                - 1;
            let seconds = days * 86400
                + i64::from(t.hour) * 3600
                + (i64::from(t.minute) - i64::from(m)) * 60
                + i64::from(t.second);
            if seconds * 1_000_000 + i64::from(c.microsecond) != u {
                return "conflict";
            }
        }
    }
    if a.source == TimeSource::Estimated || b.source == TimeSource::Estimated {
        "ready"
    } else {
        "formal"
    }
}

pub(crate) fn confirmed(v: &SessionValues, excluded: bool) -> Result<SessionValues, StoreIssue> {
    if eligibility(v, excluded) != "ready" {
        return Err(StoreIssue::InvalidInput);
    }
    let mut result = v.clone();
    for value in [&mut result.start, &mut result.end].into_iter().flatten() {
        if value.source == TimeSource::Estimated {
            value.source = TimeSource::UserConfirmed;
        }
    }
    Ok(result)
}

pub(crate) struct Member {
    pub id: SessionId,
    pub parent: i64,
    pub after: SessionValues,
    pub basis: u8,
    pub segments: Vec<Segment>,
}
pub(crate) struct Batch {
    pub action: u8, // 1 confirm, 2 calendar, 3 undo
    pub reverses: Option<i64>,
    pub members: Vec<Member>,
}
#[derive(Default)]
pub(crate) struct Group {
    pub number: i64,
    pub action: u8,
    pub modified: i64,
    pub reverses: Option<i64>,
    pub members: Vec<(SessionId, i64, u8)>,
}
#[derive(Default)]
pub(crate) struct Archive {
    pub segments: Segments,
    pub groups: Vec<Group>,
}
impl HistorySnapshot<'_> {
    pub(crate) fn archive(&self) -> Result<Archive, StoreIssue> {
        let mut archive = Archive::default();
        if schema_version(&self.transaction)? == 1 {
            return Ok(archive);
        }
        let mut q = self.transaction.prepare(
            "SELECT r.session_id,r.revision_no,c.starts,c.ends,c.minutes
            FROM calendar_segments c JOIN revisions r ON r.after_value=c.value_id
            ORDER BY r.session_id,r.revision_no,c.starts",
        )?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            archive
                .segments
                .entry((r.get(0)?, r.get(1)?))
                .or_default()
                .push((r.get(2)?, r.get(3)?, r.get(4)?));
        }
        let mut q=self.transaction.prepare("SELECT b.batch_no,b.action,b.modified,b.reverses,m.session_id,m.revision_no,m.basis
            FROM review_batches b JOIN review_members m USING(batch_no) ORDER BY b.batch_no,m.session_id")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let number = r.get(0)?;
            if archive.groups.last().is_none_or(|g| g.number != number) {
                archive.groups.push(Group {
                    number,
                    action: r.get(1)?,
                    modified: r.get(2)?,
                    reverses: r.get(3)?,
                    members: vec![],
                });
            }
            archive
                .groups
                .last_mut()
                .unwrap()
                .members
                .push((r.get(4)?, r.get(5)?, r.get(6)?));
        }
        Ok(archive)
    }
}
fn binding(batch: &Batch, guard: &Guard<'_>, reason: Option<&str>) -> Result<[u8; 32], StoreIssue> {
    if !(1..=10000).contains(&batch.members.len())
        || !(1..=3).contains(&batch.action)
        || (batch.action == 3) != batch.reverses.is_some()
        || batch.members.windows(2).any(|p| p[0].id >= p[1].id)
    {
        return Err(StoreIssue::InvalidInput);
    }
    let mut c = Content::new(b"review-v2");
    c.bytes(&guard.device);
    c.unsigned(guard.version);
    c.text(reason)?;
    c.number(batch.action.into());
    c.number(batch.reverses.unwrap_or(0));
    for m in &batch.members {
        c.bytes(&m.id);
        c.number(m.parent);
        c.values(&m.after)?;
        c.number(m.basis.into());
        c.number(m.segments.len() as i64);
        for &(a, b, offset) in &m.segments {
            c.number(a);
            c.number(b);
            c.number(offset.into());
        }
    }
    c.digest()
}

impl Store {
    pub(crate) fn apply_review(
        &mut self,
        root: RequestId,
        batch: &Batch,
        reason: Option<&str>,
        guard: &Guard<'_>,
        #[cfg(test)] mut gate: impl FnMut(usize) -> Result<(), StoreIssue>,
    ) -> Result<(i64, Option<i64>), StoreIssue> {
        let digest = binding(batch, guard, reason)?;
        let tx = self.edit_transaction(Some(guard))?;
        if !(guard.authorized)() {
            return Err(StoreIssue::Cancelled);
        }
        if database_state(&tx)?.device_id != guard.device {
            return Err(StoreIssue::StaleBusiness);
        }
        let receipt = tx
            .query_row(
                "SELECT digest,result_version,batch_no FROM review_batches WHERE root_id=?",
                [root],
                |r| Ok((r.get::<_, [u8; 32]>(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        if let Some((saved, version, number)) = receipt {
            return if digest == saved {
                Ok((version, Some(number)))
            } else {
                Err(StoreIssue::RequestConflict)
            };
        }
        if guard.lookup {
            return Err(StoreIssue::NotFound);
        }
        Guard::check(Some(guard), &tx)?;
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM write_requests WHERE request_id=?)",
            [root],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(StoreIssue::RequestConflict);
        }
        let count = batch.members.len() as i64;
        if let Some(original) = batch.reverses {
            let valid=tx.query_row("SELECT EXISTS(SELECT 1 FROM review_batches WHERE batch_no=? AND members=? AND action<>3)",
                params![original,count],|r|r.get::<_,bool>(0))?;
            if !valid {
                return Err(StoreIssue::Conflict);
            }
        }
        let version = advance_version(&tx)?;
        let modified = now_utc()?;
        let number:i64=tx.query_row("INSERT INTO review_batches(root_id,digest,action,reverses,result_version,members,modified)
            VALUES(?,?,?,?,?,?,?) RETURNING batch_no",params![root,digest,batch.action,batch.reverses,version,count,modified],|r|r.get(0))?;
        for (i, m) in batch.members.iter().enumerate() {
            let head = Head::load(&tx, m.id)?;
            head.require_parent(m.parent)?;
            let before = load_values(&tx, head.value)?;
            let (operation, after) = if let Some(original) = batch.reverses {
                let prior=tx.query_row("SELECT r.before_value FROM revisions r JOIN review_members m USING(session_id,revision_no)
                    WHERE m.batch_no=? AND m.session_id=? AND m.revision_no=?",params![original,m.id,m.parent],|r|r.get(0))
                    .optional()?.ok_or(StoreIssue::StaleParent)?;
                if load_values(&tx, prior)? != m.after {
                    return Err(StoreIssue::Conflict);
                }
                (Operation::Undo, prior)
            } else {
                let excluded=tx.query_row("SELECT coalesce((SELECT p.after_excluded FROM app_policy_history p
                    WHERE p.app_id=s.app_id ORDER BY version DESC LIMIT 1),0) FROM sessions s WHERE s.session_id=?",[m.id],|r|r.get(0))?;
                if batch.action == 1 {
                    if confirmed(&before, excluded)? != m.after {
                        return Err(StoreIssue::Conflict);
                    }
                } else if before != m.after || eligibility(&before, excluded) != "formal" {
                    return Err(StoreIssue::InvalidInput);
                }
                let old = segments(&tx, head.value)?;
                if batch.action == 2 && old == m.segments {
                    return Err(StoreIssue::NoChange);
                }
                let value = insert_values(&tx, &m.after)?;
                let mut edge = m.after.start.as_ref().unwrap().utc_micros.unwrap();
                let end = m.after.end.as_ref().unwrap().utc_micros.unwrap();
                for &(a, b, offset) in &m.segments {
                    if a < edge || b <= a || b > end || !(-1439..=1439).contains(&offset) {
                        return Err(StoreIssue::InvalidInput);
                    }
                    tx.execute(
                        "INSERT INTO calendar_segments VALUES(?,?,?,?)",
                        params![value, a, b, offset],
                    )?;
                    edge = b;
                }
                (Operation::Replace, value)
            };
            let mut c = Content::new(b"review-member");
            c.bytes(&root);
            c.bytes(&digest);
            c.unsigned(i as u64);
            let request = c.digest()?[..16].try_into().unwrap();
            Request::new(request, Kind::Revision, &c)?.record_at(&tx, version)?;
            let rev = write_revision(
                &tx,
                NewRevision {
                    session: m.id,
                    head,
                    after,
                    operation,
                    request,
                    reason,
                    modified,
                },
            )?;
            tx.execute(
                "INSERT INTO review_members VALUES(?,?,?,?)",
                params![number, m.id, rev, m.basis],
            )?;
            #[cfg(test)]
            gate(i + 1)?;
        }
        #[cfg(test)]
        gate(0)?;
        if !(guard.authorized)() {
            return Err(StoreIssue::Cancelled);
        }
        if !(guard.fresh)() {
            return Err(StoreIssue::StaleBusiness);
        }
        tx.commit()?;
        Ok((version, Some(number)))
    }
}
fn segments(db: &Connection, value: i64) -> Result<Vec<Segment>, StoreIssue> {
    let mut s = db.prepare(
        "SELECT starts,ends,minutes FROM calendar_segments WHERE value_id=? ORDER BY starts",
    )?;
    Ok(
        s.query_map([value], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?,
    )
}
