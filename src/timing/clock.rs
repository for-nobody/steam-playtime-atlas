use crate::collection::log_events::LocalTimestamp;
use crate::storage::domain::{
    Endpoint, LocalClock, MAX_UTC_MICROS, MICROS_PER_DAY, MICROS_PER_SECOND, MIN_UTC_MICROS,
    Precision, TimeSource, ZoneKind,
};
use std::ops::Range;

#[path = "clock/windows.rs"]
pub(crate) mod windows;

pub(crate) const MINUTE: i64 = 60 * MICROS_PER_SECOND;
pub(crate) const UTC_END: i64 = MAX_UTC_MICROS + 1;
const EPOCH_DAY: i64 = days_before_year(1970);
const MONTH_DAYS: [u8; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ClockIssue {
    InvalidLocal,
    InvalidPrecision,
    InvalidOffset,
    InvalidZone,
    OutOfRange,
}

pub(crate) fn utc_in_range(value: i64) -> bool {
    (MIN_UTC_MICROS..UTC_END).contains(&value)
}

const fn days_before_year(year: u16) -> i64 {
    let previous = year as i64 - 1;
    previous * 365 + previous / 4 - previous / 100 + previous / 400
}

pub(crate) fn month_days(year: u16, month: u8) -> u8 {
    MONTH_DAYS[usize::from(month) - 1]
        + u8::from(month == 2 && days_before_year(year + 1) - days_before_year(year) == 366)
}

pub(crate) fn civil_micros(clock: LocalClock) -> Result<i64, ClockIssue> {
    let time = clock.time;
    if !time.is_valid() || clock.microsecond >= MICROS_PER_SECOND as u32 {
        return Err(ClockIssue::InvalidLocal);
    }
    let day = days_before_year(time.year) - EPOCH_DAY
        + (1..time.month)
            .map(|month| i64::from(month_days(time.year, month)))
            .sum::<i64>()
        + i64::from(time.day - 1);
    let second = i64::from(time.hour) * 3600 + i64::from(time.minute) * 60 + i64::from(time.second);
    // Valid Gregorian years 1–9999 and within-day fields fit comfortably in i64.
    Ok(day * MICROS_PER_DAY + second * MICROS_PER_SECOND + i64::from(clock.microsecond))
}

pub(crate) fn civil_clock(micros: i64) -> Result<LocalClock, ClockIssue> {
    if !utc_in_range(micros) {
        return Err(ClockIssue::OutOfRange);
    }
    let mut day = micros.div_euclid(MICROS_PER_DAY) + EPOCH_DAY;
    let (mut first, mut end) = (1u16, 10_000u16);
    while first + 1 < end {
        let middle = first + (end - first) / 2;
        if days_before_year(middle) <= day {
            first = middle;
        } else {
            end = middle;
        }
    }
    day -= days_before_year(first);
    let mut month = 1;
    while day >= i64::from(month_days(first, month)) {
        day -= i64::from(month_days(first, month));
        month += 1;
    }
    let second = micros.rem_euclid(MICROS_PER_DAY) / MICROS_PER_SECOND;
    Ok(LocalClock {
        time: LocalTimestamp {
            year: first,
            month,
            day: day as u8 + 1,
            hour: (second / 3600) as u8,
            minute: (second / 60 % 60) as u8,
            second: (second % 60) as u8,
        },
        microsecond: micros.rem_euclid(MICROS_PER_SECOND) as u32,
    })
}

fn offset_micros(minutes: i16) -> Result<i64, ClockIssue> {
    if !(-1439..=1439).contains(&minutes) {
        return Err(ClockIssue::InvalidOffset);
    }
    Ok(i64::from(minutes) * MINUTE)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Offset {
    pub(crate) minutes: i16,
    pub(crate) daylight: Option<bool>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Transition {
    pub(crate) utc: i64,
    pub(crate) offset: Offset,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RuleIssue {
    UnknownZone,
    Unavailable,
    OutOfRange,
    InvalidRule,
}

/// A bounded UTC timeline. Each transition begins the new offset's half-open period.
pub(crate) struct Rules {
    coverage: Range<i64>,
    initial: Offset,
    transitions: Vec<Transition>,
}

impl Rules {
    pub(crate) fn new(
        coverage: Range<i64>,
        initial: Offset,
        transitions: Vec<Transition>,
    ) -> Result<Self, RuleIssue> {
        if !utc_in_range(coverage.start)
            || coverage.start >= coverage.end
            || coverage.end > UTC_END
            || offset_micros(initial.minutes).is_err()
            || transitions.iter().any(|change| {
                change.utc <= coverage.start
                    || change.utc >= coverage.end
                    || offset_micros(change.offset.minutes).is_err()
            })
            || transitions
                .windows(2)
                .any(|pair| pair[0].utc >= pair[1].utc)
        {
            return Err(RuleIssue::InvalidRule);
        }
        Ok(Self {
            coverage,
            initial,
            transitions,
        })
    }

    /// Returns the offset at an instant and the exclusive end of that period.
    pub(crate) fn period(&self, utc: i64) -> Option<(Offset, i64)> {
        if !self.coverage.contains(&utc) {
            return None;
        }
        let next = self.transitions.partition_point(|change| change.utc <= utc);
        let offset = next
            .checked_sub(1)
            .map_or(self.initial, |index| self.transitions[index].offset);
        let end = self
            .transitions
            .get(next)
            .map_or(self.coverage.end, |change| change.utc);
        Some((offset, end))
    }

    pub(crate) fn candidates(&self, local: i64) -> Result<Vec<Candidate>, RuleIssue> {
        if !utc_in_range(local) {
            return Err(RuleIssue::OutOfRange);
        }
        // Without the surrounding UTC window, zero matches could just mean incomplete rules.
        let max_shift = 1439 * MINUTE;
        if self.coverage.start > (local - max_shift).max(MIN_UTC_MICROS)
            || self.coverage.end <= (local + max_shift).min(MAX_UTC_MICROS)
        {
            return Err(RuleIssue::OutOfRange);
        }
        let mut offsets = Vec::new();
        for offset in
            std::iter::once(self.initial).chain(self.transitions.iter().map(|change| change.offset))
        {
            if !offsets.contains(&offset.minutes) {
                offsets.push(offset.minutes);
            }
        }
        let mut candidates = Vec::new();
        for minutes in offsets {
            let utc = local - i64::from(minutes) * MINUTE;
            if let Some((actual, _)) = self.period(utc)
                && utc + i64::from(actual.minutes) * MINUTE == local
            {
                candidates.push(Candidate {
                    utc,
                    offset: actual,
                });
            }
        }
        candidates.sort_unstable_by_key(|candidate| candidate.utc);
        candidates.dedup_by_key(|candidate| candidate.utc);
        Ok(candidates)
    }
}

pub(crate) type Zone = (ZoneKind, String);

pub(crate) trait RuleProvider {
    /// Supply enough surrounding UTC rules to resolve a wall time in the given local year.
    fn rules(&self, zone: &Zone, local_year: u16) -> Result<Rules, RuleIssue>;
}

#[derive(Clone, Copy)]
pub(crate) struct ZoneEvidence<'a> {
    pub(crate) zone: &'a Zone,
    /// True only when evidence ties this zone to the event itself.
    pub(crate) confirmed: bool,
}

pub(crate) struct Evidence<'a> {
    pub(crate) utc: Option<i64>,
    pub(crate) offset: Option<i16>,
    pub(crate) zone: Option<ZoneEvidence<'a>>,
    pub(crate) source: TimeSource,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Candidate {
    pub(crate) utc: i64,
    pub(crate) offset: Offset,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Resolution {
    Known,
    Estimated,
    Unspecified,
    Unavailable(RuleIssue),
    Repeated(Vec<Candidate>),
    Nonexistent,
    Conflict,
}

pub(crate) struct Resolved {
    pub(crate) endpoint: Endpoint,
    pub(crate) resolution: Resolution,
}

pub(crate) fn resolve(
    local: LocalClock,
    precision: Precision,
    evidence: Evidence<'_>,
    provider: &impl RuleProvider,
) -> Result<Resolved, ClockIssue> {
    let civil = civil_micros(local)?;
    let unit = match precision {
        Precision::Second => MICROS_PER_SECOND,
        Precision::Millisecond => 1000,
        Precision::Microsecond => 1,
    };
    if evidence.utc.is_some_and(|utc| !utc_in_range(utc)) {
        return Err(ClockIssue::OutOfRange);
    }
    if civil % unit != 0 || evidence.utc.is_some_and(|utc| utc % unit != 0) {
        return Err(ClockIssue::InvalidPrecision);
    }
    if evidence.zone.is_some_and(|zone| {
        let name = &zone.zone.1;
        name.trim().is_empty() || name.contains('\0') || name.len() > 255
    }) {
        return Err(ClockIssue::InvalidZone);
    }
    let from_offset = evidence
        .offset
        .map(offset_micros)
        .transpose()?
        .map(|shift| civil - shift);
    if from_offset.is_some_and(|utc| !utc_in_range(utc)) {
        return Err(ClockIssue::OutOfRange);
    }
    let mut endpoint = Endpoint {
        local: Some(local),
        utc_micros: None,
        offset_minutes: evidence.offset,
        zone: evidence
            .zone
            .filter(|zone| zone.confirmed)
            .map(|zone| zone.zone.clone()),
        daylight: None,
        precision,
        source: evidence.source,
    };
    let resolution = if from_offset
        .zip(evidence.utc)
        .is_some_and(|(from_offset, direct)| from_offset != direct)
    {
        Resolution::Conflict
    } else if let Some(utc) = evidence.utc.or(from_offset) {
        let delta = civil - utc;
        let minutes = i16::try_from(delta / MINUTE)
            .ok()
            .filter(|&minutes| offset_micros(minutes).is_ok_and(|shift| delta == shift));
        let supported = evidence
            .zone
            .filter(|zone| zone.confirmed)
            .and_then(|zone| provider.rules(zone.zone, local.time.year).ok()?.period(utc));
        if minutes.is_none() || supported.is_some_and(|(offset, _)| Some(offset.minutes) != minutes)
        {
            Resolution::Conflict
        } else {
            endpoint.utc_micros = Some(utc);
            endpoint.offset_minutes = minutes;
            endpoint.daylight = supported.and_then(|(offset, _)| offset.daylight);
            if matches!(evidence.source, TimeSource::Estimated) {
                Resolution::Estimated
            } else {
                Resolution::Known
            }
        }
    } else if let Some(zone) = evidence.zone {
        match provider
            .rules(zone.zone, local.time.year)
            .and_then(|rules| rules.candidates(civil))
        {
            Ok(candidates) => match candidates.as_slice() {
                [] => Resolution::Nonexistent,
                [candidate] => {
                    endpoint.utc_micros = Some(candidate.utc);
                    endpoint.offset_minutes = Some(candidate.offset.minutes);
                    endpoint.daylight = candidate.offset.daylight;
                    endpoint.zone = Some(zone.zone.clone());
                    if zone.confirmed && !matches!(evidence.source, TimeSource::Estimated) {
                        Resolution::Known
                    } else {
                        endpoint.source = TimeSource::Estimated;
                        Resolution::Estimated
                    }
                }
                _ => Resolution::Repeated(candidates),
            },
            Err(issue) => Resolution::Unavailable(issue),
        }
    } else {
        Resolution::Unspecified
    };
    Ok(Resolved {
        endpoint,
        resolution,
    })
}
