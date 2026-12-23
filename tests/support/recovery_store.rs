use crate::cases::{BOOT, d, initial, observed, utc};
use crate::collection::{app_names::NameInputs, dual_logs::ReadLimits, log_events::AppIdentity};
use crate::domain::{Completeness, Endpoint, Game, OriginalSession, SessionValues, TimeSource};
use crate::fixtures::{Fixture, Scenario};
use crate::recovery::planning::{Archived, Scene, idle, plan_late};
use crate::recovery::process::{Bound, FileTime, Owner};
use crate::recovery::rules::{ProcessIdentity, ProcessRead};
use crate::schema::Store;
use crate::schema::history::{RevisionChange, RevisionEdit};
use crate::schema::runtime::recovery::RecoveryCommit;
use crate::schema::runtime::writer::{
    CollectionBase, CollectionCandidate, CollectionChange, CollectionCommit,
};
use crate::schema::runtime::{OpenProcess, OpenSession, OpenState};
use std::{
    io,
    path::{Path, PathBuf},
};

pub const APP: AppIdentity = AppIdentity::Steam(81_000_101);
pub const OTHER: AppIdentity = AppIdentity::Steam(81_000_102);
pub const SESSION: [u8; 16] = [28; 16];
pub const CURRENT: &str = "Steam Root/logs/gameprocess_log.txt";
pub const STOP: &[u8] = b"[2032-01-02 22:08:00] AppID 81000101 no longer tracking PID 7101\r\n";

pub struct Case {
    pub store: Store,
    pub source: Fixture,
    pub vault: crate::vault::Fixture,
}

impl Case {
    pub fn new() -> io::Result<Self> {
        let mut source = Fixture::new(Scenario::F00Empty)?;
        source
            .sandbox
            .write("Steam Root/logs/gameprocess_log.previous.txt", b"")?;
        let vault = crate::vault::Fixture::new()?;
        let store = vault.initial();
        Ok(Self {
            store,
            source,
            vault,
        })
    }

    pub fn root(&self) -> PathBuf {
        self.source
            .sandbox
            .path("Steam Root")
            .expect("synthetic source root")
    }

    pub fn reopen(&mut self) {
        self.store = Store::open_write(&self.vault.parent()).expect("reopen encrypted fixture");
    }

    pub fn scan<'a>(&self, base: &'a CollectionBase) -> CollectionCandidate<'a> {
        scan_source(&self.root(), base)
    }

    pub fn bound(&self, n: u32) -> Bound {
        binding(self.store.state().unwrap().device_id, n)
    }

    pub fn seed_open(&mut self) -> [Bound; 2] {
        let bounds = [self.bound(1), self.bound(2)];
        let open = OpenSession {
            id: SESSION,
            app: APP,
            account: None,
            state: OpenState::Tracking,
            start: Some(d(20, 0)),
            end_candidate: None,
            last_reliable: None,
            processes: bounds
                .iter()
                .map(|bound| {
                    (
                        OpenProcess {
                            pid: bound.identity.pid,
                            instance: bound.identity.ordinal,
                        },
                        Some(bound.identity.created_utc),
                    )
                })
                .collect(),
        };
        self.store
            .test_runtime_write()
            .unwrap()
            .stage_open(&open)
            .unwrap()
            .commit()
            .unwrap();
        bounds
    }

    pub fn original(&mut self, id: [u8; 16], app: AppIdentity, value: SessionValues) {
        if self.store.game(app).unwrap().is_none() {
            self.store
                .insert_game(&Game {
                    app,
                    known_name: None,
                    alias: None,
                })
                .unwrap();
        }
        self.store
            .append_original(&OriginalSession {
                id,
                app,
                account: None,
                dedup_key: id.repeat(2).try_into().unwrap(),
                archived_utc_micros: utc(&d(22, 30)),
                values: value,
            })
            .unwrap();
    }

    pub fn corrected(&mut self, parallel: bool) {
        self.original(SESSION, APP, initial(Some(d(20, 0))));
        let mut corrected = initial(Some(d(20, 0)));
        corrected.end = Some(d(22, 10));
        corrected.end.as_mut().unwrap().source = TimeSource::UserConfirmed;
        corrected.completeness = Completeness::Complete;
        self.store
            .append_revision(RevisionEdit {
                request: [31; 16],
                session: SESSION,
                expected_revision: 0,
                change: RevisionChange::Replace(&corrected),
                reason: None,
            })
            .unwrap();
        if parallel {
            let mut overlap = initial(Some(d(22, 5)));
            overlap.end = Some(d(22, 15));
            overlap.completeness = Completeness::Complete;
            self.original([56; 16], OTHER, overlap);
        }
    }

    pub fn count(&mut self, table: &str) -> i64 {
        self.store
            .test_connection()
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
    }
}

pub fn scan_source<'a>(source: &Path, base: &'a CollectionBase) -> CollectionCandidate<'a> {
    base.scan(
        Some(source),
        ReadLimits::default(),
        &NameInputs::default(),
        || false,
    )
    .expect("scan synthetic sources")
}

pub fn binding(device: [u8; 16], n: u32) -> Bound {
    let point = utc(&d(20, 0));
    Bound {
        owner: Owner {
            device,
            session: SESSION,
            app: APP,
            account: None,
        },
        identity: ProcessIdentity {
            boot: BOOT,
            pid: 7100 + n,
            ordinal: u64::from(n),
            created_utc: point,
        },
        creation: FileTime(u64::try_from(116_444_736_000_000_000 + point * 10).unwrap()),
    }
}

pub fn scene<'a>(bounds: &'a [Bound], reads: &'a [ProcessRead], at: &Endpoint) -> Scene<'a> {
    Scene {
        owner: bounds[0].owner,
        boot: BOOT,
        checked_utc: utc(at),
        following_boot: None,
        bindings: bounds,
        reads,
        roster_known: true,
        primary: Some(bounds[0].identity),
        tracker_interrupted: false,
        incidents: &[],
        incident_gap: None,
        observed_stop: None,
    }
}

pub fn exits(bounds: &[Bound; 2]) -> [ProcessRead; 2] {
    [
        observed(bounds[0].identity, d(21, 50), true, 0),
        observed(bounds[1].identity, d(22, 1), true, 0),
    ]
}

pub fn recover<'a>(
    case: &Case,
    base: &'a CollectionBase,
    bounds: &[Bound; 2],
    request: u8,
) -> RecoveryCommit<'a> {
    recover_from(&case.root(), base, bounds, request)
}

pub fn recover_from<'a>(
    root: &Path,
    base: &'a CollectionBase,
    bounds: &[Bound; 2],
    request: u8,
) -> RecoveryCommit<'a> {
    let candidate = scan_source(root, base);
    let plan = idle(&candidate, &scene(bounds, &exits(bounds), &d(22, 2))).unwrap();
    RecoveryCommit::bind(
        base,
        [plan.into_update().unwrap()],
        [request; 16],
        utc(&d(22, 30)),
    )
    .unwrap()
}

pub fn late<'a>(case: &mut Case, base: &'a CollectionBase, request: u8) -> CollectionCommit<'a> {
    let root = case.root();
    late_from(&mut case.store, &root, base, request)
}

pub fn late_from<'a>(
    store: &mut Store,
    root: &Path,
    base: &'a CollectionBase,
    request: u8,
) -> CollectionCommit<'a> {
    let bound = binding(base.device(), 1);
    let (revision, before) = store.recovery_head(base, bound.owner).unwrap();
    let source = scan_source(root, base);
    let claim = source
        .observations()
        .next()
        .expect("one synthetic late Stop");
    let archived = Archived {
        owner: bound.owner,
        revision,
        values: &before,
    };
    let observed = observed(bound.identity, d(22, 8), true, 0);
    let plan = plan_late(
        base,
        claim.observation(),
        &d(22, 8),
        archived,
        bound,
        &observed,
    )
    .unwrap();
    let mut results = source.results();
    results
        .apply(&[claim], CollectionChange::Late(Box::new(plan)))
        .unwrap();
    source.bind([request; 16], results, Vec::new()).unwrap()
}
