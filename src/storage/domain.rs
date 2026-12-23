use crate::collection::log_events::{AppIdentity, LocalTimestamp};
use rusqlite::{Error as SqlError, Row};

pub(crate) const MICROS_PER_SECOND: i64 = 1_000_000;
pub(crate) const MICROS_PER_DAY: i64 = 86_400 * MICROS_PER_SECOND;
pub(crate) const MIN_UTC_MICROS: i64 = -62_135_596_800_000_000;
pub(crate) const MAX_UTC_MICROS: i64 = 253_402_300_799_999_999;

macro_rules! stored_enum {
    ($name:ident { $($variant:ident = $value:literal),+ $(,)? }) => {
        #[repr(i64)]
        #[derive(Clone, Copy, Eq, PartialEq)]
        pub(crate) enum $name { $($variant = $value),+ }

        impl TryFrom<i64> for $name {
            type Error = SqlError;

            fn try_from(value: i64) -> Result<Self, Self::Error> {
                match value {
                    $($value => Ok(Self::$variant),)+
                    _ => Err(SqlError::InvalidQuery),
                }
            }
        }
    };
}

stored_enum!(NameOrigin { Manifest = 1, VerifiedCache = 2, Retained = 3 });
stored_enum!(ZoneKind { Windows = 1, Iana = 2 });
stored_enum!(Precision { Second = 1, Millisecond = 2, Microsecond = 3 });
stored_enum!(TimeSource { Unknown = 0, Observed = 1, Recovered = 2, Estimated = 3, UserConfirmed = 4 });
stored_enum!(Completeness { Complete = 1, MissingStart = 2, MissingEnd = 3, Conflict = 4 });
stored_enum!(EndReason { Unknown = 0, Normal = 1, ProcessCrash = 2, SteamInterrupted = 3, SystemShutdown = 4, SystemInterrupted = 5 });
stored_enum!(Confidence { Unknown = 0, Suspected = 1, Confirmed = 2 });

#[derive(Eq, PartialEq)]
pub(crate) struct Game {
    pub(crate) app: AppIdentity,
    pub(crate) known_name: Option<(String, NameOrigin)>,
    pub(crate) alias: Option<String>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct LocalClock {
    pub(crate) time: LocalTimestamp,
    pub(crate) microsecond: u32,
}

impl LocalClock {
    pub(super) fn encode(self) -> Result<(String, i64), SqlError> {
        let time = self.time;
        if !time.is_valid() || self.microsecond >= MICROS_PER_SECOND as u32 {
            return Err(SqlError::InvalidQuery);
        }
        let date = format!("{:04}-{:02}-{:02}", time.year, time.month, time.day);
        let seconds =
            i64::from(time.hour) * 3600 + i64::from(time.minute) * 60 + i64::from(time.second);
        Ok((
            date,
            seconds * MICROS_PER_SECOND + i64::from(self.microsecond),
        ))
    }

    fn decode(date: &str, micros: i64) -> Result<Self, SqlError> {
        if date.len() != 10
            || !date.is_ascii()
            || &date[4..5] != "-"
            || &date[7..8] != "-"
            || !(0..MICROS_PER_DAY).contains(&micros)
        {
            return Err(SqlError::InvalidQuery);
        }
        let seconds = micros / MICROS_PER_SECOND;
        let time = LocalTimestamp {
            year: date[..4].parse().map_err(|_| SqlError::InvalidQuery)?,
            month: date[5..7].parse().map_err(|_| SqlError::InvalidQuery)?,
            day: date[8..].parse().map_err(|_| SqlError::InvalidQuery)?,
            hour: (seconds / 3600) as u8,
            minute: (seconds / 60 % 60) as u8,
            second: (seconds % 60) as u8,
        };
        if !time.is_valid() {
            return Err(SqlError::InvalidQuery);
        }
        Ok(Self {
            time,
            microsecond: (micros % MICROS_PER_SECOND) as u32,
        })
    }
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct Endpoint {
    pub(crate) local: Option<LocalClock>,
    pub(crate) utc_micros: Option<i64>,
    pub(crate) offset_minutes: Option<i16>,
    pub(crate) zone: Option<(ZoneKind, String)>,
    pub(crate) daylight: Option<bool>,
    pub(crate) precision: Precision,
    pub(crate) source: TimeSource,
}

impl Endpoint {
    pub(crate) fn reliable(&self) -> bool {
        matches!(
            self.source,
            TimeSource::Observed | TimeSource::Recovered | TimeSource::UserConfirmed
        )
    }

    pub(super) fn from_row(row: &Row<'_>, first: usize) -> Result<Option<Self>, SqlError> {
        let Some(precision) = row.get::<_, Option<i64>>(first + 6)? else {
            return Ok(None);
        };
        let local = match (row.get::<_, Option<String>>(first)?, row.get(first + 1)?) {
            (Some(date), Some(micros)) => Some(LocalClock::decode(&date, micros)?),
            (None, None) => None,
            _ => return Err(SqlError::InvalidQuery),
        };
        let utc_micros = row.get(first + 2)?;
        let offset_minutes = row.get(first + 3)?;
        let zone = match (row.get::<_, Option<i64>>(first + 4)?, row.get(first + 5)?) {
            (Some(kind), Some(name)) => Some((ZoneKind::try_from(kind)?, name)),
            (None, None) => None,
            _ => return Err(SqlError::InvalidQuery),
        };
        let endpoint = Self {
            local,
            utc_micros,
            offset_minutes,
            zone,
            precision: Precision::try_from(precision)?,
            source: TimeSource::try_from(row.get::<_, i64>(first + 7)?)?,
            daylight: row
                .get::<_, Option<i64>>(first + 8)?
                .map(read_bool)
                .transpose()?,
        };
        endpoint.check()?;
        Ok(Some(endpoint))
    }

    pub(super) fn check(&self) -> Result<(), SqlError> {
        let unit = match self.precision {
            Precision::Second => MICROS_PER_SECOND,
            Precision::Millisecond => 1000,
            Precision::Microsecond => 1,
        };
        if (self.local.is_none() && self.utc_micros.is_none())
            || self.local.is_some_and(|local| {
                !local.time.is_valid()
                    || local.microsecond >= MICROS_PER_SECOND as u32
                    || i64::from(local.microsecond) % unit != 0
            })
            || self
                .utc_micros
                .is_some_and(|utc| !valid_utc(utc) || utc % unit != 0)
            || self
                .offset_minutes
                .is_some_and(|offset| !(-1439..=1439).contains(&offset))
            || self
                .zone
                .as_ref()
                .is_some_and(|(_, name)| !valid_text(name, 255))
        {
            return Err(SqlError::InvalidQuery);
        }
        Ok(())
    }
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct SessionValues {
    pub(crate) start: Option<Endpoint>,
    pub(crate) end: Option<Endpoint>,
    pub(crate) last_reliable: Option<Endpoint>,
    pub(crate) completeness: Completeness,
    pub(crate) end_reason: EndReason,
    pub(crate) reason_confidence: Confidence,
    pub(crate) excluded: bool,
}

#[derive(Eq, PartialEq)]
pub(crate) struct OriginalSession {
    pub(crate) id: [u8; 16],
    pub(crate) app: AppIdentity,
    pub(crate) account: Option<[u8; 16]>,
    pub(crate) dedup_key: [u8; 32],
    pub(crate) archived_utc_micros: i64,
    pub(crate) values: SessionValues,
}

pub(crate) fn encode_app(app: AppIdentity) -> Result<[u8; 9], SqlError> {
    let (kind, bytes) = match app {
        AppIdentity::Steam(id) if id != 0 => (0, u64::from(id).to_be_bytes()),
        AppIdentity::UnverifiedUnsigned(id) if id > u64::from(u32::MAX) => (1, id.to_be_bytes()),
        AppIdentity::UnverifiedNegative(id) if id < 0 => (2, id.to_be_bytes()),
        _ => return Err(SqlError::InvalidQuery),
    };
    let mut encoded = [kind; 9];
    encoded[1..].copy_from_slice(&bytes);
    Ok(encoded)
}

pub(super) fn decode_app(encoded: [u8; 9]) -> Result<AppIdentity, SqlError> {
    let (kind, bytes) = encoded.split_first().expect("identity has a tag");
    let bytes: [u8; 8] = bytes.try_into().expect("identity has eight value bytes");
    let number = u64::from_be_bytes(bytes);
    match kind {
        0 if (1..=u64::from(u32::MAX)).contains(&number) => Ok(AppIdentity::Steam(number as u32)),
        1 if number > u64::from(u32::MAX) => Ok(AppIdentity::UnverifiedUnsigned(number)),
        2 if i64::from_be_bytes(bytes) < 0 => {
            Ok(AppIdentity::UnverifiedNegative(i64::from_be_bytes(bytes)))
        }
        _ => Err(SqlError::InvalidQuery),
    }
}

pub(super) fn valid_utc(value: i64) -> bool {
    (MIN_UTC_MICROS..=MAX_UTC_MICROS).contains(&value)
}

pub(super) fn read_bool(value: i64) -> Result<bool, SqlError> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(SqlError::InvalidQuery),
    }
}

pub(super) fn valid_text(text: &str, max_bytes: usize) -> bool {
    !text.trim().is_empty() && !text.contains('\0') && text.len() <= max_bytes
}
