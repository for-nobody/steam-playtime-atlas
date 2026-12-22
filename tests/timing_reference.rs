#![cfg(windows)]
#![allow(
    dead_code,
    reason = "The integration target imports internal production modules"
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
#[path = "support/fixtures.rs"]
pub mod fixtures;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "support/stat_records.rs"]
mod stat_records;
#[path = "support/clock.rs"]
mod synthetic_clock;
#[path = "support/timing_store.rs"]
mod timing_store;
#[path = "support/storage.rs"]
mod vault;

use collection::app_names::NameInputs;
use collection::dual_logs::ReadLimits;
use collection::log_events::AppIdentity;
use fixtures::{Fixture, Scenario};
use schema::Store;
use schema::history::{AppPolicyEdit, RevisionChange, RevisionEdit};
use stat_records::{A, B, C, HOUR, SECOND, timed};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::process::Command;
use synthetic_clock::{FALL, SPRING, SyntheticRules, z};
use timing::days::{Assignment, Calendar, Daily, LocalDate, Period, allocate};
use timing::pipeline::{Query, Statistics, SyncOptions, SyncResult, query, sync};
use timing::snapshot::{Record, Span};
use timing::totals::{Choice, Filters, Union, calculate};

const BASE: i64 = 1_956_663_000_000_000;
const D: LocalDate = day(2032, 1, 2);
const NEXT: LocalDate = day(2032, 1, 3);
const APPS: [AppIdentity; 3] = [A, B, C];
const K01: [(AppIdentity, i64, i64); 5] = [
    (A, 0, 3600),
    (B, 900, 2700),
    (C, 2400, 4200),
    (A, 3900, 3903),
    (B, 4320, 4320),
];
const PREVIOUS: &str = "Steam Root/logs/gameprocess_log.previous.txt";
const CURRENT: &str = "Steam Root/logs/gameprocess_log.txt";
const K_PREVIOUS: &str = concat!(
    "[2032-01-02 23:30:00] AppID 81000101 adding PID 4101\r\n",
    "[2032-01-02 23:45:00] AppID 81000102 adding PID 4102\r\n",
);
const K_CURRENT: &str = concat!(
    "[2032-01-03 00:10:00] AppID 81000103 adding PID 4103\r\n",
    "[2032-01-03 00:15:00] AppID 81000102 no longer tracking PID 4102\r\n",
    "[2032-01-03 00:15:00] Remove 81000102 from running list\r\n",
    "[2032-01-03 00:30:00] AppID 81000101 no longer tracking PID 4101\r\n",
    "[2032-01-03 00:30:00] Remove 81000101 from running list\r\n",
    "[2032-01-03 00:35:00] AppID 81000101 adding PID 4101\r\n",
    "[2032-01-03 00:35:03] AppID 81000101 no longer tracking PID 4101\r\n",
    "[2032-01-03 00:35:03] Remove 81000101 from running list\r\n",
    "[2032-01-03 00:40:00] AppID 81000103 no longer tracking PID 4103\r\n",
    "[2032-01-03 00:40:00] Remove 81000103 from running list\r\n",
    "[2032-01-03 00:42:00] AppID 81000102 adding PID 4102\r\n",
    "[2032-01-03 00:42:00] AppID 81000102 no longer tracking PID 4102\r\n",
);
const K_REMOVE: &str = "[2032-01-03 00:42:00] Remove 81000102 from running list\r\n";
const G_REMOVE: &str = "[2032-01-02 21:00:00] Remove 81000101 from running list\r\n";

const fn day(year: u16, month: u8, day: u8) -> LocalDate {
    LocalDate { year, month, day }
}

fn k_span(start: i64, end: i64) -> Span {
    Span {
        start: BASE + start * SECOND,
        end: BASE + end * SECOND,
    }
}

fn k_fixture() -> io::Result<Fixture> {
    let mut fixture = Fixture::new(Scenario::F00)?;
    fixture.sandbox.write(PREVIOUS, K_PREVIOUS.as_bytes())?;
    fixture
        .sandbox
        .write(CURRENT, format!("{K_CURRENT}{K_REMOVE}").as_bytes())?;
    Ok(fixture)
}

fn collect(
    parent: &Path,
    source: &Path,
    request: u8,
    limits: ReadLimits,
    batches: u16,
) -> SyncResult {
    sync(
        &SyncOptions {
            local_app_data: parent,
            source: Some(source),
            names: &NameInputs::default(),
            limits,
            request: [request; 16],
            max_batches: NonZeroU16::new(batches).unwrap(),
        },
        &timing_store::context(),
        || false,
    )
    .expect("synthetic source sync")
}

fn inspect(parent: &Path, filters: &Filters) -> Statistics {
    query(
        parent,
        None,
        &Query {
            cutoff_utc: timing_store::ARCHIVE_UTC,
            filters,
            calendar: &Calendar {
                shared: vec![Period::fixed(
                    Span {
                        start: domain::MIN_UTC_MICROS,
                        end: clock::UTC_END,
                    },
                    600,
                )],
                ..Calendar::default()
            },
            live: &BTreeMap::new(),
            page_size: 2,
        },
    )
    .expect("read-only independent reopen")
}

fn k_store() -> io::Result<(Fixture, vault::Fixture)> {
    let fixture = k_fixture()?;
    let vault = vault::Fixture::new()?;
    drop(vault.initial());
    let result = collect(
        &vault.parent(),
        &fixture.sandbox.path("Steam Root")?,
        1,
        ReadLimits::default(),
        32,
    );
    assert_eq!(result.new_originals, 5);
    assert_eq!(result.reviews, 0);
    Ok((fixture, vault))
}

fn daily_seconds(daily: &Daily, date: LocalDate) -> i64 {
    daily.days.get(&date).map_or(0, |day| day.micros / SECOND)
}

fn measures(stats: &Statistics) -> [i64; 9] {
    let apps = APPS.map(|app| {
        stats
            .apps
            .get(&app)
            .map_or(0, |total| total.micros / SECOND)
    });
    [
        apps[0],
        apps[1],
        apps[2],
        apps.iter().sum(),
        stats.global.micros / SECOND,
        daily_seconds(&stats.dates.global, D),
        daily_seconds(&stats.dates.global, NEXT),
        (stats.dates.global.unknown_micros + stats.dates.global.conflict_micros) / SECOND,
        stats.repeated_micros / SECOND,
    ]
}

#[test]
fn m4h_01_k01_retains_five_originals_and_short_details() -> io::Result<()> {
    let (_fixture, vault) = k_store()?;
    let all = inspect(&vault.parent(), &Filters::default());
    assert_eq!(
        (
            all.view.archived.len(),
            all.details.len(),
            all.included_sessions
        ),
        (5, 5, 5)
    );
    for (app, start, end) in K01 {
        assert_eq!(
            all.view
                .archived
                .iter()
                .filter(|row| { row.row.app == app && row.formal() == Some(k_span(start, end)) })
                .count(),
            1
        );
    }
    for (app, first, second) in [(A, 1800, 1803), (B, 900, 900), (C, 0, 1800)] {
        assert_eq!(
            (
                daily_seconds(&all.dates.apps[&app], D),
                daily_seconds(&all.dates.apps[&app], NEXT)
            ),
            (first, second)
        );
    }
    let hidden = inspect(
        &vault.parent(),
        &Filters {
            hide_shorter_than: Some(5 * SECOND),
            ..Filters::default()
        },
    );
    assert_eq!(
        hidden
            .details
            .iter()
            .filter(|entry| entry.display == Choice::Visible)
            .count(),
        3
    );
    assert_eq!(hidden.included_sessions, 5);
    assert_eq!(
        measures(&all),
        [3603, 1800, 1800, 7203, 4200, 1800, 2400, 0, 3003]
    );
    assert_eq!(measures(&all), measures(&hidden));
    println!(
        "M4H-01 originals=5 visible=3 included=5 app_s=3603,1800,1800 sum_s=7203 global_s=4200 day_s=1800,2400 unallocated_s=0 repeated_s=3003"
    );
    Ok(())
}

#[test]
fn m4h_02_k01_excluding_and_restoring_c_changes_totals() -> io::Result<()> {
    let (_fixture, vault) = k_store()?;
    let mut store = Store::open_write(&vault.parent()).unwrap();
    for (request, expected_version, excluded) in [(7, 0, true), (8, 1, false)] {
        store
            .append_app_policy(AppPolicyEdit {
                request: [request; 16],
                app: C,
                expected_version,
                excluded,
                reason: None,
            })
            .unwrap();
        for hide_shorter_than in [None, Some(5 * SECOND)] {
            let stats = inspect(
                &vault.parent(),
                &Filters {
                    hide_shorter_than,
                    ..Filters::default()
                },
            );
            assert_eq!(stats.view.archived.len(), 5);
            let expected = if excluded { (3603, 1803) } else { (4200, 2400) };
            assert_eq!((measures(&stats)[4], measures(&stats)[6]), expected);
        }
    }
    println!("M4H-02 excluded_global_s=3603 second_day_s=1803 restored_s=4200 hide_preserved=true");
    Ok(())
}

#[test]
fn m4h_03_k01_window_clips_before_statistics() -> io::Result<()> {
    let (_fixture, vault) = k_store()?;
    let bounds = k_span(1200, 3000);
    let stats = inspect(
        &vault.parent(),
        &Filters {
            utc_window: Some(bounds.start..bounds.end),
            ..Filters::default()
        },
    );
    assert_eq!((stats.details.len(), stats.included_sessions), (5, 3));
    assert_eq!(
        measures(&stats),
        [1800, 1500, 600, 3900, 1800, 600, 1200, 0, 2100]
    );
    println!(
        "M4H-03 included=3 app_s=1800,1500,600 sum_s=3900 global_s=1800 day_s=600,1200 repeated_s=2100"
    );
    Ok(())
}

#[test]
fn m4h_04_k01_persisted_revision_and_undo() -> io::Result<()> {
    let (_fixture, vault) = k_store()?;
    let before = inspect(&vault.parent(), &Filters::default());
    let a1 = before
        .view
        .archived
        .iter()
        .find(|row| row.formal() == Some(k_span(0, 3600)))
        .unwrap();
    let mut store = Store::open_write(&vault.parent()).unwrap();
    let (original, mut revised) = store.current_session(a1.row.id).unwrap();
    assert_eq!(original, 0);
    let end = revised.end.as_mut().unwrap();
    end.utc_micros = Some(k_span(0, 2100).end);
    end.local = Some(synthetic_clock::local(2032, 1, 3, 0, 5));
    revised.last_reliable = Some(end.clone());
    for (request, expected_revision, change, expected) in [
        (7, 0, RevisionChange::Replace(&revised), (2103, 1503)),
        (8, 1, RevisionChange::Undo, (3603, 3003)),
    ] {
        let revision = store
            .append_revision(RevisionEdit {
                request: [request; 16],
                session: a1.row.id,
                expected_revision,
                change,
                reason: None,
            })
            .unwrap();
        let current = inspect(&vault.parent(), &Filters::default());
        assert_eq!(
            current.view.version,
            u64::try_from(revision.data_version).unwrap()
        );
        let actual = current
            .view
            .archived
            .iter()
            .find(|row| row.row.id == a1.row.id)
            .unwrap();
        assert_eq!(actual.row.revision, expected_revision + 1);
        assert_eq!(current.view.archived.len(), 5);
        assert_eq!(measures(&current)[4], 4200);
        assert_eq!((measures(&current)[0], measures(&current)[8]), expected);
    }
    let first = store.revision(a1.row.id, 1).unwrap();
    assert!(first.before == a1.row.values);
    assert!(first.after == revised);
    println!(
        "M4H-04 revisions=0,1,2 revised_a_s=2103 revised_repeated_s=1503 restored_a_s=3603 restored_repeated_s=3003 global_s=4200"
    );
    Ok(())
}

#[derive(Clone, Copy, Debug)]
struct Truth {
    app: AppIdentity,
    start: i64,
    end: i64,
    // Dates and their UTC boundary come from the fixture, independently of production.
    dates: Option<(i64, LocalDate, LocalDate)>,
    excluded: bool,
}

impl Truth {
    fn present(self, second: i64) -> bool {
        !self.excluded && self.start <= second && second < self.end
    }
}

fn at(span: Span, second: i64) -> bool {
    span.start <= second * SECOND && second * SECOND < span.end
}

fn covered(union: Option<&Union>, second: i64) -> bool {
    union.is_some_and(|union| union.spans.iter().any(|span| at(*span, second)))
}

fn assigned(daily: Option<&Daily>, second: i64) -> Option<Assignment> {
    daily.and_then(|daily| {
        daily
            .slices
            .iter()
            .find(|slice| at(slice.span, second))
            .map(|slice| slice.assignment)
    })
}

// Given the directly specified occupied seconds and dates, compare four independent grids.
fn compare(
    label: &str,
    sample: &[Truth],
    seconds: std::ops::Range<i64>,
    records: &[Record],
    calendar: &Calendar,
) {
    let totals = calculate(records, &Filters::default()).unwrap();
    let daily = allocate(&totals, calendar).unwrap();
    for app in APPS.map(Some).into_iter().chain([None]) {
        let (union, got) = app.map_or((Some(&totals.global), Some(&daily.global)), |app| {
            (totals.apps.get(&app), daily.apps.get(&app))
        });
        let mut by_date = BTreeMap::new();
        let (mut unknown, mut conflict, mut count) = (0, 0, 0);
        for second in seconds.clone() {
            let mut active = false;
            let mut dates = BTreeSet::new();
            for interval in sample
                .iter()
                .filter(|entry| app.is_none_or(|app| entry.app == app) && entry.present(second))
            {
                active = true;
                if let Some((edge, before, after)) = interval.dates {
                    dates.insert(if second < edge { before } else { after });
                }
            }
            let expected = if !active {
                None
            } else {
                count += 1;
                Some(match dates.len() {
                    0 => {
                        unknown += 1;
                        Assignment::Unknown
                    }
                    1 => {
                        let date = *dates.first().unwrap();
                        *by_date.entry(date).or_insert(0) += 1;
                        Assignment::Date(date)
                    }
                    _ => {
                        conflict += 1;
                        Assignment::Conflict
                    }
                })
            };
            assert_eq!(
                covered(union, second),
                active,
                "{label} app={app:?} second={second} sample={sample:?}"
            );
            assert_eq!(
                assigned(got, second),
                expected,
                "{label} app={app:?} second={second} sample={sample:?}"
            );
        }
        assert_eq!(
            union.map_or(0, |union| union.micros),
            count * SECOND,
            "{label} app={app:?}"
        );
        assert_eq!(
            got.map_or(0, |daily| daily.unknown_micros),
            unknown * SECOND,
            "{label} app={app:?}"
        );
        assert_eq!(
            got.map_or(0, |daily| daily.conflict_micros),
            conflict * SECOND,
            "{label} app={app:?}"
        );
        let observed = got
            .map(|daily| {
                daily
                    .days
                    .iter()
                    .map(|(date, entry)| (*date, entry.micros))
                    .collect()
            })
            .unwrap_or_default();
        let expected: BTreeMap<_, _> = by_date
            .into_iter()
            .map(|(date, seconds)| (date, seconds * SECOND))
            .collect();
        assert_eq!(expected, observed, "{label} app={app:?}");
    }
}

fn records(sample: &[Truth]) -> Vec<Record> {
    sample
        .iter()
        .enumerate()
        .map(|(index, input)| {
            let mut record = timed(
                u16::try_from(index + 1).unwrap(),
                input.app,
                input.start * SECOND,
                input.end * SECOND,
            );
            record.row.presentation.excluded = input.excluded;
            record
        })
        .collect()
}

fn truth(app: AppIdentity, start: i64, end: i64) -> Truth {
    Truth {
        app,
        start,
        end,
        dates: None,
        excluded: false,
    }
}

#[test]
fn m4h_05_manual_samples_and_daylight_boundaries() {
    let hours = [
        (vec![(A, 18, 23), (B, 19, 21), (C, 22, 24)], 6, (6, 0)),
        (vec![(A, 10, 36)], 26, (14, 12)),
    ];
    let midnight = Some((86_400, day(1970, 1, 1), day(1970, 1, 2)));
    let calendar = Calendar {
        shared: vec![Period::fixed(
            Span {
                start: 0,
                end: 172_800 * SECOND,
            },
            0,
        )],
        ..Calendar::default()
    };
    for (index, (inputs, global_hours, (before, after))) in hours.into_iter().enumerate() {
        let sample: Vec<_> = inputs
            .into_iter()
            .map(|(app, start, end)| Truth {
                dates: midnight,
                ..truth(app, start * 3600, end * 3600)
            })
            .collect();
        let rows = records(&sample);
        compare(
            &format!("M0 sample {index}"),
            &sample,
            0..129_600,
            &rows,
            &calendar,
        );
        let totals = calculate(&rows, &Filters::default()).unwrap();
        assert_eq!(totals.global.micros, global_hours * HOUR);
        let allocation = allocate(&totals, &calendar).unwrap();
        assert_eq!(
            daily_seconds(&allocation.global, day(1970, 1, 1)),
            before * 3600
        );
        assert_eq!(
            daily_seconds(&allocation.global, day(1970, 1, 2)),
            after * 3600
        );
        if index == 0 {
            for (app, duration) in [(A, 5), (B, 2), (C, 2)] {
                assert_eq!(totals.apps[&app].micros, duration * HOUR);
            }
            let without_b = calculate(
                &rows,
                &Filters {
                    apps: Some(BTreeSet::from([A, C])),
                    ..Filters::default()
                },
            )
            .unwrap();
            assert_eq!(without_b.global.micros, 6 * HOUR);
        }
    }

    let sample = [Truth {
        dates: midnight,
        ..truth(A, 77_400, 102_600)
    }];
    let rows = records(&sample);
    compare("T04", &sample, 77_399..102_601, &rows, &calendar);
    let totals = calculate(&rows, &Filters::default()).unwrap();
    let allocation = allocate(&totals, &calendar).unwrap();
    assert_eq!(totals.global.micros, 7 * HOUR);
    assert_eq!(daily_seconds(&allocation.global, day(1970, 1, 1)), 9000);
    assert_eq!(daily_seconds(&allocation.global, day(1970, 1, 2)), 16200);

    let short = [truth(A, 0, 0), truth(A, 3, 6), truth(A, 7, 9)];
    let rows = records(&short);
    compare("T06", &short, -1..11, &rows, &Calendar::default());
    let totals = calculate(
        &rows,
        &Filters {
            hide_shorter_than: Some(5 * SECOND),
            ..Filters::default()
        },
    )
    .unwrap();
    assert_eq!(
        (
            totals.details.len(),
            totals.included_sessions,
            totals.global.micros
        ),
        (3, 3, 5 * SECOND)
    );
    assert!(
        totals
            .details
            .iter()
            .all(|row| row.choice == Choice::HiddenShort)
    );

    let zone = z();
    let rules = clock::RuleProvider::rules(&SyntheticRules, &zone, 2024).unwrap();
    for (edge, date, length) in [(SPRING, day(2024, 3, 10), 23), (FALL, day(2024, 11, 3), 25)] {
        let start = edge - 2 * HOUR;
        let span = Span {
            start,
            end: start + length * HOUR,
        };
        let sample = [Truth {
            dates: Some((0, date, date)),
            ..truth(A, span.start / SECOND, span.end / SECOND)
        }];
        let calendar = Calendar {
            shared: Period::from_rules(span, &zone, &rules),
            ..Calendar::default()
        };
        let rows = records(&sample);
        compare(
            "T15",
            &sample,
            span.start / SECOND - 1..span.end / SECOND + 1,
            &rows,
            &calendar,
        );
        assert_eq!(
            daily_seconds(
                &allocate(&calculate(&rows, &Filters::default()).unwrap(), &calendar)
                    .unwrap()
                    .global,
                date
            ),
            length * 3600
        );
    }
    let edge = 86_400 * SECOND;
    let rows = [
        timed(1, A, edge - 2, edge + 1),
        timed(2, A, edge + 2, edge + 3),
    ];
    let result = calculate(&rows, &Filters::default()).unwrap();
    let split = allocate(&result, &calendar).unwrap();
    assert_eq!(
        result.global.spans,
        [
            Span {
                start: edge - 2,
                end: edge + 1
            },
            Span {
                start: edge + 2,
                end: edge + 3
            }
        ]
    );
    assert_eq!(split.global.days[&day(1970, 1, 1)].micros, 2);
    assert_eq!(split.global.days[&day(1970, 1, 2)].micros, 2);
    println!("M4H-05 manual=T03,T04,T05,T06,T15 day_h=23,25 micro_gap=1 split_micros=2,2");
}

#[test]
fn m4h_06_fixed_seed_second_by_second() {
    const SEED: u64 = 0x4d34_2026;
    const CASES: usize = 256;
    const START: i64 = -96;
    const END: i64 = 96;
    let old = day(1969, 12, 31);
    let new = day(1970, 1, 1);
    let mut state = SEED;
    let mut random = |bound: u32| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((state >> 32) as u32) % bound
    };
    for case in 0..CASES {
        let mut sample = Vec::new();
        let mut offsets = Vec::new();
        if case == 1 {
            // Containment, adjacency, a real gap, three-way coverage and a zero-length row.
            sample.extend([
                truth(A, -70, 10),
                truth(A, -10, 0),
                truth(A, 10, 20),
                truth(A, 21, 40),
                truth(B, -61, 62),
                truth(C, -1, 61),
                truth(B, 72, 72),
            ]);
            offsets.extend([Some(1), None, Some(0), Some(-1), Some(0), Some(1), None]);
        } else if case > 1 {
            for _ in 0..random(15) {
                let start = i64::from(random(161)) - 80;
                let end = (start + i64::from(random(65))).min(END);
                let app = APPS[random(3) as usize];
                sample.push(Truth {
                    excluded: random(4) == 0,
                    ..truth(app, start, end)
                });
                offsets.push([None, Some(-1), Some(0), Some(1)][random(4) as usize]);
            }
        }
        let rows = records(&sample);
        let mut calendar = Calendar::default();
        for ((entry, row), offset) in sample.iter_mut().zip(&rows).zip(offsets) {
            if let Some(minutes) = offset {
                entry.dates = Some((-60 * i64::from(minutes), old, new));
                calendar.sessions.insert(
                    row.row.id,
                    vec![Period::fixed(
                        Span {
                            start: START * SECOND,
                            end: END * SECOND,
                        },
                        minutes,
                    )],
                );
            }
        }
        compare(
            &format!("seed={SEED:#x} case={case}"),
            &sample,
            START..END,
            &rows,
            &calendar,
        );
    }
    println!(
        "M4H-06 seed={SEED:#x} cases={CASES} max_window_s={} compared_s={} grids=4 mismatches=0",
        END - START,
        CASES as i64 * (END - START)
    );
}

const WORKER_SOURCE: &str = "ATLAS_REFERENCE_TEST_SOURCE";
const WORKER_VAULT: &str = "ATLAS_REFERENCE_TEST_VAULT";

#[test]
fn timing_reference_worker() -> io::Result<()> {
    let Some(source) = std::env::var_os(WORKER_SOURCE).map(PathBuf::from) else {
        return Ok(());
    };
    let vault = PathBuf::from(std::env::var_os(WORKER_VAULT).ok_or(io::ErrorKind::InvalidInput)?);
    let temporary = sandbox::temporary_parent()?;
    for (path, leaf) in [(&source, "Steam Root"), (&vault, "LocalAppData")] {
        let relative = path.strip_prefix(&temporary).map_err(io::Error::other)?;
        assert_eq!(relative.components().count(), 3);
        assert!(
            relative
                .components()
                .next()
                .unwrap()
                .as_os_str()
                .to_string_lossy()
                .starts_with("atlas-fixture-")
        );
        assert!(relative.ends_with(leaf));
        sandbox::check_directory(path)?;
        let sentinel = path.parent().unwrap().parent().unwrap().join("sentinel");
        assert!(sandbox::plain_metadata(&sentinel)?.is_file());
        assert_eq!(std::fs::read(sentinel)?, b"outside the case root\r\n");
    }
    let result = collect(&vault, &source, 2, ReadLimits::new(16, 1024, 1).unwrap(), 3);
    assert_eq!(result.batches, 3);
    assert!(result.more_batches);
    Ok(())
}

fn normalized(stats: &Statistics) -> Vec<&Record> {
    let mut rows: Vec<_> = stats.view.archived.iter().collect();
    rows.sort_by_key(|row| (row.row.app, row.formal().map(|span| (span.start, span.end))));
    rows
}

#[test]
fn m4h_07_whole_lines_partial_tail_process_restart_and_replay() -> io::Result<()> {
    for (k, final_line, count) in [(false, G_REMOVE, 1), (true, K_REMOVE, 5)] {
        let mut fixture = if k {
            k_fixture()?
        } else {
            Fixture::new(Scenario::G01)?
        };
        let source = fixture.sandbox.path("Steam Root")?;
        let current = fixture.sandbox.path(CURRENT)?;
        let initial = std::fs::read(&current)?;
        let previous = std::fs::metadata(fixture.sandbox.path(PREVIOUS)?)?.len();
        assert!(initial.ends_with(final_line.as_bytes()));
        let vault = vault::Fixture::new()?;
        drop(vault.initial());
        let whole = collect(&vault.parent(), &source, 1, ReadLimits::default(), 32);
        let complete = inspect(&vault.parent(), &Filters::default());
        let expected = [Some(previous), Some(initial.len() as u64)];
        assert_eq!(whole.new_originals, count);
        assert_eq!(whole.sources.map(|part| part.committed_offset), expected);
        fixture
            .sandbox
            .rename(CURRENT, "Steam Root/logs/whole sample.txt")?;
        let boundary = initial.len() - final_line.len();
        let tail = boundary + final_line.len() / 2;
        fixture.sandbox.write(CURRENT, &initial[..tail])?;
        let split_vault = vault::Fixture::new()?;
        drop(split_vault.initial());
        let execution = Command::new(std::env::current_exe()?)
            .args(["--exact", "timing_reference_worker"])
            .env(WORKER_SOURCE, &source)
            .env(WORKER_VAULT, split_vault.parent())
            .output()?;
        assert!(execution.status.success(), "synthetic split worker failed");
        let limits = ReadLimits::new(16, 1024, 1).unwrap();
        let split = collect(&split_vault.parent(), &source, 3, limits, 32);
        assert_eq!(split.new_originals, count - 1);
        assert_eq!(split.sources[1].committed_offset, Some(boundary as u64));
        assert!(!split.more_batches);
        let partial = inspect(&split_vault.parent(), &Filters::default());
        assert_eq!(
            (partial.view.archived.len(), partial.view.open.len()),
            (count - 1, 1)
        );
        fixture.sandbox.append(CURRENT, &initial[tail..])?;
        let before = fixture.sandbox.snapshot()?;
        let finished = collect(&split_vault.parent(), &source, 4, limits, 32);
        assert_eq!(finished.new_originals, 1);
        assert_eq!(finished.sources.map(|part| part.committed_offset), expected);
        let baseline = inspect(&split_vault.parent(), &Filters::default());
        assert_eq!(baseline.view.archived.len(), count);
        assert!(baseline.view.open.is_empty());
        assert_eq!(measures(&baseline), measures(&complete));
        for (single, batch) in normalized(&complete).into_iter().zip(normalized(&baseline)) {
            assert!(single.row.app == batch.row.app && single.row.values == batch.row.values);
            assert_eq!(single.formal(), batch.formal());
        }
        assert_eq!(
            baseline
                .view
                .archived
                .iter()
                .map(|row| row.row.id)
                .collect::<BTreeSet<_>>()
                .len(),
            count
        );
        for request in 5..8 {
            let replay = collect(&split_vault.parent(), &source, request, limits, 32);
            assert_eq!((replay.new_originals, replay.reviews), (0, 0));
            assert_eq!(replay.sources.map(|part| part.new_observations), [0, 0]);
            assert_eq!(replay.sources.map(|part| part.committed_offset), expected);
            let replayed = inspect(&split_vault.parent(), &Filters::default());
            assert_eq!(replayed.view.version, baseline.view.version);
            assert_eq!(measures(&replayed), measures(&baseline));
            for (actual, prior) in normalized(&replayed).into_iter().zip(normalized(&baseline)) {
                assert!(actual.row.id == prior.row.id && actual.row.values == prior.row.values);
            }
        }
        assert_eq!(before, fixture.sandbox.snapshot()?);
        println!(
            "M4H-07 fixture={} originals={count} offsets={},{} children=1 replays=3 tail_committed={boundary} global_s={}",
            if k { "K01" } else { "G01" },
            previous,
            initial.len(),
            baseline.global.micros / SECOND
        );
    }
    Ok(())
}

#[test]
fn m4h_08_metamorphic_checks_and_five_negative_controls() {
    let make_rows = || {
        K01.into_iter()
            .enumerate()
            .map(|(index, (app, start, end))| {
                let span = k_span(start, end);
                timed(index as u16 + 1, app, span.start, span.end)
            })
            .collect::<Vec<_>>()
    };
    let rows = make_rows();
    let checksum = |rows: &[Record]| {
        let result = calculate(rows, &Filters::default()).unwrap();
        (
            result.global.spans,
            result.global.micros,
            result.app_sum_micros,
        )
    };
    let expected = checksum(&rows);
    let mut reordered = make_rows();
    reordered.reverse();
    assert_eq!(checksum(&reordered), expected);
    let mut split = make_rows();
    split[0] = timed(1, A, BASE, k_span(0, 1200).end);
    split.push(timed(10, A, k_span(0, 1200).end, k_span(0, 3600).end));
    assert_eq!(checksum(&split), expected);
    let mut expanded = make_rows();
    expanded.push(timed(
        11,
        B,
        k_span(1100, 1300).start,
        k_span(1100, 1300).end,
    ));
    assert_eq!(checksum(&expanded), expected);
    expanded.push(timed(
        12,
        B,
        k_span(4300, 4500).start,
        k_span(4300, 4500).end,
    ));
    assert!(checksum(&expanded).1 > expected.1);
    let without_c: Vec<_> = make_rows()
        .into_iter()
        .filter(|row| row.row.app != C)
        .collect();
    assert!(checksum(&without_c).1 < expected.1);

    // Detect intentionally wrong answers against independent fixture expectations.
    let mut revised = make_rows();
    revised[0] = timed(1, A, BASE, k_span(0, 2100).end);
    let amended = calculate(&revised, &Filters::default()).unwrap();
    let v0 = calculate(&rows, &Filters::default()).unwrap();
    assert_eq!(amended.apps[&A].micros, 2103 * SECOND);
    let wrong_global = [expected.1 + SECOND, expected.2];
    for wrong in wrong_global {
        assert_ne!(wrong, 4200 * SECOND);
    }
    assert_ne!(v0.apps[&A].micros, 2103 * SECOND);
    let fall = [timed(1, A, FALL - 2 * HOUR, FALL + 23 * HOUR)];
    let zone = z();
    let rules = clock::RuleProvider::rules(&SyntheticRules, &zone, 2024).unwrap();
    let calendar = Calendar {
        shared: Period::from_rules(fall[0].formal().unwrap(), &zone, &rules),
        ..Calendar::default()
    };
    let daily = allocate(&calculate(&fall, &Filters::default()).unwrap(), &calendar).unwrap();
    let day_seconds = daily_seconds(&daily.global, day(2024, 11, 3));
    assert_eq!(day_seconds, 25 * 3600);
    assert_ne!(day_seconds.min(24 * 3600), 25 * 3600);
    let visible: Vec<_> = make_rows()
        .into_iter()
        .filter(|row| row.formal().unwrap().micros() >= 5 * SECOND)
        .collect();
    let wrongly_hidden = calculate(&visible, &Filters::default()).unwrap();
    assert_eq!(wrongly_hidden.global.micros, 4200 * SECOND);
    assert_ne!(wrongly_hidden.apps[&A].micros, 3603 * SECOND);
    println!("M4H-08 transforms=5 negative_controls=5 detected=5");
}
