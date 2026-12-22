#![cfg(windows)]

#[path = "../src/storage/access.rs"]
mod access;
#[path = "../src/storage/bootstrap.rs"]
mod bootstrap;
#[path = "../src/collection/mod.rs"]
pub mod collection;
#[path = "../src/storage/engine.rs"]
mod engine;
#[path = "../src/storage/keys.rs"]
mod keys;
#[path = "support/sandbox.rs"]
pub mod sandbox;
pub use steam_playtime_atlas::lifecycle;

use access::{AccessIssue, CurrentUser};
use bootstrap::{
    BootstrapIssue as Issue, InitializationStep as Step, initialize, initialize_with_gate,
    open_existing,
};
use collection::local_path::PathIssue;
use engine::EngineIssue;
use keys::{DatabaseKey, KeyIssue};
use lifecycle::data_directory;
use rusqlite::{Connection, Error as SqlError, Transaction};
use sandbox::{Sandbox, plain_metadata};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const KEY: &str = "playtime.key";
const DB: &str = "playtime.db";
const TEMP: &str = "playtime.key.tmp";
const CHILD: &str = "ATLAS_BOOTSTRAP_TEST_ACTION";
const ROOT: &str = "ATLAS_BOOTSTRAP_TEST_ROOT";
const LIMIT: Duration = Duration::from_secs(15);

struct Case(Sandbox);

impl Case {
    fn new() -> io::Result<Self> {
        Ok(Self(Sandbox::new()?))
    }

    fn parent(&self) -> PathBuf {
        self.0.path("LocalAppData").expect("fixture parent")
    }

    fn root(&self) -> PathBuf {
        data_directory(&self.parent())
    }

    fn private_empty(&self) {
        CurrentUser::load()
            .unwrap()
            .create_directory(&self.root())
            .unwrap();
    }

    fn create(&self) {
        let opened = initialize(&self.parent(), |tx| seed(tx, 17), schema)
            .unwrap_or_else(|issue| panic!("{issue:?}"));
        assert!(opened.engine.provider.eq_ignore_ascii_case("openssl"));
        assert_eq!(value(&opened.connection), 17);
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        let root = self.root();
        let Ok(meta) = plain_metadata(&root) else {
            return;
        };
        if !meta.is_dir() {
            return;
        }
        self.0.check_sentinel().expect("fixture sentinel changed");
        let files = fs::read_dir(&root)
            .expect("inspect fixture")
            .map(|entry| {
                let entry = entry.expect("inspect entry");
                assert!(matches!(
                    entry.file_name().to_str(),
                    Some(DB | KEY | TEMP | "playtime.db-journal" | "Dashboard.html" | "synthetic")
                ));
                assert!(plain_metadata(&entry.path()).is_ok_and(|meta| meta.is_file()));
                entry.path()
            })
            .collect::<Vec<_>>();
        for path in files {
            fs::remove_file(path).expect("remove owned fixture file");
        }
        fs::remove_dir(root).expect("remove owned fixture root");
    }
}

fn seed(tx: &Transaction<'_>, value: i64) -> Result<(), SqlError> {
    tx.execute_batch("CREATE TABLE bootstrap_probe(value INTEGER NOT NULL)")?;
    tx.execute("INSERT INTO bootstrap_probe VALUES (?1)", [value])?;
    Ok(())
}

fn schema(db: &Connection) -> Result<bool, SqlError> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='bootstrap_probe' AND type='table')",
        [],
        |row| row.get(0),
    )
}

fn value(db: &Connection) -> i64 {
    db.query_row("SELECT value FROM bootstrap_probe", [], |row| row.get(0))
        .unwrap()
}

fn rejected(parent: &Path, expected: Issue) {
    for read_only in [true, false] {
        assert_eq!(
            open_existing(parent, read_only, schema).err(),
            Some(expected)
        );
    }
}

fn rejects_initialization(parent: &Path, expected: Issue) {
    assert_eq!(
        initialize(parent, |_| panic!("unexpected initialization"), schema).err(),
        Some(expected)
    );
}

struct Worker(Child);

impl Worker {
    fn spawn(action: &str, path: &Path) -> io::Result<Self> {
        Ok(Self(
            Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "native_process_bootstrap",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env(CHILD, action)
                .env(ROOT, path)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?,
        ))
    }

    fn finish(mut self, path: &Path) -> io::Result<()> {
        let deadline = Instant::now() + LIMIT;
        let status = loop {
            if let Some(status) = self.0.try_wait()? {
                break status;
            }
            assert!(Instant::now() < deadline, "bootstrap child timed out");
            std::thread::sleep(Duration::from_millis(5));
        };
        let mut out = String::new();
        let mut err = String::new();
        self.0.stdout.take().unwrap().read_to_string(&mut out)?;
        if let Some(mut stderr) = self.0.stderr.take() {
            stderr.read_to_string(&mut err)?;
        }
        assert!(!out.contains(&*path.to_string_lossy()) && !err.contains(&*path.to_string_lossy()));
        if !status.success() {
            // Child panics can contain only fixed test expressions and sanitized error enums.
            let category = err
                .lines()
                .find(|line| line.starts_with("BOOTSTRAP_ERROR "));
            panic!("bootstrap child failed: {category:?}");
        }
        assert!(err.is_empty());
        assert!(out.contains("1 passed; 0 failed"));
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

fn child(action: &str, path: &Path) -> io::Result<()> {
    let opened = |result: Result<bootstrap::OpenDatabase, Issue>| {
        result.unwrap_or_else(|issue| {
            eprintln!("BOOTSTRAP_ERROR {issue:?}");
            panic!("storage operation failed")
        })
    };
    match action {
        "create-a" => assert_eq!(
            value(&opened(initialize(path, |tx| seed(tx, 17), schema)).connection),
            17
        ),
        "create-b" => assert_eq!(
            value(&opened(initialize(path, |tx| seed(tx, 23), schema)).connection),
            23
        ),
        "read-a" => assert_eq!(
            value(&opened(open_existing(path, true, schema)).connection),
            17
        ),
        "read-b" => assert_eq!(
            value(&opened(open_existing(path, false, schema)).connection),
            23
        ),
        "first" => {
            let result = initialize_with_gate(
                path,
                |tx| seed(tx, 17),
                schema,
                |step| {
                    if step == Step::Random {
                        eprintln!("LOCKED");
                        let mut byte = [0];
                        io::stdin().read_exact(&mut byte).expect("process barrier");
                        assert_eq!(byte, *b"R");
                    }
                    Ok(())
                },
            );
            assert_eq!(value(&opened(result).connection), 17);
        }
        "second" => {
            eprintln!("READY");
            assert_eq!(
                initialize(path, |_| panic!("second initialization"), schema).err(),
                Some(Issue::AlreadyInitialized)
            );
        }
        "scope-owner" => {
            let guarded = path.join("owned");
            fs::create_dir(&guarded)?;
            assert_eq!(
                value(&opened(initialize(&guarded, |tx| seed(tx, 17), schema)).connection),
                17
            );
            let control = DatabaseKey::generate().unwrap().protect().unwrap();
            let mut envelope = File::create_new(path.join("control.key"))?;
            envelope.write_all(&control)?;
            envelope.sync_all()?;
            assert!(DatabaseKey::unprotect(&control).is_ok());
            println!("M3B scope_a acl_owner=readable dpapi_owner=unwrapped");
        }
        "scope-other" => {
            let data = data_directory(&path.join("owned"));
            for name in [KEY, DB] {
                assert_eq!(
                    File::open(data.join(name)).err().map(|error| error.kind()),
                    Some(io::ErrorKind::PermissionDenied)
                );
            }
            let control = File::open(path.join("control.key"))?;
            assert_eq!(DatabaseKey::read(control).err(), Some(KeyIssue::Unprotect));
            println!("M3B scope_b acl_other=denied control=readable dpapi_other=denied");
        }
        _ => panic!("unknown test action"),
    }
    Ok(())
}

#[test]
fn native_process_bootstrap() -> io::Result<()> {
    if let Ok(action) = std::env::var(CHILD) {
        let root = PathBuf::from(std::env::var_os(ROOT).ok_or(io::ErrorKind::InvalidInput)?);
        assert!(root.is_absolute());
        return child(&action, &root);
    }
    let a = Case::new()?;
    let b = Case::new()?;
    for (case, create, read) in [(&a, "create-a", "read-a"), (&b, "create-b", "read-b")] {
        Worker::spawn(create, &case.parent())?.finish(&case.parent())?;
        let before = case.0.snapshot()?;
        Worker::spawn(read, &case.parent())?.finish(&case.parent())?;
        assert!(case.0.snapshot()? == before);
        assert!(!case.root().join(TEMP).exists());
    }
    let a_key = DatabaseKey::read(File::open(a.root().join(KEY))?).unwrap();
    let b_key = DatabaseKey::read(File::open(b.root().join(KEY))?).unwrap();
    assert!(a_key.bytes() != b_key.bytes(), "independent keys matched");
    for (case, key) in [(&a, &a_key), (&b, &b_key)] {
        for data in case.0.snapshot()?.values() {
            assert!(
                !data
                    .windows(key.bytes().len())
                    .any(|bytes| bytes == key.bytes()),
                "unprotected key found in fixture"
            );
        }
    }
    println!("M3B-01 roots=2 reopened=2 different_keys=true staged_files=0");
    println!("M3B-08 unprotected_key_matches=0 child_path_matches=0");
    Ok(())
}

#[test]
fn absent_partial_and_nonempty_roots_are_preserved() -> io::Result<()> {
    let empty = Case::new()?;
    rejected(&empty.parent(), Issue::NotInitialized);
    assert!(!empty.root().exists());
    empty.private_empty();
    rejected(&empty.parent(), Issue::NotInitialized);
    assert_eq!(fs::read_dir(empty.root())?.count(), 0);
    empty.create();
    rejects_initialization(&empty.parent(), Issue::AlreadyInitialized);
    for (file, issue) in [
        (DB, Issue::MissingEnvelope),
        (KEY, Issue::MissingDatabase),
        (TEMP, Issue::IncompleteInitialization),
        ("Dashboard.html", Issue::OccupiedDirectory),
        ("playtime.db-journal", Issue::OccupiedDirectory),
        ("synthetic", Issue::OccupiedDirectory),
    ] {
        let fixture = Case::new()?;
        fixture.private_empty();
        fs::write(fixture.root().join(file), b"synthetic untouched")?;
        let original = fixture.0.snapshot()?;
        rejected(&fixture.parent(), issue);
        rejects_initialization(&fixture.parent(), issue);
        assert!(fixture.0.snapshot()? == original);
    }
    println!("M3B-02 missing=1 empty=1 occupied_or_partial=6");
    Ok(())
}

#[test]
fn missing_invalid_and_wrong_pair_never_reset_the_database() -> io::Result<()> {
    let a = Case::new()?;
    let b = Case::new()?;
    a.create();
    b.create();
    let root = a.root();
    let relocated = a.0.path("work")?.join("temporarily-removed");
    for (name, issue) in [(DB, Issue::MissingDatabase), (KEY, Issue::MissingEnvelope)] {
        let file = root.join(name);
        fs::rename(&file, &relocated)?;
        let original = a.0.snapshot()?;
        rejected(&a.parent(), issue);
        rejects_initialization(&a.parent(), issue);
        assert!(a.0.snapshot()? == original);
        fs::rename(&relocated, file)?;
    }
    let stored = root.join(KEY);
    let valid = fs::read(&stored)?;
    let mut future = valid.clone();
    future[8] = 99;
    for (bad, issue) in [
        (valid[..9].to_vec(), Issue::Key(KeyIssue::Format)),
        (future, Issue::Key(KeyIssue::Unsupported)),
        (
            valid[..valid.len() / 2].to_vec(),
            Issue::Key(KeyIssue::Unprotect),
        ),
        (
            vec![0; keys::MAX_ENVELOPE_BYTES + 1],
            Issue::Key(KeyIssue::Format),
        ),
        (
            fs::read(b.root().join(KEY))?,
            Issue::Engine(EngineIssue::DatabaseUnreadable),
        ),
    ] {
        fs::write(&stored, bad)?;
        let original = a.0.snapshot()?;
        rejected(&a.parent(), issue);
        rejects_initialization(&a.parent(), Issue::AlreadyInitialized);
        assert!(a.0.snapshot()? == original);
    }
    fs::write(stored, valid)?;
    assert_eq!(
        value(
            &open_existing(&a.parent(), true, schema)
                .unwrap_or_else(|err| panic!("{err:?}"))
                .connection
        ),
        17
    );
    println!("M3B-03 missing=2 invalid_envelopes=4 wrong_pair=1 recovered_original=true");
    Ok(())
}

#[test]
fn initialization_failures_leave_classified_reopen_states() -> io::Result<()> {
    for (stage, issue, reopen) in [
        (
            Step::Random,
            Issue::Key(KeyIssue::Random),
            Issue::NotInitialized,
        ),
        (
            Step::Protect,
            Issue::Key(KeyIssue::Protect),
            Issue::NotInitialized,
        ),
        (
            Step::Write,
            Issue::StageWrite,
            Issue::IncompleteInitialization,
        ),
        (
            Step::Publish,
            Issue::StagePublish,
            Issue::IncompleteInitialization,
        ),
    ] {
        let fixture = Case::new()?;
        let failure = initialize_with_gate(
            &fixture.parent(),
            |_| panic!("pre-publication failure reached SQL"),
            schema,
            |step| {
                if step == stage { Err(issue) } else { Ok(()) }
            },
        );
        assert_eq!(failure.err(), Some(issue));
        let before = fixture.0.snapshot()?;
        rejected(&fixture.parent(), reopen);
        if reopen != Issue::NotInitialized {
            rejects_initialization(&fixture.parent(), reopen);
        }
        assert!(fixture.0.snapshot()? == before);
    }
    for (step, name, expected) in [
        (Step::Protect, TEMP, Issue::StageWrite),
        (Step::Publish, KEY, Issue::StagePublish),
    ] {
        let fixture = Case::new()?;
        let existing = fixture.root().join(name);
        let failed = initialize_with_gate(
            &fixture.parent(),
            |_| panic!("unexpected SQL after name collision"),
            schema,
            |reached| {
                if reached == step {
                    File::create_new(&existing)
                        .unwrap()
                        .write_all(b"pre-existing control")
                        .unwrap();
                }
                Ok(())
            },
        );
        assert_eq!(failed.err(), Some(expected));
        assert!(fs::read(&existing)? == b"pre-existing control");
        rejected(&fixture.parent(), Issue::IncompleteInitialization);
    }
    let fixture = Case::new()?;
    let failed = initialize(
        &fixture.parent(),
        |tx| {
            seed(tx, 17)?;
            Err(SqlError::InvalidQuery)
        },
        schema,
    );
    assert_eq!(
        failed.err(),
        Some(Issue::Engine(EngineIssue::InitializationFailed))
    );
    let snapshot = fixture.0.snapshot()?;
    let reopen = open_existing(&fixture.parent(), true, schema).err();
    assert!(matches!(
        reopen,
        Some(Issue::Engine(
            EngineIssue::EmptyFile | EngineIssue::UnexpectedSchema
        ))
    ));
    rejects_initialization(&fixture.parent(), Issue::AlreadyInitialized);
    assert!(fixture.0.snapshot()? == snapshot);
    println!("M3B-04 injected=4 name_collisions=2 rollback=1 existing_files_preserved=true");
    Ok(())
}

fn receive_event(child: &mut Worker) -> mpsc::Receiver<io::Result<String>> {
    let stderr = child.0.stderr.take().unwrap();
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines() {
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    receiver
}

#[test]
fn competing_processes_only_publish_one_pair() -> io::Result<()> {
    let fixture = Case::new()?;
    let parent = fixture.parent();
    let mut first = Worker::spawn("first", &parent)?;
    let events1 = receive_event(&mut first);
    assert_eq!(
        events1.recv_timeout(LIMIT).expect("first process event")?,
        "LOCKED"
    );
    let mut second = Worker::spawn("second", &parent)?;
    let events2 = receive_event(&mut second);
    assert_eq!(
        events2.recv_timeout(LIMIT).expect("second process event")?,
        "READY"
    );
    first.0.stdin.take().unwrap().write_all(b"R")?;
    first.finish(&parent)?;
    second.finish(&parent)?;
    assert!(matches!(
        events1.recv_timeout(LIMIT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
    assert!(matches!(
        events2.recv_timeout(LIMIT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
    let db = open_existing(&parent, true, schema).unwrap_or_else(|err| panic!("{err:?}"));
    assert_eq!(value(&db.connection), 17);
    assert!(!fixture.root().join(TEMP).exists());
    println!("M3B-05 processes=2 published_pairs=1 staged_files=0");
    Ok(())
}

#[test]
fn rejects_remote_redirected_and_hard_linked_targets() -> io::Result<()> {
    for path in [
        r"\\synthetic.invalid\share",
        r"\\?\C:\synthetic",
        "relative",
    ] {
        rejected(Path::new(path), Issue::Path(PathIssue::InvalidPath));
    }
    let mut fixture = Case::new()?;
    let external = fixture.0.path("work")?;
    fixture.0.write("work/untouched", b"untouched")?;
    let outside = fixture.0.path("work/untouched")?;
    let result = Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/J", "SteamPlaytimeAtlas", "..\\work"])
        .current_dir(fixture.parent())
        .output()?;
    assert!(result.status.success());
    let redirected = open_existing(&fixture.parent(), true, schema).err();
    let init = initialize(&fixture.parent(), |_| panic!("redirected"), schema).err();
    fs::remove_dir(fixture.root())?;
    assert_eq!(redirected, Some(Issue::Path(PathIssue::ReparsePoint)));
    assert_eq!(init, redirected);
    fixture.create();
    let journal = fixture.root().join("playtime.db-journal");
    let parked = external.join("original-journal");
    let restore_journal = journal.try_exists()?;
    if restore_journal {
        fs::rename(&journal, &parked)?;
    }
    let result = Command::new("cmd.exe")
        .args([
            "/d",
            "/c",
            "mklink",
            "/J",
            "playtime.db-journal",
            "..\\..\\work",
        ])
        .current_dir(fixture.root())
        .output()?;
    assert!(result.status.success());
    let journal_issue = open_existing(&fixture.parent(), false, schema).err();
    fs::remove_dir(&journal)?;
    if restore_journal {
        fs::rename(parked, journal)?;
    }
    assert_eq!(journal_issue, Some(Issue::Path(PathIssue::ReparsePoint)));
    let alias = external.join("other-key-name");
    fs::hard_link(fixture.root().join(KEY), &alias)?;
    rejected(&fixture.parent(), Issue::Access(AccessIssue::UnsafeFile));
    fs::remove_file(alias)?;
    assert!(fs::read(&outside)? == b"untouched");
    let original = fixture.0.snapshot()?;
    let db = open_existing(&fixture.parent(), true, schema).unwrap_or_else(|err| panic!("{err:?}"));
    assert_eq!(value(&db.connection), 17);
    assert!(fs::rename(fixture.root(), external.join("moved")).is_err());
    drop(db);
    assert!(fixture.0.snapshot()? == original);
    println!("M3B-07 local_unicode=true rejected_paths=3 junctions=2 hard_links=1 pinned=true");
    Ok(())
}
