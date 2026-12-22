use crate::clock::{ClockIssue, Offset, RuleIssue, RuleProvider, Rules, Transition, UTC_END, Zone};
use crate::collection::log_events::LocalTimestamp;
use crate::domain::{LocalClock, MIN_UTC_MICROS, ZoneKind};

pub const SPRING: i64 = 1_710_054_000_000_000;
pub const FALL: i64 = 1_730_613_600_000_000;

pub fn local(year: u16, month: u8, day: u8, hour: u8, minute: u8) -> LocalClock {
    LocalClock {
        time: LocalTimestamp {
            year,
            month,
            day,
            hour,
            minute,
            second: 0,
        },
        microsecond: 0,
    }
}

pub fn z() -> Zone {
    (ZoneKind::Iana, "Z".into())
}

pub struct SyntheticRules;

impl RuleProvider for SyntheticRules {
    fn rules(&self, zone: &Zone, _: u16) -> Result<Rules, RuleIssue> {
        match zone.1.as_str() {
            "Z" => Rules::new(
                MIN_UTC_MICROS..UTC_END,
                Offset {
                    minutes: -300,
                    daylight: Some(false),
                },
                vec![
                    Transition {
                        utc: SPRING,
                        offset: Offset {
                            minutes: -240,
                            daylight: Some(true),
                        },
                    },
                    Transition {
                        utc: FALL,
                        offset: Offset {
                            minutes: -300,
                            daylight: Some(false),
                        },
                    },
                ],
            ),
            "Unavailable" => Err(RuleIssue::Unavailable),
            _ => Err(RuleIssue::UnknownZone),
        }
    }
}

pub fn fixed(micros: i64, minutes: i16) -> Result<LocalClock, ClockIssue> {
    let civil = micros
        .checked_add(i64::from(minutes) * 60_000_000)
        .ok_or(ClockIssue::OutOfRange)?;
    crate::clock::civil_clock(civil)
}
