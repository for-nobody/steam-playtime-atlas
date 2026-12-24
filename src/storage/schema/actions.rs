use super::super::super::domain::{SessionValues, encode_app, read_bool, valid_text};
use super::super::request::{Content, Kind, Request, advance_version, now_utc};
use super::{Guard, Head, NewRevision, Operation, RequestId, SessionId, Store, StoreIssue};
use super::{insert_values, load_values, write_revision};
use crate::collection::log_events::AppIdentity;
use rusqlite::{OptionalExtension, params};

type SuggestionId = [u8; 16];

pub(crate) struct Suggestion<'a> {
    pub(crate) id: SuggestionId,
    pub(crate) session: SessionId,
    pub(crate) basis_revision: i64,
    pub(crate) rule_version: u32,
    pub(crate) candidate: &'a SessionValues,
}

#[derive(Clone, Copy, Eq, PartialEq)]
#[repr(i64)]
pub(crate) enum Decision {
    Accept = 1,
    Reject = 2,
}

pub(crate) struct DecisionEdit {
    pub(crate) request: RequestId,
    pub(crate) suggestion: SuggestionId,
    pub(crate) expected_revision: i64,
    pub(crate) action: Decision,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DecisionResult {
    pub(crate) decision_number: i64,
    pub(crate) revision: Option<i64>,
    pub(crate) data_version: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SuggestionStatus {
    Pending,
    Rejected,
    Accepted,
    Stale,
}

pub(crate) struct SuggestionEntry {
    pub(crate) id: SuggestionId,
    pub(crate) basis_revision: i64,
    pub(crate) status: SuggestionStatus,
    pub(crate) candidate: SessionValues,
    pub(crate) rule_version: u32,
}

pub(crate) struct SuggestionPage {
    pub(crate) current_revision: i64,
    pub(crate) current: SessionValues,
    pub(crate) entries: Vec<SuggestionEntry>,
}

pub(crate) struct AppPolicyEdit<'a> {
    pub(crate) request: RequestId,
    pub(crate) app: AppIdentity,
    pub(crate) expected_version: i64,
    pub(crate) excluded: bool,
    pub(crate) reason: Option<&'a str>,
}

pub(crate) struct AppPolicy {
    pub(crate) version: i64,
    pub(crate) before_excluded: bool,
    pub(crate) excluded: bool,
    pub(crate) request: RequestId,
    pub(crate) modified_utc_micros: i64,
    pub(crate) reason: Option<String>,
}

pub(crate) struct AliasEdit<'a> {
    pub(crate) request: RequestId,
    pub(crate) app: AppIdentity,
    pub(crate) alias: Option<&'a str>,
}

pub(crate) fn stage_suggestion(
    tx: &rusqlite::Transaction<'_>,
    suggestion: Suggestion<'_>,
) -> Result<(SuggestionId, bool), StoreIssue> {
    if suggestion.basis_revision < 0 || suggestion.rule_version == 0 {
        return Err(StoreIssue::InvalidInput);
    }
    let mut content = Content::new(b"suggestion");
    content.bytes(&suggestion.session);
    content.number(suggestion.basis_revision);
    content.number(i64::from(suggestion.rule_version));
    content.values(suggestion.candidate)?;
    let evidence = content.digest()?;
    let matches = {
        let mut statement = tx.prepare(
            "SELECT suggestion_id, session_id, evidence_key, candidate_value
             FROM recovery_suggestions WHERE suggestion_id=?1 OR (session_id=?2 AND evidence_key=?3)",
        )?;
        statement
            .query_map(
                params![suggestion.id, suggestion.session, evidence],
                |row| {
                    Ok((
                        row.get::<_, SuggestionId>(0)?,
                        row.get::<_, SessionId>(1)?,
                        row.get::<_, [u8; 32]>(2)?,
                        row.get::<_, i64>(3)?,
                    ))
                },
            )?
            .collect::<Result<Vec<_>, _>>()?
    };
    match matches.as_slice() {
        [] => {}
        [(id, session, stored_evidence, candidate)]
            if *session == suggestion.session
                && *stored_evidence == evidence
                && load_values(tx, *candidate)? == *suggestion.candidate =>
        {
            return Ok((*id, false));
        }
        _ => return Err(StoreIssue::Conflict),
    }
    let head = Head::load(tx, suggestion.session)?;
    head.require_parent(suggestion.basis_revision)?;
    if load_values(tx, head.value)? == *suggestion.candidate {
        return Err(StoreIssue::NoChange);
    }
    let candidate = insert_values(tx, suggestion.candidate)?;
    tx.execute(
        "INSERT INTO recovery_suggestions VALUES (?1,?2,NULLIF(?3,0),?4,?5,?6)",
        params![
            suggestion.id,
            suggestion.session,
            suggestion.basis_revision,
            candidate,
            suggestion.rule_version,
            evidence
        ],
    )?;
    Ok((suggestion.id, true))
}

impl Store {
    pub(crate) fn suggestions_after(
        &mut self,
        session: SessionId,
        after: Option<SuggestionId>,
        limit: u16,
    ) -> Result<SuggestionPage, StoreIssue> {
        if !(1..=256).contains(&limit) {
            return Err(StoreIssue::InvalidInput);
        }
        let tx = self.database.connection.transaction()?;
        let head = Head::load(&tx, session)?;
        let current = load_values(&tx, head.value)?;
        let entries = {
            let mut query = tx.prepare(
                "SELECT q.suggestion_id, coalesce(q.basis_revision_no,0), q.candidate_value,
                        q.rule_version, (SELECT d.action FROM suggestion_decisions d
                            WHERE d.suggestion_id=q.suggestion_id ORDER BY d.decision_no DESC LIMIT 1)
                 FROM recovery_suggestions q WHERE q.session_id=?1
                   AND (?2 IS NULL OR q.suggestion_id>?2)
                 ORDER BY q.suggestion_id LIMIT ?3",
            )?;
            let rows = query.query_map(params![session, after, limit], |row| {
                Ok((
                    row.get::<_, SuggestionId>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, u32>(3)?,
                    row.get::<_, Option<i64>>(4)?,
                ))
            })?;
            let mut entries = Vec::new();
            for row in rows {
                let (id, basis_revision, value, rule_version, decision) = row?;
                let status = match decision {
                    Some(1) => SuggestionStatus::Accepted,
                    Some(2) => SuggestionStatus::Rejected,
                    Some(_) => return Err(StoreIssue::InvalidMetadata),
                    None if basis_revision == head.revision => SuggestionStatus::Pending,
                    None => SuggestionStatus::Stale,
                };
                entries.push(SuggestionEntry {
                    id,
                    basis_revision,
                    status,
                    candidate: load_values(&tx, value)?,
                    rule_version,
                });
            }
            entries
        };
        tx.commit()?;
        Ok(SuggestionPage {
            current_revision: head.revision,
            current,
            entries,
        })
    }

    pub(crate) fn add_suggestion(
        &mut self,
        suggestion: Suggestion<'_>,
    ) -> Result<SuggestionId, StoreIssue> {
        let tx = self.write_transaction()?;
        let (id, inserted) = stage_suggestion(&tx, suggestion)?;
        if inserted {
            advance_version(&tx)?;
        }
        tx.commit()?;
        Ok(id)
    }

    pub(crate) fn decide_suggestion(
        &mut self,
        edit: DecisionEdit,
    ) -> Result<DecisionResult, StoreIssue> {
        self.decide_suggestion_inner(
            edit,
            None,
            #[cfg(test)]
            |_| {},
        )
    }

    #[cfg(test)]
    pub(crate) fn test_decide_suggestion(
        &mut self,
        edit: DecisionEdit,
        gate: impl FnMut(super::RevisionStage),
    ) -> Result<DecisionResult, StoreIssue> {
        self.decide_suggestion_inner(edit, None, gate)
    }

    pub(crate) fn decide_suggestion_inner(
        &mut self,
        edit: DecisionEdit,
        guard: Option<&Guard<'_>>,
        #[cfg(test)] mut gate: impl FnMut(super::RevisionStage),
    ) -> Result<DecisionResult, StoreIssue> {
        if edit.expected_revision < 0 {
            return Err(StoreIssue::InvalidInput);
        }
        let mut content = Content::new(b"suggestion decision");
        content.bytes(&edit.suggestion);
        content.number(edit.expected_revision);
        content.number(edit.action as i64);
        let request = Request::new(edit.request, Kind::SuggestionDecision, &content)?;
        let tx = self.edit_transaction(guard)?;
        if let Some(data_version) = Guard::replay(guard, &tx, &request)? {
            let result = tx.query_row(
                "SELECT decision_no, revision_no FROM suggestion_decisions WHERE request_id=?1",
                [edit.request],
                |row| {
                    Ok(DecisionResult {
                        decision_number: row.get(0)?,
                        revision: row.get(1)?,
                        data_version,
                    })
                },
            )?;
            tx.commit()?;
            return Ok(result);
        }
        let (session, basis, candidate) = tx
            .query_row(
                "SELECT session_id, coalesce(basis_revision_no,0), candidate_value
             FROM recovery_suggestions WHERE suggestion_id=?1",
                [edit.suggestion],
                |row| {
                    Ok((
                        row.get::<_, SessionId>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get(2)?,
                    ))
                },
            )
            .optional()?
            .ok_or(StoreIssue::NotFound)?;
        let head = Head::load(&tx, session)?;
        head.require_parent(edit.expected_revision)?;
        head.require_parent(basis)?;
        let last = tx
            .query_row(
                "SELECT decision_no, action FROM suggestion_decisions
             WHERE suggestion_id=?1 ORDER BY decision_no DESC LIMIT 1",
                [edit.suggestion],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()?;
        if guard.is_some() && last.is_some() {
            return Err(StoreIssue::StaleParent);
        }
        Guard::check(guard, &tx)?;
        if last.is_some_and(|(_, action)| action == edit.action as i64) {
            return Err(StoreIssue::NoChange);
        }
        let decision_number = last
            .map_or(0, |(number, _)| number)
            .checked_add(1)
            .ok_or(StoreIssue::InvalidMetadata)?;
        let modified = now_utc()?;
        let data_version = request.record(&tx)?;
        let revision = match edit.action {
            Decision::Accept => Some(write_revision(
                &tx,
                NewRevision {
                    session,
                    head,
                    after: candidate,
                    operation: Operation::AcceptSuggestion,
                    request: edit.request,
                    reason: None,
                    modified,
                },
            )?),
            Decision::Reject => None,
        };
        tx.execute(
            "INSERT INTO suggestion_decisions VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                edit.suggestion,
                session,
                decision_number,
                edit.action as i64,
                revision,
                edit.request,
                modified
            ],
        )?;
        #[cfg(test)]
        gate(super::RevisionStage::Receipt);
        tx.commit()?;
        #[cfg(test)]
        gate(super::RevisionStage::Committed);
        Ok(DecisionResult {
            decision_number,
            revision,
            data_version,
        })
    }

    pub(crate) fn app_policy(
        &self,
        app: AppIdentity,
        version: i64,
    ) -> Result<Option<AppPolicy>, StoreIssue> {
        let key = encode_app(app).map_err(|_| StoreIssue::InvalidInput)?;
        Ok(self.database.connection.query_row(
            "SELECT version, before_excluded, after_excluded, request_id, modified_utc_micros, reason
             FROM app_policy_history WHERE app_id=?1 AND version=?2",
            params![key, version],
            |row| Ok(AppPolicy {
                version: row.get(0)?,
                before_excluded: read_bool(row.get(1)?)?,
                excluded: read_bool(row.get(2)?)?,
                request: row.get(3)?,
                modified_utc_micros: row.get(4)?,
                reason: row.get(5)?,
            }),
        ).optional()?)
    }

    pub(crate) fn append_app_policy(&mut self, edit: AppPolicyEdit<'_>) -> Result<i64, StoreIssue> {
        self.append_app_policy_inner(edit, None)
    }
    pub(crate) fn append_app_policy_inner(
        &mut self,
        edit: AppPolicyEdit<'_>,
        guard: Option<&Guard<'_>>,
    ) -> Result<i64, StoreIssue> {
        if edit.expected_version < 0 {
            return Err(StoreIssue::InvalidInput);
        }
        let key = encode_app(edit.app).map_err(|_| StoreIssue::InvalidInput)?;
        let mut content = Content::new(b"app policy");
        content.bytes(&key);
        content.number(edit.expected_version);
        content.number(i64::from(edit.excluded));
        content.text(edit.reason)?;
        let request = Request::new(edit.request, Kind::AppPolicy, &content)?;
        let tx = self.edit_transaction(guard)?;
        if let Some(data_version) = Guard::replay(guard, &tx, &request)? {
            tx.commit()?;
            return Ok(data_version);
        }
        let (version, excluded) = tx
            .query_row(
                "SELECT coalesce(p.version,0), coalesce(p.after_excluded,0)
             FROM games g LEFT JOIN app_policy_history p ON p.app_id=g.app_id
             WHERE g.app_id=?1 ORDER BY p.version DESC LIMIT 1",
                [key],
                |row| Ok((row.get::<_, i64>(0)?, read_bool(row.get(1)?)?)),
            )
            .optional()?
            .ok_or(StoreIssue::NotFound)?;
        if version != edit.expected_version {
            return Err(StoreIssue::StaleParent);
        }
        Guard::check(guard, &tx)?;
        if excluded == edit.excluded {
            return Err(StoreIssue::NoChange);
        }
        let version = version.checked_add(1).ok_or(StoreIssue::InvalidMetadata)?;
        let data_version = request.record(&tx)?;
        tx.execute(
            "INSERT INTO app_policy_history VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                key,
                version,
                edit.request,
                excluded,
                edit.excluded,
                now_utc()?,
                edit.reason
            ],
        )?;
        tx.commit()?;
        Ok(data_version)
    }

    pub(crate) fn set_alias(&mut self, edit: AliasEdit<'_>) -> Result<i64, StoreIssue> {
        self.set_alias_inner(edit, None)
    }
    pub(crate) fn set_alias_inner(
        &mut self,
        edit: AliasEdit<'_>,
        guard: Option<&Guard<'_>>,
    ) -> Result<i64, StoreIssue> {
        let key = encode_app(edit.app).map_err(|_| StoreIssue::InvalidInput)?;
        if edit.alias.is_some_and(|value| !valid_text(value, 4096)) {
            return Err(StoreIssue::InvalidInput);
        }
        let mut content = Content::new(b"game alias");
        content.bytes(&key);
        content.text(edit.alias)?;
        let request = Request::new(edit.request, Kind::Alias, &content)?;
        let tx = self.edit_transaction(guard)?;
        if let Some(data_version) = Guard::replay(guard, &tx, &request)? {
            tx.commit()?;
            return Ok(data_version);
        }
        let existing: Option<String> = tx
            .query_row("SELECT alias FROM games WHERE app_id=?1", [key], |row| {
                row.get(0)
            })
            .optional()?
            .ok_or(StoreIssue::NotFound)?;
        if guard.is_some_and(|g| g.alias != existing.as_deref()) {
            return Err(StoreIssue::StaleParent);
        }
        Guard::check(guard, &tx)?;
        if existing.as_deref() == edit.alias {
            return Err(StoreIssue::NoChange);
        }
        let data_version = request.record(&tx)?;
        tx.execute(
            "UPDATE games SET alias=?1 WHERE app_id=?2",
            params![edit.alias, key],
        )?;
        tx.commit()?;
        Ok(data_version)
    }
}
