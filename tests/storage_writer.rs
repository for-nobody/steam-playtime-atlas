#![cfg(windows)]
#![allow(
    dead_code,
    reason = "The integration host imports the internal storage modules"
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
#[path = "support/fixtures.rs"]
pub mod fixtures;
#[path = "../src/storage/keys.rs"]
mod keys;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "../src/storage/schema.rs"]
mod schema;
#[path = "support/storage.rs"]
mod storage;
#[path = "support/writer.rs"]
mod writer;
pub use steam_playtime_atlas::lifecycle;

use collection::pipeline::Coverage;
use fixtures::{Fixture, Scenario};
use schema::history::{RevisionChange, RevisionEdit};
use schema::runtime::PendingReview;
use schema::runtime::writer::{
    CollectionChange, CollectionReceipt, CollectionResolution, CollectionStage,
};
use schema::{Store, StoreIssue};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Barrier, mpsc};
use std::time::{Duration, Instant};
use storage::Fixture as Vault;
use writer::{
    APP, CURRENT, PREVIOUS, SESSION, START, count, image, offsets, open, original, plan, point,
    scan,
};

const CHILD: &str = "ATLAS_WRITER_TEST_PHASE";
const LIMIT: Duration = Duration::from_secs(15);

struct Worker(Child);

impl Worker {
    fn spawn(vault: &Vault, fixture: &Fixture, phase: &str) -> io::Result<Self> {
        Ok(Self(
            Command::new(std::env::current_exe()?)
                .args(["--exact", "writer_child", "--nocapture"])
                .env(CHILD, phase)
                .env("LOCALAPPDATA", vault.parent())
                .current_dir(fixture.sandbox.path("work")?)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?,
        ))
    }

    fn events(&mut self) -> mpsc::Receiver<io::Result<String>> {
        let stream = self.0.stderr.take().unwrap();
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stream).lines() {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        receive
    }

    fn finish(mut self, expected: &str) -> io::Result<()> {
        let deadline = Instant::now() + LIMIT;
        let status = loop {
            if let Some(status) = self.0.try_wait()? {
                break status;
            }
            assert!(Instant::now() < deadline, "writer child timeout");
            std::thread::sleep(Duration::from_millis(5));
        };
        let mut out = String::new();
        self.0.stdout.take().unwrap().read_to_string(&mut out)?;
        if let Some(mut stderr) = self.0.stderr.take() {
            let mut err = Vec::new();
            stderr.read_to_end(&mut err)?;
            assert!(err.is_empty(), "writer child diagnostic");
        }
        assert_eq!(status.code(), Some(0));
        assert!(out.contains("1 passed; 0 failed") && out.lines().any(|line| line == expected));
        Ok(())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn revise(store: &mut Store) {
    assert_eq!(
        store
            .append_revision(RevisionEdit {
                request: [80; 16],
                session: SESSION,
                expected_revision: 0,
                change: RevisionChange::SetExcluded(true),
                reason: None,
            })
            .unwrap()
            .revision,
        1
    );
}

fn assert_g01_store(store: &mut Store, revisions: i64, requests: i64) {
    assert_eq!(offsets(store), [Some(233), Some(216)]);
    assert_eq!(count(store, "sessions"), 1);
    assert_eq!(count(store, "revisions"), revisions);
    assert_eq!(count(store, "write_requests"), requests);
    assert_eq!(count(store, "open_sessions"), 0);
    let rows = store
        .history_snapshot()
        .unwrap()
        .page_after(None, 2)
        .unwrap();
    assert!(rows.len() == 1 && rows[0].original == original(SESSION));
}

#[test]
fn writer_child() -> io::Result<()> {
    let Ok(phase) = std::env::var(CHILD) else {
        return Ok(());
    };
    let work = std::env::current_dir()?;
    let source_case = work.parent().expect("isolated work");
    assert!(work.ends_with("work") && source_case.ends_with("隔离 case"));
    let parent =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::InvalidInput)?);
    let database_case = parent.parent().expect("isolated data");
    let temporary = sandbox::temporary_parent()?;
    for case in [source_case, database_case] {
        assert!(case.ends_with("隔离 case"));
        let owner = case.parent().expect("synthetic owner");
        assert!(owner.parent() == Some(temporary.as_path()));
        assert!(
            owner
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("atlas-fixture-")
        );
    }
    assert!(parent.ends_with("LocalAppData"));
    let source = source_case.join("Steam Root");
    let mut store = Store::open_write(&parent).expect("writer child open");
    let before = image(&mut store);
    let base = store.collection_base().unwrap();
    match phase.as_str() {
        "g01-reject" => {
            let candidate = scan(&source, &base);
            assert_eq!(candidate.observations().count(), 5);
            let empty = candidate.results();
            assert_eq!(
                candidate.bind([11; 16], empty, Vec::new()).err(),
                Some(StoreIssue::UnhandledObservation)
            );
            assert_eq!(offsets(&mut store), [None, None]);
            assert_eq!(count(&mut store, "sessions"), 0);
            assert!(image(&mut store) == before);
            println!("S0 observations=5 originals=0 revisions=0 previous=absent current=absent");
        }
        "g01-commit" => {
            assert_eq!(scan(&source, &base).observations().count(), 5);
            let batch = plan(
                &source,
                &base,
                11,
                Some(CollectionChange::Original(original(SESSION))),
            );
            assert_eq!(
                store.commit_collection(&batch, || false),
                Ok(CollectionReceipt::Applied(1))
            );
            assert_g01_store(&mut store, 0, 1);
            println!("S1 observations=5 originals=1 revisions=0 previous=233 current=216");
        }
        "g01-resume" => {
            assert_eq!(scan(&source, &base).observations().count(), 0);
            let batch = plan(&source, &base, 12, None);
            assert_eq!(
                store.commit_collection(&batch, || false),
                Ok(CollectionReceipt::Unchanged(1))
            );
            assert_g01_store(&mut store, 0, 1);
            assert!(image(&mut store) == before);
            println!("S2 observations=0 originals=1 revisions=0 previous=233 current=216");
        }
        "g01-revise" => {
            revise(&mut store);
            assert_g01_store(&mut store, 1, 2);
            println!("S3 originals=1 revisions=1 previous=233 current=216");
        }
        "f04-open" => {
            let batch = plan(
                &source,
                &base,
                13,
                Some(CollectionChange::Open(open(SESSION))),
            );
            assert_eq!(
                store.commit_collection(&batch, || false),
                Ok(CollectionReceipt::Applied(1))
            );
            assert_eq!(offsets(&mut store), [None, Some(54)]);
            assert!(store.open_session(SESSION).unwrap() == Some(open(SESSION)));
            assert_eq!(count(&mut store, "sessions"), 0);
            println!("F04 first current=54 open=1 originals=0");
        }
        "f04-archive" => {
            assert!(store.open_session(SESSION).unwrap() == Some(open(SESSION)));
            let batch = plan(
                &source,
                &base,
                14,
                Some(CollectionChange::Archive(original(SESSION))),
            );
            assert_eq!(
                store.commit_collection(&batch, || false),
                Ok(CollectionReceipt::Applied(2))
            );
            assert_eq!(offsets(&mut store), [None, Some(120)]);
            assert!(store.open_session(SESSION).unwrap().is_none());
            assert_eq!(count(&mut store, "sessions"), 1);
            assert_eq!(count(&mut store, "open_processes"), 0);
            println!("F04 second current=120 open=0 originals=1");
        }
        "hold" | "busy" => {
            let batch = plan(
                &source,
                &base,
                11,
                Some(CollectionChange::Original(original(SESSION))),
            );
            if phase == "hold" {
                assert_eq!(
                    store.test_commit_collection(&batch, |stage| {
                        if stage == CollectionStage::Receipt {
                            eprintln!("HELD");
                            let mut byte = [0];
                            io::stdin().lock().read_exact(&mut byte).unwrap();
                            assert_eq!(byte, *b"R");
                        }
                        Ok(())
                    }),
                    Ok(CollectionReceipt::Applied(1))
                );
                println!("writer holder=committed");
            } else {
                eprintln!("READY");
                let mut byte = [0];
                io::stdin().lock().read_exact(&mut byte)?;
                assert_eq!(byte, *b"G");
                let start = Instant::now();
                assert_eq!(
                    store.commit_collection(&batch, || false),
                    Err(StoreIssue::Busy)
                );
                assert!(start.elapsed() < Duration::from_secs(8));
                assert!(image(&mut store) == before);
                println!("writer contender=busy");
            }
        }
        _ => panic!("unknown child phase"),
    }
    Ok(())
}

#[test]
fn g01_commit_and_reopen() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::G01)?;
    let input = fixture.sandbox.snapshot()?;
    let source = fixture.sandbox.path("Steam Root")?;
    let vault = Vault::new()?;
    let mut store = vault.initial();
    let base = store.collection_base().unwrap();
    let original_batch = plan(
        &source,
        &base,
        11,
        Some(CollectionChange::Original(original(SESSION))),
    );
    drop(store);
    for (phase, expected) in [
        (
            "g01-reject",
            "S0 observations=5 originals=0 revisions=0 previous=absent current=absent",
        ),
        (
            "g01-commit",
            "S1 observations=5 originals=1 revisions=0 previous=233 current=216",
        ),
        (
            "g01-resume",
            "S2 observations=0 originals=1 revisions=0 previous=233 current=216",
        ),
        (
            "g01-revise",
            "S3 originals=1 revisions=1 previous=233 current=216",
        ),
    ] {
        Worker::spawn(&vault, &fixture, phase)?.finish(expected)?;
        println!("{expected} exit=0");
    }
    let mut store = Store::open_write(&vault.parent()).unwrap();
    assert_eq!(
        store.resolve_collection(&original_batch),
        Ok(CollectionResolution::Committed(1))
    );
    assert_eq!(
        store.commit_collection(&original_batch, || false),
        Ok(CollectionReceipt::Replay(1))
    );
    assert_g01_store(&mut store, 1, 2);
    assert!(store.current_session(SESSION).unwrap().1.excluded);
    assert!(fixture.sandbox.snapshot()? == input);
    println!("M3F-01 successful_child_exits=4 original_replay=1 source_unchanged=true");
    fixture.cleanup()
}

#[test]
fn incomplete_foreign_and_cancelled_results_leave_the_base() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::G01)?;
    let other = Fixture::new(Scenario::G01)?;
    let source = fixture.sandbox.path("Steam Root")?;
    let vault = Vault::new()?;
    let mut store = vault.initial();
    let before = image(&mut store);
    let base = store.collection_base().unwrap();
    let candidate = scan(&source, &base);
    let unrelated = scan(&other.sandbox.path("Steam Root")?, &base);
    let foreign_claims: Vec<_> = unrelated.observations().collect();
    let mut results = candidate.results();
    assert_eq!(
        results.apply(
            &foreign_claims,
            CollectionChange::Original(original(SESSION))
        ),
        Err(StoreIssue::UnhandledObservation)
    );
    let mut unrelated_time = original(SESSION);
    unrelated_time.values.start = Some(point(1));
    unrelated_time.values.end = Some(point(2));
    let claims: Vec<_> = candidate.observations().collect();
    assert_eq!(
        results.apply(&claims, CollectionChange::Original(unrelated_time)),
        Err(StoreIssue::UnhandledObservation)
    );
    results
        .apply(&claims[..1], CollectionChange::Original(original(SESSION)))
        .unwrap();
    assert_eq!(
        candidate.bind([21; 16], results, Vec::new()).err(),
        Some(StoreIssue::UnhandledObservation)
    );
    let foreign_plan = unrelated.results();
    assert_eq!(
        scan(&source, &base)
            .bind([21; 16], foreign_plan, Vec::new())
            .err(),
        Some(StoreIssue::UnhandledObservation)
    );
    let valid = plan(
        &source,
        &base,
        21,
        Some(CollectionChange::Original(original(SESSION))),
    );
    assert_eq!(
        store.commit_collection(&valid, || true),
        Err(StoreIssue::Cancelled)
    );
    let mut cancellation_polls = 0;
    assert_eq!(
        store.commit_collection(&valid, || {
            cancellation_polls += 1;
            cancellation_polls == 4
        }),
        Err(StoreIssue::Cancelled)
    );
    assert_eq!(
        store.resolve_collection(&valid),
        Ok(CollectionResolution::Retry)
    );
    assert!(image(&mut store) == before);
    println!(
        "M3F-02 foreign_claim=1 foreign_plan=1 unrelated_time=1 incomplete=1 cancelled=2 persisted_changes=0"
    );
    other.cleanup()?;
    fixture.cleanup()
}

#[test]
fn f04_transfers_the_open_session_between_processes() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F04)?;
    let vault = Vault::new()?;
    drop(vault.initial());
    Worker::spawn(&vault, &fixture, "f04-open")?
        .finish("F04 first current=54 open=1 originals=0")?;
    fixture.advance()?;
    Worker::spawn(&vault, &fixture, "f04-archive")?
        .finish("F04 second current=120 open=0 originals=1")?;
    let mut store = Store::open_read_only(&vault.parent()).unwrap();
    assert_eq!(offsets(&mut store), [None, Some(120)]);
    let rows = store
        .history_snapshot()
        .unwrap()
        .page_after(None, 2)
        .unwrap();
    assert!(rows.len() == 1 && rows[0].original == original(SESSION));
    println!(
        "M3F-03 child_exits=2 first_current=54 first_open=1 final_current=120 originals=1 open=0 processes=0"
    );
    fixture.cleanup()
}

#[test]
fn f05_requires_a_persistent_business_review() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F05)?;
    let source = fixture.sandbox.path("Steam Root")?;
    let vault = Vault::new()?;
    let mut store = vault.initial();
    let base = store.collection_base().unwrap();
    let first = plan(
        &source,
        &base,
        11,
        Some(CollectionChange::Open(open(SESSION))),
    );
    store.commit_collection(&first, || false).unwrap();
    fixture.advance()?;
    let base = store.collection_base().unwrap();
    let before = image(&mut store);
    let mut generation = 0;
    for pass in 0..3 {
        let candidate = scan(&source, &base);
        let current = &candidate.sources()[1];
        let range = current.review.as_ref().unwrap();
        generation = current.generation.unwrap();
        assert_eq!(range.bytes, 0..54);
        let review = PendingReview {
            id: [31; 16],
            generation,
            reason: range.reason,
            bytes: range.bytes.clone(),
            app: APP,
            session: Some(SESSION),
            first_known: (pass == 2).then(|| point(20)),
            last_known: None,
        };
        assert_eq!(candidate.observations().count(), 2);
        let mut results = candidate.results();
        results
            .apply(
                &candidate.observations().collect::<Vec<_>>(),
                CollectionChange::Archive(original(SESSION)),
            )
            .unwrap();
        let batch = candidate.bind(
            [12; 16],
            results,
            if pass == 0 { Vec::new() } else { vec![review] },
        );
        match pass {
            0 => assert_eq!(batch.err(), Some(StoreIssue::ReviewRequired)),
            1 => assert_eq!(
                store.commit_collection(&batch.unwrap(), || false),
                Err(StoreIssue::ReviewRequired)
            ),
            _ => assert_eq!(
                store.commit_collection(&batch.unwrap(), || false),
                Ok(CollectionReceipt::Applied(2))
            ),
        }
        if pass < 2 {
            assert!(image(&mut store) == before);
            assert_eq!(offsets(&mut store), [None, Some(54)]);
        }
    }
    drop(store);
    fixture.sandbox.rename(PREVIOUS, "parked-previous")?;
    fixture.sandbox.rename(CURRENT, "parked-current")?;
    let mut reader = Store::open_read_only(&vault.parent()).unwrap();
    assert_eq!(offsets(&mut reader), [Some(54), Some(177)]);
    assert_eq!(count(&mut reader, "sessions"), 1);
    assert_eq!(count(&mut reader, "open_sessions"), 0);
    let reviews = reader.pending_reviews(generation, None, 2).unwrap();
    assert!(reviews.len() == 1 && reviews[0].bytes == (0..54));
    assert!(reviews[0].first_known == Some(point(20)));
    println!(
        "M3F-04 review_refusals=2 previous=54 current=177 disputed_start=0 disputed_end=54 persistent_reviews=1 originals=1"
    );
    fixture.cleanup()
}

#[test]
fn stale_cursor_and_new_user_revision_are_independent_conflicts() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::G01)?;
    let source = fixture.sandbox.path("Steam Root")?;
    let vault = Vault::new()?;
    let mut store = vault.initial();
    let base = store.collection_base().unwrap();
    let stale = plan(
        &source,
        &base,
        11,
        Some(CollectionChange::Original(original(SESSION))),
    );
    let successful = plan(
        &source,
        &base,
        12,
        Some(CollectionChange::Original(original(SESSION))),
    );
    assert_eq!(
        store.commit_collection(&successful, || false),
        Ok(CollectionReceipt::Applied(1))
    );
    assert_eq!(
        store.commit_collection(&stale, || false),
        Err(StoreIssue::StaleCursor)
    );
    fixture.sandbox.append(CURRENT, START)?;
    let base = store.collection_base().unwrap();
    let next = plan(
        &source,
        &base,
        13,
        Some(CollectionChange::Open(open([12; 16]))),
    );
    let mut editor = Store::open_write(&vault.parent()).unwrap();
    revise(&mut editor);
    let expected = image(&mut editor);
    assert_eq!(
        store.commit_collection(&next, || false),
        Err(StoreIssue::StaleBusiness)
    );
    assert_eq!(
        store.resolve_collection(&next),
        Err(StoreIssue::StaleBusiness)
    );
    assert!(image(&mut store) == expected && store.current_session(SESSION).unwrap().1.excluded);
    assert_eq!(offsets(&mut store), [Some(233), Some(216)]);
    println!(
        "M3F-05 stale_cursor=1 stale_business=1 persisted_revisions=1 previous=233 current=216"
    );
    fixture.cleanup()
}

#[test]
fn writers_serialize_across_threads_and_processes_per_database() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::G01)?;
    let source = fixture.sandbox.path("Steam Root")?;
    let vault = Vault::new()?;
    drop(vault.initial());
    let threads = Barrier::new(2);
    let parent = vault.parent();
    let result = std::thread::scope(|scope| {
        let run = || {
            let mut store = Store::open_write(&parent).unwrap();
            let base = store.collection_base().unwrap();
            let batch = plan(
                &source,
                &base,
                11,
                Some(CollectionChange::Original(original(SESSION))),
            );
            threads.wait();
            store.commit_collection(&batch, || false)
        };
        let first = scope.spawn(run);
        let second = run();
        [first.join().unwrap(), second]
    });
    assert!(
        result.contains(&Ok(CollectionReceipt::Applied(1)))
            && result.contains(&Ok(CollectionReceipt::Replay(1)))
    );
    let held = Vault::new()?;
    drop(held.initial());
    let mut contender = Worker::spawn(&held, &fixture, "busy")?;
    let contender_events = contender.events();
    assert_eq!(
        contender_events
            .recv_timeout(LIMIT)
            .expect("contender barrier")?,
        "READY"
    );
    let mut holder = Worker::spawn(&held, &fixture, "hold")?;
    let events = holder.events();
    assert_eq!(events.recv_timeout(LIMIT).expect("holder barrier")?, "HELD");

    let independent = Vault::new()?;
    let mut other = independent.initial();
    let base = other.collection_base().unwrap();
    let batch = plan(
        &source,
        &base,
        11,
        Some(CollectionChange::Original(original(SESSION))),
    );
    assert_eq!(
        other.commit_collection(&batch, || false),
        Ok(CollectionReceipt::Applied(1))
    );
    contender.0.stdin.take().unwrap().write_all(b"G")?;
    contender.finish("writer contender=busy")?;
    assert!(matches!(
        contender_events.recv_timeout(LIMIT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
    holder.0.stdin.take().unwrap().write_all(b"R")?;
    holder.finish("writer holder=committed")?;
    assert!(matches!(
        events.recv_timeout(LIMIT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
    let mut writer = Store::open_write(&held.parent()).unwrap();
    assert_g01_store(&mut writer, 0, 1);
    let base = writer.collection_base().unwrap();
    fixture.sandbox.append(CURRENT, START)?;
    let next = plan(
        &source,
        &base,
        14,
        Some(CollectionChange::Open(open([12; 16]))),
    );
    assert_eq!(
        writer.commit_collection(&next, || false),
        Ok(CollectionReceipt::Applied(2))
    );
    assert_g01_store(&mut other, 0, 1);
    println!(
        "M3F-06 threads=2 thread_applied=1 thread_replay=1 processes=2 write_lock_busy=1 independent_commits=1 post_release_commits=1"
    );
    fixture.cleanup()
}

#[test]
fn failure_at_each_stage_and_busy_commit_preserve_a_consistent_snapshot() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F05)?;
    let source = fixture.sandbox.path("Steam Root")?;
    let vault = Vault::new()?;
    let mut store = vault.initial();
    let base = store.collection_base().unwrap();
    let first = plan(
        &source,
        &base,
        11,
        Some(CollectionChange::Open(open(SESSION))),
    );
    store.commit_collection(&first, || false).unwrap();
    fixture.advance()?;
    fixture.sandbox.create_dir("Steam Root/steamapps")?;
    fixture.sandbox.write(
        "Steam Root/steamapps/appmanifest_81000101.acf",
        br#""AppState" { "appid" "81000101" "name" "XXGame" }"#,
    )?;
    let base = store.collection_base().unwrap();
    let candidate = scan(&source, &base);
    let current = &candidate.sources()[1];
    let range = current.review.as_ref().unwrap();
    let review = PendingReview {
        id: [32; 16],
        generation: current.generation.unwrap(),
        reason: range.reason,
        bytes: range.bytes.clone(),
        app: APP,
        session: Some(SESSION),
        first_known: Some(point(20)),
        last_known: None,
    };
    let mut results = candidate.results();
    results
        .apply(
            &candidate.observations().collect::<Vec<_>>(),
            CollectionChange::Archive(original(SESSION)),
        )
        .unwrap();
    let batch = candidate.bind([12; 16], results, vec![review]).unwrap();
    let before = image(&mut store);
    for expected in [
        CollectionStage::Names,
        CollectionStage::Change(0),
        CollectionStage::Checkpoint,
        CollectionStage::Receipt,
    ] {
        let mut reached = false;
        assert_eq!(
            store.test_commit_collection(&batch, |stage| {
                if stage == expected {
                    reached = true;
                    return Err(StoreIssue::Query);
                }
                Ok(())
            }),
            Err(StoreIssue::Query)
        );
        assert!(reached && image(&mut store) == before);
    }
    let mut reader = Store::open_read_only(&vault.parent()).unwrap();
    let read = reader.history_snapshot().unwrap();
    assert_eq!(read.state.data_version, 1);
    assert!(read.page_after(None, 2).unwrap().is_empty());
    store
        .test_connection()
        .busy_timeout(Duration::from_millis(50))
        .unwrap();
    assert_eq!(
        store.commit_collection(&batch, || false),
        Err(StoreIssue::CommitBusy)
    );
    assert!(read.page_after(None, 2).unwrap().is_empty());
    drop(read);
    assert!(image(&mut store) == before);
    assert_eq!(
        store.commit_collection(&batch, || false),
        Ok(CollectionReceipt::Applied(2))
    );
    let read = reader.history_snapshot().unwrap();
    assert_eq!(read.state.data_version, 2);
    assert_eq!(read.page_after(None, 2).unwrap().len(), 1);
    drop(read);
    assert_eq!(offsets(&mut reader), [Some(54), Some(177)]);
    assert_eq!(count(&mut reader, "pending_reviews"), 1);
    assert_eq!(count(&mut reader, "open_sessions"), 0);
    println!(
        "M3F-07 injected_rollback=4 commit_busy=1 old_reader_versions=1 new_reader_versions=1 partial_states=0"
    );
    fixture.cleanup()
}

#[test]
fn empty_missing_and_partial_scans_preserve_history_and_request_identity() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::G01)?;
    let source = fixture.sandbox.path("Steam Root")?;
    let vault = Vault::new()?;
    let mut store = vault.initial();
    let initial = store.collection_base().unwrap();
    let original_batch = plan(
        &source,
        &initial,
        11,
        Some(CollectionChange::Original(original(SESSION))),
    );
    store.commit_collection(&original_batch, || false).unwrap();
    let different = plan(
        &source,
        &initial,
        11,
        Some(CollectionChange::Original(original([12; 16]))),
    );
    assert_eq!(
        store.commit_collection(&different, || false),
        Err(StoreIssue::RequestConflict)
    );
    let before = image(&mut store);
    for id in [12, 13, 14] {
        let base = store.collection_base().unwrap();
        let unchanged = plan(&source, &base, id, None);
        assert_eq!(
            store.commit_collection(&unchanged, || false),
            Ok(CollectionReceipt::Unchanged(1))
        );
    }
    fixture
        .sandbox
        .write("Steam Root/steam.exe", b"synthetic locator")?;
    fixture.sandbox.rename(PREVIOUS, "parked-previous")?;
    fixture.sandbox.rename(CURRENT, "parked-current")?;
    let base = store.collection_base().unwrap();
    let missing = plan(&source, &base, 15, None);
    assert_eq!(missing.coverage(), Coverage::Unavailable);
    assert_eq!(
        store.commit_collection(&missing, || false),
        Ok(CollectionReceipt::Unchanged(1))
    );
    assert!(image(&mut store) == before);
    fixture.sandbox.rename("parked-current", CURRENT)?;
    fixture.sandbox.append(CURRENT, START)?;
    let base = store.collection_base().unwrap();
    let partial = plan(
        &source,
        &base,
        16,
        Some(CollectionChange::Open(open([12; 16]))),
    );
    assert_eq!(partial.coverage(), Coverage::Partial);
    assert_eq!(
        store.commit_collection(&partial, || false),
        Ok(CollectionReceipt::Applied(2))
    );
    assert_eq!(
        store.commit_collection(&partial, || false),
        Ok(CollectionReceipt::Replay(2))
    );
    assert_eq!(offsets(&mut store), [Some(233), Some(270)]);
    assert_eq!(count(&mut store, "sessions"), 1);
    assert_eq!(count(&mut store, "open_sessions"), 1);
    assert_eq!(count(&mut store, "write_requests"), 2);
    assert!(store.game(APP).unwrap().unwrap().known_name.is_none());
    println!(
        "M3F-08 unchanged_scans=3 missing_sources=2 partial_applied=1 name_fallback=1 replay=1 request_conflict=1 originals=1"
    );
    fixture.cleanup()
}
