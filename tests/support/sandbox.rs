use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) const SENTINEL: &[u8] = b"outside the case root\r\n";
static NEXT_CASE: AtomicU64 = AtomicU64::new(0);

pub type Snapshot = BTreeMap<PathBuf, Vec<u8>>;

fn unsafe_path() -> io::Error {
    io::ErrorKind::InvalidInput.into()
}

#[cfg(windows)]
fn require_local_disk(path: &Path) -> io::Result<()> {
    use std::path::{Component, Prefix};
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Err(unsafe_path());
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return Err(unsafe_path());
    };
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let drive = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: drive is a null-terminated UTF-16 drive root, valid for this call.
    let kind = unsafe { GetDriveTypeW(drive.as_ptr()) };
    if !matches!(kind, 2 | 3 | 6) {
        return Err(unsafe_path());
    }
    Ok(())
}

pub(crate) fn plain_metadata(path: &Path) -> io::Result<fs::Metadata> {
    let metadata = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(unsafe_path());
        }
    }
    if metadata.file_type().is_symlink() {
        return Err(unsafe_path());
    }
    Ok(metadata)
}

pub(crate) fn check_directory(path: &Path) -> io::Result<()> {
    // Inspect from the drive root down, before touching anything below a link.
    for part in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if part.has_root() && !plain_metadata(part)?.is_dir() {
            return Err(unsafe_path());
        }
    }
    Ok(())
}

// Only a test executable compiled for the sealed M8 kit is relocatable.
// Resolve its sibling source snapshot, never a path supplied by a test request.
pub(crate) fn test_source() -> io::Result<PathBuf> {
    if option_env!("ATLAS_M8_TEST_LAYOUT") != Some("sealed-v1") {
        return Ok(PathBuf::from(env!("CARGO_MANIFEST_DIR")));
    }
    let exe = std::env::current_exe()?;
    let runner = exe.parent().ok_or_else(unsafe_path)?;
    if !runner.ends_with("runner") {
        return Err(unsafe_path());
    }
    check_directory(runner)?;
    let source = runner.parent().ok_or_else(unsafe_path)?.join("source");
    check_directory(&source)?;
    let lock = source.join("Cargo.lock");
    if !plain_metadata(&lock)?.is_file() || fs::read(lock)? != include_bytes!("../../Cargo.lock") {
        return Err(unsafe_path());
    }
    Ok(source)
}

pub(crate) fn temporary_parent() -> io::Result<PathBuf> {
    let source = test_source()?;
    if option_env!("ATLAS_M8_TEST_LAYOUT") == Some("sealed-v1") {
        return temporary_parent_outside(source.parent().ok_or_else(unsafe_path)?);
    }
    temporary_parent_outside(&source)
}

#[allow(
    dead_code,
    reason = "Used by the packaged guest driver and its controlled workers"
)]
pub(crate) fn packaged_temporary_parent() -> io::Result<PathBuf> {
    let executable = std::env::current_exe()?;
    temporary_parent_outside(executable.parent().ok_or_else(unsafe_path)?)
}

fn temporary_parent_outside(excluded: &Path) -> io::Result<PathBuf> {
    let temp = std::env::temp_dir();
    if !temp.is_absolute()
        || temp
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        return Err(unsafe_path());
    }
    #[cfg(windows)]
    require_local_disk(&temp)?;
    check_directory(&temp)?;
    if temp.canonicalize()?.starts_with(excluded.canonicalize()?) {
        return Err(unsafe_path());
    }
    Ok(temp)
}

// All driver paths come from fixed slash-separated fragments, never command-line input.
fn checked_relative(relative: &str) -> io::Result<()> {
    if relative.contains(['\\', ':'])
        || relative
            .split('/')
            .any(|s| s.is_empty() || s.ends_with(['.', ' ']))
    {
        return Err(unsafe_path());
    }
    Ok(())
}

pub struct Sandbox {
    parent: PathBuf,
    root: PathBuf,
    owned: Vec<PathBuf>,
}

impl Sandbox {
    pub fn new() -> io::Result<Self> {
        let id = NEXT_CASE.fetch_add(1, Ordering::Relaxed);
        let parent = temporary_parent()?.join(format!("atlas-fixture-{}-{id}", std::process::id()));
        fs::create_dir(&parent)?;
        let mut sandbox = Self {
            root: parent.join("隔离 case"),
            owned: vec![parent.clone()],
            parent,
        };
        let sentinel = sandbox.parent.join("sentinel");
        sandbox.create_file(sentinel, SENTINEL)?;
        sandbox.create_root()?;
        for dir in [
            "Steam Root",
            "Steam Root/logs",
            "库 B",
            "LocalAppData",
            "work",
        ] {
            sandbox.create_dir(dir)?;
        }
        Ok(sandbox)
    }

    fn create_root(&mut self) -> io::Result<()> {
        check_directory(&self.parent)?;
        fs::create_dir(&self.root)?;
        self.owned.push(self.root.clone());
        Ok(())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn destination(&self, relative: &str) -> io::Result<PathBuf> {
        checked_relative(relative)?;
        let path = self.root.join(relative);
        let parent = path.parent().ok_or_else(unsafe_path)?;
        if !self.owned.iter().any(|p| p == parent) {
            return Err(unsafe_path());
        }
        check_directory(parent)?;
        Ok(path)
    }

    pub fn path(&self, relative: &str) -> io::Result<PathBuf> {
        let path = self.destination(relative)?;
        if !self.owned.contains(&path) {
            return Err(unsafe_path());
        }
        plain_metadata(&path)?;
        Ok(path)
    }

    pub fn create_dir(&mut self, relative: &str) -> io::Result<()> {
        let path = self.destination(relative)?;
        fs::create_dir(&path)?;
        self.owned.push(path);
        Ok(())
    }

    fn create_file(&mut self, path: PathBuf, data: &[u8]) -> io::Result<()> {
        let mut file = File::create_new(&path)?;
        // Register before writing so an incomplete write is also cleaned up.
        self.owned.push(path);
        file.write_all(data)
    }

    pub fn write(&mut self, relative: &str, data: &[u8]) -> io::Result<()> {
        self.create_file(self.destination(relative)?, data)
    }

    fn owned_file(&self, relative: &str) -> io::Result<PathBuf> {
        let path = self.path(relative)?;
        if !plain_metadata(&path)?.is_file() {
            return Err(unsafe_path());
        }
        Ok(path)
    }

    pub fn append(&self, relative: &str, data: &[u8]) -> io::Result<()> {
        let path = self.owned_file(relative)?;
        OpenOptions::new().append(true).open(path)?.write_all(data)
    }

    pub fn rename(&mut self, from: &str, to: &str) -> io::Result<()> {
        let source = self.owned_file(from)?;
        let dest = self.destination(to)?;
        match fs::symlink_metadata(&dest) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
            Ok(_) => return Err(io::ErrorKind::AlreadyExists.into()),
        }
        let index = self
            .owned
            .iter()
            .position(|p| p == &source)
            .ok_or_else(unsafe_path)?;
        fs::rename(&source, &dest)?;
        self.owned[index] = dest;
        Ok(())
    }

    pub fn snapshot(&self) -> io::Result<Snapshot> {
        check_directory(&self.root)?;
        let mut files = Snapshot::new();
        let mut dirs = vec![self.root.clone()];
        while let Some(dir) = dirs.pop() {
            for entry in fs::read_dir(dir)? {
                let path = entry?.path();
                let metadata = plain_metadata(&path)?;
                if metadata.is_dir() {
                    dirs.push(path);
                } else if metadata.is_file() {
                    let relative = path.strip_prefix(&self.root).map_err(|_| unsafe_path())?;
                    files.insert(relative.to_owned(), fs::read(&path)?);
                } else {
                    return Err(unsafe_path());
                }
            }
        }
        Ok(files)
    }

    pub fn check_sentinel(&self) -> io::Result<()> {
        check_directory(&self.parent)?;
        let path = self.parent.join("sentinel");
        if !plain_metadata(&path)?.is_file() || fs::read(path)? != SENTINEL {
            return Err(io::Error::other("sibling sentinel changed"));
        }
        Ok(())
    }

    // Only remove known entries in reverse creation order. Never recurse into leftovers.
    fn remove_owned(&mut self) -> io::Result<()> {
        while let Some(path) = self.owned.last() {
            check_directory(path.parent().ok_or_else(unsafe_path)?)?;
            let metadata = plain_metadata(path)?;
            if metadata.is_dir() {
                fs::remove_dir(path)?;
            } else {
                if path == &self.parent.join("sentinel") {
                    self.check_sentinel()?;
                }
                fs::remove_file(path)?;
            }
            self.owned.pop();
        }
        Ok(())
    }

    pub fn cleanup(mut self) -> io::Result<()> {
        self.remove_owned()?;
        if self.parent.try_exists()? {
            return Err(io::Error::other("owned directory still present"));
        }
        Ok(())
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        if let Err(error) = self.remove_owned() {
            eprintln!(
                "cleanup failed: {:?} ({:?})",
                self.parent.file_name(),
                error.kind()
            );
        }
    }
}
