use crate::{ExecutionError, Mode, Response, dispatch_response, execution_response};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

#[cfg(windows)]
pub(crate) mod isolated;

pub fn data_directory(local_app_data: &Path) -> PathBuf {
    local_app_data.join("SteamPlaytimeAtlas")
}

pub struct RunPaths {
    pub source: PathBuf,
    pub work: PathBuf,
    pub data: PathBuf,
}

/// One launch owns its resources until the host is dropped, including on partial startup.
pub trait Host {
    fn initialize(&mut self, paths: &RunPaths) -> io::Result<()>;
    fn refresh(&mut self) -> io::Result<()>;
    fn open_snapshot(&mut self) -> io::Result<()>;
    fn ready(&mut self) -> io::Result<()>;
    /// Consume one explicit stop, including one queued before this call.
    /// A disconnected source is an error.
    fn wait_for_stop(&mut self) -> io::Result<()>;
}

pub struct Runtime<'a> {
    pub paths: RunPaths,
    pub host: Box<dyn Host + 'a>,
}

impl Runtime<'_> {
    // Consuming the runtime prevents further work or a second release after stop.
    fn run(mut self, mode: Mode) -> io::Result<()> {
        self.host.initialize(&self.paths)?;
        self.host.refresh()?;
        if mode.opens_after_refresh() {
            self.host.open_snapshot()?;
        }
        if mode == Mode::Tray {
            self.host.ready()?;
            self.host.wait_for_stop()?;
        }
        Ok(())
    }
}

/// Shared lifecycle for injected hosts. Version and argument errors bypass startup.
pub fn launch(
    args: impl IntoIterator<Item = OsString>,
    prefer_tray: bool,
    runtime: Option<Runtime<'_>>,
) -> Response {
    launch_with_verify(args, prefer_tray, runtime, || {
        execution_response(Err(ExecutionError::NotImplemented))
    })
}

/// Formal entry. Argument errors and version lookup bypass all user state.
pub fn launch_product(args: impl IntoIterator<Item = OsString>) -> Response {
    dispatch_response(args, false, |mode| {
        #[cfg(windows)]
        {
            let root = std::env::var_os("LOCALAPPDATA").filter(|path| !path.is_empty());
            let path = root.as_deref().map(Path::new);
            if isolated::requested() {
                return isolated::launch(mode, path);
            }
            match mode {
                Mode::Verify => verify_response(path),
                Mode::Tray => run_product_tray(path),
                Mode::DefaultLaunch => run_default(path),
                Mode::Once | Mode::Report | Mode::Dashboard => run_short(path, mode),
                _ => execution_response(Err(ExecutionError::NotImplemented)),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = mode;
            execution_response(Err(ExecutionError::NotImplemented))
        }
    })
}

#[cfg(windows)]
fn run_default(path: Option<&Path>) -> Response {
    use crate::resident::settings::{LaunchPreference, preference};
    use crate::resident::{self, Issue};
    match path
        .ok_or(Issue::Access)
        .and_then(|root| preference(root).map_err(resident::scheduler::store_issue))
    {
        Ok(LaunchPreference::App) => run_short(path, Mode::DefaultLaunch),
        Ok(LaunchPreference::Tray) => run_product_tray(path),
        Ok(LaunchPreference::Ask) => {
            match resident::chooser::ask(path.expect("preference requires a local root")) {
                Ok(true) => run_short(path, Mode::DefaultLaunch),
                Ok(false) => Response::success(""),
                Err(Issue::Publication) => {
                    resident::tray::foreground_message("chooser.missing");
                    Response::error(1, "REPORT_UNAVAILABLE_OPEN_APP_FIRST\n")
                }
                Err(issue) => {
                    resident::tray::foreground_error(issue);
                    Response::error(
                        1,
                        if issue == Issue::Browser {
                            "BROWSER_FAILED\n"
                        } else {
                            "EXECUTION_FAILED\n"
                        },
                    )
                }
            }
        }
        Err(issue) => {
            resident::tray::foreground_error(issue);
            Response::error(1, "EXECUTION_FAILED\n")
        }
    }
}

#[cfg(windows)]
fn run_short(path: Option<&Path>, mode: Mode) -> Response {
    use crate::resident::{self, Issue};
    let result = path.ok_or(Issue::Access).and_then(|root| {
        if mode == Mode::Dashboard {
            return resident::dashboard(root);
        }
        if mode.opens_after_refresh() {
            return resident::foreground(
                root,
                resident::scheduler::WindowsBackend::new(root.to_owned(), None).with_reports(),
            );
        }
        resident::short(root, mode == Mode::Report, None)
    });
    if mode.opens_after_refresh()
        && let Err(issue) = result
    {
        resident::tray::foreground_error(issue);
    }
    match result {
        Ok(()) => Response::success(""),
        Err(issue) => Response::error(
            1,
            match issue {
                Issue::Publication => "REPORT_PUBLISH_FAILED\n",
                Issue::ReportData => "REPORT_DATA_FAILED\n",
                Issue::Browser => "BROWSER_FAILED\n",
                Issue::Busy => "WRITER_BUSY\n",
                Issue::Paused => "SYNC_PAUSED\n",
                _ => "EXECUTION_FAILED\n",
            },
        ),
    }
}
#[cfg(windows)]
fn run_product_tray(path: Option<&Path>) -> Response {
    match path.map(crate::resident::launch_tray) {
        Some(Ok(())) => Response::success(""),
        _ => Response::error(1, "EXECUTION_FAILED\n"),
    }
}

fn launch_with_verify(
    args: impl IntoIterator<Item = OsString>,
    prefer_tray: bool,
    runtime: Option<Runtime<'_>>,
    verify: impl FnOnce() -> Response,
) -> Response {
    dispatch_response(args, prefer_tray, |mode| match mode {
        Mode::Verify => verify(),
        Mode::DefaultLaunch | Mode::Once | Mode::Tray => execution_response(
            runtime
                .ok_or(ExecutionError::NotImplemented)
                .and_then(|runtime| runtime.run(mode).map_err(ExecutionError::Failed)),
        ),
        _ => execution_response(Err(ExecutionError::NotImplemented)),
    })
}

#[cfg(windows)]
fn verify_response(local_app_data: Option<&Path>) -> Response {
    use crate::storage::schema::verification::{VerifyIssue, verify_read_only};

    let result = local_app_data
        .ok_or(VerifyIssue::Access)
        .and_then(verify_read_only);
    match result {
        Ok(()) => Response::success("VERIFY_OK\n"),
        Err(issue) => Response::error(
            1,
            match issue {
                VerifyIssue::NotInitialized => "VERIFY_NOT_INITIALIZED\n",
                VerifyIssue::Access => "VERIFY_ACCESS_FAILED\n",
                VerifyIssue::Busy => "VERIFY_BUSY\n",
                VerifyIssue::RecoveryRequired => "VERIFY_RECOVERY_REQUIRED\n",
                VerifyIssue::Unsupported => "VERIFY_UNSUPPORTED\n",
                VerifyIssue::Inconsistent => "VERIFY_INCONSISTENT\n",
                VerifyIssue::Failed => "VERIFY_FAILED\n",
            },
        ),
    }
}
