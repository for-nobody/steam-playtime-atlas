use super::live::{ClockSample, now};
use super::settings::{self, Registry};
use super::watcher::{Change, Watch};
use super::{
    Action, Backend, Cancel, Commit, Counts, Coverage, Issue, Notices, Report, Settings, Wake,
};
use crate::collection::app_names::NameInputs;
use crate::collection::dual_logs::{FileIdentity, ReadLimits, identify};
use crate::collection::local_path::LocalDirectory;
use crate::collection::log_events::Observation;
use crate::collection::pipeline::Coverage as SourceCoverage;
use crate::collection::steam_discovery::{
    CURRENT_LOG, LOG_DIRECTORY, PREVIOUS_LOG, discover_steam,
};
use crate::recovery::events::{self, BootAnchor, Trigger};
use crate::recovery::pipeline::{Recovery, Run};
use crate::recovery::process::Windows;
use crate::recovery::rules::BootId;
use crate::report::server::{Launch, Server};
use crate::storage::schema::{Store, StoreIssue};
use crate::timing::commit::Context;
use crate::timing::pipeline::{self, SyncIssue, SyncOptions, SyncResult};
use std::ffi::{OsStr, c_void};
use std::num::NonZeroU16;
use std::os::windows::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

const POLL: Duration = Duration::from_secs(60);
const RETRY_MIN: Duration = Duration::from_secs(2);

type Stamp = [Option<(FileIdentity, u64, u64)>; 2];

struct Source {
    root: PathBuf,
    watch: Watch,
    epoch: u64,
    stamp: Stamp,
    notice: Arc<AtomicI64>,
}

impl Source {
    fn stamp(logs: &LocalDirectory) -> Stamp {
        [PREVIOUS_LOG, CURRENT_LOG].map(|name| {
            let file = logs.open_file(OsStr::new(name)).ok()?;
            let meta = file.metadata().ok()?;
            Some((identify(&file)?, meta.len(), meta.last_write_time()))
        })
    }

    fn check(&mut self) -> Option<bool> {
        let root = LocalDirectory::open(&self.root).ok()?;
        let directory = root.open_directory(OsStr::new(LOG_DIRECTORY)).ok()?;
        if !self.watch.matches(&directory) {
            return None;
        }
        let stamp = Self::stamp(&directory);
        Some(std::mem::replace(&mut self.stamp, stamp) != stamp)
    }
}

pub(crate) struct WindowsBackend {
    parent: PathBuf,
    explicit: Option<PathBuf>,
    source: Option<Source>,
    notices: Option<Notices>,
    boot: Option<BootAnchor>,
    clock: Option<ClockSample>,
    observed_since: Option<ClockSample>,
    recovery: Recovery<Windows, events::windows::Windows>,
    retry: Duration,
    report: Report,
    totals_version: Option<i64>,
    editor: Option<Server>,
    #[cfg(test)]
    pub(crate) fail_bind: bool,
    #[cfg(test)]
    pub(crate) fail_browser: bool,
    #[cfg(test)]
    pub(crate) rounds: Option<std::sync::Arc<std::sync::atomic::AtomicUsize>>,
    #[cfg(test)]
    pub(crate) launch: Option<std::sync::mpsc::Sender<String>>,
    #[cfg(test)]
    pub(crate) test_clock: Option<std::sync::mpsc::Sender<Arc<std::sync::atomic::AtomicU64>>>,
    editor_epoch: u64,
    editor_clock: Option<ClockSample>,
    publisher: Option<crate::report::publish::Publisher>,
    alive: std::collections::BTreeMap<crate::timing::sessions::SessionId, i64>,
    complete: Option<Commit>,
    calendar: crate::timing::days::Calendar,
    #[cfg(test)]
    pub(crate) fixed_offset: Option<i16>,
    #[cfg(test)]
    pub(crate) limits: ReadLimits,
}

impl WindowsBackend {
    pub(crate) fn new(parent: PathBuf, explicit: Option<PathBuf>) -> Self {
        Self {
            parent,
            explicit,
            source: None,
            notices: None,
            boot: None,
            clock: None,
            observed_since: None,
            recovery: Recovery::new(Windows, events::windows::Windows, BootId(0), 1024)
                .expect("valid process capacity"),
            retry: RETRY_MIN,
            report: Report {
                listening: false,
                coverage: Coverage::Unknown,
                committed: None,
                attempted_utc: None,
                pending: None,
                live: 0,
                more: false,
                error: None,
            },
            totals_version: None,
            editor: None,
            #[cfg(test)]
            fail_bind: false,
            #[cfg(test)]
            fail_browser: false,
            #[cfg(test)]
            rounds: None,
            #[cfg(test)]
            launch: None,
            #[cfg(test)]
            test_clock: None,
            editor_epoch: 0,
            editor_clock: None,
            publisher: None,
            alive: Default::default(),
            complete: None,
            calendar: Default::default(),
            #[cfg(test)]
            fixed_offset: None,
            #[cfg(test)]
            limits: ReadLimits::default(),
        }
    }

    pub(crate) fn with_reports(mut self) -> Self {
        self.publisher = Some(Default::default());
        self
    }

    pub(crate) fn editing(&self) -> bool {
        self.editor.as_ref().is_some_and(|e| e.active())
    }

    pub(crate) fn open_editor_with(
        &mut self,
        control: &super::Control,
        launch: impl FnOnce(&str) -> bool,
    ) -> Result<(), Issue> {
        self.open_scoped(control, Launch::Explicit, launch)
    }
    fn open_scoped(
        &mut self,
        control: &super::Control,
        scope: Launch,
        launch: impl FnOnce(&str) -> bool,
    ) -> Result<(), Issue> {
        #[cfg(test)]
        if self.fail_bind {
            return Err(Issue::Busy);
        }
        let generation = control.state().editor_generation;
        drop(Store::open_write(&self.parent).map_err(|e| match e {
            StoreIssue::Busy | StoreIssue::CommitBusy => Issue::Busy,
            _ => Issue::ReportData,
        })?);
        let url = if let Some(server) = self.editor.as_ref().filter(|s| s.active()) {
            server.issue_as(scope).map_err(|_| Issue::Busy)?
        } else {
            let wake = control.clone();
            let (server, url) =
                Server::launch(move || wake.notify_editor(), scope).map_err(|_| Issue::Busy)?;
            self.editor = Some(server);
            url
        };
        let server = self.editor.as_ref().unwrap();
        #[cfg(test)]
        if let Some(clock) = self.test_clock.take() {
            clock.send(server.test_clock()).expect("clock receiver");
        }
        {
            let mut state = control.state();
            if state.editor_generation != generation
                || matches!(
                    state.snapshot.phase,
                    super::Phase::Stopping | super::Phase::Stopped
                )
            {
                server.stop();
                return Err(Issue::Cancelled);
            }
            state.revoke_editor = Some(server.revoker());
        }
        if !launch(&url) {
            server.cancel_launch(&url);
            if !server.active() {
                self.editor = None;
                control.state().revoke_editor = None;
            }
            return Err(Issue::Browser);
        }
        Ok(())
    }

    fn open_interactive(&mut self, control: &super::Control, scope: Launch) -> Result<(), Issue> {
        #[cfg(test)]
        let target = self.launch.clone();
        #[cfg(test)]
        let fail_browser = self.fail_browser;
        let open = |uri: &str| {
            #[cfg(test)]
            {
                !(fail_browser && uri.starts_with("http:"))
                    && target
                        .as_ref()
                        .is_some_and(|tx| tx.send(uri.into()).is_ok())
            }
            #[cfg(not(test))]
            {
                super::tray::open_uri(uri)
            }
        };
        match self.open_scoped(control, scope, open) {
            // Only a failed launch may open one validated offline snapshot.
            // A successful shell handoff owns the tab even if it never redeems.
            Err(Issue::Busy | Issue::Browser) => {
                crate::report::publish::open_with(&self.parent, false, |uri| match scope {
                    Launch::Page(name) => open(&format!("{uri}#readonly-{name}")),
                    _ => open(&format!("{uri}#readonly")),
                })
            }
            result => result,
        }
    }

    fn bind_source(&mut self) -> bool {
        let Some(notices) = &self.notices else {
            return false;
        };
        let Ok(found) = discover_steam(self.explicit.as_deref()) else {
            return false;
        };
        let client = found.value;
        let Ok(logs) = client.root.open_directory(OsStr::new(LOG_DIRECTORY)) else {
            return false;
        };
        let notice = Arc::new(AtomicI64::new(0));
        let notify_time = Arc::clone(&notice);
        let notices = notices.clone();
        let Ok(watch) = Watch::start(&client.root, move |change| {
            notify_time.store(
                if change == Change::Files {
                    now().unwrap_or(0)
                } else {
                    0
                },
                Ordering::Release,
            );
            notices.post(Wake {
                files: change == Change::Files,
                recheck: change != Change::Files,
                ..Wake::default()
            });
        }) else {
            return false;
        };
        if !watch.matches(&logs) {
            return false;
        }
        self.source = Some(Source {
            root: client.path().to_path_buf(),
            stamp: Source::stamp(&logs),
            epoch: watch.epoch().unwrap_or(0),
            watch,
            notice,
        });
        self.retry = RETRY_MIN;
        true
    }

    fn set_boot(&mut self, clock: &ClockSample, cancelled: &Cancel) {
        let boot = clock.boot(|| cancelled.requested());
        if self.boot.map(|old| old.id) != boot.map(|new| new.id) {
            self.recovery.release();
            self.recovery = Recovery::new(
                Windows,
                events::windows::Windows,
                boot.map_or(BootId(0), |anchor| anchor.id),
                1024,
            )
            .expect("valid process capacity");
            self.observed_since = None;
        }
        self.boot = boot;
        if let Some(notices) = self.notices.clone() {
            self.recovery.set_exit_notice(Arc::new(move |_| {
                notices.post(Wake {
                    process: true,
                    ..Wake::default()
                });
            }));
        }
    }

    fn failed(&mut self, issue: Issue, at: Option<i64>) -> Report {
        self.alive.clear();
        self.report = Report {
            listening: self.source.is_some(),
            attempted_utc: at,
            coverage: if issue == Issue::Source {
                Coverage::Unavailable
            } else {
                Coverage::Partial
            },
            live: 0,
            more: false,
            error: Some(issue),
            ..self.report
        };
        self.report
    }

    fn update_counts(&mut self, version: Option<i64>) -> Result<(), Issue> {
        if self.report.pending.is_some() && self.totals_version == version {
            return Ok(());
        }
        let store = Store::open_read_only(&self.parent).map_err(store_issue)?;
        let (actual, [open, unresolved, source_reviews, suggestions, estimates]) =
            store.resident_counts().map_err(store_issue)?;
        self.totals_version = Some(actual);
        self.report.pending = Some(Counts {
            open,
            unresolved,
            estimates,
            source_reviews,
            suggestions,
        });
        Ok(())
    }

    fn preferences(&self) -> Result<Settings, Issue> {
        if !cfg!(test)
            && let Ok(registry) = Registry::product()
            && let Ok(value) = settings::read(&self.parent, &registry)
        {
            return Ok(value);
        }
        let store = Store::open_read_only(&self.parent).map_err(store_issue)?;
        let (prefer_tray, launch_at_login) = store.resident_preferences().map_err(store_issue)?;
        Ok(Settings {
            prefer_tray,
            ask: store.launch_mode().map_err(store_issue)? == 2,
            launch_at_login,
            ..Settings::default()
        })
    }
}

impl Backend for WindowsBackend {
    fn initialize(&mut self, cancel: &Cancel) -> Result<Option<Settings>, Issue> {
        if cancel.requested() {
            return Err(Issue::Cancelled);
        }
        match Store::open_write(&self.parent) {
            Ok(store) => drop(store),
            Err(StoreIssue::NotInitialized) => {
                drop(Store::initialize(&self.parent).map_err(store_issue)?)
            }
            Err(error) => return Err(store_issue(error)),
        }
        self.preferences().map(Some)
    }

    fn monitor(&mut self, notices: Notices, cancel: &Cancel) -> Result<bool, Issue> {
        if cancel.requested() {
            return Err(Issue::Cancelled);
        }
        self.notices = Some(notices);
        self.recovery.reset_source_boundary();
        self.observed_since = None;
        self.clock = ClockSample::read();
        if let Some(clock) = self.clock.clone() {
            if self.boot.is_none() {
                self.set_boot(&clock, cancel);
            } else if let Some(notices) = self.notices.clone() {
                self.recovery.set_exit_notice(Arc::new(move |_| {
                    notices.post(Wake {
                        process: true,
                        ..Wake::default()
                    });
                }));
            }
        }
        Ok(!cancel.requested() && self.bind_source())
    }

    fn sync(&mut self, wake: Wake, cancel: &Cancel) -> Report {
        #[cfg(test)]
        if let Some(counter) = &self.rounds {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        self.editor_epoch = self.editor_epoch.wrapping_add(1);
        if cancel.requested() {
            return self.failed(Issue::Cancelled, None);
        }
        let clock_epoch = self.notices.as_ref().map(Notices::clock_epoch);
        let Some(clock) = ClockSample::read() else {
            return self.failed(Issue::Evidence, None);
        };
        let changed = self.source.as_mut().and_then(Source::check);
        if changed.is_none() {
            self.source = None;
            self.recovery.reset_source_boundary();
            self.observed_since = None;
            if !self.bind_source() {
                self.retry = (self.retry * 2).min(POLL);
                return self.failed(Issue::Source, Some(clock.utc));
            }
        }
        let watch_epoch = self.source.as_ref().and_then(|source| source.watch.epoch());
        let interrupted = self
            .source
            .as_ref()
            .is_none_or(|source| watch_epoch != Some(source.epoch));
        let steady_clock = self
            .clock
            .as_ref()
            .is_some_and(|before| clock.follows(before));
        if wake.clock {
            self.set_boot(&clock, cancel);
        }
        if !steady_clock || wake.clock || interrupted || (wake.recheck && changed == Some(true)) {
            self.observed_since = None;
            self.recovery.reset_source_boundary();
        }
        if self.publisher.is_some()
            && !wake.clock
            && !interrupted
            && let Some(prev) = &self.clock
        {
            for p in clock.witnessed(prev) {
                let periods = &mut self.calendar.shared;
                if let Some(last) = periods.last_mut() {
                    if last.span.end > p.span.start {
                        continue;
                    }
                    if last.span.end == p.span.start && last.context == p.context {
                        last.span.end = p.span.end;
                        continue;
                    }
                }
                periods.push(p);
            }
        }
        self.clock = Some(clock.clone());
        if wake.recheck
            && !wake.urgent_except_recheck()
            && !interrupted
            && steady_clock
            && changed == Some(false)
            && self.report.error.is_none()
        {
            return Report {
                more: false,
                ..self.report
            };
        }
        let source = self.source.as_ref().expect("watch source established");
        let notice = source.notice.load(Ordering::Acquire);
        let confirmed_since = self
            .observed_since
            .as_ref()
            .filter(|since| clock.follows(since))
            .map(|since| since.utc);
        let continuity = confirmed_since.and_then(|since| {
            (wake.files
                && (since..=clock.utc).contains(&notice)
                && clock.utc - notice <= 15_000_000)
                .then_some(notice)
        });
        self.recovery.set_source_continuity(continuity);
        let options = SyncOptions {
            local_app_data: &self.parent,
            source: Some(&source.root),
            names: &NameInputs::default(),
            #[cfg(not(test))]
            limits: ReadLimits::default(),
            #[cfg(test)]
            limits: self.limits,
            request: match request_id() {
                Ok(id) => id.to_le_bytes(),
                Err(issue) => return self.failed(issue, Some(clock.utc)),
            },
            max_batches: NonZeroU16::MIN,
        };
        let context = Context {
            rules: clock.rules(),
            time_evidence: |observation: &Observation| {
                #[cfg(test)]
                if let Some(offset) = self.fixed_offset {
                    return crate::timing::clock::Evidence {
                        utc: None,
                        offset: Some(offset),
                        zone: None,
                        source: crate::storage::domain::TimeSource::Observed,
                    };
                }
                clock.evidence(observation, confirmed_since)
            },
            archive_utc: clock.utc,
        };
        let run = Run {
            trigger: if wake.process {
                Trigger::ProcessAnomaly
            } else if wake.manual {
                Trigger::Requested
            } else {
                Trigger::Healthy
            },
            tracker_interrupted: interrupted || wake.clock,
            previous_boot: None,
            scope: &events::Scope::default(),
        };
        let cancelled = || {
            cancel.requested()
                || (confirmed_since.is_some()
                    && (source.watch.epoch() != watch_epoch
                        || self.notices.as_ref().map(Notices::clock_epoch) != clock_epoch))
        };
        self.alive.clear();
        let (result, live, error) = if self.boot.is_some() {
            match self
                .recovery
                .sync_resident(&options, &context, &run, cancelled)
            {
                Ok(checked) => {
                    self.alive = checked.live;
                    (checked.committed, self.alive.len(), None)
                }
                Err(failure) => (*failure.committed, 0, Some(sync_issue(failure.reason))),
            }
        } else {
            match pipeline::sync(&options, &context, cancelled) {
                Ok(result) => (result, 0, None),
                Err(failure) => (*failure.committed, 0, Some(sync_issue(failure.reason))),
            }
        };
        self.recovery.set_source_continuity(None);
        let mut coverage = coverage(&result);
        if coverage == Coverage::Unknown && error.is_some() {
            coverage = Coverage::Partial;
        }
        self.report.listening = true;
        self.report.attempted_utc = Some(clock.utc);
        self.report.coverage = coverage;
        self.report.live = live;
        self.report.error = error;
        self.report.more = result.more_batches
            && error.is_none()
            && result
                .sources
                .iter()
                .any(|source| source.lines != 0 && source.committed_offset.is_some());
        if let Some(version) = result.committed_version
            && self.report.committed.is_none_or(|v| v.version != version)
        {
            self.report.committed = Some(Commit {
                utc_micros: clock.utc,
                version,
            });
        }
        let still_watched = source.watch.epoch() == watch_epoch && watch_epoch.is_some();
        if still_watched && coverage == Coverage::Complete && error.is_none() && !self.report.more {
            self.complete = self.report.committed;
            if self.observed_since.is_none() {
                self.observed_since = Some(clock);
            }
            if let Some(source) = &mut self.source {
                source.epoch = watch_epoch.unwrap_or(0);
            }
        } else if !still_watched {
            self.recovery.reset_source_boundary();
            self.observed_since = None;
        }
        if let Err(issue) = self.update_counts(self.report.committed.map(|commit| commit.version)) {
            self.report.error = self.report.error.or(Some(issue));
        }
        self.report
    }

    fn publish(&mut self, action: Action, cancel: &Cancel) -> Result<(), Issue> {
        use crate::report::{Evidence, Request, publish};
        if let Action::Language(locale) = action {
            Store::open_write(&self.parent)
                .and_then(|mut w| w.language(locale))
                .map_err(store_issue)?;
        }
        let Some(publisher) = self.publisher.as_mut() else {
            return Ok(());
        };
        if cancel.requested() {
            return Err(Issue::Cancelled);
        }
        if let Action::View(pending) = action {
            match super::tray::open_report(&self.parent, pending) {
                Err(Issue::Publication) => {}
                result => return result,
            }
        }
        let clock = ClockSample::read().ok_or(Issue::Evidence)?;
        let refreshing = action == Action::Refresh;
        let sync = self
            .report
            .committed
            .filter(|_| refreshing)
            .map(|committed| Evidence {
                committed,
                complete: self.complete,
                coverage: self.report.coverage,
                alive: if self.report.error.is_none() {
                    self.alive.clone()
                } else {
                    Default::default()
                },
            });
        let request = Request {
            generated: clock.utc,
            cutoff: clock.utc,
            offset: clock.offset(),
            calendar: &self.calendar,
            sync: sync.as_ref(),
            unavailable: refreshing && self.report.coverage == Coverage::Unavailable,
            page_size: 256,
        };
        publisher
            .run(&self.parent, request, !refreshing, |step| {
                if step != publish::Step::Published && cancel.requested() {
                    Err(publish::Issue::Cancelled)
                } else {
                    Ok(())
                }
            })
            .map_err(|issue| match issue {
                publish::Issue::Data => Issue::ReportData,
                publish::Issue::Cancelled => Issue::Cancelled,
                _ => Issue::Publication,
            })?;
        if let Action::View(pending) = action {
            super::tray::open_report(&self.parent, pending)?;
        }
        Ok(())
    }

    fn reviewing(&self) -> bool {
        self.editor.as_ref().is_some_and(|s| s.reviewing())
    }
    fn browsing(&self) -> bool {
        self.editor.as_ref().is_some_and(|s| s.browsing())
    }
    fn open_page(
        &mut self,
        control: &super::Control,
        page: super::Destination,
    ) -> Result<(), Issue> {
        use super::Destination::*;
        let scope = match page {
            Overview => Launch::Browse,
            Records => Launch::Page("records"),
            Pending => Launch::Page("pending"),
            Diagnostics => Launch::Page("diagnostics"),
        };
        self.open_interactive(control, scope)
    }
    fn open_review(&mut self, control: &super::Control, automatic: bool) -> Result<(), Issue> {
        let scope = Store::open_write(&self.parent)
            .and_then(|mut w| w.guide_target(automatic))
            .map_err(store_issue)?;
        let fallback = if automatic {
            Launch::Browse
        } else {
            Launch::Page("history")
        };
        self.open_interactive(control, scope.map_or(fallback, Launch::Guide))
    }

    fn open_editor(&mut self, control: &super::Control) -> Result<(), Issue> {
        #[cfg(test)]
        let launch = {
            let target = self.launch.clone();
            move |url: &str| target.is_some_and(|tx| tx.send(url.to_owned()).is_ok())
        };
        #[cfg(not(test))]
        let launch = super::tray::open_uri;
        self.open_editor_with(control, launch)
    }

    fn serve_editor(&mut self, control: &super::Control) {
        let Some(server) = self.editor.take() else {
            return;
        };
        // One bounded turn per wake. Never hold the command queue lock during I/O.
        for _ in 0..8 {
            let Some(job) = server.next(Duration::ZERO) else {
                break;
            };
            let Some(clock) = ClockSample::read() else {
                server.stop();
                break;
            };
            if self
                .editor_clock
                .as_ref()
                .is_none_or(|last| !clock.follows(last) || last.offset() != clock.offset())
            {
                self.editor_epoch = self.editor_epoch.wrapping_add(1);
            }
            let epoch = self.editor_epoch.wrapping_add(control.state().clock_epoch);
            self.editor_clock = Some(clock.clone());
            let sync = self
                .report
                .committed
                .map(|committed| crate::report::Evidence {
                    committed,
                    complete: self.complete,
                    coverage: self.report.coverage,
                    alive: if self.report.error.is_none() {
                        self.alive.clone()
                    } else {
                        Default::default()
                    },
                });
            let mut publication = None;
            let request = |sync| crate::report::Request {
                generated: clock.utc,
                cutoff: clock.utc,
                offset: clock.offset(),
                calendar: &self.calendar,
                sync,
                unavailable: self.report.coverage == Coverage::Unavailable,
                page_size: 256,
            };
            let refresh_preferences = job.changes_preferences();
            let changed = server.process(job, &self.parent, request(sync.as_ref()), epoch, || {
                let saved = self
                    .publisher
                    .as_mut()
                    .is_some_and(|p| p.run(&self.parent, request(None), true, |_| Ok(())).is_ok());
                publication = Some(saved);
                saved
            });
            if refresh_preferences {
                let settings = self.preferences().ok();
                control.update(|s| s.snapshot.settings = settings);
            }
            if changed && self.update_counts(None).is_err() {
                self.report.pending = None;
            }
            if let Some(saved) = publication {
                control.update(|s| {
                    if changed {
                        s.snapshot.pending = self.report.pending;
                    }
                    s.snapshot.report_error = (!saved).then_some(Issue::Publication);
                });
            }
        }
        if server.active() {
            self.editor = Some(server);
        } else {
            control.state().revoke_editor = None;
        }
    }

    fn pause(&mut self) {
        self.editor_epoch = self.editor_epoch.wrapping_add(1);
        self.alive.clear();
        self.source = None;
        self.observed_since = None;
        self.notices = None;
        self.recovery.release();
        self.report.listening = false;
        self.report.live = 0;
    }

    fn retry_after(&mut self) -> Option<Duration> {
        Some(if self.source.is_some() {
            POLL
        } else {
            self.retry
        })
    }

    fn settings(&mut self, action: Action) -> (Option<Settings>, Result<(), Issue>) {
        let result = match action {
            Action::PreferTray(enabled) => settings::write_default_tray(&self.parent, enabled),
            Action::LaunchMode(value) => settings::write_mode(&self.parent, value),
            Action::LaunchAtLogin(_) if !cfg!(test) => Registry::product()
                .and_then(|registry| settings::update(&self.parent, &registry, action)),
            _ => Err(Issue::Access),
        };
        let current = self.preferences();
        (current.ok(), result.and(current.map(|_| ())))
    }
}

impl Wake {
    fn urgent_except_recheck(self) -> bool {
        self.files || self.initial || self.clock || self.process || self.manual || self.continuation
    }
}

fn coverage(result: &SyncResult) -> Coverage {
    match result.coverage {
        None => Coverage::Unknown,
        Some(SourceCoverage::Unavailable) => Coverage::Unavailable,
        Some(SourceCoverage::Partial | SourceCoverage::MoreBatches) => Coverage::Partial,
        Some(SourceCoverage::Complete) => Coverage::Complete,
    }
}

pub(crate) fn store_issue(issue: StoreIssue) -> Issue {
    match issue {
        StoreIssue::Busy | StoreIssue::CommitBusy => Issue::Busy,
        StoreIssue::Access | StoreIssue::ReadOnly => Issue::Access,
        StoreIssue::KeyUnavailable | StoreIssue::IncompleteInitialization => Issue::Key,
        StoreIssue::StorageFull => Issue::DiskFull,
        StoreIssue::Cancelled => Issue::Cancelled,
        StoreIssue::RecoveryRequired | StoreIssue::CommitUncertain => Issue::RecoveryRequired,
        StoreIssue::ClockUnavailable | StoreIssue::ReviewRequired => Issue::Evidence,
        _ => Issue::Storage,
    }
}

fn sync_issue(issue: SyncIssue) -> Issue {
    match issue {
        SyncIssue::Collection(_) => Issue::Source,
        SyncIssue::Store(issue) => store_issue(issue),
        SyncIssue::Plan(_) => Issue::Evidence,
    }
}

pub(crate) fn request_id() -> Result<u128, Issue> {
    let mut id = [0u8; 16];
    if unsafe { BCryptGenRandom(std::ptr::null_mut(), id.as_mut_ptr(), id.len() as u32, 2) } != 0 {
        return Err(Issue::Startup);
    }
    Ok(u128::from_le_bytes(id))
}

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptGenRandom(algorithm: *mut c_void, buffer: *mut u8, length: u32, flags: u32) -> i32;
}
