//! The bearer/CSRF pair identifies a tab. A browse tab must additionally
//! present its current operation key to preview or commit an edit.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::report::server) struct Begin {
    action: String,
    #[serde(default, deserialize_with = "supplied")]
    target: Option<String>,
    #[serde(default, deserialize_with = "supplied")]
    parent: Option<String>,
    #[serde(default, deserialize_with = "supplied")]
    group: Option<usize>,
}
pub(super) struct Scope {
    pub(super) key: String,
    pub(super) version: u64,
    action: String,
    object: Object,
}
enum Object {
    Single(String, i64),
    Selection,
    Batch(usize),
}
impl Scope {
    fn allows(&self, command: &Command) -> bool {
        match (&self.object, command) {
            (Object::Single(target, parent), Command::Preview(d)) => {
                &d.target == target && d.parent == *parent && d.action == self.action
            }
            (Object::Batch(i), Command::Review(d)) => {
                d.group == Some(*i) && d.action == self.action
            }
            (Object::Selection, Command::Review(d)) => d.group.is_none() && d.action == self.action,
            // Commit checks the binding's original operation key separately.
            (_, Command::Commit(_) | Command::Cancel) => true,
            _ => false,
        }
    }
}
impl Tab {
    pub(in crate::report::server) fn mode(&self) -> Mode {
        match self.launch {
            Launch::Browse | Launch::Page(_) if self.scope.is_some() => Mode::Scoped,
            Launch::Browse | Launch::Page(_) => Mode::Browse,
            Launch::Guide(_) => Mode::Guide,
            Launch::Explicit => Mode::Explicit,
        }
    }

    pub(super) fn permit(&self, command: &Command, action: Option<&str>) -> Result<(), Fault> {
        if !matches!(
            command,
            Command::Preview(_) | Command::Review(_) | Command::Commit(_) | Command::Cancel
        ) {
            return Ok(());
        }
        match self.launch {
            Launch::Explicit if action.is_none() => Ok(()),
            // Review additionally checks the guide boundary, command and ownership.
            Launch::Guide(_) if action.is_none() && !matches!(command, Command::Preview(_)) => {
                Ok(())
            }
            Launch::Browse | Launch::Page(_)
                if self
                    .scope
                    .as_ref()
                    .is_some_and(|s| action == Some(s.key.as_str()) && s.allows(command)) =>
            {
                Ok(())
            }
            _ => Err(DENIED),
        }
    }

    pub(super) fn cancel(&mut self) {
        self.pending = Pending::default();
        self.scope = None;
        self.discard_drafts();
    }

    pub(super) fn discard_drafts(&mut self) {
        self.requests
            .retain(|r| matches!(r.ticket.status(), Outcome::Saved(_) | Outcome::Uncertain));
    }

    /// All handles are random and tab-local. Parent revisions, eligibility,
    /// device and business version are rechecked against the actual data by
    /// preview and commit. A new operation cannot inherit an old preview.
    pub(super) fn begin(&mut self, input: Begin, now: u64) -> Answer {
        if !matches!(self.launch, Launch::Browse | Launch::Page(_)) {
            return Err(DENIED);
        }
        let version = self.version.ok_or(DENIED)?;
        let Begin {
            action,
            target,
            parent,
            group,
        } = input;
        let object = match (action.as_str(), target, parent, group) {
            ("undo", None, None, Some(i)) if i < self.batches => Object::Batch(i),
            ("confirm" | "calendar", None, None, None)
                if now < self.pending.expires
                    && self.pending.total == self.pending.members.len() =>
            {
                Object::Selection
            }
            (op, Some(handle), Some(parent), None) => {
                let (&target, _) = self
                    .handles
                    .iter()
                    .find(|(_, k)| **k == handle)
                    .ok_or(DENIED)?;
                if !matches!(
                    (target, op),
                    (Target::Session(_), "time" | "undo" | "exclude" | "restore")
                        | (Target::Offer(_, _), "accept" | "reject")
                        | (
                            Target::Game(_),
                            "alias" | "clear" | "excludeGame" | "restoreGame"
                        )
                ) {
                    return Err(DENIED);
                }
                let revision = parent.parse::<i64>().map_err(|_| INVALID)?;
                if revision < 0 || parent != revision.to_string() {
                    return Err(INVALID);
                }
                Object::Single(handle, revision)
            }
            _ => return Err(DENIED),
        };
        // The pending selection is sealed here. Any new selection invalidates
        // this operation before the replacement can be used for a review.
        let key = token()?;
        if !matches!(object, Object::Selection) {
            self.pending = Pending::default();
        }
        self.discard_drafts();
        self.scope = Some(Scope {
            key: key.clone(),
            version,
            action,
            object,
        });
        Ok(json!({"scope":key}))
    }
}
