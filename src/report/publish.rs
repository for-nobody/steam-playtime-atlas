//! The resident writer calls this synchronously after commit. No SQL transaction
//! spans HTML generation or file I/O. The extra directory mutex serializes
//! competing publishers (including a restarted writer).
use super::{Request, read, render};
use crate::collection::dual_logs::{FileIdentity, identify};
use crate::collection::local_path::{LocalDirectory, PathIssue};
use crate::lifecycle::data_directory;
use crate::storage::{
    access::{CurrentUser, require_single_link},
    schema::Store,
};
use std::ffi::{OsStr, c_void};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, Write};
use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle};
use std::path::{Path, PathBuf};

pub(crate) const NAME: &str = "Dashboard.html";
const TEMP: &str = "Dashboard.html.tmp";
const TAG: &str = "<!doctype html><!--PlaytimeAtlas ";
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub(crate) enum Issue {
    Data,
    Unsafe,
    Io,
    Stale,
    Cancelled,
}
impl From<std::io::Error> for Issue {
    fn from(_: std::io::Error) -> Self {
        Self::Io
    }
}
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub(crate) enum Step {
    Writing,
    BeforeFlush,
    Flushed,
    BeforeRename,
    Published,
}

struct Root {
    path: PathBuf,
    directory: LocalDirectory,
    user: CurrentUser,
    _parents: Vec<LocalDirectory>,
}
impl Root {
    fn open(parent: &Path) -> Result<Self, Issue> {
        let path = data_directory(parent);
        let (base, mut parents) = LocalDirectory::pin(parent).map_err(|_| Issue::Unsafe)?;
        let directory = base
            .pin_directory(path.file_name().ok_or(Issue::Unsafe)?)
            .map_err(|_| Issue::Unsafe)?;
        parents.push(base);
        let user = CurrentUser::load().map_err(|_| Issue::Unsafe)?;
        user.verify(directory.handle(), true)
            .map_err(|_| Issue::Unsafe)?;
        Ok(Self {
            path,
            directory,
            user,
            _parents: parents,
        })
    }
    fn validate(&self, file: &File) -> Result<FileIdentity, Issue> {
        self.user.verify(file, false).map_err(|_| Issue::Unsafe)?;
        require_single_link(file).map_err(|_| Issue::Unsafe)?;
        identify(file).ok_or(Issue::Unsafe)
    }
    fn inspect(&self, name: &str) -> Result<Option<(FileIdentity, File)>, Issue> {
        let mut file = match self.directory.checked_storage_file(OsStr::new(name), false) {
            Ok(file) => file,
            Err(PathIssue::Missing) => return Ok(None),
            Err(_) => return Err(Issue::Unsafe),
        };
        let id = self.validate(&file)?;
        let mut tag = [0; TAG.len()];
        if file.read_exact(&mut tag).is_err() || tag != TAG.as_bytes() {
            return Err(Issue::Unsafe);
        }
        file.rewind()?;
        Ok(Some((id, file)))
    }
    fn discard(&self, id: FileIdentity) -> Result<(), Issue> {
        let file = OpenOptions::new()
            .access_mode(0x0001_0000 | 0x0002_0000 | 0x80)
            .custom_flags(0x0020_0000)
            .share_mode(1)
            .open(self.path.join(TEMP))?;
        if self.validate(&file)? != id {
            return Err(Issue::Unsafe);
        }
        let flag = 1u8;
        // SAFETY: FileDispositionInfo consumes a BOOLEAN on the validated handle.
        if unsafe {
            SetFileInformationByHandle(file.as_raw_handle(), 4, (&flag as *const u8).cast(), 1)
        } == 0
        {
            return Err(Issue::Io);
        }
        Ok(())
    }
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetFileInformationByHandle(
        handle: *mut c_void,
        class: u32,
        data: *const c_void,
        size: u32,
    ) -> i32;
}

// Use the staged handle itself as the source. No path re-open or copy fallback.
fn rename(file: &File, path: &Path, replace: bool) -> Result<(), Issue> {
    #[repr(C)]
    struct Header {
        replace: u32,
        root: usize,
        length: u32,
        first: u16,
    }
    let offset = std::mem::offset_of!(Header, first);
    let name: Vec<u16> = path.as_os_str().encode_wide().collect();
    let length = name.len() * 2;
    let mut buffer = vec![0usize; (size_of::<Header>() + length).div_ceil(size_of::<usize>())];
    let ptr = buffer.as_mut_ptr().cast::<Header>();
    // SAFETY: zeroed, pointer-aligned FILE_RENAME_INFO followed by enough
    // UTF-16 storage, with the fixed destination in the pinned directory.
    let ok = unsafe {
        // FileRenameInfoEx: REPLACE_IF_EXISTS | POSIX_SEMANTICS keeps old readers alive.
        (*ptr).replace = if replace { 3 } else { 0 };
        (*ptr).length = length as u32;
        std::ptr::copy_nonoverlapping(
            name.as_ptr(),
            ptr.cast::<u8>().add(offset).cast(),
            name.len(),
        );
        SetFileInformationByHandle(
            file.as_raw_handle(),
            22,
            ptr.cast(),
            (size_of::<Header>() + length) as u32,
        )
    };
    if ok == 0 {
        return Err(Issue::Io);
    }
    Ok(())
}
fn matches(file: &mut File, doc: &str) -> Result<bool, Issue> {
    if file.metadata()?.len() != doc.len() as u64 {
        return Ok(false);
    }
    file.rewind()?;
    let mut bytes = [0; 16384];
    for part in doc.as_bytes().chunks(bytes.len()) {
        file.read_exact(&mut bytes[..part.len()])?;
        if &bytes[..part.len()] != part {
            return Ok(false);
        }
    }
    Ok(true)
}

struct Saved {
    device: [u8; 16],
    version: u64,
    generated: i64,
    cutoff: i64,
}
#[derive(Default)]
pub(crate) struct Publisher {
    last: Option<Saved>,
    failed: bool,
}
impl Publisher {
    pub(crate) fn publish(
        &mut self,
        parent: &Path,
        request: Request<'_>,
        force: bool,
    ) -> Result<PathBuf, Issue> {
        self.run(parent, request, force, |_| Ok(()))
    }
    pub(crate) fn run(
        &mut self,
        parent: &Path,
        request: Request<'_>,
        force: bool,
        mut checkpoint: impl FnMut(Step) -> Result<(), Issue>,
    ) -> Result<PathBuf, Issue> {
        let reuse = !force && !self.failed;
        self.failed = true;
        let mut store = Store::open_read_only(parent).map_err(|_| Issue::Data)?;
        let root = Root::open(parent)?;
        let _guard = root
            .user
            .lock(root.directory.handle())
            .map_err(|_| Issue::Unsafe)?;
        if let Some((id, file)) = root.inspect(TEMP)? {
            drop(file);
            root.discard(id)?;
        }
        let device = store.state().map_err(|_| Issue::Data)?.device_id;
        let mut report = read(&mut store, request).map_err(|_| Issue::Data)?;
        let mut old = root.inspect(NAME)?;
        let target = root.path.join(NAME);
        let saved = Saved {
            device,
            version: report.version,
            generated: report.generated,
            cutoff: report.cutoff,
        };
        if let Some(last) = self
            .last
            .as_ref()
            .filter(|v| v.device == device && v.version == report.version)
        {
            if last.cutoff > report.cutoff {
                return Err(Issue::Stale);
            }
            let offset = i64::from(report.offset.unwrap_or(0)) * 60_000_000;
            if reuse
                && (report.cutoff + offset).div_euclid(86_400_000_000)
                    == (last.cutoff + offset).div_euclid(86_400_000_000)
                && let Some((_, file)) = &mut old
            {
                report.generated = last.generated;
                report.cutoff = last.cutoff;
                if matches(file, &render::html(&report))?
                    && store.state().map_err(|_| Issue::Data)?.data_version == saved.version
                {
                    self.failed = false;
                    return Ok(target);
                }
                report.generated = saved.generated;
                report.cutoff = saved.cutoff;
            }
        }
        let expected = old.map(|v| v.0);
        let doc = render::html(&report);
        if !doc.starts_with(TAG) || !doc.ends_with("</html>") {
            return Err(Issue::Unsafe);
        }
        let mut file = OpenOptions::new()
            .write(true)
            .read(true)
            .create_new(true)
            .access_mode(0xc001_0000)
            .share_mode(1)
            .open(root.path.join(TEMP))?;
        let id = root.validate(&file)?;
        let result = (|| {
            let mid = doc.len() / 2;
            file.write_all(&doc.as_bytes()[..mid])?;
            checkpoint(Step::Writing)?;
            file.write_all(&doc.as_bytes()[mid..])?;
            checkpoint(Step::BeforeFlush)?;
            file.sync_all()?;
            checkpoint(Step::Flushed)?;
            if !matches(&mut file, &doc)? {
                return Err(Issue::Io);
            }
            checkpoint(Step::BeforeRename)?;
            if store.state().map_err(|_| Issue::Data)?.data_version != saved.version {
                return Err(Issue::Stale);
            }
            if root.inspect(NAME)?.map(|v| v.0) != expected || root.validate(&file)? != id {
                return Err(Issue::Unsafe);
            }
            if let Some(expected) = expected {
                // Respect readers that deny deletion even when POSIX semantics are available.
                let old = OpenOptions::new()
                    .access_mode(0x0003_0080)
                    .custom_flags(0x0020_0000)
                    .share_mode(1 | 4)
                    .open(&target)?;
                if root.validate(&old)? != expected {
                    return Err(Issue::Unsafe);
                }
                return rename(&file, &target, true);
            }
            rename(&file, &target, false)
        })();
        drop(file);
        if let Err(issue) = result {
            let _ = root.discard(id);
            return Err(issue);
        }
        self.last = Some(saved);
        self.failed = false;
        checkpoint(Step::Published)?;
        Ok(target)
    }
}

/// Launch only the current template with an inert, escaping-safe data island.
/// Hold the directory and deny file mutation through ShellExecuteW.
pub(crate) fn open_with(
    parent: &Path,
    pending: bool,
    open: impl FnOnce(&str) -> bool,
) -> Result<(), crate::resident::Issue> {
    use crate::resident::Issue::{Browser, Publication};
    let root = Root::open(parent).map_err(|_| Publication)?;
    let path = root.path.join(NAME);
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x0020_0000)
        .open(&path)
        .map_err(|_| Publication)?;
    root.validate(&file).map_err(|_| Publication)?;
    let mut doc = String::new();
    file.read_to_string(&mut doc).map_err(|_| Publication)?;
    let marker = r#"<script id="snapshot" type="application/json">"#;
    let data = doc
        .split_once(marker)
        .and_then(|p| p.1.split_once("</script>"))
        .map(|p| p.0)
        .ok_or(Publication)?;
    if !data.starts_with(r#"{"format":1,"version":""#)
        || data.contains('<')
        || doc != render::document(data)
    {
        return Err(Publication);
    }
    let path = path.to_str().ok_or(Browser)?;
    let mut uri = String::from("file:///");
    for byte in path.bytes() {
        match byte {
            b'\\' => uri.push('/'),
            b':' | b'-' | b'_' | b'.' | b'~' | b'/' | b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => {
                uri.push(char::from(byte))
            }
            _ => {
                use std::fmt::Write;
                let _ = write!(uri, "%{byte:02X}");
            }
        }
    }
    if pending {
        uri.push_str("#pending");
    }
    if open(&uri) { Ok(()) } else { Err(Browser) }
}
