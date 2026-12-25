//! Canonical raster, never a file name, image decoder or arbitrary blob.
//! u32be width, u32be height, followed by tightly packed sRGB RGBA8 rows.
use super::*;
use crate::collection::incremental::Sha256;
use crate::storage::schema::{Store, preferences::Appearance};
use serde::Deserialize;
use std::path::Path;

const MAX: usize = 8 + 4 * 1_500_000;
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Request {
    Load {},
    Settings {
        blur: u8,
        opacity: u8,
        clear: bool,
        appearance: Option<Appearance>,
    },
    Append {
        offset: usize,
        data: String,
    },
    Save {
        blur: u8,
        opacity: u8,
        digest: String,
        appearance: Option<Appearance>,
    },
}
#[derive(Default)]
pub(super) struct Upload {
    expires: u64,
    raster: Vec<u8>,
}
fn validate(bytes: &[u8]) -> Result<(), Fault> {
    let word = |i| {
        bytes
            .get(i..i + 4)
            .ok_or(INVALID)?
            .try_into()
            .map(u32::from_be_bytes)
            .map_err(|_| INVALID)
    };
    let (w, h) = (word(0)?, word(4)?);
    if !(1..=8192).contains(&w)
        || !(1..=8192).contains(&h)
        || bytes.len() > MAX
        || bytes.len() != 8 + (w * h * 4) as usize
    {
        return Err(INVALID);
    }
    Ok(())
}
impl Upload {
    pub(super) fn process(
        &mut self,
        request: Request,
        parent: &Path,
        device: Option<[u8; 16]>,
        now: u64,
        authorized: impl Fn() -> bool,
    ) -> Answer {
        if now >= self.expires {
            *self = Self::default();
        }
        let (blur, opacity, image, appearance) = match request {
            Request::Load {} => {
                let db = Store::open_read_only(parent).map_err(|_| BUSY)?;
                if Some(db.state().map_err(|_| BUSY)?.device_id) != device {
                    return Err(DENIED);
                }
                let prefs = db.display().map_err(|_| BUSY)?;
                let (appearance, hint) = db.interface().map_err(|_| BUSY)?;
                let image = db.wallpaper().map_err(|_| BUSY)?;
                if let Some(v) = image.as_deref() {
                    validate(v)?;
                }
                return Ok(
                    json!({"blur":prefs.blur,"opacity":prefs.opacity,"data":image.as_deref().map(hex),
                        "appearance":appearance,"hintSeen":hint}),
                );
            }
            Request::Append { offset, data } => {
                if offset == 0 {
                    *self = Self {
                        expires: now + 120_000,
                        ..Self::default()
                    };
                }
                if self.raster.len() != offset
                    || data.is_empty()
                    || data.len() > 30000
                    || !data.len().is_multiple_of(2)
                    || offset + data.len() / 2 > MAX
                    || !data.as_bytes().iter().all(u8::is_ascii_hexdigit)
                {
                    return Err(INVALID);
                }
                for i in (0..data.len()).step_by(2) {
                    self.raster
                        .push(u8::from_str_radix(&data[i..i + 2], 16).map_err(|_| INVALID)?);
                }
                return Ok(json!({"received":self.raster.len()}));
            }
            Request::Settings {
                blur,
                opacity,
                clear,
                appearance,
            } => {
                *self = Self::default();
                (blur, opacity, clear.then_some(None), appearance)
            }
            Request::Save {
                blur,
                opacity,
                digest,
                appearance,
            } => {
                let bytes = std::mem::take(self).raster;
                validate(&bytes)?;
                if hex(&Sha256::new()
                    .and_then(|hash| hash.digest(&bytes))
                    .map_err(|_| BUSY)?)
                    != digest
                {
                    return Err(INVALID);
                }
                (blur, opacity, Some(Some(bytes)), appearance)
            }
        };
        if blur > 40 || !(45..=95).contains(&opacity) || appearance.is_some_and(|a| !a.valid()) {
            return Err(INVALID);
        }
        let mut db = Store::open_write(parent).map_err(|_| BUSY)?;
        if Some(db.state().map_err(|_| BUSY)?.device_id) != device || !authorized() {
            return Err(DENIED);
        }
        db.appearance(
            blur,
            opacity,
            image.as_ref().map(Option::as_deref),
            appearance,
        )
        .map_err(|_| BUSY)?;
        Ok(json!({"saved":true}))
    }
}
