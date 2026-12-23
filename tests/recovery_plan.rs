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
#[path = "support/fixtures.rs"]
mod fixtures;
#[path = "support/sandbox.rs"]
pub mod sandbox;
#[path = "support/clock.rs"]
mod synthetic_clock;
#[path = "support/timing_store.rs"]
mod timing_store;
#[path = "support/storage.rs"]
mod vault;

use cases::{BOOT, NEXT_BOOT, SECOND, d, initial, observed, point, utc};
use collection::{
    app_names::NameInputs,
    dual_logs::ReadLimits,
    log_events::{AppIdentity, LogRole, Observation, SourceLine, parse_log_line},
};
use domain::{Completeness, EndReason, Endpoint, LocalClock, Precision, TimeSource};
use fixtures::{Fixture, Scenario};
use recovery::{
    events::BootAnchor,
    planning::{Archived, Late, OpenChange, PairInput, Scene, idle, late, pair},
    process::{Bound, FileTime, Owner},
    rules::{Basis, ProcessIdentity, ProcessRead, ProcessState, Unavailable},
};
use schema::Store;
use schema::runtime::{
    OpenProcess, OpenSession, OpenState,
    writer::{CollectionBase, CollectionCandidate},
};
use std::{io, path::PathBuf};
use timing::commit::PlanIssue;
use timing::sessions::{Continuity, Group, Sessions};
use timing::snapshot::{TimeValue, classify_values};

const APP: AppIdentity = AppIdentity::Steam(81_000_101);
const START: &str = "Steam Root/logs/gameprocess_log.previous.txt";
const CURRENT: &str = "Steam Root/logs/gameprocess_log.txt";
const ID: [u8; 16] = [8; 16];
const EPOCH: i64 = 116_444_736_000_000_000;

struct Case {
    store: Store,
    source: Fixture,
    vault: vault::Fixture,
}

impl Case {
    fn new(scenario: Scenario) -> io::Result<Self> {
        let source = Fixture::new(scenario)?;
        let disk = vault::Fixture::new()?;
        let store = disk.initial();
        Ok(Self {
            store,
            source,
            vault: disk,
        })
    }

    fn both() -> io::Result<Self> {
        let mut case = Self::new(Scenario::F00Empty)?;
        case.source.sandbox.write(START, b"")?;
        Ok(case)
    }

    fn root(&self) -> PathBuf {
        self.source.sandbox.path("Steam Root").unwrap()
    }

    fn scan<'a>(&self, base: &'a CollectionBase) -> CollectionCandidate<'a> {
        base.scan(
            Some(&self.root()),
            ReadLimits::default(),
            &NameInputs::default(),
            || false,
        )
        .unwrap()
    }

    fn seed(&mut self, start: Endpoint, processes: &[Bound]) {
        let value = OpenSession {
            id: ID,
            app: APP,
            account: None,
            state: OpenState::Tracking,
            start: Some(start),
            end_candidate: None,
            last_reliable: None,
            processes: processes
                .iter()
                .map(|bound| {
                    (
                        OpenProcess {
                            pid: bound.identity.pid,
                            instance: bound.identity.ordinal,
                        },
                        Some(bound.identity.created_utc),
                    )
                })
                .collect(),
        };
        self.store
            .test_runtime_write()
            .unwrap()
            .stage_open(&value)
            .unwrap()
            .commit()
            .unwrap();
    }
}

fn bind(device: [u8; 16], n: u32, born: &Endpoint) -> Bound {
    let at = utc(born);
    Bound {
        owner: Owner {
            device,
            session: ID,
            app: APP,
            account: None,
        },
        identity: ProcessIdentity {
            boot: BOOT,
            pid: 7100 + n,
            ordinal: u64::from(n),
            created_utc: at,
        },
        creation: FileTime(u64::try_from(EPOCH + at * 10).unwrap()),
    }
}

fn scene<'a>(bounds: &'a [Bound], reads: &'a [ProcessRead], checked: &Endpoint) -> Scene<'a> {
    Scene {
        owner: bounds[0].owner,
        boot: BOOT,
        checked_utc: utc(checked),
        following_boot: None,
        bindings: bounds,
        reads,
        roster_known: true,
        primary: Some(bounds[0].identity),
        tracker_interrupted: false,
        incidents: &[],
        incident_gap: None,
        observed_stop: None,
    }
}

fn read(bound: Bound, endpoint: Endpoint, exited: bool) -> ProcessRead {
    observed(bound.identity, endpoint, exited, 0)
}

fn event(message: &str, number: u64, position: u64) -> Observation {
    parse_log_line(
        message.as_bytes(),
        SourceLine {
            role: LogRole::Current,
            bytes: position..position + message.len() as u64 + 2,
            number,
        },
    )
    .unwrap()
}

fn incoming<'a>(
    observation: &'a Observation,
    scene: Option<&'a Scene<'a>>,
    continuity: Continuity,
) -> PairInput<'a> {
    let resolved = timing::clock::resolve(
        LocalClock {
            time: observation.time,
            microsecond: 0,
        },
        Precision::Second,
        timing::clock::Evidence {
            utc: None,
            offset: Some(600),
            zone: None,
            source: TimeSource::Observed,
        },
        &synthetic_clock::SyntheticRules,
    )
    .unwrap();
    PairInput {
        observation,
        generation: 1,
        sequence: usize::try_from(observation.source.number - 1).unwrap(),
        time: resolved,
        account: None,
        instance: None,
        continuity,
        scene,
    }
}

fn seconds(values: &domain::SessionValues) -> Option<i64> {
    match classify_values(values) {
        TimeValue::Formal(span) => Some(span.micros() / SECOND),
        _ => None,
    }
}

#[test]
fn m5d_01_no_log_progress_needed_for_verified_last_exit_plan() -> io::Result<()> {
    let mut case = Case::both()?;
    let device = case.store.state().unwrap().device_id;
    let bounds = [bind(device, 1, &d(20, 0)), bind(device, 2, &d(20, 0))];
    case.seed(d(20, 0), &bounds);
    let base = case.store.collection_base().unwrap();
    let candidate = case.scan(&base);
    assert_eq!(candidate.observations().count(), 0);
    let two = [
        read(bounds[0], d(21, 50), true),
        read(bounds[1], d(22, 0), false),
    ];
    let open = idle(
        &candidate,
        &Scene {
            tracker_interrupted: true,
            ..scene(&bounds, &two, &d(22, 0))
        },
    )
    .unwrap();
    assert!(matches!(open.change, OpenChange::Update(_)));
    assert_eq!(open.live, Some(utc(&d(22, 0))));
    let final_reads = [
        read(bounds[0], d(21, 50), true),
        read(bounds[1], d(22, 1), true),
    ];
    let closed = idle(
        &candidate,
        &Scene {
            tracker_interrupted: true,
            ..scene(&bounds, &final_reads, &d(22, 2))
        },
    )
    .unwrap();
    let OpenChange::Archive(values) = closed.change else {
        panic!("recovery archive plan");
    };
    assert_eq!(closed.before.id, ID);
    assert_eq!(closed.basis, Basis::AllProcessesExited);
    assert_eq!(seconds(&values), Some(7260));
    assert_eq!(closed.base.data_version(), base.data_version());
    assert!(&case.store.restore_cursor().unwrap() == base.cursor());
    assert_eq!(case.store.collection_base().unwrap().open().len(), 1);
    println!(
        "M5D-01 zero new observations, alive then recovered plan, same ID, 7260 s, baseline unchanged"
    );
    Ok(())
}

#[test]
fn m5d_02_real_observation_time_is_kept_and_failed_query_does_not_extend_it() -> io::Result<()> {
    let mut case = Case::both()?;
    let device = case.store.state().unwrap().device_id;
    let bounds = [bind(device, 1, &d(20, 0))];
    case.seed(d(20, 0), &bounds);
    let base = case.store.collection_base().unwrap();
    let candidate = case.scan(&base);
    let reads = [read(bounds[0], d(21, 5), false)];
    let decision = idle(&candidate, &scene(&bounds, &reads, &d(21, 5))).unwrap();
    let OpenChange::Update(next) = decision.change else {
        panic!("updated living bound");
    };
    assert_eq!(next.last_reliable.as_ref().map(utc), Some(utc(&d(21, 5))));
    assert_eq!(next.start.as_ref().map(utc), Some(utc(&d(20, 0))));
    case.store
        .test_runtime_write()
        .unwrap()
        .stage_open(&next)
        .unwrap()
        .commit()
        .unwrap();
    drop(candidate);
    case.store = Store::open_write(&case.vault.parent()).unwrap();
    let base = case.store.collection_base().unwrap();
    let candidate = case.scan(&base);
    let unavailable = ProcessRead {
        identity: bounds[0].identity,
        read_utc: utc(&d(21, 6)),
        state: ProcessState::Unavailable(Unavailable::AccessDenied),
    };
    let decision = idle(&candidate, &scene(&bounds, &[unavailable], &d(21, 6))).unwrap();
    assert!(matches!(decision.change, OpenChange::Keep));
    assert_eq!(decision.live, None);
    assert_eq!(
        decision.before.last_reliable.as_ref().map(utc),
        Some(utc(&d(21, 5)))
    );
    println!("M5D-02 actual 21:05 retained after query denial; no extended provisional result");
    Ok(())
}

#[test]
fn m5d_03_restart_pending_and_split_are_independent_plans() -> io::Result<()> {
    let mut case = Case::both()?;
    let bounds = [bind(case.store.state().unwrap().device_id, 1, &d(20, 0))];
    case.seed(d(20, 0), &bounds);
    let base = case.store.collection_base().unwrap();
    let candidate = case.scan(&base);
    let lost = scene(&bounds, &[], &point(3, 9, 0));
    let pending = idle(&candidate, &lost).unwrap();
    assert!(matches!(pending.change, OpenChange::Keep));
    let boot = BootAnchor {
        id: NEXT_BOOT,
        recorded_utc: utc(&point(3, 8, 59)),
    };
    let restart = Scene {
        following_boot: Some(boot),
        ..lost
    };
    let recovered = idle(&candidate, &restart).unwrap();
    let OpenChange::Archive(values) = recovered.change else {
        panic!("missing end plan");
    };
    assert!(values.completeness == Completeness::MissingEnd && values.end.is_none());
    assert!(values.end_reason == EndReason::Unknown);
    let mut state = Sessions::restore(base.open().iter().cloned()).unwrap();
    let add = event("[2032-01-03 09:00:00] AppID 81000101 adding PID 7101", 1, 0);
    assert!(matches!(
        pair(
            &base,
            &mut state,
            incoming(&add, None, Continuity::Independent),
            true,
        ),
        Err(PlanIssue::UnrepresentableOpen)
    ));
    assert_eq!(
        state
            .open(Group {
                app: APP,
                account: None
            })
            .unwrap()
            .0
            .id,
        ID
    );
    let first = pair(
        &base,
        &mut state,
        incoming(&add, Some(&restart), Continuity::Independent),
        true,
    )
    .unwrap();
    assert_eq!(first.before.unwrap().id, ID);
    let old = first.outcome.closed.unwrap();
    assert_eq!(old.id, ID);
    assert!(old.values.end.is_none());
    let next = first.after.unwrap();
    assert_ne!(next.id, ID);
    assert_eq!(first.outcome.open, Some(next.id));
    assert_eq!(first.outcome.sequence, 0);
    assert_eq!(next.start.unwrap().utc_micros, Some(utc(&point(3, 9, 0))));
    drop(candidate);
    case.store = Store::open_write(&case.vault.parent()).unwrap();
    let base = case.store.collection_base().unwrap();
    let mut after_reopen = Sessions::restore(base.open().iter().cloned()).unwrap();
    let repeat = pair(
        &base,
        &mut after_reopen,
        incoming(&add, Some(&restart), Continuity::Independent),
        true,
    )
    .unwrap();
    assert_eq!(repeat.outcome.closed.unwrap().id, ID);
    assert_eq!(repeat.outcome.open, Some(next.id));
    println!(
        "M5D-03 pending and restart missing end differ; independent Add yields two results, claim sequence 0"
    );
    Ok(())
}

#[test]
fn m5d_04_tracks_a_live_process_past_remove_and_keeps_a_hard_conflict() -> io::Result<()> {
    let mut case = Case::both()?;
    let bounds = [bind(case.store.state().unwrap().device_id, 1, &d(20, 0))];
    case.seed(d(20, 0), &bounds);
    let base = case.store.collection_base().unwrap();
    let remove = event(
        "[2032-01-02 21:00:00] Remove 81000101 from running list",
        2,
        56,
    );
    let alive = read(bounds[0], d(21, 5), false);
    let exited = read(bounds[0], d(21, 15), true);
    let only_live = [read(bounds[0], d(21, 5), false)];
    let lost = Scene {
        tracker_interrupted: true,
        ..scene(&bounds, &only_live, &d(21, 5))
    };
    let mut state = Sessions::restore(base.open().iter().cloned()).unwrap();
    let outcome = pair(
        &base,
        &mut state,
        incoming(&remove, Some(&lost), Continuity::Unproven),
        true,
    )
    .unwrap();
    assert!(outcome.deferred && outcome.outcome.closed.is_none());
    assert_eq!(
        outcome.after.unwrap().last_reliable.as_ref().map(utc),
        Some(utc(&d(21, 5)))
    );
    let compared = scene(&bounds, &only_live, &d(21, 5));
    let mut state = Sessions::restore(base.open().iter().cloned()).unwrap();
    let hard = pair(
        &base,
        &mut state,
        incoming(&remove, Some(&compared), Continuity::Unproven),
        true,
    )
    .unwrap();
    let hard = hard.outcome.closed.unwrap();
    assert!(hard.values.completeness == Completeness::Conflict);
    assert_eq!(seconds(&hard.values), None);
    let reads = [alive, exited];
    for input in [
        &reads[..],
        &[
            read(bounds[0], d(21, 15), true),
            read(bounds[0], d(21, 5), false),
        ],
    ] {
        let evidence = Scene {
            tracker_interrupted: true,
            ..scene(&bounds, input, &d(21, 16))
        };
        let mut state = Sessions::restore(base.open().iter().cloned()).unwrap();
        let result = pair(
            &base,
            &mut state,
            incoming(&remove, Some(&evidence), Continuity::Unproven),
            true,
        )
        .unwrap();
        assert_eq!(seconds(&result.outcome.closed.unwrap().values), Some(4500));
    }
    let delayed = d(21, 16);
    let mut past_stop = base.open()[0].clone();
    past_stop.processes.clear();
    past_stop.state = OpenState::NeedsReview;
    past_stop.end_candidate = Some(delayed.clone());
    let observed_late = event(
        "[2032-01-02 21:17:00] Remove 81000101 from running list",
        3,
        122,
    );
    let mut state = Sessions::restore([past_stop]).unwrap();
    let delayed_proof = Scene {
        observed_stop: Some((bounds[0].identity, &delayed)),
        ..scene(&bounds, &reads, &d(21, 18))
    };
    let late = pair(
        &base,
        &mut state,
        incoming(&observed_late, Some(&delayed_proof), Continuity::Unproven),
        true,
    )
    .unwrap();
    assert_eq!(seconds(&late.outcome.closed.unwrap().values), Some(4500));
    println!(
        "M5D-04 tracker break keeps running; conflict excluded; two orders and delayed Stop give 4500 s"
    );
    Ok(())
}

#[test]
fn m5d_05_sleep_continues_same_instance_and_boot_reuse_does_not() -> io::Result<()> {
    let mut case = Case::both()?;
    let bounds = [bind(case.store.state().unwrap().device_id, 1, &d(21, 30))];
    case.seed(d(21, 30), &bounds);
    let base = case.store.collection_base().unwrap();
    let candidate = case.scan(&base);
    let saved = [
        read(bounds[0], point(3, 3, 0), false),
        read(bounds[0], point(3, 4, 30), true),
    ];
    let plan = idle(&candidate, &scene(&bounds, &saved, &point(3, 4, 31))).unwrap();
    let OpenChange::Archive(before) = plan.change else {
        panic!("same boot end plan");
    };
    assert_eq!(seconds(&before), Some(25200));
    let next = Bound {
        identity: ProcessIdentity {
            boot: NEXT_BOOT,
            ..bounds[0].identity
        },
        ..bounds[0]
    };
    let unrelated = [read(next, point(3, 4, 30), true)];
    let result = idle(&candidate, &scene(&bounds, &unrelated, &point(3, 4, 31))).unwrap();
    assert!(matches!(result.change, OpenChange::Keep));
    let result = idle(
        &candidate,
        &Scene {
            following_boot: Some(BootAnchor {
                id: NEXT_BOOT,
                recorded_utc: utc(&point(3, 4, 0)),
            }),
            ..scene(&bounds, &unrelated, &point(3, 4, 31))
        },
    )
    .unwrap();
    let OpenChange::Archive(values) = result.change else {
        panic!("old boot missing end plan");
    };
    assert!(values.completeness == Completeness::MissingEnd && values.end.is_none());
    println!("M5D-05 25200 s across sleep; newer boot PID reuse has no terminal interval");
    Ok(())
}

#[test]
fn m5d_06_late_evidence_requires_a_unique_bound_instance() -> io::Result<()> {
    let mut case = Case::both()?;
    let base = case.store.collection_base().unwrap();
    let process = bind(base.device(), 1, &d(20, 0));
    let mut values = initial(Some(d(20, 0)));
    values.end = Some(d(22, 10));
    values.completeness = Completeness::Complete;
    let saved = Archived {
        owner: process.owner,
        revision: 1,
        values: &values,
    };
    let line = event(
        "[2032-01-02 22:08:00] AppID 81000101 no longer tracking PID 7101",
        1,
        0,
    );
    let exit = read(process, d(22, 8), true);
    let Late::Suggest {
        basis_revision,
        candidate,
    } = late(&base, &line, &d(22, 8), &[saved], Some((process, &exit))).unwrap()
    else {
        panic!("unique late candidate");
    };
    assert_eq!(basis_revision, 1);
    assert_eq!(seconds(&values), Some(7800));
    assert_eq!(seconds(&candidate), Some(7680));
    let replay = late(
        &base,
        &line,
        &d(22, 8),
        &[Archived {
            owner: process.owner,
            revision: 2,
            values: &candidate,
        }],
        Some((process, &exit)),
    )
    .unwrap();
    assert!(matches!(replay, Late::ConfirmedDuplicate));
    let ambiguous = [
        Archived {
            owner: process.owner,
            revision: 1,
            values: &values,
        },
        Archived {
            owner: Owner {
                session: [66; 16],
                ..process.owner
            },
            revision: 1,
            values: &values,
        },
    ];
    assert!(matches!(
        late(&base, &line, &d(22, 8), &ambiguous, None),
        Err(PlanIssue::PossibleLateEvidence)
    ));
    assert!(&case.store.restore_cursor().unwrap() == base.cursor());
    println!(
        "M5D-06 unique candidate on V1, duplicate no change, unbound ambiguity preserves cursor"
    );
    Ok(())
}

#[test]
fn m5d_07_same_second_distinct_games_and_restart_follow_source_order() -> io::Result<()> {
    let mut case = Case::both()?;
    let base = case.store.collection_base().unwrap();
    let mut state = Sessions::restore(base.open().iter().cloned()).unwrap();
    let messages = [
        "[2032-01-02 20:00:00] AppID 81000101 adding PID 7101",
        "[2032-01-02 20:00:00] AppID 81000102 adding PID 7101",
        "[2032-01-02 20:00:00] Remove 81000101 from running list",
        "[2032-01-02 20:00:00] AppID 81000101 adding PID 7101",
    ];
    let mut ids = Vec::new();
    let mut position = 0;
    for (i, message) in messages.into_iter().enumerate() {
        let observation = event(message, i as u64 + 1, position);
        position = observation.source.bytes.end;
        let plan = pair(
            &base,
            &mut state,
            incoming(&observation, None, Continuity::Unproven),
            true,
        )
        .unwrap();
        assert_eq!(plan.outcome.sequence, i);
        ids.push(
            plan.outcome
                .open
                .or_else(|| plan.outcome.closed.map(|closed| closed.id))
                .unwrap(),
        );
    }
    assert_eq!(ids[2], ids[0]);
    assert_ne!(ids[0], ids[1]);
    assert_ne!(ids[0], ids[3]);
    assert_eq!(
        state
            .open(Group {
                app: APP,
                account: None
            })
            .unwrap()
            .0
            .id,
        ids[3]
    );
    println!(
        "M5D-07 four source-ordered observations, three distinct session IDs, no inferred account"
    );
    Ok(())
}

#[test]
fn m5d_08_legacy_sources_keep_prior_semantics_and_held_progress() -> io::Result<()> {
    for scenario in [Scenario::G01, Scenario::F04, Scenario::F05] {
        let mut case = Case::new(scenario)?;
        let root = case.root();
        timing_store::submit(&mut case.store, &root, 1);
        if matches!(scenario, Scenario::F04 | Scenario::F05) {
            case.source.advance()?;
            timing_store::submit(&mut case.store, &root, 2);
        }
        let base = case.store.collection_base().unwrap();
        let candidate = case.scan(&base);
        assert_eq!(candidate.observations().count(), 0);
        let source = case.source.sandbox.snapshot()?;
        timing_store::submit(&mut case.store, &root, 3);
        assert!(&case.store.restore_cursor().unwrap() == base.cursor());
        assert_eq!(case.source.sandbox.snapshot()?, source);
    }
    let mut case = Case::both()?;
    let bounds = [bind(case.store.state().unwrap().device_id, 1, &d(20, 0))];
    case.seed(d(20, 0), &bounds);
    case.source
        .sandbox
        .append(CURRENT, b"[2032-01-02 22:00:00]")?;
    let base = case.store.collection_base().unwrap();
    let candidate = case.scan(&base);
    let reads = [read(bounds[0], d(22, 0), true)];
    let result = idle(&candidate, &scene(&bounds, &reads, &d(22, 1))).unwrap();
    assert!(matches!(result.change, OpenChange::Keep));
    assert!(&case.store.restore_cursor().unwrap() == base.cursor());
    let mut changed = Case::new(Scenario::F05)?;
    let root = changed.root();
    timing_store::submit(&mut changed.store, &root, 1);
    let base = changed.store.collection_base().unwrap();
    let current = changed.source.sandbox.path(CURRENT)?;
    let old = std::fs::read(&current)?;
    let revised = std::str::from_utf8(&old)
        .unwrap()
        .replace("20:00:00", "21:00:00");
    assert_eq!(revised.len(), old.len());
    std::fs::write(current, revised)?;
    let candidate = changed.scan(&base);
    assert!(candidate.sources()[1].review.is_some());
    assert_eq!(candidate.observations().count(), 0);
    assert!(&changed.store.restore_cursor().unwrap() == base.cursor());
    println!(
        "M5D-08 G01/F04/F05 replay, source bytes stable, partial line and changed history keep limits"
    );
    Ok(())
}
