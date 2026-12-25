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
pub use steam_playtime_atlas::{lifecycle, resident};
#[path = "support/commit_worker.rs"]
mod commit_worker;
#[path = "support/edit_cases.rs"]
mod edit_cases;
#[path = "support/m10.rs"]
mod m10;
#[path = "support/m11_authority.rs"]
mod m11_authority;
#[path = "../src/report/mod.rs"]
mod report;
#[path = "support/report_cases.rs"]
mod report_cases;
#[path = "support/report_fixture.rs"]
mod report_fixture;
pub(crate) use storage::{domain, schema};
pub(crate) use timing::clock;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "support/clock.rs"]
mod synthetic_clock;
#[path = "support/storage.rs"]
mod vault;
#[path = "support/writer.rs"]
mod writer;

use clock::{Evidence, resolve};
use collection::log_events::AppIdentity;
use collection::pipeline::Coverage;
use domain::{
    Completeness, Confidence, EndReason, Endpoint, Game, NameOrigin, OriginalSession, Precision,
    SessionValues, TimeSource,
};
use schema::history::{
    AliasEdit, AppPolicyEdit, Decision, DecisionEdit, RevisionChange, RevisionEdit, Suggestion,
};
use schema::{Store, StoreIssue};
use std::collections::BTreeMap;
use std::io;
use std::time::Duration;
use synthetic_clock::{SyntheticRules, local};
use timing::snapshot::{self, OpenValue, Snapshot, Span, TimeValue, Uncertainty};
use vault::Fixture;
use writer::{APP, image};

fn point(hour: u8, minute: u8) -> Endpoint {
    resolve(
        local(2032, 1, 2, hour, minute),
        Precision::Second,
        Evidence {
            utc: None,
            offset: Some(600),
            zone: None,
            source: TimeSource::Observed,
        },
        &SyntheticRules,
    )
    .unwrap()
    .endpoint
}

fn utc(hour: u8, minute: u8) -> i64 {
    point(hour, minute).utc_micros.unwrap()
}

fn id(n: u16) -> [u8; 16] {
    let mut id = [0; 16];
    id[..2].copy_from_slice(&n.to_be_bytes());
    id
}

fn store() -> io::Result<(Fixture, Store)> {
    let fixture = Fixture::new()?;
    let mut store = fixture.initial();
    store
        .insert_game(&Game {
            app: APP,
            known_name: Some(("XXGame".to_string(), NameOrigin::Manifest)),
            alias: None,
        })
        .unwrap();
    Ok((fixture, store))
}

fn sample(n: u16, end: Option<Endpoint>) -> OriginalSession {
    let mut row = writer::original(id(n));
    row.dedup_key[..16].copy_from_slice(&id(n));
    row.values.start = Some(point(20, 0));
    row.values.completeness = if end.is_some() {
        Completeness::Complete
    } else {
        Completeness::MissingEnd
    };
    row.values.end = end;
    row
}

fn amended(base: &SessionValues, end: Endpoint) -> SessionValues {
    SessionValues {
        end: Some(end),
        completeness: Completeness::Complete,
        ..base.clone()
    }
}

fn revision(store: &mut Store, session: u16, request: u8, parent: i64, change: RevisionChange<'_>) {
    store
        .append_revision(RevisionEdit {
            request: [request; 16],
            session: id(session),
            expected_revision: parent,
            change,
            reason: None,
        })
        .unwrap();
}

fn view(store: &mut Store) -> Snapshot {
    snapshot::read(
        store,
        utc(23, 59),
        Some(Coverage::Complete),
        &BTreeMap::new(),
        32,
    )
    .unwrap()
}

fn seconds(view: &Snapshot) -> Option<i64> {
    assert_eq!(view.archived.len(), 1);
    view.archived[0]
        .formal()
        .map(|span| span.micros() / 1_000_000)
}

#[test]
fn m4d_01_current_value_uses_the_latest_successful_revision() -> io::Result<()> {
    let (_fixture, mut store) = store()?;
    let initial = sample(1, None);
    store.append_original(&initial).unwrap();
    assert_eq!(seconds(&view(&mut store)), None);
    let first = amended(&initial.values, point(23, 0));
    revision(&mut store, 1, 1, 0, RevisionChange::Replace(&first));
    assert_eq!(seconds(&view(&mut store)), Some(10800));
    let second = amended(&initial.values, point(23, 30));
    revision(&mut store, 1, 2, 1, RevisionChange::Replace(&second));
    assert_eq!(seconds(&view(&mut store)), Some(12600));
    revision(&mut store, 1, 3, 2, RevisionChange::Undo);
    let current = view(&mut store);
    assert_eq!(seconds(&current), Some(10800));
    assert_eq!(current.archived[0].row.revision, 3);
    assert!(
        store
            .history_snapshot()
            .unwrap()
            .page_after(None, 1)
            .unwrap()[0]
            .original
            == initial
    );
    println!("M4D-01 formal_seconds=unknown,10800,12600,10800 revision=3 original_unchanged=true");
    Ok(())
}

#[test]
fn m4d_02_window_selection_uses_current_boundaries_and_original_restoration() -> io::Result<()> {
    let (_fixture, mut store) = store()?;
    let initial = sample(1, None);
    store.append_original(&initial).unwrap();
    let window = Span::new(utc(22, 0), utc(23, 0)).unwrap();
    for (version, end, expected) in [(0, 21, None), (1, 23, Some(3600)), (2, 21, None)] {
        if version == 2 {
            let mut moved = amended(&initial.values, point(23, 59));
            moved.start = Some(point(23, 30));
            revision(&mut store, 1, 3, version, RevisionChange::Replace(&moved));
        } else {
            let change = amended(&initial.values, point(end, 0));
            revision(
                &mut store,
                1,
                version as u8 + 1,
                version,
                RevisionChange::Replace(&change),
            );
        }
        let current = view(&mut store);
        assert_eq!(
            current.archived[0]
                .formal()
                .and_then(|span| span.within(window))
                .map(|span| span.micros() / 1_000_000),
            expected
        );
    }
    revision(&mut store, 1, 4, 3, RevisionChange::RestoreOriginal);
    assert_eq!(
        view(&mut store).archived[0].time,
        TimeValue::Unknown(Uncertainty::MissingEnd)
    );
    println!("M4D-02 window_seconds=none,3600,none restore_original=unknown");
    Ok(())
}

#[test]
fn m4d_03_only_accepting_suggestions_changes_effective_time() -> io::Result<()> {
    for action in [Decision::Reject, Decision::Accept] {
        let (_fixture, mut store) = store()?;
        let initial = sample(1, Some(point(22, 0)));
        store.append_original(&initial).unwrap();
        let corrected = amended(&initial.values, point(22, 10));
        revision(&mut store, 1, 1, 0, RevisionChange::Replace(&corrected));
        let candidate = amended(&initial.values, point(22, 8));
        store
            .add_suggestion(Suggestion {
                id: [2; 16],
                session: id(1),
                basis_revision: 1,
                rule_version: 1,
                candidate: &candidate,
            })
            .unwrap();
        assert_eq!(seconds(&view(&mut store)), Some(7800));
        let applied = store
            .decide_suggestion(DecisionEdit {
                request: [3; 16],
                suggestion: [2; 16],
                expected_revision: 1,
                action,
            })
            .unwrap();
        let current = view(&mut store);
        if action == Decision::Accept {
            assert_eq!(seconds(&current), Some(7680));
            assert_eq!(applied.revision, Some(2));
        } else {
            assert_eq!(seconds(&current), Some(7800));
            assert_eq!(current.archived[0].row.revision, 1);
            assert_eq!(applied.revision, None);
        }
    }
    println!("M4D-03 baseline=7800 rejected=7800 accepted=7680 new_revisions=1");
    Ok(())
}

#[test]
fn m4d_04_excluding_app_and_session_are_independent() -> io::Result<()> {
    let (_fixture, mut store) = store()?;
    for id in [1, 2] {
        store
            .append_original(&sample(id, Some(point(21, 0))))
            .unwrap();
    }
    let counted = |s: &mut Store| {
        view(s)
            .archived
            .iter()
            .filter(|row| row.formal().is_some())
            .count()
    };
    revision(&mut store, 1, 1, 0, RevisionChange::SetExcluded(true));
    assert_eq!(counted(&mut store), 1);
    store
        .append_app_policy(AppPolicyEdit {
            request: [2; 16],
            app: APP,
            expected_version: 0,
            excluded: true,
            reason: None,
        })
        .unwrap();
    let both = view(&mut store);
    assert!(both.archived[0].row.values.excluded && both.archived[0].row.presentation.excluded);
    assert_eq!(counted(&mut store), 0);
    revision(&mut store, 1, 3, 1, RevisionChange::SetExcluded(false));
    assert_eq!(counted(&mut store), 0);
    store
        .append_app_policy(AppPolicyEdit {
            request: [4; 16],
            app: APP,
            expected_version: 1,
            excluded: false,
            reason: None,
        })
        .unwrap();
    assert_eq!(counted(&mut store), 2);
    println!("M4D-04 effective_counts=1,0,0,2");
    Ok(())
}

#[test]
fn m4d_05_clock_reliability_and_end_reason_are_independent() -> io::Result<()> {
    let (_fixture, mut store) = store()?;
    for (index, time_source) in [
        TimeSource::Recovered,
        TimeSource::UserConfirmed,
        TimeSource::Observed,
        TimeSource::Observed,
        TimeSource::Estimated,
        TimeSource::Unknown,
    ]
    .into_iter()
    .enumerate()
    {
        let mut finish = point(21, 0);
        finish.source = time_source;
        let mut row = sample(index as u16 + 1, Some(finish));
        if index == 3 {
            row.values.end_reason = EndReason::ProcessCrash;
            row.values.reason_confidence = Confidence::Confirmed;
        }
        store.append_original(&row).unwrap();
    }
    let mut unknown = point(21, 0);
    unknown.utc_micros = None;
    store.append_original(&sample(7, Some(unknown))).unwrap();
    let mut reversed = sample(8, Some(point(19, 0)));
    reversed.values.completeness = Completeness::Conflict;
    store.append_original(&reversed).unwrap();
    store.append_original(&sample(9, None)).unwrap();
    let snap = view(&mut store);
    assert!(
        snap.archived[..4]
            .iter()
            .all(|record| record.formal().is_some())
    );
    assert!(matches!(
        snap.archived[4].time,
        TimeValue::Estimated(Some(_))
    ));
    for (index, reason) in [
        (5, Uncertainty::Unreliable),
        (6, Uncertainty::UtcUnresolved),
        (7, Uncertainty::Conflict),
        (8, Uncertainty::MissingEnd),
    ] {
        assert_eq!(snap.archived[index].time, TimeValue::Unknown(reason));
        assert!(snap.archived[index].formal().is_none());
    }
    println!("M4D-05 formal=4 estimated=1 unreliable=1 utc_unresolved=1 conflict=1 missing_end=1");
    Ok(())
}

#[test]
fn m4d_06_empty_unknown_zero_and_live_evidence_are_distinct() -> io::Result<()> {
    let (_fixture, mut store) = store()?;
    let empty = view(&mut store);
    assert!(empty.archived.is_empty() && empty.open.is_empty());
    assert_eq!(empty.coverage, Some(Coverage::Complete));
    assert_eq!(
        snapshot::read(&mut store, utc(21, 0), None, &BTreeMap::new(), 4)
            .unwrap()
            .coverage,
        None
    );
    store.append_original(&sample(1, None)).unwrap();
    assert_eq!(seconds(&view(&mut store)), None);
    store
        .append_original(&sample(2, Some(point(20, 0))))
        .unwrap();
    let mut open = writer::open(id(3));
    open.start = Some(point(20, 0));
    open.last_reliable = None;
    store
        .test_runtime_write()
        .unwrap()
        .stage_open(&open)
        .unwrap()
        .commit()
        .unwrap();
    let pending = view(&mut store);
    assert_eq!(pending.archived[1].formal().unwrap().micros(), 0);
    assert_eq!(pending.open[0].time, OpenValue::Pending);
    let live = snapshot::read(
        &mut store,
        utc(21, 0),
        None,
        &BTreeMap::from([(id(3), utc(21, 5))]),
        2,
    )
    .unwrap();
    assert_eq!(
        live.open[0].time,
        OpenValue::Provisional(Span::new(utc(20, 0), utc(21, 0)).unwrap())
    );
    assert_eq!(live.cutoff_utc, utc(21, 0));
    println!("M4D-06 empty=1 unknown_coverage=1 pending=1 zero=1 provisional_s=3600");
    Ok(())
}

#[test]
fn m4d_07_paging_is_stable_and_each_policy_or_revision_has_one_row() -> io::Result<()> {
    let (_fixture, mut store) = store()?;
    for i in 1..=257 {
        store
            .append_original(&sample(i, Some(point(21, 0))))
            .unwrap();
    }
    let baseline = sample(1, Some(point(21, 0)));
    let replaced = amended(&baseline.values, point(22, 10));
    revision(&mut store, 1, 1, 0, RevisionChange::Replace(&replaced));
    let other = amended(&baseline.values, point(22, 8));
    for (n, values) in [(2, &baseline.values), (3, &other)] {
        store
            .add_suggestion(Suggestion {
                id: [n; 16],
                session: id(1),
                basis_revision: 1,
                rule_version: 1,
                candidate: values,
            })
            .unwrap();
    }
    for size in [1, 256] {
        let page = snapshot::read(&mut store, utc(23, 0), None, &BTreeMap::new(), size).unwrap();
        assert_eq!(page.archived.len(), 257);
        for (index, record) in page.archived.iter().enumerate() {
            assert_eq!(record.row.id, id(index as u16 + 1));
            let (head, reference) = store.current_session(record.row.id).unwrap();
            assert!(record.row.values == reference && head == record.row.revision);
        }
    }
    for size in [0, 257] {
        assert_eq!(
            snapshot::read(&mut store, utc(23, 0), None, &BTreeMap::new(), size).err(),
            Some(StoreIssue::InvalidInput)
        );
    }
    println!("M4D-07 rows=257 page_sizes=1,256 static_comparisons=514 bad_sizes=2");
    Ok(())
}

#[test]
fn m4d_08_versions_and_names_do_not_change_within_the_read_snapshot() -> io::Result<()> {
    let (fixture, mut writer) = store()?;
    let a = sample(1, Some(point(21, 0)));
    writer.append_original(&a).unwrap();
    let other = AppIdentity::Steam(81_000_102);
    writer
        .insert_game(&Game {
            app: other,
            known_name: Some(("XXGame".into(), NameOrigin::Manifest)),
            alias: None,
        })
        .unwrap();
    let mut b = sample(2, Some(point(22, 0)));
    b.app = other;
    writer.append_original(&b).unwrap();
    let before = image(&mut writer);
    writer
        .test_connection()
        .busy_timeout(Duration::from_millis(20))
        .unwrap();
    let mut reader = Store::open_read_only(&fixture.parent()).unwrap();
    let snapshot = reader.history_snapshot().unwrap();
    let first = snapshot
        .effective_page_after(None, 1)
        .unwrap()
        .pop()
        .unwrap();
    let edit = RevisionEdit {
        request: [8; 16],
        session: a.id,
        expected_revision: 0,
        change: RevisionChange::SetExcluded(true),
        reason: None,
    };
    assert_eq!(writer.append_revision(edit).err(), Some(StoreIssue::Busy));
    let second = snapshot
        .effective_page_after(Some(first.key), 1)
        .unwrap()
        .pop()
        .unwrap();
    assert_ne!(first.app, second.app);
    assert_eq!(first.presentation.name, second.presentation.name);
    assert_eq!(first.revision, 0);
    assert_eq!(snapshot.state.data_version, 2);
    drop(snapshot);
    assert!(image(&mut writer) == before);
    revision(&mut writer, 1, 8, 0, RevisionChange::SetExcluded(true));
    writer
        .append_app_policy(AppPolicyEdit {
            request: [9; 16],
            app: other,
            expected_version: 0,
            excluded: true,
            reason: None,
        })
        .unwrap();
    writer
        .set_alias(AliasEdit {
            request: [10; 16],
            app: APP,
            alias: Some("XXGame A"),
        })
        .unwrap();
    let before_read = image(&mut writer);
    let next = view(&mut reader);
    assert_eq!(next.version, 5);
    assert_eq!(next.archived[0].display_name(), "XXGame A");
    assert!(next.archived[0].row.values.excluded && next.archived[1].row.presentation.excluded);
    assert!(image(&mut writer) == before_read);
    println!(
        "M4D-08 consistent_old_version=2 new_version=5 same_name_distinct_apps=2 read_changes=0"
    );
    Ok(())
}
