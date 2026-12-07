//! Declarative Math Scene MCP tools (`scene.propose` and `scene.get`, Proposal 1 Slice 2a).
//!
//! Both tools never modify the accepted workspace map or artifact catalog:
//! - `scene.propose` validates a `MathSceneIr v0` payload (epistemic red lines,
//!   bounds, referential closure, optional `SageProbeReceipt` verification, and
//!   deterministic layout lint) and persists valid scenes as content-addressed
//!   immutable JSON under `.mathscape/scene/scenes/`.
//! - `scene.get` retrieves a previously stored `MathSceneArtifact v0` by `scene_id`.

use mathscape_agent::{ToolError, ToolErrorCode, ToolStatus};
use mathscape_scene::{
    MATH_SCENE_ID_PREFIX, MATH_SCENE_IR_VERSION, MAX_MATRICES, MAX_MATRIX_DIM, MAX_STEPS,
    SceneError, parse_and_validate_scene,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{SCENE_GET, SCENE_PROPOSE, diagnostic, parse_args};
use crate::McpWorkspace;

const PROPOSE_DESCRIPTION: &str = "Validate and persist one declarative Math Scene IR v0 artifact for interactive visualization in Xiao-Pi's dialogue and Lab panel (currently `kind: \"matrix_stepper\"` for Manim-style step-by-step matrix decomposition & multiplication highlighting). Prefer computing exact LaTeX entries with `sage.probe` first and passing its `receipt_id` as `sage_receipt_ref`. Epistemic hard rules: `epistemic_status` must be `illustration`, `numeric_check`, or `sourced_figure` (never `proof` or `verified`); `caveats` must be non-empty; zero executable code fields. On validation error returns `status: \"rejected\"` with structured diagnostics so you can fix and resubmit in one shot.";

const GET_DESCRIPTION: &str = "Read back a previously persisted Math Scene Artifact v0 by its content-addressed `scene_id` (`mathscape:scene/<sha256>`).";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposeArgs {
    scene: Value,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GetArgs {
    scene_id: String,
}

pub(super) fn propose_definition() -> Value {
    json!({
        "name": SCENE_PROPOSE,
        "description": PROPOSE_DESCRIPTION,
        "inputSchema": {
            "type": "object",
            "properties": {
                "scene": {
                    "type": "object",
                    "description": format!(
                        "Declarative MathSceneIr v0 object (`ir_version: \"{MATH_SCENE_IR_VERSION}\"`, `kind: \"matrix_stepper\"`). Supports 1..={MAX_MATRICES} matrices (up to {MAX_MATRIX_DIM}x{MAX_MATRIX_DIM} cells with exact KaTeX `latex`, optional finite `value` and click-to-inspect `note`) and 1..={MAX_STEPS} steps (each with `id`, `title`, `caption`, optional `predict` {{prompt, choices?, reveal_note?}}, ordered `visible_matrices`, optional inter-matrix `operators` e.g. [\"\\\\cdot\", \"=\"], `highlights` [{{matrix_id, target: {{scope: row|col|cell|all, ...}}, tone, label?}}], `formula_latex`, `callouts`, `focus_matrix_id`). Must include `epistemic_status` (`illustration`|`numeric_check`|`sourced_figure`) and non-empty `caveats`."
                    ),
                    "properties": {
                        "ir_version": { "type": "string", "const": MATH_SCENE_IR_VERSION },
                        "kind": { "type": "string", "enum": ["matrix_stepper"] },
                        "title": { "type": "string" },
                        "subtitle": { "type": "string" },
                        "illustrates": { "type": "array", "items": { "type": "string" } },
                        "epistemic_status": {
                            "type": "string",
                            "enum": ["illustration", "numeric_check", "sourced_figure"]
                        },
                        "assumptions_shown": { "type": "array", "items": { "type": "string" } },
                        "caveats": { "type": "array", "items": { "type": "string" }, "minItems": 1 },
                        "sage_receipt_ref": { "type": "string" },
                        "matrices": { "type": "array", "minItems": 1, "maxItems": MAX_MATRICES },
                        "steps": { "type": "array", "minItems": 1, "maxItems": MAX_STEPS }
                    },
                    "required": [
                        "ir_version",
                        "kind",
                        "title",
                        "epistemic_status",
                        "caveats",
                        "matrices",
                        "steps"
                    ]
                }
            },
            "required": ["scene"],
            "additionalProperties": false
        }
    })
}

pub(super) fn get_definition() -> Value {
    json!({
        "name": SCENE_GET,
        "description": GET_DESCRIPTION,
        "inputSchema": {
            "type": "object",
            "properties": {
                "scene_id": {
                    "type": "string",
                    "description": format!("Content-addressed scene id (`{MATH_SCENE_ID_PREFIX}<64-hex>`).")
                }
            },
            "required": ["scene_id"],
            "additionalProperties": false
        }
    })
}

pub(super) fn propose(workspace: &McpWorkspace, arguments: Value) -> Result<Value, ToolError> {
    let args: ProposeArgs = parse_args(arguments)?;
    let receipt_store = workspace.sage_receipt_store();
    let outcome = parse_and_validate_scene(args.scene, Some(&receipt_store));
    if outcome.has_errors() {
        return Ok(json!({
            "status": "rejected",
            "scene_id": Value::Null,
            "diagnostics": outcome.diagnostics,
        }));
    }
    let spec = outcome
        .spec
        .ok_or_else(|| ToolError::new(ToolErrorCode::Internal, "validated scene missing spec"))?;
    let stored = workspace
        .scene_store()
        .store_validated(spec, outcome.diagnostics, outcome.sage_receipt_provenance)
        .map_err(map_scene_error)?;

    Ok(json!({
        "status": ToolStatus::Ok,
        "scene_id": stored.scene_id,
        "diagnostics": stored.diagnostics,
        "scene": stored,
    }))
}

pub(super) fn get(workspace: &McpWorkspace, arguments: Value) -> Result<Value, ToolError> {
    let args: GetArgs = parse_args(arguments)?;
    let scene_id = args.scene_id.trim();
    if scene_id.is_empty() {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            "scene_id must not be blank",
        ));
    }
    match workspace.scene_store().load(scene_id) {
        Ok(stored) => Ok(json!({
            "status": ToolStatus::Ok,
            "scene": stored,
        })),
        Err(SceneError::NotFound(id)) => Ok(json!({
            "status": ToolStatus::NotFound,
            "scene_id": id,
            "diagnostics": [diagnostic("scene_not_found", format!("scene `{id}` does not exist"))],
        })),
        Err(other) => Err(map_scene_error(other)),
    }
}

fn map_scene_error(error: SceneError) -> ToolError {
    match error {
        SceneError::InvalidArg(message) => ToolError::new(ToolErrorCode::InvalidArg, message),
        SceneError::NotFound(id) => {
            ToolError::new(ToolErrorCode::InvalidArg, format!("scene `{id}` not found"))
        }
        SceneError::Io { path, source } => ToolError::new(
            ToolErrorCode::Internal,
            format!("scene storage I/O error at {}: {source}", path.display()),
        ),
    }
}
