//! Desktop-only review and commit commands for Phase2 staged proposals.
//!
//! Agent processes never receive these commands. They only create immutable
//! staged versions through MCP; this module binds a user decision to the
//! proposal fingerprints and a plan computed against the *current* head.
//!
//! * Every command names an investigation; it must be the window's own
//!   (`sandbox:{session}` of the bound sandbox) or a live sandbox session's,
//!   whose isolated copy is then the workspace. Anything else is refused.
//! * Accepting one or several versions is always one `UserChangeRequest`
//!   (topological order, SourceSpan creations deduplicated), one plan
//!   fingerprint and one map commit: [`SqliteArtifactStore::accept_change_sets`]
//!   does the write, the decisions and the state changes in one
//!   `BEGIN IMMEDIATE` transaction. Unselected versions stay `staged`.
//!   Accepting never raises Trust and is not a statement of correctness.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mathscape_domain::{
    ActorRef, CommitReceipt, ImpactItem, ImpactPlan, Timestamp, UserChangeOperation,
    UserChangeRequest,
};
use mathscape_mcp::investigation::{
    WORKSPACE_INVESTIGATION_ID, dialogue_investigation_id, record_operations,
    sandbox_investigation_id, staged_change_sets,
};
use mathscape_mcp::tools::validate_proposal_amendment;
use mathscape_orchestrator::change_set_plan::{
    ChangeSetKey, StagedChangeSet, combined_operations, ordered_selection,
    staged_dependency_closure,
};
use mathscape_orchestrator::map_edit::plan_map_change_over_head;
use mathscape_orchestrator::review_atoms::{
    AmendedFieldDiff, ItemAmendmentSummary, PartialAcceptPlan, ReviewAtom, SYSTEM_SPLIT_ACTOR,
    SplitVersionSpec, apply_item_amendment_to_proposal, derive_review_atoms, merge_user_amendments,
    plan_partial_accept, plan_partial_reject,
};
use mathscape_store_sqlite::{
    AmendChangeSetRequest, ChangeSetAcceptance, ChangeSetDependency, ChangeSetSelectionRef,
    PartialAcceptRequest, PartialRejectRequest, PendingChangeSet, ProposedChangeRecord,
    SplitSuccessor, SqliteArtifactStore,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tauri::State;

use crate::DesktopState;
use crate::change_set_anchors::{
    AnchorContext, AnchorView, ChangeSetSnapshot, change_set_snapshot,
};
use crate::sandbox::SandboxState;

const ACTOR: &str = "mathscape-desktop-user";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct ChangeSetSelection {
    pub change_set_id: String,
    pub version: i64,
    pub proposal_fingerprint: String,
}

impl ChangeSetSelection {
    fn key(&self) -> ChangeSetKey {
        (self.change_set_id.clone(), self.version)
    }

    fn store_ref(&self) -> ChangeSetSelectionRef {
        ChangeSetSelectionRef {
            change_set_id: self.change_set_id.clone(),
            version: self.version,
            proposal_fingerprint: self.proposal_fingerprint.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseObjectView {
    pub kind: String,
    pub payload: Value,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingChangeSetView {
    pub change_set_id: String,
    pub version: i64,
    pub state: String,
    pub investigation_id: String,
    pub round_id: String,
    pub proposed_by: String,
    pub created_at: String,
    pub proposal_fingerprint: String,
    pub base_commit: Option<String>,
    pub proposal: Value,
    pub result: Value,
    pub dependencies: Vec<DependencyView>,
    /// Markdown anchors resolved on the server (see `change_set_anchors`).
    pub anchors: Vec<AnchorView>,
    /// Older versions of the same change set, newest first (folded in the UI).
    pub history: Vec<HistoryVersionView>,
    /// Titles of existing objects the version names (head first, else another
    /// staged version): diagnostic targets, relation ends, parents, edit targets.
    pub target_titles: BTreeMap<String, String>,
    /// Resolved short human title of `proposal.target_object` (or primary object).
    pub target_object_title: Option<String>,
    /// Payloads of existing / cross-proposal objects referenced by this version,
    /// enabling before/after diffs (`edit`/`retire`) and side-by-side alignment cards.
    pub base_objects: BTreeMap<String, BaseObjectView>,
    /// Outstanding (`open` / `claimed_paid`) debts attached to `retire` targets
    /// that will automatically become `obsolete` upon acceptance.
    pub retire_cascades: BTreeMap<String, Vec<String>>,
    /// The user's inquiries this version serves (declared `serves` plus the
    /// user's attachments), or an exploration.
    pub serves: crate::inquiries::ServesView,
    /// Original participatory working claim (`origin_draft_id`) when compiled from C1/C2.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin_draft: Option<mathscape_domain::OriginDraftProvenance>,
    /// Independently reviewable items derived deterministically from this version
    /// (excluding `source_span`, which rides along with its referencing atoms).
    pub atoms: Vec<ReviewAtom>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryVersionView {
    pub version: i64,
    pub state: String,
    pub created_at: String,
    pub proposed_by: String,
    pub diagnostics: Value,
    pub proposal: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<Value>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencyView {
    pub change_set_id: String,
    pub version: i64,
    pub referenced_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeSetQueue {
    pub investigation_id: String,
    pub base_commit: Option<String>,
    pub items: Vec<PendingChangeSetView>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchPlan {
    pub investigation_id: String,
    /// Head the plan was computed against; pass it back to accept.
    pub base_commit: Option<String>,
    /// Selections in the topological order they are written.
    pub selections: Vec<ChangeSetSelection>,
    pub impact: ImpactPlan,
    pub per_change_set: Vec<PerChangeSetPlan>,
    /// The planner fingerprint of the combined request (OCC token).
    pub batch_plan_fingerprint: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerChangeSetPlan {
    pub change_set_id: String,
    pub version: i64,
    pub direct_changes: Vec<ImpactItem>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImpactPreview {
    pub change_set_id: String,
    pub version: i64,
    /// Not-yet-accepted versions planned together with this one.
    pub planned_with: Vec<DependencyView>,
    pub impact: ImpactPlan,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchReceipt {
    pub commit_id: String,
    pub accepted: Vec<ChangeSetSelection>,
    pub receipt: CommitReceipt,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscardReceipt {
    pub discarded: Vec<DependencyView>,
    pub blocked: Vec<DependencyView>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemPlan {
    pub investigation_id: String,
    pub change_set_id: String,
    pub version: i64,
    pub proposal_fingerprint: String,
    pub base_commit: Option<String>,
    /// Selected atom `local_ref`s closed over intra-version dependencies.
    pub selected_refs: Vec<String>,
    /// Unselected atom `local_ref`s that will split into `v + 1`.
    pub remaining_refs: Vec<String>,
    pub will_split: bool,
    /// Upstream staged change sets actually referenced by `selected_refs` that
    /// have not been accepted yet (never silently committed).
    pub missing_upstream: Vec<DependencyView>,
    pub impact: ImpactPlan,
    pub plan_fingerprint: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemAcceptReceipt {
    pub commit_id: String,
    pub change_set_id: String,
    pub version: i64,
    pub accepted_refs: Vec<String>,
    pub split_version: Option<i64>,
    pub receipt: CommitReceipt,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemRejectReceipt {
    pub change_set_id: String,
    pub version: i64,
    pub rejected_refs: Vec<String>,
    pub split_version: Option<i64>,
    pub discarded_dependents: Vec<DependencyView>,
    pub blocked_dependents: Vec<DependencyView>,
}

fn now() -> Result<Timestamp, String> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Timestamp::parse(format!(
        "unix:{}.{}",
        duration.as_secs(),
        duration.subsec_nanos()
    ))
    .map_err(|error| error.to_string())
}

fn decided_at() -> String {
    format!(
        "unix:{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    )
}

fn actor() -> Result<ActorRef, String> {
    ActorRef::parse(ACTOR).map_err(|error| error.to_string())
}

fn open_store(root: &Path) -> Result<SqliteArtifactStore, String> {
    SqliteArtifactStore::open(&root.join("mathscape.sqlite3")).map_err(|error| error.to_string())
}

fn stable_id(prefix: &str, value: &impl Serialize) -> Result<String, String> {
    let bytes = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    Ok(format!("mathscape:{prefix}/{:x}", Sha256::digest(bytes)))
}

fn key_view((change_set_id, version): ChangeSetKey) -> DependencyView {
    DependencyView {
        change_set_id,
        version,
        referenced_ids: Vec::new(),
    }
}

/// Resolves the workspace of `investigation_id` and verifies it belongs to
/// this window: the bound workspace's own investigation, or a live sandbox
/// session (the dialogue dock may review a session the window is not in).
pub(crate) async fn workspace_for(
    desktop: &DesktopState,
    sandbox: &SandboxState,
    investigation_id: &str,
) -> Result<PathBuf, String> {
    if investigation_id == WORKSPACE_INVESTIGATION_ID {
        return Ok(desktop.mother_root().to_path_buf());
    }
    let service = desktop.service();
    let own = service
        .investigation_id()
        .map(|own| (own.to_owned(), service.workspace_root().to_path_buf()));
    let session = match sandbox_session_of(investigation_id) {
        Some(session_id) if own.as_ref().is_none_or(|(id, _)| id != investigation_id) => {
            let session_id = session_id.to_owned();
            sandbox
                .run("change set workspace", move |home| {
                    home.live_session(&session_id)
                })
                .await
                .ok()
        }
        _ => None,
    };
    authorize_investigation(
        investigation_id,
        own.as_ref().map(|(id, root)| (id.as_str(), root.as_path())),
        session.as_ref(),
    )
}

/// The sandbox session named by a session-level investigation id
/// (`sandbox:{session}`). The retired thread-level form
/// `sandbox:{session}:{thread}` and an empty session are not session ids.
fn sandbox_session_of(investigation_id: &str) -> Option<&str> {
    investigation_id
        .strip_prefix("sandbox:")
        .filter(|session| !session.is_empty() && !session.contains(':'))
}

/// The pure part of [`workspace_for`]. `own` is this window's bound
/// investigation and workspace; `session` is what the sandbox home reports
/// for the session the id names. Anything else — another workspace's
/// investigation, a round-scoped CLI investigation, a discarded session or a
/// thread-level id — is refused, so a command can never act on proposals
/// outside this window's reach.
fn authorize_investigation(
    investigation_id: &str,
    own: Option<(&str, &Path)>,
    session: Option<&mathscape_sandbox::SessionView>,
) -> Result<PathBuf, String> {
    if let Some((own_id, root)) = own
        && own_id == investigation_id
    {
        return Ok(root.to_path_buf());
    }
    let Some(session_id) = sandbox_session_of(investigation_id) else {
        return Err(investigation_foreign());
    };
    match session {
        Some(view)
            if view.sandbox_session_id == session_id
                && sandbox_investigation_id(&view.sandbox_session_id) == investigation_id =>
        {
            view.workspace_root
                .clone()
                .ok_or_else(investigation_foreign)
        }
        _ => Err(investigation_foreign()),
    }
}

fn investigation_foreign() -> String {
    "investigation_not_in_workspace: 调查不属于当前工作区".into()
}

pub(crate) async fn blocking<T, F>(work: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| error.to_string())?
}

fn view(
    item: &PendingChangeSet,
    versions: &[PendingChangeSet],
    anchors: &mut AnchorContext<'_>,
) -> PendingChangeSetView {
    let mut history: Vec<HistoryVersionView> = versions
        .iter()
        .filter(|other| {
            other.record.change_set_id == item.record.change_set_id
                && other.record.version < item.record.version
        })
        .map(|other| HistoryVersionView {
            version: other.record.version,
            state: other.record.state.clone(),
            created_at: other.record.created_at.clone(),
            proposed_by: other.record.proposed_by.clone(),
            diagnostics: other
                .record
                .result
                .get("diagnostics")
                .cloned()
                .unwrap_or_else(|| Value::Array(vec![])),
            proposal: other.record.proposal.clone(),
            decision: other.record.result.get("decision").cloned(),
        })
        .collect();
    history.sort_by_key(|item| std::cmp::Reverse(item.version));
    let mut ids = named_ids(item);
    let retire_cascades = collect_retire_cascades(item, anchors.head(), versions);
    for debt_ids in retire_cascades.values() {
        for debt_id in debt_ids {
            if !ids.iter().any(|existing| existing == debt_id) {
                ids.push(debt_id.clone());
            }
        }
    }
    let mut base_objects: BTreeMap<String, BaseObjectView> = BTreeMap::new();
    for id in &ids {
        if let Some((kind, payload)) = anchors.head_object(id) {
            base_objects.insert(id.clone(), BaseObjectView { kind, payload });
        } else if let Some(staged) = staged_object(versions, id) {
            base_objects.insert(id.clone(), staged);
        }
    }
    // Ensure endpoints of any referenced Alignment or source relation (e.g. when
    // retiring/editing one) also have their titles resolved.
    let mut extra_ids = Vec::new();
    for base in base_objects.values() {
        if matches!(
            base.kind.as_str(),
            "alignment" | "source_relation" | "Alignment" | "SourceUnitRelation"
        ) {
            for end in ["source", "target"] {
                let end_id = base
                    .payload
                    .get(end)
                    .and_then(Value::as_str)
                    .or_else(|| base.payload.get(end)?.get("dialect_scope")?.as_str());
                if let Some(end_id) = end_id
                    && !ids.iter().any(|existing| existing == end_id)
                    && !extra_ids.iter().any(|existing| existing == end_id)
                {
                    extra_ids.push(end_id.to_owned());
                }
            }
        } else if matches!(
            base.kind.as_str(),
            "representation_binding" | "RepresentationBinding"
        ) {
            for end in ["dialect_scope", "representation"] {
                if let Some(end_id) = base.payload.get(end).and_then(Value::as_str)
                    && !ids.iter().any(|existing| existing == end_id)
                    && !extra_ids.iter().any(|existing| existing == end_id)
                {
                    extra_ids.push(end_id.to_owned());
                }
            }
        }
    }
    ids.extend(extra_ids);
    let target_titles: BTreeMap<String, String> = ids
        .into_iter()
        .filter_map(|id| {
            let title = anchors
                .head_title(&id)
                .or_else(|| staged_title(versions, anchors, &id))?;
            Some((id, title))
        })
        .collect();
    let target_object_title = resolve_target_object_title(item, &target_titles, anchors.lang());
    let atoms = derive_review_atoms(&item.record.proposal, &item.record.result);
    PendingChangeSetView {
        anchors: anchors.anchors(item),
        history,
        target_titles,
        target_object_title,
        base_objects,
        retire_cascades,
        serves: Default::default(),
        origin_draft: None,
        atoms,
        change_set_id: item.record.change_set_id.clone(),
        version: item.record.version,
        state: item.record.state.clone(),
        investigation_id: item.record.investigation_id.clone(),
        round_id: item.record.round_id.clone(),
        proposed_by: item.record.proposed_by.clone(),
        created_at: item.record.created_at.clone(),
        proposal_fingerprint: item.record.proposal_fingerprint().to_owned(),
        base_commit: item.record.base_commit.clone(),
        proposal: item.record.proposal.clone(),
        result: item.record.result.clone(),
        dependencies: item
            .dependencies
            .iter()
            .map(|dependency| DependencyView {
                change_set_id: dependency.depends_on_change_set_id.clone(),
                version: dependency.depends_on_version,
                referenced_ids: dependency.referenced_ids.clone(),
            })
            .collect(),
    }
}

/// Existing objects a version names: diagnostic targets, relation ends,
/// parents, edit targets and semantic references (stable ids, never `$new:`).
fn named_ids(item: &PendingChangeSet) -> Vec<String> {
    let record = &item.record;
    let mut ids: Vec<String> = Vec::new();
    fn walk(value: &Value, skip_spans: bool, ids: &mut Vec<String>) {
        match value {
            Value::String(id)
                if id.starts_with("mathscape:")
                    && !(skip_spans && id.starts_with("mathscape:source-span/"))
                    && !id.starts_with("mathscape:artifact/")
                    && !id.starts_with("mathscape:change-set/") =>
            {
                if !ids.iter().any(|known| known == id) {
                    ids.push(id.clone());
                }
            }
            Value::Array(items) => items.iter().for_each(|item| walk(item, skip_spans, ids)),
            Value::Object(map) => map.values().for_each(|item| walk(item, skip_spans, ids)),
            _ => {}
        }
    }
    if let Some(diagnostics) = record.result.get("diagnostics") {
        walk(diagnostics, false, &mut ids);
    }
    walk(&record.proposal, true, &mut ids);
    ids
}

fn resolve_local_refs(value: &Value, staged_ids: &serde_json::Map<String, Value>) -> Value {
    match value {
        Value::String(text) => {
            if let Some(local) = text.strip_prefix("$new:")
                && let Some(actual) = staged_ids.get(local).and_then(Value::as_str)
            {
                Value::String(actual.to_owned())
            } else {
                Value::String(text.clone())
            }
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| resolve_local_refs(item, staged_ids))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), resolve_local_refs(v, staged_ids)))
                .collect(),
        ),
        other => other.clone(),
    }
}

pub(crate) fn payload_short_title(
    payload: &Value,
    lang: mathscape_domain::DisplayLang,
) -> Option<String> {
    let str_at = |key: &str| {
        payload
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
    };
    str_at("display_title")
        .or_else(|| mathscape_domain::semantic_display_label(payload, lang))
        .or_else(|| str_at("label"))
        .or_else(|| str_at("map_label"))
        .or_else(|| str_at("operator_label"))
        .or_else(|| str_at("branch_label"))
        .or_else(|| str_at("surface_latex"))
        .or_else(|| str_at("summary"))
        .or_else(|| str_at("obligation"))
}

fn staged_object(versions: &[PendingChangeSet], id: &str) -> Option<BaseObjectView> {
    let mut ordered: Vec<&PendingChangeSet> = versions.iter().collect();
    ordered.sort_by_key(|v| {
        (
            v.record.state != "staged",
            std::cmp::Reverse(v.record.version),
        )
    });
    ordered.into_iter().find_map(|version| {
        let record = &version.record;
        let staged_ids = record.result.get("staged_ids")?.as_object()?;
        let (local_ref, _) = staged_ids
            .iter()
            .find(|(_, staged)| staged.as_str() == Some(id))?;
        let named =
            |item: &&Value| item.get("local_ref").and_then(Value::as_str) == Some(local_ref);
        if let Some(relation) = record
            .proposal
            .get("proposed_relations")
            .and_then(Value::as_array)
            .and_then(|relations| relations.iter().find(named))
        {
            if relation.get("op").and_then(Value::as_str) != Some("create") {
                return None;
            }
            let payload = serde_json::json!({
                "relation": relation.get("relation"),
                "source": relation.get("source"),
                "target": relation.get("target"),
                "evidence_spans": relation.get("evidence_spans"),
            });
            return Some(BaseObjectView {
                kind: "source_relation".to_owned(),
                payload: resolve_local_refs(&payload, staged_ids),
            });
        }
        let object = record
            .proposal
            .get("proposed_objects")?
            .as_array()?
            .iter()
            .find(named)?;
        let op = object.get("op").and_then(Value::as_str).unwrap_or("create");
        if op != "create" {
            return None;
        }
        let kind = object.get("kind")?.as_str()?.to_owned();
        let payload = resolve_local_refs(object.get("payload")?, staged_ids);
        Some(BaseObjectView { kind, payload })
    })
}

/// Title of an object another version of this investigation stages.
fn staged_title(
    versions: &[PendingChangeSet],
    anchors: &AnchorContext<'_>,
    id: &str,
) -> Option<String> {
    let base = staged_object(versions, id)?;
    if base.kind == "alignment" {
        let end_title = |key: &str| -> String {
            let sym_id = base
                .payload
                .get(key)
                .and_then(|v| v.get("symbol_id"))
                .and_then(Value::as_str);
            let Some(end_id) = base
                .payload
                .get(key)
                .and_then(Value::as_str)
                .or_else(|| base.payload.get(key)?.get("dialect_scope")?.as_str())
            else {
                return "?".into();
            };
            let title = anchors
                .head_title(end_id)
                .or_else(|| {
                    staged_object(versions, end_id)
                        .and_then(|o| payload_short_title(&o.payload, anchors.lang()))
                })
                .unwrap_or_else(|| end_id.to_owned());
            match sym_id {
                Some(sid) => format!("{title}#sym/{sid}"),
                None => title,
            }
        };
        let label = base
            .payload
            .get("map_label")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| base.payload.get("relation").and_then(Value::as_str))
            .unwrap_or("对齐");
        return Some(format!(
            "{} —{}→ {}",
            end_title("source"),
            label,
            end_title("target")
        ));
    }
    if base.kind == "representation_binding" {
        let end_title = |key: &str| -> String {
            let Some(end_id) = base.payload.get(key).and_then(Value::as_str) else {
                return "?".into();
            };
            anchors
                .head_title(end_id)
                .or_else(|| {
                    staged_object(versions, end_id)
                        .and_then(|o| payload_short_title(&o.payload, anchors.lang()))
                })
                .unwrap_or_else(|| end_id.to_owned())
        };
        let label = base
            .payload
            .get("map_label")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("绑定为");
        return Some(format!(
            "{} —{}→ {}",
            end_title("dialect_scope"),
            label,
            end_title("representation")
        ));
    }
    payload_short_title(&base.payload, anchors.lang())
}

fn collect_retire_cascades(
    item: &PendingChangeSet,
    head: &mathscape_domain::MapEditSnapshot,
    versions: &[PendingChangeSet],
) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let Some(objects) = item
        .record
        .proposal
        .get("proposed_objects")
        .and_then(Value::as_array)
    else {
        return out;
    };
    let retire_targets: BTreeSet<String> = objects
        .iter()
        .filter(|obj| obj.get("op").and_then(Value::as_str) == Some("retire"))
        .filter_map(|obj| {
            obj.get("target_id")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    if retire_targets.is_empty() {
        return out;
    }
    for obj in &head.objects {
        if obj.lifecycle != "active" || !matches!(obj.kind.as_str(), "Debt" | "debt") {
            continue;
        }
        let inner = obj.payload.get("payload").unwrap_or(&obj.payload);
        let status = inner.get("status").and_then(Value::as_str).unwrap_or("");
        if !matches!(status, "open" | "claimed_paid") {
            continue;
        }
        if let Some(attached) = inner.get("attached_to").and_then(Value::as_str)
            && retire_targets.contains(attached)
        {
            out.entry(attached.to_owned())
                .or_default()
                .push(obj.object_id.clone());
        }
    }
    for version in versions {
        if version.record.state != "staged" {
            continue;
        }
        let Some(staged_ids) = version
            .record
            .result
            .get("staged_ids")
            .and_then(Value::as_object)
        else {
            continue;
        };
        let Some(proposed) = version
            .record
            .proposal
            .get("proposed_objects")
            .and_then(Value::as_array)
        else {
            continue;
        };
        for obj in proposed {
            if obj.get("kind").and_then(Value::as_str) != Some("debt")
                || obj.get("op").and_then(Value::as_str).unwrap_or("create") != "create"
            {
                continue;
            }
            let Some(local_ref) = obj.get("local_ref").and_then(Value::as_str) else {
                continue;
            };
            let Some(debt_id) = staged_ids.get(local_ref).and_then(Value::as_str) else {
                continue;
            };
            let payload =
                resolve_local_refs(obj.get("payload").unwrap_or(&Value::Null), staged_ids);
            let status = payload.get("status").and_then(Value::as_str).unwrap_or("");
            if !matches!(status, "open" | "claimed_paid") {
                continue;
            }
            if let Some(attached) = payload.get("attached_to").and_then(Value::as_str)
                && retire_targets.contains(attached)
            {
                let list = out.entry(attached.to_owned()).or_default();
                if !list.iter().any(|existing| existing == debt_id) {
                    list.push(debt_id.to_owned());
                }
            }
        }
    }
    out
}

fn resolve_target_object_title(
    item: &PendingChangeSet,
    target_titles: &BTreeMap<String, String>,
    lang: mathscape_domain::DisplayLang,
) -> Option<String> {
    let proposal = &item.record.proposal;
    let objects = proposal
        .get("proposed_objects")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let local_titles: BTreeMap<String, String> = objects
        .iter()
        .filter_map(|obj| {
            let local_ref = obj.get("local_ref")?.as_str()?;
            let op = obj.get("op").and_then(Value::as_str).unwrap_or("create");
            let title = if op == "create" {
                payload_short_title(obj.get("payload")?, lang)?
            } else {
                let target_id = obj.get("target_id")?.as_str()?;
                target_titles.get(target_id)?.clone()
            };
            Some((local_ref.to_owned(), title))
        })
        .collect();
    let resolve_ref = |raw: &str| -> Option<String> {
        let stripped = raw.strip_prefix("$new:").unwrap_or(raw);
        local_titles
            .get(stripped)
            .cloned()
            .or_else(|| target_titles.get(stripped).cloned())
            .or_else(|| {
                let obj = objects
                    .iter()
                    .find(|o| o.get("local_ref").and_then(Value::as_str) == Some(stripped))?;
                if obj.get("kind").and_then(Value::as_str) == Some("alignment")
                    && obj.get("op").and_then(Value::as_str).unwrap_or("create") == "create"
                {
                    let payload = obj.get("payload")?;
                    let src_val = payload.get("source")?;
                    let src_sym = src_val.get("symbol_id").and_then(Value::as_str);
                    let src_base = src_val
                        .as_str()
                        .or_else(|| src_val.get("dialect_scope").and_then(Value::as_str))
                        .map(|s| s.strip_prefix("$new:").unwrap_or(s))
                        .and_then(|s| local_titles.get(s).or_else(|| target_titles.get(s)))?;
                    let src = match src_sym {
                        Some(sid) => format!("{src_base}#sym/{sid}"),
                        None => src_base.clone(),
                    };
                    let dst = payload
                        .get("target")
                        .and_then(Value::as_str)
                        .map(|s| s.strip_prefix("$new:").unwrap_or(s))
                        .and_then(|s| local_titles.get(s).or_else(|| target_titles.get(s)))?;
                    let label = payload
                        .get("map_label")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| payload.get("relation").and_then(Value::as_str))
                        .unwrap_or("对齐");
                    return Some(format!("{src} —{label}→ {dst}"));
                }
                None
            })
    };
    if let Some(target) = proposal.get("target_object").and_then(Value::as_str)
        && !target.trim().is_empty()
        && let Some(title) = resolve_ref(target)
    {
        return Some(title);
    }
    // Fallback when `target_object` is omitted: pick the primary non-span proposed object.
    let priority = |kind: &str| match kind {
        "semantic_entity" | "representation_core" => 0,
        "alignment" | "representation_binding" | "theory_adapter" | "transport" | "macro" => 1,
        "dialect_scope" | "operational_profile" => 2,
        "debt" | "evidence" => 3,
        "source_unit" => 4,
        "proof_transition" | "inference" => 5,
        "proof_state" => 6,
        "proof_context" => 7,
        "expression_candidate" => 8,
        _ => 9,
    };
    objects
        .iter()
        .filter(|o| o.get("kind").and_then(Value::as_str) != Some("source_span"))
        .min_by_key(|o| priority(o.get("kind").and_then(Value::as_str).unwrap_or("")))
        .and_then(|o| o.get("local_ref").and_then(Value::as_str))
        .and_then(resolve_ref)
}

pub fn list_queue(
    root: &Path,
    investigation_id: &str,
    lang: mathscape_domain::DisplayLang,
) -> Result<ChangeSetQueue, String> {
    let store = open_store(root)?;
    let items = store
        .list_pending_change_sets(investigation_id)
        .map_err(|error| error.to_string())?;
    let versions = store
        .list_change_set_versions(investigation_id)
        .map_err(|error| error.to_string())?;
    let head = store
        .map_edit_snapshot()
        .map_err(|error| error.to_string())?;
    let inquiries: BTreeMap<String, mathscape_store_sqlite::Inquiry> = store
        .list_inquiries()
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|inquiry| (inquiry.inquiry_id.clone(), inquiry))
        .collect();
    let links = store
        .list_inquiry_links()
        .map_err(|error| error.to_string())?;
    let mut anchors = AnchorContext::new(root, &store, &head, &versions, lang);
    let items = items
        .iter()
        .map(|item| {
            let mut view = view(item, &versions, &mut anchors);
            view.serves = crate::inquiries::serves_view(
                &item.record.proposal,
                &item.record.change_set_id,
                &inquiries,
                &links,
            );
            view.origin_draft = item
                .record
                .proposal
                .get("origin_draft_id")
                .and_then(Value::as_str)
                .and_then(|claim_id| store.origin_draft_provenance(claim_id).ok().flatten());
            view
        })
        .collect();
    Ok(ChangeSetQueue {
        investigation_id: investigation_id.to_owned(),
        base_commit: head.base_commit.clone(),
        items,
    })
}

/// Checks each selection names the active `staged` version with the given
/// proposal fingerprint.
fn check_selections(
    versions: &[PendingChangeSet],
    selections: &[ChangeSetSelection],
) -> Result<(), String> {
    if selections.is_empty() {
        return Err("empty_selection: 至少选择一个提案".into());
    }
    let mut seen = BTreeSet::new();
    for selection in selections {
        if !seen.insert(selection.key()) {
            return Err(format!(
                "duplicate_selection: {}@{} 重复",
                selection.change_set_id, selection.version
            ));
        }
        let Some(item) = versions.iter().find(|item| {
            item.record.change_set_id == selection.change_set_id
                && item.record.version == selection.version
        }) else {
            return Err("proposal_not_found: 提案不存在或不属于当前调查".into());
        };
        if item.record.state != "staged" {
            return Err(format!(
                "proposal_not_staged: {}@{} 当前为 {}，不能接受",
                item.record.change_set_id, item.record.version, item.record.state
            ));
        }
        if item.record.proposal_fingerprint() != selection.proposal_fingerprint {
            return Err("proposal_fingerprint_conflict: 提案已被替换，请重新预览".into());
        }
    }
    Ok(())
}

/// The one combined request of a selection against `base_commit`.
fn batch_request(
    sets: &[StagedChangeSet],
    selections: &[ChangeSetSelection],
    base_commit: Option<String>,
) -> Result<(UserChangeRequest, Vec<ChangeSetKey>), String> {
    let keys: Vec<ChangeSetKey> = selections.iter().map(ChangeSetSelection::key).collect();
    let ordered = ordered_selection(sets, &keys).map_err(|error| closure_error(&error))?;
    let order: Vec<ChangeSetKey> = ordered.iter().map(|set| set.key()).collect();
    let mut sorted = selections.to_vec();
    sorted.sort();
    let request = UserChangeRequest {
        request_id: stable_id("change-set-accept", &(&sorted, &base_commit))?,
        base_commit,
        reason: if order.len() == 1 {
            "接受来源提案".into()
        } else {
            format!("批量接受 {} 个来源提案", order.len())
        },
        operations: combined_operations(ordered, &[]),
    };
    Ok((request, order))
}

fn closure_error(error: &mathscape_orchestrator::change_set_plan::ClosureError) -> String {
    format!("{}: {}", error.code(), error.message())
}

fn operation_target(operation: &UserChangeOperation) -> &str {
    operation.object_id()
}

pub fn plan_batch(
    root: &Path,
    investigation_id: &str,
    selections: Vec<ChangeSetSelection>,
) -> Result<BatchPlan, String> {
    let store = open_store(root)?;
    let versions = store
        .list_change_set_versions(investigation_id)
        .map_err(|error| error.to_string())?;
    check_selections(&versions, &selections)?;
    let sets = staged_change_sets(&versions);
    let snapshot = store
        .map_edit_snapshot()
        .map_err(|error| error.to_string())?;
    let (request, order) = batch_request(&sets, &selections, snapshot.base_commit.clone())?;
    let impact = plan_map_change_over_head(&snapshot, &request, &actor()?).impact;
    // Attribute each direct change to the first selected version touching it.
    let mut owner = BTreeMap::<String, ChangeSetKey>::new();
    for key in &order {
        let record = versions
            .iter()
            .find(|item| (item.record.change_set_id.clone(), item.record.version) == *key)
            .expect("selection was checked");
        for operation in record_operations(&record.record) {
            owner
                .entry(operation_target(&operation).to_owned())
                .or_insert_with(|| key.clone());
        }
    }
    let per_change_set = order
        .iter()
        .map(|key| PerChangeSetPlan {
            change_set_id: key.0.clone(),
            version: key.1,
            direct_changes: impact
                .direct_changes
                .iter()
                .filter(|item| owner.get(&item.object_id) == Some(key))
                .cloned()
                .collect(),
        })
        .collect();
    let by_key: BTreeMap<ChangeSetKey, ChangeSetSelection> = selections
        .into_iter()
        .map(|selection| (selection.key(), selection))
        .collect();
    Ok(BatchPlan {
        investigation_id: investigation_id.to_owned(),
        base_commit: snapshot.base_commit,
        selections: order.iter().map(|key| by_key[key].clone()).collect(),
        batch_plan_fingerprint: impact.plan_fingerprint.clone(),
        impact,
        per_change_set,
    })
}

/// Read-only impact preview of one version: planned against the current
/// head together with its not-yet-accepted dependency closure.
pub fn preview_impact(
    root: &Path,
    investigation_id: &str,
    change_set_id: &str,
    version: i64,
) -> Result<ImpactPreview, String> {
    let store = open_store(root)?;
    let versions = store
        .list_change_set_versions(investigation_id)
        .map_err(|error| error.to_string())?;
    let sets = staged_change_sets(&versions);
    let key = (change_set_id.to_owned(), version);
    let own = sets
        .iter()
        .find(|set| set.key() == key)
        .ok_or("proposal_not_found: 提案不存在或不属于当前调查")?;
    let closure = staged_dependency_closure(&sets, std::slice::from_ref(&key))
        .map_err(|e| closure_error(&e))?;
    let planned_with = closure.iter().map(|set| key_view(set.key())).collect();
    let snapshot = store
        .map_edit_snapshot()
        .map_err(|error| error.to_string())?;
    let request = UserChangeRequest {
        request_id: stable_id("change-set-preview", &(&key, &snapshot.base_commit))?,
        base_commit: snapshot.base_commit.clone(),
        reason: "影响预览".into(),
        operations: combined_operations(closure, &own.operations),
    };
    Ok(ImpactPreview {
        change_set_id: change_set_id.to_owned(),
        version,
        planned_with,
        impact: plan_map_change_over_head(&snapshot, &request, &actor()?).impact,
    })
}

/// Accepts `selections` as one commit. `base_commit` and
/// `batch_plan_fingerprint` come from [`plan_batch`]; any change of the head
/// or of the plan in between is a conflict and nothing is written.
#[cfg(test)]
pub fn accept_batch(
    root: &Path,
    investigation_id: &str,
    selections: Vec<ChangeSetSelection>,
    base_commit: Option<String>,
    batch_plan_fingerprint: String,
) -> Result<BatchReceipt, String> {
    accept_batch_with_mode(
        root,
        investigation_id,
        selections,
        base_commit,
        batch_plan_fingerprint,
        None,
    )
}

/// Same as [`accept_batch`], with explicit `batch_mode` override so a leaving/queue
/// batch accept of even 1 proposal is recorded as `"batch_accepted"` rather than
/// `"accepted_as_proposed"` (R4 ownership provenance).
pub fn accept_batch_with_mode(
    root: &Path,
    investigation_id: &str,
    selections: Vec<ChangeSetSelection>,
    base_commit: Option<String>,
    batch_plan_fingerprint: String,
    batch_mode: Option<bool>,
) -> Result<BatchReceipt, String> {
    let mut store = open_store(root)?;
    let versions = store
        .list_change_set_versions(investigation_id)
        .map_err(|error| error.to_string())?;
    check_selections(&versions, &selections)?;
    let sets = staged_change_sets(&versions);
    let (request, order) = batch_request(&sets, &selections, base_commit)?;
    let actor = actor()?;
    let is_batch = batch_mode.unwrap_or(order.len() > 1);
    let acceptance = ChangeSetAcceptance {
        investigation_id: investigation_id.to_owned(),
        selections: selections
            .iter()
            .map(ChangeSetSelection::store_ref)
            .collect(),
        request: request.clone(),
        expected_plan: batch_plan_fingerprint.clone(),
        actor: actor.clone(),
        time: now()?,
        batch_id: (order.len() > 1 || is_batch).then(|| batch_plan_fingerprint.clone()),
        is_batch,
        decided_at: decided_at(),
    };
    let receipt = store
        .accept_change_sets(&acceptance, move |snapshot| {
            let planned = plan_map_change_over_head(snapshot, &request, &actor);
            (planned.impact, planned.patch)
        })
        .map_err(|error| error.to_string())?;
    let by_key: BTreeMap<ChangeSetKey, ChangeSetSelection> = selections
        .into_iter()
        .map(|selection| (selection.key(), selection))
        .collect();
    Ok(BatchReceipt {
        commit_id: receipt.commit_id.clone(),
        accepted: order.iter().map(|key| by_key[key].clone()).collect(),
        receipt,
    })
}

pub fn discard(
    root: &Path,
    investigation_id: &str,
    selections: Vec<ChangeSetSelection>,
    cascade: bool,
    reason: Option<String>,
) -> Result<DiscardReceipt, String> {
    let mut store = open_store(root)?;
    let outcome = store
        .discard_change_sets(
            investigation_id,
            &selections
                .iter()
                .map(ChangeSetSelection::store_ref)
                .collect::<Vec<_>>(),
            cascade,
            ACTOR,
            reason.as_deref(),
            &decided_at(),
        )
        .map_err(|error| error.to_string())?;
    Ok(DiscardReceipt {
        discarded: outcome.discarded.into_iter().map(key_view).collect(),
        blocked: outcome.blocked.into_iter().map(key_view).collect(),
    })
}

fn find_staged_version<'a>(
    versions: &'a [PendingChangeSet],
    selection: &ChangeSetSelection,
) -> Result<&'a PendingChangeSet, String> {
    let Some(item) = versions.iter().find(|item| {
        item.record.change_set_id == selection.change_set_id
            && item.record.version == selection.version
    }) else {
        return Err("proposal_not_found: 提案不存在或不属于当前调查".into());
    };
    if item.record.state != "staged" {
        return Err(format!(
            "proposal_not_staged: {}@{} 当前为 {}，不能按条目操作",
            item.record.change_set_id, item.record.version, item.record.state
        ));
    }
    if item.record.proposal_fingerprint() != selection.proposal_fingerprint {
        return Err("proposal_fingerprint_conflict: 提案已更新，请重新预览".into());
    }
    Ok(item)
}

fn dependency_tuples(item: &PendingChangeSet) -> Vec<(String, i64, Vec<String>)> {
    item.dependencies
        .iter()
        .map(|dep| {
            (
                dep.depends_on_change_set_id.clone(),
                dep.depends_on_version,
                dep.referenced_ids.clone(),
            )
        })
        .collect()
}

fn split_successor_from_spec(
    parent: &ProposedChangeRecord,
    spec: SplitVersionSpec,
    created_at: &str,
    base_commit: Option<String>,
) -> SplitSuccessor {
    let dependencies = spec
        .retained_dependencies
        .into_iter()
        .map(|(dep_cs, dep_ver, ref_ids)| ChangeSetDependency {
            dependent_change_set_id: spec.change_set_id.clone(),
            dependent_version: spec.version,
            depends_on_change_set_id: dep_cs,
            depends_on_version: dep_ver,
            investigation_id: parent.investigation_id.clone(),
            referenced_ids: ref_ids,
        })
        .collect();
    SplitSuccessor {
        record: ProposedChangeRecord {
            change_set_id: spec.change_set_id,
            version: spec.version,
            investigation_id: parent.investigation_id.clone(),
            round_id: parent.round_id.clone(),
            generation: parent.generation.clone(),
            request_id: spec.request_id,
            request_fingerprint: spec.request_fingerprint,
            proposal: spec.proposal,
            result: spec.result,
            state: "staged".into(),
            base_commit,
            created_at: created_at.to_owned(),
            proposed_by: SYSTEM_SPLIT_ACTOR.into(),
        },
        dependencies,
        remaining_refs: spec.remaining_refs,
        remaining_object_ids: spec.remaining_object_ids,
    }
}

fn item_accept_request(
    selection: &ChangeSetSelection,
    partial: &PartialAcceptPlan,
    base_commit: Option<String>,
) -> Result<UserChangeRequest, String> {
    let reason = if partial.remainder.is_some() {
        format!("部分接受提案中的 {} 个条目", partial.accepted_refs.len())
    } else {
        "接受提案全部条目".into()
    };
    Ok(UserChangeRequest {
        request_id: stable_id(
            "change-set-item-accept",
            &(selection, &partial.accepted_refs, &base_commit),
        )?,
        base_commit,
        reason,
        operations: partial.operations.clone(),
    })
}

fn required_upstream_deps(
    item: &PendingChangeSet,
    partial: &PartialAcceptPlan,
) -> Vec<DependencyView> {
    item.dependencies
        .iter()
        .filter_map(|dep| {
            let needed: Vec<String> = dep
                .referenced_ids
                .iter()
                .filter(|id| partial.referenced_external_ids.contains(id.as_str()))
                .cloned()
                .collect();
            (!needed.is_empty()).then(|| DependencyView {
                change_set_id: dep.depends_on_change_set_id.clone(),
                version: dep.depends_on_version,
                referenced_ids: needed,
            })
        })
        .collect()
}

fn missing_upstream_deps(
    versions: &[PendingChangeSet],
    required: &[DependencyView],
) -> Vec<DependencyView> {
    required
        .iter()
        .filter(|dep| {
            let accepted = versions.iter().any(|candidate| {
                candidate.record.change_set_id == dep.change_set_id
                    && candidate.record.version == dep.version
                    && candidate.record.state == "accepted"
            });
            !accepted
        })
        .cloned()
        .collect()
}

/// Read-only plan for accepting a selected subset of atoms in one staged version.
pub fn plan_items(
    root: &Path,
    investigation_id: &str,
    selection: ChangeSetSelection,
    selected_refs: Vec<String>,
) -> Result<ItemPlan, String> {
    let store = open_store(root)?;
    let versions = store
        .list_change_set_versions(investigation_id)
        .map_err(|error| error.to_string())?;
    let item = find_staged_version(&versions, &selection)?;
    let compiled = record_operations(&item.record);
    let existing_deps = dependency_tuples(item);
    let partial = plan_partial_accept(
        &item.record.change_set_id,
        item.record.version,
        &item.record.proposal,
        &item.record.result,
        &compiled,
        &existing_deps,
        &selected_refs,
    )
    .map_err(|error| error.to_string())?;

    let required = required_upstream_deps(item, &partial);
    let missing_upstream = missing_upstream_deps(&versions, &required);
    let snapshot = store
        .map_edit_snapshot()
        .map_err(|error| error.to_string())?;

    let request = if missing_upstream.is_empty() {
        item_accept_request(&selection, &partial, snapshot.base_commit.clone())?
    } else {
        // Preview impact against head + upstream closure so the user still sees
        // what the selected subset would change, while `missing_upstream` blocks
        // direct acceptance until the upstream proposal is reviewed.
        let sets = staged_change_sets(&versions);
        let upstream_keys: Vec<ChangeSetKey> = missing_upstream
            .iter()
            .map(|dep| (dep.change_set_id.clone(), dep.version))
            .collect();
        let preview_ops = match staged_dependency_closure(&sets, &upstream_keys) {
            Ok(mut closure) => {
                for dep_key in &upstream_keys {
                    if let Some(dep_set) = sets.iter().find(|s| s.key() == *dep_key)
                        && !closure.iter().any(|s| s.key() == *dep_key)
                    {
                        closure.push(dep_set);
                    }
                }
                combined_operations(closure, &partial.operations)
            }
            Err(_) => partial.operations.clone(),
        };
        UserChangeRequest {
            request_id: stable_id(
                "change-set-item-preview",
                &(&selection, &partial.accepted_refs, &snapshot.base_commit),
            )?,
            base_commit: snapshot.base_commit.clone(),
            reason: "条目影响预览".into(),
            operations: preview_ops,
        }
    };

    let impact = plan_map_change_over_head(&snapshot, &request, &actor()?).impact;
    let remaining_refs = partial
        .remainder
        .as_ref()
        .map(|rem| rem.remaining_refs.clone())
        .unwrap_or_default();
    let will_split = partial.remainder.is_some();

    Ok(ItemPlan {
        investigation_id: investigation_id.to_owned(),
        change_set_id: selection.change_set_id,
        version: selection.version,
        proposal_fingerprint: selection.proposal_fingerprint,
        base_commit: snapshot.base_commit,
        selected_refs: partial.accepted_refs,
        remaining_refs,
        will_split,
        missing_upstream,
        plan_fingerprint: impact.plan_fingerprint.clone(),
        impact,
    })
}

/// Accepts a selected subset (or all) of atoms in one staged version atomically,
/// splitting any remaining atoms into `v + 1` (`proposed_by = "system:split"`) per D16.
pub fn accept_items(
    root: &Path,
    investigation_id: &str,
    selection: ChangeSetSelection,
    selected_refs: Vec<String>,
    base_commit: Option<String>,
    plan_fingerprint: String,
) -> Result<ItemAcceptReceipt, String> {
    let mut store = open_store(root)?;
    let versions = store
        .list_change_set_versions(investigation_id)
        .map_err(|error| error.to_string())?;
    let item = find_staged_version(&versions, &selection)?;
    let compiled = record_operations(&item.record);
    let existing_deps = dependency_tuples(item);
    let partial = plan_partial_accept(
        &item.record.change_set_id,
        item.record.version,
        &item.record.proposal,
        &item.record.result,
        &compiled,
        &existing_deps,
        &selected_refs,
    )
    .map_err(|error| error.to_string())?;

    let required = required_upstream_deps(item, &partial);
    let request = item_accept_request(&selection, &partial, base_commit)?;
    let decided = decided_at();
    let actor = actor()?;
    let split_version = partial.remainder.as_ref().map(|rem| rem.version);
    let split_successor = partial
        .remainder
        .map(|spec| split_successor_from_spec(&item.record, spec, &decided, None));

    let acceptance = PartialAcceptRequest {
        investigation_id: investigation_id.to_owned(),
        selection: selection.store_ref(),
        accepted_refs: partial.accepted_refs.clone(),
        accepted_object_ids: partial.accepted_object_ids,
        required_upstream: required
            .into_iter()
            .map(|dep| (dep.change_set_id, dep.version))
            .collect(),
        request: request.clone(),
        expected_plan: plan_fingerprint,
        actor: actor.clone(),
        time: now()?,
        decided_at: decided,
        split_successor,
    };

    let receipt = store
        .accept_change_set_items(&acceptance, move |snapshot| {
            let planned = plan_map_change_over_head(snapshot, &request, &actor);
            (planned.impact, planned.patch)
        })
        .map_err(|error| error.to_string())?;

    Ok(ItemAcceptReceipt {
        commit_id: receipt.commit_id.clone(),
        change_set_id: selection.change_set_id,
        version: selection.version,
        accepted_refs: partial.accepted_refs,
        split_version,
        receipt,
    })
}

/// Rejects a selected subset (or all) of atoms in one staged version, closing
/// over transitive intra-version dependents per D17 and splitting surviving
/// atoms into `v + 1` (`proposed_by = "system:split"`).
pub fn reject_items(
    root: &Path,
    investigation_id: &str,
    selection: ChangeSetSelection,
    rejected_refs: Vec<String>,
    reason: Option<String>,
    cascade_external: bool,
) -> Result<ItemRejectReceipt, String> {
    let mut store = open_store(root)?;
    let versions = store
        .list_change_set_versions(investigation_id)
        .map_err(|error| error.to_string())?;
    let item = find_staged_version(&versions, &selection)?;
    let compiled = record_operations(&item.record);
    let existing_deps = dependency_tuples(item);
    let partial = plan_partial_reject(
        &item.record.change_set_id,
        item.record.version,
        &item.record.proposal,
        &item.record.result,
        &compiled,
        &existing_deps,
        &rejected_refs,
    )
    .map_err(|error| error.to_string())?;

    let decided = decided_at();
    let split_successor = partial.remainder.map(|spec| {
        split_successor_from_spec(
            &item.record,
            spec,
            &decided,
            item.record.base_commit.clone(),
        )
    });

    let rejection = PartialRejectRequest {
        investigation_id: investigation_id.to_owned(),
        selection: selection.store_ref(),
        rejected_refs: partial.rejected_refs,
        rejected_object_ids: partial.rejected_object_ids,
        cascade_external,
        decided_by: ACTOR.to_owned(),
        reason,
        decided_at: decided,
        split_successor,
    };

    let outcome = store
        .reject_change_set_items(&rejection)
        .map_err(|error| error.to_string())?;

    Ok(ItemRejectReceipt {
        change_set_id: selection.change_set_id,
        version: selection.version,
        rejected_refs: outcome.rejected_refs,
        split_version: outcome.split_version,
        discarded_dependents: outcome
            .discarded_dependents
            .into_iter()
            .map(key_view)
            .collect(),
        blocked_dependents: outcome
            .blocked_dependents
            .into_iter()
            .map(key_view)
            .collect(),
    })
}

/// The investigation of a dialogue target (`"workspace"` or a sandbox session),
/// or of this window when `sandbox_session_id` is omitted (`"workspace:main"` on
/// the mother workspace).
#[tauri::command]
pub async fn get_change_set_investigation(
    sandbox_session_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<Option<String>, String> {
    let Some(session_id) = sandbox_session_id else {
        return Ok(desktop.service().investigation_id().map(str::to_owned));
    };
    let investigation = dialogue_investigation_id(&session_id);
    workspace_for(&desktop, &sandbox, &investigation).await?;
    Ok(Some(investigation))
}

#[tauri::command]
pub async fn list_pending_change_sets(
    investigation_id: String,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<ChangeSetQueue, String> {
    let root = workspace_for(&desktop, &sandbox, &investigation_id).await?;
    let lang = desktop.display_lang();
    blocking(move || list_queue(&root, &investigation_id, lang)).await
}

/// The Markdown snapshot a proposal of `investigation_id` anchors into,
/// read from the investigation's own workspace (a live sandbox copy when the
/// proposal was made there, even from the mother-workspace window) through
/// the conversion the review uses.
#[tauri::command]
pub async fn get_change_set_snapshot(
    investigation_id: String,
    artifact_id: String,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<ChangeSetSnapshot, String> {
    let root = workspace_for(&desktop, &sandbox, &investigation_id).await?;
    let lang = desktop.display_lang();
    blocking(move || change_set_snapshot(&root, &investigation_id, &artifact_id, lang)).await
}

#[tauri::command]
pub async fn preview_change_set_impact(
    investigation_id: String,
    change_set_id: String,
    version: i64,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<ImpactPreview, String> {
    let root = workspace_for(&desktop, &sandbox, &investigation_id).await?;
    blocking(move || preview_impact(&root, &investigation_id, &change_set_id, version)).await
}

#[tauri::command]
pub async fn plan_change_set_batch(
    investigation_id: String,
    selections: Vec<ChangeSetSelection>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<BatchPlan, String> {
    let root = workspace_for(&desktop, &sandbox, &investigation_id).await?;
    blocking(move || plan_batch(&root, &investigation_id, selections)).await
}

/// Dry-run preview of amending one staged review item before persisting `v + 1` (R4).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AmendItemPreview {
    /// `"staged"` if valid, `"blocked"` if the shared `propose_changes` validator returned errors.
    pub status: String,
    pub local_ref: String,
    pub object_id: String,
    pub kind: String,
    pub op: String,
    pub identity_changed: bool,
    pub substantive_changed: bool,
    pub diffs: Vec<AmendedFieldDiff>,
    pub diagnostics: Vec<Value>,
    /// Downstream pending proposals that will stay `staged` on `v + 1`.
    pub retargeted_dependents: Vec<DependencyView>,
    /// Downstream pending proposals that will turn `blocked` because `identity_changed` touched an ID they reference.
    pub blocked_dependents: Vec<DependencyView>,
}

/// Receipt returned after persisting a user-amended `v + 1` (`proposed_by = "user:amend"`).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AmendItemReceipt {
    pub change_set_id: String,
    pub version: i64,
    pub proposal_fingerprint: String,
    pub local_ref: String,
    pub object_id: String,
    pub identity_changed: bool,
    pub substantive_changed: bool,
    pub diffs: Vec<AmendedFieldDiff>,
    pub diagnostics: Vec<Value>,
    pub retargeted_dependents: Vec<DependencyView>,
    pub blocked_dependents: Vec<DependencyView>,
}

fn resolve_amended_object_id(
    record: &ProposedChangeRecord,
    local_ref: &str,
    edited: &Value,
) -> String {
    edited
        .get("target_id")
        .and_then(Value::as_str)
        .or_else(|| {
            record
                .result
                .get("staged_ids")
                .and_then(Value::as_object)
                .and_then(|m| m.get(local_ref))
                .and_then(Value::as_str)
        })
        .unwrap_or("")
        .to_owned()
}

fn preview_dependent_impact(
    store: &SqliteArtifactStore,
    investigation_id: &str,
    change_set_id: &str,
    version: i64,
    amended_object_id: &str,
    identity_changed: bool,
) -> Result<(Vec<DependencyView>, Vec<DependencyView>), String> {
    let edges = store
        .pending_dependents_for(investigation_id, change_set_id, version)
        .map_err(|error| error.to_string())?;
    let mut retargeted = Vec::new();
    let mut blocked = Vec::new();
    for (dep_cs, dep_ver, ref_ids) in edges {
        let touches = identity_changed
            && !amended_object_id.is_empty()
            && ref_ids.iter().any(|id| id == amended_object_id);
        let view = DependencyView {
            change_set_id: dep_cs,
            version: dep_ver,
            referenced_ids: ref_ids,
        };
        if touches {
            blocked.push(view);
        } else {
            retargeted.push(view);
        }
    }
    Ok((retargeted, blocked))
}

/// Validates a user's direct amendment to one staged item via the exact `propose_changes`
/// validator without writing to SQLite (R4).
pub fn preview_amend_item(
    root: &Path,
    investigation_id: &str,
    selection: ChangeSetSelection,
    local_ref: String,
    edited_item: Value,
) -> Result<AmendItemPreview, String> {
    let store = open_store(root)?;
    let (record, _) = store
        .proposed_change(investigation_id, &selection.change_set_id, None)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("proposal_not_found: {} 不存在", selection.change_set_id))?;
    if record.version != selection.version
        || record.proposal_fingerprint() != selection.proposal_fingerprint
    {
        return Err("proposal_stale: 提案版本或指纹已变化，请刷新后再修改".into());
    }
    if record.state != "staged" {
        return Err(format!(
            "proposal_not_staged: {}@{} 当前为 {}，仅可修改 staged 提案",
            record.change_set_id, record.version, record.state
        ));
    }

    let (next_proposal, cls) = apply_item_amendment_to_proposal(
        &record.change_set_id,
        record.version,
        &record.proposal,
        record.proposal_fingerprint(),
        &local_ref,
        &edited_item,
    )
    .map_err(|error| error.to_string())?;

    let validated = validate_proposal_amendment(
        root,
        investigation_id,
        &record.round_id,
        ACTOR,
        next_proposal,
    )
    .map_err(|error| error.message)?;

    let object_id = resolve_amended_object_id(&record, &local_ref, &edited_item);
    let (retargeted_dependents, blocked_dependents) = preview_dependent_impact(
        &store,
        investigation_id,
        &record.change_set_id,
        record.version,
        &object_id,
        cls.identity_changed,
    )?;

    Ok(AmendItemPreview {
        status: if validated.blocked {
            "blocked".into()
        } else {
            "staged".into()
        },
        local_ref: cls.local_ref,
        object_id,
        kind: cls.kind,
        op: cls.op,
        identity_changed: cls.identity_changed,
        substantive_changed: cls.substantive_changed,
        diffs: cls.diffs,
        diagnostics: validated.diagnostics,
        retargeted_dependents,
        blocked_dependents,
    })
}

/// Validates and atomically persists a user-amended `v + 1` (`proposed_by = "user:amend"`)
/// for one staged item (R4 / Slice 5). Rejects blocked edits without mutating the queue.
pub fn amend_item(
    root: &Path,
    investigation_id: &str,
    selection: ChangeSetSelection,
    local_ref: String,
    edited_item: Value,
    reason: Option<String>,
) -> Result<AmendItemReceipt, String> {
    let mut store = open_store(root)?;
    let (record, _) = store
        .proposed_change(investigation_id, &selection.change_set_id, None)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("proposal_not_found: {} 不存在", selection.change_set_id))?;
    if record.version != selection.version
        || record.proposal_fingerprint() != selection.proposal_fingerprint
    {
        return Err("proposal_stale: 提案版本或指纹已变化，请刷新后再修改".into());
    }
    if record.state != "staged" {
        return Err(format!(
            "proposal_not_staged: {}@{} 当前为 {}，仅可修改 staged 提案",
            record.change_set_id, record.version, record.state
        ));
    }

    let (next_proposal, cls) = apply_item_amendment_to_proposal(
        &record.change_set_id,
        record.version,
        &record.proposal,
        record.proposal_fingerprint(),
        &local_ref,
        &edited_item,
    )
    .map_err(|error| error.to_string())?;

    let mut validated = validate_proposal_amendment(
        root,
        investigation_id,
        &record.round_id,
        ACTOR,
        next_proposal,
    )
    .map_err(|error| error.message)?;

    if validated.blocked {
        let messages: Vec<&str> = validated
            .diagnostics
            .iter()
            .filter(|d| d.get("level").and_then(Value::as_str) == Some("error"))
            .filter_map(|d| d.get("message").and_then(Value::as_str))
            .collect();
        return Err(format!(
            "amendment_blocked: {}",
            if messages.is_empty() {
                "校验未通过".to_owned()
            } else {
                messages.join("；")
            }
        ));
    }

    let object_id = resolve_amended_object_id(&record, &local_ref, &edited_item);
    let now_ts = decided_at();
    let trimmed_reason = reason
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let summary = ItemAmendmentSummary {
        amended_by: ACTOR.to_owned(),
        from_version: record.version,
        local_ref: cls.local_ref.clone(),
        object_id: object_id.clone(),
        kind: cls.kind.clone(),
        op: cls.op.clone(),
        identity_changed: cls.identity_changed,
        substantive_changed: cls.substantive_changed,
        reason: trimmed_reason,
        diffs: cls.diffs.clone(),
        amended_at: now_ts.clone(),
    };
    let merged_map = merge_user_amendments(&record.result, &summary);
    if let Some(obj) = validated.record.result.as_object_mut() {
        obj.insert(
            "amendment".into(),
            serde_json::to_value(&summary).map_err(|error| error.to_string())?,
        );
        if !merged_map.is_empty() {
            obj.insert("user_amendments".into(), Value::Object(merged_map));
        }
    }

    let req = AmendChangeSetRequest {
        investigation_id: investigation_id.to_owned(),
        selection: selection.store_ref(),
        successor: validated.record,
        dependencies: validated.dependencies,
        amended_object_id: object_id.clone(),
        identity_changed: cls.identity_changed,
        amended_at: now_ts,
    };
    let outcome = store
        .amend_change_set_version(&req)
        .map_err(|error| error.to_string())?;

    Ok(AmendItemReceipt {
        change_set_id: selection.change_set_id,
        version: outcome.version,
        proposal_fingerprint: outcome.proposal_fingerprint,
        local_ref: cls.local_ref,
        object_id,
        identity_changed: cls.identity_changed,
        substantive_changed: cls.substantive_changed,
        diffs: cls.diffs,
        diagnostics: validated.diagnostics,
        retargeted_dependents: outcome
            .retargeted_dependents
            .into_iter()
            .map(|(change_set_id, version)| DependencyView {
                change_set_id,
                version,
                referenced_ids: Vec::new(),
            })
            .collect(),
        blocked_dependents: outcome
            .blocked_dependents
            .into_iter()
            .map(|(change_set_id, version)| DependencyView {
                change_set_id,
                version,
                referenced_ids: Vec::new(),
            })
            .collect(),
    })
}

/// A single accept is a batch of one.
#[tauri::command]
pub async fn accept_change_set_batch(
    investigation_id: String,
    selections: Vec<ChangeSetSelection>,
    base_commit: Option<String>,
    batch_plan_fingerprint: String,
    batch_mode: Option<bool>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<BatchReceipt, String> {
    let root = workspace_for(&desktop, &sandbox, &investigation_id).await?;
    blocking(move || {
        accept_batch_with_mode(
            &root,
            &investigation_id,
            selections,
            base_commit,
            batch_plan_fingerprint,
            batch_mode,
        )
    })
    .await
}

#[tauri::command]
pub async fn discard_change_set_batch(
    investigation_id: String,
    selections: Vec<ChangeSetSelection>,
    cascade: bool,
    reason: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<DiscardReceipt, String> {
    let root = workspace_for(&desktop, &sandbox, &investigation_id).await?;
    blocking(move || discard(&root, &investigation_id, selections, cascade, reason)).await
}

#[tauri::command]
pub async fn plan_change_set_items(
    investigation_id: String,
    selection: ChangeSetSelection,
    selected_refs: Vec<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<ItemPlan, String> {
    let root = workspace_for(&desktop, &sandbox, &investigation_id).await?;
    blocking(move || plan_items(&root, &investigation_id, selection, selected_refs)).await
}

#[tauri::command]
pub async fn accept_change_set_items(
    investigation_id: String,
    selection: ChangeSetSelection,
    selected_refs: Vec<String>,
    base_commit: Option<String>,
    plan_fingerprint: String,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<ItemAcceptReceipt, String> {
    let root = workspace_for(&desktop, &sandbox, &investigation_id).await?;
    blocking(move || {
        accept_items(
            &root,
            &investigation_id,
            selection,
            selected_refs,
            base_commit,
            plan_fingerprint,
        )
    })
    .await
}

#[tauri::command]
pub async fn reject_change_set_items(
    investigation_id: String,
    selection: ChangeSetSelection,
    rejected_refs: Vec<String>,
    reason: Option<String>,
    cascade_external: bool,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<ItemRejectReceipt, String> {
    let root = workspace_for(&desktop, &sandbox, &investigation_id).await?;
    blocking(move || {
        reject_items(
            &root,
            &investigation_id,
            selection,
            rejected_refs,
            reason,
            cascade_external,
        )
    })
    .await
}

#[tauri::command]
pub async fn preview_amend_change_set_item(
    investigation_id: String,
    selection: ChangeSetSelection,
    local_ref: String,
    edited_item: Value,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<AmendItemPreview, String> {
    let root = workspace_for(&desktop, &sandbox, &investigation_id).await?;
    blocking(move || {
        preview_amend_item(&root, &investigation_id, selection, local_ref, edited_item)
    })
    .await
}

#[tauri::command]
pub async fn amend_change_set_item(
    investigation_id: String,
    selection: ChangeSetSelection,
    local_ref: String,
    edited_item: Value,
    reason: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<AmendItemReceipt, String> {
    let root = workspace_for(&desktop, &sandbox, &investigation_id).await?;
    blocking(move || {
        amend_item(
            &root,
            &investigation_id,
            selection,
            local_ref,
            edited_item,
            reason,
        )
    })
    .await
}

#[cfg(test)]
mod tests {
    //! End-to-end: proposals are created through the real MCP server, then
    //! reviewed with the Desktop commands above on the same workspace.

    use super::*;
    use mathscape_artifact::{ArtifactMetadata, ArtifactPool};
    use mathscape_domain::{MediaType, RightsRecord, RightsStatus};
    use mathscape_mcp::{McpServer, McpWorkspace};
    use serde_json::json;

    const MD: &str = "# 定理 A\n\n第一段内容。\n\n# 定理 B\n\n第二段内容。\n";
    const INV: &str = "sandbox:session-test";

    struct Fx {
        _dir: tempfile::TempDir,
        root: PathBuf,
        md: String,
    }

    fn fixture_at(root: PathBuf, dir: tempfile::TempDir) -> Fx {
        let mut pool = ArtifactPool::create(&root).unwrap();
        let metadata = ArtifactMetadata::new(
            None,
            MediaType::parse("text/markdown").unwrap(),
            Some("notes.md".into()),
            None,
            RightsRecord::new(RightsStatus::NotAssessed, vec![], None).unwrap(),
        );
        let md = pool
            .import_bytes(MD.as_bytes(), metadata, ActorRef::parse("test").unwrap())
            .unwrap()
            .stable_id()
            .to_string();
        drop(pool);
        Fx {
            _dir: dir,
            root,
            md,
        }
    }

    fn fixture() -> Fx {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("ws");
        fixture_at(root, dir)
    }

    fn call_as(
        fx: &Fx,
        round: &str,
        investigation: Option<&str>,
        tool: &str,
        args: Value,
    ) -> (Value, bool) {
        let server = McpServer::new(
            McpWorkspace::open(&fx.root)
                .unwrap()
                .with_round(Some(round.into()))
                .with_investigation(investigation.map(str::to_owned)),
        );
        let response = server
            .handle_message(json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": tool, "arguments": args }
            }))
            .unwrap();
        (
            response["result"]["structuredContent"].clone(),
            response["result"]["isError"].as_bool().unwrap_or(true),
        )
    }

    fn propose(fx: &Fx, body: Value) -> Value {
        let (result, is_error) = call_as(fx, "round-1", Some(INV), "propose_changes", body);
        assert!(!is_error, "{result}");
        result
    }

    fn range(text: &str) -> (usize, usize) {
        let start = MD.find(text).unwrap();
        (start, start + text.len())
    }

    fn span(fx: &Fx, local: &str, text: &str, granularity: &str) -> Value {
        let (start, end) = range(text);
        json!({ "local_ref": local, "kind": "source_span", "op": "create", "payload": {
            "artifact_id": fx.md, "md_byte_range": { "start": start, "end": end },
            "granularity": granularity, "quote": text
        }})
    }

    fn unit(local: &str, title: &str, parent: Value, spans: Value) -> Value {
        json!({ "local_ref": local, "kind": "source_unit", "op": "create", "payload": {
            "kind": "statement", "display_title": title, "parent": parent,
            "source_spans": spans, "completeness": "complete"
        }})
    }

    /// One unit with its own span over `text`.
    fn unit_proposal(fx: &Fx, request: &str, title: &str, text: &str, parent: Value) -> Value {
        propose(
            fx,
            json!({
                "request_id": request, "rationale": format!("登记 {title}"),
                "proposed_objects": [
                    span(fx, "s", text, "inline"),
                    unit("u", title, parent, json!(["$new:s"]))
                ]
            }),
        )
    }

    #[test]
    fn queue_names_existing_relation_ends_with_titles() {
        let fx = fixture();
        let a = unit_proposal(&fx, "a", "定理 A", "第一段内容。", Value::Null);
        let a_unit = a["staged_ids"]["u"].as_str().unwrap().to_owned();
        let b = propose(
            &fx,
            json!({
                "request_id": "b", "rationale": "登记定理 B",
                "proposed_objects": [
                    span(&fx, "s", "第二段内容。", "inline"),
                    unit("u", "定理 B", Value::Null, json!(["$new:s"]))
                ],
                "proposed_relations": [{
                    "local_ref": "r", "kind": "source_relation", "op": "create",
                    "relation": "explains", "source": a_unit, "target": "$new:u",
                    "evidence_spans": ["$new:s"]
                }]
            }),
        );
        assert_eq!(b["status"], "staged", "{b}");
        let queue = list_queue(&fx.root, INV, Default::default()).unwrap();
        let view = queue
            .items
            .iter()
            .find(|item| item.change_set_id == b["change_set_id"].as_str().unwrap())
            .unwrap();
        assert_eq!(
            view.target_titles.get(&a_unit).map(String::as_str),
            Some("定理 A")
        );
    }

    #[test]
    fn source_relation_edit_and_retire_show_the_stored_ends_and_retire_is_accepted() {
        let fx = fixture();
        let created = propose(
            &fx,
            json!({
                "request_id": "ab", "rationale": "登记两个定理和它们的关系",
                "proposed_objects": [
                    span(&fx, "sa", "第一段内容。", "inline"),
                    span(&fx, "sb", "第二段内容。", "inline"),
                    unit("a", "定理 A", Value::Null, json!(["$new:sa"])),
                    unit("b", "定理 B", Value::Null, json!(["$new:sb"]))
                ],
                "proposed_relations": [{
                    "local_ref": "r", "kind": "source_relation", "op": "create",
                    "relation": "explains", "source": "$new:a", "target": "$new:b",
                    "evidence_spans": ["$new:sb"]
                }]
            }),
        );
        assert_eq!(created["status"], "staged", "{created}");
        let (a, b, relation) = (
            staged_id(&created, "a"),
            staged_id(&created, "b"),
            staged_id(&created, "r"),
        );
        // Still staged: a later version of the investigation can name it.
        let versions = open_store(&fx.root)
            .unwrap()
            .list_change_set_versions(INV)
            .unwrap();
        let staged_view = staged_object(&versions, &relation).unwrap();
        assert_eq!(staged_view.kind, "source_relation");
        assert_eq!(staged_view.payload["source"], a);
        accept(&fx, vec![sel(&created)]).unwrap();
        let revision = open_store(&fx.root)
            .unwrap()
            .map_edit_snapshot()
            .unwrap()
            .objects
            .into_iter()
            .find(|object| object.object_id == relation)
            .unwrap()
            .revision;

        let retire = propose(
            &fx,
            json!({
                "request_id": "retire", "rationale": "这条关系连错了",
                "proposed_objects": [{
                    "local_ref": "drop", "kind": "source_relation", "op": "retire",
                    "target_id": relation, "expected_revision": revision
                }]
            }),
        );
        assert_eq!(retire["status"], "staged", "{retire}");
        let queue = list_queue(&fx.root, INV, Default::default()).unwrap();
        let view = queue
            .items
            .iter()
            .find(|item| item.change_set_id == retire["change_set_id"].as_str().unwrap())
            .unwrap();
        let base = &view.base_objects[&relation];
        assert_eq!(base.kind, "source_relation");
        assert_eq!(
            base.payload,
            json!({ "relation": "explains", "source": a, "target": b,
                    "evidence_spans": [staged_id(&created, "sb")] })
        );
        assert_eq!(view.target_titles[&a], "定理 A");
        assert_eq!(view.target_titles[&b], "定理 B");

        accept(&fx, vec![sel(&retire)]).unwrap();
        let lifecycle = |id: &str| {
            open_store(&fx.root)
                .unwrap()
                .map_edit_snapshot()
                .unwrap()
                .objects
                .into_iter()
                .find(|object| object.object_id == id)
                .unwrap()
                .lifecycle
        };
        assert_eq!(lifecycle(&relation), "deprecated");
        assert_eq!(lifecycle(&a), "active");
        assert_eq!(lifecycle(&b), "active");
    }

    fn sel(value: &Value) -> ChangeSetSelection {
        ChangeSetSelection {
            change_set_id: value["change_set_id"].as_str().unwrap().into(),
            version: value["version"].as_i64().unwrap(),
            proposal_fingerprint: value["proposal_fingerprint"].as_str().unwrap().into(),
        }
    }

    fn accept(fx: &Fx, selections: Vec<ChangeSetSelection>) -> Result<BatchReceipt, String> {
        let plan = plan_batch(&fx.root, INV, selections.clone())?;
        accept_batch(
            &fx.root,
            INV,
            selections,
            plan.base_commit,
            plan.batch_plan_fingerprint,
        )
    }

    fn state(fx: &Fx, value: &Value) -> String {
        open_store(&fx.root)
            .unwrap()
            .proposed_change(
                INV,
                value["change_set_id"].as_str().unwrap(),
                value["version"].as_i64(),
            )
            .unwrap()
            .unwrap()
            .0
            .state
    }

    fn record(fx: &Fx, value: &Value) -> mathscape_store_sqlite::ProposedChangeRecord {
        open_store(&fx.root)
            .unwrap()
            .proposed_change(
                INV,
                value["change_set_id"].as_str().unwrap(),
                value["version"].as_i64(),
            )
            .unwrap()
            .unwrap()
            .0
    }

    fn has_object(fx: &Fx, id: &str) -> bool {
        open_store(&fx.root)
            .unwrap()
            .map_edit_snapshot()
            .unwrap()
            .objects
            .iter()
            .any(|object| object.object_id == id)
    }

    fn commit_count(fx: &Fx) -> i64 {
        rusqlite::Connection::open(fx.root.join("mathscape.sqlite3"))
            .unwrap()
            .query_row("SELECT COUNT(*) FROM map_commits", [], |row| row.get(0))
            .unwrap()
    }

    fn staged_id(value: &Value, local: &str) -> String {
        value["staged_ids"][local].as_str().unwrap().to_owned()
    }

    /// Diagnostic codes, without the `serves_unspecified` note every test
    /// proposal that serves no inquiry carries.
    fn codes(value: &Value) -> Vec<String> {
        value["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["code"].as_str().unwrap().to_owned())
            .filter(|code| code != "serves_unspecified")
            .collect()
    }

    #[test]
    fn single_accept_commits_once_and_leaves_unselected_staged() {
        let fx = fixture();
        let a = unit_proposal(&fx, "a", "定理 A", "# 定理 A", Value::Null);
        let b = unit_proposal(&fx, "b", "定理 B", "# 定理 B", Value::Null);
        assert_eq!(a["status"], "staged", "{a}");
        let receipt = accept(&fx, vec![sel(&a)]).unwrap();
        assert_eq!(commit_count(&fx), 1);
        assert_eq!(state(&fx, &a), "accepted");
        assert_eq!(state(&fx, &b), "staged");
        assert!(has_object(&fx, &staged_id(&a, "u")));
        assert!(!has_object(&fx, &staged_id(&b, "u")));
        let decisions = open_store(&fx.root)
            .unwrap()
            .change_set_decisions(INV)
            .unwrap();
        assert_eq!(decisions.len(), 1);
        assert_eq!(
            decisions[0].commit_id.as_deref(),
            Some(receipt.commit_id.as_str())
        );
        let unit = open_store(&fx.root)
            .unwrap()
            .map_edit_snapshot()
            .unwrap()
            .objects
            .into_iter()
            .find(|object| object.object_id == staged_id(&a, "u"))
            .unwrap();
        // Accepting is not a mathematical endorsement: the planner writes the
        // fixed initial Trust (unchecked typing, no proof), never a raised one.
        let trust = &unit.payload["payload"]["trust"];
        assert_eq!(trust["proof"], "none", "{trust}");
        assert_eq!(trust["typing"], "unchecked", "{trust}");
    }

    #[test]
    fn batch_accept_is_one_commit_and_deduplicates_a_shared_span() {
        let fx = fixture();
        // Both proposals create the same span (same range → same id).
        let a = unit_proposal(&fx, "a", "定理 A", "第一段内容。", Value::Null);
        let b = unit_proposal(&fx, "b", "定理 A 的别名", "第一段内容。", Value::Null);
        assert_eq!(staged_id(&a, "s"), staged_id(&b, "s"));
        assert_eq!(b["status"], "staged", "{b}");
        let plan = plan_batch(&fx.root, INV, vec![sel(&a), sel(&b)]).unwrap();
        assert_eq!(
            plan.impact.status,
            mathscape_domain::ImpactPlanStatus::Ready,
            "{:?}",
            plan.impact.diagnostics
        );
        let receipt = accept(&fx, vec![sel(&a), sel(&b)]).unwrap();
        assert_eq!(commit_count(&fx), 1);
        let decisions = open_store(&fx.root)
            .unwrap()
            .change_set_decisions(INV)
            .unwrap();
        assert_eq!(decisions.len(), 2);
        assert!(
            decisions
                .iter()
                .all(|d| d.commit_id.as_deref() == Some(receipt.commit_id.as_str()))
        );
        assert!(decisions.iter().all(|d| d.batch_id.is_some()));
        let snapshot = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        assert_eq!(
            snapshot
                .objects
                .iter()
                .filter(|o| o.object_id == staged_id(&a, "s"))
                .count(),
            1
        );
    }

    #[test]
    fn stale_head_is_an_occ_conflict_and_writes_nothing() {
        let fx = fixture();
        let a = unit_proposal(&fx, "a", "定理 A", "# 定理 A", Value::Null);
        let b = unit_proposal(&fx, "b", "定理 B", "# 定理 B", Value::Null);
        let stale = plan_batch(&fx.root, INV, vec![sel(&a)]).unwrap();
        accept(&fx, vec![sel(&b)]).unwrap();
        let error = accept_batch(
            &fx.root,
            INV,
            vec![sel(&a)],
            stale.base_commit,
            stale.batch_plan_fingerprint,
        )
        .unwrap_err();
        assert!(error.contains("base_commit_conflict"), "{error}");
        assert_eq!(state(&fx, &a), "staged");
        assert_eq!(commit_count(&fx), 1);
        // Re-planned against the new head it goes through.
        accept(&fx, vec![sel(&a)]).unwrap();
        assert_eq!(state(&fx, &a), "accepted");
        // A forged fingerprint for the current head is a plan conflict.
        let c = unit_proposal(&fx, "c", "定理 C", "第二段内容。", Value::Null);
        let plan = plan_batch(&fx.root, INV, vec![sel(&c)]).unwrap();
        let error = accept_batch(
            &fx.root,
            INV,
            vec![sel(&c)],
            plan.base_commit,
            "sha256:00".into(),
        )
        .unwrap_err();
        assert!(error.contains("plan_conflict"), "{error}");
    }

    #[test]
    fn dependent_needs_its_dependency_accepted_first_or_in_the_same_batch() {
        let fx = fixture();
        let a = unit_proposal(&fx, "a", "父", "# 定理 A", Value::Null);
        let b = unit_proposal(&fx, "b", "子", "第一段内容。", json!(staged_id(&a, "u")));
        assert_eq!(b["status"], "staged", "{b}");
        assert_eq!(b["dependencies"][0]["change_set_id"], a["change_set_id"]);
        let error = plan_batch(&fx.root, INV, vec![sel(&b)]).unwrap_err();
        assert!(error.contains("dependency_not_accepted"), "{error}");
        accept(&fx, vec![sel(&a)]).unwrap();
        accept(&fx, vec![sel(&b)]).unwrap();
        assert_eq!(state(&fx, &b), "accepted");
        assert_eq!(commit_count(&fx), 2);
    }

    #[test]
    fn multi_level_chain_plans_the_full_closure_and_a_deferred_item_is_accepted_later() {
        let fx = fixture();
        let a = unit_proposal(&fx, "a", "A", "# 定理 A", Value::Null);
        let b = unit_proposal(&fx, "b", "B", "第一段内容。", json!(staged_id(&a, "u")));
        // C only references B; staging it requires planning A as well.
        let c = unit_proposal(&fx, "c", "C", "# 定理 B", json!(staged_id(&b, "u")));
        assert_eq!(c["status"], "staged", "{c}");
        assert_eq!(c["dependencies"].as_array().unwrap().len(), 1);
        let preview =
            preview_impact(&fx.root, INV, c["change_set_id"].as_str().unwrap(), 1).unwrap();
        assert_eq!(preview.planned_with.len(), 2);
        assert_eq!(
            preview.impact.status,
            mathscape_domain::ImpactPlanStatus::Ready
        );
        // Batch order is topological regardless of the selection order.
        let plan = plan_batch(&fx.root, INV, vec![sel(&b), sel(&a)]).unwrap();
        assert_eq!(
            plan.selections[0].change_set_id,
            a["change_set_id"].as_str().unwrap()
        );
        accept(&fx, vec![sel(&b), sel(&a)]).unwrap();
        assert_eq!(state(&fx, &c), "staged");
        accept(&fx, vec![sel(&c)]).unwrap();
        assert_eq!(state(&fx, &c), "accepted");
    }

    #[test]
    fn discard_blocks_dependents_by_default_and_cascades_on_request() {
        let fx = fixture();
        let a = unit_proposal(&fx, "a", "A", "# 定理 A", Value::Null);
        let b = unit_proposal(&fx, "b", "B", "第一段内容。", json!(staged_id(&a, "u")));
        let c = unit_proposal(&fx, "c", "C", "# 定理 B", json!(staged_id(&b, "u")));
        let outcome = discard(&fx.root, INV, vec![sel(&a)], false, None).unwrap();
        assert_eq!(outcome.discarded.len(), 1);
        assert_eq!(outcome.blocked.len(), 2);
        assert_eq!(state(&fx, &b), "blocked");
        assert_eq!(state(&fx, &c), "blocked");
        let b_debts = record(&fx, &b).result["debts"].to_string();
        assert!(b_debts.contains("dependency_discarded"), "{b_debts}");
        assert!(
            record(&fx, &c).result["debts"]
                .to_string()
                .contains("dependency_blocked")
        );
        // Blocked versions can still be discarded.
        discard(&fx.root, INV, vec![sel(&b)], false, None).unwrap();
        assert_eq!(state(&fx, &b), "discarded");

        let fx = fixture();
        let a = unit_proposal(&fx, "a", "A", "# 定理 A", Value::Null);
        let b = unit_proposal(&fx, "b", "B", "第一段内容。", json!(staged_id(&a, "u")));
        let c = unit_proposal(&fx, "c", "C", "# 定理 B", json!(staged_id(&b, "u")));
        let outcome = discard(&fx.root, INV, vec![sel(&a)], true, Some("不需要".into())).unwrap();
        assert_eq!(outcome.discarded.len(), 3);
        assert_eq!(state(&fx, &b), "discarded");
        assert_eq!(state(&fx, &c), "discarded");
        let decisions = open_store(&fx.root)
            .unwrap()
            .change_set_decisions(INV)
            .unwrap();
        assert_eq!(
            decisions.iter().filter(|d| d.kind == "discarded").count(),
            3
        );
        assert_eq!(commit_count(&fx), 0);
    }

    #[test]
    fn superseding_blocks_dependents_without_retargeting() {
        let fx = fixture();
        let a = unit_proposal(&fx, "a", "A", "# 定理 A", Value::Null);
        let b = unit_proposal(&fx, "b", "B", "第一段内容。", json!(staged_id(&a, "u")));
        let c = unit_proposal(&fx, "c", "C", "# 定理 B", json!(staged_id(&b, "u")));
        let a2 = propose(
            &fx,
            json!({
                "request_id": "a-v2", "rationale": "改标题",
                "supersedes": {
                    "change_set_id": a["change_set_id"], "version": 1,
                    "proposal_fingerprint": a["proposal_fingerprint"]
                },
                "proposed_objects": [
                    span(&fx, "s", "# 定理 A", "inline"),
                    unit("u", "A（新）", Value::Null, json!(["$new:s"]))
                ]
            }),
        );
        assert_eq!(a2["version"], 2);
        assert_eq!(state(&fx, &a), "superseded");
        assert_eq!(state(&fx, &b), "blocked");
        assert_eq!(state(&fx, &c), "blocked");
        assert!(
            record(&fx, &b).result["debts"]
                .to_string()
                .contains("dependency_superseded")
        );
        let dependencies = open_store(&fx.root)
            .unwrap()
            .dependencies_for(INV, b["change_set_id"].as_str().unwrap(), 1)
            .unwrap();
        assert_eq!(dependencies[0].depends_on_version, 1, "never retargeted");
        assert!(
            plan_batch(&fx.root, INV, vec![sel(&b)])
                .unwrap_err()
                .contains("proposal_not_staged")
        );
    }

    #[test]
    fn investigation_spans_rounds_and_rounds_are_bound_to_one_investigation() {
        let fx = fixture();
        let a = unit_proposal(&fx, "a", "A", "# 定理 A", Value::Null);
        // A second round of the same sandbox session sees and builds on A.
        let (read, is_error) = call_as(
            &fx,
            "round-2",
            Some(INV),
            "get_change_set",
            json!({ "change_set_id": a["change_set_id"] }),
        );
        assert!(!is_error);
        assert_eq!(read["status"], "ok");
        let (b, _) = call_as(
            &fx,
            "round-2",
            Some(INV),
            "propose_changes",
            json!({
                "request_id": "b", "rationale": "子",
                "proposed_objects": [span(&fx, "s", "第一段内容。", "inline"),
                    unit("u", "B", json!(staged_id(&a, "u")), json!(["$new:s"]))]
            }),
        );
        assert_eq!(b["status"], "staged", "{b}");
        assert_eq!(b["investigation_id"], INV);
        assert_eq!(b["dependencies"][0]["change_set_id"], a["change_set_id"]);
        // round-1 is bound to INV; claiming another investigation is refused.
        let (refused, is_error) = call_as(
            &fx,
            "round-1",
            Some("sandbox:other"),
            "propose_changes",
            json!({
                "request_id": "x", "rationale": "越权",
                "proposed_objects": [span(&fx, "s", "# 定理 B", "inline"),
                    unit("u", "X", Value::Null, json!(["$new:s"]))]
            }),
        );
        assert!(is_error, "{refused}");
        assert!(
            refused.to_string().contains("investigation_mismatch"),
            "{refused}"
        );
        // Without an adapter value the registered binding is used.
        let (read, _) = call_as(
            &fx,
            "round-1",
            None,
            "get_change_set",
            json!({ "change_set_id": a["change_set_id"] }),
        );
        assert_eq!(read["status"], "ok");
        // Another investigation cannot read it.
        let (read, _) = call_as(
            &fx,
            "round-9",
            Some("sandbox:other"),
            "get_change_set",
            json!({ "change_set_id": a["change_set_id"] }),
        );
        assert_eq!(read["status"], "not_found");
        let error = plan_batch(&fx.root, "sandbox:other", vec![sel(&a)]).unwrap_err();
        assert!(error.contains("proposal_not_found"), "{error}");
    }

    #[test]
    fn locator_failures_are_explicit_diagnostics() {
        let fx = fixture();
        let missing = propose(
            &fx,
            json!({
                "request_id": "dangling", "rationale": "悬空",
                "proposed_objects": [span(&fx, "s", "# 定理 A", "inline"),
                    unit("u", "X", json!("mathscape:source-unit/nope"), json!(["$new:s"]))]
            }),
        );
        assert_eq!(missing["status"], "blocked");
        assert!(
            codes(&missing).contains(&"dangling_staged_ref".to_owned()),
            "{missing}"
        );

        // No canonical PDF mapping for this snapshot.
        let page = propose(
            &fx,
            json!({
                "request_id": "page", "rationale": "页",
                "proposed_objects": [span(&fx, "s", "# 定理 A", "page"),
                    unit("u", "X", Value::Null, json!(["$new:s"]))]
            }),
        );
        assert!(
            codes(&page).contains(&"page_mapping_unavailable".to_owned()),
            "{page}"
        );

        // The blank line between blocks belongs to no canonical block.
        let (start, _) = range("\n\n第一段");
        let block = propose(
            &fx,
            json!({
                "request_id": "block", "rationale": "块",
                "proposed_objects": [
                    { "local_ref": "s", "kind": "source_span", "op": "create", "payload": {
                        "artifact_id": fx.md, "md_byte_range": { "start": start + 1, "end": start + 2 },
                        "granularity": "block", "quote": "\n" }},
                    unit("u", "X", Value::Null, json!(["$new:s"]))]
            }),
        );
        assert!(
            codes(&block).contains(&"block_locator_unavailable".to_owned()),
            "{block}"
        );

        // Quote is cut-then-compared; text elsewhere in the snapshot does not count.
        let (start, end) = range("# 定理 A");
        let mismatch = propose(
            &fx,
            json!({
                "request_id": "quote", "rationale": "引文",
                "proposed_objects": [
                    { "local_ref": "s", "kind": "source_span", "op": "create", "payload": {
                        "artifact_id": fx.md, "md_byte_range": { "start": start, "end": end },
                        "granularity": "inline", "quote": "# 定理 B" }},
                    unit("u", "X", Value::Null, json!(["$new:s"]))]
            }),
        );
        assert_eq!(codes(&mismatch)[0], "quote_mismatch");
        let normalized = propose(
            &fx,
            json!({
                "request_id": "quote-ws", "rationale": "空白",
                "proposed_objects": [
                    { "local_ref": "s", "kind": "source_span", "op": "create", "payload": {
                        "artifact_id": fx.md, "md_byte_range": { "start": start, "end": end },
                        "granularity": "inline", "quote": "#  定理   A" }},
                    unit("u", "X", Value::Null, json!(["$new:s"]))]
            }),
        );
        assert_eq!(normalized["status"], "staged", "{normalized}");
    }

    #[test]
    fn proposal_span_hash_matches_discovery_semantics() {
        let fx = fixture();
        let a = unit_proposal(&fx, "a", "A", "第一段内容。", Value::Null);
        let draft = &a["compiled_operations"][0]["CreateSourceSpan"]["draft"];
        let draft = if draft.is_null() {
            &a["compiled_operations"][0]["draft"]
        } else {
            draft
        };
        assert_eq!(
            draft["normalized_text_hash"],
            json!(mathscape_orchestrator::source_text_hash("第一段内容。").as_str())
        );
        let (start, end) = range("第一段内容。");
        let expected_id = mathscape_orchestrator::markdown_span_id(
            &mathscape_domain::StableId::parse(fx.md.clone()).unwrap(),
            &mathscape_domain::TextByteRange {
                start: start as u64,
                end: end as u64,
            },
        );
        assert_eq!(staged_id(&a, "s"), expected_id.to_string());
    }

    fn locate(fx: &Fx, args: Value) -> Value {
        let (result, is_error) = call_as(fx, "round-1", Some(INV), "material.locate", args);
        assert!(!is_error, "{result}");
        result
    }

    /// `material.locate` returns ranges that pass R2 with the same quote,
    /// and `propose_changes` bounds a span at 4 KiB.
    #[test]
    fn located_ranges_pass_the_quote_check_and_long_spans_are_refused() {
        let fx = fixture();
        for (index, quote) in ["第一段内容。", "#  定理   A", "第二段内容。 "]
            .into_iter()
            .enumerate()
        {
            let found = locate(&fx, json!({ "artifact_id": fx.md, "quote": quote }));
            assert_eq!(found["status"], "ok", "{quote}: {found}");
            assert!(
                !found["block_ids"].as_array().unwrap().is_empty(),
                "{found}"
            );
            assert_eq!(found["page_granularity_available"], false, "{found}");
            let proposal = propose(
                &fx,
                json!({
                    "request_id": format!("locate-{index}"), "rationale": "定位",
                    "proposed_objects": [
                        { "local_ref": "s", "kind": "source_span", "op": "create", "payload": {
                            "artifact_id": fx.md, "md_byte_range": found["md_byte_range"],
                            "granularity": "inline", "quote": quote }},
                        unit("u", "X", Value::Null, json!(["$new:s"]))]
                }),
            );
            assert_eq!(proposal["status"], "staged", "{quote}: {proposal}");
        }
        let ambiguous = locate(&fx, json!({ "artifact_id": fx.md, "quote": "段内容。" }));
        assert_eq!(ambiguous["status"], "ambiguous", "{ambiguous}");
        assert_eq!(ambiguous["candidate_count"], 2);
        let (second, _) = range("第二段内容。");
        let narrowed = locate(
            &fx,
            json!({ "artifact_id": fx.md, "quote": "段内容。",
                    "within": { "start": second, "end": MD.len() } }),
        );
        assert_eq!(narrowed["status"], "ok", "{narrowed}");
        assert_eq!(
            narrowed["md_byte_range"]["start"].as_u64().unwrap() as usize,
            second + "第二".len()
        );
        let missing = locate(&fx, json!({ "artifact_id": fx.md, "quote": "第三段" }));
        assert_eq!(missing["status"], "not_found");
        let too_long = locate(
            &fx,
            json!({ "artifact_id": fx.md, "quote": "长".repeat(2000) }),
        );
        assert_eq!(too_long["diagnostics"][0]["code"], "span_too_long");

        // A span over 4 KiB is refused with span_too_long.
        let long_md = format!("{}\n", "长句。".repeat(600));
        let mut pool = ArtifactPool::open(&fx.root).unwrap();
        let long = pool
            .import_bytes(
                long_md.as_bytes(),
                ArtifactMetadata::new(
                    None,
                    MediaType::parse("text/markdown").unwrap(),
                    Some("long.md".into()),
                    None,
                    RightsRecord::new(RightsStatus::NotAssessed, vec![], None).unwrap(),
                ),
                ActorRef::parse("test").unwrap(),
            )
            .unwrap()
            .stable_id()
            .to_string();
        drop(pool);
        let blocked = propose(
            &fx,
            json!({
                "request_id": "long", "rationale": "整章",
                "proposed_objects": [
                    { "local_ref": "s", "kind": "source_span", "op": "create", "payload": {
                        "artifact_id": long, "md_byte_range": { "start": 0, "end": long_md.len() - 1 },
                        "granularity": "inline", "quote": long_md.trim_end() }},
                    unit("u", "X", Value::Null, json!(["$new:s"]))]
            }),
        );
        assert_eq!(blocked["status"], "blocked");
        assert_eq!(codes(&blocked), ["span_too_long"], "{blocked}");
    }

    fn list(fx: &Fx, round: &str, investigation: &str, args: Value) -> Value {
        let (result, is_error) = call_as(fx, round, Some(investigation), "list_change_sets", args);
        assert!(!is_error, "{result}");
        result
    }

    /// Sandbox acceptance round 3: a later round (no tool results in the
    /// replayed history) finds its blocked proposal with `list_change_sets`
    /// and revises it with the returned `supersedes`, producing v2 of the
    /// same change set instead of a new one. Strictly per investigation.
    #[test]
    fn list_change_sets_lets_a_later_round_revise_its_blocked_proposal() {
        let fx = fixture();
        let blocked = propose(
            &fx,
            json!({
                "request_id": "first", "rationale": "登记定理 A（父对象写错）",
                "proposed_objects": [span(&fx, "s", "# 定理 A", "inline"),
                    unit("u", "定理 A", json!("mathscape:source-unit/nope"), json!(["$new:s"]))]
            }),
        );
        assert_eq!(blocked["status"], "blocked", "{blocked}");
        let staged = unit_proposal(&fx, "second", "定理 B", "第二段内容。", Value::Null);
        assert_eq!(staged["status"], "staged", "{staged}");

        // Round 2 only knows the investigation.
        let listed = list(&fx, "round-2", INV, json!({}));
        assert_eq!(listed["status"], "ok");
        assert_eq!(listed["investigation_id"], INV);
        assert_eq!(listed["total"], 2);
        let entries = listed["change_sets"].as_array().unwrap();
        let entry = entries
            .iter()
            .find(|entry| entry["change_set_id"] == blocked["change_set_id"])
            .unwrap_or_else(|| panic!("{listed}"));
        assert_eq!(entry["request_id"], "first");
        assert_eq!(entry["title"], "登记定理 A（父对象写错）");
        assert_eq!(entry["active"]["version"], 1);
        assert_eq!(entry["active"]["state"], "blocked");
        assert_eq!(
            entry["active"]["blocking_codes"],
            json!(["dangling_staged_ref"])
        );
        assert_eq!(
            entry["versions"],
            json!([{
                "version": 1, "state": "blocked", "request_id": "first",
                "created_at": entry["active"]["created_at"]
            }])
        );
        let supersedes = entry["supersedes"].clone();
        assert_eq!(
            supersedes["proposal_fingerprint"],
            blocked["proposal_fingerprint"]
        );

        let revised = call_as(
            &fx,
            "round-2",
            Some(INV),
            "propose_changes",
            json!({
                "request_id": "first-fixed", "rationale": "登记定理 A",
                "supersedes": supersedes,
                "proposed_objects": [span(&fx, "s", "# 定理 A", "inline"),
                    unit("u", "定理 A", Value::Null, json!(["$new:s"]))]
            }),
        )
        .0;
        assert_eq!(revised["status"], "staged", "{revised}");
        assert_eq!(revised["change_set_id"], blocked["change_set_id"]);
        assert_eq!(revised["version"], 2);

        let listed = list(&fx, "round-3", INV, json!({ "pending_only": true }));
        assert_eq!(listed["total"], 2, "{listed}");
        let entry = listed["change_sets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["change_set_id"] == blocked["change_set_id"])
            .unwrap()
            .clone();
        assert_eq!(entry["active"]["version"], 2);
        assert_eq!(entry["active"]["state"], "staged");
        assert_eq!(entry["active"]["blocking_codes"], json!([]));
        let states: Vec<_> = entry["versions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|version| (version["version"].clone(), version["state"].clone()))
            .collect();
        assert_eq!(
            states,
            [(json!(1), json!("superseded")), (json!(2), json!("staged"))]
        );

        // Accepted: listed by default with no `supersedes`; hidden by pending_only.
        accept(&fx, vec![sel(&staged)]).unwrap();
        let all = list(&fx, "round-3", INV, json!({}));
        let accepted = all["change_sets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["change_set_id"] == staged["change_set_id"])
            .unwrap();
        assert_eq!(accepted["active"]["state"], "accepted");
        assert_eq!(accepted["supersedes"], Value::Null);
        let pending = list(
            &fx,
            "round-3",
            INV,
            json!({ "pending_only": true, "limit": 5 }),
        );
        assert_eq!(pending["total"], 1, "{pending}");
        let limited = list(&fx, "round-3", INV, json!({ "limit": 1 }));
        assert_eq!(limited["change_sets"].as_array().unwrap().len(), 1);
        assert_eq!(limited["truncated"], true);

        // Another investigation sees nothing of this one.
        let other = list(&fx, "round-9", "sandbox:other", json!({}));
        assert_eq!(other["total"], 0, "{other}");
        assert_eq!(other["change_sets"], json!([]));
        let (bad, is_error) = call_as(
            &fx,
            "round-3",
            Some(INV),
            "list_change_sets",
            json!({ "limit": 0 }),
        );
        assert!(is_error, "{bad}");
    }

    /// Rewrites the accepted payload of `object_id` in place, to stage a head
    /// that already contains an ink evidence span or a broken object.
    fn rewrite_head_payload(fx: &Fx, object_id: &str, payload: Value) {
        rusqlite::Connection::open(fx.root.join("mathscape.sqlite3"))
            .unwrap()
            .execute(
                "UPDATE map_object_revisions SET payload_json = ?2 WHERE object_id = ?1",
                rusqlite::params![object_id, payload.to_string()],
            )
            .unwrap();
    }

    /// Regression of the sandbox dialogue-3 test: a handwritten-manuscript
    /// span that was copied into the sandbox with the checkpoint made every
    /// proposal `invalid_locator`. Ink spans are valid locators; any other
    /// pre-existing head problem on an untouched object is a `head_integrity`
    /// warning naming the object, never blocking, and accept still commits.
    #[test]
    fn unrelated_head_problems_never_block_a_proposal() {
        let fx = fixture();
        let a = unit_proposal(&fx, "a", "定理 A", "# 定理 A", Value::Null);
        accept(&fx, vec![sel(&a)]).unwrap();
        let head_span = staged_id(&a, "s");
        rewrite_head_payload(
            &fx,
            &head_span,
            json!({ "payload_kind": "span", "payload": {
                "granularity": "inline", "layout": "other", "page": null,
                "bounding_boxes": [], "marker_block_ids": [], "markdown": null,
                "exact_text_artifact": null, "normalized_text_hash": null,
                "ink": {
                    "snapshot_artifact": format!("mathscape:artifact/sha256/{}", "9".repeat(64)),
                    "page_id": "p0", "stroke_ids": ["s1"], "selection_mode": "lasso"
                }
            }}),
        );
        let b = unit_proposal(&fx, "b", "定理 B", "# 定理 B", Value::Null);
        assert_eq!(b["status"], "staged", "{b}");
        assert!(codes(&b).is_empty(), "{b}");

        // Now a genuinely broken head span (no locator at all).
        rewrite_head_payload(
            &fx,
            &head_span,
            json!({ "payload_kind": "span", "payload": {
                "granularity": "inline", "markdown": null, "page": null
            }}),
        );
        let c = unit_proposal(&fx, "c", "第一段", "第一段内容。", Value::Null);
        assert_eq!(c["status"], "staged", "{c}");
        let warning = c["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["code"] == "head_integrity")
            .unwrap_or_else(|| panic!("{c}"));
        assert_eq!(warning["level"], "warn");
        assert_eq!(warning["target_id"], json!(head_span));
        assert!(warning["local_ref"].is_null());
        assert!(c["debts"].as_array().unwrap().is_empty(), "{c}");
        accept(&fx, vec![sel(&b), sel(&c)]).unwrap();
        assert_eq!(state(&fx, &c), "accepted");
        assert!(has_object(&fx, &staged_id(&c, "u")));
    }

    #[test]
    fn retired_span_with_the_same_id_blocks_as_span_inactive() {
        let fx = fixture();
        let a = unit_proposal(&fx, "a", "A", "# 定理 A", Value::Null);
        accept(&fx, vec![sel(&a)]).unwrap();
        rusqlite::Connection::open(fx.root.join("mathscape.sqlite3"))
            .unwrap()
            .execute(
                "UPDATE map_object_revisions SET lifecycle = 'deprecated' WHERE object_id = ?1",
                [staged_id(&a, "s")],
            )
            .unwrap();
        let again = unit_proposal(&fx, "again", "A2", "# 定理 A", Value::Null);
        assert_eq!(again["status"], "blocked");
        assert!(
            codes(&again).contains(&"span_inactive".to_owned()),
            "{again}"
        );
    }

    #[test]
    fn investigation_projection_marks_staged_objects_replacements_and_conflicts() {
        let fx = fixture();
        let a = unit_proposal(&fx, "a", "A", "# 定理 A", Value::Null);
        let unit_id = staged_id(&a, "u");
        let (accepted, _) = call_as(
            &fx,
            "round-1",
            Some(INV),
            "graph.get",
            json!({ "node_id": unit_id, "scope": "accepted" }),
        );
        assert_eq!(accepted["status"], "not_found");
        let (staged, _) = call_as(
            &fx,
            "round-1",
            Some(INV),
            "graph.get",
            json!({ "node_id": unit_id, "scope": "investigation" }),
        );
        assert_eq!(staged["status"], "ok", "{staged}");
        assert_eq!(staged["node"]["staged"], true);
        assert_eq!(staged["node"]["change_set_id"], a["change_set_id"]);
        assert_eq!(staged["node"]["change_set_version"], 1);

        accept(&fx, vec![sel(&a)]).unwrap();
        let revision = open_store(&fx.root)
            .unwrap()
            .map_edit_snapshot()
            .unwrap()
            .objects
            .into_iter()
            .find(|o| o.object_id == unit_id)
            .unwrap()
            .revision;
        let edit = |request: &str, title: &str| {
            propose(
                &fx,
                json!({
                    "request_id": request, "rationale": "改标题",
                    "proposed_objects": [{ "local_ref": "e", "kind": "source_unit", "op": "edit",
                        "target_id": unit_id, "expected_revision": revision,
                        "changes": { "display_title": { "action": "set", "value": title } } }]
                }),
            )
        };
        let e1 = edit("e1", "A 改");
        assert_eq!(e1["status"], "staged", "{e1}");
        let (node, _) = call_as(
            &fx,
            "round-1",
            Some(INV),
            "graph.get",
            json!({ "node_id": unit_id, "scope": "investigation" }),
        );
        assert_eq!(node["node"]["label"], "A 改", "{node}");
        assert_eq!(node["node"]["staged"], true);
        assert_eq!(node["node"]["replaces_revision"], json!(revision));
        let (formal, _) = call_as(
            &fx,
            "round-1",
            Some(INV),
            "graph.get",
            json!({ "node_id": unit_id, "scope": "accepted" }),
        );
        assert_eq!(formal["node"]["label"], "A");

        edit("e2", "A 另改");
        let (node, _) = call_as(
            &fx,
            "round-1",
            Some(INV),
            "graph.get",
            json!({ "node_id": unit_id, "scope": "investigation" }),
        );
        assert_eq!(
            node["node"]["label"], "A",
            "conflicting edits keep the accepted version"
        );
        assert_eq!(
            node["node"]["staged_conflict"]["change_sets"]
                .as_array()
                .unwrap()
                .len(),
            2
        );

        // The Desktop map uses the same projection.
        let service = crate::DesktopService::open_with_credential_store(
            &fx.root,
            std::sync::Arc::new(mathscape_llm::MemoryCredentialResolver::default()),
        )
        .unwrap()
        .with_investigation(Some(INV.into()));
        let snapshot = serde_json::to_value(service.snapshot().unwrap()).unwrap();
        assert_eq!(snapshot["investigation"]["investigation_id"], INV);
        assert_eq!(
            snapshot["investigation"]["conflicts"][0]["object_id"],
            json!(unit_id)
        );
    }

    #[test]
    fn sandbox_session_proposals_never_touch_the_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let mother = dir.path().join("mother");
        let fx = fixture_at(mother.clone(), tempfile::tempdir().unwrap());
        let before = mathscape_sandbox::fingerprint_workspace(&mother).unwrap();
        let home = mathscape_sandbox::SandboxHome::open(dir.path().join("sandbox")).unwrap();
        let checkpoint = home.register_checkpoint(&mother, None).unwrap();
        let session = home.start_session(&checkpoint.checkpoint_id).unwrap();
        let copy = Fx {
            _dir: tempfile::tempdir().unwrap(),
            root: session.workspace_root.clone().unwrap(),
            md: fx.md.clone(),
        };
        let a = unit_proposal(&copy, "a", "A", "# 定理 A", Value::Null);
        accept(&copy, vec![sel(&a)]).unwrap();
        assert!(has_object(&copy, &staged_id(&a, "u")));
        assert!(!has_object(&fx, &staged_id(&a, "u")));
        assert!(
            mathscape_sandbox::fingerprint_workspace(&mother)
                .unwrap()
                .same_content(&before)
        );
    }

    fn session_view(id: &str, root: Option<&str>) -> mathscape_sandbox::SessionView {
        mathscape_sandbox::SessionView {
            sandbox_session_id: id.into(),
            state: if root.is_some() {
                mathscape_sandbox::SessionState::Active
            } else {
                mathscape_sandbox::SessionState::Discarded
            },
            checkpoint_id: "cp".into(),
            checkpoint_digest: None,
            created_at: "unix:0".into(),
            last_exported_at: None,
            export_count: 0,
            discarded_at: None,
            workspace_root: root.map(PathBuf::from),
        }
    }

    #[test]
    fn commands_only_reach_this_windows_investigations() {
        let own_root = Path::new("/ws/sandbox-copy");
        let own = Some(("sandbox:s1", own_root));
        // The window's own investigation.
        assert_eq!(
            authorize_investigation("sandbox:s1", own, None).unwrap(),
            own_root
        );
        // Another live sandbox session reviewed from the dock: its copy.
        let other = session_view("s2", Some("/sandbox/s2/workspace"));
        assert_eq!(
            authorize_investigation("sandbox:s2", own, Some(&other)).unwrap(),
            Path::new("/sandbox/s2/workspace")
        );
        // The session lookup must name the same session.
        assert!(authorize_investigation("sandbox:s3", own, Some(&other)).is_err());
        // A discarded session has no copy left.
        let discarded = session_view("s2", None);
        assert!(authorize_investigation("sandbox:s2", own, Some(&discarded)).is_err());
        // Unknown session, thread-level ids, empty ids and non-sandbox
        // investigations (e.g. a round-scoped CLI investigation) are refused.
        for foreign in ["sandbox:s9", "sandbox:s1:d1", "sandbox:", "round-1", ""] {
            let error = authorize_investigation(foreign, own, None).unwrap_err();
            assert!(
                error.starts_with("investigation_not_in_workspace"),
                "{foreign}"
            );
        }
        // The mother workspace has no investigation of its own.
        assert!(authorize_investigation("sandbox:s1", None, None).is_err());
    }

    /// Staged objects live only in the investigation projection: the formal
    /// head, the accepted map and landscape, default search, the formal
    /// edit entry and the mother map never contain them.
    #[test]
    fn staged_objects_stay_out_of_the_head_search_and_edit_entries() {
        let fx = fixture();
        let a = unit_proposal(&fx, "a", "暂存专用标题", "# 定理 A", Value::Null);
        assert_eq!(a["status"], "staged", "{a}");
        let (unit_id, span_id) = (staged_id(&a, "u"), staged_id(&a, "s"));
        let store = open_store(&fx.root).unwrap();
        let head = store.map_edit_snapshot().unwrap();
        assert_eq!(head.base_commit, None, "propose never moves the head");
        assert!(!has_object(&fx, &unit_id) && !has_object(&fx, &span_id));
        let landscape = store.landscape_snapshot().unwrap();
        assert!(
            landscape
                .sources()
                .objects
                .iter()
                .all(|object| object.stable_id.as_str() != unit_id)
        );
        // The formal edit entry point works on the head only.
        assert!(mathscape_orchestrator::map_edit::get_edit_context(&head, &unit_id).is_err());
        // Default search answers from the accepted map.
        let (search, _) = call_as(
            &fx,
            "round-1",
            Some(INV),
            "workspace.search",
            json!({ "query": "暂存专用标题" }),
        );
        assert!(!search.to_string().contains(&unit_id), "{search}");
        // The mother map (no investigation) does not show it; the bound
        // window does, through the shared projection.
        let open = |investigation: Option<&str>| {
            let service = crate::DesktopService::open(&fx.root)
                .unwrap()
                .with_investigation(investigation.map(str::to_owned));
            serde_json::to_value(service.snapshot().unwrap()).unwrap()
        };
        let mother = open(None);
        assert!(mother["investigation"].is_null());
        assert!(!mother["landscape_graph"].to_string().contains(&unit_id));
        let window = open(Some(INV));
        assert!(window["landscape_graph"].to_string().contains(&unit_id));
        assert_eq!(window["investigation"]["staged"][&unit_id]["staged"], true);
        assert_eq!(
            window["investigation"]["staged"][&unit_id]["replaces_revision"],
            Value::Null
        );
    }

    #[test]
    fn neighborhood_uses_the_same_projection_and_labels_scope() {
        let fx = fixture();
        let a = unit_proposal(&fx, "a", "A", "# 定理 A", Value::Null);
        let unit_id = staged_id(&a, "u");
        let (hood, _) = call_as(
            &fx,
            "round-1",
            Some(INV),
            "graph.neighborhood",
            json!({ "seed_ids": [unit_id], "depth": 1, "scope": "investigation" }),
        );
        assert_eq!(hood["applied"]["scope"], "investigation", "{hood}");
        let nodes = hood["nodes"].as_array().unwrap();
        let seed = nodes
            .iter()
            .find(|node| node["id"] == json!(unit_id))
            .unwrap();
        assert_eq!(seed["staged"], true);
        assert_eq!(seed["scope"], "staged");
        assert_eq!(seed["change_set_id"], a["change_set_id"]);
        assert!(
            nodes
                .iter()
                .any(|node| node["id"] == json!(staged_id(&a, "s")) && node["staged"] == true),
            "{hood}"
        );
        // After acceptance the same node is labelled accepted.
        accept(&fx, vec![sel(&a)]).unwrap();
        let (hood, _) = call_as(
            &fx,
            "round-1",
            Some(INV),
            "graph.neighborhood",
            json!({ "seed_ids": [unit_id], "depth": 1, "scope": "investigation" }),
        );
        let seed = hood["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == json!(unit_id))
            .cloned()
            .unwrap();
        assert_eq!(seed["staged"], false, "{hood}");
        assert_eq!(seed["scope"], "accepted");
        // Without an investigation the call falls back to accepted.
        let (plain, _) = call_as(
            &fx,
            "round-unbound",
            None,
            "graph.neighborhood",
            json!({ "seed_ids": [unit_id], "depth": 1, "scope": "investigation" }),
        );
        assert_eq!(plain["applied"]["scope"], "accepted");
        assert!(
            plain["diagnostics"]
                .to_string()
                .contains("scope_not_supported"),
            "{plain}"
        );
    }

    #[test]
    fn pending_view_resolves_anchors_on_the_server() {
        let fx = fixture();
        let a = unit_proposal(&fx, "a", "A", "第一段内容。", Value::Null);
        let queue = list_queue(&fx.root, INV, Default::default()).unwrap();
        let anchor = &queue.items[0].anchors[0];
        let (start, end) = range("第一段内容。");
        assert_eq!(anchor.span_ref, "s");
        assert_eq!(anchor.origin, "new");
        assert_eq!(anchor.artifact, fx.md);
        assert_eq!(
            anchor.range,
            crate::change_set_anchors::AnchorRange {
                start: start as u64,
                end: end as u64
            }
        );
        assert_eq!(anchor.span_id.as_deref(), Some(staged_id(&a, "s").as_str()));
        assert!(anchor.compiled && anchor.verified);
        assert_eq!(anchor.excerpt, "第一段内容。");
        // A later proposal that cites the accepted span by id gets the same
        // anchor resolved from the head map.
        accept(&fx, vec![sel(&a)]).unwrap();
        let span_id = staged_id(&a, "s");
        propose(
            &fx,
            json!({
                "request_id": "b", "rationale": "引用已有证据",
                "proposed_objects": [unit("u", "B", Value::Null, json!([span_id]))]
            }),
        );
        let queue = list_queue(&fx.root, INV, Default::default()).unwrap();
        let anchors = &queue.items[0].anchors;
        assert_eq!(anchors.len(), 1, "{anchors:?}");
        assert_eq!(anchors[0].origin, "head");
        assert_eq!(anchors[0].span_ref, span_id);
        assert_eq!(anchors[0].excerpt, "第一段内容。");
        assert!(anchors[0].verified);
        // The snapshot is served for review; an unrelated artifact is not.
        let snapshot = change_set_snapshot(&fx.root, INV, &fx.md, Default::default()).unwrap();
        assert_eq!(snapshot.document.source, MD);
        assert_eq!(snapshot.conversion_id, None);
        let other =
            change_set_snapshot(&fx.root, "sandbox:other", &fx.md, Default::default()).unwrap_err();
        assert!(other.starts_with("snapshot_not_referenced"), "{other}");
    }

    #[test]
    fn a_sandbox_snapshot_is_readable_from_the_mother_window() {
        let dir = tempfile::tempdir().unwrap();
        let mother = dir.path().join("mother");
        let fx = fixture_at(mother.clone(), tempfile::tempdir().unwrap());
        let home = mathscape_sandbox::SandboxHome::open(dir.path().join("sandbox")).unwrap();
        let checkpoint = home.register_checkpoint(&mother, None).unwrap();
        let session = home.start_session(&checkpoint.checkpoint_id).unwrap();
        let copy_root = session.workspace_root.clone().unwrap();
        // A snapshot that only exists in the sandbox copy (made there, e.g.
        // by a Markdown patch during the dialogue).
        const NEW: &str = "# 引理 C\n\n只在沙箱里的段落。\n";
        let mut pool = ArtifactPool::open(&copy_root).unwrap();
        let metadata = ArtifactMetadata::new(
            None,
            MediaType::parse("text/markdown").unwrap(),
            Some("sandbox.md".into()),
            None,
            RightsRecord::new(RightsStatus::NotAssessed, vec![], None).unwrap(),
        );
        let new_md = pool
            .import_bytes(NEW.as_bytes(), metadata, ActorRef::parse("test").unwrap())
            .unwrap()
            .stable_id()
            .to_string();
        drop(pool);
        let copy = Fx {
            _dir: tempfile::tempdir().unwrap(),
            root: copy_root.clone(),
            md: new_md.clone(),
        };
        let investigation = sandbox_investigation_id(&session.sandbox_session_id);
        let quote = "只在沙箱里的段落。";
        let start = NEW.find(quote).unwrap();
        let (result, is_error) = call_as(
            &copy,
            "round-1",
            Some(&investigation),
            "propose_changes",
            json!({
                "request_id": "c", "rationale": "沙箱新快照",
                "proposed_objects": [
                    { "local_ref": "s", "kind": "source_span", "op": "create", "payload": {
                        "artifact_id": new_md, "md_byte_range": { "start": start, "end": start + quote.len() },
                        "granularity": "inline", "quote": quote }},
                    unit("u", "C", Value::Null, json!(["$new:s"]))
                ]
            }),
        );
        assert!(!is_error, "{result}");
        // The mother-workspace window has no investigation of its own; the
        // live session resolves to the sandbox copy.
        let live = home.live_session(&session.sandbox_session_id).unwrap();
        let root = authorize_investigation(&investigation, None, Some(&live)).unwrap();
        assert_eq!(root, copy_root);
        let snapshot =
            change_set_snapshot(&root, &investigation, &new_md, Default::default()).unwrap();
        assert_eq!(snapshot.document.source, NEW);
        // Reading it from the mother workspace itself fails with the real
        // reason instead of silently showing nothing.
        let error =
            change_set_snapshot(&fx.root, &investigation, &new_md, Default::default()).unwrap_err();
        assert!(error.starts_with("snapshot_not_referenced"), "{error}");
    }

    fn semantic_payload(fx: &Fx, id: &str) -> Value {
        open_store(&fx.root)
            .unwrap()
            .map_edit_snapshot()
            .unwrap()
            .objects
            .into_iter()
            .find(|object| object.object_id == id)
            .map(|object| {
                json!({ "lifecycle": object.lifecycle, "payload": object.payload["payload"] })
            })
            .unwrap_or(Value::Null)
    }

    /// 语义层端到端：Agent 提案 → 用户接受 → 可信度不被提升 → 服务端核对
    /// mathlib 名称 → 退役对齐线时挂着的账自动失效。
    #[test]
    fn semantic_change_set_accepts_without_raising_trust_and_baseline_is_server_checked() {
        let fx = fixture();
        let proposal = propose(
            &fx,
            json!({
                "request_id": "semantic-1",
                "rationale": "定理 A 说的就是共享的单调收敛定理",
                "target_object": "e.mct",
                "proposed_objects": [
                    span(&fx, "s", "第一段内容。", "inline"),
                    unit("u", "定理 A", Value::Null, json!(["$new:s"])),
                    { "local_ref": "e.theory", "kind": "semantic_entity", "op": "create",
                      "payload": { "semantic_kind": "theory",
                                   "preferred_labels": [{ "lang": "zh", "label": "实数列" }] } },
                    { "local_ref": "e.mct", "kind": "semantic_entity", "op": "create",
                      "payload": { "semantic_kind": "concept", "home_theory": "$new:e.theory",
                                   "preferred_labels": [{ "lang": "zh", "label": "单调收敛定理" }],
                                   "mathlib_baseline": { "decl": "tendsto_atTop_ciSup", "status": "unchecked" } } },
                    { "local_ref": "a", "kind": "alignment", "op": "create",
                      "payload": { "source": "$new:u", "target": "$new:e.mct", "relation": "expresses",
                                   "source_context": { "binding": "uncontextualized", "reason": "测试材料" },
                                   "evidence_spans": ["$new:s"], "status": "context_checked" } },
                    { "local_ref": "d", "kind": "debt", "op": "create",
                      "payload": { "debt_kind": "alignment_debt", "attached_to": "$new:a", "status": "open",
                                   "obligation": "核对“有界”指上有界", "quantifier": "对所有实数列",
                                   "failure_mode": "statement" } }
                ]
            }),
        );
        assert_eq!(proposal["status"], "staged", "{proposal}");
        accept(&fx, vec![sel(&proposal)]).unwrap();

        let entity_id = staged_id(&proposal, "e.mct");
        let alignment_id = staged_id(&proposal, "a");
        let debt_id = staged_id(&proposal, "d");
        let alignment = semantic_payload(&fx, &alignment_id);
        // 接受只是写入地图：Agent 写的状态原样保留，可信度不升级。
        assert_eq!(alignment["payload"]["status"], "context_checked");
        assert_eq!(
            alignment["payload"]["trust"]["curation"], "raw",
            "{alignment}"
        );
        assert_eq!(alignment["payload"]["trust"]["proof"], "none");
        let entity = semantic_payload(&fx, &entity_id);
        assert_eq!(entity["payload"]["mathlib_baseline"]["status"], "unchecked");

        // 学习视图：只有一份材料对齐到这个共享对象 →「新的」；账未还清。
        let snapshot = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        let view = mathscape_orchestrator::semantic_view::learning_view(&snapshot);
        assert_eq!(view.materials.len(), 1, "{view:?}");
        assert_eq!(view.materials[0].artifact_id, fx.md);
        assert_eq!(view.materials[0].units[0].label, "新的");
        assert_eq!(view.materials[0].open_debts.len(), 1);
        let detail = mathscape_orchestrator::semantic_view::semantic_object_detail(
            &snapshot,
            &alignment_id,
            Default::default(),
        )
        .unwrap();
        assert_eq!(
            detail.titles.get(&entity_id).map(String::as_str),
            Some("单调收敛定理")
        );
        assert_eq!(detail.debts.len(), 1);

        // 没有 profile：什么也不写。
        let unavailable =
            mathscape_mcp::mathlib_baseline::recheck_mathlib_baselines(&fx.root, now().unwrap())
                .unwrap();
        assert!(
            matches!(
                unavailable.status.as_str(),
                "unavailable" | "committed" | "unchanged"
            ),
            "{unavailable:?}"
        );

        // 假的 mathlib 源码目录：名称存在 → confirmed。
        let mathlib = tempfile::tempdir().unwrap();
        let module_dir = mathlib.path().join("Mathlib/Order");
        std::fs::create_dir_all(&module_dir).unwrap();
        std::fs::write(
            module_dir.join("Monotone.lean"),
            "namespace Foo\nend Foo\n\ntheorem tendsto_atTop_ciSup : True := trivial\n",
        )
        .unwrap();
        let source = mathscape_tool_lean::MathlibSource {
            profile_id: "test-profile".into(),
            mathlib_version: "v4.33.1".into(),
            package_root: mathlib.path().to_path_buf(),
        };
        let report =
            mathscape_mcp::mathlib_baseline::recheck_with_source(&fx.root, &source, now().unwrap())
                .unwrap();
        assert_eq!(report.status, "committed", "{report:?}");
        assert_eq!(report.confirmed, vec!["tendsto_atTop_ciSup".to_owned()]);
        let baseline = &semantic_payload(&fx, &entity_id)["payload"]["mathlib_baseline"];
        assert_eq!(baseline["status"], "confirmed");
        assert_eq!(baseline["checked"]["mathlib_version"], "v4.33.1");
        assert_eq!(baseline["checked"]["module"], "Mathlib.Order.Monotone");
        assert_eq!(
            baseline["checked"]["location"],
            "Mathlib/Order/Monotone.lean:4"
        );
        let again =
            mathscape_mcp::mathlib_baseline::recheck_with_source(&fx.root, &source, now().unwrap())
                .unwrap();
        assert_eq!(again.status, "unchanged");

        // 审阅结论、结账只能由用户写；mathlib 核对结果只能由服务端写。
        let snapshot = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        let rev = |id: &str| {
            snapshot
                .objects
                .iter()
                .find(|object| object.object_id == id)
                .unwrap()
                .revision
                .clone()
        };
        let plan_as = |actor: &str, operation: UserChangeOperation| {
            let request = UserChangeRequest {
                request_id: "mathscape:test/semantic-review".into(),
                base_commit: snapshot.base_commit.clone(),
                reason: "审阅".into(),
                operations: vec![operation],
            };
            let impact =
                plan_map_change_over_head(&snapshot, &request, &ActorRef::parse(actor).unwrap())
                    .impact;
            impact
                .diagnostics
                .iter()
                .map(|d| d.code.clone())
                .collect::<Vec<_>>()
        };
        let review = UserChangeOperation::SetAlignmentReview {
            object_id: alignment_id.clone(),
            expected_revision: rev(&alignment_id),
            status: mathscape_domain::AlignmentReviewStatus::SemanticallyReviewed,
            note: None,
        };
        assert!(plan_as("mathscape-desktop", review.clone()).is_empty());
        assert!(plan_as("agent:codex", review).contains(&"user_only_operation".to_owned()));
        let waive = |note: Option<&str>| UserChangeOperation::SetDebtSettlement {
            object_id: debt_id.clone(),
            expected_revision: rev(&debt_id),
            settlement: mathscape_domain::DebtSettlement::Waived,
            note: note.map(str::to_owned),
        };
        assert!(!plan_as("mathscape-desktop", waive(None)).is_empty());
        assert!(plan_as("mathscape-desktop", waive(Some("课程不要求"))).is_empty());
        let pay = UserChangeOperation::SetDebtSettlement {
            object_id: debt_id.clone(),
            expected_revision: rev(&debt_id),
            settlement: mathscape_domain::DebtSettlement::Paid,
            note: None,
        };
        // 只有 claimed_paid 的账才能确认已还清。
        assert!(!plan_as("mathscape-desktop", pay).is_empty());
        let record = UserChangeOperation::RecordMathlibBaseline {
            object_id: entity_id.clone(),
            expected_revision: rev(&entity_id),
            outcome: mathscape_domain::BaselineCheckOutcome {
                status: mathscape_domain::BaselineStatus::NotFound,
                check: mathscape_domain::BaselineCheck {
                    mathlib_version: "v0".into(),
                    profile_id: "fake".into(),
                    method: mathscape_domain::BaselineCheckMethod::MathlibSource,
                    module: None,
                    location: None,
                },
            },
        };
        assert!(plan_as("mathscape-desktop", record).contains(&"server_only_operation".to_owned()));

        // Agent 提议新建理论书架，并用 edit 修改已接受共享对象的 home_theory 迁过去。
        let entity_rev = open_store(&fx.root)
            .unwrap()
            .map_edit_snapshot()
            .unwrap()
            .objects
            .into_iter()
            .find(|object| object.object_id == entity_id)
            .unwrap()
            .revision;
        let move_shelf = propose(
            &fx,
            json!({
                "request_id": "semantic-move-home-theory",
                "rationale": "新建更合适的理论书架并迁移共享对象",
                "target_object": "t.new",
                "proposed_objects": [
                    {
                        "local_ref": "t.new",
                        "kind": "semantic_entity",
                        "op": "create",
                        "payload": {
                            "semantic_kind": "theory",
                            "preferred_labels": [{ "lang": "zh", "label": "数列与单调收敛" }],
                            "aliases": ["monotone convergence", "数列极限"],
                            "plain_label": "理论：数列与单调收敛"
                        }
                    },
                    {
                        "local_ref": "move.mct",
                        "kind": "semantic_entity",
                        "op": "edit",
                        "target_id": entity_id,
                        "expected_revision": entity_rev,
                        "changes": { "home_theory": "$new:t.new" }
                    }
                ]
            }),
        );
        assert_eq!(move_shelf["status"], "staged", "{move_shelf}");
        let new_theory_id = staged_id(&move_shelf, "t.new");
        // 未审批阶段即可读取暂存语义对象详情，且 edit 对象附带已接受旧版本 payload 以便对比。
        let service = crate::DesktopService::open(&fx.root)
            .unwrap()
            .with_investigation(Some(INV.into()));
        let staged_new =
            crate::semantic::object_detail_with_scope(&service, &new_theory_id, true).unwrap();
        assert!(staged_new.staged.is_some());
        assert!(
            staged_new
                .staged
                .as_ref()
                .unwrap()
                .accepted_payload
                .is_none()
        );
        let staged_edited =
            crate::semantic::object_detail_with_scope(&service, &entity_id, true).unwrap();
        assert!(
            staged_edited
                .staged
                .as_ref()
                .unwrap()
                .accepted_payload
                .is_some()
        );
        assert_eq!(staged_edited.payload["home_theory"], json!(new_theory_id));
        accept(&fx, vec![sel(&move_shelf)]).unwrap();
        assert_eq!(
            semantic_payload(&fx, &entity_id)["payload"]["home_theory"],
            new_theory_id
        );

        // Agent 提议退役对齐线；队列视图能直接预告级联失效的账；接受后挂在上面的账自动失效。
        let revision = open_store(&fx.root)
            .unwrap()
            .map_edit_snapshot()
            .unwrap()
            .objects
            .into_iter()
            .find(|object| object.object_id == alignment_id)
            .unwrap()
            .revision;
        let retire = propose(
            &fx,
            json!({
                "request_id": "semantic-retire",
                "rationale": "这条对齐线写错了",
                "proposed_objects": [{ "local_ref": "x", "kind": "alignment", "op": "retire",
                                       "target_id": alignment_id, "expected_revision": revision }]
            }),
        );
        assert_eq!(retire["status"], "staged", "{retire}");
        let retire_queue = list_queue(&fx.root, INV, Default::default()).unwrap();
        let retire_view = &retire_queue.items[0];
        assert_eq!(
            retire_view.retire_cascades.get(&alignment_id),
            Some(&vec![debt_id.clone()])
        );
        assert!(
            retire_view
                .target_object_title
                .as_deref()
                .unwrap_or("")
                .contains("单调收敛定理")
        );
        accept(&fx, vec![sel(&retire)]).unwrap();
        assert_ne!(semantic_payload(&fx, &alignment_id)["lifecycle"], "active");
        assert_eq!(
            semantic_payload(&fx, &debt_id)["payload"]["status"],
            "obsolete"
        );
    }

    fn remap_ids(value: &mut Value, ids: &std::collections::BTreeMap<String, String>) {
        match value {
            Value::String(text) => {
                if let Some(actual) = ids.get(text.as_str()) {
                    *text = actual.clone();
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| remap_ids(item, ids)),
            Value::Object(map) => map.values_mut().for_each(|item| remap_ids(item, ids)),
            _ => {}
        }
    }

    /// 夹具 fixtures/emir/fibonacci-two-books（契约 S11）：6 个 change set
    /// 依次暂存、一次接受，学习视图给出「别的材料里见过」/「新的」/「新约定」，
    /// 接受后对齐状态、账的状态和可信度都原样不动。
    #[test]
    fn emir_fixture_accepts_and_learning_view_marks_seen_material() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/emir/fibonacci-two-books");
        let objects: Value =
            serde_json::from_slice(&std::fs::read(dir.join("objects.json")).unwrap()).unwrap();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("ws");
        let mut pool = ArtifactPool::create(&root).unwrap();
        let mut artifact = std::collections::BTreeMap::new();
        for (key, entry) in objects["artifacts"].as_object().unwrap() {
            let bytes = std::fs::read(dir.join(entry["file"].as_str().unwrap())).unwrap();
            let metadata = ArtifactMetadata::new(
                None,
                MediaType::parse("text/markdown").unwrap(),
                std::path::Path::new(entry["file"].as_str().unwrap())
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(str::to_owned),
                None,
                RightsRecord::new(RightsStatus::NotAssessed, vec![], None).unwrap(),
            );
            let id = pool
                .import_bytes(&bytes, metadata, ActorRef::parse("test").unwrap())
                .unwrap()
                .stable_id()
                .to_string();
            assert_eq!(id, entry["artifact_id"]);
            artifact.insert(key.clone(), id);
        }
        drop(pool);
        let fx = Fx {
            _dir: temp,
            root,
            md: artifact["jia"].clone(),
        };

        let mut ids = std::collections::BTreeMap::new();
        let mut selections = Vec::new();
        for change_set in objects["change_sets"].as_array().unwrap() {
            let mut body = json!({
                "request_id": change_set["request_id"],
                "rationale": change_set["rationale"],
                "target_object": change_set["target_object"],
                "proposed_objects": change_set["proposed_objects"],
                "proposed_relations": change_set["proposed_relations"],
            });
            remap_ids(&mut body, &ids);
            let result = propose(&fx, body);
            assert_eq!(result["status"], "staged", "{result}");
            for (local, fixture_id) in change_set["staged_ids"].as_object().unwrap() {
                ids.insert(
                    fixture_id.as_str().unwrap().to_owned(),
                    staged_id(&result, local),
                );
            }
            selections.push(sel(&result));
        }
        // 在接受前核对队列视图：跨提案引用的来源单元、理论、共享对象与账都能拿到中文标题。
        let pending_queue = list_queue(&fx.root, INV, Default::default()).unwrap();
        let cassini_view = pending_queue
            .items
            .iter()
            .find(|item| item.proposal["target_object"] == "e.cassini")
            .expect("cassini pending view");
        let jia_thm_id = ids[objects["change_sets"][0]["staged_ids"]["jia.u.thm"]
            .as_str()
            .unwrap()]
        .as_str();
        let theory_id = ids[objects["change_sets"][2]["staged_ids"]["e.theory"]
            .as_str()
            .unwrap()]
        .as_str();
        assert_eq!(
            cassini_view
                .target_titles
                .get(jia_thm_id)
                .map(String::as_str),
            Some("定理 3.2.3 Cassini 恒等式")
        );
        assert_eq!(
            cassini_view
                .target_titles
                .get(theory_id)
                .map(String::as_str),
            Some("理论：线性递推数列")
        );
        assert_eq!(
            cassini_view.target_object_title.as_deref(),
            Some("精确说法：Cassini 恒等式（对一切 n ≥ 1）")
        );
        assert!(cassini_view.base_objects.contains_key(jia_thm_id));
        assert!(cassini_view.base_objects.contains_key(theory_id));
        accept(&fx, selections).unwrap();
        assert_eq!(commit_count(&fx), 1);

        let actual = |local: &str| -> String {
            let fixture_id = objects["change_sets"]
                .as_array()
                .unwrap()
                .iter()
                .find_map(|cs| cs["staged_ids"][local].as_str())
                .unwrap();
            ids[fixture_id].clone()
        };
        // 接受只写入地图：Agent 写的状态与可信度原样保留。
        let yi_def = semantic_payload(&fx, &actual("a.yi.def"));
        assert_eq!(yi_def["lifecycle"], "active");
        assert_eq!(yi_def["payload"]["relation"], "overlaps_with");
        assert_eq!(yi_def["payload"]["trust"]["curation"], "raw");
        assert_eq!(yi_def["payload"]["trust"]["proof"], "none");
        let debt = semantic_payload(&fx, &actual("d.yi.f_eq_F"));
        assert_eq!(debt["payload"]["status"], "open");
        let cassini = semantic_payload(&fx, &actual("e.cassini"));
        assert_eq!(
            cassini["payload"]["mathlib_baseline"]["status"],
            "unchecked"
        );

        let snapshot = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        let view = mathscape_orchestrator::semantic_view::learning_view(&snapshot);
        let material = |key: &str| {
            view.materials
                .iter()
                .find(|m| m.artifact_id == artifact[key])
                .unwrap_or_else(|| panic!("{key} missing: {view:?}"))
        };
        let yi = material("yi");
        let label_of = |entity: &str| -> Vec<&str> {
            let id = actual(entity);
            yi.units
                .iter()
                .filter(|u| u.entity_id == id)
                .map(|u| u.label.as_str())
                .collect()
        };
        // 灯塔的 Cassini 在星港里也对齐到同一个共享对象 → 见过；剪拼题只有灯塔有 → 新的。
        assert_eq!(label_of("e.cassini"), ["别的材料里见过"], "{yi:?}");
        assert_eq!(label_of("e.puzzle"), ["新的"], "{yi:?}");
        let cassini_unit = yi
            .units
            .iter()
            .find(|u| u.entity_id == actual("e.cassini"))
            .unwrap();
        assert_eq!(cassini_unit.seen_in, vec![artifact["jia"].clone()]);
        assert!(!cassini_unit.only_differs_by.is_empty(), "{cassini_unit:?}");
        assert!(
            yi.new_conventions.iter().any(|c| c.text.contains('1')),
            "{yi:?}"
        );
        assert!(!yi.open_debts.is_empty());
        assert!(material("jia").units.iter().all(|u| !u.label.is_empty()));

        // 只读教程投影：由同一条真实路径（暂存 → 接受 → 地图投影）生成。
        // MATHSCAPE_UPDATE_TUTORIAL_PROJECTION=1 时重写文件，否则逐字比对。
        let graph = serde_json::to_value(
            crate::DesktopService::open(&fx.root)
                .unwrap()
                .snapshot()
                .unwrap()
                .landscape_graph,
        )
        .unwrap();
        let mut refs = serde_json::Map::new();
        let mut payloads = serde_json::Map::new();
        for change_set in objects["change_sets"].as_array().unwrap() {
            for (local, fixture_id) in change_set["staged_ids"].as_object().unwrap() {
                let id = ids[fixture_id.as_str().unwrap()].clone();
                let object = semantic_payload(&fx, &id);
                let proposed = change_set["proposed_objects"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|o| o["local_ref"] == local.as_str())
                    .cloned()
                    .unwrap_or(Value::Null);
                let mut entry =
                    json!({ "id": id, "kind": proposed["kind"], "payload": object["payload"] });
                // 原文片段在地图里只存字节范围；教程卡片要显示原文，附上提案里的 quote。
                if let Some(quote) = proposed["payload"]["quote"].as_str() {
                    entry["quote"] = json!(quote);
                }
                payloads.insert(local.clone(), entry);
                refs.insert(local.clone(), json!(id));
            }
        }
        let projection = json!({
            "schema": "mathscape.tutorial-projection.v1",
            "label": "两本数学书（教程夹具）",
            "note": "只读教程投影：由 objects.json 经真实的暂存、接受与地图投影生成（apps/mathscape-desktop 测试 emir_fixture_accepts_and_learning_view_marks_seen_material）。教程只读这个文件，不调用 propose_changes，不写任何工作区。",
            "fixture_version": objects["fixture_version"],
            "artifacts": artifact,
            "refs": refs,
            "objects": payloads,
            "graph": graph,
            "learning": serde_json::to_value(&view).unwrap(),
            // 修订记录（v1 → v2）：教程第 8 镜讲“反馈给 agent → 提交 v2”。
            "revisions": objects["revision_history"],
        });
        let text = serde_json::to_string_pretty(&projection).unwrap() + "\n";
        let path = dir.join("tutorial-projection.json");
        if std::env::var_os("MATHSCAPE_UPDATE_TUTORIAL_PROJECTION").is_some() {
            std::fs::write(&path, &text).unwrap();
        } else {
            let current = std::fs::read_to_string(&path).unwrap_or_default();
            assert!(
                current == text,
                "tutorial-projection.json 过期：用 MATHSCAPE_UPDATE_TUTORIAL_PROJECTION=1 重跑本测试"
            );
        }
    }

    /// 夹具 fixtures/emir/generating-functions-two-books（契约 S14）：6 个 change set
    /// 暂存、队列解析、一次接受、地图投影（RepresentationCore + binds_representation）、
    /// 学习视图挂账（挂在 RepresentationBinding 上的解析收敛半径账）、对象级审阅与退役级联。
    #[test]
    fn stage2_generating_functions_fixture_accepts_projects_and_guards_retire() {
        use mathscape_domain::{
            AlignmentReviewStatus, DisplayLang, ImpactPlanStatus, UserChangeOperation,
            UserChangeRequest,
        };

        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/emir/generating-functions-two-books");
        let objects: Value =
            serde_json::from_slice(&std::fs::read(dir.join("objects.json")).unwrap()).unwrap();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("ws");
        let mut pool = ArtifactPool::create(&root).unwrap();
        let mut artifact = std::collections::BTreeMap::new();
        for (key, entry) in objects["artifacts"].as_object().unwrap() {
            let bytes = std::fs::read(dir.join(entry["file"].as_str().unwrap())).unwrap();
            let metadata = ArtifactMetadata::new(
                None,
                MediaType::parse("text/markdown").unwrap(),
                std::path::Path::new(entry["file"].as_str().unwrap())
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(str::to_owned),
                None,
                RightsRecord::new(RightsStatus::NotAssessed, vec![], None).unwrap(),
            );
            let id = pool
                .import_bytes(&bytes, metadata, ActorRef::parse("test").unwrap())
                .unwrap()
                .stable_id()
                .to_string();
            assert_eq!(id, entry["artifact_id"]);
            artifact.insert(key.clone(), id);
        }
        drop(pool);
        let fx = Fx {
            _dir: temp,
            root,
            md: artifact["jia"].clone(),
        };

        let mut ids = std::collections::BTreeMap::new();
        let mut selections = Vec::new();
        for change_set in objects["change_sets"].as_array().unwrap() {
            let mut body = json!({
                "request_id": change_set["request_id"],
                "rationale": change_set["rationale"],
                "target_object": change_set["target_object"],
                "proposed_objects": change_set["proposed_objects"],
                "proposed_relations": change_set["proposed_relations"],
            });
            remap_ids(&mut body, &ids);
            let result = propose(&fx, body);
            assert_eq!(result["status"], "staged", "{result}");
            for (local, fixture_id) in change_set["staged_ids"].as_object().unwrap() {
                ids.insert(
                    fixture_id.as_str().unwrap().to_owned(),
                    staged_id(&result, local),
                );
            }
            selections.push(sel(&result));
        }

        let actual = |local: &str| -> String {
            let fixture_id = objects["change_sets"]
                .as_array()
                .unwrap()
                .iter()
                .find_map(|cs| cs["staged_ids"][local].as_str())
                .unwrap();
            ids[fixture_id].clone()
        };

        // 1. 在接受前核对队列视图：RepresentationCore 目标标题与跨提案 DialectScope base_objects 完整解析。
        let pending_queue = list_queue(&fx.root, INV, Default::default()).unwrap();
        let rep_fps_view = pending_queue
            .items
            .iter()
            .find(|item| item.proposal["target_object"] == "r.fps")
            .expect("rep-fps pending view");
        assert_eq!(
            rep_fps_view.target_object_title.as_deref(),
            Some("形式幂级数表示核 R[[X]]")
        );
        let ds_yi_id = actual("ds.yi");
        let theory_id = actual("e.theory");
        assert_eq!(
            rep_fps_view
                .target_titles
                .get(&ds_yi_id)
                .map(String::as_str),
            Some("《灯塔》§1.3 的收敛生成函数约定")
        );
        assert!(rep_fps_view.base_objects.contains_key(&ds_yi_id));
        assert!(rep_fps_view.base_objects.contains_key(&theory_id));

        // 2. 一次性接受全部 6 个提案。
        accept(&fx, selections).unwrap();
        assert_eq!(commit_count(&fx), 1);

        // 3. 地图投影包含 RepresentationCore 节点、binds_representation 绑定关系与 represents 关联。
        let desktop_snapshot = crate::DesktopService::open(&fx.root)
            .unwrap()
            .snapshot()
            .unwrap();
        let graph = serde_json::to_value(&desktop_snapshot.landscape_graph).unwrap();
        let nodes = graph["nodes"].as_array().unwrap();
        let rep_core_nodes: Vec<&Value> = nodes
            .iter()
            .filter(|n| n["element_kind"] == "entity" && n["domain_kind"] == "RepresentationCore")
            .collect();
        assert_eq!(rep_core_nodes.len(), 2, "{rep_core_nodes:?}");
        let binding_rels: Vec<&Value> = nodes
            .iter()
            .filter(|n| {
                n["element_kind"] == "relation"
                    && n["domain_kind"] == "RepresentationBinding"
                    && n["relation_kind"] == "binds_representation"
            })
            .collect();
        assert_eq!(binding_rels.len(), 4, "{binding_rels:?}");
        assert!(
            nodes.iter().any(|n| n["element_kind"] == "relation"
                && n["domain_kind"] == "RepresentationCore"
                && n["relation_kind"] == "of_concept"
                && n["label"] == "编码对象"),
            "missing represented_object of_concept relation in landscape_graph"
        );

        // 4. 学习视图：挂在 rb.yi.fps 上的解析收敛半径账归属到《灯塔》的 open_debts。
        let store = open_store(&fx.root).unwrap();
        let map_snap = store.map_edit_snapshot().unwrap();
        let view = mathscape_orchestrator::semantic_view::learning_view(&map_snap);
        let yi = view
            .materials
            .iter()
            .find(|m| m.artifact_id == artifact["yi"])
            .expect("yi in learning view");
        let debt_id = actual("d.yi.analytic_radius");
        assert!(
            yi.open_debts.iter().any(|d| d.debt_id == debt_id),
            "expected RepresentationBinding debt in yi.open_debts: {:?}",
            yi.open_debts
        );

        // 4b. 只读教程第 2 集投影：由同一条真实暂存 → 接受 → 地图投影与学习视图生成。
        let mut tut_refs = serde_json::Map::new();
        let mut tut_payloads = serde_json::Map::new();
        for change_set in objects["change_sets"].as_array().unwrap() {
            for (local, fixture_id) in change_set["staged_ids"].as_object().unwrap() {
                let id = ids[fixture_id.as_str().unwrap()].clone();
                let object = semantic_payload(&fx, &id);
                let proposed = change_set["proposed_objects"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|o| o["local_ref"] == local.as_str())
                    .cloned()
                    .unwrap_or(Value::Null);
                let mut entry =
                    json!({ "id": id, "kind": proposed["kind"], "payload": object["payload"] });
                if let Some(quote) = proposed["payload"]["quote"].as_str() {
                    entry["quote"] = json!(quote);
                }
                tut_payloads.insert(local.clone(), entry);
                tut_refs.insert(local.clone(), json!(id));
            }
        }
        let tut_projection = json!({
            "schema": "mathscape.tutorial-projection.v1",
            "label": "两本母函数教材（阶段二教程夹具）",
            "note": "只读教程投影：由 generating-functions-two-books/objects.json 经真实的暂存、接受与地图投影生成（apps/mathscape-desktop 测试 stage2_generating_functions_fixture_accepts_projects_and_guards_retire）。教程只读这个文件，不写任何工作区。",
            "fixture_version": objects["fixture_version"],
            "artifacts": artifact,
            "refs": tut_refs,
            "objects": tut_payloads,
            "graph": graph,
            "learning": serde_json::to_value(&view).unwrap(),
            "revisions": objects["revision_history"],
        });
        let tut_text = serde_json::to_string_pretty(&tut_projection).unwrap() + "\n";
        let tut_path = dir.join("tutorial-projection.json");
        if std::env::var_os("MATHSCAPE_UPDATE_TUTORIAL_PROJECTION").is_some() {
            std::fs::write(&tut_path, &tut_text).unwrap();
        } else {
            let current = std::fs::read_to_string(&tut_path).unwrap_or_default();
            assert!(
                current == tut_text,
                "generating-functions-two-books/tutorial-projection.json 过期：用 MATHSCAPE_UPDATE_TUTORIAL_PROJECTION=1 重跑本测试"
            );
        }

        // 5. Inspector 语义详情与用户专用 SetRepresentationBindingReview 审阅命令。
        let r_fps_id = actual("r.fps");
        let rb_yi_fps_id = actual("rb.yi.fps");
        let r_fps_detail = mathscape_orchestrator::semantic_view::semantic_object_detail(
            &map_snap,
            &r_fps_id,
            DisplayLang::Zh,
        )
        .expect("r.fps detail");
        assert_eq!(r_fps_detail.kind, "RepresentationCore");
        assert_eq!(
            r_fps_detail.payload["mathlib_baseline"]["decl"],
            "PowerSeries"
        );

        let rb_detail = mathscape_orchestrator::semantic_view::semantic_object_detail(
            &map_snap,
            &rb_yi_fps_id,
            DisplayLang::Zh,
        )
        .expect("rb.yi.fps detail");
        assert_eq!(rb_detail.kind, "RepresentationBinding");
        assert_eq!(rb_detail.debts.len(), 1);
        assert_eq!(rb_detail.debts[0]["object_id"], debt_id);

        let rb_rev = map_snap
            .objects
            .iter()
            .find(|o| o.object_id == rb_yi_fps_id)
            .unwrap()
            .revision
            .clone();
        drop(store);
        let service = crate::DesktopService::open(&fx.root).unwrap();
        let user_req = UserChangeRequest {
            request_id: "mathscape:edit-req/review-rb-yi-fps".into(),
            base_commit: map_snap.base_commit.clone(),
            reason: "用户确认灯塔母函数表示绑定".into(),
            operations: vec![UserChangeOperation::SetRepresentationBindingReview {
                object_id: rb_yi_fps_id.clone(),
                expected_revision: rb_rev,
                status: AlignmentReviewStatus::Accepted,
                note: Some("确认首项补零与剥离收敛域处理".into()),
            }],
        };
        let impact = crate::map_edit::plan(&service, user_req.clone()).unwrap();
        assert_eq!(
            impact.status,
            ImpactPlanStatus::Ready,
            "{:?}",
            impact.diagnostics
        );
        crate::map_edit::commit(&service, user_req, impact.plan_fingerprint).unwrap();
        let reviewed_rb = semantic_payload(&fx, &rb_yi_fps_id);
        assert_eq!(reviewed_rb["payload"]["status"], "accepted");
        assert_eq!(reviewed_rb["payload"]["trust"]["alignment"], "accepted");
        assert_eq!(
            reviewed_rb["payload"]["reviewed"]["note"],
            "确认首项补零与剥离收敛域处理"
        );

        // 6. 退役守卫与账目级联：当 rb.jia.fps / rb.yi.fps 仍活跃时，退役 r.fps 被阻塞；
        //    退役 rb.yi.fps 可正常暂存并在队列中列出级联作废的 d.yi.analytic_radius。
        let latest_snap = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        let r_fps_rev = latest_snap
            .objects
            .iter()
            .find(|o| o.object_id == r_fps_id)
            .unwrap()
            .revision
            .clone();
        let blocked_retire = propose(
            &fx,
            json!({
                "request_id": "retire-r-fps-while-bound",
                "rationale": "测试被活跃绑定引用的表示核不可直接退役",
                "target_object": r_fps_id,
                "proposed_objects": [{
                    "local_ref": "retire.r.fps",
                    "kind": "representation_core",
                    "op": "retire",
                    "target_id": r_fps_id,
                    "expected_revision": r_fps_rev,
                }],
            }),
        );
        assert_eq!(blocked_retire["status"], "blocked", "{blocked_retire}");
        assert!(
            blocked_retire["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .all(|d| d["code"] != "missing_revision_guard"),
            "{blocked_retire}"
        );

        let reviewed_rb_rev = latest_snap
            .objects
            .iter()
            .find(|o| o.object_id == rb_yi_fps_id)
            .unwrap()
            .revision
            .clone();
        // 单独退役 rb.yi.fps 时，因 a.yi.geom_inf 的 required_assumptions 引用了挂在 rb.yi.fps 上的账，
        // 引擎跨对象识别传递依赖并阻塞。
        let blocked_retire_rb_alone = propose(
            &fx,
            json!({
                "request_id": "retire-rb-yi-fps-alone",
                "rationale": "测试挂账被其他对齐线引用时不可孤立退役表示绑定",
                "target_object": rb_yi_fps_id,
                "proposed_objects": [{
                    "local_ref": "retire.rb.yi.fps",
                    "kind": "representation_binding",
                    "op": "retire",
                    "target_id": rb_yi_fps_id,
                    "expected_revision": reviewed_rb_rev,
                }],
            }),
        );
        assert_eq!(
            blocked_retire_rb_alone["status"], "blocked",
            "{blocked_retire_rb_alone}"
        );

        // 一并退役依赖该账的 a.yi.rem 与 rb.yi.fps，即可正常暂存并级联作废 d.yi.analytic_radius。
        let a_yi_rem_id = actual("a.yi.rem");
        let a_yi_rem_rev = latest_snap
            .objects
            .iter()
            .find(|o| o.object_id == a_yi_rem_id)
            .unwrap()
            .revision
            .clone();
        let staged_retire_rb = propose(
            &fx,
            json!({
                "request_id": "retire-rb-yi-fps",
                "rationale": "退役灯塔无穷几何和对齐线及 FPS 表示绑定，验证挂账级联作废",
                "target_object": rb_yi_fps_id,
                "proposed_objects": [
                    {
                        "local_ref": "retire.a.yi.rem",
                        "kind": "alignment",
                        "op": "retire",
                        "target_id": a_yi_rem_id,
                        "expected_revision": a_yi_rem_rev,
                    },
                    {
                        "local_ref": "retire.rb.yi.fps",
                        "kind": "representation_binding",
                        "op": "retire",
                        "target_id": rb_yi_fps_id,
                        "expected_revision": reviewed_rb_rev,
                    },
                ],
            }),
        );
        assert_eq!(staged_retire_rb["status"], "staged", "{staged_retire_rb}");
        let retire_queue = list_queue(&fx.root, INV, Default::default()).unwrap();
        let retire_item = retire_queue
            .items
            .iter()
            .find(|item| item.proposal["request_id"] == "retire-rb-yi-fps")
            .expect("retire-rb-yi-fps item");
        assert_eq!(
            retire_item.retire_cascades.get(&rb_yi_fps_id),
            Some(&vec![debt_id.clone()])
        );
        accept(&fx, vec![sel(&staged_retire_rb)]).unwrap();
        let cascaded_debt = semantic_payload(&fx, &debt_id);
        assert_eq!(cascaded_debt["payload"]["status"], "obsolete");
    }

    /// Slice 2 of the inquiry proposal: the review queue tells which question a
    /// change set serves; an exploration can be attached to a question later.
    #[test]
    fn queue_and_board_show_served_inquiries_and_exploration_records() {
        use mathscape_store_sqlite::{InquiryMode, NewInquiry};

        let fx = fixture();
        let inquiry = crate::inquiries::create(
            &fx.root,
            &NewInquiry {
                text: "定理 A 和定理 B 有什么关系？".into(),
                refined_text: None,
                mode: InquiryMode::Mastery,
                parent_id: None,
                anchors: vec![],
            },
        )
        .unwrap();
        let served = propose(
            &fx,
            json!({
                "request_id": "served", "rationale": "【来源锚定】登记定理 A",
                "serves": [inquiry.inquiry_id],
                "proposed_objects": [
                    span(&fx, "s", "第一段内容。", "inline"),
                    unit("u", "定理 A", Value::Null, json!(["$new:s"]))
                ]
            }),
        );
        let explored = unit_proposal(&fx, "explored", "定理 B", "第二段内容。", Value::Null);
        let explored_id = explored["change_set_id"].as_str().unwrap().to_owned();

        let queue = list_queue(&fx.root, INV, Default::default()).unwrap();
        let by_id = |id: &Value| {
            queue
                .items
                .iter()
                .find(|item| item.change_set_id == id.as_str().unwrap())
                .unwrap()
                .serves
                .clone()
        };
        let serves = by_id(&served["change_set_id"]);
        assert!(!serves.exploration);
        assert_eq!(serves.inquiries.len(), 1);
        assert_eq!(
            serves.inquiries[0].text.as_deref(),
            Some("定理 A 和定理 B 有什么关系？")
        );
        assert_eq!(serves.inquiries[0].origin, "proposal");
        assert!(by_id(&explored["change_set_id"]).exploration);

        let board = crate::inquiries::board(&fx.root).unwrap();
        assert_eq!(board.inquiries[0].serving.len(), 1);
        assert_eq!(board.explorations.len(), 1);
        assert_eq!(board.explorations[0].change_set.change_set_id, explored_id);
        assert_eq!(board.explorations[0].change_set.title, "登记 定理 B");
        assert_eq!(
            board.explorations[0].change_set.state.as_deref(),
            Some("staged")
        );

        crate::inquiries::attach(&fx.root, &explored_id, &inquiry.inquiry_id).unwrap();
        let board = crate::inquiries::board(&fx.root).unwrap();
        assert!(board.explorations.is_empty());
        assert_eq!(board.inquiries[0].serving.len(), 2);
        let queue = list_queue(&fx.root, INV, Default::default()).unwrap();
        let attached = queue
            .items
            .iter()
            .find(|item| item.change_set_id == explored_id)
            .unwrap();
        assert!(attached.serves.exploration);
        assert_eq!(attached.serves.inquiries[0].origin, "user");
        assert!(crate::inquiries::detach(&fx.root, &explored_id, &inquiry.inquiry_id).unwrap());
        assert_eq!(
            crate::inquiries::board(&fx.root)
                .unwrap()
                .explorations
                .len(),
            1
        );
    }

    /// R3 (docs/proposals/expansion-flow-v0.2.md §9): after a partial accept
    /// the question lens keeps the accepted item, only accepted objects can be
    /// covered, and a receipt pins the revision it covered.
    #[test]
    fn r3_partial_accept_keeps_accepted_items_in_the_lens_and_receipts_cover_them() {
        use mathscape_store_sqlite::{
            InquiryMode, NewInquiry, NewReceipt, ReceiptForm, ReceiptSource,
        };

        let fx = fixture();
        let inquiry = crate::inquiries::create(
            &fx.root,
            &NewInquiry {
                text: "定理 A 和它的注记分别说了什么？".into(),
                refined_text: None,
                mode: InquiryMode::Mastery,
                parent_id: None,
                anchors: vec![],
            },
        )
        .unwrap();
        let a = propose(
            &fx,
            json!({
                "request_id": "r3-a",
                "rationale": "登记定理 A 及其注记",
                "target_object": "$new:u1",
                "serves": [inquiry.inquiry_id],
                "proposed_objects": [
                    span(&fx, "s1", "第一段内容。", "inline"),
                    span(&fx, "s2", "第二段内容。", "inline"),
                    unit("u1", "定理 A", Value::Null, json!(["$new:s1"])),
                    unit("u2", "定理 A 的注记", json!("$new:u1"), json!(["$new:s2"]))
                ]
            }),
        );
        assert_eq!(a["status"], "staged", "{a}");
        let u1 = a["staged_ids"]["u1"].as_str().unwrap().to_owned();
        let u2 = a["staged_ids"]["u2"].as_str().unwrap().to_owned();
        let plan = plan_items(&fx.root, INV, sel(&a), vec!["u1".into()]).unwrap();
        assert!(plan.will_split);
        accept_items(
            &fx.root,
            INV,
            sel(&a),
            vec!["u1".into()],
            plan.base_commit,
            plan.plan_fingerprint,
        )
        .unwrap();

        let board = crate::inquiries::board(&fx.root).unwrap();
        let view = &board.inquiries[0];
        assert_eq!(view.serving.len(), 1);
        let serving = &view.serving[0];
        assert!(
            serving.objects.contains(&u1),
            "accepted A left the lens: {serving:?}"
        );
        assert!(
            serving.objects.contains(&u2),
            "staged B left the lens: {serving:?}"
        );
        assert!(serving.accepted_objects.contains(&u1), "{serving:?}");
        assert!(!serving.accepted_objects.contains(&u2), "{serving:?}");
        let brief = view
            .objects
            .iter()
            .find(|object| object.object_id == u1)
            .expect("accepted A has a brief");
        assert_eq!(brief.label, "定理 A");
        assert!(!brief.retired);
        assert!(!view.objects.iter().any(|object| object.object_id == u2));

        let receipt = |covered: Vec<String>| NewReceipt {
            inquiry_id: inquiry.inquiry_id.clone(),
            form: ReceiptForm::ExplainBack,
            body: "定理 A 说的是……".into(),
            source: ReceiptSource::Typed,
            covers: vec![],
            covered_objects: covered,
            referenced_shelf_paths: vec![],
            self_assessment: None,
        };
        assert!(crate::inquiries::create_receipt(&fx.root, &receipt(vec![u2.clone()])).is_err());
        let saved = crate::inquiries::create_receipt(&fx.root, &receipt(vec![u1.clone()])).unwrap();
        assert_eq!(saved.covered_objects.len(), 1);
        assert_eq!(saved.covered_objects[0].object_id, u1);
        assert_eq!(saved.covered_objects[0].revision_id, brief.current_revision);
    }

    /// Slice 4 (D16 & D19): item-level partial accept writes only selected items,
    /// splits remaining items into `v + 1` (`proposed_by = "system:split"`) with
    /// `$new:` refs rewritten to accepted IDs, preserves inquiry links, and
    /// re-targets downstream staged proposals without blocking them (R5 exception).
    #[test]
    fn slice4_partial_accept_splits_remainder_rewrites_refs_and_preserves_downstream_r5() {
        use mathscape_store_sqlite::{InquiryMode, NewInquiry};

        let fx = fixture();
        let inquiry = crate::inquiries::create(
            &fx.root,
            &NewInquiry {
                text: "定理 A 对应的核心概念是什么？".into(),
                refined_text: None,
                mode: InquiryMode::Mastery,
                parent_id: None,
                anchors: vec![],
            },
        )
        .unwrap();
        let a = propose(
            &fx,
            json!({
                "request_id": "slice4-a",
                "rationale": "登记定理 A、定理 B 及语义概念与对齐",
                "target_object": "$new:u1",
                "serves": [inquiry.inquiry_id],
                "proposed_objects": [
                    span(&fx, "s1", "第一段内容。", "inline"),
                    span(&fx, "s2", "第二段内容。", "inline"),
                    unit("u1", "定理 A", Value::Null, json!(["$new:s1"])),
                    unit("u2", "定理 A 的注记", json!("$new:u1"), json!(["$new:s2"])),
                    {
                        "local_ref": "th1",
                        "kind": "semantic_entity",
                        "op": "create",
                        "payload": {
                            "semantic_kind": "theory",
                            "preferred_labels": [{ "lang": "zh", "label": "基础代数" }, { "lang": "en", "label": "Basic Algebra" }],
                            "aliases": ["Algebra"],
                            "plain_label": "基础代数",
                            "description": "测试理论货架"
                        }
                    },
                    {
                        "local_ref": "e1",
                        "kind": "semantic_entity",
                        "op": "create",
                        "payload": {
                            "semantic_kind": "concept",
                            "home_theory": "$new:th1",
                            "preferred_labels": [{ "lang": "zh", "label": "核心概念 A" }, { "lang": "en", "label": "Core Concept A" }],
                            "aliases": ["Concept A"],
                            "plain_label": "核心概念 A",
                            "description": "对应定理 A 的核心概念"
                        }
                    },
                    {
                        "local_ref": "a1",
                        "kind": "alignment",
                        "op": "create",
                        "payload": {
                            "source": "$new:u1",
                            "target": "$new:e1",
                            "relation": "expresses",
                            "source_context": { "kind": "uncontextualized", "binding": "uncontextualized", "reason": "单段测试" },
                            "evidence_spans": ["$new:s1"],
                            "status": "partially_aligned"
                        }
                    }
                ]
            }),
        );
        assert_eq!(a["status"], "staged", "{a}");
        let a_cs = a["change_set_id"].as_str().unwrap().to_owned();
        let u1_id = a["staged_ids"]["u1"].as_str().unwrap().to_owned();
        let th1_id = a["staged_ids"]["th1"].as_str().unwrap().to_owned();
        let e1_id = a["staged_ids"]["e1"].as_str().unwrap().to_owned();

        // Downstream proposal B references BOTH `u1` (will be accepted in v1) and `e1` (will split to v2).
        let b = propose(
            &fx,
            json!({
                "request_id": "slice4-b",
                "rationale": "依赖 A 的后续关系与概念",
                "proposed_objects": [
                    span(&fx, "sb", "第二段内容。", "inline"),
                    unit("ub", "定理 B", Value::Null, json!(["$new:sb"])),
                    {
                        "local_ref": "eb",
                        "kind": "semantic_entity",
                        "op": "create",
                        "payload": {
                            "semantic_kind": "concept",
                            "home_theory": th1_id,
                            "preferred_labels": [{ "lang": "zh", "label": "衍生概念 B" }, { "lang": "en", "label": "Derived Concept B" }],
                            "aliases": ["Concept B"],
                            "plain_label": "衍生概念 B",
                            "description": "建立在核心概念 A 之上的衍生概念"
                        }
                    },
                    {
                        "local_ref": "ab",
                        "kind": "alignment",
                        "op": "create",
                        "payload": {
                            "source": "$new:ub",
                            "target": e1_id,
                            "relation": "expresses",
                            "source_context": { "kind": "uncontextualized", "binding": "uncontextualized", "reason": "单段测试" },
                            "evidence_spans": ["$new:sb"],
                            "status": "partially_aligned"
                        }
                    }
                ],
                "proposed_relations": [
                    {
                        "local_ref": "rb",
                        "kind": "source_relation",
                        "op": "create",
                        "relation": "cites",
                        "source": "$new:ub",
                        "target": u1_id,
                        "evidence_spans": ["$new:sb"]
                    }
                ]
            }),
        );
        assert_eq!(b["status"], "staged", "{b}");
        let b_cs = b["change_set_id"].as_str().unwrap().to_owned();

        // Check D19 review atoms from queue: u1 & u2 default-selected; e1 & a1 unchecked.
        let queue = list_queue(&fx.root, INV, Default::default()).unwrap();
        let a_view = queue
            .items
            .iter()
            .find(|item| item.change_set_id == a_cs)
            .unwrap();
        let atom_map: BTreeMap<&str, _> = a_view
            .atoms
            .iter()
            .map(|atom| (atom.local_ref.as_str(), atom))
            .collect();
        assert_eq!(atom_map.len(), 5); // s1, s2 are attached spans, not standalone atoms
        assert!(atom_map["u1"].default_selected);
        assert!(atom_map["u2"].default_selected);
        assert!(!atom_map["th1"].default_selected);
        assert!(!atom_map["e1"].default_selected);
        assert!(!atom_map["a1"].default_selected);

        // Partial accept: accept only `u1` (leaves u2, th1, e1, a1 in v2).
        let a_sel = sel(&a);
        let plan = plan_items(&fx.root, INV, a_sel.clone(), vec!["u1".into()]).unwrap();
        assert_eq!(plan.selected_refs, vec!["u1"]);
        assert_eq!(plan.remaining_refs, vec!["u2", "th1", "e1", "a1"]);
        assert!(plan.will_split);
        assert!(plan.missing_upstream.is_empty());
        assert_eq!(
            plan.impact.status,
            mathscape_domain::ImpactPlanStatus::Ready
        );

        let receipt = accept_items(
            &fx.root,
            INV,
            a_sel,
            vec!["u1".into()],
            plan.base_commit,
            plan.plan_fingerprint,
        )
        .unwrap();
        assert_eq!(receipt.accepted_refs, vec!["u1"]);
        assert_eq!(receipt.split_version, Some(2));

        // Only u1 + s1 entered the accepted head; u2, e1, a1 are NOT in head yet.
        let head = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        assert!(head.objects.iter().any(|o| o.object_id == u1_id));
        assert!(!head.objects.iter().any(|o| o.object_id == e1_id));

        // Queue now shows A v2 (`proposed_by = "system:split"`) AND B v1 STILL `staged` (R5 exception)!
        let queue2 = list_queue(&fx.root, INV, Default::default()).unwrap();
        let a_v2 = queue2
            .items
            .iter()
            .find(|item| item.change_set_id == a_cs)
            .expect("A v2 must remain pending");
        assert_eq!(a_v2.version, 2);
        assert_eq!(a_v2.state, "staged");
        assert_eq!(a_v2.proposed_by, "system:split");
        assert_eq!(a_v2.history.len(), 1);
        assert_eq!(a_v2.history[0].version, 1);
        assert_eq!(a_v2.history[0].state, "accepted");
        // Inquiry link survived across split.
        assert_eq!(a_v2.serves.inquiries.len(), 1);
        // Remaining atoms have `$new:u1` rewritten to accepted `u1_id`.
        let u2_obj = a_v2.proposal["proposed_objects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["local_ref"] == "u2")
            .unwrap();
        assert_eq!(u2_obj["payload"]["parent"], u1_id);

        // Downstream B stayed `staged` and re-targeted `e1` onto A@2!
        let b_view = queue2
            .items
            .iter()
            .find(|item| item.change_set_id == b_cs)
            .expect("B must stay pending");
        assert_eq!(b_view.state, "staged");
        assert!(b_view.dependencies.iter().any(|dep| {
            dep.change_set_id == a_cs
                && dep.version == 2
                && dep.referenced_ids.contains(&e1_id)
                && dep.referenced_ids.contains(&th1_id)
        }));

        // MCP `list_change_sets` sees A@2 cleanly as active staged version.
        let (listed, is_err) = call_as(
            &fx,
            "r-check",
            Some(INV),
            "list_change_sets",
            json!({ "pending_only": true }),
        );
        assert!(!is_err, "{listed}");
        let listed_a = listed["change_sets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["change_set_id"] == a_cs)
            .unwrap();
        assert_eq!(listed_a["active"]["version"], 2);
        assert_eq!(listed_a["active"]["state"], "staged");

        // Now accept the remainder of A@2, and then accept B@1 — both commit cleanly!
        let a_v2_sel = ChangeSetSelection {
            change_set_id: a_v2.change_set_id.clone(),
            version: a_v2.version,
            proposal_fingerprint: a_v2.proposal_fingerprint.clone(),
        };
        let plan2 = plan_items(
            &fx.root,
            INV,
            a_v2_sel.clone(),
            vec!["u2".into(), "a1".into()],
        )
        .unwrap();
        assert_eq!(plan2.selected_refs, vec!["u2", "th1", "e1", "a1"]);
        assert!(!plan2.will_split);
        let receipt2 = accept_items(
            &fx.root,
            INV,
            a_v2_sel,
            vec!["u2".into(), "a1".into()],
            plan2.base_commit,
            plan2.plan_fingerprint,
        )
        .unwrap();
        assert_eq!(receipt2.split_version, None);

        // Downstream B@1 can now be accepted cleanly without any re-submission!
        accept(&fx, vec![sel(&b)]).unwrap();
        let final_head = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        assert!(final_head.objects.iter().any(|o| o.object_id == e1_id));
    }

    /// Slice 4 (D17): rejecting an item cascades transitive intra-version dependents,
    /// splits surviving items into `v + 1`, keeps external dependents of surviving items
    /// `staged`, and blocks or cascades external dependents of rejected items.
    #[test]
    fn slice4_partial_reject_cascades_intra_version_and_handles_external_dependents_d17() {
        let fx = fixture();
        let a = propose(
            &fx,
            json!({
                "request_id": "rej-a",
                "rationale": "三个单元",
                "proposed_objects": [
                    span(&fx, "s1", "第一段内容。", "inline"),
                    span(&fx, "s2", "第二段内容。", "inline"),
                    unit("u1", "定理 A", Value::Null, json!(["$new:s1"])),
                    unit("u2", "定理 A 推论", json!("$new:u1"), json!(["$new:s1"])),
                    unit("u3", "定理 B", Value::Null, json!(["$new:s2"]))
                ]
            }),
        );
        assert_eq!(a["status"], "staged", "{a}");
        let a_cs = a["change_set_id"].as_str().unwrap().to_owned();
        let u2_id = a["staged_ids"]["u2"].as_str().unwrap().to_owned();
        let u3_id = a["staged_ids"]["u3"].as_str().unwrap().to_owned();

        // B depends on surviving u3; C depends on u2 (which will be rejected via D17 cascade from u1).
        let b = unit_proposal(&fx, "rej-b", "B 依赖 u3", "第二段内容。", json!(u3_id));
        let c = unit_proposal(&fx, "rej-c", "C 依赖 u2", "第一段内容。", json!(u2_id));
        let b_cs = b["change_set_id"].as_str().unwrap().to_owned();
        let c_cs = c["change_set_id"].as_str().unwrap().to_owned();

        // Reject u1 (cascade_external = false): u1 + u2 rejected, u3 splits to A@2;
        // B stays `staged` re-targeted to A@2; C turns `blocked`.
        let out = reject_items(
            &fx.root,
            INV,
            sel(&a),
            vec!["u1".into()],
            Some("范围不准确".into()),
            false,
        )
        .unwrap();
        assert_eq!(out.rejected_refs, vec!["u1", "u2"]);
        assert_eq!(out.split_version, Some(2));
        assert!(out.discarded_dependents.is_empty());
        assert_eq!(out.blocked_dependents.len(), 1);
        assert_eq!(out.blocked_dependents[0].change_set_id, c_cs);

        let queue = list_queue(&fx.root, INV, Default::default()).unwrap();
        let a_v2 = queue
            .items
            .iter()
            .find(|item| item.change_set_id == a_cs)
            .unwrap();
        assert_eq!(a_v2.version, 2);
        assert_eq!(a_v2.state, "staged");
        assert_eq!(a_v2.atoms.len(), 1);
        assert_eq!(a_v2.atoms[0].local_ref, "u3");

        let b_view = queue
            .items
            .iter()
            .find(|item| item.change_set_id == b_cs)
            .unwrap();
        assert_eq!(b_view.state, "staged");
        assert_eq!(b_view.dependencies[0].version, 2);

        let c_view = queue
            .items
            .iter()
            .find(|item| item.change_set_id == c_cs)
            .unwrap();
        assert_eq!(c_view.state, "blocked");

        // Rejecting the last surviving item `u3` with cascade_external = true discards A@2 and cascades B.
        let a_v2_sel = ChangeSetSelection {
            change_set_id: a_v2.change_set_id.clone(),
            version: a_v2.version,
            proposal_fingerprint: a_v2.proposal_fingerprint.clone(),
        };
        let out2 = reject_items(&fx.root, INV, a_v2_sel, vec!["u3".into()], None, true).unwrap();
        assert_eq!(out2.split_version, None);
        assert_eq!(out2.discarded_dependents.len(), 1);
        assert_eq!(out2.discarded_dependents[0].change_set_id, b_cs);
    }

    /// Slice 4: accepting an independent item in a proposal that also depends on
    /// an unaccepted upstream proposal succeeds without touching the upstream;
    /// selecting an item that DOES need the upstream reports `missing_upstream`
    /// and refuses silent upstream acceptance.
    #[test]
    fn slice4_partial_accept_independent_subset_ignores_unreferenced_upstream() {
        let fx = fixture();
        let up = unit_proposal(&fx, "up", "上游定理 A", "第一段内容。", Value::Null);
        let up_cs = up["change_set_id"].as_str().unwrap().to_owned();
        let up_u = up["staged_ids"]["u"].as_str().unwrap().to_owned();

        let down = propose(
            &fx,
            json!({
                "request_id": "down",
                "rationale": "独立单元 + 依赖上游的关系",
                "proposed_objects": [
                    span(&fx, "sb", "第二段内容。", "inline"),
                    unit("u_indep", "独立定理 B", Value::Null, json!(["$new:sb"]))
                ],
                "proposed_relations": [
                    {
                        "local_ref": "r_dep",
                        "kind": "source_relation",
                        "op": "create",
                        "relation": "cites",
                        "source": "$new:u_indep",
                        "target": up_u,
                        "evidence_spans": ["$new:sb"]
                    }
                ]
            }),
        );
        assert_eq!(down["status"], "staged", "{down}");

        // Selecting `r_dep` pulls in `u_indep` AND reports `missing_upstream = [up@1]`.
        let blocked_plan = plan_items(&fx.root, INV, sel(&down), vec!["r_dep".into()]).unwrap();
        assert_eq!(blocked_plan.missing_upstream.len(), 1);
        assert_eq!(blocked_plan.missing_upstream[0].change_set_id, up_cs);
        let err = accept_items(
            &fx.root,
            INV,
            sel(&down),
            vec!["r_dep".into()],
            blocked_plan.base_commit,
            blocked_plan.plan_fingerprint,
        )
        .unwrap_err();
        assert!(err.contains("dependency_not_accepted"), "{err}");

        // Selecting ONLY `u_indep` needs no upstream -> succeeds immediately and splits `r_dep` into v2!
        let ok_plan = plan_items(&fx.root, INV, sel(&down), vec!["u_indep".into()]).unwrap();
        assert!(ok_plan.missing_upstream.is_empty());
        assert!(ok_plan.will_split);
        let receipt = accept_items(
            &fx.root,
            INV,
            sel(&down),
            vec!["u_indep".into()],
            ok_plan.base_commit,
            ok_plan.plan_fingerprint,
        )
        .unwrap();
        assert_eq!(receipt.split_version, Some(2));

        // Upstream `up@1` is still untouched (`staged`), and `down@2` still depends on `up@1`.
        let queue = list_queue(&fx.root, INV, Default::default()).unwrap();
        let up_view = queue
            .items
            .iter()
            .find(|i| i.change_set_id == up_cs)
            .unwrap();
        assert_eq!(up_view.state, "staged");
        let down_v2 = queue
            .items
            .iter()
            .find(|i| i.change_set_id == down["change_set_id"].as_str().unwrap())
            .unwrap();
        assert_eq!(down_v2.version, 2);
        assert_eq!(down_v2.dependencies.len(), 1);
        assert_eq!(down_v2.dependencies[0].change_set_id, up_cs);
    }

    #[test]
    fn e1_subclasses_accept_edit_retire_and_reopen() {
        let fx = fixture();
        let created = propose(
            &fx,
            json!({
                "request_id": "e1-accept-1",
                "rationale": "【概念/定理升格】验收 E1 接受、编辑、退役与重开读回",
                "target_object": "e.method",
                "proposed_objects": [
                    { "local_ref": "e.theory", "kind": "semantic_entity", "op": "create",
                      "payload": { "semantic_kind": "theory",
                                   "preferred_labels": [{ "lang": "zh", "label": "母函数" }, { "lang": "en", "label": "Generating functions" }] } },
                    { "local_ref": "e.decl", "kind": "semantic_entity", "op": "create",
                      "payload": { "semantic_kind": "declaration", "home_theory": "$new:e.theory",
                                   "preferred_labels": [{ "lang": "zh", "label": "等比递推闭式" }, { "lang": "en", "label": "Geometric closed form" }],
                                   "declaration": { "declaration_kind": "theorem", "statement": { "text": "$a_n = 2^n$" } } } },
                    { "local_ref": "e.obj", "kind": "semantic_entity", "op": "create",
                      "payload": { "semantic_kind": "mathematical_object", "home_theory": "$new:e.theory",
                                   "preferred_labels": [{ "lang": "zh", "label": "数列 2^n" }, { "lang": "en", "label": "Sequence 2^n" }],
                                   "mathematical_object": {
                                       "canonical_type": { "text": "$\\mathbb{N} \\to \\mathbb{Q}$" },
                                       "defining_declaration": "$new:e.decl"
                                   } } },
                    { "local_ref": "e.proof", "kind": "semantic_entity", "op": "create",
                      "payload": { "semantic_kind": "proof", "home_theory": "$new:e.theory",
                                   "preferred_labels": [{ "lang": "zh", "label": "母函数证法" }, { "lang": "en", "label": "OGF proof" }],
                                   "proof": {
                                       "target_declaration": "$new:e.decl",
                                       "proof_strategy_kind": "generating_function",
                                       "outline_steps": [{ "step_id": "s1", "summary": { "text": "定义 $A(x)$" } }]
                                   } } },
                    { "local_ref": "e.method", "kind": "semantic_entity", "op": "create",
                      "payload": { "semantic_kind": "method_pattern", "home_theory": "$new:e.theory",
                                   "preferred_labels": [{ "lang": "zh", "label": "母函数方法" }, { "lang": "en", "label": "OGF method" }],
                                   "method_pattern": {
                                       "applicability_guards": [{ "guard_id": "g1", "predicate": { "text": "常系数" } }],
                                       "input_contract": { "text": "递推与初值" },
                                       "output_contract": { "text": "闭式通项" },
                                       "instance_refs": ["$new:e.proof"]
                                   } } }
                ]
            }),
        );
        assert_eq!(created["status"], "staged", "{created}");
        accept(&fx, vec![sel(&created)]).unwrap();

        let decl_id = staged_id(&created, "e.decl");
        let obj_id = staged_id(&created, "e.obj");
        let proof_id = staged_id(&created, "e.proof");
        let method_id = staged_id(&created, "e.method");

        // Reopen fresh store: acceptance never raises trust, and derived fields persist.
        let snap = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        let proof_obj = snap
            .objects
            .iter()
            .find(|o| o.object_id == proof_id)
            .unwrap();
        assert_eq!(proof_obj.payload["payload"]["trust"]["proof"], "none");
        assert_eq!(
            proof_obj.payload["payload"]["structural_completeness"],
            "outline_only"
        );
        let method_obj = snap
            .objects
            .iter()
            .find(|o| o.object_id == method_id)
            .unwrap();
        assert_eq!(
            method_obj.payload["payload"]["promotion_status"],
            "candidate_single_instance"
        );
        let detail = mathscape_orchestrator::semantic_view::semantic_object_detail(
            &snap,
            &method_id,
            Default::default(),
        )
        .unwrap();
        assert_eq!(
            detail.titles.get(&proof_id).map(String::as_str),
            Some("母函数证法")
        );

        // Identity field edit (`proof` body) is blocked; whitelist edit (`outline_steps`, `trigger_cues`) succeeds.
        let bad_edit = propose(
            &fx,
            json!({
                "request_id": "e1-bad-edit",
                "rationale": "【纠错重连】尝试改写身份字段",
                "proposed_objects": [{
                    "local_ref": "ed", "kind": "semantic_entity", "op": "edit",
                    "target_id": proof_id, "expected_revision": proof_obj.revision,
                    "changes": { "proof": { "target_declaration": decl_id } }
                }]
            }),
        );
        assert_eq!(bad_edit["status"], "blocked", "{bad_edit}");
        assert!(
            bad_edit["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "identity_field_edit")
        );

        let good_edit = propose(
            &fx,
            json!({
                "request_id": "e1-good-edit",
                "rationale": "【概念/定理升格】白名单编辑",
                "proposed_objects": [
                    { "local_ref": "ep", "kind": "semantic_entity", "op": "edit",
                      "target_id": proof_id, "expected_revision": proof_obj.revision,
                      "changes": { "outline_steps": [
                          { "step_id": "s1", "summary": { "text": "定义 $A(x)$" } },
                          { "step_id": "s2", "summary": { "text": "求形式逆" } }
                      ] } },
                    { "local_ref": "em", "kind": "semantic_entity", "op": "edit",
                      "target_id": method_id, "expected_revision": method_obj.revision,
                      "changes": { "trigger_cues": [{ "text": "常系数递推移位" }] } }
                ]
            }),
        );
        assert_eq!(good_edit["status"], "staged", "{good_edit}");
        accept(&fx, vec![sel(&good_edit)]).unwrap();

        // Retiring `decl` alone is blocked while referenced by `obj` / `proof`; retiring all dependents together succeeds.
        let snap2 = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        let rev = |id: &str| {
            snap2
                .objects
                .iter()
                .find(|o| o.object_id == id)
                .unwrap()
                .revision
                .clone()
        };
        assert_eq!(
            snap2
                .objects
                .iter()
                .find(|o| o.object_id == proof_id)
                .unwrap()
                .payload["payload"]["proof"]["outline_steps"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let bad_retire = propose(
            &fx,
            json!({
                "request_id": "e1-bad-retire",
                "rationale": "【纠错重连】单独退役被依赖的声明",
                "proposed_objects": [{
                    "local_ref": "r", "kind": "semantic_entity", "op": "retire",
                    "target_id": decl_id, "expected_revision": rev(&decl_id)
                }]
            }),
        );
        assert_eq!(bad_retire["status"], "blocked", "{bad_retire}");
        assert!(
            bad_retire["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "inactive_or_invalid_reference")
        );

        let ok_retire = propose(
            &fx,
            json!({
                "request_id": "e1-ok-retire",
                "rationale": "【纠错重连】连同依赖者一起退役",
                "proposed_objects": [
                    { "local_ref": "rm", "kind": "semantic_entity", "op": "retire", "target_id": method_id, "expected_revision": rev(&method_id) },
                    { "local_ref": "rp", "kind": "semantic_entity", "op": "retire", "target_id": proof_id, "expected_revision": rev(&proof_id) },
                    { "local_ref": "ro", "kind": "semantic_entity", "op": "retire", "target_id": obj_id, "expected_revision": rev(&obj_id) },
                    { "local_ref": "rd", "kind": "semantic_entity", "op": "retire", "target_id": decl_id, "expected_revision": rev(&decl_id) }
                ]
            }),
        );
        assert_eq!(ok_retire["status"], "staged", "{ok_retire}");
        accept(&fx, vec![sel(&ok_retire)]).unwrap();
    }

    #[test]
    fn e2_proof_local_accept_edit_retire_and_reopen() {
        let fx = fixture();
        let quote = "第一段内容。";
        let start = MD.find(quote).unwrap() as u64;
        let end = start + quote.len() as u64;
        let created = propose(
            &fx,
            json!({
                "request_id": "e2-accept-1",
                "rationale": "【证明结构】验收 E2 接受、详情、不可变阻断、白名单编辑、退役级联与重开",
                "target_object": "e.proof",
                "proposed_objects": [
                    { "local_ref": "sp.1", "kind": "source_span", "op": "create",
                      "payload": { "artifact_id": fx.md, "md_byte_range": { "start": start, "end": end }, "granularity": "inline", "quote": quote } },
                    { "local_ref": "u.sec", "kind": "source_unit", "op": "create",
                      "payload": { "kind": "section", "display_title": "§1 方程", "parent": null, "source_spans": ["$new:sp.1"], "completeness": "complete" } },
                    { "local_ref": "ds.1", "kind": "dialect_scope", "op": "create",
                      "payload": { "label": "方程约定", "anchor_unit": "$new:u.sec", "applies_to": "anchor_subtree",
                                   "conventions": [{ "key": "notation", "subject": "a", "value": "real", "text": "a 为实数", "evidence_spans": ["$new:sp.1"] }] } },
                    { "local_ref": "e.theory", "kind": "semantic_entity", "op": "create",
                      "payload": { "semantic_kind": "theory",
                                   "preferred_labels": [{ "lang": "zh", "label": "代数方程" }, { "lang": "en", "label": "Algebraic equations" }] } },
                    { "local_ref": "e.decl", "kind": "semantic_entity", "op": "create",
                      "payload": { "semantic_kind": "declaration", "home_theory": "$new:e.theory",
                                   "preferred_labels": [{ "lang": "zh", "label": "非零一次方程" }, { "lang": "en", "label": "Nonzero linear equation" }],
                                   "declaration": { "declaration_kind": "theorem", "statement": { "text": "$a \\ne 0 \\Rightarrow (ax=b \\iff x=b/a)$" } } } },
                    { "local_ref": "ctx.root", "kind": "proof_context", "op": "create",
                      "payload": { "dialect_scope": "$new:ds.1", "branch_label": "root",
                                   "introduced_locals": [{ "name": "a", "type": "ℝ", "role": "parameter" }] } },
                    { "local_ref": "ctx.nz", "kind": "proof_context", "op": "create",
                      "payload": { "parent_context": "$new:ctx.root", "dialect_scope": "$new:ds.1", "branch_label": "a != 0",
                                   "introduced_assumptions": [{ "assumption_id": "a_ne_0", "surface_statement": { "text": "$a \\ne 0$" } }] } },
                    { "local_ref": "expr.g1", "kind": "expression_candidate", "op": "create",
                      "payload": { "surface_latex": "ax = b", "dialect_scope": "$new:ds.1", "proof_context": "$new:ctx.root", "candidate_status": "disambiguated" } },
                    { "local_ref": "st.1", "kind": "proof_state", "op": "create",
                      "payload": { "context": "$new:ctx.nz", "state_kind": "open", "goals": ["$new:expr.g1"], "label": "初始" } },
                    { "local_ref": "st.done", "kind": "proof_state", "op": "create",
                      "payload": { "context": "$new:ctx.nz", "state_kind": "closed", "goals": [], "label": "已结案" } },
                    { "local_ref": "tr.1", "kind": "proof_transition", "op": "create",
                      "payload": { "transition_kind": "close", "input_states": ["$new:st.1"], "output_states": ["$new:st.done"],
                                   "operator_label": "同除以 a", "used_assumptions": [{ "proof_context": "$new:ctx.nz", "assumption_id": "a_ne_0" }] } },
                    { "local_ref": "d.1", "kind": "debt", "op": "create",
                      "payload": { "debt_kind": "proof_debt", "attached_to": "$new:tr.1", "status": "open",
                                   "obligation": "补全逆元存在性", "quantifier": "∀ a ≠ 0", "failure_mode": "route" } },
                    { "local_ref": "e.proof", "kind": "semantic_entity", "op": "create",
                      "payload": { "semantic_kind": "proof", "home_theory": "$new:e.theory",
                                   "preferred_labels": [{ "lang": "zh", "label": "直接除法证明" }, { "lang": "en", "label": "Direct division proof" }],
                                   "proof": { "target_declaration": "$new:e.decl", "proof_strategy_kind": "direct",
                                              "outline_steps": [{ "step_id": "s1", "summary": { "text": "同除以 $a$" } }],
                                              "root_state": "$new:st.1", "transition_refs": ["$new:tr.1"], "terminal_state_refs": ["$new:st.done"] } } }
                ]
            }),
        );
        assert_eq!(created["status"], "staged", "{created}");

        // D19: all 4 proof-local kinds require explicit review (never default_selected).
        let queue = list_queue(&fx.root, INV, Default::default()).unwrap();
        let entry = queue
            .items
            .iter()
            .find(|i| i.change_set_id == created["change_set_id"].as_str().unwrap())
            .unwrap();
        for kind in [
            "proof_context",
            "proof_state",
            "proof_transition",
            "expression_candidate",
        ] {
            let atom = entry.atoms.iter().find(|a| a.kind == kind).unwrap();
            assert!(
                !atom.default_selected,
                "{kind} must not be default_selected"
            );
        }

        accept(&fx, vec![sel(&created)]).unwrap();
        let ctx_id = staged_id(&created, "ctx.nz");
        let expr_id = staged_id(&created, "expr.g1");
        let st1_id = staged_id(&created, "st.1");
        let tr_id = staged_id(&created, "tr.1");
        let debt_id = staged_id(&created, "d.1");
        let proof_id = staged_id(&created, "e.proof");

        // Reopen fresh store: verify persistence, structural_completeness, trust = none, detail & debts.
        let snap = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        let obj = |s: &mathscape_domain::MapEditSnapshot, id: &str| {
            s.objects
                .iter()
                .find(|o| o.object_id == id)
                .unwrap()
                .clone()
        };
        let proof_obj = obj(&snap, &proof_id);
        assert_eq!(
            proof_obj.payload["payload"]["structural_completeness"],
            "transition_closed"
        );
        assert_eq!(proof_obj.payload["payload"]["trust"]["proof"], "none");

        let ctx_detail = mathscape_orchestrator::semantic_view::semantic_object_detail(
            &snap,
            &ctx_id,
            Default::default(),
        )
        .unwrap();
        assert_eq!(ctx_detail.effective_assumptions.as_ref().unwrap().len(), 1);
        for id in [&ctx_id, &expr_id, &st1_id, &tr_id] {
            assert!(
                mathscape_orchestrator::map_edit::get_edit_context(&snap, id)
                    .unwrap()
                    .can_retire,
                "{id} must report can_retire"
            );
        }
        let tr_detail = mathscape_orchestrator::semantic_view::semantic_object_detail(
            &snap,
            &tr_id,
            Default::default(),
        )
        .unwrap();
        assert_eq!(tr_detail.debts.len(), 1);
        assert_eq!(
            tr_detail.titles.get(&st1_id).map(String::as_str),
            Some("初始")
        );

        // Immutable edits on proof_context & proof_state -> operation_not_supported.
        let bad_immut = propose(
            &fx,
            json!({
                "request_id": "e2-bad-immut",
                "rationale": "反向：编辑不可变上下文与状态",
                "proposed_objects": [
                    { "local_ref": "ec", "kind": "proof_context", "op": "edit",
                      "target_id": ctx_id, "expected_revision": obj(&snap, &ctx_id).revision,
                      "changes": { "branch_label": "hack" } },
                    { "local_ref": "es", "kind": "proof_state", "op": "edit",
                      "target_id": st1_id, "expected_revision": obj(&snap, &st1_id).revision,
                      "changes": { "label": "hack" } }
                ]
            }),
        );
        assert_eq!(bad_immut["status"], "blocked", "{bad_immut}");
        assert_eq!(
            bad_immut["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|d| d["code"] == "operation_not_supported")
                .count(),
            2,
            "{bad_immut}"
        );

        // Identity-field edits on proof_transition / expression_candidate / proof.root_state -> identity_field_edit.
        let bad_ident = propose(
            &fx,
            json!({
                "request_id": "e2-bad-ident",
                "rationale": "反向：编辑身份字段",
                "proposed_objects": [
                    { "local_ref": "et", "kind": "proof_transition", "op": "edit",
                      "target_id": tr_id, "expected_revision": obj(&snap, &tr_id).revision,
                      "changes": { "input_states": [st1_id] } },
                    { "local_ref": "ee", "kind": "expression_candidate", "op": "edit",
                      "target_id": expr_id, "expected_revision": obj(&snap, &expr_id).revision,
                      "changes": { "surface_latex": "changed" } },
                    { "local_ref": "ep", "kind": "semantic_entity", "op": "edit",
                      "target_id": proof_id, "expected_revision": proof_obj.revision,
                      "changes": { "root_state": st1_id } }
                ]
            }),
        );
        assert_eq!(bad_ident["status"], "blocked", "{bad_ident}");
        assert_eq!(
            bad_ident["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|d| d["code"] == "identity_field_edit")
                .count(),
            3,
            "{bad_ident}"
        );

        // Whitelist edits succeed (and detaching transition_refs returns proof to outline_only).
        let good_edit = propose(
            &fx,
            json!({
                "request_id": "e2-good-edit",
                "rationale": "【证明结构】白名单编辑并卸下过渡以便退役",
                "proposed_objects": [
                    { "local_ref": "et", "kind": "proof_transition", "op": "edit",
                      "target_id": tr_id, "expected_revision": obj(&snap, &tr_id).revision,
                      "changes": { "instantiations": [{ "binder": "k", "value_expr": "a^{-1}" }] } },
                    { "local_ref": "ee", "kind": "expression_candidate", "op": "edit",
                      "target_id": expr_id, "expected_revision": obj(&snap, &expr_id).revision,
                      "changes": { "candidate_status": "parsed" } },
                    { "local_ref": "ep", "kind": "semantic_entity", "op": "edit",
                      "target_id": proof_id, "expected_revision": proof_obj.revision,
                      "changes": { "transition_refs": [], "terminal_state_refs": [] } }
                ]
            }),
        );
        assert_eq!(good_edit["status"], "staged", "{good_edit}");
        accept(&fx, vec![sel(&good_edit)]).unwrap();

        let snap2 = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        assert_eq!(
            obj(&snap2, &proof_id).payload["payload"]["structural_completeness"],
            "outline_only"
        );
        assert_eq!(
            obj(&snap2, &tr_id).payload["payload"]["instantiations"][0]["value_expr"],
            "a^{-1}"
        );
        assert_eq!(
            obj(&snap2, &expr_id).payload["payload"]["candidate_status"],
            "parsed"
        );

        // Retiring tr.1 cascades attached debt to obsolete/deprecated; retiring ctx.nz alone is blocked.
        let bad_retire = propose(
            &fx,
            json!({
                "request_id": "e2-bad-retire",
                "rationale": "反向：退役仍被引用的上下文",
                "proposed_objects": [{ "local_ref": "rc", "kind": "proof_context", "op": "retire",
                                       "target_id": ctx_id, "expected_revision": obj(&snap2, &ctx_id).revision }]
            }),
        );
        assert_eq!(bad_retire["status"], "blocked", "{bad_retire}");
        assert!(
            bad_retire["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "inactive_or_invalid_reference")
        );

        let ok_retire = propose(
            &fx,
            json!({
                "request_id": "e2-ok-retire",
                "rationale": "【纠错重连】退役过渡并级联账目",
                "proposed_objects": [{ "local_ref": "rt", "kind": "proof_transition", "op": "retire",
                                       "target_id": tr_id, "expected_revision": obj(&snap2, &tr_id).revision }]
            }),
        );
        assert_eq!(ok_retire["status"], "staged", "{ok_retire}");
        accept(&fx, vec![sel(&ok_retire)]).unwrap();

        let snap3 = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        let debt_after = obj(&snap3, &debt_id);
        assert_eq!(debt_after.lifecycle, "deprecated");
        assert_eq!(debt_after.payload["payload"]["status"], "obsolete");
    }

    #[test]
    fn e3_accept_edit_referenced_symbol_guard_retire_and_reopen() {
        let fx = fixture();
        let quote = "第一段内容。";
        let start = MD.find(quote).unwrap() as u64;
        let end = start + quote.len() as u64;
        let created = propose(
            &fx,
            json!({
                "request_id": "e3-accept-1",
                "rationale": "【表示建模】验收 E3 接受、D19、can_retire、符号删除保护、编辑与退役级联",
                "target_object": "ta.1",
                "proposed_objects": [
                    { "local_ref": "sp.1", "kind": "source_span", "op": "create",
                      "payload": { "artifact_id": fx.md, "md_byte_range": { "start": start, "end": end }, "granularity": "inline", "quote": quote } },
                    { "local_ref": "u.sec", "kind": "source_unit", "op": "create",
                      "payload": { "kind": "section", "display_title": "§1 级数", "parent": null, "source_spans": ["$new:sp.1"], "completeness": "complete",
                                   "local_references": [{ "ref_id": "ref1", "surface_form": "见上文", "source_span": "$new:sp.1", "candidate_targets": [], "status": "unresolved", "resolution_reason": "待补" }] } },
                    { "local_ref": "ds.1", "kind": "dialect_scope", "op": "create",
                      "payload": { "label": "约定卡", "anchor_unit": "$new:u.sec", "applies_to": "anchor_subtree",
                                   "conventions": [{ "key": "notation", "subject": "g", "value": "series", "text": "级数", "evidence_spans": ["$new:sp.1"] }],
                                   "local_symbols": [{ "symbol_id": "g_sym", "symbol": "g(t)", "role": "series", "meaning": "幂级数" }] } },
                    { "local_ref": "th.1", "kind": "semantic_entity", "op": "create",
                      "payload": { "semantic_kind": "theory", "preferred_labels": [{ "lang": "zh", "label": "幂级数" }, { "lang": "en", "label": "Power series" }] } },
                    { "local_ref": "e.d", "kind": "semantic_entity", "op": "create",
                      "payload": { "semantic_kind": "declaration", "home_theory": "$new:th.1",
                                   "preferred_labels": [{ "lang": "zh", "label": "恒等式" }, { "lang": "en", "label": "Identity" }],
                                   "declaration": { "declaration_kind": "theorem", "statement": { "text": "$g=F$" },
                                                    "guards": [{ "guard_id": "g_main", "predicate": { "text": "$|t|<r$" } }] } } },
                    { "local_ref": "r.1", "kind": "representation_core", "op": "create",
                      "payload": { "home_theory": "$new:th.1", "preferred_labels": [{ "lang": "zh", "label": "FPS" }, { "lang": "en", "label": "FPS" }],
                                   "carrier": { "text": "$\\mathbb{R}[[X]]$" } } },
                    { "local_ref": "op.1", "kind": "operational_profile", "op": "create",
                      "payload": { "representation_core": "$new:r.1", "label": "手算", "granularity": "L1" } },
                    { "local_ref": "ta.1", "kind": "theory_adapter", "op": "create",
                      "payload": { "label": "解析到形式", "source": "$new:ds.1", "target_theory": "$new:th.1", "directionality": "one_way",
                                   "symbol_map": [{ "source_symbol": "g(t)", "source_symbol_id": "g_sym", "target_expr": { "text": "$F(X)$" } }],
                                   "required_guards": [{ "guard_id": "g_conv", "predicate": { "text": "$|t|<r$" } }] } },
                    { "local_ref": "ev.q", "kind": "evidence", "op": "create",
                      "payload": { "evidence_kind": "source_quote", "summary": "原文摘录", "source_spans": ["$new:sp.1"] } },
                    { "local_ref": "a.1", "kind": "alignment", "op": "create",
                      "payload": { "source": { "dialect_scope": "$new:ds.1", "symbol_id": "g_sym" }, "target": "$new:e.d", "relation": "notation_for",
                                   "source_context": { "dialect_scope": "$new:ds.1" }, "theory_adapter": "$new:ta.1", "target_guards": ["g_main"],
                                   "evidence_refs": ["$new:ev.q"], "status": "context_checked" } },
                    { "local_ref": "rb.1", "kind": "representation_binding", "op": "create",
                      "payload": { "dialect_scope": "$new:ds.1", "representation": "$new:r.1",
                                   "symbol_map": [{ "symbol_id": "g_sym", "local_symbol": "g(t)", "target_expr": { "text": "$F(X)$" } }],
                                   "theory_adapter": "$new:ta.1", "operational_profile": "$new:op.1", "evidence_refs": ["$new:ev.q"], "status": "context_checked" } },
                    { "local_ref": "ev.leaf", "kind": "evidence", "op": "create",
                      "payload": { "evidence_kind": "counterexample", "supports": ["$new:ta.1"], "refutation_scope": "adapter",
                                   "broken_guards": ["g_conv"],
                                   "witness_summary": { "assignment": { "t": "1" }, "expected_if_valid": "ok", "actual": "div" } } },
                    { "local_ref": "d.ev", "kind": "debt", "op": "create",
                      "payload": { "debt_kind": "assumption_debt", "attached_to": "$new:ev.leaf", "status": "open",
                                   "obligation": "复核反例", "quantifier": "exists t", "failure_mode": "route" } }
                ]
            }),
        );
        assert_eq!(created["status"], "staged", "{created}");
        let queue = list_queue(&fx.root, INV, Default::default()).unwrap();
        let entry = queue
            .items
            .iter()
            .find(|i| i.change_set_id == created["change_set_id"].as_str().unwrap())
            .unwrap();
        for kind in ["evidence", "operational_profile", "theory_adapter"] {
            let atom = entry.atoms.iter().find(|a| a.kind == kind).unwrap();
            assert!(
                !atom.default_selected,
                "{kind} must not be default_selected"
            );
        }
        accept(&fx, vec![sel(&created)]).unwrap();

        let ds_id = staged_id(&created, "ds.1");
        let a_id = staged_id(&created, "a.1");
        let op_id = staged_id(&created, "op.1");
        let ta_id = staged_id(&created, "ta.1");
        let ev_leaf_id = staged_id(&created, "ev.leaf");
        let debt_id = staged_id(&created, "d.ev");

        let snap = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        let obj = |s: &mathscape_domain::MapEditSnapshot, id: &str| {
            s.objects
                .iter()
                .find(|o| o.object_id == id)
                .unwrap()
                .clone()
        };
        for id in [&op_id, &ta_id, &ev_leaf_id] {
            assert!(
                mathscape_orchestrator::map_edit::get_edit_context(&snap, id)
                    .unwrap()
                    .can_retire
            );
        }
        let a_title = mathscape_orchestrator::semantic_view::semantic_object_title_in(
            &snap,
            &obj(&snap, &a_id),
            Default::default(),
        );
        assert!(a_title.contains("#sym/g_sym"), "{a_title}");
        assert_eq!(
            obj(&snap, &ev_leaf_id).payload["payload"]["trust"]["proof"],
            "none"
        );

        // Deleting referenced local symbol g_sym blocks with referenced_local_symbol.
        let bad_del = propose(
            &fx,
            json!({
                "request_id": "e3-del-sym",
                "rationale": "【纠错重连】尝试删除仍被引用的符号",
                "proposed_objects": [{
                    "local_ref": "ed", "kind": "dialect_scope", "op": "edit",
                    "target_id": ds_id, "expected_revision": obj(&snap, &ds_id).revision,
                    "changes": { "local_symbols": [] }
                }]
            }),
        );
        assert_eq!(bad_del["status"], "blocked", "{bad_del}");
        assert!(
            bad_del["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "referenced_local_symbol"),
            "{bad_del}"
        );

        // Identity field edits on evidence / operational_profile / theory_adapter are rejected.
        let bad_edit = propose(
            &fx,
            json!({
                "request_id": "e3-bad-edit",
                "rationale": "【纠错重连】尝试改身份字段",
                "proposed_objects": [
                    { "local_ref": "e1", "kind": "evidence", "op": "edit", "target_id": ev_leaf_id, "expected_revision": obj(&snap, &ev_leaf_id).revision, "changes": { "broken_guards": [] } },
                    { "local_ref": "e2", "kind": "operational_profile", "op": "edit", "target_id": op_id, "expected_revision": obj(&snap, &op_id).revision, "changes": { "granularity": "L2" } },
                    { "local_ref": "e3", "kind": "theory_adapter", "op": "edit", "target_id": ta_id, "expected_revision": obj(&snap, &ta_id).revision, "changes": { "directionality": "bidirectional" } }
                ]
            }),
        );
        assert_eq!(bad_edit["status"], "blocked", "{bad_edit}");
        assert_eq!(
            bad_edit["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|d| d["code"] == "identity_field_edit")
                .count(),
            3,
            "{bad_edit}"
        );

        // Whitelist edits succeed.
        let good_edit = propose(
            &fx,
            json!({
                "request_id": "e3-good-edit",
                "rationale": "【表示建模】白名单编辑",
                "proposed_objects": [
                    { "local_ref": "e1", "kind": "evidence", "op": "edit", "target_id": ev_leaf_id, "expected_revision": obj(&snap, &ev_leaf_id).revision, "changes": { "caveats": ["updated caveat"] } },
                    { "local_ref": "e2", "kind": "operational_profile", "op": "edit", "target_id": op_id, "expected_revision": obj(&snap, &op_id).revision, "changes": { "cost_notes": { "action": "set", "value": "快" } } },
                    { "local_ref": "e3", "kind": "theory_adapter", "op": "edit", "target_id": ta_id, "expected_revision": obj(&snap, &ta_id).revision, "changes": { "preserved_properties": ["加法"] } }
                ]
            }),
        );
        assert_eq!(good_edit["status"], "staged", "{good_edit}");
        accept(&fx, vec![sel(&good_edit)]).unwrap();

        // Retiring referenced operational_profile is blocked; retiring ev.leaf cascades debt.
        let snap2 = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        let bad_retire = propose(
            &fx,
            json!({
                "request_id": "e3-bad-retire",
                "rationale": "【纠错重连】退役被引用的画像",
                "proposed_objects": [{ "local_ref": "ro", "kind": "operational_profile", "op": "retire", "target_id": op_id, "expected_revision": obj(&snap2, &op_id).revision }]
            }),
        );
        assert_eq!(bad_retire["status"], "blocked", "{bad_retire}");
        let ok_retire = propose(
            &fx,
            json!({
                "request_id": "e3-ok-retire",
                "rationale": "【纠错重连】退役叶子证据并级联账目",
                "proposed_objects": [{ "local_ref": "re", "kind": "evidence", "op": "retire", "target_id": ev_leaf_id, "expected_revision": obj(&snap2, &ev_leaf_id).revision }]
            }),
        );
        assert_eq!(ok_retire["status"], "staged", "{ok_retire}");
        accept(&fx, vec![sel(&ok_retire)]).unwrap();
        let snap3 = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        assert_eq!(
            obj(&snap3, &debt_id).payload["payload"]["status"],
            "obsolete"
        );
    }

    #[test]
    fn e4_accept_edit_macro_validity_carrier_guard_retire_and_reopen() {
        let fx = fixture();
        let quote = "第一段内容。";
        let start = MD.find(quote).unwrap() as u64;
        let end = start + quote.len() as u64;
        let created = propose(
            &fx,
            json!({
                "request_id": "e4-create",
                "rationale": "【正常建图】验证 E4 运输、宏、AND 推理、载体不可变与欠账驱动 validity",
                "target_object": "t.seq_fps",
                "serves": "exploration",
                "proposed_objects": [
                    { "local_ref": "sp.1", "kind": "source_span", "op": "create",
                      "payload": { "artifact_id": fx.md, "md_byte_range": { "start": start, "end": end }, "granularity": "inline", "quote": quote } },
                    { "local_ref": "u.1", "kind": "source_unit", "op": "create",
                      "payload": { "kind": "statement", "display_title": "递推节", "parent": null, "source_spans": ["$new:sp.1"], "completeness": "complete" } },
                    { "local_ref": "ds.1", "kind": "dialect_scope", "op": "create",
                      "payload": { "label": "递推约定", "anchor_unit": "$new:u.1", "applies_to": "anchor_subtree",
                                   "conventions": [{ "key": "other", "subject": "x", "value": "formal", "text": "x 为形式不定元", "evidence_spans": ["$new:sp.1"] }],
                                   "local_symbols": [] } },
                    { "local_ref": "e.th", "kind": "semantic_entity", "op": "create",
                      "payload": { "semantic_kind": "theory", "preferred_labels": [{ "lang": "zh", "label": "组合递推" }, { "lang": "en", "label": "Combinatorics" }], "aliases": ["OGF"] } },
                    { "local_ref": "r.seq", "kind": "representation_core", "op": "create",
                      "payload": { "home_theory": "$new:e.th", "preferred_labels": [{ "lang": "zh", "label": "数列表示" }, { "lang": "en", "label": "Seq" }], "carrier": { "text": "$\\mathbb{N}\\to\\mathbb{Q}$" } } },
                    { "local_ref": "r.fps", "kind": "representation_core", "op": "create",
                      "payload": { "home_theory": "$new:e.th", "preferred_labels": [{ "lang": "zh", "label": "形式幂级数" }, { "lang": "en", "label": "FPS" }], "carrier": { "text": "$\\mathbb{Q}[[x]]$" } } },
                    { "local_ref": "r.eval", "kind": "representation_core", "op": "create",
                      "payload": { "home_theory": "$new:e.th", "preferred_labels": [{ "lang": "zh", "label": "点态求值" }, { "lang": "en", "label": "Eval" }], "carrier": { "text": "$\\mathbb{R}$" } } },
                    { "local_ref": "ctx.1", "kind": "proof_context", "op": "create",
                      "payload": { "dialect_scope": "$new:ds.1", "branch_label": "root", "introduced_locals": [], "introduced_assumptions": [], "discharged_assumptions": [] } },
                    { "local_ref": "ex.1", "kind": "expression_candidate", "op": "create",
                      "payload": { "surface_latex": "a_n = 2^n", "dialect_scope": "$new:ds.1", "proof_context": "$new:ctx.1", "candidate_status": "disambiguated" } },
                    { "local_ref": "st.root", "kind": "proof_state", "op": "create",
                      "payload": { "context": "$new:ctx.1", "state_kind": "open", "goals": ["$new:ex.1"], "label": "根目标" } },
                    { "local_ref": "st.sub", "kind": "proof_state", "op": "create",
                      "payload": { "context": "$new:ctx.1", "state_kind": "closed", "goals": [], "label": "子目标" } },
                    { "local_ref": "tr.1", "kind": "proof_transition", "op": "create",
                      "payload": { "transition_kind": "transport_step", "input_states": ["$new:st.root"], "output_states": ["$new:st.sub"], "operator_label": "OGF 编码", "transport_ref": { "transport": "$new:t.seq_fps", "direction": "forward" } } },
                    { "local_ref": "t.seq_fps", "kind": "transport", "op": "create",
                      "payload": { "label": "数列 ↔ 形式幂级数", "source_representation": "$new:r.seq", "target_representation": "$new:r.fps", "transport_tier": "equivalence",
                                   "forward_map": { "text": "$a_n \\mapsto \\sum a_n x^n$" }, "reverse_map": { "text": "$A(x) \\mapsto [x^n]A(x)$" },
                                   "preconditions": [{ "guard_id": "same_ring", "predicate": { "text": "同环" } }], "witness_transitions": ["$new:tr.1"] } },
                    { "local_ref": "t.fps_eval", "kind": "transport", "op": "create",
                      "payload": { "label": "FPS → 点态求值", "source_representation": "$new:r.fps", "target_representation": "$new:r.eval", "transport_tier": "goal_reduction",
                                   "forward_map": { "text": "$|x|<1/2$ 代值" }, "reverse_map": null,
                                   "preconditions": [{ "guard_id": "radius_half", "predicate": { "text": "$|x|<1/2$" } }],
                                   "exclusions": [{ "case": { "text": "$x=1$" }, "kind": "diverges", "reason": "发散", "evidence_refs": ["$new:ev.x1"] }] } },
                    { "local_ref": "ev.x1", "kind": "evidence", "op": "create",
                      "payload": { "evidence_kind": "counterexample", "supports": ["$new:t.fps_eval"], "refutation_scope": "transport_direction",
                                   "broken_guards": ["radius_half"], "witness_summary": { "assignment": { "x": "1" }, "expected_if_valid": "-1", "actual": "+infty" } } },
                    { "local_ref": "x.ogf", "kind": "macro", "op": "create",
                      "payload": { "label": "一阶母函数宏", "extension_kind": "bridge", "parameters": [], "contract": { "text": "$a_n = 2^n$" },
                                   "expansion_refs": [{ "kind": "transport", "id": "$new:t.seq_fps" }], "trigger_cues": [{ "text": "一阶常系数线性递推" }], "scope": "theory" } },
                    { "local_ref": "inf.1", "kind": "inference", "op": "create",
                      "payload": { "representation": "$new:r.fps", "conclusion": "$new:st.root", "premises": ["$new:st.sub"], "aggregation": "AND",
                                   "level": "macro_level", "macro_ref": "$new:x.ogf", "operator_label": "应用一阶母函数宏", "witness_transition": "$new:tr.1" } },
                    { "local_ref": "d.tr", "kind": "debt", "op": "create",
                      "payload": { "debt_kind": "proof_debt", "attached_to": "$new:t.seq_fps", "status": "open", "obligation": "补全形式逆元", "quantifier": "∀ x", "failure_mode": "transport" } },
                    { "local_ref": "d.leaf", "kind": "debt", "op": "create",
                      "payload": { "debt_kind": "proof_debt", "attached_to": "$new:t.fps_eval", "status": "open", "obligation": "补全收敛半径", "quantifier": "|x|<1/2", "failure_mode": "transport" } }
                ]
            }),
        );
        assert_eq!(created["status"], "staged", "{created}");
        let queue = list_queue(&fx.root, INV, Default::default()).unwrap();
        let entry = queue
            .items
            .iter()
            .find(|i| i.change_set_id == created["change_set_id"].as_str().unwrap())
            .unwrap();
        for kind in ["inference", "transport", "macro"] {
            let atom = entry.atoms.iter().find(|a| a.kind == kind).unwrap();
            assert!(
                !atom.default_selected,
                "{kind} must not be default_selected"
            );
        }
        accept(&fx, vec![sel(&created)]).unwrap();

        let r_seq_id = staged_id(&created, "r.seq");
        let t_seq_id = staged_id(&created, "t.seq_fps");
        let t_eval_id = staged_id(&created, "t.fps_eval");
        let mac_id = staged_id(&created, "x.ogf");
        let inf_id = staged_id(&created, "inf.1");
        let d_tr_id = staged_id(&created, "d.tr");
        let d_leaf_id = staged_id(&created, "d.leaf");

        let snap = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        let obj = |s: &mathscape_domain::MapEditSnapshot, id: &str| {
            s.objects
                .iter()
                .find(|o| o.object_id == id)
                .unwrap()
                .clone()
        };
        assert_eq!(
            obj(&snap, &inf_id).payload["payload"]["certification_status"],
            "candidate"
        );
        assert_eq!(
            obj(&snap, &t_seq_id).payload["payload"]["verification_status"],
            "unverified_candidate"
        );
        assert_eq!(
            obj(&snap, &mac_id).payload["payload"]["validity"],
            "open_debt"
        );

        let mac_detail = mathscape_orchestrator::semantic_view::semantic_object_detail(
            &snap,
            &mac_id,
            Default::default(),
        )
        .unwrap();
        assert_eq!(mac_detail.reuse_sites, Some(vec![inf_id.clone()]));
        for id in [&inf_id, &t_seq_id, &mac_id] {
            assert!(
                mathscape_orchestrator::map_edit::get_edit_context(&snap, id)
                    .unwrap()
                    .can_retire
            );
        }

        // Tightened RepresentationCore edit whitelist rejects carrier/binders, and E4 kinds
        // reject edits to their identity fields, all with identity_field_edit.
        let bad_core_edit = propose(
            &fx,
            json!({
                "request_id": "e4-bad-core",
                "rationale": "【纠错重连】尝试修改表示核载体与 E4 身份字段",
                "serves": "exploration",
                "proposed_objects": [
                    { "local_ref": "ec", "kind": "representation_core", "op": "edit",
                      "target_id": r_seq_id, "expected_revision": obj(&snap, &r_seq_id).revision,
                      "changes": { "carrier": { "text": "$\\mathbb{Z}$" }, "binders": [] } },
                    { "local_ref": "ei", "kind": "inference", "op": "edit",
                      "target_id": inf_id, "expected_revision": obj(&snap, &inf_id).revision,
                      "changes": { "conclusion": staged_id(&created, "st.root") } },
                    { "local_ref": "et", "kind": "transport", "op": "edit",
                      "target_id": t_seq_id, "expected_revision": obj(&snap, &t_seq_id).revision,
                      "changes": { "transport_tier": "embedding" } },
                    { "local_ref": "em", "kind": "macro", "op": "edit",
                      "target_id": mac_id, "expected_revision": obj(&snap, &mac_id).revision,
                      "changes": { "extension_kind": "schema" } }
                ]
            }),
        );
        assert_eq!(bad_core_edit["status"], "blocked", "{bad_core_edit}");
        let bad_errors: Vec<&str> = bad_core_edit["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["level"] == "error")
            .filter_map(|d| d["code"].as_str())
            .collect();
        assert_eq!(
            bad_errors,
            vec!["identity_field_edit"; 5],
            "{bad_core_edit}"
        );

        // Whitelist edits on inference, transport, and macro succeed and persist across reopen.
        let good_edit = propose(
            &fx,
            json!({
                "request_id": "e4-good-edit",
                "rationale": "【表示建模】E4 白名单编辑",
                "serves": "exploration",
                "proposed_objects": [
                    { "local_ref": "ei", "kind": "inference", "op": "edit",
                      "target_id": inf_id, "expected_revision": obj(&snap, &inf_id).revision,
                      "changes": { "plain_note": { "action": "set", "value": "展开可回到 OGF 运输" } } },
                    { "local_ref": "et", "kind": "transport", "op": "edit",
                      "target_id": t_seq_id, "expected_revision": obj(&snap, &t_seq_id).revision,
                      "changes": { "plain_note": { "action": "set", "value": "双向形式恒等" } } },
                    { "local_ref": "em", "kind": "macro", "op": "edit",
                      "target_id": mac_id, "expected_revision": obj(&snap, &mac_id).revision,
                      "changes": { "scope": "library" } }
                ]
            }),
        );
        assert_eq!(good_edit["status"], "staged", "{good_edit}");
        accept(&fx, vec![sel(&good_edit)]).unwrap();
        let snap = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        assert_eq!(obj(&snap, &mac_id).payload["payload"]["scope"], "library");
        assert_eq!(
            obj(&snap, &t_seq_id).payload["payload"]["plain_note"],
            "双向形式恒等"
        );
        assert_eq!(
            obj(&snap, &inf_id).payload["payload"]["plain_note"],
            "展开可回到 OGF 运输"
        );

        // Retiring referenced macro is blocked.
        let bad_retire = propose(
            &fx,
            json!({
                "request_id": "e4-bad-retire",
                "rationale": "【纠错重连】退役被引用的宏",
                "proposed_objects": [{ "local_ref": "rm", "kind": "macro", "op": "retire",
                    "target_id": mac_id, "expected_revision": obj(&snap, &mac_id).revision }]
            }),
        );
        assert_eq!(bad_retire["status"], "blocked", "{bad_retire}");

        // Retiring the open debt attached to t.seq_fps transitions x.ogf validity to unverified;
        // retiring ev.x1 + t.fps_eval cascades d.leaf to obsolete.
        let ev_x1_id = staged_id(&created, "ev.x1");
        let ok_retire = propose(
            &fx,
            json!({
                "request_id": "e4-retire-leaf",
                "rationale": "【纠错重连】退役欠账与发散求值运输",
                "proposed_objects": [
                    { "local_ref": "rd", "kind": "debt", "op": "retire", "target_id": d_tr_id, "expected_revision": obj(&snap, &d_tr_id).revision },
                    { "local_ref": "rev", "kind": "evidence", "op": "retire", "target_id": ev_x1_id, "expected_revision": obj(&snap, &ev_x1_id).revision },
                    { "local_ref": "rt", "kind": "transport", "op": "retire", "target_id": t_eval_id, "expected_revision": obj(&snap, &t_eval_id).revision }
                ]
            }),
        );
        assert_eq!(ok_retire["status"], "staged", "{ok_retire}");
        accept(&fx, vec![sel(&ok_retire)]).unwrap();
        let snap2 = open_store(&fx.root).unwrap().map_edit_snapshot().unwrap();
        assert_eq!(
            obj(&snap2, &d_leaf_id).payload["payload"]["status"],
            "obsolete"
        );
        assert_eq!(
            obj(&snap2, &mac_id).payload["payload"]["validity"],
            "unverified"
        );
        // Formal equivalence transport remains intact.
        assert_eq!(obj(&snap2, &t_seq_id).lifecycle, "active");
    }

    #[test]
    fn r4_user_amendment_dependencies_ownership_d18_warning_and_review_delta() {
        let fx = fixture();
        let quote = "第一段内容。";
        let start = MD.find(quote).unwrap() as u64;
        let end = start + quote.len() as u64;

        // Proposal A: creates theory, declaration (e.decl), and representation_core (r.fps).
        let prop_a = propose(
            &fx,
            json!({
                "request_id": "r4-a",
                "rationale": "【表示建模】建立共享定理与表示核",
                "target_object": "e.decl",
                "serves": "exploration",
                "proposed_objects": [
                    { "local_ref": "sp.1", "kind": "source_span", "op": "create",
                      "payload": { "artifact_id": fx.md, "md_byte_range": { "start": start, "end": end }, "granularity": "inline", "quote": quote } },
                    { "local_ref": "u.1", "kind": "source_unit", "op": "create",
                      "payload": { "kind": "statement", "display_title": "几何级数", "parent": null, "source_spans": ["$new:sp.1"], "completeness": "complete" } },
                    { "local_ref": "e.th", "kind": "semantic_entity", "op": "create",
                      "payload": { "semantic_kind": "theory", "preferred_labels": [{ "lang": "zh", "label": "形式幂级数" }, { "lang": "en", "label": "FPS" }], "aliases": ["OGF"] } },
                    { "local_ref": "e.decl", "kind": "semantic_entity", "op": "create",
                      "payload": { "semantic_kind": "declaration", "home_theory": "$new:e.th",
                                   "preferred_labels": [{ "lang": "zh", "label": "几何级数恒等式" }, { "lang": "en", "label": "Geometric series" }],
                                   "plain_label": "原白话名",
                                   "declaration": { "declaration_kind": "theorem", "statement": { "text": "$\\sum x^n = 1/(1-x)$" } } } },
                    { "local_ref": "r.fps", "kind": "representation_core", "op": "create",
                      "payload": { "home_theory": "$new:e.th",
                                   "preferred_labels": [{ "lang": "zh", "label": "形式幂级数" }, { "lang": "en", "label": "FPS" }],
                                   "plain_label": "幂级数核",
                                   "carrier": { "text": "$\\mathbb{Q}[[x]]$" } } }
                ]
            }),
        );
        assert_eq!(prop_a["status"], "staged", "{prop_a}");
        let cs_a = prop_a["change_set_id"].as_str().unwrap().to_owned();
        let e_decl_id = staged_id(&prop_a, "e.decl");
        let r_fps_id = staged_id(&prop_a, "r.fps");
        let u1_id = staged_id(&prop_a, "u.1");

        // Proposal B depends ONLY on e.decl; Proposal C depends ONLY on r.fps.
        let prop_b = propose(
            &fx,
            json!({
                "request_id": "r4-b",
                "rationale": "【跨书对齐】引用共享定理",
                "serves": "exploration",
                "proposed_objects": [
                    { "local_ref": "d.b", "kind": "debt", "op": "create",
                      "payload": { "debt_kind": "assumption_debt", "attached_to": e_decl_id, "status": "open", "obligation": "确认收敛域", "quantifier": "|x|<1", "failure_mode": "theorem" } }
                ]
            }),
        );
        assert_eq!(prop_b["status"], "staged", "{prop_b}");
        let cs_b = prop_b["change_set_id"].as_str().unwrap().to_owned();

        let prop_c = propose(
            &fx,
            json!({
                "request_id": "r4-c",
                "rationale": "【表示建模】挂在表示核上的欠账",
                "serves": "exploration",
                "proposed_objects": [
                    { "local_ref": "d.c", "kind": "debt", "op": "create",
                      "payload": { "debt_kind": "assumption_debt", "attached_to": r_fps_id, "status": "open", "obligation": "核对环特征", "quantifier": "char=0", "failure_mode": "statement" } }
                ]
            }),
        );
        assert_eq!(prop_c["status"], "staged", "{prop_c}");
        let cs_c = prop_c["change_set_id"].as_str().unwrap().to_owned();

        // 1. Whitelist amendment on e.decl (`plain_label`) -> v2 (`user:amend`);
        //    BOTH B and C stay `staged` and retarget to A@v2!
        let queue1 = list_queue(&fx.root, INV, Default::default()).unwrap();
        let view_a1 = queue1
            .items
            .iter()
            .find(|i| i.change_set_id == cs_a)
            .unwrap();
        let mut edited_decl = view_a1.proposal["proposed_objects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["local_ref"] == "e.decl")
            .unwrap()
            .clone();
        edited_decl["payload"]["plain_label"] = json!("用户改过的白话名");

        let preview_wl = preview_amend_item(
            &fx.root,
            INV,
            ChangeSetSelection {
                change_set_id: cs_a.clone(),
                version: 1,
                proposal_fingerprint: view_a1.proposal_fingerprint.clone(),
            },
            "e.decl".into(),
            edited_decl.clone(),
        )
        .unwrap();
        assert_eq!(preview_wl.status, "staged");
        assert!(!preview_wl.identity_changed);
        assert_eq!(preview_wl.retargeted_dependents.len(), 2);
        assert!(preview_wl.blocked_dependents.is_empty());

        let amend_v2 = amend_item(
            &fx.root,
            INV,
            ChangeSetSelection {
                change_set_id: cs_a.clone(),
                version: 1,
                proposal_fingerprint: view_a1.proposal_fingerprint.clone(),
            },
            "e.decl".into(),
            edited_decl,
            Some("改用更直观的白话名".into()),
        )
        .unwrap();
        assert_eq!(amend_v2.version, 2);
        assert!(!amend_v2.identity_changed);
        assert_eq!(amend_v2.retargeted_dependents.len(), 2);
        assert!(amend_v2.blocked_dependents.is_empty());

        let queue2 = list_queue(&fx.root, INV, Default::default()).unwrap();
        let view_a2 = queue2
            .items
            .iter()
            .find(|i| i.change_set_id == cs_a)
            .unwrap();
        assert_eq!(view_a2.version, 2);
        assert_eq!(view_a2.proposed_by, "user:amend");
        assert_eq!(
            queue2
                .items
                .iter()
                .find(|i| i.change_set_id == cs_b)
                .unwrap()
                .state,
            "staged"
        );
        assert_eq!(
            queue2
                .items
                .iter()
                .find(|i| i.change_set_id == cs_c)
                .unwrap()
                .state,
            "staged"
        );

        // 2. Identity-field amendment on r.fps (`carrier`) -> v3 (`user:amend`);
        //    C (references r.fps) turns `blocked` (`dependency_identity_amended`),
        //    while B (only references e.decl) stays `staged` on v3!
        let mut edited_rep = view_a2.proposal["proposed_objects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["local_ref"] == "r.fps")
            .unwrap()
            .clone();
        edited_rep["payload"]["carrier"] = json!({ "text": "$\\mathbb{C}[[x]]$" });

        let amend_v3 = amend_item(
            &fx.root,
            INV,
            ChangeSetSelection {
                change_set_id: cs_a.clone(),
                version: 2,
                proposal_fingerprint: view_a2.proposal_fingerprint.clone(),
            },
            "r.fps".into(),
            edited_rep,
            Some("扩到复系数形式幂级数".into()),
        )
        .unwrap();
        assert_eq!(amend_v3.version, 3);
        assert!(amend_v3.identity_changed);
        assert_eq!(amend_v3.blocked_dependents.len(), 1);
        assert_eq!(amend_v3.blocked_dependents[0].change_set_id, cs_c);
        assert_eq!(amend_v3.retargeted_dependents.len(), 1);
        assert_eq!(amend_v3.retargeted_dependents[0].change_set_id, cs_b);

        let queue3 = list_queue(&fx.root, INV, Default::default()).unwrap();
        let view_c = queue3
            .items
            .iter()
            .find(|i| i.change_set_id == cs_c)
            .unwrap();
        assert_eq!(view_c.state, "blocked");
        assert!(
            view_c.result["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "dependency_identity_amended")
        );
        let view_b = queue3
            .items
            .iter()
            .find(|i| i.change_set_id == cs_b)
            .unwrap();
        assert_eq!(view_b.state, "staged");
        let view_a3 = queue3
            .items
            .iter()
            .find(|i| i.change_set_id == cs_a)
            .unwrap();

        // 3. Pending amendment shows up in `mathscape.review_delta` before acceptance too.
        let state_dir = fx.root.join(".r4-state");
        let store_pre = open_store(&fx.root).unwrap();
        let (pre_note, pre_cursor) =
            crate::review_delta::build_note(&store_pre, INV, &state_dir, "d1")
                .expect("pending amendment delta expected");
        assert!(
            pre_note.text.contains("pending_amendments"),
            "{}",
            pre_note.text
        );
        assert!(
            pre_note.text.contains("扩到复系数形式幂级数"),
            "{}",
            pre_note.text
        );
        crate::review_delta::save_cursor(&state_dir, "d1", &pre_cursor);
        assert!(crate::review_delta::build_note(&store_pre, INV, &state_dir, "d1").is_none());
        drop(store_pre);

        // Partial accept u.1 + e.decl -> v4 (`system:split`) keeps user-amended r.fps!
        let plan_part = plan_items(
            &fx.root,
            INV,
            ChangeSetSelection {
                change_set_id: cs_a.clone(),
                version: 3,
                proposal_fingerprint: view_a3.proposal_fingerprint.clone(),
            },
            vec!["u.1".into(), "e.decl".into()],
        )
        .unwrap();
        let acc_part = accept_items(
            &fx.root,
            INV,
            ChangeSetSelection {
                change_set_id: cs_a.clone(),
                version: 3,
                proposal_fingerprint: view_a3.proposal_fingerprint.clone(),
            },
            vec!["u.1".into(), "e.decl".into()],
            plan_part.base_commit,
            plan_part.plan_fingerprint,
        )
        .unwrap();
        assert_eq!(acc_part.split_version, Some(4));

        // Verify ownership provenance:
        // - u.1 (untouched): accepted_as_proposed
        // - e.decl (user-amended): accepted_with_amendment with amended_fields = ["plain_label"]
        let store = open_store(&fx.root).unwrap();
        let own_u1 = store.map_object_ownership(&u1_id).unwrap().unwrap();
        assert_eq!(own_u1.decision_mode, "accepted_as_proposed");
        assert!(own_u1.amended_fields.is_empty());
        let own_decl = store.map_object_ownership(&e_decl_id).unwrap().unwrap();
        assert_eq!(own_decl.decision_mode, "accepted_with_amendment");
        assert_eq!(own_decl.amended_fields, vec!["plain_label"]);

        // Batch accept B with batch_mode = Some(true) -> d.b recorded as batch_accepted!
        let d_b_id = staged_id(&prop_b, "d.b");
        let b_sel = ChangeSetSelection {
            change_set_id: cs_b.clone(),
            version: view_b.version,
            proposal_fingerprint: view_b.proposal_fingerprint.clone(),
        };
        let b_plan = plan_batch(&fx.root, INV, vec![b_sel.clone()]).unwrap();
        accept_batch_with_mode(
            &fx.root,
            INV,
            vec![b_sel],
            b_plan.base_commit,
            b_plan.batch_plan_fingerprint,
            Some(true),
        )
        .unwrap();
        let own_db = store.map_object_ownership(&d_b_id).unwrap().unwrap();
        assert_eq!(own_db.decision_mode, "batch_accepted");

        // Reject C with a reason.
        discard(
            &fx.root,
            INV,
            vec![ChangeSetSelection {
                change_set_id: cs_c.clone(),
                version: view_c.version,
                proposal_fingerprint: view_c.proposal_fingerprint.clone(),
            }],
            false,
            Some("改了复系数后不再需要这条欠账".into()),
        )
        .unwrap();

        // Check v4 (`system:split` remainder holding user-amended r.fps) triggers D18 Path A when Agent supersedes and reverts `carrier`!
        let queue4 = list_queue(&fx.root, INV, Default::default()).unwrap();
        let view_a4 = queue4
            .items
            .iter()
            .find(|i| i.change_set_id == cs_a)
            .unwrap();
        assert_eq!(view_a4.version, 4);
        assert_eq!(view_a4.proposed_by, "system:split");
        let mut sup_v5 = view_a4.proposal.clone();
        sup_v5["request_id"] = json!("r4-a-agent-reverts-carrier");
        sup_v5["supersedes"] = json!({
            "change_set_id": cs_a,
            "version": 4,
            "proposal_fingerprint": view_a4.proposal_fingerprint,
        });
        for item in sup_v5["proposed_objects"].as_array_mut().unwrap() {
            if item["local_ref"] == "r.fps" {
                item["payload"]["carrier"] = json!({ "text": "$\\mathbb{Q}[[x]]$" });
            }
        }
        let res_path_a = propose(&fx, sup_v5);
        assert_eq!(res_path_a["status"], "staged", "{res_path_a}");
        assert!(
            res_path_a["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["level"] == "warn" && d["code"] == "overrides_user_amendment"),
            "{res_path_a}"
        );

        // 4. D18 Path B: Agent edits accepted `e.decl`:
        //    - editing unrelated field `aliases` -> NO `overrides_user_amendment` warning;
        //    - editing user-amended field `plain_label` -> `warn: overrides_user_amendment`!
        let head = store.map_edit_snapshot().unwrap();
        let decl_rev = head
            .objects
            .iter()
            .find(|o| o.object_id == e_decl_id)
            .unwrap()
            .revision
            .clone();
        let safe_edit = propose(
            &fx,
            json!({
                "request_id": "r4-edit-unrelated",
                "rationale": "【概念/定理升格】仅补同义词",
                "serves": "exploration",
                "proposed_objects": [{
                    "local_ref": "ed.alias",
                    "kind": "semantic_entity",
                    "op": "edit",
                    "target_id": e_decl_id,
                    "expected_revision": decl_rev,
                    "changes": { "aliases": ["geom_series"] }
                }]
            }),
        );
        assert_eq!(safe_edit["status"], "staged", "{safe_edit}");
        assert!(
            !safe_edit["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "overrides_user_amendment"),
            "{safe_edit}"
        );

        let override_edit = propose(
            &fx,
            json!({
                "request_id": "r4-edit-override",
                "rationale": "【概念/定理升格】改回白话名",
                "serves": "exploration",
                "proposed_objects": [{
                    "local_ref": "ed.plain",
                    "kind": "semantic_entity",
                    "op": "edit",
                    "target_id": e_decl_id,
                    "expected_revision": decl_rev,
                    "changes": { "plain_label": { "action": "set", "value": "改回旧白话名" } }
                }]
            }),
        );
        assert_eq!(override_edit["status"], "staged", "{override_edit}");
        assert!(
            override_edit["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["level"] == "warn"
                    && d["code"] == "overrides_user_amendment"
                    && d["local_ref"] == "ed.plain"),
            "{override_edit}"
        );

        // 5. Incremental `mathscape.review_delta`:
        //    - Next build returns ONLY the newly arrived decisions (with amendment diff + rejection reason);
        //    - Saving cursor makes immediate next build return None (zero duplicate noise).
        let (note1, cursor1) =
            crate::review_delta::build_note(&store, INV, &state_dir, "d1").expect("delta expected");
        assert_eq!(note1.key, "mathscape.review_delta");
        assert!(
            note1.text.contains("accepted_with_amendment"),
            "{}",
            note1.text
        );
        assert!(note1.text.contains("batch_accepted"), "{}", note1.text);
        assert!(note1.text.contains("用户改过的白话名"), "{}", note1.text);
        assert!(
            note1.text.contains("改了复系数后不再需要这条欠账"),
            "{}",
            note1.text
        );
        crate::review_delta::save_cursor(&state_dir, "d1", &cursor1);
        assert!(crate::review_delta::build_note(&store, INV, &state_dir, "d1").is_none());
    }

    #[test]
    fn c2_end_to_end_claim_promotion_substantive_review_delta_and_verdict() {
        use mathscape_mcp::{McpServer, McpWorkspace, tools};
        use mathscape_store_sqlite::{
            InquiryMode, NewInquiry, REVIEW_STATUS_CONFIRMED, REVIEW_STATUS_COUNTEREXAMPLE,
            REVIEW_STATUS_PENDING, UpsertWorkingClaimInput, WorkingClaimInkRef, WorkingClaimStatus,
        };

        let fx = fixture();
        let inq_id = "mathscape:inquiry/c2-e2e";
        let mut store = open_store(&fx.root).unwrap();
        store
            .create_inquiry(
                inq_id,
                &NewInquiry {
                    text: "为什么 1/(1-2x) 不能直接代 x=1？".into(),
                    refined_text: None,
                    mode: InquiryMode::Unblock,
                    parent_id: None,
                    anchors: vec![],
                },
                ACTOR,
                "2026-12-26T00:00:00Z",
            )
            .unwrap();
        let claim = store
            .upsert_working_claim(&UpsertWorkingClaimInput {
                claim_id: None,
                inquiry_id: inq_id.into(),
                status: WorkingClaimStatus::Converged,
                user_claim: Some("形式级数只对系数成立；实数求值需限定 |x|<1/2".into()),
                agent_mirror: Some(Some("双方确认：形式环与实数求值域分离".into())),
                active_probe: None,
                probe_evidence_ref: None,
                gap_note: Some(Some("绝对收敛证明暂记欠账".into())),
                ink_ref: Some(Some(WorkingClaimInkRef {
                    snapshot_id: "mathscape:ink-snapshot/c2-e2e-snap".into(),
                    page_index: Some(0),
                    label: Some("手稿 P1".into()),
                })),
                actor: "agent".into(),
                action: "agent_converged".into(),
                summary: Some("双向收敛".into()),
                make_active: true,
            })
            .unwrap();
        drop(store);

        // 1. Agent compiles proposal linked to `origin_draft_id` with two items (theory + declaration + concept).
        let prop = propose(
            &fx,
            json!({
                "request_id": "c2-e2e-compile",
                "rationale": "【共识编译】落地几何级数求值边界",
                "target_object": "e.decl",
                "serves": [inq_id],
                "origin_draft_id": claim.claim_id,
                "proposed_objects": [
                    {
                        "local_ref": "e.th",
                        "kind": "semantic_entity",
                        "op": "create",
                        "payload": {
                            "semantic_kind": "theory",
                            "preferred_labels": [{ "lang": "zh", "label": "形式幂级数" }]
                        }
                    },
                    {
                        "local_ref": "e.decl",
                        "kind": "semantic_entity",
                        "op": "create",
                        "payload": {
                            "semantic_kind": "declaration",
                            "home_theory": "$new:e.th",
                            "preferred_labels": [{ "lang": "zh", "label": "1/(1-2x) 求值域" }],
                            "plain_label": "原白话名",
                            "declaration": {
                                "declaration_kind": "theorem",
                                "statement": { "text": "$\\sum_{n\\ge 0} (2x)^n = 1/(1-2x)$ for $|x|<1/2$" }
                            }
                        }
                    },
                    {
                        "local_ref": "e.extra",
                        "kind": "semantic_entity",
                        "op": "create",
                        "payload": {
                            "semantic_kind": "concept",
                            "home_theory": "$new:e.th",
                            "preferred_labels": [{ "lang": "zh", "label": "收敛半径" }]
                        }
                    }
                ]
            }),
        );
        assert_eq!(prop["status"], "staged", "{prop}");
        let cs_id = prop["change_set_id"].as_str().unwrap().to_owned();
        let e_decl_id = staged_id(&prop, "e.decl");
        let e_th_id = staged_id(&prop, "e.th");
        let e_extra_id = staged_id(&prop, "e.extra");

        // 2. Desktop review queue surfaces `origin_draft` provenance on the pending proposal.
        let queue = list_queue(&fx.root, INV, mathscape_domain::DisplayLang::Zh).unwrap();
        let pending_view = queue
            .items
            .iter()
            .find(|item| item.change_set_id == cs_id)
            .expect("proposal in queue");
        assert_eq!(
            pending_view.origin_draft.as_ref().unwrap().claim_id,
            claim.claim_id
        );

        // 3. Learner directly amends a SUBSTANTIVE field (`declaration.statement`) on `e.decl`
        //    and previews: `substantive_changed` is true.
        let mut edited_decl = prop["staged_ids"]
            .as_object()
            .map(|_| {
                pending_view.proposal["proposed_objects"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|o| o["local_ref"] == "e.decl")
                    .unwrap()
                    .clone()
            })
            .unwrap();
        edited_decl["payload"]["declaration"]["statement"]["text"] =
            json!("$\\sum_{n\\ge 0} (2x)^n = 1/(1-2x)$ for $x \\ne 1/2$");
        let sel_v1 = ChangeSetSelection {
            change_set_id: cs_id.clone(),
            version: 1,
            proposal_fingerprint: pending_view.proposal_fingerprint.clone(),
        };
        let prev = preview_amend_item(
            &fx.root,
            INV,
            sel_v1.clone(),
            "e.decl".into(),
            edited_decl.clone(),
        )
        .unwrap();
        assert_eq!(prev.status, "staged");
        assert!(prev.substantive_changed);
        let am_rcpt = amend_item(
            &fx.root,
            INV,
            sel_v1,
            "e.decl".into(),
            edited_decl,
            Some("我猜只要分母不为 0 就行".into()),
        )
        .unwrap();
        assert_eq!(am_rcpt.version, 2);
        assert!(am_rcpt.substantive_changed);

        // 4. Learner partially accepts ONLY `e.decl` (+ required `e.th`), leaving `e.extra` split to v3.
        let sel_v2 = ChangeSetSelection {
            change_set_id: cs_id.clone(),
            version: 2,
            proposal_fingerprint: am_rcpt.proposal_fingerprint.clone(),
        };
        let item_plan = plan_items(&fx.root, INV, sel_v2.clone(), vec!["e.decl".into()]).unwrap();
        let item_rcpt = accept_items(
            &fx.root,
            INV,
            sel_v2,
            vec!["e.decl".into()],
            item_plan.base_commit,
            item_plan.plan_fingerprint,
        )
        .unwrap();
        assert_eq!(item_rcpt.split_version, Some(3));
        let decl_rev = item_rcpt
            .receipt
            .objects
            .iter()
            .find(|o| o.object_id == e_decl_id)
            .unwrap()
            .current_revision
            .clone();

        // WorkingClaim promoted atomically with `e.th` + `e.decl` (NOT `e.extra` yet),
        // and split v3 preserves `origin_draft` provenance!
        let store = open_store(&fx.root).unwrap();
        let promoted = store.get_working_claim(&claim.claim_id).unwrap().unwrap();
        assert_eq!(promoted.status, WorkingClaimStatus::Promoted);
        assert!(!promoted.is_active);
        assert!(promoted.promoted_object_ids.contains(&e_th_id));
        assert!(promoted.promoted_object_ids.contains(&e_decl_id));
        assert!(!promoted.promoted_object_ids.contains(&e_extra_id));

        let queue_after_split =
            list_queue(&fx.root, INV, mathscape_domain::DisplayLang::Zh).unwrap();
        let split_view = queue_after_split
            .items
            .iter()
            .find(|item| item.change_set_id == cs_id && item.version == 3)
            .expect("split v3 staged");
        assert_eq!(
            split_view.origin_draft.as_ref().unwrap().claim_id,
            claim.claim_id
        );

        // 5. `e.decl` is marked `pending_agent_review` and surfaced once in `mathscape.review_delta`.
        let state_dir = fx.root.join("review-delta-c2");
        let (note, cursor) =
            crate::review_delta::build_note(&store, INV, &state_dir, "d1").expect("delta expected");
        let json_start = note.text.find('{').expect("review_delta json payload");
        let delta_payload: Value = serde_json::from_str(&note.text[json_start..]).unwrap();
        let pending_reviews = delta_payload["pending_agent_reviews"]
            .as_array()
            .expect("pending_agent_reviews array");
        assert_eq!(pending_reviews.len(), 1, "{delta_payload}");
        assert_eq!(pending_reviews[0]["object_id"], json!(e_decl_id));
        assert_eq!(pending_reviews[0]["expected_revision"], json!(decl_rev));
        assert!(note.text.contains(&claim.claim_id), "{}", note.text);
        crate::review_delta::save_cursor(&state_dir, "d1", &cursor);
        assert!(crate::review_delta::build_note(&store, INV, &state_dir, "d1").is_none());

        // Map ownership on `e.decl` shows `origin_draft` + `pending_agent_review`.
        let own1 = store.map_object_ownership(&e_decl_id).unwrap().unwrap();
        assert_eq!(own1.origin_draft.as_ref().unwrap().claim_id, claim.claim_id);
        assert_eq!(
            own1.agent_review.as_ref().unwrap().status,
            REVIEW_STATUS_PENDING
        );
        drop(store);

        // 6. Agent runs MCP `review.record_verdict(counterexample_warning)` -> attaches warning without
        //    mutating `map_objects`; learner acknowledges "keep with warning"; later `confirmed` clears it.
        let mcp = McpServer::new(
            McpWorkspace::open(&fx.root)
                .unwrap()
                .with_round(Some("r-c2-review".into()))
                .with_investigation(Some(INV.into())),
        );
        let warn_resp = mcp
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": {
                    "name": tools::REVIEW_RECORD_VERDICT,
                    "arguments": {
                        "object_id": e_decl_id,
                        "expected_revision": decl_rev,
                        "verdict": "counterexample_warning",
                        "counterexample_summary": "取 x = 1 时左边 1+2+4+… 发散，而右边为 -1",
                        "evidence_ref": "mathscape:sage-receipt/c2-e2e-ce"
                    }
                }
            }))
            .unwrap();
        assert!(!warn_resp["result"]["isError"].as_bool().unwrap_or(true));
        assert_eq!(
            warn_resp["result"]["structuredContent"]["review"]["status"],
            REVIEW_STATUS_COUNTEREXAMPLE
        );

        let mut store = open_store(&fx.root).unwrap();
        let ack = store
            .acknowledge_object_review_warning(&e_decl_id, ACTOR)
            .unwrap();
        assert!(ack.user_acknowledged);
        let own2 = store.map_object_ownership(&e_decl_id).unwrap().unwrap();
        assert_eq!(
            own2.agent_review.as_ref().unwrap().status,
            REVIEW_STATUS_COUNTEREXAMPLE
        );
        assert!(own2.agent_review.as_ref().unwrap().user_acknowledged);
        drop(store);

        let ok_resp = mcp
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 11,
                "method": "tools/call",
                "params": {
                    "name": tools::REVIEW_RECORD_VERDICT,
                    "arguments": {
                        "object_id": e_decl_id,
                        "expected_revision": decl_rev,
                        "verdict": "confirmed",
                        "note": "改回严格收敛域后通过复核"
                    }
                }
            }))
            .unwrap();
        assert!(!ok_resp["result"]["isError"].as_bool().unwrap_or(true));
        let store = open_store(&fx.root).unwrap();
        let own3 = store.map_object_ownership(&e_decl_id).unwrap().unwrap();
        assert_eq!(
            own3.agent_review.as_ref().unwrap().status,
            REVIEW_STATUS_CONFIRMED
        );
    }
}
