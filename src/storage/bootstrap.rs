use super::access::{AccessIssue, CurrentUser, require_single_link};
use super::engine::{self, EngineInfo, EngineIssue};
use super::keys::{DatabaseKey, KeyIssue};
use crate::collection::local_path::{LocalDirectory, PathIssue};
use crate::lifecycle::data_directory;
use rusqlite::{Connection, Error as SqlError, Transaction};
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const DATABASE: &str = "playtime.db";
const ENVELOPE: &str = "playtime.key";
const STAGED_ENVELOPE: &str = "playtime.key.tmp";
const JOURNAL: &str = "playtime.db-journal";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum BootstrapIssue {
    Path(PathIssue),
    Access(AccessIssue),
    Key(KeyIssue),
    Engine(EngineIssue),
    NotInitialized,
    AlreadyInitialized,
    MissingDatabase,
    MissingEnvelope,
    IncompleteInitialization,
    OccupiedDirectory,
    UnexpectedJournal,
    StageWrite,
    StagePublish,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InitializationStep {
    Random,
    Protect,
    Write,
    Publish,
}

pub(super) struct OpenDatabase {
    pub(super) connection: Connection,
    pub(super) engine: EngineInfo,
    _database: File,
    _directory: DataRoot,
}

struct DataRoot {
    directory: LocalDirectory,
    _parent: LocalDirectory,
    _ancestors: Vec<LocalDirectory>,
    path: PathBuf,
    user: CurrentUser,
}

struct Location {
    parent: LocalDirectory,
    ancestors: Vec<LocalDirectory>,
    path: PathBuf,
    user: CurrentUser,
}

impl Location {
    fn open(local_app_data: &Path) -> Result<Self, BootstrapIssue> {
        let (parent, ancestors) =
            LocalDirectory::pin(local_app_data).map_err(BootstrapIssue::Path)?;
        let user = CurrentUser::load().map_err(BootstrapIssue::Access)?;
        Ok(Self {
            parent,
            ancestors,
            path: data_directory(local_app_data),
            user,
        })
    }

    fn directory(&self, create: bool) -> Result<LocalDirectory, BootstrapIssue> {
        let name = self
            .path
            .file_name()
            .expect("data directory has a fixed name");
        match self.parent.pin_directory(name) {
            Err(PathIssue::Missing) if create => {
                self.user
                    .create_directory(&self.path)
                    .map_err(BootstrapIssue::Access)?;
                self.parent
                    .pin_directory(name)
                    .map_err(BootstrapIssue::Path)
            }
            Err(PathIssue::Missing) => Err(BootstrapIssue::NotInitialized),
            result => result.map_err(BootstrapIssue::Path),
        }
    }

    fn into_root(self, directory: LocalDirectory) -> Result<DataRoot, BootstrapIssue> {
        self.user
            .verify(directory.handle(), true)
            .map_err(BootstrapIssue::Access)?;
        Ok(DataRoot {
            directory,
            _parent: self.parent,
            _ancestors: self.ancestors,
            path: self.path,
            user: self.user,
        })
    }
}

impl DataRoot {
    fn file(&self, name: &str, pin: bool) -> Result<Option<File>, BootstrapIssue> {
        let file = match self.directory.checked_storage_file(OsStr::new(name), pin) {
            Ok(file) => file,
            Err(PathIssue::Missing) => return Ok(None),
            Err(issue) => return Err(BootstrapIssue::Path(issue)),
        };
        self.user
            .verify(&file, false)
            .map_err(BootstrapIssue::Access)?;
        require_single_link(&file).map_err(BootstrapIssue::Access)?;
        Ok(Some(file))
    }

    fn is_empty(&self) -> Result<bool, BootstrapIssue> {
        let mut entries =
            fs::read_dir(&self.path).map_err(|error| BootstrapIssue::Path(error.into()))?;
        Ok(entries
            .next()
            .transpose()
            .map_err(|error| BootstrapIssue::Path(error.into()))?
            .is_none())
    }

    fn existing(&self) -> Result<(File, File), BootstrapIssue> {
        if self.file(STAGED_ENVELOPE, true)?.is_some() {
            return Err(BootstrapIssue::IncompleteInitialization);
        }
        let key = self.file(ENVELOPE, true)?;
        let db = self.file(DATABASE, true)?;
        match (db, key) {
            (Some(db), Some(key)) => {
                // SQLite owns rollback recovery. Inspect an existing journal
                // while permitting the engine to manage it after inspection.
                self.file(JOURNAL, false)?;
                for name in ["playtime.db-wal", "playtime.db-shm"] {
                    if self.file(name, false)?.is_some() {
                        return Err(BootstrapIssue::UnexpectedJournal);
                    }
                }
                Ok((db, key))
            }
            (Some(_), None) => Err(BootstrapIssue::MissingEnvelope),
            (None, Some(_)) => Err(BootstrapIssue::MissingDatabase),
            (None, None) if self.is_empty()? => Err(BootstrapIssue::NotInitialized),
            (None, None) => Err(BootstrapIssue::OccupiedDirectory),
        }
    }

    fn opened(self, connection: Connection, engine: EngineInfo, database: File) -> OpenDatabase {
        OpenDatabase {
            connection,
            engine,
            _database: database,
            _directory: self,
        }
    }
}

pub(super) fn initialize(
    local_app_data: &Path,
    create_schema: impl FnOnce(&Transaction<'_>) -> Result<(), SqlError>,
    verify_schema: impl FnOnce(&Connection) -> Result<bool, SqlError>,
) -> Result<OpenDatabase, BootstrapIssue> {
    initialize_with_gate(local_app_data, create_schema, verify_schema, |_| Ok(()))
}

pub(super) fn initialize_with_gate(
    local_app_data: &Path,
    create_schema: impl FnOnce(&Transaction<'_>) -> Result<(), SqlError>,
    verify_schema: impl FnOnce(&Connection) -> Result<bool, SqlError>,
    mut gate: impl FnMut(InitializationStep) -> Result<(), BootstrapIssue>,
) -> Result<OpenDatabase, BootstrapIssue> {
    let location = Location::open(local_app_data)?;
    let _lock = location
        .user
        .lock(location.parent.handle())
        .map_err(BootstrapIssue::Access)?;
    let directory = location.directory(true)?;
    let root = location.into_root(directory)?;
    match root.existing() {
        Ok(_) => return Err(BootstrapIssue::AlreadyInitialized),
        Err(BootstrapIssue::NotInitialized) => {}
        Err(issue) => return Err(issue),
    }
    gate(InitializationStep::Random)?;
    let key = DatabaseKey::generate().map_err(BootstrapIssue::Key)?;
    gate(InitializationStep::Protect)?;
    let protected = key.protect().map_err(BootstrapIssue::Key)?;
    let staged_path = root.path.join(STAGED_ENVELOPE);
    let mut staged = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&staged_path)
        .map_err(|_| BootstrapIssue::StageWrite)?;
    root.user
        .verify(&staged, false)
        .map_err(BootstrapIssue::Access)?;
    gate(InitializationStep::Write)?;
    staged
        .write_all(&protected)
        .and_then(|()| staged.sync_all())
        .map_err(|_| BootstrapIssue::StageWrite)?;
    drop(staged);
    gate(InitializationStep::Publish)?;
    publish(&staged_path, &root.path.join(ENVELOPE))?;
    let (db, info) = engine::create_new(
        &root.path.join(DATABASE),
        Some(key.bytes()),
        create_schema,
        verify_schema,
    )
    .map_err(BootstrapIssue::Engine)?;
    let database = root
        .file(DATABASE, true)?
        .ok_or(BootstrapIssue::MissingDatabase)?;
    Ok(root.opened(db, info, database))
}

pub(super) fn open_existing(
    local_app_data: &Path,
    read_only: bool,
    verify_schema: impl Fn(&Connection) -> Result<bool, SqlError>,
) -> Result<OpenDatabase, BootstrapIssue> {
    let location = match Location::open(local_app_data) {
        Err(BootstrapIssue::Path(PathIssue::Missing)) => {
            return Err(BootstrapIssue::NotInitialized);
        }
        result => result?,
    };
    let directory = location.directory(false)?;
    let root = location.into_root(directory)?;
    let (database, envelope) = root.existing()?;
    let key = DatabaseKey::read(&envelope).map_err(BootstrapIssue::Key)?;
    let path = root.path.join(DATABASE);
    let (connection, info) = if read_only {
        engine::open_read_only(&path, Some(key.bytes()), verify_schema)
    } else {
        engine::open_write(&path, Some(key.bytes()), verify_schema)
    }
    .map_err(BootstrapIssue::Engine)?;
    Ok(root.opened(connection, info, database))
}

fn publish(staged: &Path, target: &Path) -> Result<(), BootstrapIssue> {
    let staged: Vec<_> = staged.as_os_str().encode_wide().chain([0]).collect();
    let target: Vec<_> = target.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: both names are validated children of the same pinned directory.
    // Write-through is requested without COPY_ALLOWED or REPLACE_EXISTING.
    if unsafe { MoveFileExW(staged.as_ptr(), target.as_ptr(), 8) } == 0 {
        return Err(BootstrapIssue::StagePublish);
    }
    Ok(())
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn MoveFileExW(existing: *const u16, target: *const u16, flags: u32) -> i32;
}
