#![cfg(windows)]
#![allow(
    dead_code,
    reason = "The timing integration target imports internal production modules"
)]

#[path = "../src/collection/mod.rs"]
pub mod collection;
#[path = "../src/storage/mod.rs"]
mod storage;
#[path = "../src/timing/mod.rs"]
mod timing;
pub use steam_playtime_atlas::lifecycle;
pub(crate) use storage::{domain, schema};
pub(crate) use timing::clock;
#[path = "support/fixtures.rs"]
pub mod fixtures;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "support/clock.rs"]
mod synthetic_clock;
#[path = "support/timing_store.rs"]
mod timing_store;
#[path = "support/storage.rs"]
mod vault;
#[path = "support/writer.rs"]
mod writer;

use collection::dual_logs::ReadLimits;
use collection::log_events::{AppIdentity, LogRole};
use domain::{Completeness, Confidence, EndReason, OriginalSession, SessionValues};
use fixtures::{Fixture, Scenario};
use schema::history::{RevisionChange, RevisionEdit};
use schema::runtime::OpenSession;
use schema::runtime::writer::{
    CollectionChange, CollectionReceipt, CollectionResolution, CollectionStage,
};
use schema::{Store, StoreIssue};
use std::fs;
use std::io;
use std::path::PathBuf;
use timing::commit::PlanIssue;
use timing::sessions::PairIssue;
use timing_store::{ARCHIVE_UTC, plan, submit};
use vault::Fixture as Vault;
use writer::{APP, CURRENT, PREVIOUS, START, count, image, offsets, scan};

const STOP: &[u8] = b"[2032-01-02 21:00:00] AppID 81000101 no longer tracking PID 4101\r\n";
const REMOVE: &[u8] = b"[2032-01-02 21:02:00] Remove 81000101 from running list\r\n";

fn source(fixture: &Fixture) -> io::Result<PathBuf> {
    fixture.sandbox.path("Steam Root")
}

fn history(store: &mut Store) -> Vec<OriginalSession> {
    store
        .history_snapshot()
        .unwrap()
        .page_after(None, 256)
        .unwrap()
        .into_iter()
        .map(|row| row.original)
        .collect()
}

fn duration(value: &OriginalSession) -> i64 {
    value.values.end.as_ref().unwrap().utc_micros.unwrap()
        - value.values.start.as_ref().unwrap().utc_micros.unwrap()
}

fn pending() -> io::Result<(Fixture, Vault, PathBuf, Store)> {
    let fixture = Fixture::new(Scenario::F04)?;
    let root = source(&fixture)?;
    let vault = Vault::new()?;
    let mut store = vault.initial();
    assert!(matches!(
        submit(&mut store, &root, 1),
        CollectionReceipt::Applied(_)
    ));
    Ok((fixture, vault, root, store))
}

#[test]
fn m4c_01_delayed_closure_across_reopen_matches_unbatched() -> io::Result<()> {
    let (mut fixture, vault, root, mut store) = pending()?;
    let id = store.collection_base().unwrap().open()[0].id;
    drop(store);
    fixture.advance()?;
    let mut store = Store::open_write(&vault.parent()).unwrap();
    submit(&mut store, &root, 2);
    assert_eq!(store.collection_base().unwrap().open()[0].id, id);
    drop(store);
    fixture.sandbox.append(CURRENT, REMOVE)?;
    let mut store = Store::open_write(&vault.parent()).unwrap();
    submit(&mut store, &root, 3);
    let archived = history(&mut store).pop().unwrap();
    assert_eq!(archived.id, id);
    assert_eq!(duration(&archived), 3_600_000_000);
    assert_eq!(count(&mut store, "open_sessions"), 0);
    assert_eq!(count(&mut store, "open_processes"), 0);
    let same_source = Vault::new()?;
    let mut full = same_source.initial();
    submit(&mut full, &root, 1);
    let other = history(&mut full).pop().unwrap();
    assert!(other.values == archived.values);
    assert_eq!(history(&mut full).len(), 1);
    println!("M4C-01 paths=2 duration_s=3600 stable_across_reopen=true open_rows=0");
    Ok(())
}

fn from_open(previous: &OpenSession) -> OriginalSession {
    OriginalSession {
        id: previous.id,
        app: previous.app,
        account: previous.account,
        dedup_key: [113; 32],
        archived_utc_micros: ARCHIVE_UTC,
        values: SessionValues {
            start: previous.start.clone(),
            end: previous.end_candidate.clone(),
            last_reliable: previous.last_reliable.clone(),
            completeness: Completeness::Complete,
            end_reason: EndReason::Unknown,
            reason_confidence: Confidence::Unknown,
            excluded: false,
        },
    }
}

#[test]
fn m4c_02_delayed_closure_rejects_missing_or_unrelated_proof() -> io::Result<()> {
    let (mut fixture, _vault, root, mut store) = pending()?;
    fixture.advance()?;
    submit(&mut store, &root, 2);
    let base = store.collection_base().unwrap();
    let prior = &base.open()[0];
    let before = image(&mut store);
    fixture.sandbox.append(CURRENT, STOP)?;
    let bad_candidate = scan(&root, &base);
    let bad_claims: Vec<_> = bad_candidate.observations().collect();
    assert_eq!(
        bad_candidate.results().apply(
            &bad_claims,
            CollectionChange::CloseOnRemove {
                previous: prior.clone(),
                original: from_open(prior),
            }
        ),
        Err(StoreIssue::UnhandledObservation)
    );
    fs::write(
        fixture.sandbox.path(CURRENT)?,
        [START, STOP, REMOVE].concat(),
    )?;
    let candidate = scan(&root, &base);
    let claims: Vec<_> = candidate.observations().collect();
    assert_eq!(claims.len(), 1);
    assert_eq!(
        candidate.results().apply(
            &bad_claims,
            CollectionChange::CloseOnRemove {
                previous: prior.clone(),
                original: from_open(prior),
            }
        ),
        Err(StoreIssue::UnhandledObservation)
    );
    assert_eq!(
        candidate.results().apply(
            &[claims[0], claims[0]],
            CollectionChange::CloseOnRemove {
                previous: prior.clone(),
                original: from_open(prior),
            }
        ),
        Err(StoreIssue::UnhandledObservation)
    );
    for change in ["app", "account", "candidate"] {
        let mut original = from_open(prior);
        match change {
            "app" => original.app = AppIdentity::Steam(81_000_102),
            "account" => original.account = Some([4; 16]),
            _ => original.values.end = Some(writer::point(22)),
        }
        assert_eq!(
            candidate.results().apply(
                &claims,
                CollectionChange::CloseOnRemove {
                    previous: prior.clone(),
                    original,
                }
            ),
            Err(StoreIssue::UnhandledObservation)
        );
    }
    let mut fabricated = prior.clone();
    fabricated.account = Some([4; 16]);
    let mut results = candidate.results();
    results
        .apply(
            &claims,
            CollectionChange::CloseOnRemove {
                original: from_open(&fabricated),
                previous: fabricated,
            },
        )
        .unwrap();
    let batch = candidate.bind([19; 16], results, Vec::new()).unwrap();
    assert_eq!(
        store.commit_collection(&batch, || false),
        Err(StoreIssue::Conflict)
    );
    assert!(image(&mut store) == before);
    submit(&mut store, &root, 3);
    assert_eq!(history(&mut store).len(), 1);
    println!("M4C-02 rejected_proofs=7 successful_retry=1");
    Ok(())
}

#[test]
fn m4c_03_half_line_and_stop_do_not_archive_early() -> io::Result<()> {
    let (mut fixture, _vault, root, mut store) = pending()?;
    assert_eq!(offsets(&mut store), [None, Some(54)]);
    assert_eq!(count(&mut store, "open_sessions"), 1);
    fixture.advance()?;
    submit(&mut store, &root, 2);
    assert_eq!(offsets(&mut store), [None, Some(120)]);
    assert_eq!(count(&mut store, "open_sessions"), 1);
    assert_eq!(count(&mut store, "sessions"), 0);
    fixture.sandbox.append(CURRENT, REMOVE)?;
    submit(&mut store, &root, 3);
    assert_eq!(offsets(&mut store), [None, Some(120 + REMOVE.len() as u64)]);
    assert_eq!(count(&mut store, "open_sessions"), 0);
    assert_eq!(count(&mut store, "sessions"), 1);
    println!("M4C-03 offsets=54,120,{} originals=1", 120 + REMOVE.len());
    Ok(())
}

#[test]
fn m4c_04_rotation_and_changed_history_keep_evidence_per_application() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F05)?;
    let root = source(&fixture)?;
    let vault = Vault::new()?;
    let mut store = vault.initial();
    submit(&mut store, &root, 1);
    let id = store.collection_base().unwrap().open()[0].id;
    fixture.advance()?;
    let base = store.collection_base().unwrap();
    let batch = plan(&mut store, &base, &root, 2, ReadLimits::default()).unwrap();
    assert_eq!(batch.review_count, 1);
    store.commit_collection(&batch.batch, || false).unwrap();
    assert_eq!(offsets(&mut store), [Some(54), Some(177)]);
    let cursor = store.restore_cursor().unwrap();
    let generation = cursor.cursor(LogRole::Current).unwrap().generation;
    let reviews = store.pending_reviews(generation, None, 20).unwrap();
    assert_eq!(reviews.len(), 1);
    assert_eq!(reviews[0].bytes, 0..54);
    assert_eq!(history(&mut store)[0].id, id);
    store
        .append_revision(RevisionEdit {
            request: [20; 16],
            session: id,
            expected_revision: 0,
            change: RevisionChange::SetExcluded(true),
            reason: None,
        })
        .unwrap();
    fs::write(fixture.sandbox.path(CURRENT)?, START)?;
    let base = store.collection_base().unwrap();
    let truncate = plan(&mut store, &base, &root, 3, ReadLimits::default()).unwrap();
    assert_eq!(truncate.review_count, 1);
    store.commit_collection(&truncate.batch, || false).unwrap();
    fixture
        .sandbox
        .rename(CURRENT, "Steam Root/logs/retired.log")?;
    let second = b"[2032-01-02 20:01:00] AppID 81000102 adding PID 4102\r\n";
    fixture.sandbox.write(CURRENT, &[START, second].concat())?;
    let base = store.collection_base().unwrap();
    let replaced = plan(&mut store, &base, &root, 4, ReadLimits::default()).unwrap();
    assert_eq!(replaced.review_count, 2);
    store.commit_collection(&replaced.batch, || false).unwrap();
    let current = fixture.sandbox.path(CURRENT)?;
    let mut unknown = vec![b'x'; START.len() + second.len()];
    *unknown.last_mut().unwrap() = b'\n';
    fs::write(current, unknown)?;
    let before = image(&mut store);
    let base = store.collection_base().unwrap();
    assert_eq!(
        plan(&mut store, &base, &root, 5, ReadLimits::default()).err(),
        Some(PlanIssue::Store(StoreIssue::ReviewRequired))
    );
    assert!(image(&mut store) == before);
    assert!(store.current_session(id).unwrap().1.excluded);
    assert_eq!(history(&mut store).len(), 1);
    assert_eq!(count(&mut store, "open_sessions"), 0);
    assert!(fixture.sandbox.path(PREVIOUS).is_ok());
    println!("M4C-04 rotation=1 truncate=1 new_file_reviews=2 unknown_change_rejected=1");
    Ok(())
}

#[test]
fn m4c_05_repeated_requests_do_not_merge_a_same_second_restart() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::F00)?;
    let root = source(&fixture)?;
    let log = b"[2032-01-02 20:00:00] AppID 81000101 adding PID 4101\r\n\
                [2032-01-02 20:00:00] AppID 81000101 no longer tracking PID 4101\r\n\
                [2032-01-02 20:00:00] Remove 81000101 from running list\r\n";
    let mut fixture = fixture;
    fixture
        .sandbox
        .write(CURRENT, &[log.as_slice(), log.as_slice()].concat())?;
    let vault = Vault::new()?;
    let mut store = vault.initial();
    let base = store.collection_base().unwrap();
    let initial = plan(&mut store, &base, &root, 1, ReadLimits::default()).unwrap();
    assert_eq!(
        store.commit_collection(&initial.batch, || false),
        Ok(CollectionReceipt::Applied(1))
    );
    for _ in 0..3 {
        assert_eq!(
            store.commit_collection(&initial.batch, || false),
            Ok(CollectionReceipt::Replay(1))
        );
    }
    let fresh = store.collection_base().unwrap();
    let changed = plan(&mut store, &fresh, &root, 1, ReadLimits::default()).unwrap();
    assert_eq!(
        store.commit_collection(&changed.batch, || false),
        Err(StoreIssue::RequestConflict)
    );
    let rows = history(&mut store);
    assert_eq!(rows.len(), 2);
    assert_ne!(rows[0].id, rows[1].id);
    assert!(rows.iter().all(|row| duration(row) == 0));
    assert_eq!(count(&mut store, "recovery_suggestions"), 0);
    println!("M4C-05 replays=3 unique_zero=2 changed_request_rejected=1");
    Ok(())
}

#[test]
fn m4c_06_snapshot_paging_and_process_limit_are_exact() -> io::Result<()> {
    let page_vault = Vault::new()?;
    let mut store = page_vault.initial();
    let mut transaction = store.test_runtime_write().unwrap();
    for number in 1u16..=257 {
        let mut id = [0; 16];
        id[..2].copy_from_slice(&number.to_be_bytes());
        let mut item = writer::open(id);
        item.app = AppIdentity::Steam(81_010_000 + u32::from(number));
        transaction = transaction.stage_open(&item).unwrap();
    }
    transaction.commit().unwrap();
    drop(store);
    let mut reopened = Store::open_write(&page_vault.parent()).unwrap();
    let base = reopened.collection_base().unwrap();
    assert_eq!(base.open().len(), 257);
    assert_eq!(
        base.open()
            .iter()
            .map(|item| u16::from_be_bytes(item.id[..2].try_into().unwrap()))
            .collect::<Vec<_>>(),
        (1..=257).collect::<Vec<_>>()
    );

    for (number, valid) in [(1024, true), (1025, false)] {
        let mut fixture = Fixture::new(Scenario::F00)?;
        let mut input = String::new();
        use std::fmt::Write as _;
        for pid in 1..=number {
            write!(
                input,
                "[2032-01-02 20:00:00] AppID 81000101 adding PID {pid}\r\n"
            )
            .unwrap();
        }
        fixture.sandbox.write(CURRENT, input.as_bytes())?;
        let source = source(&fixture)?;
        let vault = Vault::new()?;
        let mut store = vault.initial();
        let base = store.collection_base().unwrap();
        let result = plan(
            &mut store,
            &base,
            &source,
            1,
            ReadLimits::new(16384, 65536, 4096).unwrap(),
        );
        if valid {
            store
                .commit_collection(&result.unwrap().batch, || false)
                .unwrap();
            drop(store);
            let mut reopened = Store::open_write(&vault.parent()).unwrap();
            assert_eq!(
                reopened.collection_base().unwrap().open()[0]
                    .processes
                    .len(),
                1024
            );
        } else {
            assert_eq!(result.err(), Some(PlanIssue::Pair(PairIssue::ProcessLimit)));
            assert_eq!(offsets(&mut store), [None, None]);
            assert_eq!(count(&mut store, "open_sessions"), 0);
        }
    }
    println!("M4C-06 paged_sessions=257 accepted_processes=1024 rejected_processes=1025");
    Ok(())
}

#[test]
fn m4c_07_incomplete_pending_cancelled_and_stale_batches_preserve_the_base() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F05)?;
    let root = source(&fixture)?;
    let vault = Vault::new()?;
    let mut store = vault.initial();
    submit(&mut store, &root, 1);
    let before = image(&mut store);
    fixture.advance()?;
    let base = store.collection_base().unwrap();
    let candidate = scan(&root, &base);
    let empty = candidate.results();
    assert_eq!(
        candidate.bind([9; 16], empty, Vec::new()).err(),
        Some(StoreIssue::UnhandledObservation)
    );
    let candidate = scan(&root, &base);
    let mut results = candidate.results();
    let claims: Vec<_> = candidate.observations().collect();
    results
        .apply(
            &claims,
            CollectionChange::Archive(writer::original(base.open()[0].id)),
        )
        .unwrap();
    assert_eq!(
        candidate.bind([9; 16], results, Vec::new()).err(),
        Some(StoreIssue::ReviewRequired)
    );
    let first = plan(&mut store, &base, &root, 2, ReadLimits::default()).unwrap();
    let stale = plan(&mut store, &base, &root, 3, ReadLimits::default()).unwrap();
    assert_eq!(
        store.commit_collection(&first.batch, || true),
        Err(StoreIssue::Cancelled)
    );
    assert!(image(&mut store) == before);
    store.commit_collection(&first.batch, || false).unwrap();
    assert_eq!(
        store.commit_collection(&stale.batch, || false),
        Err(StoreIssue::StaleCursor)
    );
    let id = history(&mut store)[0].id;
    let base = store.collection_base().unwrap();
    let candidate = plan(&mut store, &base, &root, 4, ReadLimits::default()).unwrap();
    store
        .append_revision(RevisionEdit {
            request: [15; 16],
            session: id,
            expected_revision: 0,
            change: RevisionChange::SetExcluded(true),
            reason: None,
        })
        .unwrap();
    assert_eq!(
        store.commit_collection(&candidate.batch, || false),
        Err(StoreIssue::StaleBusiness)
    );
    assert!(matches!(
        submit(&mut store, &root, 5),
        CollectionReceipt::Unchanged(_)
    ));
    assert!(store.current_session(id).unwrap().1.excluded);
    println!("M4C-07 incomplete=1 unretained=1 cancelled=1 stale_cursor=1 stale_business=1");
    Ok(())
}

#[test]
fn m4c_08_reopen_resolves_failed_or_unreported_collection_commit() -> io::Result<()> {
    for committed in [false, true] {
        let fixture = Fixture::new(Scenario::G01)?;
        let root = source(&fixture)?;
        let vault = Vault::new()?;
        let mut store = vault.initial();
        let base = store.collection_base().unwrap();
        let planned = plan(&mut store, &base, &root, 1, ReadLimits::default()).unwrap();
        let stop = if committed {
            CollectionStage::Committed
        } else {
            CollectionStage::Receipt
        };
        let injected = store.test_commit_collection(&planned.batch, |stage| {
            if stage == stop {
                Err(StoreIssue::Query)
            } else {
                Ok(())
            }
        });
        assert_eq!(
            injected,
            Err(if committed {
                StoreIssue::CommitUncertain
            } else {
                StoreIssue::Query
            })
        );
        drop(store);
        let mut reopened = Store::open_write(&vault.parent()).unwrap();
        let resolved = reopened.resolve_collection(&planned.batch).unwrap();
        if committed {
            assert_eq!(resolved, CollectionResolution::Committed(1));
            assert_eq!(offsets(&mut reopened), [Some(233), Some(216)]);
        } else {
            assert_eq!(resolved, CollectionResolution::Retry);
            assert_eq!(offsets(&mut reopened), [None, None]);
            assert_eq!(count(&mut reopened, "sessions"), 0);
            reopened
                .commit_collection(&planned.batch, || false)
                .unwrap();
        }
        assert_eq!(count(&mut reopened, "sessions"), 1);
    }
    println!("M4C-08 before_commit_retry=1 after_commit_receipt=1 mixed=0");
    Ok(())
}

#[test]
fn m4c_09_m3_v1_reopens_and_keeps_history_against_late_data() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::G01)?;
    let root = source(&fixture)?;
    let vault = Vault::new()?;
    let mut store = vault.initial();
    let base = store.collection_base().unwrap();
    let seed = writer::plan(
        &root,
        &base,
        1,
        Some(CollectionChange::Original(writer::original(
            writer::SESSION,
        ))),
    );
    store.commit_collection(&seed, || false).unwrap();
    drop(store);
    schema::verification::verify_read_only(&vault.parent()).unwrap();
    let mut store = Store::open_write(&vault.parent()).unwrap();
    let before = image(&mut store);
    let baseline = store.collection_base().unwrap();
    let unchanged = plan(&mut store, &baseline, &root, 2, ReadLimits::default()).unwrap();
    assert_eq!(
        store.commit_collection(&unchanged.batch, || false),
        Ok(CollectionReceipt::Unchanged(1))
    );
    fixture.sandbox.append(CURRENT, STOP)?;
    let baseline = store.collection_base().unwrap();
    assert_eq!(
        plan(&mut store, &baseline, &root, 3, ReadLimits::default()).err(),
        Some(PlanIssue::PossibleLateEvidence)
    );
    assert!(image(&mut store) == before);
    assert_eq!(history(&mut store)[0].app, APP);
    assert_eq!(offsets(&mut store), [Some(233), Some(216)]);
    drop(store);
    schema::verification::verify_read_only(&vault.parent()).unwrap();
    println!("M4C-09 v1_verify=2 late_evidence_rejected=1 legacy_originals=1");
    Ok(())
}
