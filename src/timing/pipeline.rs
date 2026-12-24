use super::clock::{Evidence, RuleProvider};
use super::commit::{Context, Plan, PlanIssue, SourceProgress, digest, prepare};
use super::days::{Allocation, Calendar, DayIssue, allocate};
use super::sessions::SessionId;
use super::snapshot::{self, Snapshot, Span};
use super::totals::{Choice, Filters, TotalsIssue, Union, calculate};
use crate::collection::app_names::NameInputs;
use crate::collection::dual_logs::{ReadLimits, ReadStatus};
use crate::collection::incremental::CursorState;
use crate::collection::log_events::{AppIdentity, LogRole, Observation};
use crate::collection::pipeline::{CollectionIssue, Coverage};
use crate::storage::schema::history::RequestId;
use crate::storage::schema::runtime::writer::{
    CollectionCandidate, CollectionCommit, CollectionReceipt, CollectionResolution,
};
use crate::storage::schema::{Store, StoreIssue};
use std::collections::BTreeMap;
use std::num::NonZeroU16;
use std::path::Path;

pub(crate) struct SyncOptions<'a> {
    pub(crate) local_app_data: &'a Path,
    /// None requests normal Steam discovery. An explicit path is authoritative.
    pub(crate) source: Option<&'a Path>,
    pub(crate) names: &'a NameInputs,
    pub(crate) limits: ReadLimits,
    pub(crate) request: RequestId,
    pub(crate) max_batches: NonZeroU16,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SourceResult {
    pub(crate) last: Option<SourceProgress>,
    pub(crate) committed_offset: Option<u64>,
    pub(crate) lines: usize,
    pub(crate) observations: usize,
    pub(crate) new_observations: usize,
    pub(crate) other: usize,
}

#[derive(Debug, Default)]
pub(crate) struct SyncResult {
    pub(crate) sources: [SourceResult; 2],
    pub(crate) coverage: Option<Coverage>,
    pub(crate) committed_version: Option<i64>,
    pub(crate) batches: u16,
    pub(crate) more_batches: bool,
    pub(crate) new_originals: usize,
    pub(crate) reviews: usize,
    pub(crate) recovered: usize,
    pub(crate) conflicts: usize,
    pub(crate) suggestions: usize,
}

#[derive(Debug)]
pub(crate) enum SyncIssue {
    Store(StoreIssue),
    Collection(CollectionIssue),
    Plan(PlanIssue),
}

#[derive(Debug)]
pub(crate) struct SyncFailure {
    pub(crate) reason: SyncIssue,
    pub(crate) committed: Box<SyncResult>,
}

impl From<StoreIssue> for SyncIssue {
    fn from(issue: StoreIssue) -> Self {
        Self::Store(issue)
    }
}

impl From<PlanIssue> for SyncIssue {
    fn from(issue: PlanIssue) -> Self {
        match issue {
            PlanIssue::Store(issue) => Self::Store(issue),
            issue => Self::Plan(issue),
        }
    }
}

pub(crate) fn sync<'evidence>(
    options: &SyncOptions<'_>,
    context: &Context<impl RuleProvider, impl Fn(&Observation) -> Evidence<'evidence>>,
    cancelled: impl FnMut() -> bool,
) -> Result<SyncResult, SyncFailure> {
    sync_planned(
        options,
        &mut (),
        |store, candidate, request, (), cancelled| {
            prepare(
                store,
                candidate.base(),
                candidate,
                request,
                context,
                cancelled,
            )
        },
        cancelled,
    )
}

pub(crate) fn sync_planned<T: Copy>(
    options: &SyncOptions<'_>,
    confirmed: &mut T,
    mut prepare: impl for<'base> FnMut(
        &mut Store,
        CollectionCandidate<'base>,
        RequestId,
        &mut T,
        &mut dyn FnMut() -> bool,
    ) -> Result<Plan<'base>, PlanIssue>,
    mut cancelled: impl FnMut() -> bool,
) -> Result<SyncResult, SyncFailure> {
    let mut result = SyncResult::default();
    for batch_number in 0..options.max_batches.get() {
        let batch = match sync_batch(
            options,
            confirmed,
            &mut prepare,
            batch_number,
            &mut cancelled,
        ) {
            Ok(batch) => batch,
            Err(reason) => {
                return Err(SyncFailure {
                    reason,
                    committed: Box::new(result),
                });
            }
        };
        result.batches += 1;
        result.more_batches = batch
            .source
            .iter()
            .any(|part| part.status == ReadStatus::BatchLimit);
        result.coverage = Some(match (result.coverage, batch.coverage) {
            (
                Some(Coverage::Partial | Coverage::Unavailable),
                Coverage::Complete | Coverage::MoreBatches,
            ) => Coverage::Partial,
            (_, current) => current,
        });
        match batch.receipt {
            CollectionReceipt::Applied(version) => {
                result.committed_version = Some(version);
                result.new_originals += batch.new_originals;
                result.reviews += batch.reviews;
                result.recovered += batch.recovered;
                result.conflicts += batch.conflicts;
                result.suggestions += batch.suggestions;
            }
            CollectionReceipt::Replay(version) | CollectionReceipt::Unchanged(version) => {
                result.committed_version = Some(version);
            }
        }
        for (role, (total, source)) in [LogRole::Previous, LogRole::Current]
            .into_iter()
            .zip(result.sources.iter_mut().zip(batch.source))
        {
            total.last = Some(source);
            total.committed_offset = batch
                .confirmed
                .cursor(role)
                .map(|slot| slot.position.offset);
            total.lines += source.complete_lines;
            total.observations += source.observations;
            total.new_observations += source.undisputed_observations;
            total.other += source.other_lines;
        }
        if !result.more_batches || !batch.progressed {
            break;
        }
    }
    Ok(result)
}

struct AppliedBatch {
    receipt: CollectionReceipt,
    coverage: Coverage,
    source: [SourceProgress; 2],
    confirmed: CursorState,
    progressed: bool,
    new_originals: usize,
    reviews: usize,
    recovered: usize,
    conflicts: usize,
    suggestions: usize,
}

fn sync_batch<T: Copy>(
    options: &SyncOptions<'_>,
    confirmed_state: &mut T,
    prepare: &mut impl for<'base> FnMut(
        &mut Store,
        CollectionCandidate<'base>,
        RequestId,
        &mut T,
        &mut dyn FnMut() -> bool,
    ) -> Result<Plan<'base>, PlanIssue>,
    number: u16,
    cancelled: &mut dyn FnMut() -> bool,
) -> Result<AppliedBatch, SyncIssue> {
    let bytes = digest(b"sync request", &[&options.request, &number.to_be_bytes()])?;
    let request = bytes[..16].try_into().expect("16-byte request ID");
    for retry in 0..3 {
        if cancelled() {
            return Err(StoreIssue::Cancelled.into());
        }
        let mut store = Store::open_write(options.local_app_data)?;
        let base = store.collection_base()?;
        let candidate = base
            .scan(
                options.source,
                options.limits,
                options.names,
                &mut *cancelled,
            )
            .map_err(SyncIssue::Collection)?;
        // A retry must start with the evidence from the last committed batch.
        let mut staged = *confirmed_state;
        let planned = prepare(&mut store, candidate, request, &mut staged, &mut *cancelled);
        let Plan {
            batch,
            coverage,
            source,
            new_originals,
            review_count,
            recovered,
            conflicts,
            suggestions,
        } = match planned {
            Ok(plan) => plan,
            Err(PlanIssue::Store(StoreIssue::StaleCursor | StoreIssue::StaleBusiness))
                if retry < 2 =>
            {
                continue;
            }
            Err(issue) => return Err(issue.into()),
        };
        let (mut store, receipt) = match commit(store, options.local_app_data, &batch, cancelled) {
            Ok(committed) => committed,
            Err(StoreIssue::StaleCursor | StoreIssue::StaleBusiness) if retry < 2 => continue,
            Err(issue) => return Err(issue.into()),
        };
        *confirmed_state = staged;
        let confirmed = store.restore_cursor()?;
        let progressed = &confirmed != base.cursor();
        return Ok(AppliedBatch {
            receipt,
            coverage,
            source,
            confirmed,
            progressed,
            new_originals,
            reviews: review_count,
            recovered,
            conflicts,
            suggestions,
        });
    }
    unreachable!("retry loop returns on the last attempt")
}

fn commit(
    mut store: Store,
    path: &Path,
    batch: &CollectionCommit<'_>,
    cancelled: &mut dyn FnMut() -> bool,
) -> Result<(Store, CollectionReceipt), StoreIssue> {
    let receipt = match store.commit_collection(batch, &mut *cancelled) {
        Err(StoreIssue::CommitUncertain) => {
            drop(store);
            store = Store::open_write(path)?;
            match store.resolve_collection(batch)? {
                CollectionResolution::Committed(version) => CollectionReceipt::Applied(version),
                CollectionResolution::Retry => store.commit_collection(batch, cancelled)?,
            }
        }
        result => result?,
    };
    Ok((store, receipt))
}

pub(crate) struct Query<'a> {
    pub(crate) cutoff_utc: i64,
    pub(crate) filters: &'a Filters,
    pub(crate) calendar: &'a Calendar,
    pub(crate) live: &'a BTreeMap<SessionId, i64>,
    pub(crate) page_size: u16,
}

#[derive(Debug)]
pub(crate) enum QueryIssue {
    Store(StoreIssue),
    Totals(TotalsIssue),
    Days(DayIssue),
}

pub(crate) struct DetailResult {
    pub(crate) id: SessionId,
    pub(crate) display: Choice,
    pub(crate) whole: Option<Span>,
    pub(crate) contribution: Option<Span>,
}

pub(crate) struct Statistics {
    pub(crate) view: Snapshot,
    pub(crate) details: Vec<DetailResult>,
    pub(crate) included_sessions: usize,
    pub(crate) global: Union,
    pub(crate) apps: BTreeMap<AppIdentity, Union>,
    pub(crate) repeated_micros: i64,
    pub(crate) dates: Allocation,
}

pub(crate) fn query(
    path: &Path,
    coverage: Option<Coverage>,
    query: &Query<'_>,
) -> Result<Statistics, QueryIssue> {
    let mut store = Store::open_read_only(path).map_err(QueryIssue::Store)?;
    let view = snapshot::read(
        &mut store,
        query.cutoff_utc,
        coverage,
        query.live,
        query.page_size,
    )
    .map_err(QueryIssue::Store)?;
    drop(store);
    let totals = calculate(&view.archived, query.filters).map_err(QueryIssue::Totals)?;
    let dates = allocate(&totals, query.calendar).map_err(QueryIssue::Days)?;
    let details = totals
        .details
        .iter()
        .map(|detail| DetailResult {
            id: detail.record.row.id,
            display: detail.choice,
            whole: detail.whole,
            contribution: detail.contribution,
        })
        .collect();
    let (global, apps, repeated_micros, included_sessions) = (
        totals.global,
        totals.apps,
        totals.repeated_micros,
        totals.included_sessions,
    );
    Ok(Statistics {
        view,
        details,
        global,
        apps,
        dates,
        repeated_micros,
        included_sessions,
    })
}

pub(crate) struct SyncAndQuery {
    pub(crate) committed: SyncResult,
    pub(crate) statistics: Result<Statistics, QueryIssue>,
}

pub(crate) fn sync_and_query<'evidence>(
    options: &SyncOptions<'_>,
    context: &Context<impl RuleProvider, impl Fn(&Observation) -> Evidence<'evidence>>,
    query_options: &Query<'_>,
    cancelled: impl FnMut() -> bool,
) -> Result<SyncAndQuery, SyncFailure> {
    let committed = sync(options, context, cancelled)?;
    let statistics = query(options.local_app_data, committed.coverage, query_options);
    Ok(SyncAndQuery {
        committed,
        statistics,
    })
}
