//! Controlled sandboxed interactive sketch explainer MCP tools (`sketch.propose`
//! and `sketch.get`, Proposal 1 §9).
//!
//! Bridges open-domain engineering architecture, data flow, and multi-representation
//! spatial isomorphisms (e.g., neural bipartite graph <-> matrix columns <-> residual
//! stream) before handing off to `scene.propose` for declarative math surgery.
//!
//! Security & epistemic guarantees:
//! - Never modifies the accepted workspace map or artifact catalog;
//! - Enforces 48 KiB HTML cap, zero external links/network/host-escape APIs,
//!   tag balance & lexical JS checks;
//! - Strictly locks `epistemic_status` to `illustration` with mandatory non-empty `caveats`;
//! - Persists validated sketches immutably under `.mathscape/sketch/<sha256>.json`.

use mathscape_agent::{ToolError, ToolErrorCode, ToolStatus};
use mathscape_scene::{
    ALLOWED_SKETCH_LIBS, MAX_SKETCH_CAVEATS, MAX_SKETCH_HTML_BYTES, MAX_SKETCH_ILLUSTRATES,
    MAX_SKETCH_LIBS, SKETCH_ID_PREFIX, SceneError, parse_and_validate_sketch,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{SKETCH_GET, SKETCH_PROPOSE, diagnostic, parse_args};
use crate::McpWorkspace;

const PROPOSE_DESCRIPTION: &str = "Validate and persist one self-contained interactive HTML/SVG/CSS/JS explainer sketch rendered inside a zero-network, zero-privilege `<iframe sandbox=\"allow-scripts\">` card in Xiao-Pi's dialogue and inquiry archive. Use for open-domain engineering architecture, data flows, or multi-representation spatial isomorphisms (e.g. bipartite neural graph <-> matrix columns <-> residual stream) when text/static formulas are slow and `scene.propose` primitives do not fit; do NOT hijack pure matrix/3D subspace transforms that belong to `scene.propose`. The host Sketch Kit automatically injects active `--ms-*` theme variables (Obsidian/Parchment/Slate), utility classes (`.ms-grid-2`, `.ms-card`, `.ms-controls`, `.ms-slider`, `.ms-btn`, `.ms-pill`, `.ms-readout`, `.ms-legend`), ResizeObserver auto-height sync, and offline KaTeX (`data-tex=\"...\"` / `window.ms.tex(el, latex)`). Hard rules: <= 48 KiB, zero external links/CDN/fetch/XHR/WebSocket/`window.parent`/`__TAURI__`, `epistemic_status` is strictly `illustration`, and `caveats` must be non-empty. Returns `status: \"rejected\"` with line-numbered diagnostics on error so you can fix and resubmit in one shot.";

const GET_DESCRIPTION: &str = "Read back a previously persisted interactive sketch artifact by its content-addressed `sketch_id` (`mathscape:sketch/<sha256>`).";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GetArgs {
    sketch_id: String,
}

pub(super) fn propose_definition() -> Value {
    json!({
        "name": SKETCH_PROPOSE,
        "description": PROPOSE_DESCRIPTION,
        "inputSchema": {
            "type": "object",
            "properties": {
                "title": {
                    "type": "string",
                    "description": "Concise title of what this interactive explainer maps or clarifies."
                },
                "summary": {
                    "type": "string",
                    "description": "1-2 sentences stating how to interact with the sketch and what bridge it illuminates."
                },
                "html": {
                    "type": "string",
                    "description": format!(
                        "Self-contained HTML/SVG/CSS/JS fragment (<= {MAX_SKETCH_HTML_BYTES} bytes). Lean on injected Sketch Kit classes (`.ms-grid-2`, `.ms-card`, `.ms-controls`, `.ms-slider`, `.ms-btn`, `.ms-pill`, `.ms-readout`) and `--ms-*` CSS variables; use `data-tex=\"...\"` or `window.ms.tex(el, latex)` for offline math formulas. Never use `<script src>`, `<link>`, `<iframe>`, external URLs, `fetch`, `XMLHttpRequest`, `window.parent`, or `__TAURI__`."
                    )
                },
                "epistemic_status": {
                    "type": "string",
                    "enum": ["illustration"],
                    "description": "Always `illustration` (optional; defaults to `illustration`; any other value is rejected)."
                },
                "caveats": {
                    "type": "array",
                    "items": { "type": "string" },
                    "minItems": 1,
                    "maxItems": MAX_SKETCH_CAVEATS,
                    "description": "Mandatory non-empty list of epistemic caveats stating what this sketch simplifies and that it is not a formal proof."
                },
                "illustrates": {
                    "type": "array",
                    "items": { "type": "string" },
                    "maxItems": MAX_SKETCH_ILLUSTRATES,
                    "description": "Optional Mathscape object/concept IDs or labels illustrated by this sketch."
                },
                "inquiry_id": {
                    "type": "string",
                    "description": "Optional focused `inquiry_id` from `[mathscape.inquiry_focus]` so the sketch is indexed in that inquiry's archive for long-term replay."
                },
                "sage_receipt_ref": {
                    "type": "string",
                    "description": "Optional `mathscape:sage-receipt/<64-hex>` when the sketch displays exact numerical/symbolic values backed by `sage.probe`."
                },
                "libs": {
                    "type": "array",
                    "items": {
                        "type": "string",
                        "enum": ALLOWED_SKETCH_LIBS
                    },
                    "maxItems": MAX_SKETCH_LIBS,
                    "description": "Optional allowlisted local offline libraries to enable in the sandbox (defaults to `[\"katex\"]`; pass `[]` to disable)."
                }
            },
            "required": ["title", "summary", "html", "caveats"],
            "additionalProperties": false
        }
    })
}

pub(super) fn get_definition() -> Value {
    json!({
        "name": SKETCH_GET,
        "description": GET_DESCRIPTION,
        "inputSchema": {
            "type": "object",
            "properties": {
                "sketch_id": {
                    "type": "string",
                    "description": format!("Content-addressed sketch id (`{SKETCH_ID_PREFIX}<64-hex>`).")
                }
            },
            "required": ["sketch_id"],
            "additionalProperties": false
        }
    })
}

pub(super) fn propose(workspace: &McpWorkspace, arguments: Value) -> Result<Value, ToolError> {
    if !arguments.is_object() {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            "sketch.propose arguments must be a JSON object",
        ));
    }
    let receipt_store = workspace.sage_receipt_store();
    let outcome = parse_and_validate_sketch(arguments, Some(&receipt_store));
    if outcome.has_errors() {
        return Ok(json!({
            "status": "rejected",
            "sketch_id": Value::Null,
            "diagnostics": outcome.diagnostics,
        }));
    }
    let mut spec = outcome
        .spec
        .ok_or_else(|| ToolError::new(ToolErrorCode::Internal, "validated sketch missing spec"))?;
    if spec
        .inquiry_id
        .as_deref()
        .is_none_or(|id| id.trim().is_empty())
    {
        spec.inquiry_id = workspace.focused_inquiry_id();
    }
    let stored = workspace
        .sketch_store()
        .store_validated(spec, outcome.diagnostics, outcome.sage_receipt_provenance)
        .map_err(map_sketch_error)?;

    Ok(json!({
        "status": ToolStatus::Ok,
        "sketch_id": stored.sketch_id,
        "diagnostics": stored.diagnostics,
        "sketch": stored,
    }))
}

pub(super) fn get(workspace: &McpWorkspace, arguments: Value) -> Result<Value, ToolError> {
    let args: GetArgs = parse_args(arguments)?;
    let sketch_id = args.sketch_id.trim();
    if sketch_id.is_empty() {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            "sketch_id must not be blank",
        ));
    }
    match workspace.sketch_store().load(sketch_id) {
        Ok(stored) => Ok(json!({
            "status": ToolStatus::Ok,
            "sketch": stored,
        })),
        Err(SceneError::NotFound(id)) => Ok(json!({
            "status": ToolStatus::NotFound,
            "sketch_id": id,
            "diagnostics": [diagnostic("sketch_not_found", format!("sketch `{id}` does not exist"))],
        })),
        Err(other) => Err(map_sketch_error(other)),
    }
}

fn map_sketch_error(error: SceneError) -> ToolError {
    match error {
        SceneError::InvalidArg(message) => ToolError::new(ToolErrorCode::InvalidArg, message),
        SceneError::NotFound(id) => ToolError::new(
            ToolErrorCode::InvalidArg,
            format!("sketch `{id}` not found"),
        ),
        SceneError::Io { path, source } => ToolError::new(
            ToolErrorCode::Internal,
            format!("sketch storage I/O error at {}: {source}", path.display()),
        ),
    }
}
