use crate::lifecycle;
use crate::sandbox::{Sandbox, plain_metadata};
use crate::schema::Store;
use std::fs;
use std::io;
use std::path::PathBuf;

pub struct Fixture(pub Sandbox);

impl Fixture {
    pub fn new() -> io::Result<Self> {
        Ok(Self(Sandbox::new()?))
    }

    pub fn parent(&self) -> PathBuf {
        self.0
            .path("LocalAppData")
            .expect("synthetic storage parent")
    }

    pub fn initial(&self) -> Store {
        Store::initialize(&self.parent()).expect("encrypted store initialization")
    }

    fn clean(&self) -> io::Result<()> {
        let root = lifecycle::data_directory(&self.parent());
        match plain_metadata(&root) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Ok(metadata) if metadata.is_dir() => {}
            _ => return Err(io::Error::other("unexpected storage fixture directory")),
        }
        self.0.check_sentinel()?;
        let mut files = Vec::new();
        for entry in fs::read_dir(&root)? {
            let entry = entry?;
            let meta = plain_metadata(&entry.path())?;
            if !meta.is_file()
                || !matches!(
                    entry.file_name().to_str(),
                    Some("playtime.db" | "playtime.key" | "playtime.db-journal")
                )
                || (entry.file_name() == "playtime.db-journal" && meta.len() != 0)
            {
                return Err(io::Error::other("unexpected storage fixture residue"));
            }
            files.push(entry.path());
        }
        for path in files {
            fs::remove_file(path)?;
        }
        fs::remove_dir(root)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let cleaned = self.clean();
        if !std::thread::panicking() {
            cleaned.expect("storage fixture cleanup");
        }
    }
}
