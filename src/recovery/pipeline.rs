use super::events::{self, BootAnchor, Provider, Scope, Target, Trigger};
use super::planning::{self, Archived, OpenChange, PairInput, Scene, owner};
use super::process::{Bound, Claim, Creation, Issue, Observer, Owner, ProcessSource};
use super::rules::{Basis, BootId, ProcessRead, ProcessState, Unavailable};
use crate::collection::log_events::{Action, LocalTimestamp, LogRole, Observation};
use crate::collection::pipeline::Coverage;
use crate::storage::domain::{Completeness, Endpoint, TimeSource};
use crate::storage::schema::history::RequestId;
use crate::storage::schema::runtime::recovery::{LateCommit, RecoveryCommit};
use crate::storage::schema::runtime::writer::{
    CollectionBase, CollectionCandidate, CollectionChange, CollectionReceipt, CollectionResolution,
    PairedEnd, PairedWrite, Split,
};
use crate::storage::schema::{Store, StoreIssue};
use crate::timing::clock::{Evidence, RuleProvider};
use crate::timing::commit::{
    Context, Plan, PlanIssue, append_reviews, digest, original, progress, session_id,
};
use crate::timing::pipeline::{
    self, Query, SyncAndQuery, SyncFailure, SyncIssue, SyncOptions, SyncResult,
};
use crate::timing::sessions::{Continuity, Group, SessionId, Sessions};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

pub(crate) struct Run<'a> {
    pub(crate) trigger: Trigger,
    pub(crate) tracker_interrupted: bool,
    pub(crate) previous_boot: Option<BootAnchor>,
    pub(crate) scope: &'a Scope,
}

#[derive(Debug)]
pub(crate) struct Pending {
    pub(crate) basis: Basis,
    pub(crate) logs: Option<Unavailable>,
    pub(crate) process: Option<Unavailable>,
    pub(crate) events: Option<Unavailable>,
}

pub(crate) struct Checked {
    pub(crate) committed: SyncResult,
    pub(crate) live: BTreeMap<SessionId, i64>,
    pub(crate) pending: BTreeMap<SessionId, Pending>,
    pub(crate) checked_utc: i64,
}

impl Checked {
    pub(crate) fn query<'a>(&'a self, query: &'a Query<'a>) -> Query<'a> {
        Query {
            cutoff_utc: query.cutoff_utc.min(self.checked_utc),
            live: &self.live,
            ..*query
        }
    }
}

#[derive(Default)]
struct Samples {
    bindings: Vec<Bound>,
    reads: Vec<ProcessRead>,
    events: events::Evidence,
    checked_utc: i64,
    boot: Option<BootId>,
}

/// A late Stop already proved the session and exit. Only the very next
/// physical line can confirm the same end without its own process ID.
#[derive(Clone, Copy)]
struct LateStop {
    owner: Owner,
    role: LogRole,
    generation: u64,
    line: u64,
    end_offset: u64,
    local: LocalTimestamp,
    utc_micros: i64,
}

impl LateStop {
    fn confirm_remove(
        self,
        store: &mut Store,
        base: &CollectionBase,
        generation: u64,
        event: &Observation,
        time: &Endpoint,
    ) -> Result<LateCommit, PlanIssue> {
        if self.owner.device != base.device()
            || self.owner.app != event.app
            || self.generation != generation
            || self.role != event.source.role
            || self.line.checked_add(1) != Some(event.source.number)
            || self.end_offset != event.source.bytes.start
            || self.local != event.time
            || !time.reliable()
            || time.utc_micros != Some(self.utc_micros)
        {
            return Err(PlanIssue::PossibleLateEvidence);
        }
        let (revision, values) = store.recovery_head(base, self.owner)?;
        Ok(LateCommit::checked(
            self.owner,
            revision,
            values,
            None,
            super::rules::RULE_VERSION,
            event,
        ))
    }
}

pub(crate) struct Recovery<S: ProcessSource, E> {
    observer: Observer<S>,
    events: E,
    boot: BootId,
    watched: BTreeSet<Bound>,
    retired: BTreeSet<Owner>,
    incomplete: BTreeSet<Owner>,
    boundary: Option<([u8; 16], i64)>,
    continuous_notice_utc: Option<i64>,
    late_stop: Option<LateStop>,
}

impl<S: ProcessSource, E: Provider> Recovery<S, E> {
    pub(crate) fn new(source: S, events: E, boot: BootId, limit: usize) -> Result<Self, Issue> {
        Ok(Self {
            observer: Observer::new(source, boot, limit)?,
            events,
            boot,
            watched: BTreeSet::new(),
            retired: BTreeSet::new(),
            incomplete: BTreeSet::new(),
            boundary: None,
            continuous_notice_utc: None,
            late_stop: None,
        })
    }

    pub(crate) fn release(&mut self) {
        for binding in std::mem::take(&mut self.watched) {
            self.observer.release(binding);
        }
        self.boundary = None;
        self.retired.clear();
        self.incomplete.clear();
        self.continuous_notice_utc = None;
        self.late_stop = None;
    }

    pub(crate) fn set_exit_notice(&mut self, notify: Arc<dyn Fn(Bound) + Send + Sync>) {
        self.observer.set_exit_notice(notify);
    }

    pub(crate) fn set_source_continuity(&mut self, notice_utc: Option<i64>) {
        self.continuous_notice_utc = notice_utc;
    }

    pub(crate) fn reset_source_boundary(&mut self) {
        self.boundary = None;
        self.continuous_notice_utc = None;
        self.late_stop = None;
    }

    pub(crate) fn sync<'evidence>(
        &mut self,
        options: &SyncOptions<'_>,
        context: &Context<impl RuleProvider, impl Fn(&Observation) -> Evidence<'evidence>>,
        run: &Run<'_>,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<Checked, SyncFailure> {
        let result = self.sync_inner(options, context, run, &mut cancelled);
        if result
            .as_ref()
            .is_err_and(|failure| matches!(failure.reason, SyncIssue::Store(StoreIssue::Cancelled)))
        {
            self.release();
        }
        result
    }

    /// The resident host owns cancellation and drains its registrations on
    /// pause or stop. Invalidating a source witness leaves verified process
    /// handles available for the fresh scan.
    pub(crate) fn sync_resident<'evidence>(
        &mut self,
        options: &SyncOptions<'_>,
        context: &Context<impl RuleProvider, impl Fn(&Observation) -> Evidence<'evidence>>,
        run: &Run<'_>,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<Checked, SyncFailure> {
        self.sync_inner(options, context, run, &mut cancelled)
    }

    fn sync_inner<'evidence>(
        &mut self,
        options: &SyncOptions<'_>,
        context: &Context<impl RuleProvider, impl Fn(&Observation) -> Evidence<'evidence>>,
        run: &Run<'_>,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Result<Checked, SyncFailure> {
        let before_scan = self.observer.now().ok();
        let mut late_stop = self.late_stop;
        let result = pipeline::sync_planned(
            options,
            &mut late_stop,
            |store, candidate, request, prior, cancelled| {
                self.prepare(store, (candidate, request), prior, context, run, cancelled)
            },
            &mut *cancelled,
        );
        self.late_stop = late_stop;
        let committed = result?;
        let mut checked = Checked {
            committed,
            live: BTreeMap::new(),
            pending: BTreeMap::new(),
            checked_utc: self.observer.now().unwrap_or(context.archive_utc),
        };
        for attempt in 0..3 {
            match self.check_idle(options, context.archive_utc, run, &mut checked, cancelled) {
                Ok(device) => {
                    if checked.committed.coverage == Some(Coverage::Complete)
                        && !checked.committed.more_batches
                    {
                        self.boundary = before_scan.map(|at| (device, at));
                    }
                    return Ok(checked);
                }
                Err(SyncIssue::Store(StoreIssue::StaleCursor | StoreIssue::StaleBusiness))
                    if attempt < 2 => {}
                Err(reason) => {
                    return Err(SyncFailure {
                        reason,
                        committed: Box::new(checked.committed),
                    });
                }
            }
        }
        unreachable!("bounded retries return on final attempt")
    }

    pub(crate) fn sync_and_query<'evidence>(
        &mut self,
        options: &SyncOptions<'_>,
        context: &Context<impl RuleProvider, impl Fn(&Observation) -> Evidence<'evidence>>,
        run: &Run<'_>,
        query: &Query<'_>,
        cancelled: impl FnMut() -> bool,
    ) -> Result<SyncAndQuery, SyncFailure> {
        let checked = self.sync(options, context, run, cancelled)?;
        let statistics = pipeline::query(
            options.local_app_data,
            checked.committed.coverage,
            &checked.query(query),
        );
        Ok(SyncAndQuery {
            committed: checked.committed,
            statistics,
        })
    }

    fn bind(
        &mut self,
        owner: Owner,
        pid: u32,
        ordinal: u64,
        add: Option<i64>,
        known_source: bool,
    ) -> Option<Bound> {
        let (_, witnessed_after_utc) = self
            .boundary
            .filter(|(device, _)| *device == owner.device)?;
        let add_utc = add.filter(|_| known_source)?;
        let claim = Claim {
            owner,
            boot: self.boot,
            pid,
            ordinal,
            creation: match self.continuous_notice_utc {
                Some(notice_utc) => Creation::ContinuousAdd {
                    witnessed_after_utc,
                    notice_utc,
                    add_utc,
                },
                None => Creation::LiveAdd {
                    witnessed_after_utc,
                    add_utc,
                },
            },
        };
        let binding = match self.observer.bind(claim) {
            Err(Issue::Capacity) => {
                let retired = self
                    .watched
                    .iter()
                    .copied()
                    .find(|bound| self.retired.contains(&bound.owner))?;
                self.observer.release(retired);
                self.watched.remove(&retired);
                self.observer.bind(claim).ok()?
            }
            result => result.ok()?,
        };
        self.watched.insert(binding);
        Some(binding)
    }

    fn samples(
        &mut self,
        target: Owner,
        run: &Run<'_>,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Result<Samples, PlanIssue> {
        let boot = run.previous_boot.map_or(self.boot, |previous| previous.id);
        let bindings: Vec<_> = self
            .watched
            .iter()
            .copied()
            .filter(|bound| bound.owner == target && bound.identity.boot == boot)
            .collect();
        let mut readings = Vec::with_capacity(bindings.len());
        for &bound in &bindings {
            if cancelled() {
                return Err(StoreIssue::Cancelled.into());
            }
            readings.push((bound, self.observer.read(bound, Duration::ZERO, None)));
        }
        let now = self
            .observer
            .now()
            .map_err(|_| StoreIssue::ClockUnavailable)?;
        let reads: Vec<_> = readings
            .into_iter()
            .map(|(bound, reading)| {
                match reading.and_then(|reading| reading.evidence(bound, now)) {
                    Ok(Some(read)) => read,
                    failure => ProcessRead {
                        identity: bound.identity,
                        read_utc: now,
                        state: ProcessState::Unavailable(
                            failure
                                .err()
                                .map_or(Unavailable::Incomplete, Issue::unavailable),
                        ),
                    },
                }
            })
            .collect();
        let trigger = if run.trigger == Trigger::Healthy
            && reads
                .iter()
                .any(|read| matches!(read.state, ProcessState::Exited(_)))
        {
            Trigger::ProcessAnomaly
        } else {
            run.trigger
        };
        let mut scope = Scope {
            application: run.scope.application,
            prior_shutdown: run.scope.prior_shutdown,
            following_boot: run.scope.following_boot,
        };
        if scope.application.is_none() {
            let exit = reads
                .iter()
                .filter_map(|read| match &read.state {
                    ProcessState::Exited(point) => point.utc_micros,
                    _ => None,
                })
                .max();
            scope.application = exit
                .and_then(|exit| {
                    events::Window::new(exit.checked_sub(60_000_000)?, now.checked_add(1)?).ok()
                })
                .map(|window| events::Query {
                    purpose: events::Purpose::Application,
                    window,
                    boot,
                });
        }
        let events = events::collect(
            &self.events,
            trigger,
            &scope,
            &Target {
                owner: target,
                boot,
                instances: &bindings,
            },
            now,
            &mut *cancelled,
        );
        if cancelled()
            || events
                .issues
                .iter()
                .any(|&(_, issue)| issue == events::Issue::Cancelled)
        {
            return Err(StoreIssue::Cancelled.into());
        }
        Ok(Samples {
            bindings,
            reads,
            events,
            checked_utc: now,
            boot: Some(boot),
        })
    }

    fn scene<'sample>(
        &self,
        target: Owner,
        samples: &'sample Samples,
        run: &Run<'_>,
        stop: Option<&'sample Endpoint>,
    ) -> Scene<'sample> {
        let boot = samples.boot.unwrap_or(self.boot);
        let following_boot = samples.events.boot.filter(|anchor| {
            anchor.id == self.boot
                && run.previous_boot.is_some_and(|prior| {
                    prior.id != anchor.id && prior.recorded_utc < anchor.recorded_utc
                })
        });
        let observed_stop = stop.and_then(|point| {
            let [read] = samples.reads.as_slice() else {
                return None;
            };
            let ProcessState::Exited(exit) = &read.state else {
                return None;
            };
            (exit.utc_micros?.div_euclid(1_000_000) == point.utc_micros?.div_euclid(1_000_000))
                .then_some((read.identity, point))
        });
        let primary = match samples.bindings.as_slice() {
            [primary] => Some(primary.identity),
            _ => None,
        };
        Scene {
            owner: target,
            boot,
            checked_utc: samples.checked_utc,
            following_boot,
            bindings: &samples.bindings,
            reads: &samples.reads,
            roster_known: !self.incomplete.contains(&target),
            primary,
            tracker_interrupted: run.tracker_interrupted,
            incidents: &samples.events.incidents,
            incident_gap: samples.events.issues.first().map(|&(_, issue)| {
                if issue == events::Issue::AccessDenied {
                    Unavailable::AccessDenied
                } else {
                    Unavailable::Incomplete
                }
            }),
            observed_stop,
        }
    }

    fn prepare<'base, 'evidence>(
        &mut self,
        store: &mut Store,
        (candidate, request): (CollectionCandidate<'base>, RequestId),
        late_stop: &mut Option<LateStop>,
        context: &Context<impl RuleProvider, impl Fn(&Observation) -> Evidence<'evidence>>,
        run: &Run<'_>,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Result<Plan<'base>, PlanIssue> {
        let base = candidate.base();
        let coverage = candidate.coverage();
        let source = progress(&candidate);
        let complete_logs = planning::fully_read(&candidate);
        let mut state = Sessions::restore(base.open().iter().cloned()).map_err(PlanIssue::Pair)?;
        let mut results = candidate.results();
        let mut new_originals = 0;
        let mut recovered = 0;
        let mut conflicts = 0;
        let mut suggestions = BTreeSet::new();
        let known = store.archived_apps(
            base,
            &candidate
                .observations()
                .filter_map(|claim| {
                    let event = claim.observation();
                    (!matches!(event.action, Action::Add { .. })).then_some(event.app)
                })
                .collect(),
        )?;
        let mut closed = BTreeSet::new();
        for (sequence, claim) in candidate.observations().enumerate() {
            if cancelled() {
                return Err(StoreIssue::Cancelled.into());
            }
            let event = claim.observation();
            let group = Group {
                app: event.app,
                account: None,
            };
            let before = state.open(group).map(|(value, _)| value.clone());
            let time = context.endpoint(event)?;
            let slot = usize::from(event.source.role == LogRole::Current);
            let generation = candidate.sources()[slot]
                .generation
                .ok_or(StoreIssue::UnhandledObservation)?;
            let prior = late_stop.take();
            if before.is_none()
                && !matches!(event.action, Action::Add { .. })
                && (known.contains(&event.app) || closed.contains(&event.app))
            {
                if closed.contains(&event.app) {
                    return Err(PlanIssue::PossibleLateEvidence);
                }
                let late = if event.action == Action::RemoveFromRunningList {
                    prior
                        .ok_or(PlanIssue::PossibleLateEvidence)?
                        .confirm_remove(store, base, generation, event, &time.endpoint)?
                } else {
                    let stop =
                        self.late_stop_commit(store, base, event, &time.endpoint, run, cancelled)?;
                    *late_stop = Some(LateStop {
                        owner: stop.owner,
                        role: event.source.role,
                        generation,
                        line: event.source.number,
                        end_offset: event.source.bytes.end,
                        local: event.time,
                        utc_micros: time
                            .endpoint
                            .utc_micros
                            .ok_or(PlanIssue::PossibleLateEvidence)?,
                    });
                    stop
                };
                if let Some(id) = late.suggestion_key()?
                    && !store.has_recovery_suggestion(id)?
                {
                    suggestions.insert(id);
                }
                results.apply(&[claim], CollectionChange::Late(Box::new(late)))?;
                continue;
            }
            let target = if let Some(before) = &before {
                owner(base.device(), before)
            } else {
                Owner {
                    device: base.device(),
                    app: group.app,
                    account: group.account,
                    session: session_id(base.device(), group, generation, event)?,
                }
            };
            if before
                .as_ref()
                .is_some_and(|value| value.processes.values().any(Option::is_none))
            {
                self.incomplete.insert(target);
            }
            let instance = match event.action {
                Action::Add { pid } if run.previous_boot.is_none() => {
                    let ordinal = digest(
                        b"observed process",
                        &[
                            &generation.to_be_bytes(),
                            &event.source.bytes.start.to_be_bytes(),
                        ],
                    )?;
                    let ordinal =
                        u64::from_be_bytes(ordinal[..8].try_into().expect("8-byte ordinal"))
                            & (i64::MAX as u64);
                    let known_source = [LogRole::Previous, LogRole::Current]
                        .into_iter()
                        .filter_map(|role| base.cursor().cursor(role))
                        .any(|cursor| cursor.generation == generation);
                    let add = time
                        .endpoint
                        .utc_micros
                        .filter(|_| time.endpoint.reliable());
                    self.bind(target, pid, ordinal, add, known_source)
                }
                Action::StopTracking { pid, .. } => self.watched.iter().copied().find(|bound| {
                    bound.owner == target
                        && bound.identity.pid == pid
                        && before
                            .as_ref()
                            .is_some_and(|value| planning::contains_instance(value, *bound))
                }),
                _ => None,
            };
            if matches!(event.action, Action::Add { .. }) && instance.is_none() {
                self.incomplete.insert(target);
            }
            let samples = self.samples(target, run, cancelled)?;
            let scene = self.scene(
                target,
                &samples,
                run,
                before
                    .as_ref()
                    .and_then(|value| value.end_candidate.as_ref()),
            );
            let continuity = if matches!(event.action, Action::Add { .. }) {
                if complete_logs
                    && before
                        .as_ref()
                        .is_some_and(|open| scene.new_boot(open).is_some())
                {
                    Continuity::Independent
                } else if instance.is_some()
                    && before
                        .as_ref()
                        .is_none_or(|open| open.end_candidate.is_none())
                {
                    Continuity::SameLaunch
                } else {
                    Continuity::Unproven
                }
            } else {
                Continuity::Unproven
            };
            let paired = planning::pair(
                base,
                &mut state,
                PairInput {
                    observation: event,
                    generation,
                    sequence,
                    time,
                    account: group.account,
                    instance,
                    continuity,
                    scene: Some(&scene),
                },
                complete_logs,
            )?;
            let change = if let Some(finalized) = paired.outcome.closed {
                new_originals += 1;
                conflicts += usize::from(finalized.values.completeness == Completeness::Conflict);
                recovered += usize::from(
                    finalized
                        .values
                        .end
                        .as_ref()
                        .is_some_and(|point| point.source == TimeSource::Recovered),
                );
                closed.insert(finalized.group.app);
                let original = original(base.device(), finalized, context.archive_utc)?;
                match (paired.before, paired.after) {
                    (Some(previous), Some(next)) => CollectionChange::Split(Box::new(Split {
                        previous,
                        original,
                        next,
                    })),
                    (Some(previous), None) => CollectionChange::Paired(Box::new(
                        PairedWrite::checked(previous, PairedEnd::Archive(original), event),
                    )),
                    (None, _) => CollectionChange::Original(original),
                }
            } else {
                let next = paired.after.ok_or(StoreIssue::UnhandledObservation)?;
                match paired.before {
                    Some(previous) => CollectionChange::Paired(Box::new(PairedWrite::checked(
                        previous,
                        PairedEnd::Open(next),
                        event,
                    ))),
                    None => CollectionChange::Open(next),
                }
            };
            results.apply(&[claim], change)?;
        }
        if state.has_open_conflict() {
            return Err(PlanIssue::UnrepresentableOpen);
        }
        let mut reviews = Vec::new();
        for input in candidate.sources() {
            append_reviews(base.device(), input, context, &mut reviews)?;
        }
        let review_count = reviews.len();
        Ok(Plan {
            batch: candidate.bind(request, results, reviews)?,
            coverage,
            source,
            new_originals,
            review_count,
            recovered,
            conflicts,
            suggestions: suggestions.len(),
        })
    }

    fn late_stop_commit(
        &mut self,
        store: &mut Store,
        base: &CollectionBase,
        observation: &Observation,
        time: &Endpoint,
        run: &Run<'_>,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Result<LateCommit, PlanIssue> {
        let Action::StopTracking { pid, .. } = observation.action else {
            return Err(PlanIssue::PossibleLateEvidence);
        };
        let logged = time
            .utc_micros
            .ok_or(PlanIssue::PossibleLateEvidence)?
            .div_euclid(1_000_000);
        let matching: Vec<_> = self
            .watched
            .iter()
            .copied()
            .filter(|bound| {
                bound.owner.device == base.device()
                    && bound.owner.app == observation.app
                    && bound.identity.pid == pid
                    && bound.identity.boot == self.boot
            })
            .collect();
        let mut targets = Vec::new();
        for bound in matching {
            let sample = self.samples(bound.owner, run, cancelled)?;
            for read in sample.reads {
                if read.identity == bound.identity
                    && matches!(&read.state,
                        ProcessState::Exited(end) if end.utc_micros.is_some_and(|at| at.div_euclid(1_000_000) == logged)
                    )
                {
                    targets.push((bound, read));
                }
            }
        }
        let [(bound, read)] = targets.as_slice() else {
            return Err(PlanIssue::PossibleLateEvidence);
        };
        let (revision, values) = store.recovery_head(base, bound.owner)?;
        planning::plan_late(
            base,
            observation,
            time,
            Archived {
                owner: bound.owner,
                revision,
                values: &values,
            },
            *bound,
            read,
        )
    }

    fn check_idle(
        &mut self,
        options: &SyncOptions<'_>,
        archive_utc: i64,
        run: &Run<'_>,
        checked: &mut Checked,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> Result<[u8; 16], SyncIssue> {
        if cancelled() {
            return Err(StoreIssue::Cancelled.into());
        }
        let mut store = Store::open_write(options.local_app_data)?;
        let base = store.collection_base()?;
        let device = base.device();
        let active: BTreeSet<_> = base.open().iter().map(|open| owner(device, open)).collect();
        self.retired = self
            .watched
            .iter()
            .map(|bound| bound.owner)
            .filter(|owner| !active.contains(owner))
            .collect();
        self.incomplete.retain(|owner| active.contains(owner));
        let candidate = base
            .scan(
                options.source,
                options.limits,
                options.names,
                &mut *cancelled,
            )
            .map_err(SyncIssue::Collection)?;
        if matches!(
            candidate.coverage(),
            Coverage::Partial | Coverage::Unavailable
        ) {
            checked.committed.coverage = Some(candidate.coverage());
        }
        checked.live.clear();
        checked.pending.clear();
        if checked.committed.more_batches || candidate.observations().next().is_some() {
            checked.committed.more_batches = true;
            for target in active {
                checked.pending.insert(
                    target.session,
                    Pending {
                        basis: Basis::Insufficient,
                        logs: Some(Unavailable::Incomplete),
                        process: None,
                        events: None,
                    },
                );
            }
            return Ok(device);
        }
        let mut updates = Vec::new();
        let mut archived = Vec::new();
        let mut recovered = 0;
        let mut conflicts = 0;
        for open in base.open() {
            let target = owner(device, open);
            let samples = self.samples(target, run, cancelled)?;
            let scene = self.scene(target, &samples, run, open.end_candidate.as_ref());
            let plan = planning::idle(&candidate, &scene)?;
            checked.checked_utc = checked.checked_utc.max(scene.checked_utc);
            if let Some(at) = plan.live {
                checked.live.insert(open.id, at);
            }
            match &plan.change {
                OpenChange::Archive(values) => {
                    recovered += usize::from(values.end.is_some());
                    archived.push(target);
                }
                change => {
                    conflicts += usize::from(matches!(change, OpenChange::Conflict(_)));
                    checked.pending.insert(
                        open.id,
                        Pending {
                            basis: plan.basis,
                            logs: plan.log_gap,
                            process: plan.process_gap.or(samples
                                .bindings
                                .is_empty()
                                .then_some(Unavailable::NotChecked)),
                            events: plan.incident_gap,
                        },
                    );
                }
            }
            updates.push(plan.into_update()?);
        }
        let mut suggestions = Vec::new();
        if matches!(run.trigger, Trigger::Requested | Trigger::ProcessAnomaly)
            && planning::fully_read(&candidate)
        {
            for target in self.retired.clone() {
                if target.device != device {
                    continue;
                }
                let samples = self.samples(target, run, cancelled)?;
                let scene = self.scene(target, &samples, run, None);
                if scene.incidents.is_empty() {
                    continue;
                }
                let (revision, values) = match store.recovery_head(&base, target) {
                    Ok(head) => head,
                    Err(StoreIssue::Conflict) => continue,
                    Err(issue) => return Err(issue.into()),
                };
                if let Some(late) = planning::plan_incident(
                    Archived {
                        owner: target,
                        revision,
                        values: &values,
                    },
                    &scene,
                ) && let Some(id) = late.suggestion_key()?
                    && !store.has_recovery_suggestion(id)?
                {
                    suggestions.push(late);
                }
            }
        }
        let new_suggestions = suggestions.len();
        let request = digest(b"sync idle request", &[&options.request])?;
        let batch = RecoveryCommit::bind_with_suggestions(
            &base,
            updates,
            suggestions,
            request[..16].try_into().expect("16-byte request ID"),
            archive_utc,
        )?;
        let receipt = match store.commit_recovery(&batch, &mut *cancelled) {
            Err(StoreIssue::CommitUncertain) => {
                drop(store);
                store = Store::open_write(options.local_app_data)?;
                match store.resolve_recovery(&batch)? {
                    CollectionResolution::Committed(version) => CollectionReceipt::Applied(version),
                    CollectionResolution::Retry => {
                        store.commit_recovery(&batch, &mut *cancelled)?
                    }
                }
            }
            result => result?,
        };
        checked.committed.conflicts += conflicts;
        match receipt {
            CollectionReceipt::Applied(version) => {
                checked.committed.new_originals += archived.len();
                checked.committed.recovered += recovered;
                checked.committed.suggestions += new_suggestions;
                checked.committed.committed_version = Some(version);
                self.retired.extend(archived);
            }
            CollectionReceipt::Replay(version) | CollectionReceipt::Unchanged(version) => {
                checked.committed.committed_version = Some(version);
            }
        }
        Ok(device)
    }
}
