#![cfg(windows)]

#[path = "support/fixtures.rs"]
pub mod fixtures;
#[path = "support/sandbox.rs"]
pub mod sandbox;

use fixtures::{Fixture, Scenario};
use std::cell::Cell;
use std::ffi::{OsStr, c_void};
use std::fs;
use std::io::{self, Read};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use steam_playtime_atlas::collection::local_path::{LocalDirectory, PathIssue};
use steam_playtime_atlas::collection::steam_discovery::{
    CandidateFailure, CandidateSource as Source, DiscoveryIssue as Issue, LogPresence,
    RegistryView, discover_steam, inspect_client, read_registry_path, select_candidate,
};

#[test]
fn explicit_candidate_never_queries_a_fallback() {
    let checked = Cell::new(0);
    let path = Path::new("provided");
    for valid in [true, false] {
        let result = select_candidate(
            Some(path),
            |_| panic!("explicit selection queried fallback"),
            |seen| {
                checked.set(checked.get() + 1);
                assert!(seen == path);
                if valid {
                    Ok(())
                } else {
                    Err(Issue::Path(PathIssue::InvalidPath))
                }
            },
        );
        if valid {
            let found = result.expect("valid explicit path rejected");
            assert_eq!(found.source, Source::Explicit);
            assert!(found.prior_failures.is_empty());
        } else {
            assert_eq!(
                result.unwrap_err(),
                [CandidateFailure {
                    source: Source::Explicit,
                    issue: Issue::Path(PathIssue::InvalidPath)
                }]
            );
        }
    }
    assert_eq!(checked.get(), 2);
}

#[test]
fn fallback_queries_are_ordered_and_stop_at_first_valid_result() {
    let order = [
        Source::UserRegistry,
        Source::InstallRegistry32,
        Source::InstallRegistry64,
        Source::ProgramFiles32,
        Source::ProgramFiles64,
    ];
    let failures = [
        Issue::NoCandidate,
        Issue::RegistryDenied,
        Issue::RegistryValueUnsupported,
        Issue::Path(PathIssue::Missing),
        Issue::UnrecognizedLayout,
    ];
    for accepted in 0..=order.len() {
        let mut calls = Vec::new();
        let mut checked = 0;
        let result = select_candidate(
            None,
            |source| {
                let index = calls.len();
                calls.push(source);
                if index == accepted {
                    return Ok(PathBuf::from("accepted"));
                }
                let expected = failures[index];
                if matches!(expected, Issue::Path(_) | Issue::UnrecognizedLayout) {
                    return Ok(PathBuf::from(index.to_string()));
                }
                Err(expected)
            },
            |path| {
                checked += 1;
                if path == Path::new("accepted") {
                    return Ok(());
                }
                let index = path.to_str().unwrap().parse::<usize>().unwrap();
                Err(failures[index])
            },
        );
        let prior = if accepted < order.len() {
            let found = result.expect("fallback not selected");
            assert_eq!(found.source, order[accepted]);
            assert_eq!(calls, order[..=accepted]);
            assert_eq!(checked, 1 + accepted.saturating_sub(3));
            found.prior_failures
        } else {
            assert_eq!(calls, order);
            assert_eq!(checked, 2);
            result.unwrap_err()
        };
        assert_eq!(prior.len(), accepted);
        for (index, failure) in prior.into_iter().enumerate() {
            assert_eq!(
                (failure.source, failure.issue),
                (order[index], failures[index])
            );
        }
    }
}

#[test]
fn native_registry_reads_only_the_owned_test_key() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F01)?;
    let root = fixture.sandbox.path("Steam Root")?;
    let occupied = "Steam Root/ordinary";
    fixture.sandbox.write(occupied, b"ordinary")?;
    let ordinary = fixture.sandbox.path(occupied)?;
    let registry = TestKey::new()?;
    registry.set_path(&root)?;
    let discover = || {
        select_candidate(
            None,
            |source| {
                assert_eq!(source, Source::UserRegistry);
                read_registry_path(RegistryView::CurrentUser, &registry.name, "SteamPath")
            },
            inspect_client,
        )
    };
    let found = discover().expect("controlled registry path not found");
    assert_eq!(found.source, Source::UserRegistry);
    assert_eq!(
        found.value.coverage,
        LogPresence {
            previous: Ok(()),
            current: Ok(())
        }
    );
    drop(found);
    registry.set_path(&ordinary)?;
    let result = read_registry_path(RegistryView::CurrentUser, &registry.name, "SteamPath");
    let decoded = result.expect("native ordinary path not read");
    assert!(matches!(
        inspect_client(&decoded),
        Err(Issue::Path(PathIssue::NotDirectory))
    ));
    registry.set(4, &[1, 0])?;
    assert!(matches!(
        read_registry_path(RegistryView::CurrentUser, &registry.name, "SteamPath"),
        Err(Issue::RegistryValueUnsupported)
    ));
    registry.set(1, &[68, 58, 92, 0, 88, 0])?;
    assert!(matches!(
        read_registry_path(RegistryView::CurrentUser, &registry.name, "SteamPath"),
        Err(Issue::RegistryValueUnsupported)
    ));
    let name = registry.name.clone();
    registry.cleanup()?;
    assert!(matches!(
        read_registry_path(RegistryView::CurrentUser, &name, "SteamPath"),
        Err(Issue::NoCandidate)
    ));
    fixture.sandbox.check_sentinel()?;
    fixture.cleanup()
}

#[test]
fn recognizable_layout_survives_missing_logs_and_ignores_library_only_roots() -> io::Result<()> {
    for (scenario, executable, expected) in [
        (
            Scenario::F00,
            true,
            LogPresence {
                previous: Err(PathIssue::Missing),
                current: Err(PathIssue::Missing),
            },
        ),
        (
            Scenario::F00Empty,
            false,
            LogPresence {
                previous: Err(PathIssue::Missing),
                current: Ok(()),
            },
        ),
        (
            Scenario::F01,
            false,
            LogPresence {
                previous: Ok(()),
                current: Ok(()),
            },
        ),
        (
            Scenario::F06,
            true,
            LogPresence {
                previous: Err(PathIssue::Missing),
                current: Err(PathIssue::Missing),
            },
        ),
    ] {
        let mut fixture = Fixture::new(scenario)?;
        if executable {
            fixture
                .sandbox
                .write("Steam Root/steam.exe", b"synthetic layout evidence")?;
        }
        let before = fixture.sandbox.snapshot()?;
        let source_root = fixture.sandbox.path("Steam Root")?;
        let client = inspect_client(&source_root).expect("fixture layout not recognized");
        assert_eq!(client.coverage, expected);
        drop(client);
        for path in ["库 B", "work"] {
            assert!(matches!(
                inspect_client(&fixture.sandbox.path(path)?),
                Err(Issue::UnrecognizedLayout)
            ));
        }
        assert!(matches!(
            inspect_client(&source_root.join("missing")),
            Err(Issue::Path(PathIssue::Missing))
        ));
        assert!(
            fixture.sandbox.snapshot()? == before,
            "source snapshot changed"
        );
        fixture.sandbox.check_sentinel()?;
        fixture.cleanup()?;
    }
    Ok(())
}

#[test]
fn path_rejections_have_no_fallback_or_path_diagnostics() {
    for input in [
        r"\\synthetic.invalid\share\marker",
        r"\\?\UNC\synthetic.invalid\share",
        r"\\.\C:\folder",
        r"C:folder",
        r"C:\folder\..\other",
        "relative",
        "C:\\nul\0here",
    ] {
        assert!(matches!(
            LocalDirectory::open(Path::new(input)),
            Err(PathIssue::InvalidPath)
        ));
        let result = discover_steam(Some(Path::new(input))).unwrap_err();
        assert_eq!(
            result,
            [CandidateFailure {
                source: Source::Explicit,
                issue: Issue::Path(PathIssue::InvalidPath)
            }]
        );
        assert!(!format!("{result:?}").contains(input));
    }
}

#[test]
fn junctions_are_rejected_and_renamed_handles_stay_local() -> io::Result<()> {
    let mut fixture = Fixture::new(Scenario::F00)?;
    fixture
        .sandbox
        .write("Steam Root/steam.exe", b"synthetic layout evidence")?;
    fixture.sandbox.write("work/synthetic", b"local input")?;
    let root = fixture.sandbox.root();
    let work = fixture.sandbox.path("work")?;
    let pinned = LocalDirectory::open(&work).expect("work folder not accessible");
    let parked = root.join("parked");
    fs::rename(&work, &parked)?;
    let replacement = Junction::create(root, "work", "..");
    let root_issue = LocalDirectory::open(&work).err();
    let nested_issue = LocalDirectory::open(&work.join("missing")).err();
    let relative_issue = pinned.open_file(OsStr::new("sentinel")).err();
    let original = (|| {
        let mut file = pinned
            .open_file(OsStr::new("synthetic"))
            .map_err(|_| io::Error::other("original local file missing"))?;
        let mut data = Vec::new();
        file.read_to_end(&mut data)?;
        Ok::<_, io::Error>(data)
    })();
    drop(pinned);
    let replacement_removed = replacement.and_then(Junction::cleanup);
    fs::rename(parked, &work)?;
    replacement_removed?;
    assert_eq!(root_issue, Some(PathIssue::ReparsePoint));
    assert_eq!(nested_issue, Some(PathIssue::ReparsePoint));
    assert_eq!(relative_issue, Some(PathIssue::Missing));
    assert!(original? == b"local input");

    let logs = fixture.sandbox.path("Steam Root/logs")?;
    let redirected = Junction::create(&logs, "gameprocess_log.txt", r"..\..\..")?;
    let client =
        inspect_client(&fixture.sandbox.path("Steam Root")?).expect("client signature missing");
    assert_eq!(client.coverage.current, Err(PathIssue::ReparsePoint));
    let guarded = client.root.open_directory(OsStr::new("logs")).unwrap();
    assert!(matches!(
        guarded.open_file(OsStr::new("gameprocess_log.txt")),
        Err(PathIssue::ReparsePoint)
    ));
    drop((guarded, client));
    redirected.cleanup()?;
    fixture.sandbox.check_sentinel()?;
    fixture.cleanup()
}

#[test]
fn repeated_discovery_drops_handles_and_redacts_source_paths() -> io::Result<()> {
    let fixture = Fixture::new(Scenario::F07)?;
    let path = fixture.sandbox.path("Steam Root")?;
    let marker = fixture.marker.as_deref().expect("missing privacy control");
    let before = fixture.sandbox.snapshot()?;
    for _ in 0..3 {
        let found = discover_steam(Some(&path)).expect("fixture source missing");
        let debug = format!("{found:?}");
        assert!(
            !debug.contains(marker) && !debug.contains(&*path.to_string_lossy()),
            "discovery leaked source data"
        );
    }
    assert!(
        fixture.sandbox.snapshot()? == before,
        "source snapshot changed"
    );
    fixture.sandbox.check_sentinel()?;
    fixture.cleanup()
}

struct Junction(PathBuf);

impl Junction {
    fn create(parent: &Path, name: &str, target: &str) -> io::Result<Self> {
        let result = Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J", name, target])
            .current_dir(parent)
            .output()?;
        if !result.status.success() {
            return Err(io::Error::other("controlled junction creation failed"));
        }
        Ok(Self(parent.join(name)))
    }

    fn cleanup(mut self) -> io::Result<()> {
        fs::remove_dir(&self.0)?;
        self.0.clear();
        Ok(())
    }
}

impl Drop for Junction {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_dir(&self.0);
        }
    }
}

const HKCU: isize = 0x8000_0001_u32 as i32 as isize;

struct TestKey {
    name: String,
    handle: Option<isize>,
}

impl TestKey {
    fn new() -> io::Result<Self> {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let name = format!(r"Software\AtlasTest-{}-{nonce}", std::process::id());
        let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
        let mut key = 0;
        let mut disposition = 0;
        // SAFETY: local HKCU, NUL-terminated name, and writable outputs.
        let status = unsafe {
            RegCreateKeyExW(
                HKCU,
                wide.as_ptr(),
                0,
                std::ptr::null(),
                0,
                2,
                std::ptr::null(),
                &mut key,
                &mut disposition,
            )
        };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        if disposition != 1 {
            // SAFETY: the opened key is ours to close, but not to modify.
            unsafe { RegCloseKey(key) };
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        Ok(Self {
            name,
            handle: Some(key),
        })
    }

    fn set_path(&self, path: &Path) -> io::Result<()> {
        let data: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        self.set(1, &data)
    }

    fn set(&self, kind: u32, data: &[u16]) -> io::Result<()> {
        let name: Vec<_> = "SteamPath".encode_utf16().chain([0]).collect();
        // SAFETY: this is our live exclusive test key and data is valid for the provided byte count.
        let status = unsafe {
            RegSetValueExW(
                self.handle.unwrap(),
                name.as_ptr(),
                0,
                kind,
                data.as_ptr().cast(),
                size_of_val(data) as u32,
            )
        };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        Ok(())
    }

    fn remove(&mut self) -> io::Result<()> {
        let Some(handle) = self.handle.take() else {
            return Ok(());
        };
        let name: Vec<_> = self.name.encode_utf16().chain([0]).collect();
        // SAFETY: close the owned handle then remove only this newly created test key.
        let status = unsafe { RegCloseKey(handle) };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        let status = unsafe { RegDeleteKeyW(HKCU, name.as_ptr()) };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        Ok(())
    }

    fn cleanup(mut self) -> io::Result<()> {
        self.remove()
    }
}

impl Drop for TestKey {
    fn drop(&mut self) {
        let _ = self.remove();
    }
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegCreateKeyExW(
        root: isize,
        subkey: *const u16,
        reserved: u32,
        class: *const u16,
        options: u32,
        access: u32,
        security: *const c_void,
        result: *mut isize,
        disposition: *mut u32,
    ) -> i32;
    fn RegSetValueExW(
        key: isize,
        name: *const u16,
        reserved: u32,
        kind: u32,
        bytes: *const c_void,
        length: u32,
    ) -> i32;
    fn RegCloseKey(key: isize) -> i32;
    fn RegDeleteKeyW(root: isize, subkey: *const u16) -> i32;
}
