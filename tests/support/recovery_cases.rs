use crate::clock::{Evidence, resolve};
use crate::domain::{
    Completeness, Confidence, EndReason, Endpoint, Precision, SessionValues, TimeSource,
};
use crate::recovery::rules::{
    Association, BootId, Facts, Incident, IncidentKind, ProcessIdentity, ProcessRead, ProcessState,
};
use crate::synthetic_clock::{SyntheticRules, local};

pub const BOOT: BootId = BootId(1);
pub const NEXT_BOOT: BootId = BootId(2);
pub const SECOND: i64 = 1_000_000;

pub fn point(day: u8, hour: u8, minute: u8) -> Endpoint {
    resolve(
        local(2032, 1, day, hour, minute),
        Precision::Second,
        Evidence {
            utc: None,
            offset: Some(600),
            zone: None,
            source: TimeSource::Observed,
        },
        &SyntheticRules,
    )
    .unwrap()
    .endpoint
}

pub fn d(hour: u8, minute: u8) -> Endpoint {
    point(2, hour, minute)
}

pub fn utc(point: &Endpoint) -> i64 {
    point.utc_micros.expect("fixture specifies the offset")
}

pub fn initial(start: Option<Endpoint>) -> SessionValues {
    let completeness = if start.is_some() {
        Completeness::MissingEnd
    } else {
        Completeness::MissingStart
    };
    SessionValues {
        start,
        end: None,
        last_reliable: None,
        completeness,
        end_reason: EndReason::Unknown,
        reason_confidence: Confidence::Unknown,
        excluded: false,
    }
}

pub fn open(values: &SessionValues) -> Facts<'_> {
    Facts {
        values,
        revision: None,
        boot: BOOT,
        checked_utc: utc(&point(3, 12, 0)),
        log_end: None,
        pending_end: None,
        log_gap: None,
        process_reads: &[],
        instances: &[],
        primary: None,
        complete_roster: false,
        interrupted_tracker: false,
        independent_launch: false,
        next_boot: None,
        incidents: &[],
        incident_gap: None,
    }
}

pub fn instance(ordinal: u64) -> ProcessIdentity {
    ProcessIdentity {
        boot: BOOT,
        pid: 7000 + u32::try_from(ordinal).unwrap(),
        ordinal,
        created_utc: utc(&d(20, 0)),
    }
}

pub fn observed(
    identity: ProcessIdentity,
    point: Endpoint,
    exited: bool,
    delay: i64,
) -> ProcessRead {
    let read_utc = utc(&point) + delay;
    ProcessRead {
        identity,
        read_utc,
        state: if exited {
            ProcessState::Exited(point)
        } else {
            ProcessState::Alive(point)
        },
    }
}

pub fn incident(
    kind: IncidentKind,
    association: Association,
    occurs: Option<&Endpoint>,
    recorded: &Endpoint,
    recorded_boot: BootId,
) -> Incident {
    Incident {
        kind,
        association,
        occurred_utc: occurs.map(utc),
        recorded_utc: utc(recorded),
        read_utc: utc(recorded),
        recorded_boot,
    }
}

// Only the driver knows these two endings. Both trials start with the same visible input.
pub const R14_WORLD_END_HOURS: [u8; 2] = [21, 23];
pub const R14_EXPECTED_SECONDS: [i64; 2] = [3600, 10800];
