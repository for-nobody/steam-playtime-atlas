//! Batch reads on the same pinned transaction as effective_page_after.
use super::AppIdentity;
use super::effective::AppPresentation;
use super::history::Operation;
use super::runtime::{OpenSession, OpenState};
use super::{
    Endpoint, HistoryKey, HistorySnapshot, SessionValues, StoreIssue, decode_app, read_bool,
    read_values,
};
use rusqlite::params;
use std::collections::BTreeMap;

pub(crate) struct GameBasis {
    pub alias: Option<String>,
    pub policy: i64,
}
pub(crate) struct Offer {
    pub session: [u8; 16],
    pub id: [u8; 16],
    pub values: SessionValues,
}

pub(crate) struct Change {
    pub(crate) id: [u8; 16],
    pub(crate) number: i64,
    pub(crate) parent: i64,
    pub(crate) operation: Operation,
    pub(crate) modified: i64,
    pub(crate) reason: Option<String>,
    pub(crate) values: SessionValues,
}

impl HistorySnapshot<'_> {
    pub(crate) fn game_bases(&self) -> Result<BTreeMap<AppIdentity, GameBasis>, StoreIssue> {
        let mut sql=self.transaction.prepare("SELECT app_id,alias,
            coalesce((SELECT max(version) FROM app_policy_history p WHERE p.app_id=g.app_id),0) FROM games g")?;
        let rows = sql.query_map([], |r| {
            Ok((
                decode_app(r.get(0)?)?,
                GameBasis {
                    alias: r.get(1)?,
                    policy: r.get(2)?,
                },
            ))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub(crate) fn pending_offers(&self) -> Result<Vec<Offer>, StoreIssue> {
        let mut sql=self.transaction.prepare("SELECT session_id,suggestion_id,candidate_value
            FROM recovery_suggestions g WHERE NOT EXISTS
            (SELECT 1 FROM suggestion_decisions d WHERE d.suggestion_id=g.suggestion_id)
            AND g.basis_revision_no IS (SELECT max(r.revision_no) FROM revisions r WHERE r.session_id=g.session_id)
            ORDER BY suggestion_id")?;
        let rows = sql.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        rows.map(|row| {
            let (session, id, value) = row?;
            Ok(Offer {
                session,
                id,
                values: super::history::load_values(&self.transaction, value)?,
            })
        })
        .collect()
    }
    pub(crate) fn changes(
        &self,
        after: Option<HistoryKey>,
        last: HistoryKey,
    ) -> Result<Vec<Change>, StoreIssue> {
        let mut stmt = self.transaction.prepare("SELECT s.session_id,r.revision_no,coalesce(r.parent_no,0),r.operation,
          r.modified_utc_micros,r.reason,r.before_value IS coalesce(prev.after_value,s.original_value),
    v.completeness, v.end_reason, v.reason_confidence, v.excluded,
    a.local_date, a.local_micros, a.utc_micros, a.offset_minutes, a.zone_kind, a.zone_name, a.precision, a.source, a.daylight,
    b.local_date, b.local_micros, b.utc_micros, b.offset_minutes, b.zone_kind, b.zone_name, b.precision, b.source, b.daylight,
    c.local_date, c.local_micros, c.utc_micros, c.offset_minutes, c.zone_kind, c.zone_name, c.precision, c.source, c.daylight

          FROM sessions s JOIN revisions r ON r.session_id=s.session_id
          LEFT JOIN revisions prev ON prev.session_id=s.session_id AND prev.revision_no=r.revision_no-1
          JOIN session_values v ON v.value_id=r.after_value
    LEFT JOIN time_points a ON a.point_id = v.start_point
    LEFT JOIN time_points b ON b.point_id = v.end_point
    LEFT JOIN time_points c ON c.point_id = v.last_reliable_point

          WHERE s.history_seq>?1 AND s.history_seq<=?2 ORDER BY s.history_seq,r.revision_no")?;
        let rows = stmt.query_map(params![after.map_or(0, |k| k.0), last.0], |r| {
            if !read_bool(r.get(6)?)? {
                return Err(rusqlite::Error::InvalidQuery);
            }
            Ok(Change {
                id: r.get(0)?,
                number: r.get(1)?,
                parent: r.get(2)?,
                operation: match r.get::<_, i64>(3)? {
                    1 => Operation::Replace,
                    2 => Operation::Undo,
                    3 => Operation::RestoreOriginal,
                    4 => Operation::SetExcluded,
                    5 => Operation::AcceptSuggestion,
                    _ => return Err(rusqlite::Error::InvalidQuery),
                },
                modified: r.get(4)?,
                reason: r.get(5)?,
                values: read_values(r, 7)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // Do not load process rows or export candidate endpoints.
    pub(crate) fn report_open(&self) -> Result<Vec<(OpenSession, AppPresentation)>, StoreIssue> {
        let mut stmt = self.transaction.prepare("SELECT s.open_id,s.app_id,s.state,coalesce(g.alias,g.known_name),coalesce(p.after_excluded,0),
        a.local_date, a.local_micros, a.utc_micros, a.offset_minutes, a.zone_kind, a.zone_name, a.precision, a.source, a.daylight,
    b.local_date, b.local_micros, b.utc_micros, b.offset_minutes, b.zone_kind, b.zone_name, b.precision, b.source, b.daylight,
    c.local_date, c.local_micros, c.utc_micros, c.offset_minutes, c.zone_kind, c.zone_name, c.precision, c.source, c.daylight

        FROM open_sessions s JOIN games g ON g.app_id=s.app_id
        LEFT JOIN app_policy_history p ON p.app_id=s.app_id AND p.version=(SELECT max(version) FROM app_policy_history WHERE app_id=s.app_id)

    LEFT JOIN time_points a ON a.point_id = s.start_point
    LEFT JOIN time_points b ON b.point_id = s.end_candidate
    LEFT JOIN time_points c ON c.point_id = s.last_reliable_point

        ORDER BY s.open_id")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                OpenSession {
                    id: r.get(0)?,
                    app: decode_app(r.get(1)?)?,
                    account: None,
                    state: match r.get::<_, i64>(2)? {
                        1 => OpenState::Tracking,
                        2 => OpenState::NeedsReview,
                        _ => return Err(rusqlite::Error::InvalidQuery),
                    },
                    start: Endpoint::from_row(r, 5)?,
                    end_candidate: Endpoint::from_row(r, 14)?,
                    last_reliable: Endpoint::from_row(r, 23)?,
                    processes: Default::default(),
                },
                AppPresentation {
                    name: r.get(3)?,
                    excluded: read_bool(r.get(4)?)?,
                },
            ))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
    pub(crate) fn report_counts(&self) -> Result<[usize; 3], StoreIssue> {
        Ok(self.transaction.query_row("SELECT (SELECT count(*) FROM pending_reviews),
          (SELECT count(*) FROM recovery_suggestions g WHERE NOT EXISTS
          (SELECT 1 FROM suggestion_decisions d WHERE d.suggestion_id=g.suggestion_id)
          AND g.basis_revision_no IS (SELECT max(r.revision_no) FROM revisions r WHERE r.session_id=g.session_id)),
          (SELECT count(*) FROM sessions)+(SELECT count(*) FROM open_sessions)",[],|r|{let mut counts=[0;3];for(i,v) in counts.iter_mut().enumerate(){let n=r.get::<_,i64>(i)?;*v=usize::try_from(n).map_err(|_|rusqlite::Error::IntegralValueOutOfRange(i,n))?;}Ok(counts)})?)
    }
}
