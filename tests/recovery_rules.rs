#![cfg(windows)]
#![allow(
    dead_code,
    reason = "The recovery integration target imports internal production modules"
)]

#[path = "../src/collection/mod.rs"]
pub mod collection;
#[path = "../src/recovery/mod.rs"]
mod recovery;
#[path = "../src/storage/mod.rs"]
mod storage;
#[path = "../src/timing/mod.rs"]
mod timing;
pub use steam_playtime_atlas::lifecycle;
pub(crate) use storage::{domain, schema};
pub(crate) use timing::clock;
#[path = "support/recovery_cases.rs"]
mod cases;
#[path = "support/stat_records.rs"]
mod stat_records;
#[path = "support/clock.rs"]
mod synthetic_clock;

use cases::*;
use domain::{Completeness, Confidence, EndReason, TimeSource};
use recovery::rules::{
    Association, Basis, Disposition, IncidentKind, LogEnd, ProcessRead, ProcessState, Unavailable,
    decide,
};
use timing::{
    days::{Calendar, Period, allocate},
    snapshot::{Span, TimeValue, classify_values},
    totals::{Filters, calculate},
};

fn seconds(span: Option<Span>) -> Option<i64> {
    span.map(|span| span.micros() / SECOND)
}

fn assert_cause(decision: &recovery::rules::Decision, reason: EndReason, confidence: Confidence) {
    assert!(decision.values.end_reason == reason);
    assert!(decision.values.reason_confidence == confidence);
}

#[test]
fn m5a_01_crash_attribution_is_independent_of_complete_timing() {
    let mut values = initial(Some(d(20, 0)));
    let mut facts = open(&values);
    let end = d(22, 0);
    facts.log_end = Some(LogEnd {
        point: &end,
        same_exit: None,
    });
    let main = instance(1);
    let launcher = instance(2);
    let fresh_pid = recovery::rules::ProcessIdentity {
        created_utc: utc(&d(21, 45)),
        ..main
    };
    facts.primary = Some(main);
    let roster = [main, launcher];
    facts.instances = &roster;
    for (kind, association, confirmed) in [
        (
            IncidentKind::ApplicationError,
            Association::Process(main),
            true,
        ),
        (
            IncidentKind::ApplicationError,
            Association::Process(launcher),
            false,
        ),
        (
            IncidentKind::ApplicationError,
            Association::Process(fresh_pid),
            false,
        ),
        (
            IncidentKind::ApplicationError,
            Association::Unrelated,
            false,
        ),
        (IncidentKind::ErrorReport, Association::Process(main), false),
    ] {
        let event = incident(kind, association, Some(&end), &d(22, 1), BOOT);
        // A duplicate record cannot raise the confidence.
        let input = [event, event];
        let result = decide(&recovery::rules::Facts {
            incidents: &input,
            ..facts
        });
        assert_eq!(result.disposition, Disposition::Archive);
        assert!(result.values.completeness == Completeness::Complete);
        assert_eq!(seconds(result.formal), Some(7200));
        assert!(result.values.start.as_ref().unwrap().source == TimeSource::Observed);
        assert!(result.values.end.as_ref().unwrap().source == TimeSource::Observed);
        let expected = if confirmed {
            (EndReason::ProcessCrash, Confidence::Confirmed)
        } else {
            (EndReason::Unknown, Confidence::Unknown)
        };
        assert_cause(&result, expected.0, expected.1);
    }
    // Nonzero exit is a log observation, excluded from the attribution input.
    for exit_code in [None, Some(0), Some(-7)] {
        let text = exit_code
            .map(|code| format!("[2032-01-02 22:00:00] AppID 81000101 no longer tracking PID 7001, exit code {code}"))
            .unwrap_or_else(|| "[2032-01-02 22:00:00] AppID 81000101 no longer tracking PID 7001".to_string());
        use collection::log_events::{Action, LogRole, SourceLine, parse_log_line};
        let parsed = parse_log_line(
            text.as_bytes(),
            SourceLine {
                role: LogRole::Current,
                bytes: 0..text.len() as u64,
                number: 1,
            },
        )
        .unwrap();
        assert_eq!(
            parsed.action,
            Action::StopTracking {
                pid: 7001,
                exit_code
            }
        );
        let result = decide(&facts);
        assert_eq!(seconds(result.formal), Some(7200));
        assert_cause(&result, EndReason::Unknown, Confidence::Unknown);
    }
    values.excluded = true;
    assert!(decide(&open(&values)).formal.is_none());
    println!("M5A-01 R01/R08: 5 associations, 3 exit codes, 7200 s, 1 confirmed case");
}

#[test]
fn m5a_02_requires_the_last_exit_and_separates_provisional_time() {
    let values = initial(Some(d(20, 0)));
    let mut facts = open(&values);
    let roster = [instance(1), instance(2)];
    let reads = [
        observed(roster[0], d(21, 50), true, 0),
        observed(roster[1], d(22, 1), true, 12 * SECOND),
    ];
    facts.instances = &roster;
    facts.process_reads = &reads;
    facts.complete_roster = true;
    facts.interrupted_tracker = true;
    let result = decide(&facts);
    assert_eq!(result.basis, Basis::AllProcessesExited);
    assert_eq!(seconds(result.formal), Some(7260));
    assert!(result.values.end.as_ref().unwrap().source == TimeSource::Recovered);
    assert_cause(&result, EndReason::Unknown, Confidence::Unknown);
    let tracker_remove = d(21, 30);
    let before_exit = [
        observed(roster[1], d(21, 45), false, 0),
        observed(roster[0], d(21, 50), true, 0),
        observed(roster[1], d(22, 1), true, 0),
    ];
    let result = decide(&recovery::rules::Facts {
        process_reads: &before_exit,
        log_end: Some(LogEnd {
            point: &tracker_remove,
            same_exit: None,
        }),
        ..facts
    });
    assert_eq!(result.basis, Basis::AllProcessesExited);
    assert_eq!(seconds(result.formal), Some(7260));
    facts.process_reads = &reads[..1];
    let pending = decide(&facts);
    assert_eq!(pending.disposition, Disposition::Pending);
    assert!(pending.values.end.is_none() && pending.formal.is_none());

    let active = [
        observed(roster[0], d(21, 0), true, 0),
        observed(roster[1], d(21, 5), false, 0),
    ];
    facts.process_reads = &active;
    facts.checked_utc = utc(&d(21, 5));
    let result = decide(&facts);
    assert_eq!(result.disposition, Disposition::Active);
    assert_eq!(seconds(result.provisional), Some(3900));
    assert!(result.formal.is_none());
    facts.checked_utc += SECOND;
    let stale = decide(&facts);
    assert_eq!(stale.disposition, Disposition::Pending);
    assert!(stale.provisional.is_none());
    assert_eq!(
        stale.values.last_reliable.unwrap().utc_micros,
        Some(utc(&d(21, 5)))
    );
    println!("M5A-02 R02: 7260 s; no last exit: pending; R09: 3900 s provisional");
}

#[test]
fn m5a_03_boot_event_write_time_never_becomes_an_end() {
    let mut values = initial(Some(d(21, 0)));
    values.last_reliable = Some(d(23, 42));
    for boot_hour in [9, 11] {
        let boot_record = point(3, boot_hour, 0);
        let incomplete = [
            incident(
                IncidentKind::UnexpectedShutdown,
                Association::Boot(BOOT),
                Some(&d(23, 46)),
                &boot_record,
                NEXT_BOOT,
            ),
            incident(
                IncidentKind::UncleanBoot,
                Association::Boot(BOOT),
                None,
                &boot_record,
                NEXT_BOOT,
            ),
        ];
        let mut facts = open(&values);
        facts.next_boot = Some(NEXT_BOOT);
        facts.incidents = &incomplete;
        let result = decide(&facts);
        assert_eq!(result.disposition, Disposition::Archive);
        assert!(result.values.completeness == Completeness::MissingEnd);
        assert_cause(&result, EndReason::SystemInterrupted, Confidence::Suspected);
        assert!(result.values.end.is_none() && result.formal.is_none());
        let clue = result.candidate_end.unwrap();
        assert_eq!(clue.utc_micros, Some(utc(&d(23, 46))));
        assert!(clue.source == TimeSource::Estimated);
    }
    let planned = [
        incident(
            IncidentKind::ShutdownRequested,
            Association::Boot(BOOT),
            Some(&d(22, 0)),
            &d(22, 0),
            BOOT,
        ),
        incident(
            IncidentKind::ShutdownStarted,
            Association::Boot(BOOT),
            Some(&d(22, 0)),
            &d(22, 0),
            BOOT,
        ),
    ];
    let values = initial(Some(d(20, 0)));
    let mut facts = open(&values);
    facts.next_boot = Some(NEXT_BOOT);
    facts.incidents = &planned;
    let result = decide(&facts);
    assert_cause(&result, EndReason::SystemShutdown, Confidence::Suspected);
    assert!(result.values.end.is_none() && result.candidate_end.is_none());
    assert!(result.formal.is_none());
    for boot_hour in [9, 11] {
        let after_boot = decide(&recovery::rules::Facts {
            checked_utc: utc(&point(3, boot_hour, 0)),
            ..facts
        });
        assert_cause(
            &after_boot,
            EndReason::SystemShutdown,
            Confidence::Suspected,
        );
        assert!(after_boot.values.end.is_none() && after_boot.formal.is_none());
    }
    facts.incidents = &planned[..1];
    assert_cause(&decide(&facts), EndReason::Unknown, Confidence::Unknown);
    println!("M5A-03 R03/R12: no formal end; 2 boot times; 23:46 estimated; planned distinguished");
}

#[test]
fn m5a_04_distinguishes_missing_start_pending_and_independent_boundary() {
    let values = initial(None);
    let mut facts = open(&values);
    let end = d(22, 0);
    facts.log_end = Some(LogEnd {
        point: &end,
        same_exit: None,
    });
    let result = decide(&facts);
    assert_eq!(result.disposition, Disposition::Archive);
    assert!(result.values.completeness == Completeness::MissingStart);
    assert!(result.values.start.is_none() && result.formal.is_none());

    let values = initial(Some(d(20, 0)));
    let mut facts = open(&values);
    let roster = [instance(1)];
    let inaccessible = [ProcessRead {
        identity: roster[0],
        read_utc: utc(&d(21, 0)),
        state: ProcessState::Unavailable(Unavailable::AccessDenied),
    }];
    facts.instances = &roster;
    facts.process_reads = &inaccessible;
    facts.log_gap = Some(Unavailable::Incomplete);
    facts.incident_gap = Some(Unavailable::AccessDenied);
    let pending = decide(&facts);
    assert_eq!(pending.disposition, Disposition::Pending);
    assert_eq!(pending.log_gap, Some(Unavailable::Incomplete));
    assert_eq!(pending.process_gap, Some(Unavailable::AccessDenied));
    assert_eq!(pending.incident_gap, Some(Unavailable::AccessDenied));
    assert_cause(&pending, EndReason::Unknown, Confidence::Unknown);
    facts.independent_launch = true;
    let closed = decide(&facts);
    assert_eq!(closed.disposition, Disposition::Archive);
    assert!(closed.values.completeness == Completeness::MissingEnd);
    assert!(closed.values.end.is_none() && closed.formal.is_none());
    assert_cause(&closed, EndReason::Unknown, Confidence::Unknown);
    facts.interrupted_tracker = true;
    let interrupted = decide(&facts);
    assert_cause(
        &interrupted,
        EndReason::SteamInterrupted,
        Confidence::Suspected,
    );
    assert!(interrupted.values.end.is_none() && interrupted.formal.is_none());
    println!(
        "M5A-04 R04/R05/R06: MissingStart, Pending, MissingEnd, verified tracker interruption"
    );
}

#[test]
fn m5a_05_archived_revision_remains_effective_until_acceptance() {
    let mut baseline = initial(Some(d(20, 0)));
    let mut correction = d(22, 10);
    correction.source = TimeSource::UserConfirmed;
    baseline.end = Some(correction);
    baseline.completeness = Completeness::Complete;
    let later = d(22, 8);
    for excluded in [false, true] {
        for accepted in [None, Some(false), Some(true)] {
            let mut current = baseline.clone();
            current.excluded = excluded;
            let mut facts = open(&current);
            facts.revision = Some(1);
            facts.log_end = Some(LogEnd {
                point: &later,
                same_exit: None,
            });
            let result = decide(&facts);
            assert_eq!(
                result.disposition,
                Disposition::Suggest { basis_revision: 1 }
            );
            assert_eq!(seconds(result.formal), (!excluded).then_some(7800));
            assert_eq!(result.values.excluded, excluded);
            assert_eq!(
                result
                    .values
                    .start
                    .as_ref()
                    .and_then(|point| point.utc_micros),
                Some(utc(&d(20, 0)))
            );
            let resulting_value = if accepted == Some(true) {
                &result.values
            } else {
                &current
            };
            let TimeValue::Formal(span) = classify_values(resulting_value) else {
                panic!("known interval")
            };
            assert_eq!(
                span.micros() / SECOND,
                if accepted == Some(true) { 7680 } else { 7800 }
            );
            assert_eq!(resulting_value.excluded, excluded);
        }
    }
    println!("M5A-05 R07: 6 branches; 7800/7800/7680 s; exclusion retained");
}

#[test]
fn m5a_06_rejects_conflicting_times_and_different_incarnations() {
    let values = initial(Some(d(20, 0)));
    let roster = [instance(1)];
    let reads = [observed(roster[0], d(21, 10), false, 0)];
    let mut facts = open(&values);
    facts.instances = &roster;
    facts.process_reads = &reads;
    let end = d(21, 0);
    facts.log_end = Some(LogEnd {
        point: &end,
        same_exit: None,
    });
    let result = decide(&facts);
    assert_eq!(result.disposition, Disposition::Conflict);
    assert_eq!(result.values.end.unwrap().utc_micros, end.utc_micros);
    assert_eq!(
        result.conflicting_alive.unwrap().utc_micros,
        Some(utc(&d(21, 10)))
    );
    assert!(result.formal.is_none());
    let before_start = d(19, 59);
    facts.log_end = Some(LogEnd {
        point: &before_start,
        same_exit: None,
    });
    facts.process_reads = &[];
    assert_eq!(decide(&facts).disposition, Disposition::Conflict);

    facts.log_end = None;
    facts.complete_roster = true;
    for (replacement, next_boot) in [
        (
            recovery::rules::ProcessIdentity {
                created_utc: utc(&d(21, 0)),
                ..roster[0]
            },
            None,
        ),
        (
            recovery::rules::ProcessIdentity {
                boot: NEXT_BOOT,
                ..roster[0]
            },
            Some(NEXT_BOOT),
        ),
    ] {
        let reads = [observed(replacement, d(22, 0), true, 0)];
        let result = decide(&recovery::rules::Facts {
            process_reads: &reads,
            next_boot,
            ..facts
        });
        assert_eq!(
            result.disposition,
            if next_boot.is_some() {
                Disposition::Archive
            } else {
                Disposition::Pending
            }
        );
        assert!(result.values.end.is_none() && result.formal.is_none());
    }
    println!("M5A-06 R10/R13: live/end and reversed conflicts; 2 replacement identities rejected");
}

#[test]
fn m5a_07_late_and_duplicate_resume_keeps_one_cross_day_interval() {
    let values = initial(Some(d(21, 30)));
    let roster = [instance(1)];
    for delay in [0, 3600 * SECOND] {
        let mut facts = open(&values);
        let end = point(3, 4, 30);
        facts.log_end = Some(LogEnd {
            point: &end,
            same_exit: Some(roster[0]),
        });
        facts.instances = &roster;
        facts.complete_roster = true;
        let resume = point(3, 3, 0);
        let reads = [
            observed(roster[0], resume.clone(), false, delay),
            observed(roster[0], resume, false, delay),
            observed(roster[0], end.clone(), true, delay),
        ];
        facts.process_reads = &reads;
        let result = decide(&facts);
        let span = result.formal.unwrap();
        assert_eq!(seconds(Some(span)), Some(25200));
        let records = [stat_records::timed(
            1,
            stat_records::A,
            span.start,
            span.end,
        )];
        let totals = calculate(&records, &Filters::default()).unwrap();
        let calendar = Calendar {
            shared: vec![Period::fixed(span, 600)],
            ..Calendar::default()
        };
        let days = allocate(&totals, &calendar).unwrap();
        assert_eq!(totals.included_sessions, 1);
        assert_eq!(totals.global.micros / SECOND, 25200);
        assert_eq!(
            days.global
                .days
                .values()
                .map(|day| day.micros / SECOND)
                .collect::<Vec<_>>(),
            [9000, 16200]
        );
    }
    println!("M5A-07 R11: 1 session, 25200 s, days 9000/16200 s, 2 read delays");
}

#[test]
fn m5a_08_hidden_endings_are_indistinguishable_until_observed() {
    let visible = initial(Some(d(20, 0)));
    let roster = [instance(1)];
    for (world_end, expected_seconds) in R14_WORLD_END_HOURS.into_iter().zip(R14_EXPECTED_SECONDS) {
        let mut facts = open(&visible);
        facts.instances = &roster;
        facts.complete_roster = true;
        let blind = decide(&facts);
        assert_eq!(blind.disposition, Disposition::Pending);
        assert!(blind.values.end.is_none() && blind.formal.is_none());
        assert_cause(&blind, EndReason::Unknown, Confidence::Unknown);
        let seen = [observed(roster[0], d(world_end, 0), true, 120 * SECOND)];
        facts.process_reads = &seen;
        assert_eq!(seconds(decide(&facts).formal), Some(expected_seconds));
    }
    // A linked removal from the running list arrived later than the actual exit.
    let micro_exit = {
        let mut point = d(22, 1);
        point.local.as_mut().unwrap().microsecond = 427;
        *point.utc_micros.as_mut().unwrap() += 427;
        point.precision = domain::Precision::Microsecond;
        point
    };
    let seen = [observed(roster[0], micro_exit, true, 0)];
    let end = d(22, 2);
    let synced = decide(&recovery::rules::Facts {
        instances: &roster,
        complete_roster: true,
        process_reads: &seen,
        log_end: Some(LogEnd {
            point: &end,
            same_exit: Some(roster[0]),
        }),
        ..open(&visible)
    });
    assert_eq!(synced.formal.unwrap().micros(), 7_260_000_427);
    let unlinked = decide(&recovery::rules::Facts {
        instances: &roster,
        complete_roster: true,
        process_reads: &seen,
        log_end: Some(LogEnd {
            point: &end,
            same_exit: None,
        }),
        ..open(&visible)
    });
    assert_eq!(unlinked.disposition, Disposition::Conflict);
    assert!(unlinked.formal.is_none());
    println!(
        "M5A-08 R14: 2 identical pending results, 3600/10800 s with proof, 7260000427 us with linked delay"
    );
}
