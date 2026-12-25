//! Ephemeral local UI. The socket side never sees a Store or a path.
mod api;
mod http;
mod wallpaper;
use super::edit::commit;
use crate::storage::schema::preferences::Guide;
use serde_json::{Value, json};
use socket2::{Domain, Socket, Type};
use std::{
    collections::HashMap,
    io,
    net::{Ipv4Addr, SocketAddrV4, TcpListener},
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, SyncSender},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptGenRandom(
        provider: *mut std::ffi::c_void,
        buffer: *mut u8,
        len: u32,
        flags: u32,
    ) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetTickCount64() -> u64;
}

fn random<const N: usize>() -> Result<[u8; N], Fault> {
    let mut result = [0u8; N];
    // SAFETY: the system provider writes exactly N bytes into this live array.
    if unsafe { BCryptGenRandom(std::ptr::null_mut(), result.as_mut_ptr(), N as u32, 2) } != 0 {
        return Err(BUSY);
    }
    Ok(result)
}
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            write!(s, "{b:02x}").unwrap();
            s
        })
}
fn token() -> Result<String, Fault> {
    Ok(hex(&random::<32>()?))
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Fault(u16, &'static str);
const DENIED: Fault = Fault(403, "FORBIDDEN");
const LOCKED: Fault = Fault(401, "EXPIRED");
const INVALID: Fault = Fault(400, "INVALID");
const BUSY: Fault = Fault(503, "BUSY");
const LIMIT: Fault = Fault(429, "LIMIT");
const STALE: Fault = Fault(409, "PREVIEW_STALE");
const CONFLICT: Fault = Fault(409, "REVISION_CONFLICT");
type Answer = Result<Value, Fault>;

/// Scoped editing can only begin inside an existing browse tab.
#[derive(Clone, Copy, Default)]
pub(crate) enum Launch {
    #[default]
    Browse,
    // A tray request chooses the initial view, never an edit grant.
    Page(&'static str),
    Guide(Guide),
    Explicit,
}
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Browse,
    Guide,
    Scoped,
    Explicit,
}
struct Grant {
    // Cached for the listener. Only the serial writer owns the operation.
    mode: Mode,
    csrf: String,
    expires: u64,
    maximum: u64,
    data: Arc<Mutex<api::Tab>>,
}
impl Grant {
    fn touch(&mut self, now: u64) -> Result<(), Fault> {
        if now >= self.expires {
            return Err(LOCKED);
        }
        self.expires = (now + 600_000).min(self.maximum);
        Ok(())
    }
    fn stamp(&self, response: &mut Value, now: u64) {
        response["mode"] = json!(self.mode);
        response["remaining"] = json!(self.expires.saturating_sub(now));
        response["maximum"] = json!(self.maximum.saturating_sub(now));
    }
}
#[derive(Default)]
struct Access {
    launches: HashMap<String, (u64, Launch)>,
    tabs: HashMap<String, Grant>,
    stopped: bool,
}
impl Access {
    fn prune(&mut self, now: u64) {
        self.launches.retain(|_, (deadline, _)| *deadline > now);
        self.tabs.retain(|_, tab| tab.expires > now);
    }
    fn empty(&self) -> bool {
        self.launches.is_empty() && self.tabs.is_empty()
    }
}
struct Shared {
    host: String,
    grants: Mutex<Access>,
    queue: SyncSender<Job>,
    wake: Box<dyn Fn() + Send + Sync>,
    #[cfg(test)]
    shift: Arc<std::sync::atomic::AtomicU64>,
}
impl Shared {
    fn now(&self) -> u64 {
        // Windows uptime includes suspension. Never trust the browser's clock.
        let now = unsafe { GetTickCount64() };
        #[cfg(test)]
        let now = now + self.shift.load(std::sync::atomic::Ordering::Relaxed);
        now
    }
    fn access(&self) -> std::sync::MutexGuard<'_, Access> {
        let mut g = self.grants.lock().unwrap();
        g.prune(self.now());
        g
    }
    fn authorize(&self, key: &str, csrf: &str) -> Result<Arc<Mutex<api::Tab>>, Fault> {
        let g = self.access();
        let tab = g.tabs.get(key).ok_or(LOCKED)?;
        if tab.csrf != csrf {
            return Err(DENIED);
        }
        Ok(tab.data.clone())
    }
    fn exchange(&self, launch: &str) -> Answer {
        let mut g = self.access();
        let (_, scope) = g.launches.remove(launch).ok_or(LOCKED)?;
        let key = token()?;
        let csrf = token()?;
        let now = self.now();
        let tab = api::Tab::new(scope);
        let grant = Grant {
            csrf: csrf.clone(),
            expires: now + 600_000,
            maximum: now + 3_600_000,
            mode: tab.mode(),
            data: Arc::new(Mutex::new(tab)),
        };
        let mut response = json!({"token":key,"csrf":csrf});
        grant.stamp(&mut response, now);
        g.tabs.insert(key, grant);
        Ok(response)
    }
    /// Replace the grant under one lock. Drop old handles, selections, previews
    /// and requests. Neither switching modes nor refreshing resets the clock.
    fn rotate(&self, key: &str, tab: api::Tab) -> Answer {
        let next = token()?;
        let csrf = token()?;
        let mut g = self.access();
        let old = g.tabs.remove(key).ok_or(LOCKED)?;
        let grant = Grant {
            mode: tab.mode(),
            csrf: csrf.clone(),
            data: Arc::new(Mutex::new(tab)),
            ..old
        };
        let mut response = json!({"token":next,"csrf":csrf});
        grant.stamp(&mut response, self.now());
        g.tabs.insert(next, grant);
        Ok(response)
    }
    fn active(&self) -> bool {
        let mut g = self.access();
        if g.empty() {
            g.stopped = true;
        }
        !g.stopped
    }
    fn revoke(&self) {
        let mut g = self.grants.lock().unwrap();
        *g = Access {
            stopped: true,
            ..Default::default()
        };
    }
}
pub(crate) struct Server {
    shared: Arc<Shared>,
    listener: Option<JoinHandle<()>>,
    jobs: Receiver<Job>,
}
pub(crate) struct Job {
    key: String,
    csrf: String,
    action: Option<String>,
    command: api::Command,
    reply: SyncSender<Answer>,
}
impl Server {
    pub(crate) fn launch(
        wake: impl Fn() + Send + Sync + 'static,
        mode: Launch,
    ) -> Result<(Self, String), Fault> {
        let bind = || -> io::Result<TcpListener> {
            let socket = Socket::new(Domain::IPV4, Type::STREAM, None)?;
            socket.set_exclusive_address(true)?;
            if !socket.exclusive_address()? {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            socket.bind(&SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0).into())?;
            socket.listen(8)?;
            socket.set_nonblocking(true)?;
            Ok(socket.into())
        };
        let listener = bind().map_err(|_| BUSY)?;
        let host = listener.local_addr().map_err(|_| BUSY)?.to_string();
        let (queue, jobs) = commit::channel();
        let shared = Arc::new(Shared {
            host,
            grants: Default::default(),
            queue,
            wake: Box::new(wake),
            #[cfg(test)]
            shift: Default::default(),
        });
        let mut this = Self {
            shared: shared.clone(),
            jobs,
            listener: None,
        };
        let launch = this.issue_as(mode)?;
        this.listener = Some(
            thread::Builder::new()
                .spawn(move || http::listen(listener, shared))
                .map_err(|_| BUSY)?,
        );
        Ok((this, launch))
    }
    pub(crate) fn issue_as(&self, mode: Launch) -> Result<String, Fault> {
        let mut g = self.shared.access();
        if g.stopped {
            return Err(LOCKED);
        }
        if g.launches.len() + g.tabs.len() >= 4 {
            return Err(LIMIT);
        }
        let launch = token()?;
        g.launches
            .insert(launch.clone(), (self.shared.now() + 60_000, mode));
        Ok(format!("http://{}/#{launch}", self.shared.host))
    }
    pub(crate) fn reviewing(&self) -> bool {
        let granted = self.shared.access();
        granted
            .launches
            .values()
            .any(|(_, g)| matches!(g, Launch::Guide(_)))
            || granted.tabs.values().any(|t| t.mode == Mode::Guide)
    }
    pub(crate) fn browsing(&self) -> bool {
        let granted = self.shared.access();
        granted
            .launches
            .values()
            .any(|(_, g)| !matches!(g, Launch::Explicit))
            || granted.tabs.values().any(|t| t.mode != Mode::Explicit)
    }
    pub(crate) fn cancel_launch(&self, url: &str) {
        if let Some((_, fragment)) = url.split_once('#') {
            self.shared.access().launches.remove(fragment);
        }
    }
    pub(crate) fn active(&self) -> bool {
        self.shared.active()
    }
    pub(crate) fn revoker(&self) -> Box<dyn Fn() + Send + Sync> {
        let weak = Arc::downgrade(&self.shared);
        Box::new(move || {
            if let Some(s) = weak.upgrade() {
                s.revoke();
            }
        })
    }
    pub(crate) fn stop(&self) {
        self.shared.revoke();
    }
    pub(crate) fn next(&self, timeout: Duration) -> Option<Job> {
        self.jobs.recv_timeout(timeout).ok()
    }
    #[cfg(test)]
    pub(crate) fn test_clock(&self) -> Arc<std::sync::atomic::AtomicU64> {
        self.shared.shift.clone()
    }
    #[cfg(test)]
    pub(crate) fn advance(&self, ms: u64) {
        self.shared
            .shift
            .fetch_add(ms, std::sync::atomic::Ordering::Relaxed);
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
        if let Some(handle) = self.listener.take() {
            handle.thread().unpark();
            let _ = handle.join();
        }
    }
}
