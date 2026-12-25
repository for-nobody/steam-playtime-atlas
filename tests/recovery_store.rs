#![cfg(windows)]
#![allow(
    dead_code,
    reason = "The recovery integration target imports internal production modules"
)]

#[path = "../src/collection/mod.rs"]
pub mod collection;
#[path = "../src/recovery/mod.rs"]
mod recovery;
#[path = "../src/storage/mod.rs"]
mod storage;
#[path = "../src/timing/mod.rs"]
mod timing;
pub use steam_playtime_atlas::lifecycle;
pub(crate) use storage::{domain, schema};
pub(crate) use timing::clock;
#[path = "support/recovery_cases.rs"]
mod cases;
#[path = "support/fixtures.rs"]
mod fixtures;
#[path = "support/recovery_store.rs"]
mod harness;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "support/clock.rs"]
mod synthetic_clock;
#[path = "support/upgrade.rs"]
mod upgrade;
#[path = "support/storage.rs"]
mod vault;

use cases::{NEXT_BOOT, SECOND, d, point, utc};
use collection::log_events::LogRole;
use domain::{Confidence, EndReason, OriginalSession, TimeSource};
use harness::{APP, CURRENT, Case, SESSION, STOP, exits, late, recover, scene};
use recovery::{
    events::BootAnchor,
    planning::{self, Archived, OpenChange, PairInput, idle, pair},
};
use schema::StoreIssue;
use schema::history::{
    AppPolicyEdit, Decision, DecisionEdit, RevisionChange, RevisionEdit, Suggestion,
    SuggestionStatus,
};
use schema::runtime::recovery::RecoveryCommit;
use schema::runtime::writer::{
    CollectionChange, CollectionReceipt, CollectionResolution, CollectionStage, Split,
};
use std::{collections::BTreeMap, io};
use timing::{
    commit::digest,
    sessions::{Continuity, Sessions},
    snapshot::{self, TimeValue, classify_values},
    totals::{Filters, calculate},
};

fn totals(case: &mut Case) -> (i64, i64, i64) {
    let view = snapshot::read(&mut case.store, utc(&d(23, 0)), None, &BTreeMap::new(), 16).unwrap();
    let stats = calculate(&view.archived, &Filters::default()).unwrap();
    (
        stats.apps.get(&APP).map_or(0, |app| app.micros / SECOND),
        stats.global.micros / SECOND,
        stats.repeated_micros / SECOND,
    )
}

#[test]
fn m5e_01_idle_archive_and_reopen_do_not_move_the_cursor() -> io::Result<()> {
    let mut case = Case::new()?;
    let bounds = case.seed_open();
    let base = case.store.collection_base().unwrap();
    let candidate = case.scan(&base);
    let reads = [cases::observed(bounds[1].identity, d(21, 5), false, 0)];
    let update = idle(&candidate, &scene(&bounds, &reads, &d(21, 5))).unwrap();
    let update = RecoveryCommit::bind(
        &base,
        [update.into_update().unwrap()],
        [45; 16],
        utc(&d(22, 30)),
    )
    .unwrap();
    assert!(matches!(
        case.store.commit_recovery(&update, || false),
        Ok(CollectionReceipt::Applied(_))
    ));
    case.reopen();
    let base = case.store.collection_base().unwrap();
    let recover = recover(&case, &base, &bounds, 46);
    let CollectionReceipt::Applied(version) =
        case.store.commit_recovery(&recover, || false).unwrap()
    else {
        panic!("first recovery");
    };
    for _ in 0..3 {
        case.reopen();
        assert_eq!(
            case.store.commit_recovery(&recover, || false),
            Ok(CollectionReceipt::Replay(version))
        );
        assert_eq!(case.count("sessions"), 1);
        assert_eq!(case.count("open_sessions"), 0);
        assert_eq!(case.count("open_processes"), 0);
        assert!(&case.store.restore_cursor().unwrap() == base.cursor());
        assert_eq!(case.store.current_session(SESSION).unwrap().0, 0);
    }
    assert_eq!(case.count("write_requests"), 2);
    assert_eq!(totals(&mut case), (7260, 7260, 0));
    println!(
        "M5E-01 zero logs, one V0, open/processes 0, two receipts, cursor unchanged, three replay checks"
    );
    Ok(())
}

#[test]
fn m5e_02_wrong_identity_mutation_stale_and_wrong_claim_cannot_write() -> io::Result<()> {
    let mut case = Case::new()?;
    let mut bounds = case.seed_open();
    let base = case.store.collection_base().unwrap();
    let candidate = case.scan(&base);
    let e = exits(&bounds);
    let mut tampered = idle(&candidate, &scene(&bounds, &e, &d(22, 2))).unwrap();
    let OpenChange::Archive(values) = &mut tampered.change else {
        panic!("positive control");
    };
    values.start = Some(d(19, 0));
    assert!(tampered.into_update().is_err());
    let mut tampered = idle(&candidate, &scene(&bounds, &e, &d(22, 2))).unwrap();
    tampered.before.account = Some([9; 16]);
    assert!(matches!(
        RecoveryCommit::bind(
            &base,
            [tampered.into_update().unwrap()],
            [46; 16],
            utc(&d(22, 30))
        ),
        Err(StoreIssue::Conflict)
    ));
    bounds[1].identity.boot = NEXT_BOOT;
    assert!(idle(&candidate, &scene(&bounds, &e, &d(22, 2))).is_err());
    bounds[1] = case.bound(2);
    let empty = idle(&candidate, &scene(&bounds, &[], &d(22, 2))).unwrap();
    let empty = RecoveryCommit::bind(
        &base,
        [empty.into_update().unwrap()],
        [47; 16],
        utc(&d(22, 30)),
    )
    .unwrap();
    assert!(matches!(
        case.store.commit_recovery(&empty, || false),
        Ok(CollectionReceipt::Unchanged(_))
    ));
    assert_eq!(case.count("write_requests"), 0);
    let stale = recover(&case, &base, &bounds, 48);
    case.store
        .set_alias(schema::history::AliasEdit {
            request: [49; 16],
            app: APP,
            alias: Some("XXGame A"),
        })
        .unwrap();
    assert_eq!(
        case.store.commit_recovery(&stale, || false),
        Err(StoreIssue::StaleBusiness)
    );
    assert_eq!(case.count("sessions"), 0);
    assert_eq!(case.count("open_sessions"), 1);
    assert!(&case.store.restore_cursor().unwrap() == base.cursor());
    case.source.sandbox.append(
        CURRENT,
        b"[2032-01-02 22:00:00] AppID 81000101 adding PID 7103\r\n",
    )?;
    let first = case.scan(&base);
    let different = case.scan(&base);
    let bad = different.observations().next().unwrap();
    assert_eq!(
        first
            .results()
            .apply(&[bad], CollectionChange::Open(base.open()[0].clone())),
        Err(StoreIssue::UnhandledObservation)
    );
    println!(
        "M5E-02 old boot, changed start, wrong account, stale base and foreign claim rejected; empty proof unchanged"
    );
    Ok(())
}

#[test]
fn m5e_03_independent_add_moves_both_sides_in_the_same_transaction() -> io::Result<()> {
    let mut case = Case::new()?;
    let bounds = case.seed_open();
    case.source.sandbox.append(
        CURRENT,
        b"[2032-01-03 09:00:00] AppID 81000101 adding PID 7110\r\n",
    )?;
    let base = case.store.collection_base().unwrap();
    let candidate = case.scan(&base);
    let claim = candidate.observations().next().unwrap();
    let following_boot = Some(BootAnchor {
        id: NEXT_BOOT,
        recorded_utc: utc(&point(3, 8, 59)),
    });
    let scene = planning::Scene {
        following_boot,
        ..scene(&bounds, &[], &point(3, 9, 0))
    };
    let mut state = Sessions::restore(base.open().iter().cloned()).unwrap();
    let transition = pair(
        &base,
        &mut state,
        PairInput {
            observation: claim.observation(),
            generation: candidate.sources()[1].generation.unwrap(),
            sequence: 0,
            time: clock::Resolved {
                endpoint: point(3, 9, 0),
                resolution: clock::Resolution::Known,
            },
            account: None,
            instance: None,
            continuity: Continuity::Independent,
            scene: Some(&scene),
        },
        true,
    )
    .unwrap();
    let next = transition.after.unwrap();
    let next_id = next.id;
    let split = CollectionChange::Split(Box::new(Split {
        previous: transition.before.unwrap(),
        next,
        original: OriginalSession {
            id: SESSION,
            app: APP,
            account: None,
            values: transition.outcome.closed.unwrap().values,
            archived_utc_micros: utc(&point(3, 9, 1)),
            dedup_key: digest(b"original", &[&base.device(), &SESSION]).unwrap(),
        },
    }));
    let mut changes = candidate.results();
    changes.apply(&[claim], split).unwrap();
    let request = candidate.bind([50; 16], changes, vec![]).unwrap();
    assert_eq!(
        case.store.test_commit_collection(&request, |stage| {
            if let CollectionStage::SplitArchived(0) = stage {
                Err(StoreIssue::Cancelled)
            } else {
                Ok(())
            }
        }),
        Err(StoreIssue::Cancelled)
    );
    assert_eq!(case.count("sessions"), 0);
    assert_eq!(case.store.collection_base().unwrap().open()[0].id, SESSION);
    assert!(&case.store.restore_cursor().unwrap() == base.cursor());
    assert!(matches!(
        case.store.commit_collection(&request, || false),
        Ok(CollectionReceipt::Applied(_))
    ));
    assert_eq!(case.count("sessions"), 1);
    assert_eq!(case.store.collection_base().unwrap().open()[0].id, next_id);
    assert_eq!(case.store.current_session(SESSION).unwrap().0, 0);
    assert!(
        case.store
            .restore_cursor()
            .unwrap()
            .cursor(LogRole::Current)
            .unwrap()
            .position
            .offset
            > 0
    );
    println!(
        "M5E-03 intermediate archive gate hit, both sides and cursor appear together on retry"
    );
    Ok(())
}

#[test]
fn m5e_04_late_suggestion_cursor_and_receipt_are_atomic() -> io::Result<()> {
    let mut case = Case::new()?;
    case.corrected(false);
    case.source.sandbox.append(CURRENT, STOP)?;
    let base = case.store.collection_base().unwrap();
    let batch = late(&mut case, &base, 51);
    assert_eq!(
        case.store.test_commit_collection(&batch, |stage| {
            if stage == CollectionStage::Checkpoint {
                Err(StoreIssue::Cancelled)
            } else {
                Ok(())
            }
        }),
        Err(StoreIssue::Cancelled)
    );
    assert!(&case.store.restore_cursor().unwrap() == base.cursor());
    assert_eq!(case.count("recovery_suggestions"), 0);
    let CollectionReceipt::Applied(version) =
        case.store.commit_collection(&batch, || false).unwrap()
    else {
        panic!("late commit");
    };
    assert_eq!(case.count("recovery_suggestions"), 1);
    assert_eq!(case.store.current_session(SESSION).unwrap().0, 1);
    assert_eq!(
        case.store
            .restore_cursor()
            .unwrap()
            .cursor(LogRole::Current)
            .unwrap()
            .position
            .offset,
        STOP.len() as u64
    );
    assert_eq!(
        case.store.commit_collection(&batch, || false),
        Ok(CollectionReceipt::Replay(version))
    );
    case.source.sandbox.append(CURRENT, STOP)?;
    let base = case.store.collection_base().unwrap();
    let repeated = late(&mut case, &base, 52);
    assert_eq!(
        case.store.commit_collection(&repeated, || false),
        Ok(CollectionReceipt::Applied(version))
    );
    assert_eq!(case.count("recovery_suggestions"), 1);
    assert_eq!(
        case.store
            .restore_cursor()
            .unwrap()
            .cursor(LogRole::Current)
            .unwrap()
            .position
            .offset,
        2 * STOP.len() as u64
    );
    let base = case.store.collection_base().unwrap();
    let character = case.bound(1);
    let mut wrong = character;
    wrong.identity.pid += 1;
    let (_, before) = case.store.current_session(SESSION).unwrap();
    let observation = collection::log_events::parse_log_line(
        &STOP[..STOP.len() - 2],
        collection::log_events::SourceLine {
            role: LogRole::Current,
            bytes: 0..1,
            number: 1,
        },
    )
    .unwrap();
    let proof = cases::observed(wrong.identity, d(22, 8), true, 0);
    assert!(
        planning::plan_late(
            &base,
            &observation,
            &d(22, 8),
            Archived {
                owner: character.owner,
                revision: 1,
                values: &before
            },
            wrong,
            &proof
        )
        .is_err()
    );
    assert!(&case.store.restore_cursor().unwrap() == base.cursor());
    println!(
        "M5E-04 post-checkpoint rollback and retry verified, one deduplicated suggestion, wrong PID leaves cursor intact"
    );
    Ok(())
}

fn proposed(case: &mut Case) -> io::Result<[u8; 16]> {
    case.source.sandbox.append(CURRENT, STOP)?;
    let base = case.store.collection_base().unwrap();
    let batch = late(case, &base, 51);
    assert!(matches!(
        case.store.commit_collection(&batch, || false),
        Ok(CollectionReceipt::Applied(_))
    ));
    let page = case.store.suggestions_after(SESSION, None, 1).unwrap();
    assert_eq!(page.current_revision, 1);
    assert_eq!(page.entries[0].status, SuggestionStatus::Pending);
    assert!(
        case.store
            .suggestions_after(SESSION, Some(page.entries[0].id), 1)
            .unwrap()
            .entries
            .is_empty()
    );
    Ok(page.entries[0].id)
}

#[test]
fn m5e_05_pending_reject_accept_and_undo_keep_parallel_union() -> io::Result<()> {
    for action in [Decision::Reject, Decision::Accept] {
        let mut case = Case::new()?;
        case.corrected(true);
        let id = proposed(&mut case)?;
        assert_eq!(totals(&mut case), (7800, 8100, 300));
        let result = case
            .store
            .decide_suggestion(DecisionEdit {
                request: [61; 16],
                suggestion: id,
                expected_revision: 1,
                action,
            })
            .unwrap();
        if action == Decision::Reject {
            assert_eq!(result.revision, None);
            assert_eq!(totals(&mut case), (7800, 8100, 300));
            assert_eq!(
                case.store
                    .suggestions_after(SESSION, None, 1)
                    .unwrap()
                    .entries[0]
                    .status,
                SuggestionStatus::Rejected
            );
        } else {
            assert_eq!(result.revision, Some(2));
            assert_eq!(totals(&mut case), (7680, 8100, 180));
            assert_eq!(
                case.store
                    .suggestions_after(SESSION, None, 1)
                    .unwrap()
                    .entries[0]
                    .status,
                SuggestionStatus::Accepted
            );
            let undo = case
                .store
                .append_revision(RevisionEdit {
                    request: [62; 16],
                    session: SESSION,
                    expected_revision: 2,
                    change: RevisionChange::Undo,
                    reason: None,
                })
                .unwrap();
            assert_eq!(undo.revision, 3);
            assert_eq!(totals(&mut case), (7800, 8100, 300));
        }
    }
    println!(
        "M5E-05 pending/reject/accept/undo A=7800/7800/7680/7800, global=8100, overlap=300/300/180/300"
    );
    Ok(())
}

#[test]
fn m5e_06_stale_basis_competing_decisions_and_request_replay() -> io::Result<()> {
    let mut stale = Case::new()?;
    stale.corrected(false);
    let id = proposed(&mut stale)?;
    let (_, mut later) = stale.store.current_session(SESSION).unwrap();
    later.end = Some(d(22, 15));
    stale
        .store
        .append_revision(RevisionEdit {
            request: [64; 16],
            session: SESSION,
            expected_revision: 1,
            change: RevisionChange::Replace(&later),
            reason: None,
        })
        .unwrap();
    assert_eq!(
        stale
            .store
            .suggestions_after(SESSION, None, 1)
            .unwrap()
            .entries[0]
            .status,
        SuggestionStatus::Stale
    );
    assert!(
        stale
            .store
            .decide_suggestion(DecisionEdit {
                request: [65; 16],
                suggestion: id,
                expected_revision: 1,
                action: Decision::Accept,
            })
            .is_err()
    );

    let mut case = Case::new()?;
    case.corrected(false);
    let id = proposed(&mut case)?;
    let root = case.vault.parent();
    let barrier = std::sync::Barrier::new(2);
    let results = std::thread::scope(|scope| {
        let operations = [66, 67].map(|request| {
            let root = &root;
            let barrier = &barrier;
            scope.spawn(move || {
                let mut store = schema::Store::open_write(root).unwrap();
                barrier.wait();
                store.decide_suggestion(DecisionEdit {
                    request: [request; 16],
                    suggestion: id,
                    expected_revision: 1,
                    action: Decision::Accept,
                })
            })
        });
        operations.map(|task| task.join().unwrap())
    });
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert_eq!(case.store.current_session(SESSION).unwrap().0, 2);
    let winning = if results[0].is_ok() { 66 } else { 67 };
    let replay = case
        .store
        .decide_suggestion(DecisionEdit {
            request: [winning; 16],
            suggestion: id,
            expected_revision: 1,
            action: Decision::Accept,
        })
        .unwrap();
    assert_eq!(replay.revision, Some(2));
    assert_eq!(
        case.store.decide_suggestion(DecisionEdit {
            request: [winning; 16],
            suggestion: id,
            expected_revision: 1,
            action: Decision::Reject
        }),
        Err(StoreIssue::RequestConflict)
    );
    println!(
        "M5E-06 stale denied, competing accepts one revision, same-content replay and changed-request conflict"
    );
    Ok(())
}

#[test]
fn m5e_07_policy_and_estimated_time_are_independent_of_reason() -> io::Result<()> {
    let mut case = Case::new()?;
    case.corrected(false);
    let (_, mut before) = case.store.current_session(SESSION).unwrap();
    case.store
        .append_revision(RevisionEdit {
            request: [70; 16],
            session: SESSION,
            expected_revision: 1,
            change: RevisionChange::SetExcluded(true),
            reason: None,
        })
        .unwrap();
    case.store
        .append_app_policy(AppPolicyEdit {
            request: [71; 16],
            app: APP,
            expected_version: 0,
            excluded: true,
            reason: None,
        })
        .unwrap();
    before.excluded = true;
    before.end_reason = EndReason::ProcessCrash;
    before.reason_confidence = Confidence::Confirmed;
    case.store
        .add_suggestion(Suggestion {
            id: [72; 16],
            session: SESSION,
            basis_revision: 2,
            rule_version: 1,
            candidate: &before,
        })
        .unwrap();
    let decision = case
        .store
        .decide_suggestion(DecisionEdit {
            request: [73; 16],
            suggestion: [72; 16],
            expected_revision: 2,
            action: Decision::Accept,
        })
        .unwrap();
    assert_eq!(decision.revision, Some(3));
    let (_, after) = case.store.current_session(SESSION).unwrap();
    assert!(after.excluded && after.end == before.end);
    assert!(case.store.app_policy(APP, 1).unwrap().unwrap().excluded);
    let mut estimated = after;
    estimated.end = Some(d(22, 17));
    estimated.end.as_mut().unwrap().source = TimeSource::Estimated;
    case.store
        .add_suggestion(Suggestion {
            id: [74; 16],
            session: SESSION,
            basis_revision: 3,
            rule_version: 1,
            candidate: &estimated,
        })
        .unwrap();
    case.store
        .decide_suggestion(DecisionEdit {
            request: [75; 16],
            suggestion: [74; 16],
            expected_revision: 3,
            action: Decision::Accept,
        })
        .unwrap();
    let (_, effective) = case.store.current_session(SESSION).unwrap();
    assert!(matches!(
        classify_values(&effective),
        TimeValue::Estimated(_)
    ));
    assert_eq!(totals(&mut case), (0, 0, 0));
    println!(
        "M5E-07 exclusions retained, reason-only duration stable, accepted estimate still estimated"
    );
    Ok(())
}

#[test]
fn m5e_08_schema_v1_encrypted_reopen_and_verification_are_compatible() -> io::Result<()> {
    let mut case = Case::new()?;
    case.corrected(false);
    proposed(&mut case)?;
    let before = case.store.state().unwrap().data_version;
    let cursor = case.store.restore_cursor().unwrap();
    case.reopen();
    let version: i64 = case
        .store
        .test_connection()
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 2);
    schema::verification::verify_read_only(&case.vault.parent()).unwrap();
    assert_eq!(case.store.state().unwrap().data_version, before);
    assert!(case.store.restore_cursor().unwrap() == cursor);
    assert_eq!(case.count("sessions"), 1);
    assert_eq!(case.count("revisions"), 1);
    assert_eq!(case.count("recovery_suggestions"), 1);
    println!(
        "M5E-08 v2 reopened and verified read-only, history/revision/suggestion/cursor stable"
    );
    Ok(())
}

#[test]
fn m5e_09_uncertain_recovery_resolves_only_against_a_fresh_connection() -> io::Result<()> {
    for committed in [false, true] {
        let mut case = Case::new()?;
        let bounds = case.seed_open();
        let base = case.store.collection_base().unwrap();
        let pending = recover(&case, &base, &bounds, 79);
        assert_eq!(
            case.store.test_commit_recovery(&pending, |stage| {
                if stage
                    == if committed {
                        CollectionStage::Committed
                    } else {
                        CollectionStage::Receipt
                    }
                {
                    Err(StoreIssue::CommitUncertain)
                } else {
                    Ok(())
                }
            }),
            Err(StoreIssue::CommitUncertain)
        );
        assert_eq!(
            case.store.resolve_recovery(&pending),
            Err(StoreIssue::CommitUncertain)
        );
        case.reopen();
        let resolved = case.store.resolve_recovery(&pending).unwrap();
        if committed {
            assert!(matches!(resolved, CollectionResolution::Committed(_)));
            assert_eq!(case.count("sessions"), 1);
        } else {
            assert_eq!(resolved, CollectionResolution::Retry);
            assert_eq!(case.count("sessions"), 0);
            assert_eq!(case.count("open_sessions"), 1);
            assert!(matches!(
                case.store.commit_recovery(&pending, || false),
                Ok(CollectionReceipt::Applied(_))
            ));
        }
        assert_eq!(case.count("sessions"), 1);
        assert_eq!(case.count("open_sessions"), 0);
        assert_eq!(case.count("write_requests"), 1);
        assert!(&case.store.restore_cursor().unwrap() == base.cursor());
        assert_eq!(totals(&mut case), (7260, 7260, 0));
    }
    println!(
        "M5E-09 pre/post uncertain outcomes, fresh resolve, one receipt and 7260 s, mixed states 0"
    );
    Ok(())
}
