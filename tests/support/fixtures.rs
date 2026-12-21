use super::sandbox::{Sandbox, Snapshot};
use std::hash::{BuildHasher, RandomState};
use std::io;
use std::path::Path;

const PREVIOUS: &str = "Steam Root/logs/gameprocess_log.previous.txt";
const CURRENT: &str = "Steam Root/logs/gameprocess_log.txt";
const START: &[u8] = b"[2032-01-02 20:00:00] AppID 81000101 adding PID 4101\r\n";
const STOP: &[u8] = b"[2032-01-02 21:00:00] AppID 81000101 no longer tracking PID 4101\r\n";
const REMOVE: &[u8] = b"[2032-01-02 21:00:00] Remove 81000101 from running list\r\n";
const SPLIT: usize = 48;

#[derive(Clone, Copy, Debug)]
pub enum Scenario {
    F00,
    F00Empty,
    F01,
    F02,
    F03,
    F04,
    F05,
    F06,
    F07,
    G01,
    G01Marked,
    G01Libraries,
}

pub struct Fixture {
    pub sandbox: Sandbox,
    scenario: Scenario,
    advanced: bool,
    pub marker: Option<String>,
}

impl Fixture {
    pub fn new(scenario: Scenario) -> io::Result<Self> {
        let mut sandbox = Sandbox::new()?;
        let mut marker = None;
        match scenario {
            Scenario::F00 => {}
            Scenario::F00Empty => sandbox.write(CURRENT, b"")?,
            Scenario::F01 => {
                sandbox.write(PREVIOUS, START)?;
                sandbox.write(CURRENT, &[STOP, REMOVE].concat())?;
            }
            Scenario::F02 => sandbox.write(PREVIOUS, START)?,
            Scenario::F03 => sandbox.write(CURRENT, &[STOP, REMOVE].concat())?,
            Scenario::F04 => sandbox.write(CURRENT, &[START, &STOP[..SPLIT]].concat())?,
            Scenario::F05 => sandbox.write(CURRENT, START)?,
            Scenario::F06 => write_libraries(&mut sandbox)?,
            Scenario::F07 => {
                let token = format!("sample-{:016x}", RandomState::new().hash_one(()));
                sandbox.write(CURRENT, format!("unknown {token}\r\n").as_bytes())?;
                marker = Some(token);
            }
            Scenario::G01 => write_g01(&mut sandbox, "MARK")?,
            Scenario::G01Libraries => {
                write_g01(&mut sandbox, "MARK")?;
                write_libraries(&mut sandbox)?;
            }
            Scenario::G01Marked => {
                let token = format!("sample-{:016x}", RandomState::new().hash_one(()));
                write_g01(&mut sandbox, &token)?;
                marker = Some(token);
            }
        }
        Ok(Self {
            sandbox,
            scenario,
            advanced: false,
            marker,
        })
    }

    pub fn invalid_argument(&self) -> Option<String> {
        self.marker
            .as_ref()
            .map(|token| format!("--unknown-{token}"))
    }

    pub fn advance(&mut self) -> io::Result<()> {
        if self.advanced {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        match self.scenario {
            Scenario::F04 => self.sandbox.append(CURRENT, &STOP[SPLIT..])?,
            Scenario::F05 => {
                self.sandbox.rename(CURRENT, PREVIOUS)?;
                self.sandbox
                    .write(CURRENT, &[START, STOP, REMOVE].concat())?;
            }
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        }
        self.advanced = true;
        Ok(())
    }

    pub fn normalized_snapshot(&self) -> io::Result<Snapshot> {
        let mut files = self.sandbox.snapshot()?;
        let root = vdf_path(self.sandbox.root())?;
        for contents in files.values_mut() {
            let text = std::str::from_utf8(contents).map_err(|_| io::ErrorKind::InvalidData)?;
            let mut normalized = text.replace(&root, "<root>");
            if let Some(marker) = &self.marker {
                normalized = normalized.replace(marker, "<marker>");
            }
            *contents = normalized.into_bytes();
        }
        Ok(files)
    }

    pub fn cleanup(self) -> io::Result<()> {
        self.sandbox.cleanup()
    }
}

fn write_g01(sandbox: &mut Sandbox, marker: &str) -> io::Result<()> {
    let previous = format!(
        "[2032-01-02 20:00:00] AppID 81000101 adding PID 4101 as a tracked process \"\"X:\\Synthetic\\XXGame.exe\" --tag={marker}\"\r\n\
         [2032-01-02 20:00:00] AppID 81000101 adding PID 4102 as a tracked process\r\n\
         [2032-01-02 20:00:01] SSGL: synthetic {marker}\r\n"
    );
    let current = b"[2032-01-02 20:00:02] AppID 81000101 no longer tracking PID 4101, exit code 0\r\n\
                    [2032-01-02 21:00:00] AppID 81000101 no longer tracking PID 4102, exit code -7\r\n\
                    [2032-01-02 21:00:00] Remove 81000101 from running list\r\n";
    sandbox.write(PREVIOUS, previous.as_bytes())?;
    sandbox.write(CURRENT, current)
}

fn vdf_path(path: &Path) -> io::Result<String> {
    let text = path.to_str().ok_or(io::ErrorKind::InvalidData)?;
    Ok(text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn write_libraries(sandbox: &mut Sandbox) -> io::Result<()> {
    let mut folders = String::from("\"libraryfolders\"\r\n{\r\n");
    for (index, library) in ["Steam Root", "库 B"].iter().enumerate() {
        let path = vdf_path(&sandbox.path(library)?)?;
        folders.push_str(&format!(
            "\t\"{index}\"\r\n\t{{\r\n\t\t\"path\"\t\"{path}\"\r\n\t}}\r\n"
        ));
        sandbox.create_dir(&format!("{library}/steamapps"))?;
        let ids: &[u32] = if index == 0 {
            &[81000101]
        } else {
            &[81000101, 81000102]
        };
        for id in ids {
            let manifest = format!(
                "\"AppState\"\r\n{{\r\n\t\"appid\"\t\"{id}\"\r\n\t\"name\"\t\"XXGame\"\r\n}}\r\n"
            );
            sandbox.write(
                &format!("{library}/steamapps/appmanifest_{id}.acf"),
                manifest.as_bytes(),
            )?;
        }
    }
    folders.push_str("}\r\n");
    sandbox.write(
        "Steam Root/steamapps/libraryfolders.vdf",
        folders.as_bytes(),
    )
}
