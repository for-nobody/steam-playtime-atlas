use super::*;
use report::{Evidence, Report, Request, Time, read, read_pages};
use resident::{Commit, Coverage as Progress};
use timing::days::{Calendar, Period};
fn req(calendar: &Calendar) -> Request<'_> {
    Request {
        generated: utc(23, 1),
        cutoff: utc(23, 0),
        offset: Some(600),
        page_size: 32,
        unavailable: false,
        sync: None,
        calendar,
    }
}
fn freeze(s: &mut Store) -> Report {
    read(s, req(&Calendar::default())).unwrap()
}
#[test]
fn m7a_01_paging() -> io::Result<()> {
    let (f, mut w) = store()?;
    let mut reader = Store::open_read_only(&f.parent()).unwrap();
    for n in 0..=257 {
        if n > 0 {
            w.append_original(&sample(n, Some(point(21, 0)))).unwrap();
        }
        for page_size in [1, 32, 256] {
            if [0, 1, page_size, page_size + 1].contains(&n) {
                let r = read(
                    &mut reader,
                    Request {
                        page_size,
                        ..req(&Calendar::default())
                    },
                )
                .unwrap();
                assert_eq!(
                    (r.sessions.len(), r.version, r.format, r.coverage, r.cutoff),
                    (n as usize, n as u64, 1, Progress::Unknown, utc(23, 0))
                );
                assert!(
                    r.sessions
                        .iter()
                        .all(|s| s.game == 0 && s.counted && s.versions.len() == 1)
                );
            }
        }
    }
    Ok(())
}
#[test]
fn m7a_02_frozen_while_busy() -> io::Result<()> {
    let (f, mut w) = store()?;
    for n in 1..=2 {
        w.append_original(&sample(n, Some(point(21, 0)))).unwrap();
    }
    w.test_connection()
        .busy_timeout(Duration::from_millis(20))
        .unwrap();
    let mut reader = Store::open_read_only(&f.parent()).unwrap();
    let change = || RevisionEdit {
        request: [1; 16],
        session: id(2),
        expected_revision: 0,
        change: RevisionChange::SetExcluded(true),
        reason: None,
    };
    let policy = || AppPolicyEdit {
        request: [2; 16],
        app: APP,
        expected_version: 0,
        excluded: true,
        reason: None,
    };
    let name = || AliasEdit {
        request: [3; 16],
        app: APP,
        alias: Some("XXGame A"),
    };
    let r = read_pages(
        &mut reader,
        Request {
            page_size: 1,
            ..req(&Calendar::default())
        },
        || {
            assert_eq!(w.append_revision(change()).err(), Some(StoreIssue::Busy));
            assert_eq!(w.append_app_policy(policy()).err(), Some(StoreIssue::Busy));
            assert_eq!(w.set_alias(name()).err(), Some(StoreIssue::Busy));
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(r.version, 2);
    assert_eq!(r.games[0].name, "XXGame");
    assert!(r.sessions.iter().all(|s| s.counted));
    w.append_revision(change()).unwrap();
    w.append_app_policy(policy()).unwrap();
    w.set_alias(name()).unwrap();
    let r = freeze(&mut reader);
    assert_eq!(r.version, 5);
    assert!(r.games[0].excluded && r.sessions[1].versions[1].values.excluded);
    assert_eq!(r.games[0].name, "XXGame A");
    Ok(())
}
#[test]
fn m7a_03_identities() -> io::Result<()> {
    let (_f, mut w) = store()?;
    for (i, app) in [
        APP,
        AppIdentity::Steam(80000110),
        AppIdentity::Steam(80000111),
        AppIdentity::UnverifiedNegative(-99),
        AppIdentity::UnverifiedUnsigned(1 << 36),
        APP,
    ]
    .into_iter()
    .enumerate()
    {
        if app != APP {
            w.insert_game(&Game {
                app,
                known_name: (i == 1).then(|| ("XXGame".to_string(), NameOrigin::Retained)),
                alias: None,
            })
            .unwrap();
        }
        let mut row = sample(i as u16 + 1, None);
        row.app = app;
        row.account = None;
        w.append_original(&row).unwrap();
    }
    let r = freeze(&mut w);
    assert_eq!(r.games.len(), 5);
    assert_eq!(r.games[0].name, r.games[1].name);
    assert!(r.games[2].name.starts_with("AppID"));
    assert!(r.games[3].name.contains("未认证"));
    w.set_alias(AliasEdit {
        request: [1; 16],
        app: APP,
        alias: Some("XXGame B"),
    })
    .unwrap();
    let r = freeze(&mut w);
    assert_eq!(r.sessions[5].game, 0);
    assert_eq!(r.games[0].name, "XXGame B");
    Ok(())
}
#[test]
fn m7a_04_t16() -> io::Result<()> {
    let (_f, mut w) = store()?;
    let row = sample(1, None);
    w.append_original(&row).unwrap();
    for (v, m) in [(1, 0), (2, 30)] {
        w.append_revision(RevisionEdit {
            request: [v; 16],
            session: id(1),
            expected_revision: i64::from(v - 1),
            change: RevisionChange::Replace(&amended(&row.values, point(23, m))),
            reason: (v == 2).then_some("复核"),
        })
        .unwrap();
    }
    revision(&mut w, 1, 3, 2, RevisionChange::Undo);
    w.add_suggestion(Suggestion {
        id: [5; 16],
        session: id(1),
        basis_revision: 3,
        rule_version: 1,
        candidate: &amended(&row.values, point(23, 5)),
    })
    .unwrap();
    let r = freeze(&mut w);
    assert_eq!(r.suggestions, 1);
    let a = &r.sessions[0];
    assert_eq!(a.versions.len(), 4);
    assert_eq!(a.time.span().unwrap().micros(), 10_800_000_000);
    assert!(a.versions[0].values == row.values);
    for i in 1..4 {
        let b = w.revision(id(1), i as i64).unwrap();
        let v = &a.versions[i];
        assert!(
            v.values == b.after
                && b.before == a.versions[i - 1].values
                && v.modified == Some(b.modified_utc_micros)
                && v.reason == b.reason
                && v.operation == Some(b.operation)
        );
    }
    Ok(())
}
#[test]
fn m7a_05_classification() -> io::Result<()> {
    let (_f, mut w) = store()?;
    for i in 1..=8 {
        let mut row = sample(i, Some(point(20, 0)));
        let v = &mut row.values;
        match i {
            1 => {
                v.start = None;
                v.completeness = Completeness::MissingStart
            }
            2 => {
                v.end = None;
                v.completeness = Completeness::MissingEnd
            }
            3 => v.completeness = Completeness::Conflict,
            4 | 5 => {
                let p = v.end.as_mut().unwrap();
                p.source = TimeSource::Estimated;
                if i == 5 {
                    p.utc_micros = None
                }
            }
            6 => v.end.as_mut().unwrap().source = TimeSource::Unknown,
            7 => v.excluded = true,
            _ => (),
        }
        w.append_original(&row).unwrap();
    }
    let r = freeze(&mut w);
    let zero = Span::new(utc(20, 0), utc(20, 0)).unwrap();
    use TimeValue::*;
    use Uncertainty::*;
    for (i, value) in [
        Unknown(MissingStart),
        Unknown(MissingEnd),
        Unknown(Conflict),
        Estimated(Some(zero)),
        Estimated(None),
        Unknown(Unreliable),
        Formal(zero),
        Formal(zero),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(r.sessions[i].time, Time::Closed(value));
        assert_eq!(r.sessions[i].counted, i == 7);
    }
    Ok(())
}
fn sync(w: &Store) -> Evidence {
    Evidence {
        committed: Commit {
            version: w.state().unwrap().data_version as i64,
            utc_micros: utc(22, 55),
        },
        complete: Some(Commit {
            version: 0,
            utc_micros: utc(19, 0),
        }),
        coverage: Progress::Partial,
        alive: Default::default(),
    }
}
#[test]
fn m7a_06_cutoff() -> io::Result<()> {
    let (_f, mut w) = store()?;
    for i in 1..=4 {
        let mut o = writer::open(id(i));
        o.start = Some(point(22, 15));
        o.last_reliable = None;
        o.end_candidate = (i == 4).then(|| point(22, 30));
        w.test_runtime_write()
            .unwrap()
            .stage_open(&o)
            .unwrap()
            .commit()
            .unwrap();
    }
    let mut e = sync(&w);
    e.alive = BTreeMap::from([
        (id(1), utc(22, 50)),
        (id(2), utc(23, 1)),
        (id(4), utc(22, 40)),
    ]);
    let r = read(
        &mut w,
        Request {
            sync: Some(&e),
            ..req(&Calendar::default())
        },
    )
    .unwrap();
    for (s, m) in r.sessions.iter().zip([Some(35), Some(45), None, None]) {
        assert_eq!(s.time.span().map(|x| x.micros() / 60_000_000), m);
        assert!(!s.counted && s.versions.is_empty() && s.open.as_ref().unwrap().end.is_none());
    }
    assert!(r.sessions[3].candidate);
    assert!(
        freeze(&mut w)
            .sessions
            .iter()
            .all(|s| s.time == Time::Open(OpenValue::Pending))
    );
    Ok(())
}
#[test]
fn m7a_07_partial() -> io::Result<()> {
    let (_f, mut w) = store()?;
    w.append_original(&sample(1, None)).unwrap();
    let e = sync(&w);
    let r = read(
        &mut w,
        Request {
            sync: Some(&e),
            ..req(&Calendar::default())
        },
    )
    .unwrap();
    assert_eq!(r.coverage, Progress::Partial);
    assert_eq!(r.committed.unwrap().version, 1);
    assert_eq!(r.complete.unwrap().version, 0);
    w.append_original(&sample(2, None)).unwrap();
    let r = read(
        &mut w,
        Request {
            sync: Some(&e),
            ..req(&Calendar::default())
        },
    )
    .unwrap();
    assert_eq!(r.coverage, Progress::Unknown);
    assert!(r.committed.is_none() && freeze(&mut w).complete.is_none());
    Ok(())
}
#[test]
fn m7a_08_periods() -> io::Result<()> {
    let (_f, mut w) = store()?;
    for i in 1..=3 {
        w.append_original(&sample(i, Some(point(22, 0)))).unwrap();
    }
    let mut c = Calendar::default();
    let span = |a, b| Span::new(utc(a, 0), utc(b, 0)).unwrap();
    c.sessions.insert(
        id(1),
        vec![
            Period::fixed(span(20, 21), 600),
            Period::fixed(span(21, 22), 660),
        ],
    );
    c.sessions
        .insert(id(2), vec![Period::fixed(span(20, 22), -840)]);
    let r = read(&mut w, req(&c)).unwrap();
    assert_eq!(r.sessions[0].periods.len(), 2);
    assert_eq!(r.sessions[1].periods[0].1, -840);
    assert!(r.sessions[2].periods.is_empty());
    let max = domain::MAX_UTC_MICROS;
    assert_eq!(max.to_string().parse::<i64>(), Ok(max));
    Ok(())
}
#[test]
fn m7a_09_failed_page() -> io::Result<()> {
    let (f, mut w) = store()?;
    w.append_original(&sample(1, None)).unwrap();
    let mut reader = Store::open_read_only(&f.parent()).unwrap();
    let before = image(&mut w);
    let mut versions = freeze(&mut reader).sessions.remove(0).versions;
    let broken = schema::report::Change {
        id: id(1),
        number: 2,
        parent: 1,
        operation: schema::history::Operation::Undo,
        modified: utc(23, 0),
        reason: None,
        values: versions[0].values.clone(),
    };
    assert_eq!(
        report::append_change(&mut versions, broken),
        Err(StoreIssue::InvalidMetadata)
    );
    assert_eq!(versions.len(), 1);
    for error in [
        StoreIssue::Access,
        StoreIssue::Query,
        StoreIssue::InvalidMetadata,
    ] {
        assert_eq!(
            read_pages(
                &mut reader,
                Request {
                    page_size: 1,
                    ..req(&Calendar::default())
                },
                || Err(error)
            )
            .err(),
            Some(error)
        );
    }
    assert!(image(&mut w) == before);
    Ok(())
}

#[test]
fn m7c_allowlist() -> io::Result<()> {
    use report::render::{html, payload};
    let (_f, mut db) = store()?;
    let mut original = sample(1, Some(point(21, 0)));
    original.id = *b"PRIVATE-SESSION!";
    original.account = Some(*b"PRIVATE-ACCOUNT!");
    original.dedup_key = [b'Q'; 32];
    original.values.start.as_mut().unwrap().zone =
        Some((domain::ZoneKind::Windows, "PRIVATE-ZONE".into()));
    db.append_original(&original).unwrap();
    db.append_revision(RevisionEdit {
        request: *b"PRIVATE-REQUEST!",
        session: original.id,
        expected_revision: 0,
        change: RevisionChange::SetExcluded(true),
        reason: Some("XXGame <&>"),
    })
    .unwrap();
    let mut open = writer::open(*b"PRIVATE-PROCESS!");
    open.account = original.account;
    db.test_runtime_write()
        .unwrap()
        .stage_open(&open)
        .unwrap()
        .commit()
        .unwrap();
    let r = freeze(&mut db);
    let doc = html(&r);
    let json = payload(&r);
    assert!(doc.contains(&json) && json.contains("XXGame \\u003c\\u0026\\u003e"));
    for term in [
        "PRIVATE-",
        "QQQQQQQQ",
        "account",
        "device",
        "request",
        "process",
        "command",
        "evidence",
        "dedup",
        "credential",
        "path",
        "raw_log",
        "zone_name",
    ] {
        assert!(!json.contains(term));
    }
    assert!(!doc.contains("PRIVATE-"));
    super::report_fixture::export("private", &doc);
    Ok(())
}

#[test]
fn m7f_documents() -> io::Result<()> {
    use super::report_fixture::export;
    use report::render::html;
    let (_f, mut w) = store()?;
    let base = sample(1, None);
    w.append_original(&base).unwrap();
    let first = amended(&base.values, point(23, 0));
    revision(&mut w, 1, 1, 0, RevisionChange::Replace(&first));
    revision(
        &mut w,
        1,
        2,
        1,
        RevisionChange::Replace(&amended(&base.values, point(23, 30))),
    );
    revision(&mut w, 1, 3, 2, RevisionChange::Undo);
    let other = sample(2, Some(point(22, 0)));
    w.append_original(&other).unwrap();
    let suggestion = amended(&other.values, point(22, 10));
    w.add_suggestion(Suggestion {
        id: [5; 16],
        session: id(2),
        basis_revision: 0,
        rule_version: 1,
        candidate: &suggestion,
    })
    .unwrap();
    let mut c = Calendar::default();
    c.shared.push(Period::fixed(
        Span::new(utc(0, 0), utc(23, 59)).unwrap(),
        600,
    ));
    let before = read(&mut w, req(&c)).unwrap();
    assert_eq!(before.suggestions, 1);
    export("before", &html(&before));
    w.decide_suggestion(DecisionEdit {
        request: [6; 16],
        suggestion: [5; 16],
        expected_revision: 0,
        action: Decision::Accept,
    })
    .unwrap();
    let after = read(&mut w, req(&c)).unwrap();
    assert_eq!(after.suggestions, 0);
    assert_eq!(after.sessions[1].versions.len(), 2);
    assert_eq!(before.sessions[1].versions.len(), 1);
    export("after", &html(&after));
    Ok(())
}

#[path = "report_publication.rs"]
mod publication;

#[path = "report_stress.rs"]
mod stress;
