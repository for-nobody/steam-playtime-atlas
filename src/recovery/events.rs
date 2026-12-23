use super::process::{Bound, FileTime, Owner};
use super::rules::{Association, BootId, Incident, IncidentKind};
use crate::timing::clock::utc_in_range;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

pub(crate) mod windows;

pub(crate) const MAX_RECORDS: usize = 128;
pub(crate) const MAX_WAIT: Duration = Duration::from_secs(3);
const MAX_WINDOW_MICROS: i64 = 72 * 60 * 60 * 1_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Issue {
    AccessDenied,
    MissingChannel,
    Timeout,
    Cancelled,
    Limited,
    Stale,
    Malformed,
    InvalidWindow,
    Failed,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Channel {
    Application,
    System,
}

impl Channel {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Application => "Application",
            Self::System => "System",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Purpose {
    Application,
    PriorShutdown,
    FollowingBoot,
}

impl Purpose {
    pub(crate) fn channel(self) -> Channel {
        match self {
            Self::Application => Channel::Application,
            Self::PriorShutdown | Self::FollowingBoot => Channel::System,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Window {
    pub(crate) start: i64,
    pub(crate) end: i64,
}

impl Window {
    pub(crate) fn new(start: i64, end: i64) -> Result<Self, Issue> {
        if !utc_in_range(start)
            || !utc_in_range(end)
            || end <= start
            || end - start > MAX_WINDOW_MICROS
        {
            return Err(Issue::InvalidWindow);
        }
        Ok(Self { start, end })
    }

    pub(crate) fn contains(self, at: i64) -> bool {
        (self.start..self.end).contains(&at)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Query {
    pub(crate) purpose: Purpose,
    pub(crate) window: Window,
    pub(crate) boot: BootId,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Kind {
    ApplicationError,
    ErrorReport,
    Boot,
    UncleanBoot,
    UnexpectedShutdown,
    ShutdownRequested,
    ShutdownStarted,
}

pub(crate) struct EventType(pub(crate) &'static str, pub(crate) u16, pub(crate) Kind);

pub(crate) fn event_types(purpose: Purpose) -> &'static [EventType] {
    match purpose {
        Purpose::Application => &[
            EventType("Application Error", 1000, Kind::ApplicationError),
            EventType("Windows Error Reporting", 1001, Kind::ErrorReport),
        ],
        Purpose::PriorShutdown => &[
            EventType("User32", 1074, Kind::ShutdownRequested),
            EventType(
                "Microsoft-Windows-Kernel-General",
                13,
                Kind::ShutdownStarted,
            ),
        ],
        Purpose::FollowingBoot => &[
            EventType("Microsoft-Windows-Kernel-General", 12, Kind::Boot),
            EventType("Microsoft-Windows-Kernel-Power", 41, Kind::UncleanBoot),
            EventType("EventLog", 6008, Kind::UnexpectedShutdown),
        ],
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Event {
    pub(crate) number: u64,
    pub(crate) kind: Kind,
    pub(crate) recorded: FileTime,
    pub(crate) faulted: Option<(u32, FileTime)>,
    /// Available only when the provider supplies a separately verifiable instant.
    pub(crate) occurred_utc: Option<i64>,
}

#[derive(Clone, Copy)]
pub(crate) enum Scalar<'a> {
    Null,
    Number(u64),
    Text(&'a str),
}

impl Scalar<'_> {
    fn unsigned(self) -> Result<Option<u64>, Issue> {
        match self {
            Self::Null => Ok(None),
            Self::Number(value) => Ok(Some(value)),
            Self::Text(value) => {
                let (digits, radix) = value
                    .strip_prefix("0x")
                    .or_else(|| value.strip_prefix("0X"))
                    .map_or((value, 10), |digits| (digits, 16));
                if digits.is_empty()
                    || digits.len() > if radix == 16 { 16 } else { 20 }
                    || !digits.bytes().all(|byte| {
                        if radix == 16 {
                            byte.is_ascii_hexdigit()
                        } else {
                            byte.is_ascii_digit()
                        }
                    })
                {
                    return Err(Issue::Malformed);
                }
                u64::from_str_radix(digits, radix)
                    .map(Some)
                    .map_err(|_| Issue::Malformed)
            }
        }
    }
}

pub(crate) struct Metadata<'a> {
    pub(crate) provider: &'a str,
    pub(crate) channel: &'a str,
    pub(crate) id: u16,
    pub(crate) version: u8,
    pub(crate) number: u64,
    pub(crate) recorded: FileTime,
}

pub(crate) fn decode(
    query: Query,
    metadata: Metadata<'_>,
    pid: Scalar<'_>,
    creation: Scalar<'_>,
) -> Result<Option<Event>, Issue> {
    if metadata.channel != query.purpose.channel().name() {
        return Ok(None);
    }
    let Some(EventType(_, _, kind)) = event_types(query.purpose)
        .iter()
        .find(|item| item.0.eq_ignore_ascii_case(metadata.provider) && item.1 == metadata.id)
    else {
        return Ok(None);
    };
    let recorded = metadata.recorded.utc().map_err(|_| Issue::Malformed)?;
    if !query.window.contains(recorded) {
        return Ok(None);
    }
    if metadata.number == 0 {
        return Err(Issue::Malformed);
    }
    let faulted = if *kind == Kind::ApplicationError && metadata.version == 0 {
        let pid = pid
            .unsigned()?
            .map(u32::try_from)
            .transpose()
            .map_err(|_| Issue::Malformed)?;
        let creation = creation.unsigned()?.map(FileTime);
        pid.filter(|&pid| pid != 0)
            .zip(creation.filter(|time| time.utc().is_ok_and(|at| at <= recorded)))
    } else {
        None
    };
    Ok(Some(Event {
        number: metadata.number,
        kind: *kind,
        recorded: metadata.recorded,
        // System record time is never substituted for the incident's occurrence.
        occurred_utc: None,
        faulted,
    }))
}

#[derive(Default)]
pub(crate) struct Batch {
    pub(crate) records: Vec<Event>,
    pub(crate) issue: Option<Issue>,
    pub(crate) malformed: usize,
}

pub(crate) trait Provider {
    fn read(&self, query: Query, deadline: Instant, cancelled: &mut dyn FnMut() -> bool) -> Batch;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Trigger {
    Healthy,
    Incomplete,
    ProcessAnomaly,
    BootBoundary,
    Requested,
}

#[derive(Default)]
pub(crate) struct Scope {
    pub(crate) application: Option<Query>,
    pub(crate) prior_shutdown: Option<Query>,
    pub(crate) following_boot: Option<Query>,
}

pub(crate) struct Target<'a> {
    pub(crate) owner: Owner,
    pub(crate) boot: BootId,
    pub(crate) instances: &'a [Bound],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct BootAnchor {
    pub(crate) id: BootId,
    pub(crate) recorded_utc: i64,
}

#[derive(Default)]
pub(crate) struct Evidence {
    pub(crate) incidents: Vec<Incident>,
    pub(crate) boot: Option<BootAnchor>,
    pub(crate) issues: Vec<(Purpose, Issue)>,
    pub(crate) queries: usize,
    pub(crate) malformed: usize,
}

pub(crate) fn collect(
    provider: &impl Provider,
    trigger: Trigger,
    scope: &Scope,
    target: &Target<'_>,
    read_utc: i64,
    mut cancelled: impl FnMut() -> bool,
) -> Evidence {
    let deadline = Instant::now() + MAX_WAIT;
    let mut result = Evidence::default();
    if trigger == Trigger::Healthy {
        return result;
    }
    let mut seen = BTreeSet::new();
    if let (Some(old), Some(new)) = (scope.prior_shutdown, scope.following_boot)
        && old.window.end > new.window.start
    {
        result
            .issues
            .push((Purpose::FollowingBoot, Issue::InvalidWindow));
        return result;
    }
    for (query, purpose, permitted) in [
        (
            scope.application,
            Purpose::Application,
            !matches!(trigger, Trigger::Healthy | Trigger::BootBoundary),
        ),
        (
            scope.prior_shutdown,
            Purpose::PriorShutdown,
            !matches!(trigger, Trigger::Healthy | Trigger::ProcessAnomaly),
        ),
        (
            scope.following_boot,
            Purpose::FollowingBoot,
            !matches!(trigger, Trigger::Healthy | Trigger::ProcessAnomaly),
        ),
    ] {
        let Some(query) = query.filter(|_| permitted) else {
            continue;
        };
        if query.purpose != purpose || Window::new(query.window.start, query.window.end).is_err() {
            result.issues.push((purpose, Issue::InvalidWindow));
            continue;
        }
        if cancelled() {
            result.issues.push((purpose, Issue::Cancelled));
            break;
        }
        result.queries += 1;
        let mut batch = provider.read(query, deadline, &mut cancelled);
        if let Some(issue) = batch.issue {
            result.issues.push((purpose, issue));
        }
        result.malformed += batch.malformed;
        let mut records = BTreeMap::new();
        let mut conflicts = BTreeSet::new();
        batch.records.retain(|event| {
            if let Some(old) = records.insert(event.number, *event) {
                if old != *event {
                    conflicts.insert(event.number);
                }
                false
            } else {
                true
            }
        });
        if !conflicts.is_empty() {
            batch
                .records
                .retain(|event| !conflicts.contains(&event.number));
            result.issues.push((purpose, Issue::Stale));
        }
        let mut boot_records = batch.records.iter().filter_map(|event| {
            let recorded_utc = event.recorded.utc().ok()?;
            (event.kind == Kind::Boot
                && query.window.contains(recorded_utc)
                && recorded_utc <= read_utc)
                .then_some(BootAnchor {
                    id: BootId(event.number),
                    recorded_utc,
                })
        });
        let boot = if batch.issue.is_none() && batch.malformed == 0 && conflicts.is_empty() {
            boot_records
                .next()
                .filter(|first| boot_records.all(|other| *first == other))
        } else {
            None
        };
        if purpose == Purpose::FollowingBoot {
            result.boot = boot;
        }
        for event in batch.records {
            let Ok(recorded_utc) = event.recorded.utc() else {
                result.malformed += 1;
                continue;
            };
            if !query.window.contains(recorded_utc) || recorded_utc > read_utc {
                continue;
            }
            if !seen.insert((purpose.channel(), event.number)) {
                continue;
            }
            if let Some(incident) = associate(event, query, boot, target, recorded_utc, read_utc) {
                result.incidents.push(incident);
            }
        }
    }
    result
}

fn associate(
    event: Event,
    query: Query,
    boot: Option<BootAnchor>,
    target: &Target<'_>,
    recorded_utc: i64,
    read_utc: i64,
) -> Option<Incident> {
    let kind = match event.kind {
        Kind::ApplicationError => IncidentKind::ApplicationError,
        Kind::ErrorReport => IncidentKind::ErrorReport,
        Kind::Boot => return None,
        Kind::UncleanBoot => IncidentKind::UncleanBoot,
        Kind::UnexpectedShutdown => IncidentKind::UnexpectedShutdown,
        Kind::ShutdownRequested => IncidentKind::ShutdownRequested,
        Kind::ShutdownStarted => IncidentKind::ShutdownStarted,
    };
    let mut recorded_boot = query.boot;
    let association = match query.purpose {
        Purpose::Application if target.boot == query.boot => {
            let mut matches = target.instances.iter().filter(|bound| {
                bound.owner == target.owner
                    && bound.identity.boot == query.boot
                    && Some((bound.identity.pid, bound.creation)) == event.faulted
                    && bound.identity.created_utc <= recorded_utc
            });
            match (matches.next(), matches.next()) {
                (Some(bound), None) => Association::Process(bound.identity),
                _ => Association::Unrelated,
            }
        }
        Purpose::PriorShutdown if target.boot == query.boot => Association::Boot(target.boot),
        Purpose::FollowingBoot => {
            if let Some(boot) = boot.filter(|boot| {
                boot.id != target.boot
                    && boot.recorded_utc <= recorded_utc
                    && (query.boot == BootId(0) || query.boot == boot.id)
            }) {
                recorded_boot = boot.id;
                Association::Boot(target.boot)
            } else {
                Association::Unrelated
            }
        }
        _ => Association::Unrelated,
    };
    Some(Incident {
        kind,
        association,
        occurred_utc: event
            .occurred_utc
            .filter(|&at| utc_in_range(at) && at <= recorded_utc),
        recorded_utc,
        read_utc,
        recorded_boot,
    })
}
