use crate::collection::log_events::AppIdentity;
use crate::domain::{Completeness, Confidence, EndReason, SessionValues};
use crate::schema::HistoryKey;
use crate::schema::effective::{AppPresentation, EffectiveRow};
use crate::timing::snapshot::{Record, Span, TimeValue};

pub const SECOND: i64 = 1_000_000;
pub const HOUR: i64 = 3600 * SECOND;
pub const A: AppIdentity = AppIdentity::Steam(81_000_101);
pub const B: AppIdentity = AppIdentity::Steam(81_000_102);
pub const C: AppIdentity = AppIdentity::Steam(81_000_103);

pub fn record(n: u16, app: AppIdentity, time: TimeValue) -> Record {
    let mut id = [0; 16];
    id[..2].copy_from_slice(&n.to_be_bytes());
    Record {
        row: EffectiveRow {
            key: HistoryKey(i64::from(n)),
            id,
            app,
            account: None,
            revision: 0,
            presentation: AppPresentation {
                name: Some("XXGame".into()),
                excluded: false,
            },
            values: SessionValues {
                start: None,
                end: None,
                last_reliable: None,
                completeness: Completeness::Complete,
                end_reason: EndReason::Unknown,
                reason_confidence: Confidence::Unknown,
                excluded: false,
            },
        },
        time,
    }
}

pub fn timed(n: u16, app: AppIdentity, start: i64, end: i64) -> Record {
    record(n, app, TimeValue::Formal(Span { start, end }))
}
