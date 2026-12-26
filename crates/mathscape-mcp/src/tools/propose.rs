//! Phase2-0 source-layer proposal tools.
//!
//! `propose_changes` validates source-unit and source-relation operations with
//! the existing pure map planner, then persists only an auditable candidate.
//! `get_change_set` reads that candidate back and `list_change_sets` lists the
//! investigation's change sets (so a later round can revise one with
//! `supersedes`); none of them mutates the map.
//!
//! Investigation identity is server-owned: a round is bound to exactly one
//! investigation (`investigation_rounds`), and a sandbox session is one
//! investigation (`sandbox:{session}`); dialogue threads are metadata only.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::Utc;
use mathscape_agent::{ToolError, ToolErrorCode, ToolStatus};
use mathscape_domain::{
    ActorRef, ByteRange, LayoutKind, MapEditSnapshot, MarkdownBlock, MarkdownLocator,
    PageCoordinate, SourceRelationChanges, SourceRelationDraft, SourceSpan, SourceSpanDraft,
    SourceUnitChanges, SourceUnitDraft, SpanGranularity, StableId, TextByteRange,
    UserChangeOperation, UserChangeRequest,
};
use mathscape_orchestrator::change_set_plan::{
    ChangeSetKey, ClosureError, StagedChangeSet, combined_operations, staged_dependency_closure,
};
use mathscape_orchestrator::map_edit::plan_map_change_over_head;
use mathscape_orchestrator::{
    PAGE_MARKER_STRUCTURAL_KIND, anchor_markdown, locate_quote, markdown_span_id, page_marker_id,
    quote_matches_range, render_effective_slice, source_text_hash, valid_temp_id,
};
use mathscape_store_sqlite::{
    ChangeSetDependency, PendingChangeSet, ProposedChangeRecord, SqliteArtifactStore,
    SqliteStoreError,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

mod semantic;

use super::errata::{LoadedErrata, load_active_errata_from_store};
use super::{GET_CHANGE_SET, LIST_CHANGE_SETS, PROPOSE_CHANGES};
use crate::McpWorkspace;
use crate::investigation::staged_change_sets;

const MAX_REQUEST_ID_CHARS: usize = 128;
const MAX_RATIONALE_CHARS: usize = 4000;
const MAX_ITEMS: usize = 1000;
const MAX_SERVES: usize = 16;
const MAX_SNAPSHOT_BYTES: u64 = 16 * 1024 * 1024;
/// Upper bound of one SourceSpan's `md_byte_range`, in bytes. A chapter is
/// not one span: split it by problem or paragraph (`span_too_long`).
pub(super) const MAX_SPAN_BYTES: u64 = 4 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ProposeArgs {
    request_id: String,
    #[serde(default)]
    supersedes: Option<Supersedes>,
    rationale: String,
    /// The one shared object (or section unit) this change set is about
    /// (`local_ref`, `$new:local_ref` or an existing id). Review-page title.
    #[serde(default)]
    target_object: Option<String>,
    /// Inquiry ids this change set serves, or `"exploration"`
    /// (docs/proposals/inquiry-anchored-learning-map-v0.1.md §2.3). Omitted
    /// from the fingerprints when absent so older proposals keep theirs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    serves: Option<Value>,
    /// Participatory working claim id (`mathscape:working-claim/...`) this
    /// change set was compiled from (C2: participatory-subgraph-v0.1.md §4.6).
    /// Omitted from fingerprints when absent so older proposals keep theirs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin_draft_id: Option<String>,
    #[serde(default)]
    existing_refs: Vec<ExistingRef>,
    #[serde(default)]
    proposed_objects: Vec<ProposedObject>,
    #[serde(default)]
    proposed_relations: Vec<ProposedRelation>,
    #[serde(default)]
    unresolved: Vec<Value>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Supersedes {
    change_set_id: String,
    version: i64,
    proposal_fingerprint: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ExistingRef {
    id: String,
    revision: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ProposedObject {
    local_ref: String,
    kind: String,
    op: String,
    #[serde(default)]
    payload: Option<Value>,
    #[serde(default)]
    target_id: Option<String>,
    #[serde(default)]
    expected_revision: Option<String>,
    #[serde(default)]
    changes: Option<Value>,
    #[serde(default)]
    evidence: Vec<Value>,
    #[serde(default)]
    debts: Vec<Value>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SourceSpanInput {
    artifact_id: String,
    md_byte_range: ByteRangeInput,
    granularity: SpanGranularity,
    quote: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ByteRangeInput {
    pub(super) start: u64,
    pub(super) end: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ProposedRelation {
    local_ref: String,
    kind: String,
    op: String,
    #[serde(default)]
    relation: Option<mathscape_domain::DiscoveryRelationKind>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    evidence_spans: Vec<String>,
    #[serde(default)]
    target_id: Option<String>,
    #[serde(default)]
    expected_revision: Option<String>,
    #[serde(default)]
    changes: Option<Value>,
    #[serde(default)]
    debts: Vec<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    Error,
    Warn,
    Info,
}

#[derive(Clone, Debug)]
pub(super) struct Diagnostic {
    level: Level,
    pub(super) code: String,
    pub(super) message: String,
    local_ref: Option<String>,
    /// The map object the problem is about, when it is one (planner
    /// diagnostics carry the object id; local items carry `local_ref`).
    target_id: Option<String>,
}

impl Diagnostic {
    fn error(code: &str, message: impl Into<String>, local_ref: Option<&str>) -> Self {
        Self::with_level(Level::Error, code, message, local_ref)
    }

    fn with_level(
        level: Level,
        code: &str,
        message: impl Into<String>,
        local_ref: Option<&str>,
    ) -> Self {
        Self {
            level,
            code: code.to_owned(),
            message: message.into(),
            local_ref: local_ref.map(str::to_owned),
            target_id: None,
        }
    }

    fn is_error(&self) -> bool {
        self.level == Level::Error
    }
}

pub(super) fn definition() -> Value {
    json!({
        "name": PROPOSE_CHANGES,
        "description": "Validate and persist a Phase2 proposal. It supports immutable source_span creation, source_unit/source_relation create/edit (source_unit accepts optional addressable local_references[] with unique ref_id; unresolved/candidate/ambiguous/broken references never project as cites edges), source_relation retire (the only source-layer retire: op retire with target_id and expected_revision, in proposed_relations or proposed_objects; source_relation create/edit only go in proposed_relations), and the semantic, representation, proof-local, evidence/adapter & R/D/T/X deduction layer (docs/semantic-write-contract.md): semantic_entity (concept, declaration, theory, problem_schema, mathematical_object, proof, method_pattern — declarations and problem_schemas may carry cohesive guards, guard_partition, branches with is_degenerate, and exclusions with optional evidence_refs; mathematical_object requires canonical_type plus defining_declaration or defining_properties; proof requires target_declaration pointing to a shared declaration plus non-empty outline_steps, transition_refs, or inference_refs, and may bind immutable root_state plus editable transition_refs / terminal_state_refs / inference_refs / formal_evidence_refs with server-derived structural_completeness = outline_only | transition_partial | transition_closed; method_pattern requires applicability_guards, input_contract, output_contract, and non-empty instance_refs, with optional trigger_cues retrieval hints, editable macro_refs, and server-derived promotion_status), alignment (source may be a source_unit, expression_candidate, semantic_entity, or addressable local symbol {dialect_scope, symbol_id}; optional target_branches, E-H1 target_guards, theory_adapter, evidence_refs; requires evidence_spans or evidence_refs), debt (attached_to covers alignment, semantic_entity, representation_core, representation_binding, proof-local kinds, evidence, theory_adapter, operational_profile, inference, transport, macro, and source_unit; failure_mode accepts theorem|statement|route|step|branch|transport), dialect_scope (with optional parent_scope inheritance checked for scope_cycle, conventions, and addressable local_symbols[] with scope-unique symbol_id derived when omitted), representation_core (shared R immutable carrier & binders plus operations, optional default_profile), representation_binding (binds a dialect_scope to a representation_core via symbol_map with optional E-H3 symbol_id, optional theory_adapter, operational_profile, and evidence_refs; requires evidence_spans or evidence_refs), proof_context (immutable create/retire delta with parent_context, dialect_scope, introduced_locals, embedded introduced_assumptions with unique assumption_id, and discharged_assumptions; server computes effective_context_hash), proof_state (immutable create/retire binding context + state_kind open|closed + goals expression candidates), proof_transition (create/edit/retire step linking input_states to output_states with operator_label, used_assumptions checked against every input state's ancestor context, optional E-H3 instantiations, optional transport_ref {transport, direction, reverse_transport} checked for unidirectional_transport_reversal, and optional evidence_refs), expression_candidate (create/edit/retire surface_latex scoped to dialect_scope and optional proof_context; candidate_status parsed|disambiguated|rejected — typechecked is server-only), evidence (create/edit/retire bridging source_quote, computation [requires local sage_receipt], counterexample [requires refutation_scope, witness_summary, optional E-H1 broken_guards], llm_analysis [non-proof summary], typecheck / kernel_certificate [requires checked local lean_receipt]; parser_output and human_review are forbidden), operational_profile (create/edit/retire granularity L0|L1|L2|custom & cost/audience profile of one representation_core), theory_adapter (create/edit/retire reusable adapter from dialect_scope or theory to target_theory; directionality one_way|partial_bidirectional|bidirectional; bidirectional with lost_information requires inverse_guards; requires symbol_map or assumption_map), inference (D: create/edit/retire fixed-representation AND-hyperedge with immutable representation, conclusion, premises, aggregation=AND; search direction goal_to_premises, certificate direction premises_to_goal; level tactic_level|kernel_level|macro_level; macro_level requires macro_ref; rejects self_cyclic_inference, cross_representation_inference, and inference_expansion_cycle; server derives certification_status = candidate|certified), transport (T: create/edit/retire cross-representation contract between distinct source_representation and target_representation with immutable transport_tier goal_reduction|embedding|equivalence|theory_morphism|heuristic_analogy; equivalence requires reverse_map; preconditions guards, exclusions, rebuild/reverse_evidence_refs, witness_transitions; server derives verification_status = unverified_candidate|computation_checked|verified), and macro (X: create/edit/retire expandable reusable macro with immutable extension_kind, parameters, contract; requires expansion_refs [{kind,id}] or trust_boundary_note with evidence_refs; optional E-H2 trigger_cues and value_notes; rejects unexpandable_macro and macro_cycle; server derives validity = unverified|open_debt|verified and read-time reuse_sites), plus retire of semantic objects (op retire with target_id and expected_revision). The 12 system-issued ingestion/parse/diagnostic kinds are rejected with forbidden_system_kind. Theories are flat topic shelves (search existing/staged ones with workspace.search kinds=[\"theory\"] before creating one; give aliases and topic-level names without concrete formulas; home_theory on non-theory entities can be edited later to reorganize). Search existing/staged representations, transports, and macros with workspace.search kinds=[\"representation_core\"], [\"transport\"], or [\"macro\"]. It returns staged or blocked and never changes the accepted map; accepting later only writes to the map and never raises trust. Semantic payloads reference new items as $new:<local_ref> (or $new:<local_ref>#sym/<sid> for fragment refs). Never set trust or server-authored fields (promotion_status, structural_completeness, effective_context_hash, effective_assumptions, typed_ast_artifact, typecheck_evidence, verification_tag, certification_status, verification_status, validity, reuse_sites); alignment / representation_binding status at most partially_aligned / disputed / incompatible (reviewed and accepted are user actions; there is no same_as); debt status at most claimed_paid (with paid_by); mathlib_baseline.status always unchecked (confirmed / not_found are written by the server re-check); expression_candidate.candidate_status never typechecked. Set target_object to the one shared object, representation_core or section unit the change set is about. Only deterministic checks block; warn / info diagnostics are review items for the user. A source_span payload is {artifact_id, md_byte_range, granularity, quote}: quote is the full text of that range, the range is at most 4096 bytes (span_too_long; split a chapter by problem or paragraph), and material.locate returns a range that passes the quote check. Use granularity page when material.locate returned a page (page_granularity_available true); inline records no page, so never claim a page number for an inline span. To revise an earlier proposal of this investigation, pass the supersedes object from list_change_sets; without it a new change set is created. Problems of existing workspace objects this proposal does not touch are warn head_integrity and never block. Requires a bound round token.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "request_id": { "type": "string", "minLength": 1, "maxLength": MAX_REQUEST_ID_CHARS },
                "supersedes": {
                    "type": "object",
                    "properties": {
                        "change_set_id": { "type": "string" },
                        "version": { "type": "integer", "minimum": 1 },
                        "proposal_fingerprint": { "type": "string" }
                    },
                    "required": ["change_set_id", "version", "proposal_fingerprint"],
                    "additionalProperties": false
                },
                "rationale": { "type": "string", "minLength": 1, "maxLength": MAX_RATIONALE_CHARS },
                "target_object": { "type": "string", "minLength": 1 },
                "serves": {
                    "description": "The user's inquiries this change set serves (ids from inquiry.list), or \"exploration\" when it serves none yet; an exploration is recorded so the user can attach it to a question later.",
                    "oneOf": [
                        { "type": "array", "items": { "type": "string", "minLength": 1 }, "minItems": 1, "maxItems": MAX_SERVES },
                        { "type": "string", "enum": ["exploration"] }
                    ]
                },
                "origin_draft_id": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": MAX_REQUEST_ID_CHARS,
                    "description": "Optional participatory working claim id (`mathscape:working-claim/...`) that this change set compiles into formal EMIR objects (C2). When accepted (fully or partially), links accepted map objects back to the claim and transitions the claim to `promoted`."
                },
                "existing_refs": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": { "id": { "type": "string" }, "revision": { "type": "string" } },
                        "required": ["id", "revision"],
                        "additionalProperties": false
                    }
                },
                "proposed_objects": { "type": "array", "items": { "type": "object" }, "maxItems": MAX_ITEMS },
                "proposed_relations": { "type": "array", "items": { "type": "object" }, "maxItems": MAX_ITEMS },
                "unresolved": { "type": "array", "items": {} }
            },
            "required": ["request_id", "rationale"],
            "additionalProperties": false
        }
    })
}

pub(super) fn get_definition() -> Value {
    json!({
        "name": GET_CHANGE_SET,
        "description": "Read a Phase2 change set belonging to the current investigation. It returns normalized proposal text, version states, debts and diagnostics without changing anything.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "change_set_id": { "type": "string", "minLength": 1 },
                "version": { "type": "integer", "minimum": 1 }
            },
            "required": ["change_set_id"],
            "additionalProperties": false
        }
    })
}

pub(super) fn list_definition() -> Value {
    json!({
        "name": LIST_CHANGE_SETS,
        "description": "List the Phase2 change sets of the current investigation (this sandbox session only), newest first. Each entry has change_set_id, request_id, a short title, the active version with its state, proposal_fingerprint and blocking diagnostic codes, plus every version's state. When the active version is staged or blocked, `supersedes` is ready to pass to propose_changes to revise it as the next version of the same change set. Read-only.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "pending_only": { "type": "boolean", "description": "Only change sets whose active version is staged or blocked." },
                "limit": { "type": "integer", "minimum": 1, "maximum": MAX_LIST_CHANGE_SETS }
            },
            "additionalProperties": false
        }
    })
}

pub(super) fn propose_annotations() -> Value {
    json!({
        "readOnlyHint": false,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false
    })
}

pub(super) fn get_annotations() -> Value {
    json!({
        "readOnlyHint": true,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false
    })
}

pub(super) fn propose(workspace: &McpWorkspace, arguments: Value) -> Result<Value, ToolError> {
    let mut args: ProposeArgs = super::parse_args(arguments)?;
    normalize_relation_retires(&mut args);
    let round = required_round(workspace)?;
    validate_basic_args(&args)?;
    let request_fingerprint = request_fingerprint(&args)?;
    let mut store = workspace.store()?;
    let investigation_id = bind_investigation(workspace, &mut store, &round)?;
    if store.round_has_pending_question(&round).map_err(internal)? {
        return Err(ToolError::new(
            ToolErrorCode::Forbidden,
            "cannot call propose_changes in the same round after user.ask; end the turn and wait for the user's answer",
        )
        .with_details(json!({ "reason": "awaiting_user" })));
    }

    if let Some(existing) = store
        .proposed_change_by_request(&investigation_id, &args.request_id)
        .map_err(internal)?
    {
        if existing.request_fingerprint == request_fingerprint {
            return Ok(existing.result);
        }
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            "request_id was already used with different proposal content",
        )
        .with_details(json!({ "reason": "idempotency_conflict" })));
    }

    let evaluated = evaluate_proposal(
        workspace,
        &store,
        &investigation_id,
        &round,
        agent_actor(workspace),
        agent_actor(workspace),
        args,
        true,
    )?;
    store
        .insert_proposed_change(
            &evaluated.record,
            evaluated.supersedes_version,
            &evaluated.dependencies,
        )
        .map_err(|error| match error {
            SqliteStoreError::ChangeSetConflict(message) => {
                ToolError::new(ToolErrorCode::InvalidArg, message)
                    .with_details(json!({ "reason": "supersede_conflict" }))
            }
            other => internal(other),
        })?;
    Ok(evaluated.record.result)
}

/// Output of running the shared `propose_changes` compilation & validation pipeline
/// on a user-amended staged proposal (R4 / Slice 5) without persisting it.
pub struct ValidatedAmendment {
    pub record: ProposedChangeRecord,
    pub dependencies: Vec<ChangeSetDependency>,
    pub blocked: bool,
    pub diagnostics: Vec<Value>,
}

/// Runs the exact `propose_changes` precheck, dependency resolution, span check,
/// evidence receipt verification, and pure map planner on a user-amended proposal
/// candidate (`proposed_by = "user:amend"`). Read-only: callers persist via
/// `SqliteArtifactStore::amend_change_set_version` only when `!blocked`.
pub fn validate_proposal_amendment(
    workspace_root: &std::path::Path,
    investigation_id: &str,
    round_id: &str,
    actor_name: &str,
    proposal_value: Value,
) -> Result<ValidatedAmendment, ToolError> {
    let workspace = McpWorkspace::open(workspace_root).map_err(internal)?;
    let store = workspace.store()?;
    let mut args: ProposeArgs = super::parse_args(proposal_value)?;
    normalize_relation_retires(&mut args);
    validate_basic_args(&args)?;
    let evaluated = evaluate_proposal(
        &workspace,
        &store,
        investigation_id,
        round_id,
        actor_name,
        mathscape_orchestrator::review_atoms::USER_AMEND_ACTOR,
        args,
        false,
    )?;
    Ok(ValidatedAmendment {
        blocked: evaluated.blocked,
        diagnostics: evaluated.diagnostics,
        record: evaluated.record,
        dependencies: evaluated.dependencies,
    })
}

struct EvaluatedProposal {
    record: ProposedChangeRecord,
    supersedes_version: Option<i64>,
    dependencies: Vec<ChangeSetDependency>,
    blocked: bool,
    diagnostics: Vec<Value>,
}

#[allow(clippy::too_many_arguments)]
fn evaluate_proposal(
    workspace: &McpWorkspace,
    store: &SqliteArtifactStore,
    investigation_id: &str,
    round: &str,
    planner_actor: &str,
    proposed_by: &str,
    args: ProposeArgs,
    check_user_overrides: bool,
) -> Result<EvaluatedProposal, ToolError> {
    let proposal_fingerprint = proposal_fingerprint(&args)?;
    let request_fingerprint = request_fingerprint(&args)?;
    let (change_set_id, version, supersedes_version) =
        resolve_version(store, investigation_id, &args)?;
    let ids = allocate_ids(&change_set_id, &args)?;
    let actor = ActorRef::parse(planner_actor).map_err(internal)?;
    let snapshot = store.map_edit_snapshot().map_err(internal)?;
    let base_commit = snapshot.base_commit.clone();
    let versions = store
        .list_change_set_versions(investigation_id)
        .map_err(internal)?;

    let mut diagnostics = validate_refs(&args.existing_refs);
    diagnostics.extend(compile_diagnostics(&args, &ids));
    for object in args
        .proposed_objects
        .iter()
        .filter(|object| semantic::is_semantic(&object.kind))
    {
        diagnostics.extend(semantic::precheck(object, &snapshot));
    }
    diagnostics.extend(relation_retire_target_diagnostics(&args, &snapshot));
    let (dependencies, dependency_diagnostics) = resolve_staged_dependencies(
        &versions,
        &snapshot,
        investigation_id,
        &change_set_id,
        version,
        &args,
        &ids,
    );
    diagnostics.extend(dependency_diagnostics);
    let (span_drafts, span_diagnostics) =
        materialize_span_drafts(workspace, store, &snapshot, &args, &ids);
    diagnostics.extend(span_diagnostics);
    diagnostics.extend(verify_evidence_receipts(workspace, &args));
    diagnostics.extend(section_anchor_diagnostics(&args));
    diagnostics.extend(serves_diagnostics(&args, store)?);
    diagnostics.extend(origin_draft_diagnostics(&args, store, &change_set_id)?);
    if check_user_overrides {
        diagnostics.extend(user_amendment_override_diagnostics(
            store, &versions, &args, &ids,
        )?);
    }

    let operations = if !has_errors(&diagnostics) {
        match compile_operations(&args, &ids, &span_drafts) {
            Ok(operations) => operations,
            Err(error) => {
                diagnostics.push(Diagnostic::error("invalid_operation", error, None));
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };
    let compiled_operations = serde_json::to_value(&operations).map_err(internal)?;

    if !has_errors(&diagnostics) {
        // Plan against the accepted head plus the full not-yet-accepted
        // dependency closure, in topological order.
        let mut sets = staged_change_sets(&versions);
        let own_key: ChangeSetKey = (change_set_id.clone(), version);
        sets.push(StagedChangeSet {
            change_set_id: change_set_id.clone(),
            version,
            state: "staged".into(),
            operations: operations.clone(),
            depends_on: dependencies
                .iter()
                .map(|dep| (dep.depends_on_change_set_id.clone(), dep.depends_on_version))
                .collect(),
        });
        match staged_dependency_closure(&sets, std::slice::from_ref(&own_key)) {
            Ok(closure) if closure.iter().any(|set| set.change_set_id == change_set_id) => {
                diagnostics.push(Diagnostic::error(
                    "change_set_dependency_cycle",
                    "依赖闭包回到了本 change set 的旧版本（替换形成环）",
                    None,
                ));
            }
            Ok(closure) => {
                let request = UserChangeRequest {
                    request_id: request_id_for_planner(round, &args.request_id),
                    base_commit: base_commit.clone(),
                    reason: args.rationale.clone(),
                    operations: combined_operations(closure, &operations),
                };
                let planned = plan_map_change_over_head(&snapshot, &request, &actor);
                if planned.impact.diagnostics.is_empty() {
                    diagnostics.extend(semantic::review_diagnostics(
                        &snapshot,
                        &planned.changed_objects,
                        &args,
                        &ids,
                    ));
                }
                diagnostics.extend(planned.impact.diagnostics.into_iter().map(|diagnostic| {
                    let target_id = diagnostic.object_id.filter(|id| !id.is_empty());
                    Diagnostic {
                        level: Level::Error,
                        local_ref: reverse_lookup(&ids, target_id.as_deref()),
                        target_id,
                        code: diagnostic.code,
                        message: diagnostic.message,
                    }
                }));
                // Problems that already exist in the head on objects this
                // proposal and its dependencies do not touch never block it.
                diagnostics.extend(planned.impact.head_issues.into_iter().map(|diagnostic| {
                    let target = diagnostic.object_id.unwrap_or_default();
                    Diagnostic {
                        level: Level::Warn,
                        code: "head_integrity".into(),
                        message: format!(
                            "工作区已有对象 {target} 存在问题（{}：{}）；与本提案无关，不阻塞",
                            diagnostic.code, diagnostic.message
                        ),
                        local_ref: None,
                        target_id: Some(target),
                    }
                }));
            }
            Err(error) => diagnostics.push(closure_diagnostic(&error)),
        }
    }

    let agent_debts = collect_agent_debts(&args);
    let mut debts = diagnostics
        .iter()
        .filter(|item| item.is_error())
        .map(|item| {
            json!({
                "debt_id": format!("validation:{}", item.code),
                "kind": "validation",
                "code": item.code,
                "local_ref": item.local_ref,
                "target_id": item.target_id,
                "message": item.message
            })
        })
        .collect::<Vec<_>>();
    debts.extend(
        args.unresolved
            .iter()
            .map(|item| json!({ "kind": "unresolved", "value": item })),
    );
    debts.extend(agent_debts);
    let blocked = has_errors(&diagnostics);
    let status = if blocked {
        ToolStatus::Blocked
    } else {
        ToolStatus::Staged
    };
    let diagnostic_values = diagnostics.iter().map(diagnostic_value).collect::<Vec<_>>();
    let mut result = json!({
        "status": status,
        "investigation_id": investigation_id,
        "change_set_id": change_set_id,
        "version": version,
        "proposal_fingerprint": proposal_fingerprint,
        "serves": args.serves.clone().unwrap_or_else(|| json!("exploration")),
        "base_commit": base_commit,
        "staged_ids": if blocked { Value::Null } else { json!(ids) },
        "debts": debts,
        "diagnostics": diagnostic_values,
        "compiled_operations": compiled_operations,
        "supersedes": args.supersedes.as_ref().map(|s| json!({
            "change_set_id": s.change_set_id,
            "version": s.version
        })),
        "dependencies": dependencies.iter().map(|dependency| json!({
            "change_set_id": dependency.depends_on_change_set_id,
            "version": dependency.depends_on_version,
            "referenced_ids": dependency.referenced_ids
        })).collect::<Vec<_>>()
    });
    if let Some(ref draft_id) = args.origin_draft_id
        && let Some(obj) = result.as_object_mut()
    {
        obj.insert("origin_draft_id".into(), json!(draft_id));
    }
    let record = ProposedChangeRecord {
        change_set_id,
        version,
        investigation_id: investigation_id.to_owned(),
        round_id: round.to_owned(),
        generation: round.to_owned(),
        request_id: args.request_id.clone(),
        request_fingerprint,
        proposal: serde_json::to_value(&args).map_err(internal)?,
        result,
        state: if blocked { "blocked" } else { "staged" }.to_owned(),
        base_commit,
        created_at: Utc::now().to_rfc3339(),
        proposed_by: proposed_by.to_owned(),
    };
    Ok(EvaluatedProposal {
        record,
        supersedes_version,
        dependencies,
        blocked,
        diagnostics: diagnostic_values,
    })
}

/// D18 soft warning (`warn: overrides_user_amendment`): flags Agent proposals that
/// overwrite, revert, or drop fields previously amended directly by the user —
/// both when superseding a staged user-amended version and when editing/retiring
/// an already-accepted object carrying user amendments.
fn user_amendment_override_diagnostics(
    store: &SqliteArtifactStore,
    versions: &[PendingChangeSet],
    args: &ProposeArgs,
    ids: &BTreeMap<String, String>,
) -> Result<Vec<Diagnostic>, ToolError> {
    let mut out = Vec::new();
    let mut warned_pairs = BTreeSet::<(Option<String>, String)>::new();

    // Path A: superseding a staged change set that carries accumulated `user_amendments`.
    if let Some(sup) = &args.supersedes
        && let Some(prev) = versions.iter().find(|v| {
            v.record.change_set_id == sup.change_set_id && v.record.version == sup.version
        })
        && let Some(user_amendments) = prev
            .record
            .result
            .get("user_amendments")
            .and_then(Value::as_object)
    {
        for (object_id, amend) in user_amendments {
            let prev_ref = amend.get("local_ref").and_then(Value::as_str).unwrap_or("");
            let diffs = amend
                .get("diffs")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            if diffs.is_empty() {
                continue;
            }
            let matched_obj = args.proposed_objects.iter().find(|o| {
                o.local_ref == prev_ref
                    || ids.get(&o.local_ref).map(String::as_str) == Some(object_id.as_str())
                    || o.target_id.as_deref() == Some(object_id.as_str())
            });
            let matched_rel = if matched_obj.is_none() {
                args.proposed_relations.iter().find(|r| {
                    r.local_ref == prev_ref
                        || ids.get(&r.local_ref).map(String::as_str) == Some(object_id.as_str())
                        || r.target_id.as_deref() == Some(object_id.as_str())
                })
            } else {
                None
            };
            if matched_obj.is_none() && matched_rel.is_none() {
                if warned_pairs.insert((None, object_id.clone())) {
                    out.push(Diagnostic {
                        level: Level::Warn,
                        code: "overrides_user_amendment".into(),
                        message: format!(
                            "替换版本移除了用户此前手动修改过的条目 {prev_ref}（{object_id}）；按 D18 推翻用户修改前须先通过 user.ask 说明理由并征询确认"
                        ),
                        local_ref: None,
                        target_id: Some(object_id.clone()),
                    });
                }
                continue;
            }
            let (item_local_ref, item_val) = if let Some(o) = matched_obj {
                (
                    o.local_ref.clone(),
                    serde_json::to_value(o).unwrap_or(Value::Null),
                )
            } else {
                let r = matched_rel.unwrap();
                (
                    r.local_ref.clone(),
                    serde_json::to_value(r).unwrap_or(Value::Null),
                )
            };
            let mut overridden = Vec::<String>::new();
            for diff in diffs {
                let Some(field) = diff.get("field").and_then(Value::as_str) else {
                    continue;
                };
                let user_after = diff.get("after").unwrap_or(&Value::Null);
                let new_val = extract_item_field(&item_val, matched_rel.is_some(), field);
                if canonical_json(&new_val) != canonical_json(user_after) {
                    overridden.push(field.to_owned());
                }
            }
            if !overridden.is_empty()
                && warned_pairs.insert((Some(item_local_ref.clone()), object_id.clone()))
            {
                out.push(Diagnostic {
                    level: Level::Warn,
                    code: "overrides_user_amendment".into(),
                    message: format!(
                        "替换版本覆盖了用户在 {prev_ref} 上手动修改过的字段（{}）；按 D18 推翻用户修改前须先通过 user.ask 说明理由并征询确认",
                        overridden.join("、")
                    ),
                    local_ref: Some(item_local_ref),
                    target_id: Some(object_id.clone()),
                });
            }
        }
    }

    // Path B: editing or retiring an already-accepted object that carries user amendments.
    let accepted = store.user_amended_accepted_objects().map_err(internal)?;
    if !accepted.is_empty() {
        for obj in &args.proposed_objects {
            if !matches!(obj.op.as_str(), "edit" | "retire") {
                continue;
            }
            let Some(tid) = obj.target_id.as_deref() else {
                continue;
            };
            let Some(rec) = accepted.get(tid) else {
                continue;
            };
            check_accepted_override(
                &obj.local_ref,
                &obj.op,
                obj.changes.as_ref(),
                rec,
                &mut warned_pairs,
                &mut out,
            );
        }
        for rel in &args.proposed_relations {
            if !matches!(rel.op.as_str(), "edit" | "retire") {
                continue;
            }
            let Some(tid) = rel.target_id.as_deref() else {
                continue;
            };
            let Some(rec) = accepted.get(tid) else {
                continue;
            };
            check_accepted_override(
                &rel.local_ref,
                &rel.op,
                rel.changes.as_ref(),
                rec,
                &mut warned_pairs,
                &mut out,
            );
        }
    }

    Ok(out)
}

fn check_accepted_override(
    local_ref: &str,
    op: &str,
    changes: Option<&Value>,
    rec: &mathscape_store_sqlite::AcceptedUserAmendment,
    warned: &mut BTreeSet<(Option<String>, String)>,
    out: &mut Vec<Diagnostic>,
) {
    if op == "retire" {
        if warned.insert((Some(local_ref.to_owned()), rec.object_id.clone())) {
            out.push(Diagnostic {
                level: Level::Warn,
                code: "overrides_user_amendment".into(),
                message: format!(
                    "拟退役的对象 {} 包含用户此前手动修改的字段（{}）；按 D18 推翻用户修改前须先通过 user.ask 说明理由并征询确认",
                    rec.object_id,
                    rec.amended_fields.join("、")
                ),
                local_ref: Some(local_ref.to_owned()),
                target_id: Some(rec.object_id.clone()),
            });
        }
        return;
    }
    let Some(map) = changes.and_then(Value::as_object) else {
        return;
    };
    let mut overlapped = Vec::<String>::new();
    for field in &rec.amended_fields {
        let normalized =
            mathscape_orchestrator::review_atoms::normalize_edit_field_name(&rec.kind, field);
        if map.contains_key(normalized) || map.contains_key(field) {
            overlapped.push(field.clone());
        }
    }
    if !overlapped.is_empty() && warned.insert((Some(local_ref.to_owned()), rec.object_id.clone()))
    {
        out.push(Diagnostic {
            level: Level::Warn,
            code: "overrides_user_amendment".into(),
            message: format!(
                "本次编辑触及用户此前手动修改并接受的字段（{}）；按 D18 推翻用户修改前须先通过 user.ask 说明理由并征询确认",
                overlapped.join("、")
            ),
            local_ref: Some(local_ref.to_owned()),
            target_id: Some(rec.object_id.clone()),
        });
    }
}

fn extract_item_field(item: &Value, is_relation: bool, field: &str) -> Value {
    let op = item.get("op").and_then(Value::as_str).unwrap_or("create");
    let container = if op == "edit" {
        item.get("changes")
    } else if is_relation {
        Some(item)
    } else {
        item.get("payload")
    };
    let Some(mut cur) = container else {
        return Value::Null;
    };
    for seg in field.split('.') {
        match cur.get(seg) {
            Some(next) => cur = next,
            None => return Value::Null,
        }
    }
    cur.clone()
}

/// Resolves the round's investigation and records the binding.
///
/// * the adapter's investigation and a registered binding disagree →
///   `investigation_mismatch`;
/// * only the adapter's value → bind it (first writer wins);
/// * only a registered binding → use it;
/// * neither (direct CLI) → the round is its own investigation.
pub(super) fn bind_investigation(
    workspace: &McpWorkspace,
    store: &mut SqliteArtifactStore,
    round: &str,
) -> Result<String, ToolError> {
    let registered = store.round_investigation(round).map_err(internal)?;
    let investigation = match (workspace.investigation(), registered) {
        (Some(declared), Some(registered)) if declared != registered => {
            return Err(investigation_mismatch(&registered, declared));
        }
        (Some(declared), _) => declared.to_owned(),
        (None, Some(registered)) => return Ok(registered),
        (None, None) => round.to_owned(),
    };
    store
        .bind_round_investigation(
            round,
            &investigation,
            agent_actor(workspace),
            &Utc::now().to_rfc3339(),
        )
        .map_err(|error| match error {
            SqliteStoreError::ChangeSetConflict(message) => {
                ToolError::new(ToolErrorCode::Forbidden, message)
                    .with_details(json!({ "reason": "investigation_mismatch" }))
            }
            other => internal(other),
        })?;
    Ok(investigation)
}

/// Read-only variant for `get_change_set`.
fn current_investigation(
    workspace: &McpWorkspace,
    store: &SqliteArtifactStore,
) -> Result<Option<String>, ToolError> {
    let Some(round) = workspace.round().filter(|value| !value.trim().is_empty()) else {
        return Ok(workspace.investigation().map(str::to_owned));
    };
    let registered = store.round_investigation(&round).map_err(internal)?;
    match (workspace.investigation(), registered) {
        (Some(declared), Some(registered)) if declared != registered => {
            Err(investigation_mismatch(&registered, declared))
        }
        (Some(declared), _) => Ok(Some(declared.to_owned())),
        (None, Some(registered)) => Ok(Some(registered)),
        (None, None) => Ok(Some(round)),
    }
}

fn investigation_mismatch(registered: &str, declared: &str) -> ToolError {
    ToolError::new(
        ToolErrorCode::Forbidden,
        format!("investigation_mismatch: round 已绑定到 {registered}，与 {declared} 不一致"),
    )
    .with_details(json!({ "reason": "investigation_mismatch" }))
}

pub(super) fn get(workspace: &McpWorkspace, arguments: Value) -> Result<Value, ToolError> {
    let args: GetArgs = super::parse_args(arguments)?;
    let store = workspace.store()?;
    let not_found = || {
        json!({
            "status": ToolStatus::NotFound,
            "change_set_id": args.change_set_id,
            "change_set": Value::Null
        })
    };
    let Some(investigation) = current_investigation(workspace, &store)? else {
        return Ok(not_found());
    };
    let Some((record, versions)) = store
        .proposed_change(&investigation, &args.change_set_id, args.version)
        .map_err(internal)?
    else {
        return Ok(not_found());
    };
    Ok(json!({
        "status": ToolStatus::Ok,
        "change_set_id": record.change_set_id,
        "investigation_id": record.investigation_id,
        "version": record.version,
        "versions": versions.into_iter().map(|(version, state)| json!({
            "version": version,
            "state": state
        })).collect::<Vec<_>>(),
        "state": record.state,
        "proposal_fingerprint": record.proposal_fingerprint(),
        "proposed_by": record.proposed_by,
        "round_id": record.round_id,
        "proposal": record.proposal,
        "staged_ids": record.result.get("staged_ids").cloned().unwrap_or(Value::Null),
        "dependencies": record.result.get("dependencies").cloned().unwrap_or_else(|| json!([])),
        "debts": record.result.get("debts").cloned().unwrap_or_else(|| json!([])),
        "diagnostics": record.result.get("diagnostics").cloned().unwrap_or_else(|| json!([])),
        "decision": record.result.get("decision").cloned().unwrap_or(Value::Null)
    }))
}

/// Upper bound (and default) of `list_change_sets` entries.
pub const MAX_LIST_CHANGE_SETS: usize = 100;
const LIST_TITLE_CHARS: usize = 120;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    #[serde(default)]
    pending_only: bool,
    #[serde(default)]
    limit: Option<usize>,
}

/// `list_change_sets`: every change set of the current investigation, newest
/// active version first. Scoped by the server-owned investigation id; a
/// caller without one gets an empty list.
pub(super) fn list(workspace: &McpWorkspace, arguments: Value) -> Result<Value, ToolError> {
    let args: ListArgs = super::parse_args(arguments)?;
    let limit = match args.limit {
        None => MAX_LIST_CHANGE_SETS,
        Some(limit) if (1..=MAX_LIST_CHANGE_SETS).contains(&limit) => limit,
        Some(_) => {
            return Err(ToolError::new(
                ToolErrorCode::InvalidArg,
                format!("limit must be between 1 and {MAX_LIST_CHANGE_SETS}"),
            ));
        }
    };
    let store = workspace.store()?;
    let Some(investigation) = current_investigation(workspace, &store)? else {
        return Ok(json!({
            "status": ToolStatus::Ok,
            "investigation_id": Value::Null,
            "total": 0,
            "truncated": false,
            "change_sets": [],
            "diagnostics": [super::diagnostic(
                "investigation_unavailable",
                "this call is not bound to an investigation; there are no change sets to list"
            )]
        }));
    };
    let versions = store
        .list_change_set_versions(&investigation)
        .map_err(internal)?;
    let mut grouped: Vec<(String, Vec<ProposedChangeRecord>)> = Vec::new();
    for pending in versions {
        let record = pending.record;
        match grouped
            .iter_mut()
            .find(|(id, _)| *id == record.change_set_id)
        {
            Some((_, records)) => records.push(record),
            None => grouped.push((record.change_set_id.clone(), vec![record])),
        }
    }
    let mut entries = grouped
        .into_iter()
        .filter_map(|(change_set_id, mut records)| {
            records.sort_by_key(|record| record.version);
            // Versions only grow; the active one is the newest.
            let active = records.last()?;
            let revisable = matches!(active.state.as_str(), "staged" | "blocked");
            if args.pending_only && !revisable {
                return None;
            }
            Some((
                active.created_at.clone(),
                change_set_entry(&change_set_id, &records, revisable),
            ))
        })
        .collect::<Vec<_>>();
    entries.sort_by(|a, b| b.0.cmp(&a.0));
    let total = entries.len();
    let change_sets = entries
        .into_iter()
        .take(limit)
        .map(|(_, entry)| entry)
        .collect::<Vec<_>>();
    Ok(json!({
        "status": ToolStatus::Ok,
        "investigation_id": investigation,
        "total": total,
        "truncated": total > change_sets.len(),
        "change_sets": change_sets
    }))
}

fn change_set_entry(
    change_set_id: &str,
    records: &[ProposedChangeRecord],
    revisable: bool,
) -> Value {
    let active = records
        .last()
        .expect("a change set has at least one version");
    let first = records
        .first()
        .expect("a change set has at least one version");
    let rationale = active
        .proposal
        .get("rationale")
        .and_then(Value::as_str)
        .unwrap_or("");
    let mut title: String = rationale.chars().take(LIST_TITLE_CHARS).collect();
    if rationale.chars().count() > LIST_TITLE_CHARS {
        title.push('…');
    }
    let mut blocking = Vec::<String>::new();
    for diagnostic in active
        .result
        .get("diagnostics")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if diagnostic.get("level").and_then(Value::as_str) == Some("error")
            && let Some(code) = diagnostic.get("code").and_then(Value::as_str)
            && !blocking.iter().any(|seen| seen == code)
        {
            blocking.push(code.to_owned());
        }
    }
    let debt_count = active
        .result
        .get("debts")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    json!({
        "change_set_id": change_set_id,
        "request_id": active.request_id,
        "title": title,
        "created_at": first.created_at,
        "active": {
            "version": active.version,
            "state": active.state,
            "proposal_fingerprint": active.proposal_fingerprint(),
            "created_at": active.created_at,
            "round_id": active.round_id,
            "blocking_codes": blocking,
            "debt_count": debt_count
        },
        "versions": records.iter().map(|record| json!({
            "version": record.version,
            "state": record.state,
            "request_id": record.request_id,
            "created_at": record.created_at
        })).collect::<Vec<_>>(),
        "supersedes": if revisable {
            json!({
                "change_set_id": change_set_id,
                "version": active.version,
                "proposal_fingerprint": active.proposal_fingerprint()
            })
        } else {
            Value::Null
        }
    })
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GetArgs {
    change_set_id: String,
    #[serde(default)]
    version: Option<i64>,
}

fn required_round(workspace: &McpWorkspace) -> Result<String, ToolError> {
    required_round_for(workspace, PROPOSE_CHANGES)
}

pub(super) fn required_round_for(
    workspace: &McpWorkspace,
    tool_name: &str,
) -> Result<String, ToolError> {
    workspace
        .round()
        .filter(|round| !round.trim().is_empty())
        .ok_or_else(|| {
            ToolError::new(
                ToolErrorCode::Forbidden,
                format!("{tool_name} requires a bound round token"),
            )
            .with_details(json!({ "reason": "round_not_bound" }))
        })
}

fn agent_actor(_workspace: &McpWorkspace) -> &'static str {
    // The current Codex adapter is the only production writer. Keep the
    // value server-authored even if a future adapter adds a backend label;
    // the Agent cannot provide this field in tool input.
    "agent:codex"
}

fn validate_basic_args(args: &ProposeArgs) -> Result<(), ToolError> {
    if args.request_id.trim().is_empty()
        || args.request_id.chars().count() > MAX_REQUEST_ID_CHARS
        || args.request_id.chars().any(char::is_control)
    {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            "request_id must be non-empty, bounded and contain no control characters",
        ));
    }
    if args.rationale.trim().is_empty()
        || args.rationale.chars().count() > MAX_RATIONALE_CHARS
        || args.rationale.chars().any(char::is_control)
    {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            "rationale must be non-empty, bounded and contain no control characters",
        ));
    }
    if args.proposed_objects.len() + args.proposed_relations.len() > MAX_ITEMS {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            "a proposal may contain at most 1000 items",
        ));
    }
    match &args.serves {
        None => {}
        Some(Value::String(word)) if word == "exploration" => {}
        Some(Value::Array(ids))
            if !ids.is_empty()
                && ids.len() <= MAX_SERVES
                && ids
                    .iter()
                    .all(|id| id.as_str().is_some_and(|id| !id.trim().is_empty())) => {}
        Some(_) => {
            return Err(ToolError::new(
                ToolErrorCode::InvalidArg,
                "serves must be \"exploration\" or 1–16 inquiry ids from inquiry.list",
            ));
        }
    }
    if let Some(draft_id) = &args.origin_draft_id
        && (draft_id.trim().is_empty()
            || draft_id.chars().count() > MAX_REQUEST_ID_CHARS
            || draft_id.chars().any(char::is_control))
    {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            "origin_draft_id must be non-empty, bounded and contain no control characters",
        ));
    }
    if let Some(supersedes) = &args.supersedes
        && (supersedes.version < 1
            || supersedes.change_set_id.trim().is_empty()
            || supersedes.proposal_fingerprint.trim().is_empty())
    {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            "supersedes must identify a positive version and proposal fingerprint",
        ));
    }
    Ok(())
}

fn validate_refs(refs: &[ExistingRef]) -> Vec<Diagnostic> {
    refs.iter()
        .filter_map(|reference| {
            if StableId::parse(reference.id.clone()).is_err()
                || !reference.revision.starts_with("sha256:")
            {
                Some(Diagnostic {
                    level: Level::Error,
                    code: "invalid_existing_ref".to_owned(),
                    message: "existing_refs needs a stable id and sha256 revision".to_owned(),
                    local_ref: None,
                    target_id: None,
                })
            } else {
                None
            }
        })
        .collect()
}
fn compile_diagnostics(args: &ProposeArgs, ids: &BTreeMap<String, String>) -> Vec<Diagnostic> {
    let mut result = Vec::new();
    let mut refs = BTreeSet::new();
    for object in &args.proposed_objects {
        check_local_ref(&mut result, &mut refs, &object.local_ref);
        if semantic::is_semantic(&object.kind) {
            if object.op != "create"
                && (object.target_id.is_none() || object.expected_revision.is_none())
            {
                result.push(Diagnostic::error(
                    "missing_revision_guard",
                    "edit / retire requires target_id and expected_revision",
                    Some(&object.local_ref),
                ));
            }
            if object.op == "create" && object.payload.is_none() {
                result.push(Diagnostic::error(
                    "missing_payload",
                    "create requires payload",
                    Some(&object.local_ref),
                ));
            }
            continue;
        }
        if object.kind == "source_relation" {
            // A well-formed retire was moved to `proposed_relations` by
            // `normalize_relation_retires`; what is left is misplaced.
            result.push(if object.op == "retire" {
                Diagnostic::error(
                    "invalid_arg",
                    "retire takes only target_id and expected_revision",
                    Some(&object.local_ref),
                )
            } else {
                Diagnostic::error(
                    "wrong_slot",
                    "source_relation create / edit belongs in proposed_relations (top-level relation, source, target, evidence_spans; edit uses changes), not proposed_objects; only op retire is accepted in either array",
                    Some(&object.local_ref),
                )
            });
            continue;
        }
        if matches!(
            object.kind.as_str(),
            "source_work"
                | "source_edition"
                | "source_artifact"
                | "ingestion_request"
                | "ingestion_result"
                | "conversion_run"
                | "document_index"
                | "region_candidate"
                | "map_build_unit"
                | "boundary_issue"
                | "parse_issue"
                | "quality_report"
        ) {
            result.push(Diagnostic {
                level: Level::Error,
                code: "forbidden_system_kind".to_owned(),
                message: format!(
                    "system-issued kind {} cannot be created, edited, or retired via propose_changes",
                    object.kind
                ),
                local_ref: Some(object.local_ref.clone()),
                target_id: None,
            });
            continue;
        }
        if !matches!(object.kind.as_str(), "source_unit" | "source_span") {
            result.push(Diagnostic {
                level: Level::Error,
                code: "kind_not_supported".to_owned(),
                message: "supported kinds: source_unit, source_span, source_relation, semantic_entity, alignment, debt, dialect_scope, representation_core, representation_binding, proof_context, proof_state, proof_transition, expression_candidate, evidence, operational_profile, theory_adapter, inference, transport, macro"
                    .to_owned(),
                local_ref: Some(object.local_ref.clone()),
                target_id: None,
            });
        }
        if !matches!(object.op.as_str(), "create" | "edit") {
            result.push(Diagnostic {
                level: Level::Error,
                code: "operation_not_supported".to_owned(),
                message: "source_unit supports create and edit, source_span only create; retiring them is a Desktop action (only source_relation can be retired by a proposal)".to_owned(),
                local_ref: Some(object.local_ref.clone()),
                target_id: None,
            });
        }
        match object.op.as_str() {
            "create" if object.payload.is_none() => result.push(Diagnostic {
                level: Level::Error,
                code: "missing_payload".to_owned(),
                message: "create requires payload".to_owned(),
                local_ref: Some(object.local_ref.clone()),
                target_id: None,
            }),
            "edit" if object.target_id.is_none() || object.expected_revision.is_none() => result
                .push(Diagnostic {
                    level: Level::Error,
                    code: "missing_revision_guard".to_owned(),
                    message: "edit requires target_id and expected_revision".to_owned(),
                    local_ref: Some(object.local_ref.clone()),
                    target_id: None,
                }),
            _ => {}
        }
        if object.kind == "source_span" {
            if object.op != "create" {
                result.push(Diagnostic {
                    level: Level::Error,
                    code: "operation_not_supported".to_owned(),
                    message: "source_span only supports create".to_owned(),
                    local_ref: Some(object.local_ref.clone()),
                    target_id: None,
                });
            }
            if object.payload.is_none() {
                result.push(Diagnostic {
                    level: Level::Error,
                    code: "missing_payload".to_owned(),
                    message: "source_span/create requires payload".to_owned(),
                    local_ref: Some(object.local_ref.clone()),
                    target_id: None,
                });
            }
        }
    }
    for relation in &args.proposed_relations {
        check_local_ref(&mut result, &mut refs, &relation.local_ref);
        if relation.kind != "source_relation" {
            result.push(Diagnostic {
                level: Level::Error,
                code: "kind_not_supported".to_owned(),
                message: "relation kind must be source_relation".to_owned(),
                local_ref: Some(relation.local_ref.clone()),
                target_id: None,
            });
        }
        if !matches!(relation.op.as_str(), "create" | "edit" | "retire") {
            result.push(Diagnostic {
                level: Level::Error,
                code: "operation_not_supported".to_owned(),
                message: "source_relation supports create, edit and retire".to_owned(),
                local_ref: Some(relation.local_ref.clone()),
                target_id: None,
            });
        }
        if relation.op == "create"
            && (relation.relation.is_none()
                || relation.source.is_none()
                || relation.target.is_none())
        {
            result.push(Diagnostic {
                level: Level::Error,
                code: "missing_relation_fields".to_owned(),
                message: "relation create requires relation, source and target".to_owned(),
                local_ref: Some(relation.local_ref.clone()),
                target_id: None,
            });
        }
        if matches!(relation.op.as_str(), "edit" | "retire")
            && (relation.target_id.is_none() || relation.expected_revision.is_none())
        {
            result.push(Diagnostic {
                level: Level::Error,
                code: "missing_revision_guard".to_owned(),
                message: "relation edit / retire requires target_id and expected_revision"
                    .to_owned(),
                local_ref: Some(relation.local_ref.clone()),
                target_id: None,
            });
        }
        if relation.op == "retire"
            && (relation.relation.is_some()
                || relation.source.is_some()
                || relation.target.is_some()
                || !relation.evidence_spans.is_empty()
                || relation.changes.is_some())
        {
            result.push(Diagnostic::error(
                "invalid_arg",
                "retire takes only target_id and expected_revision",
                Some(&relation.local_ref),
            ));
        }
    }
    for (local_ref, id) in ids {
        if StableId::parse(id.clone()).is_err() {
            result.push(Diagnostic {
                level: Level::Error,
                code: "invalid_staged_id".to_owned(),
                message: "server-generated staged id is invalid".to_owned(),
                local_ref: Some(local_ref.clone()),
                target_id: None,
            });
        }
    }
    let local_refs = args
        .proposed_objects
        .iter()
        .map(|item| item.local_ref.as_str())
        .chain(
            args.proposed_relations
                .iter()
                .map(|item| item.local_ref.as_str()),
        )
        .collect::<BTreeSet<_>>();
    let mut inspect = Vec::<(Option<String>, String)>::new();
    for object in &args.proposed_objects {
        if semantic::is_semantic(&object.kind) {
            for body in object.payload.iter().chain(object.changes.iter()) {
                semantic_new_refs(body, &object.local_ref, &mut inspect);
            }
            continue;
        }
        if let Some(payload) = &object.payload {
            inspect_refs(payload, Some(&object.local_ref), &mut inspect);
        }
        if let Some(changes) = &object.changes {
            inspect_refs(changes, Some(&object.local_ref), &mut inspect);
        }
    }
    for relation in &args.proposed_relations {
        relation
            .source
            .iter()
            .for_each(|value| inspect.push((Some(relation.local_ref.clone()), value.clone())));
        relation
            .target
            .iter()
            .for_each(|value| inspect.push((Some(relation.local_ref.clone()), value.clone())));
        inspect.extend(
            relation
                .evidence_spans
                .iter()
                .map(|value| (Some(relation.local_ref.clone()), value.clone())),
        );
    }
    for (owner, value) in inspect {
        if let Some(local) = value.strip_prefix("bare:") {
            result.push(Diagnostic {
                level: Level::Error,
                code: "dangling_new_ref".into(),
                message: format!(
                    "semantic items reference new objects as $new:{local} (or a stable id); bare local refs are not accepted"
                ),
                local_ref: owner,
                target_id: None,
            });
        } else if let Some(rest) = value.strip_prefix("$new:") {
            let local = rest.split_once('#').map_or(rest, |(l, _)| l);
            if !local_refs.contains(local) {
                result.push(Diagnostic {
                    level: Level::Error,
                    code: "dangling_new_ref".into(),
                    message: format!("$new:{local} does not name an item in this version"),
                    local_ref: owner,
                    target_id: None,
                });
            }
        } else if !value.starts_with("mathscape:") && !value.is_empty() {
            result.push(Diagnostic {
                level: Level::Warn,
                code: "bare_local_ref_deprecated".into(),
                message: "bare local_ref is accepted for compatibility; use $new:<local_ref>"
                    .into(),
                local_ref: owner,
                target_id: None,
            });
        }
    }
    result
}

fn inspect_refs(value: &Value, owner: Option<&str>, output: &mut Vec<(Option<String>, String)>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                if matches!(key.as_str(), "parent" | "source" | "target" | "source_span")
                    && value.as_str().is_some()
                {
                    output.push((owner.map(str::to_owned), value.as_str().unwrap().to_owned()));
                } else if matches!(
                    key.as_str(),
                    "source_spans" | "evidence_spans" | "candidate_targets"
                ) {
                    if let Some(values) = value.as_array() {
                        output.extend(
                            values
                                .iter()
                                .filter_map(Value::as_str)
                                .map(|value| (owner.map(str::to_owned), value.to_owned())),
                        );
                    }
                } else {
                    inspect_refs(value, owner, output);
                }
            }
        }
        Value::Array(values) => values
            .iter()
            .for_each(|value| inspect_refs(value, owner, output)),
        _ => {}
    }
}

/// `$new:` references anywhere in a semantic payload, plus bare local refs
/// in reference positions (semantic items accept only `$new:` or ids).
fn semantic_new_refs(value: &Value, owner: &str, output: &mut Vec<(Option<String>, String)>) {
    match value {
        Value::String(text) if text.starts_with("$new:") => {
            output.push((Some(owner.to_owned()), text.clone()));
        }
        Value::Object(map) => {
            for (key, value) in map {
                let reference = semantic::REFERENCE_KEYS.contains(&key.as_str())
                    || matches!(key.as_str(), "source" | "target" | "evidence_spans");
                let bare = |text: &str| {
                    !text.starts_with("$new:")
                        && !text.starts_with("mathscape:")
                        && !text.is_empty()
                };
                match value {
                    // `source` / `target` inside parameter_map / term_index_map
                    // are variable names, not references: only the top-level
                    // alignment/adapter endpoints and evidence lists are references.
                    Value::String(text)
                        if reference
                            && bare(text)
                            && (map.contains_key("relation")
                                || map.contains_key("target_theory")
                                || !matches!(key.as_str(), "source" | "target")) =>
                    {
                        output.push((Some(owner.to_owned()), format!("bare:{text}")));
                    }
                    Value::String(text)
                        if key == "id"
                            && bare(text)
                            && matches!(
                                map.get("kind").and_then(Value::as_str),
                                Some("proof_transition" | "inference" | "transport" | "evidence")
                            ) =>
                    {
                        output.push((Some(owner.to_owned()), format!("bare:{text}")));
                    }
                    Value::Array(items) if reference => {
                        for text in items.iter().filter_map(Value::as_str) {
                            if bare(text) {
                                output.push((Some(owner.to_owned()), format!("bare:{text}")));
                            } else if text.starts_with("$new:") {
                                output.push((Some(owner.to_owned()), text.to_owned()));
                            }
                        }
                    }
                    _ => semantic_new_refs(value, owner, output),
                }
            }
        }
        Value::Array(values) => values
            .iter()
            .for_each(|value| semantic_new_refs(value, owner, output)),
        _ => {}
    }
}

fn check_local_ref(result: &mut Vec<Diagnostic>, refs: &mut BTreeSet<String>, local_ref: &str) {
    // valid_temp_id bounds the length (64) and the character set.
    if !valid_temp_id(local_ref) || !refs.insert(local_ref.to_owned()) {
        result.push(Diagnostic {
            level: Level::Error,
            code: "invalid_local_ref".to_owned(),
            message: "local_ref must be unique and match [A-Za-z0-9][A-Za-z0-9_.-]{0,63}"
                .to_owned(),
            local_ref: Some(local_ref.to_owned()),
            target_id: None,
        });
    }
}
/// One Markdown snapshot read once per proposal: bytes, anchored blocks,
/// page markers and its PDF mapping.
pub(super) struct SnapshotContext {
    pub(super) source: String,
    pub(super) blocks: Vec<MarkdownBlock>,
    /// Active Markdown errata overlaid onto this immutable snapshot.
    pub(super) active_errata: LoadedErrata,
    /// `(marker block start, marker block end, zero-based PDF page index)`.
    /// Marker's `{N}------` ids are zero-based PDF page indices.
    markers: Vec<(u64, u64, u32)>,
    /// The unique source PDF and the snapshot's 1-based covered pages.
    pdf: Result<(StableId, Option<(u32, u32)>), String>,
}

pub(super) fn load_snapshot(
    workspace: &McpWorkspace,
    store: &SqliteArtifactStore,
    artifact: &StableId,
) -> Result<SnapshotContext, Diagnostic> {
    let catalog = store
        .read_catalog_snapshot()
        .map_err(|error| Diagnostic::error("snapshot_not_found", error.to_string(), None))?;
    let Some(record) = catalog
        .artifacts()
        .iter()
        .find(|record| record.entity().header().stable_id() == artifact)
    else {
        return Err(Diagnostic::error(
            "snapshot_not_found",
            "artifact_id is not a registered immutable artifact",
            None,
        ));
    };
    if record.entity().payload().media_type().as_str() != "text/markdown" {
        return Err(Diagnostic::error(
            "snapshot_not_immutable",
            "SourceSpan requires a text/markdown snapshot",
            None,
        ));
    }
    let size = record.entity().payload().byte_size();
    if size > MAX_SNAPSHOT_BYTES {
        return Err(Diagnostic::error(
            "snapshot_not_immutable",
            "Markdown snapshot exceeds the bounded locator validation size",
            None,
        ));
    }
    let pool = workspace
        .pool()
        .map_err(|error| Diagnostic::error("snapshot_not_found", error.to_string(), None))?;
    let bytes = pool
        .read_bytes(artifact, 0, size as u32)
        .map_err(|error| Diagnostic::error("snapshot_not_found", error.to_string(), None))?;
    let source = String::from_utf8(bytes).map_err(|_| {
        Diagnostic::error(
            "snapshot_not_immutable",
            "Markdown snapshot is not valid UTF-8",
            None,
        )
    })?;
    let anchored = anchor_markdown(artifact.clone(), None, source.clone())
        .map_err(|error| Diagnostic::error("snapshot_not_immutable", error.to_string(), None))?;
    let markers = anchored
        .blocks
        .iter()
        .filter(|block| block.kind == PAGE_MARKER_STRUCTURAL_KIND)
        .filter_map(|block| {
            let text = source.get(block.range.start as usize..block.range.end as usize)?;
            page_marker_id(text).map(|page| (block.range.start, block.range.end, page))
        })
        .collect();
    let canonical = store.list_canonical_markdown().unwrap_or_default();
    let mut pdfs = BTreeMap::<String, (StableId, Option<(u32, u32)>)>::new();
    for view in &canonical {
        if let Some(segment) = view
            .segments
            .iter()
            .find(|segment| &segment.markdown_artifact_id == artifact)
        {
            pdfs.insert(
                view.source_pdf_artifact_id.to_string(),
                (
                    view.source_pdf_artifact_id.clone(),
                    segment.pages.map(|pages| (pages.from, pages.to)),
                ),
            );
        } else if view.head_artifact_id.as_ref() == Some(artifact) {
            pdfs.entry(view.source_pdf_artifact_id.to_string())
                .or_insert((view.source_pdf_artifact_id.clone(), None));
        }
    }
    let pdf = match pdfs.len() {
        1 => Ok(pdfs.into_values().next().expect("one entry")),
        0 => Err("快照不属于任何 canonical Markdown 视图，无法映射到 PDF".to_owned()),
        _ => Err("快照属于多个 PDF 的 canonical 视图，映射不唯一".to_owned()),
    };
    let active_errata = load_active_errata_from_store(store, artifact.as_str())
        .map_err(|error| Diagnostic::error("snapshot_not_found", error.to_string(), None))?;
    Ok(SnapshotContext {
        source,
        blocks: anchored.blocks,
        active_errata,
        markers,
        pdf,
    })
}

impl SnapshotContext {
    /// Why no page of this snapshot can ever be resolved, when that is a
    /// property of the snapshot itself: it has no Marker page markers and
    /// covers several pages (or no recorded page range). `None` when page
    /// markers exist, the snapshot is a single page, or it maps to no PDF.
    pub(super) fn page_markers_absent(&self) -> Option<Option<(u32, u32)>> {
        if !self.markers.is_empty() {
            return None;
        }
        match &self.pdf {
            Ok((_, Some((from, to)))) if from == to => None,
            Ok((_, pages)) => Some(*pages),
            Err(_) => None,
        }
    }

    /// `[start, end)` narrowed to its effective content for page mapping:
    /// leading/trailing ASCII whitespace and whole page-marker blocks at
    /// either edge are skipped (repeatedly), so a range that merely begins
    /// with its own page's `{N}------` marker, or ends right after the next
    /// one, is not mistaken for crossing pages. Only page mapping uses this;
    /// the stored range is never changed. `Err` when nothing but markers and
    /// whitespace remains.
    fn content_bounds(&self, range: &ByteRangeInput) -> Result<(u64, u64), String> {
        let bytes = self.source.as_bytes();
        let is_space = |at: u64| {
            bytes
                .get(at as usize)
                .is_some_and(|byte| byte.is_ascii_whitespace())
        };
        let (mut start, mut end) = (range.start, range.end);
        loop {
            if start < end && is_space(start) {
                start += 1;
            } else if let Some((_, marker_end, _)) =
                self.markers.iter().find(|(marker, marker_end, _)| {
                    *marker == start && *marker_end > *marker && *marker_end <= end
                })
            {
                start = *marker_end;
            } else {
                break;
            }
        }
        loop {
            if start < end && is_space(end - 1) {
                end -= 1;
            } else if let Some((marker, _, _)) =
                self.markers.iter().find(|(marker, marker_end, _)| {
                    *marker_end == end && *marker < *marker_end && *marker >= start
                })
            {
                end = *marker;
            } else {
                break;
            }
        }
        if start >= end {
            return Err("范围内只有分页标记或空白，没有可归属页面的内容".to_owned());
        }
        Ok((start, end))
    }

    /// Canonical (non page-marker) blocks overlapping `[start, end)`; the
    /// same rule `propose_changes` records in `marker_block_ids`.
    pub(super) fn block_ids(&self, start: u64, end: u64) -> Vec<String> {
        self.blocks
            .iter()
            .filter(|block| {
                block.kind != PAGE_MARKER_STRUCTURAL_KIND
                    && block.range.start < end
                    && block.range.end > start
            })
            .map(|block| block.id.clone())
            .collect()
    }
}

/// Maps `[start, end)` to exactly one PDF page, or explains why not.
pub(super) fn map_page(
    context: &SnapshotContext,
    range: &ByteRangeInput,
) -> Result<PageCoordinate, String> {
    let (pdf, pages) = context.pdf.clone()?;
    let page = if context.markers.is_empty() {
        // No page markers: only a single-page snapshot maps uniquely.
        // Canonical segment pages are 1-based; PDF page indices 0-based.
        match pages {
            Some((from, to)) if from == to && from >= 1 => (from - 1, None),
            Some(_) => return Err("快照覆盖多页且没有分页标记，页映射不唯一".to_owned()),
            None => return Err("快照没有页范围也没有分页标记".to_owned()),
        }
    } else {
        let (start, end) = context.content_bounds(range)?;
        if context
            .markers
            .iter()
            .any(|(marker, _, _)| *marker > start && *marker < end)
        {
            return Err("范围跨越分页标记，覆盖多页".to_owned());
        }
        // Content before the first marker belongs to the first marker's page.
        let marker = context
            .markers
            .iter()
            .rev()
            .find(|(marker, _, _)| *marker <= start)
            .or_else(|| context.markers.first())
            .map(|(_, _, page)| *page)
            .expect("markers is non-empty");
        if let Some((from, to)) = pages
            && !(from.saturating_sub(1) <= marker && marker <= to.saturating_sub(1))
        {
            return Err(format!(
                "分页标记 {marker}（0 基）不在快照覆盖的第 {from}–{to} 页（1 基）内"
            ));
        }
        (marker, Some(marker))
    };
    PageCoordinate::new(pdf, page.0, page.1, None).map_err(|error| error.to_string())
}

/// `serves` must name existing inquiries (blocking); a missing `serves` is
/// recorded as an exploration, and serving a dropped inquiry is worth a look.
fn serves_diagnostics(
    args: &ProposeArgs,
    store: &SqliteArtifactStore,
) -> Result<Vec<Diagnostic>, ToolError> {
    let Some(Value::Array(ids)) = &args.serves else {
        return Ok(if args.serves.is_none() {
            vec![Diagnostic::with_level(
                Level::Info,
                "serves_unspecified",
                "提案没有写 serves，记为探索记录；服务于用户的某个问题时，请从 inquiry.list 取 inquiry_id 写进 serves",
                None,
            )]
        } else {
            vec![]
        });
    };
    let mut out = vec![];
    for id in ids.iter().filter_map(Value::as_str) {
        match store.get_inquiry(id).map_err(internal)? {
            None => out.push(Diagnostic::error(
                "unknown_inquiry",
                format!("serves 中的 {id} 不是本工作区的问题；先用 inquiry.list 查 inquiry_id，没有合适的问题就写 \"exploration\""),
                None,
            )),
            Some(inquiry) if inquiry.status == mathscape_store_sqlite::InquiryStatus::Dropped => {
                out.push(Diagnostic::with_level(
                    Level::Warn,
                    "inquiry_dropped",
                    format!("serves 中的问题 {id} 已被用户放弃"),
                    None,
                ))
            }
            Some(_) => {}
        }
    }
    Ok(out)
}

fn origin_draft_diagnostics(
    args: &ProposeArgs,
    store: &SqliteArtifactStore,
    change_set_id: &str,
) -> Result<Vec<Diagnostic>, ToolError> {
    let Some(draft_id) = args.origin_draft_id.as_deref() else {
        return Ok(vec![]);
    };
    let Some(claim) = store.get_working_claim(draft_id).map_err(internal)? else {
        return Ok(vec![Diagnostic::error(
            "unknown_working_claim",
            format!(
                "origin_draft_id 指向的共识草稿 {draft_id} 不存在；请检查 `[mathscape.working_claim]` 中的 claim_id"
            ),
            None,
        )]);
    };
    let mut out = Vec::new();
    match claim.status {
        mathscape_store_sqlite::WorkingClaimStatus::Archived => {
            out.push(Diagnostic::error(
                "origin_draft_archived",
                format!(
                    "origin_draft_id 指向的共识草稿 {draft_id} 已暂存收起；请先由用户切回当前打磨后再编译提案"
                ),
                None,
            ));
        }
        mathscape_store_sqlite::WorkingClaimStatus::Promoted
            if claim.promoted_change_set_id.as_deref() != Some(change_set_id) =>
        {
            out.push(Diagnostic::error(
                "origin_draft_already_promoted",
                format!(
                    "共识草稿 {draft_id} 已由提案 {} 沉淀入图，不能重复绑定到新提案",
                    claim.promoted_change_set_id.as_deref().unwrap_or("?")
                ),
                None,
            ));
        }
        mathscape_store_sqlite::WorkingClaimStatus::Sketching
        | mathscape_store_sqlite::WorkingClaimStatus::Probing => {
            out.push(Diagnostic::with_level(
                Level::Warn,
                "origin_draft_not_converged",
                format!(
                    "来源共识草稿 {draft_id} 当前仍处于 {} 状态，尚未达成双向收敛或存疑挂账；请审慎核对关键条件",
                    claim.status.as_str()
                ),
                None,
            ));
        }
        mathscape_store_sqlite::WorkingClaimStatus::AgreedGap
        | mathscape_store_sqlite::WorkingClaimStatus::Converged
        | mathscape_store_sqlite::WorkingClaimStatus::Promoted => {}
    }
    let serves_matches = matches!(
        &args.serves,
        Some(Value::Array(ids))
            if ids.iter().any(|v| v.as_str() == Some(claim.inquiry_id.as_str()))
    );
    if !serves_matches {
        out.push(Diagnostic::with_level(
            Level::Warn,
            "origin_draft_inquiry_mismatch",
            format!(
                "来源共识草稿 {draft_id} 属于问题 {}，建议将其写入 serves 以便问题与地图双向追溯",
                claim.inquiry_id
            ),
            None,
        ));
    }
    Ok(out)
}
/// workspace's local Sage, Lean, Scene, and Sketch receipt stores (E3.2).
/// Missing receipts, tampered/unparseable receipts, or non-passing statuses for
/// `computation` / `typecheck` / `kernel_certificate` block with `invalid_receipt_ref`.
fn verify_evidence_receipts(workspace: &McpWorkspace, args: &ProposeArgs) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let sage_store = workspace.sage_receipt_store();
    let scene_store = workspace.scene_store();
    let sketch_store = workspace.sketch_store();
    let mut cached_lean_store: Option<Option<mathscape_tool_lean::LeanProfileStore>> = None;
    for object in &args.proposed_objects {
        if object.kind != "evidence" || object.op != "create" {
            continue;
        }
        let Some(payload) = object.payload.as_ref() else {
            continue;
        };
        let lr = object.local_ref.as_str();
        let ev_kind = payload
            .get("evidence_kind")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let Some(receipts) = payload.get("receipt_refs").and_then(Value::as_array) else {
            continue;
        };
        for rec in receipts {
            let rkind = rec.get("kind").and_then(Value::as_str).unwrap_or_default();
            let rid = rec
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or_default();
            if rid.is_empty() {
                continue;
            }
            match rkind {
                "sage_receipt" => match sage_store.load(rid) {
                    Ok(receipt) => {
                        let status_ok = match ev_kind {
                            "computation" => {
                                receipt.status == mathscape_tool_sage::SageProbeStatus::Ok
                            }
                            "counterexample" => matches!(
                                receipt.status,
                                mathscape_tool_sage::SageProbeStatus::Ok
                                    | mathscape_tool_sage::SageProbeStatus::AssertionFailed
                            ),
                            _ => matches!(
                                receipt.status,
                                mathscape_tool_sage::SageProbeStatus::Ok
                                    | mathscape_tool_sage::SageProbeStatus::AssertionFailed
                            ),
                        };
                        if !status_ok {
                            out.push(Diagnostic::error(
                                "invalid_receipt_ref",
                                format!(
                                    "Sage 回执 {rid} 状态为 {:?}，不能作为 {ev_kind} 证据",
                                    receipt.status
                                ),
                                Some(lr),
                            ));
                        } else if receipt.exactness
                            == mathscape_tool_sage::SageExactness::NumericFloat
                        {
                            out.push(Diagnostic::with_level(
                                Level::Info,
                                "numeric_float_receipt",
                                format!("Sage 回执 {rid} 为浮点数值抽查（numeric_float），非精确符号证明"),
                                Some(lr),
                            ));
                        }
                    }
                    Err(err) => out.push(Diagnostic::error(
                        "invalid_receipt_ref",
                        format!("找不到或无法读取本地 Sage 回执 {rid}：{err}"),
                        Some(lr),
                    )),
                },
                "lean_receipt" => {
                    let lean_store = cached_lean_store
                        .get_or_insert_with(|| workspace.lean_profile_store().ok());
                    let requested_profile = rec
                        .get("profile_id")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let loaded = match lean_store.as_ref() {
                        None => Err("无法打开本地 Lean profile 存储".to_owned()),
                        Some(store) => {
                            let profile_ids: Vec<String> = match requested_profile {
                                Some(pid) => vec![pid.to_owned()],
                                None => mathscape_tool_lean::list_profiles(store.root())
                                    .unwrap_or_default()
                                    .into_iter()
                                    .map(|p| p.id)
                                    .collect(),
                            };
                            let mut found = None;
                            for pid in profile_ids {
                                if let Ok(profile) = store.open(&pid)
                                    && let Ok(rstore) =
                                        mathscape_tool_lean::LeanReceiptStore::for_profile(&profile)
                                    && let Ok(receipt) = rstore.load(rid)
                                {
                                    found = Some(receipt);
                                    break;
                                }
                            }
                            found.ok_or_else(|| {
                                format!(
                                    "在本地 Lean profile 存储中找不到通过完整性校验的回执 {rid}"
                                )
                            })
                        }
                    };
                    match loaded {
                        Ok(receipt) => {
                            if matches!(ev_kind, "typecheck" | "kernel_certificate")
                                && !receipt.is_checked()
                            {
                                out.push(Diagnostic::error(
                                    "invalid_receipt_ref",
                                    format!(
                                        "Lean 回执 {rid} 状态为 {:?}（非 checked），不能作为 {ev_kind} 证据",
                                        receipt.check_status
                                    ),
                                    Some(lr),
                                ));
                            }
                        }
                        Err(msg) => {
                            out.push(Diagnostic::error("invalid_receipt_ref", msg, Some(lr)))
                        }
                    }
                }
                "scene" if scene_store.load(rid).is_err() => {
                    out.push(Diagnostic::error(
                        "invalid_receipt_ref",
                        format!("找不到本地 Math Scene 制品 {rid}"),
                        Some(lr),
                    ));
                }
                "sketch" if sketch_store.load(rid).is_err() => {
                    out.push(Diagnostic::error(
                        "invalid_receipt_ref",
                        format!("找不到本地 Math Sketch 制品 {rid}"),
                        Some(lr),
                    ));
                }
                _ => {}
            }
        }
    }
    out
}

/// A new `section` unit whose new evidence spans are none of them a
/// Markdown heading: the section is probably anchored on a sentence of its
/// body (review item, never blocks). Spans referenced by stable id are not
/// read here, so only proposals that create the anchor span are checked.
fn section_anchor_diagnostics(args: &ProposeArgs) -> Vec<Diagnostic> {
    let quotes: BTreeMap<&str, &str> = args
        .proposed_objects
        .iter()
        .filter(|object| object.kind == "source_span" && object.op == "create")
        .filter_map(|object| {
            let quote = object.payload.as_ref()?.get("quote")?.as_str()?;
            Some((object.local_ref.as_str(), quote))
        })
        .collect();
    args.proposed_objects
        .iter()
        .filter(|object| object.kind == "source_unit" && object.op == "create")
        .filter_map(|object| {
            let payload = object.payload.as_ref()?;
            if payload.get("kind")?.as_str()? != "section" {
                return None;
            }
            let own: Vec<&str> = payload
                .get("source_spans")?
                .as_array()?
                .iter()
                .filter_map(Value::as_str)
                .filter_map(|span| quotes.get(span.strip_prefix("$new:").unwrap_or(span)).copied())
                .collect();
            if own.is_empty() || own.iter().any(|quote| quote.trim_start().starts_with('#')) {
                return None;
            }
            Some(Diagnostic::with_level(
                Level::Info,
                "section_anchor_not_heading",
                "章节单元的原文片段不是 Markdown 标题，可能截取了正文句子充当章节锚点；标题在另一快照时，应让本快照的单元不挂父节点并在 unresolved 中说明",
                Some(&object.local_ref),
            ))
        })
        .collect()
}

/// Validate and materialize the server-owned SourceSpan fields. This reads
/// only the immutable artifact pool and never writes the map. Every span is
/// either materialized or explained by an error diagnostic; none is dropped.
fn materialize_span_drafts(
    workspace: &McpWorkspace,
    store: &SqliteArtifactStore,
    map_snapshot: &MapEditSnapshot,
    args: &ProposeArgs,
    ids: &BTreeMap<String, String>,
) -> (BTreeMap<String, SourceSpanDraft>, Vec<Diagnostic>) {
    let mut drafts = BTreeMap::new();
    let mut diagnostics = Vec::new();
    let mut contexts = HashMap::<StableId, Result<SnapshotContext, Diagnostic>>::new();

    for object in &args.proposed_objects {
        if object.kind != "source_span" || object.op != "create" {
            continue;
        }
        let local = Some(object.local_ref.as_str());
        let Some(payload) = object.payload.clone() else {
            continue;
        };
        let input: SourceSpanInput = match serde_json::from_value(payload) {
            Ok(input) => input,
            Err(error) => {
                diagnostics.push(Diagnostic::error(
                    "invalid_span_locator",
                    format!("source_span payload is invalid: {error}"),
                    local,
                ));
                continue;
            }
        };
        let artifact = match StableId::parse(input.artifact_id.clone()) {
            Ok(id) => id,
            Err(error) => {
                diagnostics.push(Diagnostic::error(
                    "snapshot_not_found",
                    error.to_string(),
                    local,
                ));
                continue;
            }
        };
        let context = contexts
            .entry(artifact.clone())
            .or_insert_with(|| load_snapshot(workspace, store, &artifact));
        let context = match context {
            Ok(context) => &*context,
            Err(error) => {
                let mut error = error.clone();
                error.local_ref = Some(object.local_ref.clone());
                diagnostics.push(error);
                continue;
            }
        };
        let range = &input.md_byte_range;
        if range.start >= range.end || range.end > context.source.len() as u64 {
            diagnostics.push(Diagnostic::error(
                "range_out_of_bounds",
                "md_byte_range must be a non-empty range inside the snapshot",
                local,
            ));
            continue;
        }
        if range.end - range.start > MAX_SPAN_BYTES {
            diagnostics.push(Diagnostic::error(
                "span_too_long",
                format!(
                    "md_byte_range covers {} bytes, more than the {MAX_SPAN_BYTES}-byte SourceSpan limit; split it into one span per problem or paragraph (material.locate returns the range of each piece)",
                    range.end - range.start
                ),
                local,
            ));
            continue;
        }
        let (start, end) = (range.start as usize, range.end as usize);
        if !context.source.is_char_boundary(start) || !context.source.is_char_boundary(end) {
            diagnostics.push(Diagnostic::error(
                "invalid_utf8_boundary",
                "md_byte_range must start and end on UTF-8 boundaries",
                local,
            ));
            continue;
        }
        // Cut [start, end) first, then compare: exact, else normalized on
        // both sides. Never search the rest of the snapshot. When active
        // markdown errata overlap [start, end), accept effective text (full
        // slice or a sub-passage whose EffectiveByteMap maps to exactly
        // [start, end)) as well as raw OCR text for historical compatibility.
        let raw_selected = &context.source[start..end];
        let matched_text = if context.active_errata.is_empty() {
            quote_matches_range(raw_selected, &input.quote).then(|| raw_selected.to_owned())
        } else {
            let effective_view =
                render_effective_slice(&context.source, start..end, &context.active_errata.entries);
            if effective_view.applied_errata_ids.is_empty() {
                quote_matches_range(raw_selected, &input.quote).then(|| raw_selected.to_owned())
            } else if quote_matches_range(&effective_view.effective_source, &input.quote) {
                Some(effective_view.effective_source)
            } else if quote_matches_range(raw_selected, &input.quote) {
                Some(raw_selected.to_owned())
            } else {
                let (sub_ranges, _) = locate_quote(&effective_view.effective_source, &input.quote);
                let exact_slot_match = sub_ranges.into_iter().any(|(ms, me)| {
                    effective_view
                        .byte_map
                        .effective_range_to_physical(ms, me)
                        .is_some_and(|phys| phys.start == range.start && phys.end == range.end)
                });
                exact_slot_match.then_some(effective_view.effective_source)
            }
        };
        let Some(matched_text) = matched_text else {
            diagnostics.push(Diagnostic::error(
                "quote_mismatch",
                "quote does not match the text of the supplied byte range",
                local,
            ));
            continue;
        };
        let block_ids = context.block_ids(range.start, range.end);
        if input.granularity == SpanGranularity::Block && block_ids.is_empty() {
            diagnostics.push(Diagnostic::error(
                "block_locator_unavailable",
                "block granularity requires a canonical Markdown block in the range",
                local,
            ));
            continue;
        }
        let page = if input.granularity == SpanGranularity::Page {
            match map_page(context, range) {
                Ok(page) => Some(page),
                Err(reason) => {
                    diagnostics.push(Diagnostic::error(
                        "page_mapping_unavailable",
                        format!("page granularity requires one uniquely mapped PDF page: {reason}"),
                        local,
                    ));
                    continue;
                }
            }
        } else {
            if input.granularity == SpanGranularity::Inline
                && let Ok(page) = map_page(context, range)
            {
                // Non-blocking: inline stores no page, so the agent should
                // not claim one; page granularity would record it.
                diagnostics.push(Diagnostic::with_level(
                    Level::Info,
                    "page_granularity_available",
                    format!(
                        "该范围唯一落在 PDF 第 {} 页；inline 不记录页码，改用 granularity page 才会存下页码",
                        page.pdf_page_index() + 1
                    ),
                    local,
                ));
            }
            None
        };
        // Same semantics as discovery: `fingerprint(&text)` over the matched effective/raw text.
        let hash = source_text_hash(&matched_text);
        let markdown = MarkdownLocator::new(
            artifact,
            ByteRange::new(range.start, range.end).expect("validated range"),
            None,
        );
        let draft = SourceSpanDraft {
            granularity: input.granularity,
            layout: LayoutKind::Other,
            page,
            bounding_boxes: vec![],
            marker_block_ids: block_ids,
            markdown: Some(markdown),
            exact_text_artifact: None,
            normalized_text_hash: Some(hash),
        };
        if let Err(error) = validate_span_draft(&draft) {
            diagnostics.push(Diagnostic::error("invalid_span_locator", error, local));
            continue;
        }
        let span_id = ids.get(&object.local_ref).cloned().unwrap_or_default();
        if let Some(existing) = map_snapshot
            .objects
            .iter()
            .find(|candidate| candidate.object_id == span_id)
        {
            if is_retired(&existing.lifecycle) {
                diagnostics.push(Diagnostic::error(
                    "span_inactive",
                    "同 id 的 SourceSpan 已退役；需要显式重新激活操作",
                    local,
                ));
                continue;
            }
            diagnostics.push(Diagnostic::with_level(
                Level::Info,
                "span_already_exists",
                "SourceSpan 已存在，将作为已有证据引用",
                local,
            ));
            if existing.payload["payload"]["granularity"] != json!(input.granularity) {
                diagnostics.push(Diagnostic::with_level(
                    Level::Warn,
                    "span_granularity_ignored",
                    "已有 SourceSpan 的 granularity 优先于本次提议",
                    local,
                ));
            }
        }
        drafts.insert(object.local_ref.clone(), draft);
    }
    // A newly proposed span must have a consumer in this version. Existing
    // spans may be referenced directly and therefore do not trigger this.
    let referenced = collect_span_references(args);
    for object in &args.proposed_objects {
        if object.kind == "source_span"
            && object.op == "create"
            && !referenced.contains(&object.local_ref)
        {
            diagnostics.push(Diagnostic::error(
                "unused_span",
                "new SourceSpan is not referenced by a unit or relation",
                Some(&object.local_ref),
            ));
        }
    }
    (drafts, diagnostics)
}

/// Runs the domain constructor so the draft can never fail later at write
/// time (page granularity needs a page, block needs a locator, ...).
fn validate_span_draft(draft: &SourceSpanDraft) -> Result<(), String> {
    SourceSpan::new(
        draft.granularity,
        draft.layout,
        draft.page.clone(),
        draft.bounding_boxes.clone(),
        draft.marker_block_ids.clone(),
        draft.markdown.clone(),
        draft.exact_text_artifact.clone(),
        draft.normalized_text_hash.clone(),
    )
    .map(|_| ())
    .map_err(|error| error.to_string())
}

/// A `source_relation` retire has the same shape in both arrays, so one
/// written in `proposed_objects` is moved to `proposed_relations`; the stored
/// proposal then has a single shape. Create / edit differ per array and stay
/// where they were written (`wrong_slot`).
fn normalize_relation_retires(args: &mut ProposeArgs) {
    let movable = |object: &ProposedObject| {
        object.kind == "source_relation"
            && object.op == "retire"
            && object.payload.is_none()
            && object.changes.is_none()
            && object.evidence.is_empty()
    };
    let (moved, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut args.proposed_objects)
        .into_iter()
        .partition(movable);
    args.proposed_objects = kept;
    args.proposed_relations
        .extend(moved.into_iter().map(|object| ProposedRelation {
            local_ref: object.local_ref,
            kind: object.kind,
            op: object.op,
            relation: None,
            source: None,
            target: None,
            evidence_spans: Vec::new(),
            target_id: object.target_id,
            expected_revision: object.expected_revision,
            changes: None,
            debts: object.debts,
        }));
}

/// Only source relations can be retired through `proposed_relations`: the
/// planner's `retire_object` also retires source units and spans, which stay
/// a Desktop action.
fn relation_retire_target_diagnostics(
    args: &ProposeArgs,
    snapshot: &MapEditSnapshot,
) -> Vec<Diagnostic> {
    args.proposed_relations
        .iter()
        .filter(|relation| relation.op == "retire")
        .filter_map(|relation| {
            let target = relation.target_id.as_deref()?;
            let kind = match snapshot.objects.iter().find(|o| o.object_id == target) {
                Some(current) if current.kind == "SourceUnitRelation" => return None,
                Some(current) => current.kind.as_str(),
                // Staged by another change set: relation ids are generated.
                None if target.starts_with("mathscape:source-relation/") => return None,
                None => "non-relation id",
            };
            Some(Diagnostic::error(
                "invalid_reference_kind",
                format!("target_id is a {kind}, not a source_relation; only source relations can be retired by a proposal"),
                Some(&relation.local_ref),
            ))
        })
        .collect()
}

fn is_retired(lifecycle: &str) -> bool {
    matches!(lifecycle, "deprecated" | "superseded" | "rejected")
}

fn collect_span_references(args: &ProposeArgs) -> BTreeSet<String> {
    let mut refs = BTreeSet::new();
    for object in &args.proposed_objects {
        if semantic::is_semantic(&object.kind) {
            for body in object.payload.iter().chain(object.changes.iter()) {
                collect_evidence_span_refs(body, &mut refs);
            }
            continue;
        }
        if object.kind != "source_unit" {
            continue;
        }
        if let Some(payload) = &object.payload
            && let Some(values) = payload.get("source_spans").and_then(Value::as_array)
        {
            refs.extend(
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(reference_local_key),
            );
        }
        if let Some(changes) = &object.changes
            && let Some(values) = changes.get("source_spans").and_then(Value::as_array)
        {
            refs.extend(
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(reference_local_key),
            );
        }
    }
    for relation in &args.proposed_relations {
        refs.extend(
            relation
                .evidence_spans
                .iter()
                .filter_map(|value| reference_local_key(value)),
        );
    }
    refs
}

fn collect_evidence_span_refs(value: &Value, refs: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                if matches!(
                    key.as_str(),
                    "evidence_spans" | "source_spans" | "evidence_refs"
                ) && let Some(values) = child.as_array()
                {
                    refs.extend(
                        values
                            .iter()
                            .filter_map(Value::as_str)
                            .filter_map(reference_local_key),
                    );
                } else if matches!(key.as_str(), "source_span" | "introduced_at")
                    && let Some(text) = child.as_str()
                {
                    refs.extend(reference_local_key(text));
                } else {
                    collect_evidence_span_refs(child, refs);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_evidence_span_refs(item, refs);
            }
        }
        _ => {}
    }
}

fn reference_local_key(value: &str) -> Option<String> {
    value
        .strip_prefix("$new:")
        .or(Some(value))
        .map(str::to_owned)
}

fn compile_operations(
    args: &ProposeArgs,
    ids: &BTreeMap<String, String>,
    span_drafts: &BTreeMap<String, SourceSpanDraft>,
) -> Result<Vec<UserChangeOperation>, String> {
    let mut operations = Vec::new();
    for object in &args.proposed_objects {
        if semantic::is_semantic(&object.kind) {
            let object_id = object
                .target_id
                .clone()
                .or_else(|| ids.get(&object.local_ref).cloned())
                .ok_or_else(|| format!("missing object id for {}", object.local_ref))?;
            operations.push(semantic::compile(object, object_id, ids)?);
            continue;
        }
        if !matches!(object.kind.as_str(), "source_unit" | "source_span") {
            continue;
        }
        let object_id = object
            .target_id
            .clone()
            .or_else(|| ids.get(&object.local_ref).cloned())
            .ok_or_else(|| format!("missing object id for {}", object.local_ref))?;
        if object.kind == "source_span" {
            let draft = span_drafts
                .get(&object.local_ref)
                .cloned()
                .ok_or_else(|| format!("missing validated span for {}", object.local_ref))?;
            operations.push(UserChangeOperation::CreateSourceSpan { object_id, draft });
            continue;
        }
        match object.op.as_str() {
            "create" => {
                let mut payload = object.payload.clone().ok_or("missing payload")?;
                resolve_payload_refs(&mut payload, ids)?;
                let draft: SourceUnitDraft =
                    serde_json::from_value(payload).map_err(|e| e.to_string())?;
                operations.push(UserChangeOperation::CreateSourceUnit { object_id, draft });
            }
            "edit" => {
                let mut changes = object.changes.clone().ok_or("missing changes")?;
                resolve_change_refs(&mut changes, ids)?;
                let changes: SourceUnitChanges =
                    serde_json::from_value(changes).map_err(|e| e.to_string())?;
                operations.push(UserChangeOperation::EditSourceUnit {
                    object_id,
                    expected_revision: object
                        .expected_revision
                        .clone()
                        .ok_or("missing expected_revision")?,
                    changes,
                });
            }
            _ => return Err(format!("unsupported source_unit op {}", object.op)),
        }
    }
    for relation in &args.proposed_relations {
        if relation.kind != "source_relation" {
            continue;
        }
        let object_id = relation
            .target_id
            .clone()
            .or_else(|| ids.get(&relation.local_ref).cloned())
            .ok_or_else(|| format!("missing relation id for {}", relation.local_ref))?;
        match relation.op.as_str() {
            "create" => operations.push(UserChangeOperation::CreateSourceRelation {
                object_id,
                draft: SourceRelationDraft {
                    relation: relation.relation.ok_or("missing relation")?,
                    source: resolve_ref(relation.source.as_deref().ok_or("missing source")?, ids)?,
                    target: resolve_ref(relation.target.as_deref().ok_or("missing target")?, ids)?,
                    evidence_spans: relation
                        .evidence_spans
                        .iter()
                        .map(|value| resolve_ref(value, ids))
                        .collect::<Result<Vec<_>, _>>()?,
                },
            }),
            "edit" => {
                let mut changes = relation.changes.clone().ok_or("missing changes")?;
                resolve_change_refs(&mut changes, ids)?;
                let changes: SourceRelationChanges =
                    serde_json::from_value(changes).map_err(|e| e.to_string())?;
                operations.push(UserChangeOperation::EditSourceRelation {
                    object_id,
                    expected_revision: relation
                        .expected_revision
                        .clone()
                        .ok_or("missing expected_revision")?,
                    changes,
                });
            }
            "retire" => operations.push(UserChangeOperation::RetireObject {
                object_id,
                expected_revision: relation
                    .expected_revision
                    .clone()
                    .ok_or("missing expected_revision")?,
            }),
            _ => return Err(format!("unsupported source_relation op {}", relation.op)),
        }
    }
    Ok(operations)
}

fn resolve_payload_refs(payload: &mut Value, ids: &BTreeMap<String, String>) -> Result<(), String> {
    if let Some(parent) = payload.get_mut("parent")
        && let Some(value) = parent.as_str()
    {
        *parent = Value::String(resolve_ref(value, ids)?);
    }
    if let Some(spans) = payload.get_mut("source_spans")
        && let Some(values) = spans.as_array_mut()
    {
        for value in values {
            if let Some(text) = value.as_str() {
                *value = Value::String(resolve_ref(text, ids)?);
            }
        }
    }
    resolve_local_reference_refs(payload, ids)?;
    Ok(())
}

fn resolve_local_reference_refs(
    container: &mut Value,
    ids: &BTreeMap<String, String>,
) -> Result<(), String> {
    let Some(items) = container
        .get_mut("local_references")
        .and_then(Value::as_array_mut)
    else {
        return Ok(());
    };
    for item in items {
        if let Some(span) = item.get_mut("source_span")
            && let Some(text) = span.as_str()
        {
            *span = Value::String(resolve_ref(text, ids)?);
        }
        if let Some(targets) = item
            .get_mut("candidate_targets")
            .and_then(Value::as_array_mut)
        {
            for target in targets {
                if let Some(text) = target.as_str() {
                    *target = Value::String(resolve_ref(text, ids)?);
                }
            }
        }
    }
    Ok(())
}

fn resolve_change_refs(changes: &mut Value, ids: &BTreeMap<String, String>) -> Result<(), String> {
    if let Some(parent) = changes.get_mut("parent")
        && parent.get("action").and_then(Value::as_str) == Some("set")
        && let Some(value) = parent.get_mut("value")
        && let Some(value_text) = value.as_str()
    {
        let resolved = resolve_ref(value_text, ids)?;
        *value = Value::String(resolved);
    }
    for key in ["source", "target"] {
        if let Some(value) = changes.get_mut(key)
            && let Some(value_text) = value.as_str()
        {
            let resolved = resolve_ref(value_text, ids)?;
            *value = Value::String(resolved);
        }
    }
    if let Some(spans) = changes.get_mut("source_spans")
        && let Some(values) = spans.as_array_mut()
    {
        for value in values {
            if let Some(text) = value.as_str() {
                *value = Value::String(resolve_ref(text, ids)?);
            }
        }
    }
    if let Some(spans) = changes.get_mut("evidence_spans")
        && let Some(values) = spans.as_array_mut()
    {
        for value in values {
            if let Some(text) = value.as_str() {
                *value = Value::String(resolve_ref(text, ids)?);
            }
        }
    }
    resolve_local_reference_refs(changes, ids)?;
    Ok(())
}

fn resolve_ref(value: &str, ids: &BTreeMap<String, String>) -> Result<String, String> {
    let local = value.strip_prefix("$new:").unwrap_or(value);
    if let Some(id) = ids.get(local) {
        Ok(id.clone())
    } else {
        StableId::parse(value.to_owned())
            .map(|id| id.to_string())
            .map_err(|error| error.to_string())
    }
}

fn allocate_ids(
    change_set_id: &str,
    args: &ProposeArgs,
) -> Result<BTreeMap<String, String>, ToolError> {
    let mut ids = BTreeMap::new();
    for object in &args.proposed_objects {
        let id = if matches!(object.op.as_str(), "edit" | "retire") {
            object.target_id.clone().ok_or_else(|| {
                ToolError::new(
                    ToolErrorCode::InvalidArg,
                    "edit / retire requires target_id",
                )
            })?
        } else if semantic::is_semantic(&object.kind) {
            generated_id(
                semantic::id_kind(&object.kind),
                change_set_id,
                &object.local_ref,
            )
        } else if object.kind == "source_span" {
            object
                .payload
                .as_ref()
                .and_then(|payload| serde_json::from_value::<SourceSpanInput>(payload.clone()).ok())
                .and_then(|span| {
                    let artifact = StableId::parse(span.artifact_id).ok()?;
                    let range = TextByteRange {
                        start: span.md_byte_range.start,
                        end: span.md_byte_range.end,
                    };
                    (range.start < range.end)
                        .then(|| markdown_span_id(&artifact, &range).to_string())
                })
                .unwrap_or_else(|| generated_id("source-span", change_set_id, &object.local_ref))
        } else {
            generated_id("source-unit", change_set_id, &object.local_ref)
        };
        if ids.insert(object.local_ref.clone(), id).is_some() {
            return Err(ToolError::new(
                ToolErrorCode::InvalidArg,
                "duplicate local_ref",
            ));
        }
    }
    for relation in &args.proposed_relations {
        let id = if matches!(relation.op.as_str(), "edit" | "retire") {
            relation.target_id.clone().ok_or_else(|| {
                ToolError::new(
                    ToolErrorCode::InvalidArg,
                    "relation edit / retire requires target_id",
                )
            })?
        } else {
            generated_id("source-relation", change_set_id, &relation.local_ref)
        };
        if ids.insert(relation.local_ref.clone(), id).is_some() {
            return Err(ToolError::new(
                ToolErrorCode::InvalidArg,
                "duplicate local_ref",
            ));
        }
    }
    Ok(ids)
}

fn resolve_version(
    store: &mathscape_store_sqlite::SqliteArtifactStore,
    investigation_id: &str,
    args: &ProposeArgs,
) -> Result<(String, i64, Option<i64>), ToolError> {
    let Some(supersedes) = &args.supersedes else {
        let id = format!(
            "mathscape:change-set/{}",
            digest(format!("{investigation_id}\0{}", args.request_id).as_bytes())
        );
        return Ok((id, 1, None));
    };
    let Some((active, _)) = store
        .proposed_change(investigation_id, &supersedes.change_set_id, None)
        .map_err(internal)?
    else {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            "supersedes change_set was not found",
        )
        .with_details(json!({ "reason": "supersede_conflict" })));
    };
    let active_proposal_fingerprint = active
        .result
        .get("proposal_fingerprint")
        .and_then(Value::as_str)
        .unwrap_or("");
    if active.version != supersedes.version
        || active_proposal_fingerprint != supersedes.proposal_fingerprint
        || !matches!(active.state.as_str(), "staged" | "blocked")
    {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            "supersedes does not match the active proposal",
        )
        .with_details(json!({ "reason": "supersede_conflict" })));
    }
    Ok((
        supersedes.change_set_id.clone(),
        active.version + 1,
        Some(active.version),
    ))
}

fn proposal_fingerprint(args: &ProposeArgs) -> Result<String, ToolError> {
    let mut value = serde_json::to_value(args).map_err(internal)?;
    if let Some(object) = value.as_object_mut() {
        object.remove("request_id");
        object.remove("supersedes");
    }
    Ok(format!(
        "sha256:{}",
        digest(canonical_json(&value).as_bytes())
    ))
}

fn request_fingerprint(args: &ProposeArgs) -> Result<String, ToolError> {
    let value = serde_json::to_value(args).map_err(internal)?;
    Ok(format!(
        "sha256:{}",
        digest(canonical_json(&value).as_bytes())
    ))
}

fn canonical_json(value: &Value) -> String {
    match value {
        Value::Object(object) => {
            let mut entries = object.iter().collect::<Vec<_>>();
            entries.sort_by_key(|(key, _)| *key);
            let mut output = String::from("{");
            for (index, (key, value)) in entries.into_iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                output.push_str(&serde_json::to_string(key).unwrap());
                output.push(':');
                output.push_str(&canonical_json(value));
            }
            output.push('}');
            output
        }
        Value::Array(values) => format!(
            "[{}]",
            values
                .iter()
                .map(canonical_json)
                .collect::<Vec<_>>()
                .join(",")
        ),
        _ => serde_json::to_string(value).unwrap(),
    }
}

fn request_id_for_planner(round: &str, request_id: &str) -> String {
    format!(
        "mathscape:proposal-request/{}",
        digest(format!("{round}\0{request_id}").as_bytes())
    )
}

fn generated_id(kind: &str, change_set_id: &str, local_ref: &str) -> String {
    format!(
        "mathscape:{kind}/{}",
        digest(format!("{change_set_id}\0{local_ref}").as_bytes())
    )
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn reverse_lookup(ids: &BTreeMap<String, String>, object_id: Option<&str>) -> Option<String> {
    object_id.and_then(|object_id| {
        ids.iter()
            .find_map(|(local_ref, id)| (id == object_id).then(|| local_ref.clone()))
    })
}

fn collect_agent_debts(args: &ProposeArgs) -> Vec<Value> {
    args.proposed_objects
        .iter()
        .flat_map(|item| {
            item.debts.iter().map(|debt| {
                json!({
                    "kind": "agent_declared",
                    "local_ref": item.local_ref,
                    "value": debt
                })
            })
        })
        .chain(args.proposed_relations.iter().flat_map(|item| {
            item.debts.iter().map(|debt| {
                json!({
                    "kind": "agent_declared",
                    "local_ref": item.local_ref,
                    "value": debt
                })
            })
        }))
        .collect()
}
/// Records which other change-set versions this proposal builds on.
///
/// Every `mathscape:` reference must be either an object of this proposal,
/// present in the accepted map, or staged by an active version of the same
/// investigation; otherwise `dangling_staged_ref`. A reference staged only by
/// a `blocked` version yields `dependency_blocked`. A span id staged by
/// several versions depends on the earliest creator (span ids are
/// content-addressed, so they are the same span).
fn resolve_staged_dependencies(
    versions: &[PendingChangeSet],
    snapshot: &MapEditSnapshot,
    investigation_id: &str,
    current_change_set_id: &str,
    current_version: i64,
    args: &ProposeArgs,
    ids: &BTreeMap<String, String>,
) -> (Vec<ChangeSetDependency>, Vec<Diagnostic>) {
    let in_head: BTreeSet<&str> = snapshot
        .objects
        .iter()
        .map(|object| object.object_id.as_str())
        .collect();
    let mut candidates = versions
        .iter()
        .filter(|item| {
            item.record.change_set_id != current_change_set_id
                && matches!(item.record.state.as_str(), "staged" | "blocked")
        })
        .collect::<Vec<_>>();
    candidates.sort_by(|a, b| {
        (
            a.record.state != "staged",
            &a.record.created_at,
            &a.record.change_set_id,
        )
            .cmp(&(
                b.record.state != "staged",
                &b.record.created_at,
                &b.record.change_set_id,
            ))
    });
    let mut dependencies = BTreeMap::<ChangeSetKey, BTreeSet<String>>::new();
    let mut diagnostics = Vec::new();
    for value in proposal_reference_values(args) {
        let created_here = args.proposed_objects.iter().any(|o| {
            !matches!(o.op.as_str(), "edit" | "retire") && ids.get(&o.local_ref) == Some(&value)
        }) || args.proposed_relations.iter().any(|r| {
            !matches!(r.op.as_str(), "edit" | "retire") && ids.get(&r.local_ref) == Some(&value)
        });
        if created_here || in_head.contains(value.as_str()) {
            continue;
        }
        let target = candidates.iter().find(|candidate| {
            staged_ids_of(&candidate.record).any(|id| id == value)
                || operation_targets(&candidate.record).contains(&value)
        });
        let Some(target) = target else {
            diagnostics.push(Diagnostic::error(
                "dangling_staged_ref",
                format!("{value} 既不在正式地图中，也不是本调查活动 staged 提案的对象"),
                None,
            ));
            continue;
        };
        if target.record.state != "staged" {
            diagnostics.push(Diagnostic::error(
                "dependency_blocked",
                format!(
                    "{value} 由 {}@{} 提出，该版本当前 {}",
                    target.record.change_set_id, target.record.version, target.record.state
                ),
                None,
            ));
        }
        dependencies
            .entry((target.record.change_set_id.clone(), target.record.version))
            .or_default()
            .insert(value);
    }
    let dependencies = dependencies
        .into_iter()
        .map(
            |((change_set_id, version), referenced)| ChangeSetDependency {
                dependent_change_set_id: current_change_set_id.to_owned(),
                dependent_version: current_version,
                depends_on_change_set_id: change_set_id,
                depends_on_version: version,
                investigation_id: investigation_id.to_owned(),
                referenced_ids: referenced.into_iter().collect(),
            },
        )
        .collect();
    (dependencies, diagnostics)
}

fn staged_ids_of(record: &ProposedChangeRecord) -> impl Iterator<Item = &str> {
    record
        .result
        .get("staged_ids")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|ids| ids.values().filter_map(Value::as_str))
}

/// Object ids created by a version's compiled operations (covers versions
/// whose `staged_ids` were cleared when they became blocked later).
fn operation_targets(record: &ProposedChangeRecord) -> BTreeSet<String> {
    crate::investigation::record_operations(record)
        .iter()
        .filter_map(|operation| operation.created_object_id().map(str::to_owned))
        .collect()
}

fn closure_diagnostic(error: &ClosureError) -> Diagnostic {
    Diagnostic::error(error.code(), error.message(), None)
}

fn proposal_reference_values(args: &ProposeArgs) -> Vec<String> {
    let mut refs = Vec::new();
    for object in &args.proposed_objects {
        object
            .payload
            .as_ref()
            .into_iter()
            .for_each(|value| collect_string_refs(value, &mut refs));
        object
            .changes
            .as_ref()
            .into_iter()
            .for_each(|value| collect_string_refs(value, &mut refs));
    }
    for relation in &args.proposed_relations {
        relation
            .source
            .iter()
            .chain(relation.target.iter())
            .for_each(|value| refs.push(value.clone()));
        refs.extend(relation.evidence_spans.iter().cloned());
    }
    refs.into_iter()
        .filter(|value| value.starts_with("mathscape:"))
        .collect()
}

fn collect_string_refs(value: &Value, output: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                if matches!(key.as_str(), "parent" | "source" | "target" | "source_span")
                    || matches!(
                        key.as_str(),
                        "source_spans" | "evidence_spans" | "candidate_targets"
                    )
                    || semantic::REFERENCE_KEYS.contains(&key.as_str())
                {
                    match value {
                        Value::String(value) => output.push(value.clone()),
                        Value::Array(values) => output
                            .extend(values.iter().filter_map(Value::as_str).map(str::to_owned)),
                        Value::Object(inner) => {
                            if let Some(v) = inner.get("value").and_then(Value::as_str) {
                                output.push(v.to_owned());
                            } else {
                                collect_string_refs(value, output);
                            }
                        }
                        _ => {}
                    }
                } else {
                    collect_string_refs(value, output);
                }
            }
        }
        Value::Array(values) => values
            .iter()
            .for_each(|value| collect_string_refs(value, output)),
        _ => {}
    }
}

fn diagnostic_value(item: &Diagnostic) -> Value {
    json!({
        "level": match item.level {
            Level::Error => "error",
            Level::Warn => "warn",
            Level::Info => "info",
        },
        "code": item.code,
        "message": item.message,
        "local_ref": item.local_ref,
        "target_id": item.target_id
    })
}

fn has_errors(diagnostics: &[Diagnostic]) -> bool {
    diagnostics.iter().any(Diagnostic::is_error)
}

fn internal(error: impl std::fmt::Display) -> ToolError {
    ToolError::new(ToolErrorCode::Internal, error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pdf() -> StableId {
        StableId::parse("mathscape:artifact/sha256/".to_owned() + &"1".repeat(64)).unwrap()
    }

    fn context(markers: Vec<(u64, u64, u32)>, pages: Option<(u32, u32)>) -> SnapshotContext {
        SnapshotContext {
            source: String::new(),
            blocks: Vec::new(),
            active_errata: LoadedErrata::default(),
            markers,
            pdf: Ok((pdf(), pages)),
        }
    }

    fn range(start: u64, end: u64) -> ByteRangeInput {
        ByteRangeInput { start, end }
    }

    #[test]
    fn marker_ids_are_zero_based_pdf_indices_on_multi_page_snapshots() {
        // Pages 31–32 (1-based) were converted; Marker numbers them {30}, {31}.
        let ctx = context(vec![(0, 20, 30), (100, 120, 31)], Some((31, 32)));
        let first = map_page(&ctx, &range(25, 60)).unwrap();
        assert_eq!(first.pdf_page_index(), 30);
        assert_eq!(first.marker_page_id(), Some(30));
        let second = map_page(&ctx, &range(130, 160)).unwrap();
        assert_eq!(second.pdf_page_index(), 31);
        // Crossing the {31} marker spans two pages.
        assert!(map_page(&ctx, &range(60, 130)).is_err());
        // A marker outside the snapshot's covered pages is inconsistent.
        let bad = context(vec![(0, 20, 5)], Some((31, 32)));
        assert!(map_page(&bad, &range(25, 30)).is_err());
    }

    /// Marker's real layout: the first page segment starts at byte 0 with
    /// blank lines before its own `{7}------` marker (snapshot b1455).
    fn marked_source() -> (SnapshotContext, [usize; 4]) {
        let dashes = "-".repeat(48);
        let source = format!("\n\n{{7}}{dashes}\n\n习题 8 A\n\n{{8}}{dashes}\n\n习题 9 B\n");
        let m7 = source.find("{7}").unwrap();
        let m8 = source.find("{8}").unwrap();
        let a_end = source.find("A").unwrap() + 1;
        let b_end = source.find("B").unwrap() + 1;
        let marker_len = 3 + dashes.len();
        let ctx = SnapshotContext {
            source: source.clone(),
            blocks: Vec::new(),
            active_errata: LoadedErrata::default(),
            markers: vec![
                (m7 as u64, (m7 + marker_len) as u64, 7),
                (m8 as u64, (m8 + marker_len) as u64, 8),
            ],
            pdf: Ok((pdf(), Some((8, 9)))),
        };
        (ctx, [m8, m8 + marker_len, a_end, b_end])
    }

    #[test]
    fn leading_own_page_marker_and_trailing_next_marker_do_not_cross_pages() {
        let (ctx, [m8, m8_end, a_end, b_end]) = marked_source();
        let to = |end: usize| range(0, end as u64);
        // 0..end of A, and the served first-page segment 0..{8}.
        assert_eq!(map_page(&ctx, &to(a_end)).unwrap().pdf_page_index(), 7);
        assert_eq!(map_page(&ctx, &to(m8)).unwrap().pdf_page_index(), 7);
        // Including the whole {8} marker but no page-9 content: still page 8.
        assert_eq!(map_page(&ctx, &to(m8_end)).unwrap().pdf_page_index(), 7);
        assert_eq!(map_page(&ctx, &to(m8_end + 2)).unwrap().pdf_page_index(), 7);
        // Real page-9 content after {8}: crosses pages.
        assert!(map_page(&ctx, &to(b_end)).is_err());
        // A range starting at {8} maps to page 9.
        let ninth = map_page(&ctx, &range(m8 as u64, b_end as u64)).unwrap();
        assert_eq!(ninth.pdf_page_index(), 8);
        // Only markers and whitespace: nothing to attribute.
        assert!(map_page(&ctx, &range(m8 as u64, m8_end as u64)).is_err());
        assert!(map_page(&ctx, &range(0, 2)).is_err());
        let m7_end = ctx.markers[0].1;
        assert!(map_page(&ctx, &range(0, m7_end + 2)).is_err());
    }

    #[test]
    fn unmarked_snapshots_map_only_when_they_cover_one_page() {
        let single = map_page(&context(vec![], Some((7, 7))), &range(0, 5)).unwrap();
        assert_eq!(single.pdf_page_index(), 6);
        assert_eq!(single.marker_page_id(), None);
        assert!(map_page(&context(vec![], Some((7, 9))), &range(0, 5)).is_err());
        assert!(map_page(&context(vec![], None), &range(0, 5)).is_err());
        let mut unknown = context(vec![(0, 5, 1)], None);
        unknown.pdf = Err("no view".into());
        assert!(map_page(&unknown, &range(6, 9)).is_err());
    }
}
