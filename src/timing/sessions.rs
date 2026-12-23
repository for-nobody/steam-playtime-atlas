use super::clock::{Resolution, Resolved};
use crate::collection::log_events::{Action, AppIdentity, Observation};
use crate::storage::domain::{Completeness, Confidence, EndReason, Endpoint, SessionValues};
use crate::storage::schema::runtime::{MAX_PROCESSES, OpenProcess, OpenSession, OpenState};
use std::collections::{BTreeMap, btree_map::Entry};

pub(crate) type SessionId = [u8; 16];
pub(crate) type AccountId = [u8; 16];

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Group {
    pub(crate) app: AppIdentity,
    pub(crate) account: Option<AccountId>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Continuity {
    Unproven,
    SameLaunch,
    Independent,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct Instance {
    pub(crate) ordinal: u64,
    pub(crate) created_utc: Option<i64>,
}

pub(crate) struct Event<'a> {
    pub(crate) observation: &'a Observation,
    pub(crate) generation: u64,
    pub(crate) sequence: usize,
    pub(crate) opening_id: SessionId,
    pub(crate) account: Option<AccountId>,
    pub(crate) instance: Option<Instance>,
    pub(crate) continuity: Continuity,
    pub(crate) time: Resolved,
    pub(crate) confirmed_alive: Option<Endpoint>,
    pub(crate) defer_remove: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Disposition {
    Applied,
    Replayed,
    AlreadyTracking,
    UnmatchedProcess,
    UnverifiedReuse,
    UncertainHandoff,
    AmbiguousAccount,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PairIssue {
    RestoredConflict,
    SourceConflict,
    InvalidObservation,
    ProcessLimit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Activity {
    Pending,
    Active,
}

pub(crate) struct Closed {
    pub(crate) id: SessionId,
    pub(crate) group: Group,
    pub(crate) values: SessionValues,
    pub(crate) unconfirmed_end: Option<Endpoint>,
}

pub(crate) struct Outcome {
    pub(crate) sequence: usize,
    pub(crate) open: Option<SessionId>,
    pub(crate) closed: Option<Closed>,
    pub(crate) disposition: Disposition,
}

struct Tracked {
    value: OpenSession,
    /// A positive live confirmation belongs to the current observation.
    activity: Activity,
    conflict: bool,
    unverified_process: bool,
}

impl Tracked {
    fn restore(value: OpenSession) -> Self {
        let conflict = value.state == OpenState::NeedsReview && !value.processes.is_empty();
        Self {
            value,
            activity: Activity::Pending,
            conflict,
            unverified_process: conflict,
        }
    }

    fn new(id: SessionId, group: Group) -> Self {
        Self::restore(OpenSession {
            id,
            app: group.app,
            account: group.account,
            state: OpenState::Tracking,
            start: None,
            end_candidate: None,
            last_reliable: None,
            processes: BTreeMap::new(),
        })
    }

    fn close(self, termination: Option<Endpoint>, boundary_conflict: bool) -> Closed {
        let value = self.value;
        let backwards = value
            .start
            .as_ref()
            .and_then(|point| point.utc_micros)
            .zip(termination.as_ref().and_then(|point| point.utc_micros))
            .is_some_and(|(start, end)| start > end);
        let completeness = match (&value.start, &termination) {
            (Some(_), Some(_)) if self.conflict || boundary_conflict || backwards => {
                Completeness::Conflict
            }
            (Some(_), Some(_)) => Completeness::Complete,
            (None, Some(_)) if self.conflict || boundary_conflict => Completeness::Conflict,
            (None, Some(_)) => Completeness::MissingStart,
            (Some(_), None) => Completeness::MissingEnd,
            (None, None) => unreachable!("an empty session cannot be closed"),
        };
        Closed {
            id: value.id,
            group: Group {
                app: value.app,
                account: value.account,
            },
            unconfirmed_end: termination
                .is_none()
                .then_some(value.end_candidate)
                .flatten(),
            values: SessionValues {
                start: value.start,
                end: termination,
                last_reliable: value.last_reliable,
                completeness,
                end_reason: EndReason::Unknown,
                reason_confidence: Confidence::Unknown,
                excluded: false,
            },
        }
    }
}

#[derive(Default)]
pub(crate) struct Sessions {
    active: BTreeMap<Group, Tracked>,
    // Only the current reconciliation batch is retained. Rotation uses the generation,
    // rather than the previous/current filename, as part of the source identity.
    seen: BTreeMap<(u64, u64), Observation>,
}

impl Sessions {
    pub(crate) fn restore(opens: impl IntoIterator<Item = OpenSession>) -> Result<Self, PairIssue> {
        let mut state = Self::default();
        for open in opens {
            let key = Group {
                app: open.app,
                account: open.account,
            };
            if let Entry::Vacant(entry) = state.active.entry(key) {
                entry.insert(Tracked::restore(open));
            } else {
                return Err(PairIssue::RestoredConflict);
            }
        }
        Ok(state)
    }

    pub(crate) fn open(&self, group: Group) -> Option<(&OpenSession, Activity)> {
        self.active
            .get(&group)
            .map(|track| (&track.value, track.activity))
    }

    pub(crate) fn into_open(self) -> impl Iterator<Item = OpenSession> {
        self.active.into_values().map(|track| track.value)
    }

    pub(crate) fn has_open_conflict(&self) -> bool {
        self.active.values().any(|track| track.conflict)
    }

    pub(crate) fn consume(&mut self, event: Event<'_>) -> Result<Outcome, PairIssue> {
        let observation = event.observation;
        if event.generation == 0
            || observation.source.bytes.is_empty()
            || observation.source.number == 0
            || (event.defer_remove
                && (event.confirmed_alive.is_none()
                    || observation.action != Action::RemoveFromRunningList))
            || event
                .time
                .endpoint
                .local
                .is_none_or(|local| local.time != observation.time)
        {
            return Err(PairIssue::InvalidObservation);
        }
        let source = (event.generation, observation.source.bytes.start);
        let mut outcome = Outcome {
            sequence: event.sequence,
            open: None,
            closed: None,
            disposition: Disposition::Applied,
        };
        if let Some(old) = self.seen.get(&source) {
            if old.time != observation.time
                || old.app != observation.app
                || old.action != observation.action
                || old.source.bytes != observation.source.bytes
                || old.source.number != observation.source.number
            {
                return Err(PairIssue::SourceConflict);
            }
            outcome.disposition = Disposition::Replayed;
            return Ok(outcome);
        }
        let group = Group {
            app: observation.app,
            account: event.account,
        };
        if self.ambiguous_account(group, observation.action) {
            outcome.disposition = Disposition::AmbiguousAccount;
            return Ok(outcome);
        }
        let time_conflict = matches!(
            event.time.resolution,
            Resolution::Conflict | Resolution::Nonexistent
        );
        match observation.action {
            Action::Add { pid } => self.add(group, pid, event, time_conflict, &mut outcome)?,
            Action::StopTracking { pid, .. } => {
                self.stop(group, pid, event, time_conflict, &mut outcome)
            }
            Action::RemoveFromRunningList if event.defer_remove => {
                let track = self
                    .active
                    .get_mut(&group)
                    .ok_or(PairIssue::InvalidObservation)?;
                track.value.last_reliable = event.confirmed_alive;
                track.value.end_candidate = None;
                track.activity = Activity::Pending;
            }
            Action::RemoveFromRunningList => self.remove(group, event, time_conflict, &mut outcome),
        }
        if matches!(
            outcome.disposition,
            Disposition::Applied | Disposition::AlreadyTracking
        ) {
            self.seen.insert(source, observation.clone());
        }
        outcome.open = self.active.get(&group).map(|track| track.value.id);
        Ok(outcome)
    }

    fn ambiguous_account(&self, group: Group, action: Action) -> bool {
        if group.account.is_some() || matches!(action, Action::Add { .. }) {
            return false;
        }
        self.active.iter().any(|(key, track)| {
            key.app == group.app
                && key.account.is_some()
                && match action {
                    Action::RemoveFromRunningList => true,
                    Action::StopTracking { pid, .. } => {
                        !self.active.contains_key(&group)
                            || track
                                .value
                                .processes
                                .keys()
                                .any(|process| process.pid == pid)
                    }
                    Action::Add { .. } => false,
                }
        })
    }

    fn add(
        &mut self,
        group: Group,
        pid: u32,
        event: Event<'_>,
        time_conflict: bool,
        outcome: &mut Outcome,
    ) -> Result<(), PairIssue> {
        if matches!(event.continuity, Continuity::Independent)
            && self.active.get(&group).is_some_and(|track| {
                track.value.start.is_some() || track.value.end_candidate.is_some()
            })
        {
            let mut old = self.active.remove(&group).expect("active group");
            let end = if old.value.start.is_none() {
                old.value.end_candidate.take()
            } else {
                None
            };
            outcome.closed = Some(old.close(end, false));
        }
        let track = self
            .active
            .entry(group)
            .or_insert_with(|| Tracked::new(event.opening_id, group));
        let process = OpenProcess {
            pid,
            instance: event
                .instance
                .map_or(event.observation.source.bytes.start, |instance| {
                    instance.ordinal
                }),
        };
        let created = event.instance.and_then(|instance| instance.created_utc);
        if event.instance.is_some() && track.value.processes.get(&process) == Some(&created) {
            if let Some(alive) = event.confirmed_alive {
                track.value.last_reliable = Some(alive);
                track.activity = Activity::Active;
            }
            outcome.disposition = Disposition::AlreadyTracking;
            return Ok(());
        }
        if track.value.processes.keys().any(|active| active.pid == pid) {
            outcome.disposition = Disposition::UnverifiedReuse;
            track.conflict = true;
            track.unverified_process = true;
            track.value.state = OpenState::NeedsReview;
            return Ok(());
        }
        if track.value.end_candidate.is_some() && event.continuity != Continuity::SameLaunch {
            outcome.disposition = Disposition::UncertainHandoff;
            return Ok(());
        }
        if track.value.processes.len() >= usize::from(MAX_PROCESSES) {
            return Err(PairIssue::ProcessLimit);
        }
        if track.value.start.is_none() && track.value.end_candidate.is_none() {
            track.value.start = Some(event.time.endpoint.clone());
        }
        track.value.end_candidate = None;
        track.value.processes.insert(process, created);
        track.conflict |= time_conflict;
        if let Some(alive) = event.confirmed_alive {
            track.value.last_reliable = Some(alive);
            track.activity = Activity::Active;
        }
        track.value.state = if track.conflict {
            OpenState::NeedsReview
        } else {
            OpenState::Tracking
        };
        Ok(())
    }

    fn stop(
        &mut self,
        group: Group,
        pid: u32,
        event: Event<'_>,
        time_conflict: bool,
        outcome: &mut Outcome,
    ) {
        let track = self
            .active
            .entry(group)
            .or_insert_with(|| Tracked::new(event.opening_id, group));
        if track.value.processes.is_empty() {
            // Several orphan Stops can belong to one exit sequence, until an explicit Remove.
            if track.value.start.is_some() {
                outcome.disposition = Disposition::UnmatchedProcess;
                return;
            }
        } else {
            let mut matches = track.value.processes.iter().filter(|(process, created)| {
                process.pid == pid
                    && event.instance.is_none_or(|id| {
                        id.ordinal == process.instance
                            && id.created_utc.is_none_or(|time| **created == Some(time))
                    })
            });
            let Some(matched) = matches.next().map(|(process, _)| *process) else {
                outcome.disposition = Disposition::UnmatchedProcess;
                return;
            };
            if matches.next().is_some() || (track.unverified_process && event.instance.is_none()) {
                outcome.disposition = Disposition::UnmatchedProcess;
                return;
            }
            track.value.processes.remove(&matched);
        }
        track.activity = Activity::Pending;
        track.conflict |= time_conflict;
        if track.value.processes.is_empty() {
            track.value.end_candidate = Some(event.time.endpoint);
            track.value.state = OpenState::NeedsReview;
        }
    }

    fn remove(
        &mut self,
        group: Group,
        event: Event<'_>,
        time_conflict: bool,
        outcome: &mut Outcome,
    ) {
        let mut track = self
            .active
            .remove(&group)
            .unwrap_or_else(|| Tracked::new(event.opening_id, group));
        let end = track
            .value
            .end_candidate
            .take()
            .unwrap_or(event.time.endpoint);
        outcome.closed = Some(track.close(Some(end), time_conflict));
    }
}
