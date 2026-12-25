use super::*;
use report::publish::{Issue, NAME, Publisher, Step};
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
struct Case {
    db: Store,
    parent: PathBuf,
    target: PathBuf,
    stage: PathBuf,
    publisher: Publisher,
    _fixture: Fixture,
}
impl Drop for Case {
    fn drop(&mut self) {
        for path in [&self.target, &self.stage] {
            if path.is_file() {
                let _ = fs::remove_file(path);
            }
        }
    }
}
impl Case {
    fn new() -> io::Result<Self> {
        let (f, mut db) = store()?;
        db.append_original(&sample(1, None)).unwrap();
        let parent = f.parent();
        let root = lifecycle::data_directory(&parent);
        Ok(Self {
            db,
            target: root.join(NAME),
            stage: root.join("Dashboard.html.tmp"),
            parent,
            publisher: Publisher::default(),
            _fixture: f,
        })
    }
    fn submit(&mut self, force: bool) -> Result<PathBuf, Issue> {
        self.publisher
            .publish(&self.parent, req(&Calendar::default()), force)
    }
    fn old(&mut self) -> Vec<u8> {
        let path = self.submit(true).unwrap();
        fs::read(path).unwrap()
    }
    fn advance(&mut self) {
        revision(&mut self.db, 1, 1, 0, RevisionChange::SetExcluded(true));
    }
    fn contents(&self) -> Vec<u8> {
        fs::read(&self.target).unwrap()
    }
}
#[test]
fn m7h_01_complete_only() -> io::Result<()> {
    let mut c = Case::new()?;
    let prior = c.old();
    let mut reader = File::open(&c.target)?;
    c.advance();
    c.submit(true).unwrap();
    let mut bytes = vec![];
    reader.read_to_end(&mut bytes)?;
    assert_eq!(bytes, prior);
    let next = c.contents();
    assert_ne!(prior, next);
    assert!(!c.stage.exists());
    assert_eq!(next, report::render::html(&freeze(&mut c.db)).as_bytes());
    Ok(())
}
#[test]
fn m7h_02_interruption() -> io::Result<()> {
    if let Some(parent) = std::env::var_os("ATLAS_TEST_INTERRUPT") {
        let parent = PathBuf::from(parent);
        assert!(
            parent
                .canonicalize()?
                .starts_with(std::env::temp_dir().canonicalize()?)
        );
        let phase = std::env::var("ATLAS_TEST_STAGE").unwrap();
        let _ = Publisher::default().run(&parent, req(&Calendar::default()), true, |s| {
            if format!("{s:?}") == phase {
                std::process::exit(72)
            }
            Ok(())
        });
        panic!("checkpoint missed");
    }
    for stage in [
        Step::Writing,
        Step::BeforeFlush,
        Step::Flushed,
        Step::BeforeRename,
        Step::Published,
    ] {
        let mut c = Case::new()?;
        let prior = c.old();
        c.advance();
        let before = image(&mut c.db);
        let status = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "report_cases::publication::m7h_02_interruption"])
            .env("ATLAS_TEST_INTERRUPT", &c.parent)
            .env("ATLAS_TEST_STAGE", format!("{stage:?}"))
            .output()?
            .status;
        assert_eq!(status.code(), Some(72));
        let expected = report::render::html(&freeze(&mut c.db)).into_bytes();
        assert_eq!(
            c.contents(),
            if stage == Step::Published {
                expected.clone()
            } else {
                prior
            }
        );
        c.submit(true).unwrap();
        assert_eq!(c.contents(), expected);
        assert!(!c.stage.exists());
        assert!(image(&mut c.db) == before);
    }
    Ok(())
}
#[test]
fn m7h_03_locked() -> io::Result<()> {
    let mut c = Case::new()?;
    let prior = c.old();
    c.advance();
    let before = image(&mut c.db);
    let lock = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&c.target)?;
    assert!(c.submit(true).is_err());
    assert_eq!(c.contents(), prior);
    drop(lock);
    c.submit(true).unwrap();
    assert_ne!(prior, c.contents());
    assert!(image(&mut c.db) == before);
    Ok(())
}
#[test]
fn m7h_04_faults() -> io::Result<()> {
    for existing in [true, false] {
        let mut c = Case::new()?;
        let prior = existing.then(|| c.old());
        c.advance();
        for stage in [
            Step::Writing,
            Step::BeforeFlush,
            Step::Flushed,
            Step::BeforeRename,
        ] {
            let result = c
                .publisher
                .run(&c.parent, req(&Calendar::default()), true, |s| {
                    if stage != s {
                        return Ok(());
                    }
                    Err(match stage {
                        Step::Writing => io::Error::new(io::ErrorKind::WriteZero, "short").into(),
                        Step::BeforeFlush => io::Error::from_raw_os_error(112).into(),
                        Step::Flushed => Issue::Io,
                        _ => Issue::Cancelled,
                    })
                });
            assert!(result.is_err());
            assert!(!c.stage.exists());
            assert_eq!(fs::read(&c.target).ok(), prior);
        }
        c.submit(true).unwrap();
    }
    Ok(())
}
#[test]
fn m7h_05_late_work() -> io::Result<()> {
    let mut c = Case::new()?;
    let prior = c.old();
    assert_eq!(
        c.publisher
            .run(&c.parent, req(&Calendar::default()), true, |s| {
                if s == Step::BeforeRename {
                    revision(&mut c.db, 1, 1, 0, RevisionChange::SetExcluded(true));
                }
                Ok(())
            })
            .err(),
        Some(Issue::Stale)
    );
    assert_eq!(prior, c.contents());
    let calendar = Calendar::default();
    let mut next = req(&calendar);
    next.cutoff += 60_000_000;
    c.publisher.publish(&c.parent, next, false).unwrap();
    let last = c.contents();
    assert_eq!(c.submit(false).err(), Some(Issue::Stale));
    assert_eq!(last, c.contents());
    Ok(())
}
#[test]
fn m7h_06_reuse() -> io::Result<()> {
    let mut c = Case::new()?;
    let old = c.old();
    let cal = Calendar::default();
    for i in 1..=25 {
        let mut next = req(&cal);
        next.cutoff += i * 1_000_000;
        next.generated += i * 1_000_000;
        c.publisher
            .run(&c.parent, next, false, |_| panic!("unexpected replacement"))
            .unwrap();
    }
    assert_eq!(old, c.contents());
    let mut published = false;
    c.publisher
        .run(&c.parent, req(&cal), true, |s| {
            published |= s == Step::Published;
            Ok(())
        })
        .unwrap();
    assert!(published);
    fs::write(&c.target, &old[..70])?;
    c.submit(false).unwrap();
    assert_eq!(old, c.contents());
    fs::remove_file(&c.target)?;
    c.submit(false).unwrap();
    assert_eq!(old, c.contents());
    let e = sync(&c.db);
    c.publisher
        .publish(
            &c.parent,
            Request {
                sync: Some(&e),
                ..req(&cal)
            },
            false,
        )
        .unwrap();
    assert_ne!(old, c.contents());
    Ok(())
}
#[test]
fn m7h_07_foreign_objects() -> io::Result<()> {
    let mut c = Case::new()?;
    let prior = c.old();
    fs::write(&c.stage, b"other")?;
    assert!(c.submit(true).is_err());
    assert_eq!(fs::read(&c.stage)?, b"other");
    fs::remove_file(&c.stage)?;
    fs::create_dir(&c.stage)?;
    let fail = c.submit(true).is_err();
    fs::remove_dir(&c.stage)?;
    assert!(fail);
    let link = std::process::Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/J", "Dashboard.html.tmp", ".."])
        .current_dir(c.target.parent().unwrap())
        .output()?;
    assert!(link.status.success());
    let fail = c.submit(true).is_err();
    fs::remove_dir(&c.stage)?;
    assert!(fail);
    fs::hard_link(&c.target, &c.stage)?;
    assert!(c.submit(true).is_err());
    fs::remove_file(&c.stage)?;
    let copy = c.parent.join("copy.html");
    fs::copy(&c.target, &copy)?;
    c.advance();
    c.submit(true).unwrap();
    assert_eq!(fs::read(&copy)?, prior);
    fs::remove_file(copy)?;
    let held = c.parent.join("held.html");
    let result = c
        .publisher
        .run(&c.parent, req(&Calendar::default()), true, |s| {
            if s == Step::BeforeRename {
                fs::rename(&c.target, &held)?;
                fs::write(&c.target, b"other")?;
            }
            Ok(())
        });
    assert!(result.is_err());
    assert_eq!(c.contents(), b"other");
    fs::remove_file(held)?;
    fs::write(&c.target, b"unrelated")?;
    assert!(c.submit(true).is_err());
    assert_eq!(c.contents(), b"unrelated");
    Ok(())
}
#[test]
fn m7h_08_rebuild() -> io::Result<()> {
    let mut c = Case::new()?;
    let missing = c.parent.join("absent");
    assert_eq!(
        c.publisher
            .publish(&missing, req(&Calendar::default()), true)
            .err(),
        Some(Issue::Data)
    );
    assert!(!missing.exists());
    let old = c.old();
    c.advance();
    let before = image(&mut c.db);
    fs::write(&c.stage, b"other")?;
    assert_eq!(c.submit(true).err(), Some(Issue::Unsafe));
    assert_eq!(old, c.contents());
    fs::remove_file(&c.stage)?;
    c.submit(false).unwrap();
    assert!(image(&mut c.db) == before);
    assert_eq!(c.db.current_session(id(1)).unwrap().0, 1);
    let prior = c.contents();
    use rusqlite::hooks::{AuthContext, Authorization};
    let db = c.db.test_connection();
    db.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)
        .unwrap();
    db.execute_batch("PRAGMA user_version=3").unwrap();
    assert_eq!(c.submit(true).err(), Some(Issue::Data));
    assert_eq!(prior, c.contents());
    Ok(())
}
