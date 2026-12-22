use super::{Endpoint, SessionValues, StoreIssue, valid_utc};
use crate::collection::incremental::Sha256;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::time::{SystemTime, UNIX_EPOCH};
use zeroize::Zeroizing;

pub(crate) type RequestId = [u8; 16];

#[repr(i64)]
#[derive(Clone, Copy)]
pub(super) enum Kind {
    Revision = 1,
    SuggestionDecision = 2,
    AppPolicy = 3,
    Alias = 4,
    Collection = 5,
}

pub(super) struct Content(Zeroizing<Vec<u8>>);

impl Content {
    pub(super) fn new(domain: &[u8]) -> Self {
        let mut bytes = Zeroizing::new(b"PlaytimeAtlas history v1\0".to_vec());
        bytes.extend_from_slice(domain);
        bytes.push(0);
        Self(bytes)
    }

    pub(super) fn bytes(&mut self, value: &[u8]) {
        self.0.extend_from_slice(value);
    }

    pub(super) fn number(&mut self, value: i64) {
        self.bytes(&value.to_be_bytes());
    }

    pub(super) fn unsigned(&mut self, value: u64) {
        self.bytes(&value.to_be_bytes());
    }

    pub(super) fn optional<T>(&mut self, value: Option<T>, write: impl FnOnce(&mut Self, T)) {
        self.0.push(u8::from(value.is_some()));
        if let Some(value) = value {
            write(self, value);
        }
    }

    pub(super) fn text(&mut self, value: Option<&str>) -> Result<(), StoreIssue> {
        if value.is_some_and(|value| value.len() > 4096 || value.contains('\0')) {
            return Err(StoreIssue::InvalidInput);
        }
        self.optional(value, |bytes, text| {
            bytes.number(text.len() as i64);
            bytes.bytes(text.as_bytes());
        });
        Ok(())
    }

    pub(super) fn values(&mut self, values: &SessionValues) -> Result<(), StoreIssue> {
        self.number(values.completeness as i64);
        self.number(values.end_reason as i64);
        self.number(values.reason_confidence as i64);
        self.number(i64::from(values.excluded));
        for point in [&values.start, &values.end, &values.last_reliable] {
            self.endpoint(point.as_ref())?;
        }
        Ok(())
    }

    pub(super) fn endpoint(&mut self, point: Option<&Endpoint>) -> Result<(), StoreIssue> {
        self.0.push(u8::from(point.is_some()));
        if let Some(point) = point {
            point.check().map_err(|_| StoreIssue::InvalidInput)?;
            let local = point
                .local
                .map(|local| local.encode())
                .transpose()
                .map_err(|_| StoreIssue::InvalidInput)?;
            self.optional(local, |bytes, (date, micros)| {
                bytes.bytes(date.as_bytes());
                bytes.number(micros);
            });
            self.optional(point.utc_micros, Self::number);
            self.optional(point.offset_minutes.map(i64::from), Self::number);
            self.optional(point.daylight.map(i64::from), Self::number);
            self.number(point.precision as i64);
            self.number(point.source as i64);
            self.optional(point.zone.as_ref(), |bytes, (kind, name)| {
                bytes.number(*kind as i64);
                bytes.number(name.len() as i64);
                bytes.bytes(name.as_bytes());
            });
        }
        Ok(())
    }

    pub(super) fn digest(&self) -> Result<[u8; 32], StoreIssue> {
        Sha256::new()
            .and_then(|hash| hash.digest(&self.0))
            .map_err(|_| StoreIssue::DigestUnavailable)
    }
}

pub(super) struct Request {
    id: RequestId,
    kind: Kind,
    digest: [u8; 32],
}

impl Request {
    pub(super) fn new(id: RequestId, kind: Kind, content: &Content) -> Result<Self, StoreIssue> {
        Ok(Self {
            id,
            kind,
            digest: content.digest()?,
        })
    }

    pub(super) fn replay(&self, tx: &Connection) -> Result<Option<i64>, StoreIssue> {
        let saved = tx
            .query_row(
                "SELECT request_kind, content_digest, result_data_version
             FROM write_requests WHERE request_id=?1",
                [self.id],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, [u8; 32]>(1)?,
                        row.get(2)?,
                    ))
                },
            )
            .optional()?;
        match saved {
            Some((kind, digest, version)) if kind == self.kind as i64 && digest == self.digest => {
                Ok(Some(version))
            }
            Some(_) => Err(StoreIssue::RequestConflict),
            None => Ok(None),
        }
    }

    pub(super) fn record(&self, tx: &Transaction<'_>) -> Result<i64, StoreIssue> {
        let version = advance_version(tx)?;
        self.record_at(tx, version)?;
        Ok(version)
    }

    pub(super) fn record_at(&self, tx: &Connection, version: i64) -> Result<(), StoreIssue> {
        tx.execute(
            "INSERT INTO write_requests VALUES (?1,?2,?3,?4)",
            params![self.id, self.kind as i64, self.digest, version],
        )?;
        Ok(())
    }
}

pub(super) fn advance_version(tx: &Transaction<'_>) -> Result<i64, StoreIssue> {
    tx.query_row(
        "UPDATE runtime_state SET data_version=data_version+1
         WHERE singleton=1 AND data_version<9223372036854775807 RETURNING data_version",
        [],
        |row| row.get(0),
    )
    .optional()?
    .ok_or(StoreIssue::InvalidMetadata)
}

pub(super) fn now_utc() -> Result<i64, StoreIssue> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| StoreIssue::ClockUnavailable)?;
    let micros = i64::try_from(elapsed.as_micros()).map_err(|_| StoreIssue::ClockUnavailable)?;
    if !valid_utc(micros) {
        return Err(StoreIssue::ClockUnavailable);
    }
    Ok(micros)
}
