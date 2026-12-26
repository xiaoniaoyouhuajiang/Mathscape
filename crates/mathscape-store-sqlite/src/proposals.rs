//! Persistence for Phase2 proposed change sets.
//!
//! These records are intentionally separate from `map_objects` and
//! `map_object_revisions`: a proposal is an auditable candidate and becomes
//! part of the accepted map only through [`SqliteArtifactStore::accept_change_sets`],
//! which writes the patch, the decision rows and the state change in one
//! `BEGIN IMMEDIATE` transaction.

use std::collections::{BTreeMap, BTreeSet};

use mathscape_domain::{
    ActorRef, CommitReceipt, ImpactPlan, ImpactPlanStatus, MapEditPayload, MapEditSnapshot,
    MapPatch, ObjectOwnership, Timestamp, UserChangeRequest,
};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::{Map, Value, json};

use crate::{SqliteArtifactStore, SqliteStoreError};

/// A version and the `(version, state)` list of its change set.
pub type VersionedRecord = (ProposedChangeRecord, Vec<(i64, String)>);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProposedChangeRecord {
    pub change_set_id: String,
    pub version: i64,
    pub investigation_id: String,
    pub round_id: String,
    pub generation: String,
    pub request_id: String,
    pub request_fingerprint: String,
    pub proposal: Value,
    pub result: Value,
    pub state: String,
    pub base_commit: Option<String>,
    pub created_at: String,
    pub proposed_by: String,
}

impl ProposedChangeRecord {
    pub fn proposal_fingerprint(&self) -> &str {
        self.result
            .get("proposal_fingerprint")
            .and_then(Value::as_str)
            .unwrap_or("")
    }
}

/// `dependent@version` references stable ids staged by `depends_on@version`.
/// Both versions are recorded; a dependency never follows a later version of
/// the change set it points to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChangeSetDependency {
    pub dependent_change_set_id: String,
    pub dependent_version: i64,
    pub depends_on_change_set_id: String,
    pub depends_on_version: i64,
    pub investigation_id: String,
    pub referenced_ids: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChangeSetDecision {
    pub decision_id: String,
    pub change_set_id: String,
    pub version: i64,
    pub investigation_id: String,
    pub kind: String,
    pub decided_by: String,
    pub plan_fingerprint: Option<String>,
    pub commit_id: Option<String>,
    pub receipt: Option<Value>,
    pub batch_id: Option<String>,
    pub reason: Option<String>,
    pub decided_at: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PendingChangeSet {
    pub record: ProposedChangeRecord,
    pub dependencies: Vec<ChangeSetDependency>,
}

/// One change set version selected by the user, bound to the proposal
/// fingerprint the user saw.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChangeSetSelectionRef {
    pub change_set_id: String,
    pub version: i64,
    pub proposal_fingerprint: String,
}

/// Everything an acceptance transaction needs besides the planner.
#[derive(Clone, Debug)]
pub struct ChangeSetAcceptance {
    pub investigation_id: String,
    /// Selected versions; for a batch, every selection gets its own decision
    /// row with the same commit id.
    pub selections: Vec<ChangeSetSelectionRef>,
    /// The combined request (topological order) previewed by the user. Its
    /// `base_commit` must equal the current head.
    pub request: UserChangeRequest,
    pub expected_plan: String,
    pub actor: ActorRef,
    pub time: Timestamp,
    pub batch_id: Option<String>,
    /// True when accepted through the batch / leaving dialog without opening
    /// each proposal individually (R4 ownership provenance).
    pub is_batch: bool,
    pub decided_at: String,
}

/// Transactional input for saving a validated user-amended `v + 1` version
/// (`proposed_by = "user:amend"`) of an active `staged` proposal (R4 / Slice 5).
#[derive(Clone, Debug)]
pub struct AmendChangeSetRequest {
    pub investigation_id: String,
    pub selection: ChangeSetSelectionRef,
    pub successor: ProposedChangeRecord,
    pub dependencies: Vec<ChangeSetDependency>,
    /// Stable ID of the amended item (used to decide which downstream dependents
    /// turn `blocked` when `identity_changed` is true).
    pub amended_object_id: String,
    pub identity_changed: bool,
    pub amended_at: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AmendChangeSetOutcome {
    pub version: i64,
    pub proposal_fingerprint: String,
    /// Downstream pending proposals kept `staged` and retargeted onto `v + 1`.
    pub retargeted_dependents: Vec<(String, i64)>,
    /// Downstream pending proposals turned `blocked` due to an identity-field change.
    pub blocked_dependents: Vec<(String, i64)>,
}

/// Summary of user-amended fields on an already-accepted map object, used by
/// `propose_changes` to emit the D18 soft warning `overrides_user_amendment`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcceptedUserAmendment {
    pub object_id: String,
    pub kind: String,
    pub change_set_id: String,
    pub version: i64,
    pub decided_at: String,
    pub amended_fields: Vec<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DiscardOutcome {
    /// Discarded versions: the selection plus, with cascade, every transitive dependent.
    pub discarded: Vec<(String, i64)>,
    /// Dependents turned `blocked` (without cascade).
    pub blocked: Vec<(String, i64)>,
}

/// Content-preserving `v + 1` successor produced by a deterministic system split
/// (`proposed_by = "system:split"`) after partial accept or partial reject (D16).
#[derive(Clone, Debug)]
pub struct SplitSuccessor {
    pub record: ProposedChangeRecord,
    pub dependencies: Vec<ChangeSetDependency>,
    pub remaining_refs: Vec<String>,
    pub remaining_object_ids: BTreeSet<String>,
}

/// Everything a transactional item-level (partial or full) acceptance needs.
#[derive(Clone, Debug)]
pub struct PartialAcceptRequest {
    pub investigation_id: String,
    pub selection: ChangeSetSelectionRef,
    pub accepted_refs: Vec<String>,
    pub accepted_object_ids: BTreeSet<String>,
    /// Upstream `(change_set_id, version)` dependencies actually referenced by
    /// the accepted subset; each must already be `accepted`.
    pub required_upstream: Vec<(String, i64)>,
    pub request: UserChangeRequest,
    pub expected_plan: String,
    pub actor: ActorRef,
    pub time: Timestamp,
    pub decided_at: String,
    /// `None` when accepting all atoms; `Some` when splitting remaining atoms into `v + 1`.
    pub split_successor: Option<SplitSuccessor>,
}

/// Everything a transactional item-level rejection needs (D17).
#[derive(Clone, Debug)]
pub struct PartialRejectRequest {
    pub investigation_id: String,
    pub selection: ChangeSetSelectionRef,
    pub rejected_refs: Vec<String>,
    pub rejected_object_ids: BTreeSet<String>,
    /// When another staged change set references a rejected object ID:
    /// `true` cascades discard to those external dependents; `false` marks them `blocked`.
    pub cascade_external: bool,
    pub decided_by: String,
    pub reason: Option<String>,
    pub decided_at: String,
    /// `None` when rejecting all atoms (full discard); `Some` when splitting surviving atoms into `v + 1`.
    pub split_successor: Option<SplitSuccessor>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PartialRejectOutcome {
    pub rejected_refs: Vec<String>,
    pub split_version: Option<i64>,
    pub discarded_dependents: Vec<(String, i64)>,
    pub blocked_dependents: Vec<(String, i64)>,
}

fn conflict(message: impl Into<String>) -> SqliteStoreError {
    SqliteStoreError::ChangeSetConflict(message.into())
}

impl SqliteArtifactStore {
    /// Binds `round_id` to `investigation_id`, or verifies an existing
    /// binding. The first writer wins; a later attempt with another
    /// investigation is refused with `investigation_mismatch`.
    pub fn bind_round_investigation(
        &mut self,
        round_id: &str,
        investigation_id: &str,
        bound_by: &str,
        bound_at: &str,
    ) -> Result<(), SqliteStoreError> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<String> = tx
            .query_row(
                "SELECT investigation_id FROM investigation_rounds WHERE round_id = ?1",
                [round_id],
                |row| row.get(0),
            )
            .optional()?;
        match existing {
            Some(existing) if existing == investigation_id => {}
            Some(existing) => {
                return Err(conflict(format!(
                    "investigation_mismatch: round 已绑定到 {existing}，不能改绑 {investigation_id}"
                )));
            }
            None => {
                tx.execute(
                    "INSERT INTO investigation_rounds(round_id, investigation_id, bound_by, bound_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![round_id, investigation_id, bound_by, bound_at],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn round_investigation(&self, round_id: &str) -> Result<Option<String>, SqliteStoreError> {
        self.connection
            .query_row(
                "SELECT investigation_id FROM investigation_rounds WHERE round_id = ?1",
                [round_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn proposed_change_by_request(
        &self,
        investigation_id: &str,
        request_id: &str,
    ) -> Result<Option<ProposedChangeRecord>, SqliteStoreError> {
        self.connection
            .query_row(
                SELECT_PROPOSED_CHANGE,
                params![investigation_id, request_id],
                row_to_record,
            )
            .optional()
            .map_err(SqliteStoreError::from)
    }

    pub fn proposed_change(
        &self,
        investigation_id: &str,
        change_set_id: &str,
        version: Option<i64>,
    ) -> Result<Option<VersionedRecord>, SqliteStoreError> {
        let selected = match version {
            Some(version) => self
                .connection
                .query_row(
                    SELECT_PROPOSED_CHANGE_BY_VERSION,
                    params![investigation_id, change_set_id, version],
                    row_to_record,
                )
                .optional()?,
            None => self
                .connection
                .query_row(
                    SELECT_PROPOSED_CHANGE_LATEST,
                    params![investigation_id, change_set_id],
                    row_to_record,
                )
                .optional()?,
        };
        let Some(record) = selected else {
            return Ok(None);
        };
        let mut versions = self.connection.prepare(
            "SELECT version, state
             FROM proposed_change_set_versions
             WHERE investigation_id = ?1 AND change_set_id = ?2
             ORDER BY version",
        )?;
        let versions = versions
            .query_map(params![investigation_id, change_set_id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Some((record, versions)))
    }

    /// Inserts a new version and its dependency rows in one transaction.
    /// Superseding marks the old version `superseded` and turns every
    /// pending dependent of the old version (transitively) `blocked` with
    /// `dependency_superseded`; dependency rows keep the old version number.
    pub fn insert_proposed_change(
        &mut self,
        record: &ProposedChangeRecord,
        supersedes_version: Option<i64>,
        dependencies: &[ChangeSetDependency],
    ) -> Result<(), SqliteStoreError> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<(String, i64)> = tx
            .query_row(
                "SELECT investigation_id, active_version
                 FROM proposed_change_sets
                 WHERE change_set_id = ?1",
                params![record.change_set_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        match existing {
            None => {
                if record.version != 1 || supersedes_version.is_some() {
                    return Err(SqliteStoreError::InvalidSchema(
                        "new proposed change set must start at version 1",
                    ));
                }
                tx.execute(
                    "INSERT INTO proposed_change_sets
                     (change_set_id, investigation_id, active_version, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?4)",
                    params![
                        record.change_set_id,
                        record.investigation_id,
                        record.version,
                        record.created_at,
                    ],
                )?;
            }
            Some((investigation_id, active_version)) => {
                let active_state: String = tx.query_row(
                    "SELECT state FROM proposed_change_set_versions
                     WHERE change_set_id = ?1 AND version = ?2",
                    params![record.change_set_id, active_version],
                    |row| row.get(0),
                )?;
                if investigation_id != record.investigation_id
                    || supersedes_version != Some(active_version)
                    || record.version != active_version + 1
                    || !matches!(active_state.as_str(), "staged" | "blocked")
                {
                    return Err(SqliteStoreError::InvalidSchema(
                        "proposed change set version is not the active successor",
                    ));
                }
                tx.execute(
                    "UPDATE proposed_change_sets
                     SET active_version = ?3, updated_at = ?4
                     WHERE change_set_id = ?1 AND investigation_id = ?2",
                    params![
                        record.change_set_id,
                        record.investigation_id,
                        record.version,
                        record.created_at,
                    ],
                )?;
                tx.execute(
                    "UPDATE proposed_change_set_versions
                     SET state = 'superseded'
                     WHERE change_set_id = ?1 AND version = ?2",
                    params![record.change_set_id, active_version],
                )?;
            }
        }
        tx.execute(
            "INSERT INTO proposed_change_set_versions
             (change_set_id, version, investigation_id, round_id, generation,
              request_id, request_fingerprint, proposal_json, result_json,
              state, base_commit, created_at, proposed_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                record.change_set_id,
                record.version,
                record.investigation_id,
                record.round_id,
                record.generation,
                record.request_id,
                record.request_fingerprint,
                serde_json::to_string(&record.proposal)?,
                serde_json::to_string(&record.result)?,
                record.state,
                record.base_commit,
                record.created_at,
                record.proposed_by,
            ],
        )?;
        crate::inquiries::record_proposal_serves(
            &tx,
            &record.change_set_id,
            &record.investigation_id,
            &record.proposal,
            &record.proposed_by,
            &record.created_at,
        )?;
        for dependency in dependencies {
            if dependency.dependent_change_set_id != record.change_set_id
                || dependency.dependent_version != record.version
                || dependency.investigation_id != record.investigation_id
            {
                return Err(SqliteStoreError::InvalidSchema(
                    "dependency row does not belong to the inserted version",
                ));
            }
            tx.execute(
                "INSERT INTO change_set_dependencies
                 (dependent_change_set_id, dependent_version, depends_on_change_set_id,
                  depends_on_version, investigation_id, referenced_ids_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    dependency.dependent_change_set_id,
                    dependency.dependent_version,
                    dependency.depends_on_change_set_id,
                    dependency.depends_on_version,
                    dependency.investigation_id,
                    serde_json::to_string(&dependency.referenced_ids)?,
                ],
            )?;
        }
        if let Some(old_version) = supersedes_version {
            block_dependents(
                &tx,
                &record.investigation_id,
                &[(record.change_set_id.clone(), old_version)],
                "dependency_superseded",
                &format!(
                    "依赖的 {}@{} 已被 v{} 替换；请用 supersedes 重新提议并引用新版本",
                    record.change_set_id, old_version, record.version
                ),
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn dependencies_for(
        &self,
        investigation_id: &str,
        change_set_id: &str,
        version: i64,
    ) -> Result<Vec<ChangeSetDependency>, SqliteStoreError> {
        dependencies_of(&self.connection, investigation_id, change_set_id, version)
    }

    pub fn all_dependencies(
        &self,
        investigation_id: &str,
    ) -> Result<Vec<ChangeSetDependency>, SqliteStoreError> {
        let mut statement = self.connection.prepare(
            "SELECT dependent_change_set_id, dependent_version,
                    depends_on_change_set_id, depends_on_version, investigation_id,
                    referenced_ids_json
             FROM change_set_dependencies
             WHERE investigation_id = ?1
             ORDER BY dependent_change_set_id, dependent_version",
        )?;
        let rows = statement.query_map([investigation_id], dependency_from_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Active `staged` / `blocked` versions of one investigation.
    pub fn list_pending_change_sets(
        &self,
        investigation_id: &str,
    ) -> Result<Vec<PendingChangeSet>, SqliteStoreError> {
        list_versions(&self.connection, investigation_id, true)
    }

    /// Every version of one investigation in any state, with dependencies.
    pub fn list_change_set_versions(
        &self,
        investigation_id: &str,
    ) -> Result<Vec<PendingChangeSet>, SqliteStoreError> {
        list_versions(&self.connection, investigation_id, false)
    }

    pub fn change_set_decisions(
        &self,
        investigation_id: &str,
    ) -> Result<Vec<ChangeSetDecision>, SqliteStoreError> {
        let mut statement = self.connection.prepare(
            "SELECT decision_id, change_set_id, version, investigation_id, kind, decided_by,
                    plan_fingerprint, commit_id, receipt_json, batch_id, reason, decided_at
             FROM change_set_decisions WHERE investigation_id = ?1
             ORDER BY rowid",
        )?;
        let rows = statement.query_map([investigation_id], |row| {
            let receipt: Option<String> = row.get(8)?;
            Ok(ChangeSetDecision {
                decision_id: row.get(0)?,
                change_set_id: row.get(1)?,
                version: row.get(2)?,
                investigation_id: row.get(3)?,
                kind: row.get(4)?,
                decided_by: row.get(5)?,
                plan_fingerprint: row.get(6)?,
                commit_id: row.get(7)?,
                receipt: receipt.and_then(|text| serde_json::from_str(&text).ok()),
                batch_id: row.get(9)?,
                reason: row.get(10)?,
                decided_at: row.get(11)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Accepts one or several staged versions as one map commit.
    ///
    /// In one `BEGIN IMMEDIATE` transaction: replays an identical request
    /// idempotently; re-checks every selection (active, `staged`, proposal
    /// fingerprint) and its dependencies (accepted or selected); re-reads
    /// the head and requires `request.base_commit` to equal it; re-runs the
    /// planner and requires the previewed plan fingerprint; writes the patch
    /// with the shared `write_patch`; records one decision per selection
    /// (same commit id) and sets each version `accepted`. Any mismatch rolls
    /// everything back.
    pub fn accept_change_sets<F>(
        &mut self,
        acceptance: &ChangeSetAcceptance,
        plan: F,
    ) -> Result<CommitReceipt, SqliteStoreError>
    where
        F: FnOnce(&MapEditSnapshot) -> (ImpactPlan, Option<MapPatch<MapEditPayload>>),
    {
        if acceptance.selections.is_empty() {
            return Err(conflict("empty_selection: 至少选择一个提案"));
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let request = &acceptance.request;
        let request_json = serde_json::to_string(&(request, &acceptance.actor))?;
        let replay = tx
            .query_row(
                "SELECT request_json, plan_fingerprint, receipt_json
                 FROM map_change_requests WHERE request_id = ?1",
                [&request.request_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?;
        if let Some((stored, fingerprint, receipt)) = replay {
            if stored != request_json || fingerprint != acceptance.expected_plan {
                return Err(conflict("idempotency_conflict: request_id 已用于其他内容"));
            }
            return Ok(serde_json::from_str(&receipt)?);
        }
        let selected: BTreeSet<(String, i64)> = acceptance
            .selections
            .iter()
            .map(|s| (s.change_set_id.clone(), s.version))
            .collect();
        let mut records = Vec::new();
        for selection in &acceptance.selections {
            let record = active_record(&tx, &acceptance.investigation_id, selection)?;
            if record.state != "staged" {
                return Err(conflict(format!(
                    "proposal_not_staged: {}@{} 当前为 {}，不能接受",
                    record.change_set_id, record.version, record.state
                )));
            }
            for dependency in dependencies_of(
                &tx,
                &acceptance.investigation_id,
                &record.change_set_id,
                record.version,
            )? {
                let key = (
                    dependency.depends_on_change_set_id.clone(),
                    dependency.depends_on_version,
                );
                if selected.contains(&key) {
                    continue;
                }
                let state = version_state(&tx, &key.0, key.1)?;
                if state.as_deref() != Some("accepted") {
                    return Err(conflict(format!(
                        "dependency_not_accepted: {}@{} 依赖的 {}@{} 尚未接受，也不在同一批次",
                        record.change_set_id, record.version, key.0, key.1
                    )));
                }
            }
            records.push(record);
        }
        let current = crate::map_edit::snapshot(&tx)?;
        if current.base_commit != request.base_commit {
            return Err(conflict("base_commit_conflict: 地图已更新，请重新预览"));
        }
        let (impact, patch) = plan(&current);
        if impact.status != ImpactPlanStatus::Ready {
            return Err(conflict(format!(
                "change_blocked: {}",
                serde_json::to_string(&impact.diagnostics)?
            )));
        }
        if impact.plan_fingerprint != acceptance.expected_plan {
            return Err(conflict("plan_conflict: 影响预览已失效，请重新预览"));
        }
        let patch = patch.ok_or_else(|| conflict("missing_patch: 计划没有可写入的补丁"))?;
        patch.validate()?;
        if patch.author() != &acceptance.actor {
            return Err(conflict("actor_mismatch: 补丁作者与接受者不一致"));
        }
        let receipt = crate::map_edit::write_patch(
            &tx,
            &current,
            &patch,
            request,
            &acceptance.expected_plan,
            &acceptance.actor,
            &acceptance.time,
        )?;
        tx.execute(
            "INSERT INTO map_change_requests(request_id, request_json, plan_fingerprint, commit_id, receipt_json)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                request.request_id,
                request_json,
                acceptance.expected_plan,
                receipt.commit_id,
                serde_json::to_string(&receipt)?
            ],
        )?;
        let receipt_value = serde_json::to_value(&receipt)?;
        let is_batch = acceptance.is_batch || acceptance.batch_id.is_some();
        for record in records {
            let (decision_mode, object_provenance, accepted_amendments) =
                build_acceptance_provenance(&record, None, &receipt, is_batch);
            let origin_draft_id = record
                .proposal
                .get("origin_draft_id")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let mut decision_receipt = receipt_value.clone();
            if let Some(obj) = decision_receipt.as_object_mut() {
                obj.insert("decision_mode".into(), json!(decision_mode));
                obj.insert(
                    "object_provenance".into(),
                    Value::Object(object_provenance.clone()),
                );
                if let Some(ref draft_id) = origin_draft_id {
                    obj.insert("origin_draft_id".into(), json!(draft_id));
                }
                if !accepted_amendments.is_empty() {
                    obj.insert(
                        "user_amendments".into(),
                        Value::Object(accepted_amendments.clone()),
                    );
                }
            }
            let decision = json!({
                "kind": "accepted",
                "decision_mode": decision_mode,
                "origin_draft_id": origin_draft_id,
                "object_provenance": object_provenance,
                "user_amendments": if accepted_amendments.is_empty() {
                    Value::Null
                } else {
                    Value::Object(accepted_amendments.clone())
                },
                "decided_by": acceptance.actor.as_str(),
                "plan_fingerprint": acceptance.expected_plan,
                "commit_id": receipt.commit_id,
                "batch_id": acceptance.batch_id,
                "receipt": receipt_value,
            });
            let mut result = record.result.clone();
            result["status"] = json!("accepted");
            result["decision"] = decision;
            set_state(&tx, &record, "accepted", &result)?;
            insert_decision(
                &tx,
                &ChangeSetDecision {
                    decision_id: decision_id(&record, "accepted", &receipt.commit_id),
                    change_set_id: record.change_set_id.clone(),
                    version: record.version,
                    investigation_id: acceptance.investigation_id.clone(),
                    kind: "accepted".into(),
                    decided_by: acceptance.actor.as_str().to_owned(),
                    plan_fingerprint: Some(acceptance.expected_plan.clone()),
                    commit_id: Some(receipt.commit_id.clone()),
                    receipt: Some(decision_receipt),
                    batch_id: acceptance.batch_id.clone(),
                    reason: None,
                    decided_at: acceptance.decided_at.clone(),
                },
            )?;
            if let Some(ref draft_id) = origin_draft_id {
                crate::working_claims::mark_promoted_tx(
                    &tx,
                    draft_id,
                    &record.change_set_id,
                    record.version,
                    object_provenance.len().max(receipt.objects.len()),
                    false,
                    &acceptance.decided_at,
                )?;
            }
            crate::object_review::sync_review_states_after_accept_tx(
                &tx,
                &record.change_set_id,
                record.version,
                &receipt,
                &accepted_amendments,
                acceptance.actor.as_str(),
                &acceptance.decided_at,
            )?;
        }
        tx.commit()?;
        Ok(receipt)
    }

    /// Discards active `staged` or `blocked` versions. Pending dependents are
    /// discarded too when `cascade` (transitively, each with its own decision
    /// row naming the cause), otherwise they turn `blocked` with
    /// `dependency_discarded` (and their own dependents with
    /// `dependency_blocked`). Never touches the map.
    pub fn discard_change_sets(
        &mut self,
        investigation_id: &str,
        selections: &[ChangeSetSelectionRef],
        cascade: bool,
        decided_by: &str,
        reason: Option<&str>,
        decided_at: &str,
    ) -> Result<DiscardOutcome, SqliteStoreError> {
        if selections.is_empty() {
            return Err(conflict("empty_selection: 至少选择一个提案"));
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut outcome = DiscardOutcome::default();
        let mut roots = Vec::new();
        for selection in selections {
            let record = active_record(&tx, investigation_id, selection)?;
            if !matches!(record.state.as_str(), "staged" | "blocked") {
                return Err(conflict(format!(
                    "proposal_not_pending: {}@{} 当前为 {}，不能丢弃",
                    record.change_set_id, record.version, record.state
                )));
            }
            discard_record(&tx, &record, decided_by, reason, decided_at)?;
            roots.push((record.change_set_id.clone(), record.version));
            outcome
                .discarded
                .push(roots.last().cloned().expect("pushed"));
        }
        if cascade {
            let mut frontier = roots;
            while let Some(cause) = frontier.pop() {
                for dependent in pending_dependents(&tx, investigation_id, &cause)? {
                    let reason = format!("连带丢弃：依赖的 {}@{} 已丢弃", cause.0, cause.1);
                    discard_record(&tx, &dependent, decided_by, Some(&reason), decided_at)?;
                    let key = (dependent.change_set_id.clone(), dependent.version);
                    outcome.discarded.push(key.clone());
                    frontier.push(key);
                }
            }
        } else {
            let names = roots
                .iter()
                .map(|(id, v)| format!("{id}@{v}"))
                .collect::<Vec<_>>()
                .join("、");
            outcome.blocked = block_dependents(
                &tx,
                investigation_id,
                &roots,
                "dependency_discarded",
                &format!("依赖的 {names} 已被丢弃"),
            )?;
        }
        tx.commit()?;
        Ok(outcome)
    }

    /// Accepts a validated subset (or all) of review atoms in one `staged` version
    /// within a single `BEGIN IMMEDIATE` transaction (D16).
    ///
    /// When `split_successor` is `Some`, marks `v` as `accepted` (with partial
    /// decision metadata), inserts `v + 1` (`proposed_by = "system:split"`) as the
    /// active `staged` version of the same `change_set_id`, and re-targets pending
    /// downstream dependencies without blocking them (R5 split exception).
    pub fn accept_change_set_items<F>(
        &mut self,
        acceptance: &PartialAcceptRequest,
        plan: F,
    ) -> Result<CommitReceipt, SqliteStoreError>
    where
        F: FnOnce(&MapEditSnapshot) -> (ImpactPlan, Option<MapPatch<MapEditPayload>>),
    {
        if acceptance.accepted_refs.is_empty() {
            return Err(conflict("empty_selection: 至少选择一个条目"));
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let request = &acceptance.request;
        let request_json = serde_json::to_string(request)?;
        let replay: Option<(String, String, String)> = tx
            .query_row(
                "SELECT request_json, plan_fingerprint, receipt_json
                 FROM map_change_requests
                 WHERE request_id = ?1",
                [&request.request_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?;
        if let Some((stored, fingerprint, receipt)) = replay {
            if stored != request_json || fingerprint != acceptance.expected_plan {
                return Err(conflict("idempotency_conflict: request_id 已用于其他内容"));
            }
            return Ok(serde_json::from_str(&receipt)?);
        }

        let record = active_record(&tx, &acceptance.investigation_id, &acceptance.selection)?;
        if record.state != "staged" {
            return Err(conflict(format!(
                "proposal_not_staged: {}@{} 当前为 {}，不能接受",
                record.change_set_id, record.version, record.state
            )));
        }
        for (dep_cs, dep_ver) in &acceptance.required_upstream {
            let state = version_state(&tx, dep_cs, *dep_ver)?;
            if state.as_deref() != Some("accepted") {
                return Err(conflict(format!(
                    "dependency_not_accepted: 所选条目依赖的 {}@{} 尚未接受，请先处理上游提案",
                    dep_cs, dep_ver
                )));
            }
        }
        if let Some(successor) = &acceptance.split_successor
            && (successor.record.change_set_id != record.change_set_id
                || successor.record.version != record.version + 1
                || successor.record.investigation_id != record.investigation_id)
        {
            return Err(SqliteStoreError::InvalidSchema(
                "split successor must be the active next version of the same change set",
            ));
        }

        let current = crate::map_edit::snapshot(&tx)?;
        if current.base_commit != request.base_commit {
            return Err(conflict("base_commit_conflict: 地图已更新，请重新预览"));
        }
        let (impact, patch) = plan(&current);
        if impact.status != ImpactPlanStatus::Ready {
            return Err(conflict(format!(
                "change_blocked: {}",
                serde_json::to_string(&impact.diagnostics)?
            )));
        }
        if impact.plan_fingerprint != acceptance.expected_plan {
            return Err(conflict("plan_conflict: 影响预览已失效，请重新预览"));
        }
        let patch = patch.ok_or_else(|| conflict("missing_patch: 计划没有可写入的补丁"))?;
        patch.validate()?;
        if patch.author() != &acceptance.actor {
            return Err(conflict("actor_mismatch: 补丁作者与接受者不一致"));
        }
        let receipt = crate::map_edit::write_patch(
            &tx,
            &current,
            &patch,
            request,
            &acceptance.expected_plan,
            &acceptance.actor,
            &acceptance.time,
        )?;
        tx.execute(
            "INSERT INTO map_change_requests(request_id, request_json, plan_fingerprint, commit_id, receipt_json)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                request.request_id,
                request_json,
                acceptance.expected_plan,
                receipt.commit_id,
                serde_json::to_string(&receipt)?
            ],
        )?;

        let receipt_value = serde_json::to_value(&receipt)?;
        let split_to_version = acceptance
            .split_successor
            .as_ref()
            .map(|s| s.record.version);
        let partial = split_to_version.is_some();
        let accepted_id_set: BTreeSet<String> =
            acceptance.accepted_object_ids.iter().cloned().collect();
        let (decision_mode, object_provenance, accepted_amendments) =
            build_acceptance_provenance(&record, Some(&accepted_id_set), &receipt, false);
        let origin_draft_id = record
            .proposal
            .get("origin_draft_id")
            .and_then(Value::as_str)
            .map(str::to_owned);

        let mut decision_receipt = receipt_value.clone();
        if let Some(obj) = decision_receipt.as_object_mut() {
            obj.insert("decision_mode".into(), json!(decision_mode));
            obj.insert(
                "object_provenance".into(),
                Value::Object(object_provenance.clone()),
            );
            if let Some(ref draft_id) = origin_draft_id {
                obj.insert("origin_draft_id".into(), json!(draft_id));
            }
            obj.insert("accepted_refs".into(), json!(acceptance.accepted_refs));
            obj.insert(
                "accepted_object_ids".into(),
                json!(acceptance.accepted_object_ids),
            );
            if !accepted_amendments.is_empty() {
                obj.insert(
                    "user_amendments".into(),
                    Value::Object(accepted_amendments.clone()),
                );
            }
            if partial {
                obj.insert("partial".into(), json!(true));
                if let Some(successor) = &acceptance.split_successor {
                    obj.insert("remaining_refs".into(), json!(successor.remaining_refs));
                    obj.insert("split_to_version".into(), json!(successor.record.version));
                }
            }
        }

        let decision = json!({
            "kind": "accepted",
            "decision_mode": decision_mode,
            "origin_draft_id": origin_draft_id,
            "object_provenance": object_provenance,
            "user_amendments": if accepted_amendments.is_empty() {
                Value::Null
            } else {
                Value::Object(accepted_amendments.clone())
            },
            "partial": partial,
            "accepted_refs": acceptance.accepted_refs,
            "split_to_version": split_to_version,
            "decided_by": acceptance.actor.as_str(),
            "plan_fingerprint": acceptance.expected_plan,
            "commit_id": receipt.commit_id,
            "batch_id": Value::Null,
            "receipt": receipt_value,
        });
        let mut result = record.result.clone();
        result["status"] = json!("accepted");
        result["decision"] = decision;
        set_state(&tx, &record, "accepted", &result)?;
        insert_decision(
            &tx,
            &ChangeSetDecision {
                decision_id: decision_id(&record, "accepted", &receipt.commit_id),
                change_set_id: record.change_set_id.clone(),
                version: record.version,
                investigation_id: acceptance.investigation_id.clone(),
                kind: "accepted".into(),
                decided_by: acceptance.actor.as_str().to_owned(),
                plan_fingerprint: Some(acceptance.expected_plan.clone()),
                commit_id: Some(receipt.commit_id.clone()),
                receipt: Some(decision_receipt),
                batch_id: None,
                reason: None,
                decided_at: acceptance.decided_at.clone(),
            },
        )?;
        if let Some(ref draft_id) = origin_draft_id {
            crate::working_claims::mark_promoted_tx(
                &tx,
                draft_id,
                &record.change_set_id,
                record.version,
                acceptance.accepted_refs.len(),
                partial,
                &acceptance.decided_at,
            )?;
        }
        crate::object_review::sync_review_states_after_accept_tx(
            &tx,
            &record.change_set_id,
            record.version,
            &receipt,
            &accepted_amendments,
            acceptance.actor.as_str(),
            &acceptance.decided_at,
        )?;

        if let Some(successor) = &acceptance.split_successor {
            let mut next_record = successor.record.clone();
            next_record.base_commit = Some(receipt.commit_id.clone());
            if let Some(obj) = next_record.result.as_object_mut() {
                obj.insert("base_commit".into(), json!(receipt.commit_id));
            }
            insert_split_successor(
                &tx,
                &next_record,
                &successor.dependencies,
                &acceptance.decided_at,
            )?;
            retarget_dependents_after_partial_accept(
                &tx,
                &acceptance.investigation_id,
                &record.change_set_id,
                record.version,
                next_record.version,
                &successor.remaining_object_ids,
            )?;
        }

        tx.commit()?;
        Ok(receipt)
    }

    /// Rejects a subset (or all) of review atoms in one `staged` version (D17).
    ///
    /// * If `split_successor` is `None` (all atoms rejected), delegates to
    ///   [`Self::discard_change_sets`].
    /// * Otherwise marks `v` as `discarded` (with partial metadata), inserts
    ///   `v + 1` (`proposed_by = "system:split"`) as the active `staged` version,
    ///   re-targets downstream dependents whose referenced IDs all survived, and
    ///   cascades or blocks downstream dependents that referenced a rejected ID.
    pub fn reject_change_set_items(
        &mut self,
        rejection: &PartialRejectRequest,
    ) -> Result<PartialRejectOutcome, SqliteStoreError> {
        if rejection.rejected_refs.is_empty() {
            return Err(conflict("empty_selection: 至少选择一个条目"));
        }
        let Some(successor) = &rejection.split_successor else {
            let outcome = self.discard_change_sets(
                &rejection.investigation_id,
                std::slice::from_ref(&rejection.selection),
                rejection.cascade_external,
                &rejection.decided_by,
                rejection.reason.as_deref(),
                &rejection.decided_at,
            )?;
            let root = (
                rejection.selection.change_set_id.clone(),
                rejection.selection.version,
            );
            return Ok(PartialRejectOutcome {
                rejected_refs: rejection.rejected_refs.clone(),
                split_version: None,
                discarded_dependents: outcome
                    .discarded
                    .into_iter()
                    .filter(|key| key != &root)
                    .collect(),
                blocked_dependents: outcome.blocked,
            });
        };

        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let record = active_record(&tx, &rejection.investigation_id, &rejection.selection)?;
        if record.state != "staged" {
            return Err(conflict(format!(
                "proposal_not_staged: {}@{} 当前为 {}，不能按条目拒绝",
                record.change_set_id, record.version, record.state
            )));
        }
        if successor.record.change_set_id != record.change_set_id
            || successor.record.version != record.version + 1
            || successor.record.investigation_id != record.investigation_id
        {
            return Err(SqliteStoreError::InvalidSchema(
                "split successor must be the active next version of the same change set",
            ));
        }

        let mut result = record.result.clone();
        result["status"] = json!("discarded");
        result["decision"] = json!({
            "kind": "discarded",
            "decision_mode": "rejected",
            "partial": true,
            "rejected_refs": rejection.rejected_refs,
            "split_to_version": successor.record.version,
            "decided_by": rejection.decided_by,
            "reason": rejection.reason,
        });
        set_state(&tx, &record, "discarded", &result)?;
        insert_decision(
            &tx,
            &ChangeSetDecision {
                decision_id: decision_id(&record, "discarded", &rejection.decided_at),
                change_set_id: record.change_set_id.clone(),
                version: record.version,
                investigation_id: record.investigation_id.clone(),
                kind: "discarded".into(),
                decided_by: rejection.decided_by.clone(),
                plan_fingerprint: None,
                commit_id: None,
                receipt: Some(json!({
                    "decision_mode": "rejected",
                    "partial": true,
                    "rejected_refs": rejection.rejected_refs,
                    "rejected_object_ids": rejection.rejected_object_ids,
                    "remaining_refs": successor.remaining_refs,
                    "split_to_version": successor.record.version,
                })),
                batch_id: None,
                reason: rejection.reason.clone(),
                decided_at: rejection.decided_at.clone(),
            },
        )?;

        insert_split_successor(
            &tx,
            &successor.record,
            &successor.dependencies,
            &rejection.decided_at,
        )?;

        let (discarded_dependents, blocked_dependents) = handle_dependents_after_partial_reject(
            &tx,
            &rejection.investigation_id,
            &record.change_set_id,
            record.version,
            successor.record.version,
            &rejection.rejected_object_ids,
            rejection.cascade_external,
            &rejection.decided_by,
            &rejection.decided_at,
        )?;

        tx.commit()?;
        Ok(PartialRejectOutcome {
            rejected_refs: rejection.rejected_refs.clone(),
            split_version: Some(successor.record.version),
            discarded_dependents,
            blocked_dependents,
        })
    }

    /// Saves a validated user-amended `v + 1` version (`proposed_by = "user:amend"`)
    /// of an active `staged` proposal within one `BEGIN IMMEDIATE` transaction (R4).
    ///
    /// * Whitelist edits (`!identity_changed`) retarget all pending downstream
    ///   dependents cleanly onto `v + 1` while keeping them `staged`.
    /// * Identity-field edits on an unaccepted `create` item (`identity_changed`)
    ///   turn downstream dependents referencing `amended_object_id` (and their
    ///   transitive dependents) `blocked`, while retargeting untouched dependents.
    pub fn amend_change_set_version(
        &mut self,
        req: &AmendChangeSetRequest,
    ) -> Result<AmendChangeSetOutcome, SqliteStoreError> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let record = active_record(&tx, &req.investigation_id, &req.selection)?;
        if record.state != "staged" {
            return Err(conflict(format!(
                "proposal_not_staged: {}@{} 当前为 {}，不能直接修改",
                record.change_set_id, record.version, record.state
            )));
        }
        if req.successor.change_set_id != record.change_set_id
            || req.successor.version != record.version + 1
            || req.successor.investigation_id != record.investigation_id
            || req.successor.state != "staged"
        {
            return Err(SqliteStoreError::InvalidSchema(
                "user amendment successor must be the active staged next version",
            ));
        }

        tx.execute(
            "UPDATE proposed_change_set_versions
             SET state = 'superseded'
             WHERE change_set_id = ?1 AND version = ?2",
            params![record.change_set_id, record.version],
        )?;
        insert_split_successor(&tx, &req.successor, &req.dependencies, &req.amended_at)?;
        crate::inquiries::record_proposal_serves(
            &tx,
            &req.successor.change_set_id,
            &req.successor.investigation_id,
            &req.successor.proposal,
            &req.successor.proposed_by,
            &req.amended_at,
        )?;

        let mut retargeted_dependents = Vec::new();
        let mut affected_dependents = Vec::<ProposedChangeRecord>::new();
        for (dependent, referenced_ids) in pending_dependent_edges(
            &tx,
            &req.investigation_id,
            &record.change_set_id,
            record.version,
        )? {
            let touches_amended = req.identity_changed
                && !req.amended_object_id.is_empty()
                && referenced_ids.iter().any(|id| id == &req.amended_object_id);
            if touches_amended {
                affected_dependents.push(dependent);
            } else {
                tx.execute(
                    "DELETE FROM change_set_dependencies
                     WHERE dependent_change_set_id = ?1 AND dependent_version = ?2
                       AND depends_on_change_set_id = ?3 AND depends_on_version = ?4",
                    params![
                        dependent.change_set_id,
                        dependent.version,
                        record.change_set_id,
                        record.version,
                    ],
                )?;
                tx.execute(
                    "INSERT INTO change_set_dependencies
                     (dependent_change_set_id, dependent_version, depends_on_change_set_id,
                      depends_on_version, investigation_id, referenced_ids_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        dependent.change_set_id,
                        dependent.version,
                        record.change_set_id,
                        req.successor.version,
                        req.investigation_id,
                        serde_json::to_string(&referenced_ids)?,
                    ],
                )?;
                sync_result_dependencies(&tx, &req.investigation_id, &dependent)?;
                retargeted_dependents.push((dependent.change_set_id, dependent.version));
            }
        }

        let mut blocked_dependents = Vec::new();
        if !affected_dependents.is_empty() {
            let mut direct_keys = Vec::new();
            let cause_msg = format!(
                "依赖的 {}@{} 中对象 {} 的身份字段已被用户修改为 v{}；请重新确认或用 supersedes 更新",
                record.change_set_id, record.version, req.amended_object_id, req.successor.version
            );
            for dep in affected_dependents {
                let key = (dep.change_set_id.clone(), dep.version);
                let mut result = dep.result.clone();
                result["status"] = json!("blocked");
                let item = json!({
                    "debt_id": format!(
                        "validation:dependency_identity_amended:{}@{}",
                        record.change_set_id, record.version
                    ),
                    "kind": "validation",
                    "code": "dependency_identity_amended",
                    "local_ref": Value::Null,
                    "target_id": req.amended_object_id,
                    "message": cause_msg,
                });
                match result.get_mut("debts").and_then(Value::as_array_mut) {
                    Some(debts) => debts.push(item),
                    None => result["debts"] = json!([item]),
                }
                let diagnostic = json!({
                    "level": "error",
                    "code": "dependency_identity_amended",
                    "message": cause_msg,
                    "local_ref": Value::Null,
                    "target_id": req.amended_object_id,
                });
                match result.get_mut("diagnostics").and_then(Value::as_array_mut) {
                    Some(items) => items.push(diagnostic),
                    None => result["diagnostics"] = json!([diagnostic]),
                }
                set_state(&tx, &dep, "blocked", &result)?;
                blocked_dependents.push(key.clone());
                direct_keys.push(key);
            }
            let deeper = block_dependents(
                &tx,
                &req.investigation_id,
                &direct_keys,
                "dependency_blocked",
                "依赖的上游提案已因身份字段变更转为 blocked",
            )?;
            blocked_dependents.extend(deeper);
        }

        let proposal_fingerprint = req.successor.proposal_fingerprint().to_owned();
        let version = req.successor.version;
        tx.commit()?;
        Ok(AmendChangeSetOutcome {
            version,
            proposal_fingerprint,
            retargeted_dependents,
            blocked_dependents,
        })
    }

    /// Read-only preview of pending downstream dependents of `(change_set_id, version)`
    /// along with the referenced object IDs on each edge (used by `preview_amend_change_set_item`).
    pub fn pending_dependents_for(
        &self,
        investigation_id: &str,
        change_set_id: &str,
        version: i64,
    ) -> Result<Vec<(String, i64, Vec<String>)>, SqliteStoreError> {
        let mut statement = self.connection.prepare(
            "SELECT v.change_set_id, v.version, d.referenced_ids_json
             FROM change_set_dependencies d
             JOIN proposed_change_set_versions v
               ON v.change_set_id = d.dependent_change_set_id AND v.version = d.dependent_version
             JOIN proposed_change_sets s ON s.change_set_id = v.change_set_id
             WHERE d.investigation_id = ?1 AND d.depends_on_change_set_id = ?2
               AND d.depends_on_version = ?3 AND v.version = s.active_version
               AND v.state IN ('staged', 'blocked')
             ORDER BY v.created_at, v.change_set_id",
        )?;
        let rows =
            statement.query_map(params![investigation_id, change_set_id, version], |row| {
                let cs: String = row.get(0)?;
                let ver: i64 = row.get(1)?;
                let raw: String = row.get(2)?;
                let refs: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
                Ok((cs, ver, refs))
            })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Decisions of `investigation_id` with `rowid > after_rowid`, ordered oldest first
    /// (used to build incremental `mathscape.review_delta` context notes in R4).
    pub fn change_set_decisions_since(
        &self,
        investigation_id: &str,
        after_rowid: i64,
    ) -> Result<Vec<(i64, ChangeSetDecision)>, SqliteStoreError> {
        let mut statement = self.connection.prepare(
            "SELECT rowid, decision_id, change_set_id, version, investigation_id, kind,
                    decided_by, plan_fingerprint, commit_id, receipt_json, batch_id,
                    reason, decided_at
             FROM change_set_decisions
             WHERE investigation_id = ?1 AND rowid > ?2
             ORDER BY rowid ASC",
        )?;
        let rows = statement.query_map(params![investigation_id, after_rowid], |row| {
            let rowid: i64 = row.get(0)?;
            let receipt: Option<String> = row.get(9)?;
            Ok((
                rowid,
                ChangeSetDecision {
                    decision_id: row.get(1)?,
                    change_set_id: row.get(2)?,
                    version: row.get(3)?,
                    investigation_id: row.get(4)?,
                    kind: row.get(5)?,
                    decided_by: row.get(6)?,
                    plan_fingerprint: row.get(7)?,
                    commit_id: row.get(8)?,
                    receipt: receipt.and_then(|text| serde_json::from_str(&text).ok()),
                    batch_id: row.get(10)?,
                    reason: row.get(11)?,
                    decided_at: row.get(12)?,
                },
            ))
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Highest `rowid` in `change_set_decisions` for `investigation_id`, or `0`
    /// when no decisions exist yet (used to seed a newly created dialogue
    /// thread's `mathscape.review_delta` baseline so it skips already-archived
    /// historical decisions).
    pub fn latest_change_set_decision_rowid(
        &self,
        investigation_id: &str,
    ) -> Result<i64, SqliteStoreError> {
        let rowid: i64 = self.connection.query_row(
            "SELECT COALESCE(MAX(rowid), 0)
             FROM change_set_decisions
             WHERE investigation_id = ?1",
            params![investigation_id],
            |row| row.get(0),
        )?;
        Ok(rowid)
    }

    /// Most recent acceptance ownership provenance for an accepted map object (R4).
    /// Returns `None` if the object was never written through a change-set decision.
    pub fn map_object_ownership(
        &self,
        object_id: &str,
    ) -> Result<Option<ObjectOwnership>, SqliteStoreError> {
        let mut statement = self.connection.prepare(
            "SELECT change_set_id, version, decided_by, decided_at, batch_id, receipt_json
             FROM change_set_decisions
             WHERE kind = 'accepted'
             ORDER BY rowid DESC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
            ))
        })?;
        for row in rows {
            let (change_set_id, version, decided_by, decided_at, batch_id, receipt_raw) = row?;
            let Some(receipt) = receipt_raw.and_then(|t| serde_json::from_str::<Value>(&t).ok())
            else {
                continue;
            };
            if let Some(mode) = receipt
                .pointer("/object_provenance")
                .and_then(Value::as_object)
                .and_then(|map| map.get(object_id))
                .and_then(Value::as_str)
            {
                let amended_fields = receipt
                    .pointer("/user_amendments")
                    .and_then(Value::as_object)
                    .and_then(|map| map.get(object_id))
                    .and_then(|entry| entry.get("diffs"))
                    .and_then(Value::as_array)
                    .map(|diffs| {
                        diffs
                            .iter()
                            .filter_map(|d| {
                                d.get("field").and_then(Value::as_str).map(str::to_owned)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let origin_draft = receipt
                    .get("origin_draft_id")
                    .and_then(Value::as_str)
                    .and_then(|cid| self.origin_draft_provenance(cid).ok().flatten());
                let agent_review = self
                    .get_active_object_review_state(object_id)
                    .ok()
                    .flatten()
                    .map(|rec| rec.to_domain());
                return Ok(Some(ObjectOwnership {
                    decision_mode: mode.to_owned(),
                    change_set_id,
                    version,
                    decided_by,
                    decided_at,
                    amended_fields,
                    origin_draft,
                    agent_review,
                }));
            }
            // Backwards-compatible fallback for decisions recorded before R4.
            let in_objects = receipt
                .get("objects")
                .and_then(Value::as_array)
                .is_some_and(|items| {
                    items
                        .iter()
                        .any(|o| o.get("object_id").and_then(Value::as_str) == Some(object_id))
                });
            if in_objects {
                let decision_mode = if batch_id.is_some() {
                    "batch_accepted"
                } else {
                    "accepted_as_proposed"
                };
                let origin_draft = receipt
                    .get("origin_draft_id")
                    .and_then(Value::as_str)
                    .and_then(|cid| self.origin_draft_provenance(cid).ok().flatten());
                let agent_review = self
                    .get_active_object_review_state(object_id)
                    .ok()
                    .flatten()
                    .map(|rec| rec.to_domain());
                return Ok(Some(ObjectOwnership {
                    decision_mode: decision_mode.to_owned(),
                    change_set_id,
                    version,
                    decided_by,
                    decided_at,
                    amended_fields: Vec::new(),
                    origin_draft,
                    agent_review,
                }));
            }
        }
        Ok(None)
    }

    /// Returns all accepted map objects that carry recorded user amendments across
    /// accepted decisions (used by `propose_changes` for D18 `overrides_user_amendment`).
    pub fn user_amended_accepted_objects(
        &self,
    ) -> Result<BTreeMap<String, AcceptedUserAmendment>, SqliteStoreError> {
        let mut statement = self.connection.prepare(
            "SELECT change_set_id, version, decided_at, receipt_json
             FROM change_set_decisions
             WHERE kind = 'accepted' AND receipt_json IS NOT NULL
             ORDER BY rowid ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        let mut out = BTreeMap::<String, AcceptedUserAmendment>::new();
        for row in rows {
            let (change_set_id, version, decided_at, receipt_raw) = row?;
            let Ok(receipt) = serde_json::from_str::<Value>(&receipt_raw) else {
                continue;
            };
            let Some(amendments) = receipt.get("user_amendments").and_then(Value::as_object) else {
                continue;
            };
            for (object_id, entry) in amendments {
                let kind = entry
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let fields: Vec<String> = entry
                    .get("diffs")
                    .and_then(Value::as_array)
                    .map(|diffs| {
                        diffs
                            .iter()
                            .filter_map(|d| {
                                d.get("field").and_then(Value::as_str).map(str::to_owned)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if fields.is_empty() {
                    continue;
                }
                out.entry(object_id.clone())
                    .and_modify(|existing| {
                        existing.change_set_id = change_set_id.clone();
                        existing.version = version;
                        existing.decided_at = decided_at.clone();
                        if existing.kind.is_empty() {
                            existing.kind = kind.clone();
                        }
                        for f in &fields {
                            if !existing.amended_fields.contains(f) {
                                existing.amended_fields.push(f.clone());
                            }
                        }
                    })
                    .or_insert(AcceptedUserAmendment {
                        object_id: object_id.clone(),
                        kind,
                        change_set_id: change_set_id.clone(),
                        version,
                        decided_at: decided_at.clone(),
                        amended_fields: fields,
                    });
            }
        }
        Ok(out)
    }
}

fn build_acceptance_provenance(
    record: &ProposedChangeRecord,
    accepted_object_ids: Option<&BTreeSet<String>>,
    receipt: &CommitReceipt,
    is_batch: bool,
) -> (String, Map<String, Value>, Map<String, Value>) {
    let empty_map = Map::new();
    let user_amendments = record
        .result
        .get("user_amendments")
        .and_then(Value::as_object)
        .unwrap_or(&empty_map);

    let committed_ids: BTreeSet<&str> = receipt
        .objects
        .iter()
        .map(|o| o.object_id.as_str())
        .collect();
    let mut touched = BTreeSet::<String>::new();
    if let Some(ids) = accepted_object_ids {
        touched.extend(ids.iter().cloned());
    } else {
        if let Some(staged) = record.result.get("staged_ids").and_then(Value::as_object) {
            for id in staged.values().filter_map(Value::as_str) {
                if committed_ids.is_empty() || committed_ids.contains(id) {
                    touched.insert(id.to_owned());
                }
            }
        }
        for key in ["proposed_objects", "proposed_relations"] {
            for item in record
                .proposal
                .get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(tid) = item.get("target_id").and_then(Value::as_str)
                    && (committed_ids.is_empty() || committed_ids.contains(tid))
                {
                    touched.insert(tid.to_owned());
                }
            }
        }
    }

    let mut object_provenance = Map::new();
    let mut accepted_amendments = Map::new();
    for oid in &touched {
        if let Some(amend) = user_amendments.get(oid) {
            object_provenance.insert(oid.clone(), json!("accepted_with_amendment"));
            accepted_amendments.insert(oid.clone(), amend.clone());
        } else if is_batch {
            object_provenance.insert(oid.clone(), json!("batch_accepted"));
        } else {
            object_provenance.insert(oid.clone(), json!("accepted_as_proposed"));
        }
    }
    let decision_mode = if !accepted_amendments.is_empty() {
        "accepted_with_amendment"
    } else if is_batch {
        "batch_accepted"
    } else {
        "accepted_as_proposed"
    };
    (
        decision_mode.to_owned(),
        object_provenance,
        accepted_amendments,
    )
}

fn active_record(
    tx: &Transaction<'_>,
    investigation_id: &str,
    selection: &ChangeSetSelectionRef,
) -> Result<ProposedChangeRecord, SqliteStoreError> {
    let record = tx
        .query_row(
            SELECT_PROPOSED_CHANGE_LATEST,
            params![investigation_id, selection.change_set_id],
            row_to_record,
        )
        .optional()?
        .ok_or_else(|| {
            conflict(format!(
                "proposal_not_found: {} 不存在或不属于当前调查",
                selection.change_set_id
            ))
        })?;
    if record.version != selection.version {
        return Err(conflict(format!(
            "proposal_stale: {} 的活动版本是 v{}，不是 v{}；请刷新",
            record.change_set_id, record.version, selection.version
        )));
    }
    if record.proposal_fingerprint() != selection.proposal_fingerprint {
        return Err(conflict(format!(
            "proposal_fingerprint_mismatch: {}@{} 的提案指纹已变化；请刷新",
            record.change_set_id, record.version
        )));
    }
    Ok(record)
}

fn version_state(
    tx: &Transaction<'_>,
    change_set_id: &str,
    version: i64,
) -> Result<Option<String>, SqliteStoreError> {
    tx.query_row(
        "SELECT state FROM proposed_change_set_versions WHERE change_set_id = ?1 AND version = ?2",
        params![change_set_id, version],
        |row| row.get(0),
    )
    .optional()
    .map_err(Into::into)
}

fn set_state(
    tx: &Transaction<'_>,
    record: &ProposedChangeRecord,
    state: &str,
    result: &Value,
) -> Result<(), SqliteStoreError> {
    tx.execute(
        "UPDATE proposed_change_set_versions SET state = ?3, result_json = ?4
         WHERE change_set_id = ?1 AND version = ?2",
        params![
            record.change_set_id,
            record.version,
            state,
            serde_json::to_string(result)?
        ],
    )?;
    Ok(())
}

fn insert_decision(
    tx: &Transaction<'_>,
    decision: &ChangeSetDecision,
) -> Result<(), SqliteStoreError> {
    tx.execute(
        "INSERT INTO change_set_decisions
         (decision_id, change_set_id, version, investigation_id, kind, decided_by,
          plan_fingerprint, commit_id, receipt_json, batch_id, reason, decided_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            decision.decision_id,
            decision.change_set_id,
            decision.version,
            decision.investigation_id,
            decision.kind,
            decision.decided_by,
            decision.plan_fingerprint,
            decision.commit_id,
            decision
                .receipt
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?,
            decision.batch_id,
            decision.reason,
            decision.decided_at,
        ],
    )?;
    Ok(())
}

fn decision_id(record: &ProposedChangeRecord, kind: &str, salt: &str) -> String {
    use sha2::{Digest, Sha256};
    let bytes = serde_json::to_vec(&(
        "change-set-decision-1",
        &record.change_set_id,
        record.version,
        kind,
        salt,
    ))
    .expect("serializable decision identity");
    format!("mathscape:change-set-decision/{:x}", Sha256::digest(bytes))
}

fn discard_record(
    tx: &Transaction<'_>,
    record: &ProposedChangeRecord,
    decided_by: &str,
    reason: Option<&str>,
    decided_at: &str,
) -> Result<(), SqliteStoreError> {
    let mut rejected_refs = Vec::<String>::new();
    let mut rejected_object_ids = BTreeSet::<String>::new();
    let staged_ids = record.result.get("staged_ids").and_then(Value::as_object);
    for key in ["proposed_objects", "proposed_relations"] {
        for item in record
            .proposal
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if item.get("kind").and_then(Value::as_str) == Some("source_span") {
                continue;
            }
            if let Some(local_ref) = item.get("local_ref").and_then(Value::as_str) {
                rejected_refs.push(local_ref.to_owned());
                if let Some(id) = item.get("target_id").and_then(Value::as_str).or_else(|| {
                    staged_ids
                        .and_then(|m| m.get(local_ref))
                        .and_then(Value::as_str)
                }) {
                    rejected_object_ids.insert(id.to_owned());
                }
            }
        }
    }
    let mut result = record.result.clone();
    result["status"] = json!("discarded");
    result["decision"] = json!({
        "kind": "discarded",
        "decision_mode": "rejected",
        "decided_by": decided_by,
        "reason": reason,
    });
    set_state(tx, record, "discarded", &result)?;
    insert_decision(
        tx,
        &ChangeSetDecision {
            decision_id: decision_id(record, "discarded", decided_at),
            change_set_id: record.change_set_id.clone(),
            version: record.version,
            investigation_id: record.investigation_id.clone(),
            kind: "discarded".into(),
            decided_by: decided_by.to_owned(),
            plan_fingerprint: None,
            commit_id: None,
            receipt: Some(json!({
                "decision_mode": "rejected",
                "partial": false,
                "rejected_refs": rejected_refs,
                "rejected_object_ids": rejected_object_ids,
            })),
            batch_id: None,
            reason: reason.map(str::to_owned),
            decided_at: decided_at.to_owned(),
        },
    )
}

/// Active staged/blocked versions that directly depend on `cause`.
fn pending_dependents(
    tx: &Transaction<'_>,
    investigation_id: &str,
    cause: &(String, i64),
) -> Result<Vec<ProposedChangeRecord>, SqliteStoreError> {
    let mut statement = tx.prepare(
        "SELECT v.change_set_id, v.version, v.investigation_id, v.round_id,
                v.generation, v.request_id, v.request_fingerprint, v.proposal_json,
                v.result_json, v.state, v.base_commit, v.created_at, v.proposed_by
         FROM change_set_dependencies d
         JOIN proposed_change_set_versions v
           ON v.change_set_id = d.dependent_change_set_id AND v.version = d.dependent_version
         JOIN proposed_change_sets s ON s.change_set_id = v.change_set_id
         WHERE d.investigation_id = ?1 AND d.depends_on_change_set_id = ?2
           AND d.depends_on_version = ?3 AND v.version = s.active_version
           AND v.state IN ('staged', 'blocked')
         ORDER BY v.created_at, v.change_set_id",
    )?;
    let rows = statement.query_map(params![investigation_id, cause.0, cause.1], row_to_record)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

/// Turns every pending transitive dependent of `roots` `blocked`. Direct
/// dependents get `code`; deeper ones get `dependency_blocked`. Each gets a
/// validation debt and an error diagnostic; content and fingerprint are kept.
fn block_dependents(
    tx: &Transaction<'_>,
    investigation_id: &str,
    roots: &[(String, i64)],
    code: &str,
    message: &str,
) -> Result<Vec<(String, i64)>, SqliteStoreError> {
    let mut blocked = Vec::new();
    let mut seen = BTreeSet::<(String, i64)>::new();
    let mut frontier: Vec<((String, i64), String, String)> = roots
        .iter()
        .map(|root| (root.clone(), code.to_owned(), message.to_owned()))
        .collect();
    while let Some((cause, code, message)) = frontier.pop() {
        for dependent in pending_dependents(tx, investigation_id, &cause)? {
            let key = (dependent.change_set_id.clone(), dependent.version);
            if !seen.insert(key.clone()) {
                continue;
            }
            let mut result = dependent.result.clone();
            result["status"] = json!("blocked");
            let item = json!({
                "debt_id": format!("validation:{code}:{}@{}", cause.0, cause.1),
                "kind": "validation",
                "code": code,
                "local_ref": Value::Null,
                "target_id": cause.0,
                "message": message,
            });
            match result.get_mut("debts").and_then(Value::as_array_mut) {
                Some(debts) => debts.push(item),
                None => result["debts"] = json!([item]),
            }
            let diagnostic = json!({
                "level": "error", "code": code, "message": message, "local_ref": Value::Null
            });
            match result.get_mut("diagnostics").and_then(Value::as_array_mut) {
                Some(items) => items.push(diagnostic),
                None => result["diagnostics"] = json!([diagnostic]),
            }
            set_state(tx, &dependent, "blocked", &result)?;
            blocked.push(key.clone());
            frontier.push((
                key.clone(),
                "dependency_blocked".to_owned(),
                format!("依赖的 {}@{} 已转为 blocked", key.0, key.1),
            ));
        }
    }
    Ok(blocked)
}

fn dependencies_of(
    connection: &rusqlite::Connection,
    investigation_id: &str,
    change_set_id: &str,
    version: i64,
) -> Result<Vec<ChangeSetDependency>, SqliteStoreError> {
    let mut statement = connection.prepare(
        "SELECT dependent_change_set_id, dependent_version,
                depends_on_change_set_id, depends_on_version, investigation_id,
                referenced_ids_json
         FROM change_set_dependencies
         WHERE investigation_id = ?1 AND dependent_change_set_id = ?2
           AND dependent_version = ?3
         ORDER BY depends_on_change_set_id, depends_on_version",
    )?;
    let rows = statement.query_map(params![investigation_id, change_set_id, version], |row| {
        dependency_from_row(row)
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

fn list_versions(
    connection: &rusqlite::Connection,
    investigation_id: &str,
    pending_only: bool,
) -> Result<Vec<PendingChangeSet>, SqliteStoreError> {
    let sql = if pending_only {
        "SELECT v.change_set_id, v.version, v.investigation_id, v.round_id,
                v.generation, v.request_id, v.request_fingerprint, v.proposal_json,
                v.result_json, v.state, v.base_commit, v.created_at, v.proposed_by
         FROM proposed_change_set_versions v
         JOIN proposed_change_sets s ON s.change_set_id = v.change_set_id
         WHERE v.investigation_id = ?1 AND v.version = s.active_version
           AND v.state IN ('staged', 'blocked')
         ORDER BY v.created_at, v.change_set_id"
    } else {
        "SELECT change_set_id, version, investigation_id, round_id,
                generation, request_id, request_fingerprint, proposal_json,
                result_json, state, base_commit, created_at, proposed_by
         FROM proposed_change_set_versions
         WHERE investigation_id = ?1
         ORDER BY created_at, change_set_id, version"
    };
    let mut statement = connection.prepare(sql)?;
    let records = statement
        .query_map([investigation_id], row_to_record)?
        .collect::<Result<Vec<_>, _>>()?;
    let mut by_dependent = BTreeMap::<(String, i64), Vec<ChangeSetDependency>>::new();
    let mut statement = connection.prepare(
        "SELECT dependent_change_set_id, dependent_version,
                depends_on_change_set_id, depends_on_version, investigation_id,
                referenced_ids_json
         FROM change_set_dependencies WHERE investigation_id = ?1
         ORDER BY depends_on_change_set_id, depends_on_version",
    )?;
    for dependency in statement.query_map([investigation_id], dependency_from_row)? {
        let dependency = dependency?;
        by_dependent
            .entry((
                dependency.dependent_change_set_id.clone(),
                dependency.dependent_version,
            ))
            .or_default()
            .push(dependency);
    }
    Ok(records
        .into_iter()
        .map(|record| PendingChangeSet {
            dependencies: by_dependent
                .remove(&(record.change_set_id.clone(), record.version))
                .unwrap_or_default(),
            record,
        })
        .collect())
}

fn dependency_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ChangeSetDependency> {
    let referenced: String = row.get(5)?;
    Ok(ChangeSetDependency {
        dependent_change_set_id: row.get(0)?,
        dependent_version: row.get(1)?,
        depends_on_change_set_id: row.get(2)?,
        depends_on_version: row.get(3)?,
        investigation_id: row.get(4)?,
        referenced_ids: serde_json::from_str(&referenced).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                5,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
    })
}

const SELECT_PROPOSED_CHANGE: &str =
    "SELECT change_set_id, version, investigation_id, round_id, generation,
            request_id, request_fingerprint, proposal_json, result_json,
            state, base_commit, created_at, proposed_by
     FROM proposed_change_set_versions
     WHERE investigation_id = ?1 AND request_id = ?2";

const SELECT_PROPOSED_CHANGE_BY_VERSION: &str =
    "SELECT change_set_id, version, investigation_id, round_id, generation,
            request_id, request_fingerprint, proposal_json, result_json,
            state, base_commit, created_at, proposed_by
     FROM proposed_change_set_versions
     WHERE investigation_id = ?1 AND change_set_id = ?2 AND version = ?3";

const SELECT_PROPOSED_CHANGE_LATEST: &str =
    "SELECT v.change_set_id, v.version, v.investigation_id, v.round_id, v.generation,
            v.request_id, v.request_fingerprint, v.proposal_json, v.result_json,
            v.state, v.base_commit, v.created_at, v.proposed_by
     FROM proposed_change_set_versions v
     JOIN proposed_change_sets s ON s.change_set_id = v.change_set_id
     WHERE v.investigation_id = ?1 AND v.change_set_id = ?2
       AND v.version = s.active_version";

fn row_to_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProposedChangeRecord> {
    let proposal_json: String = row.get(7)?;
    let result_json: String = row.get(8)?;
    Ok(ProposedChangeRecord {
        change_set_id: row.get(0)?,
        version: row.get(1)?,
        investigation_id: row.get(2)?,
        round_id: row.get(3)?,
        generation: row.get(4)?,
        request_id: row.get(5)?,
        request_fingerprint: row.get(6)?,
        proposal: serde_json::from_str(&proposal_json).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                7,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
        result: serde_json::from_str(&result_json).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                8,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
        state: row.get(9)?,
        base_commit: row.get(10)?,
        created_at: row.get(11)?,
        proposed_by: row.get(12)?,
    })
}

fn insert_split_successor(
    tx: &Transaction<'_>,
    record: &ProposedChangeRecord,
    dependencies: &[ChangeSetDependency],
    updated_at: &str,
) -> Result<(), SqliteStoreError> {
    tx.execute(
        "UPDATE proposed_change_sets
         SET active_version = ?3, updated_at = ?4
         WHERE change_set_id = ?1 AND investigation_id = ?2",
        params![
            record.change_set_id,
            record.investigation_id,
            record.version,
            updated_at,
        ],
    )?;
    tx.execute(
        "INSERT INTO proposed_change_set_versions
         (change_set_id, version, investigation_id, round_id, generation,
          request_id, request_fingerprint, proposal_json, result_json,
          state, base_commit, created_at, proposed_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            record.change_set_id,
            record.version,
            record.investigation_id,
            record.round_id,
            record.generation,
            record.request_id,
            record.request_fingerprint,
            serde_json::to_string(&record.proposal)?,
            serde_json::to_string(&record.result)?,
            record.state,
            record.base_commit,
            record.created_at,
            record.proposed_by,
        ],
    )?;
    for dependency in dependencies {
        if dependency.dependent_change_set_id != record.change_set_id
            || dependency.dependent_version != record.version
            || dependency.investigation_id != record.investigation_id
        {
            return Err(SqliteStoreError::InvalidSchema(
                "split successor dependency row does not belong to the inserted version",
            ));
        }
        tx.execute(
            "INSERT INTO change_set_dependencies
             (dependent_change_set_id, dependent_version, depends_on_change_set_id,
              depends_on_version, investigation_id, referenced_ids_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                dependency.dependent_change_set_id,
                dependency.dependent_version,
                dependency.depends_on_change_set_id,
                dependency.depends_on_version,
                dependency.investigation_id,
                serde_json::to_string(&dependency.referenced_ids)?,
            ],
        )?;
    }
    Ok(())
}

/// Active staged/blocked dependents of `(change_set_id, version)` along with the
/// `referenced_ids` of that specific dependency edge.
fn pending_dependent_edges(
    tx: &Transaction<'_>,
    investigation_id: &str,
    change_set_id: &str,
    version: i64,
) -> Result<Vec<(ProposedChangeRecord, Vec<String>)>, SqliteStoreError> {
    let mut statement = tx.prepare(
        "SELECT v.change_set_id, v.version, v.investigation_id, v.round_id,
                v.generation, v.request_id, v.request_fingerprint, v.proposal_json,
                v.result_json, v.state, v.base_commit, v.created_at, v.proposed_by,
                d.referenced_ids_json
         FROM change_set_dependencies d
         JOIN proposed_change_set_versions v
           ON v.change_set_id = d.dependent_change_set_id AND v.version = d.dependent_version
         JOIN proposed_change_sets s ON s.change_set_id = v.change_set_id
         WHERE d.investigation_id = ?1 AND d.depends_on_change_set_id = ?2
           AND d.depends_on_version = ?3 AND v.version = s.active_version
           AND v.state IN ('staged', 'blocked')
         ORDER BY v.created_at, v.change_set_id",
    )?;
    let rows = statement.query_map(params![investigation_id, change_set_id, version], |row| {
        let record = row_to_record(row)?;
        let raw_refs: String = row.get(13)?;
        let refs: Vec<String> = serde_json::from_str(&raw_refs).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                13,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?;
        Ok((record, refs))
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

fn sync_result_dependencies(
    tx: &Transaction<'_>,
    investigation_id: &str,
    record: &ProposedChangeRecord,
) -> Result<(), SqliteStoreError> {
    let deps = dependencies_of(tx, investigation_id, &record.change_set_id, record.version)?;
    let mut result = record.result.clone();
    result["dependencies"] = Value::Array(
        deps.iter()
            .map(|dep| {
                json!({
                    "change_set_id": dep.depends_on_change_set_id,
                    "version": dep.depends_on_version,
                    "referenced_ids": dep.referenced_ids,
                })
            })
            .collect(),
    );
    set_state(tx, record, &record.state, &result)
}

/// D16 R5 split exception: re-target pending downstream dependencies from
/// `(cs_id, old_version)` onto `(cs_id, new_version)` for any referenced IDs
/// that remain staged in `new_version`, keeping already-accepted IDs on
/// `old_version` (whose state is now `accepted`). Never blocks downstream.
fn retarget_dependents_after_partial_accept(
    tx: &Transaction<'_>,
    investigation_id: &str,
    change_set_id: &str,
    old_version: i64,
    new_version: i64,
    remaining_object_ids: &BTreeSet<String>,
) -> Result<(), SqliteStoreError> {
    for (dependent, referenced_ids) in
        pending_dependent_edges(tx, investigation_id, change_set_id, old_version)?
    {
        let still_staged: Vec<String> = referenced_ids
            .iter()
            .filter(|id| remaining_object_ids.contains(id.as_str()))
            .cloned()
            .collect();
        if still_staged.is_empty() {
            // Everything this dependent referenced was accepted into head in `old_version`.
            continue;
        }
        let now_accepted: Vec<String> = referenced_ids
            .iter()
            .filter(|id| !remaining_object_ids.contains(id.as_str()))
            .cloned()
            .collect();
        if now_accepted.is_empty() {
            tx.execute(
                "DELETE FROM change_set_dependencies
                 WHERE dependent_change_set_id = ?1 AND dependent_version = ?2
                   AND depends_on_change_set_id = ?3 AND depends_on_version = ?4",
                params![
                    dependent.change_set_id,
                    dependent.version,
                    change_set_id,
                    old_version,
                ],
            )?;
        } else {
            tx.execute(
                "UPDATE change_set_dependencies
                 SET referenced_ids_json = ?5
                 WHERE dependent_change_set_id = ?1 AND dependent_version = ?2
                   AND depends_on_change_set_id = ?3 AND depends_on_version = ?4",
                params![
                    dependent.change_set_id,
                    dependent.version,
                    change_set_id,
                    old_version,
                    serde_json::to_string(&now_accepted)?,
                ],
            )?;
        }
        tx.execute(
            "INSERT INTO change_set_dependencies
             (dependent_change_set_id, dependent_version, depends_on_change_set_id,
              depends_on_version, investigation_id, referenced_ids_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                dependent.change_set_id,
                dependent.version,
                change_set_id,
                new_version,
                investigation_id,
                serde_json::to_string(&still_staged)?,
            ],
        )?;
        sync_result_dependencies(tx, investigation_id, &dependent)?;
    }
    Ok(())
}

/// After partial reject splits surviving items into `new_version`:
/// - Downstream dependents whose referenced IDs all survived re-target cleanly
///   onto `new_version` without becoming `blocked`.
/// - Downstream dependents that referenced any rejected ID are cascaded
///   (`discarded`) or turned `blocked` (`dependency_discarded`) along with
///   their own transitive dependents.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn handle_dependents_after_partial_reject(
    tx: &Transaction<'_>,
    investigation_id: &str,
    change_set_id: &str,
    old_version: i64,
    new_version: i64,
    rejected_object_ids: &BTreeSet<String>,
    cascade_external: bool,
    decided_by: &str,
    decided_at: &str,
) -> Result<(Vec<(String, i64)>, Vec<(String, i64)>), SqliteStoreError> {
    let mut affected = Vec::<ProposedChangeRecord>::new();
    for (dependent, referenced_ids) in
        pending_dependent_edges(tx, investigation_id, change_set_id, old_version)?
    {
        if referenced_ids
            .iter()
            .any(|id| rejected_object_ids.contains(id.as_str()))
        {
            affected.push(dependent);
        } else {
            tx.execute(
                "DELETE FROM change_set_dependencies
                 WHERE dependent_change_set_id = ?1 AND dependent_version = ?2
                   AND depends_on_change_set_id = ?3 AND depends_on_version = ?4",
                params![
                    dependent.change_set_id,
                    dependent.version,
                    change_set_id,
                    old_version,
                ],
            )?;
            tx.execute(
                "INSERT INTO change_set_dependencies
                 (dependent_change_set_id, dependent_version, depends_on_change_set_id,
                  depends_on_version, investigation_id, referenced_ids_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    dependent.change_set_id,
                    dependent.version,
                    change_set_id,
                    new_version,
                    investigation_id,
                    serde_json::to_string(&referenced_ids)?,
                ],
            )?;
            sync_result_dependencies(tx, investigation_id, &dependent)?;
        }
    }

    if affected.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }

    if cascade_external {
        let mut discarded = Vec::new();
        let mut seen = BTreeSet::<(String, i64)>::new();
        let mut frontier = Vec::<(String, i64)>::new();
        for dep in affected {
            let key = (dep.change_set_id.clone(), dep.version);
            if !seen.insert(key.clone()) {
                continue;
            }
            let reason = format!(
                "连带丢弃：依赖的 {}@{} 中部分对象已被拒绝",
                change_set_id, old_version
            );
            discard_record(tx, &dep, decided_by, Some(&reason), decided_at)?;
            discarded.push(key.clone());
            frontier.push(key);
        }
        while let Some(cause) = frontier.pop() {
            for dependent in pending_dependents(tx, investigation_id, &cause)? {
                let key = (dependent.change_set_id.clone(), dependent.version);
                if !seen.insert(key.clone()) {
                    continue;
                }
                let reason = format!("连带丢弃：依赖的 {}@{} 已丢弃", cause.0, cause.1);
                discard_record(tx, &dependent, decided_by, Some(&reason), decided_at)?;
                discarded.push(key.clone());
                frontier.push(key);
            }
        }
        Ok((discarded, Vec::new()))
    } else {
        let mut blocked = Vec::new();
        let mut direct_keys = Vec::new();
        let cause_msg = format!(
            "依赖的 {}@{} 中部分对象已被拒绝",
            change_set_id, old_version
        );
        for dep in affected {
            let key = (dep.change_set_id.clone(), dep.version);
            let mut result = dep.result.clone();
            result["status"] = json!("blocked");
            let item = json!({
                "debt_id": format!("validation:dependency_discarded:{}@{}", change_set_id, old_version),
                "kind": "validation",
                "code": "dependency_discarded",
                "local_ref": Value::Null,
                "target_id": change_set_id,
                "message": cause_msg,
            });
            match result.get_mut("debts").and_then(Value::as_array_mut) {
                Some(debts) => debts.push(item),
                None => result["debts"] = json!([item]),
            }
            let diagnostic = json!({
                "level": "error",
                "code": "dependency_discarded",
                "message": cause_msg,
                "local_ref": Value::Null,
            });
            match result.get_mut("diagnostics").and_then(Value::as_array_mut) {
                Some(items) => items.push(diagnostic),
                None => result["diagnostics"] = json!([diagnostic]),
            }
            set_state(tx, &dep, "blocked", &result)?;
            blocked.push(key.clone());
            direct_keys.push(key);
        }
        let deeper = block_dependents(
            tx,
            investigation_id,
            &direct_keys,
            "dependency_blocked",
            "依赖的上游提案已转为 blocked",
        )?;
        blocked.extend(deeper);
        Ok((Vec::new(), blocked))
    }
}
