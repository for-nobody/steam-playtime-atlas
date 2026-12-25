use super::*;
use crate::report::Session;
use crate::storage::schema::history::review::{Batch, Member, Segment, confirmed, eligibility};
use crate::timing::snapshot::Span;

#[derive(Clone, Copy)]
pub(crate) struct Selection {
    pub id: SessionId,
    pub parent: i64,
    pub basis: u8,
}
pub(crate) enum Review {
    Confirm(Vec<Selection>),
    Calendar(Vec<Selection>),
    Undo(usize),
}

fn fully_dated(session: &Session, span: Span) -> bool {
    session.periods.iter().map(|(s, _)| s.micros()).sum::<i64>() == span.micros()
}

// Filling gaps must preserve every previously documented offset. A separate
// single-session correction may replace a complete allocation. Live observations
// are always checked again when building the after projection.
fn compatible(session: &Session, span: Span, parts: &[Segment]) -> bool {
    if session.counted && fully_dated(session, span) {
        return true;
    }
    session.periods.iter().all(|(p, m)| {
        parts
            .iter()
            .all(|&(a, b, n)| b <= p.start || a >= p.end || n == *m)
    })
}

// Only reuse lookups inside one snapshot or preview. Windows enumerates the
// installed time zones on each lookup, even for adjacent sessions.
pub(crate) struct CalendarRules<'a> {
    provider: &'a dyn RuleProvider,
    years: BTreeMap<(i64, String, u16), Result<clock::Rules, clock::RuleIssue>>,
}
impl<'a> CalendarRules<'a> {
    pub(crate) fn new(provider: &'a impl RuleProvider) -> Self {
        Self {
            provider,
            years: BTreeMap::new(),
        }
    }
    // Expose only validated choices to the authorized editor. In particular,
    // equal endpoint offsets do not authorize filling the interval on their own.
    pub(crate) fn options<'v>(
        &mut self,
        v: &'v SessionValues,
        session: &Session,
    ) -> (bool, Option<&'v str>) {
        let Some(span) = session.time.span().filter(|s| s.start < s.end) else {
            return (false, None);
        };
        let valid = |parts: Vec<Segment>| compatible(session, span, &parts);
        let fixed = self.decision(v, span, 1).is_ok_and(valid);
        let zone = v
            .start
            .as_ref()
            .and_then(|p| p.zone.as_ref())
            .filter(|_| self.decision(v, span, 2).is_ok_and(valid))
            .map(|z| z.1.as_str());
        (fixed, zone)
    }

    fn decision(
        &mut self,
        v: &SessionValues,
        span: Span,
        basis: u8,
    ) -> Result<Vec<Segment>, Invalid> {
        let a = v.start.as_ref().ok_or(Invalid::Time)?;
        let b = v.end.as_ref().ok_or(Invalid::Time)?;
        if basis == 0 || span.start == span.end {
            return Ok(vec![]);
        }
        let start = a.offset_minutes.ok_or(Invalid::Time)?;
        let end = b.offset_minutes.ok_or(Invalid::Time)?;
        if basis == 1 && start == end {
            return Ok(vec![(span.start, span.end, start)]);
        }
        if basis != 2 || a.zone != b.zone {
            return Err(Invalid::Time);
        }
        let zone = a.zone.as_ref().ok_or(Invalid::Time)?;
        let mut edge = span.start;
        let mut result = vec![];
        loop {
            let year = clock::civil_clock(edge)
                .map_err(|_| Invalid::Time)?
                .time
                .year;
            let rule = self
                .years
                .entry((zone.0 as i64, zone.1.clone(), year))
                .or_insert_with(|| self.provider.rules(zone, year))
                .as_ref()
                .map_err(|_| Invalid::Time)?;
            let (offset, limit) = rule.period(edge).ok_or(Invalid::Time)?;
            if edge == span.start && offset.minutes != start {
                return Err(Invalid::Time);
            }
            if edge == span.end {
                if offset.minutes != end {
                    return Err(Invalid::Time);
                }
                break;
            }
            let next = limit.min(span.end);
            if next <= edge || result.len() >= 4096 {
                return Err(Invalid::Time);
            }
            result.push((edge, next, offset.minutes));
            edge = next;
        }
        Ok(result)
    }
}

impl View {
    pub(crate) fn review(
        mut self,
        request: Review,
        reason: Option<String>,
        calendar: &Calendar,
        rules: &impl RuleProvider,
    ) -> Result<Preview, Invalid> {
        if reason
            .as_ref()
            .is_some_and(|s| s.len() > 4096 || s.contains('\0'))
        {
            return Err(Invalid::Input);
        }
        let (action, reverses, mut choices) = match request {
            Review::Confirm(list) => (1, None, list),
            Review::Calendar(items) => (2, None, items),
            Review::Undo(index) => {
                let g = self
                    .archive
                    .groups
                    .get(index)
                    .filter(|g| g.action != 3)
                    .ok_or(Invalid::NotEditable)?;
                (
                    3,
                    Some(g.number),
                    g.members
                        .iter()
                        .map(|&(id, parent, basis)| Selection { id, parent, basis })
                        .collect(),
                )
            }
        };
        if !(1..=10000).contains(&choices.len()) {
            return Err(Invalid::Input);
        }
        let filling = action == 2 && choices.len() > 1;
        choices.sort_by_key(|s| s.id);
        if choices.windows(2).any(|p| p[0].id == p[1].id) {
            return Err(Invalid::Input);
        }
        let positions: BTreeMap<_, _> = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.row.id, i))
            .collect();
        let first = *positions.get(&choices[0].id).ok_or(Invalid::NotEditable)?;
        let app = self.rows[first].row.app;
        let mut before = self.impact(app, Some(first), calendar)?;
        let mut rules = CalendarRules::new(rules);
        let mut members = vec![];
        let mut sum = 0i64;
        for Selection { id, parent, basis } in choices {
            let i = *positions.get(&id).ok_or(Invalid::NotEditable)?;
            let r = &mut self.rows[i];
            let row = &mut r.row;
            if row.revision != parent {
                return Err(Invalid::Conflict);
            }
            let v = &row.values;
            let old = self
                .archive
                .segments
                .get(&(id, parent))
                .cloned()
                .unwrap_or_default();
            let (after, segments) = if action == 3 {
                let previous = self.report.sessions[i]
                    .versions
                    .get((parent - 1) as usize)
                    .ok_or(Invalid::Conflict)?;
                (
                    previous.values.clone(),
                    self.archive
                        .segments
                        .get(&(id, parent - 1))
                        .cloned()
                        .unwrap_or_default(),
                )
            } else {
                let next = if action == 1 {
                    confirmed(v, row.presentation.excluded).map_err(|_| Invalid::NotEditable)?
                } else if eligibility(v, row.presentation.excluded) == "formal" {
                    v.clone()
                } else {
                    return Err(Invalid::NotEditable);
                };
                let TimeValue::Formal(span) = snapshot::classify_values(&next) else {
                    return Err(Invalid::NotEditable);
                };
                let parts = if basis == 0 && action == 1 {
                    // Only keep independently evidenced coverage on total-only confirmation.
                    self.report.sessions[i]
                        .periods
                        .iter()
                        .filter(|(s, _)| s.start < s.end)
                        .map(|(s, m)| (s.start, s.end, *m))
                        .collect()
                } else {
                    rules.decision(&next, span, basis)?
                };
                let session = &self.report.sessions[i];
                if filling && (basis == 0 || fully_dated(session, span)) {
                    return Err(Invalid::NotEditable);
                }
                if basis != 0 && !compatible(session, span, &parts) {
                    return Err(Invalid::Conflict);
                }
                if action == 2 && old == parts {
                    return Err(Invalid::NoChange);
                }
                (next, parts)
            };
            if let Some(span) = self.report.sessions[i].time.span() {
                sum = sum.checked_add(span.micros()).ok_or(Invalid::Input)?;
            }
            row.revision += 1;
            row.values = after.clone();
            r.time = snapshot::classify_values(&after);
            self.archive
                .segments
                .insert((id, row.revision), segments.clone());
            members.push(Member {
                id,
                parent,
                after,
                basis,
                segments,
            });
        }
        let mut after = self.impact(app, Some(first), calendar)?;
        before.duration = Some(sum);
        after.duration = Some(sum);
        let plan = Plan {
            app,
            session: None,
            parent: 0,
            alias: None,
            device: self.device,
            version: self.report.version,
            change: Change::Review(Batch {
                action,
                reverses,
                members,
            }),
            reason: reason.filter(|s| !s.is_empty()),
        };
        Ok(Preview {
            before,
            after,
            plan,
        })
    }
}
