//! Deterministic schema, epistemic, referential-closure, Sage-receipt, and
//! layout validation for `MathSceneIr v0`.

use std::collections::{HashMap, HashSet};

use mathscape_tool_sage::{SAGE_RECEIPT_ID_PREFIX, SageProbeStatus, SageReceiptStore};
use serde_json::Value;

use crate::{
    HighlightTarget, MATH_SCENE_IR_VERSION, MathSceneSpec, MatrixStepperBody,
    SageReceiptProvenance, SceneBody, SceneDiagnostic, SceneDiagnosticSeverity,
};

pub const MAX_SCENE_JSON_BYTES: usize = 128 * 1024;
pub const MAX_TITLE_CHARS: usize = 160;
pub const MAX_SUBTITLE_CHARS: usize = 280;
pub const MAX_ILLUSTRATES: usize = 16;
pub const MAX_ASSUMPTIONS: usize = 12;
pub const MAX_CAVEATS: usize = 8;
pub const MAX_MATRICES: usize = 8;
pub const MAX_MATRIX_DIM: usize = 8;
pub const MAX_STEPS: usize = 24;
pub const MAX_HIGHLIGHTS_PER_STEP: usize = 16;
pub const MAX_CALLOUTS_PER_STEP: usize = 6;
pub const MAX_PREDICT_CHOICES: usize = 6;
pub const MAX_CELL_LATEX_CHARS: usize = 256;
pub const WIDE_CELL_WARN_CHARS: usize = 96;
pub const DENSE_HIGHLIGHTS_WARN: usize = 6;

#[derive(Clone, Debug, PartialEq)]
pub struct SceneValidationOutcome {
    pub spec: Option<MathSceneSpec>,
    pub diagnostics: Vec<SceneDiagnostic>,
    pub sage_receipt_provenance: Option<SageReceiptProvenance>,
}

impl SceneValidationOutcome {
    pub fn has_errors(&self) -> bool {
        self.spec.is_none()
            || self
                .diagnostics
                .iter()
                .any(|d| d.severity == SceneDiagnosticSeverity::Error)
    }
}

/// Parses raw JSON into [`MathSceneSpec`] and runs full epistemic, referential,
/// Sage receipt, and layout validation.
pub fn parse_and_validate_scene(
    raw: Value,
    receipt_store: Option<&SageReceiptStore>,
) -> SceneValidationOutcome {
    let serialized_len = serde_json::to_vec(&raw).map(|v| v.len()).unwrap_or(0);
    if serialized_len > MAX_SCENE_JSON_BYTES {
        return SceneValidationOutcome {
            spec: None,
            diagnostics: vec![err(
                "scene_too_large",
                format!(
                    "scene payload exceeds the {MAX_SCENE_JSON_BYTES}-byte cap ({serialized_len} bytes)"
                ),
                None,
            )],
            sage_receipt_provenance: None,
        };
    }

    // Intercept forbidden epistemic proof claims early with a dedicated diagnostic.
    if let Some(status_str) = raw.get("epistemic_status").and_then(Value::as_str) {
        let lower = status_str.trim().to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "proof" | "verified" | "kernel_verified" | "theorem_proved" | "formal_proof"
        ) {
            return SceneValidationOutcome {
                spec: None,
                diagnostics: vec![err(
                    "epistemic_proof_claim_rejected",
                    format!(
                        "epistemic_status `{status_str}` is forbidden: Math Scenes can never claim formal proof; use `illustration`, `numeric_check`, or `sourced_figure`"
                    ),
                    Some("epistemic_status"),
                )],
                sage_receipt_provenance: None,
            };
        }
    }

    // Reject unknown top-level keys cleanly (since MathSceneSpec uses `#[serde(flatten)]`).
    if let Some(map) = raw.as_object() {
        const ALLOWED_TOP_KEYS: &[&str] = &[
            "ir_version",
            "title",
            "subtitle",
            "illustrates",
            "epistemic_status",
            "assumptions_shown",
            "caveats",
            "sage_receipt_ref",
            "kind",
            "matrices",
            "steps",
        ];
        for key in map.keys() {
            if !ALLOWED_TOP_KEYS.contains(&key.as_str()) {
                return SceneValidationOutcome {
                    spec: None,
                    diagnostics: vec![err(
                        "unknown_field",
                        format!("unknown top-level scene field `{key}`"),
                        Some(key),
                    )],
                    sage_receipt_provenance: None,
                };
            }
        }
    }

    let spec: MathSceneSpec = match serde_json::from_value(raw) {
        Ok(spec) => spec,
        Err(parse_err) => {
            return SceneValidationOutcome {
                spec: None,
                diagnostics: vec![err(
                    "schema_invalid",
                    format!("scene JSON does not match MathSceneIr v0: {parse_err}"),
                    None,
                )],
                sage_receipt_provenance: None,
            };
        }
    };

    validate_scene(&spec, receipt_store)
}

/// Validates a parsed [`MathSceneSpec`].
pub fn validate_scene(
    spec: &MathSceneSpec,
    receipt_store: Option<&SageReceiptStore>,
) -> SceneValidationOutcome {
    let mut diagnostics = Vec::new();

    if spec.ir_version != MATH_SCENE_IR_VERSION {
        diagnostics.push(err(
            "unsupported_ir_version",
            format!(
                "ir_version must be `{MATH_SCENE_IR_VERSION}` (got `{}`)",
                spec.ir_version
            ),
            Some("ir_version"),
        ));
    }

    let title = spec.title.trim();
    if title.is_empty() {
        diagnostics.push(err("empty_title", "title must not be blank", Some("title")));
    } else if title.chars().count() > MAX_TITLE_CHARS {
        diagnostics.push(err(
            "title_too_long",
            format!("title exceeds {MAX_TITLE_CHARS} characters"),
            Some("title"),
        ));
    }
    check_safe_text(title, "title", &mut diagnostics);

    if let Some(sub) = &spec.subtitle {
        if sub.chars().count() > MAX_SUBTITLE_CHARS {
            diagnostics.push(err(
                "subtitle_too_long",
                format!("subtitle exceeds {MAX_SUBTITLE_CHARS} characters"),
                Some("subtitle"),
            ));
        }
        check_safe_text(sub, "subtitle", &mut diagnostics);
    }

    if spec.illustrates.len() > MAX_ILLUSTRATES {
        diagnostics.push(err(
            "too_many_illustrates",
            format!("illustrates exceeds maximum of {MAX_ILLUSTRATES} entries"),
            Some("illustrates"),
        ));
    }

    if spec.assumptions_shown.len() > MAX_ASSUMPTIONS {
        diagnostics.push(err(
            "too_many_assumptions",
            format!("assumptions_shown exceeds maximum of {MAX_ASSUMPTIONS} entries"),
            Some("assumptions_shown"),
        ));
    }
    for (idx, item) in spec.assumptions_shown.iter().enumerate() {
        if item.trim().is_empty() {
            diagnostics.push(err(
                "blank_assumption",
                "assumption entry must not be blank",
                Some(&format!("assumptions_shown[{idx}]")),
            ));
        }
        check_safe_text(item, &format!("assumptions_shown[{idx}]"), &mut diagnostics);
    }

    // Epistemic hard requirement: caveats must be non-empty.
    if spec.caveats.is_empty() || spec.caveats.iter().all(|c| c.trim().is_empty()) {
        diagnostics.push(err(
            "missing_caveats",
            "caveats must contain at least one explicit epistemic caveat (e.g. finite-dimensional illustration / not a formal proof)",
            Some("caveats"),
        ));
    } else if spec.caveats.len() > MAX_CAVEATS {
        diagnostics.push(err(
            "too_many_caveats",
            format!("caveats exceeds maximum of {MAX_CAVEATS} entries"),
            Some("caveats"),
        ));
    }
    for (idx, caveat) in spec.caveats.iter().enumerate() {
        if caveat.trim().is_empty() {
            diagnostics.push(err(
                "blank_caveat",
                "caveat entry must not be blank",
                Some(&format!("caveats[{idx}]")),
            ));
        }
        check_safe_text(caveat, &format!("caveats[{idx}]"), &mut diagnostics);
    }

    // Optional SageProbeReceipt binding verification.
    let mut sage_receipt_provenance = None;
    if let Some(ref_id) = spec.sage_receipt_ref.as_deref() {
        let trimmed = ref_id.trim();
        let valid_format = trimmed
            .strip_prefix(SAGE_RECEIPT_ID_PREFIX)
            .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()));
        if !valid_format {
            diagnostics.push(err(
                "invalid_sage_receipt_ref",
                format!(
                    "sage_receipt_ref `{ref_id}` must have format `{SAGE_RECEIPT_ID_PREFIX}<64-hex>`"
                ),
                Some("sage_receipt_ref"),
            ));
        } else if let Some(store) = receipt_store {
            match store.load(trimmed) {
                Ok(receipt) => {
                    if receipt.status != SageProbeStatus::Ok {
                        diagnostics.push(err(
                            "sage_receipt_not_ok",
                            format!(
                                "referenced Sage receipt `{trimmed}` has status `{:?}`; only `ok` receipts may back a Math Scene",
                                receipt.status
                            ),
                            Some("sage_receipt_ref"),
                        ));
                    } else {
                        sage_receipt_provenance = Some(SageReceiptProvenance {
                            receipt_id: receipt.receipt_id,
                            backend_kind: receipt.profile.backend_kind,
                            exactness: receipt.exactness,
                            version: receipt.profile.version,
                            elapsed_ms: receipt.elapsed_ms,
                        });
                    }
                }
                Err(_) => {
                    diagnostics.push(err(
                        "sage_receipt_not_found",
                        format!(
                            "referenced Sage receipt `{trimmed}` was not found in this workspace; run `sage.probe` first or omit `sage_receipt_ref`"
                        ),
                        Some("sage_receipt_ref"),
                    ));
                }
            }
        }
    }

    match &spec.body {
        SceneBody::MatrixStepper(body) => validate_matrix_stepper(body, &mut diagnostics),
    }

    let has_errors = diagnostics
        .iter()
        .any(|d| d.severity == SceneDiagnosticSeverity::Error);

    SceneValidationOutcome {
        spec: (!has_errors).then(|| spec.clone()),
        diagnostics,
        sage_receipt_provenance,
    }
}

fn validate_matrix_stepper(body: &MatrixStepperBody, diagnostics: &mut Vec<SceneDiagnostic>) {
    if body.matrices.is_empty() {
        diagnostics.push(err(
            "empty_matrices",
            "matrix_stepper requires at least one matrix",
            Some("matrices"),
        ));
    } else if body.matrices.len() > MAX_MATRICES {
        diagnostics.push(err(
            "too_many_matrices",
            format!("matrix_stepper supports at most {MAX_MATRICES} matrices"),
            Some("matrices"),
        ));
    }

    // Track matrix dimensions by id for referential closure on steps.
    let mut dims: HashMap<&str, (usize, usize)> = HashMap::new();
    for (m_idx, matrix) in body.matrices.iter().enumerate() {
        let base = format!("matrices[{m_idx}]");
        let id = matrix.id.trim();
        if id.is_empty()
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        {
            diagnostics.push(err(
                "invalid_matrix_id",
                format!(
                    "matrix id `{}` must be non-empty ASCII alphanumeric/`_`/`-`/`.`",
                    matrix.id
                ),
                Some(&format!("{base}.id")),
            ));
        } else if dims.contains_key(id) {
            diagnostics.push(err(
                "duplicate_matrix_id",
                format!("duplicate matrix id `{id}`"),
                Some(&format!("{base}.id")),
            ));
        }

        if matrix.label.trim().is_empty() {
            diagnostics.push(err(
                "empty_matrix_label",
                "matrix label must not be blank",
                Some(&format!("{base}.label")),
            ));
        }
        check_safe_text(&matrix.label, &format!("{base}.label"), diagnostics);

        let n_rows = matrix.rows.len();
        if n_rows == 0 || n_rows > MAX_MATRIX_DIM {
            diagnostics.push(err(
                "invalid_matrix_dimensions",
                format!("matrix `{id}` row count must be 1..={MAX_MATRIX_DIM} (got {n_rows})"),
                Some(&format!("{base}.rows")),
            ));
            continue;
        }
        let n_cols = matrix.rows[0].len();
        if n_cols == 0 || n_cols > MAX_MATRIX_DIM {
            diagnostics.push(err(
                "invalid_matrix_dimensions",
                format!("matrix `{id}` col count must be 1..={MAX_MATRIX_DIM} (got {n_cols})"),
                Some(&format!("{base}.rows[0]")),
            ));
            continue;
        }

        let mut ragged = false;
        for (r_idx, row) in matrix.rows.iter().enumerate() {
            if row.len() != n_cols {
                ragged = true;
                diagnostics.push(err(
                    "ragged_matrix",
                    format!(
                        "matrix `{id}` row {r_idx} has {} cells, expected {n_cols}",
                        row.len()
                    ),
                    Some(&format!("{base}.rows[{r_idx}]")),
                ));
                continue;
            }
            for (c_idx, cell) in row.iter().enumerate() {
                let cpath = format!("{base}.rows[{r_idx}][{c_idx}]");
                let tex = cell.latex.trim();
                if tex.is_empty() {
                    diagnostics.push(err(
                        "empty_cell_latex",
                        "matrix cell latex must not be blank",
                        Some(&cpath),
                    ));
                } else if tex.chars().count() > MAX_CELL_LATEX_CHARS {
                    diagnostics.push(err(
                        "cell_latex_too_long",
                        format!("matrix cell latex exceeds {MAX_CELL_LATEX_CHARS} characters"),
                        Some(&cpath),
                    ));
                } else if tex.chars().count() > WIDE_CELL_WARN_CHARS {
                    diagnostics.push(warn(
                        "wide_matrix_cell",
                        format!(
                            "cell ({r_idx}, {c_idx}) in `{id}` is long ({} chars) and may crowd the matrix layout; consider naming an intermediate symbol",
                            tex.chars().count()
                        ),
                        Some(&cpath),
                    ));
                }
                check_safe_text(tex, &cpath, diagnostics);

                if let Some(val) = cell.value
                    && !val.is_finite()
                {
                    diagnostics.push(err(
                        "non_finite_cell_value",
                        "matrix cell numeric value must be finite (no NaN or Infinity)",
                        Some(&format!("{cpath}.value")),
                    ));
                }
                if let Some(note) = &cell.note {
                    check_safe_text(note, &format!("{cpath}.note"), diagnostics);
                }
            }
        }

        if let Some(rlabels) = &matrix.row_labels {
            if rlabels.len() != n_rows {
                diagnostics.push(err(
                    "row_labels_length_mismatch",
                    format!(
                        "matrix `{id}` row_labels length ({}) does not match row count ({n_rows})",
                        rlabels.len()
                    ),
                    Some(&format!("{base}.row_labels")),
                ));
            }
            for (i, label) in rlabels.iter().enumerate() {
                check_safe_text(label, &format!("{base}.row_labels[{i}]"), diagnostics);
            }
        }

        if let Some(clabels) = &matrix.col_labels {
            if clabels.len() != n_cols {
                diagnostics.push(err(
                    "col_labels_length_mismatch",
                    format!(
                        "matrix `{id}` col_labels length ({}) does not match col count ({n_cols})",
                        clabels.len()
                    ),
                    Some(&format!("{base}.col_labels")),
                ));
            }
            for (i, label) in clabels.iter().enumerate() {
                check_safe_text(label, &format!("{base}.col_labels[{i}]"), diagnostics);
            }
        }

        if !ragged && !id.is_empty() {
            dims.insert(id, (n_rows, n_cols));
        }
    }

    if body.steps.is_empty() {
        diagnostics.push(err(
            "empty_steps",
            "matrix_stepper requires at least one step",
            Some("steps"),
        ));
        return;
    }
    if body.steps.len() > MAX_STEPS {
        diagnostics.push(err(
            "too_many_steps",
            format!("matrix_stepper supports at most {MAX_STEPS} steps"),
            Some("steps"),
        ));
    }

    let mut seen_steps: HashSet<&str> = HashSet::new();
    for (s_idx, step) in body.steps.iter().enumerate() {
        let base = format!("steps[{s_idx}]");
        let sid = step.id.trim();
        if sid.is_empty() {
            diagnostics.push(err(
                "empty_step_id",
                "step id must not be blank",
                Some(&format!("{base}.id")),
            ));
        } else if !seen_steps.insert(sid) {
            diagnostics.push(err(
                "duplicate_step_id",
                format!("duplicate step id `{sid}`"),
                Some(&format!("{base}.id")),
            ));
        }

        if step.title.trim().is_empty() {
            diagnostics.push(err(
                "empty_step_title",
                "step title must not be blank",
                Some(&format!("{base}.title")),
            ));
        }
        check_safe_text(&step.title, &format!("{base}.title"), diagnostics);
        check_safe_text(&step.caption, &format!("{base}.caption"), diagnostics);

        if let Some(formula) = &step.formula_latex {
            check_safe_text(formula, &format!("{base}.formula_latex"), diagnostics);
        }

        if let Some(predict) = &step.predict {
            if predict.prompt.trim().is_empty() {
                diagnostics.push(err(
                    "empty_predict_prompt",
                    "predict.prompt must not be blank when predict is provided",
                    Some(&format!("{base}.predict.prompt")),
                ));
            }
            check_safe_text(
                &predict.prompt,
                &format!("{base}.predict.prompt"),
                diagnostics,
            );
            if predict.choices.len() > MAX_PREDICT_CHOICES {
                diagnostics.push(err(
                    "too_many_predict_choices",
                    format!("predict.choices exceeds maximum of {MAX_PREDICT_CHOICES}"),
                    Some(&format!("{base}.predict.choices")),
                ));
            } else if predict.choices.len() == 1 {
                diagnostics.push(warn(
                    "predict_single_choice",
                    "predict.choices has only 1 choice; provide 2–4 choices or omit choices for open reflection",
                    Some(&format!("{base}.predict.choices")),
                ));
            }
            for (c_idx, choice) in predict.choices.iter().enumerate() {
                check_safe_text(
                    choice,
                    &format!("{base}.predict.choices[{c_idx}]"),
                    diagnostics,
                );
            }
            if let Some(reveal) = &predict.reveal_note {
                check_safe_text(reveal, &format!("{base}.predict.reveal_note"), diagnostics);
            }
        }

        let visible_set: Option<HashSet<&str>> = if step.visible_matrices.is_empty() {
            None
        } else {
            let mut set = HashSet::new();
            for (v_idx, mid) in step.visible_matrices.iter().enumerate() {
                if !dims.contains_key(mid.as_str()) {
                    diagnostics.push(err(
                        "unknown_matrix_ref",
                        format!("visible_matrices references unknown matrix `{mid}`"),
                        Some(&format!("{base}.visible_matrices[{v_idx}]")),
                    ));
                } else {
                    set.insert(mid.as_str());
                }
            }
            Some(set)
        };

        if step.operators.len() > MAX_MATRICES {
            diagnostics.push(err(
                "too_many_operators",
                format!("step `{sid}` has too many operators (max {MAX_MATRICES})"),
                Some(&format!("{base}.operators")),
            ));
        } else {
            let visible_count = if step.visible_matrices.is_empty() {
                body.matrices.len()
            } else {
                step.visible_matrices.len()
            };
            if step.operators.len() > visible_count.saturating_sub(1) {
                diagnostics.push(warn(
                    "operator_count_mismatch",
                    format!(
                        "step `{sid}` provides {} operator(s) for {visible_count} visible matrices (expected at most {}); trailing operators will be ignored",
                        step.operators.len(),
                        visible_count.saturating_sub(1)
                    ),
                    Some(&format!("{base}.operators")),
                ));
            }
        }
        for (o_idx, op) in step.operators.iter().enumerate() {
            let op_trimmed = op.trim();
            let op_path = format!("{base}.operators[{o_idx}]");
            if op_trimmed.is_empty() {
                diagnostics.push(err(
                    "empty_operator",
                    "operator glyph must not be blank",
                    Some(&op_path),
                ));
            } else if op_trimmed.chars().count() > 32 {
                diagnostics.push(err(
                    "operator_too_long",
                    "operator glyph exceeds 32 characters",
                    Some(&op_path),
                ));
            }
            check_safe_text(op_trimmed, &op_path, diagnostics);
        }

        if let Some(focus) = &step.focus_matrix_id {
            if !dims.contains_key(focus.as_str()) {
                diagnostics.push(err(
                    "unknown_matrix_ref",
                    format!("focus_matrix_id references unknown matrix `{focus}`"),
                    Some(&format!("{base}.focus_matrix_id")),
                ));
            } else if let Some(vis) = &visible_set
                && !vis.contains(focus.as_str())
            {
                diagnostics.push(warn(
                    "focus_matrix_hidden",
                    format!("focus_matrix_id `{focus}` is not listed in visible_matrices for step `{sid}`"),
                    Some(&format!("{base}.focus_matrix_id")),
                ));
            }
        }

        if step.highlights.len() > MAX_HIGHLIGHTS_PER_STEP {
            diagnostics.push(err(
                "too_many_highlights",
                format!("step `{sid}` exceeds maximum of {MAX_HIGHLIGHTS_PER_STEP} highlights"),
                Some(&format!("{base}.highlights")),
            ));
        } else if step.highlights.len() > DENSE_HIGHLIGHTS_WARN {
            diagnostics.push(warn(
                "dense_highlights",
                format!(
                    "step `{sid}` has {} highlights; consider splitting into smaller steps for visual clarity",
                    step.highlights.len()
                ),
                Some(&format!("{base}.highlights")),
            ));
        }

        for (h_idx, hl) in step.highlights.iter().enumerate() {
            let hpath = format!("{base}.highlights[{h_idx}]");
            let Some(&(n_rows, n_cols)) = dims.get(hl.matrix_id.as_str()) else {
                diagnostics.push(err(
                    "unknown_matrix_ref",
                    format!("highlight references unknown matrix `{}`", hl.matrix_id),
                    Some(&format!("{hpath}.matrix_id")),
                ));
                continue;
            };
            if let Some(vis) = &visible_set
                && !vis.contains(hl.matrix_id.as_str())
            {
                diagnostics.push(warn(
                    "highlight_on_hidden_matrix",
                    format!(
                        "highlight targets matrix `{}` which is hidden on step `{sid}`",
                        hl.matrix_id
                    ),
                    Some(&hpath),
                ));
            }
            match hl.target {
                HighlightTarget::Row { index } if index >= n_rows => {
                    diagnostics.push(err(
                        "highlight_out_of_bounds",
                        format!(
                            "row index {index} out of bounds for matrix `{}` ({n_rows} rows)",
                            hl.matrix_id
                        ),
                        Some(&hpath),
                    ));
                }
                HighlightTarget::Col { index } if index >= n_cols => {
                    diagnostics.push(err(
                        "highlight_out_of_bounds",
                        format!(
                            "col index {index} out of bounds for matrix `{}` ({n_cols} cols)",
                            hl.matrix_id
                        ),
                        Some(&hpath),
                    ));
                }
                HighlightTarget::Cell { row, col } if row >= n_rows || col >= n_cols => {
                    diagnostics.push(err(
                        "highlight_out_of_bounds",
                        format!(
                            "cell ({row}, {col}) out of bounds for matrix `{}` ({n_rows}x{n_cols})",
                            hl.matrix_id
                        ),
                        Some(&hpath),
                    ));
                }
                _ => {}
            }
            if let Some(label) = &hl.label {
                check_safe_text(label, &format!("{hpath}.label"), diagnostics);
            }
        }

        if step.callouts.len() > MAX_CALLOUTS_PER_STEP {
            diagnostics.push(err(
                "too_many_callouts",
                format!("step `{sid}` exceeds maximum of {MAX_CALLOUTS_PER_STEP} callouts"),
                Some(&format!("{base}.callouts")),
            ));
        }
        for (c_idx, callout) in step.callouts.iter().enumerate() {
            check_safe_text(
                &callout.label,
                &format!("{base}.callouts[{c_idx}].label"),
                diagnostics,
            );
            check_safe_text(
                &callout.latex,
                &format!("{base}.callouts[{c_idx}].latex"),
                diagnostics,
            );
        }
    }
}

fn check_safe_text(text: &str, path: &str, diagnostics: &mut Vec<SceneDiagnostic>) {
    let lower = text.to_ascii_lowercase();
    if lower.contains("<script") || lower.contains("javascript:") || lower.contains("<iframe") {
        diagnostics.push(err(
            "unsafe_markup",
            "HTML script/iframe tags and javascript: URIs are forbidden in Math Scene IR",
            Some(path),
        ));
    }
}

fn err(code: &str, message: impl Into<String>, path: Option<&str>) -> SceneDiagnostic {
    SceneDiagnostic {
        code: code.to_owned(),
        severity: SceneDiagnosticSeverity::Error,
        message: message.into(),
        path: path.map(str::to_owned),
    }
}

fn warn(code: &str, message: impl Into<String>, path: Option<&str>) -> SceneDiagnostic {
    SceneDiagnostic {
        code: code.to_owned(),
        severity: SceneDiagnosticSeverity::Warning,
        message: message.into(),
        path: path.map(str::to_owned),
    }
}
