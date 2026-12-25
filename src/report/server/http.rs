use super::*;
use std::{
    io::{Read, Write},
    net::{Shutdown, TcpStream},
    sync::mpsc,
    time::Instant,
};

const HEAD: usize = 16 * 1024;
const BODY: usize = 32 * 1024;
const LARGE: Fault = Fault(413, "TOO_LARGE");
const DEADLINE: Duration = Duration::from_secs(5);
const SHELL: &str = r#"<!DOCTYPE html><html lang="zh-CN"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Playtime Atlas</title><link rel="stylesheet" href="/style.css">
<link rel="icon" href="data:,"><script src="/editor.js" defer></script></head>
<body><div id="wall"></div><div id="light"></div><header></header><main tabindex="-1">Playtime Atlas …</main><footer></footer></body></html>"#;

pub(super) fn listen(listener: TcpListener, shared: Arc<Shared>) {
    let mut connections: Vec<(TcpStream, JoinHandle<()>)> = Vec::new();
    while shared.active() {
        connections.retain(|(_, worker)| !worker.is_finished());
        match listener.accept() {
            Ok((mut stream, peer)) => {
                if !peer.ip().is_loopback() || connections.len() >= 8 {
                    continue;
                }
                if stream.set_nonblocking(false).is_err()
                    || stream.set_write_timeout(Some(DEADLINE)).is_err()
                {
                    continue;
                }
                let Ok(peer) = stream.try_clone() else {
                    continue;
                };
                let state = shared.clone();
                if let Ok(worker) = thread::Builder::new().spawn(move || {
                    let response = match handle(&mut stream, &state) {
                        Ok(r) => r,
                        Err(Fault(code, reason)) => Response::json(code, json!({"error":reason})),
                    };
                    let _ = response.send(&mut stream);
                    let _ = stream.shutdown(Shutdown::Both);
                }) {
                    connections.push((peer, worker));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::park_timeout(Duration::from_millis(20))
            }
            Err(_) => break,
        }
    }
    drop(listener);
    shared.revoke();
    // Let the last explicit close finish sending its acknowledgement. Then
    // interrupt remaining slow peers and reclaim all owned threads.
    for (stream, _) in &connections {
        let _ = stream.shutdown(Shutdown::Read);
    }
    let grace = Instant::now() + Duration::from_millis(75);
    while connections.iter().any(|(_, w)| !w.is_finished()) && Instant::now() < grace {
        thread::sleep(Duration::from_millis(2));
    }
    for (stream, worker) in connections {
        let _ = stream.shutdown(Shutdown::Both);
        let _ = worker.join();
    }
    (shared.wake)();
}

struct Response {
    status: u16,
    mime: &'static str,
    data: String,
}
impl Response {
    fn json(code: u16, value: Value) -> Self {
        Self {
            status: code,
            mime: "application/json",
            data: value.to_string(),
        }
    }
    fn send(&self, stream: &mut TcpStream) -> io::Result<()> {
        let header = format!(
            "HTTP/1.1 {} Atlas\r\nConnection: close\r\nContent-Type: {}; charset=utf-8\r\nContent-Length: {}\r\n\
            Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: same-origin\r\n\
            Cross-Origin-Resource-Policy: same-origin\r\nX-Frame-Options: DENY\r\n\
            Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src data: blob:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'\r\n\r\n",
            self.status,
            self.mime,
            self.data.len()
        );
        stream.write_all(header.as_bytes())?;
        stream.write_all(self.data.as_bytes())
    }
}

fn read(stream: &mut TcpStream, until: Instant, dst: &mut [u8]) -> Result<usize, Fault> {
    let left = until
        .checked_duration_since(Instant::now())
        .ok_or(INVALID)?;
    stream.set_read_timeout(Some(left)).map_err(|_| INVALID)?;
    stream.read(dst).ok().filter(|&n| n > 0).ok_or(INVALID)
}

fn handle(stream: &mut TcpStream, shared: &Shared) -> Result<Response, Fault> {
    let until = Instant::now() + DEADLINE;
    let mut buf = [0u8; HEAD];
    let mut used = 0;
    let split = loop {
        if used == HEAD {
            return Err(LARGE);
        }
        let old = used;
        used += read(stream, until, &mut buf[used..])?;
        if let Some(pos) = buf[old.saturating_sub(3)..used]
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
        {
            break old.saturating_sub(3) + pos + 4;
        }
    };
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut req = httparse::Request::new(&mut headers);
    if req.parse(&buf[..split]) != Ok(httparse::Status::Complete(split))
        || req.version != Some(1)
        || buf[..split]
            .windows(2)
            .any(|p| (p[0] == b'\r') != (p[1] == b'\n'))
    {
        return Err(INVALID);
    }
    let header = |name: &str| -> Result<Option<&str>, Fault> {
        let mut entries = req
            .headers
            .iter()
            .filter(|h| h.name.eq_ignore_ascii_case(name));
        let value = entries
            .next()
            .map(|h| std::str::from_utf8(h.value).map_err(|_| INVALID))
            .transpose()?;
        if entries.next().is_some() {
            return Err(INVALID);
        }
        Ok(value)
    };
    if header("Host")? != Some(shared.host.as_str()) {
        return Err(DENIED);
    }
    for h in ["Transfer-Encoding", "Content-Encoding", "Upgrade", "Expect"] {
        if header(h)?.is_some() {
            return Err(INVALID);
        }
    }
    let path = req.path.ok_or(INVALID)?;
    let length = header("Content-Length")?;
    if req.method == Some("GET") {
        if used != split || length.is_some_and(|n| n != "0") {
            return Err(INVALID);
        }
        let (mime, data) = match path {
            "/" => ("text/html", SHELL),
            "/style.css" => (
                "text/css",
                concat!(
                    include_str!("../style.css"),
                    "\n",
                    include_str!("editor.css")
                ),
            ),
            "/editor.js" => (
                "text/javascript",
                concat!(
                    "(()=>{ 'use strict';\n",
                    "const Messages=",
                    include_str!("../../messages.json"),
                    ";\n",
                    include_str!("../i18n.js"),
                    "\n",
                    include_str!("../analytics.js"),
                    "\n",
                    include_str!("../review.js"),
                    "\n",
                    include_str!("../background.js"),
                    "\n",
                    include_str!("../app.js"),
                    "\n",
                    include_str!("editor.js"),
                    "\n})();"
                ),
            ),
            _ => return Err(INVALID),
        };
        return Ok(Response {
            status: 200,
            mime,
            data: data.to_string(),
        });
    }
    if req.method != Some("POST") {
        return Err(Fault(405, "METHOD"));
    }
    if header("Origin")? != Some(format!("http://{}", shared.host).as_str()) {
        return Err(DENIED);
    }
    if !header("Content-Type")?.is_some_and(|t| t.eq_ignore_ascii_case("application/json")) {
        return Err(Fault(415, "MEDIA"));
    }
    let length = length
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        .ok_or(INVALID)?;
    let size = length.parse::<usize>().map_err(|_| LARGE)?;
    if size > BODY {
        return Err(LARGE);
    }
    let mut body = buf[split..used].to_vec();
    let mut at = body.len();
    if at > size {
        return Err(INVALID);
    }
    body.resize(size, 0);
    while at < size {
        at += read(stream, until, &mut body[at..])?;
    }
    if Instant::now() > until {
        return Err(INVALID);
    }
    let auth = header("Authorization")?;
    let proof = header("X-Atlas-CSRF")?;
    if path == "/exchange" {
        if auth.is_some() || proof.is_some() {
            return Err(INVALID);
        }
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Exchange {
            launch: String,
        }
        let exchange: Exchange = api::parse(&body)?;
        return shared
            .exchange(&exchange.launch)
            .map(|v| Response::json(200, v));
    }
    let key = auth
        .and_then(|text| text.strip_prefix("Bearer "))
        .ok_or(LOCKED)?;
    let csrf = proof.ok_or(DENIED)?;
    shared.authorize(key, csrf)?;
    if path == "/close" {
        api::empty(&body)?;
        shared.access().tabs.remove(key);
        return Ok(Response::json(200, json!({"closed":true})));
    }
    let command = api::decode(path, &body)?;
    let ending = matches!(command, api::Command::Guide(_));
    // A visibility check neither enters the writer nor renews the session.
    if matches!(command, api::Command::Check) {
        let g = shared.access();
        let grant = g.tabs.get(key).ok_or(LOCKED)?;
        return Ok(Response::json(
            200,
            json!({"remaining":grant.expires.saturating_sub(shared.now())}),
        ));
    }
    let (reply, rx) = mpsc::sync_channel(1);
    shared
        .queue
        .try_send(Job {
            key: key.into(),
            csrf: csrf.into(),
            command,
            reply,
        })
        .map_err(|_| LIMIT)?;
    (shared.wake)();
    let wait = Instant::now() + Duration::from_secs(15);
    let result = loop {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(reply) => break reply,
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < wait => {
                if !ending {
                    shared.authorize(key, csrf)?;
                }
            }
            Err(_) => return Err(Fault(503, "CHECK_RESULT")),
        }
    };
    // A successful guide exit has already revoked this tab. Its acknowledgment
    // contains no private data. All other replies still require a live grant.
    if ending
        && result
            .as_ref()
            .is_ok_and(|v| v.get("closed") == Some(&Value::Bool(true)))
    {
        return Ok(Response::json(200, json!({"closed":true})));
    }
    shared.authorize(key, csrf)?;
    result.map(|v| Response::json(200, v))
}
