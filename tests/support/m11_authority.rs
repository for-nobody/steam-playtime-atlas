//! M11A: exercise real loopback grants and a private SQLCipher fixture.
//! No browser hooks or extra product routes are needed for negative cases.
use super::*;
use report::server::{Launch, Server};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    thread,
};
use timing::days::Calendar;

struct Host {
    server: Server,
    root: PathBuf,
    address: SocketAddr,
}

impl Host {
    fn new(f: &Fixture, launch: Launch) -> (Self, String) {
        let (server, url) = Server::launch(|| {}, launch).unwrap();
        let endpoint = url
            .strip_prefix("http://")
            .unwrap()
            .split_once('/')
            .unwrap()
            .0;
        let address: SocketAddr = endpoint.parse().unwrap();
        assert!(address.ip().is_loopback());
        (
            Self {
                server,
                root: f.parent(),
                address,
            },
            url,
        )
    }
    fn exchange(&self, url: &str) -> Value {
        let launch = url.split_once('#').unwrap().1;
        self.post(
            &Value::Null,
            "exchange",
            json!({"launch":launch}),
            None,
            200,
        )
    }
    fn get(&self, tab: &Value, path: &str) -> Value {
        self.post(tab, path, json!({}), None, 200)
    }
    fn post(
        &self,
        tab: &Value,
        path: &str,
        body: Value,
        scope: Option<&str>,
        expected: u16,
    ) -> Value {
        let address = self.address;
        let text = thread::scope(|threads| {
            let client = threads.spawn(move || {
                let limit = Duration::from_secs(10);
                let mut socket = TcpStream::connect_timeout(&address, limit).unwrap();
                socket.set_read_timeout(Some(limit)).unwrap();
                socket.set_write_timeout(Some(limit)).unwrap();
                let mut headers = format!(
                    "POST /{path} HTTP/1.1\r\nHost: {address}\r\nOrigin: http://{address}\r\n\
                     Content-Type: application/json\r\n"
                );
                if !tab.is_null() {
                    let key = tab["token"].as_str().unwrap();
                    let csrf = tab["csrf"].as_str().unwrap();
                    headers.push_str(&format!(
                        "Authorization: Bearer {key}\r\nX-Atlas-CSRF: {csrf}\r\n"
                    ));
                }
                if let Some(key) = scope {
                    headers.push_str(&format!("X-Atlas-Action: {key}\r\n"));
                }
                let data = body.to_string();
                write!(
                    socket,
                    "{headers}Content-Length: {}\r\n\r\n{data}",
                    data.len()
                )
                .unwrap();
                let mut output = String::new();
                socket.read_to_string(&mut output).unwrap();
                output
            });
            while !client.is_finished() {
                if let Some(job) = self.server.next(Duration::from_millis(5)) {
                    let req = report::Request {
                        generated: utc(23, 59),
                        cutoff: utc(23, 59),
                        offset: Some(600),
                        unavailable: false,
                        sync: None,
                        calendar: &Calendar::default(),
                        page_size: 64,
                    };
                    self.server.process(job, &self.root, req, 1, || true);
                }
            }
            client.join().unwrap()
        });
        let (header, payload) = text.split_once("\r\n\r\n").unwrap();
        let code = header
            .split_ascii_whitespace()
            .nth(1)
            .unwrap()
            .parse::<u16>()
            .unwrap();
        assert_eq!(code, expected, "route {path}");
        let result: Value = serde_json::from_str(payload).unwrap();
        if code != 200 {
            assert!(result["error"].is_string() && result.as_object().unwrap().len() == 1);
        }
        result
    }
}

fn setup() -> io::Result<(Fixture, Store)> {
    let (f, mut db) = store()?;
    for i in 1..=2 {
        let mut row = sample(i, Some(point(21, 0)));
        row.values.start.as_mut().unwrap().source = TimeSource::Estimated;
        db.append_original(&row).unwrap();
    }
    Ok((f, db))
}
fn single(snapshot: &Value, n: usize, action: &str) -> Value {
    let row = &snapshot["sessions"][n];
    json!({"action":action,"target":row["handle"],"parent":row["parent"]})
}
fn selection(snapshot: &Value, n: usize) -> Value {
    let row = &snapshot["sessions"][n];
    json!({"seq":0,"total":1,"items":[[row["handle"],row["parent"],0]]})
}
fn pair(preview: &Value) -> Value {
    json!({"request":preview["request"],"preview":preview["preview"]})
}

#[test]
fn m11a_07_object_action_cancel_and_receipt() -> io::Result<()> {
    let (f, mut db) = setup()?;
    let before = image(&mut db);
    let (h, url) = Host::new(&f, Launch::Browse);
    assert!(h.server.browsing() && !h.server.reviewing());
    let tab = h.exchange(&url);
    let other = h.exchange(&h.server.issue_as(Launch::Browse).unwrap());
    let snapshot = h.get(&tab, "snapshot");
    assert_eq!(snapshot["mode"], "browse");
    let action = single(&snapshot, 0, "time");
    let mut draft = action.clone();
    draft["end"] = json!({"time":[2032,1,2,22,0,0],"offset":600});
    h.post(&tab, "preview", draft.clone(), None, 403);
    h.get(&other, "snapshot");
    h.post(&other, "begin", action.clone(), None, 403);
    let begun = h.post(&tab, "begin", action.clone(), None, 200);
    assert_eq!(begun["mode"], "scoped");
    let key = begun["scope"].as_str();
    h.post(&tab, "preview", single(&snapshot, 0, "exclude"), key, 403);
    let mut changed = draft.clone();
    changed["target"] = snapshot["sessions"][1]["handle"].clone();
    h.post(&tab, "preview", changed, key, 403);
    h.post(&tab, "preview", draft.clone(), None, 403);
    let request = pair(&h.post(&tab, "preview", draft.clone(), key, 200));
    h.post(&tab, "commit", request.clone(), None, 403);
    h.post(&other, "commit", request.clone(), key, 403);
    h.post(&other, "result", request.clone(), None, 403);
    h.post(&tab, "cancel", json!({}), None, 403);
    let cancelled = h.post(&tab, "cancel", json!({}), key, 200);
    assert_eq!(cancelled["mode"], "browse");
    h.post(&tab, "commit", request.clone(), key, 403);
    let next = h.post(&tab, "begin", action, None, 200);
    let current = next["scope"].as_str();
    assert!(key != current);
    h.post(&tab, "commit", request, current, 403);
    h.post(&tab, "cancel", json!({}), key, 403);
    let request = pair(&h.post(&tab, "preview", draft, current, 200));
    assert!(image(&mut db) == before);
    let saved = h.post(&tab, "commit", request.clone(), current, 200);
    assert_eq!(saved["status"], "saved");
    assert_eq!(saved["mode"], "browse");
    h.post(&tab, "commit", request.clone(), current, 403);
    let receipt = h.post(&tab, "result", request, None, 200);
    assert_eq!(receipt["version"], saved["version"]);
    assert_eq!(writer::count(&mut db, "revisions"), 1);
    assert_eq!(
        db.current_session(id(1)).unwrap().1.end.unwrap().utc_micros,
        Some(utc(22, 0))
    );
    assert_eq!(db.current_session(id(2)).unwrap().0, 0);
    h.get(&tab, "close");
    assert!(h.server.browsing());
    h.get(&other, "close");
    assert!(!h.server.active());
    schema::verification::verify_read_only(&f.parent()).unwrap();
    Ok(())
}

#[test]
fn m11a_07_guide_rotation_and_batch_boundaries() -> io::Result<()> {
    let (f, mut db) = setup()?;
    let target = db.guide_target(true).unwrap().unwrap();
    let (h, url) = Host::new(&f, Launch::Guide(target));
    let guide = h.exchange(&url);
    assert!(h.server.reviewing());
    let first = h.get(&guide, "snapshot");
    assert_eq!(first["mode"], "guide");
    let confirm = json!({"action":"confirm"});
    h.post(&guide, "begin", single(&first, 0, "exclude"), None, 403);
    h.post(&guide, "guide", json!({"state":3}), None, 409);
    h.post(&guide, "selection", selection(&first, 0), None, 200);
    let old = pair(&h.post(&guide, "review", confirm.clone(), None, 200));
    h.server.advance(200_000);
    let tab = h.post(&guide, "guide", json!({"state":2}), None, 200);
    assert!(tab["token"] != guide["token"] && tab["csrf"] != guide["csrf"]);
    assert_eq!(tab["mode"], "browse");
    assert!(tab["remaining"].as_u64().unwrap() <= 400_000);
    assert!(tab["maximum"].as_u64().unwrap() <= 3_400_000);
    assert!(h.server.browsing() && !h.server.reviewing());
    h.post(&guide, "commit", old.clone(), None, 401);
    h.post(&tab, "commit", old, None, 403);
    h.post(&tab, "guide", json!({"state":2}), None, 403);
    let snapshot = h.get(&tab, "snapshot");
    h.post(&tab, "selection", selection(&first, 0), None, 403);
    h.post(&tab, "selection", selection(&snapshot, 0), None, 200);
    h.post(&tab, "review", confirm.clone(), None, 403);
    let first_scope = h.post(&tab, "begin", confirm.clone(), None, 200);
    h.post(
        &tab,
        "review",
        json!({"action":"calendar"}),
        first_scope["scope"].as_str(),
        403,
    );
    h.post(&tab, "selection", selection(&snapshot, 1), None, 200);
    h.post(
        &tab,
        "review",
        confirm.clone(),
        first_scope["scope"].as_str(),
        403,
    );
    let second = h.post(&tab, "begin", confirm.clone(), None, 200);
    let key = second["scope"].as_str();
    let request = pair(&h.post(&tab, "review", confirm, key, 200));
    assert_eq!(writer::count(&mut db, "revisions"), 0);
    h.post(&tab, "commit", request, key, 200);
    assert_eq!(db.current_session(id(1)).unwrap().0, 0);
    assert_eq!(db.current_session(id(2)).unwrap().0, 1);
    h.get(&tab, "snapshot");
    let undo = json!({"action":"undo","group":0});
    let begun = h.post(&tab, "begin", undo.clone(), None, 200);
    let key = begun["scope"].as_str();
    h.post(&tab, "review", json!({"action":"undo","group":1}), key, 403);
    let pair = pair(&h.post(&tab, "review", undo, key, 200));
    db.append_original(&sample(3, Some(point(23, 0)))).unwrap();
    h.post(&tab, "commit", pair, key, 409);
    assert_eq!(writer::count(&mut db, "revisions"), 1);
    h.get(&tab, "close");
    schema::verification::verify_read_only(&f.parent()).unwrap();
    Ok(())
}

#[test]
fn m11a_03_idle_and_absolute_clock() -> io::Result<()> {
    let (f, mut db) = setup()?;
    let (h, url) = Host::new(&f, Launch::Browse);
    let idle = h.exchange(&url);
    h.server.advance(599_000);
    let probe = h.post(&idle, "snapshot", json!({"check":true}), None, 200);
    assert!(probe["remaining"].as_u64().unwrap() <= 1000);
    let live = h.exchange(&h.server.issue_as(Launch::Browse).unwrap());
    h.server.advance(1000);
    h.post(&idle, "activity", json!({}), None, 401);
    let snapshot = h.get(&live, "snapshot");
    for _ in 0..7 {
        h.server.advance(500_000);
        let r = h.get(&live, "activity");
        assert!(r["remaining"].as_u64().unwrap() <= 600_000);
    }
    let action = single(&snapshot, 0, "exclude");
    let scoped = h.post(&live, "begin", action.clone(), None, 200);
    let key = scoped["scope"].as_str();
    let p = h.post(&live, "preview", action, key, 200);
    assert_eq!(p["remaining"], p["maximum"]);
    assert!(p["remaining"].as_u64().unwrap() <= 99_000);
    h.server.advance(50_000);
    let soon = h.get(&live, "activity");
    assert!(soon["remaining"].as_u64().unwrap() <= 49_000);
    let explicit = h.exchange(&h.server.issue_as(Launch::Explicit).unwrap());
    h.server.advance(49_000);
    h.post(&live, "commit", pair(&p), key, 401);
    assert_eq!(writer::count(&mut db, "revisions"), 0);
    assert!(!h.server.browsing());
    assert_eq!(h.get(&explicit, "snapshot")["mode"], "explicit");
    h.get(&explicit, "close");
    assert!(!h.server.active());
    Ok(())
}

#[test]
fn m11b_resume_is_bounded_and_requires_a_fresh_preview() -> io::Result<()> {
    let (f, mut db) = setup()?;
    let target = db.guide_target(true).unwrap().unwrap();
    let (h, url) = Host::new(&f, Launch::Guide(target));
    let initial = h.exchange(&url);
    let old = h.get(&initial, "snapshot");
    let tab = h.post(&initial, "guide", json!({"state":2}), None, 200);
    let mut row = sample(3, Some(point(22, 0)));
    row.values.start.as_mut().unwrap().source = TimeSource::Estimated;
    db.append_original(&row).unwrap();
    assert_eq!(h.get(&tab, "snapshot")["resume"], true);
    let guide = h.get(&tab, "resume");
    assert_eq!(guide["mode"], "guide");
    h.post(&tab, "snapshot", json!({}), None, 401);
    let snap = h.get(&guide, "snapshot");
    h.post(&guide, "selection", selection(&old, 0), None, 403);
    h.post(&guide, "selection", selection(&snap, 2), None, 403);
    let mut excess = selection(&snap, 0);
    excess["total"] = json!(10001);
    h.post(&guide, "selection", excess, None, 400);
    h.post(&guide, "selection", selection(&snap, 0), None, 200);
    let review = json!({"action":"confirm"});
    let first = h.post(&guide, "review", review.clone(), None, 200);
    h.server.advance(121000);
    h.post(&guide, "commit", pair(&first), None, 409);
    assert_eq!(writer::count(&mut db, "revisions"), 0);
    h.post(&guide, "selection", selection(&snap, 0), None, 200);
    db.append_original(&sample(4, Some(point(23, 0)))).unwrap();
    h.post(&guide, "review", review.clone(), None, 409);
    let snap = h.get(&guide, "snapshot");
    h.post(&guide, "selection", selection(&snap, 0), None, 200);
    let p = h.post(&guide, "review", review, None, 200);
    let saved = h.post(&guide, "commit", pair(&p), None, 200);
    assert_eq!(
        h.post(&guide, "result", pair(&p), None, 200)["object"],
        saved["object"]
    );
    assert_eq!(writer::count(&mut db, "revisions"), 1);
    h.post(&guide, "guide", json!({"state":3}), None, 409);
    assert_eq!(h.get(&guide, "snapshot")["restricted"], true);
    h.get(&guide, "close");
    Ok(())
}
