use super::sessions::AccountId;
use super::snapshot::{Record, Span, TimeValue};
use crate::collection::log_events::AppIdentity;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

#[derive(Default)]
pub(crate) struct Filters {
    pub(crate) apps: Option<BTreeSet<AppIdentity>>,
    pub(crate) accounts: Option<BTreeSet<Option<AccountId>>>,
    pub(crate) utc_window: Option<Range<i64>>,
    pub(crate) hide_shorter_than: Option<i64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Choice {
    Visible,
    HiddenShort,
    Filtered,
}

pub(crate) struct Detail<'a> {
    pub(crate) record: &'a Record,
    pub(crate) whole: Option<Span>,
    /// The in-window part of a qualifying, included interval. Empty spans retain their point.
    pub(crate) contribution: Option<Span>,
    pub(crate) choice: Choice,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum TotalsIssue {
    InvalidWindow,
    InvalidSpan,
    InvalidThreshold,
    Overflow,
}

pub(crate) struct Union {
    pub(crate) spans: Vec<Span>,
    pub(crate) micros: i64,
}

pub(crate) struct Totals<'a> {
    pub(crate) details: Vec<Detail<'a>>,
    pub(crate) apps: BTreeMap<AppIdentity, Union>,
    pub(crate) global: Union,
    pub(crate) app_sum_micros: i64,
    pub(crate) repeated_micros: i64,
    pub(crate) included_sessions: usize,
}

pub(crate) fn calculate<'a>(
    records: &'a [Record],
    filters: &Filters,
) -> Result<Totals<'a>, TotalsIssue> {
    let window = filters
        .utc_window
        .as_ref()
        .map(|window| Span::new(window.start, window.end).ok_or(TotalsIssue::InvalidWindow))
        .transpose()?;
    if filters.hide_shorter_than.is_some_and(|micros| micros < 0) {
        return Err(TotalsIssue::InvalidThreshold);
    }
    let mut details = Vec::with_capacity(records.len());
    let mut spans = BTreeMap::<AppIdentity, Vec<Span>>::new();
    let mut included_sessions = 0;
    for record in records {
        let row = &record.row;
        let whole = match record.time {
            TimeValue::Formal(span) => Some(span),
            TimeValue::Estimated(span) => span,
            TimeValue::Unknown(_) => None,
        };
        if whole.is_some_and(|span| Span::new(span.start, span.end).is_none()) {
            return Err(TotalsIssue::InvalidSpan);
        }
        let in_window = match (whole, window) {
            (_, Some(window)) if window.start == window.end => false,
            (Some(whole), Some(window)) => whole.within(window).is_some(),
            _ => true,
        };
        let selected = in_window
            && filters
                .apps
                .as_ref()
                .is_none_or(|apps| apps.contains(&row.app))
            && filters
                .accounts
                .as_ref()
                .is_none_or(|accounts| accounts.contains(&row.account));
        let mut detail = Detail {
            record,
            whole,
            choice: Choice::Filtered,
            contribution: None,
        };
        if selected {
            let app_spans = spans.entry(row.app).or_default();
            if let Some(formal) = record.formal() {
                let clipped = window.map_or(Some(formal), |bounds| formal.within(bounds));
                if let Some(clipped) = clipped {
                    app_spans.push(clipped);
                    included_sessions += 1;
                    detail.contribution = Some(clipped);
                }
            }
            detail.choice = if whole
                .zip(filters.hide_shorter_than)
                .is_some_and(|(span, minimum)| span.micros() < minimum)
            {
                Choice::HiddenShort
            } else {
                Choice::Visible
            };
        }
        details.push(detail);
    }
    let apps = spans
        .into_iter()
        .map(|(app, spans)| Ok((app, union(spans)?)))
        .collect::<Result<BTreeMap<_, _>, TotalsIssue>>()?;
    let app_sum_micros = i64::try_from(
        apps.values()
            .map(|app| i128::from(app.micros))
            .sum::<i128>(),
    )
    .map_err(|_| TotalsIssue::Overflow)?;
    let global = union(
        apps.values()
            .flat_map(|app| app.spans.iter().copied())
            .collect(),
    )?;
    let repeated_micros = app_sum_micros
        .checked_sub(global.micros)
        .ok_or(TotalsIssue::Overflow)?;
    Ok(Totals {
        details,
        apps,
        global,
        app_sum_micros,
        repeated_micros,
        included_sessions,
    })
}

pub(crate) fn union(mut spans: Vec<Span>) -> Result<Union, TotalsIssue> {
    if spans
        .iter()
        .any(|span| Span::new(span.start, span.end).is_none())
    {
        return Err(TotalsIssue::InvalidSpan);
    }
    spans.retain(|span| span.start < span.end);
    spans.sort_unstable();
    let mut merged = Vec::<Span>::new();
    for span in spans {
        if let Some(previous) = merged.last_mut()
            && span.start <= previous.end
        {
            previous.end = previous.end.max(span.end);
        } else {
            merged.push(span);
        }
    }
    let micros = i64::try_from(
        merged
            .iter()
            .map(|span| i128::from(span.micros()))
            .sum::<i128>(),
    )
    .map_err(|_| TotalsIssue::Overflow)?;
    Ok(Union {
        spans: merged,
        micros,
    })
}
