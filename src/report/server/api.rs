use super::*;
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
use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use std::{collections::VecDeque, path::Path};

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
pub(super) enum Command {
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
    handles: HashMap<Target, String>,
    alias: HashMap<AppIdentity, Option<String>>,
    device: Option<[u8; 16]>,
    requests: VecDeque<Binding>,
}
struct Binding {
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
        for r in &view.rows {
            let id = r.row.id;
            sessions.push(json!({"handle":reference(Target::Session(id))?,"parent":r.row.revision.to_string(),"offers":offers.remove(&id).unwrap_or_default()}));
        }
        self.handles = handles;
        self.device = Some(view.device());
        let data: Value = serde_json::from_str(&render::payload(&view.report)).map_err(|_| BUSY)?;
        Ok(json!({"data":data,"games":games,"sessions":sessions}))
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
        self.requests
            .retain(|b| matches!(b.ticket.status(), Outcome::Saved(_) | Outcome::Uncertain));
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
            command,
            reply,
        } = job;
        let s = &self.shared;
        let authorized = || s.authorize(&key, &csrf).is_ok();
        let mut changed = false;
        let result = (|| -> Answer {
            let tab = s.authorize(&key, &csrf)?;
            let mut tab = tab.lock().map_err(|_| BUSY)?;
            let touch = matches!(
                command,
                Command::Snapshot(true) | Command::Preview(_) | Command::Commit(_)
            );
            let mut response = match command {
                Command::Snapshot(_) | Command::Preview(_) => {
                    let cal = request.calendar;
                    let mut store = Store::open_read_only(parent).map_err(|_| BUSY)?;
                    let view = edit::capture(&mut store, request).map_err(|_| BUSY)?;
                    drop(store);
                    if let Command::Preview(d) = command {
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
                            json!({"status":"saved","version":r.version.to_string(),"object":r.object.map(|n|n.to_string()),"published":binding.published})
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
                Command::Check => return Err(INVALID),
                Command::Rebuild => json!({"published":publish()}),
            };
            let mut access = s.access();
            let g = access.tabs.get_mut(&key).ok_or(LOCKED)?;
            let now = s.now();
            if touch {
                g.touch(now);
            }
            response["remaining"] = json!(g.expires.saturating_sub(now));
            Ok(response)
        })();
        let _ = reply.try_send(result);
        changed
    }
}
