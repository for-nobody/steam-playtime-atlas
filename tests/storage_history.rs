#![cfg(windows)]
#![allow(
    dead_code,
    reason = "This fixture imports the store to test its history contracts"
)]

#[path = "../src/storage/access.rs"]
mod access;
#[path = "../src/storage/bootstrap.rs"]
mod bootstrap;
#[path = "../src/collection/mod.rs"]
pub mod collection;
#[path = "../src/storage/domain.rs"]
mod domain;
#[path = "../src/storage/engine.rs"]
mod engine;
#[path = "support/history_guards.rs"]
mod history_guards;
#[path = "../src/storage/keys.rs"]
mod keys;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "../src/storage/schema.rs"]
mod schema;
#[path = "support/storage.rs"]
mod storage;
pub use steam_playtime_atlas::lifecycle;

use collection::log_events::{AppIdentity, LocalTimestamp};
use domain::{
    Completeness, Confidence, EndReason, Endpoint, Game, LocalClock, NameOrigin, OriginalSession,
    Precision, SessionValues, TimeSource, ZoneKind,
};
use rusqlite::Connection;
use schema::history::{
    AliasEdit, AppPolicyEdit, Decision, DecisionEdit, Operation, RevisionChange, RevisionEdit,
    RevisionResult, Suggestion,
};
use schema::{Store, StoreIssue};
use std::io;
use std::sync::{Arc, Barrier};
use std::time::{SystemTime, UNIX_EPOCH};
use storage::Fixture;

const APP: AppIdentity = AppIdentity::Steam(81_000_101);
const TWENTY_UTC: i64 = 1_730_649_600_000_000; // 2024-11-03 16:00 UTC, local offset +04:00.
const HOUR: i64 = 3_600_000_000;

fn endpoint(hour: u8, minute: u8) -> Endpoint {
    Endpoint {
        local: Some(LocalClock {
            time: LocalTimestamp {
                year: 2024,
                month: 11,
                day: 3,
                hour,
                minute,
                second: 0,
            },
            microsecond: 0,
        }),
        utc_micros: Some(
            TWENTY_UTC + (i64::from(hour) - 20) * HOUR + i64::from(minute) * HOUR / 60,
        ),
        offset_minutes: Some(240),
        zone: Some((ZoneKind::Iana, "Etc/GMT-4".to_owned())),
        daylight: Some(false),
        precision: Precision::Second,
        source: if hour == 20 {
            TimeSource::Observed
        } else {
            TimeSource::UserConfirmed
        },
    }
}

fn original(id: u8) -> OriginalSession {
    OriginalSession {
        id: [id; 16],
        app: APP,
        account: Some([0xA1; 16]),
        dedup_key: [id; 32],
        archived_utc_micros: TWENTY_UTC,
        values: SessionValues {
            start: Some(endpoint(20, 0)),
            end: None,
            last_reliable: Some(endpoint(20, 0)),
            completeness: Completeness::MissingEnd,
            end_reason: EndReason::Unknown,
            reason_confidence: Confidence::Unknown,
            excluded: false,
        },
    }
}

fn ending(hour: u8, minute: u8) -> SessionValues {
    let mut values = original(1).values;
    values.end = Some(endpoint(hour, minute));
    values.completeness = Completeness::Complete;
    values
}

fn initial() -> io::Result<(Fixture, Store)> {
    let fixture = Fixture::new()?;
    let mut store = fixture.initial();
    store
        .insert_game(&Game {
            app: APP,
            known_name: Some(("XXGame".into(), NameOrigin::Manifest)),
            alias: None,
        })
        .unwrap();
    store.append_original(&original(1)).unwrap();
    Ok((fixture, store))
}

fn edit(id: u8, parent: i64, change: RevisionChange<'_>) -> RevisionEdit<'_> {
    RevisionEdit {
        request: [id; 16],
        session: [1; 16],
        expected_revision: parent,
        change,
        reason: None,
    }
}

fn replace(store: &mut Store, id: u8, parent: i64, values: &SessionValues) -> RevisionResult {
    store
        .append_revision(edit(id, parent, RevisionChange::Replace(values)))
        .unwrap()
}

fn count(db: &Connection, table: &str) -> i64 {
    db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
        row.get(0)
    })
    .unwrap()
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_micros()
        .try_into()
        .unwrap()
}

#[test]
fn m3d_01_versions_survive_reopen_with_actual_before_values() -> io::Result<()> {
    let (fixture, mut store) = initial()?;
    let v0 = original(1).values;
    let v1 = ending(23, 0);
    let v2 = ending(23, 30);
    let start = now();
    for (number, action, operation, before, after, reason) in [
        (
            1,
            RevisionChange::Replace(&v1),
            Operation::Replace,
            &v0,
            &v1,
            Some("XXGame confirmation"),
        ),
        (
            2,
            RevisionChange::Replace(&v2),
            Operation::Replace,
            &v1,
            &v2,
            Some("XXGame second review"),
        ),
        (3, RevisionChange::Undo, Operation::Undo, &v2, &v1, None),
    ] {
        let id = number as u8 + 10;
        let result = store
            .append_revision(RevisionEdit {
                reason,
                ..edit(id, number - 1, action)
            })
            .unwrap();
        assert_eq!(
            result,
            RevisionResult {
                revision: number,
                data_version: number + 1
            }
        );
        drop(store);
        let mut reader = Store::open_read_only(&fixture.parent()).unwrap();
        let revision = reader.revision([1; 16], number).unwrap();
        assert_eq!(
            (revision.parent, revision.operation, revision.request),
            (number - 1, operation, [id; 16])
        );
        assert!(revision.before == *before && revision.after == *after);
        assert!(revision.reason.as_deref() == reason);
        assert!((start..=now()).contains(&revision.modified_utc_micros));
        assert!(reader.current_session([1; 16]).unwrap() == (number, after.clone()));
        let rows = reader
            .history_snapshot()
            .unwrap()
            .page_after(None, 2)
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].original == original(1));
        store = Store::open_write(&fixture.parent()).unwrap();
    }
    assert_eq!(count(store.test_connection(), "revisions"), 3);
    assert_eq!(
        store
            .append_revision(edit(14, 3, RevisionChange::RestoreOriginal))
            .unwrap()
            .revision,
        4
    );
    let restored = store.revision([1; 16], 4).unwrap();
    assert_eq!(restored.operation, Operation::RestoreOriginal);
    assert!(restored.before == v1 && restored.after == v0);
    assert!(store.current_session([1; 16]).unwrap() == (4, v0));
    assert_eq!(
        store
            .append_revision(edit(15, 4, RevisionChange::SetExcluded(true)))
            .unwrap()
            .revision,
        5
    );
    assert!(store.current_session([1; 16]).unwrap().1.excluded);
    assert_eq!(
        store
            .append_revision(edit(16, 5, RevisionChange::Undo))
            .unwrap()
            .revision,
        6
    );
    assert!(!store.current_session([1; 16]).unwrap().1.excluded);
    println!(
        "M3D-01 originals=1 fixed_revisions=3 reopen=3 effective=23:00 original_missing_end=true parent_before_after_utc_reason=true restore=1 exclude_undo=1"
    );
    Ok(())
}

#[test]
fn m3d_04_replay_returns_original_receipt_and_conflicts_do_not_write() -> io::Result<()> {
    let (fixture, mut store) = initial()?;
    let v1 = ending(23, 0);
    let v2 = ending(23, 30);
    let v1_result = replace(&mut store, 11, 0, &v1);
    assert_eq!(replace(&mut store, 11, 0, &v1), v1_result);
    assert_eq!(store.state().unwrap().data_version, 2);
    replace(&mut store, 12, 1, &v2);
    drop(store);
    let mut store = Store::open_write(&fixture.parent()).unwrap();
    assert_eq!(replace(&mut store, 11, 0, &v1), v1_result);
    assert_eq!(
        store.append_revision(edit(11, 0, RevisionChange::Replace(&v2))),
        Err(StoreIssue::RequestConflict)
    );
    assert_eq!(
        store.append_revision(RevisionEdit {
            reason: Some(""),
            ..edit(11, 0, RevisionChange::Replace(&v1))
        }),
        Err(StoreIssue::RequestConflict)
    );
    assert_eq!(
        store.append_app_policy(AppPolicyEdit {
            request: [11; 16],
            app: APP,
            expected_version: 0,
            excluded: true,
            reason: None,
        }),
        Err(StoreIssue::RequestConflict)
    );
    assert_eq!(
        store.append_revision(edit(13, 1, RevisionChange::Undo)),
        Err(StoreIssue::StaleParent)
    );
    assert_eq!(store.state().unwrap().data_version, 3);
    assert_eq!(count(store.test_connection(), "revisions"), 2);
    assert_eq!(count(store.test_connection(), "write_requests"), 2);
    assert_eq!(count(store.test_connection(), "session_values"), 3);
    println!("M3D-04 replay=2 conflicts=3 stale=1 revisions=2 requests=2 values=3 data_version=3");
    Ok(())
}

#[test]
fn m3d_05_two_writers_share_a_parent_and_only_one_can_append() -> io::Result<()> {
    let (fixture, mut store) = initial()?;
    let v1 = ending(23, 0);
    replace(&mut store, 11, 0, &v1);
    drop(store);
    let barrier = Arc::new(Barrier::new(3));
    let results = std::thread::scope(|scope| {
        let mut workers = Vec::new();
        for (id, minute) in [(12, 15), (13, 30)] {
            let parent = fixture.parent();
            let barrier = Arc::clone(&barrier);
            workers.push(scope.spawn(move || {
                let mut store = Store::open_write(&parent).unwrap();
                // The client can claim it saw this value, but RevisionEdit has no
                // before field and can only supply its version and proposed result.
                let client_before = ending(22, 30);
                let after = ending(23, minute);
                barrier.wait();
                let result = store.append_revision(edit(id, 1, RevisionChange::Replace(&after)));
                (result, id, client_before, after)
            }));
        }
        barrier.wait();
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(
        results
            .iter()
            .filter(|(result, _, _, _)| *result == Err(StoreIssue::StaleParent))
            .count(),
        1
    );
    let (result, id, client_before, after) = results
        .iter()
        .find(|(result, _, _, _)| result.is_ok())
        .unwrap();
    assert_eq!(
        *result,
        Ok(RevisionResult {
            revision: 2,
            data_version: 3
        })
    );
    let mut reader = Store::open_read_only(&fixture.parent()).unwrap();
    let revision = reader.revision([1; 16], 2).unwrap();
    assert_eq!((revision.parent, revision.request), (1, [*id; 16]));
    assert!(revision.before == v1 && revision.before != *client_before && revision.after == *after);
    assert_eq!(
        reader.revision([1; 16], 3).err(),
        Some(StoreIssue::NotFound)
    );
    assert_eq!(count(reader.test_connection(), "revisions"), 2);
    assert_eq!(count(reader.test_connection(), "write_requests"), 2);
    println!(
        "M3D-05 writers=2 committed=1 stale=1 parent=1 latest=2 before_from_database=true client_before_ignored=true"
    );
    Ok(())
}

#[test]
fn m3d_06_recovery_and_decisions_are_separate_and_acceptance_is_atomic() -> io::Result<()> {
    let (fixture, mut store) = initial()?;
    let v1 = ending(23, 0);
    replace(&mut store, 11, 0, &v1);
    let candidate_a = ending(23, 10);
    let candidate_b = ending(23, 20);
    let candidate_c = ending(23, 30);
    let suggestion = |id, values| Suggestion {
        id: [id; 16],
        session: [1; 16],
        basis_revision: 1,
        rule_version: 1,
        candidate: values,
    };
    let decision = |id, suggestion, action| DecisionEdit {
        request: [id; 16],
        suggestion: [suggestion; 16],
        expected_revision: 1,
        action,
    };
    assert_eq!(
        store.add_suggestion(suggestion(21, &v1)),
        Err(StoreIssue::NoChange)
    );
    assert_eq!(
        store.add_suggestion(suggestion(21, &candidate_a)).unwrap(),
        [21; 16]
    );
    assert_eq!(
        store.add_suggestion(suggestion(22, &candidate_a)).unwrap(),
        [21; 16]
    );
    assert_eq!(
        store.add_suggestion(suggestion(21, &candidate_b)),
        Err(StoreIssue::Conflict)
    );
    assert!(store.current_session([1; 16]).unwrap() == (1, v1.clone()));
    let rejected = store
        .decide_suggestion(decision(30, 21, Decision::Reject))
        .unwrap();
    assert_eq!((rejected.decision_number, rejected.revision), (1, None));
    assert!(store.current_session([1; 16]).unwrap() == (1, v1.clone()));
    assert_eq!(
        store.add_suggestion(suggestion(22, &candidate_b)).unwrap(),
        [22; 16]
    );
    assert_eq!(
        store.add_suggestion(suggestion(23, &candidate_c)).unwrap(),
        [23; 16]
    );
    let before = store.state().unwrap().data_version;
    store.test_connection().commit_hook(Some(|| true)).unwrap();
    assert_eq!(
        store
            .decide_suggestion(decision(31, 22, Decision::Accept))
            .err(),
        Some(StoreIssue::Query)
    );
    store
        .test_connection()
        .commit_hook(None::<fn() -> bool>)
        .unwrap();
    drop(store);
    let mut store = Store::open_write(&fixture.parent()).unwrap();
    assert_eq!(store.state().unwrap().data_version, before);
    assert_eq!(count(store.test_connection(), "suggestion_decisions"), 1);
    assert_eq!(count(store.test_connection(), "revisions"), 1);
    assert_eq!(count(store.test_connection(), "write_requests"), 2);
    assert!(store.current_session([1; 16]).unwrap() == (1, v1.clone()));
    let accepted = store
        .decide_suggestion(decision(31, 22, Decision::Accept))
        .unwrap();
    assert_eq!(
        (
            accepted.decision_number,
            accepted.revision,
            accepted.data_version
        ),
        (1, Some(2), before as i64 + 1)
    );
    assert_eq!(
        store
            .decide_suggestion(decision(31, 22, Decision::Accept))
            .unwrap(),
        accepted
    );
    assert_eq!(
        store
            .decide_suggestion(decision(30, 21, Decision::Reject))
            .unwrap(),
        rejected
    );
    assert_eq!(
        store.decide_suggestion(decision(32, 23, Decision::Accept)),
        Err(StoreIssue::StaleParent)
    );
    assert_eq!(
        store.add_suggestion(suggestion(26, &candidate_b)).unwrap(),
        [22; 16]
    );
    assert_eq!(
        store.add_suggestion(suggestion(26, &ending(23, 45))),
        Err(StoreIssue::StaleParent)
    );
    drop(store);
    let mut reader = Store::open_read_only(&fixture.parent()).unwrap();
    let accepted_revision = reader.revision([1; 16], 2).unwrap();
    assert!(accepted_revision.before == v1 && accepted_revision.after == candidate_b);
    assert_eq!(accepted_revision.operation, Operation::AcceptSuggestion);
    assert_eq!(accepted_revision.request, [31; 16]);
    assert_eq!(count(reader.test_connection(), "suggestion_decisions"), 2);
    assert_eq!(count(reader.test_connection(), "recovery_suggestions"), 3);
    assert_eq!(count(reader.test_connection(), "revisions"), 2);
    assert_eq!(
        reader.state().unwrap().data_version,
        accepted.data_version as u64
    );
    println!(
        "M3D-06 no_change=1 dedup=2 reject=1 accept=1 stale=2 acceptance_replay=1 commit_failure_rolled_back=true suggestions=3 decisions=2 revisions=2"
    );
    Ok(())
}

#[test]
fn m3d_07_archive_policy_and_alias_preserve_the_original_identity() -> io::Result<()> {
    let (fixture, mut store) = initial()?;
    let v1 = ending(23, 0);
    replace(&mut store, 11, 0, &v1);
    let version = store.state().unwrap().data_version;
    assert!(
        store.append_original(&original(1)).unwrap()
            == store.append_original(&original(1)).unwrap()
    );
    let mut conflict = original(2);
    conflict.dedup_key = original(1).dedup_key;
    assert_eq!(
        store.append_original(&conflict).err(),
        Some(StoreIssue::Conflict)
    );
    let mut conflict = original(1);
    conflict.values = ending(23, 30);
    assert_eq!(
        store.append_original(&conflict).err(),
        Some(StoreIssue::Conflict)
    );
    let mut conflict = original(1);
    conflict.archived_utc_micros += 1;
    assert_eq!(
        store.append_original(&conflict).err(),
        Some(StoreIssue::Conflict)
    );
    assert_eq!(store.state().unwrap().data_version, version);
    let policy = |id, expected_version, excluded| AppPolicyEdit {
        request: [id; 16],
        app: APP,
        expected_version,
        excluded,
        reason: Some("XXGame review"),
    };
    let excluded = store.append_app_policy(policy(21, 0, true)).unwrap();
    let restored = store.append_app_policy(policy(22, 1, false)).unwrap();
    assert_eq!(
        store.append_app_policy(policy(21, 0, true)).unwrap(),
        excluded
    );
    assert_eq!(
        store.append_app_policy(policy(23, 1, true)),
        Err(StoreIssue::StaleParent)
    );
    assert_eq!(
        store.append_app_policy(policy(23, 2, false)),
        Err(StoreIssue::NoChange)
    );
    let alias = |id, alias| AliasEdit {
        request: [id; 16],
        app: APP,
        alias,
    };
    let alias_version = store
        .set_alias(alias(31, Some("XXGame layered label")))
        .unwrap();
    assert_eq!(alias_version, restored + 1);
    assert_eq!(
        store
            .set_alias(alias(31, Some("XXGame layered label")))
            .unwrap(),
        alias_version
    );
    assert_eq!(
        store.set_alias(alias(31, None)),
        Err(StoreIssue::RequestConflict)
    );
    assert_eq!(store.set_alias(alias(32, None)).unwrap(), alias_version + 1);
    assert_eq!(
        store
            .set_alias(alias(31, Some("XXGame layered label")))
            .unwrap(),
        alias_version
    );
    store.set_alias(alias(33, Some("XXGame alias"))).unwrap();
    drop(store);
    let mut reader = Store::open_read_only(&fixture.parent()).unwrap();
    let game = reader.game(APP).unwrap().unwrap();
    assert!(game.app == APP && game.known_name == Some(("XXGame".into(), NameOrigin::Manifest)));
    assert!(game.alias.as_deref() == Some("XXGame alias"));
    for (version, id, before, after) in [(1, 21, false, true), (2, 22, true, false)] {
        let row = reader.app_policy(APP, version).unwrap().unwrap();
        assert_eq!(
            (row.version, row.request, row.before_excluded, row.excluded),
            (version, [id; 16], before, after)
        );
        assert!(row.reason.as_deref() == Some("XXGame review") && row.modified_utc_micros > 0);
    }
    assert!(reader.current_session([1; 16]).unwrap() == (1, v1));
    let rows = reader
        .history_snapshot()
        .unwrap()
        .page_after(None, 2)
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].original == original(1));
    println!(
        "M3D-07 archive_replay=2 archive_conflicts=3 originals=1 revisions=1 policy_records=2 alias_changes=3 alias_replay=2 identity_unchanged=true"
    );
    Ok(())
}

#[test]
fn m3d_08_business_text_round_trips_without_diagnostic_values() -> io::Result<()> {
    const REASON: &str = "XXGame 合成 </script> ' \" \\ \r\n --";
    let (fixture, mut store) = initial()?;
    let v1 = ending(23, 0);
    let v2 = ending(23, 30);
    let v3 = ending(23, 45);
    store
        .append_revision(RevisionEdit {
            reason: Some(REASON),
            ..edit(11, 0, RevisionChange::Replace(&v1))
        })
        .unwrap();
    store
        .append_revision(RevisionEdit {
            reason: Some(""),
            ..edit(12, 1, RevisionChange::Replace(&v2))
        })
        .unwrap();
    replace(&mut store, 13, 2, &v3);
    store
        .set_alias(AliasEdit {
            request: [41; 16],
            app: APP,
            alias: Some(REASON),
        })
        .unwrap();
    let unsafe_reason = format!("{REASON}\0tail");
    let rejected = store
        .append_revision(RevisionEdit {
            reason: Some(&unsafe_reason),
            ..edit(14, 3, RevisionChange::Undo)
        })
        .unwrap_err();
    assert_eq!(format!("{rejected:?}"), "InvalidInput");
    let long_reason = "x".repeat(4097);
    assert_eq!(
        store.append_revision(RevisionEdit {
            reason: Some(&long_reason),
            ..edit(14, 3, RevisionChange::Undo)
        }),
        Err(StoreIssue::InvalidInput)
    );
    assert_eq!(store.state().unwrap().data_version, 5);
    drop(store);
    let mut reader = Store::open_read_only(&fixture.parent()).unwrap();
    for (revision, reason) in [(1, Some(REASON)), (2, Some("")), (3, None)] {
        assert!(
            reader
                .revision([1; 16], revision)
                .unwrap()
                .reason
                .as_deref()
                == reason
        );
    }
    assert!(reader.game(APP).unwrap().unwrap().alias.as_deref() == Some(REASON));
    assert_eq!(
        reader.append_revision(edit(14, 3, RevisionChange::Undo)),
        Err(StoreIssue::ReadOnly)
    );
    assert!(
        reader
            .test_connection()
            .prepare("UPDATE games SET alias=NULL")
            .is_err()
    );
    let found: i64 = reader
        .test_connection()
        .query_row(
            "SELECT count(*) FROM write_requests WHERE length(content_digest)=32
         AND instr(content_digest,?1)=0",
            [REASON.as_bytes()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(found, 4);
    println!(
        "M3D-08 text_roundtrips=2 empty_and_absent_distinct=true invalid_text=2 read_only_rejections=2 digest_only_requests=4 diagnostic_value_matches=0"
    );
    Ok(())
}
