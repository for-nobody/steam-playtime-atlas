use super::super::{encode_app, valid_text};
use super::{RuntimeWrite, Store, StoreIssue};
use crate::collection::app_names::{MAX_APPS, NameInputs, NameReport, NameSource};
use crate::collection::log_events::AppIdentity;
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::BTreeSet;

impl Store {
    pub(crate) fn name_inputs(
        &mut self,
        apps: impl IntoIterator<Item = AppIdentity>,
    ) -> Result<NameInputs, StoreIssue> {
        let tx = self.database.connection.transaction()?;
        let mut inputs = NameInputs::default();
        let mut seen = BTreeSet::new();
        let mut query =
            tx.prepare("SELECT known_name,name_source,alias FROM games WHERE app_id=?1")?;
        for app in apps {
            if !seen.insert(app) {
                continue;
            }
            if seen.len() > MAX_APPS {
                return Err(StoreIssue::InvalidInput);
            }
            let key = encode_app(app).map_err(|_| StoreIssue::InvalidInput)?;
            let Some((name, origin, alias)) = query
                .query_row([key], |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<i64>>(1)?,
                        row.get::<_, Option<String>>(2)?,
                    ))
                })
                .optional()?
            else {
                continue;
            };
            if let Some(alias) = alias {
                if !valid_text(&alias, 4096) {
                    return Err(StoreIssue::InvalidMetadata);
                }
                inputs.aliases.insert(app, alias);
            }
            match (name, origin) {
                (Some(name), Some(2)) if valid_text(&name, 4096) => {
                    inputs.verified_cache.insert(app, name);
                }
                (Some(name), Some(1 | 3)) if valid_text(&name, 4096) => {
                    inputs.known_names.insert(app, name);
                }
                (None, None) => {}
                _ => return Err(StoreIssue::InvalidMetadata),
            }
        }
        drop(query);
        tx.commit()?;
        Ok(inputs)
    }
}

impl RuntimeWrite<'_> {
    pub(crate) fn stage_names(mut self, report: &NameReport) -> Result<Self, StoreIssue> {
        if report.apps.len() > MAX_APPS {
            return Err(StoreIssue::InvalidInput);
        }
        for (&app, name) in &report.apps {
            let origin = match name.source {
                NameSource::Manifest if !name.conflicting_manifests => {
                    if !matches!(app, AppIdentity::Steam(_)) {
                        return Err(StoreIssue::InvalidInput);
                    }
                    1
                }
                NameSource::VerifiedCache if !name.conflicting_manifests => 2,
                _ => continue,
            };
            if !valid_text(&name.text, 4096) {
                return Err(StoreIssue::InvalidInput);
            }
            let key = encode_app(app).map_err(|_| StoreIssue::InvalidInput)?;
            let changed = self.tx.execute(
                "INSERT INTO games(app_id,known_name,name_source) VALUES (?1,?2,?3)
                 ON CONFLICT(app_id) DO UPDATE SET known_name=excluded.known_name,name_source=excluded.name_source
                 WHERE games.known_name IS NOT excluded.known_name OR games.name_source IS NOT excluded.name_source",
                params![key, name.text, origin],
            )?;
            self.business_changed |= changed != 0;
        }
        Ok(self)
    }
}

pub(super) fn ensure_game(db: &Connection, app: AppIdentity) -> Result<[u8; 9], StoreIssue> {
    let key = encode_app(app).map_err(|_| StoreIssue::InvalidInput)?;
    db.execute(
        "INSERT INTO games(app_id) VALUES (?1) ON CONFLICT(app_id) DO NOTHING",
        [key],
    )?;
    Ok(key)
}
