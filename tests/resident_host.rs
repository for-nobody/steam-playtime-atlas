// Injected lifecycle only. Product report modes are tested in resident_product and cli.
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use steam_playtime_atlas::resident::{
    Action, Backend, Cancel, Commit, Control, Coverage, Issue, Notices, Phase, Reply, Report,
    Settings, Wake, Worker,
};

const LIMIT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Event {
    Initialize,
    Monitor,
    Sync(Wake),
    Setting(Action),
    Pause,
    Drop,
}

struct Harness {
    events: Sender<Event>,
    monitor: Sender<Notices>,
    reports: Receiver<Report>,
    fail_start: bool,
    fail_monitor: bool,
}

impl Backend for Harness {
    fn initialize(&mut self, _: &Cancel) -> Result<Option<Settings>, Issue> {
        self.events.send(Event::Initialize).unwrap();
        if self.fail_start {
            return Err(Issue::Startup);
        }
        Ok(Some(Settings::default()))
    }

    fn monitor(&mut self, notices: Notices, _: &Cancel) -> Result<bool, Issue> {
        self.monitor.send(notices).unwrap();
        self.events.send(Event::Monitor).unwrap();
        if self.fail_monitor {
            return Err(Issue::Source);
        }
        Ok(true)
    }

    fn sync(&mut self, wake: Wake, cancel: &Cancel) -> Report {
        self.events.send(Event::Sync(wake)).unwrap();
        let deadline = Instant::now() + LIMIT;
        loop {
            if let Ok(report) = self.reports.recv_timeout(Duration::from_millis(5)) {
                return report;
            }
            if cancel.requested() {
                return Report {
                    error: Some(Issue::Cancelled),
                    ..report(None, Coverage::Unknown)
                };
            }
            assert!(Instant::now() < deadline, "driver did not release sync");
        }
    }

    fn pause(&mut self) {
        self.events.send(Event::Pause).unwrap();
    }

    fn settings(&mut self, action: Action) -> (Option<Settings>, Result<(), Issue>) {
        self.events.send(Event::Setting(action)).unwrap();
        (
            Some(Settings {
                prefer_tray: true,
                ..Settings::default()
            }),
            Ok(()),
        )
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = self.events.send(Event::Drop);
    }
}

struct Driver {
    control: Control,
    events: Receiver<Event>,
    changed: Receiver<()>,
    monitor: Receiver<Notices>,
    reports: Sender<Report>,
}

impl Driver {
    fn new() -> (Self, Harness) {
        let (changed_tx, changed) = channel();
        let control = Control::new(move || {
            let _ = changed_tx.send(());
        });
        let (event_tx, events) = channel();
        let (monitor_tx, monitor) = channel();
        let (reports, report_rx) = channel();
        (
            Self {
                control,
                events,
                changed,
                monitor,
                reports,
            },
            Harness {
                events: event_tx,
                monitor: monitor_tx,
                reports: report_rx,
                fail_start: false,
                fail_monitor: false,
            },
        )
    }

    fn start(&self, backend: Harness) -> Worker {
        Worker::spawn(self.control.clone(), backend).unwrap()
    }

    fn event(&self, expected: Event) {
        assert_eq!(self.events.recv_timeout(LIMIT).unwrap(), expected);
    }

    fn ready(&self) -> Notices {
        self.event(Event::Initialize);
        self.event(Event::Monitor);
        self.event(Event::Sync(Wake {
            initial: true,
            ..Wake::default()
        }));
        self.monitor.recv_timeout(LIMIT).unwrap()
    }

    fn send(&self, next: Report) {
        self.reports.send(next).unwrap();
        self.wait(|| !self.control.snapshot().busy);
    }

    fn wait(&self, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + LIMIT;
        while !done() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(!remaining.is_zero(), "worker state did not settle");
            let _ = self
                .changed
                .recv_timeout(remaining.min(Duration::from_millis(20)));
        }
    }

    fn stop(&self, worker: Worker) {
        assert_eq!(self.control.submit(90, Action::Exit), Reply::Accepted);
        self.wait(|| self.control.snapshot().phase == Phase::Stopped);
        assert_eq!(worker.join(), Ok(()));
        assert_eq!(self.control.reply(90, Action::Exit), Some(Reply::Completed));
    }
}

fn report(version: Option<i64>, coverage: Coverage) -> Report {
    Report {
        listening: coverage != Coverage::Unavailable,
        coverage,
        committed: version.map(|version| Commit {
            version,
            utc_micros: 10 + version,
        }),
        attempted_utc: Some(20),
        pending: None,
        live: 0,
        more: false,
        error: None,
    }
}

#[test]
fn m6a_01_ready_and_committed_are_distinct() {
    let (driver, mut backend) = Driver::new();
    backend.fail_monitor = true;
    assert_eq!(driver.control.snapshot().phase, Phase::Starting);
    let worker = driver.start(backend);
    driver.ready();
    let snapshot = driver.control.snapshot();
    assert_eq!(snapshot.phase, Phase::Ready);
    assert!(snapshot.busy);
    assert!(!snapshot.listening);
    assert_eq!(snapshot.committed, None);
    driver.send(report(None, Coverage::Unavailable));
    assert_eq!(driver.control.snapshot().coverage, Coverage::Unavailable);
    assert_eq!(driver.control.snapshot().last_complete, None);
    assert_eq!(driver.control.submit(1, Action::Sync), Reply::Accepted);
    driver.event(Event::Sync(Wake {
        manual: true,
        ..Wake::default()
    }));
    driver.send(report(Some(1), Coverage::Complete));
    assert_eq!(driver.control.snapshot().last_complete.unwrap().version, 1);
    driver.stop(worker);
}

#[test]
fn m6a_02_stop_cancels_a_busy_worker() {
    let (driver, backend) = Driver::new();
    let worker = driver.start(backend);
    driver.ready();
    assert!(driver.control.snapshot().busy);
    driver.stop(worker);
    driver.event(Event::Pause);
    driver.event(Event::Drop);
    assert!(driver.events.try_recv().is_err());
}

#[test]
fn m6a_03_queue_and_receipts_are_bounded_and_work_is_serial() {
    let (driver, backend) = Driver::new();
    let worker = driver.start(backend);
    let notices = driver.ready();
    assert_eq!(driver.control.submit(1, Action::Sync), Reply::Accepted);
    assert_eq!(driver.control.submit(1, Action::Sync), Reply::Accepted);
    assert_eq!(driver.control.submit(1, Action::Pause), Reply::Conflict);
    assert_eq!(
        driver.control.submit(2, Action::PreferTray(true)),
        Reply::Accepted
    );
    assert_eq!(driver.control.submit(3, Action::Sync), Reply::Accepted);
    for _ in 0..1000 {
        assert!(notices.post(Wake {
            files: true,
            ..Wake::default()
        }));
    }
    assert!(driver.events.try_recv().is_err());
    driver
        .reports
        .send(report(Some(1), Coverage::Complete))
        .unwrap();
    driver.event(Event::Sync(Wake {
        manual: true,
        ..Wake::default()
    }));
    driver
        .reports
        .send(report(Some(2), Coverage::Complete))
        .unwrap();
    driver.event(Event::Setting(Action::PreferTray(true)));
    driver.event(Event::Sync(Wake {
        manual: true,
        ..Wake::default()
    }));
    driver
        .reports
        .send(report(Some(3), Coverage::Complete))
        .unwrap();
    driver.event(Event::Sync(Wake {
        files: true,
        ..Wake::default()
    }));
    for number in 10..26 {
        assert_eq!(driver.control.submit(number, Action::Sync), Reply::Accepted);
    }
    assert_eq!(driver.control.submit(26, Action::Sync), Reply::Busy);
    assert_eq!(
        driver.control.reply(1, Action::Sync),
        Some(Reply::Completed)
    );
    assert!(driver.control.snapshot().settings.unwrap().prefer_tray);
    driver.stop(worker);
    assert_eq!(
        driver.control.reply(25, Action::Sync),
        Some(Reply::Stopping)
    );
}

#[test]
fn m6a_04_old_observations_do_not_replace_newer_state() {
    let (driver, backend) = Driver::new();
    let worker = driver.start(backend);
    let before = driver.ready();
    driver.send(report(Some(3), Coverage::Complete));
    driver.control.submit(1, Action::Sync);
    driver.event(Event::Sync(Wake {
        manual: true,
        ..Wake::default()
    }));
    driver.send(report(Some(2), Coverage::Unavailable));
    assert_eq!(driver.control.snapshot().coverage, Coverage::Complete);
    assert_eq!(driver.control.snapshot().committed.unwrap().version, 3);
    driver.control.submit(2, Action::Pause);
    driver.wait(|| driver.control.snapshot().phase == Phase::Paused);
    assert!(!before.post(Wake {
        files: true,
        ..Wake::default()
    }));
    driver.stop(worker);
    assert!(!before.post(Wake {
        process: true,
        ..Wake::default()
    }));
}

#[test]
fn m6a_05_failed_or_preempted_start_releases_owned_resources() {
    let (driver, mut backend) = Driver::new();
    backend.fail_start = true;
    let worker = driver.start(backend);
    driver.wait(|| driver.control.snapshot().phase == Phase::Stopped);
    driver.event(Event::Initialize);
    driver.event(Event::Pause);
    driver.event(Event::Drop);
    assert_eq!(worker.join(), Err(Issue::Startup));

    let (driver, backend) = Driver::new();
    driver.control.submit(1, Action::Exit);
    let worker = driver.start(backend);
    driver.wait(|| driver.control.snapshot().phase == Phase::Stopped);
    driver.event(Event::Pause);
    driver.event(Event::Drop);
    assert_eq!(worker.join(), Ok(()));
}

#[test]
fn m6a_06_pause_resume_and_exit_are_idempotent() {
    let (driver, backend) = Driver::new();
    let worker = driver.start(backend);
    driver.ready();
    assert_eq!(driver.control.submit(1, Action::Pause), Reply::Accepted);
    driver.event(Event::Pause);
    driver.wait(|| driver.control.reply(1, Action::Pause) == Some(Reply::Completed));
    assert_eq!(driver.control.submit(2, Action::Pause), Reply::Unchanged);
    assert_eq!(driver.control.submit(3, Action::Sync), Reply::Paused);
    assert_eq!(driver.control.submit(4, Action::Resume), Reply::Accepted);
    driver.event(Event::Monitor);
    driver.event(Event::Sync(Wake {
        initial: true,
        ..Wake::default()
    }));
    assert_eq!(driver.control.submit(5, Action::Resume), Reply::Unchanged);
    driver.stop(worker);
    assert_eq!(driver.control.submit(90, Action::Exit), Reply::Completed);
    assert_eq!(driver.control.submit(6, Action::Sync), Reply::Stopping);
}

#[test]
fn m6a_07_existing_mode_dispatch_keeps_the_short_lifecycle_contract() {
    use steam_playtime_atlas::lifecycle::launch;
    for (arguments, code) in [
        (&["--version"][..], 0),
        (&["--unknown"][..], 2),
        (&[][..], 3),
        (&["--once"][..], 3),
        (&["--tray"][..], 3),
        (&["--report"][..], 3),
        (&["--dashboard"][..], 3),
    ] {
        assert_eq!(
            launch(arguments.iter().map(|arg| (*arg).into()), false, None).exit_code,
            code
        );
    }
}
