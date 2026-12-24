#![cfg(windows)]
#![allow(
    dead_code,
    reason = "Verification fixtures reuse the internal Windows storage modules"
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

use collection::log_events::AppIdentity;
use domain::{Completeness, Game, NameOrigin};
use fixtures::{Fixture, Scenario};
use schema::history::{
    AppPolicyEdit, Decision, DecisionEdit, RevisionChange, RevisionEdit, Suggestion,
};
use schema::runtime::writer::CollectionChange;
use schema::runtime::{OpenState, PendingReview};
use schema::{Store, StoreIssue};
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};
use storage::Fixture as Vault;
use writer::{APP, SESSION, open, original, plan, point, scan};

const ARCHIVED: [u8; 16] = [20; 16];
const MARKER: &str = "XXGame private synthetic verification control";
const LIMIT: Duration = Duration::from_secs(15);
const CHILD: &str = "ATLAS_VERIFY_TEST_HOT_CHILD";

struct Worker(Child);

impl Worker {
    fn wait(&mut self) -> io::Result<()> {
        let deadline = Instant::now() + LIMIT;
        while self.0.try_wait()?.is_none() {
            assert!(Instant::now() < deadline, "verify child timeout");
            std::thread::sleep(Duration::from_millis(5));
        }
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

fn run(vault: &Vault, parent: &Path, args: &[&str]) -> io::Result<Output> {
    let mut child = Worker(
        Command::new(
            std::env::var_os("ATLAS_TEST_VERIFY_PRODUCT")
                .unwrap_or_else(|| env!("CARGO_BIN_EXE_PlaytimeAtlas").into()),
        )
        .args(args)
        .env("LOCALAPPDATA", parent)
        .current_dir(vault.0.path("work")?)
        .creation_flags(0x0800_0000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?,
    );
    child.wait()?;
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    child.0.stdout.take().unwrap().read_to_end(&mut stdout)?;
    child.0.stderr.take().unwrap().read_to_end(&mut stderr)?;
    let status = child.0.try_wait()?.expect("finished verification");
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

fn assert_entry(output: &Output, code: i32, out: &str, err: &str) {
    assert_eq!(output.status.code(), Some(code));
    assert!(output.stdout == out.as_bytes());
    assert!(output.stderr == err.as_bytes());
}

fn root(vault: &Vault) -> PathBuf {
    lifecycle::data_directory(&vault.parent())
}

struct FileSnapshot {
    contents: sandbox::Snapshot,
    metadata: Vec<(PathBuf, u64, SystemTime)>,
    directories: Vec<PathBuf>,
}

fn snapshot(vault: &Vault) -> io::Result<FileSnapshot> {
    let contents = vault.0.snapshot()?;
    let base = vault.0.root();
    let metadata = contents
        .keys()
        .map(|path| {
            let meta = fs::metadata(base.join(path))?;
            Ok((path.clone(), meta.len(), meta.modified()?))
        })
        .collect::<io::Result<Vec<_>>>()?;
    let mut pending = vec![PathBuf::new()];
    let mut directories = Vec::new();
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(base.join(&dir))? {
            let entry = entry?;
            if sandbox::plain_metadata(&entry.path())?.is_dir() {
                pending.push(dir.join(entry.file_name()));
            }
        }
        directories.push(dir);
    }
    directories.sort();
    vault.0.check_sentinel()?;
    Ok(FileSnapshot {
        contents,
        metadata,
        directories,
    })
}

fn unchanged(vault: &Vault, before: &FileSnapshot) -> io::Result<()> {
    let after = snapshot(vault)?;
    assert!(
        before.contents == after.contents,
        "verification changed bytes"
    );
    assert!(
        before.metadata == after.metadata,
        "verification changed file metadata"
    );
    assert!(
        before.directories == after.directories,
        "verification changed directories"
    );
    Ok(())
}

fn empty_store() -> io::Result<(Vault, Store)> {
    let vault = Vault::new()?;
    let mut store = vault.initial();
    store
        .insert_game(&Game {
            app: APP,
            known_name: Some(("XXGame".into(), NameOrigin::Manifest)),
            alias: None,
        })
        .unwrap();
    Ok((vault, store))
}

fn valid_store() -> io::Result<Vault> {
    let (vault, mut store) = empty_store()?;
    let mut archived = original(ARCHIVED);
    archived.values.end = None;
    archived.values.completeness = Completeness::MissingEnd;
    store.append_original(&archived).unwrap();
    let mut current = archived.values.clone();
    current.end = Some(point(22));
    current.completeness = Completeness::Complete;
    let mut later = current.clone();
    later.end = Some(point(23));
    for (version, change) in [
        (1, RevisionChange::Replace(&current)),
        (2, RevisionChange::Replace(&later)),
        (3, RevisionChange::Undo),
    ] {
        store
            .append_revision(RevisionEdit {
                request: [version as u8 + 30; 16],
                session: ARCHIVED,
                expected_revision: version - 1,
                change,
                reason: Some(MARKER),
            })
            .unwrap();
    }
    let mut suggestion = later;
    suggestion.end = Some(point(21));
    store
        .add_suggestion(Suggestion {
            id: [25; 16],
            session: ARCHIVED,
            basis_revision: 3,
            rule_version: 1,
            candidate: &suggestion,
        })
        .unwrap();
    store
        .decide_suggestion(DecisionEdit {
            request: [34; 16],
            suggestion: [25; 16],
            expected_revision: 3,
            action: Decision::Reject,
        })
        .unwrap();
    store
        .append_app_policy(AppPolicyEdit {
            request: [35; 16],
            app: APP,
            expected_version: 0,
            excluded: true,
            reason: None,
        })
        .unwrap();

    let mut fixture = Fixture::new(Scenario::F05)?;
    let source = fixture.sandbox.path("Steam Root")?;
    let base = store.collection_base().unwrap();
    let initial = plan(
        &source,
        &base,
        11,
        Some(CollectionChange::Open(open(SESSION))),
    );
    store.commit_collection(&initial, || false).unwrap();
    fixture.advance()?;
    let base = store.collection_base().unwrap();
    let candidate = scan(&source, &base);
    let current = &candidate.sources()[1];
    let review = PendingReview {
        id: [71; 16],
        generation: current.generation.unwrap(),
        reason: current.review.as_ref().unwrap().reason,
        bytes: 0..54,
        app: APP,
        session: Some(ARCHIVED),
        first_known: Some(point(20)),
        last_known: None,
    };
    let mut results = candidate.results();
    let mut active = open(SESSION);
    active.state = OpenState::NeedsReview;
    active.end_candidate = Some(point(21));
    results
        .apply(
            &candidate.observations().collect::<Vec<_>>(),
            CollectionChange::Open(active),
        )
        .unwrap();
    let batch = candidate.bind([12; 16], results, vec![review]).unwrap();
    store.commit_collection(&batch, || false).unwrap();
    drop(store);
    fixture.cleanup()?;
    Ok(vault)
}

#[test]
fn missing_roots_and_private_empty_directories_stay_uninitialized() -> io::Result<()> {
    let vault = Vault::new()?;
    let absent = vault.0.path("work")?.join("absent-parent");
    let before = snapshot(&vault)?;
    for parent in [&absent, &vault.parent()] {
        assert_entry(
            &run(&vault, parent, &["--verify"])?,
            1,
            "",
            "VERIFY_NOT_INITIALIZED\n",
        );
        unchanged(&vault, &before)?;
    }
    access::CurrentUser::load()
        .unwrap()
        .create_directory(&root(&vault))
        .unwrap();
    let before = snapshot(&vault)?;
    assert_entry(
        &run(&vault, &vault.parent(), &["--verify"])?,
        1,
        "",
        "VERIFY_NOT_INITIALIZED\n",
    );
    unchanged(&vault, &before)?;
    println!("M3H-01 absent_parent=1 absent_root=1 private_empty=1 changes=0");
    Ok(())
}

#[test]
fn full_valid_store_is_read_only_with_clean_redirected_output() -> io::Result<()> {
    let vault = valid_store()?;
    let before = snapshot(&vault)?;
    for _ in 0..3 {
        assert_entry(
            &run(&vault, &vault.parent(), &["--verify"])?,
            0,
            "VERIFY_OK\n",
            "",
        );
        unchanged(&vault, &before)?;
    }
    println!(
        "M3H-02 v0=1 revisions=3 pending_reviews=1 open_sessions=1 known_local_unknown_utc=true readonly=true"
    );
    println!(
        "M3H-07 redirected_runs=3 stdout_exact=3 stderr_empty=3 changed_files=0 changed_directories=0"
    );
    if std::env::var_os("ATLAS_TEST_VERIFY_PRODUCT").is_some() {
        println!("M3I deployed_verify=true");
    }
    Ok(())
}

#[test]
fn missing_pair_permissions_and_version_are_distinct() -> io::Result<()> {
    let invalid_acl = Vault::new()?;
    fs::create_dir(root(&invalid_acl))?;
    let before = snapshot(&invalid_acl)?;
    assert_entry(
        &run(&invalid_acl, &invalid_acl.parent(), &["--verify"])?,
        1,
        "",
        "VERIFY_ACCESS_FAILED\n",
    );
    unchanged(&invalid_acl, &before)?;

    let vault = Vault::new()?;
    drop(vault.initial());
    let envelope = root(&vault).join("playtime.key");
    let original = fs::read(&envelope)?;
    let parked = vault.0.path("work")?.join("parked-envelope");
    fs::rename(&envelope, &parked)?;
    let before = snapshot(&vault)?;
    assert_entry(
        &run(&vault, &vault.parent(), &["--verify"])?,
        1,
        "",
        "VERIFY_ACCESS_FAILED\n",
    );
    unchanged(&vault, &before)?;
    fs::rename(&parked, &envelope)?;

    let wrong = Vault::new()?;
    drop(wrong.initial());
    fs::write(&envelope, fs::read(root(&wrong).join("playtime.key"))?)?;
    let before = snapshot(&vault)?;
    assert_entry(
        &run(&vault, &vault.parent(), &["--verify"])?,
        1,
        "",
        "VERIFY_ACCESS_FAILED\n",
    );
    unchanged(&vault, &before)?;
    fs::write(envelope, original)?;

    let raw = bootstrap::open_existing(&vault.parent(), false, |_| Ok(true)).unwrap();
    raw.connection
        .pragma_update(None, "user_version", 99)
        .unwrap();
    drop(raw);
    let before = snapshot(&vault)?;
    assert_entry(
        &run(&vault, &vault.parent(), &["--verify"])?,
        1,
        "",
        "VERIFY_UNSUPPORTED\n",
    );
    unchanged(&vault, &before)?;
    println!("M3H-03 missing_pair=1 access_denied=1 wrong_envelope=1 incompatible=1 modified=0");
    Ok(())
}

#[test]
fn independent_constraints_detect_bad_foreign_keys_chains_values_and_cursors() -> io::Result<()> {
    for case in ["foreign", "chain", "value", "cursor", "receipt"] {
        let vault = valid_store()?;
        let raw = bootstrap::open_existing(&vault.parent(), false, |_| Ok(true)).unwrap();
        let db = &raw.connection;
        match case {
            "foreign" => {
                db.pragma_update(None, "foreign_keys", false).unwrap();
                db.execute(
                    "INSERT INTO open_processes VALUES (?1,123,zeroblob(8),NULL)",
                    [[77u8; 16]],
                )
                .unwrap();
            }
            "chain" => {
                db.pragma_update(None, "foreign_keys", false).unwrap();
                db.execute_batch(
                    "INSERT INTO write_requests VALUES (X'70707070707070707070707070707070',1,zeroblob(32),1);
                     INSERT INTO revisions
                     SELECT session_id,5,4,X'70707070707070707070707070707070',1,before_value,after_value,0,NULL
                     FROM revisions WHERE revision_no=1;",
                ).unwrap();
            }
            "value" => {
                db.execute_batch(
                    "INSERT INTO write_requests SELECT X'70707070707070707070707070707070',1,zeroblob(32),data_version FROM runtime_state;
                     INSERT INTO revisions
                     SELECT r.session_id,4,3,X'70707070707070707070707070707070',1,s.original_value,r.after_value,0,NULL
                     FROM revisions r JOIN sessions s ON s.session_id=r.session_id WHERE r.revision_no=2;",
                ).unwrap();
            }
            "cursor" => {
                assert!(
                    db.execute("UPDATE source_cursors SET boundary_version=2", [])
                        .unwrap()
                        > 0
                );
            }
            _ => {
                db.execute_batch(
                    "INSERT INTO write_requests SELECT X'70707070707070707070707070707070',5,zeroblob(32),data_version+1 FROM runtime_state;"
                ).unwrap();
            }
        }
        drop(raw);
        let before = snapshot(&vault)?;
        assert_entry(
            &run(&vault, &vault.parent(), &["--verify"])?,
            1,
            "",
            "VERIFY_INCONSISTENT\n",
        );
        unchanged(&vault, &before)?;
    }
    let vault = Vault::new()?;
    drop(seed_paged(&vault));
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(root(&vault).join("playtime.db"))?;
    assert!(file.metadata()?.len() > 16 * 4096);
    file.seek(SeekFrom::End(-256))?;
    let mut byte = [0];
    file.read_exact(&mut byte)?;
    file.seek(SeekFrom::Current(-1))?;
    file.write_all(&[byte[0] ^ 1])?;
    file.sync_all()?;
    drop(file);
    let before = snapshot(&vault)?;
    assert_entry(
        &run(&vault, &vault.parent(), &["--verify"])?,
        1,
        "",
        "VERIFY_INCONSISTENT\n",
    );
    unchanged(&vault, &before)?;
    println!(
        "M3H-04 orphan=1 version_gap=1 inconsistent_values=1 bad_cursor=1 invalid_receipt=1 damaged_page=1 repairs=0"
    );
    Ok(())
}

#[test]
fn hot_verify_worker() -> io::Result<()> {
    if std::env::var_os(CHILD).is_none() {
        return Ok(());
    }
    let work = std::env::current_dir()?;
    let case = work.parent().expect("controlled work directory");
    let owner = case.parent().expect("controlled test parent");
    assert!(owner.parent() == Some(sandbox::temporary_parent()?.as_path()));
    assert!(
        owner
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("atlas-fixture-")
    );
    assert!(case.ends_with("隔离 case") && work.ends_with("work"));
    let parent =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::InvalidInput)?);
    assert!(parent == case.join("LocalAppData"));
    let opened = bootstrap::open_existing(&parent, false, |_| Ok(true)).unwrap();
    opened
        .connection
        .execute_batch("PRAGMA cache_size=5; PRAGMA cache_spill=ON; BEGIN IMMEDIATE;")
        .unwrap();
    let changed = format!("XXGame {}", "B".repeat(2800));
    assert_eq!(
        opened
            .connection
            .execute("UPDATE games SET known_name=?1", [changed])
            .unwrap(),
        25
    );
    eprintln!("READY");
    let mut byte = [0];
    io::stdin().lock().read_exact(&mut byte)?;
    Ok(())
}

#[test]
fn verify_reads_committed_pages_or_stops_without_writing_recovery() -> io::Result<()> {
    let vault = Vault::new()?;
    let mut store = seed_paged(&vault);
    let writer = store
        .test_connection()
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let before = snapshot(&vault)?;
    assert_entry(
        &run(&vault, &vault.parent(), &["--verify"])?,
        0,
        "VERIFY_OK\n",
        "",
    );
    unchanged(&vault, &before)?;
    drop(writer);
    let exclusive = store
        .test_connection()
        .transaction_with_behavior(rusqlite::TransactionBehavior::Exclusive)
        .unwrap();
    assert_entry(
        &run(&vault, &vault.parent(), &["--verify"])?,
        1,
        "",
        "VERIFY_BUSY\n",
    );
    unchanged(&vault, &before)?;
    drop(exclusive);
    drop(store);

    let mut child = Worker(
        Command::new(std::env::current_exe()?)
            .args(["--exact", "hot_verify_worker", "--nocapture"])
            .env(CHILD, "1")
            .env("LOCALAPPDATA", vault.parent())
            .current_dir(vault.0.path("work")?)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?,
    );
    let stderr = child.0.stderr.take().unwrap();
    let (send, recv) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut line = String::new();
        let outcome = BufReader::new(stderr).read_line(&mut line).map(|_| line);
        let _ = send.send(outcome);
    });
    assert_eq!(
        recv.recv_timeout(LIMIT)
            .expect("hot journal test barrier")?
            .trim_end(),
        "READY"
    );
    assert!(child.0.try_wait()?.is_none());
    child.0.kill()?;
    child.wait()?;
    let journal = root(&vault).join("playtime.db-journal");
    let journal_size = fs::metadata(journal)?.len();
    assert!(journal_size > 0);
    let before = snapshot(&vault)?;
    assert_entry(
        &run(&vault, &vault.parent(), &["--verify"])?,
        1,
        "",
        "VERIFY_RECOVERY_REQUIRED\n",
    );
    unchanged(&vault, &before)?;
    assert_eq!(
        Store::open_read_only(&vault.parent()).err(),
        Some(StoreIssue::RecoveryRequired)
    );
    drop(Store::open_write(&vault.parent()).unwrap());
    let after_recovery = snapshot(&vault)?;
    assert_entry(
        &run(&vault, &vault.parent(), &["--verify"])?,
        0,
        "VERIFY_OK\n",
        "",
    );
    unchanged(&vault, &after_recovery)?;
    println!(
        "M3H-05 consistent_active_snapshot=1 busy=1 needs_recovery=1 hot_bytes={journal_size} post_recovery=1 readonly_differences=0"
    );
    Ok(())
}

fn seed_paged(vault: &Vault) -> Store {
    let mut store = vault.initial();
    let known = format!("XXGame {}", "A".repeat(2800));
    for id in 0..25 {
        store
            .insert_game(&Game {
                app: AppIdentity::Steam(81_000_301 + id),
                known_name: Some((known.clone(), NameOrigin::Manifest)),
                alias: None,
            })
            .unwrap();
    }
    store
}

#[test]
fn arguments_and_version_pass_through_without_touching_storage() -> io::Result<()> {
    let vault = Vault::new()?;
    // An access-denied storage root distinguishes early dispatch from opening a store.
    fs::create_dir(root(&vault))?;
    let before = snapshot(&vault)?;
    for args in [
        &["--verify", "--once"][..],
        &["--verify", "--verify"],
        &["--verify", "extra"],
    ] {
        assert_entry(
            &run(&vault, &vault.parent(), args)?,
            2,
            "",
            "INVALID_ARGUMENT\n",
        );
    }
    let version = format!("PlaytimeAtlas {}\n", env!("CARGO_PKG_VERSION"));
    assert_entry(
        &run(&vault, &vault.parent(), &["--version"])?,
        0,
        &version,
        "",
    );
    assert_entry(
        &run(&vault, &vault.parent().join("absent"), &[])?,
        1,
        "",
        "EXECUTION_FAILED\n",
    );
    assert_entry(
        &run(&vault, &vault.parent().join("absent"), &["--once"])?,
        1,
        "",
        "EXECUTION_FAILED\n",
    );
    assert_entry(
        &run(&vault, &vault.parent(), &["--report"])?,
        1,
        "",
        "REPORT_DATA_FAILED\n",
    );
    assert_entry(
        &run(&vault, &vault.parent(), &["--dashboard"])?,
        1,
        "",
        "REPORT_DATA_FAILED\n",
    );
    unchanged(&vault, &before)?;
    println!("M3H-06 invalid=3 version=1 pending=0 protected=4 unexpected_writes=0");
    Ok(())
}
