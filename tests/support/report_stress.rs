use super::super::report_fixture::export;
use super::*;
use report::render::html;
const H: i64 = 3_600_000_000;
const DAY: i64 = 24 * H;
fn at(t: i64) -> Endpoint {
    let mut v = point(0, 0);
    v.utc_micros = Some(t);
    v.local = Some(clock::civil_clock(t + 10 * H).unwrap());
    v
}
fn app(n: u32) -> AppIdentity {
    AppIdentity::Steam(81000901 + n)
}
fn games(w: &mut Store, count: u32) {
    for n in 0..count {
        w.insert_game(&Game {
            app: app(n),
            known_name: Some((
                format!("XXGame {}", char::from_u32(65 + n).unwrap()),
                NameOrigin::Manifest,
            )),
            alias: None,
        })
        .unwrap();
    }
}
#[test]
fn m7j_q01() -> io::Result<()> {
    let f = Fixture::new()?;
    let mut w = f.initial();
    games(&mut w, 4);
    let t = utc(0, 0);
    for (i, (game, a, b)) in [
        (0, 18, 23),
        (1, 19, 21),
        (2, 22, 24),
        (0, 25, 25),
        (0, 26, 27),
        (1, 27, 28),
        (2, 28, 29),
        (3, 29, 30),
    ]
    .into_iter()
    .enumerate()
    {
        let mut row = sample(1 + i as u16, Some(at(t + b * H)));
        row.app = app(game);
        row.values.start = Some(at(t + a * H));
        match i {
            4 => {
                row.values.end = None;
                row.values.completeness = Completeness::MissingEnd;
            }
            5 => {
                let e = row.values.end.as_mut().unwrap();
                e.utc_micros = None;
                e.source = TimeSource::Unknown;
                e.offset_minutes = None;
            }
            6 => row.values.end.as_mut().unwrap().source = TimeSource::Estimated,
            _ => {}
        }
        w.append_original(&row).unwrap();
    }
    w.append_app_policy(AppPolicyEdit {
        app: app(3),
        request: [45; 16],
        excluded: true,
        expected_version: 0,
        reason: None,
    })
    .unwrap();
    let diary = Calendar {
        shared: vec![Period::fixed(Span::new(t, t + 2 * DAY).unwrap(), 600)],
        ..Default::default()
    };
    let request = Request {
        page_size: 2,
        cutoff: t + 31 * H,
        generated: t + 32 * H,
        ..req(&diary)
    };
    let mut db = Store::open_read_only(&f.parent()).unwrap();
    let r = read(&mut db, request).unwrap();
    assert_eq!(r.version, w.state().unwrap().data_version);
    assert_eq!(r.sessions.len(), 8);
    for (i, row) in r.sessions.iter().enumerate() {
        assert_eq!(row.counted, i < 4);
        assert!(w.current_session(id(i as u16 + 1)).unwrap().1 == row.versions[0].values);
    }
    assert_eq!(r.sessions[3].time.span().unwrap().micros(), 0);
    assert!(r.games[3].excluded);
    let unknown = freeze(&mut w);
    assert!(unknown.sessions.iter().all(|s| s.periods.is_empty()));
    println!(
        "Q01 version={} records=8 counted=4 unresolved=2 estimated=1 excluded=1",
        r.version
    );
    export("q01", &html(&r));
    Ok(())
}

// Ten complete years ending at local midnight on 2032-01-02, including
// two leap days. A covers the entire union, B is nested or incomplete.
#[test]
fn m7j_t22() -> io::Result<()> {
    use std::time::Instant;
    let f = Fixture::new()?;
    let mut db = f.initial();
    games(&mut db, 2);
    let long = "XXGame B ".repeat(12);
    db.set_alias(AliasEdit {
        request: [60; 16],
        app: app(1),
        alias: Some(&long),
    })
    .unwrap();
    let start = utc(0, 0) - 3652 * DAY;
    let mut rows = Vec::new();
    for d in 0..3652 {
        let day = start + d * DAY;
        for k in 0..=1 {
            let mut r = sample(rows.len() as u16 + 1, Some(at(day + 25 * H - k * H / 2)));
            r.app = app(k as u32);
            r.values.start = Some(at(day + 23 * H + k * H / 2));
            if k == 1 && d % 17 == 0 {
                r.values.end = None;
                r.values.completeness = Completeness::MissingEnd;
            }
            rows.push(r);
        }
    }
    let begin = Instant::now();
    assert_eq!(db.test_report_batch(&rows).unwrap(), 7304);
    let import = begin.elapsed().as_millis();
    revision(&mut db, 1, 61, 0, RevisionChange::SetExcluded(true));
    revision(&mut db, 1, 62, 1, RevisionChange::Undo);
    let version = db.state().unwrap().data_version;
    let begin = Instant::now();
    assert_eq!(db.test_report_batch(&rows).unwrap(), 0);
    let replay = begin.elapsed().as_millis();
    assert_eq!(db.state().unwrap().data_version, version);
    let calendar = Calendar {
        shared: vec![Period::fixed(Span::new(start, utc(23, 0)).unwrap(), 600)],
        ..Default::default()
    };
    let mut publisher = report::publish::Publisher::default();
    let begin = Instant::now();
    let path = publisher
        .publish(&f.parent(), req(&calendar), false)
        .unwrap();
    let first = begin.elapsed().as_millis();
    let doc = std::fs::read_to_string(&path)?;
    let begin = Instant::now();
    publisher
        .publish(&f.parent(), req(&calendar), true)
        .unwrap();
    let rebuild = begin.elapsed().as_millis();
    assert!(std::fs::read_to_string(&path)? == doc);
    std::fs::remove_file(path)?;
    println!(
        "T22 days=3652 sessions={} revisions=2 version={} import_ms={} replay_ms={} first_ms={} force_ms={} bytes={}",
        rows.len(),
        version,
        import,
        replay,
        first,
        rebuild,
        doc.len()
    );
    export("t22", &doc);
    Ok(())
}
