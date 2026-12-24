use super::*;
#[path = "edit_host.rs"]
mod host;
use report::edit::{self, Action, Impact, Intent, Invalid, Preview, Wall};
use report_fixture::app;
use resident::{Commit, Coverage as Progress};
use timing::days::{Calendar, LocalDate, Period};

const SECOND: i64 = 1_000_000;
fn wall(month: u8, day: u8, hour: u8, minute: u8) -> Wall {
    Wall {
        local: local(2032, month, day, hour, minute),
        minutes: Some(600),
    }
}
fn end(n: u16, rev: i64, finish: Wall) -> Intent {
    Intent::Session(
        id(n),
        rev,
        Action::Time {
            start: None,
            end: Some(finish),
        },
    )
}
fn s321(rev: i64, minute: u8) -> Intent {
    end(321, rev, wall(3, 26, 23, minute))
}
fn calendar() -> Calendar {
    Calendar {
        shared: vec![Period::fixed(
            Span::new(0, 2_100_000_000_000_000).unwrap(),
            600,
        )],
        ..Default::default()
    }
}
fn evidence(w: &Store) -> report::Evidence {
    let cutoff = clock::civil_micros(local(2032, 3, 28, 23, 0)).unwrap() - 600 * clock::MINUTE;
    report::Evidence {
        committed: Commit {
            version: w.state().unwrap().data_version as i64,
            utc_micros: cutoff,
        },
        complete: None,
        coverage: Progress::Complete,
        alive: BTreeMap::from([(id(329), cutoff)]),
    }
}
fn request<'a>(ev: &'a report::Evidence, cal: &'a Calendar) -> report::Request<'a> {
    let cutoff = ev.committed.utc_micros;
    report::Request {
        generated: cutoff,
        cutoff,
        offset: Some(600),
        unavailable: false,
        sync: Some(ev),
        calendar: cal,
        page_size: 64,
    }
}
fn read(w: &mut Store) -> edit::View {
    edit::capture(w, request(&evidence(w), &calendar())).unwrap()
}
fn preview(w: &mut Store, intent: Intent) -> Preview {
    read(w)
        .preview(intent, None, &calendar(), &SyntheticRules)
        .unwrap()
}
fn v01() -> io::Result<(Fixture, Store)> {
    let (fixture, mut w) = store()?;
    let data = report_fixture::baseline();
    for (i, game) in data.games.iter().enumerate().skip(1) {
        w.insert_game(&Game {
            app: app(i),
            known_name: Some((game.name.clone(), NameOrigin::Manifest)),
            alias: None,
        })
        .unwrap();
    }
    let rows: Vec<_> = data
        .sessions
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let mut row = sample(i as u16 + 1, None);
            row.app = app(s.game);
            row.values = s.versions.first()?.values.clone();
            Some(row)
        })
        .collect();
    assert_eq!(w.test_report_batch(&rows).unwrap(), 328);
    for (i, s) in data.sessions.into_iter().enumerate() {
        let n = i as u16 + 1;
        if let Some(values) = s.open {
            let mut row = writer::open(id(n));
            row.app = app(s.game);
            row.start = values.start;
            row.last_reliable = None;
            w.test_runtime_write()
                .unwrap()
                .stage_open(&row)
                .unwrap()
                .commit()
                .unwrap();
        }
        for (j, v) in s.versions.into_iter().enumerate().skip(1) {
            w.append_revision(RevisionEdit {
                request: [j as u8; 16],
                session: id(n),
                expected_revision: j as i64 - 1,
                change: RevisionChange::Replace(&v.values),
                reason: v.reason.as_deref(),
            })
            .unwrap();
        }
    }
    assert_eq!(read(&mut w).report.sessions.len(), 329);
    Ok((fixture, w))
}

fn numeric(name: &str, x: &Impact) {
    let day = |day| {
        x.days[&LocalDate {
            year: 2032,
            month: 3,
            day,
        }] / SECOND
    };
    let fields = format!(
        "[{},{},{},{},{},{},{}]",
        x.duration
            .map_or("null".into(), |v| (v / SECOND).to_string()),
        x.game / SECOND,
        x.global / SECOND,
        day(26),
        (22..=28).map(day).sum::<i64>(),
        x.pending,
        x.provisional / SECOND
    );
    let script = "const [sessionSec,gameSec,globalSec,daySec,weekSec,pending,provisionalSec]=JSON.parse(process.argv[2]); require('./scripts/m8-preview-check.cjs').checkObserved(process.argv[1],{sessionSec,gameSec,globalSec,daySec,weekSec,pending,provisionalSec})";
    assert!(
        std::process::Command::new("node")
            .args(["-e", script, name, &fields])
            .current_dir(crate::sandbox::test_source().expect("verified test source"))
            .status()
            .unwrap()
            .success()
    );
}
fn audit(w: &mut Store) -> (Vec<Vec<Vec<rusqlite::types::Value>>>, [i64; 3]) {
    (
        image(w),
        [
            "suggestion_decisions",
            "recovery_suggestions",
            "app_policy_history",
        ]
        .map(|table| writer::count(w, table)),
    )
}
#[test]
fn m8a_01_inputs() -> io::Result<()> {
    let (_fixture, mut w) = store()?;
    let mut base = sample(1, Some(point(21, 0)));
    let finish = base.values.end.as_mut().unwrap();
    finish.precision = Precision::Microsecond;
    finish.local.as_mut().unwrap().microsecond = 1;
    finish.utc_micros = Some(utc(21, 0) + 1);
    w.append_original(&base).unwrap();
    let mut missing = sample(2, Some(point(21, 0)));
    missing.values.start = None;
    missing.values.completeness = Completeness::MissingStart;
    w.append_original(&missing).unwrap();
    let mut zoned = sample(3, None);
    zoned.values.start.as_mut().unwrap().zone = Some(synthetic_clock::z());
    w.append_original(&zoned).unwrap();
    for n in [4, 329] {
        let mut open = writer::open(id(n));
        open.start = Some(point(20, 0));
        open.last_reliable = None;
        w.test_runtime_write()
            .unwrap()
            .stage_open(&open)
            .unwrap()
            .commit()
            .unwrap();
    }
    let initial = audit(&mut w);
    let time = |n, start, end| Intent::Session(id(n), 0, Action::Time { start, end });
    let mut changed = wall(1, 2, 20, 0);
    changed.local.time.second = 1;
    let p = preview(&mut w, time(1, Some(changed), None));
    assert!(p.after.values.as_ref().unwrap().end == base.values.end);
    assert_eq!(p.after.duration, Some(3599 * SECOND + 1));
    let t = || time(1, Some(wall(1, 2, 21, 30)), Some(wall(1, 3, 4, 30)));
    let p = preview(&mut w, t());
    assert_eq!(p.after.duration, Some(25200 * SECOND));
    let sum = p
        .after
        .days
        .values()
        .map(|v| v / SECOND)
        .collect::<Vec<_>>();
    assert_eq!(sum, [9000, 16200]);
    assert_eq!(
        preview(&mut w, end(1, 0, wall(1, 2, 20, 0))).after.duration,
        Some(0)
    );
    assert_eq!(
        preview(&mut w, time(2, Some(wall(1, 2, 20, 0)), None))
            .after
            .duration,
        Some(3600 * SECOND)
    );
    let autumn = |minutes| {
        time(
            3,
            Some(Wall {
                local: local(2024, 11, 3, 1, 30),
                minutes,
            }),
            None,
        )
    };
    let mut check = |intent, reason| {
        read(&mut w)
            .preview(intent, reason, &calendar(), &SyntheticRules)
            .err()
    };
    for n in [4, 329] {
        assert_eq!(
            check(end(n, 0, wall(1, 2, 20, 0)), None),
            Some(Invalid::NotEditable)
        );
    }
    for reason in [String::new(), "字".repeat(1365) + "a"] {
        assert_eq!(check(t(), Some(reason)), None);
    }
    for reason in ["a\0".into(), "字".repeat(1365) + "ab"] {
        assert_eq!(check(t(), Some(reason)), Some(Invalid::Input));
    }
    assert_eq!(
        check(autumn(None), None),
        Some(Invalid::Repeated {
            start: true,
            minutes: vec![-240, -300]
        })
    );
    for offset in [-240, -300] {
        assert_eq!(check(autumn(Some(offset)), None), None);
    }
    assert_eq!(check(autumn(Some(-180)), None), Some(Invalid::Time));
    assert_eq!(
        check(
            time(
                3,
                Some(Wall {
                    local: local(2024, 3, 10, 2, 30),
                    minutes: None
                }),
                None
            ),
            None
        ),
        Some(Invalid::Gap)
    );
    assert_eq!(
        check(end(1, 0, wall(1, 2, 19, 0)), None),
        Some(Invalid::Order)
    );
    assert_eq!(
        check(end(1, 0, wall(2, 30, 19, 0)), None),
        Some(Invalid::Time)
    );
    assert_eq!(
        check(
            time(1, Some(wall(1, 2, 20, 0)), None),
            Some("reason".into())
        ),
        Some(Invalid::NoChange)
    );
    assert!(initial == audit(&mut w));
    println!("M8A-01 precision=1us cross_day=9000+16200 zero=0 folds=2 byte_limit=4096 writes=0");
    Ok(())
}

use edit::commit::{Outcome, Ticket};
fn ticket(w: &mut Store, intent: Intent, k: u16) -> Ticket {
    Ticket::new(preview(w, intent).plan, id(k))
}
fn execute(t: &Ticket, f: &Fixture) -> Outcome {
    t.execute(&f.parent(), &|| true, &|| true)
}
fn basic() -> io::Result<(Fixture, Store)> {
    let (f, mut w) = store()?;
    w.append_original(&sample(1, None)).unwrap();
    Ok((f, w))
}
fn change() -> Intent {
    end(1, 0, wall(1, 2, 23, 0))
}

#[test]
fn m8b_01_races() -> io::Result<()> {
    let (f, mut w) = v01()?;
    let preview1 = ticket(&mut w, s321(0, 0), 10);
    let mut extra = sample(331, None);
    let mut a = point(21, 0);
    a.local = Some(local(2032, 3, 26, 21, 0));
    a.utc_micros = Some(clock::civil_micros(a.local.unwrap()).unwrap() - 600 * clock::MINUTE);
    let mut b = a.clone();
    b.local = Some(local(2032, 3, 26, 22, 0));
    b.utc_micros = Some(a.utc_micros.unwrap() + 3600 * SECOND);
    extra.values = amended(&extra.values, b);
    extra.values.start = Some(a);
    w.append_original(&extra).unwrap();
    let old = audit(&mut w);
    assert_eq!(
        execute(&preview1, &f),
        Outcome::Rejected(StoreIssue::StaleBusiness)
    );
    assert!(old == audit(&mut w));
    let p = preview(&mut w, s321(0, 0));
    numeric("changed", &p.before);
    numeric("renewed", &p.after);
    assert_eq!(p.after.global - p.before.global, 11700 * SECOND);
    let second = ticket(&mut w, s321(0, 30), 12);
    assert!(matches!(
        execute(&Ticket::new(p.plan, id(11)), &f),
        Outcome::Saved(_)
    ));
    numeric("renewed", &reread(&mut w, 321));
    let old = audit(&mut w);
    assert_eq!(
        execute(&second, &f),
        Outcome::Rejected(StoreIssue::StaleParent)
    );
    assert!(old == audit(&mut w));
    let a = ticket(&mut w, Intent::Alias(APP, Some("XXGame A".into())), 13);
    let b = ticket(&mut w, Intent::Alias(APP, Some("XXGame B".into())), 14);
    assert!(matches!(execute(&a, &f), Outcome::Saved(_)));
    assert_eq!(execute(&b, &f), Outcome::Rejected(StoreIssue::StaleParent));
    assert_eq!(
        w.game(APP).unwrap().unwrap().alias.as_deref(),
        Some("XXGame A")
    );
    let policy = ticket(&mut w, Intent::Game(APP, 0, true), 15);
    let duplicate = ticket(&mut w, Intent::Game(APP, 0, true), 16);
    assert!(matches!(execute(&policy, &f), Outcome::Saved(_)));
    assert_eq!(
        execute(&duplicate, &f),
        Outcome::Rejected(StoreIssue::StaleParent)
    );
    let (_, current) = w.current_session(id(321)).unwrap();
    w.add_suggestion(Suggestion {
        id: id(8),
        session: id(321),
        basis_revision: 1,
        rule_version: 1,
        candidate: &SessionValues {
            excluded: true,
            ..current
        },
    })
    .unwrap();
    let decide = |d| Intent::Session(id(321), 1, Action::Decide(id(8), d));
    let accept = ticket(&mut w, decide(Decision::Accept), 17);
    let reject = ticket(&mut w, decide(Decision::Reject), 18);
    assert!(matches!(execute(&reject, &f), Outcome::Saved(_)));
    assert_eq!(
        execute(&accept, &f),
        Outcome::Rejected(StoreIssue::StaleParent)
    );
    assert_eq!(writer::count(&mut w, "suggestion_decisions"), 1);
    println!("M8B-01 stale=0_writes renewed=+195 conflicts=session,alias,policy,decision");
    Ok(())
}
#[test]
fn m8b_02_replay() -> io::Result<()> {
    let (f, mut w) = basic()?;
    let a = ticket(&mut w, change(), 10);
    let b = ticket(&mut w, end(1, 0, wall(1, 2, 23, 30)), 10);
    let offsets = writer::offsets(&mut w);
    let baseline = w.state().unwrap().data_version;
    let (tx, rx) = edit::commit::channel();
    let initial = audit(&mut w);
    for i in 0..8 {
        tx.try_send(ticket(&mut w, change(), 20 + i)).ok().unwrap();
    }
    assert!(tx.try_send(ticket(&mut w, change(), 99)).is_err());
    let pending = rx.recv().unwrap();
    assert_eq!(pending.verify(&f.parent(), &|| true), Outcome::Queued);
    assert_eq!(
        pending.execute(&f.parent(), &|| false, &|| true),
        Outcome::Rejected(StoreIssue::Cancelled)
    );
    assert_eq!(
        pending.execute(&f.parent(), &|| true, &|| false),
        Outcome::Rejected(StoreIssue::StaleBusiness)
    );
    let lock = w
        .test_connection()
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    assert!(matches!(
        execute(&pending, &f),
        Outcome::Rejected(StoreIssue::Busy | StoreIssue::CommitBusy)
    ));
    drop(lock);
    assert!(initial == audit(&mut w));
    let original = execute(&a, &f);
    let Outcome::Saved(saved) = original else {
        panic!("missing commit")
    };
    assert_eq!(
        (saved.object, saved.version as u64),
        (Some(1), baseline + 1)
    );
    assert_eq!(execute(&a, &f), original);
    assert_eq!(
        execute(&b, &f),
        Outcome::Rejected(StoreIssue::RequestConflict)
    );
    assert_eq!(writer::count(&mut w, "write_requests"), 1);
    assert_eq!(writer::count(&mut w, "revisions"), 1);
    assert_eq!(writer::offsets(&mut w), offsets);
    revision(&mut w, 1, 45, 1, RevisionChange::Undo);
    let old = audit(&mut w);
    assert_eq!(a.verify(&f.parent(), &|| true), original);
    assert_eq!(a.execute(&f.parent(), &|| true, &|| false), original);
    assert!(old == audit(&mut w));
    println!("M8B-02 queue=8 busy=1 duplicate=1 lookup=original conflict=1 stale_writes=0");
    Ok(())
}
#[test]
fn edit_crash_worker() -> io::Result<()> {
    if std::env::var_os("ATLAS_TEST_EDIT_STOP").is_none() {
        return Ok(());
    }
    let parent = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
    commit_worker::checked_worker_roots(&std::env::current_dir()?, &parent)?;
    let mut t = ticket(&mut Store::open_read_only(&parent).unwrap(), change(), 10);
    t.gate = |stage| {
        let name = format!("{stage:?}");
        if std::env::var("ATLAS_TEST_EDIT_STOP").unwrap() == name {
            eprintln!("{name}");
            std::thread::sleep(Duration::from_secs(30));
        }
    };
    t.execute(&parent, &|| true, &|| true);
    panic!("barrier missed")
}
#[test]
fn m8b_03_crashes() -> io::Result<()> {
    for (phase, n) in [("Receipt", 0), ("Committed", 1)] {
        let (f, mut w) = basic()?;
        let v = w.state().unwrap().data_version;
        let offsets = writer::offsets(&mut w);
        let t = ticket(&mut w, change(), 10);
        drop(w);
        let mut child = commit_worker::ChildRun::spawn(
            &f.parent(),
            &f.0.path("work")?,
            "edit_cases::edit_crash_worker",
            &[("ATLAS_TEST_EDIT_STOP", phase)],
        )?;
        child.barrier(phase)?;
        child.abort()?;
        let mut w = Store::open_write(&f.parent()).unwrap();
        for count in [n, 1] {
            assert_eq!(writer::count(&mut w, "revisions"), count);
            assert_eq!(writer::count(&mut w, "write_requests"), count);
            assert_eq!(w.state().unwrap().data_version, v + count as u64);
            assert!(
                w.history_snapshot().unwrap().page_after(None, 1).unwrap()[0].original
                    == sample(1, None)
            );
            assert_eq!(writer::offsets(&mut w), offsets);
            assert!(matches!(execute(&t, &f), Outcome::Saved(_)));
        }
        schema::verification::verify_read_only(&f.parent()).unwrap();
    }
    println!("M8B-03 pre=0 post=1 replay=1 verified=2");
    Ok(())
}

fn reread(w: &mut Store, n: u16) -> Impact {
    let v = read(w);
    let i = v.rows.iter().position(|r| r.row.id == id(n)).unwrap();
    v.impact(v.rows[i].row.app, Some(i), &calendar()).unwrap()
}
#[test]
fn m8a_02_chains() -> io::Result<()> {
    for n in [321, 1] {
        let (f, mut w) = if n == 321 {
            v01()?
        } else {
            let (f, mut w) = store()?;
            w.append_original(&sample(n, None)).unwrap();
            (f, w)
        };
        let base = read(&mut w);
        let original = base
            .rows
            .iter()
            .find(|r| r.row.id == id(n))
            .unwrap()
            .row
            .values
            .clone();
        let mut old = reread(&mut w, n);
        assert_eq!(old.duration, None);
        if n == 321 {
            numeric("base", &old);
        }
        for (parent, name) in ["v1", "v2", "undo"].into_iter().enumerate() {
            let intent = if parent == 2 {
                Intent::Session(id(n), 2, Action::Undo)
            } else if n == 321 {
                s321(parent as i64, 30 * parent as u8)
            } else {
                end(n, parent as i64, wall(1, 2, 23, 30 * parent as u8))
            };
            let before = audit(&mut w);
            let p = preview(&mut w, intent);
            assert!(p.before == old && before == audit(&mut w));
            if n == 321 {
                numeric(name, &p.after);
            }
            let action = if parent == 2 {
                RevisionChange::Undo
            } else {
                RevisionChange::Replace(p.after.values.as_ref().unwrap())
            };
            revision(&mut w, n, 10 + parent as u8, parent as i64, action);
            drop(w);
            w = Store::open_write(&f.parent()).unwrap();
            old = reread(&mut w, n);
            assert!(p.after == old);
            if n == 321 {
                numeric(name, &old);
            } else {
                assert_eq!(old.duration, Some([10800, 12600, 10800][parent] * SECOND));
            }
            assert_eq!(w.current_session(id(n)).unwrap().0, parent as i64 + 1);
        }
        assert!(w.revision(id(n), 1).unwrap().before == original);
        assert!(w.revision(id(n), 3).unwrap().after == w.revision(id(n), 1).unwrap().after);
    }
    println!("M8A-02 S321 +465/+255/-1 S329=2700 T16=null/10800/12600/10800 reopened=6");
    Ok(())
}

#[test]
fn m8a_03_decisions() -> io::Result<()> {
    for decision in [Decision::Reject, Decision::Accept] {
        let (_fixture, mut w) = store()?;
        let row = sample(1, Some(point(21, 0)));
        w.append_original(&row).unwrap();
        let manual = amended(&row.values, point(22, 0));
        revision(&mut w, 1, 2, 0, RevisionChange::Replace(&manual));
        w.append_original(&row).unwrap();
        w.add_suggestion(Suggestion {
            id: id(5),
            session: id(1),
            basis_revision: 1,
            rule_version: 1,
            candidate: &amended(&row.values, point(22, 10)),
        })
        .unwrap();
        let old = audit(&mut w);
        let p = preview(
            &mut w,
            Intent::Session(id(1), 1, Action::Decide(id(5), decision)),
        );
        assert!(old == audit(&mut w) && p.before.values.as_ref() == Some(&manual));
        w.decide_suggestion(DecisionEdit {
            request: id(3),
            suggestion: id(5),
            expected_revision: 1,
            action: decision,
        })
        .unwrap();
        assert!(reread(&mut w, 1) == p.after && read(&mut w).offers.is_empty());
        assert_eq!(
            writer::count(&mut w, "revisions"),
            1 + i64::from(decision == Decision::Accept)
        );
        assert_eq!(writer::count(&mut w, "suggestion_decisions"), 1);
    }
    let (_fixture, mut w) = store()?;
    for (i, a, b) in [(0, 18, 23), (1, 19, 21), (2, 22, 24)] {
        if i != 0 {
            w.insert_game(&Game {
                app: app(i),
                known_name: None,
                alias: None,
            })
            .unwrap();
        }
        let mut row = sample(i as u16 + 1, Some(point(b % 24, 0)));
        row.app = app(i);
        row.values.start = Some(point(a, 0));
        if b == 24 {
            let e = row.values.end.as_mut().unwrap();
            e.local.as_mut().unwrap().time.day = 3;
            e.utc_micros = Some(utc(0, 0) + domain::MICROS_PER_DAY);
        }
        w.append_original(&row).unwrap();
    }
    for policy in [true, false] {
        for (parent, excluded) in [(0, true), (1, false)] {
            let intent = if policy {
                Intent::Game(app(2), parent, excluded)
            } else {
                Intent::Session(id(3), parent, Action::Exclude(excluded))
            };
            let old = audit(&mut w);
            let p = preview(&mut w, intent);
            assert!(old == audit(&mut w));
            assert_eq!(
                p.after.global,
                if excluded {
                    18000 * SECOND
                } else {
                    21600 * SECOND
                }
            );
            if policy {
                w.append_app_policy(AppPolicyEdit {
                    request: id(30 + parent as u16),
                    app: app(2),
                    expected_version: parent,
                    excluded,
                    reason: None,
                })
                .unwrap();
                assert!(read(&mut w).impact(app(2), None, &calendar()).unwrap() == p.after);
            } else {
                revision(
                    &mut w,
                    3,
                    40 + parent as u8,
                    parent,
                    RevisionChange::SetExcluded(excluded),
                );
                assert!(reread(&mut w, 3) == p.after);
            }
        }
    }
    let a = preview(&mut w, Intent::Alias(APP, Some("XXGame A".into())));
    let b = preview(&mut w, Intent::Alias(APP, Some("XXGame B".into())));
    assert_eq!(a.before.global, a.after.global);
    w.set_alias(AliasEdit {
        request: id(91),
        app: APP,
        alias: a.after.alias.as_deref(),
    })
    .unwrap();
    let latest = read(&mut w);
    assert_eq!(
        b.plan
            .check_alias(latest.games[&APP].alias.as_deref(), latest.report.version),
        Err(StoreIssue::StaleParent)
    );
    let clear = preview(&mut w, Intent::Alias(APP, None));
    assert!(clear.after.alias.is_none());
    assert_eq!(writer::count(&mut w, "app_policy_history"), 2);
    assert_eq!(writer::count(&mut w, "revisions"), 2);
    println!("M8A-03 reject=0 accept=1 policy/session=6/5/6h alias=conflict");
    Ok(())
}
