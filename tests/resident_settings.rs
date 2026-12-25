#![cfg(windows)]
#![allow(
    dead_code,
    reason = "Settings tests call the typed internal store and registry adapters"
)]

#[path = "../src/collection/mod.rs"]
pub mod collection;
#[path = "../src/recovery/mod.rs"]
mod recovery;
#[path = "../src/report/mod.rs"]
mod report;
#[path = "../src/resident.rs"]
mod resident;
#[path = "../src/storage/mod.rs"]
mod storage;
#[path = "../src/timing/mod.rs"]
mod timing;
pub use steam_playtime_atlas::lifecycle;
pub(crate) use storage::schema;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "support/storage.rs"]
mod vault;

use resident::settings::{self, LaunchPreference, Registration, RegistrationStore, Registry};
use resident::{Action, Issue};
use schema::{Store, StoreIssue};
use std::ffi::c_void;
use std::io;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU64, Ordering};

const USER: isize = 0x8000_0001_u32 as i32 as isize;
static NEXT: AtomicU64 = AtomicU64::new(0);

struct TestKey(String);

impl TestKey {
    fn new() -> Self {
        let name = format!(
            "Software\\SteamPlaytimeAtlasTests-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let mut handle = 0;
        let mut disposition = 0;
        let status = unsafe {
            RegCreateKeyExW(
                USER,
                wide(&name).as_ptr(),
                0,
                null_mut(),
                1,
                0x3,
                null_mut(),
                &mut handle,
                &mut disposition,
            )
        };
        assert_eq!(status, 0);
        unsafe { RegCloseKey(handle) };
        assert_eq!(disposition, 1, "test key is already present");
        Self(name)
    }
}

impl Drop for TestKey {
    fn drop(&mut self) {
        let status = unsafe { RegDeleteKeyW(USER, wide(&self.0).as_ptr()) };
        if !std::thread::panicking() {
            assert_eq!(status, 0);
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[test]
fn independent_preferences_round_trip_without_advancing_business_version() -> io::Result<()> {
    let mut fixture = vault::Fixture::new()?;
    fixture
        .0
        .write("work/XXGame 合成程序.exe", b"synthetic file")?;
    let program = fixture.0.path("work/XXGame 合成程序.exe")?;
    let key = TestKey::new();
    let registry = Registry::isolated(&key.0, &program).unwrap();
    let quoted = settings::command(&program).unwrap();
    let command = String::from_utf16(&quoted[..quoted.len() - 1]).unwrap();
    assert!(command.starts_with('"') && command.ends_with("\" --tray"));
    assert_eq!(command.matches('"').count(), 2);
    assert_eq!(
        settings::preference(&fixture.parent()),
        Ok(LaunchPreference::App)
    );
    assert!(!lifecycle::data_directory(&fixture.parent()).exists());
    drop(fixture.initial());
    for (prefer_tray, autostart) in [(false, false), (true, false), (false, true), (true, true)] {
        settings::update(
            &fixture.parent(),
            &registry,
            Action::PreferTray(prefer_tray),
        )
        .unwrap();
        settings::update(
            &fixture.parent(),
            &registry,
            Action::LaunchAtLogin(autostart),
        )
        .unwrap();
        let actual = settings::read(&fixture.parent(), &registry).unwrap();
        assert_eq!(
            (
                actual.prefer_tray,
                actual.launch_at_login,
                actual.registration_matches
            ),
            (prefer_tray, autostart, autostart)
        );
        assert_eq!(
            settings::preference(&fixture.parent()).unwrap(),
            if prefer_tray {
                LaunchPreference::Tray
            } else {
                LaunchPreference::App
            }
        );
        assert_eq!(
            Store::open_read_only(&fixture.parent())
                .unwrap()
                .state()
                .unwrap()
                .data_version,
            0
        );
    }
    settings::update(&fixture.parent(), &registry, Action::LaunchAtLogin(false)).unwrap();
    assert_eq!(registry.state(), Ok(Registration::Missing));
    Ok(())
}

#[test]
fn missing_pair_and_typed_write_guards_preserve_existing_files() -> io::Result<()> {
    let fixture = vault::Fixture::new()?;
    let parent = fixture.parent();
    let mut store = fixture.initial();
    assert_eq!(store.resident_preferences().unwrap(), (false, false));
    for statement in [
        "UPDATE settings SET singleton=2",
        "INSERT INTO settings VALUES (1,1,1)",
        "DELETE FROM settings",
        "REPLACE INTO settings VALUES (1,1,1)",
        "UPDATE revisions SET operation=1",
    ] {
        assert!(store.test_connection().execute_batch(statement).is_err());
    }
    drop(store);
    let mut read = Store::open_read_only(&parent).unwrap();
    assert_eq!(
        read.set_resident_preferences((false, false), (true, false)),
        Err(StoreIssue::ReadOnly)
    );
    drop(read);
    let data = lifecycle::data_directory(&parent);
    let original = data.join("playtime.key");
    let moved = data.join("test-key-hold");
    std::fs::rename(&original, &moved)?;
    let observed = settings::preference(&parent);
    std::fs::rename(&moved, &original)?;
    assert!(observed.is_err());
    assert_eq!(settings::preference(&parent), Ok(LaunchPreference::App));
    Ok(())
}

#[test]
fn launch_preference_preserves_legacy_front_and_background_without_migration() -> io::Result<()> {
    use LaunchPreference::{App, Ask, Tray};
    assert_eq!(LaunchPreference::try_from(2), Ok(Ask));
    assert_eq!(
        LaunchPreference::try_from(3),
        Err(StoreIssue::InvalidMetadata)
    );
    for (legacy, expected) in [(false, App), (true, Tray)] {
        let fixture = vault::Fixture::new()?;
        let parent = fixture.parent();
        let mut old = Store::test_initialize_v1(&parent).unwrap();
        old.set_resident_preferences((false, false), (legacy, !legacy))
            .unwrap();
        drop(old);
        let before = fixture.0.snapshot()?;
        assert_eq!(settings::preference(&parent), Ok(expected));
        let mut db = Store::open_read_only(&parent).unwrap();
        assert_eq!(db.resident_preferences().unwrap(), (legacy, !legacy));
        assert_eq!(
            db.test_connection()
                .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
        drop(db);
        assert!(before == fixture.0.snapshot()?);
    }
    Ok(())
}

struct Fake(Registration);

#[test]
fn m11f_migration_preserves_v1_and_v2_settings_and_interruptions() -> io::Result<()> {
    use schema::preferences::Appearance;
    use schema::verification::verify_read_only;
    for version in [1, 2] {
        for tray in [true, false] {
            let fixture = vault::Fixture::new()?;
            let parent = fixture.parent();
            let mut store = if version == 1 {
                Store::test_initialize_v1(&parent)
            } else {
                Store::test_legacy(&parent, schema::create_v2)
            }
            .unwrap();
            store
                .set_resident_preferences((false, false), (tray, true))
                .unwrap();
            if version == 2 {
                store.language(4).unwrap();
                store
                    .appearance(
                        20,
                        85,
                        Some(Some(&[0, 0, 0, 1, 0, 0, 0, 1, 240, 87, 15, 255])),
                        None,
                    )
                    .unwrap();
            }
            let display = store.display().unwrap();
            let (original, hint) = store.interface().unwrap();
            let image = store.wallpaper().unwrap();
            let state = store.state().unwrap();
            drop(store);
            assert!(!hint);
            let before = fixture.0.snapshot()?;
            for stage in 0..=3 {
                if stage > 0 {
                    assert_eq!(
                        Store::test_migration(&parent, stage),
                        Err(StoreIssue::Cancelled)
                    );
                }
                verify_read_only(&parent).unwrap();
                let mut ro = Store::open_read_only(&parent).unwrap();
                assert_eq!(
                    ro.test_connection()
                        .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                        .unwrap(),
                    version
                );
                assert_eq!(ro.launch_mode().unwrap(), u8::from(tray));
                assert_eq!(ro.display().unwrap(), display);
                assert_eq!(ro.wallpaper().unwrap(), image);
                assert!(state == ro.state().unwrap());
                assert_eq!(ro.set_launch_mode(2), Err(StoreIssue::ReadOnly));
                drop(ro);
                if stage == 0 {
                    assert!(before == fixture.0.snapshot()?);
                }
            }
            let mut db = Store::open_write(&parent).unwrap();
            assert_eq!(db.launch_mode().unwrap(), u8::from(tray));
            assert_eq!(db.resident_preferences().unwrap(), (tray, true));
            assert_eq!(db.display().unwrap(), display);
            assert_eq!(db.wallpaper().unwrap(), image);
            assert_eq!(db.interface().unwrap(), (original, false));
            let next = Appearance {
                theme: 2,
                accent: 0x008675,
                glow: 65,
                shield: 1,
                motion: false,
                parallax: false,
            };
            db.appearance(11, 67, None, Some(next)).unwrap();
            db.dismiss_record_hint().unwrap();
            db.set_launch_mode(2).unwrap();
            drop(db);
            assert_eq!(settings::preference(&parent), Ok(LaunchPreference::Ask));
            let mut db = Store::open_write(&parent).unwrap();
            assert_eq!(db.resident_preferences().unwrap(), (false, true));
            assert_eq!(db.interface().unwrap(), (next, true));
            assert_eq!(db.set_launch_mode(3), Err(StoreIssue::InvalidInput));
            assert_eq!(
                db.appearance(12, 72, Some(None), Some(Appearance { glow: 101, ..next })),
                Err(StoreIssue::InvalidInput)
            );
            assert_eq!(db.wallpaper().unwrap(), image);
            assert_eq!(db.display().unwrap().opacity, 67);
            assert_eq!(db.display().unwrap().locale, display.locale);
            assert_eq!(db.launch_mode().unwrap(), 2);
            for mode in [0, 1, 2, 0] {
                db.set_launch_mode(mode).unwrap();
                assert_eq!(
                    settings::preference(&parent),
                    LaunchPreference::try_from(mode)
                );
                assert_eq!(db.resident_preferences().unwrap(), (mode == 1, true));
            }
            assert!(db.state().unwrap() == state);
            verify_read_only(&parent).unwrap();
        }
    }
    println!(
        "M11F encrypted legacy=4 interruptions=12 mode_changes=16 data_version_delta=0 cursor_delta=0"
    );
    Ok(())
}

impl RegistrationStore for Fake {
    fn state(&self) -> Result<Registration, Issue> {
        Ok(self.0.clone())
    }
    fn allowed(&self) -> Result<Option<bool>, Issue> {
        Ok(Some(false))
    }
    fn replace(&self, _: Registration, _: Registration) -> Result<(), Issue> {
        Err(Issue::Access)
    }
}

#[test]
fn foreign_registry_and_failed_registration_leave_the_database_unchanged() -> io::Result<()> {
    let fixture = vault::Fixture::new()?;
    drop(fixture.initial());
    for state in [Registration::Different, Registration::Missing] {
        let registry = Fake(state);
        assert_eq!(
            settings::update(&fixture.parent(), &registry, Action::LaunchAtLogin(true)),
            Err(Issue::Access)
        );
        assert_eq!(
            Store::open_read_only(&fixture.parent())
                .unwrap()
                .resident_preferences()
                .unwrap(),
            (false, false)
        );
    }
    for path in [
        Path::new("relative.exe"),
        Path::new(r"\\localhost\unused.exe"),
    ] {
        assert_eq!(settings::command(path), Err(Issue::Access));
    }
    Ok(())
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegCreateKeyExW(
        root: isize,
        key: *const u16,
        reserved: u32,
        class: *mut u16,
        options: u32,
        access: u32,
        attributes: *mut c_void,
        result: *mut isize,
        disposition: *mut u32,
    ) -> i32;
    fn RegCloseKey(key: isize) -> i32;
    fn RegDeleteKeyW(key: isize, name: *const u16) -> i32;
}
