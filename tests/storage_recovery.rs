#![cfg(windows)]
#![allow(
    dead_code,
    reason = "The recovery target reuses the internal storage and test fixtures"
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
#[path = "support/recovery_vfs.rs"]
mod recovery_vfs;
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
use domain::{Game, NameOrigin};
use fixtures::{Fixture, Scenario};
use recovery_vfs::{Fault, Vfs};
use schema::history::{RevisionChange, RevisionEdit};
use schema::runtime::PendingReview;
use schema::runtime::writer::{
    CollectionBase, CollectionChange, CollectionCommit, CollectionReceipt, CollectionResolution,
    CollectionStage,
};
use schema::{Store, StoreIssue};
use std::fs;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use storage::Fixture as Vault;
use writer::{APP, CURRENT, SESSION, count, image, offsets, open, original, plan, point, scan};

const PHASE: &str = "ATLAS_RECOVERY_TEST_PHASE";
const LIMIT: Duration = Duration::from_secs(15);
const OLD: [u8; 16] = [20; 16];
const EXTRA: u8 = 25;
const C_FINAL: u64 = 177 + 54 * EXTRA as u64;
const JOURNAL: &str = "playtime.db-journal";

struct ChildRun(Child);

impl ChildRun {
    fn start(vault: &Vault, fixture: &Fixture, phase: &str) -> io::Result<Self> {
        Ok(Self(
            Command::new(std::env::current_exe()?)
                .args(["--exact", "recovery_worker", "--nocapture"])
                .env(PHASE, phase)
                .env("LOCALAPPDATA", vault.parent())
                .current_dir(fixture.sandbox.path("work")?)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?,
        ))
    }

    fn barrier(&mut self, expected: &str) -> io::Result<()> {
        let mut stream = BufReader::new(self.0.stderr.take().unwrap());
        let (send, receive) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut line = String::new();
            let result = stream.read_line(&mut line).map(|_| line);
            let _ = send.send(result);
            let _ = io::copy(&mut stream, &mut io::sink());
        });
        assert_eq!(
            receive
                .recv_timeout(LIMIT)
                .expect("child barrier")?
                .trim_end(),
            expected
        );
        assert!(
            self.0.try_wait()?.is_none(),
            "worker already exited at barrier"
        );
        Ok(())
    }

    fn abort(mut self) -> io::Result<()> {
        self.0.kill()?;
        assert!(!self.wait()?.success(), "worker did not terminate");
        Ok(())
    }

    fn wait(&mut self) -> io::Result<std::process::ExitStatus> {
        let until = Instant::now() + LIMIT;
        loop {
            if let Some(status) = self.0.try_wait()? {
                return Ok(status);
            }
            assert!(Instant::now() < until, "recovery child timeout");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn finish(mut self, expected: &str) -> io::Result<String> {
        let status = self.wait()?;
        let mut output = String::new();
        self.0.stdout.take().unwrap().read_to_string(&mut output)?;
        let mut err = String::new();
        if let Some(mut stderr) = self.0.stderr.take() {
            stderr.read_to_string(&mut err)?;
        }
        assert!(
            status.success() && err.is_empty() && output.contains("1 passed; 0 failed"),
            "recovery child failed"
        );
        let row = output
            .lines()
            .find(|line| line.starts_with(expected))
            .expect("missing child result");
        assert!(
            row.bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b" =-_".contains(&byte))
        );
        Ok(row.to_owned())
    }
}

impl Drop for ChildRun {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn directory(parent: &Path) -> PathBuf {
    lifecycle::data_directory(parent)
}

fn journal_bytes(parent: &Path) -> io::Result<u64> {
    match fs::metadata(directory(parent).join(JOURNAL)) {
        Ok(info) => Ok(info.len()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error),
    }
}

fn extra_id(index: u8) -> u32 {
    81_000_200 + u32::from(index)
}

fn label(letter: char) -> String {
    format!("XXGame {}", letter.to_string().repeat(2800))
}

fn seed() -> io::Result<(Vault, Fixture)> {
    let vault = Vault::new()?;
    let mut source = Fixture::new(Scenario::F05)?;
    let mut store = vault.initial();
    for app in
        std::iter::once(APP).chain((0..EXTRA).map(|index| AppIdentity::Steam(extra_id(index))))
    {
        store
            .insert_game(&Game {
                app,
                known_name: Some((label('A'), NameOrigin::Manifest)),
                alias: None,
            })
            .unwrap();
    }
    store.append_original(&original(OLD)).unwrap();
    store
        .append_revision(RevisionEdit {
            request: [80; 16],
            session: OLD,
            expected_revision: 0,
            change: RevisionChange::SetExcluded(true),
            reason: Some("XXGame review"),
        })
        .unwrap();
    let base = store.collection_base().unwrap();
    let first = plan(
        &source.sandbox.path("Steam Root")?,
        &base,
        11,
        Some(CollectionChange::Open(open(SESSION))),
    );
    assert_eq!(
        store.commit_collection(&first, || false),
        Ok(CollectionReceipt::Applied(3))
    );
    drop(store);
    source.advance()?;
    source.sandbox.create_dir("Steam Root/steamapps")?;
    for index in 0..EXTRA {
        let app = extra_id(index);
        let record = format!("[2032-01-02 20:00:00] AppID {app} adding PID 4101\r\n");
        assert_eq!(record.len(), 54);
        source.sandbox.append(CURRENT, record.as_bytes())?;
        let manifest = format!("AppState {{ appid {app} name \"{}\" }}", label('B'));
        source.sandbox.write(
            &format!("Steam Root/steamapps/appmanifest_{app}.acf"),
            manifest.as_bytes(),
        )?;
    }
    Ok((vault, source))
}

fn recovery_plan<'base>(source: &Path, base: &'base CollectionBase) -> CollectionCommit<'base> {
    let candidate = scan(source, base);
    let current = &candidate.sources()[1];
    let range = current.review.as_ref().expect("F05 range");
    assert_eq!(range.bytes, 0..54);
    let review = PendingReview {
        id: [31; 16],
        generation: current.generation.unwrap(),
        reason: range.reason,
        bytes: 0..54,
        app: APP,
        session: Some(SESSION),
        first_known: Some(point(20)),
        last_known: None,
    };
    let claims: Vec<_> = candidate.observations().collect();
    assert_eq!(claims.len(), 2 + usize::from(EXTRA));
    let mut results = candidate.results();
    results
        .apply(&claims[..2], CollectionChange::Archive(original(SESSION)))
        .unwrap();
    for (index, claim) in (0..EXTRA).zip(&claims[2..]) {
        let mut open = open([index + 101; 16]);
        open.app = AppIdentity::Steam(extra_id(index));
        assert_eq!(claim.observation().app, open.app);
        results
            .apply(std::slice::from_ref(claim), CollectionChange::Open(open))
            .unwrap();
    }
    candidate.bind([12; 16], results, vec![review]).unwrap()
}

fn check_state(store: &mut Store, committed: bool) {
    let version = if committed { 4 } else { 3 };
    let state = store.state().unwrap();
    assert_eq!(state.data_version, version);
    assert_eq!(state.cursor_version, if committed { 2 } else { 1 });
    assert_eq!(
        offsets(store),
        if committed {
            [Some(54), Some(C_FINAL)]
        } else {
            [None, Some(54)]
        }
    );
    assert_eq!(count(store, "sessions"), if committed { 2 } else { 1 });
    assert_eq!(
        count(store, "write_requests"),
        if committed { 3 } else { 2 }
    );
    assert_eq!(count(store, "pending_reviews"), i64::from(committed));
    assert_eq!(
        count(store, "open_sessions"),
        if committed { i64::from(EXTRA) } else { 1 }
    );
    assert_eq!(count(store, "revisions"), 1);
    assert!(store.current_session(OLD).unwrap().1.excluded);
    assert!(!store.revision(OLD, 1).unwrap().before.excluded);
    assert_eq!(store.open_session(SESSION).unwrap().is_none(), committed);
    let known_name = label(if committed { 'B' } else { 'A' });
    for index in 0..EXTRA {
        let app = AppIdentity::Steam(extra_id(index));
        assert!(
            store
                .game(app)
                .unwrap()
                .unwrap()
                .known_name
                .as_ref()
                .unwrap()
                .0
                == known_name
        );
        assert_eq!(
            store.open_session([index + 101; 16]).unwrap().is_some(),
            committed
        );
    }
    if committed {
        let reviews = store.pending_reviews(2, None, 2).unwrap();
        assert!(
            reviews.len() == 1
                && reviews[0].bytes == (0..54)
                && reviews[0].session == Some(SESSION)
        );
    }
    let page = store
        .history_snapshot()
        .unwrap()
        .page_after(None, 3)
        .unwrap();
    assert!(page[0].original == original(OLD));
    if committed {
        assert!(page[1].original == original(SESSION));
    }
}

fn verify_engine(parent: &Path) {
    let clean = bootstrap::open_existing(parent, true, |_| Ok(true)).expect("engine readback");
    assert!(
        clean
            .connection
            .query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))
            .unwrap()
            == "ok"
    );
    let mut keys = clean
        .connection
        .prepare("PRAGMA foreign_key_check")
        .unwrap();
    assert!(keys.query([]).unwrap().next().unwrap().is_none());
}

fn park(tag: &str) {
    eprintln!("{tag}");
    let mut byte = [0];
    io::stdin()
        .lock()
        .read_exact(&mut byte)
        .expect("test cancellation socket closed");
    assert_eq!(byte, *b"R");
}

#[test]
fn recovery_worker() -> io::Result<()> {
    let Ok(phase) = std::env::var(PHASE) else {
        return Ok(());
    };
    let work = std::env::current_dir()?;
    let source = work.parent().unwrap();
    let parent =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::InvalidInput)?);
    let temporary = sandbox::temporary_parent()?;
    for root in [source, parent.parent().unwrap()] {
        let owner = root.parent().expect("isolated owner");
        assert!(root.ends_with("隔离 case") && owner.parent() == Some(temporary.as_path()));
        assert!(
            owner
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("atlas-fixture-")
        );
    }
    assert!(work.ends_with("work") && parent.ends_with("LocalAppData"));
    let source = source.join("Steam Root");
    match phase.as_str() {
        "B0" => {
            let _ = bootstrap::initialize(
                &parent,
                |tx| {
                    park("B0");
                    schema::create_schema(tx)
                },
                |_| Ok(true),
            )
            .expect("fixture initialization");
        }
        "partial" => {
            assert_eq!(
                Store::open_read_only(&parent).err(),
                Some(StoreIssue::IncompleteInitialization)
            );
            assert_eq!(
                Store::open_write(&parent).err(),
                Some(StoreIssue::IncompleteInitialization)
            );
            println!("reopen incomplete=true");
        }
        "B1" | "B2" | "B3" => {
            let mut store = Store::open_write(&parent).unwrap();
            store.test_cache_spill().unwrap();
            let base = store.collection_base().unwrap();
            let batch = recovery_plan(&source, &base);
            assert_eq!(
                store.test_commit_collection(&batch, |stage| {
                    if matches!(
                        (&*phase, stage),
                        ("B1", CollectionStage::Change(0))
                            | ("B2", CollectionStage::Receipt)
                            | ("B3", CollectionStage::Committed)
                    ) {
                        park(&phase);
                    }
                    Ok(())
                }),
                Ok(CollectionReceipt::Applied(4))
            );
        }
        "old" | "new" => {
            let hot = match Store::open_read_only(&parent) {
                Ok(_) => false,
                Err(StoreIssue::RecoveryRequired) => true,
                _ => panic!("unexpected probe result"),
            };
            let mut store = Store::open_write(&parent)
                .unwrap_or_else(|issue| panic!("recovery open category {issue:?}"));
            check_state(&mut store, phase == "new");
            drop(store);
            verify_engine(&parent);
            assert_eq!(journal_bytes(&parent)?, 0);
            println!("reopen {phase} hot={hot}");
        }
        _ => panic!("unknown recovery phase"),
    }
    Ok(())
}

#[test]
fn interrupted_first_build_keeps_the_published_pair_untouched() -> io::Result<()> {
    let vault = Vault::new()?;
    let fixture = Fixture::new(Scenario::F00)?;
    let mut child = ChildRun::start(&vault, &fixture, "B0")?;
    child.barrier("B0")?;
    let root = directory(&vault.parent());
    assert!(root.join("playtime.key").is_file() && !root.join("playtime.key.tmp").exists());
    child.abort()?;
    let original = vault.0.snapshot()?;
    for _ in 0..2 {
        ChildRun::start(&vault, &fixture, "partial")?.finish("reopen incomplete=true")?;
        assert!(vault.0.snapshot()? == original);
    }
    println!("M3G-01 b0_killed=1 independent_reopen=2 incomplete=2 pair_unchanged=true");
    fixture.cleanup()
}

#[test]
fn genuine_process_termination_recovers_pre_or_post_commit_state() -> io::Result<()> {
    let mut hot = 0;
    let mut nonempty = 0;
    let mut largest = 0;
    let mut rejected_hot_key = 0;
    let mut reopen_max_ms = 0;
    let mut retry_max_ms = 0;
    for phase in ["B1", "B2", "B3"] {
        for _ in 0..3 {
            let (vault, fixture) = seed()?;
            let source = fixture.sandbox.path("Steam Root")?;
            let mut store = Store::open_write(&vault.parent()).unwrap();
            let base = store.collection_base().unwrap();
            let proposal = recovery_plan(&source, &base);
            drop(store);
            let mut child = ChildRun::start(&vault, &fixture, phase)?;
            child.barrier(phase)?;
            child.abort()?;
            let bytes = journal_bytes(&vault.parent())?;
            nonempty += usize::from(bytes != 0);
            largest = largest.max(bytes);
            let committed = phase == "B3";
            if !committed
                && rejected_hot_key == 0
                && Store::open_read_only(&vault.parent()).err()
                    == Some(StoreIssue::RecoveryRequired)
            {
                let wrong = Vault::new()?;
                drop(wrong.initial());
                let envelope = directory(&vault.parent()).join("playtime.key");
                let original_envelope = fs::read(&envelope)?;
                fs::write(
                    &envelope,
                    fs::read(directory(&wrong.parent()).join("playtime.key"))?,
                )?;
                let before = vault.0.snapshot()?;
                let result = Store::open_write(&vault.parent()).err();
                let after = vault.0.snapshot()?;
                fs::write(&envelope, original_envelope)?;
                assert_eq!(result, Some(StoreIssue::DatabaseUnreadable));
                assert!(
                    before == after,
                    "wrong protected envelope changed hot database"
                );
                rejected_hot_key += 1;
            }
            let reopen_start = Instant::now();
            let summary = ChildRun::start(&vault, &fixture, if committed { "new" } else { "old" })?
                .finish(if committed {
                    "reopen new "
                } else {
                    "reopen old "
                })?;
            reopen_max_ms = reopen_max_ms.max(reopen_start.elapsed().as_millis());
            hot += usize::from(summary.ends_with("hot=true"));
            if committed {
                assert_eq!(bytes, 0);
            }
            let mut store = Store::open_write(&vault.parent()).unwrap();
            let resolution = if committed {
                CollectionResolution::Committed(4)
            } else {
                CollectionResolution::Retry
            };
            assert_eq!(store.resolve_collection(&proposal), Ok(resolution));
            let receipt = if committed {
                CollectionReceipt::Replay(4)
            } else {
                CollectionReceipt::Applied(4)
            };
            let retry_start = Instant::now();
            assert_eq!(store.commit_collection(&proposal, || false), Ok(receipt));
            retry_max_ms = retry_max_ms.max(retry_start.elapsed().as_millis());
            assert_eq!(
                store.commit_collection(&proposal, || false),
                Ok(CollectionReceipt::Replay(4))
            );
            check_state(&mut store, true);
            drop(store);
            fixture.cleanup()?;
        }
    }
    assert!(nonempty > 0 && hot > 0, "no hot-journal evidence");
    assert_eq!(rejected_hot_key, 1);
    println!("M3G-02 b1_killed=3 b2_killed=3 independent_old=6 applied_after_retry=6 mixed=0");
    println!("M3G-03 b3_killed=3 independent_new=3 reused_receipts=3 mixed=0");
    println!(
        "M3G-05 nonempty_journals={nonempty} recovery_required={hot} largest_bytes={largest} normalized_after_open=9 rejected_wrong_hot_key={rejected_hot_key}"
    );
    println!("M3I recovery_reopen_max_ms={reopen_max_ms} recovery_retry_max_ms={retry_max_ms}");
    Ok(())
}

#[test]
fn unknown_outcomes_require_a_fresh_connection_and_request_check() -> io::Result<()> {
    for committed in [false, true] {
        let (vault, fixture) = seed()?;
        let source = fixture.sandbox.path("Steam Root")?;
        let mut store = Store::open_write(&vault.parent()).unwrap();
        let base = store.collection_base().unwrap();
        let batch = recovery_plan(&source, &base);
        let result = if committed {
            store.test_commit_collection(&batch, |stage| {
                if stage == CollectionStage::Committed {
                    Err(StoreIssue::Query)
                } else {
                    Ok(())
                }
            })
        } else {
            store.test_connection().commit_hook(Some(|| true)).unwrap();
            store.commit_collection(&batch, || false)
        };
        assert_eq!(result, Err(StoreIssue::CommitUncertain));
        assert_eq!(
            store.resolve_collection(&batch),
            Err(StoreIssue::CommitUncertain)
        );
        assert_eq!(
            store.commit_collection(&batch, || false),
            Err(StoreIssue::CommitUncertain)
        );
        drop(store);
        let mut store = Store::open_write(&vault.parent()).unwrap();
        check_state(&mut store, committed);
        assert_eq!(
            store.resolve_collection(&batch),
            Ok(if committed {
                CollectionResolution::Committed(4)
            } else {
                CollectionResolution::Retry
            })
        );
        assert_eq!(
            store.commit_collection(&batch, || false),
            Ok(if committed {
                CollectionReceipt::Replay(4)
            } else {
                CollectionReceipt::Applied(4)
            })
        );
        check_state(&mut store, true);
        fixture.cleanup()?;
    }
    println!(
        "M3G-04 unknown_old=1 unknown_new=1 quarantined_connections=2 distinct_commits_per_fixture=1"
    );
    Ok(())
}

#[test]
fn locks_and_read_only_targets_do_not_leave_a_partial_write() -> io::Result<()> {
    let (vault, fixture) = seed()?;
    let source = fixture.sandbox.path("Steam Root")?;
    let mut store = Store::open_write(&vault.parent()).unwrap();
    let base = store.collection_base().unwrap();
    let batch = recovery_plan(&source, &base);
    let before = image(&mut store);
    let mut holder = Store::open_write(&vault.parent()).unwrap();
    store
        .test_connection()
        .busy_timeout(Duration::from_millis(50))
        .unwrap();
    let lock = holder
        .test_connection()
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let start = Instant::now();
    assert_eq!(
        store.commit_collection(&batch, || false),
        Err(StoreIssue::Busy)
    );
    assert!(start.elapsed() < Duration::from_secs(3));
    drop(lock);
    drop(holder);
    let mut ro = Store::open_read_only(&vault.parent()).unwrap();
    assert_eq!(
        ro.commit_collection(&batch, || false),
        Err(StoreIssue::ReadOnly)
    );
    let guard = ro.history_snapshot().unwrap();
    assert_eq!(
        store.commit_collection(&batch, || false),
        Err(StoreIssue::CommitBusy)
    );
    assert_eq!(guard.state.data_version, 3);
    drop(guard);
    drop(ro);
    assert!(image(&mut store) == before);
    drop(store);
    let root = directory(&vault.parent());
    let db = root.join("playtime.db");
    let permissions = fs::metadata(&db)?.permissions();
    let mut readonly = permissions.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&db, readonly)?;
    let readonly_result = Store::open_write(&vault.parent()).err();
    fs::set_permissions(&db, permissions)?;
    assert!(matches!(
        readonly_result,
        Some(StoreIssue::Access | StoreIssue::InvalidWriteSettings | StoreIssue::Query)
    ));
    let icacls = PathBuf::from(std::env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?)
        .join("System32/icacls.exe");
    let denied = Command::new(&icacls)
        .arg(&root)
        .args(["/deny", "*S-1-1-0:(WD,AD)"])
        .output()?;
    assert!(denied.status.success(), "synthetic directory deny setup");
    let blocked = Store::open_write(&vault.parent()).err();
    let restored = Command::new(icacls)
        .arg(&root)
        .args(["/remove:d", "*S-1-1-0"])
        .output()?;
    assert!(
        restored.status.success(),
        "synthetic directory deny restoration"
    );
    assert_eq!(blocked, Some(StoreIssue::Access));
    let mut store = Store::open_write(&vault.parent()).unwrap();
    assert!(image(&mut store) == before);
    assert_eq!(
        store.commit_collection(&batch, || false),
        Ok(CollectionReceipt::Applied(4))
    );
    check_state(&mut store, true);
    println!(
        "M3G-06 begin_busy=1 commit_busy=1 readonly_connection=1 readonly_file=1 restricted_directory=1 resumed=1 partial=0"
    );
    fixture.cleanup()
}

#[test]
fn real_engine_receives_full_write_and_sync_failures() -> io::Result<()> {
    for fault in [Fault::Full, Fault::Write, Fault::Sync] {
        let (vault, fixture) = seed()?;
        let source = fixture.sandbox.path("Steam Root")?;
        let vfs = Vfs::install();
        let mut store = Store::open_write(&vault.parent()).unwrap();
        let before = image(&mut store);
        let base = store.collection_base().unwrap();
        let batch = recovery_plan(&source, &base);
        vfs.arm(fault);
        let result = store.commit_collection(&batch, || false);
        assert_eq!(vfs.hit(), Some(fault));
        assert!(
            matches!(
                result,
                Err(StoreIssue::StorageFull | StoreIssue::StorageIo | StoreIssue::CommitUncertain)
            ),
            "{fault:?}: unexpected writer result {result:?}"
        );
        drop(store);
        drop(vfs);
        let mut store = Store::open_write(&vault.parent()).unwrap();
        assert!(image(&mut store) == before);
        assert_eq!(
            store.resolve_collection(&batch),
            Ok(CollectionResolution::Retry)
        );
        assert_eq!(
            store.commit_collection(&batch, || false),
            Ok(CollectionReceipt::Applied(4))
        );
        check_state(&mut store, true);
        fixture.cleanup()?;
    }
    println!("M3G-07 vfs_full=1 vfs_write=1 vfs_sync=1 mixed=0 retries=3");
    Ok(())
}

#[test]
fn damaged_missing_and_incompatible_pairs_remain_unchanged() -> io::Result<()> {
    for fault in ["damage", "envelope", "version"] {
        let vault = Vault::new()?;
        drop(vault.initial());
        let root = directory(&vault.parent());
        let parked = root.join("playtime.key.tmp");
        let envelope = root.join("playtime.key");
        let expected = match fault {
            "damage" => {
                fs::write(root.join("playtime.db"), [0u8; 4096])?;
                StoreIssue::DatabaseUnreadable
            }
            "envelope" => {
                // Move within the owned sandbox to a non-product filename.
                fs::rename(&envelope, vault.0.path("work")?.join("parked-key"))?;
                StoreIssue::IncompleteInitialization
            }
            _ => {
                let raw = bootstrap::open_existing(&vault.parent(), false, |_| Ok(true)).unwrap();
                raw.connection
                    .pragma_update(None, "user_version", 99)
                    .unwrap();
                StoreIssue::UnsupportedSchemaVersion
            }
        };
        let before = vault.0.snapshot()?;
        for _ in 0..2 {
            assert_eq!(Store::open_read_only(&vault.parent()).err(), Some(expected));
            assert_eq!(Store::open_write(&vault.parent()).err(), Some(expected));
            assert!(Store::initialize(&vault.parent()).is_err());
            assert!(vault.0.snapshot()? == before);
            assert!(!parked.exists());
        }
        if fault == "envelope" {
            fs::rename(vault.0.path("work")?.join("parked-key"), envelope)?;
            verify_engine(&vault.parent());
        }
        let control = Vault::new()?;
        drop(control.initial());
        verify_engine(&control.parent());
    }
    println!(
        "M3G-08 damaged=1 missing_envelope=1 unknown_version=1 reopen_rounds=6 intact_controls=3 changes=0"
    );
    Ok(())
}
