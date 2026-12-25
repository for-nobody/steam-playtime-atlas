use super::*;
use report::edit::{
    self,
    commit::{Outcome, Ticket},
    review::{Review, Selection},
};
use serde_json::{Value, json};
use std::time::Instant;
use timing::days::Calendar;

const US: i64 = 1_000_000;
fn origin() -> i64 {
    clock::civil_micros(local(2032, 6, 10, 13, 0)).unwrap()
}
fn endpoint(t: i64, m: i16, source: TimeSource) -> Endpoint {
    let utc = origin() + t;
    Endpoint {
        local: Some(clock::civil_clock(utc + i64::from(m) * clock::MINUTE).unwrap()),
        utc_micros: Some(utc),
        offset_minutes: Some(m),
        source,
        zone: None,
        daylight: None,
        precision: Precision::Microsecond,
    }
}
fn row(n: u16, g: usize, a: i64, b: i64) -> OriginalSession {
    let mut s = sample(n, Some(endpoint(b, 600, TimeSource::Estimated)));
    s.app = report_fixture::app(g);
    s.values.start = Some(endpoint(a, 600, TimeSource::Estimated));
    s
}
fn setup() -> io::Result<(Fixture, Store)> {
    let (f, mut w) = store()?;
    w.insert_game(&Game {
        app: report_fixture::app(1),
        known_name: Some(("XXGame B".into(), NameOrigin::Manifest)),
        alias: None,
    })
    .unwrap();
    Ok((f, w))
}
fn req(cal: &Calendar) -> report::Request<'_> {
    report::Request {
        generated: origin() + 90000 * US,
        cutoff: origin() + 90000 * US,
        offset: Some(-300),
        sync: None,
        unavailable: false,
        page_size: 64,
        calendar: cal,
    }
}
fn view(w: &mut Store) -> edit::View {
    edit::capture(w, req(&Calendar::default())).unwrap()
}
fn select(n: u16, basis: u8) -> Selection {
    Selection {
        id: id(n),
        parent: 0,
        basis,
    }
}
fn confirm(numbers: &[u16]) -> Review {
    Review::Confirm(numbers.iter().map(|&n| select(n, 1)).collect())
}
fn preview(w: &mut Store, r: Review) -> edit::Preview {
    view(w)
        .review(r, None, &Calendar::default(), &SyntheticRules)
        .unwrap()
}
fn apply(f: &Fixture, p: edit::Preview, n: u16) -> i64 {
    let ticket = Ticket::new(p.plan, id(n));
    let r = ticket.execute(&f.parent(), &|| true, &|| true);
    let Outcome::Saved(receipt) = r else {
        panic!("unexpected {r:?}")
    };
    assert_eq!(ticket.verify(&f.parent(), &|| true), r);
    assert_eq!(ticket.execute(&f.parent(), &|| true, &|| false), r);
    receipt.version
}
fn q2(w: &mut Store) {
    let mut f = row(1, 0, 0, 3600 * US);
    f.values.start.as_mut().unwrap().source = TimeSource::Observed;
    f.values.end.as_mut().unwrap().source = TimeSource::Observed;
    let mut a = row(2, 0, 1800 * US, 5400 * US);
    a.values.end.as_mut().unwrap().source = TimeSource::Recovered;
    w.test_report_batch(&[
        f,
        a,
        row(3, 1, 2700 * US, 7200 * US),
        row(4, 1, 7200 * US, 7200 * US),
    ])
    .unwrap();
}
#[test]
fn m10b_original_endpoints_and_exceptions() -> io::Result<()> {
    let (f, mut w) = setup()?;
    q2(&mut w);
    let old = w.current_session(id(2)).unwrap().1;
    let p = preview(&mut w, confirm(&[2]));
    assert_eq!(p.after.global - p.before.global, 1800 * US);
    assert_eq!(p.after.global, 5400 * US);
    let version = apply(&f, p, 80);
    let mut expected = old.clone();
    expected.start.as_mut().unwrap().source = TimeSource::UserConfirmed;
    assert!(w.current_session(id(2)).unwrap().1 == expected);
    assert!(w.revision(id(2), 1).unwrap().before == old);
    assert!(preview_rejected(&mut w, 2, 1));
    revision(&mut w, 2, 81, 1, RevisionChange::Undo);
    assert!(w.current_session(id(2)).unwrap() == (2, old));
    let mut s = row(5, 0, 123456, US + 123456);
    s.values.start.as_mut().unwrap().source = TimeSource::Observed;
    s.values.end_reason = EndReason::ProcessCrash;
    s.values.reason_confidence = Confidence::Suspected;
    w.append_original(&s).unwrap();
    let mut expected = s.values.clone();
    expected.end.as_mut().unwrap().source = TimeSource::UserConfirmed;
    w.append_original(&row(6, 1, 1, 2)).unwrap();
    apply(&f, preview(&mut w, confirm(&[5, 6, 4])), 82);
    assert!(w.current_session(id(5)).unwrap().1 == expected);
    assert_eq!(
        w.current_session(id(6)).unwrap().1.end.unwrap().utc_micros,
        Some(origin() + 2)
    );
    assert!(view(&mut w).report.sessions[3].counted);
    assert_eq!(w.state().unwrap().data_version, version as u64 + 4);
    for n in 7..=12 {
        let mut s = row(n, 0, 0, US);
        match n {
            7 => {
                s.values.start = None;
                s.values.completeness = Completeness::MissingStart;
            }
            8 => {
                s.values.end = None;
                s.values.completeness = Completeness::MissingEnd;
            }
            9 => s.values.completeness = Completeness::Conflict,
            10 => s.values.start.as_mut().unwrap().utc_micros = None,
            11 => s.values.start.as_mut().unwrap().source = TimeSource::Unknown,
            _ => s.values.excluded = true,
        }
        w.append_original(&s).unwrap();
        assert!(preview_rejected(&mut w, n, 0));
    }
    assert!(preview_rejected(&mut w, 1, 0) && preview_rejected(&mut w, 88, 0));
    w.test_runtime_write()
        .unwrap()
        .stage_open(&writer::open(id(88)))
        .unwrap()
        .commit()
        .unwrap();
    assert!(preview_rejected(&mut w, 88, 0));
    let candidate = w.current_session(id(2)).unwrap().1;
    w.add_suggestion(Suggestion {
        id: id(100),
        session: id(2),
        basis_revision: 2,
        rule_version: 2,
        candidate: &SessionValues {
            excluded: true,
            ..candidate
        },
    })
    .unwrap();
    assert_eq!(view(&mut w).offers.len(), 1);
    let mut item = select(2, 1);
    item.parent = 2;
    let p = preview(&mut w, Review::Confirm(vec![item]));
    apply(&f, p, 105);
    assert_eq!(view(&mut w).offers.len(), 0);
    assert_eq!(writer::count(&mut w, "suggestion_decisions"), 0);
    revision(&mut w, 2, 108, 3, RevisionChange::Undo);
    assert!(matches!(
        view(&mut w).preview(
            edit::Intent::Session(
                id(2),
                4,
                edit::Action::Time {
                    start: None,
                    end: None
                }
            ),
            None,
            &Calendar::default(),
            &SyntheticRules
        ),
        Err(edit::Invalid::NoChange)
    ));
    w.append_app_policy(AppPolicyEdit {
        app: APP,
        request: id(94),
        expected_version: 0,
        excluded: true,
        reason: None,
    })
    .unwrap();
    assert!(preview_rejected(&mut w, 2, 4));
    schema::verification::verify_read_only(&f.parent()).unwrap();
    Ok(())
}
fn preview_rejected(w: &mut Store, n: u16, parent: i64) -> bool {
    view(w)
        .review(
            Review::Confirm(vec![Selection {
                id: id(n),
                parent,
                basis: 0,
            }]),
            None,
            &Calendar::default(),
            &SyntheticRules,
        )
        .is_err()
}
#[test]
fn m10c_failure_stale_and_undo() -> io::Result<()> {
    let (f, mut w) = setup()?;
    q2(&mut w);
    let initial = w.state().unwrap();
    let p = preview(&mut w, confirm(&[2, 3, 4]));
    assert_eq!(
        (p.after.duration, p.after.global - p.before.global),
        (Some(8100 * US), 3600 * US)
    );
    assert_eq!(p.after.games, [5400 * US, 4500 * US]);
    let edit::Change::Review(ref batch) = p.plan.change else {
        panic!()
    };
    let guard = schema::history::Guard {
        device: initial.device_id,
        version: initial.data_version,
        alias: None,
        lookup: false,
        authorized: &|| true,
        fresh: &|| true,
    };
    for at in [1, 2, 3, 0] {
        assert_eq!(
            w.apply_review(id(90), batch, None, &guard, |i| if i == at {
                Err(StoreIssue::Cancelled)
            } else {
                Ok(())
            }),
            Err(StoreIssue::Cancelled)
        );
        w = Store::open_write(&f.parent()).unwrap();
        assert!(w.state().unwrap() == initial);
        assert_eq!(writer::count(&mut w, "revisions"), 0);
    }
    let mut n = row(5, 0, 5400 * US, 6300 * US);
    n.values.start.as_mut().unwrap().source = TimeSource::Observed;
    n.values.end.as_mut().unwrap().source = TimeSource::Observed;
    w.append_original(&n).unwrap();
    let stale = Ticket::new(p.plan, id(90));
    assert_eq!(
        stale.execute(&f.parent(), &|| true, &|| true),
        Outcome::Rejected(StoreIssue::StaleBusiness)
    );
    let p = preview(&mut w, confirm(&[2, 3, 4]));
    assert_eq!(p.after.global - p.before.global, 2700 * US);
    assert_eq!(apply(&f, p, 90), initial.data_version as i64 + 2);
    w = Store::open_write(&f.parent()).unwrap();
    let p = preview(&mut w, Review::Undo(0));
    assert_eq!(p.after.global, 4500 * US);
    let reused = Ticket::new(p.plan, id(90));
    assert_eq!(
        reused.execute(&f.parent(), &|| true, &|| true),
        Outcome::Rejected(StoreIssue::RequestConflict)
    );
    let undo = preview(&mut w, Review::Undo(0));
    revision(&mut w, 2, 87, 1, RevisionChange::Undo);
    assert!(
        view(&mut w)
            .review(Review::Undo(0), None, &Calendar::default(), &SyntheticRules)
            .is_err()
    );
    assert!(matches!(
        Ticket::new(undo.plan, id(91)).execute(&f.parent(), &|| true, &|| true),
        Outcome::Rejected(_)
    ));
    assert_eq!(w.current_session(id(3)).unwrap().0, 1);
    schema::verification::verify_read_only(&f.parent()).unwrap();
    Ok(())
}
#[test]
fn m10c_scale() -> io::Result<()> {
    for step in [1usize, 2] {
        let (f, mut w) = setup()?;
        let rows: Vec<_> = (0..2048)
            .map(|i| {
                row(
                    i as u16 + 1,
                    i % 2,
                    i as i64 * 120 * US,
                    (i as i64 * 120 + 60) * US,
                )
            })
            .collect();
        w.test_report_batch(&rows).unwrap();
        let selected: Vec<_> = (1..=2048).step_by(step).collect();
        let start = Instant::now();
        let p = preview(&mut w, confirm(&selected));
        let a = start.elapsed();
        assert_eq!(p.after.global, selected.len() as i64 * 60 * US);
        assert_eq!(p.after.games[0], 61440 * US);
        apply(&f, p, 8000);
        let b = start.elapsed();
        w = Store::open_write(&f.parent()).unwrap();
        let undo = preview(&mut w, Review::Undo(0));
        assert_eq!(undo.after.global, 0);
        let c = start.elapsed();
        apply(&f, undo, 8001);
        println!(
            "M10 S4 count={} preview={a:?} submit+replay={:?} undo_preview={:?} undo+replay={:?}",
            selected.len(),
            b - a,
            c - b,
            start.elapsed() - c
        );
        assert_eq!(
            writer::count(&mut w, "revisions"),
            2 * selected.len() as i64
        );
        schema::verification::verify_read_only(&f.parent()).unwrap();
    }
    Ok(())
}

fn browser(case: &str) -> io::Result<()> {
    use report::{
        publish::Publisher,
        server::{Launch, Server},
    };
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    let (f, mut w) = setup()?;
    match case {
        "preferences" => {
            let mut item = row(1, 0, 0, 3600 * US);
            for endpoint in [&mut item.values.start, &mut item.values.end] {
                endpoint.as_mut().unwrap().source = TimeSource::Observed;
            }
            w.append_original(&item).unwrap();
        }
        "calendar" => {
            let mut rows = [row(1, 0, 0, 5400 * US), row(2, 1, 2700 * US, 7200 * US)];
            for session in &mut rows {
                for p in [&mut session.values.start, &mut session.values.end] {
                    p.as_mut().unwrap().zone = Some((
                        domain::ZoneKind::Windows,
                        "E. Australia Standard Time".into(),
                    ));
                }
            }
            w.test_report_batch(&rows).unwrap();
        }
        "s3" => {
            let rows: Vec<_> = (0..15)
                .map(|i| {
                    let a = i * 600 * US;
                    let mut r = row(
                        i as u16 + 1,
                        i as usize % 2,
                        a,
                        a + match i {
                            0 => 0,
                            1 => 2 * US,
                            _ => 900 * US,
                        },
                    );
                    if i >= 13 {
                        r.values.end.as_mut().unwrap().utc_micros = None;
                    }
                    r
                })
                .collect();
            w.test_report_batch(&rows).unwrap();
        }
        "s4" => {
            let rows: Vec<_> = (0..2048)
                .map(|i| {
                    row(
                        i as u16 + 1,
                        i % 2,
                        i as i64 * 120 * US,
                        (i as i64 * 120 + 60) * US,
                    )
                })
                .collect();
            w.test_report_batch(&rows).unwrap();
        }
        _ => q2(&mut w),
    }
    w.language(1).unwrap();
    let original_state = w.state().unwrap();
    let cal = Calendar::default();
    let path = f.parent();
    let mut publisher = Publisher::default();
    let target = publisher.publish(&path, req(&cal), true).unwrap();
    let (server, first) = Server::launch(|| {}, Launch::Explicit).unwrap();
    let mut child = Command::new("node")
        .arg("tests/report/m10.cjs")
        .arg(case)
        .current_dir(crate::sandbox::test_source()?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    writeln!(input, "{}", json!({"url":first,"file":target}))?;
    let start = Instant::now();
    let mut alternate = None;
    let mut held = None;
    let mut done = false;
    let mut epoch = 1;
    let mut rebuilds = 0;
    while start.elapsed() < Duration::from_secs(150) {
        if let Ok(event) = rx.try_recv() {
            let answer = match event.as_str() {
                "open" => server.issue_as(Launch::Explicit).unwrap(),
                "rebuild" => {
                    publisher.publish(&path, req(&cal), true).unwrap();
                    "ok".into()
                }
                "other" | "browse" => {
                    let scope = if event == "browse" {
                        Launch::Browse
                    } else {
                        Launch::Explicit
                    };
                    let (s, url) = Server::launch(|| {}, scope).unwrap();
                    alternate = Some(s);
                    url
                }
                "guide" => server
                    .issue_as(Launch::Guide(w.guide_target(true).unwrap().unwrap()))
                    .unwrap(),
                "new" => {
                    w.test_report_batch(&[row(5, 1, 10200 * US, 11000 * US)])
                        .unwrap();
                    "ok".into()
                }
                "concurrent" => {
                    let mut n = row(6, 0, 5400 * US, 6300 * US);
                    n.values.start.as_mut().unwrap().source = TimeSource::Observed;
                    n.values.end.as_mut().unwrap().source = TimeSource::Observed;
                    w.append_original(&n).unwrap();
                    "ok".into()
                }
                "revisions" => writer::count(&mut w, "revisions").to_string(),
                "stale" => {
                    epoch += 1;
                    "ok".into()
                }
                "lock" => {
                    use std::os::windows::fs::OpenOptionsExt;
                    held = Some(
                        std::fs::OpenOptions::new()
                            .read(true)
                            .share_mode(1)
                            .open(&target)?,
                    );
                    "ok".into()
                }
                "unlock" => {
                    drop(held.take());
                    "ok".into()
                }
                "expire" => {
                    server.advance(600001);
                    "ok".into()
                }
                "done" => {
                    done = true;
                    break;
                }
                _ => panic!("unexpected test command"),
            };
            writeln!(input, "{answer}")?;
        }
        if child.try_wait()?.is_some() {
            break;
        }
        if let Some(s) = &alternate
            && let Some(job) = s.next(Duration::ZERO)
        {
            s.process(job, &path, req(&cal), epoch, || {
                publisher.publish(&path, req(&cal), true).is_ok()
            });
        }
        if let Some(job) = server.next(Duration::from_millis(4)) {
            server.process(job, &path, req(&cal), epoch, || {
                rebuilds += 1;
                publisher.publish(&path, req(&cal), true).is_ok()
            });
        }
    }
    drop(input);
    if !done && child.try_wait()?.is_none() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    reader.join().unwrap();
    drop(held);
    std::fs::remove_file(&target)?;
    assert!(done && status.success(), "{case}");
    if case == "preferences" {
        assert!(w.state().unwrap() == original_state);
        assert_eq!(w.launch_mode().unwrap(), 0);
        assert_eq!(w.resident_preferences().unwrap(), (false, false));
        assert!(w.interface().unwrap().1);
        assert_eq!(w.display().unwrap().locale, 4);
        assert_eq!(w.display().unwrap().guide, 0);
    }
    assert_eq!(
        writer::count(&mut w, "revisions"),
        match case {
            "s3" | "wall" | "authority" | "preferences" => 0,
            "languages" => 32,
            "calendar" => 12,
            "s4" => 6144 + 2 * (191 + 192 + 193),
            _ => 8,
        }
    );
    schema::verification::verify_read_only(&path).unwrap();
    println!("M10 {case} published attempts={rebuilds}");
    Ok(())
}
#[test]
fn m10e_wallpaper() -> io::Result<()> {
    browser("wall")
}
#[test]
fn m11f_preferences() -> io::Result<()> {
    browser("preferences")
}
#[test]
fn m10_calendar_visibility() -> io::Result<()> {
    browser("calendar")
}
#[test]
fn m10e_languages() -> io::Result<()> {
    browser("languages")
}
#[test]
fn m10e_authority() -> io::Result<()> {
    browser("authority")
}
#[test]
fn m10b_live_review() -> io::Result<()> {
    browser("q2")
}
#[test]
fn m11j1_concurrent() -> io::Result<()> {
    browser("j1")
}
#[test]
fn m10c_selection() -> io::Result<()> {
    browser("s3")
}
#[test]
fn m10c_chunks() -> io::Result<()> {
    browser("s4")
}

struct Shift;
impl clock::RuleProvider for Shift {
    fn rules(&self, zone: &clock::Zone, _: u16) -> Result<clock::Rules, clock::RuleIssue> {
        let (a, b) = if zone.1 == "T" {
            (600, 660)
        } else {
            (660, 600)
        };
        let offset = |minutes| clock::Offset {
            minutes,
            daylight: None,
        };
        clock::Rules::new(
            domain::MIN_UTC_MICROS..clock::UTC_END,
            offset(a),
            vec![clock::Transition {
                utc: origin() + 3600 * US,
                offset: offset(b),
            }],
        )
    }
}
fn projection(x: &edit::Impact, games: &[AppIdentity]) -> Value {
    let by_game = [0, 1].map(|i| {
        games
            .iter()
            .position(|a| *a == report_fixture::app(i))
            .map_or(0, |g| x.games[g] / US)
    });
    let days: BTreeMap<_, _> = x
        .days
        .iter()
        .map(|(d, m)| (format!("{:04}-{:02}-{:02}", d.year, d.month, d.day), m / US))
        .collect();
    assert_eq!(x.days.values().sum::<i64>() + x.unallocated, x.global);
    json!([
        x.counts[0],
        by_game,
        x.global / US,
        by_game.iter().sum::<i64>() - x.global / US,
        days,
        (x.unallocated - x.conflict) / US,
        x.conflict / US
    ])
}
#[test]
fn m10d_calendar_choices() -> io::Result<()> {
    let (_f, mut w) = setup()?;
    q2(&mut w);
    let mut snapshot = view(&mut w);
    let mut rules = edit::review::CalendarRules::new(&Shift);
    let zero = &snapshot.report.sessions[3];
    assert_eq!(
        rules.options(&snapshot.rows[3].row.values, zero),
        (false, None)
    );
    let session = &mut snapshot.report.sessions[1];
    let mut v = snapshot.rows[1].row.values.clone();
    assert_eq!(rules.options(&v, session), (true, None));
    v.start.as_mut().unwrap().offset_minutes = None;
    assert_eq!(rules.options(&v, session), (false, None));
    v.start = Some(endpoint(1800 * US, 600, TimeSource::Estimated));
    v.end = Some(endpoint(5400 * US, 660, TimeSource::Recovered));
    assert_eq!(rules.options(&v, session), (false, None));
    for p in [&mut v.start, &mut v.end] {
        p.as_mut().unwrap().zone = Some((domain::ZoneKind::Iana, "T".into()));
    }
    assert_eq!(rules.options(&v, session), (false, Some("T")));
    session.periods.push((
        Span::new(origin() + 1800 * US, origin() + 2700 * US).unwrap(),
        660,
    ));
    assert_eq!(rules.options(&v, session), (false, None));
    Ok(())
}
#[test]
fn m10d_calendar_projections() -> io::Result<()> {
    use timing::days::Period;
    let input: Value =
        serde_json::from_str(include_str!("../../docs/design/M10/cases.json")).unwrap();
    let mut output = json!({});
    for test in input["cases"].as_array().unwrap() {
        let (f, mut w) = setup()?;
        let key = test["id"].as_str().unwrap();
        let mut choices = vec![];
        let mut counter = 0;
        let mut cal = Calendar::default();
        let mut keys = test["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_str().unwrap())
            .collect::<Vec<_>>();
        if key == "undo" {
            keys.extend(["A", "B", "Z"]);
        }
        for (next, name) in (1u16..).zip(keys) {
            let item = &input["sessions"][name];
            let (game, a, b, parts): (usize, i64, i64, Vec<(i64, i64, i16)>) =
                serde_json::from_value(item.clone()).unwrap();
            let mut s = row(next, game, a * US, b * US);
            let change = matches!(name, "T" | "R");
            let begin = parts.first().map_or(600, |p| p.2);
            let end = parts.last().map_or(600, |p| p.2);
            let formal = matches!(name, "F" | "N");
            let source = if formal {
                TimeSource::Observed
            } else {
                TimeSource::Estimated
            };
            s.values.start = Some(endpoint(a * US, begin, source));
            s.values.end = Some(endpoint(b * US, end, source));
            if change {
                for p in [&mut s.values.start, &mut s.values.end] {
                    p.as_mut().unwrap().zone = Some((domain::ZoneKind::Iana, name.into()));
                }
            }
            w.append_original(&s).unwrap();
            if formal {
                let p = preview(&mut w, Review::Calendar(vec![select(next, 1)]));
                apply(&f, p, 500 + next);
            } else {
                if name == "P" {
                    let seg = |i: usize| {
                        let (l, r, m) = parts[i];
                        Period::fixed(Span::new(origin() + l * US, origin() + r * US).unwrap(), m)
                    };
                    cal.shared.push(seg(0));
                    cal.sessions.insert(id(next), vec![seg(1)]);
                }
                choices.push(select(
                    next,
                    if change {
                        2
                    } else if name == "P" || name == "U" {
                        0
                    } else {
                        1
                    },
                ));
            }
        }
        let request = if choices.is_empty() {
            None
        } else {
            Some(Review::Confirm(choices))
        };
        if let Some(request) = request {
            let v = edit::capture(&mut w, req(&cal)).unwrap();
            let apps = v.apps.clone();
            let p = v.review(request, None, &cal, &Shift).unwrap();
            if key != "undo" {
                assert_eq!(
                    projection(&p.after, &apps),
                    test["expected"],
                    "preview {key}"
                );
            }
            apply(&f, p, 600);
            counter += 1;
        }
        if key == "undo" {
            let p = preview(&mut w, Review::Undo(1));
            assert_eq!(
                projection(&p.after, &[APP, report_fixture::app(1)]),
                test["expected"]
            );
            apply(&f, p, 601);
            assert_eq!(writer::count(&mut w, "revisions"), 7);
        }
        drop(w);
        let mut w = Store::open_read_only(&f.parent()).unwrap();
        let v = view(&mut w);
        let x = v.impact(v.apps[0], None, &Calendar::default()).unwrap();
        let actual = projection(&x, &v.apps);
        assert_eq!(actual, test["expected"], "reopen {key}");
        output[key] = actual;
        let empty = Calendar::default();
        let mut request = req(&empty);
        request.offset = Some(60);
        let mut publisher = report::publish::Publisher::default();
        let file = publisher.publish(&f.parent(), request, true).unwrap();
        let script = r#"const fs=require('fs'),a=require('node:assert/strict'),s=require('./src/report/analytics.js');
        const html=fs.readFileSync(process.argv[1],'utf8'),data=JSON.parse(html.split('type="application/json">')[1].split('</script>')[0]);
        const q=s.query(data),sec=n=>Number(n/1000000n),day=n=>new Date(n*86400000).toISOString().slice(0,10);
        const games=['XXGame','XXGame B'].map(name=>sec(q.byGame[data.games.findIndex(g=>g.name===name)]||0n));
        const result=[q.ids.size,games,sec(q.total),sec(q.duplicate),Object.fromEntries([...q.days].map(([k,v])=>[day(k),sec(v)])),sec(q.unknown),sec(q.conflict)];
        a.deepEqual(result,JSON.parse(process.argv[2]));
        for(const i of data.games.keys()){const g=s.query(data,{keys:[i]});a.equal(g.total,g.assigned+g.unknown+g.conflict);}"#;
        let status = std::process::Command::new("node")
            .args(["-e", script])
            .arg(&file)
            .arg(output[key].to_string())
            .current_dir(crate::sandbox::test_source()?)
            .status()?;
        std::fs::remove_file(file)?;
        assert!(status.success(), "{key}");
        schema::verification::verify_read_only(&f.parent()).unwrap();
        if key == "unknown" {
            let mut db = Store::open_write(&f.parent()).unwrap();
            let p = preview(
                &mut db,
                Review::Calendar(vec![Selection {
                    id: id(1),
                    parent: 1,
                    basis: 1,
                }]),
            );
            assert_eq!(
                (p.before.unallocated, p.after.unallocated, p.after.global),
                (7200 * US, 0, 7200 * US)
            );
            apply(&f, p, 603);
            let p = preview(&mut db, Review::Undo(counter));
            assert_eq!(p.after.unallocated, 7200 * US);
            apply(&f, p, 604);
        }
        if key == "batch" {
            let mut db = Store::open_write(&f.parent()).unwrap();
            let inspect = |w: &mut Store| view(w).impact(APP, None, &Calendar::default()).unwrap();
            revision(&mut db, 2, 66, 1, RevisionChange::SetExcluded(true));
            revision(&mut db, 2, 67, 2, RevisionChange::SetExcluded(false));
            assert_eq!(inspect(&mut db).unallocated, 0);
            let mut changed = db.current_session(id(2)).unwrap().1;
            changed.end = Some(endpoint(8400 * US, 600, TimeSource::UserConfirmed));
            revision(&mut db, 2, 68, 3, RevisionChange::Replace(&changed));
            assert_eq!(inspect(&mut db).unallocated, 1200 * US);
            revision(&mut db, 2, 69, 4, RevisionChange::Undo);
            assert_eq!(inspect(&mut db).unallocated, 0);
            assert!(
                view(&mut db)
                    .review(Review::Undo(1), None, &Calendar::default(), &SyntheticRules)
                    .is_err()
            );
        }
    }
    let mut sandbox = crate::sandbox::Sandbox::new()?;
    sandbox.write("work/results.json", b"{}")?;
    let file = sandbox.path("work/results.json")?;
    for change in 0..3 {
        let mut data = output.clone();
        if change == 1 {
            data["batch"][2] = json!(data["batch"][2].as_i64().unwrap() + 1);
        }
        if change == 2 {
            data.as_object_mut().unwrap().remove("undo");
        }
        std::fs::write(&file, data.to_string())?;
        let result = std::process::Command::new("node")
            .args(["scripts/m10-reference.cjs", "--actual"])
            .arg(&file)
            .current_dir(crate::sandbox::test_source()?)
            .output()?;
        assert_eq!(result.status.success(), change == 0);
    }
    println!("M10 projections=13 rust+preview+rebuild+html negative=2");
    Ok(())
}
#[test]
fn m10c_independent_edits_and_conflicts() -> io::Result<()> {
    for stage in 0..4 {
        let (f, mut w) = setup()?;
        q2(&mut w);
        apply(&f, preview(&mut w, confirm(&[2, 3, 4])), 456);
        match stage {
            0 => {
                w.append_app_policy(AppPolicyEdit {
                    request: id(470),
                    app: APP,
                    expected_version: 0,
                    excluded: true,
                    reason: None,
                })
                .unwrap();
            }
            1 => {
                w.append_original(&row(7, 0, 86400 * US, 86420 * US))
                    .unwrap();
            }
            2 => {
                let mut item = select(2, 0);
                item.parent = 1;
                apply(&f, preview(&mut w, Review::Calendar(vec![item])), 472);
            }
            _ => {
                let mut value = w.current_session(id(3)).unwrap().1;
                value.end = Some(endpoint(8400 * US, 600, TimeSource::UserConfirmed));
                revision(&mut w, 3, 71, 1, RevisionChange::Replace(&value));
            }
        }
        let result =
            view(&mut w).review(Review::Undo(0), None, &Calendar::default(), &SyntheticRules);
        if stage < 2 {
            apply(&f, result.unwrap(), 474);
            assert!(
                view(&mut w)
                    .review(Review::Undo(0), None, &Calendar::default(), &SyntheticRules)
                    .is_err()
            );
            assert_eq!(w.current_session(id(4)).unwrap().0, 2);
            assert_eq!(
                writer::count(&mut w, "sessions"),
                if stage == 0 { 4 } else { 5 }
            );
            assert_eq!(view(&mut w).report.games[0].excluded, stage == 0);
        } else {
            assert!(result.is_err());
            assert_eq!(w.current_session(id(4)).unwrap().0, 1);
        }
    }
    Ok(())
}
