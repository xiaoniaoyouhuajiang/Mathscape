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
    MATH_SCENE_ID_PREFIX, MATH_SCENE_IR_VERSION, MAX_3D_PARAMS, MAX_3D_PLANES, MAX_3D_POINTS,
    MAX_3D_READOUTS, MAX_3D_VECTORS, MAX_COMPOSITE_PANELS, MAX_MATRICES, MAX_MATRIX_DIM, MAX_STEPS,
    SceneError, parse_and_validate_scene,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{SCENE_GET, SCENE_PROPOSE, diagnostic, parse_args};
use crate::McpWorkspace;

const PROPOSE_DESCRIPTION: &str = "Validate and persist one declarative Math Scene IR v0 artifact for interactive visualization in Xiao-Pi's dialogue and Lab panel. Supports three kinds: (1) `matrix_stepper` (T2b Manim-style step-by-step matrix highlighting with ordered `visible_matrices` and `operators`), (2) `vector_space_3d` (T2a lightweight Three.js 3D subspace, translucent hyperplanes, affine parameter-driven vectors `base + sum(param * delta)`, live scalar `readouts`, and clickable slider `stops`), and (3) `composite` (two-pane linked view combining e.g. `matrix_stepper` + `vector_space_3d`). Prefer computing exact LaTeX entries and coordinates with `sage.probe` first and passing its `receipt_id` as `sage_receipt_ref`. Epistemic hard rules: `epistemic_status` must be `illustration`, `numeric_check`, or `sourced_figure` (never `proof` or `verified`); `caveats` must be non-empty; zero executable code fields. On validation error returns `status: \"rejected\"` with structured diagnostics so you can fix and resubmit in one shot.";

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
                        "Declarative MathSceneIr v0 object (`ir_version: \"{MATH_SCENE_IR_VERSION}\"`, `kind`: `matrix_stepper` | `vector_space_3d` | `composite`). For `matrix_stepper`: 1..={MAX_MATRICES} matrices (up to {MAX_MATRIX_DIM}x{MAX_MATRIX_DIM}) and 1..={MAX_STEPS} steps (`visible_matrices`, `operators`, `highlights`, `formula_latex`, `predict`). For `vector_space_3d`: 0..={MAX_3D_PARAMS} slider `params` (with landmark `stops`), 0..={MAX_3D_PLANES} `planes` (normal/point/extent), 1..={MAX_3D_VECTORS} `vectors` (`base` + affine `terms` [{{param_id, delta}}], `dashed`, `show_trail`), 0..={MAX_3D_POINTS} `points`, 0..={MAX_3D_READOUTS} live `readouts`, optional `predict` & `camera`. For `composite`: `layout` (`split_horizontal`|`stacked`) and exactly {MAX_COMPOSITE_PANELS} `panels` each carrying `id`, optional `title`, and a `matrix_stepper` or `vector_space_3d` body. Must include `epistemic_status` (`illustration`|`numeric_check`|`sourced_figure`) and non-empty `caveats`."
                    ),
                    "properties": {
                        "ir_version": { "type": "string", "const": MATH_SCENE_IR_VERSION },
                        "kind": {
                            "type": "string",
                            "enum": ["matrix_stepper", "vector_space_3d", "composite"]
                        },
                        "title": { "type": "string" },
                        "subtitle": { "type": "string" },
                        "illustrates": { "type": "array", "items": { "type": "string" } },
                        "inquiry_id": { "type": "string", "description": "Optional focused inquiry_id so the scene is indexed in that inquiry's archive for long-term replay." },
                        "epistemic_status": {
                            "type": "string",
                            "enum": ["illustration", "numeric_check", "sourced_figure"]
                        },
                        "assumptions_shown": { "type": "array", "items": { "type": "string" } },
                        "caveats": { "type": "array", "items": { "type": "string" }, "minItems": 1 },
                        "sage_receipt_ref": { "type": "string" },
                        "matrices": { "type": "array", "minItems": 1, "maxItems": MAX_MATRICES },
                        "steps": { "type": "array", "minItems": 1, "maxItems": MAX_STEPS },
                        "params": { "type": "array", "maxItems": MAX_3D_PARAMS },
                        "planes": { "type": "array", "maxItems": MAX_3D_PLANES },
                        "vectors": { "type": "array", "minItems": 1, "maxItems": MAX_3D_VECTORS },
                        "points": { "type": "array", "maxItems": MAX_3D_POINTS },
                        "readouts": { "type": "array", "maxItems": MAX_3D_READOUTS },
                        "predict": { "type": "object" },
                        "camera": { "type": "object" },
                        "axis_labels": { "type": "array", "minItems": 3, "maxItems": 3 },
                        "layout": { "type": "string", "enum": ["split_horizontal", "stacked"] },
                        "panels": { "type": "array", "minItems": MAX_COMPOSITE_PANELS, "maxItems": MAX_COMPOSITE_PANELS }
                    },
                    "required": [
                        "ir_version",
                        "kind",
                        "title",
                        "epistemic_status",
                        "caveats"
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
    let mut spec = outcome
        .spec
        .ok_or_else(|| ToolError::new(ToolErrorCode::Internal, "validated scene missing spec"))?;
    if spec
        .inquiry_id
        .as_deref()
        .is_none_or(|id| id.trim().is_empty())
    {
        spec.inquiry_id = workspace.focused_inquiry_id();
    }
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
