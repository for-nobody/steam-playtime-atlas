use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[cfg(windows)]
#[path = "resident/chooser.rs"]
pub(crate) mod chooser;
#[cfg(windows)]
#[path = "resident/instance.rs"]
pub mod instance;
#[cfg(windows)]
#[path = "resident/live.rs"]
pub(crate) mod live;
#[cfg(windows)]
#[path = "resident/native.rs"]
mod native;
#[cfg(windows)]
#[path = "resident/scheduler.rs"]
pub(crate) mod scheduler;
#[cfg(windows)]
#[path = "resident/settings.rs"]
pub(crate) mod settings;
#[cfg(windows)]
#[path = "resident/tray.rs"]
pub(crate) mod tray;

#[cfg(windows)]
pub(crate) fn launch_tray(local_app_data: &std::path::Path) -> Result<(), Issue> {
    use instance::{Claim, Request, Response, Scope};
    use scheduler::{WindowsBackend, request_id};
    let scope = Scope::open(local_app_data).map_err(|_| Issue::Access)?;
    match scope.claim().map_err(|_| Issue::Access)? {
        Claim::Owner(owner) => tray::run(
            local_app_data,
            &owner,
            WindowsBackend::new(local_app_data.to_path_buf(), None).with_reports(),
        ),
        Claim::Occupied => {
            match scope.forward(Request::ConfirmTray, request_id()?, Duration::from_secs(4)) {
                Ok(Response::Ready) => Ok(()),
                _ => Err(Issue::Busy),
            }
        }
    }
}
#[cfg(windows)]
#[path = "resident/watcher.rs"]
pub mod watcher;

const QUEUE_LIMIT: usize = 16;
const HISTORY_LIMIT: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Starting,
    Ready,
    Pausing,
    Paused,
    Resuming,
    Stopping,
    Stopped,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Coverage {
    Unknown,
    Unavailable,
    Partial,
    Complete,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Issue {
    Access,
    Busy,
    DiskFull,
    Source,
    Key,
    RecoveryRequired,
    Storage,
    Evidence,
    Cancelled,
    Startup,
    ReportData,
    Publication,
    Browser,
    Paused,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Commit {
    pub utc_micros: i64,
    pub version: i64,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Counts {
    pub open: usize,
    pub unresolved: usize,
    pub estimates: usize,
    pub source_reviews: usize,
    pub suggestions: usize,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Settings {
    pub prefer_tray: bool,
    pub ask: bool,
    pub launch_at_login: bool,
    pub registration_matches: bool,
    pub startup_allowed: Option<bool>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub phase: Phase,
    pub busy: bool,
    pub icon: bool,
    pub listening: bool,
    pub coverage: Coverage,
    pub committed: Option<Commit>,
    pub last_complete: Option<Commit>,
    pub attempted_utc: Option<i64>,
    pub pending: Option<Counts>,
    pub live: usize,
    pub settings: Option<Settings>,
    pub error: Option<Issue>,
    pub report_error: Option<Issue>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            phase: Phase::Starting,
            busy: false,
            icon: false,
            listening: false,
            coverage: Coverage::Unknown,
            committed: None,
            last_complete: None,
            attempted_utc: None,
            pending: None,
            live: 0,
            settings: None,
            error: None,
            report_error: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Destination {
    Overview,
    Records,
    Pending,
    Diagnostics,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Foreground,
    Browse(Destination),
    ReviewHistory,
    Language(u8),
    Refresh,
    Rebuild,
    OpenEditor,
    View(bool),
    Sync,
    Pause,
    Resume,
    PreferTray(bool),
    LaunchMode(u8),
    LaunchAtLogin(bool),
    Exit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reply {
    Accepted,
    Completed,
    Unchanged,
    Busy,
    Partial,
    Paused,
    Stopping,
    Conflict,
    Failed(Issue),
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Wake {
    pub initial: bool,
    pub files: bool,
    pub recheck: bool,
    pub process: bool,
    pub clock: bool,
    pub manual: bool,
    pub continuation: bool,
}

impl Wake {
    fn merge(&mut self, other: Self) {
        self.initial |= other.initial;
        self.files |= other.files;
        self.recheck |= other.recheck;
        self.process |= other.process;
        self.clock |= other.clock;
        self.manual |= other.manual;
        self.continuation |= other.continuation;
    }

    fn urgent(self) -> bool {
        self.initial
            || self.recheck
            || self.process
            || self.clock
            || self.manual
            || self.continuation
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Report {
    pub listening: bool,
    pub coverage: Coverage,
    pub committed: Option<Commit>,
    pub attempted_utc: Option<i64>,
    pub pending: Option<Counts>,
    pub live: usize,
    pub more: bool,
    pub error: Option<Issue>,
}

pub struct Cancel(AtomicBool);

impl Cancel {
    pub fn requested(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// Methods execute on the worker, never on the message thread.
pub trait Backend: Send + 'static {
    fn initialize(&mut self, cancel: &Cancel) -> Result<Option<Settings>, Issue>;
    fn monitor(&mut self, notices: Notices, cancel: &Cancel) -> Result<bool, Issue>;
    fn sync(&mut self, wake: Wake, cancel: &Cancel) -> Report;
    fn pause(&mut self);
    fn publish(&mut self, _action: Action, _cancel: &Cancel) -> Result<(), Issue> {
        Ok(())
    }

    fn open_editor(&mut self, _control: &Control) -> Result<(), Issue> {
        Err(Issue::Startup)
    }
    fn open_page(&mut self, _control: &Control, _page: Destination) -> Result<(), Issue> {
        Err(Issue::Startup)
    }
    fn serve_editor(&mut self, _control: &Control) {}
    fn open_review(&mut self, _control: &Control, _automatic: bool) -> Result<(), Issue> {
        Err(Issue::Startup)
    }
    fn reviewing(&self) -> bool {
        false
    }
    fn browsing(&self) -> bool {
        false
    }
    fn settings(&mut self, _action: Action) -> (Option<Settings>, Result<(), Issue>) {
        (None, Err(Issue::Access))
    }

    fn retry_after(&mut self) -> Option<Duration> {
        None
    }
}

#[derive(Clone, Copy)]
struct Command {
    id: u128,
    action: Action,
}

struct State {
    snapshot: Snapshot,
    worker_started: bool,
    editor_pending: bool,
    editor_generation: u64,
    revoke_editor: Option<Box<dyn Fn() + Send + Sync>>,
    commands: VecDeque<Command>,
    receipts: VecDeque<(Command, Reply)>,
    active: Option<Command>,
    stop: Option<Command>,
    cancel: Arc<Cancel>,
    epoch: u64,
    clock_epoch: u64,
    notice: Option<NoticeBatch>,
}

struct NoticeBatch {
    wake: Wake,
    first: Instant,
    last: Instant,
}

impl NoticeBatch {
    fn due(&self) -> Instant {
        if self.wake.urgent() {
            self.first
        } else {
            (self.last + Duration::from_millis(45)).min(self.first + Duration::from_millis(250))
        }
    }
}

impl State {
    fn post(&mut self, wake: Wake) {
        if wake.clock {
            self.clock_epoch += 1;
        }
        let now = Instant::now();
        let batch = self.notice.get_or_insert(NoticeBatch {
            wake: Wake::default(),
            first: now,
            last: now,
        });
        batch.last = now;
        batch.wake.merge(wake);
    }
    fn receipt(&self, command: Command) -> Option<Reply> {
        self.stop
            .iter()
            .map(|item| (item, Reply::Accepted))
            .chain(self.active.iter().map(|item| (item, Reply::Accepted)))
            .chain(self.commands.iter().map(|item| (item, Reply::Accepted)))
            .chain(self.receipts.iter().map(|(item, reply)| (item, *reply)))
            .find(|(item, _)| item.id == command.id)
            .map(|(item, reply)| {
                if item.action == command.action {
                    reply
                } else {
                    Reply::Conflict
                }
            })
    }

    fn finish(&mut self, command: Command, reply: Reply) {
        if self.receipts.len() == HISTORY_LIMIT {
            self.receipts.pop_front();
        }
        self.receipts.push_back((command, reply));
    }

    fn cancel_acquisition(&mut self) {
        self.cancel.0.store(true, Ordering::Release);
        self.epoch += 1;
        self.notice = None;
    }

    fn revoke(&mut self) {
        self.editor_generation = self.editor_generation.wrapping_add(1);
        if let Some(revoke) = self.revoke_editor.take() {
            revoke();
        }
        let mut cancelled = Vec::new();
        self.commands.retain(|c| {
            if matches!(
                c.action,
                Action::OpenEditor | Action::Foreground | Action::ReviewHistory | Action::Browse(_)
            ) {
                cancelled.push(*c);
                false
            } else {
                true
            }
        });
        for c in cancelled {
            self.finish(c, Reply::Stopping);
        }
    }

    fn stop(&mut self, command: Option<Command>) {
        self.revoke();
        self.snapshot.phase = Phase::Stopping;
        self.cancel_acquisition();
        self.stop = command;
        while let Some(queued) = self.commands.pop_front() {
            self.finish(queued, Reply::Stopping);
        }
    }
}

struct Shared {
    state: Mutex<State>,
    ready: Condvar,
    changed: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
pub struct Control(Arc<Shared>);

#[derive(Clone)]
pub struct Notices {
    control: Control,
    epoch: u64,
}

impl Notices {
    pub fn post(&self, wake: Wake) -> bool {
        let mut state = self.control.state();
        if state.epoch != self.epoch
            || !matches!(
                state.snapshot.phase,
                Phase::Starting | Phase::Ready | Phase::Resuming
            )
        {
            return false;
        }
        state.post(wake);
        drop(state);
        self.control.0.ready.notify_one();
        true
    }

    #[cfg(windows)]
    pub(crate) fn clock_epoch(&self) -> u64 {
        self.control.state().clock_epoch
    }
}

impl Control {
    pub fn new(changed: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(Shared {
            state: Mutex::new(State {
                snapshot: Snapshot::default(),
                worker_started: false,
                editor_pending: false,
                editor_generation: 0,
                revoke_editor: None,
                commands: VecDeque::new(),
                receipts: VecDeque::new(),
                active: None,
                stop: None,
                cancel: Arc::new(Cancel(AtomicBool::new(false))),
                notice: None,
                epoch: 0,
                clock_epoch: 0,
            }),
            ready: Condvar::new(),
            changed: Box::new(changed),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0
            .state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    pub fn end_editing(&self) {
        self.state().revoke();
        self.0.ready.notify_one();
    }
    #[cfg(windows)]
    fn notify_editor(&self) {
        self.state().editor_pending = true;
        self.0.ready.notify_one();
    }

    pub fn snapshot(&self) -> Snapshot {
        self.state().snapshot
    }

    pub fn set_icon(&self, visible: bool) {
        self.update(|state| state.snapshot.icon = visible);
    }

    pub fn notices(&self) -> Notices {
        Notices {
            control: self.clone(),
            epoch: self.state().epoch,
        }
    }

    pub fn reply(&self, id: u128, action: Action) -> Option<Reply> {
        self.state().receipt(Command { id, action })
    }

    pub fn submit(&self, id: u128, action: Action) -> Reply {
        let command = Command { id, action };
        let mut state = self.state();
        if let Some(reply) = state.receipt(command) {
            return reply;
        }
        let before = state.snapshot;
        let reply = match (before.phase, action) {
            (Phase::Stopping | Phase::Stopped, _) => Reply::Stopping,
            (_, Action::Exit) => {
                state.stop(Some(command));
                Reply::Accepted
            }
            (Phase::Paused, Action::Pause) | (Phase::Ready, Action::Resume) => Reply::Unchanged,
            (Phase::Paused | Phase::Pausing, Action::Sync | Action::Refresh) => Reply::Paused,
            (Phase::Pausing | Phase::Resuming, Action::Pause | Action::Resume) => Reply::Busy,
            (Phase::Ready, Action::Pause) => {
                if state.commands.len() == QUEUE_LIMIT
                    && let Some(displaced) = state.commands.pop_back()
                {
                    state.finish(displaced, Reply::Busy);
                }
                state.snapshot.phase = Phase::Pausing;
                state.cancel_acquisition();
                state.commands.push_front(command);
                Reply::Accepted
            }
            (_, _) if state.commands.len() >= QUEUE_LIMIT => Reply::Busy,
            (_, _) => {
                state.commands.push_back(command);
                Reply::Accepted
            }
        };
        let changed = before != state.snapshot;
        drop(state);
        self.0.ready.notify_one();
        if changed {
            (self.0.changed)();
        }
        reply
    }

    fn update(&self, edit: impl FnOnce(&mut State)) {
        let mut state = self.state();
        let before = state.snapshot;
        edit(&mut state);
        let changed = state.snapshot != before;
        drop(state);
        if changed {
            (self.0.changed)();
        }
    }
}

pub struct Worker {
    control: Control,
    thread: Option<JoinHandle<Result<(), Issue>>>,
}

impl Worker {
    pub fn spawn(control: Control, backend: impl Backend) -> io::Result<Self> {
        {
            let mut state = control.state();
            if state.worker_started {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            state.worker_started = true;
        }
        let worker = control.clone();
        let spawned = thread::Builder::new()
            .name("atlas-worker".into())
            .spawn(move || {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&worker, backend)))
                    .unwrap_or_else(|_| {
                        worker.update(|state| {
                            state.stop(None);
                            state.snapshot.phase = Phase::Stopped;
                            state.snapshot.busy = false;
                            state.snapshot.listening = false;
                            state.snapshot.live = 0;
                            state.snapshot.error = Some(Issue::Startup);
                        });
                        Err(Issue::Startup)
                    })
            });
        if spawned.is_err() {
            control.state().worker_started = false;
        }
        let thread = spawned?;
        Ok(Self {
            control,
            thread: Some(thread),
        })
    }

    pub fn join(mut self) -> Result<(), Issue> {
        self.thread
            .take()
            .unwrap()
            .join()
            .unwrap_or(Err(Issue::Startup))
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.control.update(|state| {
                if !matches!(state.snapshot.phase, Phase::Stopping | Phase::Stopped) {
                    state.stop(None);
                }
            });
            self.control.0.ready.notify_one();
            let _ = thread.join();
        }
    }
}

enum Work {
    Editor,
    Command(Command),
    Sync(Wake),
}

fn next(control: &Control, retry: Option<Duration>) -> Option<(Work, Arc<Cancel>)> {
    let mut state = control.state();
    let deadline = retry.and_then(|delay| Instant::now().checked_add(delay));
    loop {
        let phase = state.snapshot.phase;
        if phase == Phase::Stopping {
            return None;
        }
        let work = if let Some(command) = state.commands.pop_front() {
            state.active = Some(command);
            Some(Work::Command(command))
        } else if std::mem::take(&mut state.editor_pending) {
            Some(Work::Editor)
        } else if phase == Phase::Ready {
            let now = Instant::now();
            if state
                .notice
                .as_ref()
                .is_some_and(|batch| batch.due() <= now)
            {
                state.notice.take().map(|batch| Work::Sync(batch.wake))
            } else {
                deadline.filter(|deadline| now >= *deadline).map(|_| {
                    Work::Sync(Wake {
                        recheck: true,
                        ..Wake::default()
                    })
                })
            }
        } else {
            None
        };
        if let Some(work) = work {
            let cancel = Arc::new(Cancel(AtomicBool::new(false)));
            state.cancel = Arc::clone(&cancel);
            return Some((work, cancel));
        }
        let due = deadline
            .into_iter()
            .chain(state.notice.as_ref().map(NoticeBatch::due))
            .min();
        state = match due.filter(|_| phase == Phase::Ready) {
            Some(at) => {
                control
                    .0
                    .ready
                    .wait_timeout(state, at.saturating_duration_since(Instant::now()))
                    .unwrap_or_else(|error| error.into_inner())
                    .0
            }
            None => control
                .0
                .ready
                .wait(state)
                .unwrap_or_else(|error| error.into_inner()),
        };
    }
}

fn run(control: &Control, mut backend: impl Backend) -> Result<(), Issue> {
    let mut result = run_inner(control, &mut backend);
    if result == Err(Issue::Cancelled) && control.snapshot().phase == Phase::Stopping {
        result = Ok(());
    }
    backend.pause();
    drop(backend);
    control.update(|state| {
        state.snapshot.phase = Phase::Stopped;
        state.snapshot.listening = false;
        state.snapshot.busy = false;
        state.snapshot.live = 0;
        state.snapshot.error = result.err().or(state.snapshot.error);
        if let Some(stop) = state.stop.take() {
            state.finish(stop, Reply::Completed);
        }
        while let Some(queued) = state.commands.pop_front() {
            state.finish(queued, Reply::Stopping);
        }
    });
    result
}

fn run_inner(control: &Control, backend: &mut impl Backend) -> Result<(), Issue> {
    let cancel = Arc::clone(&control.state().cancel);
    if cancel.requested() {
        return Ok(());
    }
    let settings = backend.initialize(&cancel)?;
    if cancel.requested() {
        return Ok(());
    }
    let listening = backend.monitor(control.notices(), &cancel);
    control.update(|state| {
        if state.snapshot.phase == Phase::Starting {
            state.snapshot.settings = settings;
            state.snapshot.phase = Phase::Ready;
            state.snapshot.listening = listening.unwrap_or(false);
            state.snapshot.error = listening.err();
            state.post(Wake {
                initial: true,
                ..Wake::default()
            });
        }
    });
    while let Some((work, cancel)) = next(control, backend.retry_after()) {
        let command = match work {
            Work::Editor => {
                backend.serve_editor(control);
                continue;
            }
            Work::Command(command) => command,
            Work::Sync(wake) => {
                synchronize(control, backend, wake, &cancel);
                continue;
            }
        };
        let reply = if control.snapshot().phase == Phase::Stopping {
            Reply::Stopping
        } else {
            execute(control, backend, command.action, &cancel)
        };
        control.update(|state| {
            state.active = None;
            state.finish(command, reply);
        });
    }
    Ok(())
}

fn execute(
    control: &Control,
    backend: &mut impl Backend,
    action: Action,
    cancel: &Cancel,
) -> Reply {
    match action {
        Action::Foreground | Action::ReviewHistory => {
            if backend.reviewing() || (action == Action::Foreground && backend.browsing()) {
                return Reply::Unchanged;
            }
            if action == Action::Foreground && control.snapshot().phase == Phase::Ready {
                let sync = execute(control, backend, Action::Refresh, cancel);
                if !matches!(sync, Reply::Completed | Reply::Partial) {
                    return sync;
                }
            }
            if cancel.requested() {
                return Reply::Failed(Issue::Cancelled);
            }
            backend
                .open_review(control, action == Action::Foreground)
                .map_or_else(Reply::Failed, |_| Reply::Completed)
        }
        Action::OpenEditor | Action::Browse(_) => {
            let result = if let Action::Browse(page) = action {
                backend.open_page(control, page)
            } else {
                backend.open_editor(control)
            };
            control.update(|s| s.snapshot.report_error = result.err());
            result.map_or_else(Reply::Failed, |_| Reply::Completed)
        }
        Action::Language(_) | Action::Rebuild | Action::View(_) => {
            control.update(|s| s.snapshot.busy = true);
            let result = backend.publish(action, cancel);
            control.update(|s| {
                s.snapshot.busy = false;
                s.snapshot.report_error = result.err();
            });
            result.map_or_else(Reply::Failed, |_| Reply::Completed)
        }
        Action::Sync | Action::Refresh if control.snapshot().phase == Phase::Ready => synchronize(
            control,
            backend,
            Wake {
                manual: true,
                ..Wake::default()
            },
            cancel,
        ),
        Action::Sync | Action::Refresh => Reply::Paused,
        Action::Pause if control.snapshot().phase == Phase::Paused => Reply::Unchanged,
        Action::Pause => {
            control.update(|state| {
                if state.snapshot.phase == Phase::Ready {
                    state.snapshot.phase = Phase::Pausing;
                    state.cancel_acquisition();
                }
            });
            backend.pause();
            control.update(|state| {
                if state.snapshot.phase != Phase::Stopping {
                    state.snapshot.phase = Phase::Paused;
                    state.snapshot.listening = false;
                    state.snapshot.live = 0;
                }
            });
            Reply::Completed
        }
        Action::Resume if control.snapshot().phase != Phase::Paused => Reply::Unchanged,
        Action::Resume => {
            control.update(|state| {
                if state.snapshot.phase == Phase::Paused {
                    state.snapshot.phase = Phase::Resuming;
                }
            });
            let listening = if cancel.requested() {
                Err(Issue::Cancelled)
            } else {
                backend.monitor(control.notices(), cancel)
            };
            control.update(|state| {
                if state.snapshot.phase == Phase::Resuming {
                    state.snapshot.phase = Phase::Ready;
                    state.snapshot.listening = listening.unwrap_or(false);
                    state.snapshot.error = listening.err();
                    state.post(Wake {
                        initial: true,
                        ..Wake::default()
                    });
                }
            });
            listening.map_or_else(Reply::Failed, |_| Reply::Completed)
        }
        Action::PreferTray(_) | Action::LaunchMode(_) | Action::LaunchAtLogin(_) => {
            let (settings, result) = backend.settings(action);
            control.update(|state| {
                if let Some(settings) = settings {
                    state.snapshot.settings = Some(settings);
                }
                if let Err(issue) = result {
                    state.snapshot.error = Some(issue);
                }
            });
            result.map_or_else(Reply::Failed, |()| Reply::Completed)
        }
        Action::Exit => unreachable!("exit does not enter the queue"),
    }
}

fn synchronize(
    control: &Control,
    backend: &mut impl Backend,
    wake: Wake,
    cancel: &Cancel,
) -> Reply {
    if cancel.requested() {
        return Reply::Failed(Issue::Cancelled);
    }
    control.update(|state| state.snapshot.busy = true);
    let mut report = backend.sync(wake, cancel);
    // A manual caller needs a terminal receipt, not a first-batch acknowledgement.
    if wake.manual {
        let deadline = Instant::now() + Duration::from_secs(55);
        for _ in 1..1024 {
            if !report.more
                || report.error.is_some()
                || cancel.requested()
                || Instant::now() >= deadline
            {
                break;
            }
            report = backend.sync(
                Wake {
                    continuation: true,
                    ..Wake::default()
                },
                cancel,
            );
        }
    }
    let publication = if !report.more
        && !cancel.requested()
        && matches!(report.error, None | Some(Issue::Source))
    {
        Some(backend.publish(Action::Refresh, cancel))
    } else {
        None
    };

    control.update(|state| {
        let snapshot = &mut state.snapshot;
        snapshot.busy = false;
        let older = report
            .committed
            .zip(snapshot.committed)
            .is_some_and(|(new, old)| new.version < old.version);
        if older {
            return;
        }
        if let Some(commit) = report.committed {
            snapshot.committed = Some(commit);
            if report.coverage == Coverage::Complete && report.error.is_none() && !report.more {
                snapshot.last_complete = Some(commit);
            }
        }
        if snapshot.phase != Phase::Ready {
            return;
        }
        snapshot.listening = report.listening;
        snapshot.coverage = report.coverage;
        snapshot.attempted_utc = report.attempted_utc;
        snapshot.pending = report.pending;
        snapshot.live = report.live;
        snapshot.error = report.error;
        if let Some(result) = publication {
            snapshot.report_error = result.err();
        }
        if report.more {
            state.post(Wake {
                continuation: true,
                ..Wake::default()
            });
        }
    });
    if let Some(Err(issue)) = publication {
        return Reply::Failed(issue);
    }
    if cancel.requested() {
        return Reply::Failed(Issue::Cancelled);
    }
    if wake.manual && report.more {
        return Reply::Busy;
    }
    match report.error {
        Some(Issue::Source) if report.coverage == Coverage::Unavailable => Reply::Partial,
        Some(issue) if wake.manual => Reply::Failed(issue),
        Some(issue) if report.committed.is_none() => Reply::Failed(issue),
        Some(_) => Reply::Partial,
        None if report.coverage != Coverage::Complete || report.more => Reply::Partial,
        None => Reply::Completed,
    }
}

/// Silent sync or rebuild. This entry never requests a browser or HTTP listener.
#[cfg(windows)]
pub(crate) fn short(
    parent: &std::path::Path,
    rebuild: bool,
    source: Option<std::path::PathBuf>,
) -> Result<(), Issue> {
    use instance::{Claim, Request, Scope};
    use scheduler::WindowsBackend;
    let scope = Scope::open(parent).map_err(|_| Issue::Access)?;
    match scope.claim().map_err(|_| Issue::Access)? {
        Claim::Owner(_owner) => {
            let mut backend = WindowsBackend::new(parent.to_owned(), source).with_reports();
            let cancel = Cancel(AtomicBool::new(false));
            if rebuild {
                return backend.publish(Action::Rebuild, &cancel);
            }
            backend.initialize(&cancel)?;
            let control = Control::new(|| {});
            backend.monitor(control.notices(), &cancel)?;
            control.update(|s| s.snapshot.phase = Phase::Ready);
            let result = execute(&control, &mut backend, Action::Refresh, &cancel);
            backend.pause();
            match result {
                Reply::Completed | Reply::Partial => Ok(()),
                Reply::Failed(e) => Err(e),
                _ => Err(Issue::Busy),
            }
        }
        Claim::Occupied if rebuild => forward(&scope, Request::Rebuild, Request::RebuildReceipt),
        Claim::Occupied => forward(&scope, Request::Refresh, Request::RefreshReceipt),
    }
}

#[cfg(windows)]
pub(crate) fn dashboard(parent: &std::path::Path) -> Result<(), Issue> {
    run_dashboard(
        parent,
        scheduler::WindowsBackend::new(parent.to_owned(), None).with_reports(),
    )
}

#[cfg(windows)]
pub(crate) fn run_dashboard(
    parent: &std::path::Path,
    mut backend: scheduler::WindowsBackend,
) -> Result<(), Issue> {
    use instance::{Claim, Request, Scope};
    let scope = Scope::open(parent).map_err(|_| Issue::ReportData)?;
    let _owner = match scope.claim().map_err(|_| Issue::Busy)? {
        Claim::Occupied => return forward(&scope, Request::OpenEditor, Request::EditorReceipt),
        Claim::Owner(owner) => owner,
    };
    let control = Control::new(|| {});

    // No acquisition initialization, source discovery, or watcher for this owner.
    let _pipe = _owner.listen(control.clone()).map_err(|_| Issue::Busy)?;
    backend.open_editor(&control)?;
    control.update(|s| s.snapshot.phase = Phase::Ready);
    serve_standalone(&control, &mut backend)
}

#[cfg(windows)]
pub(crate) fn foreground(
    parent: &std::path::Path,
    mut backend: scheduler::WindowsBackend,
) -> Result<(), Issue> {
    use instance::{Claim, Request, Scope};
    let scope = Scope::open(parent).map_err(|_| Issue::Access)?;
    let owner = match scope.claim().map_err(|_| Issue::Busy)? {
        #[cfg(not(test))]
        Claim::Occupied if crate::lifecycle::isolated::requested() => return Err(Issue::Busy),
        Claim::Occupied => return forward(&scope, Request::Foreground, Request::ForegroundReceipt),
        Claim::Owner(owner) => owner,
    };
    let control = Control::new(|| {});
    let cancel = Cancel(AtomicBool::new(false));
    backend.initialize(&cancel)?;
    backend.monitor(control.notices(), &cancel)?;
    control.update(|s| s.snapshot.phase = Phase::Ready);
    let _pipe = owner.listen(control.clone()).map_err(|_| Issue::Busy)?;
    let result = execute(&control, &mut backend, Action::Refresh, &cancel);
    // Finish acquisition before handing off any URL. Keep the single writer
    // and IPC queue for interactive requests, with no background rechecks.
    backend.pause();
    control.update(|s| {
        s.epoch += 1;
        s.notice = None;
        s.snapshot.listening = false;
        s.snapshot.live = 0;
    });
    match result {
        Reply::Completed | Reply::Partial => {
            backend.open_review(&control, true)?;
            serve_standalone(&control, &mut backend)
        }
        Reply::Failed(e) => Err(e),
        _ => Err(Issue::Busy),
    }
}

#[cfg(windows)]
fn serve_standalone(
    control: &Control,
    backend: &mut scheduler::WindowsBackend,
) -> Result<(), Issue> {
    while backend.editing() {
        let Some((work, cancel)) = next(control, None) else {
            break;
        };
        match work {
            Work::Editor => backend.serve_editor(control),
            Work::Command(command) => {
                let reply = match command.action {
                    Action::OpenEditor => execute(control, backend, command.action, &cancel),
                    Action::Foreground if backend.browsing() => Reply::Unchanged,
                    Action::Foreground => backend
                        .open_review(control, true)
                        .map_or_else(Reply::Failed, |_| Reply::Completed),
                    _ => Reply::Busy,
                };
                control.update(|s| {
                    s.active = None;
                    s.finish(command, reply)
                });
            }
            Work::Sync(_) => continue, // ignore a late notification from the detached one-shot watcher
        }
    }
    control.update(|s| s.stop(None));
    Ok(())
}

#[cfg(windows)]
fn forward(
    scope: &instance::Scope,
    mut request: instance::Request,
    poll: instance::Request,
) -> Result<(), Issue> {
    use instance::Response;
    let id = scheduler::request_id()?;
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let reply = scope
            .forward(request, id, Duration::from_secs(4))
            .map_err(|_| Issue::Busy)?;
        match reply {
            Response::Completed | Response::Partial => return Ok(()),
            Response::PublicationFailed => return Err(Issue::Publication),
            Response::DataFailed => return Err(Issue::ReportData),
            Response::BrowserFailed => return Err(Issue::Browser),
            Response::Paused => return Err(Issue::Paused),
            Response::Accepted if Instant::now() < deadline => {
                request = poll;
                thread::sleep(Duration::from_millis(75));
            }
            Response::Failed => return Err(Issue::Storage),
            _ => return Err(Issue::Busy),
        }
    }
}
