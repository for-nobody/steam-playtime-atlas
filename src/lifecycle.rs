use crate::{ExecutionError, Mode, Response, dispatch};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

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
        if mode.opens_offline_report() {
            self.host.open_snapshot()?;
        }
        if mode == Mode::Tray {
            self.host.ready()?;
            self.host.wait_for_stop()?;
        }
        Ok(())
    }
}

/// M1 has no production backend. Version and argument errors bypass startup entirely.
pub fn launch(
    args: impl IntoIterator<Item = OsString>,
    prefer_tray: bool,
    runtime: Option<Runtime<'_>>,
) -> Response {
    dispatch(args, prefer_tray, |mode| {
        if !matches!(mode, Mode::DefaultLaunch | Mode::Once | Mode::Tray) {
            return Err(ExecutionError::NotImplemented);
        }
        let runtime = runtime.ok_or(ExecutionError::NotImplemented)?;
        runtime.run(mode).map_err(ExecutionError::Failed)
    })
}
