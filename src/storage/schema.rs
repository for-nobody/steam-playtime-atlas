use super::bootstrap::{self, BootstrapIssue, OpenDatabase};
use super::domain::{
    Completeness, Confidence, EndReason, Endpoint, Game, NameOrigin, OriginalSession,
    SessionValues, decode_app, encode_app, read_bool, valid_text, valid_utc,
};
use super::engine::EngineIssue;
use super::keys::KeyIssue;
use crate::collection::incremental::checkpoint::{FORMAT as CURSOR_FORMAT, RestoreIssue};
use crate::collection::log_events::AppIdentity;
use rusqlite::{
    Connection, Error as SqlError, OptionalExtension, Row, Transaction, TransactionBehavior, params,
};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::Path;

#[path = "schema/authorization.rs"]
mod authorization;
#[path = "schema/effective.rs"]
pub(crate) mod effective;
#[path = "schema/history.rs"]
pub(crate) mod history;
#[path = "schema/report.rs"]
pub(crate) mod report;
#[path = "schema/request.rs"]
mod request;
#[path = "schema/runtime.rs"]
pub(crate) mod runtime;
#[path = "schema/verification.rs"]
pub(crate) mod verification;

const APPLICATION_ID: i64 = 0x5350_4154; // SPAT
#[path = "../locale.rs"]
pub(crate) mod locale;
#[path = "schema/preferences.rs"]
pub(crate) mod preferences;
const SCHEMA_VERSION: i64 = 3;
const INTERFACE: &str = include_str!("schema_v3.sql");
const INCREMENT: &str = include_str!("schema_v2.sql");
const DDL: &str = include_str!("schema_v1.sql");
const MAX_HISTORY_PAGE: u16 = 256;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StoreIssue {
    NotInitialized,
    ExistingDatabase,
    IncompleteInitialization,
    Access,
    KeyUnavailable,
    UnsupportedEnvelope,
    CipherUnavailable,
    DatabaseUnreadable,
    Busy,
    RecoveryRequired,
    Initialization,
    ForeignDatabase,
    UnsupportedSchemaVersion,
    UnsupportedCursorFormat,
    SchemaObjects,
    InvalidMetadata,
    CursorCorrupt,
    CursorNeedsReview(RestoreIssue),
    StaleCursor,
    StaleBusiness,
    ReviewRequired,
    UnhandledObservation,
    Cancelled,
    CommitBusy,
    CommitUncertain,
    StorageFull,
    StorageIo,
    InvalidInput,
    ReadOnly,
    InvalidWriteSettings,
    NotFound,
    StaleParent,
    Conflict,
    RequestConflict,
    NoChange,
    DigestUnavailable,
    ClockUnavailable,
    Query,
}

impl From<SqlError> for StoreIssue {
    fn from(error: SqlError) -> Self {
        use rusqlite::ErrorCode;
        if let SqlError::SqliteFailure(code, _) = &error {
            return match code.code {
                ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => Self::Busy,
                ErrorCode::DiskFull => Self::StorageFull,
                ErrorCode::SystemIoFailure => Self::StorageIo,
                _ => Self::Query,
            };
        }
        Self::Query
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct DatabaseState {
    pub(crate) device_id: [u8; 16],
    pub(crate) data_version: u64,
    pub(crate) cursor_format: u32,
    pub(crate) cursor_version: u64,
    pub(crate) generation: u64,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct HistoryKey(pub(crate) i64);

pub(crate) struct HistoryRow {
    pub(crate) key: HistoryKey,
    pub(crate) original: OriginalSession,
}

/// Owns the encrypted connection and filesystem guards from bootstrap. Only
/// typed operations cross the store boundary.
pub(crate) struct Store {
    database: OpenDatabase,
    write_uncertain: bool,
}

enum Mode {
    Initialize,
    ReadOnly,
    Write,
}

impl Store {
    #[cfg(test)]
    pub(crate) fn test_migration(parent: &Path, stage: u8) -> Result<(), StoreIssue> {
        let mut raw =
            bootstrap::open_existing(parent, false, |_| Ok(true)).map_err(bootstrap_issue)?;
        migrate(&mut raw.connection, |i| {
            if stage == i {
                Err(StoreIssue::Cancelled)
            } else {
                Ok(())
            }
        })
    }
    #[cfg(test)]
    pub(crate) fn test_initialize_v1(parent: &Path) -> Result<Self, StoreIssue> {
        Self::test_legacy(parent, create_v1)
    }

    #[cfg(test)]
    pub(crate) fn test_legacy(
        parent: &Path,
        create: fn(&Transaction<'_>) -> Result<(), SqlError>,
    ) -> Result<Self, StoreIssue> {
        let mut database =
            bootstrap::initialize(parent, create, |db| Ok(verify_schema(db).is_ok()))
                .map_err(bootstrap_issue)?;
        authorization::install(&mut database.connection, false)?;
        Ok(Self {
            database,
            write_uncertain: false,
        })
    }

    pub(crate) fn initialize(local_app_data: &Path) -> Result<Self, StoreIssue> {
        Self::connect(local_app_data, Mode::Initialize)
    }

    pub(crate) fn open_read_only(local_app_data: &Path) -> Result<Self, StoreIssue> {
        Self::connect(local_app_data, Mode::ReadOnly)
    }

    pub(crate) fn open_write(local_app_data: &Path) -> Result<Self, StoreIssue> {
        Self::connect(local_app_data, Mode::Write)
    }

    fn connect(local_app_data: &Path, mode: Mode) -> Result<Self, StoreIssue> {
        let failure = Cell::new(None);
        let check = |db: &Connection| match verify_schema(db) {
            Ok(()) => Ok(true),
            Err(issue) => {
                failure.set(Some(issue));
                Ok(false)
            }
        };
        let mut database = match mode {
            Mode::Initialize => bootstrap::initialize(local_app_data, create_schema, check),
            Mode::ReadOnly => bootstrap::open_existing(local_app_data, true, check),
            Mode::Write => bootstrap::open_existing(local_app_data, false, check),
        }
        .map_err(|error| match error {
            BootstrapIssue::Engine(EngineIssue::UnexpectedSchema) => {
                failure.get().unwrap_or(StoreIssue::SchemaObjects)
            }
            _ => bootstrap_issue(error),
        })?;
        let read_only = matches!(mode, Mode::ReadOnly);
        if database.connection.is_readonly("main")? != read_only {
            return Err(StoreIssue::InvalidWriteSettings);
        }
        if !read_only {
            configure_history(&database.connection).map_err(|error| {
                match StoreIssue::from(error) {
                    StoreIssue::Busy => StoreIssue::Busy,
                    _ => StoreIssue::InvalidWriteSettings,
                }
            })?;
        }
        if !read_only && schema_version(&database.connection)? < SCHEMA_VERSION {
            migrate(&mut database.connection, |_| Ok(()))?;
        }
        authorization::install(&mut database.connection, read_only)?;
        Ok(Self {
            database,
            write_uncertain: false,
        })
    }

    pub(crate) fn state(&self) -> Result<DatabaseState, StoreIssue> {
        database_state(&self.database.connection)
    }

    pub(crate) fn resident_preferences(&self) -> Result<(bool, bool), StoreIssue> {
        self.database
            .connection
            .query_row(
                "SELECT prefer_tray,launch_at_login FROM settings WHERE singleton=1",
                [],
                |row| Ok((read_bool(row.get(0)?)?, read_bool(row.get(1)?)?)),
            )
            .map_err(StoreIssue::from)
    }

    pub(crate) fn set_resident_preferences(
        &mut self,
        expected: (bool, bool),
        next: (bool, bool),
    ) -> Result<(), StoreIssue> {
        let tx = self.write_transaction()?;
        let before = tx.query_row(
            "SELECT prefer_tray,launch_at_login FROM settings WHERE singleton=1",
            [],
            |row| Ok((read_bool(row.get(0)?)?, read_bool(row.get(1)?)?)),
        )?;
        if before != expected {
            return Err(StoreIssue::StaleBusiness);
        }
        if before == next {
            return Ok(());
        }
        if before.0 != next.0 && schema_version(&tx)? >= 3 {
            tx.execute("UPDATE interface_settings SET ask=0 WHERE singleton=1", [])?;
        }
        let updated = tx.execute(
            "UPDATE settings SET prefer_tray=?1,launch_at_login=?2 WHERE singleton=1",
            params![next.0, next.1],
        )?;
        let after: (bool, bool) = tx.query_row(
            "SELECT prefer_tray,launch_at_login FROM settings WHERE singleton=1",
            [],
            |row| Ok((read_bool(row.get(0)?)?, read_bool(row.get(1)?)?)),
        )?;
        if updated != 1 || after != next {
            return Err(StoreIssue::InvalidMetadata);
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn resident_counts(&self) -> Result<(i64, [usize; 5]), StoreIssue> {
        // A single statement pins all counts and their version to the same
        // committed snapshot. The resident host caches it by data version.
        self.database
            .connection
            .query_row(
                "WITH effective AS (SELECT v.completeness,a.utc_micros AS start,b.utc_micros AS finish,a.source AS first,b.source AS last
                    FROM sessions s JOIN session_values v ON v.value_id=coalesce(
                    (SELECT after_value FROM revisions r WHERE r.session_id=s.session_id ORDER BY revision_no DESC LIMIT 1),s.original_value)
                    LEFT JOIN time_points a ON a.point_id=v.start_point LEFT JOIN time_points b ON b.point_id=v.end_point
                    WHERE v.excluded=0 AND coalesce((SELECT after_excluded FROM app_policy_history h
                        WHERE h.app_id=s.app_id ORDER BY version DESC LIMIT 1),0)=0)
                SELECT data_version,(SELECT count(*) FROM open_sessions),
                (SELECT count(*) FROM effective WHERE completeness<>1 OR start>finish
                    OR (first<>3 AND last<>3 AND (start IS NULL OR finish IS NULL OR first=0 OR last=0))),
                (SELECT count(*) FROM pending_reviews),
                (SELECT count(*) FROM recovery_suggestions g
                    WHERE NOT EXISTS (SELECT 1 FROM suggestion_decisions d
                        WHERE d.suggestion_id=g.suggestion_id)
                    AND g.basis_revision_no IS (SELECT max(r.revision_no) FROM revisions r
                        WHERE r.session_id=g.session_id)),
                (SELECT count(*) FROM effective WHERE completeness=1 AND (first=3 OR last=3) AND (start IS NULL OR finish IS NULL OR start<=finish))
                FROM runtime_state WHERE singleton=1",
                [],
                |row| {
                    let mut counts = [0; 5];
                    for (index, count) in counts.iter_mut().enumerate() {
                        let value = row.get::<_, i64>(index + 1)?;
                        *count = usize::try_from(value)
                            .map_err(|_| SqlError::IntegralValueOutOfRange(index + 1, value))?;
                    }
                    Ok((row.get(0)?, counts))
                },
            )
            .map_err(StoreIssue::from)
    }

    pub(crate) fn cipher_version(&self) -> &str {
        &self.database.engine.cipher
    }

    pub(crate) fn game(&self, app: AppIdentity) -> Result<Option<Game>, StoreIssue> {
        let key = encode_app(app).map_err(|_| StoreIssue::InvalidInput)?;
        let found = self
            .database
            .connection
            .query_row(
                "SELECT known_name, name_source, alias FROM games WHERE app_id = ?1",
                [key],
                |row| {
                    let known_name = match (row.get(0)?, row.get::<_, Option<i64>>(1)?) {
                        (Some(name), Some(source)) => Some((name, NameOrigin::try_from(source)?)),
                        (None, None) => None,
                        _ => return Err(SqlError::InvalidQuery),
                    };
                    Ok(Game {
                        app,
                        known_name,
                        alias: row.get(2)?,
                    })
                },
            )
            .optional()?;
        Ok(found)
    }

    #[cfg(test)]
    pub(crate) fn insert_game(&mut self, game: &Game) -> Result<(), StoreIssue> {
        let key = encode_app(game.app).map_err(|_| StoreIssue::InvalidInput)?;
        let (name, origin) = game
            .known_name
            .as_ref()
            .map_or((None, None), |(text, origin)| {
                (Some(text.as_str()), Some(*origin as i64))
            });
        let alias = game.alias.as_deref();
        if [name, alias]
            .into_iter()
            .flatten()
            .any(|text| !valid_text(text, 4096))
        {
            return Err(StoreIssue::InvalidInput);
        }
        let tx = self.write_transaction()?;
        tx.execute(
            "INSERT INTO games(app_id, known_name, name_source, alias) VALUES (?1, ?2, ?3, ?4)",
            params![key, name, origin, alias],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn append_original(
        &mut self,
        session: &OriginalSession,
    ) -> Result<HistoryKey, StoreIssue> {
        let tx = self.write_transaction()?;
        if runtime::has_open(&tx, session.id)? {
            return Err(StoreIssue::Conflict);
        }
        let (key, inserted) = Self::append_original_in(&tx, session)?;
        if inserted {
            request::advance_version(&tx)?;
        }
        tx.commit()?;
        Ok(key)
    }

    fn append_original_in(
        tx: &Transaction<'_>,
        session: &OriginalSession,
    ) -> Result<(HistoryKey, bool), StoreIssue> {
        let app = encode_app(session.app).map_err(|_| StoreIssue::InvalidInput)?;
        if !valid_utc(session.archived_utc_micros) {
            return Err(StoreIssue::InvalidInput);
        }
        for point in [
            &session.values.start,
            &session.values.end,
            &session.values.last_reliable,
        ]
        .into_iter()
        .flatten()
        {
            point.check().map_err(|_| StoreIssue::InvalidInput)?;
        }
        let duplicates = {
            let mut statement =
                tx.prepare("SELECT history_seq FROM sessions WHERE session_id=?1 OR dedup_key=?2")?;
            statement
                .query_map(params![session.id, session.dedup_key], |row| {
                    row.get::<_, i64>(0)
                })?
                .collect::<Result<Vec<_>, _>>()?
        };
        match duplicates.as_slice() {
            [] => {}
            [sequence] => {
                let existing =
                    tx.query_row(HISTORY_PAGE_SQL, params![sequence - 1, 1], read_history)?;
                if existing.original != *session {
                    return Err(StoreIssue::Conflict);
                }
                return Ok((existing.key, false));
            }
            _ => return Err(StoreIssue::Conflict),
        }
        let value = insert_values(tx, &session.values)?;
        let sequence = tx.query_row(
            "INSERT INTO sessions(session_id, device_id, app_id, account_id, original_value, dedup_key, archived_utc_micros)
             VALUES (?1, (SELECT device_id FROM runtime_state WHERE singleton=1), ?2, ?3, ?4, ?5, ?6)
             RETURNING history_seq",
            params![session.id, app, session.account, value, session.dedup_key, session.archived_utc_micros],
            |row| row.get(0),
        )?;
        Ok((HistoryKey(sequence), true))
    }

    pub(crate) fn history_snapshot(&mut self) -> Result<HistorySnapshot<'_>, StoreIssue> {
        let transaction = self.database.connection.transaction()?;
        // The first read fixes the SQLite snapshot for all subsequent pages.
        let state = database_state(&transaction)?;
        Ok(HistorySnapshot { transaction, state })
    }

    fn require_write(&self) -> Result<(), StoreIssue> {
        if self.write_uncertain {
            return Err(StoreIssue::CommitUncertain);
        }
        if self.database.connection.is_readonly("main")? {
            return Err(StoreIssue::ReadOnly);
        }
        Ok(())
    }

    fn write_transaction(&mut self) -> Result<Transaction<'_>, StoreIssue> {
        self.require_write()?;
        Ok(self
            .database
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?)
    }

    #[cfg(test)]
    pub(crate) fn test_connection(&mut self) -> &mut Connection {
        &mut self.database.connection
    }

    #[cfg(test)]
    pub(crate) fn test_report_batch(
        &mut self,
        rows: &[OriginalSession],
    ) -> Result<usize, StoreIssue> {
        let tx = self.write_transaction()?;
        let mut inserted = 0;
        for row in rows {
            if Self::append_original_in(&tx, row)?.1 {
                inserted += 1;
            }
        }
        if inserted != 0 {
            request::advance_version(&tx)?;
        }
        tx.commit()?;
        Ok(inserted)
    }
    #[cfg(test)]
    pub(crate) fn test_cache_spill(&mut self) -> Result<(), StoreIssue> {
        use rusqlite::hooks::{AuthContext, Authorization};
        let db = &mut self.database.connection;
        db.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
        let configured = db.execute_batch("PRAGMA cache_size=5; PRAGMA cache_spill=ON");
        authorization::install(db, false)?;
        configured?;
        Ok(())
    }
}

pub(crate) struct HistorySnapshot<'db> {
    transaction: Transaction<'db>,
    pub(crate) state: DatabaseState,
}

impl HistorySnapshot<'_> {
    pub(crate) fn page_after(
        &self,
        after: Option<HistoryKey>,
        limit: u16,
    ) -> Result<Vec<HistoryRow>, StoreIssue> {
        if !(1..=MAX_HISTORY_PAGE).contains(&limit) {
            return Err(StoreIssue::InvalidInput);
        }
        let mut statement = self.transaction.prepare(HISTORY_PAGE_SQL)?;
        let rows =
            statement.query_map(params![after.map_or(0, |key| key.0), limit], read_history)?;
        rows.collect::<Result<_, _>>().map_err(StoreIssue::from)
    }
}

pub(super) const HISTORY_PAGE_SQL: &str = "SELECT
    s.history_seq, s.session_id, s.app_id, s.account_id, s.dedup_key, s.archived_utc_micros,
    v.completeness, v.end_reason, v.reason_confidence, v.excluded,
    a.local_date, a.local_micros, a.utc_micros, a.offset_minutes, a.zone_kind, a.zone_name, a.precision, a.source, a.daylight,
    b.local_date, b.local_micros, b.utc_micros, b.offset_minutes, b.zone_kind, b.zone_name, b.precision, b.source, b.daylight,
    c.local_date, c.local_micros, c.utc_micros, c.offset_minutes, c.zone_kind, c.zone_name, c.precision, c.source, c.daylight
    FROM sessions s JOIN session_values v ON v.value_id = s.original_value
    LEFT JOIN time_points a ON a.point_id = v.start_point
    LEFT JOIN time_points b ON b.point_id = v.end_point
    LEFT JOIN time_points c ON c.point_id = v.last_reliable_point
    WHERE s.history_seq > ?1 ORDER BY s.history_seq LIMIT ?2";

fn read_history(row: &Row<'_>) -> Result<HistoryRow, SqlError> {
    Ok(HistoryRow {
        key: HistoryKey(row.get(0)?),
        original: OriginalSession {
            id: row.get(1)?,
            app: decode_app(row.get(2)?)?,
            account: row.get(3)?,
            dedup_key: row.get(4)?,
            archived_utc_micros: row.get(5)?,
            values: read_values(row, 6)?,
        },
    })
}

fn read_values(row: &Row<'_>, first: usize) -> Result<SessionValues, SqlError> {
    Ok(SessionValues {
        completeness: Completeness::try_from(row.get::<_, i64>(first)?)?,
        end_reason: EndReason::try_from(row.get::<_, i64>(first + 1)?)?,
        reason_confidence: Confidence::try_from(row.get::<_, i64>(first + 2)?)?,
        excluded: read_bool(row.get(first + 3)?)?,
        start: Endpoint::from_row(row, first + 4)?,
        end: Endpoint::from_row(row, first + 13)?,
        last_reliable: Endpoint::from_row(row, first + 22)?,
    })
}

fn insert_values(tx: &Transaction<'_>, values: &SessionValues) -> Result<i64, SqlError> {
    let start = insert_point(tx, values.start.as_ref())?;
    let end = insert_point(tx, values.end.as_ref())?;
    let last_reliable = insert_point(tx, values.last_reliable.as_ref())?;
    tx.query_row(
        "INSERT INTO session_values(start_point, end_point, last_reliable_point, completeness,
         end_reason, reason_confidence, excluded) VALUES (?1,?2,?3,?4,?5,?6,?7) RETURNING value_id",
        params![
            start,
            end,
            last_reliable,
            values.completeness as i64,
            values.end_reason as i64,
            values.reason_confidence as i64,
            values.excluded
        ],
        |row| row.get(0),
    )
}

fn insert_point(tx: &Transaction<'_>, point: Option<&Endpoint>) -> Result<Option<i64>, SqlError> {
    let Some(point) = point else { return Ok(None) };
    let local = point.local.map(|clock| clock.encode()).transpose()?;
    let (date, micros) = local.as_ref().map_or((None, None), |(date, micros)| {
        (Some(date.as_str()), Some(*micros))
    });
    let (zone_kind, zone_name) = point.zone.as_ref().map_or((None, None), |(kind, name)| {
        (Some(*kind as i64), Some(name.as_str()))
    });
    tx.query_row(
        "INSERT INTO time_points(local_date, local_micros, utc_micros, offset_minutes,
         zone_kind, zone_name, precision, source, daylight)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9) RETURNING point_id",
        params![
            date,
            micros,
            point.utc_micros,
            point.offset_minutes,
            zone_kind,
            zone_name,
            point.precision as i64,
            point.source as i64,
            point.daylight
        ],
        |row| row.get(0),
    )
    .map(Some)
}

pub(super) fn create_schema(tx: &Transaction<'_>) -> Result<(), SqlError> {
    create_v2(tx)?;
    add_interface(tx)?;
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)
}

pub(crate) fn create_v2(tx: &Transaction<'_>) -> Result<(), SqlError> {
    create_v1(tx)?;
    extend_schema(tx)?;
    tx.pragma_update(None, "user_version", 2)
}

pub(crate) fn create_v1(tx: &Transaction<'_>) -> Result<(), SqlError> {
    configure_history(tx)?;
    tx.pragma_update(None, "application_id", APPLICATION_ID)?;
    tx.pragma_update(None, "user_version", 1)?;
    tx.execute_batch(DDL)?;
    tx.execute("INSERT INTO settings VALUES (1, 0, 0)", [])?;
    tx.execute(
        "INSERT INTO runtime_state VALUES (1, randomblob(16), 0, ?1, zeroblob(8), zeroblob(8))",
        [CURSOR_FORMAT],
    )?;
    Ok(())
}

fn extend_schema(tx: &Transaction<'_>) -> Result<(), SqlError> {
    tx.execute_batch(INCREMENT)?;
    tx.execute("INSERT INTO display_settings VALUES(1,0,0,0,12,72)", [])?;
    tx.execute("INSERT INTO wallpaper VALUES(1,NULL)", [])?;
    Ok(())
}

fn add_interface(tx: &Transaction<'_>) -> Result<(), SqlError> {
    tx.execute_batch(INTERFACE)?;
    tx.execute(
        "INSERT INTO interface_settings VALUES(1,0,0,0,?1,45,0,1,1)",
        [0x0067B9],
    )?;
    Ok(())
}

fn schema_version(db: &Connection) -> Result<i64, StoreIssue> {
    Ok(db.pragma_query_value(None, "user_version", |r| r.get(0))?)
}

pub(crate) fn migrate(
    db: &mut Connection,
    gate: impl Fn(u8) -> Result<(), StoreIssue>,
) -> Result<(), StoreIssue> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    verify_schema(&tx)?;
    let version = schema_version(&tx)?;
    if version < SCHEMA_VERSION {
        verification::verify_contents(&tx).map_err(|_| StoreIssue::InvalidMetadata)?;
        if version == 1 {
            extend_schema(&tx)?;
        }
        add_interface(&tx)?;
        gate(1)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        gate(2)?;
        verify_schema(&tx)?;
        verification::verify_contents(&tx).map_err(|_| StoreIssue::InvalidMetadata)?;
        gate(3)?;
    }
    tx.commit()?;
    Ok(())
}

fn configure_history(db: &Connection) -> Result<(), SqlError> {
    db.pragma_update(None, "recursive_triggers", true)?;
    let enabled: i64 = db.pragma_query_value(None, "recursive_triggers", |row| row.get(0))?;
    if enabled != 1 {
        return Err(SqlError::InvalidQuery);
    }
    Ok(())
}

fn verify_schema(db: &Connection) -> Result<(), StoreIssue> {
    let pragma = |name| db.pragma_query_value(None, name, |row| row.get::<_, i64>(0));
    if pragma("application_id")? != APPLICATION_ID {
        return Err(StoreIssue::ForeignDatabase);
    }
    let version = pragma("user_version")?;
    if !(1..=SCHEMA_VERSION).contains(&version) {
        return Err(StoreIssue::UnsupportedSchemaVersion);
    }
    // Compare the version's catalog definitions with the exact definitions used
    // for creation. This catches a missing constraint even if its table remains.
    let mut expected = BTreeMap::new();
    for object in [DDL, INCREMENT, INTERFACE]
        .into_iter()
        .take(version as usize)
        .flat_map(|ddl| ddl.split("-- object ").skip(1))
    {
        let (header, sql) = object.split_once('\n').expect("schema entry has SQL");
        let (kind, name) = header
            .split_once(' ')
            .expect("schema entry has type and name");
        let sql = sql
            .trim()
            .strip_suffix(';')
            .expect("schema entry ends in semicolon");
        assert!(
            expected
                .insert(name.trim_end(), (kind, sql.replace("\r\n", "\n")))
                .is_none()
        );
    }
    let mut statement = db.prepare(
        "SELECT type,name,sql FROM main.sqlite_schema WHERE sql IS NOT NULL AND substr(name,1,7) <> 'sqlite_'",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let kind: String = row.get(0)?;
        let name: String = row.get(1)?;
        let sql: String = row.get(2)?;
        if expected.remove(name.as_str()) != Some((kind.as_str(), sql.replace("\r\n", "\n"))) {
            return Err(StoreIssue::SchemaObjects);
        }
    }
    if !expected.is_empty() {
        return Err(StoreIssue::SchemaObjects);
    }
    let state = database_state(db)?;
    if state.cursor_format != CURSOR_FORMAT {
        return Err(StoreIssue::UnsupportedCursorFormat);
    }
    let initialized: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM settings WHERE singleton = 1)",
        [],
        |row| row.get(0),
    )?;
    if version >= 2
        && !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM display_settings JOIN wallpaper USING(singleton)
          WHERE singleton=1 AND boundary<=coalesce((SELECT max(history_seq) FROM sessions),0))",
            [],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(StoreIssue::InvalidMetadata);
    }
    if version >= 3
        && !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM interface_settings JOIN settings USING(singleton)
             WHERE singleton=1 AND ask+prefer_tray<=1)",
            [],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(StoreIssue::InvalidMetadata);
    }
    if !initialized {
        return Err(StoreIssue::InvalidMetadata);
    }
    Ok(())
}

fn database_state(db: &Connection) -> Result<DatabaseState, StoreIssue> {
    db.query_row(
        "SELECT device_id, data_version, cursor_format, cursor_version, generation FROM runtime_state WHERE singleton=1",
        [],
        |row| Ok(DatabaseState {
            device_id: row.get(0)?,
            data_version: u64::try_from(row.get::<_, i64>(1)?).map_err(|_| SqlError::InvalidQuery)?,
            cursor_format: row.get(2)?,
            cursor_version: u64::from_be_bytes(row.get(3)?),
            generation: u64::from_be_bytes(row.get(4)?),
        }),
    ).map_err(|error| match StoreIssue::from(error) {
        StoreIssue::Busy => StoreIssue::Busy,
        _ => StoreIssue::InvalidMetadata,
    })
}

fn bootstrap_issue(error: BootstrapIssue) -> StoreIssue {
    match error {
        BootstrapIssue::NotInitialized => StoreIssue::NotInitialized,
        BootstrapIssue::AlreadyInitialized => StoreIssue::ExistingDatabase,
        BootstrapIssue::IncompleteInitialization
        | BootstrapIssue::MissingDatabase
        | BootstrapIssue::MissingEnvelope
        | BootstrapIssue::Engine(EngineIssue::EmptyFile) => StoreIssue::IncompleteInitialization,
        BootstrapIssue::Key(KeyIssue::Unsupported) => StoreIssue::UnsupportedEnvelope,
        BootstrapIssue::Key(_) => StoreIssue::KeyUnavailable,
        BootstrapIssue::Engine(EngineIssue::CipherUnavailable) => StoreIssue::CipherUnavailable,
        BootstrapIssue::Engine(EngineIssue::DatabaseUnreadable) => StoreIssue::DatabaseUnreadable,
        BootstrapIssue::Engine(EngineIssue::Busy)
        | BootstrapIssue::Access(super::access::AccessIssue::Busy) => StoreIssue::Busy,
        BootstrapIssue::Engine(EngineIssue::RecoveryRequired) => StoreIssue::RecoveryRequired,
        BootstrapIssue::Engine(EngineIssue::InvalidWriteSettings) => {
            StoreIssue::InvalidWriteSettings
        }
        BootstrapIssue::Engine(EngineIssue::InitializationFailed)
        | BootstrapIssue::StagePublish
        | BootstrapIssue::StageWrite => StoreIssue::Initialization,
        _ => StoreIssue::Access,
    }
}
