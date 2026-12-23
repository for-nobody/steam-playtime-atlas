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
pub(crate) use storage::domain;
pub(crate) use timing::clock;
#[path = "support/clock.rs"]
mod fixtures;

use clock::{Evidence, resolve};
use collection::log_events::{
    Action, AppIdentity, LocalTimestamp, LogRole, Observation, SourceLine,
};
use domain::{Completeness, Confidence, EndReason, LocalClock, Precision, TimeSource};
use fixtures::SyntheticRules;
use storage::schema::runtime::OpenState;
use timing::sessions::{
    Activity, Continuity, Disposition, Event, Group, Instance, Outcome, Sessions,
};

const A: AppIdentity = AppIdentity::Steam(81_000_101);
const B: AppIdentity = AppIdentity::UnverifiedUnsigned(4_294_967_305);
const HOUR: u32 = 3600;
const MINUTE: u32 = 60;
const UNKNOWN: Group = Group {
    app: A,
    account: None,
};

struct Sample {
    observation: Observation,
    ordinal: u8,
    account: Option<[u8; 16]>,
    instance: Option<Instance>,
    continuity: Continuity,
    confirmed_alive: bool,
}

impl Sample {
    fn new(ordinal: u8, seconds: u32, action: Action) -> Self {
        let start = u64::from(ordinal) * 64;
        Self {
            observation: Observation {
                source: SourceLine {
                    role: LogRole::Previous,
                    bytes: start..start + 64,
                    number: u64::from(ordinal),
                },
                time: LocalTimestamp {
                    year: 2032,
                    month: 1,
                    day: 2,
                    hour: (seconds / HOUR) as u8,
                    minute: (seconds / MINUTE % MINUTE) as u8,
                    second: (seconds % MINUTE) as u8,
                },
                app: A,
                action,
            },
            ordinal,
            account: None,
            instance: None,
            continuity: Continuity::Unproven,
            confirmed_alive: false,
        }
    }

    fn apply(&self, sessions: &mut Sessions) -> Outcome {
        let time = resolve(
            LocalClock {
                time: self.observation.time,
                microsecond: 0,
            },
            Precision::Second,
            Evidence {
                utc: None,
                offset: Some(600),
                zone: None,
                source: TimeSource::Observed,
            },
            &SyntheticRules,
        )
        .unwrap();
        let outcome = sessions
            .consume(Event {
                observation: &self.observation,
                generation: if self.observation.source.role == LogRole::Previous {
                    1
                } else {
                    2
                },
                sequence: usize::from(self.ordinal),
                opening_id: [self.ordinal; 16],
                account: self.account,
                instance: self.instance,
                continuity: self.continuity,
                confirmed_alive: self.confirmed_alive.then(|| time.endpoint.clone()),
                defer_remove: false,
                time,
            })
            .unwrap();
        assert_eq!(outcome.sequence, usize::from(self.ordinal));
        outcome
    }
}

fn add(pid: u32) -> Action {
    Action::Add { pid }
}

fn stop(pid: u32) -> Action {
    Action::StopTracking {
        pid,
        exit_code: None,
    }
}

const REMOVE: Action = Action::RemoveFromRunningList;

fn unknown_reason(session: &timing::sessions::Closed) {
    assert!(session.values.end_reason == EndReason::Unknown);
    assert!(session.values.reason_confidence == Confidence::Unknown);
}

fn duration(session: &timing::sessions::Closed) -> i64 {
    assert!(session.values.completeness == Completeness::Complete);
    session.values.end.as_ref().unwrap().utc_micros.unwrap()
        - session.values.start.as_ref().unwrap().utc_micros.unwrap()
}

#[test]
fn m4b_01_three_processes_share_one_session() {
    let times = [
        20 * HOUR,
        20 * HOUR + MINUTE,
        20 * HOUR + 2 * MINUTE,
        20 * HOUR + 3 * MINUTE,
        20 * HOUR + 30 * MINUTE,
        21 * HOUR,
    ];
    let mut state = Sessions::default();
    for (index, ((time, action), count)) in times
        .into_iter()
        .zip([add(1), add(2), add(3), stop(1), stop(2), stop(3)])
        .zip([1, 2, 3, 2, 1, 0])
        .enumerate()
    {
        let mut event = Sample::new((index + 1) as u8, time, action);
        if index >= 3 {
            event.observation.source.role = LogRole::Current;
        }
        let step = event.apply(&mut state);
        assert!(step.closed.is_none());
        assert_eq!(step.open, Some([1; 16]));
        assert_eq!(state.open(UNKNOWN).unwrap().0.processes.len(), count);
    }
    let mut remove = Sample::new(7, 21 * HOUR + 2 * MINUTE, REMOVE);
    remove.observation.source.role = LogRole::Current;
    let end = remove.apply(&mut state).closed.unwrap();
    assert_eq!(end.id, [1; 16]);
    assert_eq!(duration(&end), 3_600_000_000);
    assert_eq!(
        end.values.end.as_ref().unwrap().local.unwrap().time.hour,
        21
    );
    unknown_reason(&end);
    assert!(state.open(UNKNOWN).is_none());
    println!("M4B-01 process_counts=1,2,3,2,1,0 originals=1 end=21:00 duration_s=3600");
}

#[test]
fn m4b_02_eof_leaves_a_pending_start_and_then_a_stop_candidate() {
    let start = Sample::new(1, 20 * HOUR, add(1));
    let stop = Sample::new(2, 21 * HOUR, stop(1));
    let remove = Sample::new(3, 21 * HOUR + 2 * MINUTE, REMOVE);
    let mut full = Sessions::default();
    start.apply(&mut full);
    stop.apply(&mut full);
    let expected = remove.apply(&mut full).closed.unwrap();

    let mut partial = Sessions::default();
    assert_eq!(start.apply(&mut partial).open, Some([1; 16]));
    let (open, activity) = partial.open(UNKNOWN).unwrap();
    assert_eq!(activity, Activity::Pending);
    assert!(open.end_candidate.is_none() && open.last_reliable.is_none());
    let mut partial = Sessions::restore(partial.into_open()).unwrap();
    assert_eq!(stop.apply(&mut partial).open, Some([1; 16]));
    let (open, activity) = partial.open(UNKNOWN).unwrap();
    assert_eq!(open.state, OpenState::NeedsReview);
    assert_eq!(activity, Activity::Pending);
    assert!(open.end_candidate.is_some() && open.last_reliable.is_none());
    let mut partial = Sessions::restore(partial.into_open()).unwrap();
    let end = remove.apply(&mut partial).closed.unwrap();
    assert_eq!(end.id, expected.id);
    assert!(end.values == expected.values);
    assert_eq!(duration(&end), 3_600_000_000);

    let mut tracked = Sessions::default();
    let mut start_live = Sample::new(1, 20 * HOUR, add(1));
    start_live.confirmed_alive = true;
    start_live.apply(&mut tracked);
    assert_eq!(tracked.open(UNKNOWN).unwrap().1, Activity::Active);
    let end = remove.apply(&mut tracked).closed.unwrap();
    assert_eq!(duration(&end), 3_720_000_000);
    assert!(end.values.last_reliable.is_some());
    unknown_reason(&end);
    println!(
        "M4B-02 through_stop_s=3600 remove_only_boundary_s=3720 matching_id=true confirmed_alive=1"
    );
}

#[test]
fn m4b_03_orphan_stops_and_remove_do_not_create_zero_length_games() {
    for with_stops in [true, false] {
        let mut state = Sessions::default();
        if with_stops {
            for (index, pid) in [1, 2].into_iter().enumerate() {
                let step = Sample::new((index + 1) as u8, 20 * HOUR + index as u32, stop(pid))
                    .apply(&mut state);
                assert!(step.closed.is_none());
                assert_eq!(step.open, Some([1; 16]));
            }
        }
        let end = Sample::new(3, 20 * HOUR + 2, REMOVE)
            .apply(&mut state)
            .closed
            .unwrap();
        assert!(end.values.completeness == Completeness::MissingStart);
        assert!(end.values.start.is_none() && end.values.end.is_some());
        assert_eq!(
            end.values.end.unwrap().local.unwrap().time.second,
            if with_stops { 1 } else { 2 }
        );
        assert!(state.open(UNKNOWN).is_none());
    }
    println!("M4B-03 missing_start=2 false_zero=0");
}

#[test]
fn m4b_04_duplicates_unknown_processes_and_pid_reuse_are_distinct() {
    let mut first = Sample::new(1, 20 * HOUR, add(1));
    first.instance = Some(Instance {
        ordinal: 90,
        created_utc: None,
    });
    let mut state = Sessions::default();
    first.apply(&mut state);
    assert_eq!(first.apply(&mut state).disposition, Disposition::Replayed);
    let mut repeated = Sample::new(2, 20 * HOUR, add(1));
    repeated.instance = first.instance;
    let repeated = repeated.apply(&mut state);
    assert_eq!(repeated.disposition, Disposition::AlreadyTracking);
    assert_eq!(repeated.open, Some([1; 16]));
    assert_eq!(
        Sample::new(3, 20 * HOUR, stop(9))
            .apply(&mut state)
            .disposition,
        Disposition::UnmatchedProcess
    );
    assert_eq!(
        Sample::new(4, 20 * HOUR, add(1))
            .apply(&mut state)
            .disposition,
        Disposition::UnverifiedReuse
    );
    let (open, _) = state.open(UNKNOWN).unwrap();
    assert_eq!(open.state, OpenState::NeedsReview);
    assert_eq!(open.processes.len(), 1);
    assert!(open.processes.values().all(Option::is_none));
    assert_eq!(
        Sample::new(5, 20 * HOUR, stop(1))
            .apply(&mut state)
            .disposition,
        Disposition::UnmatchedProcess
    );
    println!(
        "M4B-04 replay=1 known_instance_repeated=1 unmatched_stops=2 unverified_reuse=1 processes=1"
    );
}

#[test]
fn m4b_05_explicit_same_second_restarts_are_not_deduplicated() {
    let mut state = Sessions::default();
    let mut ids = Vec::new();
    for index in [1, 4] {
        Sample::new(index, 20 * HOUR, add(1)).apply(&mut state);
        Sample::new(index + 1, 20 * HOUR, stop(1)).apply(&mut state);
        let closed = Sample::new(index + 2, 20 * HOUR, REMOVE)
            .apply(&mut state)
            .closed
            .unwrap();
        assert_eq!(duration(&closed), 0);
        ids.push(closed.id);
    }
    assert_eq!(ids, [[1; 16], [4; 16]]);
    println!("M4B-05 originals=2 unique_ids=2 zero_duration=2");
}

#[test]
fn m4b_06_overlapping_app_and_confirmed_account_keys_remain_separate() {
    let mut state = Sessions::default();
    let keys = [
        Group {
            app: A,
            account: Some([1; 16]),
        },
        Group {
            app: A,
            account: Some([2; 16]),
        },
        UNKNOWN,
        Group {
            app: B,
            account: None,
        },
    ];
    for (index, group) in keys.into_iter().enumerate() {
        let ordinal = (index + 1) as u8;
        let mut start = Sample::new(ordinal, 20 * HOUR, add(u32::from(ordinal)));
        start.observation.app = group.app;
        start.account = group.account;
        start.apply(&mut state);
    }
    assert_eq!(
        Sample::new(5, 20 * HOUR, stop(1))
            .apply(&mut state)
            .disposition,
        Disposition::AmbiguousAccount
    );
    assert_eq!(
        Sample::new(6, 20 * HOUR, REMOVE)
            .apply(&mut state)
            .disposition,
        Disposition::AmbiguousAccount
    );
    for (index, group) in keys.into_iter().enumerate() {
        let mut remove = Sample::new((index + 7) as u8, 20 * HOUR, REMOVE);
        remove.observation.app = group.app;
        remove.account = group.account;
        let closed = remove.apply(&mut state).closed.unwrap();
        assert!(closed.group == group);
        assert_eq!(closed.id, [(index + 1) as u8; 16]);
    }
    assert_eq!(state.into_open().count(), 0);
    println!("M4B-06 apps=2 confirmed_accounts=2 unknown_groups=2 ambiguous_events=2");
}

#[test]
fn m4b_07_handoff_needs_positive_evidence_and_independence_closes_without_guessing() {
    for continuity in [
        Continuity::SameLaunch,
        Continuity::Independent,
        Continuity::Unproven,
    ] {
        let mut state = Sessions::default();
        Sample::new(1, 20 * HOUR, add(1)).apply(&mut state);
        Sample::new(2, 20 * HOUR + MINUTE, stop(1)).apply(&mut state);
        let mut next = Sample::new(3, 21 * HOUR, add(2));
        next.continuity = continuity;
        let outcome = next.apply(&mut state);
        match continuity {
            Continuity::SameLaunch => {
                assert!(outcome.closed.is_none());
                assert_eq!(outcome.open, Some([1; 16]));
                assert!(state.open(UNKNOWN).unwrap().0.end_candidate.is_none());
            }
            Continuity::Independent => {
                let previous = outcome.closed.unwrap();
                assert!(previous.values.completeness == Completeness::MissingEnd);
                assert!(previous.values.end.is_none());
                assert!(previous.unconfirmed_end.is_some());
                assert_eq!(outcome.open, Some([3; 16]));
            }
            Continuity::Unproven => {
                assert!(outcome.closed.is_none());
                assert_eq!(outcome.disposition, Disposition::UncertainHandoff);
                assert_eq!(outcome.open, Some([1; 16]));
                assert!(state.open(UNKNOWN).unwrap().0.end_candidate.is_some());
            }
        }
    }
    println!("M4B-07 same_launch=1 independent=1 unresolved=1");
}

#[test]
fn m4b_08_exit_codes_do_not_assign_reasons_and_reversed_times_conflict() {
    for exit_code in [Some(0), Some(-7), None] {
        let mut state = Sessions::default();
        Sample::new(1, 20 * HOUR, add(1)).apply(&mut state);
        Sample::new(2, 21 * HOUR, Action::StopTracking { pid: 1, exit_code }).apply(&mut state);
        let closed = Sample::new(3, 21 * HOUR + MINUTE, REMOVE)
            .apply(&mut state)
            .closed
            .unwrap();
        unknown_reason(&closed);
        assert_eq!(duration(&closed), 3_600_000_000);
    }
    let mut state = Sessions::default();
    Sample::new(1, 21 * HOUR, add(1)).apply(&mut state);
    let reversed = Sample::new(2, 20 * HOUR, REMOVE)
        .apply(&mut state)
        .closed
        .unwrap();
    assert!(reversed.values.completeness == Completeness::Conflict);
    assert_eq!(reversed.values.end.unwrap().local.unwrap().time.hour, 20);
    println!("M4B-08 unknown_reason=3 duration_s=3600 reversed_conflict=1");
}
