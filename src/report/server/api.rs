use super::*;
mod permission;
mod preferences;
use crate::{
    collection::log_events::{AppIdentity, LocalTimestamp},
    report::{
        Request,
        edit::{
            self, Action, Impact, Intent, Invalid, View, Wall,
            commit::{Outcome, Ticket},
        },
        render,
    },
    storage::{
        domain::{LocalClock, SessionValues},
        schema::{
            Store, StoreIssue,
            history::{Decision, SessionId},
        },
    },
    timing::clock::windows::WindowsRules,
};
use permission::{Begin, Scope};
use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, VecDeque},
    path::Path,
};

pub(super) fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, Fault> {
    if body.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err(INVALID);
    }
    serde_json::from_slice(body).map_err(|_| INVALID)
}
pub(super) fn empty(body: &[u8]) -> Result<(), Fault> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Empty {}
    parse::<Empty>(body).map(|_| ())
}
fn supplied<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Point {
    time: [u16; 6],
    #[serde(default, deserialize_with = "supplied")]
    offset: Option<i16>,
}
impl Point {
    fn wall(self) -> Result<Wall, Fault> {
        let [year, month, day, hour, minute, second] = self.time;
        let small = |n| u8::try_from(n).map_err(|_| INVALID);
        let time = LocalTimestamp {
            year,
            month: small(month)?,
            day: small(day)?,
            hour: small(hour)?,
            minute: small(minute)?,
            second: small(second)?,
        };
        if !time.is_valid() || self.offset.is_some_and(|o| !(-1439..=1439).contains(&o)) {
            return Err(INVALID);
        }
        Ok(Wall {
            local: LocalClock {
                time,
                microsecond: 0,
            },
            minutes: self.offset,
        })
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    action: String,
    target: String,
    parent: String,
    #[serde(default, deserialize_with = "supplied")]
    start: Option<Point>,
    #[serde(default, deserialize_with = "supplied")]
    end: Option<Point>,
    #[serde(default, deserialize_with = "supplied")]
    reason: Option<String>,
    #[serde(default, deserialize_with = "supplied")]
    alias: Option<String>,
}
pub(super) struct Draft {
    action: String,
    target: String,
    parent: i64,
    op: Op,
    reason: Option<String>,
}
enum Op {
    Session(Action),
    Policy(bool),
    Alias(Option<String>),
    Offer(Decision),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pair {
    preview: String,
    request: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Refresh {
    #[serde(default, deserialize_with = "supplied")]
    renew: Option<bool>,
    #[serde(default, deserialize_with = "supplied")]
    check: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SelectionChunk {
    seq: usize,
    total: usize,
    items: Vec<(String, String, u8)>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReviewDraft {
    action: String,
    #[serde(default, deserialize_with = "supplied")]
    group: Option<usize>,
    #[serde(default, deserialize_with = "supplied")]
    reason: Option<String>,
}
#[derive(Default)]
struct Pending {
    expires: u64,
    total: usize,
    members: std::collections::BTreeMap<SessionId, (i64, u8)>,
}
pub(super) enum Command {
    Begin(Begin),
    Cancel,
    Activity,
    Guide(u8),
    Resume,
    Language(u8),
    Wallpaper(wallpaper::Request),
    Preferences(preferences::Change),
    Select(SelectionChunk),
    Review(ReviewDraft),
    Check,
    Snapshot(bool),
    Preview(Draft),
    Commit(Pair),
    Result(Pair),
    Rebuild,
}
fn handle(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
pub(super) fn decode(path: &str, body: &[u8]) -> Result<Command, Fault> {
    Ok(match path {
        "/begin" => Command::Begin(parse(body)?),
        "/resume" => {
            empty(body)?;
            Command::Resume
        }
        "/cancel" => {
            empty(body)?;
            Command::Cancel
        }
        "/activity" => {
            empty(body)?;
            Command::Activity
        }
        "/guide" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Exit {
                state: u8,
            }
            let exit: Exit = parse(body)?;
            if !(2..=4).contains(&exit.state) {
                return Err(INVALID);
            }
            Command::Guide(exit.state)
        }
        "/wallpaper" => Command::Wallpaper(parse(body)?),
        "/preferences" => Command::Preferences(parse(body)?),
        "/language" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Language {
                locale: u8,
            }
            let l: Language = parse(body)?;
            if l.locale > 4 {
                return Err(INVALID);
            }
            Command::Language(l.locale)
        }
        "/selection" => Command::Select(parse(body)?),
        "/review" => Command::Review(parse(body)?),
        "/snapshot" => match parse::<Refresh>(body)? {
            Refresh {
                renew: None,
                check: Some(true),
            } => Command::Check,
            Refresh { renew, check: None } => Command::Snapshot(renew.unwrap_or(false)),
            _ => return Err(INVALID),
        },
        "/preview" => {
            let Input {
                action,
                target,
                parent,
                start,
                end,
                reason,
                alias,
            } = parse(body)?;
            if !handle(&target)
                || parent.is_empty()
                || !parent.bytes().all(|b| b.is_ascii_digit())
                || reason
                    .as_ref()
                    .is_some_and(|s| s.len() > 4096 || s.contains('\0'))
                || alias
                    .as_ref()
                    .is_some_and(|s| s.len() > 4096 || s.trim().is_empty() || s.contains('\0'))
                || (alias.is_some() != (action == "alias"))
                || (start.is_some() || end.is_some()) != (action == "time")
                || (reason.is_some()
                    && matches!(action.as_str(), "alias" | "clear" | "accept" | "reject"))
            {
                return Err(INVALID);
            }
            let op = match action.as_str() {
                "time" => Op::Session(Action::Time {
                    start: start.map(Point::wall).transpose()?,
                    end: end.map(Point::wall).transpose()?,
                }),
                "undo" => Op::Session(Action::Undo),
                "exclude" | "restore" => Op::Session(Action::Exclude(action == "exclude")),
                "excludeGame" | "restoreGame" => Op::Policy(action == "excludeGame"),
                "alias" | "clear" => Op::Alias(alias),
                "accept" | "reject" => Op::Offer(if action == "accept" {
                    Decision::Accept
                } else {
                    Decision::Reject
                }),
                _ => return Err(INVALID),
            };
            Command::Preview(Draft {
                action,
                target,
                parent: parent.parse().map_err(|_| INVALID)?,
                op,
                reason,
            })
        }
        "/commit" | "/result" => {
            let pair: Pair = parse(body)?;
            if !handle(&pair.preview) || !handle(&pair.request) {
                return Err(INVALID);
            }
            if path == "/commit" {
                Command::Commit(pair)
            } else {
                Command::Result(pair)
            }
        }
        "/rebuild" => {
            empty(body)?;
            Command::Rebuild
        }
        _ => return Err(INVALID),
    })
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum Target {
    Session(SessionId),
    Game(AppIdentity),
    Offer(SessionId, [u8; 16]),
}
#[derive(Default)]
pub(super) struct Tab {
    upload: wallpaper::Upload,
    handles: HashMap<Target, String>,
    alias: HashMap<AppIdentity, Option<String>>,
    device: Option<[u8; 16]>,
    requests: VecDeque<Binding>,
    pending: Pending,
    launch: Launch,
    scope: Option<Scope>,
    version: Option<u64>,
    batches: usize,
    stage: u8,
    resume: Option<Guide>,
    allowed: std::collections::BTreeSet<SessionId>,
    own: std::collections::BTreeSet<usize>,
}
struct Binding {
    scope: Option<String>,
    pair: Pair,
    ticket: Ticket,
    expires: u64,
    epoch: u64,
    published: Option<bool>,
}
fn values(v: &SessionValues) -> Value {
    serde_json::from_str(&render::values(v, None)).expect("encoded session")
}
impl Tab {
    pub(super) fn new(launch: Launch) -> Self {
        let mut tab = Self {
            launch,
            ..Default::default()
        };
        if let Launch::Guide(guide) = launch {
            tab.stage = guide.state;
            tab.device = Some(guide.device);
        }
        tab
    }
    fn browse(device: [u8; 16], resume: Option<Guide>) -> Self {
        Self {
            device: Some(device),
            resume,
            ..Self::default()
        }
    }
    fn snapshot(&mut self, view: View) -> Answer {
        if self.device.is_some_and(|device| device != view.device()) {
            return Err(LOCKED);
        }
        let mut handles = HashMap::new();
        let mut reference = |t: Target| -> Result<String, Fault> {
            let key = match self.handles.remove(&t) {
                Some(key) => key,
                None => hex(&random::<16>()?),
            };
            handles.insert(t, key.clone());
            Ok(key)
        };
        let mut games = vec![];
        let mut sessions = vec![];
        self.alias.clear();
        for &app in &view.apps {
            let g = &view.games[&app];
            self.alias.insert(app, g.alias.clone());
            games.push(json!({"handle":reference(Target::Game(app))?,"parent":g.policy.to_string(),"alias":g.alias}));
        }
        let mut offers: HashMap<_, Vec<Value>> = HashMap::new();
        for o in &view.offers {
            offers.entry(o.session).or_default().push(json!({"handle":reference(Target::Offer(o.session,o.id))?,"values":values(&o.values)}));
        }
        self.pending = Pending::default();
        self.allowed.clear();
        let windows = WindowsRules::default();
        let mut rules = edit::review::CalendarRules::new(&windows);
        for (i, r) in view.rows.iter().enumerate() {
            if !matches!(self.launch, Launch::Guide(guide) if r.row.key.0 > guide.boundary) {
                self.allowed.insert(r.row.id);
            }
            let id = r.row.id;
            let allowed = self.allowed.contains(&id);
            let (fixed, zone) = if allowed {
                rules.options(&r.row.values, &view.report.sessions[i])
            } else {
                (false, None)
            };
            sessions.push(json!({"handle":reference(Target::Session(id))?,"parent":r.row.revision.to_string(),
                "allowed":allowed,"fixed":fixed,"zone":zone,
                "zoned":([r.row.values.start.as_ref(),r.row.values.end.as_ref()].map(|p|p.is_some_and(|p|p.zone.is_some()))),
                "offers":offers.remove(&id).unwrap_or_default()}));
        }
        self.handles = handles;
        self.device = Some(view.device());
        self.version = Some(view.report.version);
        self.batches = view.report.batches.len();
        let data: Value = serde_json::from_str(&render::payload(&view.report)).map_err(|_| BUSY)?;
        let destination = match self.launch {
            Launch::Page(name) => name,
            _ => "overview",
        };
        Ok(
            json!({"data":data,"games":games,"sessions":sessions,"restricted":self.mode()==Mode::Guide,"stage":self.stage,"own":self.own,
            "destination":destination,
            "resume":self.resume.is_some_and(|guide| view.rows.iter()
                .any(|r| r.row.key.0<=guide.boundary && crate::storage::schema::history::review::eligibility(&r.row.values,r.row.presentation.excluded)=="ready")),
            "system":crate::storage::schema::locale::windows(0)}),
        )
    }
    fn preview(
        &mut self,
        view: View,
        d: Draft,
        cal: &crate::timing::days::Calendar,
        now: u64,
        epoch: u64,
    ) -> Answer {
        let target = *self
            .handles
            .iter()
            .find(|(_, v)| **v == d.target)
            .ok_or(DENIED)?
            .0;
        if self.device != Some(view.device()) {
            return Err(CONFLICT);
        }
        // A new draft also invalidates a previous confirmation if it still
        // needs a choice of UTC offset. Submitted receipts remain queryable.
        self.discard_drafts();
        let intent = match (target, d.op) {
            (Target::Session(s), Op::Session(action)) => Intent::Session(s, d.parent, action),
            (Target::Game(app), Op::Policy(value)) => Intent::Game(app, d.parent, value),
            (Target::Game(app), Op::Alias(value)) => {
                let g = view.games.get(&app).ok_or(CONFLICT)?;
                if self.alias.get(&app) != Some(&g.alias) || d.parent != g.policy {
                    return Err(CONFLICT);
                }
                Intent::Alias(app, value)
            }
            (Target::Offer(s, id), Op::Offer(decision)) => {
                Intent::Session(s, d.parent, Action::Decide(id, decision))
            }
            _ => return Err(DENIED),
        };
        let preview = match view.preview(intent, d.reason, cal, &WindowsRules::default()) {
            Ok(p) => p,
            Err(Invalid::Repeated { start, minutes }) => {
                return Ok(json!({"choose":if start{"start"}else{"end"},"offsets":minutes}));
            }
            Err(Invalid::Gap) => return Err(Fault(400, "GAP")),
            Err(Invalid::Order) => return Err(Fault(400, "ORDER")),
            Err(Invalid::NoChange) => return Err(Fault(400, "NO_CHANGE")),
            Err(Invalid::Conflict | Invalid::NotEditable) => return Err(CONFLICT),
            Err(_) => return Err(INVALID),
        };
        self.bind(preview, now, epoch)
    }
    fn select(&mut self, chunk: SelectionChunk, now: u64) -> Answer {
        if chunk.seq == 0 {
            self.pending = Pending {
                expires: now + 120000,
                total: chunk.total,
                ..Default::default()
            };
            self.discard_drafts();
        }
        let mut pending = std::mem::take(&mut self.pending);
        if pending.expires <= now
            || pending.total != chunk.total
            || chunk.seq != pending.members.len()
            || !(1..=10000).contains(&chunk.total)
            || !(1..=256).contains(&chunk.items.len())
            || chunk.seq + chunk.items.len() > chunk.total
        {
            return Err(INVALID);
        }
        let reverse: HashMap<_, _> = self
            .handles
            .iter()
            .filter_map(|(t, k)| {
                if let Target::Session(id) = t {
                    Some((k, *id))
                } else {
                    None
                }
            })
            .collect();
        for (key, parent, basis) in chunk.items {
            let id = *reverse.get(&key).ok_or(DENIED)?;
            if !self.allowed.contains(&id) {
                return Err(DENIED);
            }
            let version = parent.parse::<i64>().map_err(|_| INVALID)?;
            if version < 0 || basis > 2 || pending.members.insert(id, (version, basis)).is_some() {
                return Err(INVALID);
            }
        }
        // Replacing a selection cannot change an already scoped operation.
        self.scope = None;
        self.pending = pending;
        Ok(json!({"received":self.pending.members.len()}))
    }
    fn review(
        &mut self,
        view: View,
        input: ReviewDraft,
        cal: &crate::timing::days::Calendar,
        now: u64,
        epoch: u64,
    ) -> Answer {
        use edit::review::{Review, Selection};
        if self.device != Some(view.device()) {
            return Err(CONFLICT);
        }
        let pending = std::mem::take(&mut self.pending);
        self.discard_drafts();
        let op = if let Some(i) = input.group {
            if input.action != "undo" || self.mode() == Mode::Guide && !self.own.contains(&i) {
                return Err(DENIED);
            }
            Review::Undo(i)
        } else {
            if now >= pending.expires || pending.members.len() != pending.total {
                return Err(INVALID);
            }
            let items: Vec<_> = pending
                .members
                .into_iter()
                .map(|(id, (parent, basis))| Selection { id, parent, basis })
                .collect();
            match input.action.as_str() {
                "confirm" => Review::Confirm(items),
                "calendar" if self.mode() != Mode::Guide => Review::Calendar(items),
                _ => return Err(DENIED),
            }
        };
        let preview = view
            .review(op, input.reason, cal, &WindowsRules::default())
            .map_err(|e| match e {
                Invalid::Conflict | Invalid::NotEditable => CONFLICT,
                Invalid::NoChange => Fault(400, "NO_CHANGE"),
                _ => INVALID,
            })?;
        self.bind(preview, now, epoch)
    }
    fn bind(&mut self, preview: edit::Preview, now: u64, epoch: u64) -> Answer {
        let request = random::<16>()?;
        let pair = Pair {
            request: hex(&request),
            preview: hex(&random::<16>()?),
        };
        let value = json!({"preview":pair.preview,"request":pair.request,"before":impact(&preview.before),"after":impact(&preview.after)});
        if self.requests.len() >= 32 {
            self.requests.pop_front();
        }
        self.requests.push_back(Binding {
            scope: self.scope.as_ref().map(|s| s.key.clone()),
            pair,
            ticket: Ticket::new(preview.plan, request),
            expires: now + 120_000,
            epoch,
            published: None,
        });
        Ok(value)
    }
}
fn impact(x: &Impact) -> Value {
    json!({"values":x.values.as_ref().map(values),"duration":x.duration.map(|v|v.to_string()),
        "game":x.game.to_string(),"global":x.global.to_string(),"pending":x.pending,
        "unallocated":x.unallocated.to_string(),"provisional":x.provisional.to_string(),
        "counts":x.counts,"conflict":x.conflict.to_string(),"unknown":(x.unallocated-x.conflict).to_string(),
        "games":x.games.iter().map(i64::to_string).collect::<Vec<_>>(),
        "days":x.days.iter().map(|(d,m)|(format!("{:04}-{:02}-{:02}",d.year,d.month,d.day),m.to_string())).collect::<BTreeMap<_,_>>(),
        "alias":x.alias,"excluded":x.game_excluded})
}
impl Server {
    /// Run only on the current instance's serial writer. Publication is outside
    /// the storage transaction, and cannot turn a saved edit into a failed write.
    pub(crate) fn process(
        &self,
        job: Job,
        parent: &Path,
        request: Request<'_>,
        epoch: u64,
        mut publish: impl FnMut() -> bool,
    ) -> bool {
        let Job {
            key,
            csrf,
            action,
            command,
            reply,
        } = job;
        let s = &self.shared;
        let authorized = || s.authorize(&key, &csrf).is_ok();
        let mut changed = false;
        let result = (|| -> Answer {
            let tab = s.authorize(&key, &csrf)?;
            let mut tab = tab.lock().map_err(|_| BUSY)?;
            tab.permit(&command, action.as_deref())?;
            if let Command::Resume = command {
                let guide = tab.resume.ok_or(DENIED)?;
                if tab.mode() != Mode::Browse || !authorized() {
                    return Err(DENIED);
                }
                // Only the same deferred range may be reopened. Never widen
                // it to include estimates added after the initial sync.
                let mut db = Store::open_write(parent).map_err(|_| BUSY)?;
                let next = db.guide_target(true).map_err(|_| BUSY)?.ok_or(CONFLICT)?;
                if next.state != 2 || next.device != guide.device || next.boundary != guide.boundary
                {
                    return Err(CONFLICT);
                }
                return s.rotate(&key, Tab::new(Launch::Guide(next)));
            }
            if let Command::Guide(state) = command {
                if tab.mode() != Mode::Guide || !authorized() {
                    return Err(DENIED);
                }
                let mut w = Store::open_write(parent).map_err(|_| BUSY)?;
                let device = w.state().map_err(|_| BUSY)?.device_id;
                if tab.device != Some(device) || !authorized() {
                    return Err(DENIED);
                }
                if tab.stage != 0 {
                    if state == 3 && w.guide_target(true).map_err(|_| BUSY)?.is_some() {
                        return Err(CONFLICT);
                    }
                    if state != 3 {
                        w.guide(state).map_err(|_| BUSY)?;
                    }
                }
                let resume = match tab.launch {
                    Launch::Guide(g) if state == 2 && tab.stage != 0 => Some(g),
                    _ => None,
                };
                return s.rotate(&key, Tab::browse(device, resume));
            }
            let touch = matches!(command, Command::Snapshot(true));
            let mut response = match command {
                Command::Begin(input) => tab.begin(input, s.now())?,
                Command::Cancel => {
                    tab.cancel();
                    json!({"cancelled":true})
                }
                Command::Guide(_) | Command::Resume => unreachable!(),
                Command::Preferences(change) => {
                    if tab.mode() == Mode::Guide || !authorized() {
                        return Err(DENIED);
                    }
                    change.process(parent, tab.device, authorized)?
                }
                Command::Wallpaper(req) => {
                    if tab.mode() == Mode::Guide || !authorized() {
                        return Err(DENIED);
                    }
                    let device = tab.device;
                    tab.upload
                        .process(req, parent, device, s.now(), authorized)?
                }
                Command::Language(locale) => {
                    if tab.mode() == Mode::Guide || !authorized() {
                        return Err(DENIED);
                    }
                    let mut w = Store::open_write(parent).map_err(|_| BUSY)?;
                    if tab.device != w.state().ok().map(|s| s.device_id) || !authorized() {
                        return Err(DENIED);
                    }
                    w.language(locale).map_err(|_| BUSY)?;
                    drop(w);
                    json!({"published":publish()})
                }
                Command::Select(chunk) => tab.select(chunk, s.now())?,
                Command::Snapshot(_) | Command::Preview(_) | Command::Review(_) => {
                    let cal = request.calendar;
                    let mut store = Store::open_read_only(parent).map_err(|_| BUSY)?;
                    let view = edit::capture(&mut store, request).map_err(|_| BUSY)?;
                    drop(store);
                    if matches!(command, Command::Review(_))
                        && tab.mode() == Mode::Guide
                        && tab.version != Some(view.report.version)
                    {
                        return Err(STALE);
                    }
                    if !matches!(command, Command::Snapshot(_))
                        && tab
                            .scope
                            .as_ref()
                            .is_some_and(|s| s.version != view.report.version)
                    {
                        return Err(STALE);
                    }
                    if let Command::Review(d) = command {
                        tab.review(view, d, cal, s.now(), epoch)?
                    } else if let Command::Preview(d) = command {
                        tab.preview(view, d, cal, s.now(), epoch)?
                    } else {
                        tab.snapshot(view)?
                    }
                }
                Command::Commit(_) | Command::Result(_) => {
                    let commit = matches!(command, Command::Commit(_));
                    let pair = match command {
                        Command::Commit(p) | Command::Result(p) => p,
                        _ => unreachable!(),
                    };
                    let binding = tab
                        .requests
                        .iter_mut()
                        .find(|b| b.pair.request == pair.request && b.pair.preview == pair.preview)
                        .ok_or(DENIED)?;
                    if commit && action != binding.scope {
                        return Err(DENIED);
                    }
                    let prior = binding.ticket.status();
                    let outcome = if commit && matches!(prior, Outcome::Queued) {
                        binding.ticket.execute(parent, &authorized, &|| {
                            s.now() < binding.expires && epoch == binding.epoch
                        })
                    } else {
                        binding.ticket.verify(parent, &authorized)
                    };
                    match outcome {
                        Outcome::Saved(r) => {
                            if binding.published.is_none() {
                                changed = true;
                                binding.published = Some(publish());
                            }
                            let published = binding.published;
                            let saved_scope = binding.scope.clone();
                            if tab
                                .scope
                                .as_ref()
                                .is_some_and(|s| Some(&s.key) == saved_scope.as_ref())
                            {
                                tab.cancel();
                            }
                            if tab.mode() == Mode::Guide
                                && let Some(n) = r.object
                            {
                                tab.own.insert((n - 1) as usize);
                                if tab.stage == 1
                                    && let Ok(mut db) = Store::open_write(parent)
                                    && db.state().ok().map(|v| v.device_id) == tab.device
                                    && db.guide(2).is_ok()
                                {
                                    tab.stage = 2;
                                }
                            }
                            json!({"status":"saved","version":r.version.to_string(),"object":r.object.map(|n|n.to_string()),"published":published})
                        }
                        Outcome::Rejected(e) => {
                            return Err(match e {
                                StoreIssue::StaleParent => CONFLICT,
                                StoreIssue::StaleBusiness => STALE,
                                StoreIssue::RequestConflict => Fault(409, "REQUEST_CONFLICT"),
                                StoreIssue::Cancelled => LOCKED,
                                StoreIssue::NoChange => Fault(400, "NO_CHANGE"),
                                StoreIssue::Busy | StoreIssue::CommitBusy => BUSY,
                                _ => Fault(409, "NOT_SAVED"),
                            });
                        }
                        Outcome::Queued => json!({"status":"unsubmitted"}),
                        Outcome::Executing | Outcome::Uncertain => json!({"status":"checking"}),
                    }
                }
                Command::Check | Command::Activity => return Err(INVALID),
                Command::Rebuild => json!({"published":publish()}),
            };
            let mut access = s.access();
            let g = access.tabs.get_mut(&key).ok_or(LOCKED)?;
            let now = s.now();
            if touch {
                g.touch(now)?;
            }
            g.mode = tab.mode();
            g.stamp(&mut response, now);
            Ok(response)
        })();
        let _ = reply.try_send(result);
        changed
    }
}
