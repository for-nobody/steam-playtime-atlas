use crate::storage::domain::{
    Completeness, Confidence, EndReason, Endpoint, MICROS_PER_SECOND, Precision, SessionValues,
    TimeSource,
};
use crate::timing::clock::utc_in_range;
use crate::timing::snapshot::{Span, TimeValue, classify_values, reliable};
use std::collections::BTreeSet;

pub(crate) const RULE_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct BootId(pub(crate) u64);

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct ProcessIdentity {
    pub(crate) boot: BootId,
    pub(crate) pid: u32,
    pub(crate) ordinal: u64,
    pub(crate) created_utc: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Unavailable {
    NotChecked,
    AccessDenied,
    Gone,
    IdentityMismatch,
    Incomplete,
}

pub(crate) enum ProcessState {
    Alive(Endpoint),
    Exited(Endpoint),
    Unavailable(Unavailable),
}

pub(crate) struct ProcessRead {
    pub(crate) identity: ProcessIdentity,
    pub(crate) read_utc: i64,
    pub(crate) state: ProcessState,
}

#[derive(Clone, Copy)]
pub(crate) struct LogEnd<'a> {
    pub(crate) point: &'a Endpoint,
    /// The end record is known to describe this instance's exit, possibly after a delay.
    pub(crate) same_exit: Option<ProcessIdentity>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum IncidentKind {
    ApplicationError,
    ErrorReport,
    UncleanBoot,
    UnexpectedShutdown,
    ShutdownRequested,
    ShutdownStarted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Association {
    Process(ProcessIdentity),
    Boot(BootId),
    Unrelated,
}

#[derive(Clone, Copy)]
pub(crate) struct Incident {
    pub(crate) kind: IncidentKind,
    pub(crate) association: Association,
    pub(crate) occurred_utc: Option<i64>,
    pub(crate) recorded_utc: i64,
    pub(crate) read_utc: i64,
    pub(crate) recorded_boot: BootId,
}

#[derive(Clone, Copy)]
pub(crate) struct Facts<'a> {
    pub(crate) values: &'a SessionValues,
    pub(crate) revision: Option<i64>,
    pub(crate) boot: BootId,
    pub(crate) checked_utc: i64,
    pub(crate) log_end: Option<LogEnd<'a>>,
    pub(crate) pending_end: Option<&'a Endpoint>,
    pub(crate) log_gap: Option<Unavailable>,
    pub(crate) process_reads: &'a [ProcessRead],
    pub(crate) instances: &'a [ProcessIdentity],
    pub(crate) primary: Option<ProcessIdentity>,
    /// The caller has accounted for all associated instances, pending handoffs and unread lines.
    pub(crate) complete_roster: bool,
    pub(crate) interrupted_tracker: bool,
    pub(crate) independent_launch: bool,
    pub(crate) next_boot: Option<BootId>,
    pub(crate) incidents: &'a [Incident],
    pub(crate) incident_gap: Option<Unavailable>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Disposition {
    Pending,
    Active,
    Archive,
    Conflict,
    Unchanged,
    Suggest { basis_revision: i64 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Basis {
    Insufficient,
    VerifiedAlive,
    SteamEnd,
    AllProcessesExited,
    IndependentBoundary,
    Contradictory,
}

pub(crate) struct Decision {
    pub(crate) disposition: Disposition,
    pub(crate) basis: Basis,
    /// For a suggestion this is the proposed value. The archived head remains effective.
    pub(crate) values: SessionValues,
    pub(crate) candidate_end: Option<Endpoint>,
    pub(crate) conflicting_alive: Option<Endpoint>,
    pub(crate) provisional: Option<Span>,
    pub(crate) log_gap: Option<Unavailable>,
    pub(crate) process_gap: Option<Unavailable>,
    pub(crate) incident_gap: Option<Unavailable>,
    pub(crate) formal: Option<Span>,
}

fn formal(values: &SessionValues) -> Option<Span> {
    match classify_values(values) {
        TimeValue::Formal(span) if !values.excluded => Some(span),
        _ => None,
    }
}

struct ProcessEvidence<'a> {
    last_alive: Option<&'a Endpoint>,
    current_alive: Option<&'a Endpoint>,
    last_exit: Option<(ProcessIdentity, &'a Endpoint)>,
    conflict: bool,
    gap: Option<Unavailable>,
}

fn precision_width(point: &Endpoint) -> i64 {
    match point.precision {
        Precision::Second => MICROS_PER_SECOND,
        Precision::Millisecond => 1000,
        Precision::Microsecond => 1,
    }
}

fn instant(point: &Endpoint) -> Option<i64> {
    point
        .utc_micros
        .filter(|&utc| reliable(point) && utc_in_range(utc) && utc % precision_width(point) == 0)
}

fn after(later: &Endpoint, earlier: &Endpoint) -> bool {
    instant(later)
        .zip(instant(earlier))
        .is_some_and(|(later, utc)| later >= utc + precision_width(earlier))
}

fn latest<'a>(first: Option<&'a Endpoint>, second: Option<&'a Endpoint>) -> Option<&'a Endpoint> {
    first
        .into_iter()
        .chain(second)
        .max_by_key(|point| instant(point))
}

fn process_evidence<'a>(facts: &'a Facts<'a>) -> ProcessEvidence<'a> {
    let mut evidence = ProcessEvidence {
        last_alive: None,
        current_alive: None,
        last_exit: None,
        conflict: false,
        gap: None,
    };
    let mut all_exited = facts.complete_roster && !facts.instances.is_empty();
    for &identity in facts.instances {
        let mut alive = None;
        let mut current = None;
        let mut exit: Option<&Endpoint> = None;
        for sample in facts.process_reads {
            if sample.identity != identity || identity.boot != facts.boot {
                continue;
            }
            let (point, exited) = match &sample.state {
                ProcessState::Alive(point) => (point, false),
                ProcessState::Exited(point) => (point, true),
                ProcessState::Unavailable(reason) => {
                    evidence.gap = Some(*reason);
                    continue;
                }
            };
            if !instant(point).is_some_and(|at| {
                utc_in_range(identity.created_utc)
                    && utc_in_range(sample.read_utc)
                    && identity.created_utc <= at
                    && at <= sample.read_utc
                    && sample.read_utc <= facts.checked_utc
            }) {
                evidence.gap = Some(Unavailable::Incomplete);
                continue;
            }
            if exited {
                evidence.conflict |= exit.is_some_and(|old| after(old, point) || after(point, old));
                exit = latest(exit, Some(point));
            } else {
                alive = latest(alive, Some(point));
                if sample.read_utc == facts.checked_utc && facts.next_boot.is_none() {
                    current = latest(current, Some(point));
                }
            }
        }
        evidence.last_alive = latest(evidence.last_alive, alive);
        if let Some(point) = exit {
            evidence.conflict |= alive.is_some_and(|seen| after(seen, point));
            if evidence
                .last_exit
                .is_none_or(|(_, old)| instant(point) > instant(old))
            {
                evidence.last_exit = Some((identity, point));
            }
        } else {
            all_exited = false;
            evidence.current_alive = latest(evidence.current_alive, current);
        }
    }
    if !all_exited {
        evidence.last_exit = None;
        if evidence.gap.is_none() && !facts.instances.is_empty() {
            evidence.gap = Some(Unavailable::Incomplete);
        }
    }
    evidence
}

fn utc_only(utc: i64, source: TimeSource) -> Endpoint {
    Endpoint {
        local: None,
        utc_micros: Some(utc),
        offset_minutes: None,
        zone: None,
        daylight: None,
        precision: Precision::Microsecond,
        source,
    }
}

fn cause(facts: &Facts<'_>, values: &SessionValues) -> (EndReason, Confidence, Option<Endpoint>) {
    let mut unexpected = false;
    let mut shutdown = false;
    let mut candidates = BTreeSet::new();
    let start = values.start.as_ref().and_then(instant);
    let lower = values.last_reliable.as_ref().and_then(instant).or(start);
    let crossed_boot = facts.next_boot.is_some_and(|boot| boot != facts.boot);
    for incident in facts.incidents {
        if !utc_in_range(incident.recorded_utc)
            || incident.recorded_utc > incident.read_utc
            || incident.read_utc > facts.checked_utc
        {
            continue;
        }
        match (incident.kind, incident.association) {
            (IncidentKind::ApplicationError, Association::Process(process))
                if Some(process) == facts.primary
                    && process.boot == facts.boot
                    && incident.recorded_boot == facts.boot
                    && facts.instances.contains(&process)
                    && incident.recorded_utc >= process.created_utc
                    && start.is_none_or(|start| start <= incident.recorded_utc)
                    && incident.occurred_utc.is_none_or(|at| {
                        at >= process.created_utc
                            && start.is_none_or(|start| start <= at)
                            && at <= incident.recorded_utc
                            && values.end.as_ref().and_then(instant).is_none_or(|end| {
                                at < end + values.end.as_ref().map_or(1, precision_width)
                            })
                    }) =>
            {
                return (EndReason::ProcessCrash, Confidence::Confirmed, None);
            }
            (kind, Association::Boot(boot))
                if boot == facts.boot
                    && crossed_boot
                    && values.completeness == Completeness::MissingEnd =>
            {
                match kind {
                    IncidentKind::UncleanBoot | IncidentKind::UnexpectedShutdown
                        if Some(incident.recorded_boot) == facts.next_boot =>
                    {
                        unexpected = true;
                        if kind == IncidentKind::UnexpectedShutdown
                            && let Some(at) = incident.occurred_utc.filter(|&at| {
                                utc_in_range(at)
                                    && lower.is_some_and(|lower| lower <= at)
                                    && at < incident.recorded_utc
                            })
                        {
                            candidates.insert(at);
                        }
                    }
                    IncidentKind::ShutdownStarted if incident.recorded_boot == facts.boot => {
                        shutdown = true;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    let candidate = if candidates.len() == 1 {
        candidates
            .first()
            .map(|&at| utc_only(at, TimeSource::Estimated))
    } else {
        None
    };
    match (unexpected, shutdown) {
        (true, false) => (
            EndReason::SystemInterrupted,
            Confidence::Suspected,
            candidate,
        ),
        (false, true) => (EndReason::SystemShutdown, Confidence::Suspected, None),
        (false, false)
            if values.completeness == Completeness::MissingEnd
                && facts.interrupted_tracker
                && facts.independent_launch
                && !crossed_boot =>
        {
            (EndReason::SteamInterrupted, Confidence::Suspected, None)
        }
        _ => (EndReason::Unknown, Confidence::Unknown, None),
    }
}

pub(crate) fn decide(facts: &Facts<'_>) -> Decision {
    let processes = process_evidence(facts);
    let mut values = facts.values.clone();
    let prior_alive = values.last_reliable.as_ref();
    let live_limit = latest(prior_alive, processes.last_alive).cloned();
    values.last_reliable = live_limit;
    let mut disposition = Disposition::Pending;
    let mut basis = Basis::Insufficient;
    let log_end = facts.log_end.filter(|log| {
        !(facts.interrupted_tracker
            && processes
                .last_alive
                .is_some_and(|alive| after(alive, log.point)))
    });
    let mut end = log_end.map(|log| log.point.clone());
    let mut conflict = processes.conflict;
    if let Some((identity, process_end)) = processes.last_exit {
        let use_process = match log_end {
            None => true,
            Some(log) if log.same_exit == Some(identity) && !after(process_end, log.point) => {
                after(log.point, process_end)
            }
            Some(log) => {
                conflict |= after(process_end, log.point) || after(log.point, process_end);
                false
            }
        };
        if use_process && facts.log_gap.is_none() {
            let mut recovered = process_end.clone();
            recovered.source = TimeSource::Recovered;
            end = Some(recovered);
            basis = Basis::AllProcessesExited;
        }
    }
    let conflicting_alive = values
        .last_reliable
        .as_ref()
        .filter(|alive| end.as_ref().is_some_and(|point| after(alive, point)))
        .cloned();
    conflict |= conflicting_alive.is_some()
        || values
            .start
            .as_ref()
            .and_then(instant)
            .zip(end.as_ref().and_then(instant))
            .is_some_and(|(start, end)| start > end);
    if conflict {
        disposition = Disposition::Conflict;
        basis = Basis::Contradictory;
        values.completeness = Completeness::Conflict;
        values.end = end;
    } else if let Some(point) = end {
        if values.start.is_some() || facts.log_gap.is_none() {
            values.end = Some(point);
            values.completeness = if values.start.is_some() {
                Completeness::Complete
            } else {
                Completeness::MissingStart
            };
            disposition = Disposition::Archive;
            if basis == Basis::Insufficient {
                basis = Basis::SteamEnd;
            }
        }
    } else if values.start.is_some()
        && (facts.independent_launch || facts.next_boot.is_some_and(|boot| boot != facts.boot))
    {
        values.end = None;
        values.completeness = Completeness::MissingEnd;
        disposition = Disposition::Archive;
        basis = Basis::IndependentBoundary;
    } else if processes.current_alive.is_some() {
        disposition = Disposition::Active;
        basis = Basis::VerifiedAlive;
    }
    let provisional = (facts.revision.is_none() && disposition == Disposition::Active)
        .then(|| {
            Span::new(
                instant(values.start.as_ref()?)?,
                instant(processes.current_alive?)?,
            )
        })
        .flatten();
    let (reason, confidence, incident_candidate) = cause(facts, &values);
    if let Some(revision) = facts.revision {
        let mut suggestion = facts.values.clone();
        if disposition == Disposition::Archive && values.end.is_some() {
            suggestion.end = values.end;
            suggestion.completeness = values.completeness;
        }
        if reason != EndReason::Unknown {
            suggestion.end_reason = reason;
            suggestion.reason_confidence = confidence;
        }
        disposition = if conflict {
            Disposition::Conflict
        } else if suggestion == *facts.values {
            Disposition::Unchanged
        } else {
            Disposition::Suggest {
                basis_revision: revision,
            }
        };
        values = suggestion;
    } else {
        values.end_reason = reason;
        values.reason_confidence = confidence;
    }
    let formal = if facts.revision.is_some() {
        formal(facts.values)
    } else if disposition == Disposition::Archive {
        formal(&values)
    } else {
        None
    };
    let candidate_end = incident_candidate.or_else(|| {
        if values.end.is_none() {
            facts.pending_end.cloned()
        } else {
            None
        }
    });
    Decision {
        disposition,
        basis,
        values,
        candidate_end,
        conflicting_alive,
        provisional,
        log_gap: facts.log_gap,
        process_gap: processes.gap,
        incident_gap: facts.incident_gap,
        formal,
    }
}
