use super::{
    MINUTE, Offset, RuleIssue, RuleProvider, Rules, Transition, Zone, civil_micros, month_days,
};
use crate::collection::log_events::LocalTimestamp;
use crate::storage::domain::{LocalClock, MICROS_PER_DAY, ZoneKind};

#[derive(Default)]
pub(crate) struct WindowsRules {
    pub(crate) disable_daylight: bool,
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct CurrentZone {
    pub(crate) name: Zone,
    pub(crate) disable_daylight: bool,
}

pub(crate) fn current_zone() -> Result<CurrentZone, RuleIssue> {
    let mut info = DynamicTimeZoneInformation::default();
    if unsafe { GetDynamicTimeZoneInformation(&mut info) } == u32::MAX {
        return Err(RuleIssue::Unavailable);
    }
    let end = info
        .key
        .iter()
        .position(|&unit| unit == 0)
        .ok_or(RuleIssue::InvalidRule)?;
    let name = String::from_utf16(&info.key[..end]).map_err(|_| RuleIssue::UnknownZone)?;
    if name.is_empty() {
        return Err(RuleIssue::UnknownZone);
    }
    Ok(CurrentZone {
        name: (ZoneKind::Windows, name),
        disable_daylight: info.disabled != 0,
    })
}

impl RuleProvider for WindowsRules {
    fn rules(&self, zone: &Zone, local_year: u16) -> Result<Rules, RuleIssue> {
        if !matches!(zone.0, ZoneKind::Windows) {
            return Err(RuleIssue::UnknownZone);
        }
        // Windows SYSTEMTIME starts at 1601. Leave a complete adjacent year on each side.
        if !(1602..=9998).contains(&local_year) {
            return Err(RuleIssue::OutOfRange);
        }
        let mut native = lookup(&zone.1)?;
        let mut years = Vec::with_capacity(3);
        for year in local_year - 1..=local_year + 1 {
            let mut info = TimeZoneInformation::default();
            // SAFETY: lookup supplied the named dynamic zone and both pointers
            // reference live structures with the Win32 layout.
            if unsafe { GetTimeZoneInformationForYear(year, &mut native, &mut info) } == 0 {
                return Err(RuleIssue::Unavailable);
            }
            years.push(year_rules(
                year,
                info,
                self.disable_daylight || native.disabled != 0,
            )?);
        }
        let first = &years[0];
        let start = first.start;
        let initial = first.initial;
        let mut active = initial;
        let mut transitions = Vec::with_capacity(8);
        for year in years {
            if year.initial != active {
                transitions.push(Transition {
                    utc: year.start,
                    offset: year.initial,
                });
                active = year.initial;
            }
            if let Some(changes) = year.changes {
                active = changes[1].offset;
                transitions.extend(changes);
            }
        }
        // The outer years only guard the target year. End well inside the
        // supported calendar even when the last rule year is 9999.
        let end = midnight(local_year + 1, 12, 31)?;
        if let Some(index) = transitions.iter().position(|change| change.utc >= end) {
            transitions.truncate(index);
        }
        Rules::new(start..end, initial, transitions)
    }
}

struct YearRules {
    start: i64,
    initial: Offset,
    changes: Option<[Transition; 2]>,
}

fn year_rules(
    year: u16,
    info: TimeZoneInformation,
    disabled: bool,
) -> Result<YearRules, RuleIssue> {
    let standard = windows_offset(info.bias, info.standard_bias, false)?;
    let (initial, changes) = match (info.daylight_date.month, info.standard_date.month) {
        _ if disabled => (standard, None),
        (0, 0) => (standard, None),
        (0, _) | (_, 0) => return Err(RuleIssue::InvalidRule),
        _ => {
            let daylight = windows_offset(info.bias, info.daylight_bias, true)?;
            // Transition clocks are expressed using the offset in effect before the change.
            let summer = Transition {
                utc: transition_clock(year, info.daylight_date)?
                    - i64::from(standard.minutes) * MINUTE,
                offset: daylight,
            };
            let winter = Transition {
                utc: transition_clock(year, info.standard_date)?
                    - i64::from(daylight.minutes) * MINUTE,
                offset: standard,
            };
            if summer.utc < winter.utc {
                (standard, Some([summer, winter]))
            } else {
                (daylight, Some([winter, summer]))
            }
        }
    };
    Ok(YearRules {
        start: midnight(year, 1, 1)? - i64::from(initial.minutes) * MINUTE,
        initial,
        changes,
    })
}

fn windows_offset(bias: i32, seasonal: i32, daylight: bool) -> Result<Offset, RuleIssue> {
    let minutes = bias
        .checked_add(seasonal)
        .and_then(i32::checked_neg)
        .and_then(|minutes| i16::try_from(minutes).ok())
        .filter(|minutes| (-1439..=1439).contains(minutes))
        .ok_or(RuleIssue::InvalidRule)?;
    Ok(Offset {
        minutes,
        daylight: Some(daylight),
    })
}

fn transition_clock(year: u16, date: SystemTime) -> Result<i64, RuleIssue> {
    let month = u8::try_from(date.month)
        .ok()
        .filter(|month| (1..=12).contains(month))
        .ok_or(RuleIssue::InvalidRule)?;
    let day = if date.year == 0 {
        if !(1..=5).contains(&date.day) || date.weekday > 6 {
            return Err(RuleIssue::InvalidRule);
        }
        let first_weekday =
            (midnight(year, month, 1)?.div_euclid(MICROS_PER_DAY) + 4).rem_euclid(7);
        let mut day = 1
            + (i64::from(date.weekday) - first_weekday).rem_euclid(7) as u8
            + 7 * (date.day as u8 - 1);
        if day > month_days(year, month) {
            day -= 7;
        }
        day
    } else if date.year == year {
        u8::try_from(date.day).map_err(|_| RuleIssue::InvalidRule)?
    } else {
        return Err(RuleIssue::InvalidRule);
    };
    civil_micros(LocalClock {
        time: LocalTimestamp {
            year,
            month,
            day,
            hour: u8::try_from(date.hour).map_err(|_| RuleIssue::InvalidRule)?,
            minute: u8::try_from(date.minute).map_err(|_| RuleIssue::InvalidRule)?,
            second: u8::try_from(date.second).map_err(|_| RuleIssue::InvalidRule)?,
        },
        microsecond: u32::from(date.millisecond) * 1000,
    })
    .map_err(|_| RuleIssue::InvalidRule)
}

fn midnight(year: u16, month: u8, day: u8) -> Result<i64, RuleIssue> {
    civil_micros(LocalClock {
        time: LocalTimestamp {
            year,
            month,
            day,
            hour: 0,
            minute: 0,
            second: 0,
        },
        microsecond: 0,
    })
    .map_err(|_| RuleIssue::InvalidRule)
}

fn lookup(key: &str) -> Result<DynamicTimeZoneInformation, RuleIssue> {
    let mut zone = DynamicTimeZoneInformation::default();
    for index in 0..1024 {
        // SAFETY: the output is a writable Win32 DYNAMIC_TIME_ZONE_INFORMATION.
        match unsafe { EnumDynamicTimeZoneInformation(index, &mut zone) } {
            0 => {
                let end = zone
                    .key
                    .iter()
                    .position(|&unit| unit == 0)
                    .ok_or(RuleIssue::InvalidRule)?;
                let candidate =
                    String::from_utf16(&zone.key[..end]).map_err(|_| RuleIssue::InvalidRule)?;
                if candidate.eq_ignore_ascii_case(key) {
                    return Ok(zone);
                }
            }
            259 => return Err(RuleIssue::UnknownZone),
            _ => return Err(RuleIssue::Unavailable),
        }
    }
    Err(RuleIssue::Unavailable)
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct SystemTime {
    year: u16,
    month: u16,
    weekday: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    millisecond: u16,
}

#[derive(Default)]
#[repr(C)]
struct TimeZoneInformation {
    bias: i32,
    standard_name: [u16; 32],
    standard_date: SystemTime,
    standard_bias: i32,
    daylight_name: [u16; 32],
    daylight_date: SystemTime,
    daylight_bias: i32,
}

#[repr(C)]
struct DynamicTimeZoneInformation {
    info: TimeZoneInformation,
    key: [u16; 128],
    disabled: u8,
}

impl Default for DynamicTimeZoneInformation {
    fn default() -> Self {
        Self {
            info: TimeZoneInformation::default(),
            key: [0; 128],
            disabled: 0,
        }
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDynamicTimeZoneInformation(zone: *mut DynamicTimeZoneInformation) -> u32;
    fn EnumDynamicTimeZoneInformation(index: u32, zone: *mut DynamicTimeZoneInformation) -> u32;
    fn GetTimeZoneInformationForYear(
        year: u16,
        zone: *mut DynamicTimeZoneInformation,
        info: *mut TimeZoneInformation,
    ) -> i32;
}
