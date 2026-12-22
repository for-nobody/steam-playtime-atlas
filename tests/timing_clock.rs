#![cfg(windows)]
#![allow(
    dead_code,
    reason = "The native integration target imports internal timing and storage types"
)]

#[path = "../src/timing/clock.rs"]
mod clock;
#[path = "../src/collection/mod.rs"]
pub mod collection;
#[path = "../src/storage/domain.rs"]
pub(crate) mod domain;
mod storage {
    pub(crate) use super::domain;
}
#[path = "support/clock.rs"]
mod fixtures;

use clock::windows::WindowsRules;
use clock::{
    ClockIssue, Evidence, Resolution, RuleIssue, RuleProvider, ZoneEvidence, civil_clock,
    civil_micros, resolve,
};
use domain::{MAX_UTC_MICROS, MIN_UTC_MICROS, Precision, TimeSource, ZoneKind};
use fixtures::{FALL, SPRING, SyntheticRules, local, z};

const HOUR: i64 = 3_600_000_000;
const SECOND: Precision = Precision::Second;

fn observed(offset: Option<i16>) -> Evidence<'static> {
    Evidence {
        utc: None,
        offset,
        zone: None,
        source: TimeSource::Observed,
    }
}

#[test]
fn m4a_01_fixed_evidence_stays_fixed_across_view_contexts() {
    let clock = local(2024, 6, 15, 22, 0);
    let resolved = resolve(clock, SECOND, observed(Some(600)), &SyntheticRules).unwrap();
    let saved = resolved.endpoint.clone();
    assert_eq!(resolved.resolution, Resolution::Known);
    let utc = saved.utc_micros.unwrap();
    assert_eq!(utc, 1_718_452_800_000_000);
    assert_eq!(fixtures::fixed(utc, 600).unwrap().time.hour, 22);
    assert_eq!(fixtures::fixed(utc, 480).unwrap().time.hour, 20);
    assert!(saved.local.unwrap() == clock && saved.offset_minutes == Some(600));
    assert!(matches!(saved.source, TimeSource::Observed));
    assert_eq!(saved.local.unwrap().time.hour, 22);
    println!("M4A-01 saved_hour=22 offset_minutes=600 utc_hour=12 other_view_hour=20");
}

#[test]
fn m4a_02_subhour_offsets_cross_calendar_boundaries() {
    for (event, offset, expected) in [
        (local(2024, 3, 1, 0, 10), 345, local(2024, 2, 29, 18, 25)),
        (local(2023, 12, 31, 23, 30), -210, local(2024, 1, 1, 3, 0)),
    ] {
        let resolved = resolve(event, SECOND, observed(Some(offset)), &SyntheticRules).unwrap();
        assert!(civil_clock(resolved.endpoint.utc_micros.unwrap()).unwrap() == expected);
    }
    println!("M4A-02 leap_day_utc=18:25 new_year_utc=03:00");
}

#[test]
fn m4a_03_fall_back_can_only_be_selected_by_matching_evidence() {
    let zone = z();
    let evidence = |offset| Evidence {
        zone: Some(ZoneEvidence {
            zone: &zone,
            confirmed: true,
        }),
        ..observed(offset)
    };
    let wall = local(2024, 11, 3, 1, 30);
    let ambiguous = resolve(wall, SECOND, evidence(None), &SyntheticRules).unwrap();
    let Resolution::Repeated(candidates) = ambiguous.resolution else {
        panic!("expected a fold")
    };
    assert!(ambiguous.endpoint.utc_micros.is_none());
    assert_eq!(
        candidates
            .iter()
            .map(|candidate| candidate.utc)
            .collect::<Vec<_>>(),
        [1_730_611_800_000_000, 1_730_615_400_000_000]
    );
    for (index, (offset, daylight)) in [(-240, true), (-300, false)].into_iter().enumerate() {
        let selected = resolve(wall, SECOND, evidence(Some(offset)), &SyntheticRules).unwrap();
        assert_eq!(selected.resolution, Resolution::Known);
        assert_eq!(selected.endpoint.utc_micros, Some(candidates[index].utc));
        assert_eq!(selected.endpoint.daylight, Some(daylight));
    }
    assert_eq!(candidates[1].utc - candidates[0].utc, HOUR);
    assert_eq!(
        resolve(wall, SECOND, evidence(Some(-360)), &SyntheticRules)
            .unwrap()
            .resolution,
        Resolution::Conflict
    );
    let resolved_utc = resolve(
        wall,
        SECOND,
        Evidence {
            utc: Some(candidates[1].utc),
            ..evidence(None)
        },
        &SyntheticRules,
    )
    .unwrap();
    assert_eq!(resolved_utc.endpoint.offset_minutes, Some(-300));
    println!("M4A-03 candidates=2 utc_first=05:30 utc_second=06:30 difference_s=3600");
}

#[test]
fn m4a_04_spring_gap_is_not_shifted_and_duration_uses_utc() {
    let zone = z();
    let evidence = |offset| Evidence {
        zone: Some(ZoneEvidence {
            zone: &zone,
            confirmed: true,
        }),
        ..observed(offset)
    };
    let gap_clock = local(2024, 3, 10, 2, 30);
    let gap = resolve(gap_clock, SECOND, evidence(None), &SyntheticRules).unwrap();
    assert_eq!(gap.resolution, Resolution::Nonexistent);
    assert!(gap.endpoint.utc_micros.is_none() && gap.endpoint.local == Some(gap_clock));
    let before = resolve(
        local(2024, 3, 10, 1, 30),
        SECOND,
        evidence(Some(-300)),
        &SyntheticRules,
    )
    .unwrap()
    .endpoint
    .utc_micros
    .unwrap();
    let after = resolve(
        local(2024, 3, 10, 3, 30),
        SECOND,
        evidence(Some(-240)),
        &SyntheticRules,
    )
    .unwrap()
    .endpoint
    .utc_micros
    .unwrap();
    assert_eq!(
        [before, after],
        [1_710_052_200_000_000, 1_710_055_800_000_000]
    );
    assert_eq!(after - before, HOUR);
    let rules = SyntheticRules.rules(&zone, 2024).unwrap();
    assert_eq!(
        rules
            .period(SPRING - 1)
            .map(|(offset, end)| (offset.minutes, end)),
        Some((-300, SPRING))
    );
    assert_eq!(
        rules
            .period(SPRING)
            .map(|(offset, end)| (offset.minutes, end)),
        Some((-240, FALL))
    );
    assert_eq!(rules.period(FALL).unwrap().0.minutes, -300);
    println!("M4A-04 candidates_gap=0 utc_start=06:30 utc_end=07:30 duration_s=3600");
}

#[test]
fn m4a_05_missing_assumed_and_unavailable_rules_keep_the_wall_clock() {
    let wall = local(2024, 5, 1, 12, 0);
    let unspecified = resolve(wall, SECOND, observed(None), &SyntheticRules).unwrap();
    assert_eq!(unspecified.resolution, Resolution::Unspecified);
    let zone = z();
    let assumed = resolve(
        wall,
        SECOND,
        Evidence {
            zone: Some(ZoneEvidence {
                zone: &zone,
                confirmed: false,
            }),
            ..observed(None)
        },
        &SyntheticRules,
    )
    .unwrap();
    assert_eq!(assumed.resolution, Resolution::Estimated);
    assert!(matches!(assumed.endpoint.source, TimeSource::Estimated));
    assert!(assumed.endpoint.utc_micros.is_some());
    let windows = WindowsRules::default();
    assert_eq!(
        windows.rules(&zone, 2024).err(),
        Some(RuleIssue::UnknownZone)
    );
    for (name, failure) in [
        ("Other", RuleIssue::UnknownZone),
        ("Unavailable", RuleIssue::Unavailable),
    ] {
        let selected = (ZoneKind::Iana, name.into());
        let outcome = resolve(
            wall,
            SECOND,
            Evidence {
                zone: Some(ZoneEvidence {
                    zone: &selected,
                    confirmed: true,
                }),
                ..observed(None)
            },
            &SyntheticRules,
        )
        .unwrap();
        assert_eq!(outcome.resolution, Resolution::Unavailable(failure));
        assert!(outcome.endpoint.utc_micros.is_none() && outcome.endpoint.local == Some(wall));
        assert!(matches!(outcome.endpoint.precision, Precision::Second));
    }
    assert!(unspecified.endpoint.utc_micros.is_none() && unspecified.endpoint.local == Some(wall));
    assert!(assumed.endpoint.local == Some(wall));
    println!("M4A-05 unspecified=1 estimated=1 unavailable=2 unsupported_naming=1");
}

#[test]
fn m4a_06_invalid_inputs_and_conflicting_evidence_are_explicit() {
    let wall = local(1970, 1, 1, 0, 0);
    let conflicting = resolve(
        wall,
        SECOND,
        Evidence {
            utc: Some(0),
            ..observed(Some(60))
        },
        &SyntheticRules,
    )
    .unwrap();
    assert_eq!(conflicting.resolution, Resolution::Conflict);
    assert!(conflicting.endpoint.utc_micros.is_none());
    assert_eq!(
        resolve(
            local(2023, 2, 29, 0, 0),
            SECOND,
            observed(None),
            &SyntheticRules
        )
        .err(),
        Some(ClockIssue::InvalidLocal)
    );
    assert_eq!(
        resolve(wall, SECOND, observed(Some(1440)), &SyntheticRules).err(),
        Some(ClockIssue::InvalidOffset)
    );
    assert_eq!(
        resolve(
            wall,
            SECOND,
            Evidence {
                utc: Some(i64::MAX),
                ..observed(None)
            },
            &SyntheticRules
        )
        .err(),
        Some(ClockIssue::OutOfRange)
    );
    assert_eq!(
        resolve(
            local(1, 1, 1, 0, 0),
            SECOND,
            observed(Some(1)),
            &SyntheticRules
        )
        .err(),
        Some(ClockIssue::OutOfRange)
    );
    assert_eq!(
        resolve(
            domain::LocalClock {
                microsecond: u32::MAX,
                ..wall
            },
            Precision::Microsecond,
            observed(None),
            &SyntheticRules
        )
        .err(),
        Some(ClockIssue::InvalidLocal)
    );
    println!("M4A-06 conflict=1 invalid_date=1 invalid_offset=1 out_of_range=2 invalid_fraction=1");
}

#[test]
fn m4a_07_round_trips_at_its_declared_precision() {
    for value in [
        MIN_UTC_MICROS,
        -1_000_001,
        -1,
        0,
        1,
        1_000_001,
        MAX_UTC_MICROS,
    ] {
        assert_eq!(civil_micros(civil_clock(value).unwrap()).unwrap(), value);
    }
    let mut values = Vec::new();
    for (instant, precision) in [
        (0, SECOND),
        (-1_000, Precision::Millisecond),
        (-1, Precision::Microsecond),
        (1, Precision::Microsecond),
    ] {
        let wall = civil_clock(instant).unwrap();
        let result = resolve(wall, precision, observed(Some(0)), &SyntheticRules).unwrap();
        assert!(result.endpoint.precision == precision && result.endpoint.local == Some(wall));
        assert_eq!(result.endpoint.utc_micros, Some(instant));
        values.push(result.endpoint.utc_micros.unwrap());
    }
    assert_eq!(values[3] - values[2], 2);
    assert_eq!(
        resolve(
            civil_clock(1).unwrap(),
            SECOND,
            observed(Some(0)),
            &SyntheticRules
        )
        .err(),
        Some(ClockIssue::InvalidPrecision)
    );
    println!("M4A-07 civil_roundtrips=7 precision_roundtrips=4 epoch_difference_us=2");
}

#[test]
fn m4a_08_windows_named_year_rules() {
    let provider = WindowsRules::default();
    let eastern = (ZoneKind::Windows, "Eastern Standard Time".into());
    let eastern_evidence = || Evidence {
        zone: Some(ZoneEvidence {
            zone: &eastern,
            confirmed: true,
        }),
        ..observed(None)
    };
    for (month, utc_hour, offset, daylight) in [(1, 17, -300, false), (7, 16, -240, true)] {
        let resolved = resolve(
            local(2024, month, 15, 12, 0),
            SECOND,
            eastern_evidence(),
            &provider,
        )
        .unwrap();
        assert_eq!(resolved.resolution, Resolution::Known);
        assert_eq!(resolved.endpoint.offset_minutes, Some(offset));
        assert_eq!(resolved.endpoint.daylight, Some(daylight));
        assert_eq!(
            civil_clock(resolved.endpoint.utc_micros.unwrap())
                .unwrap()
                .time
                .hour,
            utc_hour
        );
    }
    let fall = resolve(
        local(2024, 11, 3, 1, 30),
        SECOND,
        eastern_evidence(),
        &provider,
    )
    .unwrap();
    assert!(matches!(fall.resolution, Resolution::Repeated(candidates) if candidates.len() == 2));
    let spring = resolve(
        local(2024, 3, 10, 2, 30),
        SECOND,
        eastern_evidence(),
        &provider,
    )
    .unwrap();
    assert_eq!(spring.resolution, Resolution::Nonexistent);
    let disabled = resolve(
        local(2024, 7, 15, 12, 0),
        SECOND,
        eastern_evidence(),
        &WindowsRules {
            disable_daylight: true,
        },
    )
    .unwrap();
    assert_eq!(disabled.endpoint.offset_minutes, Some(-300));

    for (name, wall, utc, offset) in [
        (
            "New Zealand Standard Time",
            local(2024, 1, 1, 0, 0),
            local(2023, 12, 31, 11, 0),
            780,
        ),
        (
            "New Zealand Standard Time",
            local(2024, 7, 1, 12, 0),
            local(2024, 7, 1, 0, 0),
            720,
        ),
        (
            "Nepal Standard Time",
            local(2024, 1, 1, 0, 0),
            local(2023, 12, 31, 18, 15),
            345,
        ),
    ] {
        let zone = (ZoneKind::Windows, name.into());
        let actual = resolve(
            wall,
            SECOND,
            Evidence {
                zone: Some(ZoneEvidence {
                    zone: &zone,
                    confirmed: true,
                }),
                ..observed(None)
            },
            &provider,
        )
        .unwrap();
        assert_eq!(actual.endpoint.offset_minutes, Some(offset));
        assert!(civil_clock(actual.endpoint.utc_micros.unwrap()).unwrap() == utc);
    }
    println!(
        "M4A-08 source=win32_named_year_rules winter_utc=17:00 summer_utc=16:00 fold=2 gap=0 disabled=1 cross_year=2 subhour=1"
    );
}
