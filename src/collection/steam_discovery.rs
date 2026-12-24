use super::local_path::{LocalDirectory, PathIssue};
use std::ffi::{OsStr, OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

pub const LOG_DIRECTORY: &str = "logs";
pub const PREVIOUS_LOG: &str = "gameprocess_log.previous.txt";
pub const CURRENT_LOG: &str = "gameprocess_log.txt";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CandidateSource {
    Explicit,
    UserRegistry,
    InstallRegistry32,
    InstallRegistry64,
    ProgramFiles32,
    ProgramFiles64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiscoveryIssue {
    NoCandidate,
    RegistryDenied,
    RegistryValueUnsupported,
    RegistryIo,
    Path(PathIssue),
    UnrecognizedLayout,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CandidateFailure {
    pub source: CandidateSource,
    pub issue: DiscoveryIssue,
}

#[derive(Debug)]
pub struct Discovery<T> {
    pub source: CandidateSource,
    pub value: T,
    pub prior_failures: Vec<CandidateFailure>,
}

/// Lazily queries configured locations. An explicit selection is authoritative.
pub fn select_candidate<T>(
    explicit: Option<&Path>,
    mut candidate: impl FnMut(CandidateSource) -> Result<PathBuf, DiscoveryIssue>,
    mut check: impl FnMut(&Path) -> Result<T, DiscoveryIssue>,
) -> Result<Discovery<T>, Vec<CandidateFailure>> {
    const FALLBACKS: [CandidateSource; 5] = [
        CandidateSource::UserRegistry,
        CandidateSource::InstallRegistry32,
        CandidateSource::InstallRegistry64,
        CandidateSource::ProgramFiles32,
        CandidateSource::ProgramFiles64,
    ];
    if let Some(path) = explicit {
        let source = CandidateSource::Explicit;
        return check(path)
            .map(|value| Discovery {
                source,
                value,
                prior_failures: Vec::new(),
            })
            .map_err(|issue| vec![CandidateFailure { source, issue }]);
    }
    let mut prior_failures = Vec::new();
    for source in FALLBACKS {
        match candidate(source).and_then(|path| check(&path)) {
            Ok(value) => {
                return Ok(Discovery {
                    source,
                    value,
                    prior_failures,
                });
            }
            Err(issue) => prior_failures.push(CandidateFailure { source, issue }),
        }
    }
    Err(prior_failures)
}

pub struct ClientDirectory {
    pub root: LocalDirectory,
    pub coverage: LogPresence,
    path: PathBuf,
}

impl std::fmt::Debug for ClientDirectory {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("ClientDirectory")
            .field("root", &self.root)
            .field("coverage", &self.coverage)
            .finish()
    }
}

impl ClientDirectory {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LogPresence {
    pub previous: Result<(), PathIssue>,
    pub current: Result<(), PathIssue>,
}

pub fn inspect_client(path: &Path) -> Result<ClientDirectory, DiscoveryIssue> {
    let root = LocalDirectory::open(path).map_err(DiscoveryIssue::Path)?;
    let executable = root.inspect_file(OsStr::new("steam.exe"));
    let coverage = match root.open_directory(OsStr::new(LOG_DIRECTORY)) {
        Ok(logs) => LogPresence {
            previous: logs.inspect_file(OsStr::new(PREVIOUS_LOG)),
            current: logs.inspect_file(OsStr::new(CURRENT_LOG)),
        },
        Err(issue) => LogPresence {
            previous: Err(issue),
            current: Err(issue),
        },
    };
    if executable.is_ok() || coverage.previous.is_ok() || coverage.current.is_ok() {
        return Ok(ClientDirectory {
            root,
            coverage,
            path: path.to_path_buf(),
        });
    }
    let issues = [executable, coverage.previous, coverage.current];
    if let Some(issue) = issues.into_iter().filter_map(Result::err).find(|issue| {
        !matches!(
            issue,
            PathIssue::Missing | PathIssue::NotFile | PathIssue::NotDirectory
        )
    }) {
        return Err(DiscoveryIssue::Path(issue));
    }
    Err(DiscoveryIssue::UnrecognizedLayout)
}

pub fn discover_steam(
    explicit: Option<&Path>,
) -> Result<Discovery<ClientDirectory>, Vec<CandidateFailure>> {
    select_candidate(explicit, windows_candidate, inspect_client)
}

fn windows_candidate(source: CandidateSource) -> Result<PathBuf, DiscoveryIssue> {
    match source {
        CandidateSource::UserRegistry => read_registry_path(
            RegistryView::CurrentUser,
            r"Software\Valve\Steam",
            "SteamPath",
        ),
        CandidateSource::InstallRegistry32 => read_registry_path(
            RegistryView::Machine32,
            r"Software\Valve\Steam",
            "InstallPath",
        ),
        CandidateSource::InstallRegistry64 => read_registry_path(
            RegistryView::Machine64,
            r"Software\Valve\Steam",
            "InstallPath",
        ),
        CandidateSource::ProgramFiles32 | CandidateSource::ProgramFiles64 => {
            let key = if source == CandidateSource::ProgramFiles32 {
                "ProgramFiles(x86)"
            } else {
                "ProgramFiles"
            };
            std::env::var_os(key)
                .filter(|path| !path.is_empty())
                .map(|path| PathBuf::from(path).join("Steam"))
                .ok_or(DiscoveryIssue::NoCandidate)
        }
        CandidateSource::Explicit => Err(DiscoveryIssue::NoCandidate),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RegistryView {
    CurrentUser,
    Machine32,
    Machine64,
}

struct RegistryKey(isize);

impl Drop for RegistryKey {
    fn drop(&mut self) {
        // SAFETY: This handle is owned by RegistryKey and only closed here.
        unsafe { RegCloseKey(self.0) };
    }
}

/// Reads only a REG_SZ path from a local key. Does not expand environment strings.
pub fn read_registry_path(
    view: RegistryView,
    key: &str,
    name: &str,
) -> Result<PathBuf, DiscoveryIssue> {
    if key.is_empty() || name.is_empty() || key.contains('\0') || name.contains('\0') {
        return Err(DiscoveryIssue::RegistryValueUnsupported);
    }
    let subkey: Vec<_> = key.encode_utf16().chain([0]).collect();
    let name: Vec<_> = name.encode_utf16().chain([0]).collect();
    const CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
    const LOCAL_MACHINE: isize = 0x8000_0002_u32 as i32 as isize;
    let (root, view_flag) = match view {
        RegistryView::CurrentUser => (CURRENT_USER, 0),
        RegistryView::Machine32 => (LOCAL_MACHINE, 0x0200),
        RegistryView::Machine64 => (LOCAL_MACHINE, 0x0100),
    };
    let mut output = 0;
    // SAFETY: The key is local, the subkey is terminated, and output is writable.
    let status = unsafe { RegOpenKeyExW(root, subkey.as_ptr(), 0, 1 | view_flag, &mut output) };
    registry_status(status)?;
    let handle = RegistryKey(output);
    let mut data = vec![0u16; 32_768];
    let mut bytes = (data.len() * size_of::<u16>()) as u32;
    // SAFETY: The key is live and the name is terminated. The in/out length describes the buffer.
    let status = unsafe {
        RegGetValueW(
            handle.0,
            null(),
            name.as_ptr(),
            0x1000_0002,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    registry_status(status)?;
    if !bytes.is_multiple_of(2) || bytes < 4 || bytes as usize / 2 > data.len() {
        return Err(DiscoveryIssue::RegistryValueUnsupported);
    }
    let raw = &data[..bytes as usize / 2];
    let value = raw
        .strip_suffix(&[0])
        .filter(|value| !value.contains(&0))
        .ok_or(DiscoveryIssue::RegistryValueUnsupported)?;
    Ok(PathBuf::from(OsString::from_wide(value)))
}

fn registry_status(status: i32) -> Result<(), DiscoveryIssue> {
    match status {
        0 => Ok(()),
        2 | 3 => Err(DiscoveryIssue::NoCandidate),
        5 => Err(DiscoveryIssue::RegistryDenied),
        234 | 1629 | 1630 => Err(DiscoveryIssue::RegistryValueUnsupported),
        _ => Err(DiscoveryIssue::RegistryIo),
    }
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(
        root: isize,
        key: *const u16,
        options: u32,
        access: u32,
        result: *mut isize,
    ) -> i32;
    fn RegGetValueW(
        key: isize,
        subkey: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        bytes: *mut u32,
    ) -> i32;
    fn RegCloseKey(key: isize) -> i32;
}
