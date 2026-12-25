use super::scheduler::store_issue;
use super::{Action, Issue, Settings};
use crate::collection::local_path::LocalDirectory;
use crate::storage::schema::{Store, StoreIssue};
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const NAME: &str = "SteamPlaytimeAtlas";
const USER: isize = 0x8000_0001_u32 as i32 as isize;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Registration {
    Missing,
    Exact,
    Different,
}

/// The first two values preserve the v1/v2 prefer_tray encoding. Choosing at
/// launch needs a distinct stored value, independent of registration at login.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LaunchPreference {
    App,
    Tray,
    Ask,
}

impl TryFrom<u8> for LaunchPreference {
    type Error = StoreIssue;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::App),
            1 => Ok(Self::Tray),
            2 => Ok(Self::Ask),
            _ => Err(StoreIssue::InvalidMetadata),
        }
    }
}

pub(crate) fn preference(parent: &Path) -> Result<LaunchPreference, StoreIssue> {
    match Store::open_read_only(parent) {
        Ok(store) => LaunchPreference::try_from(store.launch_mode()?),
        Err(StoreIssue::NotInitialized) => Ok(LaunchPreference::App),
        Err(issue) => Err(issue),
    }
}

pub(crate) fn write_default_tray(parent: &Path, enabled: bool) -> Result<(), Issue> {
    write_mode(parent, u8::from(enabled))
}

pub(crate) fn write_mode(parent: &Path, mode: u8) -> Result<(), Issue> {
    let mut store = Store::open_write(parent).map_err(store_issue)?;
    store.set_launch_mode(mode).map_err(store_issue)
}

pub(crate) trait RegistrationStore {
    fn state(&self) -> Result<Registration, Issue>;
    fn allowed(&self) -> Result<Option<bool>, Issue>;
    fn replace(&self, expected: Registration, next: Registration) -> Result<(), Issue>;
}

pub(crate) fn read(parent: &Path, registry: &impl RegistrationStore) -> Result<Settings, Issue> {
    let store = Store::open_read_only(parent).map_err(store_issue)?;
    let (prefer_tray, launch_at_login) = store.resident_preferences().map_err(store_issue)?;
    let registration_matches = registry.state()? == Registration::Exact;
    Ok(Settings {
        prefer_tray,
        ask: store.launch_mode().map_err(store_issue)? == 2,
        launch_at_login,
        registration_matches,
        startup_allowed: if registration_matches {
            registry.allowed()?
        } else {
            None
        },
    })
}

pub(crate) fn update(
    parent: &Path,
    registry: &impl RegistrationStore,
    action: Action,
) -> Result<(), Issue> {
    let store = Store::open_write(parent).map_err(store_issue)?;
    update_in(store, parent, registry, action)
}

pub(crate) fn update_in(
    mut store: Store,
    parent: &Path,
    registry: &impl RegistrationStore,
    action: Action,
) -> Result<(), Issue> {
    let before = store.resident_preferences().map_err(store_issue)?;
    match action {
        Action::PreferTray(enabled) => store
            .set_launch_mode(u8::from(enabled))
            .map_err(store_issue),
        Action::LaunchAtLogin(enabled) => {
            let original = registry.state()?;
            let requested = if enabled {
                Registration::Exact
            } else {
                Registration::Missing
            };
            if original == Registration::Different {
                return Err(Issue::Access);
            }
            registry.replace(original.clone(), requested.clone())?;
            if let Err(error) = store.set_resident_preferences(before, (before.0, enabled)) {
                // A failed commit can be ambiguous. Consult a fresh read before
                // compensating, and only touch this operation's observed result.
                drop(store);
                let actual = Store::open_read_only(parent)
                    .and_then(|store| store.resident_preferences())
                    .map(|settings| settings.1);
                if actual == Ok(enabled) {
                    return Ok(());
                }
                if actual == Ok(before.1) {
                    registry.replace(requested, original)?;
                }
                return Err(store_issue(error));
            }
            Ok(())
        }
        _ => Err(Issue::Access),
    }
}

pub(crate) struct Registry {
    key: String,
    approved: Option<&'static str>,
    command: Vec<u16>,
}

impl Registry {
    pub(crate) fn product() -> Result<Self, Issue> {
        #[cfg(not(test))]
        if crate::lifecycle::isolated::requested() {
            return Err(Issue::Access);
        }
        let path = std::env::current_exe().map_err(|_| Issue::Access)?;
        Ok(Self {
            key: RUN.into(),
            approved: Some(APPROVED),
            command: command(&path)?,
        })
    }

    #[cfg(test)]
    pub(crate) fn isolated(key: &str, path: &Path) -> Result<Self, Issue> {
        assert!(key.starts_with("Software\\SteamPlaytimeAtlasTests-"));
        Ok(Self {
            key: key.into(),
            approved: None,
            command: command(path)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::ffi::OsStrExt;
    #[test]
    fn explicit_test_registration_keeps_the_product_key_separate() {
        let path = std::env::current_exe().unwrap();
        let result = super::Registry::isolated("Software\\SteamPlaytimeAtlasTests-settings", &path);
        // Cargo can locate the test in a long temporary path.
        assert_eq!(
            result.is_ok(),
            path.as_os_str().encode_wide().count() + 9 <= 260
        );
    }
}

impl RegistrationStore for Registry {
    fn state(&self) -> Result<Registration, Issue> {
        let mut data = [0u16; 261];
        let mut size = size_of_val(&data) as u32;
        match unsafe {
            RegGetValueW(
                USER,
                wide(&self.key).as_ptr(),
                wide(NAME).as_ptr(),
                2 | 0x1000_0000,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut size,
            )
        } {
            0 if size as usize == self.command.len() * 2 && data.starts_with(&self.command) => {
                Ok(Registration::Exact)
            }
            0 | 234 | 1630 => Ok(Registration::Different),
            2 | 3 => Ok(Registration::Missing),
            _ => Err(Issue::Access),
        }
    }

    fn allowed(&self) -> Result<Option<bool>, Issue> {
        let Some(key) = self.approved else {
            return Ok(None);
        };
        let mut data = [0u8; 64];
        let mut size = data.len() as u32;
        match unsafe {
            RegGetValueW(
                USER,
                wide(key).as_ptr(),
                wide(NAME).as_ptr(),
                8,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut size,
            )
        } {
            0 if size >= 4 => match u32::from_le_bytes(data[..4].try_into().unwrap()) {
                2 => Ok(Some(true)),
                3 => Ok(Some(false)),
                _ => Ok(None),
            },
            0 => Ok(None),
            2 | 3 => Ok(Some(true)), // No recorded override for this entry.
            234 | 1630 => Ok(None),
            _ => Err(Issue::Access),
        }
    }

    fn replace(&self, expected: Registration, next: Registration) -> Result<(), Issue> {
        if expected == Registration::Different
            || next == Registration::Different
            || self.state()? != expected
        {
            return Err(Issue::Access);
        }
        if expected == next {
            return Ok(());
        }
        let name = wide(&self.key);
        let mut key = 0;
        let mut opened = unsafe { RegOpenKeyExW(USER, name.as_ptr(), 0, 0x2, &mut key) };
        if opened == 2 && next == Registration::Exact && self.key == RUN {
            opened = unsafe {
                RegCreateKeyExW(
                    USER,
                    name.as_ptr(),
                    0,
                    null_mut(),
                    0,
                    0x2,
                    null_mut(),
                    &mut key,
                    null_mut(),
                )
            };
        }
        if opened != 0 {
            return Err(Issue::Access);
        }
        let key = Key(key);
        if self.state()? != expected {
            return Err(Issue::Access);
        }
        let status = unsafe {
            if next == Registration::Exact {
                RegSetValueExW(
                    key.0,
                    wide(NAME).as_ptr(),
                    0,
                    1,
                    self.command.as_ptr().cast(),
                    (self.command.len() * 2) as u32,
                )
            } else {
                RegDeleteValueW(key.0, wide(NAME).as_ptr())
            }
        };
        if status != 0 || self.state()? != next {
            Err(Issue::Access)
        } else {
            Ok(())
        }
    }
}

pub(crate) fn command(path: &Path) -> Result<Vec<u16>, Issue> {
    let parent = path.parent().ok_or(Issue::Access)?;
    let dir = LocalDirectory::open(parent).map_err(|_| Issue::Access)?;
    let name = path.file_name().ok_or(Issue::Access)?;
    dir.open_file(name).map_err(|_| Issue::Access)?;
    let name: Vec<u16> = path.as_os_str().encode_wide().collect();
    let path = String::from_utf16(&name).map_err(|_| Issue::Access)?;
    if path.contains(['"', '\r', '\n', '\0']) {
        return Err(Issue::Access);
    }
    let value = wide(&format!("\"{path}\" --tray"));
    if value.len() > 261 {
        Err(Issue::Access)
    } else {
        Ok(value)
    }
}

struct Key(isize);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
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
    fn RegSetValueExW(
        key: isize,
        value: *const u16,
        reserved: u32,
        kind: u32,
        data: *const u8,
        bytes: u32,
    ) -> i32;
    fn RegDeleteValueW(key: isize, value: *const u16) -> i32;
    fn RegCloseKey(key: isize) -> i32;
}
