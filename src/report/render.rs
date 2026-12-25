//! Single-file UTF-8 writer. Only the allowlisted projection has an encoder.
use super::{OpenValue, Report, Time, TimeValue, Version};
use crate::resident::Commit;
use crate::storage::domain::{Endpoint, SessionValues};
use std::fmt::Write;

fn quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '\0'..='\x1f' | '<' | '>' | '&' | '\u{2028}' | '\u{2029}' => {
                write!(out, "\\u{:04x}", u32::from(c)).unwrap()
            }
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}
fn maybe<T>(v: Option<T>, f: impl FnOnce(T) -> String) -> String {
    v.map_or_else(|| String::from("null"), f)
}
fn decimal(v: i64) -> String {
    format!("\"{v}\"")
}
fn commit(value: Commit) -> String {
    format!("[{},{}]", decimal(value.version), decimal(value.utc_micros))
}
fn endpoint(p: &Endpoint) -> String {
    let local = maybe(p.local, |l| {
        let t = l.time;
        format!(
            "\"{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:06}\"",
            t.year, t.month, t.day, t.hour, t.minute, t.second, l.microsecond
        )
    });
    format!(
        r#"{{"utc":{},"local":{},"offset":{},"dst":{},"source":{},"precision":{}}}"#,
        maybe(p.utc_micros, decimal),
        local,
        maybe(p.offset_minutes, |o| o.to_string()),
        maybe(p.daylight, |d| d.to_string()),
        p.source as i64,
        p.precision as i64
    )
}
pub(super) fn values(v: &SessionValues, revision: Option<&Version>) -> String {
    format!(
        r#"{{"start":{},"end":{},"last":{},"completeness":{},"ending":{},"confidence":{},"excluded":{},"action":{},"modified":{},"reason":{}}}"#,
        maybe(v.start.as_ref(), endpoint),
        maybe(v.end.as_ref(), endpoint),
        maybe(v.last_reliable.as_ref(), endpoint),
        v.completeness as i64,
        v.end_reason as i64,
        v.reason_confidence as i64,
        v.excluded,
        maybe(revision.and_then(|r| r.operation), |o| (o as i64)
            .to_string()),
        maybe(revision.and_then(|r| r.modified), decimal),
        maybe(revision.and_then(|r| r.reason.as_deref()), quote)
    )
}
fn state(t: Time) -> String {
    match t {
        Time::Closed(TimeValue::Formal(_)) => "Formal".into(),
        Time::Closed(TimeValue::Estimated(_)) => "Estimated".into(),
        Time::Closed(TimeValue::Unknown(reason)) => format!("{reason:?}"),
        Time::Open(OpenValue::Pending) => "Pending".into(),
        Time::Open(OpenValue::Provisional(_)) => "Provisional".into(),
    }
}
fn array<T>(rows: &[T], f: impl Fn(&T) -> String) -> String {
    let mut out = String::from("[");
    for (i, row) in rows.iter().enumerate() {
        if i != 0 {
            out.push(',');
        }
        out.push_str(&f(row));
    }
    out.push(']');
    out
}
pub(crate) fn payload(r: &Report) -> String {
    let batches = array(&r.batches, |g| {
        format!(
            r#"{{"action":{},"modified":{},"reverses":{},"members":{}}}"#,
            g.action,
            decimal(g.modified),
            maybe(g.reverses, |i| i.to_string()),
            serde_json::to_string(&g.members).unwrap()
        )
    });
    let locale = r.locale;
    let games = array(&r.games, |g| {
        format!(
            r#"{{"name":{},"excluded":{},"unverified":{}}}"#,
            quote(&g.name),
            g.excluded,
            if g.unverified {
                quote(g.name.split_whitespace().last().unwrap_or(""))
            } else {
                "null".into()
            }
        )
    });
    let sessions = array(&r.sessions, |s| {
        let eligibility = s.versions.last().map_or("open", |v| {
            crate::storage::schema::history::review::eligibility(
                &v.values,
                r.games[s.game].excluded,
            )
        });
        let versions = array(&s.versions, |v| values(&v.values, Some(v)));
        let open = maybe(s.open.as_ref(), |v| values(v, None));
        let periods = array(&s.periods, |(p, o)| {
            format!("[{},{},{o}]", decimal(p.start), decimal(p.end))
        });
        let span = maybe(s.time.span(), |p| {
            format!("[{},{}]", decimal(p.start), decimal(p.end))
        });
        format!(
            r#"{{"game":{},"eligibility":"{eligibility}","counted":{},"candidate":{},"state":"{}","span":{span},"periods":{periods},"versions":{versions},"open":{open}}}"#,
            s.game,
            s.counted,
            s.candidate,
            state(s.time)
        )
    });
    format!(
        r#"{{"format":{},"version":"{}","generated":{},"cutoff":{},"offset":{},"coverage":"{:?}","committed":{},"complete":{},"reviews":{},"suggestions":{},"locale":{locale},"batches":{batches},"games":{games},"sessions":{sessions}}}"#,
        r.format,
        r.version,
        decimal(r.generated),
        decimal(r.cutoff),
        maybe(r.offset, |o| o.to_string()),
        r.coverage,
        maybe(r.committed, commit),
        maybe(r.complete, commit),
        r.reviews,
        r.suggestions
    )
}
pub(crate) fn html(report: &Report) -> String {
    document(&payload(report))
}
// The offline document and loopback shell must use the same dependencies in
// the same order. Only the loopback shell appends the editor and its styles.
pub(crate) const STYLE: &str = include_str!("style.css");
pub(crate) const SCRIPT: &str = concat!(
    "const AppVersion='",
    env!("CARGO_PKG_VERSION"),
    "';\n",
    "const Messages=",
    include_str!("../messages.json"),
    ";\n",
    include_str!("i18n.js"),
    "\n",
    include_str!("analytics.js"),
    "\n",
    include_str!("review.js"),
    "\n",
    include_str!("background.js"),
    "\n",
    include_str!("app.js")
);

pub(crate) fn document(data: &str) -> String {
    let fallback = crate::storage::schema::locale::TAGS
        .iter()
        .enumerate()
        .map(|(i, tag)| {
            let text = crate::storage::schema::locale::text(i, "report.enableScripts");
            format!(r#"<p lang="{tag}">{text}</p>"#)
        })
        .collect::<String>();
    format!(
        r#"<!doctype html><!--PlaytimeAtlas format-1--><html lang="zh-CN"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; base-uri 'none'; form-action 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; connect-src 'none'; object-src 'none'">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Playtime Atlas</title><style>{STYLE}</style></head>
<body><div id="wall"></div><div id="light"></div><header></header><main tabindex="-1">{fallback}</main><footer></footer>
<script id="snapshot" type="application/json">{data}</script>
<script>(()=>{{"use strict";
{SCRIPT}
mount(null);
}})();</script></body></html>"#
    )
}
