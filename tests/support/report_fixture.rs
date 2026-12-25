//! Test adapter only. Read synthetic JSON through SQLite in memory, never through Store.
use super::*;
use report::{Report, Session, Time, Version};
use resident::{Commit, Coverage as Progress};
use rusqlite::Connection;
use std::collections::BTreeSet;
use timing::days::{Calendar, Period, allocate};
use timing::totals::{Filters, calculate};

const V01: &str = include_str!("../../docs/design/M7/fixtures/V01-sessions.json");
const EXPECTED: &str = include_str!("../../docs/design/M7/fixtures/V01-expected.json");
const HOUR: i64 = 3_600_000_000;
const MINUTE: i64 = 60_000_000;
fn observed(utc: i64) -> Endpoint {
    Endpoint {
        utc_micros: Some(utc),
        offset_minutes: Some(600),
        local: Some(clock::civil_clock(utc + 10 * HOUR).unwrap()),
        precision: Precision::Second,
        source: TimeSource::Observed,
        zone: None,
        daylight: None,
    }
}
pub(super) fn baseline() -> Report {
    let db = Connection::open_in_memory().unwrap();
    let cutoff: i64 = db
        .query_row(
            "select unixepoch(json_extract(?1,'$.cutoff_local'))*1000000",
            [V01],
            |r| r.get(0),
        )
        .unwrap();
    let commit = Commit {
        version: 1,
        utc_micros: cutoff,
    };
    let mut report = Report {
        locale: 1,
        batches: vec![],
        format: 1,
        version: 1,
        generated: cutoff + MINUTE,
        cutoff,
        offset: Some(600),
        coverage: Progress::Complete,
        committed: Some(commit),
        complete: Some(commit),
        reviews: 0,
        suggestions: 0,
        games: ['A', 'B', 'C']
            .into_iter()
            .map(|c| report::Game {
                unverified: false,
                name: format!("XXGame {c}"),
                excluded: false,
            })
            .collect(),
        sessions: Vec::new(),
    };
    let mut stmt=db.prepare("SELECT s.key,json_extract(s.value,'$.game'),unixepoch(json_extract(v.value,'$.start'))*1000000,
    unixepoch(json_extract(v.value,'$.end'))*1000000,unixepoch(json_extract(v.value,'$.modified_at'))*1000000,
    json_extract(v.value,'$.reason'),unixepoch(json_extract(v.value,'$.confirmed_until'))*1000000
    FROM json_each(?1,'$.sessions') s, json_each(coalesce(json_extract(s.value,'$.versions'),json_array(json_extract(s.value,'$.open')))) v
    ORDER BY s.key,v.key").unwrap();
    let mut rows = stmt.query([V01]).unwrap();
    while let Some(r) = rows.next().unwrap() {
        let key = r.get::<_, i64>(0).unwrap() as usize;
        let game = r.get::<_, String>(1).unwrap().as_bytes()[0] as usize - 65;
        let start: i64 = r.get(2).unwrap();
        let end: Option<i64> = r.get(3).unwrap();
        let live: Option<i64> = r.get(6).unwrap();
        let values = SessionValues {
            start: Some(observed(start)),
            end: end.map(observed),
            last_reliable: None,
            completeness: if end.is_some() {
                Completeness::Complete
            } else {
                Completeness::MissingEnd
            },
            end_reason: EndReason::Unknown,
            reason_confidence: Confidence::Unknown,
            excluded: false,
        };
        if key == report.sessions.len() {
            report.sessions.push(Session {
                game,
                versions: vec![],
                open: None,
                time: Time::Open(OpenValue::Pending),
                counted: false,
                candidate: false,
                periods: vec![],
            });
        }
        let s = &mut report.sessions[key];
        if let Some(live) = live {
            s.time = Time::Open(OpenValue::Provisional(
                Span::new(start, live.min(cutoff)).unwrap(),
            ));
            s.open = Some(values);
        } else {
            s.time = Time::Closed(snapshot::classify_values(&values));
            s.counted = matches!(s.time, Time::Closed(TimeValue::Formal(_)));
            s.versions.push(Version {
                operation: (!s.versions.is_empty()).then_some(schema::history::Operation::Replace),
                modified: r.get(4).unwrap(),
                reason: r.get(5).unwrap(),
                values,
            });
        }
        s.periods = s.time.span().map(|span| (span, 600)).into_iter().collect();
    }
    assert_eq!(report.sessions.len(), 329);
    report
}
pub(super) fn app(i: usize) -> AppIdentity {
    AppIdentity::Steam(81_000_101 + i as u32)
}

#[test]
fn m7b_v01_rust_engine() {
    let data = baseline();
    let records: Vec<_> = data
        .sessions
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let head = &s.versions.last()?.values;
            Some(snapshot::project(schema::effective::EffectiveRow {
                key: schema::HistoryKey(i as i64 + 1),
                id: id(i as u16 + 1),
                account: None,
                app: app(s.game),
                revision: s.versions.len() as i64 - 1,
                values: head.clone(),
                presentation: schema::effective::AppPresentation {
                    name: None,
                    excluded: false,
                },
            }))
        })
        .collect();
    let db = Connection::open_in_memory().unwrap();
    let mut stmt=db.prepare("SELECT t.key,g.key,unixepoch(json_extract(g.value,'$.first_date'))*1000000,
    unixepoch(json_extract(g.value,'$.last_date'))*1000000,json_extract(g.value,'$.formal_count'),
    json_extract(g.value,'$.union_minutes'),json_extract(g.value,'$.duplicate_minutes'),json_extract(g.value,'$.active_days'),
    json_extract(g.value,'$.by_game_minutes.A'),json_extract(g.value,'$.by_game_minutes.B'),json_extract(g.value,'$.by_game_minutes.C'),
    json_extract(g.value,'$.hits_2h'),cast(json_extract(g.value,'$.preference') as text),
    json_extract(g.value,'$.ending_streak'),json_extract(g.value,'$.longest_streak')
    FROM json_each(?1,'$.scopes') t,json_each(t.value) g").unwrap();
    let mut rows = stmt.query([EXPECTED]).unwrap();
    let mut n = 0;
    while let Some(r) = rows.next().unwrap() {
        let games: String = r.get(1).unwrap();
        let begin = r.get::<_, i64>(2).unwrap() - 10 * HOUR;
        let end = r.get::<_, i64>(3).unwrap() + 14 * HOUR;
        let total = calculate(
            &records,
            &Filters {
                apps: Some(games.bytes().map(|b| app((b - 65) as usize)).collect()),
                utc_window: Some(begin..end),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            total.included_sessions,
            r.get::<_, i64>(4).unwrap() as usize
        );
        assert_eq!(total.global.micros, r.get::<_, i64>(5).unwrap() * MINUTE);
        assert_eq!(total.repeated_micros, r.get::<_, i64>(6).unwrap() * MINUTE);
        for i in 0..3 {
            if let Some(m) = r.get::<_, Option<i64>>(8 + i).unwrap() {
                assert_eq!(total.apps.get(&app(i)).map_or(0, |a| a.micros), m * MINUTE);
            }
        }
        let c = Calendar {
            shared: vec![Period::fixed(Span::new(begin, end).unwrap(), 600)],
            ..Default::default()
        };
        let daily = allocate(&total, &c).unwrap().global;
        let days = daily.days.len();
        assert_eq!(days, r.get::<_, i64>(7).unwrap() as usize);
        // Independent intersection oracle on the timing engine's already merged spans.
        let mut hits = [0; 12];
        let mut weeks = BTreeSet::new();
        let mut support: [BTreeSet<i64>; 12] = Default::default();
        let (mut streak, mut longest) = (0, 0);
        for start in (begin..end).step_by((24 * HOUR) as usize) {
            let week = ((start + 10 * HOUR).div_euclid(24 * HOUR) + 3).div_euclid(7);
            let mut active = false;
            for bin in 0..12 {
                let a = start + bin as i64 * 2 * HOUR;
                let window = Span::new(a, a + 2 * HOUR).unwrap();
                let duration: i64 = total
                    .global
                    .spans
                    .iter()
                    .filter_map(|s| s.within(window))
                    .map(Span::micros)
                    .sum();
                if duration > 0 {
                    weeks.insert(week);
                    active = true
                }
                if duration >= 30 * MINUTE {
                    hits[bin] += 1;
                    support[bin].insert(week);
                }
            }
            streak = if active { streak + 1 } else { 0 };
            longest = longest.max(streak);
        }
        assert_eq!(
            format!("{hits:?}").replace(' ', ""),
            r.get::<_, String>(11).unwrap()
        );
        let mut order: Vec<usize> = (0..12).collect();
        order.sort_by_key(|&i| std::cmp::Reverse(hits[i]));
        let best = order[0];
        let preference = if days < 10 || weeks.len() < 3 {
            "sparse".to_string()
        } else if support[best].len() < 3
            || hits[best] * 3 < days
            || hits[best] - hits[order[1]] < days.div_ceil(10).max(2)
        {
            "dispersed".to_string()
        } else {
            (best * 2).to_string()
        };
        assert_eq!(preference, r.get::<_, String>(12).unwrap());
        assert_eq!(
            (streak, longest),
            (
                r.get::<_, i64>(13).unwrap() as usize,
                r.get::<_, i64>(14).unwrap() as usize
            )
        );
        n += 1;
    }
    assert_eq!(n, 84);
}

#[test]
fn m7c_single_document() {
    use report::render::html;
    let mut r = baseline();
    let original = html(&r);
    assert_eq!(original, html(&r));
    assert!(original.starts_with("<!doctype html>") && original.ends_with("</html>"));
    assert_eq!(original.matches("</script>").count(), 2);
    assert!(!original.contains("V01-") && !original.contains("docs/"));
    export("dashboard", &original);
    let mut correction = baseline();
    let s = &mut correction.sessions[320];
    assert_eq!(s.game, 1);
    let a = s.versions[0]
        .values
        .start
        .as_ref()
        .unwrap()
        .utc_micros
        .unwrap();
    let b = a + 465 * MINUTE;
    let v = amended(&s.versions[0].values, observed(b));
    s.versions.push(Version {
        operation: Some(schema::history::Operation::Replace),
        modified: Some(correction.cutoff),
        reason: Some("电脑异常关机".into()),
        values: v,
    });
    let part = Span::new(a, b).unwrap();
    s.time = Time::Closed(TimeValue::Formal(part));
    s.periods = vec![(part, 600)];
    s.counted = true;
    correction.version += 1;
    if let Some(commit) = &mut correction.committed {
        commit.version = correction.version as i64;
    }
    export("corrected", &html(&correction));
    assert!(html(&r) == original);

    let attack = "XXGame \"'\\\n</script><img src=x onerror=alert(1)>&😀\u{2028}\u{2029}";
    r.games[0].name = attack.to_string();
    r.games[1].name = attack.to_string();
    r.games[2].name = "XXGame ".repeat(120);
    r.sessions[324].versions[2].reason = Some(attack.to_string());
    let doc = html(&r);
    assert!(!doc.contains(attack));
    assert_eq!(doc.matches("</script>").count(), 2);
    export("text", &doc);
    let mut r = baseline();
    r.sessions = vec![r.sessions.pop().unwrap()];
    export("open", &html(&r));
    let mut r = baseline();
    r.sessions.truncate(1);
    let row = &mut r.sessions[0];
    let start = row.time.span().unwrap().start;
    row.time = Time::Closed(TimeValue::Formal(Span::new(start, start).unwrap()));
    row.versions[0].values.end = Some(observed(start));
    row.periods.clear();
    r.coverage = Progress::Partial;
    export("zero", &html(&r));
    r.games.clear();
    r.sessions.clear();
    r.coverage = Progress::Unknown;
    r.committed = None;
    r.complete = None;
    export("empty", &html(&r));
    export(
        "broken",
        &original.replacen("\"format\":1", "\"format\":0", 1),
    );
}

pub(super) fn export(name: &str, doc: &str) {
    if let Some(root) = std::env::var_os("ATLAS_TEST_HTML") {
        let path = std::path::PathBuf::from(root).canonicalize().unwrap();
        assert!(path.starts_with(std::env::temp_dir().canonicalize().unwrap()));
        let target = path.join(format!("{name}.html"));
        use std::io::Write;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(target)
            .unwrap()
            .write_all(doc.as_bytes())
            .unwrap();
    }
}
