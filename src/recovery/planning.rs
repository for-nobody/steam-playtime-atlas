use super::events::BootAnchor;
use super::process::{Bound, Owner};
use super::rules::{
    Association, Basis, BootId, Decision, Disposition, Facts, Incident, IncidentKind, LogEnd,
    ProcessIdentity, ProcessRead, ProcessState, Unavailable, decide,
};
use crate::collection::dual_logs::ReadStatus;
use crate::collection::log_events::{Action, Observation};
use crate::collection::pipeline::Coverage;
use crate::storage::domain::{
    Completeness, Confidence, EndReason, Endpoint, SessionValues, TimeSource,
};
pub(crate) use crate::storage::schema::runtime::recovery::OpenChange;
use crate::storage::schema::runtime::recovery::{CheckedUpdate, LateCommit};
use crate::storage::schema::runtime::writer::{CollectionBase, CollectionCandidate};
use crate::storage::schema::runtime::{OpenProcess, OpenSession, OpenState};
use crate::timing::clock::{Resolved, utc_in_range};
use crate::timing::commit::{PlanIssue, session_id};
use crate::timing::sessions::{
    AccountId, Continuity, Disposition as PairDisposition, Event, Group, Instance, Outcome,
    Sessions,
};
use std::collections::BTreeSet;

pub(crate) struct Scene<'a> {
    pub(crate) owner: Owner,
    pub(crate) boot: BootId,
    pub(crate) checked_utc: i64,
    pub(crate) following_boot: Option<BootAnchor>,
    pub(crate) bindings: &'a [Bound],
    pub(crate) reads: &'a [ProcessRead],
    pub(crate) roster_known: bool,
    pub(crate) primary: Option<ProcessIdentity>,
    pub(crate) tracker_interrupted: bool,
    pub(crate) incidents: &'a [Incident],
    pub(crate) incident_gap: Option<Unavailable>,
    pub(crate) observed_stop: Option<(ProcessIdentity, &'a Endpoint)>,
}

impl Scene<'_> {
    fn checked(&self, owner: Owner) -> bool {
        self.owner == owner && self.boot != BootId(0) && utc_in_range(self.checked_utc)
    }

    pub(crate) fn new_boot(&self, open: &OpenSession) -> Option<BootId> {
        self.following_boot
            .filter(|boot| {
                boot.id != BootId(0)
                    && boot.id != self.boot
                    && boot.recorded_utc <= self.checked_utc
                    && {
                        let mut points = [open.start.as_ref(), open.last_reliable.as_ref()]
                            .into_iter()
                            .flatten()
                            .filter(|point| point.reliable())
                            .filter_map(|point| point.utc_micros);
                        points.next().is_some_and(|at| at < boot.recorded_utc)
                            && points.all(|at| at < boot.recorded_utc)
                    }
            })
            .map(|boot| boot.id)
    }

    fn identities(&self) -> Result<Vec<ProcessIdentity>, PlanIssue> {
        let mut unique = BTreeSet::new();
        for binding in self.bindings {
            if binding.owner != self.owner
                || binding.identity.boot != self.boot
                || binding.creation.utc() != Ok(binding.identity.created_utc)
                || !unique.insert(binding.identity)
            {
                return Err(PlanIssue::UnrepresentableOpen);
            }
        }
        Ok(unique.into_iter().collect())
    }
}

pub(crate) struct PairInput<'a> {
    pub(crate) observation: &'a Observation,
    pub(crate) generation: u64,
    pub(crate) sequence: usize,
    pub(crate) time: Resolved,
    pub(crate) account: Option<AccountId>,
    pub(crate) instance: Option<Bound>,
    pub(crate) continuity: Continuity,
    pub(crate) scene: Option<&'a Scene<'a>>,
}

pub(crate) struct Paired {
    pub(crate) before: Option<OpenSession>,
    pub(crate) after: Option<OpenSession>,
    pub(crate) outcome: Outcome,
    pub(crate) deferred: bool,
}

pub(crate) fn owner(device: [u8; 16], value: &OpenSession) -> Owner {
    Owner {
        device,
        session: value.id,
        app: value.app,
        account: value.account,
    }
}

fn open_values(value: &OpenSession) -> SessionValues {
    SessionValues {
        start: value.start.clone(),
        end: None,
        last_reliable: value.last_reliable.clone(),
        completeness: if value.start.is_some() {
            Completeness::MissingEnd
        } else {
            Completeness::MissingStart
        },
        end_reason: EndReason::Unknown,
        reason_confidence: Confidence::Unknown,
        excluded: false,
    }
}

pub(crate) fn fully_read(candidate: &CollectionCandidate<'_>) -> bool {
    candidate.coverage() == Coverage::Complete
        && candidate.sources().iter().all(|source| {
            source.review.is_none()
                && !source.coverage_unknown
                && matches!(
                    source.batch.status,
                    ReadStatus::Complete | ReadStatus::Empty
                )
        })
}

fn evaluate(
    value: &OpenSession,
    scene: &Scene<'_>,
    complete_logs: bool,
    end: Option<LogEnd<'_>>,
    independent_launch: bool,
) -> Result<Decision, PlanIssue> {
    let identities = scene.identities()?;
    let next_boot = complete_logs.then(|| scene.new_boot(value)).flatten();
    let complete_roster = complete_logs
        && scene.roster_known
        && !identities.is_empty()
        && (value.state == OpenState::Tracking || value.processes.is_empty())
        && value.processes.values().all(Option::is_some)
        && value.processes.iter().all(|(process, created)| {
            identities.iter().any(|identity| {
                identity.pid == process.pid
                    && identity.ordinal == process.instance
                    && Some(identity.created_utc) == *created
            })
        });
    let values = open_values(value);
    Ok(decide(&Facts {
        values: &values,
        revision: None,
        boot: scene.boot,
        checked_utc: scene.checked_utc,
        log_end: end,
        pending_end: value.end_candidate.as_ref(),
        log_gap: (!complete_logs).then_some(Unavailable::Incomplete),
        process_reads: scene.reads,
        instances: &identities,
        primary: scene.primary,
        complete_roster,
        interrupted_tracker: scene.tracker_interrupted,
        independent_launch,
        next_boot,
        incidents: scene.incidents,
        incident_gap: scene.incident_gap,
    }))
}

/// Plans in source order using the same group and identity rules as the original matcher.
pub(crate) fn pair(
    base: &CollectionBase,
    state: &mut Sessions,
    input: PairInput<'_>,
    complete_logs: bool,
) -> Result<Paired, PlanIssue> {
    let observation = input.observation;
    let group = Group {
        app: observation.app,
        account: input.account,
    };
    let before = state.open(group).map(|(value, _)| value.clone());
    let opening = session_id(base.device(), group, input.generation, observation)?;
    let continuing = before
        .as_ref()
        .filter(|_| input.continuity != Continuity::Independent);
    let target = continuing.map_or(
        Owner {
            device: base.device(),
            session: opening,
            app: group.app,
            account: group.account,
        },
        |value| owner(base.device(), value),
    );
    let mut instance = None;
    let mut confirmed_alive = None;
    if input.continuity == Continuity::Independent
        && before.as_ref().is_some_and(|value| {
            !input.scene.is_some_and(|scene| {
                scene.checked(owner(base.device(), value))
                    && (scene.tracker_interrupted || scene.new_boot(value).is_some())
            })
        })
    {
        return Err(PlanIssue::UnrepresentableOpen);
    }
    if input.continuity == Continuity::SameLaunch && input.instance.is_none() {
        return Err(PlanIssue::UnrepresentableOpen);
    }
    if let Some(bound) = input.instance {
        let pid = match observation.action {
            Action::Add { pid } | Action::StopTracking { pid, .. } => pid,
            Action::RemoveFromRunningList => return Err(PlanIssue::UnrepresentableOpen),
        };
        let scene = input
            .scene
            .filter(|scene| scene.checked(target))
            .ok_or(PlanIssue::UnrepresentableOpen)?;
        if bound.identity.pid != pid
            || !scene.bindings.contains(&bound)
            || !scene.identities()?.contains(&bound.identity)
        {
            return Err(PlanIssue::UnrepresentableOpen);
        }
        instance = Some(Instance {
            ordinal: bound.identity.ordinal,
            created_utc: Some(bound.identity.created_utc),
        });
        if matches!(observation.action, Action::Add { .. }) {
            confirmed_alive = scene.reads.iter().find_map(|read| {
                if read.identity != bound.identity || read.read_utc != scene.checked_utc {
                    return None;
                }
                let ProcessState::Alive(point) = &read.state else {
                    return None;
                };
                point
                    .utc_micros
                    .filter(|&at| {
                        crate::timing::snapshot::reliable(point)
                            && utc_in_range(at)
                            && bound.identity.created_utc <= at
                            && at <= read.read_utc
                    })
                    .map(|_| point.clone())
            });
        }
    }
    let recovery = match (before.as_ref(), input.scene) {
        (Some(value), Some(scene)) if scene.checked(owner(base.device(), value)) => {
            match observation.action {
                Action::RemoveFromRunningList => {
                    let point = value.end_candidate.as_ref().unwrap_or(&input.time.endpoint);
                    let same_exit = scene
                        .observed_stop
                        .filter(|(identity, ended)| {
                            value.end_candidate.as_ref() == Some(*ended)
                                && scene
                                    .bindings
                                    .iter()
                                    .any(|bound| bound.identity == *identity)
                        })
                        .map(|(identity, _)| identity);
                    Some(evaluate(
                        value,
                        scene,
                        complete_logs,
                        Some(LogEnd { point, same_exit }),
                        false,
                    )?)
                }
                Action::Add { .. } if input.continuity == Continuity::Independent => {
                    Some(evaluate(value, scene, complete_logs, None, true)?)
                }
                _ => None,
            }
        }
        _ => None,
    };
    let deferred = matches!(observation.action, Action::RemoveFromRunningList)
        && recovery.as_ref().is_some_and(|decision| {
            matches!(
                decision.disposition,
                Disposition::Pending | Disposition::Active
            ) && decision.values.last_reliable.is_some()
        });
    if deferred {
        confirmed_alive = recovery
            .as_ref()
            .and_then(|decision| decision.values.last_reliable.clone());
    }
    let mut outcome = state
        .consume(Event {
            observation,
            generation: input.generation,
            sequence: input.sequence,
            opening_id: opening,
            account: input.account,
            instance,
            continuity: input.continuity,
            time: input.time,
            confirmed_alive,
            defer_remove: deferred,
        })
        .map_err(PlanIssue::Pair)?;
    if !matches!(
        outcome.disposition,
        PairDisposition::Applied | PairDisposition::AlreadyTracking
    ) {
        return Err(PlanIssue::Unhandled(outcome.disposition));
    }
    if let (Some(closed), Some(recovery)) = (&mut outcome.closed, recovery)
        && matches!(
            recovery.disposition,
            Disposition::Archive | Disposition::Conflict
        )
    {
        let previous_conflict = closed.values.completeness == Completeness::Conflict;
        closed.values = recovery.values;
        if previous_conflict {
            closed.values.completeness = Completeness::Conflict;
        }
        closed.unconfirmed_end = recovery.candidate_end;
    }
    let after = state.open(group).map(|(value, _)| value.clone());
    Ok(Paired {
        before,
        after,
        outcome,
        deferred,
    })
}

pub(crate) struct Idle<'a> {
    pub(crate) base: &'a CollectionBase,
    pub(crate) before: OpenSession,
    pub(crate) change: OpenChange,
    pub(crate) basis: Basis,
    pub(crate) live: Option<i64>,
    pub(crate) log_gap: Option<Unavailable>,
    pub(crate) process_gap: Option<Unavailable>,
    pub(crate) incident_gap: Option<Unavailable>,
    verified: OpenChange,
}

impl Idle<'_> {
    pub(crate) fn was_verified(&self) -> bool {
        self.change == self.verified
    }
}

impl<'a> Idle<'a> {
    pub(crate) fn into_update(
        self,
    ) -> Result<CheckedUpdate<'a>, crate::storage::schema::StoreIssue> {
        if !self.was_verified() {
            return Err(crate::storage::schema::StoreIssue::Conflict);
        }
        Ok(CheckedUpdate::checked(self.base, self.before, self.change))
    }
}

pub(crate) fn idle<'a>(
    candidate: &CollectionCandidate<'a>,
    scene: &Scene<'_>,
) -> Result<Idle<'a>, PlanIssue> {
    let base = candidate.base();
    if candidate.observations().next().is_some() {
        return Err(PlanIssue::UnrepresentableOpen);
    }
    let current = base
        .open()
        .iter()
        .find(|value| scene.checked(owner(base.device(), value)))
        .ok_or(PlanIssue::UnrepresentableOpen)?;
    let decision = evaluate(current, scene, fully_read(candidate), None, false)?;
    let live = decision.provisional.map(|span| span.end);
    let change = match decision.disposition {
        Disposition::Archive => OpenChange::Archive(decision.values),
        Disposition::Conflict => OpenChange::Conflict(decision.values),
        _ if decision.values.last_reliable != current.last_reliable => {
            let mut next = current.clone();
            next.last_reliable = decision.values.last_reliable;
            OpenChange::Update(next)
        }
        _ => OpenChange::Keep,
    };
    Ok(Idle {
        base,
        before: current.clone(),
        verified: change.clone(),
        change,
        basis: decision.basis,
        live,
        log_gap: decision.log_gap,
        process_gap: decision.process_gap,
        incident_gap: decision.incident_gap,
    })
}

pub(crate) struct Archived<'a> {
    pub(crate) owner: Owner,
    pub(crate) revision: i64,
    pub(crate) values: &'a SessionValues,
}

pub(crate) enum Late {
    ConfirmedDuplicate,
    Suggest {
        basis_revision: i64,
        candidate: Box<SessionValues>,
    },
}

pub(crate) fn plan_incident(archived: Archived<'_>, scene: &Scene<'_>) -> Option<LateCommit> {
    let [binding] = scene.bindings else {
        return None;
    };
    let end = archived
        .values
        .end
        .as_ref()
        .filter(|point| point.reliable())?
        .utc_micros?;
    if !scene.checked(archived.owner)
        || binding.owner != archived.owner
        || archived.values.completeness != Completeness::Complete
        || archived.values.reason_confidence == Confidence::Confirmed
        || !scene.reads.iter().any(|read| {
            read.identity == binding.identity
                && matches!(&read.state, ProcessState::Exited(point) if point.utc_micros
                    .is_some_and(|at| at.div_euclid(1_000_000) == end.div_euclid(1_000_000)))
        })
        || !scene.incidents.iter().any(|event| {
            event.kind == IncidentKind::ApplicationError
                && event.association == Association::Process(binding.identity)
                && event.recorded_boot == binding.identity.boot
                && (end - 1_000_000..end + 60_000_000).contains(&event.recorded_utc)
                && event.recorded_utc <= event.read_utc
                && event.read_utc <= scene.checked_utc
        })
    {
        return None;
    }
    Some(LateCommit::confirmed_crash(
        archived.owner,
        archived.revision,
        archived.values.clone(),
        super::rules::RULE_VERSION,
    ))
}

pub(crate) fn plan_late(
    base: &CollectionBase,
    observation: &Observation,
    time: &Endpoint,
    target: Archived<'_>,
    bound: Bound,
    read: &ProcessRead,
) -> Result<LateCommit, PlanIssue> {
    let owner = target.owner;
    let basis_revision = target.revision;
    let before = target.values.clone();
    let proposal = match late(base, observation, time, &[target], Some((bound, read)))? {
        Late::ConfirmedDuplicate => None,
        Late::Suggest { candidate, .. } => Some(candidate),
    };
    Ok(LateCommit::checked(
        owner,
        basis_revision,
        before,
        proposal,
        super::rules::RULE_VERSION,
        observation,
    ))
}

pub(crate) fn late(
    base: &CollectionBase,
    observation: &Observation,
    time: &Endpoint,
    matches: &[Archived<'_>],
    proof: Option<(Bound, &ProcessRead)>,
) -> Result<Late, PlanIssue> {
    let unresolved = PlanIssue::PossibleLateEvidence;
    let (bound, read) = proof.ok_or(unresolved)?;
    let Action::StopTracking { pid, .. } = observation.action else {
        return Err(unresolved);
    };
    let ProcessState::Exited(exit) = &read.state else {
        return Err(unresolved);
    };
    let logged = time.utc_micros.ok_or(unresolved)?;
    let exact = exit.utc_micros.ok_or(unresolved)?;
    let mut targets = matches.iter().filter(|item| item.owner == bound.owner);
    let target = targets.next().ok_or(unresolved)?;
    if targets.next().is_some()
        || bound.owner.device != base.device()
        || bound.owner.app != observation.app
        || bound.identity.pid != pid
        || bound.identity != read.identity
        || bound.creation.utc() != Ok(bound.identity.created_utc)
        || exact < bound.identity.created_utc
        || !utc_in_range(exact)
        || exact > read.read_utc
        || !crate::timing::snapshot::reliable(exit)
        || !crate::timing::snapshot::reliable(time)
        || exact.div_euclid(1_000_000) != logged.div_euclid(1_000_000)
        || target.revision < 0
        || !target
            .values
            .start
            .as_ref()
            .and_then(|start| start.utc_micros)
            .is_some_and(|start| start <= exact)
    {
        return Err(unresolved);
    }
    if target.values.end.as_ref().and_then(|end| end.utc_micros) == Some(exact) {
        return Ok(Late::ConfirmedDuplicate);
    }
    let mut candidate = target.values.clone();
    let mut recovered = exit.clone();
    recovered.source = TimeSource::Recovered;
    candidate.end = Some(recovered);
    candidate.completeness = Completeness::Complete;
    Ok(Late::Suggest {
        basis_revision: target.revision,
        candidate: Box::new(candidate),
    })
}

pub(crate) fn contains_instance(open: &OpenSession, binding: Bound) -> bool {
    open.processes.get(&OpenProcess {
        pid: binding.identity.pid,
        instance: binding.identity.ordinal,
    }) == Some(&Some(binding.identity.created_utc))
}
