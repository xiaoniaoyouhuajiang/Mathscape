//! Minimal MCP stdio server: newline-delimited JSON-RPC 2.0.
//!
//! Implemented methods: `initialize`, `notifications/*` (ignored), `ping`,
//! `tools/list`, `tools/call`. Everything else is `-32601`. Tool business
//! statuses and call errors travel inside a normal `tools/call` result; only
//! protocol faults (bad JSON, invalid envelope, unknown method/tool,
//! malformed params) are JSON-RPC errors.

use std::io::{self, BufRead, Write};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Value, json};

use crate::McpWorkspace;
use crate::tools::{self, ToolOutput};

pub const JSONRPC_VERSION: &str = "2.0";
pub const SERVER_NAME: &str = "mathscape";
pub const LATEST_PROTOCOL_VERSION: &str = "2025-06-18";
/// Protocol versions this subset actually implements. A client asking for one
/// of these gets it echoed back; anything else, including a newer date this
/// server does not implement, gets [`LATEST_PROTOCOL_VERSION`].
pub const SUPPORTED_PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

pub struct McpServer {
    workspace: McpWorkspace,
}

impl McpServer {
    pub fn new(workspace: McpWorkspace) -> Self {
        Self { workspace }
    }

    pub fn workspace(&self) -> &McpWorkspace {
        &self.workspace
    }

    /// Serves requests until `reader` reaches EOF. Each response is written
    /// as one line and flushed immediately.
    pub fn serve(&self, reader: impl BufRead, mut writer: impl Write) -> io::Result<()> {
        for line in reader.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            if let Some(response) = self.handle_line(&line) {
                serde_json::to_writer(&mut writer, &response)?;
                writer.write_all(b"\n")?;
                writer.flush()?;
            }
        }
        Ok(())
    }

    /// Handles one raw JSON-RPC line; `None` for notifications.
    pub fn handle_line(&self, line: &str) -> Option<Value> {
        match serde_json::from_str::<Value>(line) {
            Ok(message) => self.handle_message(message),
            Err(error) => Some(error_response(
                Value::Null,
                PARSE_ERROR,
                format!("parse error: {error}"),
            )),
        }
    }

    /// Handles one decoded JSON-RPC message.
    ///
    /// Returns `None` for notifications and for client responses (an `id`
    /// and no `method` — this server never sends requests, so it must not
    /// answer those). Invalid envelopes are `-32600` with a null id.
    pub fn handle_message(&self, message: Value) -> Option<Value> {
        let Value::Object(message) = message else {
            return Some(error_response(
                Value::Null,
                INVALID_REQUEST,
                "batch and non-object messages are not supported",
            ));
        };
        // A client response has an id and no method. Do not reply, even when
        // the envelope is otherwise wrong.
        if message.contains_key("id") && !message.contains_key("method") {
            return None;
        }
        if message.get("jsonrpc").and_then(Value::as_str) != Some(JSONRPC_VERSION) {
            return Some(invalid_request("jsonrpc must be \"2.0\""));
        }
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            return Some(invalid_request("method must be a string"));
        };
        let Some(id) = message.get("id") else {
            // Notifications (`notifications/initialized`, `…/cancelled`) need no reply.
            return None;
        };
        if !is_request_id(id) {
            // JSON-RPC allows string, number, or null; MCP requests must not use null.
            return Some(invalid_request("request id must be a string or number"));
        }
        let id = id.clone();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        Some(match self.dispatch(method, params) {
            Ok(result) => json!({ "jsonrpc": JSONRPC_VERSION, "id": id, "result": result }),
            Err((code, text)) => error_response(id, code, text),
        })
    }

    fn dispatch(&self, method: &str, params: Value) -> Result<Value, (i64, String)> {
        match method {
            "initialize" => Ok(initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools::tool_definitions() })),
            "tools/call" => self.call_tool(params),
            other => Err((METHOD_NOT_FOUND, format!("method not found: {other}"))),
        }
    }

    fn call_tool(&self, params: Value) -> Result<Value, (i64, String)> {
        let name = params.get("name").and_then(Value::as_str).ok_or((
            INVALID_PARAMS,
            "tools/call requires a string `name`".to_owned(),
        ))?;
        let arguments = params.get("arguments").cloned().unwrap_or(Value::Null);
        let outcome = tools::call(&self.workspace, name, arguments)
            .ok_or_else(|| (INVALID_PARAMS, format!("unknown tool: {name}")))?;
        let (text, structured, is_error) = match outcome {
            Ok(ToolOutput::Structured(result)) => (result.to_string(), result, false),
            Ok(ToolOutput::Text { text, structured }) => (text, structured, false),
            Ok(ToolOutput::Image {
                text,
                png,
                mime_type,
            }) => {
                // Image results carry no structuredContent: MCP clients that
                // see it drop content[] and the image with it.
                return Ok(json!({
                    "content": [
                        { "type": "text", "text": text },
                        { "type": "image", "data": BASE64.encode(png), "mimeType": mime_type },
                    ],
                    "isError": false,
                }));
            }
            Err(error) => {
                let structured = serde_json::to_value(error.into_response()).unwrap_or_else(|_| {
                    json!({ "error": { "code": "internal", "message": "failed to encode error" } })
                });
                (structured.to_string(), structured, true)
            }
        };
        Ok(json!({
            "content": [{ "type": "text", "text": text }],
            "structuredContent": structured,
            "isError": is_error,
        }))
    }
}

fn initialize(params: &Value) -> Value {
    let requested = params.get("protocolVersion").and_then(Value::as_str);
    let version = requested
        .filter(|version| SUPPORTED_PROTOCOL_VERSIONS.contains(version))
        .unwrap_or(LATEST_PROTOCOL_VERSION);
    let mut result = json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") },
        "instructions": "Mathscape workspace tools (read-only except that material.read may parse scanned PDF pages). Use workspace.search to find materials, material.grep for coarse location inside known artifact ids (markdown bodies; a PDF id is canonical first: when the PDF has a canonical markdown head, every markdown snapshot of that lineage is searched (the union of coverage.covered, not only the head) and those hits carry the matching snapshot's artifact_id, an md_byte_range locator, canonical_id, coverage and partial; pages outside that union, or every page without a usable head, are searched in the native text layer, and those hits carry surface pdf_text_layer and a pdf_pages locator of the matching page; a grep hit is a location, never quotable body text: quote or build nodes only from material.read on the hit's artifact_id and locator), pdf.outline for a PDF table of contents (pdf_page_index is 0-based; nothing is persisted), then material.read with a locator to quote exact passages (pdf_pages is 1-based). When a canonical markdown view exists, those tools include canonical_id, coverage and partial; partial true means the request or the book is not fully covered. material.read of a PDF always returns canonical Marker markdown, never the raw text layer, even when the pages have one: it serves immutable markdown snapshots: one that contains every requested page, or several stitched in page order (details.served_segments gives each piece's artifact_id, pages and md_byte_range for quoting); pages already parsed are never parsed again. If some requested pages are not parsed yet, the same call runs Marker locally on just those missing pages and waits for it (synchronous, may take minutes; keep ranges small, at most 12 newly parsed pages), then returns the stitched markdown. A read of a PDF that is already being parsed waits for that parse. details.ensure.status is reused or expanded on success, otherwise blocked_budget, capability_unavailable or failed (with a reason; nothing is left running), and no text-layer fallback is returned. Never poll or re-read to wait for parsing. Search, grep and outline never run Marker. graph.get and graph.neighborhood navigate the material landscape: a read-time projection of artifacts, source spans, source units, ink snapshots and notes, including synthetic bridges (contains_span unit->span, has_part parent->child, located_in span->artifact, has_snapshot note->snapshot, note_link note->linked target) next to conversion and semantic relations. Graph nodes carry no body text; pass content_ref.artifact_id and content_ref.locator to material.read unchanged. Recipes: R1 search hit -> graph.get -> material.read(content_ref), and if content_ref is null read content_unavailable.reason instead of guessing byte ranges; R2 graph.neighborhood(node_id, depth=1) with defaults for structural neighbors; R3 proofs are opt-in, e.g. edge_types=[contains_span, has_part, proves, states], depth=2; R4 add cites only when crossing works, keep depth <= 2 with an explicit max_nodes, and on truncated narrow edge_types or depth before raising caps; R5 a Markdown artifact's units: direction=in, depth=2, node_kinds=[source_unit] (unit->artifact is direction=out; from a PDF use direction=both, depth=3); R6 notes, snapshots and ink spans: content_ref.type=ink_page -> call ink.page_image(content_ref.node_id, page_id); notes link to sources via note_link (opt-in edge) and to frozen evidence via has_snapshot (default edge). R7 to see a PDF page (figures, diagrams, layout, or to check canonical markdown against the page), call pdf.page_image(artifact_id, page) with the same 1-based page as pdf_pages, optionally a normalized crop {left, top, right, bottom} on the displayed page; it returns a PNG, never runs Marker and writes nothing. Read relation endpoints (role, side), not only from/to, which are null for multi-endpoint relations.",
    });
    if let Some(instructions) = result["instructions"].as_str() {
        result["instructions"] = json!(format!(
            "{instructions} R8 for Lean, call mathlib.search with a profile_id to find local mathlib candidates, then call lean.check with the same profile_id and a complete source_text; the response includes the profile fingerprint and an immutable receipt. Lean results are profile-local and do not contact the network. R9 artifact.stage is the bounded round-local file staging exception: it requires a round token, accepts only text content, and never writes the ArtifactPool or map. R10 propose_changes is the Phase2 source-layer proposal exception: it requires a round token, validates immutable Markdown SourceSpan ranges, supports source_span/source_unit/source_relation create/edit proposals, returns staged or blocked, and never changes the accepted map; use get_change_set to read the proposal back and list_change_sets to find this investigation's change sets; to revise one, pass its supersedes to propose_changes. R11 for fast symbolic/numerical checks or counterexample search, call sage.docs to inspect live local SageMath/SymPy signatures when unsure, then sage.probe with pure Python syntax (no REPL preparser `R.<x>`, use `**` not `^`, use `QQ(1)/QQ(3)` for exact rationals) and prelude helpers `assert_eq`/`assert_true`/`emit_latex`/`emit_table`; receipts are immutable `computational_probe` records with explicit `backend_kind` and `exactness`, never `kernel_verified`. R12 for interactive mathematical animations (`matrix_stepper`, `vector_space_3d`, or two-pane `composite`), compute exact entries and 3D coordinates with `sage.probe` first, then call `scene.propose` with a declarative `MathSceneIr v0` payload (`epistemic_status` in `illustration|numeric_check|sourced_figure`, non-empty `caveats`, optional `sage_receipt_ref` and `predict` prompts); read stored scenes back with `scene.get`. R13 for open-domain engineering architecture, data flows, or multi-representation spatial isomorphisms (e.g. bipartite graph <-> matrix columns <-> residual stream) where `scene.propose` primitives do not fit, call `sketch.propose` with self-contained HTML/SVG/CSS/JS (<= 48 KiB, zero external links/network/host-escape, fixed `illustration` status, mandatory `caveats`, optional `inquiry_id` and `sage_receipt_ref`); lean on injected Sketch Kit classes/theme tokens and `data-tex`/`window.ms.tex`; read stored sketches back with `sketch.get`. R14 for participatory working-claim sketching and convergence under a focused inquiry (C1), call `claim.upsert` with a bound round token (draft-only: writes strictly to `working_claims`, never touches the formal map or stages a `propose_changes` change set) to record `agent_mirror`, at most one `active_probe`, optional `probe_evidence_ref`/`ink_ref`/`gap_note`, and `status` in `sketching|probing|agreed_gap|converged`. When the user explicitly asks to compile a converged working claim into a proposal (C2), pass its `claim_id` as `origin_draft_id` on `propose_changes` alongside `serves`. R15 for asynchronous review of substantive user amendments listed in `[mathscape.review_delta].pending_agent_reviews` (C2 / V7), call `review.record_verdict` with a bound round token and matching `expected_revision` (metadata-only: never mutates `map_objects` or raises `Trust`) to record `confirmed` (silently clearing the pending badge) or `counterexample_warning` with a checkable `counterexample_summary` (and optional `evidence_ref` / corrective `suggested_change_set_id`). A sandbox investigation may span multiple rounds of one dialogue thread."
        ));
    }
    result
}

fn invalid_request(message: impl Into<String>) -> Value {
    error_response(Value::Null, INVALID_REQUEST, message)
}

/// Request ids are JSON strings or numbers. Null, bool, object, and array are rejected.
fn is_request_id(id: &Value) -> bool {
    matches!(id, Value::String(_) | Value::Number(_))
}

fn error_response(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": id,
        "error": { "code": code, "message": message.into() },
    })
}
