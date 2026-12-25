//! A caller with its own temporary profile may receive a single foreground
//! launch on a dedicated inherited pipe. No command, token or path is logged.
use super::{Mode, Path, PathBuf, Response};
use crate::collection::{dual_logs::identify, local_path::LocalDirectory, steam_discovery};
use crate::resident::{self, Issue, scheduler::WindowsBackend, settings};
use std::env::var_os;
use std::ffi::c_void;

const ROOT: &str = "ATLAS_ISOLATED_ROOT";
const STEAM: &str = "ATLAS_ISOLATED_STEAM";
const PIPE: &str = "ATLAS_ISOLATED_PIPE";

pub(crate) fn requested() -> bool {
    [ROOT, STEAM, PIPE].iter().any(|key| var_os(key).is_some())
}

pub(super) fn launch(mode: Mode, data: Option<&Path>) -> Response {
    if mode == Mode::DefaultLaunch && data.is_some_and(|p| run(p).is_ok()) {
        Response::success("")
    } else {
        Response::error(1, "EXECUTION_FAILED\n")
    }
}

fn run(data: &Path) -> Result<(), Issue> {
    let root = PathBuf::from(var_os(ROOT).ok_or(Issue::Access)?);
    let steam = PathBuf::from(var_os(STEAM).ok_or(Issue::Access)?);
    let temp = std::env::temp_dir();
    if var_os(PIPE).as_deref() != Some(std::ffi::OsStr::new("stdin"))
        || !root.is_absolute()
        || !root.starts_with(&temp)
        || root == temp
        || data != root.join("LocalAppData")
        || steam.parent() != Some(root.as_path())
        || !write_pipe(&[])
    {
        return Err(Issue::Access);
    }
    // Pin both walks for the lifetime of the session, including the parents.
    // Compare directory IDs too: case and short-name aliases may name one file.
    let (profile, _parents) = LocalDirectory::pin(data).map_err(|_| Issue::Access)?;
    let (source, _ancestors) = LocalDirectory::pin(&steam).map_err(|_| Issue::Access)?;
    if identify(profile.handle()).ok_or(Issue::Access)?
        == identify(source.handle()).ok_or(Issue::Access)?
        || steam_discovery::inspect_client(&steam).is_err()
        || settings::preference(data) != Ok(settings::LaunchPreference::App)
    {
        return Err(Issue::Access);
    }
    let backend = WindowsBackend::new(data.to_owned(), Some(steam)).with_reports();
    resident::foreground(data, backend)
}

#[cfg(not(test))]
pub(crate) fn deliver(uri: &str) -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static SENT: AtomicBool = AtomicBool::new(false);
    if !uri.starts_with("http://127.0.0.1:")
        || uri.len() >= 2048
        || uri.contains(['\r', '\n'])
        || SENT.swap(true, Ordering::AcqRel)
    {
        return false;
    }
    write_pipe(format!("{uri}\n").as_bytes())
}

// The parent supplies only the write end of an anonymous pipe as STD_INPUT.
// Never fall back to stdout, stderr, an ordinary file or the desktop shell.
fn write_pipe(bytes: &[u8]) -> bool {
    use std::io::Write;
    use std::os::windows::io::{AsHandle, AsRawHandle};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileType(handle: *mut c_void) -> u32;
    }
    let input = std::io::stdin();
    // SAFETY: query a borrowed process handle. GetFileType returns zero for
    // an invalid handle, including a desktop launch without a pipe.
    if unsafe { GetFileType(input.as_raw_handle()) } != 3 {
        return false;
    }
    let Ok(pipe) = input.as_handle().try_clone_to_owned() else {
        return false;
    };
    std::fs::File::from(pipe)
        .write(bytes)
        .is_ok_and(|n| n == bytes.len())
}
