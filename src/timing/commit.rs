use super::clock::{ClockIssue, Evidence, Resolved, RuleProvider, resolve};
use super::sessions::{
    Closed, Continuity, Disposition, Event, Group, PairIssue, SessionId, Sessions,
};
use crate::collection::dual_logs::ReadStatus;
use crate::collection::incremental::{ReconciledSource, Sha256};
use crate::collection::log_events::{
    Action, AppIdentity, LineClassification, LogRole, Observation,
};
use crate::collection::pipeline::Coverage;
use crate::storage::domain::{LocalClock, OriginalSession, Precision, encode_app};
use crate::storage::schema::history::RequestId;
use crate::storage::schema::runtime::PendingReview;
use crate::storage::schema::runtime::writer::{
    CollectionBase, CollectionCandidate, CollectionChange, CollectionCommit,
};
use crate::storage::schema::{Store, StoreIssue};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PlanIssue {
    Store(StoreIssue),
    Clock(ClockIssue),
    Pair(PairIssue),
    Unhandled(Disposition),
    UnrepresentableOpen,
    PossibleLateEvidence,
}

impl From<StoreIssue> for PlanIssue {
    fn from(issue: StoreIssue) -> Self {
        Self::Store(issue)
    }
}

pub(crate) struct Context<P, F> {
    pub(crate) rules: P,
    pub(crate) time_evidence: F,
    pub(crate) archive_utc: i64,
}

impl<'evidence, P, F> Context<P, F>
where
    P: RuleProvider,
    F: Fn(&Observation) -> Evidence<'evidence>,
{
    fn endpoint(&self, observation: &Observation) -> Result<Resolved, PlanIssue> {
        let local = LocalClock {
            time: observation.time,
            microsecond: 0,
        };
        resolve(
            local,
            Precision::Second,
            (self.time_evidence)(observation),
            &self.rules,
        )
        .map_err(PlanIssue::Clock)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SourceProgress {
    pub(crate) status: ReadStatus,
    pub(crate) complete_lines: usize,
    pub(crate) observations: usize,
    pub(crate) undisputed_observations: usize,
    pub(crate) other_lines: usize,
    pub(crate) candidate_offset: u64,
}

pub(crate) struct Plan<'base> {
    pub(crate) batch: CollectionCommit<'base>,
    pub(crate) coverage: Coverage,
    pub(crate) source: [SourceProgress; 2],
    pub(crate) new_originals: usize,
    pub(crate) review_count: usize,
}

pub(crate) fn prepare<'base, 'evidence>(
    store: &mut Store,
    base: &'base CollectionBase,
    candidate: CollectionCandidate<'base>,
    request: RequestId,
    context: &Context<impl RuleProvider, impl Fn(&Observation) -> Evidence<'evidence>>,
    mut cancelled: impl FnMut() -> bool,
) -> Result<Plan<'base>, PlanIssue> {
    let check_cancel = |cancelled: &mut dyn FnMut() -> bool| {
        if cancelled() {
            Err(PlanIssue::Store(StoreIssue::Cancelled))
        } else {
            Ok(())
        }
    };
    check_cancel(&mut cancelled)?;
    let coverage = candidate.coverage();
    let source = candidate.sources().each_ref().map(|source| SourceProgress {
        status: source.batch.status,
        complete_lines: source.batch.complete_lines,
        observations: source.batch.observations.len(),
        undisputed_observations: source.new_observations().count(),
        other_lines: source
            .batch
            .classifications
            .get(&LineClassification::Other)
            .copied()
            .unwrap_or(0),
        candidate_offset: source.batch.next.offset,
    });
    let device = base.device();
    let previous: BTreeMap<_, _> = base.open().iter().map(|item| (item.id, item)).collect();
    let mut state = Sessions::restore(base.open().iter().cloned()).map_err(PlanIssue::Pair)?;
    let claims: Vec<_> = candidate.observations().collect();
    let mut known = if claims
        .iter()
        .any(|claim| !matches!(claim.observation().action, Action::Add { .. }))
    {
        store.archived_apps(
            base,
            &claims.iter().map(|claim| claim.observation().app).collect(),
        )?
    } else {
        BTreeSet::new()
    };
    let mut assigned = BTreeMap::<SessionId, Vec<usize>>::new();
    let mut closed = BTreeMap::new();
    for (sequence, claim) in claims.iter().enumerate() {
        check_cancel(&mut cancelled)?;
        let observation = claim.observation();
        let group = Group {
            app: observation.app,
            account: None,
        };
        if !matches!(observation.action, Action::Add { .. })
            && state.open(group).is_none()
            && known.contains(&observation.app)
        {
            return Err(PlanIssue::PossibleLateEvidence);
        }
        let slot = usize::from(observation.source.role == LogRole::Current);
        let generation = candidate.sources()[slot]
            .generation
            .ok_or(StoreIssue::UnhandledObservation)?;
        let opening_id = session_id(device, group, generation, observation)?;
        let result = state
            .consume(Event {
                observation,
                generation,
                sequence,
                opening_id,
                account: group.account,
                instance: None,
                continuity: Continuity::Unproven,
                time: context.endpoint(observation)?,
                confirmed_alive: false,
            })
            .map_err(PlanIssue::Pair)?;
        if !matches!(
            result.disposition,
            Disposition::Applied | Disposition::AlreadyTracking
        ) {
            return Err(PlanIssue::Unhandled(result.disposition));
        }
        let id = if let Some(finalized) = result.closed {
            let id = finalized.id;
            known.insert(finalized.group.app);
            closed.insert(id, finalized);
            id
        } else {
            result.open.ok_or(StoreIssue::UnhandledObservation)?
        };
        assigned.entry(id).or_default().push(result.sequence);
    }
    if state.has_open_conflict() {
        // v1 has no field for the reason a still-open endpoint or process is disputed.
        // Leave the input replayable until the scene can close or gain reliable evidence.
        return Err(PlanIssue::UnrepresentableOpen);
    }

    let mut results = candidate.results();
    let new_originals = closed.len();
    let mut open: BTreeMap<_, _> = state.into_open().map(|open| (open.id, open)).collect();
    for (id, indices) in assigned {
        let selected: Vec<_> = indices.into_iter().map(|index| claims[index]).collect();
        let prior = previous.get(&id).copied();
        let change = if let Some(closed) = closed.remove(&id) {
            let original = original(device, closed, context.archive_utc)?;
            if let Some(previous) = prior {
                let change = CollectionChange::Archive(original);
                if selected
                    .iter()
                    .any(|claim| change.has_anchor(claim.observation()))
                {
                    change
                } else {
                    let CollectionChange::Archive(original) = change else {
                        unreachable!()
                    };
                    CollectionChange::CloseOnRemove {
                        previous: previous.clone(),
                        original,
                    }
                }
            } else {
                CollectionChange::Original(original)
            }
        } else {
            let next = open.remove(&id).ok_or(StoreIssue::UnhandledObservation)?;
            let change = CollectionChange::Open(next);
            if selected
                .iter()
                .any(|claim| change.has_anchor(claim.observation()))
            {
                change
            } else {
                let CollectionChange::Open(next) = change else {
                    unreachable!()
                };
                let previous = prior.ok_or(StoreIssue::UnhandledObservation)?;
                CollectionChange::TrackProcesses {
                    previous: previous.clone(),
                    next,
                }
            }
        };
        results.apply(&selected, change)?;
    }
    let mut reviews = Vec::new();
    for input in candidate.sources() {
        check_cancel(&mut cancelled)?;
        append_reviews(device, input, context, &mut reviews)?;
    }
    let review_count = reviews.len();
    let batch = candidate.bind(request, results, reviews)?;
    Ok(Plan {
        batch,
        coverage,
        source,
        new_originals,
        review_count,
    })
}

fn append_reviews<'evidence>(
    device: [u8; 16],
    source: &ReconciledSource,
    context: &Context<impl RuleProvider, impl Fn(&Observation) -> Evidence<'evidence>>,
    output: &mut Vec<PendingReview>,
) -> Result<(), PlanIssue> {
    let Some(review) = &source.review else {
        return Ok(());
    };
    let generation = source.generation.ok_or(StoreIssue::ReviewRequired)?;
    let mut apps = BTreeMap::<AppIdentity, (&Observation, &Observation)>::new();
    for observation in &source.batch.observations {
        if review.bytes.contains(&observation.source.bytes.start) {
            apps.entry(observation.app)
                .and_modify(|pair| pair.1 = observation)
                .or_insert((observation, observation));
        }
    }
    if apps.is_empty() {
        return Err(StoreIssue::ReviewRequired.into());
    }
    for (app, (first, last)) in apps {
        let reason = match review.reason {
            crate::collection::incremental::ReviewReason::Overlap => [1],
            crate::collection::incremental::ReviewReason::ChangedHistory => [2],
        };
        let id = digest(
            b"review",
            &[
                &device,
                &app_key(app)?,
                &generation.to_be_bytes(),
                &review.bytes.start.to_be_bytes(),
                &review.bytes.end.to_be_bytes(),
                &reason,
            ],
        )?;
        output.push(PendingReview {
            id: id[..16].try_into().expect("16-byte review identity"),
            generation,
            reason: review.reason,
            bytes: review.bytes.clone(),
            app,
            session: None,
            first_known: Some(context.endpoint(first)?.endpoint),
            last_known: if first.source.number == last.source.number {
                None
            } else {
                Some(context.endpoint(last)?.endpoint)
            },
        });
    }
    Ok(())
}

fn app_key(app: AppIdentity) -> Result<[u8; 9], StoreIssue> {
    encode_app(app).map_err(|_| StoreIssue::InvalidInput)
}

fn session_id(
    device: [u8; 16],
    group: Group,
    generation: u64,
    first: &Observation,
) -> Result<SessionId, StoreIssue> {
    let account: &[u8] = group.account.as_ref().map_or(&[], |id| id.as_slice());
    let key = digest(
        b"session",
        &[
            &device,
            &app_key(group.app)?,
            &[u8::from(group.account.is_some())],
            account,
            &generation.to_be_bytes(),
            &first.source.bytes.start.to_be_bytes(),
            &first.source.number.to_be_bytes(),
        ],
    )?;
    Ok(key[..16].try_into().expect("16-byte session identity"))
}

fn original(
    device: [u8; 16],
    closed: Closed,
    archived_utc_micros: i64,
) -> Result<OriginalSession, StoreIssue> {
    Ok(OriginalSession {
        id: closed.id,
        app: closed.group.app,
        account: closed.group.account,
        dedup_key: digest(b"original", &[&device, &closed.id])?,
        archived_utc_micros,
        values: closed.values,
    })
}

pub(crate) fn digest(domain: &[u8], fields: &[&[u8]]) -> Result<[u8; 32], StoreIssue> {
    let mut bytes = b"PlaytimeAtlas timing v1\0".to_vec();
    bytes.extend_from_slice(domain);
    bytes.push(0);
    for field in fields {
        bytes.extend_from_slice(field);
    }
    Sha256::new()
        .and_then(|hash| hash.digest(&bytes))
        .map_err(|_| StoreIssue::DigestUnavailable)
}
