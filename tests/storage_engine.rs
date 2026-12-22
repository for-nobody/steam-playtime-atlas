#![cfg(windows)]

#[path = "../src/storage/engine.rs"]
mod engine;
#[path = "support/sandbox.rs"]
pub mod sandbox;

use engine::{
    EngineIssue, KEY_BYTES, create_new, open_read_only, open_write, verify_engine_info,
    verify_write_settings,
};
use rusqlite::{Connection, Error as SqlError, Transaction};
use sandbox::{Sandbox, plain_metadata};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use zeroize::Zeroizing;

const ROOT: &str = "work/storage";
const PROBE: &str = "SELECT value FROM atlas_probe WHERE id = 1";

struct Case(Option<Sandbox>);

impl Case {
    fn new() -> io::Result<Self> {
        let mut sandbox = Sandbox::new()?;
        sandbox.create_dir(ROOT)?;
        Ok(Self(Some(sandbox)))
    }

    fn sandbox(&self) -> &Sandbox {
        self.0.as_ref().expect("storage fixture already cleaned")
    }

    fn dir(&self) -> io::Result<PathBuf> {
        self.sandbox().path(ROOT)
    }

    fn database(&self) -> io::Result<PathBuf> {
        Ok(self.dir()?.join("cipher.db"))
    }

    fn remove_storage_files(&self) -> io::Result<()> {
        let mut owned = Vec::new();
        for entry in fs::read_dir(self.dir()?)? {
            let entry = entry?;
            let name = entry.file_name();
            if !matches!(
                name.to_str(),
                Some("cipher.db" | "cipher.db-journal" | "plain.db" | "empty.db")
            ) || !plain_metadata(&entry.path())?.is_file()
            {
                return Err(io::Error::other("unexpected storage test output"));
            }
            if name == "cipher.db-journal" && entry.metadata()?.len() != 0 {
                return Err(io::Error::other("pending journal"));
            }
            owned.push(entry.path());
        }
        self.sandbox().check_sentinel()?;
        for path in owned {
            fs::remove_file(path)?;
        }
        Ok(())
    }

    fn cleanup(mut self) -> io::Result<()> {
        self.remove_storage_files()?;
        self.0
            .take()
            .expect("storage fixture already cleaned")
            .cleanup()
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        if self.0.is_some() && self.remove_storage_files().is_err() {
            eprintln!("storage fixture cleanup failed");
        }
    }
}

fn random_key() -> Zeroizing<[u8; KEY_BYTES]> {
    let mut key = Zeroizing::new([0u8; KEY_BYTES]);
    // SAFETY: the system RNG has no provider handle in this mode, and the
    // live array is writable for exactly the stated length.
    let status =
        unsafe { BCryptGenRandom(std::ptr::null_mut(), key.as_mut_ptr(), KEY_BYTES as u32, 2) };
    assert_eq!(status, 0, "test random source failed");
    key
}

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptGenRandom(
        algorithm: *mut std::ffi::c_void,
        buffer: *mut u8,
        bytes: u32,
        flags: u32,
    ) -> i32;
}

fn initialize(tx: &Transaction<'_>) -> Result<(), SqlError> {
    tx.execute_batch(
        "CREATE TABLE atlas_probe(id INTEGER PRIMARY KEY, value INTEGER NOT NULL);\
         INSERT INTO atlas_probe VALUES(1, 31415);",
    )
}

fn expected_schema(db: &Connection) -> Result<bool, SqlError> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'atlas_probe')",
        [],
        |row| row.get(0),
    )
}

fn normal_sqlite(case: &Case, args: &[&str]) -> io::Result<Output> {
    let program = std::env::var_os("ATLAS_TEST_SQLITE3")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute() && path.is_file())
        .ok_or_else(|| {
            io::Error::other("ATLAS_TEST_SQLITE3 must point to the standalone SQLite CLI")
        })?;
    Command::new(program)
        .args(["-batch", "-bail", "-init", "NUL"])
        .args(args)
        .current_dir(case.dir()?)
        .stdin(Stdio::null())
        .output()
}

fn make_plain_db(case: &Case) -> io::Result<()> {
    let plain = normal_sqlite(
        case,
        &[
            "plain.db",
            "CREATE TABLE atlas_probe(id INTEGER PRIMARY KEY, value INTEGER NOT NULL);\
             INSERT INTO atlas_probe VALUES(1, 27182);",
        ],
    )?;
    assert!(plain.status.success() && plain.stdout.is_empty() && plain.stderr.is_empty());
    Ok(())
}

#[test]
fn encrypted_file_reopens_with_each_connection_configured() -> io::Result<()> {
    let case = Case::new()?;
    let key = random_key();
    let path = case.database()?;
    let (first, expected) = create_new(&path, Some(&key), initialize, expected_schema).unwrap();
    assert!(expected.provider.eq_ignore_ascii_case("openssl"));
    assert!(!first.is_readonly("main").unwrap());
    let settings = verify_write_settings(&first).unwrap();
    assert_eq!(
        first
            .query_row(PROBE, [], |row| row.get::<_, i64>(0))
            .unwrap(),
        31415
    );
    drop(first);

    let file_len = fs::metadata(&path)?.len();
    for _ in 0..2 {
        let (db, found) = open_write(&path, Some(&key), expected_schema).unwrap();
        assert_eq!(found, expected);
        assert_eq!(verify_write_settings(&db).unwrap(), settings);
        assert_eq!(
            db.query_row(PROBE, [], |row| row.get::<_, i64>(0)).unwrap(),
            31415
        );
    }
    let before = case.sandbox().snapshot()?;
    let (db, found) = open_read_only(&path, Some(&key), expected_schema).unwrap();
    assert!(db.is_readonly("main").unwrap());
    assert_eq!(found, expected);
    assert!(db.execute("DELETE FROM atlas_probe", []).is_err());
    drop(db);
    assert!(before == case.sandbox().snapshot()?);
    println!(
        "M3A cipher={} sqlite={} provider={} provider_version={} journal={} synchronous={} foreign_keys={} temp_store={} memory_build={} cipher_bytes={file_len}",
        expected.cipher,
        expected.sqlite,
        expected.provider,
        expected.provider_version,
        settings.journal,
        settings.synchronous,
        settings.foreign_keys,
        settings.temp_store,
        settings.temp_store_compiled_for_memory,
    );
    case.cleanup()
}

#[test]
fn rejects_wrong_or_missing_key_and_missing_cipher_capability() -> io::Result<()> {
    let case = Case::new()?;
    let key = random_key();
    let wrong = random_key();
    assert!(*key != *wrong, "test keys must differ");
    let path = case.database()?;
    assert_eq!(
        create_new(&path, None, initialize, expected_schema).unwrap_err(),
        EngineIssue::MissingKey
    );
    assert!(!path.try_exists()?);
    drop(create_new(&path, Some(&key), initialize, expected_schema).unwrap());
    let before = case.sandbox().snapshot()?;
    for wrong in [None, Some(&*wrong)] {
        let expected = if wrong.is_some() {
            EngineIssue::DatabaseUnreadable
        } else {
            EngineIssue::MissingKey
        };
        assert_eq!(
            open_write(&path, wrong, expected_schema).unwrap_err(),
            expected
        );
        assert_eq!(
            open_read_only(&path, wrong, expected_schema).unwrap_err(),
            expected
        );
        assert!(before == case.sandbox().snapshot()?);
    }
    for absent in [Ok(String::from("  ")), Err(SqlError::QueryReturnedNoRows)] {
        assert_eq!(
            verify_engine_info(|sql| {
                assert!(sql == "PRAGMA cipher_version");
                match &absent {
                    Ok(text) => Ok(text.clone()),
                    Err(_) => Err(SqlError::QueryReturnedNoRows),
                }
            }),
            Err(EngineIssue::CipherUnavailable)
        );
    }
    let (db, _) = open_read_only(&path, Some(&key), expected_schema).unwrap();
    assert_eq!(
        db.query_row(PROBE, [], |row| row.get::<_, i64>(0)).unwrap(),
        31415
    );
    drop(db);
    case.cleanup()
}

#[test]
fn ordinary_sqlite_reads_its_own_data_and_rejects_encrypted_schema() -> io::Result<()> {
    let case = Case::new()?;
    let key = random_key();
    let path = case.database()?;
    drop(create_new(&path, Some(&key), initialize, expected_schema).unwrap());
    drop(fs::File::open(&path)?);
    make_plain_db(&case)?;
    let before = case.sandbox().snapshot()?;
    let plain = normal_sqlite(&case, &["-readonly", "plain.db", PROBE])?;
    assert_eq!(plain.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&plain.stdout).trim() == "27182");
    assert!(plain.stderr.is_empty());
    let no_cipher = normal_sqlite(&case, &["-readonly", "plain.db", "PRAGMA cipher_version"])?;
    assert!(no_cipher.status.success() && no_cipher.stdout.is_empty());
    let version = normal_sqlite(&case, &["-readonly", "plain.db", "SELECT sqlite_version()"])?;
    let version_text = String::from_utf8_lossy(&version.stdout);
    let version_text = version_text.trim();
    assert!(version.status.success());
    assert!(
        !version_text.is_empty()
            && version_text
                .bytes()
                .all(|b| b.is_ascii_digit() || b == b'.')
    );
    let invalid = normal_sqlite(&case, &["-readonly", "cipher.db", PROBE])?;
    assert!(!invalid.status.success() && invalid.stdout.is_empty());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("file is not a database"));
    assert!(before == case.sandbox().snapshot()?);
    println!(
        "M3A sqlite_control_version={version_text} plain_exit=0 cipher_exit={} reason=not-a-database",
        invalid.status.code().unwrap()
    );
    case.cleanup()
}

#[test]
fn open_paths_do_not_create_convert_or_overwrite_existing_files() -> io::Result<()> {
    let case = Case::new()?;
    let path = case.database()?;
    let key = random_key();
    assert_eq!(
        open_write(&path, Some(&key), expected_schema).unwrap_err(),
        EngineIssue::MissingFile
    );
    assert!(!path.try_exists()?);
    make_plain_db(&case)?;
    let empty = case.dir()?.join("empty.db");
    fs::File::create_new(&empty)?;
    let before = case.sandbox().snapshot()?;
    for (path, expected) in [
        (empty, EngineIssue::EmptyFile),
        (
            case.dir()?.join("plain.db"),
            EngineIssue::DatabaseUnreadable,
        ),
    ] {
        assert_eq!(
            open_write(&path, Some(&key), expected_schema).unwrap_err(),
            expected
        );
        assert_eq!(
            open_read_only(&path, Some(&key), expected_schema).unwrap_err(),
            expected
        );
        assert_eq!(
            create_new(&path, Some(&key), initialize, expected_schema).unwrap_err(),
            EngineIssue::ExistingFile
        );
        assert!(before == case.sandbox().snapshot()?);
    }
    drop(create_new(&path, Some(&key), initialize, expected_schema).unwrap());
    let before = case.sandbox().snapshot()?;
    assert_eq!(
        open_write(&path, Some(&key), |_| Ok(false)).unwrap_err(),
        EngineIssue::UnexpectedSchema
    );
    assert!(before == case.sandbox().snapshot()?);
    case.cleanup()
}

#[test]
fn settings_checker_rejects_each_changed_value_and_temp_data_stays_in_memory() -> io::Result<()> {
    let case = Case::new()?;
    let key = random_key();
    let path = case.database()?;
    drop(create_new(&path, Some(&key), initialize, expected_schema).unwrap());
    for change in [
        "PRAGMA journal_mode = DELETE",
        "PRAGMA synchronous = NORMAL",
        "PRAGMA foreign_keys = OFF",
        "PRAGMA temp_store = FILE",
    ] {
        let (db, _) = open_write(&path, Some(&key), expected_schema).unwrap();
        db.execute_batch(change).unwrap();
        assert_eq!(
            verify_write_settings(&db),
            Err(EngineIssue::InvalidWriteSettings)
        );
    }
    let (db, _) = open_write(&path, Some(&key), expected_schema).unwrap();
    let before = case.sandbox().snapshot()?;
    db.execute_batch(
        "CREATE TEMP TABLE scratch(value);\
         WITH RECURSIVE input(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM input WHERE n < 128)
         INSERT INTO scratch SELECT zeroblob(256) FROM input;",
    )
    .unwrap();
    let count = db
        .query_row("SELECT count(*) FROM scratch", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap();
    assert_eq!(count, 128);
    let temp_path: String = db
        .query_row(
            "SELECT file FROM pragma_database_list WHERE name = 'temp'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(temp_path.is_empty());
    assert!(
        verify_write_settings(&db)
            .unwrap()
            .temp_store_compiled_for_memory
    );
    assert!(before == case.sandbox().snapshot()?);
    drop(db);
    assert!(before == case.sandbox().snapshot()?);
    println!("M3A temp_rows=128 added_files=0 settings_mismatches=4");
    case.cleanup()
}
