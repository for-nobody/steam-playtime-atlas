//! Settings requests have no path, command string, history handle or revision.
use super::*;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub(in crate::report::server) enum Change {
    Read {},
    Dismiss {},
    Startup { choice: u8 },
    Login { enabled: bool },
    Folder {},
}

impl Job {
    pub(crate) fn changes_preferences(&self) -> bool {
        matches!(
            self.command,
            Command::Preferences(Change::Startup { .. } | Change::Login { .. })
        )
    }
}

#[cfg(not(test))]
fn registration() -> Option<(bool, Option<bool>)> {
    use crate::resident::settings::{Registration, RegistrationStore, Registry};
    let registry = Registry::product().ok()?;
    match registry.state().ok()? {
        Registration::Missing => Some((false, None)),
        Registration::Exact => Some((true, registry.allowed().ok().flatten())),
        Registration::Different => None,
    }
}

#[cfg(test)]
fn registration() -> Option<(bool, Option<bool>)> {
    // Product shell and user registration are never accessed by test hosts.
    Some((false, None))
}

impl Change {
    pub(super) fn process(
        self,
        parent: &Path,
        device: Option<[u8; 16]>,
        authorized: impl Fn() -> bool,
    ) -> Answer {
        let db = Store::open_read_only(parent).map_err(|_| BUSY)?;
        if Some(db.state().map_err(|_| BUSY)?.device_id) != device || !authorized() {
            return Err(DENIED);
        }
        match self {
            Self::Read {} => {
                let (_, login) = db.resident_preferences().map_err(|_| BUSY)?;
                let startup = db.launch_mode().map_err(|_| BUSY)?;
                let state = registration();
                return Ok(json!({"startup":startup,"login":login,
                    "registered":state.map(|s|s.0),"allowed":state.and_then(|s|s.1)}));
            }
            Self::Folder {} => {
                #[cfg(not(test))]
                {
                    let folder = crate::lifecycle::data_directory(parent);
                    if authorized() && crate::resident::tray::open_folder(&folder) {
                        return Ok(json!({"opened":true}));
                    }
                }
                return Err(BUSY);
            }
            Self::Startup { choice } if choice > 2 => return Err(INVALID),
            _ => {}
        }
        drop(db);
        let mut db = Store::open_write(parent).map_err(|_| BUSY)?;
        if Some(db.state().map_err(|_| BUSY)?.device_id) != device || !authorized() {
            return Err(DENIED);
        }
        match self {
            Self::Dismiss {} => db.dismiss_record_hint().map_err(|_| BUSY)?,
            Self::Startup { choice } => db.set_launch_mode(choice).map_err(|_| BUSY)?,
            Self::Login { enabled } => {
                #[cfg(not(test))]
                {
                    use crate::resident::{
                        Action,
                        settings::{Registry, update_in},
                    };
                    let registry = Registry::product().map_err(|_| BUSY)?;
                    update_in(db, parent, &registry, Action::LaunchAtLogin(enabled))
                        .map_err(|_| BUSY)?;
                }
                #[cfg(test)]
                {
                    let _ = enabled;
                    return Err(DENIED);
                }
            }
            _ => unreachable!(),
        }
        Ok(json!({"saved":true}))
    }
}
