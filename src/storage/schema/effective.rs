use super::runtime::{OpenSession, read_open_in};
use super::{
    AppIdentity, HistoryKey, HistorySnapshot, MAX_HISTORY_PAGE, SessionValues, StoreIssue,
    decode_app, encode_app, read_bool, read_values,
};
use rusqlite::{Connection, Row, params};
use std::collections::BTreeMap;

#[derive(Clone)]
pub(crate) struct AppPresentation {
    pub(crate) name: Option<String>,
    pub(crate) excluded: bool,
}

pub(crate) struct EffectiveRow {
    pub(crate) key: HistoryKey,
    pub(crate) id: [u8; 16],
    pub(crate) app: AppIdentity,
    pub(crate) account: Option<[u8; 16]>,
    pub(crate) revision: i64,
    pub(crate) values: SessionValues,
    pub(crate) presentation: AppPresentation,
}

impl HistorySnapshot<'_> {
    pub(crate) fn effective_page_after(
        &self,
        after: Option<HistoryKey>,
        limit: u16,
    ) -> Result<Vec<EffectiveRow>, StoreIssue> {
        if !(1..=MAX_HISTORY_PAGE).contains(&limit) {
            return Err(StoreIssue::InvalidInput);
        }
        let mut query = self.transaction.prepare(EFFECTIVE_PAGE)?;
        let rows = query.query_map(params![after.map_or(0, |key| key.0), limit], effective_row)?;
        rows.collect::<Result<_, _>>().map_err(StoreIssue::from)
    }

    pub(crate) fn open_with_policy(
        &self,
    ) -> Result<Vec<(OpenSession, AppPresentation)>, StoreIssue> {
        let mut apps = BTreeMap::<AppIdentity, AppPresentation>::new();
        let mut result = Vec::new();
        for open in read_open_in(&self.transaction)? {
            let presentation = match apps.entry(open.app) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    let presentation = app_presentation(&self.transaction, open.app)?;
                    entry.insert(presentation)
                }
            };
            result.push((open, presentation.clone()));
        }
        Ok(result)
    }
}

fn app_presentation(db: &Connection, app: AppIdentity) -> Result<AppPresentation, StoreIssue> {
    let app = encode_app(app).map_err(|_| StoreIssue::InvalidMetadata)?;
    db.query_row(
        "SELECT coalesce(g.alias,g.known_name),coalesce(p.after_excluded,0)
         FROM games g LEFT JOIN app_policy_history p ON p.app_id=g.app_id
         WHERE g.app_id=?1 ORDER BY p.version DESC LIMIT 1",
        [app],
        |row| {
            Ok(AppPresentation {
                name: row.get(0)?,
                excluded: read_bool(row.get(1)?)?,
            })
        },
    )
    .map_err(StoreIssue::from)
}

fn effective_row(row: &Row<'_>) -> rusqlite::Result<EffectiveRow> {
    Ok(EffectiveRow {
        key: HistoryKey(row.get(0)?),
        id: row.get(1)?,
        app: decode_app(row.get(2)?)?,
        account: row.get(3)?,
        revision: row.get(4)?,
        presentation: AppPresentation {
            name: row.get(5)?,
            excluded: read_bool(row.get(6)?)?,
        },
        values: read_values(row, 7)?,
    })
}

const EFFECTIVE_PAGE: &str = "SELECT s.history_seq,s.session_id,s.app_id,s.account_id,
    coalesce(r.revision_no,0),coalesce(g.alias,g.known_name),coalesce(p.after_excluded,0),
    v.completeness,v.end_reason,v.reason_confidence,v.excluded,
    a.local_date,a.local_micros,a.utc_micros,a.offset_minutes,a.zone_kind,a.zone_name,a.precision,a.source,a.daylight,
    b.local_date,b.local_micros,b.utc_micros,b.offset_minutes,b.zone_kind,b.zone_name,b.precision,b.source,b.daylight,
    c.local_date,c.local_micros,c.utc_micros,c.offset_minutes,c.zone_kind,c.zone_name,c.precision,c.source,c.daylight
    FROM sessions s JOIN games g ON g.app_id=s.app_id
    LEFT JOIN revisions r ON r.session_id=s.session_id AND r.revision_no=(
        SELECT rr.revision_no FROM revisions rr WHERE rr.session_id=s.session_id ORDER BY rr.revision_no DESC LIMIT 1)
    LEFT JOIN app_policy_history p ON p.app_id=s.app_id AND p.version=(
        SELECT pp.version FROM app_policy_history pp WHERE pp.app_id=s.app_id ORDER BY pp.version DESC LIMIT 1)
    JOIN session_values v ON v.value_id=coalesce(r.after_value,s.original_value)
    LEFT JOIN time_points a ON a.point_id=v.start_point
    LEFT JOIN time_points b ON b.point_id=v.end_point
    LEFT JOIN time_points c ON c.point_id=v.last_reliable_point
    WHERE s.history_seq>?1 ORDER BY s.history_seq LIMIT ?2";
