use crate::collection::app_names::NameInputs;
use crate::collection::dual_logs::ReadLimits;
use crate::collection::log_events::LogRole;
use crate::domain::{Completeness, EndReason};
use crate::recovery::events::{
    self, BootAnchor, Provider, Purpose, Query as EventQuery, Scope, Target, Trigger, Window,
};
use crate::recovery::pipeline::{Checked, Recovery, Run};
use crate::recovery::process::{Owner, ProcessSource, Windows};
use crate::recovery::rules::BootId;
use crate::recovery_child::{Controlled, equivalent_micros, native_times};
use crate::sandbox::{SENTINEL, check_directory, packaged_temporary_parent, plain_metadata};
use crate::schema::Store;
use crate::timing::commit::digest;
use crate::timing::days::Calendar;
use crate::timing::pipeline::{self, Query, Statistics, SyncOptions};
use crate::timing::totals::Filters;
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const SECOND: i64 = 1_000_000;
const FIXED_OFFSET: i64 = 10 * 3600 * SECOND;
const HISTORICAL: &[u8] = b"[2000-02-03 20:00:00] AppID 81000102 adding PID 4309\r\n[2000-02-03 20:10:00] Remove 81000102 from running list\r\n";
const APP: u32 = 81_000_101;

fn issue(label: &'static str) -> io::Error {
    io::Error::other(label)
}

fn io_error(error: impl std::fmt::Debug) -> io::Error {
    io::Error::other(format!("M5H diagnostic {error:?}"))
}

fn now() -> i64 {
    Windows
        .now()
        .and_then(|time| time.utc())
        .expect("Windows clock")
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetTickCount64() -> u64;
}

fn current_boot(at: i64) -> io::Result<BootAnchor> {
    // The uptime selects a narrow query window. Only the decoded boot record establishes identity.
    let uptime = i64::try_from(unsafe { GetTickCount64() }).map_err(io_error)? * 1000;
    let early = at - uptime;
    let window = Window::new(early - 120 * SECOND, (early + 120 * SECOND).min(at + 1))
        .map_err(|_| issue("M5H invalid boot window"))?;
    let report = events::collect(
        &events::windows::Windows,
        Trigger::BootBoundary,
        &Scope {
            following_boot: Some(EventQuery {
                purpose: Purpose::FollowingBoot,
                window,
                boot: BootId(0),
            }),
            ..Scope::default()
        },
        &Target {
            owner: Owner {
                device: [0; 16],
                session: [0; 16],
                app: crate::collection::log_events::AppIdentity::Steam(APP),
                account: None,
            },
            boot: BootId(0),
            instances: &[],
        },
        at,
        || false,
    );
    report
        .boot
        .ok_or_else(|| issue("M5H BLOCKED native boot record unavailable or ambiguous"))
}

fn label(at: i64) -> String {
    let fields = crate::clock::civil_clock(at + FIXED_OFFSET).unwrap().time;
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        fields.year, fields.month, fields.day, fields.hour, fields.minute, fields.second
    )
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn append(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if !plain_metadata(path)?.is_file() {
        return Err(issue("M5H source is not a plain file"));
    }
    let mut file = OpenOptions::new().append(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

pub(crate) struct Lab {
    pub(crate) case: String,
    pub(crate) candidate: String,
    pub(crate) root: PathBuf,
    local: PathBuf,
    source: PathBuf,
    work: PathBuf,
    prior: PathBuf,
    current: PathBuf,
}
impl Lab {
    pub(crate) fn checked(root: PathBuf, case: String, candidate: String) -> io::Result<Self> {
        if !matches!(
            case.as_str(),
            "AppFault" | "WriterLoss" | "Restart" | "PowerLoss" | "SleepResume"
        ) || candidate.len() != 64
            || !candidate.bytes().all(|value| value.is_ascii_hexdigit())
            || root.parent() != Some(packaged_temporary_parent()?.as_path())
            || !root.ends_with(format!(
                "atlas-fixture-m5h-{}-{}",
                case.to_ascii_lowercase(),
                &candidate[..12]
            ))
        {
            return Err(issue("M5H invalid stage location"));
        }
        let profile = root.join("隔离 case");
        let local = profile.join("LocalAppData");
        let source = profile.join("Steam Root");
        let work = profile.join("work");
        let logs = source.join("logs");
        for path in [&root, &local, &work, &logs] {
            check_directory(path)?;
        }
        for path in [root.join("sentinel"), root.join("candidate.txt")] {
            if !plain_metadata(&path)?.is_file() {
                return Err(issue("M5H invalid candidate files"));
            }
        }
        if fs::read(root.join("sentinel"))? != SENTINEL
            || fs::read_to_string(root.join("candidate.txt"))? != format!("{case} {candidate}")
        {
            return Err(issue("M5H candidate or fixture marker mismatch"));
        }
        Ok(Self {
            case,
            candidate,
            root,
            local,
            source,
            work,
            prior: logs.join("gameprocess_log.previous.txt"),
            current: logs.join("gameprocess_log.txt"),
        })
    }

    fn power_case(&self) -> bool {
        matches!(self.case.as_str(), "Restart" | "PowerLoss")
    }
    fn existing(&self) -> io::Result<Store> {
        Store::open_write(&self.local)
            .map_err(|_| issue("M5H original encrypted store unavailable"))
    }
    fn options<'a>(&'a self, names: &'a NameInputs, request: u8) -> SyncOptions<'a> {
        SyncOptions {
            local_app_data: &self.local,
            source: Some(&self.source),
            names,
            limits: ReadLimits::default(),
            request: [request; 16],
            max_batches: NonZeroU16::new(12).unwrap(),
        }
    }
    fn stats(&self, at: i64) -> Statistics {
        pipeline::query(
            &self.local,
            None,
            &Query {
                cutoff_utc: at,
                filters: &Filters::default(),
                calendar: &Calendar::default(),
                live: &BTreeMap::new(),
                page_size: 16,
            },
        )
        .unwrap()
    }
    fn offsets(&self) -> io::Result<[u64; 2]> {
        let cursor = self.existing()?.restore_cursor().map_err(io_error)?;
        Ok([LogRole::Previous, LogRole::Current]
            .map(|role| cursor.cursor(role).map_or(0, |slot| slot.position.offset)))
    }
    fn source_key(&self) -> io::Result<[u8; 32]> {
        let mut sources = Vec::new();
        for path in [&self.prior, &self.current] {
            let entry = plain_metadata(path)?;
            if !entry.is_file() || entry.len() > 65_536 {
                return Err(issue("M5H invalid source size"));
            }
            let bytes = fs::read(path)?;
            sources.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
            sources.extend(bytes);
        }
        digest(b"guest fixture input", &[&sources]).map_err(io_error)
    }
    pub(crate) fn prepare(&self) -> io::Result<()> {
        let db = crate::lifecycle::data_directory(&self.local);
        if db.exists() {
            return Err(issue("M5H fixture already has a store"));
        }
        write_new(
            &self.prior,
            if self.power_case() { HISTORICAL } else { b"" },
        )?;
        write_new(&self.current, b"")?;
        drop(Store::initialize(&self.local).map_err(io_error)?);
        crate::timing_store::submit(&mut self.existing()?, &self.source, 61);
        let stats = self.stats(now());
        assert_eq!(stats.view.archived.len(), usize::from(self.power_case()));
        assert_eq!(
            stats.global.micros,
            if self.power_case() { 600 * SECOND } else { 0 }
        );
        println!(
            "M5H PREPARED case={} archived={} formal_s={}",
            self.case,
            stats.view.archived.len(),
            stats.global.micros / SECOND
        );
        Ok(())
    }
    fn sync(
        &self,
        recovery: &mut Recovery<Windows, impl Provider>,
        request: u8,
        run: &Run<'_>,
    ) -> Checked {
        let mut context = crate::timing_store::context();
        context.archive_utc = now();
        recovery
            .sync(
                &self.options(&NameInputs::default(), request),
                &context,
                run,
                || false,
            )
            .expect("isolated recovery synchronization")
    }

    fn ready(&self, boot: BootAnchor, at: i64) -> io::Result<Baseline> {
        let stats = self.stats(at);
        let [open] = stats.view.open.as_slice() else {
            return Err(issue("M5H READY requires one original open"));
        };
        let base = Baseline {
            boot,
            at,
            device: stats.view.device,
            session: open.row.id,
            offsets: self.offsets()?,
            source: self.source_key()?,
            version: stats.view.version,
        };
        assert_eq!(stats.view.archived.len(), usize::from(self.power_case()));
        assert_eq!(
            stats.global.micros,
            if self.power_case() { 600 * SECOND } else { 0 }
        );
        write_new(&self.root.join("ready.txt"), &base.bytes())?;
        println!(
            "M5H READY case={} candidate={} open={} archived={} formal_s={} process_live=1",
            self.case,
            self.candidate,
            stats.view.open.len(),
            stats.view.archived.len(),
            stats.global.micros / SECOND
        );
        Ok(base)
    }
    fn finish(&self, expected_device: [u8; 16], report: String) -> io::Result<()> {
        assert_eq!(self.stats(now()).view.device, expected_device);
        crate::schema::verification::verify_read_only(&self.local).map_err(io_error)?;
        let staging = self.root.join("verified.staging");
        write_new(&staging, report.as_bytes())?;
        fs::rename(staging, self.root.join("verified.txt"))?;
        println!("{report}");
        Ok(())
    }
}

struct Baseline {
    boot: BootAnchor,
    at: i64,
    device: [u8; 16],
    session: [u8; 16],
    offsets: [u64; 2],
    version: u64,
    source: [u8; 32],
}
impl Baseline {
    fn bytes(&self) -> [u8; 120] {
        let mut packet = [0; 120];
        packet[..8].copy_from_slice(b"ATLAS-M5");
        packet[8..16].copy_from_slice(&self.boot.id.0.to_be_bytes());
        packet[16..24].copy_from_slice(&self.boot.recorded_utc.to_be_bytes());
        packet[24..32].copy_from_slice(&self.at.to_be_bytes());
        packet[32..48].copy_from_slice(&self.device);
        packet[48..64].copy_from_slice(&self.session);
        packet[64..72].copy_from_slice(&self.offsets[0].to_be_bytes());
        packet[72..80].copy_from_slice(&self.offsets[1].to_be_bytes());
        packet[80..112].copy_from_slice(&self.source);
        packet[112..].copy_from_slice(&self.version.to_be_bytes());
        packet
    }
    fn load(path: &Path) -> io::Result<Self> {
        if !plain_metadata(path)?.is_file() {
            return Err(issue("M5H missing READY"));
        }
        let raw = fs::read(path)?;
        if raw.len() != 120 || &raw[..8] != b"ATLAS-M5" {
            return Err(issue("M5H invalid READY"));
        }
        let slice = |i| raw[i..i + 8].try_into().expect("validated READY");
        let mut source = [0; 32];
        source.copy_from_slice(&raw[80..112]);
        Ok(Self {
            boot: BootAnchor {
                id: BootId(u64::from_be_bytes(slice(8))),
                recorded_utc: i64::from_be_bytes(slice(16)),
            },
            at: i64::from_be_bytes(slice(24)),
            device: raw[32..48].try_into().unwrap(),
            session: raw[48..64].try_into().unwrap(),
            offsets: [u64::from_be_bytes(slice(64)), u64::from_be_bytes(slice(72))],
            source,
            version: u64::from_be_bytes(slice(112)),
        })
    }
}

struct Gate(std::cell::Cell<bool>);
impl Provider for &Gate {
    fn read(
        &self,
        query: EventQuery,
        deadline: Instant,
        cancel: &mut dyn FnMut() -> bool,
    ) -> events::Batch {
        if self.0.get() {
            events::windows::Windows.read(query, deadline, cancel)
        } else {
            events::Batch::default()
        }
    }
}

impl Lab {
    fn add_live(
        &self,
        driver: &mut Recovery<Windows, impl Provider>,
        writer: &mut Controlled,
        game: &Controlled,
        app: u32,
        request: u8,
        run: &Run<'_>,
    ) -> io::Result<i64> {
        let started = (now().div_euclid(SECOND) + 1) * SECOND;
        let end = Instant::now() + Duration::from_secs(8);
        while now() < started {
            if Instant::now() >= end {
                return Err(issue("M5H clock did not reach next log second"));
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        writer.command(&format!(
            "ADD [{}] AppID {app} adding PID {}",
            label(started),
            game.pid()
        ))?;
        writer.expect("WRITTEN")?;
        let live = self.sync(driver, request, run);
        let proof = equivalent_micros(native_times(game.handle())?.0);
        let open = self.existing()?.collection_base().map_err(io_error)?;
        let [value] = open.open() else {
            return Err(issue("M5H expected one open scene"));
        };
        if !live.live.contains_key(&value.id)
            || !value.processes.values().any(|birth| *birth == Some(proof))
        {
            return Err(issue("M5H expected a verified live child"));
        }
        Ok(started)
    }

    pub(crate) fn arm(&self) -> io::Result<()> {
        if self.root.join("ready.txt").exists() {
            return Err(issue("M5H already armed"));
        }
        let boot = current_boot(now())?;
        let events = Gate(std::cell::Cell::new(self.case != "AppFault"));
        let mut driver = Recovery::new(Windows, &events, boot.id, 8).map_err(io_error)?;
        let run = Run {
            trigger: Trigger::Healthy,
            tracker_interrupted: false,
            previous_boot: None,
            scope: &Scope::default(),
        };
        let mut writer = Controlled::ready_at(&self.work, &self.local, "writer")?;
        self.sync(&mut driver, 62, &run);
        let mut child = Controlled::ready_at(
            &self.work,
            &self.local,
            if self.case == "AppFault" {
                "fault"
            } else {
                "game"
            },
        )?;
        let started = self.add_live(&mut driver, &mut writer, &child, APP, 63, &run)?;
        if self.case == "SleepResume" {
            append(&self.current, b"SSGL: synthetic sleep ")?;
        }
        let base = self.ready(boot, now())?;

        if self.power_case() {
            let deadline = Instant::now() + Duration::from_secs(360);
            while Instant::now() < deadline {
                std::thread::sleep(Duration::from_secs(1));
            }
            write_new(&self.root.join("expired.txt"), b"Power step not observed")?;
            return Err(issue("M5H READY expired before the required power action"));
        }
        if self.case == "AppFault" {
            return self.fault_trial(&mut driver, &events, writer, child, base, started);
        }

        let interrupted = self.case == "WriterLoss";
        let run = Run {
            tracker_interrupted: interrupted,
            ..run
        };
        if interrupted {
            writer.command("EXIT 0")?;
            assert!(writer.wait()?.success());
        } else {
            let deadline = Instant::now() + Duration::from_secs(360);
            let wake = self.root.join("wake.txt");
            while !wake.exists() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(200));
            }
            if !plain_metadata(&wake).is_ok_and(|entry| entry.is_file())
                || fs::read_to_string(&wake)? != "native-wake-pair"
                || current_boot(now())?.id != boot.id
            {
                return Err(issue("M5H verified wake transition required"));
            }
            append(&self.current, b"continuation\r\n")?;
        }
        for request in 64..=65 {
            std::thread::sleep(Duration::from_millis(200));
            let held = self.sync(&mut driver, request, &run);
            assert!(held.live.contains_key(&base.session));
            assert_eq!(held.committed.new_originals, 0);
        }
        child.command("EXIT 0")?;
        assert!(child.wait()?.success());
        let exit = equivalent_micros(native_times(child.handle())?.1);
        if !interrupted {
            append(&self.current, format!("[{}] AppID {APP} no longer tracking PID {}\r\n[{}] Remove {APP} from running list\r\n", label(exit), child.pid(), label(exit)).as_bytes())?;
            writer.command("EXIT 0")?;
            assert!(writer.wait()?.success());
        }
        let closed = self.sync(&mut driver, 66, &run);
        assert_eq!(closed.committed.new_originals, 1);
        let result = self.stats(now());
        let [row] = result.view.archived.as_slice() else {
            return Err(issue("M5H expected one original"));
        };
        let end = row
            .row
            .values
            .end
            .as_ref()
            .and_then(|point| point.utc_micros)
            .ok_or_else(|| issue("M5H expected a reliable end"))?;
        assert_eq!(row.row.id, base.session);
        assert_eq!(
            end,
            if interrupted {
                exit
            } else {
                exit.div_euclid(SECOND) * SECOND
            }
        );
        assert_eq!(result.global.micros, end - started);
        if interrupted {
            assert_eq!(self.offsets()?, base.offsets);
            assert_eq!(self.source_key()?, base.source);
        }
        for request in 67..=68 {
            assert_eq!(
                self.sync(&mut driver, request, &run)
                    .committed
                    .new_originals,
                0
            );
        }
        driver.release();
        drop((writer, child));
        self.finish(base.device, format!(
            "M5H VERIFIED case={} native_exit_match=1 active_checks=2 open=0 archived=1 source_unchanged={} sleep_pair={} replays=2 formal_us={}",
            self.case, u8::from(interrupted), u8::from(!interrupted), result.global.micros))
    }

    fn fault_trial(
        &self,
        driver: &mut Recovery<Windows, &Gate>,
        events: &Gate,
        mut writer: Controlled,
        mut child: Controlled,
        base: Baseline,
        started: i64,
    ) -> io::Result<()> {
        std::thread::sleep(Duration::from_millis(1200));
        child.command("FAULT")?;
        assert!(!child.wait()?.success());
        let exit = equivalent_micros(native_times(child.handle())?.1);
        append(&self.current, format!("[{}] AppID {APP} no longer tracking PID {}\r\n[{}] Remove {APP} from running list\r\n", label(exit), child.pid(), label(exit)).as_bytes())?;
        let healthy = Run {
            trigger: Trigger::Healthy,
            tracker_interrupted: false,
            previous_boot: None,
            scope: &Scope::default(),
        };
        self.sync(driver, 64, &healthy);
        let v0 = self.stats(now());
        assert_eq!(v0.view.archived.len(), 1);
        assert_eq!(v0.global.micros, exit.div_euclid(SECOND) * SECOND - started);
        assert!(v0.view.archived[0].row.values.end_reason == EndReason::Unknown);

        events.0.set(true);
        let mut matched = 0;
        for request in 65..=74 {
            let scope = Scope {
                application: Some(EventQuery {
                    purpose: Purpose::Application,
                    window: Window::new(exit - SECOND, now() + 1).map_err(io_error)?,
                    boot: base.boot.id,
                }),
                ..Scope::default()
            };
            let res = self.sync(
                driver,
                request,
                &Run {
                    trigger: Trigger::Requested,
                    scope: &scope,
                    ..healthy
                },
            );
            matched += res.committed.suggestions;
            if matched == 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(800));
        }
        self.sync(driver, 75, &healthy);
        let mut normal = Controlled::ready_at(&self.work, &self.local, "game")?;
        let other = APP + 2;
        let before = self.add_live(driver, &mut writer, &normal, other, 76, &healthy)?;
        std::thread::sleep(Duration::from_millis(1200));
        normal.command("EXIT 7")?;
        assert_eq!(normal.wait()?.code(), Some(7));
        let ended = equivalent_micros(native_times(normal.handle())?.1);
        append(&self.current, format!("[{}] AppID {other} no longer tracking PID {}, exit code 7\r\n[{}] Remove {other} from running list\r\n", label(ended), normal.pid(), label(ended)).as_bytes())?;
        self.sync(driver, 77, &healthy);
        let stats = self.stats(now());
        assert_eq!(stats.view.archived.len(), 2);
        assert_eq!(
            stats.global.micros,
            v0.global.micros + ended.div_euclid(SECOND) * SECOND - before
        );
        assert!(
            stats
                .view
                .archived
                .iter()
                .all(|row| row.row.values.end_reason == EndReason::Unknown)
        );
        for request in 78..=79 {
            assert_eq!(
                self.sync(driver, request, &healthy).committed.new_originals,
                0
            );
        }
        writer.command("EXIT 0")?;
        assert!(writer.wait()?.success());
        driver.release();
        drop((writer, child, normal));
        let mut db = Store::open_read_only(&self.local).map_err(io_error)?;
        let proposals = db
            .suggestions_after(base.session, None, 4)
            .map_err(io_error)?
            .entries;
        assert_eq!(proposals.len(), matched);
        if matched == 0 {
            println!(
                "M5H BLOCKED case=AppFault native_exit_match=1 events1000_matched=0 nonzero_crash=0 archived=2 formal_us={}",
                stats.global.micros
            );
            return Err(issue(
                "M5H matching native Application Error record missing",
            ));
        }
        assert!(proposals[0].candidate.end_reason == EndReason::ProcessCrash);
        self.finish(base.device, format!("M5H VERIFIED case=AppFault events1000_matched={matched} late_pending=1 nonzero_crash=0 archived=2 replays=2 formal_us={}", stats.global.micros))
    }

    pub(crate) fn verify(&self) -> io::Result<()> {
        let base = Baseline::load(&self.root.join("ready.txt"))?;
        if self.root.join("expired.txt").exists() {
            return Err(issue("M5H READY expired"));
        }
        let reopened = self.existing()?;
        if reopened.state().map_err(io_error)?.device_id != base.device {
            return Err(issue("M5H store identity mismatch"));
        }
        drop(reopened);
        let report = self.root.join("verified.txt");
        if report.exists() {
            if !plain_metadata(&report)?.is_file() {
                return Err(issue("M5H invalid verification receipt"));
            }
            crate::schema::verification::verify_read_only(&self.local).map_err(io_error)?;
            let stats = self.stats(now());
            assert!(
                stats.view.open.is_empty()
                    && stats
                        .view
                        .archived
                        .iter()
                        .any(|row| row.row.id == base.session)
            );
            let report = fs::read_to_string(report)?;
            if !report.starts_with(&format!("M5H VERIFIED case={} ", self.case)) {
                return Err(issue("M5H invalid verification receipt"));
            }
            println!("{report}");
            return Ok(());
        }
        if !self.power_case() {
            return Err(issue("M5H arm must finish before verify"));
        }
        assert_eq!(self.source_key()?, base.source);
        assert_eq!(self.offsets()?, base.offsets);
        let at = now();
        let boot = current_boot(at)?;
        if boot.id == base.boot.id || boot.recorded_utc <= base.at {
            return Err(issue("M5H BLOCKED different native boot is required"));
        }
        let before = self.stats(at);
        if let [open] = before.view.open.as_slice() {
            assert_eq!(before.view.archived.len(), 1);
            assert_eq!(open.row.id, base.session);
            assert_eq!(before.view.version, base.version);
        } else {
            assert!(before.view.open.is_empty());
            assert_eq!(before.view.archived.len(), 2);
            assert_eq!(before.view.version, base.version + 1);
        }
        assert_eq!(before.global.micros, 600 * SECOND);
        let scope = Scope {
            application: None,
            prior_shutdown: Window::new(base.at, boot.recorded_utc - 2 * SECOND)
                .ok()
                .map(|window| EventQuery {
                    purpose: Purpose::PriorShutdown,
                    window,
                    boot: base.boot.id,
                }),
            following_boot: Some(EventQuery {
                purpose: Purpose::FollowingBoot,
                window: Window::new(boot.recorded_utc - SECOND, at + 1).map_err(io_error)?,
                boot: boot.id,
            }),
        };
        let provider = events::windows::Windows;
        let observed = events::collect(
            &provider,
            Trigger::BootBoundary,
            &scope,
            &Target {
                owner: Owner {
                    device: base.device,
                    session: base.session,
                    app: crate::collection::log_events::AppIdentity::Steam(APP),
                    account: None,
                },
                boot: base.boot.id,
                instances: &[],
            },
            at,
            || false,
        );
        use crate::recovery::rules::IncidentKind;
        let count = |kind| {
            observed
                .incidents
                .iter()
                .filter(|event| event.kind == kind)
                .count()
        };
        let (request, normal, unclean, unexpected) = (
            count(IncidentKind::ShutdownRequested),
            count(IncidentKind::ShutdownStarted),
            count(IncidentKind::UncleanBoot),
            count(IncidentKind::UnexpectedShutdown),
        );
        let run = Run {
            trigger: Trigger::BootBoundary,
            tracker_interrupted: false,
            previous_boot: Some(base.boot),
            scope: &scope,
        };
        let mut driver = Recovery::new(Windows, provider, boot.id, 8).map_err(io_error)?;
        self.sync(&mut driver, 69, &run);
        let after = self.stats(at);
        let closed = after
            .view
            .archived
            .iter()
            .find(|row| row.row.id == base.session)
            .ok_or_else(|| issue("M5H BLOCKED proof did not resolve old open"))?;
        assert!(
            closed.row.values.completeness == Completeness::MissingEnd
                && closed.row.values.end.is_none()
        );
        assert_eq!(after.global.micros, 600 * SECOND);
        assert_eq!(after.view.archived.len(), 2);
        assert_eq!(after.view.version, base.version + 1);
        assert_eq!(closed.row.revision, 0);
        for id in 70..=71 {
            assert_eq!(self.sync(&mut driver, id, &run).committed.new_originals, 0);
        }
        assert_eq!(self.offsets()?, base.offsets);
        assert_eq!(self.source_key()?, base.source);
        let established = if self.case == "Restart" {
            normal > 0
                && request > 0
                && unclean == 0
                && unexpected == 0
                && closed.row.values.end_reason == EndReason::SystemShutdown
        } else {
            (unclean > 0 || unexpected > 0)
                && closed.row.values.end_reason == EndReason::SystemInterrupted
        };
        let details = format!(
            "case={} crossed_boot=1 events1074={request} events13={normal} events41={unclean} events6008={unexpected} open=0 archived=2 missing_end=1 formal_s=600 replays=2",
            self.case
        );
        if !established {
            println!("M5H BLOCKED {details}");
            return Err(issue("M5H native power evidence missing or contradictory"));
        }
        self.finish(base.device, format!("M5H VERIFIED {details}"))
    }

    pub(crate) fn cleanup(&self) -> io::Result<()> {
        let receipt = self.root.join("verified.txt");
        if !plain_metadata(&receipt).is_ok_and(|entry| entry.is_file())
            || !fs::read_to_string(&receipt)?
                .starts_with(&format!("M5H VERIFIED case={} ", self.case))
        {
            return Err(issue("M5H verified receipt required"));
        }
        let base = Baseline::load(&self.root.join("ready.txt"))?;
        let opened = self.existing()?;
        assert_eq!(opened.state().map_err(io_error)?.device_id, base.device);
        drop(opened);
        let db = crate::lifecycle::data_directory(&self.local);
        let logs = self.source.join("logs");
        let profile = self.local.parent().expect("validated profile");
        let allowed_dirs = [&db, &logs, &self.work, &self.local, &self.source];
        let paths = [
            db.join("playtime.db"),
            db.join("playtime.key"),
            db.join("playtime.db-journal"),
            self.prior.clone(),
            self.current.clone(),
            self.root.join("sentinel"),
            self.root.join("candidate.txt"),
            self.root.join("armed.txt"),
            self.root.join("ready.txt"),
            self.root.join("wake.txt"),
            self.root.join("formal.txt"),
            receipt,
        ];
        for directory in allowed_dirs
            .into_iter()
            .map(PathBuf::as_path)
            .chain([profile, &self.root])
        {
            check_directory(directory)?;
            for entry in fs::read_dir(directory)? {
                let entry = entry?.path();
                if !(paths.contains(&entry) || allowed_dirs.contains(&&entry) || entry == profile) {
                    return Err(issue("M5H unknown file in cleanup"));
                }
                plain_metadata(&entry)?;
            }
        }
        for path in &paths {
            if path.exists() {
                let entry = plain_metadata(path)?;
                if !entry.is_file() || (path.ends_with("playtime.db-journal") && entry.len() != 0) {
                    return Err(issue("M5H unexpected cleanup file"));
                }
            }
        }
        for path in paths {
            if path.exists() {
                fs::remove_file(path)?;
            }
        }
        for directory in allowed_dirs
            .into_iter()
            .map(PathBuf::as_path)
            .chain([profile, &self.root])
        {
            fs::remove_dir(directory)?;
        }
        println!("M5H CLEANED case={} isolated=1", self.case);
        Ok(())
    }
}

#[cfg(test)]
mod automated {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static NEXT: AtomicU32 = AtomicU32::new(0);

    fn fixture(case: &str) -> io::Result<Lab> {
        let prefix = format!(
            "{:08X}{:04X}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let candidate = format!("{prefix:0<64}");
        let root = packaged_temporary_parent()?.join(format!(
            "atlas-fixture-m5h-{}-{prefix}",
            case.to_ascii_lowercase()
        ));
        let inner = root.join("隔离 case");
        for path in [
            root.clone(),
            inner.clone(),
            inner.join("work"),
            inner.join("LocalAppData"),
            inner.join("Steam Root"),
            inner.join("Steam Root/logs"),
        ] {
            fs::create_dir(path)?;
        }
        write_new(&root.join("sentinel"), SENTINEL)?;
        write_new(
            &root.join("candidate.txt"),
            format!("{case} {candidate}").as_bytes(),
        )?;
        Lab::checked(root, case.into(), candidate)
    }

    fn simulated_receipt(lab: &Lab) -> io::Result<()> {
        let state = lab.existing()?.state().map_err(io_error)?;
        let key = Baseline {
            boot: BootAnchor {
                id: BootId(1),
                recorded_utc: 1,
            },
            at: 1,
            device: state.device_id,
            session: [13; 16],
            offsets: lab.offsets()?,
            source: lab.source_key()?,
            version: state.data_version,
        };
        write_new(&lab.root.join("ready.txt"), &key.bytes())?;
        Ok(())
    }

    #[test]
    fn m5h_01_different_candidate_missing_ready_or_store_are_rejected() -> io::Result<()> {
        let lab = fixture("PowerLoss")?;
        assert!(Lab::checked(lab.root.clone(), lab.case.clone(), "A".repeat(64)).is_err());
        assert!(
            Lab::checked(
                lab.root.join("work"),
                lab.case.clone(),
                lab.candidate.clone()
            )
            .is_err()
        );
        lab.prepare()?;
        assert!(lab.verify().is_err());
        assert!(lab.cleanup().is_err());
        simulated_receipt(&lab)?;
        let db = crate::lifecycle::data_directory(&lab.local);
        let original = db.join("playtime.db");
        let owned_saved = db.join("restore-only-control.db");
        fs::rename(&original, &owned_saved)?;
        assert!(lab.verify().is_err());
        assert!(!original.exists());
        fs::rename(owned_saved, &original)?;
        write_new(
            &lab.root.join("verified.txt"),
            b"M5H VERIFIED case=PowerLoss simulated_cleanup=1",
        )?;
        lab.cleanup()?;
        assert!(!lab.root.exists());
        println!(
            "M5H-01 guarded_paths=2 missing_ready=1 missing_store=1 unverified_cleanup=1 substitute_stores=0"
        );
        Ok(())
    }

    #[test]
    fn m5h_cleanup_rejects_unexpected_file_and_preserves_it() -> io::Result<()> {
        let lab = fixture("WriterLoss")?;
        lab.prepare()?;
        simulated_receipt(&lab)?;
        write_new(
            &lab.root.join("verified.txt"),
            b"M5H VERIFIED case=WriterLoss simulated_cleanup=1",
        )?;
        let unknown = lab.work.join("control.txt");
        write_new(&unknown, b"XXGame custody control")?;
        assert!(lab.cleanup().is_err());
        assert_eq!(fs::read(&unknown)?, b"XXGame custody control");
        fs::remove_file(unknown)?;
        lab.cleanup()?;
        assert!(!lab.root.exists());
        Ok(())
    }
}
