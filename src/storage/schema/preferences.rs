//! UI state is independent of the append-only business version.
use super::{HistorySnapshot, Store, StoreIssue, schema_version};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Appearance {
    pub theme: u8,
    pub accent: u32,
    pub glow: u8,
    pub shield: u8,
    pub motion: bool,
    pub parallax: bool,
}

impl Appearance {
    pub(crate) fn valid(self) -> bool {
        self.theme < 3 && self.shield < 3 && self.accent <= 0xFFFFFF && self.glow <= 100
    }
}

impl Store {
    pub(crate) fn launch_mode(&self) -> Result<u8, StoreIssue> {
        let db = &self.database.connection;
        if schema_version(db)? < 3 {
            return Ok(u8::from(self.resident_preferences()?.0));
        }
        Ok(db.query_row(
            "SELECT prefer_tray+2*ask FROM settings JOIN interface_settings USING(singleton)
             WHERE singleton=1",
            [],
            |row| row.get(0),
        )?)
    }

    pub(crate) fn set_launch_mode(&mut self, mode: u8) -> Result<(), StoreIssue> {
        if mode > 2 {
            return Err(StoreIssue::InvalidInput);
        }
        let tx = self.write_transaction()?;
        if tx.execute(
            "UPDATE settings SET prefer_tray=? WHERE singleton=1",
            [mode == 1],
        )? != 1
            || tx.execute(
                "UPDATE interface_settings SET ask=? WHERE singleton=1",
                [mode == 2],
            )? != 1
        {
            return Err(StoreIssue::InvalidMetadata);
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn dismiss_record_hint(&mut self) -> Result<(), StoreIssue> {
        let tx = self.write_transaction()?;
        if tx.execute(
            "UPDATE interface_settings SET hint_seen=1 WHERE singleton=1",
            [],
        )? != 1
        {
            return Err(StoreIssue::InvalidMetadata);
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn interface(&self) -> Result<(Appearance, bool), StoreIssue> {
        let db = &self.database.connection;
        if schema_version(db)? < 3 {
            return Ok((
                Appearance {
                    theme: 0,
                    accent: 0x0067B9,
                    glow: 45,
                    shield: 0,
                    motion: true,
                    parallax: true,
                },
                false,
            ));
        }
        Ok(db.query_row(
            "SELECT theme,accent,glow,shield,motion,parallax,hint_seen FROM interface_settings WHERE singleton=1",
            [],
            |r| {
                Ok((Appearance {
                    theme: r.get(0)?,
                    accent: r.get(1)?,
                    glow: r.get(2)?,
                    shield: r.get(3)?,
                    motion: r.get(4)?,
                    parallax: r.get(5)?,
                }, r.get(6)?))
            },
        )?)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Display {
    pub locale: u8, // System, zh-CN, zh-TW, en-US, ja-JP
    pub guide: u8,  // unseen, offered, later/partial, complete, dismissed
    pub boundary: i64,
    pub blur: u8,
    pub opacity: u8,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            locale: 0,
            guide: 0,
            boundary: 0,
            blur: 12,
            opacity: 72,
        }
    }
}

fn read(db: &Connection) -> Result<Display, StoreIssue> {
    if schema_version(db)? == 1 {
        return Ok(Display::default());
    }
    Ok(db.query_row(
        "SELECT locale,guide,boundary,blur,opacity FROM display_settings WHERE singleton=1",
        [],
        |r| {
            Ok(Display {
                locale: r.get::<_, u8>(0).ok().filter(|n| *n <= 4).unwrap_or(0),
                guide: r.get(1)?,
                boundary: r.get(2)?,
                blur: r.get(3)?,
                opacity: r.get(4)?,
            })
        },
    )?)
}
impl HistorySnapshot<'_> {
    pub(crate) fn display(&self) -> Result<Display, StoreIssue> {
        read(&self.transaction)
    }
}
impl Store {
    pub(crate) fn display(&self) -> Result<Display, StoreIssue> {
        read(&self.database.connection)
    }
    pub(crate) fn language(&mut self, locale: u8) -> Result<(), StoreIssue> {
        if locale > 4 {
            return Err(StoreIssue::InvalidInput);
        }
        let tx = self.write_transaction()?;
        tx.execute(
            "UPDATE display_settings SET locale=? WHERE singleton=1",
            [locale],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub(crate) fn guide(&mut self, state: u8) -> Result<Display, StoreIssue> {
        let tx = self.write_transaction()?;
        let before = read(&tx)?;
        if !matches!((before.guide, state), (0, 1) | (1 | 2, 2..=4)) {
            return Err(StoreIssue::InvalidInput);
        }
        tx.execute("UPDATE display_settings SET guide=?,
            boundary=CASE WHEN boundary=0 THEN (SELECT max(history_seq) FROM sessions) ELSE boundary END
            WHERE singleton=1",[state])?;
        let after = read(&tx)?;
        tx.commit()?;
        Ok(after)
    }
    pub(crate) fn wallpaper(&self) -> Result<Option<Vec<u8>>, StoreIssue> {
        let db = &self.database.connection;
        if schema_version(db)? == 1 {
            return Ok(None);
        }
        Ok(
            db.query_row("SELECT image FROM wallpaper WHERE singleton=1", [], |r| {
                r.get(0)
            })?,
        )
    }
    pub(crate) fn appearance(
        &mut self,
        blur: u8,
        opacity: u8,
        image: Option<Option<&[u8]>>,
        appearance: Option<Appearance>,
    ) -> Result<(), StoreIssue> {
        if blur > 40 || !(45..=95).contains(&opacity) || appearance.is_some_and(|a| !a.valid()) {
            return Err(StoreIssue::InvalidInput);
        }
        let tx = self.write_transaction()?;
        if let Some(next) = image {
            tx.execute("UPDATE wallpaper SET image=? WHERE singleton=1", [next])?;
        }
        if let Some(a) = appearance {
            tx.execute(
                "UPDATE interface_settings SET theme=?,accent=?,glow=?,shield=?,motion=?,parallax=? WHERE singleton=1",
                params![a.theme, a.accent, a.glow, a.shield, a.motion, a.parallax],
            )?;
        }
        tx.execute(
            "UPDATE display_settings SET blur=?,opacity=? WHERE singleton=1",
            params![blur, opacity],
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Guide {
    pub device: [u8; 16],
    pub boundary: i64,
    pub state: u8, // 0 for explicit tray request
}
impl Store {
    pub(crate) fn guide_target(&mut self, automatic: bool) -> Result<Option<Guide>, StoreIssue> {
        use super::history::review::eligibility;
        let prefs = self.display()?;
        if automatic && prefs.guide >= 3 {
            return Ok(None);
        }
        let snapshot = self.history_snapshot()?;
        let device = snapshot.state.device_id;
        let mut last = None;
        let mut ready = false;
        loop {
            let page = snapshot.effective_page_after(last, 256)?;
            for row in &page {
                if (!automatic || prefs.boundary == 0 || row.key.0 <= prefs.boundary)
                    && eligibility(&row.values, row.presentation.excluded) == "ready"
                {
                    ready = true;
                }
            }
            if let Some(row) = page.last() {
                last = Some(row.key);
            }
            if page.len() < 256 {
                break;
            }
        }
        drop(snapshot);
        if !ready {
            if automatic && matches!(prefs.guide, 1 | 2) {
                self.guide(3)?;
            }
            return Ok(None);
        }
        let mut boundary = last.ok_or(StoreIssue::InvalidMetadata)?.0;
        let mut state = 0;
        if automatic {
            let prefs = if prefs.guide == 0 {
                self.guide(1)?
            } else {
                prefs
            };
            boundary = prefs.boundary;
            state = prefs.guide;
        }
        Ok(Some(Guide {
            device,
            boundary,
            state,
        }))
    }
}
