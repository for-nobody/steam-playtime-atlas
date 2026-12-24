use super::clock::{UTC_END, utc_in_range};
use super::sessions::SessionId;
use crate::collection::log_events::AppIdentity;
use crate::collection::pipeline::Coverage;
use crate::storage::domain::{Completeness, Endpoint, MIN_UTC_MICROS, SessionValues, TimeSource};
use crate::storage::schema::effective::{AppPresentation, EffectiveRow};
use crate::storage::schema::runtime::{OpenSession, OpenState};
use crate::storage::schema::{Store, StoreIssue};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Span {
    pub(crate) start: i64,
    pub(crate) end: i64,
}

impl Span {
    pub(crate) fn new(start: i64, end: i64) -> Option<Self> {
        (MIN_UTC_MICROS <= start && start <= end && end <= UTC_END).then_some(Self { start, end })
    }

    pub(crate) fn micros(self) -> i64 {
        self.end - self.start
    }

    pub(crate) fn within(self, window: Self) -> Option<Self> {
        if self.start == self.end {
            return (window.start <= self.start && self.start < window.end).then_some(self);
        }
        let start = self.start.max(window.start);
        let end = self.end.min(window.end);
        (start < end).then_some(Self { start, end })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Uncertainty {
    MissingStart,
    MissingEnd,
    Conflict,
    UtcUnresolved,
    Unreliable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TimeValue {
    Formal(Span),
    Estimated(Option<Span>),
    Unknown(Uncertainty),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OpenValue {
    Pending,
    Provisional(Span),
}

pub(crate) struct Record {
    pub(crate) row: EffectiveRow,
    pub(crate) time: TimeValue,
}

impl Record {
    pub(crate) fn formal(&self) -> Option<Span> {
        match self.time {
            TimeValue::Formal(span)
                if !self.row.values.excluded && !self.row.presentation.excluded =>
            {
                Some(span)
            }
            _ => None,
        }
    }

    pub(crate) fn display_name(&self) -> String {
        self.row
            .presentation
            .name
            .clone()
            .unwrap_or_else(|| match self.row.app {
                AppIdentity::Steam(id) => format!("AppID {id}"),
                AppIdentity::UnverifiedUnsigned(id) => format!("Unverified AppID {id}"),
                AppIdentity::UnverifiedNegative(id) => format!("Unverified AppID {id}"),
            })
    }
}

pub(crate) struct OpenRecord {
    pub(crate) row: OpenSession,
    pub(crate) presentation: AppPresentation,
    pub(crate) time: OpenValue,
}

pub(crate) struct Snapshot {
    pub(crate) version: u64,
    pub(crate) device: [u8; 16],
    pub(crate) coverage: Option<Coverage>,
    pub(crate) cutoff_utc: i64,
    pub(crate) archived: Vec<Record>,
    pub(crate) open: Vec<OpenRecord>,
}

pub(crate) fn read(
    store: &mut Store,
    cutoff_utc: i64,
    coverage: Option<Coverage>,
    confirmed_alive: &BTreeMap<SessionId, i64>,
    page_size: u16,
) -> Result<Snapshot, StoreIssue> {
    if !utc_in_range(cutoff_utc) {
        return Err(StoreIssue::InvalidInput);
    }
    let snapshot = store.history_snapshot()?;
    let mut archived = Vec::new();
    let mut after = None;
    loop {
        let rows = snapshot.effective_page_after(after, page_size)?;
        let done = rows.len() < usize::from(page_size);
        after = rows.last().map(|row| row.key);
        archived.extend(rows.into_iter().map(project));
        if done {
            break;
        }
    }
    let open = snapshot
        .open_with_policy()?
        .into_iter()
        .map(|(row, presentation)| {
            let time = confirmed_alive
                .get(&row.id)
                .copied()
                .and_then(|alive| provisional(&row, alive, cutoff_utc))
                .map_or(OpenValue::Pending, OpenValue::Provisional);
            OpenRecord {
                row,
                presentation,
                time,
            }
        })
        .collect();
    Ok(Snapshot {
        version: snapshot.state.data_version,
        device: snapshot.state.device_id,
        coverage,
        cutoff_utc,
        archived,
        open,
    })
}

pub(crate) fn project(row: EffectiveRow) -> Record {
    let time = classify_values(&row.values);
    Record { row, time }
}

pub(crate) fn classify_values(values: &SessionValues) -> TimeValue {
    match values.completeness {
        Completeness::MissingStart => TimeValue::Unknown(Uncertainty::MissingStart),
        Completeness::MissingEnd => TimeValue::Unknown(Uncertainty::MissingEnd),
        Completeness::Conflict => TimeValue::Unknown(Uncertainty::Conflict),
        Completeness::Complete => classify(values.start.as_ref(), values.end.as_ref()),
    }
}

fn classify(start: Option<&Endpoint>, end: Option<&Endpoint>) -> TimeValue {
    let (Some(start), Some(end)) = (start, end) else {
        return TimeValue::Unknown(Uncertainty::Conflict);
    };
    let endpoints = start.utc_micros.zip(end.utc_micros);
    let span = endpoints.and_then(|(start, end)| Span::new(start, end));
    if endpoints.is_some() && span.is_none() {
        return TimeValue::Unknown(Uncertainty::Conflict);
    }
    if matches!(start.source, TimeSource::Estimated) || matches!(end.source, TimeSource::Estimated)
    {
        return TimeValue::Estimated(span);
    }
    if span.is_none() {
        return TimeValue::Unknown(Uncertainty::UtcUnresolved);
    }
    if reliable(start) && reliable(end) {
        TimeValue::Formal(span.expect("complete UTC endpoints"))
    } else {
        TimeValue::Unknown(Uncertainty::Unreliable)
    }
}

pub(crate) fn reliable(point: &Endpoint) -> bool {
    point.reliable()
}

pub(crate) fn provisional(row: &OpenSession, confirmed_utc: i64, cutoff_utc: i64) -> Option<Span> {
    if row.state != OpenState::Tracking
        || row.end_candidate.is_some()
        || !utc_in_range(confirmed_utc)
    {
        return None;
    }
    let start = row
        .start
        .as_ref()
        .filter(|point| reliable(point))?
        .utc_micros?;
    Span::new(start, confirmed_utc.min(cutoff_utc))
}
