use super::clock::{MINUTE, Rules, UTC_END, Zone, civil_clock};
use super::sessions::SessionId;
use super::snapshot::Span;
use super::totals::Totals;
use crate::collection::log_events::AppIdentity;
use crate::storage::domain::{MICROS_PER_DAY, MIN_UTC_MICROS};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct LocalDate {
    pub(crate) year: u16,
    pub(crate) month: u8,
    pub(crate) day: u8,
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct Context {
    pub(crate) minutes: i16,
    pub(crate) zone: Option<Zone>,
}

impl Ord for Context {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let left = self.zone.as_ref().map(|(kind, name)| (*kind as i64, name));
        let right = other.zone.as_ref().map(|(kind, name)| (*kind as i64, name));
        (self.minutes, left).cmp(&(other.minutes, right))
    }
}

impl PartialOrd for Context {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone)]
pub(crate) struct Period {
    pub(crate) span: Span,
    pub(crate) context: Context,
}

impl Period {
    pub(crate) fn fixed(span: Span, minutes: i16) -> Self {
        Self {
            span,
            context: Context {
                minutes,
                zone: None,
            },
        }
    }

    /// Materialize only the periods covered by supplied historical rules.
    pub(crate) fn from_rules(span: Span, zone: &Zone, rules: &Rules) -> Vec<Self> {
        let mut periods = Vec::new();
        let mut start = span.start;
        while start < span.end {
            let Some((offset, boundary)) = rules.period(start) else {
                break;
            };
            let end = boundary.min(span.end);
            periods.push(Self {
                span: Span { start, end },
                context: Context {
                    minutes: offset.minutes,
                    zone: Some(zone.clone()),
                },
            });
            start = end;
        }
        periods
    }
}

#[derive(Clone, Default)]
pub(crate) struct Calendar {
    /// Use this only when independent evidence covers every selected session in these periods.
    pub(crate) shared: Vec<Period>,
    pub(crate) sessions: BTreeMap<SessionId, Vec<Period>>,
}

impl Calendar {
    // Merge coverage in UTC. A gap in one source never discards another source's evidence.
    pub(crate) fn include(
        &mut self,
        id: SessionId,
        segments: &[(i64, i64, i16)],
    ) -> Result<(), DayIssue> {
        let mut all = self.sessions.remove(&id).unwrap_or_default();
        all.extend(self.shared.iter().cloned());
        for &(a, b, m) in segments {
            if a >= b || !(-1439..=1439).contains(&m) {
                return Err(DayIssue::InvalidPeriod);
            }
            all.push(Period::fixed(
                Span::new(a, b).ok_or(DayIssue::InvalidPeriod)?,
                m,
            ));
        }
        all.sort_by_key(|p| p.span.start);
        let mut merged: Vec<Period> = vec![];
        for p in all {
            if let Some(last) = merged.last_mut() {
                if p.span.start < last.span.end && p.context.minutes != last.context.minutes {
                    return Err(DayIssue::InvalidPeriod);
                }
                if p.span.start <= last.span.end && p.context.minutes == last.context.minutes {
                    last.span.end = last.span.end.max(p.span.end);
                    continue;
                }
            }
            merged.push(p);
        }
        self.sessions.insert(id, merged);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Assignment {
    Date(LocalDate),
    Unknown,
    Conflict,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Slice {
    pub(crate) span: Span,
    pub(crate) assignment: Assignment,
}

#[derive(Default)]
pub(crate) struct Day {
    pub(crate) micros: i64,
    pub(crate) contexts: Vec<Context>,
}

#[derive(Default)]
pub(crate) struct Daily {
    pub(crate) days: BTreeMap<LocalDate, Day>,
    pub(crate) unknown_micros: i64,
    pub(crate) conflict_micros: i64,
    pub(crate) slices: Vec<Slice>,
}

pub(crate) struct Allocation {
    pub(crate) global: Daily,
    pub(crate) apps: BTreeMap<AppIdentity, Daily>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DayIssue {
    InvalidPeriod,
    InconsistentTotal,
}

#[derive(Clone, Copy)]
struct Delta<'a> {
    count: i64,
    date: Option<(LocalDate, &'a Context)>,
}

type Events<'a> = BTreeMap<i64, Vec<Delta<'a>>>;

pub(crate) fn allocate(totals: &Totals<'_>, calendar: &Calendar) -> Result<Allocation, DayIssue> {
    let mut merged;
    let calendar = if !calendar.sessions.is_empty() && !calendar.shared.is_empty() {
        merged = calendar.clone();
        for &id in calendar.sessions.keys() {
            merged.include(id, &[])?;
        }
        &merged
    } else {
        calendar
    };
    let mut global = Events::new();
    let mut apps = BTreeMap::<AppIdentity, Events<'_>>::new();
    for entry in &totals.details {
        let Some(span) = entry.contribution.filter(|span| span.start < span.end) else {
            continue;
        };
        let row = &entry.record.row;
        let app = apps.entry(row.app).or_default();
        let periods = calendar.sessions.get(&row.id).unwrap_or(&calendar.shared);
        if periods
            .windows(2)
            .any(|pair| pair[0].span.end > pair[1].span.start)
        {
            return Err(DayIssue::InvalidPeriod);
        }
        add(&mut global, app, span, None);
        for period in periods {
            add_days(&mut global, app, span, period)?;
        }
    }
    let global = sweep(global, totals.global.micros)?;
    let apps = totals
        .apps
        .iter()
        .map(|(&app, total)| {
            let events = apps.remove(&app).unwrap_or_default();
            Ok((app, sweep(events, total.micros)?))
        })
        .collect::<Result<_, _>>()?;
    Ok(Allocation { global, apps })
}

fn add_days<'a>(
    global: &mut Events<'a>,
    app: &mut Events<'a>,
    span: Span,
    period: &'a Period,
) -> Result<(), DayIssue> {
    if Span::new(period.span.start, period.span.end).is_none()
        || !(-1439..=1439).contains(&period.context.minutes)
    {
        return Err(DayIssue::InvalidPeriod);
    }
    let offset = i64::from(period.context.minutes) * MINUTE;
    let mut start = span
        .start
        .max(period.span.start)
        .max(MIN_UTC_MICROS - offset);
    let end = span.end.min(period.span.end).min(UTC_END - offset);
    while start < end {
        let local = start + offset;
        let date = civil_clock(local)
            .map_err(|_| DayIssue::InvalidPeriod)?
            .time;
        let next_midnight = (local.div_euclid(MICROS_PER_DAY) + 1) * MICROS_PER_DAY;
        let edge = end.min(next_midnight - offset);
        if edge <= start {
            return Err(DayIssue::InvalidPeriod);
        }
        add(
            global,
            app,
            Span { start, end: edge },
            Some((
                LocalDate {
                    year: date.year,
                    month: date.month,
                    day: date.day,
                },
                &period.context,
            )),
        );
        start = edge;
    }
    Ok(())
}

fn add<'a>(
    global: &mut Events<'a>,
    app: &mut Events<'a>,
    span: Span,
    date: Option<(LocalDate, &'a Context)>,
) {
    for (utc, count) in [(span.start, 1), (span.end, -1)] {
        let change = Delta { count, date };
        global.entry(utc).or_default().push(change);
        app.entry(utc).or_default().push(change);
    }
}

fn sweep(events: Events<'_>, expected: i64) -> Result<Daily, DayIssue> {
    let mut result = Daily::default();
    let mut active = BTreeMap::<LocalDate, BTreeMap<&Context, i64>>::new();
    let mut covered = 0i64;
    let mut previous = None;
    for (utc, changes) in events {
        if let Some(start) = previous
            && covered > 0
        {
            let span = Span { start, end: utc };
            let assignment = match active.len() {
                0 => {
                    result.unknown_micros += span.micros();
                    Assignment::Unknown
                }
                1 => {
                    let (&date, contexts) = active.first_key_value().expect("one active date");
                    let day = result.days.entry(date).or_default();
                    day.micros += span.micros();
                    for &context in contexts.keys() {
                        if !day.contexts.contains(context) {
                            day.contexts.push(context.clone());
                        }
                    }
                    Assignment::Date(date)
                }
                _ => {
                    result.conflict_micros += span.micros();
                    Assignment::Conflict
                }
            };
            result.slices.push(Slice { span, assignment });
        }
        for change in changes {
            if let Some((date, context)) = change.date {
                let contexts = active.entry(date).or_default();
                let count = contexts.entry(context).or_default();
                *count += change.count;
                if *count == 0 {
                    contexts.remove(context);
                }
                if contexts.is_empty() {
                    active.remove(&date);
                }
            } else {
                covered += change.count;
            }
        }
        previous = Some(utc);
    }
    let allocated = result
        .days
        .values()
        .map(|day| i128::from(day.micros))
        .sum::<i128>();
    if covered != 0
        || !active.is_empty()
        || allocated + i128::from(result.unknown_micros) + i128::from(result.conflict_micros)
            != i128::from(expected)
    {
        return Err(DayIssue::InconsistentTotal);
    }
    Ok(result)
}
