/**
 * Declarative Math Scene player (`matrix_stepper`, `vector_space_3d`, and
 * two-pane `composite`, Proposal 1 Slices 2a + 2b) for Xiao-Pi's dialogue
 * stream and the PC-side Xiao-Pi Math Lab overlay.
 *
 * Security & epistemic guarantees:
 * - Zero `eval` or arbitrary JS/HTML injection: every text field goes through
 *   `textContent`; KaTeX uses `{ throwOnError: false, trust: false }`.
 * - Permanently displays the scene's `epistemic_status` ("not a formal proof")
 *   and mandatory `caveats`, plus verified `SageProbeReceipt` provenance when bound.
 * - Strictly lazy-loads `./scene-vector3d` (Three.js) via dynamic `import()` so
 *   Three.js never inflates Desktop startup or leaks into `dist-inkpad`.
 */
import katex from "katex";
import { t, type MessageKey } from "../i18n";
import { renderBubbleHtml, renderInlineHtml } from "./bubble";
import type { SageBackendKind, SageExactness } from "./sage-card";
import {
  defaultParamValues,
  evaluateScalar,
  formatReadoutNumber,
  type VectorSpace3dBody,
} from "./scene-3d-math";
import {
  buildSceneStepSnapshot,
  type MathSceneSideAskController,
  type SideAskHandlers,
  type SideAskRequestPayload,
  type SideAskTurnPayload,
} from "./scene-context";
import type { Vector3dViewportHandle } from "./scene-vector3d";

export {
  buildSceneStepSnapshot,
  type MathSceneSideAskController,
  type SideAskHandlers,
  type SideAskRequestPayload,
  type SideAskTurnPayload,
};

export const MATH_SCENE_ARTIFACT_SCHEMA = "math_scene_artifact v0";
export const MATH_SCENE_IR_VERSION = "math_scene_ir v0";

export type SceneEpistemicStatus = "illustration" | "numeric_check" | "sourced_figure";
export type MatrixRole = "input" | "intermediate" | "output";
export type HighlightTone = "primary" | "secondary" | "result" | "warn" | "mute";
export type CompositeLayout = "split_horizontal" | "stacked";

export type HighlightTarget =
  | { scope: "row"; index: number }
  | { scope: "col"; index: number }
  | { scope: "cell"; row: number; col: number }
  | { scope: "all" };

export interface MatrixCell {
  latex: string;
  value?: number | null;
  note?: string | null;
}

export interface NamedMatrix {
  id: string;
  label: string;
  role?: MatrixRole;
  rows: MatrixCell[][];
  row_labels?: string[] | null;
  col_labels?: string[] | null;
}

export interface ScenePrediction {
  prompt: string;
  choices?: string[];
  reveal_note?: string | null;
}

export interface MatrixHighlight {
  matrix_id: string;
  target: HighlightTarget;
  tone?: HighlightTone;
  label?: string | null;
}

export interface StepCallout {
  label: string;
  latex: string;
  tone?: HighlightTone;
}

export interface MatrixStep {
  id: string;
  title: string;
  caption: string;
  predict?: ScenePrediction | null;
  visible_matrices?: string[];
  operators?: string[];
  highlights?: MatrixHighlight[];
  formula_latex?: string | null;
  callouts?: StepCallout[];
  focus_matrix_id?: string | null;
}

export interface MatrixStepperBody {
  kind: "matrix_stepper";
  matrices: NamedMatrix[];
  steps: MatrixStep[];
}

export type LeafSceneBody = MatrixStepperBody | VectorSpace3dBody;

export interface CompositePanel {
  id: string;
  title?: string | null;
  kind: "matrix_stepper" | "vector_space_3d";
  // MatrixStepperBody fields
  matrices?: NamedMatrix[];
  steps?: MatrixStep[];
  // VectorSpace3dBody fields
  params?: VectorSpace3dBody["params"];
  planes?: VectorSpace3dBody["planes"];
  vectors?: VectorSpace3dBody["vectors"];
  points?: VectorSpace3dBody["points"];
  readouts?: VectorSpace3dBody["readouts"];
  predict?: VectorSpace3dBody["predict"];
  camera?: VectorSpace3dBody["camera"];
  axis_labels?: VectorSpace3dBody["axis_labels"];
}

export interface CompositeSceneBody {
  kind: "composite";
  layout?: CompositeLayout;
  panels: CompositePanel[];
}

interface MathSceneHeader {
  ir_version: string;
  title: string;
  subtitle?: string | null;
  illustrates?: string[];
  epistemic_status: SceneEpistemicStatus;
  assumptions_shown?: string[];
  caveats: string[];
  sage_receipt_ref?: string | null;
}

export type MathSceneSpec =
  | (MathSceneHeader & MatrixStepperBody)
  | (MathSceneHeader & VectorSpace3dBody)
  | (MathSceneHeader & CompositeSceneBody);

export interface SageReceiptProvenance {
  receipt_id: string;
  backend_kind: SageBackendKind;
  exactness: SageExactness;
  version: string;
  elapsed_ms: number;
}

export interface SceneDiagnostic {
  code: string;
  severity: "error" | "warning";
  message: string;
  path?: string | null;
}

export interface StoredMathScene {
  schema_version: typeof MATH_SCENE_ARTIFACT_SCHEMA;
  scene_id: string;
  spec: MathSceneSpec;
  diagnostics?: SceneDiagnostic[];
  sage_receipt_provenance?: SageReceiptProvenance | null;
  created_at: string;
}

interface SideAskExchange {
  id: string;
  focusLabel: string;
  question: string;
  status: "pending" | "completed" | "cancelled" | "failed";
  toolStatus?: string;
  answer?: string;
  error?: string;
  askId?: string;
}

interface SideAskListener {
  host: HTMLElement;
  wasConnected: boolean;
  refresh: (focusComposer?: boolean) => void;
  refreshAnchor: () => void;
}

interface SceneViewState {
  stepIndex: number;
  revealedSteps: Set<string>;
  pickedChoices: Map<string, string>;
  selectedNote: { matrixLabel: string; row: number; col: number; note: string } | null;
  paramValuesByKey: Map<string, Record<string, number>>;
  selected3dNoteByKey: Map<string, { label: string; note: string } | null>;
  sideAskOpen: boolean;
  sideAskDraft: string;
  sideAskExchanges: SideAskExchange[];
  sideAskListeners: Set<SideAskListener>;
}

const persistedViewStates = new Map<string, SceneViewState>();
let nextExchangeSeq = 1;

function getViewState(sceneId: string, initialStep?: number): SceneViewState {
  let state = persistedViewStates.get(sceneId);
  if (!state) {
    state = {
      stepIndex: initialStep ?? 0,
      revealedSteps: new Set(),
      pickedChoices: new Map(),
      selectedNote: null,
      paramValuesByKey: new Map(),
      selected3dNoteByKey: new Map(),
      sideAskOpen: false,
      sideAskDraft: "",
      sideAskExchanges: [],
      sideAskListeners: new Set(),
    };
    persistedViewStates.set(sceneId, state);
  } else if (typeof initialStep === "number") {
    state.stepIndex = initialStep;
  }
  return state;
}

function notifySideAskListeners(
  state: SceneViewState,
  mode: "full" | "anchor" = "full",
  focusComposer = false,
): void {
  for (const listener of [...state.sideAskListeners]) {
    if (listener.host.isConnected) {
      listener.wasConnected = true;
    } else if (listener.wasConnected) {
      state.sideAskListeners.delete(listener);
      continue;
    }
    if (mode === "anchor") listener.refreshAnchor();
    else listener.refresh(focusComposer);
  }
}

export function resetSceneViewStates(): void {
  persistedViewStates.clear();
}

export function isSceneProposeTool(tool: string): boolean {
  return (
    tool === "scene.propose" ||
    tool === "mathscape_scene_propose" ||
    tool.endsWith(".scene.propose") ||
    tool.endsWith("/scene.propose") ||
    tool.endsWith("__scene_propose") ||
    tool.endsWith("__scene.propose")
  );
}

export function isSceneGetTool(tool: string): boolean {
  return (
    tool === "scene.get" ||
    tool === "mathscape_scene_get" ||
    tool.endsWith(".scene.get") ||
    tool.endsWith("/scene.get") ||
    tool.endsWith("__scene_get") ||
    tool.endsWith("__scene.get")
  );
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function tryJson(text: string): unknown {
  const trimmed = text.trim();
  if (!trimmed.startsWith("{")) return null;
  try {
    return JSON.parse(trimmed);
  } catch {
    return null;
  }
}

export function extractSceneTitleFromInput(
  payload: Record<string, unknown>,
  argsSummary: string,
): string {
  const raw = asRecord(payload.raw);
  const rawArgs = raw?.arguments;
  const argObj =
    typeof rawArgs === "string" ? asRecord(tryJson(rawArgs)) : asRecord(rawArgs);
  const sceneObj = asRecord(argObj?.scene);
  if (sceneObj && typeof sceneObj.title === "string" && sceneObj.title.trim()) {
    return sceneObj.title.trim();
  }
  const match = /(?:^|\s)title=([^\n]+)/.exec(argsSummary);
  return match ? match[1].trim() : "";
}

function isValidLeafBody(body: Record<string, unknown>): boolean {
  if (body.kind === "matrix_stepper") {
    return Array.isArray(body.matrices) && Array.isArray(body.steps);
  }
  if (body.kind === "vector_space_3d") {
    return Array.isArray(body.vectors);
  }
  return false;
}

function isStoredSceneObject(value: unknown): value is StoredMathScene {
  const rec = asRecord(value);
  if (!rec) return false;
  if (rec.schema_version !== MATH_SCENE_ARTIFACT_SCHEMA) return false;
  if (typeof rec.scene_id !== "string" || !rec.scene_id) return false;
  const spec = asRecord(rec.spec);
  if (!spec) return false;
  if (isValidLeafBody(spec)) return true;
  if (spec.kind === "composite" && Array.isArray(spec.panels) && spec.panels.length === 2) {
    return spec.panels.every((p) => {
      const panel = asRecord(p);
      return panel !== null && isValidLeafBody(panel);
    });
  }
  return false;
}

function unwrapScene(value: unknown, depth = 0): StoredMathScene | null {
  if (depth > 4 || value === null || value === undefined) return null;
  if (typeof value === "string") {
    const parsed = tryJson(value);
    return parsed ? unwrapScene(parsed, depth + 1) : null;
  }
  if (isStoredSceneObject(value)) return value;
  const rec = asRecord(value);
  if (!rec) return null;

  if (rec.scene !== undefined) {
    const found = unwrapScene(rec.scene, depth + 1);
    if (found) return found;
  }
  if (rec.structuredContent !== undefined) {
    const found = unwrapScene(rec.structuredContent, depth + 1);
    if (found) return found;
  }
  if (rec.result !== undefined) {
    const found = unwrapScene(rec.result, depth + 1);
    if (found) return found;
  }
  if (Array.isArray(rec.content)) {
    for (const block of rec.content) {
      const b = asRecord(block);
      if (b && b.type === "text" && typeof b.text === "string") {
        const found = unwrapScene(b.text, depth + 1);
        if (found) return found;
      }
    }
  }
  return null;
}

/**
 * Extracts a validated `StoredMathScene` from any `scene.propose` or `scene.get`
 * MCP `tool_result` string. Returns `null` on rejected or non-scene outputs.
 */
export function parseStoredMathScene(rawOutput: string | undefined): StoredMathScene | null {
  if (!rawOutput) return null;
  return unwrapScene(rawOutput);
}

/**
 * Resolves the highest-precedence highlight tone for cell `(row, col)` of `matrixId`.
 * Precedence: exact `cell` > `row` / `col` > `all`.
 */
export function cellHighlightTone(
  matrixId: string,
  row: number,
  col: number,
  highlights: readonly MatrixHighlight[],
): { tone: HighlightTone; label?: string } | null {
  let bestRank = -1;
  let best: { tone: HighlightTone; label?: string } | null = null;
  for (const hl of highlights) {
    if (hl.matrix_id !== matrixId) continue;
    const tone: HighlightTone = hl.tone ?? "primary";
    const label = hl.label ?? undefined;
    const target = hl.target;
    let rank = -1;
    if (target.scope === "cell" && target.row === row && target.col === col) rank = 3;
    else if (target.scope === "row" && target.index === row) rank = 2;
    else if (target.scope === "col" && target.index === col) rank = 2;
    else if (target.scope === "all") rank = 1;
    if (rank >= bestRank && rank > 0) {
      bestRank = rank;
      best = { tone, label };
    }
  }
  return best;
}

function epistemicLabel(status: SceneEpistemicStatus): string {
  const map: Record<SceneEpistemicStatus, MessageKey> = {
    illustration: "sandbox.scene.epistemic.illustration",
    numeric_check: "sandbox.scene.epistemic.numeric_check",
    sourced_figure: "sandbox.scene.epistemic.sourced_figure",
  };
  return t(map[status] ?? "sandbox.scene.epistemic.illustration");
}

function roleLabel(role: MatrixRole | undefined): string {
  if (role === "intermediate") return t("sandbox.scene.role.intermediate");
  if (role === "output") return t("sandbox.scene.role.output");
  return t("sandbox.scene.role.input");
}

function shortId(id: string, prefix: string): string {
  const raw = id.startsWith(prefix) ? id.slice(prefix.length) : id;
  return raw.slice(0, 8);
}

function normalizeOperatorLatex(op: string): string {
  const trimmed = op.trim();
  if (trimmed === "*" || trimmed === "×") return "\\times";
  if (trimmed === "·") return "\\cdot";
  if (trimmed === "->" || trimmed === "→") return "\\to";
  if (trimmed === "=>" || trimmed === "⇒") return "\\Rightarrow";
  if (trimmed === "<=" || trimmed === "⇐") return "\\Leftarrow";
  return trimmed;
}

/**
 * Resolves visible matrices strictly in the left-to-right order declared by
 * `step.visible_matrices` (falling back to `spec.matrices` when omitted).
 */
export function resolveOrderedMatrices(
  matrices: readonly NamedMatrix[],
  visibleIds: readonly string[] | undefined,
): NamedMatrix[] {
  if (!visibleIds || visibleIds.length === 0) return [...matrices];
  const byId = new Map(matrices.map((m) => [m.id, m] as const));
  const seen = new Set<string>();
  const ordered: NamedMatrix[] = [];
  for (const id of visibleIds) {
    if (seen.has(id)) continue;
    const found = byId.get(id);
    if (found) {
      seen.add(id);
      ordered.push(found);
    }
  }
  return ordered;
}

function renderKatexHtml(expr: string, displayMode: boolean): string {
  return katex.renderToString(expr, {
    displayMode,
    throwOnError: false,
    trust: false,
    strict: "ignore",
  });
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = "",
  text = "",
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text) node.textContent = text;
  return node;
}

/**
 * Safely appends prose containing optional inline `$...$` KaTeX segments into
 * `container` without ever passing non-KaTeX text through `innerHTML`.
 */
function appendInlineMathText(container: HTMLElement, text: string): void {
  const parts = text.split(/(\$[^$\n]+\$)/g);
  for (const part of parts) {
    if (!part) continue;
    if (part.startsWith("$") && part.endsWith("$") && part.length >= 3) {
      const span = el("span", "sandbox-scene-inline-math");
      span.innerHTML = renderKatexHtml(part.slice(1, -1), false);
      container.append(span);
    } else {
      const span = el("span", "", part);
      container.append(span);
    }
  }
}

function renderPredictGate(
  predict: ScenePrediction,
  stepKey: string,
  state: SceneViewState,
  onReveal: () => void,
  extraLockedHint?: string,
): HTMLElement {
  const revealed = state.revealedSteps.has(stepKey);
  const pickedChoice = state.pickedChoices.get(stepKey) ?? null;

  const predBox = el(
    "div",
    `sandbox-scene-predict${revealed ? " is-revealed" : " is-gated"}`,
  );
  const predHead = el("div", "sandbox-scene-predict-head");
  predHead.append(el("span", "sandbox-scene-predict-badge", t("sandbox.scene.predictBadge")));
  if (pickedChoice) {
    predHead.append(
      el(
        "span",
        "sandbox-scene-predict-picked",
        t("sandbox.scene.predictPicked", { choice: pickedChoice }),
      ),
    );
  }
  predBox.append(predHead);

  const promptP = el("p", "sandbox-scene-predict-prompt");
  appendInlineMathText(promptP, predict.prompt);
  predBox.append(promptP);

  if (!revealed) {
    if (extraLockedHint) {
      predBox.append(el("div", "sandbox-scene-cell-note-hint", extraLockedHint));
    }
    const choiceRow = el("div", "sandbox-scene-predict-choices");
    for (const choice of predict.choices ?? []) {
      const btn = el("button", "sandbox-scene-choice-btn", choice);
      btn.type = "button";
      btn.onclick = () => {
        state.pickedChoices.set(stepKey, choice);
        state.revealedSteps.add(stepKey);
        onReveal();
      };
      choiceRow.append(btn);
    }
    const revealBtn = el(
      "button",
      "sandbox-scene-reveal-btn",
      t("sandbox.scene.predictReveal"),
    );
    revealBtn.type = "button";
    revealBtn.onclick = () => {
      state.revealedSteps.add(stepKey);
      onReveal();
    };
    choiceRow.append(revealBtn);
    predBox.append(choiceRow);
  } else if (predict.reveal_note) {
    const noteP = el("p", "sandbox-scene-predict-reveal-note");
    appendInlineMathText(noteP, predict.reveal_note);
    predBox.append(noteP);
  }
  return predBox;
}

export type Vector3dModuleLoader = () => Promise<{
  mountVectorSpace3dViewport: (
    host: HTMLElement,
    body: VectorSpace3dBody,
    initialParams: Readonly<Record<string, number>>,
  ) => Vector3dViewportHandle;
}>;

export interface RenderMathSceneOptions {
  mode?: "inline" | "lab";
  initialStepIndex?: number;
  onOpenLab?: (scene: StoredMathScene, currentStepIndex: number) => void;
  onPinAsset?: (scene: StoredMathScene) => void;
  /** Optional ephemeral side-ask controller ("问小π这一步 · 不入主线"). */
  sideAsk?: MathSceneSideAskController;
  /** Test seam for lazy 3D viewport module loading; defaults to dynamic `import("./scene-vector3d")`. */
  load3dViewport?: Vector3dModuleLoader;
}

function defaultLoad3dViewport(): ReturnType<Vector3dModuleLoader> {
  return import("./scene-vector3d");
}

function buildMatrixStepperSection(
  body: MatrixStepperBody,
  state: SceneViewState,
  keyPrefix: string,
  rootForKeyboard?: HTMLElement,
  onOpenSideAskWithPrompt?: (prompt: string) => void,
): { element: HTMLElement; stopAutoPlay: () => void } {
  const totalSteps = Math.max(1, body.steps.length);
  state.stepIndex = Math.max(0, Math.min(totalSteps - 1, state.stepIndex));

  const container = el("div", "sandbox-scene-matrix-body");
  let playTimer: ReturnType<typeof setInterval> | null = null;
  const stopAutoPlay = () => {
    if (playTimer !== null) {
      clearInterval(playTimer);
      playTimer = null;
    }
  };

  const render = () => {
    const step = body.steps[state.stepIndex] ?? body.steps[0];
    const stepKey = `${keyPrefix}:${step.id}`;
    const hasPredict = Boolean(step.predict && step.predict.prompt.trim());
    const revealed = !hasPredict || state.revealedSteps.has(stepKey);
    const nodes: HTMLElement[] = [];

    // Navigation bar
    const nav = el("div", "sandbox-scene-nav");
    const stepInfo = el("div", "sandbox-scene-step-info");
    stepInfo.append(
      el(
        "span",
        "sandbox-scene-step-counter",
        t("sandbox.scene.stepCounter", {
          current: String(state.stepIndex + 1),
          total: String(totalSteps),
        }),
      ),
      el("strong", "sandbox-scene-step-title", step.title),
    );

    const controls = el("div", "sandbox-scene-controls");
    const resetBtn = el("button", "sandbox-scene-ctrl", "⏮");
    resetBtn.type = "button";
    resetBtn.title = t("sandbox.scene.resetSteps");
    resetBtn.disabled = state.stepIndex === 0;
    resetBtn.onclick = () => {
      stopAutoPlay();
      state.stepIndex = 0;
      state.selectedNote = null;
      render();
    };

    const prevBtn = el("button", "sandbox-scene-ctrl", `← ${t("sandbox.scene.prevStep")}`);
    prevBtn.type = "button";
    prevBtn.disabled = state.stepIndex === 0;
    prevBtn.onclick = () => {
      stopAutoPlay();
      state.stepIndex = Math.max(0, state.stepIndex - 1);
      state.selectedNote = null;
      render();
    };

    const playBtn = el(
      "button",
      `sandbox-scene-ctrl${playTimer !== null ? " is-active" : ""}`,
      playTimer !== null ? `⏸ ${t("sandbox.scene.pausePlay")}` : `▶ ${t("sandbox.scene.autoPlay")}`,
    );
    playBtn.type = "button";
    playBtn.disabled = totalSteps < 2;
    playBtn.onclick = () => {
      if (playTimer !== null) {
        stopAutoPlay();
        render();
        return;
      }
      if (state.stepIndex >= totalSteps - 1) state.stepIndex = 0;
      playTimer = setInterval(() => {
        const curStep = body.steps[state.stepIndex];
        if (curStep?.predict && !state.revealedSteps.has(`${keyPrefix}:${curStep.id}`)) {
          stopAutoPlay();
          render();
          return;
        }
        if (state.stepIndex < totalSteps - 1) {
          state.stepIndex += 1;
          state.selectedNote = null;
          render();
        } else {
          stopAutoPlay();
          render();
        }
      }, 2200);
      render();
    };

    const nextBtn = el("button", "sandbox-scene-ctrl is-primary", `${t("sandbox.scene.nextStep")} →`);
    nextBtn.type = "button";
    nextBtn.disabled = state.stepIndex >= totalSteps - 1;
    nextBtn.onclick = () => {
      stopAutoPlay();
      state.stepIndex = Math.min(totalSteps - 1, state.stepIndex + 1);
      state.selectedNote = null;
      render();
    };

    controls.append(resetBtn, prevBtn, playBtn, nextBtn);
    nav.append(stepInfo, controls);

    if (totalSteps > 1) {
      const dots = el("div", "sandbox-scene-dots");
      for (let i = 0; i < totalSteps; i += 1) {
        const dot = el(
          "button",
          `sandbox-scene-dot${i === state.stepIndex ? " is-current" : ""}${body.steps[i].predict ? " has-predict" : ""}`,
          "",
        );
        dot.type = "button";
        dot.title = body.steps[i].title;
        dot.onclick = () => {
          stopAutoPlay();
          state.stepIndex = i;
          state.selectedNote = null;
          render();
        };
        dots.append(dot);
      }
      nav.append(dots);
    }
    nodes.push(nav);

    // Caption
    if (step.caption.trim()) {
      const cap = el("p", "sandbox-scene-caption");
      appendInlineMathText(cap, step.caption);
      nodes.push(cap);
    }

    // Predict-before-reveal gate
    if (hasPredict && step.predict) {
      nodes.push(renderPredictGate(step.predict, stepKey, state, render));
    }

    // Focal KaTeX equation & callouts
    if (revealed && (step.formula_latex || (step.callouts && step.callouts.length > 0))) {
      const formulaBar = el("div", "sandbox-scene-formula-bar");
      if (step.formula_latex) {
        const math = el("div", "sandbox-scene-formula-math");
        math.innerHTML = renderKatexHtml(step.formula_latex, true);
        formulaBar.append(math);
      }
      if (step.callouts && step.callouts.length > 0) {
        const calloutRow = el("div", "sandbox-scene-callouts");
        for (const callout of step.callouts) {
          const badge = el("span", `sandbox-scene-callout tone-${callout.tone ?? "primary"}`);
          badge.append(el("span", "sandbox-scene-callout-label", `${callout.label} = `));
          const valSpan = el("span", "sandbox-scene-callout-math");
          valSpan.innerHTML = renderKatexHtml(callout.latex, false);
          badge.append(valSpan);
          calloutRow.append(badge);
        }
        formulaBar.append(calloutRow);
      }
      nodes.push(formulaBar);
    }

    // Matrix Stage
    const matricesToShow = resolveOrderedMatrices(body.matrices, step.visible_matrices);
    const activeHighlights = revealed ? (step.highlights ?? []) : [];
    const hasAnyCellNote = matricesToShow.some((m) =>
      m.rows.some((r) => r.some((c) => Boolean(c.note && c.note.trim()))),
    );
    const stepOperators = step.operators ?? [];

    const stage = el(
      "div",
      `sandbox-scene-matrix-stage${revealed && activeHighlights.length > 0 ? " is-animated-step" : ""}`,
    );
    for (let mIndex = 0; mIndex < matricesToShow.length; mIndex += 1) {
      const matrix = matricesToShow[mIndex];
      const isFocus = revealed && step.focus_matrix_id === matrix.id;
      const mCard = el(
        "div",
        `sandbox-scene-matrix role-${matrix.role ?? "input"}${isFocus ? " is-focus" : ""}`,
      );
      mCard.dataset.matrixId = matrix.id;

      const mHead = el("div", "sandbox-scene-matrix-head");
      const mLabel = el("span", "sandbox-scene-matrix-label");
      mLabel.innerHTML = renderKatexHtml(matrix.label, false);
      const mRole = el("span", "sandbox-scene-matrix-role", roleLabel(matrix.role));
      mHead.append(mLabel, mRole);
      mCard.append(mHead);

      const nCols = matrix.rows[0]?.length ?? 1;
      const hasRowLabels = Boolean(matrix.row_labels && matrix.row_labels.length === matrix.rows.length);
      const hasColLabels = Boolean(matrix.col_labels && matrix.col_labels.length === nCols);

      const tableWrap = el("div", "sandbox-scene-matrix-scroll");
      const bracketWrap = el("div", "sandbox-scene-matrix-brackets");
      const table = el("table", "sandbox-scene-matrix-table");

      if (hasColLabels && matrix.col_labels) {
        const thead = el("thead");
        const tr = el("tr");
        if (hasRowLabels) tr.append(el("th", "sandbox-scene-axis-corner"));
        for (let c = 0; c < nCols; c += 1) {
          const th = el("th", "sandbox-scene-axis-label");
          th.innerHTML = renderKatexHtml(matrix.col_labels[c], false);
          tr.append(th);
        }
        thead.append(tr);
        table.append(thead);
      }

      const tbody = el("tbody");
      for (let r = 0; r < matrix.rows.length; r += 1) {
        const tr = el("tr");
        if (hasRowLabels && matrix.row_labels) {
          const th = el("th", "sandbox-scene-axis-label");
          th.innerHTML = renderKatexHtml(matrix.row_labels[r], false);
          tr.append(th);
        }
        for (let c = 0; c < matrix.rows[r].length; c += 1) {
          const cell = matrix.rows[r][c];
          const hl = cellHighlightTone(matrix.id, r, c, activeHighlights);
          const hasNote = Boolean(cell.note && cell.note.trim());
          const td = el(
            "td",
            `sandbox-scene-cell${hl ? ` hl-${hl.tone}` : ""}${hasNote ? " has-note" : ""}`,
          );
          if (hl?.label) td.title = hl.label;
          else if (typeof cell.value === "number") td.title = String(cell.value);

          const math = el("span", "sandbox-scene-cell-math");
          math.innerHTML = renderKatexHtml(cell.latex, false);
          td.append(math);

          if (hasNote && cell.note) {
            const noteBtn = el("button", "sandbox-scene-cell-note-dot", "•");
            noteBtn.type = "button";
            noteBtn.title = t("sandbox.scene.cellNoteHeading");
            const noteText = cell.note;
            noteBtn.onclick = (ev) => {
              ev.stopPropagation();
              state.selectedNote = {
                matrixLabel: matrix.label,
                row: r + 1,
                col: c + 1,
                note: noteText,
              };
              render();
            };
            td.append(noteBtn);
            td.onclick = () => {
              state.selectedNote = {
                matrixLabel: matrix.label,
                row: r + 1,
                col: c + 1,
                note: noteText,
              };
              render();
            };
          }
          tr.append(td);
        }
        tbody.append(tr);
      }
      table.append(tbody);
      bracketWrap.append(table);
      tableWrap.append(bracketWrap);
      mCard.append(tableWrap);
      stage.append(mCard);

      if (mIndex < matricesToShow.length - 1) {
        const opRaw = stepOperators[mIndex];
        if (opRaw && opRaw.trim()) {
          const opEl = el("div", "sandbox-scene-operator");
          opEl.setAttribute("aria-hidden", "true");
          opEl.innerHTML = renderKatexHtml(normalizeOperatorLatex(opRaw), false);
          stage.append(opEl);
        }
      }
    }
    nodes.push(stage);

    if (state.selectedNote) {
      const selected = state.selectedNote;
      const noteBox = el("div", "sandbox-scene-cell-note-box");
      const noteHead = el("div", "sandbox-scene-cell-note-head");
      noteHead.append(
        el(
          "strong",
          "sandbox-scene-cell-note-title",
          `${t("sandbox.scene.cellNoteHeading")} (${selected.row}, ${selected.col})`,
        ),
      );
      if (onOpenSideAskWithPrompt) {
        const askCellBtn = el(
          "button",
          "sandbox-scene-note-ask-btn",
          t("sandbox.scene.sideAsk.askCell"),
        );
        askCellBtn.type = "button";
        askCellBtn.onclick = () =>
          onOpenSideAskWithPrompt(
            t("sandbox.scene.sideAsk.quickCell", {
              row: String(selected.row),
              col: String(selected.col),
            }),
          );
        noteHead.append(askCellBtn);
      }
      noteBox.append(noteHead);
      const noteBody = el("span", "sandbox-scene-cell-note-body");
      appendInlineMathText(noteBody, selected.note);
      noteBox.append(noteBody);
      nodes.push(noteBox);
    } else if (hasAnyCellNote) {
      nodes.push(el("div", "sandbox-scene-cell-note-hint", t("sandbox.scene.cellNoteHint")));
    }

    container.replaceChildren(...nodes);
    notifySideAskListeners(state, "full");
  };

  if (rootForKeyboard) {
    rootForKeyboard.onkeydown = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.isContentEditable)
      ) {
        return;
      }
      if (event.key === "ArrowLeft" && state.stepIndex > 0) {
        event.preventDefault();
        stopAutoPlay();
        state.stepIndex -= 1;
        state.selectedNote = null;
        render();
      } else if (event.key === "ArrowRight" && state.stepIndex < totalSteps - 1) {
        event.preventDefault();
        stopAutoPlay();
        state.stepIndex += 1;
        state.selectedNote = null;
        render();
      }
    };
  }

  render();
  return { element: container, stopAutoPlay };
}

function buildVectorSpace3dSection(
  body: VectorSpace3dBody,
  state: SceneViewState,
  panelKey: string,
  load3dViewport: Vector3dModuleLoader,
  onOpenSideAskWithPrompt?: (prompt: string) => void,
): HTMLElement {
  const container = el("div", "sandbox-3d-body");

  let paramValues = state.paramValuesByKey.get(panelKey);
  if (!paramValues) {
    paramValues = defaultParamValues(body.params);
    state.paramValuesByKey.set(panelKey, paramValues);
  }

  const predictKey = `${panelKey}:predict`;
  const hasPredict = Boolean(body.predict && body.predict.prompt.trim());

  // Separate persistent viewport host so dragging sliders updates Three.js in-place at 60fps.
  const predictHost = el("div", "sandbox-3d-predict-host");
  const viewportFrame = el("div", "sandbox-3d-viewport-frame");
  const viewportCanvasHost = el("div", "sandbox-3d-viewport");
  viewportCanvasHost.append(el("div", "sandbox-3d-loading", t("sandbox.scene.3d.loading")));

  const viewportBar = el("div", "sandbox-3d-viewport-bar");
  viewportBar.append(el("span", "sandbox-3d-orbit-hint", t("sandbox.scene.3d.orbitHint")));
  const resetCamBtn = el("button", "sandbox-scene-ctrl", t("sandbox.scene.3d.resetCamera"));
  resetCamBtn.type = "button";
  viewportBar.append(resetCamBtn);
  viewportFrame.append(viewportCanvasHost, viewportBar);

  const controlsHost = el("div", "sandbox-3d-controls-host");
  const readoutsHost = el("div", "sandbox-3d-readouts-host");
  const legendHost = el("div", "sandbox-3d-legend-host");
  const noteHost = el("div", "sandbox-3d-note-host");

  container.append(predictHost, viewportFrame, controlsHost, readoutsHost, legendHost, noteHost);

  let viewportHandle: Vector3dViewportHandle | null = null;
  resetCamBtn.onclick = () => viewportHandle?.resetCamera();

  // Live DOM references for zero-rebuild 60fps slider updates.
  const paramValueDisplays = new Map<string, HTMLElement>();
  const paramInputs = new Map<string, HTMLInputElement>();
  const stopButtonsByParam = new Map<string, Array<{ value: number; btn: HTMLButtonElement }>>();
  const readoutValueSpans: Array<{ index: number; span: HTMLElement }> = [];

  const syncLiveValues = () => {
    viewportHandle?.updateParams(paramValues!);
    for (const [pid, span] of paramValueDisplays) {
      span.textContent = formatReadoutNumber(paramValues![pid] ?? 0);
    }
    for (const [pid, input] of paramInputs) {
      input.value = String(paramValues![pid] ?? 0);
    }
    for (const [pid, list] of stopButtonsByParam) {
      const cur = paramValues![pid] ?? 0;
      for (const item of list) {
        const active = Math.abs(cur - item.value) < 1e-4;
        item.btn.className = `sandbox-3d-stop-btn${active ? " is-active" : ""}`;
      }
    }
    for (const entry of readoutValueSpans) {
      const ro = body.readouts?.[entry.index];
      if (!ro) continue;
      const val = evaluateScalar(ro.base, ro.terms, paramValues!);
      entry.span.textContent = formatReadoutNumber(val);
    }
    notifySideAskListeners(state, "anchor");
  };

  let easeRaf = 0;
  const animateParamTo = (paramId: string, targetValue: number) => {
    if (typeof cancelAnimationFrame === "function" && easeRaf) {
      cancelAnimationFrame(easeRaf);
      easeRaf = 0;
    }
    const startVal = paramValues![paramId] ?? targetValue;
    if (typeof requestAnimationFrame !== "function" || Math.abs(targetValue - startVal) < 1e-4) {
      paramValues![paramId] = targetValue;
      syncLiveValues();
      return;
    }
    const startMs = typeof performance !== "undefined" ? performance.now() : Date.now();
    const durationMs = 260;
    const tick = (now: number) => {
      const elapsed = now - startMs;
      const u = Math.min(1, elapsed / durationMs);
      const eased = 1 - (1 - u) * (1 - u);
      paramValues![paramId] = startVal + (targetValue - startVal) * eased;
      syncLiveValues();
      if (u < 1) {
        easeRaf = requestAnimationFrame(tick);
      } else {
        paramValues![paramId] = targetValue;
        syncLiveValues();
        easeRaf = 0;
      }
    };
    easeRaf = requestAnimationFrame(tick);
  };

  const renderControlsAndReadouts = () => {
    const locked = hasPredict && !state.revealedSteps.has(predictKey);

    // Predict gate
    predictHost.replaceChildren();
    if (hasPredict && body.predict) {
      predictHost.append(
        renderPredictGate(
          body.predict,
          predictKey,
          state,
          () => renderControlsAndReadouts(),
          t("sandbox.scene.3d.predictUnlockHint"),
        ),
      );
    }

    // Parameter sliders + landmark stop pills
    paramValueDisplays.clear();
    paramInputs.clear();
    stopButtonsByParam.clear();
    controlsHost.replaceChildren();

    if (body.params && body.params.length > 0) {
      const panel = el("div", `sandbox-3d-params${locked ? " is-locked" : ""}`);
      panel.append(el("div", "sandbox-sage-section-title", t("sandbox.scene.3d.paramsHeading")));
      for (const param of body.params) {
        const row = el("div", "sandbox-3d-param-row");
        const head = el("div", "sandbox-3d-param-head");
        const lbl = el("span", "sandbox-3d-param-label");
        lbl.innerHTML = renderKatexHtml(param.label, false);
        const valDisplay = el(
          "span",
          "sandbox-3d-param-val",
          formatReadoutNumber(paramValues![param.id] ?? param.default),
        );
        paramValueDisplays.set(param.id, valDisplay);
        head.append(lbl, el("span", "sandbox-3d-param-eq", " = "), valDisplay);

        const slider = el("input", "sandbox-3d-slider");
        slider.type = "range";
        slider.min = String(param.min);
        slider.max = String(param.max);
        slider.step = String(param.step);
        slider.value = String(paramValues![param.id] ?? param.default);
        slider.disabled = locked;
        slider.oninput = () => {
          const parsed = Number(slider.value);
          if (Number.isFinite(parsed)) {
            paramValues![param.id] = parsed;
            syncLiveValues();
          }
        };
        paramInputs.set(param.id, slider);
        row.append(head, slider);

        if (param.stops && param.stops.length > 0) {
          const stopsRow = el("div", "sandbox-3d-stops");
          const btnList: Array<{ value: number; btn: HTMLButtonElement }> = [];
          for (const stop of param.stops) {
            const cur = paramValues![param.id] ?? param.default;
            const active = Math.abs(cur - stop.value) < 1e-4;
            const btn = el(
              "button",
              `sandbox-3d-stop-btn${active ? " is-active" : ""}`,
              `${formatReadoutNumber(stop.value)}: ${stop.label}`,
            );
            btn.type = "button";
            btn.disabled = locked;
            btn.onclick = () => animateParamTo(param.id, stop.value);
            btnList.push({ value: stop.value, btn });
            stopsRow.append(btn);
          }
          stopButtonsByParam.set(param.id, btnList);
          row.append(stopsRow);
        }
        panel.append(row);
      }
      controlsHost.append(panel);
    }

    // Live KaTeX scalar readouts
    readoutValueSpans.length = 0;
    readoutsHost.replaceChildren();
    if (body.readouts && body.readouts.length > 0) {
      const roWrap = el("div", "sandbox-3d-readouts");
      for (let i = 0; i < body.readouts.length; i += 1) {
        const ro = body.readouts[i];
        const chip = el("div", `sandbox-scene-callout tone-${ro.tone ?? "primary"}`);
        const lbl = el("span", "sandbox-scene-callout-math");
        lbl.innerHTML = renderKatexHtml(ro.label, false);
        const val = el(
          "span",
          "sandbox-3d-readout-val",
          formatReadoutNumber(evaluateScalar(ro.base, ro.terms, paramValues!)),
        );
        readoutValueSpans.push({ index: i, span: val });
        chip.append(lbl, el("span", "", " = "), val);
        roWrap.append(chip);
      }
      readoutsHost.append(roWrap);
    }

    // Legend & vector notes
    legendHost.replaceChildren();
    const legend = el("div", "sandbox-3d-legend");
    for (const plane of body.planes ?? []) {
      const chip = el("span", `sandbox-3d-legend-chip tone-${plane.tone ?? "secondary"}`);
      const dot = el("span", "sandbox-3d-swatch is-plane");
      const lbl = el("span", "sandbox-3d-legend-math");
      lbl.innerHTML = renderKatexHtml(plane.label, false);
      chip.append(dot, lbl);
      legend.append(chip);
    }
    for (const vec of body.vectors) {
      const hasNote = Boolean(vec.note && vec.note.trim());
      const chip = hasNote
        ? el("button", `sandbox-3d-legend-chip tone-${vec.tone ?? "primary"} has-note`)
        : el("span", `sandbox-3d-legend-chip tone-${vec.tone ?? "primary"}`);
      if (hasNote && chip.tagName === "BUTTON") {
        (chip as HTMLButtonElement).type = "button";
        const noteText = vec.note!;
        chip.onclick = () => {
          state.selected3dNoteByKey.set(panelKey, { label: vec.label, note: noteText });
          renderNote();
        };
      }
      const dot = el("span", `sandbox-3d-swatch${vec.dashed ? " is-dashed" : ""}`);
      const lbl = el("span", "sandbox-3d-legend-math");
      lbl.innerHTML = renderKatexHtml(vec.label, false);
      chip.append(dot, lbl);
      legend.append(chip);
    }
    legendHost.append(legend);
    renderNote();
  };

  const renderNote = () => {
    noteHost.replaceChildren();
    const selected = state.selected3dNoteByKey.get(panelKey);
    if (!selected) return;
    const box = el("div", "sandbox-scene-cell-note-box");
    const noteHead = el("div", "sandbox-scene-cell-note-head");
    const head = el("span", "sandbox-scene-cell-note-title");
    head.innerHTML = renderKatexHtml(selected.label, false);
    noteHead.append(head);
    if (onOpenSideAskWithPrompt) {
      const askVecBtn = el(
        "button",
        "sandbox-scene-note-ask-btn",
        t("sandbox.scene.sideAsk.askVector"),
      );
      askVecBtn.type = "button";
      askVecBtn.onclick = () =>
        onOpenSideAskWithPrompt(
          t("sandbox.scene.sideAsk.quick3dVector", { label: selected.label }),
        );
      noteHead.append(askVecBtn);
    }
    const bodySpan = el("span", "sandbox-scene-cell-note-body");
    appendInlineMathText(bodySpan, selected.note);
    box.append(noteHead, bodySpan);
    noteHost.append(box);
    notifySideAskListeners(state, "full");
  };

  renderControlsAndReadouts();

  // Lazy-load Three.js controlled viewer asynchronously.
  void load3dViewport()
    .then((mod) => {
      viewportHandle = mod.mountVectorSpace3dViewport(viewportCanvasHost, body, paramValues!);
    })
    .catch(() => {
      viewportCanvasHost.replaceChildren(
        el("div", "sandbox-3d-loading", t("sandbox.scene.3d.webglFallback")),
      );
    });

  return container;
}

/**
 * Renders an interactive Math Scene player (`matrix_stepper`, `vector_space_3d`,
 * or two-pane `composite`).
 */
/** Assumptions / caveats line: each item may carry inline `$…$` math. */
function metaValue(items: string[]): HTMLElement {
  const value = el("span", "sandbox-scene-meta-val");
  value.innerHTML = items.map(renderInlineHtml).join("；");
  return value;
}

export function renderMathScenePlayer(
  scene: StoredMathScene,
  options: RenderMathSceneOptions = {},
): HTMLElement {
  const mode = options.mode ?? "inline";
  const spec = scene.spec;
  const state = getViewState(scene.scene_id, options.initialStepIndex);
  const load3dViewport = options.load3dViewport ?? defaultLoad3dViewport;

  const root = el("section", `sandbox-scene-card is-${mode} kind-${spec.kind}`);
  root.dataset.sceneId = scene.scene_id;
  root.tabIndex = 0;

  let stopAutoPlayHook: (() => void) | null = null;
  const sideAskController = options.sideAsk;

  const openSideAskWithPrompt = sideAskController
    ? (prompt: string) => {
        state.sideAskOpen = true;
        state.sideAskDraft = prompt;
        notifySideAskListeners(state, "full", true);
      }
    : undefined;

  // 1. Header: title + epistemic badge + Side-Ask toggle + Open in Lab button
  const header = el("header", "sandbox-scene-head");
  const titleWrap = el("div", "sandbox-scene-title-wrap");
  titleWrap.append(el("h4", "sandbox-scene-title", spec.title));
  if (spec.subtitle) {
    titleWrap.append(el("p", "sandbox-scene-subtitle", spec.subtitle));
  }
  const headActions = el("div", "sandbox-scene-head-actions");
  headActions.append(
    el(
      "span",
      `sandbox-scene-epistemic status-${spec.epistemic_status}`,
      epistemicLabel(spec.epistemic_status),
    ),
  );
  let sideAskToggleBtn: HTMLButtonElement | null = null;
  if (sideAskController) {
    sideAskToggleBtn = el("button", "sandbox-scene-sideask-btn", "");
    sideAskToggleBtn.type = "button";
    sideAskToggleBtn.title = t("sandbox.scene.sideAsk.buttonTitle");
    sideAskToggleBtn.onclick = () => {
      state.sideAskOpen = !state.sideAskOpen;
      notifySideAskListeners(state, "full", state.sideAskOpen);
    };
    headActions.append(sideAskToggleBtn);
  }
  if (mode === "inline" && options.onPinAsset) {
    const pinBtn = el("button", "sandbox-scene-lab-btn sandbox-asset-pin-btn", t("studyAssets.action.pinVisual"));
    pinBtn.type = "button";
    pinBtn.title = t("studyAssets.action.pinVisualTitle");
    pinBtn.onclick = () => options.onPinAsset?.(scene);
    headActions.append(pinBtn);
  }
  if (mode === "inline" && options.onOpenLab) {
    const openLabBtn = el("button", "sandbox-scene-lab-btn", `⤢ ${t("sandbox.scene.openLab")}`);
    openLabBtn.type = "button";
    openLabBtn.onclick = () => {
      stopAutoPlayHook?.();
      options.onOpenLab?.(scene, state.stepIndex);
    };
    headActions.append(openLabBtn);
  }
  header.append(titleWrap, headActions);
  root.append(header);

  // 2. Optional SageMath receipt provenance strip
  if (scene.sage_receipt_provenance) {
    const prov = scene.sage_receipt_provenance;
    const backend =
      prov.backend_kind === "sympy_fallback"
        ? t("sandbox.sage.backend.sympy_fallback")
        : t("sandbox.sage.backend.sagemath");
    const exactness =
      prov.exactness === "numeric_float"
        ? t("sandbox.sage.exactness.numeric_float")
        : t("sandbox.sage.exactness.exact_symbolic");
    const provLine = el(
      "div",
      `sandbox-scene-provenance${prov.backend_kind === "sympy_fallback" || prov.exactness === "numeric_float" ? " is-warn" : ""}`,
      `Σ ${t("sandbox.scene.sageProvenance", {
        backend,
        exactness,
        id: shortId(prov.receipt_id, "mathscape:sage-receipt/"),
      })}`,
    );
    provLine.title = `${prov.receipt_id} · ${prov.version} (${prov.elapsed_ms}ms)`;
    root.append(provLine);
  }

  // 3. Body dispatch (`matrix_stepper` | `vector_space_3d` | `composite`)
  if (spec.kind === "matrix_stepper") {
    const built = buildMatrixStepperSection(spec, state, "root", root, openSideAskWithPrompt);
    stopAutoPlayHook = built.stopAutoPlay;
    root.append(built.element);
  } else if (spec.kind === "vector_space_3d") {
    root.append(
      buildVectorSpace3dSection(spec, state, "root", load3dViewport, openSideAskWithPrompt),
    );
  } else if (spec.kind === "composite") {
    const layout = spec.layout ?? "split_horizontal";
    const grid = el("div", `sandbox-scene-composite layout-${layout}`);
    const stopHooks: Array<() => void> = [];
    for (const panel of spec.panels) {
      const pane = el("div", `sandbox-scene-composite-pane kind-${panel.kind}`);
      pane.dataset.panelId = panel.id;
      if (panel.title) {
        pane.append(el("h5", "sandbox-scene-pane-title", panel.title));
      }
      if (panel.kind === "matrix_stepper" && panel.matrices && panel.steps) {
        const built = buildMatrixStepperSection(
          { kind: "matrix_stepper", matrices: panel.matrices, steps: panel.steps },
          state,
          `panel:${panel.id}`,
          undefined,
          openSideAskWithPrompt,
        );
        stopHooks.push(built.stopAutoPlay);
        pane.append(built.element);
      } else if (panel.kind === "vector_space_3d" && panel.vectors) {
        pane.append(
          buildVectorSpace3dSection(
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
            state,
            `panel:${panel.id}`,
            load3dViewport,
            openSideAskWithPrompt,
          ),
        );
      }
      grid.append(pane);
    }
    stopAutoPlayHook = () => {
      for (const fn of stopHooks) fn();
    };
    root.append(grid);
  }

  // 3b. Ephemeral anchored Side-Ask drawer ("问小π这一步 · 不入主线")
  if (sideAskController) {
    const drawer = el("section", "sandbox-sideask-drawer");
    drawer.setAttribute("aria-label", t("sandbox.scene.sideAsk.button"));

    const drawerHead = el("div", "sandbox-sideask-head");
    const drawerTitleGroup = el("div", "sandbox-sideask-title-group");
    drawerTitleGroup.append(
      el("strong", "sandbox-sideask-title", `✦ ${t("sandbox.scene.sideAsk.button")}`),
    );
    const ephemeralBadge = el(
      "span",
      "sandbox-sideask-ephemeral-badge",
      t("sandbox.scene.sideAsk.badge"),
    );
    ephemeralBadge.title = t("sandbox.scene.sideAsk.badgeTitle");
    drawerTitleGroup.append(ephemeralBadge);

    const drawerActions = el("div", "sandbox-sideask-head-actions");
    const clearBtn = el("button", "sandbox-scene-ctrl", t("sandbox.scene.sideAsk.clear"));
    clearBtn.type = "button";
    const hideBtn = el("button", "sandbox-scene-ctrl", t("sandbox.scene.sideAsk.close"));
    hideBtn.type = "button";
    hideBtn.onclick = () => {
      state.sideAskOpen = false;
      notifySideAskListeners(state, "full");
    };
    drawerActions.append(clearBtn, hideBtn);
    drawerHead.append(drawerTitleGroup, drawerActions);

    const anchorBar = el("div", "sandbox-sideask-anchor");
    const anchorPrefix = el(
      "span",
      "sandbox-sideask-anchor-key",
      `${t("sandbox.scene.sideAsk.anchorPrefix")}：`,
    );
    const anchorVal = el("span", "sandbox-sideask-anchor-val");
    anchorBar.append(anchorPrefix, anchorVal);

    const messagesList = el("div", "sandbox-sideask-messages");
    const quickRow = el("div", "sandbox-sideask-quick");

    // Persistent composer so 60fps slider drags or tool updates never steal textarea focus.
    const composer = el("form", "sandbox-sideask-composer");
    const textarea = el("textarea", "sandbox-sideask-input");
    textarea.rows = 2;
    textarea.placeholder = t("sandbox.scene.sideAsk.placeholder");
    textarea.value = state.sideAskDraft;
    textarea.oninput = () => {
      state.sideAskDraft = textarea.value;
    };
    const submitBtn = el("button", "sandbox-sideask-submit", t("sandbox.scene.sideAsk.send"));
    submitBtn.type = "submit";
    const cancelBtn = el("button", "sandbox-sideask-cancel", t("sandbox.scene.sideAsk.cancel"));
    cancelBtn.type = "button";
    composer.append(textarea, submitBtn, cancelBtn);

    drawer.append(drawerHead, anchorBar, messagesList, quickRow, composer);
    root.append(drawer);

    const pendingExchange = () =>
      state.sideAskExchanges.find((ex) => ex.status === "pending") ?? null;

    const submitQuestion = (rawQuestion: string) => {
      const question = rawQuestion.trim();
      if (!question || pendingExchange()) return;
      const snapshot = buildSceneStepSnapshot(scene, state);
      const history: SideAskTurnPayload[] = state.sideAskExchanges
        .filter((ex) => ex.status === "completed" && ex.answer)
        .map((ex) => ({ question: ex.question, answer: ex.answer! }));

      const exchange: SideAskExchange = {
        id: `ex-${nextExchangeSeq++}`,
        focusLabel: snapshot.focusLabel,
        question,
        status: "pending",
      };
      state.sideAskExchanges.push(exchange);
      state.sideAskDraft = "";
      textarea.value = "";
      notifySideAskListeners(state, "full");

      const payload: SideAskRequestPayload = {
        sceneId: scene.scene_id,
        sceneTitle: spec.title,
        sceneKind: spec.kind,
        focusLabel: snapshot.focusLabel,
        stepContext: snapshot.stepContext,
        question,
        history,
      };

      void sideAskController
        .start(payload, {
          onToolStep: (tool, status) => {
            if (exchange.status !== "pending") return;
            exchange.toolStatus = status === "running" ? tool : undefined;
            notifySideAskListeners(state, "full");
          },
          onFinished: (res) => {
            exchange.status = res.outcome;
            exchange.answer = res.answer;
            exchange.error = res.error;
            exchange.toolStatus = undefined;
            exchange.askId = undefined;
            notifySideAskListeners(state, "full");
          },
        })
        .then((started) => {
          if (exchange.status === "pending") {
            exchange.askId = started.askId;
            notifySideAskListeners(state, "full");
          }
        })
        .catch((err) => {
          if (exchange.status === "pending") {
            exchange.status = "failed";
            exchange.error = err instanceof Error ? err.message : String(err);
            exchange.toolStatus = undefined;
            exchange.askId = undefined;
            notifySideAskListeners(state, "full");
          }
        });
    };

    composer.onsubmit = (event) => {
      event.preventDefault();
      submitQuestion(textarea.value);
    };
    textarea.onkeydown = (event) => {
      if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
        event.preventDefault();
        submitQuestion(textarea.value);
      }
    };
    cancelBtn.onclick = () => {
      const pending = pendingExchange();
      if (pending?.askId) {
        void sideAskController.cancel(pending.askId);
      }
    };
    clearBtn.onclick = () => {
      if (pendingExchange()) return;
      state.sideAskExchanges = [];
      notifySideAskListeners(state, "full");
    };

    const refreshAnchor = () => {
      const snapshot = buildSceneStepSnapshot(scene, state);
      anchorVal.textContent = snapshot.focusLabel;
    };

    const refreshSideAsk = (focusComposer = false) => {
      const pending = pendingExchange();
      const count = state.sideAskExchanges.length;
      if (sideAskToggleBtn) {
        const base = `✦ ${t("sandbox.scene.sideAsk.button")}`;
        sideAskToggleBtn.textContent = count > 0 ? `${base} (${count})` : base;
        sideAskToggleBtn.classList.toggle("is-active", state.sideAskOpen);
        sideAskToggleBtn.classList.toggle("is-busy", Boolean(pending));
        sideAskToggleBtn.setAttribute("aria-expanded", state.sideAskOpen ? "true" : "false");
      }

      drawer.hidden = !state.sideAskOpen;
      if (!state.sideAskOpen) return;

      const snapshot = buildSceneStepSnapshot(scene, state);
      anchorVal.textContent = snapshot.focusLabel;

      clearBtn.hidden = count === 0;
      clearBtn.disabled = Boolean(pending);

      if (textarea.value !== state.sideAskDraft && document.activeElement !== textarea) {
        textarea.value = state.sideAskDraft;
      }
      textarea.disabled = Boolean(pending);
      submitBtn.hidden = Boolean(pending);
      submitBtn.disabled = Boolean(pending);
      cancelBtn.hidden = !pending;
      cancelBtn.disabled = !pending?.askId;

      if (count === 0) {
        messagesList.replaceChildren(
          el("p", "sandbox-sideask-empty", t("sandbox.scene.sideAsk.emptyHint")),
        );
      } else {
        const items: HTMLElement[] = [];
        for (const ex of state.sideAskExchanges) {
          const item = el("div", `sandbox-sideask-exchange is-${ex.status}`);
          const qRow = el("div", "sandbox-sideask-q");
          qRow.append(
            el("span", "sandbox-sideask-q-anchor", ex.focusLabel),
            el("div", "sandbox-sideask-q-text", ex.question),
          );
          item.append(qRow);

          const aRow = el("div", "sandbox-sideask-a");
          if (ex.status === "pending") {
            const thinking = el(
              "div",
              "sandbox-sideask-thinking",
              ex.toolStatus
                ? t("sandbox.scene.sideAsk.toolRunning", { tool: ex.toolStatus })
                : t("sandbox.scene.sideAsk.thinking"),
            );
            aRow.append(thinking);
          } else if (ex.status === "completed" && ex.answer) {
            const md = el("div", "sandbox-sideask-answer markdown-body");
            md.innerHTML = renderBubbleHtml(ex.answer);
            aRow.append(md);
          } else if (ex.status === "cancelled") {
            aRow.append(
              el("div", "sandbox-sideask-status is-cancelled", t("sandbox.scene.sideAsk.cancelled")),
            );
          } else {
            aRow.append(
              el(
                "div",
                "sandbox-sideask-status is-failed",
                t("sandbox.scene.sideAsk.failed", { error: ex.error ?? "unknown error" }),
              ),
            );
          }
          item.append(aRow);
          items.push(item);
        }
        messagesList.replaceChildren(...items);
        messagesList.scrollTop = messagesList.scrollHeight;
      }

      const chips: HTMLElement[] = [];
      for (const promptText of snapshot.quickPrompts) {
        const chip = el("button", "sandbox-sideask-chip", promptText);
        chip.type = "button";
        chip.disabled = Boolean(pending);
        chip.onclick = () => submitQuestion(promptText);
        chips.push(chip);
      }
      quickRow.replaceChildren(...chips);

      if (focusComposer) {
        textarea.value = state.sideAskDraft;
        textarea.focus();
      }
    };

    const listener: SideAskListener = {
      host: drawer,
      wasConnected: drawer.isConnected,
      refresh: refreshSideAsk,
      refreshAnchor,
    };
    state.sideAskListeners.add(listener);
    refreshSideAsk(false);
  }

  // 4. Permanent assumptions & epistemic caveats footer
  const footer = el("footer", "sandbox-scene-footer");
  if (spec.assumptions_shown && spec.assumptions_shown.length > 0) {
    const aRow = el("div", "sandbox-scene-meta-line");
    aRow.append(
      el("span", "sandbox-scene-meta-key", `${t("sandbox.scene.assumptionsHeading")}：`),
      metaValue(spec.assumptions_shown),
    );
    footer.append(aRow);
  }
  const cRow = el("div", "sandbox-scene-meta-line is-caveat");
  cRow.append(
    el("span", "sandbox-scene-meta-key", `${t("sandbox.scene.caveatsHeading")}：`),
    metaValue(spec.caveats),
  );
  const idTag = el(
    "span",
    "sandbox-scene-id-tag",
    t("sandbox.scene.sceneLabel", { id: shortId(scene.scene_id, "mathscape:scene/") }),
  );
  idTag.title = scene.scene_id;
  footer.append(cRow, idTag);
  root.append(footer);

  return root;
}
