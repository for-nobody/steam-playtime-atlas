//! Versioned, read-only projection. See docs/design/M7/REPORT_FORMAT.md.
pub(crate) mod edit;
pub(crate) mod publish;
pub(crate) mod render;
pub(crate) mod server;
use crate::collection::log_events::AppIdentity;
use crate::resident::{Commit, Coverage};
use crate::storage::domain::{Completeness, Confidence, EndReason, SessionValues};
use crate::storage::schema::{Store, StoreIssue, effective::AppPresentation, history::Operation};
use crate::timing::{
    clock::utc_in_range,
    days::Calendar,
    sessions::SessionId,
    snapshot::{self, OpenValue, Span, TimeValue},
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const FORMAT: u32 = 1;

pub(crate) struct Evidence {
    pub committed: Commit,
    pub complete: Option<Commit>,
    pub coverage: Coverage,
    pub alive: BTreeMap<SessionId, i64>,
}
pub(crate) struct Request<'a> {
    pub generated: i64,
    pub cutoff: i64,
    pub offset: Option<i16>,
    pub unavailable: bool,
    pub sync: Option<&'a Evidence>,
    pub calendar: &'a Calendar,
    pub page_size: u16,
}
pub(crate) struct Report {
    pub locale: u8,
    pub batches: Vec<BatchInfo>,
    pub format: u32,
    pub version: u64,
    pub generated: i64,
    pub cutoff: i64,
    pub offset: Option<i16>,
    pub coverage: Coverage,
    pub committed: Option<Commit>,
    pub complete: Option<Commit>,
    pub reviews: usize,
    pub suggestions: usize,
    pub games: Vec<Game>,
    pub sessions: Vec<Session>,
}
pub(crate) struct BatchInfo {
    pub action: u8,
    pub modified: i64,
    pub reverses: Option<usize>,
    pub members: Vec<(usize, i64, u8)>,
}
pub(crate) struct Game {
    pub unverified: bool,
    pub name: String,
    pub excluded: bool,
}
pub(crate) struct Version {
    // Parent (and before value) is exactly the preceding array entry.
    pub operation: Option<Operation>,
    pub modified: Option<i64>,
    pub reason: Option<String>,
    pub values: SessionValues,
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum Time {
    Closed(TimeValue),
    Open(OpenValue),
}
impl Time {
    pub fn span(self) -> Option<Span> {
        match self {
            Self::Closed(TimeValue::Formal(s) | TimeValue::Estimated(Some(s)))
            | Self::Open(OpenValue::Provisional(s)) => Some(s),
            _ => None,
        }
    }
}
pub(crate) struct Session {
    pub game: usize,
    pub versions: Vec<Version>,
    pub open: Option<SessionValues>,
    pub time: Time,
    pub counted: bool,
    pub candidate: bool,
    pub periods: Vec<(Span, i16)>,
}
impl Report {
    fn game(
        &mut self,
        keys: &mut BTreeMap<AppIdentity, usize>,
        app: AppIdentity,
        policy: AppPresentation,
    ) -> usize {
        *keys.entry(app).or_insert_with(|| {
            let index = self.games.len();
            let unverified = !matches!(app, AppIdentity::Steam(_))
                && policy.name.as_ref().is_none_or(|v| v.trim().is_empty());
            let name = policy
                .name
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| match app {
                    AppIdentity::Steam(id) => format!("AppID {id}"),
                    AppIdentity::UnverifiedUnsigned(id) => format!("未认证 AppID {id}"),
                    AppIdentity::UnverifiedNegative(id) => format!("未认证 AppID {id}"),
                });
            self.games.push(Game {
                unverified,
                name,
                excluded: policy.excluded,
            });
            index
        })
    }
}
fn periods(calendar: &Calendar, id: SessionId, time: Time) -> Result<Vec<(Span, i16)>, StoreIssue> {
    let mut result = Vec::new();
    let Some(span) = time.span() else {
        return Ok(result);
    };
    let mut previous = None;
    let mut combined;
    let calendar = if calendar.sessions.contains_key(&id) && !calendar.shared.is_empty() {
        combined = Calendar {
            shared: calendar.shared.clone(),
            sessions: BTreeMap::from([(id, calendar.sessions[&id].clone())]),
        };
        combined
            .include(id, &[])
            .map_err(|_| StoreIssue::InvalidInput)?;
        &combined
    } else {
        calendar
    };
    for p in calendar.sessions.get(&id).unwrap_or(&calendar.shared) {
        if Span::new(p.span.start, p.span.end).is_none()
            || !(-1439..=1439).contains(&p.context.minutes)
            || previous.is_some_and(|end| end > p.span.start)
        {
            return Err(StoreIssue::InvalidInput);
        }
        previous = Some(p.span.end);
        if let Some(part) = span.within(p.span) {
            result.push((part, p.context.minutes))
        }
    }
    Ok(result)
}
pub(crate) fn read(store: &mut Store, request: Request<'_>) -> Result<Report, StoreIssue> {
    read_pages(store, request, || Ok(()))
}
fn initial(values: SessionValues) -> Version {
    Version {
        operation: None,
        modified: None,
        reason: None,
        values,
    }
}
pub(crate) fn read_pages(
    store: &mut Store,
    request: Request<'_>,
    between: impl FnMut() -> Result<(), StoreIssue>,
) -> Result<Report, StoreIssue> {
    read_view(&store.history_snapshot()?, request, between, |_, _, _| {})
}

// Only the live editor retains this mapping. No durable identifiers in Report.
fn read_view(
    view: &crate::storage::schema::HistorySnapshot<'_>,
    request: Request<'_>,
    mut between: impl FnMut() -> Result<(), StoreIssue>,
    mut identify: impl FnMut(usize, AppIdentity, Option<snapshot::Record>),
) -> Result<Report, StoreIssue> {
    let Request {
        generated,
        cutoff,
        offset,
        unavailable,
        sync,
        calendar,
        page_size,
    } = request;
    if !utc_in_range(generated)
        || !utc_in_range(cutoff)
        || offset.is_some_and(|o| !(-1439..=1439).contains(&o))
    {
        return Err(StoreIssue::InvalidInput);
    }
    let version = view.state.data_version;
    let sync = sync.filter(|s| {
        u64::try_from(s.committed.version) == Ok(version) && utc_in_range(s.committed.utc_micros)
    });
    let [reviews, suggestions, count] = view.report_counts()?;
    let mut report = Report {
        locale: view.display()?.locale,
        batches: vec![],
        format: FORMAT,
        version,
        generated,
        cutoff,
        offset,
        coverage: sync.map_or(
            if unavailable {
                Coverage::Unavailable
            } else {
                Coverage::Unknown
            },
            |s| s.coverage,
        ),
        committed: sync.map(|s| s.committed),
        complete: sync.and_then(|s| {
            s.complete.filter(|v| {
                v.version >= 0 && v.version <= s.committed.version && utc_in_range(v.utc_micros)
            })
        }),
        reviews,
        suggestions,
        games: Vec::new(),
        sessions: Vec::new(),
    };
    let archive = view.archive()?;
    let mut indices = BTreeMap::new();
    let mut projected = calendar.clone();
    let mut keys = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut after = None;
    loop {
        let rows = view.effective_page_after(after, page_size)?;
        let Some(last) = rows.last().map(|r| r.key) else {
            break;
        };
        let originals = view.page_after(after, page_size)?;
        let mut changes = view.changes(after, last)?.into_iter().peekable();
        if rows.len() != originals.len() {
            return Err(StoreIssue::InvalidMetadata);
        }
        let done = rows.len() < usize::from(page_size);
        for (row, base) in rows.into_iter().zip(originals) {
            let id = row.id;
            if row.key != base.key
                || id != base.original.id
                || row.app != base.original.app
                || !seen.insert(id)
            {
                return Err(StoreIssue::InvalidMetadata);
            }
            let mut versions = vec![initial(base.original.values)];
            while let Some(change) = changes.next_if(|c| c.id == id) {
                append_change(&mut versions, change)?;
            }
            if row.revision != versions.len() as i64 - 1
                || versions.last().unwrap().values != row.values
            {
                return Err(StoreIssue::InvalidMetadata);
            }
            indices.insert(id, report.sessions.len());
            if let Some(parts) = archive.segments.get(&(id, row.revision)) {
                projected
                    .include(id, parts)
                    .map_err(|_| StoreIssue::InvalidMetadata)?;
            }
            let record = snapshot::project(row);
            let counted = record.formal().is_some();
            let time = Time::Closed(record.time);
            let game = report.game(&mut keys, record.row.app, record.row.presentation.clone());
            identify(game, record.row.app, Some(record));
            report.sessions.push(Session {
                game,
                versions,
                open: None,
                time,
                counted,
                candidate: false,
                periods: periods(&projected, id, time)?,
            });
        }
        if changes.next().is_some() {
            return Err(StoreIssue::InvalidMetadata);
        }
        after = Some(last);
        if done {
            break;
        }
        between()?;
    }
    let groups: BTreeMap<_, _> = archive
        .groups
        .iter()
        .enumerate()
        .map(|(i, g)| (g.number, i))
        .collect();
    for group in archive.groups {
        let mut members = vec![];
        for (id, rev, basis) in group.members {
            members.push((
                *indices.get(&id).ok_or(StoreIssue::InvalidMetadata)?,
                rev,
                basis,
            ));
        }
        report.batches.push(BatchInfo {
            action: group.action,
            modified: group.modified,
            reverses: group.reverses.and_then(|n| groups.get(&n).copied()),
            members,
        });
    }
    for (row, policy) in view.report_open()? {
        if !seen.insert(row.id) {
            return Err(StoreIssue::InvalidMetadata);
        }
        let time = Time::Open(
            sync.and_then(|s| s.alive.get(&row.id))
                .and_then(|alive| snapshot::provisional(&row, *alive, cutoff))
                .map_or(OpenValue::Pending, OpenValue::Provisional),
        );
        let game = report.game(&mut keys, row.app, policy);
        identify(game, row.app, None);
        let values = SessionValues {
            start: row.start,
            end: None,
            last_reliable: row.last_reliable,
            completeness: Completeness::MissingEnd,
            end_reason: EndReason::Unknown,
            reason_confidence: Confidence::Unknown,
            excluded: false,
        };
        report.sessions.push(Session {
            game,
            versions: Vec::new(),
            open: Some(values),
            time,
            counted: false,
            candidate: row.end_candidate.is_some(),
            periods: periods(calendar, row.id, time)?,
        });
    }
    if count != seen.len() {
        return Err(StoreIssue::InvalidMetadata);
    }
    Ok(report)
}

pub(crate) fn append_change(
    versions: &mut Vec<Version>,
    change: crate::storage::schema::report::Change,
) -> Result<(), StoreIssue> {
    if change.number != versions.len() as i64
        || change.parent != change.number - 1
        || !utc_in_range(change.modified)
    {
        return Err(StoreIssue::InvalidMetadata);
    }
    versions.push(Version {
        operation: Some(change.operation),
        modified: Some(change.modified),
        reason: change.reason,
        values: change.values,
    });
    Ok(())
}
