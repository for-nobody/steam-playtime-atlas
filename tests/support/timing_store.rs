use crate::clock::Evidence;
use crate::collection::app_names::NameInputs;
use crate::collection::dual_logs::ReadLimits;
use crate::collection::log_events::Observation;
use crate::domain::TimeSource;
use crate::schema::Store;
use crate::schema::runtime::writer::{CollectionBase, CollectionReceipt};
use crate::synthetic_clock::SyntheticRules;
use crate::timing::commit::{Context, Plan, PlanIssue, prepare};
use std::path::Path;

pub const ARCHIVE_UTC: i64 = 1_956_706_800_000_000;

fn known(_: &Observation) -> Evidence<'static> {
    Evidence {
        utc: None,
        offset: Some(600),
        zone: None,
        source: TimeSource::Observed,
    }
}

pub fn context() -> Context<SyntheticRules, fn(&Observation) -> Evidence<'static>> {
    Context {
        rules: SyntheticRules,
        time_evidence: known,
        archive_utc: ARCHIVE_UTC,
    }
}

pub fn plan<'a>(
    store: &mut Store,
    base: &'a CollectionBase,
    root: &Path,
    request: u8,
    limits: ReadLimits,
) -> Result<Plan<'a>, PlanIssue> {
    let candidate = base
        .scan(Some(root), limits, &NameInputs::default(), || false)
        .expect("isolated collection");
    prepare(store, base, candidate, [request; 16], &context(), || false)
}

pub fn submit(store: &mut Store, root: &Path, request: u8) -> CollectionReceipt {
    let base = store.collection_base().expect("timing baseline");
    let planned = plan(store, &base, root, request, ReadLimits::default()).expect("timing plan");
    store
        .commit_collection(&planned.batch, || false)
        .expect("timing commit")
}
