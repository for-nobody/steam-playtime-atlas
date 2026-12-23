use super::super::request::{Content, Kind, Request, RequestId, advance_version};
use super::super::{
    Completeness, Confidence, DatabaseState, EndReason, OriginalSession, Store, StoreIssue,
    database_state, encode_app,
};
use super::recovery::{LateCommit, source_session_id};
use super::{OpenProcess, OpenSession, OpenState, PendingReview, RuntimeWrite, cursors, open};
use crate::collection::app_names::{NameInputs, NameSource};
use crate::collection::dual_logs::ReadLimits;
use crate::collection::incremental::{AcceptIssue, CursorState, ReconciledSource};
use crate::collection::log_events::{Action, AppIdentity, Observation};
use crate::collection::pipeline::{CollectionIssue, Coverage, PreparedCollection, collect_local};
use rusqlite::{Connection, Transaction};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

pub(crate) struct CollectionBase {
    database: DatabaseState,
    cursor: CursorState,
    open: Vec<OpenSession>,
}

impl CollectionBase {
    pub(crate) fn device(&self) -> [u8; 16] {
        self.database.device_id
    }

    pub(crate) fn open(&self) -> &[OpenSession] {
        &self.open
    }

    pub(crate) fn cursor(&self) -> &CursorState {
        &self.cursor
    }

    pub(crate) fn data_version(&self) -> u64 {
        self.database.data_version
    }

    pub(crate) fn scan(
        &self,
        source: Option<&Path>,
        limits: ReadLimits,
        names: &NameInputs,
        cancelled: impl FnMut() -> bool,
    ) -> Result<CollectionCandidate<'_>, CollectionIssue> {
        let prepared = collect_local(source, &self.cursor, limits, names, cancelled)?;
        Ok(CollectionCandidate {
            base: self,
            prepared,
            identity: Arc::new(()),
        })
    }

    pub(super) fn check(
        &self,
        db: &Connection,
        current: DatabaseState,
    ) -> Result<CursorState, StoreIssue> {
        if current.device_id != self.database.device_id {
            return Err(StoreIssue::Conflict);
        }
        let cursor = cursors::restore(db)?;
        if cursor != self.cursor {
            return Err(StoreIssue::StaleCursor);
        }
        if current.data_version != self.database.data_version {
            return Err(StoreIssue::StaleBusiness);
        }
        Ok(cursor)
    }
}

pub(crate) struct CollectionCandidate<'base> {
    base: &'base CollectionBase,
    prepared: PreparedCollection,
    identity: Arc<()>,
}

#[derive(Clone, Copy)]
pub(crate) struct ObservationClaim<'candidate> {
    identity: &'candidate Arc<()>,
    index: usize,
    observation: &'candidate Observation,
    generation: Option<u64>,
}

impl ObservationClaim<'_> {
    pub(crate) fn observation(&self) -> &Observation {
        self.observation
    }
}

pub(crate) enum CollectionChange {
    Open(OpenSession),
    Original(OriginalSession),
    Archive(OriginalSession),
    TrackProcesses {
        previous: OpenSession,
        next: OpenSession,
    },
    CloseOnRemove {
        previous: OpenSession,
        original: OriginalSession,
    },
    Split(Box<Split>),
    Late(Box<LateCommit>),
    Paired(Box<PairedWrite>),
}

pub(crate) enum PairedEnd {
    Open(OpenSession),
    Archive(OriginalSession),
}

pub(crate) struct PairedWrite {
    before: OpenSession,
    after: PairedEnd,
    observation: Observation,
}

impl PairedWrite {
    pub(crate) fn checked(
        before: OpenSession,
        after: PairedEnd,
        observation: &Observation,
    ) -> Self {
        Self {
            before,
            after,
            observation: observation.clone(),
        }
    }

    fn matches(&self, observation: &Observation) -> bool {
        let before = &self.before;
        if self.observation != *observation || before.app != observation.app {
            return false;
        }
        match &self.after {
            PairedEnd::Open(next) => {
                before.id == next.id
                    && before.app == next.app
                    && before.account == next.account
                    && before.start == next.start
                    && match observation.action {
                        Action::Add { pid } => {
                            next.processes.iter().any(|(key, _)| key.pid == pid)
                                && before
                                    .processes
                                    .iter()
                                    .all(|(key, value)| next.processes.get(key) == Some(value))
                                && next.processes.len() <= before.processes.len() + 1
                        }
                        Action::StopTracking { pid, .. } => {
                            next.processes
                                .iter()
                                .all(|(key, value)| before.processes.get(key) == Some(value))
                                && before
                                    .processes
                                    .keys()
                                    .all(|key| key.pid == pid || next.processes.contains_key(key))
                        }
                        Action::RemoveFromRunningList => {
                            next.processes == before.processes
                                && next.end_candidate.is_none()
                                && next.last_reliable.as_ref().is_some_and(|point| {
                                    point.reliable() && point.utc_micros.is_some()
                                })
                        }
                    }
            }
            PairedEnd::Archive(next) => {
                observation.action == Action::RemoveFromRunningList
                    && before.id == next.id
                    && before.app == next.app
                    && before.account == next.account
                    && before.start == next.values.start
                    && !next.values.excluded
            }
        }
    }
}

pub(crate) struct Split {
    pub(crate) previous: OpenSession,
    pub(crate) original: OriginalSession,
    pub(crate) next: OpenSession,
}

impl CollectionChange {
    fn app(&self) -> AppIdentity {
        match self {
            Self::Open(value) | Self::TrackProcesses { next: value, .. } => value.app,
            Self::Original(value)
            | Self::Archive(value)
            | Self::CloseOnRemove {
                original: value, ..
            } => value.app,
            Self::Split(split) => split.next.app,
            Self::Late(late) => late.owner.app,
            Self::Paired(pair) => pair.before.app,
        }
    }

    pub(crate) fn has_anchor(&self, observation: &Observation) -> bool {
        let endpoints = match self {
            Self::Open(value) => [&value.start, &value.end_candidate, &value.last_reliable],
            Self::Original(value) | Self::Archive(value) => [
                &value.values.start,
                &value.values.end,
                &value.values.last_reliable,
            ],
            Self::TrackProcesses { .. }
            | Self::CloseOnRemove { .. }
            | Self::Split(_)
            | Self::Late(_)
            | Self::Paired(_) => return false,
        };
        endpoints.into_iter().flatten().any(|endpoint| {
            endpoint
                .local
                .is_some_and(|point| point.time == observation.time)
        })
    }

    fn claims_are_valid(&self, claims: &[ObservationClaim<'_>]) -> bool {
        match self {
            Self::TrackProcesses { previous, next } => {
                check_process_changes(previous, next, claims)
            }
            Self::CloseOnRemove { previous, original } => {
                claims.len() == 1
                    && claims[0].observation.action == Action::RemoveFromRunningList
                    && previous.id == original.id
                    && previous.app == original.app
                    && previous.account == original.account
                    && previous.processes.is_empty()
                    && previous.state == OpenState::NeedsReview
                    && previous.end_candidate.is_some()
                    && previous.end_candidate == original.values.end
                    && previous.start == original.values.start
                    && previous.last_reliable == original.values.last_reliable
                    && matches!(
                        (&previous.start, original.values.completeness),
                        (Some(_), Completeness::Complete | Completeness::Conflict)
                            | (None, Completeness::MissingStart | Completeness::Conflict)
                    )
                    && original.values.end_reason == EndReason::Unknown
                    && original.values.reason_confidence == Confidence::Unknown
                    && !original.values.excluded
            }
            Self::Split(split) => {
                if claims.len() != 1 {
                    return false;
                }
                let observation = claims[0].observation;
                let Action::Add { pid } = observation.action else {
                    return false;
                };
                split.previous.id == split.original.id
                    && split.previous.id != split.next.id
                    && split.previous.app == split.original.app
                    && split.previous.app == split.next.app
                    && split.previous.account == split.original.account
                    && split.previous.account == split.next.account
                    && split.previous.start == split.original.values.start
                    && split.original.values.completeness == Completeness::MissingEnd
                    && split.original.values.end.is_none()
                    && !split.original.values.excluded
                    && split.next.state == OpenState::Tracking
                    && split.next.end_candidate.is_none()
                    && split
                        .next
                        .start
                        .as_ref()
                        .and_then(|point| point.local)
                        .is_some_and(|local| local.time == observation.time)
                    && split.next.processes.len() == 1
                    && split
                        .next
                        .processes
                        .keys()
                        .any(|process| process.pid == pid)
            }
            Self::Late(late) => {
                claims.len() == 1 && late.observation_matches(claims[0].observation)
            }
            Self::Paired(pair) => claims.len() == 1 && pair.matches(claims[0].observation),
            _ => claims
                .iter()
                .any(|claim| self.has_anchor(claim.observation)),
        }
    }
}

fn check_process_changes(
    previous: &OpenSession,
    next: &OpenSession,
    claims: &[ObservationClaim<'_>],
) -> bool {
    if previous.id != next.id
        || previous.app != next.app
        || previous.account != next.account
        || previous.start != next.start
        || previous.last_reliable != next.last_reliable
        || previous.end_candidate.is_some()
        || next.end_candidate.is_some()
        || previous.state != OpenState::Tracking
        || next.state != OpenState::Tracking
        || previous.processes.is_empty()
    {
        return false;
    }
    let mut processes = previous.processes.clone();
    let mut ordered: Vec<_> = claims.iter().collect();
    ordered.sort_unstable_by_key(|claim| claim.index);
    for claim in ordered {
        match claim.observation.action {
            Action::Add { pid } if !processes.keys().any(|process| process.pid == pid) => {
                processes.insert(
                    OpenProcess {
                        pid,
                        instance: claim.observation.source.bytes.start,
                    },
                    None,
                );
            }
            Action::StopTracking { pid, .. } => {
                let mut matches = processes
                    .keys()
                    .copied()
                    .filter(|process| process.pid == pid);
                let Some(process) = matches.next() else {
                    return false;
                };
                if matches.next().is_some() || processes.len() <= 1 {
                    return false;
                }
                processes.remove(&process);
            }
            _ => return false,
        }
    }
    processes == next.processes
}

pub(crate) struct CollectionResults {
    identity: Arc<()>,
    device: [u8; 16],
    claimed: Vec<bool>,
    changes: Vec<(Vec<usize>, CollectionChange)>,
}

impl CollectionResults {
    pub(crate) fn apply(
        &mut self,
        claims: &[ObservationClaim<'_>],
        change: CollectionChange,
    ) -> Result<(), StoreIssue> {
        if claims.is_empty() {
            return Err(StoreIssue::UnhandledObservation);
        }
        let mut indices = Vec::with_capacity(claims.len());
        for claim in claims {
            if !Arc::ptr_eq(claim.identity, &self.identity)
                || claim.observation.app != change.app()
                || self.claimed.get(claim.index) != Some(&false)
            {
                return Err(StoreIssue::UnhandledObservation);
            }
            indices.push(claim.index);
        }
        indices.sort_unstable();
        if indices.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(StoreIssue::UnhandledObservation);
        }
        if !change.claims_are_valid(claims) {
            return Err(StoreIssue::UnhandledObservation);
        }
        if let CollectionChange::Split(split) = &change {
            let claim = claims[0];
            let generation = claim.generation.ok_or(StoreIssue::UnhandledObservation)?;
            let expected = source_session_id(
                self.device,
                split.next.app,
                split.next.account,
                generation,
                claim.observation,
            )?;
            if split.next.id != expected {
                return Err(StoreIssue::UnhandledObservation);
            }
        }
        if let CollectionChange::Late(late) = &change
            && late.owner.device != self.device
        {
            return Err(StoreIssue::UnhandledObservation);
        }
        for &index in &indices {
            self.claimed[index] = true;
        }
        self.changes.push((indices, change));
        Ok(())
    }
}

impl<'base> CollectionCandidate<'base> {
    pub(crate) fn base(&self) -> &'base CollectionBase {
        self.base
    }

    pub(crate) fn coverage(&self) -> Coverage {
        self.prepared.details.coverage
    }

    pub(crate) fn sources(&self) -> &[ReconciledSource; 2] {
        self.prepared.sources()
    }

    pub(crate) fn observations(&self) -> impl Iterator<Item = ObservationClaim<'_>> {
        self.sources()
            .iter()
            .flat_map(|source| {
                source
                    .new_observations()
                    .map(|observation| (source.generation, observation))
            })
            .enumerate()
            .map(|(index, (generation, observation))| ObservationClaim {
                identity: &self.identity,
                index,
                observation,
                generation,
            })
    }

    pub(crate) fn results(&self) -> CollectionResults {
        CollectionResults {
            identity: Arc::clone(&self.identity),
            device: self.base.device(),
            claimed: vec![false; self.observations().count()],
            changes: Vec::new(),
        }
    }

    pub(crate) fn bind(
        self,
        request_id: RequestId,
        results: CollectionResults,
        reviews: Vec<PendingReview>,
    ) -> Result<CollectionCommit<'base>, StoreIssue> {
        if !Arc::ptr_eq(&self.identity, &results.identity)
            || results.claimed.iter().any(|assigned| !assigned)
        {
            return Err(StoreIssue::UnhandledObservation);
        }
        if reviews.len()
            > self
                .sources()
                .iter()
                .map(|source| source.batch.observations.len())
                .sum()
        {
            return Err(StoreIssue::ReviewRequired);
        }
        let accepted = self
            .prepared
            .accepted_against(&self.base.cursor, !reviews.is_empty())
            .map_err(accept_issue)?;
        let mut content = Content::new(b"collection");
        content.bytes(&self.base.database.device_id);
        content.unsigned(self.base.database.data_version);
        checkpoint_content(&mut content, &self.base.cursor);
        checkpoint_content(&mut content, &accepted.state);
        content.unsigned(results.claimed.len() as u64);
        for claim in self.observations() {
            observation_content(&mut content, claim.observation)?;
        }
        content.unsigned(results.changes.len() as u64);
        for (indices, change) in &results.changes {
            content.unsigned(indices.len() as u64);
            for &index in indices {
                content.unsigned(index as u64);
            }
            change_content(&mut content, change)?;
        }
        content.unsigned(reviews.len() as u64);
        for review in &reviews {
            content.bytes(&review.id);
            content.unsigned(review.generation);
            content.number(cursors::encode_reason(review.reason));
            content.unsigned(review.bytes.start);
            content.unsigned(review.bytes.end);
            encode_identity(&mut content, review.app)?;
            content.optional(review.session, |value, id| value.bytes(&id));
            content.endpoint(review.first_known.as_ref())?;
            content.endpoint(review.last_known.as_ref())?;
        }
        let names = self.prepared.details.names.as_ref();
        content.unsigned(names.map_or(0, |report| report.apps.len() as u64));
        for (app, name) in names.into_iter().flat_map(|report| &report.apps) {
            encode_identity(&mut content, *app)?;
            content.number(match name.source {
                NameSource::Alias => 0,
                NameSource::Manifest => 1,
                NameSource::VerifiedCache => 2,
                NameSource::KnownName => 3,
                NameSource::Placeholder => 4,
            });
            content.number(i64::from(name.conflicting_manifests));
            content.text(Some(&name.text))?;
        }
        Ok(CollectionCommit {
            base: self.base,
            prepared: self.prepared,
            changes: results.changes,
            reviews,
            request: Request::new(request_id, Kind::Collection, &content)?,
        })
    }
}

pub(crate) struct CollectionCommit<'base> {
    base: &'base CollectionBase,
    prepared: PreparedCollection,
    changes: Vec<(Vec<usize>, CollectionChange)>,
    reviews: Vec<PendingReview>,
    request: Request,
}

impl CollectionCommit<'_> {
    pub(crate) fn coverage(&self) -> Coverage {
        self.prepared.details.coverage
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CollectionReceipt {
    Applied(i64),
    Replay(i64),
    Unchanged(i64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CollectionResolution {
    Committed(i64),
    Retry,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CollectionStage {
    Names,
    Change(usize),
    SplitArchived(usize),
    Checkpoint,
    Receipt,
    Committed,
}

impl Store {
    pub(crate) fn collection_base(&mut self) -> Result<CollectionBase, StoreIssue> {
        let tx = self.database.connection.transaction()?;
        let database = database_state(&tx)?;
        let cursor = cursors::restore(&tx)?;
        let open = open::read_all(&tx)?;
        tx.commit()?;
        Ok(CollectionBase {
            database,
            cursor,
            open,
        })
    }

    pub(crate) fn archived_apps(
        &mut self,
        base: &CollectionBase,
        apps: &BTreeSet<AppIdentity>,
    ) -> Result<BTreeSet<AppIdentity>, StoreIssue> {
        let tx = self.database.connection.transaction()?;
        base.check(&tx, database_state(&tx)?)?;
        let mut known = BTreeSet::new();
        let mut query = tx.prepare("SELECT EXISTS(SELECT 1 FROM sessions WHERE app_id=?1)")?;
        for &app in apps {
            let id = encode_app(app).map_err(|_| StoreIssue::InvalidInput)?;
            if query.query_row([id], |row| row.get::<_, bool>(0))? {
                known.insert(app);
            }
        }
        drop(query);
        tx.commit()?;
        Ok(known)
    }

    pub(crate) fn commit_collection(
        &mut self,
        batch: &CollectionCommit<'_>,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<CollectionReceipt, StoreIssue> {
        self.commit_collection_inner(
            batch,
            &mut cancelled,
            #[cfg(test)]
            |_| Ok(()),
        )
    }

    #[cfg(test)]
    pub(crate) fn test_commit_collection(
        &mut self,
        batch: &CollectionCommit<'_>,
        gate: impl FnMut(CollectionStage) -> Result<(), StoreIssue>,
    ) -> Result<CollectionReceipt, StoreIssue> {
        self.commit_collection_inner(batch, &mut || false, gate)
    }

    fn commit_collection_inner(
        &mut self,
        batch: &CollectionCommit<'_>,
        cancelled: &mut dyn FnMut() -> bool,
        #[cfg(test)] mut gate: impl FnMut(CollectionStage) -> Result<(), StoreIssue>,
    ) -> Result<CollectionReceipt, StoreIssue> {
        let result = self.write_collection(
            batch,
            cancelled,
            #[cfg(test)]
            &mut gate,
        );
        if result == Err(StoreIssue::CommitUncertain) {
            self.write_uncertain = true;
        }
        #[cfg(test)]
        if matches!(result, Ok(CollectionReceipt::Applied(_)))
            && gate(CollectionStage::Committed).is_err()
        {
            self.write_uncertain = true;
            return Err(StoreIssue::CommitUncertain);
        }
        result
    }

    fn write_collection(
        &mut self,
        batch: &CollectionCommit<'_>,
        cancelled: &mut dyn FnMut() -> bool,
        #[cfg(test)] gate: &mut impl FnMut(CollectionStage) -> Result<(), StoreIssue>,
    ) -> Result<CollectionReceipt, StoreIssue> {
        check_cancelled(cancelled)?;
        let tx = self.write_transaction()?;
        check_cancelled(cancelled)?;
        let current = database_state(&tx)?;
        if current.device_id != batch.base.database.device_id {
            return Err(StoreIssue::Conflict);
        }
        if let Some(version) = batch.request.replay(&tx)? {
            return Ok(CollectionReceipt::Replay(version));
        }
        let confirmed = batch.base.check(&tx, current)?;
        let accepted = batch
            .prepared
            .accepted_against(&confirmed, !batch.reviews.is_empty())
            .map_err(accept_issue)?;
        let mut writer = RuntimeWrite::new(tx);
        if let Some(names) = &batch.prepared.details.names {
            writer = writer.stage_names(names)?;
        }
        #[cfg(test)]
        gate(CollectionStage::Names)?;
        for (indices, change) in &batch.changes {
            check_cancelled(cancelled)?;
            writer = match change {
                CollectionChange::Open(open) => writer.stage_open(open)?,
                CollectionChange::Archive(original) => writer.stage_archive(original)?,
                CollectionChange::Original(original) => writer.stage_original(original)?,
                CollectionChange::TrackProcesses { previous, next } => {
                    writer.require_open(previous)?;
                    writer.stage_open(next)?
                }
                CollectionChange::CloseOnRemove { previous, original } => {
                    writer.require_open(previous)?;
                    writer.stage_archive(original)?
                }
                CollectionChange::Split(split) => {
                    writer.require_open(&split.previous)?;
                    let archived = writer.stage_archive(&split.original)?;
                    #[cfg(test)]
                    gate(CollectionStage::SplitArchived(indices[0]))?;
                    archived.stage_open(&split.next)?
                }
                CollectionChange::Late(late) => writer.stage_late(late)?,
                CollectionChange::Paired(pair) => {
                    writer.require_open(&pair.before)?;
                    match &pair.after {
                        PairedEnd::Open(next) => writer.stage_open(next)?,
                        PairedEnd::Archive(original) => writer.stage_archive(original)?,
                    }
                }
            };
            #[cfg(test)]
            gate(CollectionStage::Change(indices[0]))?;
            #[cfg(not(test))]
            let _ = indices;
        }
        writer = writer.stage_checkpoint(&confirmed, accepted, &batch.reviews)?;
        #[cfg(test)]
        gate(CollectionStage::Checkpoint)?;
        let version = if writer.business_changed {
            advance_version(&writer.tx)?
        } else {
            i64::try_from(current.data_version).map_err(|_| StoreIssue::InvalidMetadata)?
        };
        if !writer.business_changed && confirmed.same_progress(&accepted.state) {
            return Ok(CollectionReceipt::Unchanged(version));
        }
        batch.request.record_at(&writer.tx, version)?;
        #[cfg(test)]
        gate(CollectionStage::Receipt)?;
        check_cancelled(cancelled)?;
        finish_commit(writer.tx)?;
        Ok(CollectionReceipt::Applied(version))
    }

    pub(crate) fn resolve_collection(
        &mut self,
        batch: &CollectionCommit<'_>,
    ) -> Result<CollectionResolution, StoreIssue> {
        if self.write_uncertain {
            return Err(StoreIssue::CommitUncertain);
        }
        let tx = self.database.connection.transaction()?;
        let current = database_state(&tx)?;
        if current.device_id != batch.base.database.device_id {
            return Err(StoreIssue::Conflict);
        }
        if let Some(version) = batch.request.replay(&tx)? {
            return Ok(CollectionResolution::Committed(version));
        }
        batch.base.check(&tx, current)?;
        Ok(CollectionResolution::Retry)
    }
}

pub(super) fn finish_commit(tx: Transaction<'_>) -> Result<(), StoreIssue> {
    let Err(error) = tx.execute_batch("COMMIT") else {
        return Ok(());
    };
    // BUSY can leave the transaction open. Roll back explicitly and release
    // the writer slot. With no confirmed rollback, only a fresh connection
    // and the persisted request can determine the outcome.
    if tx.is_autocommit() || tx.rollback().is_err() {
        return Err(StoreIssue::CommitUncertain);
    }
    match StoreIssue::from(error) {
        StoreIssue::Busy => Err(StoreIssue::CommitBusy),
        error => Err(error),
    }
}

pub(super) fn check_cancelled(cancelled: &mut dyn FnMut() -> bool) -> Result<(), StoreIssue> {
    if cancelled() {
        return Err(StoreIssue::Cancelled);
    }
    Ok(())
}

fn accept_issue(issue: AcceptIssue) -> StoreIssue {
    match issue {
        AcceptIssue::StaleBase => StoreIssue::StaleCursor,
        AcceptIssue::ReviewRequired => StoreIssue::ReviewRequired,
    }
}

pub(super) fn encode_identity(content: &mut Content, app: AppIdentity) -> Result<(), StoreIssue> {
    content.bytes(&encode_app(app).map_err(|_| StoreIssue::InvalidInput)?);
    Ok(())
}

pub(super) fn checkpoint_content(content: &mut Content, state: &CursorState) {
    let checkpoint = state.checkpoint();
    content.unsigned(checkpoint.version);
    content.unsigned(checkpoint.generation);
    for slot in checkpoint.slots {
        content.optional(slot, |content, slot| {
            content.unsigned(slot.generation);
            content.unsigned(slot.volume);
            content.bytes(&slot.file);
            content.unsigned(slot.position.offset);
            content.unsigned(slot.position.next_line);
            content.unsigned(slot.last_length);
            content.number(i64::from(slot.boundary_version));
            content.bytes(&slot.first);
            content.bytes(&slot.last);
            content.optional(slot.waiting, |content, (first, last)| {
                content.bytes(&first);
                content.bytes(&last);
            });
            content.unsigned(slot.review_until);
            content.number(cursors::encode_reason(slot.review_reason));
        });
    }
}

fn observation_content(content: &mut Content, event: &Observation) -> Result<(), StoreIssue> {
    use crate::collection::log_events::LogRole;
    content.number(match event.source.role {
        LogRole::Previous => 0,
        LogRole::Current => 1,
    });
    content.unsigned(event.source.bytes.start);
    content.unsigned(event.source.bytes.end);
    content.unsigned(event.source.number);
    content.bytes(&event.time.year.to_be_bytes());
    content.bytes(&[
        event.time.month,
        event.time.day,
        event.time.hour,
        event.time.minute,
        event.time.second,
    ]);
    encode_identity(content, event.app)?;
    match event.action {
        Action::Add { pid } => {
            content.number(0);
            content.number(i64::from(pid));
        }
        Action::StopTracking { pid, exit_code } => {
            content.number(1);
            content.number(i64::from(pid));
            content.optional(exit_code.map(i64::from), Content::number);
        }
        Action::RemoveFromRunningList => content.number(2),
    }
    Ok(())
}

fn change_content(content: &mut Content, change: &CollectionChange) -> Result<(), StoreIssue> {
    encode_identity(content, change.app())?;
    match change {
        CollectionChange::Open(open) => {
            content.number(0);
            open_content(content, open)?;
        }
        CollectionChange::Original(original) | CollectionChange::Archive(original) => {
            content.number(if matches!(change, CollectionChange::Original(_)) {
                1
            } else {
                2
            });
            original_content(content, original)?;
        }
        CollectionChange::TrackProcesses { previous, next } => {
            content.number(3);
            open_content(content, previous)?;
            open_content(content, next)?;
        }
        CollectionChange::CloseOnRemove { previous, original } => {
            content.number(4);
            open_content(content, previous)?;
            original_content(content, original)?;
        }
        CollectionChange::Split(split) => {
            content.number(5);
            open_content(content, &split.previous)?;
            original_content(content, &split.original)?;
            open_content(content, &split.next)?;
        }
        CollectionChange::Late(late) => {
            content.number(6);
            content.bytes(&late.owner.session);
            content.optional(late.owner.account, |content, account| {
                content.bytes(&account)
            });
            content.number(late.basis_revision);
            content.number(i64::from(late.rule_version));
            content.values(&late.before)?;
            content.number(late.proposal.is_some() as i64);
            if let Some(candidate) = &late.proposal {
                content.values(candidate)?;
            }
        }
        CollectionChange::Paired(pair) => {
            content.number(7);
            open_content(content, &pair.before)?;
            match &pair.after {
                PairedEnd::Open(next) => {
                    content.number(0);
                    open_content(content, next)?;
                }
                PairedEnd::Archive(original) => {
                    content.number(1);
                    original_content(content, original)?;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn open_content(content: &mut Content, open: &OpenSession) -> Result<(), StoreIssue> {
    content.bytes(&open.id);
    content.optional(open.account, |content, account| content.bytes(&account));
    content.number(open.state as i64);
    content.endpoint(open.start.as_ref())?;
    content.endpoint(open.end_candidate.as_ref())?;
    content.endpoint(open.last_reliable.as_ref())?;
    content.unsigned(open.processes.len() as u64);
    for (process, created) in &open.processes {
        content.number(i64::from(process.pid));
        content.unsigned(process.instance);
        content.optional(*created, Content::number);
    }
    Ok(())
}

pub(super) fn original_content(
    content: &mut Content,
    original: &OriginalSession,
) -> Result<(), StoreIssue> {
    content.bytes(&original.id);
    content.optional(original.account, |content, account| content.bytes(&account));
    content.bytes(&original.dedup_key);
    content.number(original.archived_utc_micros);
    content.values(&original.values)
}
