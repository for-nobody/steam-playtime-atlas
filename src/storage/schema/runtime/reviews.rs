use super::super::{Endpoint, decode_app, encode_app, insert_point};
use super::cursors::{decode_reason, encode_reason};
use super::games::ensure_game;
use super::{Store, StoreIssue};
use crate::collection::incremental::{ReconciledSource, ReviewReason};
use crate::collection::log_events::AppIdentity;
use rusqlite::{OptionalExtension, Row, Transaction, params};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

const MAX_PENDING_PAGE: u16 = 256;

#[derive(Eq, PartialEq)]
pub(crate) struct PendingReview {
    pub(crate) id: [u8; 16],
    pub(crate) generation: u64,
    pub(crate) reason: ReviewReason,
    pub(crate) bytes: Range<u64>,
    pub(crate) app: AppIdentity,
    pub(crate) session: Option<[u8; 16]>,
    pub(crate) first_known: Option<Endpoint>,
    pub(crate) last_known: Option<Endpoint>,
}

type ReviewKey = (u64, i64, u64, u64);

impl Store {
    pub(crate) fn pending_reviews(
        &self,
        generation: u64,
        after: Option<[u8; 16]>,
        limit: u16,
    ) -> Result<Vec<PendingReview>, StoreIssue> {
        if generation == 0 || !(1..=MAX_PENDING_PAGE).contains(&limit) {
            return Err(StoreIssue::InvalidInput);
        }
        let mut statement = self.database.connection.prepare(REVIEW_SELECT)?;
        let reviews = statement
            .query_map(params![generation.to_be_bytes(), after, limit], read_review)?
            .collect::<Result<_, _>>()?;
        Ok(reviews)
    }
}

pub(super) fn apply_reviews(
    tx: &Transaction<'_>,
    sources: &[ReconciledSource; 2],
    received: &[PendingReview],
) -> Result<bool, StoreIssue> {
    let mut required = BTreeMap::<ReviewKey, BTreeSet<AppIdentity>>::new();
    for source in sources {
        if let Some(range) = &source.review {
            let generation = source.generation.ok_or(StoreIssue::ReviewRequired)?;
            let apps = required
                .entry((
                    generation,
                    encode_reason(range.reason),
                    range.bytes.start,
                    range.bytes.end,
                ))
                .or_default();
            apps.extend(
                source
                    .batch
                    .observations
                    .iter()
                    .filter(|event| range.bytes.contains(&event.source.bytes.start))
                    .map(|event| event.app),
            );
        }
    }
    if required.values().any(BTreeSet::is_empty) {
        return Err(StoreIssue::ReviewRequired);
    }
    let mut ids = BTreeSet::new();
    for review in received {
        let key = (
            review.generation,
            encode_reason(review.reason),
            review.bytes.start,
            review.bytes.end,
        );
        if !required
            .get_mut(&key)
            .is_some_and(|apps| apps.remove(&review.app))
            || !ids.insert(review.id)
            || (review.first_known.is_none() && review.last_known.is_none())
        {
            return Err(StoreIssue::ReviewRequired);
        }
    }
    if required.values().any(|apps| !apps.is_empty()) {
        return Err(StoreIssue::ReviewRequired);
    }
    let mut changed = false;
    for review in received {
        changed |= insert_review(tx, review)?;
    }
    Ok(changed)
}

fn insert_review(tx: &Transaction<'_>, review: &PendingReview) -> Result<bool, StoreIssue> {
    let mut existing = tx.prepare(REVIEW_BY_ID)?;
    if let Some(old) = existing.query_row([review.id], read_review).optional()? {
        if old == *review {
            return Ok(false);
        }
        return Err(StoreIssue::Conflict);
    }
    drop(existing);
    let key = encode_app(review.app).map_err(|_| StoreIssue::InvalidInput)?;
    if let Some(session) = review.session {
        let app = tx
            .query_row(
                "SELECT app_id FROM sessions WHERE session_id=?1",
                [session],
                |row| row.get::<_, [u8; 9]>(0),
            )
            .optional()?;
        if app != Some(key) {
            return Err(StoreIssue::ReviewRequired);
        }
    }
    ensure_game(tx, review.app)?;
    for point in [&review.first_known, &review.last_known]
        .into_iter()
        .flatten()
    {
        point.check().map_err(|_| StoreIssue::InvalidInput)?;
    }
    let first = insert_point(tx, review.first_known.as_ref())?;
    let last = insert_point(tx, review.last_known.as_ref())?;
    tx.execute(
        "INSERT INTO pending_reviews VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![
            review.id,
            review.generation.to_be_bytes(),
            encode_reason(review.reason),
            review.bytes.start.to_be_bytes(),
            review.bytes.end.to_be_bytes(),
            key,
            review.session,
            first,
            last
        ],
    )?;
    Ok(true)
}

fn read_review(row: &Row<'_>) -> rusqlite::Result<PendingReview> {
    Ok(PendingReview {
        id: row.get(0)?,
        generation: u64::from_be_bytes(row.get(1)?),
        reason: decode_reason(row.get(2)?)?,
        bytes: u64::from_be_bytes(row.get(3)?)..u64::from_be_bytes(row.get(4)?),
        app: decode_app(row.get(5)?)?,
        session: row.get(6)?,
        first_known: Endpoint::from_row(row, 7)?,
        last_known: Endpoint::from_row(row, 16)?,
    })
}

macro_rules! review_query {
    ($suffix:literal) => {
        concat!(
            "SELECT r.review_id,r.generation,r.review_reason,r.byte_from,r.byte_to,r.app_id,r.session_id,
                    a.local_date,a.local_micros,a.utc_micros,a.offset_minutes,a.zone_kind,a.zone_name,a.precision,a.source,a.daylight,
                    b.local_date,b.local_micros,b.utc_micros,b.offset_minutes,b.zone_kind,b.zone_name,b.precision,b.source,b.daylight
             FROM pending_reviews r
             LEFT JOIN time_points a ON a.point_id=r.first_known_point
             LEFT JOIN time_points b ON b.point_id=r.last_known_point ",
            $suffix
        )
    };
}

const REVIEW_SELECT: &str = review_query!(
    "WHERE r.generation=?1 AND (?2 IS NULL OR r.review_id>?2) ORDER BY r.review_id LIMIT ?3"
);
const REVIEW_BY_ID: &str = review_query!("WHERE r.review_id=?1");
