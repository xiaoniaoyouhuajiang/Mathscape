/**
 * Declarative Math Scene player (`matrix_stepper`, Proposal 1 Slice 2a) for
 * Xiao-Pi's dialogue stream and the PC-side Xiao-Pi Math Lab overlay.
 *
 * Security & epistemic guarantees:
 * - Zero `eval` or arbitrary JS/HTML injection: every text field goes through
 *   `textContent` / `createTextNode`; KaTeX uses `{ throwOnError: false, trust: false }`.
 * - Permanently displays the scene's `epistemic_status` ("not a formal proof")
 *   and mandatory `caveats`, plus verified `SageProbeReceipt` provenance when bound.
 * - First-class "Predict before Reveal" gate whenever a step provides `predict`.
 */
import katex from "katex";
import { t, type MessageKey } from "../i18n";
import type { SageBackendKind, SageExactness } from "./sage-card";

export const MATH_SCENE_ARTIFACT_SCHEMA = "math_scene_artifact v0";
export const MATH_SCENE_IR_VERSION = "math_scene_ir v0";

export type SceneEpistemicStatus = "illustration" | "numeric_check" | "sourced_figure";
export type MatrixRole = "input" | "intermediate" | "output";
export type HighlightTone = "primary" | "secondary" | "result" | "warn" | "mute";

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

export interface MathSceneSpec {
  ir_version: string;
  kind: "matrix_stepper";
  title: string;
  subtitle?: string | null;
  illustrates?: string[];
  epistemic_status: SceneEpistemicStatus;
  assumptions_shown?: string[];
  caveats: string[];
  sage_receipt_ref?: string | null;
  matrices: NamedMatrix[];
  steps: MatrixStep[];
}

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

interface SceneViewState {
  stepIndex: number;
  revealedSteps: Set<string>;
  pickedChoices: Map<string, string>;
  selectedNote: { matrixLabel: string; row: number; col: number; note: string } | null;
}

const persistedViewStates = new Map<string, SceneViewState>();

function getViewState(sceneId: string, initialStep?: number): SceneViewState {
  let state = persistedViewStates.get(sceneId);
  if (!state) {
    state = {
      stepIndex: initialStep ?? 0,
      revealedSteps: new Set(),
      pickedChoices: new Map(),
      selectedNote: null,
    };
    persistedViewStates.set(sceneId, state);
  } else if (typeof initialStep === "number") {
    state.stepIndex = initialStep;
  }
  return state;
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

function isStoredSceneObject(value: unknown): value is StoredMathScene {
  const rec = asRecord(value);
  if (!rec) return false;
  if (rec.schema_version !== MATH_SCENE_ARTIFACT_SCHEMA) return false;
  if (typeof rec.scene_id !== "string" || !rec.scene_id) return false;
  const spec = asRecord(rec.spec);
  if (!spec || spec.kind !== "matrix_stepper") return false;
  if (!Array.isArray(spec.matrices) || !Array.isArray(spec.steps)) return false;
  return true;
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

export interface RenderMathSceneOptions {
  mode?: "inline" | "lab";
  initialStepIndex?: number;
  onOpenLab?: (scene: StoredMathScene, currentStepIndex: number) => void;
}

/**
 * Renders an interactive `matrix_stepper` Math Scene player.
 */
export function renderMathScenePlayer(
  scene: StoredMathScene,
  options: RenderMathSceneOptions = {},
): HTMLElement {
  const mode = options.mode ?? "inline";
  const spec = scene.spec;
  const totalSteps = Math.max(1, spec.steps.length);
  const state = getViewState(scene.scene_id, options.initialStepIndex);
  state.stepIndex = Math.max(0, Math.min(totalSteps - 1, state.stepIndex));

  const root = el("section", `sandbox-scene-card is-${mode}`);
  root.dataset.sceneId = scene.scene_id;
  root.tabIndex = 0;

  let playTimer: ReturnType<typeof setInterval> | null = null;
  const stopAutoPlay = () => {
    if (playTimer !== null) {
      clearInterval(playTimer);
      playTimer = null;
    }
  };

  const render = () => {
    const step = spec.steps[state.stepIndex] ?? spec.steps[0];
    const hasPredict = Boolean(step.predict && step.predict.prompt.trim());
    const revealed = !hasPredict || state.revealedSteps.has(step.id);
    const pickedChoice = state.pickedChoices.get(step.id) ?? null;

    const children: HTMLElement[] = [];

    // 1. Header: title + epistemic badge + Sage provenance + Open in Lab button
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
    if (mode === "inline" && options.onOpenLab) {
      const openLabBtn = el("button", "sandbox-scene-lab-btn", `⤢ ${t("sandbox.scene.openLab")}`);
      openLabBtn.type = "button";
      openLabBtn.onclick = () => {
        stopAutoPlay();
        options.onOpenLab?.(scene, state.stepIndex);
      };
      headActions.append(openLabBtn);
    }
    header.append(titleWrap, headActions);
    children.push(header);

    // Optional SageMath receipt provenance strip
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
      children.push(provLine);
    }

    // 2. Step navigation bar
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
        const curStep = spec.steps[state.stepIndex];
        if (curStep?.predict && !state.revealedSteps.has(curStep.id)) {
          // Pause automatically on prediction gates so the learner thinks first.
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
          `sandbox-scene-dot${i === state.stepIndex ? " is-current" : ""}${spec.steps[i].predict ? " has-predict" : ""}`,
          "",
        );
        dot.type = "button";
        dot.title = spec.steps[i].title;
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
    children.push(nav);

    // 3. Caption
    if (step.caption.trim()) {
      const cap = el("p", "sandbox-scene-caption");
      appendInlineMathText(cap, step.caption);
      children.push(cap);
    }

    // 4. Active cognition "Predict before Reveal" gate
    if (hasPredict && step.predict) {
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
      appendInlineMathText(promptP, step.predict.prompt);
      predBox.append(promptP);

      if (!revealed) {
        const choiceRow = el("div", "sandbox-scene-predict-choices");
        for (const choice of step.predict.choices ?? []) {
          const btn = el("button", "sandbox-scene-choice-btn", choice);
          btn.type = "button";
          btn.onclick = () => {
            state.pickedChoices.set(step.id, choice);
            state.revealedSteps.add(step.id);
            render();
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
          state.revealedSteps.add(step.id);
          render();
        };
        choiceRow.append(revealBtn);
        predBox.append(choiceRow);
      } else if (step.predict.reveal_note) {
        const noteP = el("p", "sandbox-scene-predict-reveal-note");
        appendInlineMathText(noteP, step.predict.reveal_note);
        predBox.append(noteP);
      }
      children.push(predBox);
    }

    // 5. Focal KaTeX equation & callouts (revealed after prediction gate)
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
          const badge = el(
            "span",
            `sandbox-scene-callout tone-${callout.tone ?? "primary"}`,
          );
          badge.append(el("span", "sandbox-scene-callout-label", `${callout.label} = `));
          const valSpan = el("span", "sandbox-scene-callout-math");
          valSpan.innerHTML = renderKatexHtml(callout.latex, false);
          badge.append(valSpan);
          calloutRow.append(badge);
        }
        formulaBar.append(calloutRow);
      }
      children.push(formulaBar);
    }

    // 6. Manim-style Matrix Stage (preserves exact left-to-right order of `visible_matrices`)
    const matricesToShow = resolveOrderedMatrices(spec.matrices, step.visible_matrices);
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

      // Optional inter-matrix operator glyph (`×`, `·`, `=`, `+`, `-`, `→`).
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
    children.push(stage);

    // 7. Click-to-inspect cell derivation note banner
    if (state.selectedNote) {
      const noteBox = el("div", "sandbox-scene-cell-note-box");
      noteBox.append(
        el(
          "strong",
          "sandbox-scene-cell-note-title",
          `${t("sandbox.scene.cellNoteHeading")} (${state.selectedNote.row}, ${state.selectedNote.col})`,
        ),
      );
      const noteBody = el("span", "sandbox-scene-cell-note-body");
      appendInlineMathText(noteBody, state.selectedNote.note);
      noteBox.append(noteBody);
      children.push(noteBox);
    } else if (hasAnyCellNote) {
      children.push(el("div", "sandbox-scene-cell-note-hint", t("sandbox.scene.cellNoteHint")));
    }

    // 8. Permanent assumptions & epistemic caveats footer
    const footer = el("footer", "sandbox-scene-footer");
    if (spec.assumptions_shown && spec.assumptions_shown.length > 0) {
      const aRow = el("div", "sandbox-scene-meta-line");
      aRow.append(
        el("span", "sandbox-scene-meta-key", `${t("sandbox.scene.assumptionsHeading")}：`),
        el("span", "sandbox-scene-meta-val", spec.assumptions_shown.join("；")),
      );
      footer.append(aRow);
    }
    const cRow = el("div", "sandbox-scene-meta-line is-caveat");
    cRow.append(
      el("span", "sandbox-scene-meta-key", `${t("sandbox.scene.caveatsHeading")}：`),
      el("span", "sandbox-scene-meta-val", spec.caveats.join("；")),
    );
    const idTag = el(
      "span",
      "sandbox-scene-id-tag",
      t("sandbox.scene.sceneLabel", { id: shortId(scene.scene_id, "mathscape:scene/") }),
    );
    idTag.title = scene.scene_id;
    footer.append(cRow, idTag);
    children.push(footer);

    root.replaceChildren(...children);
  };

  root.onkeydown = (event: KeyboardEvent) => {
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

  render();
  return root;
}
