#![cfg(windows)]
#![allow(
    dead_code,
    reason = "The timing integration target imports internal production modules"
)]

#[path = "../src/collection/mod.rs"]
pub mod collection;
#[path = "../src/storage/mod.rs"]
mod storage;
#[path = "../src/timing/mod.rs"]
mod timing;
pub use steam_playtime_atlas::lifecycle;
pub(crate) use storage::{domain, schema};
pub(crate) use timing::clock;
#[path = "support/stat_records.rs"]
mod samples;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "support/clock.rs"]
mod synthetic_clock;
#[path = "support/storage.rs"]
mod vault;
#[path = "support/writer.rs"]
mod writer;

use clock::{Evidence, RuleProvider, civil_micros, resolve};
use domain::{Game, NameOrigin, Precision, TimeSource};
use samples::{A, B, HOUR, SECOND, record, timed};
use std::collections::BTreeMap;
use std::io;
use synthetic_clock::{FALL, SPRING, SyntheticRules, local, z};
use timing::days::{Allocation, Calendar, Daily, LocalDate, Period, allocate};
use timing::snapshot::{self, Record, Span, TimeValue, Uncertainty};
use timing::totals::{Filters, calculate};

fn date(year: u16, month: u8, day: u8) -> LocalDate {
    LocalDate { year, month, day }
}
fn at(year: u16, month: u8, day: u8, hour: u8, minute: u8) -> i64 {
    civil_micros(local(year, month, day, hour, minute)).unwrap()
}
fn micros(day: &Daily, date: LocalDate) -> i64 {
    day.days.get(&date).map_or(0, |day| day.micros)
}
fn process(rows: &[Record], calendar: &Calendar) -> Allocation {
    let totals = calculate(rows, &Filters::default()).unwrap();
    let days = allocate(&totals, calendar).unwrap();
    for (day, total) in std::iter::once((&days.global, totals.global.micros)).chain(
        days.apps
            .iter()
            .map(|(id, day)| (day, totals.apps[id].micros)),
    ) {
        assert_eq!(
            day.days.values().map(|value| value.micros).sum::<i64>()
                + day.unknown_micros
                + day.conflict_micros,
            total
        );
    }
    days
}
fn scope(start: i64, end: i64, minutes: i16) -> Calendar {
    Calendar {
        shared: vec![Period::fixed(Span { start, end }, minutes)],
        ..Calendar::default()
    }
}

#[test]
fn m4f_01_ordinary_midnight_preserves_the_whole_session() {
    let d = at(2032, 1, 2, 0, 0);
    let (start, end) = (
        d + 11 * HOUR + 30 * 60 * SECOND,
        d + 18 * HOUR + 30 * 60 * SECOND,
    );
    let rows = [timed(1, A, start, end)];
    let answer = process(&rows, &scope(start, end, 600));
    assert_eq!(rows.len(), 1);
    assert_eq!(micros(&answer.global, date(2032, 1, 2)), 9000 * SECOND);
    assert_eq!(micros(&answer.global, date(2032, 1, 3)), 16200 * SECOND);
    assert_eq!(answer.global.unknown_micros, 0);
    println!("M4F-01 sessions=1 total_s=25200 day_seconds=9000,16200 unallocated=0");
}

#[test]
fn m4f_02_a_twenty_six_hour_session_is_preserved() {
    let start = at(2032, 1, 2, 0, 0);
    let end = start + 26 * HOUR;
    let answer = process(&[timed(1, A, start, end)], &scope(start, end, 600));
    assert_eq!(micros(&answer.global, date(2032, 1, 2)), 50400 * SECOND);
    assert_eq!(micros(&answer.global, date(2032, 1, 3)), 43200 * SECOND);
    assert_eq!(answer.global.unknown_micros, 0);
    println!("M4F-02 total_s=93600 day_seconds=50400,43200");
}

#[test]
fn m4f_03_leap_day_and_year_boundaries_are_half_open() {
    let start = at(2024, 2, 29, 0, 0) - SECOND;
    let end = at(2024, 3, 1, 0, 0);
    let leap = process(&[timed(1, A, start, end)], &scope(start, end, 0));
    assert_eq!(micros(&leap.global, date(2024, 2, 28)), SECOND);
    assert_eq!(micros(&leap.global, date(2024, 2, 29)), 86400 * SECOND);
    assert!(!leap.global.days.contains_key(&date(2024, 3, 1)));
    let edge = at(2025, 1, 1, 0, 0);
    let year = process(
        &[timed(2, A, edge - SECOND, edge)],
        &scope(edge - SECOND, edge, 0),
    );
    assert_eq!(micros(&year.global, date(2024, 12, 31)), SECOND);
    assert!(!year.global.days.contains_key(&date(2025, 1, 1)));
    println!("M4F-03 leap_seconds=1,86400 next_day=0 new_year_endpoint=0");
}

fn z_calendar(start: i64, end: i64) -> Calendar {
    let zone = z();
    Calendar {
        shared: Period::from_rules(
            Span { start, end },
            &zone,
            &SyntheticRules.rules(&zone, 2024).unwrap(),
        ),
        ..Calendar::default()
    }
}

#[test]
fn m4f_04_dst_days_have_their_actual_lengths() {
    for (start, end, day, micros_for_day) in [
        (
            SPRING - 2 * HOUR,
            SPRING + 21 * HOUR,
            date(2024, 3, 10),
            23 * HOUR,
        ),
        (
            FALL - 2 * HOUR,
            FALL + 23 * HOUR,
            date(2024, 11, 3),
            25 * HOUR,
        ),
    ] {
        let answer = process(&[timed(1, A, start, end)], &z_calendar(start, end));
        assert_eq!(answer.global.days.len(), 1);
        assert_eq!(micros(&answer.global, day), micros_for_day);
        assert_eq!(answer.global.days[&day].contexts.len(), 2);
    }
    println!("M4F-04 spring_day_s=82800 fall_day_s=90000");
}

#[test]
fn m4f_05_same_clock_fold_and_spring_gap_are_single_hours() {
    for (edge, day) in [(SPRING, date(2024, 3, 10)), (FALL, date(2024, 11, 3))] {
        let (start, end) = (edge - HOUR / 2, edge + HOUR / 2);
        let rows = [
            timed(1, A, start, end),
            record(2, A, TimeValue::Unknown(Uncertainty::UtcUnresolved)),
        ];
        let answer = process(&rows, &z_calendar(start, end));
        assert_eq!(micros(&answer.global, day), HOUR);
        assert_eq!(answer.global.unknown_micros, 0);
    }
    println!("M4F-05 spring_s=3600 fold_s=3600 ambiguous_nonformal=1");
}

#[test]
fn m4f_06_known_switch_splits_but_unknown_switch_preserves_total() {
    let day = at(2032, 1, 2, 0, 0);
    let edge = day + 14 * HOUR;
    let (start, end) = (edge - HOUR / 2, edge + 3 * HOUR / 2);
    let entries = [timed(1, A, start, end)];
    let calendar = Calendar {
        shared: vec![
            Period::fixed(Span { start, end: edge }, 600),
            Period::fixed(Span { start: edge, end }, 540),
        ],
        ..Calendar::default()
    };
    let known = process(&entries, &calendar);
    assert_eq!(micros(&known.global, date(2032, 1, 2)), 5400 * SECOND);
    assert_eq!(micros(&known.global, date(2032, 1, 3)), 1800 * SECOND);
    let unknown = process(&entries, &Calendar::default());
    assert_eq!(unknown.global.unknown_micros, 7200 * SECOND);
    assert!(unknown.global.days.is_empty());
    println!("M4F-06 known_day_s=5400,1800 unknown_switch_unallocated_s=7200");
}

#[test]
fn m4f_07_a_date_conflict_is_deduplicated_and_can_be_filtered() {
    let start = at(2032, 1, 2, 14, 0);
    let span = Span {
        start,
        end: start + HOUR,
    };
    let mut rows = [
        timed(1, A, span.start, span.end),
        timed(2, B, span.start, span.end),
    ];
    let calendar = Calendar {
        sessions: BTreeMap::from([
            (rows[0].row.id, vec![Period::fixed(span, 600)]),
            (rows[1].row.id, vec![Period::fixed(span, 540)]),
        ]),
        ..Calendar::default()
    };
    let answer = process(&rows, &calendar);
    assert_eq!(micros(&answer.apps[&A], date(2032, 1, 3)), HOUR);
    assert_eq!(micros(&answer.apps[&B], date(2032, 1, 2)), HOUR);
    assert_eq!(answer.global.conflict_micros, HOUR);
    assert_eq!(answer.global.unknown_micros, 0);
    rows[1].row.presentation.excluded = true;
    let excluded = process(&rows, &calendar);
    assert_eq!(micros(&excluded.global, date(2032, 1, 3)), HOUR);
    assert_eq!(excluded.global.conflict_micros, 0);
    println!("M4F-07 each_app_s=3600 once_conflict_s=3600 after_exclusion_s=3600");
}

#[test]
fn m4f_08_skipped_and_repeated_dates_and_reopened_history() -> io::Result<()> {
    let edge = at(2032, 1, 2, 12, 0);
    let span = Span {
        start: edge - HOUR,
        end: edge + HOUR,
    };
    for change in [720, -720] {
        let rows = [
            timed(1, A, span.start, span.end),
            timed(2, B, edge, span.end),
        ];
        let calendar = Calendar {
            sessions: BTreeMap::from([(
                rows[0].row.id,
                vec![
                    Period::fixed(
                        Span {
                            start: span.start,
                            end: edge,
                        },
                        -change,
                    ),
                    Period::fixed(
                        Span {
                            start: edge,
                            end: span.end,
                        },
                        change,
                    ),
                ],
            )]),
            ..Calendar::default()
        };
        let answer = process(&rows, &calendar);
        assert_eq!(answer.global.unknown_micros, 0);
        assert_eq!(answer.apps[&B].unknown_micros, HOUR);
        if change > 0 {
            assert_eq!(micros(&answer.global, date(2032, 1, 1)), HOUR);
            assert_eq!(micros(&answer.global, date(2032, 1, 3)), HOUR);
            assert!(!answer.global.days.contains_key(&date(2032, 1, 2)));
        } else {
            let day = date(2032, 1, 2);
            assert_eq!(micros(&answer.global, day), 2 * HOUR);
            assert_eq!(answer.global.days[&day].contexts.len(), 2);
        }
    }
    let vault = vault::Fixture::new()?;
    let mut store = vault.initial();
    store
        .insert_game(&Game {
            app: A,
            known_name: Some(("XXGame".into(), NameOrigin::Manifest)),
            alias: None,
        })
        .unwrap();
    let endpoint = |hour| {
        resolve(
            local(2032, 1, 2, hour, 0),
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
    };
    let mut original = writer::original([13; 16]);
    original.values.start = Some(endpoint(23));
    let finish = local(2032, 1, 3, 0, 0);
    original.values.end = Some(
        resolve(
            finish,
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
        .endpoint,
    );
    store.append_original(&original).unwrap();
    let archive_start = original.values.start.as_ref().unwrap().utc_micros.unwrap();
    let archive_end = original.values.end.as_ref().unwrap().utc_micros.unwrap();
    drop(store);
    let mut reopened = schema::Store::open_read_only(&vault.parent()).unwrap();
    let snapshot = snapshot::read(&mut reopened, archive_end, None, &BTreeMap::new(), 16).unwrap();
    let entry = &snapshot.archived[0].row.values;
    assert!(entry.start == original.values.start && entry.end == original.values.end);
    // Another viewer would call this UTC+08. Only the archive-scoped evidence is used.
    assert_eq!(
        synthetic_clock::fixed(archive_start, 480)
            .unwrap()
            .time
            .hour,
        21
    );
    let context = scope(archive_start, archive_end, 600);
    let allocated = process(&snapshot.archived, &context);
    assert_eq!(micros(&allocated.global, date(2032, 1, 2)), HOUR);
    assert_eq!(
        process(&snapshot.archived, &Calendar::default())
            .global
            .unknown_micros,
        HOUR
    );
    println!(
        "M4F-08 skipped_date=1 repeated_date_contexts=2 covered_unknown_global_s=0 reopened_s=3600 missing_proof_s=3600"
    );
    Ok(())
}
