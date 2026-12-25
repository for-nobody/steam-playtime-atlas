//! Rust owns identities and effective values. A preview consumes a detached
//! projection, never a database handle. Only the server keeps the write intent.
pub(crate) mod commit;
pub(crate) mod review;
use super::{Report, Request, Time};
use crate::collection::log_events::AppIdentity;
use crate::storage::{
    domain::{Completeness, Endpoint, LocalClock, Precision, SessionValues, TimeSource},
    schema::{
        Store, StoreIssue,
        history::{Decision, SessionId},
        report::{GameBasis, Offer},
    },
};
use crate::timing::{
    clock::{self, Resolution, RuleProvider, ZoneEvidence},
    days::{self, Calendar, LocalDate},
    snapshot::{self, OpenValue, Record, TimeValue},
    totals,
};
use std::collections::BTreeMap;

pub(crate) struct View {
    pub archive: crate::storage::schema::history::review::Archive,
    pub report: Report,
    pub apps: Vec<AppIdentity>,
    pub games: BTreeMap<AppIdentity, GameBasis>,
    pub rows: Vec<Record>,
    pub offers: Vec<Offer>,
    device: [u8; 16],
}

pub(crate) fn capture(store: &mut Store, request: Request<'_>) -> Result<View, StoreIssue> {
    let view = store.history_snapshot()?;
    let mut rows = Vec::new();
    let mut apps = Vec::new();
    let report = super::read_view(
        &view,
        request,
        || Ok(()),
        |index, app, record| {
            if index == apps.len() {
                apps.push(app);
            }
            if let Some(record) = record {
                rows.push(record);
            }
        },
    )?;
    let games = view.game_bases()?;
    let offers = view.pending_offers()?;
    if offers.len() != report.suggestions || apps.iter().any(|app| !games.contains_key(app)) {
        return Err(StoreIssue::InvalidMetadata);
    }
    Ok(View {
        archive: view.archive()?,
        report,
        apps,
        games,
        rows,
        offers,
        device: view.state.device_id,
    })
}

pub(crate) struct Wall {
    pub local: LocalClock,
    pub minutes: Option<i16>,
}
pub(crate) enum Action {
    Time {
        start: Option<Wall>,
        end: Option<Wall>,
    },
    Undo,
    Exclude(bool),
    Decide([u8; 16], Decision),
}
pub(crate) enum Intent {
    Session(SessionId, i64, Action),
    Game(AppIdentity, i64, bool),
    Alias(AppIdentity, Option<String>),
}
pub(crate) enum Change {
    Review(crate::storage::schema::history::review::Batch),
    Replace(Box<SessionValues>),
    Undo,
    Exclude(bool),
    Decide([u8; 16], Decision),
    Policy(bool),
    Alias(Option<String>),
}
pub(crate) struct Plan {
    pub(super) app: AppIdentity,
    pub(super) session: Option<SessionId>,
    pub(super) parent: i64,
    pub(super) alias: Option<String>,
    pub(super) version: u64,
    pub(super) device: [u8; 16],
    pub(crate) change: Change,
    pub(super) reason: Option<String>,
}
pub(crate) struct Preview {
    pub before: Impact,
    pub after: Impact,
    pub plan: Plan,
}
#[derive(PartialEq, Eq)]
pub(crate) struct Impact {
    pub values: Option<SessionValues>,
    pub game_excluded: bool,
    pub alias: Option<String>,
    pub duration: Option<i64>,
    pub game: i64,
    pub global: i64,
    pub pending: usize,
    pub provisional: i64,
    pub unallocated: i64,
    pub conflict: i64,
    pub games: Vec<i64>,
    pub counts: [usize; 6],
    pub days: BTreeMap<LocalDate, i64>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Invalid {
    NotEditable,
    Conflict,
    NoChange,
    Input,
    Order,
    Time,
    Gap,
    Repeated { start: bool, minutes: Vec<i16> },
}

fn endpoint(
    old: &Option<Endpoint>,
    input: Option<Wall>,
    start: bool,
    rules: &impl RuleProvider,
) -> Result<Option<Endpoint>, Invalid> {
    let Some(wall) = input else {
        return Ok(old.clone());
    };
    let zone = old
        .as_ref()
        .and_then(|p| p.zone.as_ref())
        .map(|zone| ZoneEvidence {
            zone,
            confirmed: true,
        });
    let evidence = |offset| clock::Evidence {
        offset,
        zone,
        utc: None,
        source: TimeSource::UserConfirmed,
    };
    let resolve = |offset| {
        clock::resolve(wall.local, Precision::Second, evidence(offset), rules)
            .map_err(|_| Invalid::Time)
    };
    if zone.is_some() {
        match resolve(None)?.resolution {
            Resolution::Nonexistent => return Err(Invalid::Gap),
            Resolution::Repeated(options) if wall.minutes.is_none() => {
                return Err(Invalid::Repeated {
                    start,
                    minutes: options.iter().map(|c| c.offset.minutes).collect(),
                });
            }
            Resolution::Known | Resolution::Repeated(_) => {}
            _ => return Err(Invalid::Time),
        }
    }
    let resolved = resolve(wall.minutes)?;
    if resolved.resolution != Resolution::Known {
        return Err(Invalid::Time);
    }
    let value = resolved.endpoint;
    if old.as_ref().is_some_and(|p| {
        p.utc_micros == value.utc_micros
            && p.local == value.local
            && p.offset_minutes == value.offset_minutes
    }) {
        return Ok(old.clone());
    }
    Ok(Some(value))
}

fn replace(
    before: &SessionValues,
    start: Option<Wall>,
    end: Option<Wall>,
    rules: &impl RuleProvider,
) -> Result<SessionValues, Invalid> {
    let mut after = before.clone();
    after.start = endpoint(&before.start, start, true, rules)?;
    after.end = endpoint(&before.end, end, false, rules)?;
    if after == *before {
        return Err(Invalid::NoChange);
    }
    after.completeness = match (&after.start, &after.end) {
        (Some(a), Some(b)) => {
            let (a, b) = a.utc_micros.zip(b.utc_micros).ok_or(Invalid::Time)?;
            if a > b {
                return Err(Invalid::Order);
            }
            Completeness::Complete
        }
        (Some(_), None) => Completeness::MissingEnd,
        (None, Some(_)) => Completeness::MissingStart,
        _ => return Err(Invalid::Input),
    };
    Ok(after)
}

impl View {
    pub(crate) fn device(&self) -> [u8; 16] {
        self.device
    }
    pub(crate) fn impact(
        &self,
        app: AppIdentity,
        index: Option<usize>,
        calendar: &Calendar,
    ) -> Result<Impact, Invalid> {
        let totals =
            totals::calculate(&self.rows, &Default::default()).map_err(|_| Invalid::Input)?;
        let mut projected = calendar.clone();
        for record in &self.rows {
            let row = &record.row;
            if let Some(parts) = self.archive.segments.get(&(row.id, row.revision)) {
                projected
                    .include(row.id, parts)
                    .map_err(|_| Invalid::Conflict)?;
            }
        }
        let daily = days::allocate(&totals, &projected)
            .map_err(|_| Invalid::Input)?
            .global;
        let mut pending = self
            .rows
            .iter()
            .filter(|r| {
                !r.row.presentation.excluded
                    && !r.row.values.excluded
                    && matches!(r.time, TimeValue::Unknown(_))
            })
            .count();
        let mut provisional = 0i64;
        for s in &self.report.sessions[self.rows.len()..] {
            if self.report.games[s.game].excluded {
                continue;
            }
            match s.time {
                Time::Open(OpenValue::Pending) => pending += 1,
                Time::Open(OpenValue::Provisional(span)) => {
                    provisional = provisional
                        .checked_add(span.micros())
                        .ok_or(Invalid::Input)?
                }
                _ => return Err(Invalid::Input),
            }
        }
        let game = self
            .apps
            .iter()
            .position(|a| *a == app)
            .ok_or(Invalid::NotEditable)?;
        let mut counts = [0; 6]; // formal, estimated, eligible, manual, provisional, excluded
        for r in &self.rows {
            let code = crate::storage::schema::history::review::eligibility(
                &r.row.values,
                r.row.presentation.excluded,
            );
            if code == "excluded" {
                counts[5] += 1;
            } else if code == "formal" {
                counts[0] += 1;
            } else {
                if matches!(r.time, TimeValue::Estimated(_)) {
                    counts[1] += 1;
                }
                counts[if code == "ready" { 2 } else { 3 }] += 1;
            }
        }
        for s in &self.report.sessions[self.rows.len()..] {
            counts[if self.report.games[s.game].excluded {
                5
            } else if matches!(s.time, Time::Open(OpenValue::Provisional(_))) {
                4
            } else {
                3
            }] += 1;
        }
        Ok(Impact {
            conflict: daily.conflict_micros,
            counts,
            games: self
                .apps
                .iter()
                .map(|a| totals.apps.get(a).map_or(0, |t| t.micros))
                .collect(),
            values: index.map(|i| self.rows[i].row.values.clone()),
            duration: index.and_then(|i| totals.details[i].whole.map(|span| span.micros())),
            game_excluded: self.report.games[game].excluded,
            alias: self.games[&app].alias.clone(),
            game: totals.apps.get(&app).map_or(0, |s| s.micros),
            global: totals.global.micros,
            pending,
            provisional,
            unallocated: daily.unknown_micros + daily.conflict_micros,
            days: daily.days.into_iter().map(|(k, v)| (k, v.micros)).collect(),
        })
    }

    pub(crate) fn preview(
        mut self,
        intent: Intent,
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
        let reason = reason.filter(|s| !s.is_empty());
        let (app, index, parent, change, projected) = match intent {
            Intent::Session(id, parent, action) => {
                let i = self
                    .rows
                    .iter()
                    .position(|r| r.row.id == id)
                    .ok_or(Invalid::NotEditable)?;
                let row = &self.rows[i].row;
                if parent != row.revision {
                    return Err(Invalid::Conflict);
                }
                let old = &row.values;
                let (change, values) = match action {
                    Action::Time { start, end } => {
                        let values = replace(old, start, end, rules)?;
                        (Change::Replace(Box::new(values.clone())), values)
                    }
                    Action::Undo => {
                        if parent == 0 {
                            return Err(Invalid::NoChange);
                        }
                        (
                            Change::Undo,
                            self.report.sessions[i].versions[parent as usize - 1]
                                .values
                                .clone(),
                        )
                    }
                    Action::Exclude(excluded) => {
                        if old.excluded == excluded {
                            return Err(Invalid::NoChange);
                        }
                        (
                            Change::Exclude(excluded),
                            SessionValues {
                                excluded,
                                ..old.clone()
                            },
                        )
                    }
                    Action::Decide(offer, decision) => {
                        if reason.is_some() {
                            return Err(Invalid::Input);
                        }
                        let suggested = self
                            .offers
                            .iter()
                            .find(|o| o.id == offer && o.session == id)
                            .ok_or(Invalid::Conflict)?;
                        (
                            Change::Decide(offer, decision),
                            if decision == Decision::Accept {
                                &suggested.values
                            } else {
                                old
                            }
                            .clone(),
                        )
                    }
                };
                (row.app, Some(i), parent, change, Some(values))
            }
            Intent::Game(app, parent, value) => {
                let basis = self.games.get(&app).ok_or(Invalid::NotEditable)?;
                if basis.policy != parent {
                    return Err(Invalid::Conflict);
                }
                (app, None, parent, Change::Policy(value), None)
            }
            Intent::Alias(app, alias) => {
                if reason.is_some()
                    || alias
                        .as_ref()
                        .is_some_and(|s| s.trim().is_empty() || s.len() > 4096 || s.contains('\0'))
                {
                    return Err(Invalid::Input);
                }
                (app, None, 0, Change::Alias(alias), None)
            }
        };
        let before = self.impact(app, index, calendar)?;
        match &change {
            Change::Policy(value) => {
                if before.game_excluded == *value {
                    return Err(Invalid::NoChange);
                }
                for r in &mut self.rows {
                    if r.row.app == app {
                        r.row.presentation.excluded = *value;
                    }
                }
                let g = self
                    .apps
                    .iter()
                    .position(|a| *a == app)
                    .ok_or(Invalid::NotEditable)?;
                self.report.games[g].excluded = *value;
            }
            Change::Alias(alias) => {
                if before.alias == *alias {
                    return Err(Invalid::NoChange);
                }
                self.games.get_mut(&app).ok_or(Invalid::NotEditable)?.alias = alias.clone();
            }
            _ => {
                let r = &mut self.rows[index.ok_or(Invalid::NotEditable)?];
                match change {
                    Change::Undo => r.row.revision -= 1,
                    Change::Replace(_) | Change::Decide(_, Decision::Accept) => r.row.revision += 1,
                    _ => {}
                }
                r.row.values = projected.ok_or(Invalid::Input)?;
                r.time = snapshot::classify_values(&r.row.values);
            }
        }
        let after = self.impact(app, index, calendar)?;
        let plan = Plan {
            app,
            session: index.map(|i| self.rows[i].row.id),
            parent,
            alias: before.alias.clone(),
            device: self.device,
            version: self.report.version,
            change,
            reason,
        };
        Ok(Preview {
            before,
            after,
            plan,
        })
    }
}
impl Plan {
    pub(crate) fn check_alias(&self, alias: Option<&str>, version: u64) -> Result<(), StoreIssue> {
        if alias != self.alias.as_deref() {
            return Err(StoreIssue::StaleParent);
        }
        if self.version != version {
            return Err(StoreIssue::StaleBusiness);
        }
        Ok(())
    }
}
