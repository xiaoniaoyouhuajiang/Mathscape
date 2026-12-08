/**
 * Pure snapshot serializer & protocol types for ephemeral "问小π这一步"
 * (Side-Ask, off main dialogue thread).
 *
 * Intentionally zero-DOM and zero-Tauri so it stays 100% unit-testable and safe
 * for any bundle (including non-Tauri targets).
 */
import { t } from "../i18n";
import {
  defaultParamValues,
  evaluateScalar,
  evaluateVec3,
  formatReadoutNumber,
  type VectorSpace3dBody,
} from "./scene-3d-math";
import type {
  MatrixStepperBody,
  NamedMatrix,
  StoredMathScene,
} from "./scene-card";

export interface SideAskTurnPayload {
  question: string;
  answer: string;
}

export interface SideAskRequestPayload {
  sceneId: string;
  sceneTitle: string;
  sceneKind: string;
  focusLabel: string;
  stepContext: string;
  question: string;
  history: SideAskTurnPayload[];
}

export interface SideAskHandlers {
  onToolStep?: (tool: string, status: string) => void;
  onFinished: (result: {
    outcome: "completed" | "cancelled" | "failed";
    answer?: string;
    error?: string;
  }) => void;
}

export interface MathSceneSideAskController {
  start(
    request: SideAskRequestPayload,
    handlers: SideAskHandlers,
  ): Promise<{ askId: string; backend?: string }>;
  cancel(askId: string): Promise<boolean>;
}

export interface SceneSnapshotInput {
  stepIndex: number;
  pickedChoices: ReadonlyMap<string, string>;
  selectedNote: { matrixLabel: string; row: number; col: number; note: string } | null;
  paramValuesByKey: ReadonlyMap<string, Record<string, number>>;
  selected3dNoteByKey: ReadonlyMap<string, { label: string; note: string } | null>;
}

export interface SceneSideAskSnapshot {
  focusLabel: string;
  stepContext: string;
  quickPrompts: string[];
}

function resolveMatrices(
  matrices: readonly NamedMatrix[],
  visibleIds: readonly string[] | undefined,
): NamedMatrix[] {
  if (!visibleIds || visibleIds.length === 0) return [...matrices];
  const byId = new Map(matrices.map((m) => [m.id, m] as const));
  const out: NamedMatrix[] = [];
  const seen = new Set<string>();
  for (const id of visibleIds) {
    if (seen.has(id)) continue;
    const found = byId.get(id);
    if (found) {
      seen.add(id);
      out.push(found);
    }
  }
  return out;
}

function serializeMatrix(m: NamedMatrix): string {
  const rows = m.rows.map((row) => `[${row.map((cell) => cell.latex).join(", ")}]`).join("; ");
  const notes: string[] = [];
  for (let r = 0; r < m.rows.length; r += 1) {
    for (let c = 0; c < m.rows[r].length; c += 1) {
      const note = m.rows[r][c].note?.trim();
      if (note) notes.push(`(${r + 1},${c + 1}): ${note}`);
    }
  }
  const roleTag = m.role ? ` (${m.role})` : "";
  const base = `- ${m.label}${roleTag} [${m.id}]: ${rows}`;
  return notes.length > 0 ? `${base}\n  cell_notes: ${notes.join(" | ")}` : base;
}

function serializeMatrixSection(
  body: MatrixStepperBody,
  input: SceneSnapshotInput,
  keyPrefix: string,
  sectionTitle?: string | null,
): { focusLabel: string; text: string; quickPrompts: string[] } {
  const total = Math.max(1, body.steps.length);
  const idx = Math.max(0, Math.min(total - 1, input.stepIndex));
  const step = body.steps[idx] ?? body.steps[0];
  const stepCounter = t("sandbox.scene.stepCounter", {
    current: String(idx + 1),
    total: String(total),
  });
  const focusLabel = `${stepCounter} · ${step.title}`;

  const lines: string[] = [];
  if (sectionTitle) lines.push(`### ${sectionTitle}`);
  lines.push(`Current step: ${focusLabel} (step_id=${step.id})`);
  if (step.caption.trim()) lines.push(`Step caption: ${step.caption.trim()}`);
  if (step.formula_latex?.trim()) lines.push(`Focal formula: $${step.formula_latex.trim()}$`);
  if (step.operators && step.operators.length > 0) {
    lines.push(`Inter-matrix operators: ${step.operators.join(" , ")}`);
  }
  if (step.callouts && step.callouts.length > 0) {
    lines.push(
      `Callouts: ${step.callouts.map((c) => `${c.label} = ${c.latex}`).join("; ")}`,
    );
  }
  if (step.predict) {
    const picked = input.pickedChoices.get(`${keyPrefix}:${step.id}`);
    lines.push(
      `Prediction prompt: ${step.predict.prompt}${picked ? ` (user picked: ${picked})` : ""}`,
    );
    if (step.predict.reveal_note) lines.push(`Reveal note: ${step.predict.reveal_note}`);
  }

  const visible = resolveMatrices(body.matrices, step.visible_matrices);
  if (visible.length > 0) {
    lines.push("Visible matrices (left to right):");
    for (const m of visible) lines.push(serializeMatrix(m));
  }
  if (step.highlights && step.highlights.length > 0) {
    const hls = step.highlights.map((h) => {
      const target =
        h.target.scope === "cell"
          ? `cell(${h.target.row + 1},${h.target.col + 1})`
          : h.target.scope === "row"
            ? `row(${h.target.index + 1})`
            : h.target.scope === "col"
              ? `col(${h.target.index + 1})`
              : "all";
      return `${h.matrix_id}.${target}[${h.tone ?? "primary"}]${h.label ? `=${h.label}` : ""}`;
    });
    lines.push(`Active highlights: ${hls.join("; ")}`);
  }
  if (input.selectedNote) {
    lines.push(
      `Selected cell note: ${input.selectedNote.matrixLabel} (${input.selectedNote.row}, ${input.selectedNote.col}) — ${input.selectedNote.note}`,
    );
  }

  const quickPrompts: string[] = [t("sandbox.scene.sideAsk.quickWhyStep")];
  if (input.selectedNote) {
    quickPrompts.unshift(
      t("sandbox.scene.sideAsk.quickCell", {
        row: String(input.selectedNote.row),
        col: String(input.selectedNote.col),
      }),
    );
  }
  quickPrompts.push(t("sandbox.scene.sideAsk.quickAssumption"));

  return { focusLabel, text: lines.join("\n"), quickPrompts };
}

function serializeVector3dSection(
  body: VectorSpace3dBody,
  input: SceneSnapshotInput,
  panelKey: string,
  sectionTitle?: string | null,
): { focusLabel: string; text: string; quickPrompts: string[] } {
  const params = input.paramValuesByKey.get(panelKey) ?? defaultParamValues(body.params);
  const paramSummaries: string[] = [];
  for (const p of body.params ?? []) {
    const cur = params[p.id] ?? p.default;
    paramSummaries.push(`${p.label} = ${formatReadoutNumber(cur)}`);
  }
  const focusLabel =
    paramSummaries.length > 0
      ? `${t("sandbox.scene.sideAsk.space3dAnchor")} · ${paramSummaries.join(", ")}`
      : t("sandbox.scene.sideAsk.space3dAnchor");

  const lines: string[] = [];
  if (sectionTitle) lines.push(`### ${sectionTitle}`);
  if (body.params && body.params.length > 0) {
    lines.push(
      `Current 3D parameters: ${body.params
        .map((p) => {
          const cur = params[p.id] ?? p.default;
          return `${p.id} (${p.label}) = ${formatReadoutNumber(cur)} in [${p.min}, ${p.max}]`;
        })
        .join("; ")}`,
    );
  }
  if (body.planes && body.planes.length > 0) {
    lines.push("Hyperplanes / subspaces:");
    for (const pl of body.planes) {
      const pt = pl.point ?? [0, 0, 0];
      lines.push(
        `- ${pl.label} [${pl.id}]: normal=(${pl.normal.join(", ")}), point=(${pt.join(", ")})`,
      );
    }
  }
  if (body.vectors.length > 0) {
    lines.push("Evaluated 3D vectors at current parameters:");
    for (const vec of body.vectors) {
      const tip = evaluateVec3(vec.base, vec.terms, params);
      const origin = evaluateVec3(vec.origin ?? [0, 0, 0], vec.origin_terms, params);
      const fmt = (v: readonly [number, number, number]) =>
        `(${v.map((n) => formatReadoutNumber(n)).join(", ")})`;
      lines.push(
        `- ${vec.label} [${vec.id}]: ${origin.some((c) => c !== 0) ? `from ${fmt(origin)} ` : ""}tip=${fmt(tip)}${vec.note ? ` — ${vec.note}` : ""}`,
      );
    }
  }
  if (body.readouts && body.readouts.length > 0) {
    lines.push(
      `Live scalar readouts: ${body.readouts
        .map((ro) => `${ro.label} = ${formatReadoutNumber(evaluateScalar(ro.base, ro.terms, params))}`)
        .join("; ")}`,
    );
  }
  if (body.predict) {
    const picked = input.pickedChoices.get(`${panelKey}:predict`);
    lines.push(
      `Prediction prompt: ${body.predict.prompt}${picked ? ` (user picked: ${picked})` : ""}`,
    );
  }
  const selected3d = input.selected3dNoteByKey.get(panelKey);
  if (selected3d) {
    lines.push(`Selected vector note: ${selected3d.label} — ${selected3d.note}`);
  }

  const quickPrompts: string[] = [t("sandbox.scene.sideAsk.quick3dGeometry")];
  if (selected3d) {
    quickPrompts.unshift(
      t("sandbox.scene.sideAsk.quick3dVector", { label: selected3d.label }),
    );
  }
  if (body.readouts && body.readouts.length > 0) {
    quickPrompts.push(t("sandbox.scene.sideAsk.quick3dReadout"));
  }

  return { focusLabel, text: lines.join("\n"), quickPrompts };
}

/**
 * Builds an anchored snapshot of the user's current Math Scene state
 * (`matrix_stepper`, `vector_space_3d`, or two-pane `composite`).
 */
export function buildSceneStepSnapshot(
  scene: StoredMathScene,
  input: SceneSnapshotInput,
): SceneSideAskSnapshot {
  const spec = scene.spec;
  const headerLines: string[] = [];
  if (spec.subtitle) headerLines.push(`Subtitle: ${spec.subtitle}`);
  headerLines.push(`Epistemic status: ${spec.epistemic_status} (not a formal proof)`);
  if (spec.assumptions_shown && spec.assumptions_shown.length > 0) {
    headerLines.push(`Assumptions: ${spec.assumptions_shown.join("; ")}`);
  }
  if (spec.caveats.length > 0) {
    headerLines.push(`Caveats: ${spec.caveats.join("; ")}`);
  }
  if (scene.sage_receipt_provenance) {
    const p = scene.sage_receipt_provenance;
    headerLines.push(
      `Sage receipt: ${p.receipt_id} (${p.backend_kind}, ${p.exactness}, ${p.version})`,
    );
  }

  if (spec.kind === "matrix_stepper") {
    const sec = serializeMatrixSection(spec, input, "root");
    return {
      focusLabel: sec.focusLabel,
      stepContext: [...headerLines, "", sec.text].join("\n"),
      quickPrompts: sec.quickPrompts.slice(0, 3),
    };
  }

  if (spec.kind === "vector_space_3d") {
    const sec = serializeVector3dSection(spec, input, "root");
    return {
      focusLabel: sec.focusLabel,
      stepContext: [...headerLines, "", sec.text].join("\n"),
      quickPrompts: sec.quickPrompts.slice(0, 3),
    };
  }

  // Two-pane `composite`: capture BOTH panes so side-ask sees matrix step + 3D state together.
  const focusParts: string[] = [];
  const bodyBlocks: string[] = [];
  const prompts: string[] = [t("sandbox.scene.sideAsk.quickCompositeLink")];
  for (const panel of spec.panels) {
    const key = `panel:${panel.id}`;
    if (panel.kind === "matrix_stepper" && panel.matrices && panel.steps) {
      const sec = serializeMatrixSection(
        { kind: "matrix_stepper", matrices: panel.matrices, steps: panel.steps },
        input,
        key,
        panel.title,
      );
      focusParts.push(sec.focusLabel);
      bodyBlocks.push(sec.text);
      for (const q of sec.quickPrompts) {
        if (!prompts.includes(q)) prompts.push(q);
      }
    } else if (panel.kind === "vector_space_3d" && panel.vectors) {
      const sec = serializeVector3dSection(
        {
          kind: "vector_space_3d",
          params: panel.params,
          planes: panel.planes,
          vectors: panel.vectors,
          points: panel.points,
          readouts: panel.readouts,
          predict: panel.predict,
          camera: panel.camera,
          axis_labels: panel.axis_labels,
        },
        input,
        key,
        panel.title,
      );
      focusParts.push(sec.focusLabel);
      bodyBlocks.push(sec.text);
      for (const q of sec.quickPrompts) {
        if (!prompts.includes(q)) prompts.push(q);
      }
    }
  }
  return {
    focusLabel: focusParts.join(" + ") || spec.title,
    stepContext: [...headerLines, "", ...bodyBlocks].join("\n\n"),
    quickPrompts: prompts.slice(0, 3),
  };
}
