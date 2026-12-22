use super::app_names::{LibrarySet, NameDiagnostics, NameInputs, NameReport};
use super::dual_logs::{ReadLimits, ReadStatus};
use super::incremental::{
    AcceptIssue, AcceptedBatch, CursorState, PreparedBatch, ReconciledSource, ScanIssue,
    reconcile_logs,
};
use super::steam_discovery::{
    CandidateFailure, CandidateSource, ClientDirectory, Discovery, discover_steam,
};
use std::path::Path;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Coverage {
    Complete,
    MoreBatches,
    Partial,
    Unavailable,
}

#[derive(Debug, Eq, PartialEq)]
pub enum CollectionIssue {
    NoClient(Vec<CandidateFailure>),
    Scan(ScanIssue),
}

#[derive(Debug)]
pub struct CollectionDetails {
    pub source: CandidateSource,
    pub rejected_candidates: Vec<CandidateFailure>,
    pub coverage: Coverage,
    pub names: Option<NameReport>,
    pub libraries: Option<NameDiagnostics>,
}

#[derive(Debug)]
pub struct PreparedCollection {
    pub details: CollectionDetails,
    batch: PreparedBatch,
}

#[derive(Debug)]
pub struct AcceptedCollection {
    pub details: CollectionDetails,
    pub batch: AcceptedBatch,
}

impl PreparedCollection {
    pub fn sources(&self) -> &[ReconciledSource; 2] {
        self.batch.sources()
    }

    #[allow(
        dead_code,
        reason = "The encrypted writer is internal to Windows storage"
    )]
    pub(crate) fn accepted_against(
        &self,
        confirmed: &CursorState,
        retain_review: bool,
    ) -> Result<&AcceptedBatch, AcceptIssue> {
        self.batch.accepted_against(confirmed, retain_review)
    }

    pub fn accept(
        self,
        confirmed: &CursorState,
        retain_review: bool,
    ) -> Result<AcceptedCollection, AcceptIssue> {
        let batch = self.batch.accept(confirmed, retain_review)?;
        Ok(AcceptedCollection {
            details: self.details,
            batch,
        })
    }
}

pub fn collect_local(
    explicit: Option<&Path>,
    confirmed: &CursorState,
    limits: ReadLimits,
    names: &NameInputs,
    mut cancelled: impl FnMut() -> bool,
) -> Result<PreparedCollection, CollectionIssue> {
    if cancelled() {
        return Err(CollectionIssue::Scan(ScanIssue::Cancelled));
    }
    collect_discovered(
        discover_steam(explicit),
        confirmed,
        limits,
        names,
        cancelled,
    )
}

pub fn collect_discovered(
    discovery: Result<Discovery<ClientDirectory>, Vec<CandidateFailure>>,
    confirmed: &CursorState,
    limits: ReadLimits,
    names: &NameInputs,
    mut cancelled: impl FnMut() -> bool,
) -> Result<PreparedCollection, CollectionIssue> {
    let discovery = discovery.map_err(CollectionIssue::NoClient)?;
    let root = &discovery.value.root;
    let batch =
        reconcile_logs(root, confirmed, limits, &mut cancelled).map_err(CollectionIssue::Scan)?;
    let sources = batch.sources();
    let coverage = coverage(sources);
    let mut identities = sources
        .iter()
        .flat_map(|source| source.batch.observations.iter().map(|entry| entry.app))
        .peekable();
    let (names, libraries) = if identities.peek().is_some() {
        let libraries = LibrarySet::discover(root);
        let names = libraries.resolve(identities, names);
        (Some(names), Some(libraries.discovery))
    } else {
        (None, None)
    };
    if cancelled() {
        return Err(CollectionIssue::Scan(ScanIssue::Cancelled));
    }
    Ok(PreparedCollection {
        batch,
        details: CollectionDetails {
            source: discovery.source,
            rejected_candidates: discovery.prior_failures,
            coverage,
            names,
            libraries,
        },
    })
}

fn coverage(sources: &[ReconciledSource; 2]) -> Coverage {
    if sources.iter().all(|source| {
        matches!(
            source.batch.status,
            ReadStatus::Unavailable(_) | ReadStatus::UnsupportedEncoding
        )
    }) {
        return Coverage::Unavailable;
    }
    if sources.iter().any(|source| {
        source.coverage_unknown
            || !matches!(
                source.batch.status,
                ReadStatus::Complete | ReadStatus::Empty | ReadStatus::BatchLimit
            )
    }) {
        return Coverage::Partial;
    }
    if sources
        .iter()
        .any(|source| source.batch.status == ReadStatus::BatchLimit)
    {
        return Coverage::MoreBatches;
    }
    Coverage::Complete
}
