//! `graph.get` / `graph.neighborhood`: thin read-only navigation over the
//! material landscape projection (`docs/phase1c-graph-contract.md`).
//!
//! Every call rebuilds the projection in memory from
//! `SqliteArtifactStore::landscape_snapshot()` with
//! [`mathscape_query::project_landscape`]; nothing is cached or written. The
//! projection already contains the synthetic bridges (`contains_span`,
//! `has_part` from `parent_unit`, `located_in`). Notes are not landscape
//! nodes: they are overlaid from the ink store (Phase1d-a) together with two
//! read-time edge kinds that are never persisted: `has_snapshot`
//! (note -> snapshot artifact, default) and `note_link` (note -> linked
//! target, opt-in). Overlay nodes and edges are indexed after the projection
//! ones, so every index below `projection.nodes().len()` (resp.
//! `projection.relations().len()`) is a landscape node (resp. relation).
//!
//! Nodes never carry body text. Instead they carry `parent_artifact_id` and a
//! `content_ref` that can be passed to `material.read` unchanged.
//!
//! Traversal (`graph.neighborhood`) is a BFS over entity hops: a relation is a
//! hyperedge that does not consume depth but counts toward `max_edges`.
//! `unknown` relations are never traversed or returned (fail-closed).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use mathscape_agent::{Scope, ToolError, ToolErrorCode, ToolStatus};
use mathscape_domain::{CanonicalMarkdownView, EntityKind, LifecycleStatus};
use mathscape_graph::{GraphProjection, HopClass, IncidenceDirection};
use mathscape_query::{LandscapeProjectionInput, SourceGraphProjectionError, project_landscape};
use mathscape_store_sqlite::{
    InkLinkTarget, SourceMapSnapshot, SqliteArtifactStore, StoredMapObject,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::material::{MARKDOWN_MEDIA_TYPE, PDF_MEDIA_TYPE};
use super::{GRAPH_GET, GRAPH_NEIGHBORHOOD, diagnostic, parse_args};
use crate::McpWorkspace;
use crate::investigation::{InvestigationMarks, investigation_landscape};

const GET_DESCRIPTION: &str = "Resolve one id from the material & semantic landscape graph (artifacts, source units, source spans, ink snapshots, notes, plus semantic_entity, representation_core, alignment, representation_binding, debt, dialect_scope, evidence, operational_profile, theory_adapter, inference, transport, macro, and proof-local proof_context, proof_state, proof_transition, expression_candidate) without expanding neighbors. Accepts any workspace.search hit id as-is (a snapshot_id is canonicalized to its snapshot artifact id; use canonical_id afterwards) and any graph id (source-span, source-relation, semantic-entity, representation-core, alignment, representation-binding, debt, dialect-scope, evidence, operational-profile, theory-adapter, inference, transport, macro, proof-context, proof-state, proof-transition, expression-candidate, projection-relation, conversion run). Returns kind (artifact|source_span|source_unit|semantic_entity|representation_core|debt|dialect_scope|evidence|operational_profile|theory_adapter|inference|transport|macro|proof_context|proof_state|proof_transition|expression_candidate|snapshot|note|relation|unsupported), entity_kind, label, lifecycle, parent_artifact_id, content_ref, semantic payload details (`semantic` for semantic/proof-local/E4 objects, plus read-time `effective_assumptions` for proof_context, `direction_semantics` for inference, and `reuse_sites` + `extension_event` for macro), plus edge_summary counts per relation and direction. No source body text: when content_ref is not null, call material.read with content_ref.artifact_id and content_ref.locator unchanged (md_byte_range, or pdf_pages 1-based). Notes, snapshots and ink spans get content_ref.type=ink_page (tool ink.page_image, node_id, page_id, stroke_ids for spans): pass content_ref.node_id and page_id to ink.page_image. content_ref is null with a content_unavailable diagnostic for units without located spans (no_span_locator; do not guess byte ranges), semantic objects (semantic_node), unsupported media, and relations. A missing id is status not_found with node null; an existing id of an unsupported kind is status ok with kind unsupported. Read-only.";

const NEIGHBORHOOD_DESCRIPTION: &str = "Bounded typed-hop exploration from one node_id or 1-8 seed_ids over the material & semantic landscape graph (synthetic bridges: contains_span unit->span, has_part parent->child, located_in span->artifact, conversion pdf->markdown, has_snapshot note->ink snapshot, in_theory entity/rep_core->theory, debt_on debt->holder, scope_of dialect_scope->anchor_unit, uses_entity entity/rep_core/transition->used, of_concept declaration/object/rep_core->concept, defined_by object->declaration, proves_declaration proof->declaration, uses_method proof->method_pattern, instantiated_by method_pattern->proof/source_unit, uses_representation method_pattern->rep_core, paid_by debt->payer, child_of_scope dialect_scope->parent_scope, evidences evidence->target, supported_by holder->evidence, backed_by_span evidence->span, profile_of operational_profile->rep_core, adapts_from theory_adapter->source, adapts_to theory_adapter->target_theory, transports_from source_rep->transport, transports_to transport->target_rep, implements_method macro->method_pattern, implemented_by_macro method_pattern->macro, defined_by_declaration macro->declaration, expands_to macro/inference->inner, note_link note->linked target; proof-local bridges collapsed out of heuristic/semantic_only by default: has_proof_root, has_proof_step, has_terminal_state, has_inference, child_of_context, in_dialect_scope, in_context, has_goal, from_state, to_state, located_at, uses_expression, has_premise premise->inference, concludes inference->conclusion, in_representation, invokes_macro, witnessed_by, uses_transport; plus aligns unit->semantic_entity, binds_representation dialect_scope->representation_core, and source relations). `preset` selects the typed-hop lens when `edge_types` is omitted: `heuristic` (default: 0-cost provenance & context attachment for conventions/debts, 1-cost intra-source reasoning and cross-book semantic/representation/transport/macro bridges, and hub-sink boundary on non-seed Theory shelves and foreign Artifacts; excludes proof-local internals), `structural` (single-source hierarchy & reasoning only), `semantic_only` (shared semantic, representation, transport & macro web only; excludes proof-local internals), `proof_local` (expands proof-local contexts, states, transitions, inferences, expression candidates and attached debts while sinking shared declarations/scopes/sources), or `raw` (legacy 1-relation-1-hop structural five [conversion, located_in, contains_span, has_part, has_snapshot]). Passing explicit `edge_types` without `preset` runs `raw` over those exact relation types; [] walks no edges. `depth` defaults to 1 (max 3; 0 = seeds only). `direction` defaults to both (out: from->to; in: to->from). `node_kinds` filters returned nodes only; traversal is not cut. `max_nodes` defaults to 40 (max 100), `max_edges` to 80 (max 200); over a cap returns status truncated, shallower layers first, never a dangling edge. Retired and trashed objects are hidden unless include_trashed; include_virtual must be false. Nodes carry depth, via_edge, parent_artifact_id and content_ref for material.read, never body text. Any missing seed makes the whole result not_found. Read-only.";

const SNAPSHOT_MEDIA_TYPE: &str = "application/vnd.mathscape.ink-snapshot+json";
const SYNTHETIC_PREFIX: &str = "mathscape:projection-relation/";
pub(super) const INK_SNAPSHOT_PREFIX: &str = "mathscape:ink-snapshot/";

pub const DEFAULT_DEPTH: u32 = 1;
pub const MAX_DEPTH: u32 = 3;
pub const DEFAULT_MAX_NODES: usize = 40;
pub const MAX_NODES: usize = 100;
pub const DEFAULT_MAX_EDGES: usize = 80;
pub const MAX_EDGES: usize = 200;
pub const MAX_SEEDS: usize = 8;
/// Entities visited by one BFS, including filtered and hidden ones.
pub const MAX_VISITED: usize = 2000;
/// Bytes offered by an `artifact_head` Markdown window (= `MAX_READ_BYTES`).
const ARTIFACT_HEAD_BYTES: u64 = 32 * 1024;
/// Most dangling-endpoint items listed in one diagnostic.
const MAX_DANGLING_LISTED: usize = 20;

/// Closed relation enum (contract §7 + semantic, E2 proof-local & E3 extensions), in contract order.
pub const RELATION_TYPES: [&str; 58] = [
    "conversion",
    "located_in",
    "contains_span",
    "has_part",
    "has_snapshot",
    "note_link",
    "states",
    "proves",
    "poses",
    "hints",
    "solves",
    "explains",
    "applies_method",
    "cites",
    "aligns",
    "binds_representation",
    "in_theory",
    "debt_on",
    "scope_of",
    "child_of_scope",
    "evidences",
    "supported_by",
    "backed_by_span",
    "profile_of",
    "adapts_from",
    "adapts_to",
    "uses_entity",
    "of_concept",
    "paid_by",
    "defined_by",
    "proves_declaration",
    "uses_method",
    "instantiated_by",
    "uses_representation",
    "transports_from",
    "transports_to",
    "implements_method",
    "implemented_by_macro",
    "defined_by_declaration",
    "expands_to",
    "has_proof_root",
    "has_proof_step",
    "has_terminal_state",
    "has_inference",
    "child_of_context",
    "in_dialect_scope",
    "in_context",
    "has_goal",
    "from_state",
    "to_state",
    "located_at",
    "uses_expression",
    "has_premise",
    "concludes",
    "in_representation",
    "invokes_macro",
    "witnessed_by",
    "uses_transport",
];
/// Default edges walked by `preset = "heuristic"` (excludes proof-local internals per E-D2).
const HEURISTIC_EDGE_TYPES: [&str; 40] = [
    "conversion",
    "located_in",
    "contains_span",
    "has_part",
    "has_snapshot",
    "note_link",
    "states",
    "proves",
    "poses",
    "hints",
    "solves",
    "explains",
    "applies_method",
    "cites",
    "aligns",
    "binds_representation",
    "in_theory",
    "debt_on",
    "scope_of",
    "child_of_scope",
    "evidences",
    "supported_by",
    "backed_by_span",
    "profile_of",
    "adapts_from",
    "adapts_to",
    "uses_entity",
    "of_concept",
    "paid_by",
    "defined_by",
    "proves_declaration",
    "uses_method",
    "instantiated_by",
    "uses_representation",
    "transports_from",
    "transports_to",
    "implements_method",
    "implemented_by_macro",
    "defined_by_declaration",
    "expands_to",
];
/// Default edges walked by `preset = "proof_local"`.
const PROOF_LOCAL_EDGE_TYPES: [&str; 23] = [
    "has_proof_root",
    "has_proof_step",
    "has_terminal_state",
    "has_inference",
    "child_of_context",
    "in_dialect_scope",
    "in_context",
    "has_goal",
    "from_state",
    "to_state",
    "located_at",
    "uses_expression",
    "has_premise",
    "concludes",
    "in_representation",
    "invokes_macro",
    "witnessed_by",
    "uses_transport",
    "expands_to",
    "debt_on",
    "evidences",
    "supported_by",
    "uses_entity",
];
pub const DEFAULT_EDGE_TYPES: [&str; 5] = [
    "conversion",
    "located_in",
    "contains_span",
    "has_part",
    "has_snapshot",
];
const STRUCTURAL_EDGE_TYPES: [&str; 16] = [
    "conversion",
    "located_in",
    "contains_span",
    "has_part",
    "has_snapshot",
    "note_link",
    "states",
    "proves",
    "poses",
    "hints",
    "solves",
    "explains",
    "applies_method",
    "cites",
    "scope_of",
    "child_of_scope",
];
const SEMANTIC_ONLY_EDGE_TYPES: [&str; 25] = [
    "aligns",
    "binds_representation",
    "in_theory",
    "debt_on",
    "evidences",
    "supported_by",
    "profile_of",
    "adapts_from",
    "adapts_to",
    "uses_entity",
    "of_concept",
    "defined_by",
    "proves_declaration",
    "uses_method",
    "instantiated_by",
    "uses_representation",
    "transports_from",
    "transports_to",
    "implements_method",
    "implemented_by_macro",
    "defined_by_declaration",
    "expands_to",
    "paid_by",
    "scope_of",
    "child_of_scope",
];
const PRESETS: [&str; 5] = [
    "heuristic",
    "structural",
    "semantic_only",
    "proof_local",
    "raw",
];
/// Tool that renders `ink_page` content refs (Phase1d-b).
const INK_PAGE_TOOL: &str = "ink.page_image";
/// Most stroke ids carried by one `ink_page` content ref.
const MAX_CONTENT_STROKE_IDS: usize = 50;
const NODE_KINDS: [&str; 19] = [
    "artifact",
    "source_span",
    "source_unit",
    "semantic_entity",
    "representation_core",
    "debt",
    "dialect_scope",
    "evidence",
    "operational_profile",
    "theory_adapter",
    "inference",
    "transport",
    "macro",
    "proof_context",
    "proof_state",
    "proof_transition",
    "expression_candidate",
    "snapshot",
    "note",
];

fn is_proof_local_kind(kind: &str) -> bool {
    matches!(
        kind,
        "proof_context" | "proof_state" | "proof_transition" | "expression_candidate" | "inference"
    )
}
const DIRECTIONS: [&str; 3] = ["both", "in", "out"];

// ---------------------------------------------------------------------------
// Tool definitions
// ---------------------------------------------------------------------------

fn scope_schema() -> Value {
    json!({
        "type": "string",
        "enum": ["accepted", "investigation"],
        "default": "accepted",
        "description": "accepted reads the formal map; investigation includes the current investigation's staged active versions.",
    })
}

pub(super) fn get_definition() -> Value {
    json!({
        "name": GRAPH_GET,
        "description": GET_DESCRIPTION,
        "inputSchema": {
            "type": "object",
            "properties": {
                "node_id": {
                    "type": "string",
                    "description": "Any workspace.search hit id (material, source_unit, snapshot, note) or graph id.",
                },
                "scope": scope_schema(),
            },
            "required": ["node_id"],
            "additionalProperties": false,
        },
    })
}

pub(super) fn neighborhood_definition() -> Value {
    json!({
        "name": GRAPH_NEIGHBORHOOD,
        "description": NEIGHBORHOOD_DESCRIPTION,
        "inputSchema": {
            "type": "object",
            "properties": {
                "node_id": {
                    "type": "string",
                    "description": "Single seed. Give exactly one of node_id or seed_ids.",
                },
                "seed_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "minItems": 1,
                    "maxItems": MAX_SEEDS,
                    "uniqueItems": true,
                    "description": "1-8 distinct seeds. Give exactly one of node_id or seed_ids.",
                },
                "preset": {
                    "type": "string",
                    "enum": PRESETS,
                    "default": "heuristic",
                    "description": "Typed-hop lens: heuristic (default when edge_types omitted; cross-book semantic bridge + 0-cost provenance + hub-sink guard; excludes proof-local internals), structural (intra-source only), semantic_only (shared semantic web; excludes proof-local internals), proof_local (proof-local contexts/states/transitions/expressions and attached debts), or raw (legacy 1-relation-1-hop).",
                },
                "depth": {
                    "type": "integer",
                    "minimum": 0,
                    "maximum": MAX_DEPTH,
                    "default": DEFAULT_DEPTH,
                    "description": "Semantic hop budget (0 returns seeds only). In heuristic/structural presets, file provenance and local convention/debt attachments cost 0 hops.",
                },
                "direction": {
                    "type": "string",
                    "enum": DIRECTIONS,
                    "default": "both",
                    "description": "out: from-side to to-side; in: the reverse; both also reaches undirected roles.",
                },
                "edge_types": {
                    "type": "array",
                    "items": { "type": "string", "enum": RELATION_TYPES.as_slice() },
                    "description": "Optional explicit relation filter. When passed without preset, runs raw 1-hop-per-relation over these types; [] = no edges.",
                },
                "node_kinds": {
                    "type": "array",
                    "items": { "type": "string", "enum": NODE_KINDS },
                    "description": "Filter returned nodes (seeds are always returned); traversal is not cut. Omitted = all.",
                },
                "max_nodes": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": MAX_NODES,
                    "default": DEFAULT_MAX_NODES,
                },
                "max_edges": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": MAX_EDGES,
                    "default": DEFAULT_MAX_EDGES,
                },
                "include_trashed": {
                    "type": "boolean",
                    "default": false,
                    "description": "Also traverse superseded/rejected/deprecated objects and trashed ink.",
                },
                "include_virtual": {
                    "type": "boolean",
                    "default": false,
                    "description": "Must be false or omitted; virtual contraction edges are not offered.",
                },
                "scope": scope_schema(),
            },
            "additionalProperties": false,
        },
    })
}

// ---------------------------------------------------------------------------
// Loaded graph
// ---------------------------------------------------------------------------

struct ArtifactInfo {
    media_type: String,
    revision: String,
    byte_size: u64,
}

struct SnapshotInfo {
    snapshot_id: String,
    document_id: String,
    trashed: bool,
    first_page_id: Option<String>,
    page_count: u64,
}

struct NoteInfo {
    title: String,
    trashed: bool,
    first_page_id: Option<String>,
    page_count: u64,
}

/// A read-time ink edge (`has_snapshot` / `note_link`), never persisted.
/// Always `from` a note (role `note`) `to` one target node.
struct InkEdge {
    id: String,
    kind: &'static str,
    entity_kind: &'static str,
    label: String,
    from: String,
    to: String,
    to_role: &'static str,
    attrs: Value,
}

/// One relation endpoint, landscape or overlay.
struct Endpoint<'a> {
    node: &'a str,
    role: &'a str,
    direction: IncidenceDirection,
    ordinal: Option<u32>,
}

struct Graph {
    projection: GraphProjection,
    node_index: HashMap<String, usize>,
    relation_index: HashMap<String, usize>,
    /// Node index -> incident relation indices (ascending, deduplicated).
    incident: Vec<Vec<usize>>,
    /// Original (undegraded) source-map objects, by id.
    objects: HashMap<String, StoredMapObject>,
    artifacts: HashMap<String, ArtifactInfo>,
    /// Snapshot artifact id -> ink snapshot.
    snapshots: HashMap<String, SnapshotInfo>,
    /// Snapshot id -> snapshot artifact id.
    snapshot_artifacts: HashMap<String, String>,
    notes: HashMap<String, NoteInfo>,
    /// Overlay note node ids; note `i` has node index `projection.nodes().len() + i`.
    note_ids: Vec<String>,
    /// Overlay edges; edge `i` has relation index `projection.relations().len() + i`.
    ink_edges: Vec<InkEdge>,
    relation_revisions: HashMap<String, String>,
    /// Diagnostics produced while building the projection (degraded data).
    load_diagnostics: Vec<Value>,
    /// Logical canonical markdown nodes, keyed by canonical id.
    canonical_nodes: HashMap<String, CanonicalMarkdownView>,
    /// `scope=investigation` overlay marks; `None` for `scope=accepted`.
    investigation: Option<InvestigationMarks>,
}

fn internal(context: &str, error: impl std::fmt::Display) -> ToolError {
    ToolError::new(ToolErrorCode::Internal, format!("{context}: {error}"))
}

pub(super) fn inner_payload(value: &Value) -> &Value {
    value.get("payload").unwrap_or(value)
}

fn inner_payload_mut(value: &mut Value) -> &mut Value {
    if value.get("payload").is_some() {
        value.get_mut("payload").expect("checked")
    } else {
        value
    }
}

pub(super) fn str_at<'a>(value: &'a Value, pointer: &str) -> Option<&'a str> {
    value.pointer(pointer).and_then(Value::as_str)
}

fn to_string_value(value: impl serde::Serialize) -> Option<String> {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => Some(text),
        _ => None,
    }
}

fn lifecycle_retired(lifecycle: Option<LifecycleStatus>) -> bool {
    matches!(
        lifecycle,
        Some(LifecycleStatus::Superseded | LifecycleStatus::Rejected | LifecycleStatus::Deprecated)
    )
}

pub(super) fn as_of() -> String {
    chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

/// Removes the cause of one dangling endpoint from the projection input.
/// Returns false when nothing could be removed (the caller then gives up).
fn degrade(source_map: &mut SourceMapSnapshot, culprit: &str, entity: Option<&str>) -> bool {
    let Some(position) = source_map
        .objects
        .iter()
        .position(|object| object.stable_id.as_str() == culprit)
    else {
        return false;
    };
    let object = &mut source_map.objects[position];
    if object.kind == EntityKind::SourceSpan && !object.relation {
        let payload = inner_payload_mut(&mut object.payload);
        if let Some(entity) = entity {
            if str_at(payload, "/markdown/artifact") == Some(entity) {
                payload["markdown"] = Value::Null;
                return true;
            }
            if str_at(payload, "/ink/snapshot_artifact") == Some(entity) {
                payload["ink"] = Value::Null;
                return true;
            }
        }
    }
    let removed = source_map.objects.remove(position);
    source_map.relation_endpoints.remove(&removed.stable_id);
    true
}

/// Loads the accepted landscape, or — with an investigation id — the single
/// `scope=investigation` projection (accepted graph + active staged
/// versions, see [`investigation_landscape`]).
fn load(workspace: &McpWorkspace, investigation: Option<&str>) -> Result<Graph, ToolError> {
    let store: SqliteArtifactStore = workspace.store()?;
    let (landscape, marks) = match investigation {
        Some(investigation) => {
            let (landscape, marks) = investigation_landscape(&store, investigation)
                .map_err(|error| internal("failed to project the investigation", error))?;
            (landscape, Some(marks))
        }
        None => (
            store
                .landscape_snapshot()
                .map_err(|error| internal("failed to read the landscape snapshot", error))?,
            None,
        ),
    };
    let ink = store
        .read_ink_graph()
        .map_err(|error| internal("failed to read ink notes", error))?;

    let mut source_map = landscape.sources().clone();
    let mut dangling: Vec<Value> = Vec::new();
    let mut attempts = source_map.objects.len() + 1;
    let projection = loop {
        let input = LandscapeProjectionInput::new(landscape.artifacts(), &source_map)
            .with_ink_snapshot_labels(landscape.ink_snapshot_labels())
            .with_canonical_markdown(landscape.canonical_markdown());
        let (culprit, entity) = match project_landscape(input) {
            Ok(projection) => break projection,
            Err(SourceGraphProjectionError::UnknownEndpoint { relation, entity }) => {
                (relation.to_string(), Some(entity.to_string()))
            }
            Err(SourceGraphProjectionError::MissingEndpoints(relation)) => {
                (relation.to_string(), None)
            }
            Err(error) => return Err(internal("failed to project the landscape", error)),
        };
        attempts = attempts.saturating_sub(1);
        if attempts == 0 || !degrade(&mut source_map, &culprit, entity.as_deref()) {
            return Err(internal(
                "failed to project the landscape",
                format!("unrecoverable dangling endpoint at {culprit}"),
            ));
        }
        dangling.push(json!({ "object_id": culprit, "missing_entity": entity }));
    };

    let mut node_index = HashMap::new();
    for (index, node) in projection.nodes().iter().enumerate() {
        node_index.insert(node.entity_id().to_string(), index);
    }

    let mut notes = HashMap::new();
    let mut note_ids = Vec::new();
    for note in &ink.notes {
        if node_index.contains_key(&note.document_id) {
            continue;
        }
        node_index.insert(
            note.document_id.clone(),
            projection.nodes().len() + note_ids.len(),
        );
        note_ids.push(note.document_id.clone());
        notes.insert(
            note.document_id.clone(),
            NoteInfo {
                title: note.title.clone(),
                trashed: note.trashed,
                first_page_id: note.first_page_id.clone(),
                page_count: note.page_count,
            },
        );
    }

    // Every snapshot row (named or not): membership in ink_snapshots, not the
    // label or media type, makes an artifact a snapshot node.
    let mut snapshots = HashMap::new();
    let mut snapshot_artifacts = HashMap::new();
    let mut ink_edges = Vec::new();
    for row in &ink.snapshots {
        snapshot_artifacts.insert(row.snapshot_id.clone(), row.artifact_id.clone());
        snapshots.insert(
            row.artifact_id.clone(),
            SnapshotInfo {
                snapshot_id: row.snapshot_id.clone(),
                document_id: row.document_id.clone(),
                trashed: row.note_trashed,
                first_page_id: row.first_page_id.clone(),
                page_count: row.page_count,
            },
        );
        if !notes.contains_key(&row.document_id) || !node_index.contains_key(&row.artifact_id) {
            dangling.push(json!({
                "object_id": row.snapshot_id,
                "missing_entity": if notes.contains_key(&row.document_id) { &row.artifact_id } else { &row.document_id },
            }));
            continue;
        }
        let label = row
            .label
            .clone()
            .unwrap_or_else(|| format!("snapshot @{}", row.through_seq));
        ink_edges.push(InkEdge {
            id: format!(
                "{SYNTHETIC_PREFIX}has_snapshot/{}",
                id_tail(&row.snapshot_id)
            ),
            kind: "has_snapshot",
            entity_kind: "InkSnapshot",
            label,
            from: row.document_id.clone(),
            to: row.artifact_id.clone(),
            to_role: "snapshot",
            attrs: json!({ "through_seq": row.through_seq, "label": row.label }),
        });
    }

    // Active links only; one edge per (note, target, role).
    for link in &ink.links {
        let target = match &link.target {
            InkLinkTarget::SourceObject { object_id } => object_id.clone(),
            InkLinkTarget::Markdown(markdown) => markdown.artifact_id.clone(),
            InkLinkTarget::InkNote { document_id } => document_id.clone(),
        };
        if !notes.contains_key(&link.document_id) || !node_index.contains_key(&target) {
            dangling.push(json!({ "object_id": link.link_id, "missing_entity": target }));
            continue;
        }
        let target_kind = match &link.target {
            InkLinkTarget::SourceObject { .. } => "source_object",
            InkLinkTarget::Markdown(_) => "markdown",
            InkLinkTarget::InkNote { .. } => "ink_note",
        };
        let mut attrs = json!({
            "role": link.role.as_str(),
            "is_primary": link.is_primary,
            "target_kind": target_kind,
            "target_status": link.target_status,
        });
        if let InkLinkTarget::Markdown(markdown) = &link.target {
            attrs["locator"] =
                json!({ "md_byte_range": { "start": markdown.start, "end": markdown.end } });
        }
        let label = if link.target_label.is_empty() {
            link.role.as_str().to_owned()
        } else {
            link.target_label.clone()
        };
        ink_edges.push(InkEdge {
            id: format!("{SYNTHETIC_PREFIX}note_link/{}", link.link_id),
            kind: "note_link",
            entity_kind: "InkNoteLink",
            label,
            from: link.document_id.clone(),
            to: target,
            to_role: "target",
            attrs,
        });
    }

    let mut load_diagnostics = Vec::new();
    if !dangling.is_empty() {
        let count = dangling.len();
        dangling.truncate(MAX_DANGLING_LISTED);
        load_diagnostics.push(json!({
            "code": "dangling_endpoint_skipped",
            "message": format!("{count} projection link(s) pointing at missing objects were skipped; affected objects stay readable but lose that edge"),
            "details": { "count": count, "items": dangling },
        }));
    }

    let relation_total = projection.relations().len();
    let mut relation_index = HashMap::new();
    let mut incident = vec![Vec::new(); projection.nodes().len() + note_ids.len()];
    let mut add_incident = |node: usize, index: usize| {
        let list: &mut Vec<usize> = &mut incident[node];
        if list.last() != Some(&index) {
            list.push(index);
        }
    };
    for (index, relation) in projection.relations().iter().enumerate() {
        relation_index.insert(relation.relation_id().to_string(), index);
        for endpoint in relation.endpoints() {
            if let Some(&node) = node_index.get(endpoint.node().as_str()) {
                add_incident(node, index);
            }
        }
    }
    for (offset, edge) in ink_edges.iter().enumerate() {
        let index = relation_total + offset;
        relation_index.insert(edge.id.clone(), index);
        add_incident(node_index[&edge.from], index);
        add_incident(node_index[&edge.to], index);
    }

    let objects = landscape
        .sources()
        .objects
        .iter()
        .map(|object| (object.stable_id.to_string(), object.clone()))
        .collect::<HashMap<_, _>>();
    let mut relation_revisions = HashMap::new();
    for object in landscape.sources().objects.iter().filter(|o| {
        o.relation
            || matches!(
                o.kind,
                EntityKind::Alignment | EntityKind::RepresentationBinding
            )
    }) {
        relation_revisions.insert(object.stable_id.to_string(), object.revision_id.to_string());
    }
    for conversion in landscape.artifacts().conversions() {
        relation_revisions.insert(
            conversion.header().stable_id().to_string(),
            conversion.header().revision_id().to_string(),
        );
    }

    let mut artifacts = HashMap::new();
    for record in landscape.artifacts().artifacts() {
        let header = record.entity().header();
        let payload = record.entity().payload();
        artifacts.insert(
            header.stable_id().to_string(),
            ArtifactInfo {
                media_type: payload.media_type().as_str().to_owned(),
                revision: header.revision_id().to_string(),
                byte_size: payload.byte_size(),
            },
        );
    }

    let canonical_nodes = landscape
        .canonical_markdown()
        .iter()
        .map(|view| (view.canonical_id.to_string(), view.clone()))
        .collect();

    Ok(Graph {
        projection,
        node_index,
        relation_index,
        incident,
        objects,
        artifacts,
        snapshots,
        snapshot_artifacts,
        notes,
        note_ids,
        ink_edges,
        relation_revisions,
        load_diagnostics,
        canonical_nodes,
        investigation: marks,
    })
}

// ---------------------------------------------------------------------------
// Resolution and node / edge views
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Node(usize),
    Relation(usize),
    /// A source-map object that is not a landscape node or relation.
    Object,
}

struct Resolved {
    input: String,
    canonical: String,
    target: Target,
}

impl Graph {
    fn find(&self, canonical: &str) -> Option<Target> {
        if let Some(&index) = self.node_index.get(canonical) {
            Some(Target::Node(index))
        } else if let Some(&index) = self.relation_index.get(canonical) {
            Some(Target::Relation(index))
        } else if self.objects.contains_key(canonical) {
            Some(Target::Object)
        } else {
            None
        }
    }

    fn resolve(
        &self,
        workspace: &McpWorkspace,
        input: &str,
    ) -> Result<Option<Resolved>, ToolError> {
        if let Some(target) = self.find(input) {
            return Ok(Some(Resolved {
                input: input.to_owned(),
                canonical: input.to_owned(),
                target,
            }));
        }
        let mut artifact = self.snapshot_artifacts.get(input).cloned();
        if artifact.is_none() && input.starts_with(INK_SNAPSHOT_PREFIX) {
            artifact = workspace
                .store()?
                .open_ink_snapshot(input)
                .map_err(|error| internal("failed to read ink snapshots", error))?
                .map(|snapshot| snapshot.artifact_id);
        }
        Ok(artifact.and_then(|canonical| {
            self.find(&canonical).map(|target| Resolved {
                input: input.to_owned(),
                canonical,
                target,
            })
        }))
    }

    /// Overlay note id of a node index, if it is a note.
    fn note_at(&self, index: usize) -> Option<&str> {
        index
            .checked_sub(self.projection.nodes().len())
            .map(|offset| self.note_ids[offset].as_str())
    }

    fn node_id(&self, index: usize) -> &str {
        match self.note_at(index) {
            Some(id) => id,
            None => self.projection.nodes()[index].entity_id().as_str(),
        }
    }

    /// Overlay edge of a relation index, if it is one.
    fn ink_edge(&self, index: usize) -> Option<&InkEdge> {
        index
            .checked_sub(self.projection.relations().len())
            .map(|offset| &self.ink_edges[offset])
    }

    fn relation_id(&self, index: usize) -> &str {
        match self.ink_edge(index) {
            Some(edge) => edge.id.as_str(),
            None => self.projection.relations()[index].relation_id().as_str(),
        }
    }

    fn endpoints(&self, index: usize) -> Vec<Endpoint<'_>> {
        match self.ink_edge(index) {
            Some(edge) => vec![
                Endpoint {
                    node: &edge.from,
                    role: "note",
                    direction: IncidenceDirection::IntoRelation,
                    ordinal: None,
                },
                Endpoint {
                    node: &edge.to,
                    role: edge.to_role,
                    direction: IncidenceDirection::OutOfRelation,
                    ordinal: None,
                },
            ],
            None => self.projection.relations()[index]
                .endpoints()
                .iter()
                .map(|endpoint| Endpoint {
                    node: endpoint.node().as_str(),
                    role: endpoint.role().as_str(),
                    direction: endpoint.direction(),
                    ordinal: endpoint.ordinal(),
                })
                .collect(),
        }
    }

    fn snapshot_of(&self, index: usize) -> Option<&SnapshotInfo> {
        if self.note_at(index).is_some() {
            return None;
        }
        let node = &self.projection.nodes()[index];
        self.snapshots.get(node.entity_id().as_str())
    }

    fn is_snapshot_node(&self, index: usize) -> bool {
        if self.note_at(index).is_some() {
            return false;
        }
        let node = &self.projection.nodes()[index];
        node.kind() == EntityKind::SourceArtifact
            && (self.snapshots.contains_key(node.entity_id().as_str())
                || self
                    .artifacts
                    .get(node.entity_id().as_str())
                    .is_some_and(|a| a.media_type == SNAPSHOT_MEDIA_TYPE))
    }

    fn node_kind(&self, index: usize) -> &'static str {
        if self.note_at(index).is_some() {
            return "note";
        }
        match self.projection.nodes()[index].kind() {
            EntityKind::SourceArtifact if self.is_snapshot_node(index) => "snapshot",
            EntityKind::SourceArtifact => "artifact",
            EntityKind::SourceSpan => "source_span",
            EntityKind::SourceSemanticUnit => "source_unit",
            EntityKind::SemanticEntity => "semantic_entity",
            EntityKind::RepresentationCore => "representation_core",
            EntityKind::Debt => "debt",
            EntityKind::DialectScope => "dialect_scope",
            EntityKind::ProofContext => "proof_context",
            EntityKind::ProofState => "proof_state",
            EntityKind::ProofTransition => "proof_transition",
            EntityKind::ExpressionCandidate => "expression_candidate",
            EntityKind::Evidence => "evidence",
            EntityKind::OperationalProfile => "operational_profile",
            EntityKind::TheoryAdapter => "theory_adapter",
            EntityKind::Inference => "inference",
            EntityKind::Transport => "transport",
            EntityKind::Macro => "macro",
            _ => "unsupported",
        }
    }

    fn node_retired(&self, index: usize) -> bool {
        if let Some(id) = self.note_at(index) {
            return self.notes[id].trashed;
        }
        lifecycle_retired(self.projection.nodes()[index].lifecycle_status())
            || self.snapshot_of(index).is_some_and(|s| s.trashed)
    }

    fn relation_kind(&self, index: usize) -> String {
        if let Some(edge) = self.ink_edge(index) {
            return edge.kind.to_owned();
        }
        to_string_value(self.projection.relations()[index].relation_kind_value())
            .unwrap_or_else(|| "unknown".to_owned())
    }

    fn hop_class(&self, index: usize) -> HopClass {
        if let Some(edge) = self.ink_edge(index) {
            return match edge.kind {
                "has_snapshot" => HopClass::Plumbing,
                "note_link" => HopClass::Hierarchy,
                _ => HopClass::Forbidden,
            };
        }
        self.projection.relations()[index]
            .relation_kind_value()
            .hop_class()
    }

    fn is_theory_node(&self, index: usize) -> bool {
        if self.note_at(index).is_some() {
            return false;
        }
        let node = &self.projection.nodes()[index];
        if node.kind() != EntityKind::SemanticEntity {
            return false;
        }
        self.objects
            .get(node.entity_id().as_str())
            .is_some_and(|obj| {
                str_at(inner_payload(&obj.payload), "/semantic_kind") == Some("theory")
            })
            || node.summary_ref().is_some_and(|s| s.starts_with("理论"))
    }

    fn relation_retired(&self, index: usize) -> bool {
        if self.ink_edge(index).is_some() {
            // Visibility follows the endpoints (trashed note / retired target).
            return false;
        }
        lifecycle_retired(self.projection.relations()[index].lifecycle_status())
    }

    /// `(parent_artifact_id, content_ref or the reason it is null)` of a span.
    fn span_ref(&self, span_id: &str) -> (Option<String>, Result<Value, &'static str>) {
        let Some(object) = self.objects.get(span_id) else {
            return (None, Err("no_span_locator"));
        };
        let payload = inner_payload(&object.payload);
        let markdown = str_at(payload, "/markdown/artifact");
        let page = str_at(payload, "/page/artifact");
        let ink = str_at(payload, "/ink/snapshot_artifact");
        let parent = markdown.or(page).or(ink).map(str::to_owned);
        let mut unsupported = false;
        if let Some(artifact) = markdown {
            let start = payload
                .pointer("/markdown/byte_range/start")
                .and_then(Value::as_u64);
            let end = payload
                .pointer("/markdown/byte_range/end")
                .and_then(Value::as_u64);
            match (self.artifacts.get(artifact), start, end) {
                (Some(info), Some(start), Some(end)) if info.media_type == MARKDOWN_MEDIA_TYPE => {
                    return (
                        parent,
                        Ok(json!({
                            "type": "md_byte_range",
                            "artifact_id": artifact,
                            "locator": { "md_byte_range": { "start": start, "end": end } },
                            "media_type": info.media_type,
                            "via": Value::Null,
                        })),
                    );
                }
                (Some(_), Some(_), Some(_)) => unsupported = true,
                _ => {}
            }
        }
        if let Some(artifact) = page {
            let index = payload
                .pointer("/page/pdf_page_index")
                .and_then(Value::as_u64);
            match (self.artifacts.get(artifact), index) {
                (Some(info), Some(index)) if info.media_type == PDF_MEDIA_TYPE => {
                    let page = index + 1;
                    return (
                        parent,
                        Ok(json!({
                            "type": "pdf_pages",
                            "artifact_id": artifact,
                            "locator": { "pdf_pages": { "from": page, "to": page } },
                            "media_type": info.media_type,
                            "via": Value::Null,
                        })),
                    );
                }
                (Some(_), Some(_)) => unsupported = true,
                _ => {}
            }
        }
        if let Some(artifact) = ink
            && self.artifacts.contains_key(artifact)
        {
            let page_id = str_at(payload, "/ink/page_id");
            let strokes: Vec<&str> = payload
                .pointer("/ink/stroke_ids")
                .and_then(Value::as_array)
                .map(|ids| ids.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let page_count = self.snapshots.get(artifact).map(|s| s.page_count);
            return (
                parent,
                Ok(ink_page_ref(span_id, page_id, page_count, &strokes)),
            );
        }
        let reason = if unsupported {
            "unsupported_media_type"
        } else {
            "no_span_locator"
        };
        (parent, Err(reason))
    }

    /// Unit: lowest-ordinal Markdown span, else lowest-ordinal PDF page span,
    /// else lowest-ordinal ink span (`ink_page`).
    /// Returns `(parent, content_ref|reason, span_count)`.
    fn unit_ref(&self, unit_id: &str) -> (Option<String>, Result<Value, &'static str>, usize) {
        let spans: Vec<&str> = self
            .objects
            .get(unit_id)
            .and_then(|object| inner_payload(&object.payload).get("source_spans"))
            .and_then(Value::as_array)
            .map(|spans| spans.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let resolved: Vec<(&str, Option<String>, Result<Value, &'static str>)> = spans
            .iter()
            .map(|span| {
                let (parent, content) = self.span_ref(span);
                (*span, parent, content)
            })
            .collect();
        let pick = |kind: &str| {
            resolved
                .iter()
                .find(|(_, _, content)| content.as_ref().is_ok_and(|value| value["type"] == kind))
        };
        if let Some((span, parent, Ok(content))) = pick("md_byte_range")
            .or_else(|| pick("pdf_pages"))
            .or_else(|| pick("ink_page"))
        {
            let mut content = content.clone();
            content["via"] = json!(span);
            return (parent.clone(), Ok(content), spans.len());
        }
        let parent = resolved.iter().find_map(|(_, parent, _)| parent.clone());
        let has = |reason: &str| {
            resolved
                .iter()
                .any(|(_, _, content)| content.as_ref().err() == Some(&reason))
        };
        let reason = if has("unsupported_media_type") {
            "unsupported_media_type"
        } else {
            "no_span_locator"
        };
        (parent, Err(reason), spans.len())
    }

    /// Base node view: the object, the `content_unavailable` reason (if any),
    /// and the span count of a unit (for `multiple_spans`).
    fn view(
        &self,
        canonical: &str,
        target: Target,
    ) -> (Map<String, Value>, Option<&'static str>, usize) {
        let mut node = Map::new();
        node.insert("id".into(), json!(canonical));
        let mut reason = None;
        let mut span_count = 0;
        let mut content = Value::Null;
        let mut parent = Value::Null;
        match target {
            Target::Node(index) if self.note_at(index).is_some() => {
                let note = &self.notes[canonical];
                node.insert("kind".into(), json!("note"));
                node.insert("entity_kind".into(), json!("InkDocument"));
                let label = if note.title.is_empty() {
                    id_tail(canonical)
                } else {
                    note.title.clone()
                };
                node.insert("label".into(), json!(label));
                node.insert(
                    "lifecycle".into(),
                    json!(if note.trashed { "trashed" } else { "active" }),
                );
                content = ink_page_ref(
                    canonical,
                    note.first_page_id.as_deref(),
                    Some(note.page_count),
                    &[],
                );
            }
            Target::Node(index) => {
                let projected = &self.projection.nodes()[index];
                let kind = self.node_kind(index);
                node.insert("kind".into(), json!(kind));
                node.insert("entity_kind".into(), json!(projected.kind()));
                node.insert("label".into(), json!(projected.label()));
                match kind {
                    "snapshot" => {
                        if let Some(info) = self.artifacts.get(canonical) {
                            node.insert("revision".into(), json!(info.revision));
                            node.insert("media_type".into(), json!(info.media_type));
                        }
                        let snapshot = self.snapshot_of(index);
                        let trashed = snapshot.is_some_and(|s| s.trashed);
                        node.insert(
                            "lifecycle".into(),
                            json!(if trashed { "trashed" } else { "active" }),
                        );
                        match snapshot {
                            Some(snapshot) => {
                                node.insert("document_id".into(), json!(snapshot.document_id));
                                node.insert("snapshot_id".into(), json!(snapshot.snapshot_id));
                                content = ink_page_ref(
                                    &snapshot.snapshot_id,
                                    snapshot.first_page_id.as_deref(),
                                    Some(snapshot.page_count),
                                    &[],
                                );
                            }
                            None => reason = Some("unsupported_media_type"),
                        }
                    }
                    "artifact" => {
                        node.insert("lifecycle".into(), json!(projected.lifecycle_status()));
                        if let Some(view) = self.canonical_nodes.get(canonical) {
                            node.insert(
                                "source_pdf_artifact_id".into(),
                                json!(view.source_pdf_artifact_id.as_str()),
                            );
                            let coverage = view.coverage(None);
                            node.insert("partial".into(), json!(coverage.partial));
                            if let Some(head) = &view.head_artifact_id {
                                let info = self.artifacts.get(head.as_str());
                                let end = info
                                    .map(|info| info.byte_size.min(ARTIFACT_HEAD_BYTES))
                                    .unwrap_or(0);
                                if let Some(info) = info {
                                    node.insert("revision".into(), json!(info.revision));
                                    node.insert("media_type".into(), json!(MARKDOWN_MEDIA_TYPE));
                                }
                                content = json!({
                                    "type": "artifact_head",
                                    "artifact_id": head.as_str(),
                                    "locator": { "md_byte_range": { "start": 0, "end": end } },
                                    "media_type": MARKDOWN_MEDIA_TYPE,
                                    "partial": coverage.partial,
                                    "coverage": coverage,
                                    "via": Value::Null,
                                });
                            } else {
                                reason = Some("canonical_head_missing");
                            }
                        } else {
                            let info = self.artifacts.get(canonical);
                            if let Some(info) = info {
                                node.insert("revision".into(), json!(info.revision));
                                node.insert("media_type".into(), json!(info.media_type));
                            }
                            match info {
                                Some(info) if info.media_type == MARKDOWN_MEDIA_TYPE => {
                                    content = json!({
                                        "type": "artifact_head",
                                        "artifact_id": canonical,
                                        "locator": { "md_byte_range": { "start": 0, "end": info.byte_size.min(ARTIFACT_HEAD_BYTES) } },
                                        "media_type": MARKDOWN_MEDIA_TYPE,
                                        "via": Value::Null,
                                    });
                                }
                                Some(info) if info.media_type == PDF_MEDIA_TYPE => {
                                    content = json!({
                                        "type": "artifact_head",
                                        "artifact_id": canonical,
                                        "locator": { "pdf_pages": { "from": 1, "to": 1 } },
                                        "media_type": PDF_MEDIA_TYPE,
                                        "via": Value::Null,
                                    });
                                }
                                _ => reason = Some("unsupported_media_type"),
                            }
                        }
                    }
                    "source_span" => {
                        node.insert("lifecycle".into(), json!(projected.lifecycle_status()));
                        let (p, c) = self.span_ref(canonical);
                        parent = json!(p);
                        match c {
                            Ok(c) => content = c,
                            Err(r) => reason = Some(r),
                        }
                    }
                    "source_unit" => {
                        node.insert("lifecycle".into(), json!(projected.lifecycle_status()));
                        if let Some(unit_kind) = self
                            .objects
                            .get(canonical)
                            .and_then(|object| str_at(inner_payload(&object.payload), "/kind"))
                        {
                            node.insert("unit_kind".into(), json!(unit_kind));
                        }
                        let (p, c, count) = self.unit_ref(canonical);
                        parent = json!(p);
                        span_count = count;
                        match c {
                            Ok(c) => content = c,
                            Err(r) => reason = Some(r),
                        }
                    }
                    "semantic_entity"
                    | "representation_core"
                    | "debt"
                    | "dialect_scope"
                    | "evidence"
                    | "operational_profile"
                    | "theory_adapter"
                    | "inference"
                    | "transport"
                    | "macro"
                    | "proof_context"
                    | "proof_state"
                    | "proof_transition"
                    | "expression_candidate" => {
                        node.insert("lifecycle".into(), json!(projected.lifecycle_status()));
                        if let Some(object) = self.objects.get(canonical) {
                            let inner = inner_payload(&object.payload);
                            if kind == "semantic_entity"
                                && let Some(semantic_kind) = str_at(inner, "/semantic_kind")
                            {
                                node.insert("semantic_kind".into(), json!(semantic_kind));
                            }
                            node.insert("semantic".into(), inner.clone());
                            if kind == "proof_context" {
                                let contexts: BTreeMap<&str, (&Value, bool)> = self
                                    .objects
                                    .iter()
                                    .filter(|(_, obj)| obj.kind == EntityKind::ProofContext)
                                    .map(|(id, obj)| {
                                        (
                                            id.as_str(),
                                            (
                                                inner_payload(&obj.payload),
                                                !lifecycle_retired(Some(obj.lifecycle)),
                                            ),
                                        )
                                    })
                                    .collect();
                                let eff = mathscape_orchestrator::semantic_plan::materialize_effective_assumptions_from_map(
                                    &contexts,
                                    canonical,
                                );
                                node.insert("effective_assumptions".into(), json!(eff));
                            }
                            if kind == "inference" {
                                node.insert(
                                    "direction_semantics".into(),
                                    json!({
                                        "certificate_direction": "premises_to_goal",
                                        "search_direction": "goal_to_premises",
                                    }),
                                );
                            }
                            if kind == "macro" {
                                let mut sites: Vec<&str> = self
                                    .objects
                                    .iter()
                                    .filter(|(_, obj)| {
                                        obj.kind == EntityKind::Inference
                                            && !lifecycle_retired(Some(obj.lifecycle))
                                            && str_at(inner_payload(&obj.payload), "/macro_ref")
                                                == Some(canonical)
                                    })
                                    .map(|(id, _)| id.as_str())
                                    .collect();
                                sites.sort_unstable();
                                node.insert("reuse_sites".into(), json!(sites));
                                node.insert(
                                    "extension_event".into(),
                                    json!({
                                        "object_id": canonical,
                                        "revision_id": object.revision_id.to_string(),
                                        "lifecycle": object.lifecycle,
                                        "derivation": "map_object_revision",
                                    }),
                                );
                            }
                        }
                        reason = Some("semantic_node");
                    }
                    _ => {
                        node.insert("lifecycle".into(), json!(projected.lifecycle_status()));
                    }
                }
                if !matches!(kind, "artifact" | "snapshot")
                    && let Some(object) = self.objects.get(canonical)
                {
                    node.insert("revision".into(), json!(object.revision_id.to_string()));
                }
                if let Some(summary) = projected.summary_ref() {
                    node.insert("summary".into(), json!(summary));
                }
            }
            Target::Relation(index) if self.ink_edge(index).is_some() => {
                let edge = self.ink_edge(index).expect("checked");
                node.insert("kind".into(), json!("relation"));
                node.insert("entity_kind".into(), json!(edge.entity_kind));
                node.insert("label".into(), json!(edge.label));
                node.insert("lifecycle".into(), json!("active"));
                node.insert("relation".into(), json!(edge.kind));
                node.insert("synthetic".into(), json!(true));
                node.insert("endpoints".into(), self.endpoints_json(index));
                node.insert("attrs".into(), edge.attrs.clone());
                reason = Some("relation_node");
            }
            Target::Relation(index) => {
                let relation = &self.projection.relations()[index];
                node.insert("kind".into(), json!("relation"));
                node.insert("entity_kind".into(), json!(relation.kind()));
                node.insert("label".into(), json!(relation.label()));
                node.insert("lifecycle".into(), json!(relation.lifecycle_status()));
                if let Some(revision) = self.relation_revisions.get(canonical) {
                    node.insert("revision".into(), json!(revision));
                }
                node.insert("relation".into(), json!(self.relation_kind(index)));
                node.insert(
                    "synthetic".into(),
                    json!(canonical.starts_with(SYNTHETIC_PREFIX)),
                );
                node.insert("endpoints".into(), self.endpoints_json(index));
                if matches!(
                    relation.kind(),
                    EntityKind::Alignment | EntityKind::RepresentationBinding
                ) && let Some(object) = self.objects.get(canonical)
                {
                    node.insert("semantic".into(), inner_payload(&object.payload).clone());
                }
                reason = Some("relation_node");
            }
            Target::Object => {
                let object = &self.objects[canonical];
                let payload = inner_payload(&object.payload);
                if object.kind == EntityKind::Alignment {
                    let label = mathscape_query::semantic_graph::alignment_plain_label(payload);
                    node.insert("kind".into(), json!("relation"));
                    node.insert("entity_kind".into(), json!(object.kind));
                    node.insert("label".into(), json!(label));
                    node.insert("lifecycle".into(), json!(object.lifecycle));
                    node.insert("revision".into(), json!(object.revision_id.to_string()));
                    node.insert("relation".into(), json!("aligns"));
                    node.insert("synthetic".into(), json!(false));
                    let mut endpoints = Vec::new();
                    if let Some(source) = str_at(payload, "/source") {
                        endpoints.push(json!({
                            "node_id": source,
                            "role": "source",
                            "side": "from",
                            "ordinal": Value::Null,
                        }));
                    }
                    if let Some(target) = str_at(payload, "/target") {
                        endpoints.push(json!({
                            "node_id": target,
                            "role": "target",
                            "side": "to",
                            "ordinal": Value::Null,
                        }));
                    }
                    node.insert("endpoints".into(), Value::Array(endpoints));
                    node.insert("semantic".into(), payload.clone());
                    reason = Some("relation_node");
                } else if object.kind == EntityKind::RepresentationBinding {
                    let label = mathscape_query::semantic_graph::representation_binding_plain_label(
                        payload,
                    );
                    node.insert("kind".into(), json!("relation"));
                    node.insert("entity_kind".into(), json!(object.kind));
                    node.insert("label".into(), json!(label));
                    node.insert("lifecycle".into(), json!(object.lifecycle));
                    node.insert("revision".into(), json!(object.revision_id.to_string()));
                    node.insert("relation".into(), json!("binds_representation"));
                    node.insert("synthetic".into(), json!(false));
                    let mut endpoints = Vec::new();
                    if let Some(scope) = str_at(payload, "/dialect_scope") {
                        endpoints.push(json!({
                            "node_id": scope,
                            "role": "dialect_scope",
                            "side": "from",
                            "ordinal": Value::Null,
                        }));
                    }
                    if let Some(rep) = str_at(payload, "/representation") {
                        endpoints.push(json!({
                            "node_id": rep,
                            "role": "representation",
                            "side": "to",
                            "ordinal": Value::Null,
                        }));
                    }
                    node.insert("endpoints".into(), Value::Array(endpoints));
                    node.insert("semantic".into(), payload.clone());
                    reason = Some("relation_node");
                } else {
                    let label = str_at(payload, "/display_title")
                        .or_else(|| str_at(payload, "/local_title"))
                        .or_else(|| str_at(payload, "/title"))
                        .map(str::to_owned)
                        .unwrap_or_else(|| id_tail(canonical));
                    node.insert("kind".into(), json!("unsupported"));
                    node.insert("entity_kind".into(), json!(object.kind));
                    node.insert("label".into(), json!(label));
                    node.insert("lifecycle".into(), json!(object.lifecycle));
                    node.insert("revision".into(), json!(object.revision_id.to_string()));
                }
            }
        }
        node.insert("parent_artifact_id".into(), parent);
        node.insert("content_ref".into(), content);
        (node, reason, span_count)
    }

    fn target_retired(&self, canonical: &str, target: Target) -> bool {
        match target {
            Target::Node(index) => self.node_retired(index),
            Target::Relation(index) => self.relation_retired(index),
            Target::Object => lifecycle_retired(Some(self.objects[canonical].lifecycle)),
        }
    }

    fn edge_json(&self, index: usize) -> Value {
        let id = self.relation_id(index).to_owned();
        let endpoints = self.endpoints(index);
        let side = |direction: IncidenceDirection| -> Vec<&str> {
            endpoints
                .iter()
                .filter(|e| e.direction == direction)
                .map(|e| e.node)
                .collect()
        };
        let from = side(IncidenceDirection::IntoRelation);
        let to = side(IncidenceDirection::OutOfRelation);
        let single = from.len() == 1 && to.len() == 1 && endpoints.len() == 2;
        let (entity_kind, label, lifecycle) = match self.ink_edge(index) {
            Some(edge) => (json!(edge.entity_kind), json!(edge.label), json!("active")),
            None => {
                let relation = &self.projection.relations()[index];
                (
                    json!(relation.kind()),
                    json!(relation.label()),
                    json!(relation.lifecycle_status()),
                )
            }
        };
        let mut edge = json!({
            "id": id,
            "relation": self.relation_kind(index),
            "entity_kind": entity_kind,
            "synthetic": id.starts_with(SYNTHETIC_PREFIX),
            "label": label,
            "lifecycle": lifecycle,
            "from": if single { json!(from[0]) } else { Value::Null },
            "to": if single { json!(to[0]) } else { Value::Null },
            "endpoints": self.endpoints_json(index),
        });
        if let Some(ink) = self.ink_edge(index) {
            edge["attrs"] = ink.attrs.clone();
        }
        if let Some(revision) = self.relation_revisions.get(&id) {
            edge["revision"] = json!(revision);
        }
        if self.relation_kind(index) == "aligns"
            && let Some(obj) = self.objects.get(&id)
            && let Some(sid) = inner_payload(&obj.payload)
                .pointer("/source/symbol_id")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
        {
            edge["source_symbol_id"] = json!(sid);
        }
        if let Some(object) = edge.as_object_mut() {
            self.annotate_scope(&id, object);
        }
        edge
    }

    /// `scope=investigation` labels: staged objects carry `staged: true`,
    /// their change set and version; accepted ones `scope: "accepted"`.
    /// Accepted objects with competing staged replacements carry
    /// `staged_conflict`. A no-op for `scope=accepted`.
    fn annotate_scope(&self, id: &str, object: &mut Map<String, Value>) {
        let Some(marks) = &self.investigation else {
            return;
        };
        match marks.staged.get(id) {
            Some(mark) => {
                object.insert("scope".into(), json!("staged"));
                object.insert("staged".into(), json!(true));
                object.insert("change_set_id".into(), json!(mark.change_set_id));
                object.insert("change_set_version".into(), json!(mark.change_set_version));
                object.insert("change_sets".into(), json!(mark.change_sets));
                object.insert("replaces_revision".into(), json!(mark.replaces_revision));
            }
            None => {
                object.insert("scope".into(), json!("accepted"));
                object.insert("staged".into(), json!(false));
            }
        }
        if let Some(conflict) = marks.conflicts.iter().find(|item| item.object_id == id) {
            object.insert(
                "staged_conflict".into(),
                json!({ "change_sets": conflict.change_sets }),
            );
        }
    }

    fn endpoints_json(&self, index: usize) -> Value {
        Value::Array(
            self.endpoints(index)
                .iter()
                .map(|endpoint| {
                    json!({
                        "node_id": endpoint.node,
                        "role": endpoint.role,
                        "side": side_name(endpoint.direction),
                        "ordinal": endpoint.ordinal,
                    })
                })
                .collect(),
        )
    }

    fn edge_summary(&self, index: usize) -> Value {
        let id = self.node_id(index);
        let mut summary: BTreeMap<String, BTreeMap<&'static str, u64>> = BTreeMap::new();
        for &relation_index in &self.incident[index] {
            let kind = self.relation_kind(relation_index);
            if kind == "unknown" {
                continue;
            }
            let mut sides = BTreeSet::new();
            for endpoint in self
                .endpoints(relation_index)
                .iter()
                .filter(|e| e.node == id)
            {
                sides.insert(match endpoint.direction {
                    IncidenceDirection::IntoRelation => "out",
                    IncidenceDirection::OutOfRelation => "in",
                    IncidenceDirection::Undirected => "undirected",
                });
            }
            let entry = summary.entry(kind).or_default();
            entry.entry("in").or_default();
            entry.entry("out").or_default();
            for side in sides {
                *entry.entry(side).or_default() += 1;
            }
        }
        json!(summary)
    }
}

/// `ink_page` content ref (Phase1d): rendered by `ink.page_image`.
fn ink_page_ref(
    node_id: &str,
    page_id: Option<&str>,
    page_count: Option<u64>,
    stroke_ids: &[&str],
) -> Value {
    let mut content = json!({
        "type": "ink_page",
        "tool": INK_PAGE_TOOL,
        "node_id": node_id,
        "page_id": page_id,
        "media_type": "image/png",
        "via": Value::Null,
    });
    if let Some(page_count) = page_count {
        content["page_count"] = json!(page_count);
    }
    if !stroke_ids.is_empty() {
        let kept = &stroke_ids[..stroke_ids.len().min(MAX_CONTENT_STROKE_IDS)];
        content["stroke_ids"] = json!(kept);
        if stroke_ids.len() > kept.len() {
            content["stroke_ids_truncated"] = json!(true);
        }
    }
    content
}

fn id_tail(id: &str) -> String {
    id.rsplit('/').next().unwrap_or(id).to_owned()
}

fn side_name(direction: IncidenceDirection) -> &'static str {
    match direction {
        IncidenceDirection::IntoRelation => "from",
        IncidenceDirection::OutOfRelation => "to",
        IncidenceDirection::Undirected => "undirected",
    }
}

fn content_unavailable(reason: &str, node_ids: Vec<String>) -> Value {
    let message = match reason {
        "no_span_locator" => {
            "no source span with a Markdown or PDF page locator; do not guess a byte range"
        }
        "unsupported_media_type" => "material.read does not support this media type",
        "canonical_head_missing" => "canonical markdown has no head snapshot to read",
        "semantic_node" => {
            "semantic objects do not own a single source file; inspect `semantic` and any `evidence_spans` or aligned source units"
        }
        _ => "relations have no readable content; inspect their endpoints",
    };
    json!({
        "code": "content_unavailable",
        "message": message,
        "details": { "node_ids": node_ids, "reason": reason },
    })
}

fn unsupported_diagnostic(entity_kind: &Value) -> Value {
    let name = entity_kind.as_str().unwrap_or("this kind");
    json!({
        "code": "unsupported_node_kind",
        "message": format!("{name} is not navigable in Phase1c"),
        "details": { "entity_kind": entity_kind },
    })
}

pub(super) fn canonicalized(input: &str, canonical: &str) -> Value {
    json!({
        "code": "id_canonicalized",
        "message": "input id was mapped to its graph id; use canonical_id in later calls",
        "details": { "input_id": input, "canonical_id": canonical },
    })
}

fn scope_diagnostic() -> Value {
    diagnostic(
        "scope_not_supported",
        "no investigation is bound to this session; answered with scope=accepted",
    )
}

/// The investigation to project for `scope`, or `None` (accepted graph).
fn projected_investigation(workspace: &McpWorkspace, scope: Scope) -> Option<String> {
    if scope != Scope::Investigation {
        return None;
    }
    if let Some(investigation) = current_investigation(workspace) {
        return Some(investigation.to_owned());
    }
    let round = workspace.round().filter(|round| !round.trim().is_empty())?;
    workspace
        .store()
        .ok()?
        .round_investigation(&round)
        .ok()
        .flatten()
}

fn current_investigation(workspace: &McpWorkspace) -> Option<&str> {
    workspace.investigation()
}

pub(super) fn invalid(message: impl Into<String>, details: Value) -> ToolError {
    ToolError::new(ToolErrorCode::InvalidArg, message).with_details(details)
}

pub(super) fn status_value(status: ToolStatus) -> Value {
    serde_json::to_value(status).unwrap_or(Value::Null)
}

// ---------------------------------------------------------------------------
// graph.get
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GetArgs {
    node_id: String,
    #[serde(default)]
    scope: Scope,
}

pub(super) fn call_get(workspace: &McpWorkspace, arguments: Value) -> Result<Value, ToolError> {
    let args: GetArgs = parse_args(arguments)?;
    if args.node_id.is_empty() {
        return Err(invalid(
            "node_id must not be empty",
            json!({ "field": "node_id" }),
        ));
    }
    let mut diagnostics = Vec::new();
    let investigation = projected_investigation(workspace, args.scope);
    if args.scope == Scope::Investigation && investigation.is_none() {
        diagnostics.push(scope_diagnostic());
    }
    let graph = load(workspace, investigation.as_deref())?;
    let as_of = as_of();
    let Some(resolved) = graph.resolve(workspace, &args.node_id)? else {
        diagnostics.push(json!({
            "code": "node_not_found",
            "message": "no graph node or catalog entry with this id",
            "details": { "missing_ids": [args.node_id] },
        }));
        return Ok(json!({
            "status": status_value(ToolStatus::NotFound),
            "truncated": false,
            "as_of": as_of,
            "node": Value::Null,
            "diagnostics": diagnostics,
        }));
    };
    diagnostics.extend(graph.load_diagnostics.iter().cloned());
    if resolved.canonical != resolved.input {
        diagnostics.push(canonicalized(&resolved.input, &resolved.canonical));
    }
    let (mut node, reason, span_count) = graph.view(&resolved.canonical, resolved.target);
    node.insert("canonical_id".into(), json!(resolved.canonical));
    graph.annotate_scope(&resolved.canonical, &mut node);
    let unsupported = node["kind"] == "unsupported";
    if unsupported {
        diagnostics.push(unsupported_diagnostic(&node["entity_kind"]));
    }
    if let Target::Node(index) = resolved.target
        && !unsupported
    {
        node.insert("edge_summary".into(), graph.edge_summary(index));
    }
    if span_count > 1 && !node["content_ref"].is_null() {
        let which = match node["content_ref"]["type"].as_str() {
            Some("md_byte_range") => "Markdown",
            Some("pdf_pages") => "PDF page",
            _ => "ink",
        };
        diagnostics.push(json!({
            "code": "multiple_spans",
            "message": format!("unit has {span_count} spans; content_ref is the lowest-ordinal {which} span (see content_ref.via)"),
            "details": { "span_count": span_count },
        }));
    }
    if let Some(reason) = reason {
        diagnostics.push(content_unavailable(
            reason,
            vec![resolved.canonical.clone()],
        ));
    }
    if graph.target_retired(&resolved.canonical, resolved.target) {
        diagnostics.push(json!({
            "code": "seed_retired",
            "message": "the requested object is retired or trashed; it is returned with its lifecycle",
            "details": { "ids": [resolved.canonical] },
        }));
    }
    Ok(json!({
        "status": status_value(ToolStatus::Ok),
        "truncated": false,
        "as_of": as_of,
        "node": node,
        "diagnostics": diagnostics,
    }))
}

// ---------------------------------------------------------------------------
// graph.neighborhood
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NeighborhoodArgs {
    #[serde(default)]
    node_id: Option<String>,
    #[serde(default)]
    seed_ids: Option<Vec<String>>,
    #[serde(default)]
    preset: Option<String>,
    #[serde(default)]
    depth: Option<u64>,
    #[serde(default)]
    direction: Option<String>,
    #[serde(default)]
    edge_types: Option<Vec<String>>,
    #[serde(default)]
    node_kinds: Option<Vec<String>>,
    #[serde(default)]
    max_nodes: Option<u64>,
    #[serde(default)]
    max_edges: Option<u64>,
    #[serde(default)]
    include_trashed: bool,
    #[serde(default)]
    include_virtual: bool,
    #[serde(default)]
    scope: Scope,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Both,
    In,
    Out,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Preset {
    Heuristic,
    Structural,
    SemanticOnly,
    ProofLocal,
    Raw,
}

impl Preset {
    fn as_str(self) -> &'static str {
        match self {
            Self::Heuristic => "heuristic",
            Self::Structural => "structural",
            Self::SemanticOnly => "semantic_only",
            Self::ProofLocal => "proof_local",
            Self::Raw => "raw",
        }
    }

    fn default_edge_types(self) -> &'static [&'static str] {
        match self {
            Self::Heuristic => &HEURISTIC_EDGE_TYPES,
            Self::Structural => &STRUCTURAL_EDGE_TYPES,
            Self::SemanticOnly => &SEMANTIC_ONLY_EDGE_TYPES,
            Self::ProofLocal => &PROOF_LOCAL_EDGE_TYPES,
            Self::Raw => &DEFAULT_EDGE_TYPES,
        }
    }
}

/// Traversal capability state attached to a reached node in typed-hop presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum NodeMode {
    /// Absorbed container/context endpoint (non-seed Theory, terminal Artifact, DialectScope): never expands further.
    Sink = 0,
    /// Upward provenance chain (`unit -> span -> markdown -> pdf`): only walks upward to parent artifact/PDF.
    ProvenanceUp = 1,
    /// Parent section reached upward (`child <-has_part- section`): only attaches `scope_of` conventions and upward provenance, never fans out to sibling children.
    SectionContext = 2,
    /// Downward plumbing from an Artifact seed (`pdf -> markdown <- span`): reaches its units at cost 1 without bouncing sideways.
    PlumbingDown = 3,
    /// Active node eligible for all hops permitted by the active preset.
    Full = 4,
}

struct Applied {
    seeds: Vec<String>,
    preset: Preset,
    depth: u32,
    direction: Direction,
    direction_name: String,
    edge_types: Vec<String>,
    node_kinds: Option<Vec<String>>,
    max_nodes: usize,
    max_edges: usize,
    include_trashed: bool,
    scope: Scope,
}

fn validate_enum(
    field: &str,
    values: &[String],
    allowed: &[&str],
) -> Result<Vec<String>, ToolError> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        if !allowed.contains(&value.as_str()) {
            return Err(invalid(
                format!("{field} contains unknown value `{value}`"),
                json!({ "field": field, "value": value, "allowed": allowed }),
            ));
        }
        if !out.contains(value) {
            out.push(value.clone());
        }
    }
    Ok(out)
}

pub(super) fn bounded(
    field: &str,
    value: Option<u64>,
    default: usize,
    min: usize,
    max: usize,
) -> Result<usize, ToolError> {
    let Some(value) = value else {
        return Ok(default);
    };
    let value = usize::try_from(value).unwrap_or(usize::MAX);
    if value < min || value > max {
        return Err(invalid(
            format!("{field} must be between {min} and {max}, got {value}"),
            json!({ "field": field, "value": value, "min": min, "max": max }),
        ));
    }
    Ok(value)
}

fn validate(args: NeighborhoodArgs) -> Result<Applied, ToolError> {
    let seeds = match (args.node_id, args.seed_ids) {
        (Some(_), Some(_)) | (None, None) => {
            return Err(invalid(
                "give exactly one of node_id or seed_ids",
                json!({ "fields": ["node_id", "seed_ids"] }),
            ));
        }
        (Some(id), None) => vec![id],
        (None, Some(ids)) => {
            if ids.is_empty() || ids.len() > MAX_SEEDS {
                return Err(invalid(
                    format!("seed_ids must hold 1 to {MAX_SEEDS} ids, got {}", ids.len()),
                    json!({ "field": "seed_ids", "count": ids.len(), "max": MAX_SEEDS }),
                ));
            }
            let mut seen = HashSet::new();
            for id in &ids {
                if !seen.insert(id.as_str()) {
                    return Err(invalid(
                        format!("seed_ids contains `{id}` twice"),
                        json!({ "field": "seed_ids", "duplicate": id }),
                    ));
                }
            }
            ids
        }
    };
    if seeds.iter().any(String::is_empty) {
        return Err(invalid(
            "seed ids must not be empty",
            json!({ "field": "node_id" }),
        ));
    }
    if args.include_virtual {
        return Err(invalid(
            "include_virtual must be false: virtual contraction edges are not offered in Phase1c",
            json!({ "field": "include_virtual" }),
        ));
    }
    let preset = match args.preset.as_deref() {
        Some("heuristic") => Preset::Heuristic,
        Some("structural") => Preset::Structural,
        Some("semantic_only") => Preset::SemanticOnly,
        Some("proof_local") => Preset::ProofLocal,
        Some("raw") => Preset::Raw,
        Some(other) => {
            return Err(invalid(
                format!(
                    "preset must be one of heuristic, structural, semantic_only, proof_local, raw; got `{other}`"
                ),
                json!({ "field": "preset", "value": other, "allowed": PRESETS }),
            ));
        }
        None if args.edge_types.is_some() => Preset::Raw,
        None => Preset::Heuristic,
    };
    let depth = bounded(
        "depth",
        args.depth,
        DEFAULT_DEPTH as usize,
        0,
        MAX_DEPTH as usize,
    )? as u32;
    let direction_name = args.direction.unwrap_or_else(|| "both".to_owned());
    let direction = match direction_name.as_str() {
        "both" => Direction::Both,
        "in" => Direction::In,
        "out" => Direction::Out,
        other => {
            return Err(invalid(
                format!("direction must be one of both, in, out; got `{other}`"),
                json!({ "field": "direction", "value": other, "allowed": DIRECTIONS }),
            ));
        }
    };
    let edge_types = match args.edge_types {
        None => preset
            .default_edge_types()
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
        Some(values) => validate_enum("edge_types", &values, &RELATION_TYPES)?,
    };
    let node_kinds = match args.node_kinds {
        None => None,
        Some(values) => Some(validate_enum("node_kinds", &values, &NODE_KINDS)?),
    };
    let max_nodes = bounded("max_nodes", args.max_nodes, DEFAULT_MAX_NODES, 1, MAX_NODES)?;
    let max_edges = bounded("max_edges", args.max_edges, DEFAULT_MAX_EDGES, 1, MAX_EDGES)?;
    Ok(Applied {
        seeds,
        preset,
        depth,
        direction,
        direction_name,
        edge_types,
        node_kinds,
        max_nodes,
        max_edges,
        include_trashed: args.include_trashed,
        scope: args.scope,
    })
}

struct Visit {
    depth: u32,
    via: Option<usize>,
    seed: usize,
    mode: NodeMode,
}

/// Whether `other` is reachable from `own` (two endpoints of one relation)
/// under `direction` (contract §5.4).
fn reachable(direction: Direction, own: IncidenceDirection, other: IncidenceDirection) -> bool {
    match direction {
        Direction::Both => true,
        Direction::Out => {
            own == IncidenceDirection::IntoRelation && other == IncidenceDirection::OutOfRelation
        }
        Direction::In => {
            own == IncidenceDirection::OutOfRelation && other == IncidenceDirection::IntoRelation
        }
    }
}

/// Evaluates one typed hop `(cost, next_mode)` under a non-`Raw` preset.
#[allow(clippy::too_many_arguments)]
fn evaluate_typed_hop(
    preset: Preset,
    mode: NodeMode,
    current_kind: &str,
    current_is_seed: bool,
    hop_class: HopClass,
    rel_kind: &str,
    own_dir: IncidenceDirection,
    other_dir: IncidenceDirection,
    target_kind: &str,
    target_is_theory: bool,
) -> Option<(u32, NodeMode)> {
    let forward = own_dir == IncidenceDirection::IntoRelation
        && other_dir == IncidenceDirection::OutOfRelation;
    let backward = own_dir == IncidenceDirection::OutOfRelation
        && other_dir == IncidenceDirection::IntoRelation;

    match mode {
        NodeMode::Sink => None,
        NodeMode::ProvenanceUp => match rel_kind {
            // span --located_in(out)--> markdown/artifact
            "located_in" if forward => Some((0, NodeMode::ProvenanceUp)),
            // markdown <--conversion(in)-- pdf
            "conversion" if backward => Some((0, NodeMode::Sink)),
            // snapshot <--has_snapshot(in)-- note
            "has_snapshot" if backward => Some((0, NodeMode::Sink)),
            _ => None,
        },
        NodeMode::SectionContext => match rel_kind {
            // Attach conventions anchored to this parent section (`scope --scope_of--> section`)
            "scope_of" if backward => Some((
                0,
                if preset == Preset::Heuristic {
                    NodeMode::Full
                } else {
                    NodeMode::Sink
                },
            )),
            // Walk further up parent sections (`grandparent --has_part--> section`) to inherit conventions
            "has_part" if backward => Some((0, NodeMode::SectionContext)),
            // Attach provenance of the section
            "contains_span" if forward => Some((0, NodeMode::ProvenanceUp)),
            _ => None,
        },
        NodeMode::PlumbingDown => match rel_kind {
            "conversion" if forward => Some((0, NodeMode::PlumbingDown)),
            "located_in" if backward => Some((0, NodeMode::PlumbingDown)),
            // span <--contains_span(in)-- unit: entering actual mathematical content costs 1 hop
            "contains_span" if backward => Some((1, NodeMode::Full)),
            _ => None,
        },
        NodeMode::Full => match preset {
            Preset::Raw => Some((1, NodeMode::Full)),
            Preset::ProofLocal => {
                let next = if is_proof_local_kind(target_kind) || target_kind == "debt" {
                    NodeMode::Full
                } else {
                    NodeMode::Sink
                };
                Some((1, next))
            }
            Preset::SemanticOnly => {
                if hop_class == HopClass::ProofLocal || is_proof_local_kind(target_kind) {
                    return None;
                }
                match hop_class {
                    HopClass::SemanticBridge => {
                        // Only allow entering semantic web from a seed source_unit; never drop back out to textbooks.
                        if (rel_kind == "aligns" && target_kind == "source_unit")
                            || (current_kind == "source_unit" && !current_is_seed)
                        {
                            None
                        } else {
                            Some((1, NodeMode::Full))
                        }
                    }
                    HopClass::ContextAttach
                        if matches!(
                            rel_kind,
                            "debt_on" | "evidences" | "supported_by" | "child_of_scope"
                        ) =>
                    {
                        let next = if target_is_theory {
                            NodeMode::Sink
                        } else {
                            NodeMode::Full
                        };
                        let cost = if rel_kind == "evidences" && forward {
                            1
                        } else {
                            0
                        };
                        Some((cost, next))
                    }
                    HopClass::ContainerHub => {
                        if forward && target_is_theory {
                            Some((0, NodeMode::Sink))
                        } else if backward && current_is_seed {
                            Some((1, NodeMode::Full))
                        } else {
                            None
                        }
                    }
                    _ => None,
                }
            }
            Preset::Heuristic | Preset::Structural => {
                if hop_class == HopClass::ProofLocal || is_proof_local_kind(target_kind) {
                    return None;
                }
                match hop_class {
                    HopClass::Plumbing => match rel_kind {
                        // Downward from an artifact/snapshot/note seed into content
                        "conversion"
                            if forward && matches!(current_kind, "artifact" | "snapshot") =>
                        {
                            Some((0, NodeMode::PlumbingDown))
                        }
                        "located_in"
                            if backward && matches!(current_kind, "artifact" | "snapshot") =>
                        {
                            Some((0, NodeMode::PlumbingDown))
                        }
                        "contains_span" if backward && current_kind == "source_span" => {
                            Some((1, NodeMode::Full))
                        }
                        "has_snapshot" => {
                            if current_is_seed {
                                Some((0, NodeMode::PlumbingDown))
                            } else {
                                Some((0, NodeMode::Sink))
                            }
                        }
                        // Upward provenance from a content unit, span, or evidence
                        "contains_span" if forward => Some((0, NodeMode::ProvenanceUp)),
                        "located_in" if forward => Some((0, NodeMode::ProvenanceUp)),
                        "backed_by_span" if forward => Some((0, NodeMode::ProvenanceUp)),
                        "conversion" if backward => Some((0, NodeMode::Sink)),
                        _ => None,
                    },
                    HopClass::ContextAttach => match rel_kind {
                        // scope --scope_of--> anchor_unit
                        "scope_of" => {
                            if backward {
                                Some((
                                    0,
                                    if preset == Preset::Heuristic {
                                        NodeMode::Full
                                    } else {
                                        NodeMode::Sink
                                    },
                                ))
                            } else if current_is_seed {
                                Some((1, NodeMode::Full))
                            } else if preset == Preset::Heuristic && forward {
                                Some((0, NodeMode::SectionContext))
                            } else {
                                None
                            }
                        }
                        // debt --debt_on--> holder; evidence --evidences--> target; holder --supported_by--> evidence
                        "debt_on" | "evidences" if preset == Preset::Heuristic => {
                            let cost = if backward { 0 } else { 1 };
                            let next = if target_is_theory {
                                NodeMode::Sink
                            } else {
                                NodeMode::Full
                            };
                            Some((cost, next))
                        }
                        "supported_by" if preset == Preset::Heuristic => {
                            let cost = if forward { 0 } else { 1 };
                            let next = if target_is_theory {
                                NodeMode::Sink
                            } else {
                                NodeMode::Full
                            };
                            Some((cost, next))
                        }
                        // child_scope --child_of_scope--> parent_scope
                        "child_of_scope" => {
                            if forward {
                                Some((0, NodeMode::Full))
                            } else if current_is_seed {
                                Some((1, NodeMode::Full))
                            } else {
                                None
                            }
                        }
                        _ => None,
                    },
                    HopClass::Hierarchy => match rel_kind {
                        "has_part" => {
                            if forward {
                                Some((1, NodeMode::Full))
                            } else if backward {
                                // Ascending into parent section: attach section & its conventions without sibling explosion
                                Some((0, NodeMode::SectionContext))
                            } else {
                                None
                            }
                        }
                        "note_link" => Some((1, NodeMode::Full)),
                        _ => None,
                    },
                    HopClass::SourceReasoning => Some((1, NodeMode::Full)),
                    HopClass::SemanticBridge if preset == Preset::Heuristic => {
                        let next = if target_is_theory {
                            NodeMode::Sink
                        } else {
                            NodeMode::Full
                        };
                        Some((1, next))
                    }
                    HopClass::ContainerHub if preset == Preset::Heuristic => {
                        if forward && target_is_theory {
                            // Entering a Theory shelf: 0-cost context sink, never bounces out to unrelated shelf-mates
                            Some((0, NodeMode::Sink))
                        } else if backward && current_is_seed {
                            // Starting directly on a Theory shelf: list its members at cost 1
                            Some((1, NodeMode::Full))
                        } else {
                            None
                        }
                    }
                    _ => None,
                }
            }
        },
    }
}

pub(super) fn call_neighborhood(
    workspace: &McpWorkspace,
    arguments: Value,
) -> Result<Value, ToolError> {
    let args: NeighborhoodArgs = parse_args(arguments)?;
    let applied = validate(args)?;
    let investigation = projected_investigation(workspace, applied.scope);
    let graph = load(workspace, investigation.as_deref())?;
    let as_of = as_of();
    let applied_json = json!({
        "preset": applied.preset.as_str(),
        "depth": applied.depth,
        "direction": applied.direction_name,
        "edge_types": applied.edge_types,
        "node_kinds": applied.node_kinds,
        "max_nodes": applied.max_nodes,
        "max_edges": applied.max_edges,
        "include_trashed": applied.include_trashed,
        "include_virtual": false,
        "scope": if investigation.is_some() { "investigation" } else { "accepted" },
    });
    let mut diagnostics = Vec::new();
    if applied.scope == Scope::Investigation && investigation.is_none() {
        diagnostics.push(scope_diagnostic());
    }

    // Resolve every seed first: any miss is an all-or-nothing not_found.
    let mut resolved = Vec::new();
    let mut missing = Vec::new();
    for seed in &applied.seeds {
        match graph.resolve(workspace, seed)? {
            Some(found) => resolved.push(found),
            None => missing.push(seed.clone()),
        }
    }
    if !missing.is_empty() {
        diagnostics.push(json!({
            "code": "node_not_found",
            "message": format!("{} of {} seed(s) not found; nothing was expanded", missing.len(), applied.seeds.len()),
            "details": { "missing_ids": missing },
        }));
        return Ok(json!({
            "status": status_value(ToolStatus::NotFound),
            "truncated": false,
            "as_of": as_of,
            "seed_ids": applied.seeds,
            "applied": applied_json,
            "nodes": [],
            "edges": [],
            "counts": { "nodes_returned": 0, "edges_returned": 0 },
            "diagnostics": diagnostics,
        }));
    }
    diagnostics.extend(graph.load_diagnostics.iter().cloned());

    let mut seed_ids: Vec<String> = Vec::new();
    let mut seed_indices: HashSet<usize> = HashSet::new();
    // Seeds returned as-is without expansion (unsupported objects).
    let mut static_seeds: Vec<(String, Target)> = Vec::new();
    let mut visits: BTreeMap<usize, Visit> = BTreeMap::new();
    let mut queue: VecDeque<(usize, u32, NodeMode)> = VecDeque::new();
    let mut retired_seeds = Vec::new();
    for found in &resolved {
        if seed_ids.contains(&found.canonical) {
            continue;
        }
        seed_ids.push(found.canonical.clone());
        if found.canonical != found.input {
            diagnostics.push(canonicalized(&found.input, &found.canonical));
        }
        if graph.target_retired(&found.canonical, found.target) {
            retired_seeds.push(found.canonical.clone());
        }
        match found.target {
            Target::Node(index) if graph.node_kind(index) != "unsupported" => {
                let seed = seed_ids.len() - 1;
                seed_indices.insert(index);
                visits.insert(
                    index,
                    Visit {
                        depth: 0,
                        via: None,
                        seed,
                        mode: NodeMode::Full,
                    },
                );
                queue.push_back((index, 0, NodeMode::Full));
            }
            Target::Relation(_) => {
                diagnostics.push(json!({
                    "code": "relation_seed",
                    "message": "seed is a relation and is not expanded; use graph.get to inspect its endpoints, or seed from an endpoint",
                    "details": { "relation_id": found.canonical },
                }));
            }
            target => static_seeds.push((found.canonical.clone(), target)),
        }
    }
    if !retired_seeds.is_empty() {
        diagnostics.push(json!({
            "code": "seed_retired",
            "message": "a requested seed is retired or trashed; it is returned with its lifecycle",
            "details": { "ids": retired_seeds },
        }));
    }

    let allowed: HashSet<&str> = applied.edge_types.iter().map(String::as_str).collect();
    let mut hidden_nodes: BTreeSet<usize> = BTreeSet::new();
    let mut hidden_relations: BTreeSet<usize> = BTreeSet::new();
    let mut unknown_relations: BTreeSet<usize> = BTreeSet::new();
    let mut filtered_by_type: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    let mut unexpanded: BTreeSet<usize> = BTreeSet::new();
    let mut visit_limited = false;
    let mut visited_count = visits.len();

    // Relations around the seeds that edge_types excludes (one hop).
    for &seed in &seed_indices {
        for &relation in &graph.incident[seed] {
            let kind = graph.relation_kind(relation);
            if kind != "unknown" && !allowed.contains(kind.as_str()) {
                filtered_by_type.entry(kind).or_default().insert(relation);
            }
        }
    }

    if applied.depth > 0 {
        'bfs: while let Some((current, popped_depth, popped_mode)) = queue.pop_front() {
            let current_visit = &visits[&current];
            if popped_depth > current_visit.depth || popped_mode < current_visit.mode {
                continue;
            }
            if current_visit.mode == NodeMode::Sink {
                continue;
            }
            let current_depth = current_visit.depth;
            let current_mode = current_visit.mode;
            let current_seed = current_visit.seed;
            let current_id = graph.node_id(current).to_owned();
            let current_kind = graph.node_kind(current);
            let current_is_seed = seed_indices.contains(&current);

            for &relation_index in &graph.incident[current] {
                let kind = graph.relation_kind(relation_index);
                if kind == "unknown" {
                    if current_depth < applied.depth {
                        unknown_relations.insert(relation_index);
                    }
                    continue;
                }
                if !allowed.contains(kind.as_str()) {
                    continue;
                }
                if !applied.include_trashed && graph.relation_retired(relation_index) {
                    if current_depth < applied.depth {
                        hidden_relations.insert(relation_index);
                    }
                    continue;
                }
                let hop_class = graph.hop_class(relation_index);
                let endpoints = graph.endpoints(relation_index);
                let mut transitions: BTreeMap<usize, (u32, NodeMode)> = BTreeMap::new();
                for own in endpoints.iter().filter(|e| e.node == current_id) {
                    for other in endpoints.iter().filter(|e| e.node != current_id) {
                        if !reachable(applied.direction, own.direction, other.direction) {
                            continue;
                        }
                        let Some(&target) = graph.node_index.get(other.node) else {
                            continue;
                        };
                        let step = if applied.preset == Preset::Raw {
                            Some((1, NodeMode::Full))
                        } else {
                            evaluate_typed_hop(
                                applied.preset,
                                current_mode,
                                current_kind,
                                current_is_seed,
                                hop_class,
                                kind.as_str(),
                                own.direction,
                                other.direction,
                                graph.node_kind(target),
                                graph.is_theory_node(target),
                            )
                        };
                        if let Some((cost, next_mode)) = step {
                            transitions
                                .entry(target)
                                .and_modify(|existing| {
                                    if cost < existing.0
                                        || (cost == existing.0 && next_mode > existing.1)
                                    {
                                        *existing = (cost, next_mode);
                                    }
                                })
                                .or_insert((cost, next_mode));
                        }
                    }
                }
                for (target, (cost, next_mode)) in transitions {
                    if hidden_nodes.contains(&target) {
                        continue;
                    }
                    let next_depth = current_depth.saturating_add(cost);
                    if next_depth > applied.depth {
                        unexpanded.insert(relation_index);
                        continue;
                    }
                    if let Some(existing) = visits.get_mut(&target) {
                        let improved_depth = next_depth < existing.depth;
                        let improved_mode = next_mode > existing.mode;
                        if !improved_depth && !improved_mode {
                            continue;
                        }
                        if improved_depth {
                            existing.depth = next_depth;
                            existing.via = Some(relation_index);
                            existing.seed = current_seed;
                        }
                        if improved_mode {
                            existing.mode = next_mode;
                        }
                        let push_depth = existing.depth;
                        let push_mode = existing.mode;
                        if cost == 0 {
                            queue.push_front((target, push_depth, push_mode));
                        } else {
                            queue.push_back((target, push_depth, push_mode));
                        }
                        continue;
                    }
                    if visited_count >= MAX_VISITED {
                        visit_limited = true;
                        break 'bfs;
                    }
                    visited_count += 1;
                    if !applied.include_trashed && graph.node_retired(target) {
                        hidden_nodes.insert(target);
                        continue;
                    }
                    visits.insert(
                        target,
                        Visit {
                            depth: next_depth,
                            via: Some(relation_index),
                            seed: current_seed,
                            mode: next_mode,
                        },
                    );
                    if cost == 0 {
                        queue.push_front((target, next_depth, next_mode));
                    } else {
                        queue.push_back((target, next_depth, next_mode));
                    }
                }
            }
        }
    }

    // Output nodes: node_kinds filter (seeds exempt), sort, layer-wise cap.
    let multi_seed = seed_ids.len() > 1;
    let mut filtered_nodes = 0usize;
    // (depth, kind, id, landscape index or None for static seeds)
    let mut candidates: Vec<(u32, &'static str, String, Option<usize>)> = Vec::new();
    for (&index, visit) in &visits {
        let kind = graph.node_kind(index);
        if visit.depth > 0
            && let Some(kinds) = &applied.node_kinds
            && !kinds.iter().any(|k| k == kind)
        {
            filtered_nodes += 1;
            continue;
        }
        let id = graph.node_id(index).to_owned();
        candidates.push((visit.depth, kind, id, Some(index)));
    }
    for (canonical, _) in &static_seeds {
        candidates.push((0, "unsupported", canonical.clone(), None));
    }
    candidates.sort();
    let nodes_seen = candidates.len();
    let nodes_cut = candidates.len() > applied.max_nodes;
    candidates.truncate(applied.max_nodes);
    let returned: HashMap<usize, u32> = candidates
        .iter()
        .filter_map(|(depth, _, _, index)| index.map(|index| (index, *depth)))
        .collect();

    // Output edges: allowed kind, visible, every endpoint returned.
    let mut edge_candidates: BTreeSet<(u32, String, String, usize)> = BTreeSet::new();
    for &index in returned.keys() {
        for &relation_index in &graph.incident[index] {
            let kind = graph.relation_kind(relation_index);
            if kind == "unknown" || !allowed.contains(kind.as_str()) {
                continue;
            }
            if !applied.include_trashed && graph.relation_retired(relation_index) {
                continue;
            }
            let depths: Option<Vec<u32>> = graph
                .endpoints(relation_index)
                .iter()
                .map(|endpoint| {
                    graph
                        .node_index
                        .get(endpoint.node)
                        .and_then(|i| returned.get(i))
                        .copied()
                })
                .collect();
            if let Some(depths) = depths {
                let min_depth = depths.into_iter().min().unwrap_or(0);
                edge_candidates.insert((
                    min_depth,
                    kind,
                    graph.relation_id(relation_index).to_owned(),
                    relation_index,
                ));
            }
        }
    }
    let edges_cut = edge_candidates.len() > applied.max_edges;
    let edges: Vec<Value> = edge_candidates
        .iter()
        .take(applied.max_edges)
        .map(|(_, _, _, index)| graph.edge_json(*index))
        .collect();

    let mut unavailable: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    let mut unsupported_kinds: BTreeSet<String> = BTreeSet::new();
    let mut nodes: Vec<Value> = Vec::new();
    for (depth, _, id, index) in &candidates {
        let (target, via, seed_of) = match index {
            Some(index) => {
                let visit = &visits[index];
                (
                    Target::Node(*index),
                    visit.via,
                    seed_ids[visit.seed].clone(),
                )
            }
            None => {
                let target = static_seeds
                    .iter()
                    .find(|(seed, _)| seed == id)
                    .map(|(_, target)| *target)
                    .expect("static seed");
                (target, None, id.clone())
            }
        };
        let (mut view, reason, _) = graph.view(id, target);
        graph.annotate_scope(id, &mut view);
        view.insert("depth".into(), json!(depth));
        view.insert("via_edge".into(), json!(via.map(|r| graph.relation_id(r))));
        if multi_seed {
            view.insert("seed_of".into(), json!(seed_of));
        }
        if view["kind"] == "unsupported"
            && let Some(entity_kind) = view["entity_kind"].as_str()
        {
            unsupported_kinds.insert(entity_kind.to_owned());
        }
        if let Some(reason) = reason {
            unavailable.entry(reason).or_default().push(id.clone());
        }
        nodes.push(Value::Object(view));
    }

    for entity_kind in unsupported_kinds {
        diagnostics.push(unsupported_diagnostic(&json!(entity_kind)));
    }
    for (reason, ids) in unavailable {
        diagnostics.push(content_unavailable(reason, ids));
    }
    if nodes_cut {
        diagnostics.push(json!({
            "code": "max_nodes_reached",
            "message": format!("stopped at max_nodes={}; deeper layers were cut first. Narrow edge_types, node_kinds or depth before raising the cap", applied.max_nodes),
            "details": { "limit": applied.max_nodes, "returned": nodes.len() },
        }));
    }
    if edges_cut {
        diagnostics.push(json!({
            "code": "max_edges_reached",
            "message": format!("stopped at max_edges={}; remaining relations omitted", applied.max_edges),
            "details": { "limit": applied.max_edges, "returned": edges.len() },
        }));
    }
    if visit_limited {
        diagnostics.push(json!({
            "code": "visit_limit_reached",
            "message": format!("traversal stopped after visiting {MAX_VISITED} entities"),
            "details": { "limit": MAX_VISITED },
        }));
    }
    if !unexpanded.is_empty() {
        diagnostics.push(json!({
            "code": "depth_frontier",
            "message": format!("{} relation(s) lead beyond depth {}; raise depth to follow them", unexpanded.len(), applied.depth),
            "details": { "unexpanded_edges": unexpanded.len() },
        }));
    }
    if !filtered_by_type.is_empty() {
        let counts: BTreeMap<String, usize> = filtered_by_type
            .into_iter()
            .map(|(kind, set)| (kind, set.len()))
            .collect();
        diagnostics.push(json!({
            "code": "edge_types_filtered",
            "message": "the seed has relations excluded by edge_types; list them in edge_types to follow them",
            "details": { "counts": counts },
        }));
    }
    if filtered_nodes > 0 {
        diagnostics.push(json!({
            "code": "nodes_filtered",
            "message": format!("{filtered_nodes} node(s) were traversed but omitted by node_kinds; edges touching them are omitted too"),
            "details": { "count": filtered_nodes },
        }));
    }
    if !unknown_relations.is_empty() {
        diagnostics.push(json!({
            "code": "unknown_relation_skipped",
            "message": "relations of unknown kind are never traversed or returned",
            "details": { "count": unknown_relations.len() },
        }));
    }
    if !hidden_nodes.is_empty() || !hidden_relations.is_empty() {
        diagnostics.push(json!({
            "code": "retired_hidden",
            "message": "retired or trashed objects were hidden; pass include_trashed to include them",
            "details": {
                "count": hidden_nodes.len() + hidden_relations.len(),
                "nodes": hidden_nodes.len(),
                "relations": hidden_relations.len(),
            },
        }));
    }

    let truncated = nodes_cut || edges_cut || visit_limited;
    let mut counts = json!({ "nodes_returned": nodes.len(), "edges_returned": edges.len() });
    if truncated {
        counts["nodes_seen"] = json!(nodes_seen);
    }
    let status = if truncated {
        ToolStatus::Truncated
    } else {
        ToolStatus::Ok
    };
    Ok(json!({
        "status": status_value(status),
        "truncated": truncated,
        "as_of": as_of,
        "seed_ids": seed_ids,
        "applied": applied_json,
        "nodes": nodes,
        "edges": edges,
        "counts": counts,
        "diagnostics": diagnostics,
    }))
}
