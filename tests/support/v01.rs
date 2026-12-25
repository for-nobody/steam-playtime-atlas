//! Shared synthetic V01 input for report, editor and foreground tests.
use crate::collection::log_events::AppIdentity;
use crate::domain::{
    Completeness, Confidence, EndReason, Endpoint, Game, NameOrigin, Precision, SessionValues,
    TimeSource,
};
use crate::report::{self, Report, Session, Time, Version};
use crate::resident::{Commit, Coverage as Progress};
use crate::schema::{
    self, Store,
    history::{RevisionChange, RevisionEdit},
};
use crate::timing::{
    clock,
    snapshot::{self, OpenValue, Span, TimeValue},
};
use crate::writer;
use rusqlite::Connection;

const V01: &str = include_str!("../../docs/design/M7/fixtures/V01-sessions.json");
pub(super) const HOUR: i64 = 3_600_000_000;
pub(super) const MINUTE: i64 = 60_000_000;
pub(super) fn observed(utc: i64) -> Endpoint {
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
pub(crate) fn baseline() -> Report {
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
pub(crate) fn app(i: usize) -> AppIdentity {
    AppIdentity::Steam(81_000_101 + i as u32)
}

/// Game A is pre-registered by the caller.
pub(crate) fn seed(w: &mut Store) {
    fn id(number: u16) -> [u8; 16] {
        let mut key = [0; 16];
        key[..2].copy_from_slice(&number.to_be_bytes());
        key
    }
    let data = baseline();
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
            let mut row = writer::original(id(i as u16 + 1));
            row.dedup_key[..16].copy_from_slice(&row.id);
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
}
