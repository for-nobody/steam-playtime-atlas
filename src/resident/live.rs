use crate::collection::log_events::{AppIdentity, Observation};
use crate::recovery::events::{self, BootAnchor, Purpose, Query, Scope, Target, Trigger, Window};
use crate::recovery::process::{Owner, ProcessSource, Windows};
use crate::recovery::rules::BootId;
use crate::storage::domain::{LocalClock, TimeSource};
use crate::timing::clock::windows::{CurrentZone, WindowsRules, current_zone};
use crate::timing::clock::{Evidence, RuleProvider, ZoneEvidence, civil_micros};

const SECOND: i64 = 1_000_000;

#[derive(Clone)]
pub(crate) struct ClockSample {
    pub(crate) utc: i64,
    ticks_micros: i64,
    zone: Option<CurrentZone>,
}

impl ClockSample {
    pub(crate) fn read() -> Option<Self> {
        Some(Self {
            utc: now()?,
            ticks_micros: i64::try_from(unsafe { GetTickCount64() })
                .ok()?
                .checked_mul(1000)?,
            zone: current_zone().ok(),
        })
    }

    pub(crate) fn follows(&self, earlier: &Self) -> bool {
        let ticks = self.ticks_micros - earlier.ticks_micros;
        let utc = self.utc - earlier.utc;
        self.zone.is_some()
            && self.zone == earlier.zone
            && ticks >= 0
            && utc >= 0
            && (utc - ticks).abs() <= SECOND
    }

    pub(crate) fn rules(&self) -> WindowsRules {
        WindowsRules {
            disable_daylight: self.zone.as_ref().is_some_and(|zone| zone.disable_daylight),
        }
    }

    pub(crate) fn offset(&self) -> Option<i16> {
        let year = crate::timing::clock::civil_clock(self.utc).ok()?.time.year;
        self.rules()
            .rules(&self.zone.as_ref()?.name, year)
            .ok()?
            .period(self.utc)
            .map(|p| p.0.minutes)
    }
    pub(crate) fn witnessed(&self, earlier: &Self) -> Vec<crate::timing::days::Period> {
        use crate::timing::{days::Period, snapshot::Span};
        if !self.follows(earlier) || self.utc - earlier.utc > 120 * SECOND {
            return vec![];
        }
        let Some(zone) = self.zone.as_ref() else {
            return vec![];
        };
        let Some(span) = Span::new(earlier.utc, self.utc).filter(|_| self.utc > earlier.utc) else {
            return vec![];
        };
        let Ok(time) = crate::timing::clock::civil_clock(self.utc) else {
            return vec![];
        };
        self.rules()
            .rules(&zone.name, time.time.year)
            .map(|rules| Period::from_rules(span, &zone.name, &rules))
            .unwrap_or_default()
    }

    pub(crate) fn evidence(&self, observation: &Observation, start: Option<i64>) -> Evidence<'_> {
        let Some(zone) = self.zone.as_ref() else {
            return Evidence {
                utc: None,
                offset: None,
                zone: None,
                source: TimeSource::Unknown,
            };
        };
        let confirmed = start.is_some_and(|start| {
            let local = LocalClock { time: observation.time, microsecond: 0 };
            self.rules().rules(&zone.name, observation.time.year).ok()
                .zip(civil_micros(local).ok())
                .and_then(|(rules, time)| rules.candidates(time).ok())
                .is_some_and(|candidates| {
                    matches!(candidates.as_slice(), [one] if start <= one.utc && one.utc <= self.utc)
                })
        });
        Evidence {
            utc: None,
            offset: None,
            zone: Some(ZoneEvidence {
                zone: &zone.name,
                confirmed,
            }),
            source: if confirmed {
                TimeSource::Observed
            } else {
                TimeSource::Estimated
            },
        }
    }

    pub(crate) fn boot(&self, cancelled: impl FnMut() -> bool) -> Option<BootAnchor> {
        let approximate = self.utc.checked_sub(self.ticks_micros)?;
        // Uptime bounds the read. Only the native boot event identifies a cycle.
        let window = Window::new(
            approximate - 120 * SECOND,
            (approximate + 120 * SECOND).min(self.utc + 1),
        )
        .ok()?;
        let unknown = BootId(0);
        events::collect(
            &events::windows::Windows,
            Trigger::BootBoundary,
            &Scope {
                following_boot: Some(Query {
                    purpose: Purpose::FollowingBoot,
                    window,
                    boot: unknown,
                }),
                ..Scope::default()
            },
            &Target {
                owner: Owner {
                    device: [0; 16],
                    session: [0; 16],
                    app: AppIdentity::Steam(1),
                    account: None,
                },
                boot: unknown,
                instances: &[],
            },
            self.utc,
            cancelled,
        )
        .boot
    }
}

pub(crate) fn now() -> Option<i64> {
    Windows.now().and_then(|time| time.utc()).ok()
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetTickCount64() -> u64;
}
