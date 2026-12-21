#[path = "fixtures.rs"]
pub mod fixtures;
#[path = "sandbox.rs"]
pub mod sandbox;

use fixtures::{Fixture, Scenario};
use sandbox::{check_directory, plain_metadata};
use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::path::Path;
use steam_playtime_atlas::lifecycle::{Host, RunPaths, Runtime, data_directory};

pub const DATA: &str = "LocalAppData/SteamPlaytimeAtlas";

pub fn prepared(scenario: Scenario) -> io::Result<Fixture> {
    let mut fixture = Fixture::new(scenario)?;
    fixture.sandbox.create_dir(DATA)?;
    Ok(fixture)
}

pub fn paths(root: &Path) -> RunPaths {
    RunPaths {
        source: root.join("Steam Root"),
        work: root.join("work"),
        data: data_directory(&root.join("LocalAppData")),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    None,
    Startup,
    Work,
}

// The trusted root belongs to the driver. Validate injected paths independently
// before opening a single file, even on a deliberately malformed launch.
struct Probe<'a, S> {
    root: &'a Path,
    fault: Fault,
    record: &'a dyn Fn(&'static str),
    stop: S,
    input: Option<File>,
}

pub fn runtime<'a>(
    root: &'a Path,
    paths: RunPaths,
    fault: Fault,
    record: &'a dyn Fn(&'static str),
    stop: impl Fn() -> io::Result<()> + 'a,
) -> Runtime<'a> {
    Runtime {
        paths,
        host: Box::new(Probe {
            root,
            fault,
            record,
            stop,
            input: None,
        }),
    }
}

impl<S: Fn() -> io::Result<()>> Host for Probe<'_, S> {
    fn initialize(&mut self, paths: &RunPaths) -> io::Result<()> {
        (self.record)("INIT");
        if paths.source != self.root.join("Steam Root")
            || paths.work != self.root.join("work")
            || paths.data != self.root.join(DATA)
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let logs = paths.source.join("logs");
        for dir in [&logs, &paths.work, &paths.data] {
            check_directory(dir)?;
        }
        let current = logs.join("gameprocess_log.txt");
        if !plain_metadata(&current)?.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1); // FILE_SHARE_READ only until this launch releases its handle.
        }
        self.input = Some(options.open(current)?);
        (self.record)("ACQUIRE");
        if self.fault == Fault::Startup {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(())
    }

    fn refresh(&mut self) -> io::Result<()> {
        (self.record)("WORK");
        let mut bytes = Vec::new();
        self.input
            .as_mut()
            .expect("missing acquisition")
            .read_to_end(&mut bytes)?;
        if self.fault == Fault::Work {
            // Exercise redaction with an actual synthetic input and its private path.
            return Err(io::Error::other(format!(
                "{} --private {}",
                self.root.display(),
                String::from_utf8_lossy(&bytes)
            )));
        }
        Ok(())
    }

    fn open_snapshot(&mut self) -> io::Result<()> {
        (self.record)("OPEN");
        Ok(())
    }

    fn ready(&mut self) -> io::Result<()> {
        (self.record)("READY");
        Ok(())
    }

    fn wait_for_stop(&mut self) -> io::Result<()> {
        (self.record)("WAIT");
        (self.stop)()?;
        (self.record)("STOP");
        Ok(())
    }
}

impl<S> Drop for Probe<'_, S> {
    fn drop(&mut self) {
        if let Some(file) = self.input.take() {
            drop(file);
            (self.record)("RELEASE");
        }
    }
}
