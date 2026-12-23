use rusqlite::{Connection, Error as SqlError, ErrorCode, OpenFlags, Transaction, ffi};
use std::fs::{self, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::Duration;
use zeroize::Zeroizing;

pub(super) const KEY_BYTES: usize = 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum EngineIssue {
    MissingKey,
    MissingFile,
    ExistingFile,
    EmptyFile,
    InvalidFile,
    FileAccess,
    CipherUnavailable,
    KeyRejected,
    DatabaseUnreadable,
    UnexpectedSchema,
    InvalidWriteSettings,
    InitializationFailed,
    Busy,
    RecoveryRequired,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct EngineInfo {
    pub cipher: String,
    pub sqlite: String,
    pub provider: String,
    pub provider_version: String,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct WriteSettings {
    pub journal: String,
    pub synchronous: i64,
    pub foreign_keys: i64,
    pub temp_store: i64,
    pub temp_store_compiled_for_memory: bool,
}

pub(super) fn create_new(
    path: &Path,
    key: Option<&[u8; KEY_BYTES]>,
    initialize: impl FnOnce(&Transaction<'_>) -> Result<(), SqlError>,
    verify_schema: impl FnOnce(&Connection) -> Result<bool, SqlError>,
) -> Result<(Connection, EngineInfo), EngineIssue> {
    let key = key.ok_or(EngineIssue::MissingKey)?;
    let _reserved = OpenOptions::new()
        .write(true)
        .share_mode(3) // Allow SQLite read and write handles, but hold the reserved name.
        .create_new(true)
        .open(path)
        .map_err(file_issue)?;

    let mut db = open_keyed(path, key, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let info = read_engine_info(&db)?;
    configure_write(&db)?;
    let tx = db
        .transaction()
        .map_err(|error| sql_issue(&error, EngineIssue::InitializationFailed))?;
    initialize(&tx).map_err(|error| sql_issue(&error, EngineIssue::InitializationFailed))?;
    read_database_pages(&tx)?;
    check_schema(&tx, verify_schema)?;
    tx.commit()
        .map_err(|error| sql_issue(&error, EngineIssue::InitializationFailed))?;
    Ok((db, info))
}

pub(super) fn open_read_only(
    path: &Path,
    key: Option<&[u8; KEY_BYTES]>,
    verify_schema: impl FnOnce(&Connection) -> Result<bool, SqlError>,
) -> Result<(Connection, EngineInfo), EngineIssue> {
    let key = key.ok_or(EngineIssue::MissingKey)?;
    check_existing_file(path)?;
    let db = open_keyed(path, key, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    read_database_pages(&db)?;
    let info = read_engine_info(&db)?;
    check_schema(&db, verify_schema)?;
    Ok((db, info))
}

pub(super) fn open_write(
    path: &Path,
    key: Option<&[u8; KEY_BYTES]>,
    verify_schema: impl Fn(&Connection) -> Result<bool, SqlError>,
) -> Result<(Connection, EngineInfo), EngineIssue> {
    let key = key.ok_or(EngineIssue::MissingKey)?;
    // A failed read-only open usually rules out all write access. Only the
    // engine's explicit hot-journal result authorizes the recovery preflight.
    match open_read_only(path, Some(key), &verify_schema) {
        Ok((db, _)) => drop(db),
        Err(EngineIssue::RecoveryRequired) => {
            authenticate_before_recovery(path, key, &verify_schema)?;
        }
        Err(issue) => return Err(issue),
    }
    let db = open_keyed(path, key, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    read_database_pages(&db)?;
    let info = read_engine_info(&db)?;
    check_schema(&db, verify_schema)?;
    configure_write(&db)?;
    Ok((db, info))
}

fn authenticate_before_recovery(
    path: &Path,
    key: &[u8; KEY_BYTES],
    verify_schema: impl FnOnce(&Connection) -> Result<bool, SqlError>,
) -> Result<(), EngineIssue> {
    // Check the protected catalog and key before permitting SQLite to write
    // rollback pages. This static view is used only to authorize opening the
    // guarded file with its normal VFS, locks and journal. It is never exposed
    // as a business or integrity snapshot.
    let path = path.to_str().ok_or(EngineIssue::RecoveryRequired)?;
    if !path
        .as_bytes()
        .get(1..3)
        .is_some_and(|prefix| prefix[0] == b':' && matches!(prefix[1], b'\\' | b'/'))
    {
        return Err(EngineIssue::RecoveryRequired);
    }
    use std::fmt::Write as _;
    let mut uri = String::from("file:///");
    for byte in path.bytes() {
        match byte {
            b'\\' => uri.push('/'),
            b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' | b'/' | b':' | b'.' | b'_' | b'-' => {
                uri.push(char::from(byte));
            }
            _ => write!(uri, "%{byte:02X}").expect("write to String"),
        }
    }
    uri.push_str("?immutable=1");
    let db = open_keyed(
        Path::new(&uri),
        key,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )?;
    read_database_pages(&db)?;
    read_engine_info(&db)?;
    check_schema(&db, verify_schema)
}

fn check_existing_file(path: &Path) -> Result<(), EngineIssue> {
    const REPARSE_POINT: u32 = 0x400;
    let metadata = fs::symlink_metadata(path).map_err(file_issue)?;
    if !metadata.is_file() || metadata.file_attributes() & REPARSE_POINT != 0 {
        return Err(EngineIssue::InvalidFile);
    }
    if metadata.len() == 0 {
        return Err(EngineIssue::EmptyFile);
    }
    Ok(())
}

fn open_keyed(
    path: &Path,
    key: &[u8; KEY_BYTES],
    access: OpenFlags,
) -> Result<Connection, EngineIssue> {
    let access = access | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    #[cfg(test)]
    let opened = TEST_VFS.with(|vfs| match vfs.get() {
        Some(name) => Connection::open_with_flags_and_vfs(path, access, name),
        None => Connection::open_with_flags(path, access),
    });
    #[cfg(not(test))]
    let opened = Connection::open_with_flags(path, access);
    let db = opened.map_err(|error| sql_issue(&error, EngineIssue::FileAccess))?;
    let result = apply_key(&db, key);
    if result != ffi::SQLITE_OK {
        return Err(EngineIssue::KeyRejected);
    }
    Ok(db)
}

#[cfg(test)]
thread_local! {
    #[allow(dead_code, reason = "Used by the isolated recovery target")]
    pub(crate) static TEST_VFS: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

fn apply_key(db: &Connection, key: &[u8; KEY_BYTES]) -> i32 {
    // SQLCipher accepts a raw key as x'…' through its C API. The database
    // retains its own per-file salt and the library's normal page protection.
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = Zeroizing::new([0u8; KEY_BYTES * 2 + 3]);
    encoded[..2].copy_from_slice(b"x'");
    let (pairs, _) = encoded[2..2 + KEY_BYTES * 2].as_chunks_mut::<2>();
    for (byte, pair) in key.iter().zip(pairs) {
        pair[0] = HEX[(byte >> 4) as usize];
        pair[1] = HEX[(byte & 15) as usize];
    }
    encoded[KEY_BYTES * 2 + 2] = b'\'';
    // SAFETY: db owns the live handle; the byte slice remains valid and has
    // the explicit length expected by sqlite3_key for the duration of this call.
    unsafe { ffi::sqlite3_key(db.handle(), encoded.as_ptr().cast(), encoded.len() as i32) }
}

fn read_engine_info(db: &Connection) -> Result<EngineInfo, EngineIssue> {
    verify_engine_info(|query| db.query_row(query, [], |row| row.get::<_, String>(0)))
}

pub(super) fn verify_engine_info(
    query: impl Fn(&'static str) -> Result<String, SqlError>,
) -> Result<EngineInfo, EngineIssue> {
    let read = |sql| {
        query(sql)
            .ok()
            .filter(|value| !value.trim().is_empty())
            .ok_or(EngineIssue::CipherUnavailable)
    };
    Ok(EngineInfo {
        cipher: read("PRAGMA cipher_version")?,
        sqlite: read("SELECT sqlite_version()")?,
        provider: read("PRAGMA cipher_provider")?,
        provider_version: read("PRAGMA cipher_provider_version")?,
    })
}

fn read_database_pages(db: &Connection) -> Result<(), EngineIssue> {
    // Some engine PRAGMAs also read the schema on an existing database.
    // Explicitly read an authenticated page first so a bad key is not
    // reported as a missing engine feature.
    db.query_row("SELECT count(*) FROM sqlite_schema", [], |row| {
        row.get::<_, i64>(0)
    })
    .map(|_| ())
    .map_err(|error| sql_issue(&error, EngineIssue::DatabaseUnreadable))
}

fn check_schema(
    db: &Connection,
    verify_schema: impl FnOnce(&Connection) -> Result<bool, SqlError>,
) -> Result<(), EngineIssue> {
    match verify_schema(db) {
        Ok(true) => Ok(()),
        Ok(false) => Err(EngineIssue::UnexpectedSchema),
        Err(error) => Err(sql_issue(&error, EngineIssue::UnexpectedSchema)),
    }
}

fn configure_write(db: &Connection) -> Result<(), EngineIssue> {
    let settings_error = |error: SqlError| sql_issue(&error, EngineIssue::InvalidWriteSettings);
    db.busy_timeout(Duration::from_secs(2))
        .map_err(settings_error)?;
    let _: String = db
        .query_row("PRAGMA journal_mode = TRUNCATE", [], |row| row.get(0))
        .map_err(settings_error)?;
    db.execute_batch(
        "PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON; PRAGMA temp_store = MEMORY;",
    )
    .map_err(settings_error)?;
    verify_write_settings(db).map(|_| ())
}

pub(super) fn verify_write_settings(db: &Connection) -> Result<WriteSettings, EngineIssue> {
    let read_integer = |pragma| db.pragma_query_value(None, pragma, |row| row.get::<_, i64>(0));
    let read = || {
        Ok::<_, SqlError>(WriteSettings {
            journal: db.pragma_query_value(None, "journal_mode", |row| row.get(0))?,
            synchronous: read_integer("synchronous")?,
            foreign_keys: read_integer("foreign_keys")?,
            temp_store: read_integer("temp_store")?,
            temp_store_compiled_for_memory: db.query_row(
                "SELECT sqlite_compileoption_used('TEMP_STORE=2') OR sqlite_compileoption_used('TEMP_STORE=3')",
                [],
                |row| row.get(0),
            )?,
        })
    };
    let settings = read().map_err(|error| sql_issue(&error, EngineIssue::InvalidWriteSettings))?;
    if !settings.journal.eq_ignore_ascii_case("truncate")
        || settings.synchronous != 2
        || settings.foreign_keys != 1
        || settings.temp_store != 2
        || !settings.temp_store_compiled_for_memory
    {
        return Err(EngineIssue::InvalidWriteSettings);
    }
    Ok(settings)
}

fn file_issue(error: io::Error) -> EngineIssue {
    match error.kind() {
        io::ErrorKind::NotFound => EngineIssue::MissingFile,
        io::ErrorKind::AlreadyExists => EngineIssue::ExistingFile,
        _ => EngineIssue::FileAccess,
    }
}

fn sql_issue(error: &SqlError, fallback: EngineIssue) -> EngineIssue {
    if let SqlError::SqliteFailure(code, _) = error {
        if code.extended_code.get() == ffi::SQLITE_READONLY_ROLLBACK {
            return EngineIssue::RecoveryRequired;
        }
        if matches!(
            code.code,
            ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked
        ) {
            return EngineIssue::Busy;
        }
    }
    fallback
}
