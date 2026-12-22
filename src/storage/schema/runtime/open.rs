use super::super::{
    Endpoint, OriginalSession, Store, StoreIssue, decode_app, insert_point, valid_utc,
};
use super::RuntimeWrite;
use super::games::ensure_game;
use crate::collection::log_events::AppIdentity;
use rusqlite::{Connection, Error as SqlError, OptionalExtension, Row, Transaction, params};
use std::collections::BTreeMap;

pub(crate) const MAX_PROCESSES: u16 = 1024;
const OPEN_PAGE_LIMIT: u16 = 256;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i64)]
pub(crate) enum OpenState {
    Tracking = 1,
    NeedsReview = 2,
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct OpenProcess {
    pub(crate) pid: u32,
    pub(crate) instance: u64,
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct OpenSession {
    pub(crate) id: [u8; 16],
    pub(crate) app: AppIdentity,
    pub(crate) account: Option<[u8; 16]>,
    pub(crate) state: OpenState,
    pub(crate) start: Option<Endpoint>,
    pub(crate) end_candidate: Option<Endpoint>,
    pub(crate) last_reliable: Option<Endpoint>,
    pub(crate) processes: BTreeMap<OpenProcess, Option<i64>>,
}

struct StoredOpen {
    value: OpenSession,
    points: [Option<i64>; 3],
}

impl Store {
    pub(crate) fn open_session(&mut self, id: [u8; 16]) -> Result<Option<OpenSession>, StoreIssue> {
        let tx = self.database.connection.transaction()?;
        let open = lookup(&tx, id)?.map(|stored| stored.value);
        tx.commit()?;
        Ok(open)
    }

    pub(crate) fn open_sessions_page(
        &mut self,
        after: Option<[u8; 16]>,
        limit: u16,
    ) -> Result<Vec<OpenSession>, StoreIssue> {
        if !(1..=OPEN_PAGE_LIMIT).contains(&limit) {
            return Err(StoreIssue::InvalidInput);
        }
        let tx = self.database.connection.transaction()?;
        let opens = read_page(&tx, after, limit)?;
        tx.commit()?;
        Ok(opens)
    }
}

pub(in super::super) fn read_all(db: &Connection) -> Result<Vec<OpenSession>, StoreIssue> {
    let mut values = Vec::new();
    let mut after = None;
    loop {
        let page = read_page(db, after, OPEN_PAGE_LIMIT)?;
        let done = page.len() < usize::from(OPEN_PAGE_LIMIT);
        after = page.last().map(|open| open.id);
        values.extend(page);
        if done {
            return Ok(values);
        }
    }
}

fn read_page(
    db: &Connection,
    after: Option<[u8; 16]>,
    limit: u16,
) -> Result<Vec<OpenSession>, StoreIssue> {
    let mut statement = db.prepare(OPEN_PAGE)?;
    let opens = statement
        .query_map(params![after, limit], read_row)?
        .collect::<Result<Vec<_>, _>>()?;
    opens
        .into_iter()
        .map(|mut open| {
            load_processes(db, &mut open.value)?;
            Ok(open.value)
        })
        .collect()
}

impl RuntimeWrite<'_> {
    pub(super) fn require_open(&self, previous: &OpenSession) -> Result<(), StoreIssue> {
        if !lookup(&self.tx, previous.id)?.is_some_and(|record| record.value == *previous) {
            return Err(StoreIssue::Conflict);
        }
        Ok(())
    }

    pub(super) fn stage_original(mut self, original: &OriginalSession) -> Result<Self, StoreIssue> {
        if has_open(&self.tx, original.id)? {
            return Err(StoreIssue::Conflict);
        }
        ensure_game(&self.tx, original.app)?;
        let (_, inserted) = Store::append_original_in(&self.tx, original)?;
        self.business_changed |= inserted;
        Ok(self)
    }

    pub(crate) fn stage_open(mut self, next: &OpenSession) -> Result<Self, StoreIssue> {
        check(next)?;
        let archived: bool = self.tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE session_id=?1)",
            [next.id],
            |row| row.get(0),
        )?;
        if archived {
            return Err(StoreIssue::Conflict);
        }
        let existing = lookup(&self.tx, next.id)?;
        if existing.as_ref().is_some_and(|old| old.value == *next) {
            return Ok(self);
        }
        if existing
            .as_ref()
            .is_some_and(|old| old.value.app != next.app || old.value.account != next.account)
        {
            return Err(StoreIssue::Conflict);
        }
        let app = ensure_game(&self.tx, next.app)?;
        let mut points = [None, None, None];
        let next_points = [&next.start, &next.end_candidate, &next.last_reliable];
        for (index, point) in next_points.into_iter().enumerate() {
            points[index] = if let Some(old) = &existing
                && [
                    &old.value.start,
                    &old.value.end_candidate,
                    &old.value.last_reliable,
                ][index]
                    == point
            {
                old.points[index]
            } else {
                insert_point(&self.tx, point.as_ref())?
            };
        }
        self.tx.execute(
            "INSERT INTO open_sessions VALUES (?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(open_id) DO UPDATE SET state=excluded.state,start_point=excluded.start_point,
                end_candidate=excluded.end_candidate,last_reliable_point=excluded.last_reliable_point",
            params![next.id, app, next.account, next.state as i64, points[0], points[1], points[2]],
        )?;
        if existing
            .as_ref()
            .is_none_or(|old| old.value.processes != next.processes)
        {
            self.tx
                .execute("DELETE FROM open_processes WHERE open_id=?1", [next.id])?;
            let mut insert = self
                .tx
                .prepare("INSERT INTO open_processes VALUES (?1,?2,?3,?4)")?;
            for (process, created) in &next.processes {
                insert.execute(params![
                    next.id,
                    process.pid,
                    process.instance.to_be_bytes(),
                    created
                ])?;
            }
        }
        if let Some(old) = existing {
            prune_points(
                &self.tx,
                old.points.map(|id| id.filter(|_| !points.contains(&id))),
            )?;
        }
        self.business_changed = true;
        Ok(self)
    }

    pub(crate) fn stage_archive(mut self, original: &OriginalSession) -> Result<Self, StoreIssue> {
        let open = lookup(&self.tx, original.id)?.ok_or(StoreIssue::NotFound)?;
        if open.value.app != original.app || open.value.account != original.account {
            return Err(StoreIssue::Conflict);
        }
        Store::append_original_in(&self.tx, original)?;
        self.tx
            .execute("DELETE FROM open_processes WHERE open_id=?1", [original.id])?;
        if self
            .tx
            .execute("DELETE FROM open_sessions WHERE open_id=?1", [original.id])?
            != 1
        {
            return Err(StoreIssue::InvalidMetadata);
        }
        prune_points(&self.tx, open.points)?;
        self.business_changed = true;
        Ok(self)
    }
}

pub(in super::super) fn has_open(db: &Connection, id: [u8; 16]) -> Result<bool, StoreIssue> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM open_sessions WHERE open_id=?1)",
        [id],
        |row| row.get(0),
    )?)
}

fn check(value: &OpenSession) -> Result<(), StoreIssue> {
    if value.processes.len() > usize::from(MAX_PROCESSES)
        || value.processes.iter().any(|(process, created)| {
            process.pid == 0 || created.is_some_and(|utc| !valid_utc(utc))
        })
    {
        return Err(StoreIssue::InvalidInput);
    }
    for point in [&value.start, &value.end_candidate, &value.last_reliable]
        .into_iter()
        .flatten()
    {
        point.check().map_err(|_| StoreIssue::InvalidInput)?;
    }
    Ok(())
}

fn prune_points(tx: &Transaction<'_>, points: [Option<i64>; 3]) -> Result<(), StoreIssue> {
    let mut delete = tx.prepare(
        "DELETE FROM time_points WHERE point_id=?1
          AND NOT EXISTS (SELECT 1 FROM open_sessions WHERE ?1 IN (start_point,end_candidate,last_reliable_point))
          AND NOT EXISTS (SELECT 1 FROM pending_reviews WHERE ?1 IN (first_known_point,last_known_point))
          AND NOT EXISTS (SELECT 1 FROM session_values WHERE ?1 IN (start_point,end_point,last_reliable_point))",
    )?;
    for point in points.into_iter().flatten() {
        delete.execute([point])?;
    }
    Ok(())
}

fn lookup(db: &Connection, id: [u8; 16]) -> Result<Option<StoredOpen>, StoreIssue> {
    let mut open = db.query_row(OPEN_BY_ID, [id], read_row).optional()?;
    if let Some(open) = &mut open {
        load_processes(db, &mut open.value)?;
    }
    Ok(open)
}

fn load_processes(db: &Connection, open: &mut OpenSession) -> Result<(), StoreIssue> {
    let mut statement = db.prepare(
        "SELECT pid,instance_no,created_utc_micros FROM open_processes
         WHERE open_id=?1 LIMIT ?2",
    )?;
    let mut rows = statement.query(params![open.id, MAX_PROCESSES + 1])?;
    while let Some(row) = rows.next()? {
        open.processes.insert(
            OpenProcess {
                pid: row.get(0)?,
                instance: u64::from_be_bytes(row.get(1)?),
            },
            row.get(2)?,
        );
    }
    check(open).map_err(|_| StoreIssue::InvalidMetadata)
}

fn read_row(row: &Row<'_>) -> rusqlite::Result<StoredOpen> {
    let state = match row.get::<_, i64>(3)? {
        1 => OpenState::Tracking,
        2 => OpenState::NeedsReview,
        _ => return Err(SqlError::InvalidQuery),
    };
    Ok(StoredOpen {
        value: OpenSession {
            id: row.get(0)?,
            app: decode_app(row.get(1)?)?,
            account: row.get(2)?,
            state,
            start: Endpoint::from_row(row, 7)?,
            end_candidate: Endpoint::from_row(row, 16)?,
            last_reliable: Endpoint::from_row(row, 25)?,
            processes: BTreeMap::new(),
        },
        points: [row.get(4)?, row.get(5)?, row.get(6)?],
    })
}

macro_rules! open_query {
    ($suffix:literal) => {
        concat!(
            "SELECT s.open_id,s.app_id,s.account_id,s.state,s.start_point,s.end_candidate,s.last_reliable_point,
                    a.local_date,a.local_micros,a.utc_micros,a.offset_minutes,a.zone_kind,a.zone_name,a.precision,a.source,a.daylight,
                    b.local_date,b.local_micros,b.utc_micros,b.offset_minutes,b.zone_kind,b.zone_name,b.precision,b.source,b.daylight,
                    c.local_date,c.local_micros,c.utc_micros,c.offset_minutes,c.zone_kind,c.zone_name,c.precision,c.source,c.daylight
             FROM open_sessions s
             LEFT JOIN time_points a ON a.point_id=s.start_point
             LEFT JOIN time_points b ON b.point_id=s.end_candidate
             LEFT JOIN time_points c ON c.point_id=s.last_reliable_point ",
            $suffix
        )
    };
}

const OPEN_BY_ID: &str = open_query!("WHERE s.open_id=?1");
const OPEN_PAGE: &str =
    open_query!("WHERE (?1 IS NULL OR s.open_id>?1) ORDER BY s.open_id LIMIT ?2");
