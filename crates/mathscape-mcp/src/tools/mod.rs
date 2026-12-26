//! Tool catalog and dispatch. The order and text of [`tool_definitions`] are
//! part of the contract (§2.1): fixed, independent of the task, so harness
//! prompt caches stay stable. Change them only together with the contract.

mod ask;
mod canonical;
mod claim;
mod curation;
mod ensure;
mod errata;
mod graph;
mod grep;
mod ink;
mod inquiry;
mod lean;
mod locate;
mod material;
mod outline;
mod pdf_image;
mod propose;
mod read;
mod review;
mod sage;
mod scene;
mod search;
mod sketch;
mod stage;

use mathscape_agent::{ToolError, ToolErrorCode};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::McpWorkspace;

pub use ask::{MAX_OPTION_CHARS, MAX_OPTIONS, MAX_QUESTION_CHARS, MIN_OPTIONS};
pub use ensure::{
    ENSURE_POLICY_VERSION, EnsurePolicy, EnsureReport, EnsureRun, EnsureStatus,
    ensure_canonical_pages,
};
pub use graph::{
    DEFAULT_EDGE_TYPES, DEFAULT_MAX_EDGES, DEFAULT_MAX_NODES, MAX_DEPTH, MAX_EDGES, MAX_NODES,
    MAX_SEEDS, MAX_VISITED, RELATION_TYPES,
};
pub use grep::{MAX_GREP_HITS, MAX_SCAN_BYTES};
pub use ink::{
    CROP_MARGIN, DEFAULT_MAX_BYTES, DEFAULT_MAX_EDGE_PX, FADED_OPACITY, MAX_MAX_BYTES,
    MAX_MAX_EDGE_PX, MAX_NODE_ID_CHARS, MAX_PAGE_INDEX, MIN_MAX_BYTES, MIN_MAX_EDGE_PX,
};
pub use locate::MAX_LOCATE_CANDIDATES;
pub use outline::{
    MAX_DIAGNOSTIC_MESSAGE_CHARS, MAX_OUTLINE_DIAGNOSTICS, MAX_OUTLINE_ENTRIES,
    MAX_OUTLINE_ENTRIES_BYTES, MAX_OUTLINE_TITLE_CHARS,
};
pub use propose::{MAX_LIST_CHANGE_SETS, ValidatedAmendment, validate_proposal_amendment};
pub use read::MAX_READ_BYTES;

pub const WORKSPACE_SEARCH: &str = "workspace.search";
pub const MATERIAL_READ: &str = "material.read";
pub const MATERIAL_GREP: &str = "material.grep";
pub const PDF_OUTLINE: &str = "pdf.outline";
pub const GRAPH_GET: &str = "graph.get";
pub const GRAPH_NEIGHBORHOOD: &str = "graph.neighborhood";
pub const INK_PAGE_IMAGE: &str = "ink.page_image";
pub const PDF_PAGE_IMAGE: &str = "pdf.page_image";
pub const MATHLIB_SEARCH: &str = "mathlib.search";
pub const LEAN_CHECK: &str = "lean.check";
pub const ARTIFACT_STAGE: &str = "artifact.stage";
pub const PROPOSE_CHANGES: &str = "propose_changes";
pub const GET_CHANGE_SET: &str = "get_change_set";
pub const MATERIAL_LOCATE: &str = "material.locate";
pub const LIST_CHANGE_SETS: &str = "list_change_sets";
pub const USER_ASK: &str = "user.ask";
pub const SAGE_DOCS: &str = "sage.docs";
pub const SAGE_PROBE: &str = "sage.probe";
pub const SCENE_PROPOSE: &str = "scene.propose";
pub const SCENE_GET: &str = "scene.get";
pub const INQUIRY_LIST: &str = "inquiry.list";
pub const CURATION_REQUEST: &str = "curation.request";
pub const INGEST_PROPOSE: &str = "ingest.propose";
pub const SKETCH_PROPOSE: &str = "sketch.propose";
pub const SKETCH_GET: &str = "sketch.get";
pub const CLAIM_UPSERT: &str = "claim.upsert";
pub const REVIEW_RECORD_VERDICT: &str = "review.record_verdict";

/// Version of the `tools/list` table (names, descriptions, input schemas)
/// that the bundled `mathscape-worknet` skill is written against; the skill
/// frontmatter's `tool_schema_version` must equal it. Bump it whenever
/// [`tool_definitions`] changes — `tool_table_fingerprint_is_pinned` fails
/// until the version and the pinned fingerprint are updated together.
///
/// `/14`: `propose_changes` gained `source_span`, `$new:` references and
/// cross-proposal references (PR-B); the table still has 13 tools.
/// `/15`: new read-only `material.locate` (14 tools); `material.read`
/// documents single-snapshot `served_segments` and `page_markers_absent`.
/// `/16`: new read-only `list_change_sets` (15 tools) so a later round can
/// find its own change sets and revise one with `supersedes`;
/// `material.locate` documents `page_markers_absent` / `page_unresolved`;
/// `propose_changes` documents page granularity and `supersedes`.
/// `/17`: `propose_changes` accepts the semantic layer (semantic_entity,
/// alignment, debt, dialect_scope; retire of semantic objects; editable
/// `home_theory` and `aliases`), `workspace.search` searches `theory` and
/// `semantic_entity` (incl. `scope="investigation"`), and `graph.get` /
/// `graph.neighborhood` navigate semantic nodes and relations
/// (docs/semantic-write-contract.md).
/// `/18`: `graph.neighborhood` adds typed-hop `preset` (`heuristic` default
/// when `edge_types` is omitted, plus `structural`, `semantic_only`, `raw`)
/// and projects `uses_entity`, `of_concept`, and `paid_by` relations.
/// `/19`: `propose_changes` accepts `retire` of a `source_relation` (in
/// either array) and reports a misplaced relation create / edit as
/// `wrong_slot`.
/// `/20`: new non-blocking `user.ask` (16 tools) for structured user
/// clarification (`pending_questions` + `next: "end_turn"` + same-round
/// `awaiting_user` guard on `propose_changes`).
/// `/21`: Stage 2 (S2 complete + S3 first half): `propose_changes` supports
/// cohesive `guards` / `branches` / `exclusions`, `target_branches`,
/// `local_symbols`, `representation_core` and `representation_binding`;
/// `workspace.search` adds `representation_core`; `graph.get` /
/// `graph.neighborhood` add `representation_core` and `binds_representation`.
/// `/22`: SageMath / SymPy computational probe layer (Proposal 1 Slice 1):
/// adds read-only `sage.docs` (live runtime API introspection) and `sage.probe`
/// (pure-Python symbolic/numerical probe with immutable `SageProbeReceipt v0`,
/// explicit `backend_kind` and `exactness`, never `kernel_verified`).
/// `/23`: Declarative Math Scene IR v0 layer (Proposal 1 Slice 2a):
/// adds `scene.propose` (validates and persists immutable `matrix_stepper`
/// scenes with epistemic caveats and optional `SageProbeReceipt` binding) and
/// `scene.get` (reads stored scenes by content-addressed `scene_id`).
/// `/24`: Extends `scene.propose` (Proposal 1 Slice 2b) with `vector_space_3d`
/// (controlled Three.js 3D subspace/hyperplane/slider viewer) and `composite`
/// (two-pane linked scenes, e.g. `matrix_stepper` + `vector_space_3d`).
/// `/25`: Learner-layer inquiries (docs/proposals/inquiry-anchored-learning-map-v0.1.md):
/// new read-only `inquiry.list` (21 tools); `propose_changes` accepts
/// `serves` (inquiry ids or `"exploration"`).
/// `/26`: Demonstration receipts & listening rounds (`inquiry.list` includes receipts).
/// `/27`: Inquiry curation & dossier (`curation.request` + `ingest.propose`, 23 tools).
/// `/28`: Controlled sandboxed interactive sketch explainers (`sketch.propose` +
/// `sketch.get`, 25 tools; Proposal 1 §9).
/// `/29`: Slice G shelf search & grep coverage (`workspace.search` adds `shelf`
/// kind, `include_shelf`, `inquiry_id`; `material.grep` adds `shelf_paths`,
/// `include_shelf`, `inquiry_id`; `scene.propose` and `sage.probe` accept
/// optional `inquiry_id` for archive indexing).
/// `/30`: EMIR E1 shared `SemanticKind` subclasses (`mathematical_object`,
/// `proof` outline-only, `method_pattern` with dual-instance promotion and
/// optional `trigger_cues` hook E-H2); `workspace.search` adds optional
/// `semantic_kind` filter; `graph.neighborhood` adds `defined_by`,
/// `proves_declaration`, `uses_method`, `instantiated_by`, `uses_representation`.
/// `/31`: EMIR E2 proof-local layer (`proof_context`, `proof_state`,
/// `proof_transition` with optional `instantiations` hook E-H3,
/// `expression_candidate`, embedded `LocalAssumption`, `Debt.attached_to`
/// extension, `proof` `root_state`/`transition_refs`/`terminal_state_refs`,
/// and `structural_completeness` = `outline_only | transition_partial |
/// transition_closed`); `graph.get` attaches read-time `effective_assumptions`
/// on `proof_context`; `graph.neighborhood` adds the 4 node kinds, 11
/// proof-local relation types, and `proof_local` preset (collapsed out of
/// `heuristic` / `semantic_only` by default).
/// `/32`: EMIR E3 — `propose_changes` adds `evidence`, `operational_profile`,
/// and `theory_adapter`, opens `dialect_scope.parent_scope` (cycle-checked) and
/// addressable `local_symbols[].symbol_id`, exposes addressable
/// `source_unit.local_references`, extends `alignment.source` (string id or
/// `{dialect_scope, symbol_id}`), adds `E-H1` (`evidence.broken_guards`,
/// `alignment.target_guards`) and `E-H3` (`representation_binding.symbol_map[].symbol_id`),
/// adds `evidence_refs` / `theory_adapter` / `operational_profile` /
/// `default_profile` / `proof.formal_evidence_refs`, verifies `evidence.receipt_refs`
/// against local Sage/Lean/Scene/Sketch stores, and extends `graph.get` /
/// `graph.neighborhood` with the 3 node kinds, 7 relations, and `source_symbol_id`.
/// `/33`: EMIR E4 — `propose_changes` adds `inference` (D, AND-hyperedge),
/// `transport` (T, E-D1 Option A), and `macro` (X, expandable, hook E-H2
/// `trigger_cues`), opens `proof.inference_refs`, `method_pattern.macro_refs`,
/// `proof_transition.transport_ref` (`unidirectional_transport_reversal`),
/// expands `Debt.attached_to` & `FailureMode` (`step|branch|transport`),
/// tightens `representation_core` edit whitelist (removes `carrier`/`binders`),
/// rejects the 12 system-issued kinds with `forbidden_system_kind`;
/// `workspace.search` adds `transport` & `macro` (indexing `trigger_cues`);
/// `graph.get` / `graph.neighborhood` adds the 3 node kinds, 13 relations,
/// `direction_semantics`, `reuse_sites`, and derived `extension_event`.
/// `/34`: C1 participatory working claims (`docs/proposals/participatory-subgraph-v0.1.md` §4):
/// adds round-bound draft-only `claim.upsert` (26 tools) for creating and updating
/// the single active `WorkingClaim` per inquiry (`sketching | probing | agreed_gap | converged`)
/// without touching formal `map_objects`.
/// `/35`: C2 claim provenance & R4 async review loop (`docs/proposals/participatory-subgraph-v0.1.md` §4.5–4.6):
/// `propose_changes` accepts optional top-level `origin_draft_id` linking compiled proposals
/// back to a participatory `WorkingClaim` (auto-promoting on accept/partial-accept);
/// adds round-bound metadata-only `review.record_verdict` (27 tools) for recording
/// asynchronous `confirmed` or `counterexample_warning` verdicts on accepted map objects
/// after substantive user amendments (D18 / V7).
pub const TOOL_SCHEMA_VERSION: &str = "mathscape-mcp/35";

/// sha256 of the serialized [`tool_definitions`] with object keys sorted (so
/// the value does not depend on serde_json's `preserve_order` feature), for
/// pinning the schema.
pub fn tool_table_fingerprint() -> String {
    use sha2::{Digest, Sha256};
    fn sorted(value: &Value) -> Value {
        match value {
            Value::Object(map) => {
                let mut entries: Vec<_> = map.iter().collect();
                entries.sort_by(|a, b| a.0.cmp(b.0));
                Value::Object(
                    entries
                        .into_iter()
                        .map(|(key, value)| (key.clone(), sorted(value)))
                        .collect(),
                )
            }
            Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
            other => other.clone(),
        }
    }
    let table = Value::Array(tool_definitions().iter().map(sorted).collect());
    let bytes = serde_json::to_vec(&table).expect("tool definitions serialize");
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Stable `tools/list` order. New tools are appended; existing entries stay put.
pub const TOOL_NAMES: [&str; 27] = [
    WORKSPACE_SEARCH,
    MATERIAL_READ,
    MATERIAL_GREP,
    PDF_OUTLINE,
    GRAPH_GET,
    GRAPH_NEIGHBORHOOD,
    INK_PAGE_IMAGE,
    PDF_PAGE_IMAGE,
    MATHLIB_SEARCH,
    LEAN_CHECK,
    ARTIFACT_STAGE,
    PROPOSE_CHANGES,
    GET_CHANGE_SET,
    MATERIAL_LOCATE,
    LIST_CHANGE_SETS,
    USER_ASK,
    SAGE_DOCS,
    SAGE_PROBE,
    SCENE_PROPOSE,
    SCENE_GET,
    INQUIRY_LIST,
    CURATION_REQUEST,
    INGEST_PROPOSE,
    SKETCH_PROPOSE,
    SKETCH_GET,
    CLAIM_UPSERT,
    REVIEW_RECORD_VERDICT,
];

/// MCP `annotations` for the read-only tools.
///
/// Codex treats a missing `readOnlyHint` as destructive (`destructiveHint`
/// defaults to true). Under `approvalPolicy: never` that becomes
/// "MCP tool call requires approval, but approval policy is never" and the
/// call never runs. The catalog is read-only except for the bounded
/// `material.read` ensure and `artifact.stage` staging exception; see their
/// specific annotations below.
pub fn read_only_annotations() -> Value {
    json!({
        "readOnlyHint": true,
        "destructiveHint": false,
        "openWorldHint": false,
    })
}

/// `material.read` may run a bounded Marker ensure on a scanned PDF and add a
/// new immutable snapshot to the workspace parse cache, so it is honestly not
/// read-only. It never rewrites or deletes existing data
/// (`destructiveHint: false`), repeating a call reuses the snapshot
/// (`idempotentHint: true`) and Marker runs locally (`openWorldHint: false`).
pub fn material_read_annotations() -> Value {
    json!({
        "readOnlyHint": false,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false,
    })
}

pub fn artifact_stage_annotations() -> Value {
    stage::annotations()
}

fn with_annotations(mut definition: Value) -> Value {
    let annotations = match definition.get("name").and_then(Value::as_str) {
        Some(MATERIAL_READ) => material_read_annotations(),
        Some(ARTIFACT_STAGE) => artifact_stage_annotations(),
        Some(PROPOSE_CHANGES) => propose::propose_annotations(),
        Some(GET_CHANGE_SET) | Some(LIST_CHANGE_SETS) => propose::get_annotations(),
        Some(USER_ASK) => ask::annotations(),
        Some(CURATION_REQUEST) | Some(INGEST_PROPOSE) => curation::annotations(),
        Some(CLAIM_UPSERT) => claim::annotations(),
        Some(REVIEW_RECORD_VERDICT) => review::annotations(),
        _ => read_only_annotations(),
    };
    if let Some(object) = definition.as_object_mut() {
        object.insert("annotations".into(), annotations);
    }
    definition
}

/// `tools/list` entries, in [`TOOL_NAMES`] order.
pub fn tool_definitions() -> Vec<Value> {
    [
        search::definition(),
        read::definition(),
        grep::definition(),
        outline::definition(),
        graph::get_definition(),
        graph::neighborhood_definition(),
        ink::definition(),
        pdf_image::definition(),
        lean::search_definition(),
        lean::check_definition(),
        stage::definition(),
        propose::definition(),
        propose::get_definition(),
        locate::definition(),
        propose::list_definition(),
        ask::definition(),
        sage::docs_definition(),
        sage::probe_definition(),
        scene::propose_definition(),
        scene::get_definition(),
        inquiry::definition(),
        curation::request_definition(),
        curation::propose_definition(),
        sketch::propose_definition(),
        sketch::get_definition(),
        claim::definition(),
        review::definition(),
    ]
    .into_iter()
    .map(with_annotations)
    .collect()
}

/// What a successful tool call returns.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolOutput {
    /// The usual Phase0 envelope: the text block mirrors `structured`, which
    /// is also sent as `structuredContent`.
    Structured(Value),
    /// Same envelope with a pre-serialized text block (field order kept).
    Text { text: String, structured: Value },
    /// `ink.page_image` / `pdf.page_image` success (contract Phase1d §3.4):
    /// a metadata text block, then one image block, and **no**
    /// `structuredContent`.
    Image {
        text: String,
        png: Vec<u8>,
        mime_type: &'static str,
    },
}

/// Runs one tool. `None` means the tool name is unknown (a protocol error,
/// not a tool result). `Ok` carries the result with its business `status`;
/// `Err` is a call error (`invalid_arg|forbidden|internal`).
pub fn call(
    workspace: &McpWorkspace,
    name: &str,
    arguments: Value,
) -> Option<Result<ToolOutput, ToolError>> {
    let structured = |result: Result<Value, ToolError>| Some(result.map(ToolOutput::Structured));
    match name {
        WORKSPACE_SEARCH => structured(search::call(workspace, arguments)),
        MATERIAL_READ => structured(read::call(workspace, arguments)),
        MATERIAL_GREP => structured(grep::call(workspace, arguments)),
        PDF_OUTLINE => structured(outline::call(workspace, arguments)),
        GRAPH_GET => structured(graph::call_get(workspace, arguments)),
        GRAPH_NEIGHBORHOOD => structured(graph::call_neighborhood(workspace, arguments)),
        INK_PAGE_IMAGE => Some(ink::call(workspace, arguments)),
        PDF_PAGE_IMAGE => Some(pdf_image::call(workspace, arguments)),
        MATHLIB_SEARCH => structured(lean::search(workspace, arguments)),
        LEAN_CHECK => structured(lean::check(workspace, arguments)),
        ARTIFACT_STAGE => structured(stage::call(workspace, arguments)),
        PROPOSE_CHANGES => structured(propose::propose(workspace, arguments)),
        GET_CHANGE_SET => structured(propose::get(workspace, arguments)),
        MATERIAL_LOCATE => structured(locate::call(workspace, arguments)),
        LIST_CHANGE_SETS => structured(propose::list(workspace, arguments)),
        USER_ASK => structured(ask::call(workspace, arguments)),
        SAGE_DOCS => structured(sage::docs(workspace, arguments)),
        SAGE_PROBE => structured(sage::probe(workspace, arguments)),
        SCENE_PROPOSE => structured(scene::propose(workspace, arguments)),
        SCENE_GET => structured(scene::get(workspace, arguments)),
        INQUIRY_LIST => structured(inquiry::call(workspace, arguments)),
        CURATION_REQUEST => structured(curation::request(workspace, arguments)),
        INGEST_PROPOSE => structured(curation::propose(workspace, arguments)),
        SKETCH_PROPOSE => structured(sketch::propose(workspace, arguments)),
        SKETCH_GET => structured(sketch::get(workspace, arguments)),
        CLAIM_UPSERT => structured(claim::call(workspace, arguments)),
        REVIEW_RECORD_VERDICT => structured(review::call(workspace, arguments)),
        _ => None,
    }
}

/// `{ code, message }` diagnostic entry attached to a result.
pub(crate) fn diagnostic(code: &str, message: impl Into<String>) -> Value {
    json!({ "code": code, "message": message.into() })
}

/// Missing / null arguments are treated as `{}`; anything that does not
/// match the input DTO is `invalid_arg`.
pub(crate) fn parse_args<T: DeserializeOwned>(arguments: Value) -> Result<T, ToolError> {
    let arguments = match arguments {
        Value::Null => Value::Object(Map::new()),
        Value::Object(_) => arguments,
        _ => {
            return Err(ToolError::new(
                ToolErrorCode::InvalidArg,
                "tool arguments must be a JSON object",
            ));
        }
    };
    serde_json::from_value(arguments).map_err(|error| {
        ToolError::new(
            ToolErrorCode::InvalidArg,
            format!("invalid arguments: {error}"),
        )
    })
}

/// Serializes a result DTO into a JSON object.
pub(crate) fn to_object(value: impl serde::Serialize) -> Result<Map<String, Value>, ToolError> {
    match serde_json::to_value(value) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(ToolError::new(
            ToolErrorCode::Internal,
            "tool result did not serialize to an object",
        )),
        Err(error) => Err(ToolError::new(
            ToolErrorCode::Internal,
            format!("failed to serialize tool result: {error}"),
        )),
    }
}

#[cfg(test)]
mod schema_version_tests {
    use super::*;

    /// The tool table a given [`TOOL_SCHEMA_VERSION`] stands for. Changing a
    /// tool name, description or schema changes the fingerprint: bump
    /// `TOOL_SCHEMA_VERSION` (and the skill frontmatter) and re-pin.
    const PINNED: (&str, &str) = (
        "mathscape-mcp/35",
        "15fd2b718e36c98341f9184956e24911cd7daec8da7fa399959c7feea2fa80b0",
    );

    #[test]
    fn tool_table_fingerprint_is_pinned() {
        assert_eq!(
            (TOOL_SCHEMA_VERSION, tool_table_fingerprint().as_str()),
            PINNED,
            "the MCP tool table changed: bump TOOL_SCHEMA_VERSION and re-pin"
        );
    }
}
