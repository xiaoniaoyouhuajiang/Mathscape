//! Declarative `MathSceneIr v0` schema (Proposal 1 §6.2).
//!
//! Pure data model with zero executable code fields: the frontend renders
//! scenes exclusively through curated visual primitives (`matrix_stepper` in
//! Slice 2a; `vector_space_3d` and `composite` planned for Slice 2b).

use mathscape_tool_sage::{SageBackendKind, SageExactness};
use serde::{Deserialize, Serialize};

pub const MATH_SCENE_IR_VERSION: &str = "math_scene_ir v0";
pub const MATH_SCENE_ARTIFACT_SCHEMA: &str = "math_scene_artifact v0";
pub const MATH_SCENE_ID_PREFIX: &str = "mathscape:scene/";
pub const DEFAULT_SCENES_REL_DIR: &str = ".mathscape/scene/scenes";

/// Epistemic status of a Math Scene. Strictly excludes `proof` / `verified` /
/// `kernel_verified` (Proposal 1 §3.2, EMIR §9.1).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SceneEpistemicStatus {
    Illustration,
    NumericCheck,
    SourcedFigure,
}

impl SceneEpistemicStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Illustration => "illustration",
            Self::NumericCheck => "numeric_check",
            Self::SourcedFigure => "sourced_figure",
        }
    }
}

/// Top-level declarative Math Scene IR submitted by the Agent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MathSceneSpec {
    pub ir_version: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// Optional Mathscape object/node IDs or concept references illustrated by this scene.
    #[serde(default)]
    pub illustrates: Vec<String>,
    pub epistemic_status: SceneEpistemicStatus,
    #[serde(default)]
    pub assumptions_shown: Vec<String>,
    /// Mandatory epistemic caveats shown permanently alongside the scene.
    #[serde(default)]
    pub caveats: Vec<String>,
    /// Optional `mathscape:sage-receipt/<sha256>` binding this scene to exact SageMath output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sage_receipt_ref: Option<String>,
    #[serde(flatten)]
    pub body: SceneBody,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SceneBody {
    /// T2b: Manim-style step-by-step matrix decomposition & multiplication highlighter.
    MatrixStepper(MatrixStepperBody),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatrixStepperBody {
    pub matrices: Vec<NamedMatrix>,
    pub steps: Vec<MatrixStep>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatrixRole {
    #[default]
    Input,
    Intermediate,
    Output,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedMatrix {
    pub id: String,
    /// KaTeX label displayed above/beside the matrix (e.g. `v^\top`, `W'(\alpha)`).
    pub label: String,
    #[serde(default)]
    pub role: MatrixRole,
    pub rows: Vec<Vec<MatrixCell>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_labels: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col_labels: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatrixCell {
    /// Exact LaTeX string for this matrix entry (e.g. `\frac{1}{3}`, `w_{1,2} - \alpha c_2 v_1`).
    pub latex: String,
    /// Optional finite numeric value (for tooltips or subtle magnitude emphasis).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    /// Optional click-to-inspect derivation note for this entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatrixStep {
    pub id: String,
    pub title: String,
    pub caption: String,
    /// Active cognition prompt: ask the learner to predict before revealing this step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predict: Option<ScenePrediction>,
    /// Ordered subset of `matrices[].id` visible on this step; empty means show all matrices.
    #[serde(default)]
    pub visible_matrices: Vec<String>,
    /// Optional KaTeX operator glyphs rendered between adjacent visible matrices
    /// (e.g. `["\\cdot", "="]` for left-multiplication `E_32 · A^(2) = U`).
    #[serde(default)]
    pub operators: Vec<String>,
    #[serde(default)]
    pub highlights: Vec<MatrixHighlight>,
    /// Optional focal KaTeX formula displayed for this step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula_latex: Option<String>,
    #[serde(default)]
    pub callouts: Vec<StepCallout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_matrix_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenePrediction {
    pub prompt: String,
    #[serde(default)]
    pub choices: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reveal_note: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatrixHighlight {
    pub matrix_id: String,
    pub target: HighlightTarget,
    #[serde(default)]
    pub tone: HighlightTone,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "snake_case")]
pub enum HighlightTarget {
    Row { index: usize },
    Col { index: usize },
    Cell { row: usize, col: usize },
    All,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HighlightTone {
    #[default]
    Primary,
    Secondary,
    Result,
    Warn,
    Mute,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepCallout {
    pub label: String,
    pub latex: String,
    #[serde(default)]
    pub tone: HighlightTone,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SceneDiagnosticSeverity {
    Error,
    Warning,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SceneDiagnostic {
    pub code: String,
    pub severity: SceneDiagnosticSeverity,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// Verified metadata extracted from the linked `SageProbeReceipt` (when bound).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SageReceiptProvenance {
    pub receipt_id: String,
    pub backend_kind: SageBackendKind,
    pub exactness: SageExactness,
    pub version: String,
    pub elapsed_ms: u64,
}

/// Immutable validated scene artifact persisted under `.mathscape/scene/scenes/`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoredMathScene {
    pub schema_version: String,
    pub scene_id: String,
    pub spec: MathSceneSpec,
    #[serde(default)]
    pub diagnostics: Vec<SceneDiagnostic>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sage_receipt_provenance: Option<SageReceiptProvenance>,
    pub created_at: String,
}
