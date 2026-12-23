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
pub(crate) use storage::domain;
pub(crate) use timing::clock;
#[path = "support/recovery_cases.rs"]
mod cases;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "support/clock.rs"]
mod synthetic_clock;

use cases::{BOOT, d, initial, open, point, utc};
use collection::log_events::AppIdentity;
use domain::{Confidence, EndReason};
use recovery::events::windows::{Windows, owned_handles};
use recovery::events::{
    Batch, Event, Issue, Kind, MAX_WAIT, Metadata, Provider, Purpose, Query, Scalar, Scope, Target,
    Trigger, Window, collect, decode,
};
use recovery::process::{Bound, FileTime, Owner};
use recovery::rules::{Association, BootId, Disposition, ProcessIdentity, decide};
use std::cell::RefCell;
use std::io;
use std::time::Instant;

const EPOCH: i64 = 116_444_736_000_000_000;
const NEXT: BootId = BootId(12);
const OWNER: Owner = Owner {
    device: [1; 16],
    session: [2; 16],
    app: AppIdentity::Steam(81_000_101),
    account: None,
};

fn ticks(utc: i64) -> FileTime {
    FileTime(u64::try_from(utc * 10 + EPOCH).unwrap())
}

fn bound(ordinal: u32, birth_utc: i64) -> Bound {
    Bound {
        owner: OWNER,
        identity: ProcessIdentity {
            boot: BOOT,
            pid: 7100 + ordinal,
            ordinal: u64::from(ordinal),
            created_utc: birth_utc,
        },
        creation: ticks(birth_utc),
    }
}

fn query(purpose: Purpose, start: i64, end: i64, boot: BootId) -> Query {
    Query {
        purpose,
        window: Window::new(start, end).unwrap(),
        boot,
    }
}

fn scope() -> Scope {
    Scope {
        application: Some(query(
            Purpose::Application,
            utc(&d(20, 0)),
            utc(&d(23, 59)),
            BOOT,
        )),
        prior_shutdown: Some(query(
            Purpose::PriorShutdown,
            utc(&d(20, 0)),
            utc(&point(3, 0, 0)),
            BOOT,
        )),
        following_boot: Some(query(
            Purpose::FollowingBoot,
            utc(&point(3, 8, 0)),
            utc(&point(3, 10, 0)),
            NEXT,
        )),
    }
}

fn target(instances: &[Bound]) -> Target<'_> {
    Target {
        owner: OWNER,
        boot: BOOT,
        instances,
    }
}

fn meta<'a>(provider: &'a str, purpose: Purpose, id: u16, at: i64, number: u64) -> Metadata<'a> {
    Metadata {
        provider,
        channel: purpose.channel().name(),
        id,
        version: 0,
        number,
        recorded: ticks(at),
    }
}

fn event(query: Query, provider: &str, id: u16, at: i64, number: u64) -> Event {
    decode(
        query,
        meta(provider, query.purpose, id, at, number),
        Scalar::Null,
        Scalar::Null,
    )
    .unwrap()
    .unwrap()
}

#[derive(Default)]
struct Synthetic {
    calls: RefCell<Vec<Query>>,
    list: Vec<(Purpose, Event)>,
    issue: Option<Issue>,
    damaged: usize,
}

impl Provider for Synthetic {
    fn read(&self, query: Query, _: Instant, _: &mut dyn FnMut() -> bool) -> Batch {
        self.calls.borrow_mut().push(query);
        Batch {
            records: self
                .list
                .iter()
                .filter(|(purpose, _)| *purpose == query.purpose)
                .map(|(_, event)| *event)
                .collect(),
            issue: self.issue,
            malformed: self.damaged,
        }
    }
}

#[test]
fn m5c_01_healthy_sync_does_not_query_and_other_requests_are_scoped() {
    let p = Synthetic::default();
    let calls = scope();
    let read_at = utc(&point(3, 9, 30));
    for (trigger, expected) in [
        (Trigger::Healthy, 0),
        (Trigger::ProcessAnomaly, 1),
        (Trigger::BootBoundary, 2),
        (Trigger::Incomplete, 3),
        (Trigger::Requested, 3),
    ] {
        p.calls.borrow_mut().clear();
        let out = collect(&p, trigger, &calls, &target(&[]), read_at, || false);
        assert_eq!(out.queries, expected);
        assert_eq!(p.calls.borrow().len(), expected);
        if trigger == Trigger::ProcessAnomaly {
            assert_eq!(p.calls.borrow()[0], calls.application.unwrap());
        }
    }
    assert!(Window::new(read_at, read_at + 73 * 3_600_000_000).is_err());
    assert!(Window::new(read_at, read_at).is_err());
    println!(
        "M5C-01 healthy/anomaly/boot/incomplete/explicit calls: 0/1/2/3/3; invalid windows rejected"
    );
}

#[test]
fn m5c_02_fault_identity_requires_pid_native_creation_and_app_binding() {
    let queries = scope();
    let q = queries.application.unwrap();
    let main = bound(1, utc(&d(20, 0)));
    let launcher = bound(2, utc(&d(20, 0)));
    let others = Bound {
        owner: Owner {
            app: AppIdentity::Steam(81_000_102),
            ..OWNER
        },
        ..main
    };
    let instances = [main, launcher, others];
    let at = utc(&d(22, 0));
    for (pid, creation, expected) in [
        (
            Scalar::Number(u64::from(main.identity.pid)),
            Scalar::Number(main.creation.0),
            Association::Process(main.identity),
        ),
        (
            Scalar::Number(u64::from(launcher.identity.pid)),
            Scalar::Number(launcher.creation.0),
            Association::Process(launcher.identity),
        ),
        (
            Scalar::Number(u64::from(main.identity.pid)),
            Scalar::Number(main.creation.0 + 1),
            Association::Unrelated,
        ),
        // A System/Execution writer PID is not among the decoded event-data fields.
        (
            Scalar::Null,
            Scalar::Number(main.creation.0),
            Association::Unrelated,
        ),
    ] {
        let event = decode(
            q,
            meta("Application Error", q.purpose, 1000, at, 3),
            pid,
            creation,
        )
        .unwrap()
        .unwrap();
        let source = Synthetic {
            list: vec![(q.purpose, event)],
            ..Synthetic::default()
        };
        let output = collect(
            &source,
            Trigger::ProcessAnomaly,
            &queries,
            &target(&instances),
            at,
            || false,
        );
        assert_eq!(output.incidents[0].association, expected);
        let values = initial(Some(d(20, 0)));
        let end = d(22, 0);
        let outcome = decide(&recovery::rules::Facts {
            log_end: Some(recovery::rules::LogEnd {
                point: &end,
                same_exit: None,
            }),
            incidents: &output.incidents,
            instances: &[main.identity, launcher.identity],
            primary: Some(main.identity),
            ..open(&values)
        });
        assert!(
            outcome.values.end_reason
                == if expected == Association::Process(main.identity) {
                    EndReason::ProcessCrash
                } else {
                    EndReason::Unknown
                }
        );
        assert_eq!(outcome.formal.unwrap().micros(), 7_200_000_000);
    }
    assert!(
        decode(
            q,
            meta("Application Error", q.purpose, 1000, at, 3),
            Scalar::Text("0x1bbd"),
            Scalar::Text(&format!("0x{:x}", main.creation.0))
        )
        .unwrap()
        .is_some()
    );
    println!(
        "M5C-02 matched main/launcher individually; reused PID and writer fields unbound; interval 7200 s"
    );
}

#[test]
fn m5c_03_repeated_and_wrong_providers_do_not_raise_confidence() {
    let queries = scope();
    let q = queries.application.unwrap();
    let at = utc(&d(22, 0));
    assert!(
        decode(
            q,
            meta("XXGame other provider", q.purpose, 1000, at, 7),
            Scalar::Null,
            Scalar::Null
        )
        .unwrap()
        .is_none()
    );
    let report = event(q, "Windows Error Reporting", 1001, at, 7);
    let process = bound(1, utc(&d(20, 0)));
    let fault = decode(
        q,
        meta("Application Error", q.purpose, 1000, at, 8),
        Scalar::Number(u64::from(process.identity.pid)),
        Scalar::Number(process.creation.0),
    )
    .unwrap()
    .unwrap();
    let mut source = Synthetic {
        list: vec![(q.purpose, report), (q.purpose, report)],
        ..Synthetic::default()
    };
    let output = collect(
        &source,
        Trigger::ProcessAnomaly,
        &queries,
        &target(&[process]),
        at,
        || false,
    );
    assert_eq!(output.incidents.len(), 1);
    assert_eq!(output.incidents[0].association, Association::Unrelated);
    source.list.extend([(q.purpose, fault), (q.purpose, fault)]);
    let output = collect(
        &source,
        Trigger::Requested,
        &queries,
        &target(&[process]),
        at,
        || false,
    );
    assert_eq!(
        output
            .incidents
            .iter()
            .filter(|event| event.association == Association::Process(process.identity))
            .count(),
        1
    );
    source.list.push((
        q.purpose,
        Event {
            faulted: None,
            ..fault
        },
    ));
    let inconsistent = collect(
        &source,
        Trigger::Requested,
        &queries,
        &target(&[process]),
        at,
        || false,
    );
    assert_eq!(inconsistent.incidents.len(), 1);
    assert_eq!(inconsistent.issues, [(Purpose::Application, Issue::Stale)]);
    println!("M5C-03 WER alone unbound; duplicate 1000 counted once; conflicting record removed");
}

#[test]
fn m5c_04_system_record_times_do_not_become_game_ends() {
    let queries = scope();
    let q = queries.following_boot.unwrap();
    let old = utc(&d(21, 30));
    let new = utc(&point(3, 9, 0));
    let boot = event(q, "Microsoft-Windows-Kernel-General", 12, new, NEXT.0);
    let unclean = event(q, "Microsoft-Windows-Kernel-Power", 41, new + 1, 13);
    let unexpected = event(q, "EventLog", 6008, new + 2, 14);
    let source = Synthetic {
        list: vec![
            (q.purpose, boot),
            (q.purpose, unclean),
            (q.purpose, unexpected),
            (
                q.purpose,
                Event {
                    number: 8,
                    recorded: ticks(old),
                    ..unclean
                },
            ),
        ],
        ..Synthetic::default()
    };
    let values = initial(Some(d(21, 0)));
    for excluded in [
        None,
        Some(Kind::UncleanBoot),
        Some(Kind::UnexpectedShutdown),
    ] {
        let input = Synthetic {
            list: source
                .list
                .iter()
                .copied()
                .filter(|(_, event)| Some(event.kind) != excluded)
                .collect(),
            ..Synthetic::default()
        };
        let output = collect(
            &input,
            Trigger::BootBoundary,
            &queries,
            &target(&[]),
            new + 10,
            || false,
        );
        assert_eq!(output.boot.unwrap().id, NEXT);
        assert_eq!(
            output.incidents.len(),
            if excluded.is_none() { 2 } else { 1 }
        );
        assert!(
            output
                .incidents
                .iter()
                .all(|event| event.occurred_utc.is_none())
        );
        let result = decide(&recovery::rules::Facts {
            next_boot: Some(NEXT),
            incidents: &output.incidents,
            ..open(&values)
        });
        assert_eq!(result.disposition, Disposition::Archive);
        assert!(result.values.end.is_none() && result.formal.is_none());
        assert!(result.values.end_reason == EndReason::SystemInterrupted);
        assert!(result.values.reason_confidence == Confidence::Suspected);
    }
    println!(
        "M5C-04 41/6008 and single-event controls retain no occurrence or game end; stale boot input excluded"
    );
}

#[test]
fn m5c_05_shutdown_intent_and_confirmed_boot_order_are_distinct() {
    let mut queries = scope();
    let old = queries.prior_shutdown.unwrap();
    let new = queries.following_boot.unwrap();
    let startup = event(
        new,
        "Microsoft-Windows-Kernel-General",
        12,
        utc(&point(3, 9, 0)),
        NEXT.0,
    );
    let requested = event(old, "User32", 1074, utc(&d(22, 0)), 10);
    let shutdown = event(
        old,
        "Microsoft-Windows-Kernel-General",
        13,
        utc(&d(22, 1)),
        11,
    );
    let mut source = Synthetic {
        list: vec![(old.purpose, requested), (new.purpose, startup)],
        ..Synthetic::default()
    };
    let values = initial(Some(d(20, 0)));
    let read_at = utc(&point(3, 9, 1));
    for reason in [EndReason::Unknown, EndReason::SystemShutdown] {
        let output = collect(
            &source,
            Trigger::BootBoundary,
            &queries,
            &target(&[]),
            read_at,
            || false,
        );
        assert_eq!(output.boot.unwrap().id, NEXT);
        let outcome = decide(&recovery::rules::Facts {
            next_boot: Some(NEXT),
            incidents: &output.incidents,
            ..open(&values)
        });
        assert!(outcome.values.end_reason == reason);
        assert!(outcome.formal.is_none() && outcome.values.end.is_none());
        source.list.push((old.purpose, shutdown));
    }
    queries.following_boot = Some(query(new.purpose, utc(&d(21, 0)), read_at, NEXT));
    let reversed = collect(
        &source,
        Trigger::BootBoundary,
        &queries,
        &target(&[]),
        read_at,
        || false,
    );
    assert_eq!(
        reversed.issues,
        [(Purpose::FollowingBoot, Issue::InvalidWindow)]
    );
    assert_eq!(reversed.queries, 0);
    println!(
        "M5C-05 intent alone unknown; 1074/13 and 12 indicate suspected shutdown; overlapping windows rejected"
    );
}

#[test]
fn m5c_06_missing_limited_cancelled_and_invalid_fields_are_distinct() {
    let queries = scope();
    let q = queries.application.unwrap();
    let at = utc(&d(22, 0));
    for issue in [
        None,
        Some(Issue::AccessDenied),
        Some(Issue::MissingChannel),
        Some(Issue::Limited),
        Some(Issue::Timeout),
        Some(Issue::Stale),
    ] {
        let p = Synthetic {
            issue,
            ..Synthetic::default()
        };
        let result = collect(
            &p,
            Trigger::ProcessAnomaly,
            &queries,
            &target(&[]),
            at,
            || false,
        );
        assert!(result.incidents.is_empty());
        assert_eq!(
            result.issues,
            issue
                .map(|issue| (q.purpose, issue))
                .into_iter()
                .collect::<Vec<_>>()
        );
        assert_eq!(p.calls.borrow().len(), 1);
    }
    let p = Synthetic::default();
    let result = collect(
        &p,
        Trigger::ProcessAnomaly,
        &queries,
        &target(&[]),
        at,
        || true,
    );
    assert_eq!(result.issues, [(q.purpose, Issue::Cancelled)]);
    assert!(p.calls.borrow().is_empty());
    let missing = decode(
        q,
        meta("Application Error", q.purpose, 1000, at, 7),
        Scalar::Null,
        Scalar::Null,
    )
    .unwrap()
    .unwrap();
    assert!(missing.faulted.is_none());
    assert_eq!(
        decode(
            q,
            meta("Application Error", q.purpose, 1000, q.window.end, 7),
            Scalar::Null,
            Scalar::Null,
        ),
        Ok(None)
    );
    for invalid in ["１２３", "另一个本地化值", "0x", "+1", "4294967296"] {
        let value = decode(
            q,
            meta("Application Error", q.purpose, 1000, at, 7),
            Scalar::Text(invalid),
            Scalar::Null,
        );
        assert_eq!(value, Err(Issue::Malformed));
    }
    assert_eq!(
        Windows.read(q, Instant::now(), &mut || false).issue,
        Some(Issue::Timeout)
    );
    assert_eq!(
        Windows
            .read(q, Instant::now() + MAX_WAIT, &mut || true)
            .issue,
        Some(Issue::Cancelled)
    );
    assert_eq!(owned_handles(), 0);
    println!(
        "M5C-06 six query outcomes, cancellation, five invalid numeric fields, missing identity; owned handles 0"
    );
}

#[test]
fn m5c_07_native_boot_probe() {
    let ticks = std::env::var("ATLAS_TEST_RECOVERY_BOOT_TICKS").ok();
    let number = std::env::var("ATLAS_TEST_RECOVERY_BOOT_NUMBER").ok();
    let (ticks, number) = match (ticks, number) {
        (None, None) => return, // Independent guest evidence is recorded by the opt-in invocation below.
        (Some(ticks), Some(number)) => (ticks, number),
        _ => panic!("boot probe requires both independent reference fields"),
    };
    let number: u64 = number.parse().expect("boot reference number format");
    let time = FileTime(ticks.parse().expect("boot reference time format"));
    let at = time.utc().expect("boot reference range");
    let native = |start, end| {
        Windows.read(
            query(Purpose::FollowingBoot, start, end, BootId(number)),
            Instant::now() + MAX_WAIT,
            &mut || false,
        )
    };
    let independent_window = native(at - 2_000_000, at + 2_000_000);
    assert_eq!(independent_window.issue, None);
    assert_eq!(independent_window.malformed, 0);
    let matching_record = |event: &&Event| event.kind == Kind::Boot && event.number == number;
    let references: Vec<_> = independent_window
        .records
        .iter()
        .filter(matching_record)
        .collect();
    let exact_ticks = references
        .iter()
        .filter(|event| event.recorded == time)
        .count();
    println!(
        "M5C-07 comparison candidates={} record={} exact_ticks={exact_ticks}",
        independent_window.records.len(),
        references.len()
    );
    assert_eq!(references.len(), 1);
    let recorded = references[0]
        .recorded
        .utc()
        .expect("native boot time range");
    let positive = native(recorded, recorded + 1);
    assert_eq!(positive.issue, None);
    assert_eq!(positive.malformed, 0);
    let matched = positive.records.iter().filter(matching_record).count();
    assert_eq!(matched, 1, "exact positive window lost the boot record");
    let negative = native(recorded + 1, recorded + 2);
    assert_eq!(negative.issue, None);
    let excluded = negative
        .records
        .iter()
        .filter(|item| item.kind == Kind::Boot && item.number == number)
        .count();
    assert_eq!(excluded, 0);
    assert_eq!(owned_handles(), 0);
    println!(
        "M5C-07 native System/Kernel-General 12 independent=1 positive={matched} negative={excluded} malformed=0 handles=0"
    );
}

#[test]
fn m5c_08_structured_results_and_diagnostics_drop_private_markers() -> io::Result<()> {
    let sandbox = sandbox::Sandbox::new()?;
    let before = sandbox.snapshot()?;
    let marker = "XXGame-synthetic-event-body-marker";
    let q = scope().application.unwrap();
    let at = utc(&d(22, 0));
    let private_message = format!("unrelated path and event body {marker} 日本語");
    assert!(private_message.contains(marker));
    let invalid = decode(
        q,
        meta("Application Error", q.purpose, 1000, at, 6),
        Scalar::Text(&private_message),
        Scalar::Null,
    )
    .unwrap_err();
    let ignored = decode(
        q,
        meta(&private_message, q.purpose, 1000, at, 6),
        Scalar::Null,
        Scalar::Null,
    )
    .unwrap();
    let event = event(q, "Application Error", 1000, at, 6);
    assert!(!format!("{invalid:?} {ignored:?} {event:?}").contains(marker));
    assert_eq!(sandbox.snapshot()?, before);
    sandbox.cleanup()?;
    println!("M5C-08 marker positive input 1; structured, debug, error and temporary files 0");
    Ok(())
}
