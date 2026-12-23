use super::super::super::domain::{Confidence, EndReason, TimeSource};
use super::super::encode_app;
use super::super::history::{Suggestion, current_in, stage_suggestion};
use super::super::request::{Content, Kind, Request, RequestId, advance_version};
use super::super::{
    Completeness, OriginalSession, SessionValues, Store, StoreIssue, database_state,
};
use super::writer::{
    CollectionBase, CollectionReceipt, CollectionResolution, check_cancelled, checkpoint_content,
    encode_identity, finish_commit, open_content, original_content,
};
use super::{OpenSession, RuntimeWrite};
use crate::collection::incremental::Sha256;
use crate::collection::log_events::{AppIdentity, Observation};
use rusqlite::{Connection, params};
use std::collections::BTreeSet;

#[cfg(test)]
use super::writer::CollectionStage;

enum Operation {
    Update(Box<OpenSession>),
    Archive(Box<OriginalSession>),
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Owner {
    pub(crate) device: [u8; 16],
    pub(crate) session: [u8; 16],
    pub(crate) app: AppIdentity,
    pub(crate) account: Option<[u8; 16]>,
}

pub(crate) struct LateCommit {
    pub(crate) owner: Owner,
    pub(crate) basis_revision: i64,
    pub(crate) before: SessionValues,
    pub(crate) proposal: Option<Box<SessionValues>>,
    pub(crate) rule_version: u32,
    observation: Option<Observation>,
    verified_proposal: Option<Box<SessionValues>>,
    verified_owner: Owner,
    verified_revision: i64,
}

impl LateCommit {
    pub(crate) fn checked(
        owner: Owner,
        basis_revision: i64,
        before: SessionValues,
        proposal: Option<Box<SessionValues>>,
        rule_version: u32,
        observation: &Observation,
    ) -> Self {
        Self {
            owner,
            basis_revision,
            before,
            rule_version,
            verified_proposal: proposal.clone(),
            verified_owner: owner,
            verified_revision: basis_revision,
            proposal,
            observation: Some(observation.clone()),
        }
    }

    pub(crate) fn observation_matches(&self, actual: &Observation) -> bool {
        self.observation.as_ref() == Some(actual) && self.verified()
    }

    pub(crate) fn confirmed_crash(
        owner: Owner,
        revision: i64,
        before: SessionValues,
        rule_version: u32,
    ) -> Self {
        let mut candidate = before.clone();
        candidate.end_reason = EndReason::ProcessCrash;
        candidate.reason_confidence = Confidence::Confirmed;
        let proposal = Some(Box::new(candidate));
        Self {
            owner,
            basis_revision: revision,
            before,
            rule_version,
            verified_proposal: proposal.clone(),
            verified_owner: owner,
            verified_revision: revision,
            proposal,
            observation: None,
        }
    }

    fn verified(&self) -> bool {
        self.proposal == self.verified_proposal
            && self.owner == self.verified_owner
            && self.basis_revision == self.verified_revision
            && self.rule_version != 0
    }

    pub(crate) fn suggestion_key(&self) -> Result<Option<[u8; 16]>, StoreIssue> {
        let Some(candidate) = &self.proposal else {
            return Ok(None);
        };
        let mut identity = Content::new(b"collected suggestion id");
        identity.bytes(&self.owner.session);
        identity.number(self.basis_revision);
        identity.number(i64::from(self.rule_version));
        identity.values(candidate)?;
        Ok(Some(
            identity.digest()?[..16]
                .try_into()
                .expect("16-byte suggestion identity"),
        ))
    }
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) enum OpenChange {
    Keep,
    Update(OpenSession),
    Archive(SessionValues),
    Conflict(SessionValues),
}

pub(crate) struct CheckedUpdate<'a> {
    base: &'a CollectionBase,
    before: OpenSession,
    change: OpenChange,
}

impl<'a> CheckedUpdate<'a> {
    pub(crate) fn checked(
        base: &'a CollectionBase,
        before: OpenSession,
        change: OpenChange,
    ) -> Self {
        Self {
            base,
            before,
            change,
        }
    }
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

pub(crate) fn source_session_id(
    device: [u8; 16],
    app: AppIdentity,
    account: Option<[u8; 16]>,
    generation: u64,
    first: &Observation,
) -> Result<[u8; 16], StoreIssue> {
    let key = digest(
        b"session",
        &[
            &device,
            &encode_app(app).map_err(|_| StoreIssue::InvalidInput)?,
            &[u8::from(account.is_some())],
            account.as_ref().map_or(&[], |id| id.as_slice()),
            &generation.to_be_bytes(),
            &first.source.bytes.start.to_be_bytes(),
            &first.source.number.to_be_bytes(),
        ],
    )?;
    Ok(key[..16].try_into().expect("16-byte session identity"))
}

pub(crate) struct RecoveryCommit<'a> {
    base: &'a CollectionBase,
    request: Request,
    updates: Vec<(OpenSession, Operation)>,
    suggestions: Vec<LateCommit>,
}

impl<'a> RecoveryCommit<'a> {
    pub(crate) fn bind(
        base: &'a CollectionBase,
        plan: impl IntoIterator<Item = CheckedUpdate<'a>>,
        request_id: RequestId,
        archive_utc: i64,
    ) -> Result<Self, StoreIssue> {
        Self::bind_with_suggestions(base, plan, Vec::new(), request_id, archive_utc)
    }

    pub(crate) fn bind_with_suggestions(
        base: &'a CollectionBase,
        plan: impl IntoIterator<Item = CheckedUpdate<'a>>,
        suggestions: Vec<LateCommit>,
        request_id: RequestId,
        archive_utc: i64,
    ) -> Result<Self, StoreIssue> {
        let mut ids = BTreeSet::new();
        let mut updates = Vec::new();
        for item in plan {
            if !std::ptr::eq(item.base, base)
                || base.open().iter().find(|open| open.id == item.before.id) != Some(&item.before)
                || !ids.insert(item.before.id)
            {
                return Err(StoreIssue::Conflict);
            }
            let operation = match item.change {
                OpenChange::Keep | OpenChange::Conflict(_) => continue,
                OpenChange::Update(next) => {
                    let old_bound = item
                        .before
                        .last_reliable
                        .as_ref()
                        .and_then(|point| point.utc_micros);
                    let new_bound = next.last_reliable.as_ref();
                    if next.id != item.before.id
                        || next.app != item.before.app
                        || next.account != item.before.account
                        || next.state != item.before.state
                        || next.start != item.before.start
                        || next.end_candidate != item.before.end_candidate
                        || next.processes != item.before.processes
                        || !new_bound.is_some_and(|point| {
                            point.reliable()
                                && point
                                    .utc_micros
                                    .is_some_and(|new| old_bound.is_none_or(|old| old < new))
                        })
                    {
                        return Err(StoreIssue::Conflict);
                    }
                    Operation::Update(Box::new(next))
                }
                OpenChange::Archive(values) => {
                    if values.start != item.before.start
                        || values.excluded
                        || !match values.completeness {
                            Completeness::MissingEnd => values.end.is_none(),
                            Completeness::Complete => values.end.as_ref().is_some_and(|point| {
                                point.utc_micros.is_some() && point.source == TimeSource::Recovered
                            }),
                            _ => false,
                        }
                    {
                        return Err(StoreIssue::Conflict);
                    }
                    Operation::Archive(Box::new(OriginalSession {
                        id: item.before.id,
                        app: item.before.app,
                        account: item.before.account,
                        values,
                        archived_utc_micros: archive_utc,
                        dedup_key: digest(b"original", &[&base.device(), &item.before.id])?,
                    }))
                }
            };
            updates.push((item.before, operation));
        }
        updates.sort_unstable_by_key(|(before, _)| before.id);
        let mut content = Content::new(b"collection idle recovery");
        content.bytes(&base.device());
        content.unsigned(base.data_version());
        checkpoint_content(&mut content, base.cursor());
        content.unsigned(updates.len() as u64);
        for (before, operation) in &updates {
            encode_identity(&mut content, before.app)?;
            open_content(&mut content, before)?;
            match operation {
                Operation::Update(next) => {
                    content.number(0);
                    open_content(&mut content, next)?;
                }
                Operation::Archive(original) => {
                    content.number(1);
                    original_content(&mut content, original)?;
                }
            }
        }
        if !suggestions.is_empty() {
            content.unsigned(suggestions.len() as u64);
            for late in &suggestions {
                if late.observation.is_some()
                    || !late.verified()
                    || late.owner.device != base.device()
                {
                    return Err(StoreIssue::Conflict);
                }
                content.bytes(&late.suggestion_key()?.ok_or(StoreIssue::Conflict)?);
                content.values(&late.before)?;
            }
        }
        let request = Request::new(request_id, Kind::Collection, &content)?;
        Ok(Self {
            base,
            request,
            updates,
            suggestions,
        })
    }
}

impl Store {
    pub(crate) fn has_recovery_suggestion(&self, id: [u8; 16]) -> Result<bool, StoreIssue> {
        self.database
            .connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM recovery_suggestions WHERE suggestion_id=?1)",
                [id],
                |row| row.get(0),
            )
            .map_err(StoreIssue::from)
    }

    pub(crate) fn recovery_head(
        &mut self,
        base: &CollectionBase,
        owner: Owner,
    ) -> Result<(i64, SessionValues), StoreIssue> {
        let tx = self.database.connection.transaction()?;
        let current = database_state(&tx)?;
        if owner.device != base.device() {
            return Err(StoreIssue::Conflict);
        }
        base.check(&tx, current)?;
        let head = owned_head(&tx, owner)?;
        tx.commit()?;
        Ok(head)
    }

    pub(crate) fn commit_recovery(
        &mut self,
        batch: &RecoveryCommit<'_>,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<CollectionReceipt, StoreIssue> {
        let outcome = self.write_recovery(
            batch,
            &mut cancelled,
            #[cfg(test)]
            &mut |_| Ok(()),
        );
        self.write_uncertain |= outcome == Err(StoreIssue::CommitUncertain);
        outcome
    }

    #[cfg(test)]
    pub(crate) fn test_commit_recovery(
        &mut self,
        batch: &RecoveryCommit<'_>,
        mut gate: impl FnMut(CollectionStage) -> Result<(), StoreIssue>,
    ) -> Result<CollectionReceipt, StoreIssue> {
        let result = self.write_recovery(batch, &mut || false, &mut gate);
        if matches!(result, Ok(CollectionReceipt::Applied(_)))
            && gate(CollectionStage::Committed).is_err()
        {
            self.write_uncertain = true;
            return Err(StoreIssue::CommitUncertain);
        }
        self.write_uncertain |= result == Err(StoreIssue::CommitUncertain);
        result
    }

    fn write_recovery(
        &mut self,
        batch: &RecoveryCommit<'_>,
        cancelled: &mut dyn FnMut() -> bool,
        #[cfg(test)] gate: &mut impl FnMut(CollectionStage) -> Result<(), StoreIssue>,
    ) -> Result<CollectionReceipt, StoreIssue> {
        check_cancelled(cancelled)?;
        let tx = self.write_transaction()?;
        let current = database_state(&tx)?;
        if current.device_id != batch.base.device() {
            return Err(StoreIssue::Conflict);
        }
        if let Some(version) = batch.request.replay(&tx)? {
            return Ok(CollectionReceipt::Replay(version));
        }
        batch.base.check(&tx, current)?;
        let mut writer = RuntimeWrite::new(tx);
        for (before, operation) in &batch.updates {
            check_cancelled(cancelled)?;
            writer.require_open(before)?;
            writer = match operation {
                Operation::Update(next) => writer.stage_open(next)?,
                Operation::Archive(original) => writer.stage_archive(original)?,
            };
            #[cfg(test)]
            gate(CollectionStage::Change(0))?;
        }
        for late in &batch.suggestions {
            check_cancelled(cancelled)?;
            writer = writer.stage_late(late)?;
            #[cfg(test)]
            gate(CollectionStage::Change(0))?;
        }
        if !writer.business_changed {
            return Ok(CollectionReceipt::Unchanged(
                i64::try_from(current.data_version).map_err(|_| StoreIssue::InvalidMetadata)?,
            ));
        }
        let version = advance_version(&writer.tx)?;
        batch.request.record_at(&writer.tx, version)?;
        #[cfg(test)]
        gate(CollectionStage::Receipt)?;
        check_cancelled(cancelled)?;
        finish_commit(writer.tx)?;
        Ok(CollectionReceipt::Applied(version))
    }

    pub(crate) fn resolve_recovery(
        &mut self,
        batch: &RecoveryCommit<'_>,
    ) -> Result<CollectionResolution, StoreIssue> {
        if self.write_uncertain {
            return Err(StoreIssue::CommitUncertain);
        }
        let tx = self.database.connection.transaction()?;
        let current = database_state(&tx)?;
        if current.device_id != batch.base.device() {
            return Err(StoreIssue::Conflict);
        }
        if let Some(version) = batch.request.replay(&tx)? {
            return Ok(CollectionResolution::Committed(version));
        }
        batch.base.check(&tx, current)?;
        Ok(CollectionResolution::Retry)
    }
}

fn owned_head(db: &Connection, owner: Owner) -> Result<(i64, SessionValues), StoreIssue> {
    let app = encode_app(owner.app).map_err(|_| StoreIssue::InvalidInput)?;
    let correct: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sessions
         WHERE session_id=?1 AND app_id=?2 AND account_id IS ?3)",
        params![owner.session, app, owner.account],
        |row| row.get(0),
    )?;
    if !correct {
        return Err(StoreIssue::Conflict);
    }
    current_in(db, owner.session)
}

impl RuntimeWrite<'_> {
    pub(super) fn stage_late(mut self, late: &LateCommit) -> Result<Self, StoreIssue> {
        let (basis, before) = owned_head(&self.tx, late.owner)?;
        if basis != late.basis_revision || before != late.before {
            return Err(StoreIssue::StaleBusiness);
        }
        if let (Some(candidate), Some(id)) = (&late.proposal, late.suggestion_key()?) {
            let mut allowed = before.clone();
            if late.observation.is_some() {
                if candidate.completeness != Completeness::Complete
                    || !candidate.end.as_ref().is_some_and(|end| {
                        end.source == TimeSource::Recovered && end.utc_micros.is_some()
                    })
                {
                    return Err(StoreIssue::Conflict);
                }
                allowed.end = candidate.end.clone();
                allowed.completeness = Completeness::Complete;
            } else {
                allowed.end_reason = EndReason::ProcessCrash;
                allowed.reason_confidence = Confidence::Confirmed;
            }
            if **candidate != allowed || !late.verified() {
                return Err(StoreIssue::Conflict);
            }
            let (_, inserted) = stage_suggestion(
                &self.tx,
                Suggestion {
                    id,
                    session: late.owner.session,
                    basis_revision: basis,
                    rule_version: late.rule_version,
                    candidate,
                },
            )?;
            self.business_changed |= inserted;
        }
        Ok(self)
    }
}
