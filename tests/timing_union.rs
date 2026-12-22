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
#[path = "support/stat_records.rs"]
mod samples;

use collection::log_events::AppIdentity;
use domain::{MAX_UTC_MICROS, MIN_UTC_MICROS};
use samples::{A, B, C, HOUR, SECOND, record, timed};
use std::collections::BTreeSet;
use timing::snapshot::{Record, Span, TimeValue, Uncertainty};
use timing::totals::{Choice, Filters, TotalsIssue, calculate};

fn overlap() -> [Record; 3] {
    [
        timed(1, A, 18 * HOUR, 23 * HOUR),
        timed(2, B, 19 * HOUR, 21 * HOUR),
        timed(3, C, 22 * HOUR, 24 * HOUR),
    ]
}

#[test]
fn m4e_01_per_app_and_global_unions_have_independent_totals() {
    let rows = overlap();
    let sums = calculate(&rows, &Filters::default()).unwrap();
    assert_eq!(
        [A, B, C].map(|app| sums.apps[&app].micros / SECOND),
        [18000, 7200, 7200]
    );
    assert_eq!(sums.app_sum_micros / SECOND, 32400);
    assert_eq!(sums.global.micros / SECOND, 21600);
    assert_eq!(sums.repeated_micros / SECOND, 10800);
    assert!(
        sums.apps
            .values()
            .all(|row| row.micros <= sums.global.micros)
    );
    assert_eq!(sums.included_sessions, 3);
    println!("M4E-01 app_seconds=18000,7200,7200 sum=32400 global=21600 repeated=10800");
}

#[test]
fn m4e_02_exclusions_and_selections_recompute_the_union() {
    let mut rows = overlap();
    rows[1].row.presentation.excluded = true;
    assert_eq!(
        calculate(&rows, &Filters::default()).unwrap().global.micros / SECOND,
        21600
    );
    rows[1].row.presentation.excluded = false;
    rows[2].row.values.excluded = true;
    assert_eq!(
        calculate(&rows, &Filters::default()).unwrap().global.micros / SECOND,
        18000
    );
    rows[2].row.values.excluded = false;
    let selected = Filters {
        apps: Some(BTreeSet::from([B, C])),
        ..Filters::default()
    };
    assert_eq!(
        calculate(&rows, &selected).unwrap().global.micros / SECOND,
        14400
    );
    assert_eq!(
        calculate(&rows, &Filters::default()).unwrap().global.micros / SECOND,
        21600
    );
    println!("M4E-02 global_seconds=21600,18000,14400,21600");
}

#[test]
fn m4e_03_three_way_overlap_counts_one_global_instant() {
    let rows = [
        timed(1, A, 20 * HOUR, 22 * HOUR),
        timed(2, B, 21 * HOUR, 23 * HOUR),
        timed(3, C, 21 * HOUR + 900 * SECOND, 21 * HOUR + 2700 * SECOND),
    ];
    let sums = calculate(&rows, &Filters::default()).unwrap();
    assert_eq!(
        [A, B, C].map(|app| sums.apps[&app].micros / SECOND),
        [7200, 7200, 1800]
    );
    assert_eq!(sums.global.micros / SECOND, 10800);
    assert_eq!(sums.repeated_micros / SECOND, 5400);
    let identical = [
        timed(1, A, 0, HOUR),
        timed(2, B, 0, HOUR),
        timed(3, C, 0, HOUR),
    ];
    assert_eq!(
        calculate(&identical, &Filters::default())
            .unwrap()
            .repeated_micros
            / SECOND,
        7200
    );
    println!("M4E-03 app_seconds=7200,7200,1800 global=10800 repeated=5400 triple_repeated=7200");
}

#[test]
fn m4e_04_union_keeps_a_real_gap_and_the_original_records() {
    let rows = [(12, 14), (2, 5), (15, 17), (7, 12), (0, 10)]
        .into_iter()
        .enumerate()
        .map(|(i, (start, end))| timed(i as u16 + 1, A, start * SECOND, end * SECOND))
        .collect::<Vec<_>>();
    let sums = calculate(&rows, &Filters::default()).unwrap();
    assert_eq!(sums.apps[&A].micros, 16 * SECOND);
    assert_eq!(
        sums.global.spans,
        [
            Span {
                start: 0,
                end: 14 * SECOND
            },
            Span {
                start: 15 * SECOND,
                end: 17 * SECOND
            }
        ]
    );
    assert_eq!(sums.details.len(), 5);
    assert_eq!(sums.included_sessions, 5);
    println!("M4E-04 original_sessions=5 union_s=16 gap_s=1");
}

#[test]
fn m4e_05_hiding_short_details_does_not_change_time_or_hide_unknown() {
    let rows = [
        timed(1, A, 0, 0),
        timed(2, A, 0, 3 * SECOND),
        timed(3, A, 10 * SECOND, 12 * SECOND),
        record(4, A, TimeValue::Unknown(Uncertainty::UtcUnresolved)),
    ];
    let default = calculate(&rows, &Filters::default()).unwrap();
    let filters = Filters {
        hide_shorter_than: Some(5 * SECOND),
        ..Filters::default()
    };
    let filtered = calculate(&rows, &filters).unwrap();
    assert_eq!(filtered.global.micros, 5 * SECOND);
    assert_eq!(filtered.global.micros, default.global.micros);
    assert_eq!(filtered.included_sessions, 3);
    assert!(
        filtered.details[..3]
            .iter()
            .all(|entry| entry.choice == Choice::HiddenShort)
    );
    assert_eq!(filtered.details[3].choice, Choice::Visible);
    let exact = [timed(5, A, 0, 5 * SECOND)];
    assert_eq!(
        calculate(&exact, &filters).unwrap().details[0].choice,
        Choice::Visible
    );
    println!(
        "M4E-05 known_sessions=3 hidden=3 unknown_visible=1 threshold_exact_visible=1 total_s=5"
    );
}

#[test]
fn m4e_06_windows_are_half_open_for_intervals_and_zero_length_points() {
    let rows = [
        timed(1, A, 0, 10 * SECOND),
        timed(2, A, 5 * SECOND, 15 * SECOND),
        timed(3, A, 20 * SECOND, 25 * SECOND),
        timed(4, A, 10 * SECOND, 10 * SECOND),
        timed(5, A, 20 * SECOND, 20 * SECOND),
    ];
    let filters = Filters {
        utc_window: Some(10 * SECOND..20 * SECOND),
        ..Filters::default()
    };
    let sums = calculate(&rows, &filters).unwrap();
    assert_eq!(sums.global.micros, 5 * SECOND);
    assert_eq!(
        sums.details
            .iter()
            .map(|entry| entry.choice)
            .collect::<Vec<_>>(),
        [
            Choice::Filtered,
            Choice::Visible,
            Choice::Filtered,
            Choice::Visible,
            Choice::Filtered
        ]
    );
    assert_eq!(sums.details[1].whole.unwrap().micros(), 10 * SECOND);
    assert_eq!(sums.details[1].contribution.unwrap().micros(), 5 * SECOND);
    let empty = Filters {
        utc_window: Some(10..10),
        ..Filters::default()
    };
    assert!(
        calculate(&rows, &empty)
            .unwrap()
            .details
            .iter()
            .all(|row| row.choice == Choice::Filtered)
    );
    let bad = Filters {
        utc_window: Some(std::ops::Range { start: 20, end: 10 }),
        ..Filters::default()
    };
    assert_eq!(
        calculate(&rows, &bad).err(),
        Some(TotalsIssue::InvalidWindow)
    );
    println!("M4E-06 formal_s=5 visible=2 empty_visible=0 reversed_rejected=1");
}

#[test]
fn m4e_07_integer_microseconds_preserve_small_gaps_and_reject_overflow() {
    let rows = [timed(1, A, 0, 600000), timed(2, A, 600001, 1200001)];
    let sums = calculate(&rows, &Filters::default()).unwrap();
    assert_eq!(sums.global.micros, 1200000);
    assert_eq!(sums.global.spans[1].start - sums.global.spans[0].end, 1);
    let invalid = [timed(1, A, i64::MIN, MAX_UTC_MICROS)];
    assert_eq!(
        calculate(&invalid, &Filters::default()).err(),
        Some(TotalsIssue::InvalidSpan)
    );
    let full = [timed(1, A, MIN_UTC_MICROS, MAX_UTC_MICROS)];
    assert_eq!(
        calculate(&full, &Filters::default()).unwrap().global.micros,
        315_537_897_599_999_999
    );
    let too_much = (1..=31)
        .map(|n| {
            timed(
                n,
                AppIdentity::Steam(81_010_000 + u32::from(n)),
                MIN_UTC_MICROS,
                MAX_UTC_MICROS,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        calculate(&too_much, &Filters::default()).err(),
        Some(TotalsIssue::Overflow)
    );
    println!("M4E-07 sum_us=1200000 gap_us=1 invalid_span=1 overflowing_app_sum=1");
}

#[test]
fn m4e_08_identity_account_and_empty_filters_are_explicit() {
    let unverified = AppIdentity::UnverifiedNegative(-81_050_001);
    let mut rows = [
        timed(1, A, 0, 10),
        timed(2, A, 0, 10),
        timed(3, B, 5, 15),
        timed(4, unverified, 15, 20),
    ];
    rows[0].row.account = Some([1; 16]);
    rows[2].row.account = Some([2; 16]);
    let default = calculate(&rows, &Filters::default()).unwrap();
    assert_eq!(default.apps.len(), 3);
    assert_eq!(default.apps[&A].micros, 10);
    assert_eq!(default.global.micros, 20);
    let mut filters = Filters {
        accounts: Some(BTreeSet::from([Some([1; 16])])),
        ..Filters::default()
    };
    let known = calculate(&rows, &filters).unwrap();
    assert_eq!(known.included_sessions, 1);
    assert_eq!(known.global.micros, 10);
    filters.accounts = Some(BTreeSet::from([None]));
    let unknown = calculate(&rows, &filters).unwrap();
    assert_eq!(unknown.included_sessions, 2);
    assert_eq!(unknown.global.micros, 15);
    filters.accounts = None;
    filters.apps = Some(BTreeSet::new());
    assert_eq!(calculate(&rows, &filters).unwrap().global.micros, 0);
    println!("M4E-08 apps=3 selected_known=1 selected_unknown=2 empty_selection_us=0");
}
