import { afterEach, describe, expect, it } from "vitest";

import {
  MATH_SCENE_ARTIFACT_SCHEMA,
  MATH_SCENE_IR_VERSION,
  buildSceneStepSnapshot,
  cellHighlightTone,
  isSceneGetTool,
  isSceneProposeTool,
  parseStoredMathScene,
  renderMathScenePlayer,
  resetSceneViewStates,
  resolveOrderedMatrices,
  type MathSceneSideAskController,
  type MatrixStepperBody,
  type SideAskHandlers,
  type SideAskRequestPayload,
  type StoredMathScene,
} from "../../src/sandbox/scene-card";
import { buildTurnProcess } from "../../src/sandbox/steps";

interface FakeEl {
  tagName: string;
  className: string;
  textContent: string;
  innerHTML: string;
  title: string;
  hidden?: boolean;
  isConnected?: boolean;
  rows?: number;
  placeholder?: string;
  scrollTop?: number;
  scrollHeight?: number;
  type?: string;
  min?: string;
  max?: string;
  step?: string;
  value?: string;
  disabled?: boolean;
  tabIndex?: number;
  dataset: Record<string, string>;
  children: FakeEl[];
  classList: { toggle: (cls: string, force?: boolean) => boolean };
  onclick?: ((ev?: { stopPropagation?: () => void }) => void) | null;
  oninput?: (() => void) | null;
  onsubmit?: ((ev: { preventDefault: () => void }) => void) | null;
  onkeydown?: ((ev: {
    key: string;
    shiftKey?: boolean;
    isComposing?: boolean;
    target?: unknown;
    preventDefault: () => void;
  }) => void) | null;
  focus: () => void;
  append: (...nodes: FakeEl[]) => void;
  replaceChildren: (...nodes: FakeEl[]) => void;
  setAttribute: (name: string, value: string) => void;
}

function createFakeDocument(): {
  activeElement: FakeEl | null;
  createElement: (tag: string) => FakeEl;
} {
  const doc: { activeElement: FakeEl | null; createElement: (tag: string) => FakeEl } = {
    activeElement: null,
    createElement: (tag: string): FakeEl => {
      const node: FakeEl = {
        tagName: tag.toUpperCase(),
        className: "",
        textContent: "",
        innerHTML: "",
        title: "",
        hidden: false,
        isConnected: false,
        scrollTop: 0,
        scrollHeight: 120,
        dataset: {},
        children: [],
        classList: {
          toggle(cls: string, force?: boolean) {
            const set = new Set(node.className.split(/\s+/).filter(Boolean));
            const next = force ?? !set.has(cls);
            if (next) set.add(cls);
            else set.delete(cls);
            node.className = [...set].join(" ");
            return next;
          },
        },
        focus() {
          doc.activeElement = node;
        },
        append(...nodes: FakeEl[]) {
          this.children.push(...nodes);
        },
        replaceChildren(...nodes: FakeEl[]) {
          this.children = [...nodes];
        },
        setAttribute() {},
      };
      return node;
    },
  };
  return doc;
}

function walk(node: FakeEl, visit: (el: FakeEl) => void): void {
  visit(node);
  for (const child of node.children) walk(child, visit);
}

function findByClass(root: FakeEl, cls: string): FakeEl[] {
  const hits: FakeEl[] = [];
  walk(root, (el) => {
    if (el.className.split(/\s+/).includes(cls)) hits.push(el);
  });
  return hits;
}

const SAMPLE_MATRIX_SPEC = {
  ir_version: MATH_SCENE_IR_VERSION,
  kind: "matrix_stepper" as const,
  title: "秩一投影 W'(α) = W - α v (v^T W) 逐列拆解",
  subtitle: "Weight-Space Programming · 零干扰演示",
  epistemic_status: "numeric_check" as const,
  assumptions_shown: ["v^T v = 1", "u ⊥ v"],
  caveats: ["有限维实例示意，非一般形式化证明。"],
  sage_receipt_ref: `mathscape:sage-receipt/${"b".repeat(64)}`,
  matrices: [
    {
      id: "vT",
      label: "v^\\top",
      role: "input" as const,
      rows: [
        [
          { latex: "\\frac{1}{3}", value: 0.333333 },
          { latex: "\\frac{2}{3}", value: 0.666667 },
        ],
      ],
    },
    {
      id: "W",
      label: "W",
      role: "input" as const,
      col_labels: ["w_1", "u"],
      rows: [
        [{ latex: "1" }, { latex: "2" }],
        [{ latex: "1" }, { latex: "-1", note: "u 与 v 正交分量" }],
      ],
    },
  ],
  steps: [
    {
      id: "step1",
      title: "先预测正交列变化",
      caption: "检验 $v^\\top u = 0$ 的效果。",
      predict: {
        prompt: "拖动 α 时第 2 列会改变吗？",
        choices: ["恒为 0 扰动", "随 α 放大"],
        reveal_note: "因为内积严格为 0。",
      },
      visible_matrices: ["vT", "W"],
      operators: ["\\cdot"],
      highlights: [
        { matrix_id: "vT", target: { scope: "row" as const, index: 0 }, tone: "primary" as const },
        { matrix_id: "W", target: { scope: "col" as const, index: 1 }, tone: "secondary" as const },
        { matrix_id: "W", target: { scope: "cell" as const, row: 1, col: 1 }, tone: "result" as const },
      ],
      formula_latex: "v^\\top u = 0",
      callouts: [{ label: "c_2", latex: "0", tone: "result" as const }],
      focus_matrix_id: "W",
    },
    {
      id: "step2",
      title: "结论步骤",
      caption: "完成两列对比。",
      visible_matrices: ["W"],
      highlights: [{ matrix_id: "W", target: { scope: "all" as const }, tone: "mute" as const }],
    },
  ],
};

const SAMPLE_SCENE: StoredMathScene = {
  schema_version: MATH_SCENE_ARTIFACT_SCHEMA,
  scene_id: `mathscape:scene/${"a".repeat(64)}`,
  spec: SAMPLE_MATRIX_SPEC,
  sage_receipt_provenance: {
    receipt_id: `mathscape:sage-receipt/${"b".repeat(64)}`,
    backend_kind: "sagemath",
    exactness: "exact_symbolic",
    version: "SageMath version 10.10",
    elapsed_ms: 42,
  },
  created_at: "2026-12-07T00:00:00Z",
};

const origDocument = (globalThis as { document?: unknown }).document;
afterEach(() => {
  resetSceneViewStates();
  if (origDocument === undefined) {
    delete (globalThis as { document?: unknown }).document;
  } else {
    (globalThis as { document?: unknown }).document = origDocument;
  }
});

describe("scene-card tool recognition, parsing, and highlight precedence", () => {
  it("recognizes Codex and OpenCode scene tool names", () => {
    expect(isSceneProposeTool("scene.propose")).toBe(true);
    expect(isSceneProposeTool("mcp__mathscape__scene_propose")).toBe(true);
    expect(isSceneProposeTool("sage.probe")).toBe(false);

    expect(isSceneGetTool("scene.get")).toBe(true);
    expect(isSceneGetTool("mathscape/scene.get")).toBe(true);
    expect(isSceneGetTool("scene.propose")).toBe(false);
  });

  it("unwraps StoredMathScene from direct, envelope, structuredContent, and content[] payloads", () => {
    expect(parseStoredMathScene(JSON.stringify(SAMPLE_SCENE))?.scene_id).toBe(
      SAMPLE_SCENE.scene_id,
    );
    expect(
      parseStoredMathScene(JSON.stringify({ status: "ok", scene: SAMPLE_SCENE }))?.spec.title,
    ).toBe(SAMPLE_SCENE.spec.title);
    expect(
      parseStoredMathScene(
        JSON.stringify({ structuredContent: { status: "ok", scene: SAMPLE_SCENE } }),
      )?.sage_receipt_provenance?.elapsed_ms,
    ).toBe(42);
    const unwrapped = parseStoredMathScene(
      JSON.stringify({
        content: [{ type: "text", text: JSON.stringify({ status: "ok", scene: SAMPLE_SCENE }) }],
      }),
    );
    expect((unwrapped?.spec as MatrixStepperBody | undefined)?.steps.length).toBe(2);
    expect(
      parseStoredMathScene(JSON.stringify({ status: "rejected", diagnostics: [] })),
    ).toBeNull();
  });

  it("applies cell > row/col > all highlight precedence", () => {
    const hls = SAMPLE_MATRIX_SPEC.steps[0].highlights!;
    expect(cellHighlightTone("W", 1, 1, hls)?.tone).toBe("result");
    expect(cellHighlightTone("W", 0, 1, hls)?.tone).toBe("secondary");
    expect(cellHighlightTone("W", 0, 0, hls)).toBeNull();
    expect(cellHighlightTone("vT", 0, 0, hls)?.tone).toBe("primary");
  });

  it("formats scene.propose step titles cleanly in buildTurnProcess", () => {
    const view = buildTurnProcess([
      {
        type: "tool_call",
        seq: 1,
        round_id: "r1",
        payload: {
          call_id: "c1",
          tool: "scene.propose",
          raw: { arguments: { scene: { title: "秩一投影步进" } } },
        },
      },
      {
        type: "tool_result",
        seq: 2,
        round_id: "r1",
        payload: {
          call_id: "c1",
          status: "ok",
          raw: { result: { status: "ok", scene: SAMPLE_SCENE } },
        },
      },
      { type: "turn_end", seq: 3, round_id: "r1", payload: { outcome: "completed" } },
    ]);
    expect(view.steps[0].title).toContain("秩一投影步进");
    expect(parseStoredMathScene(view.steps[0].rawOutput)?.scene_id).toBe(SAMPLE_SCENE.scene_id);
  });
});

describe("scene-card interactive player, predict gate, and XSS safety", () => {
  it("gates highlights and focal formula behind predict until revealed, then steps and inspects cell notes", () => {
    (globalThis as { document?: unknown }).document = createFakeDocument();
    let labOpenedAt: number | null = null;

    const card = renderMathScenePlayer(SAMPLE_SCENE, {
      mode: "inline",
      onOpenLab: (_scene, stepIndex) => {
        labOpenedAt = stepIndex;
      },
    }) as unknown as FakeEl;

    // Initially gated: no formula bar, no highlighted cells yet, predict box visible.
    expect(findByClass(card, "sandbox-scene-predict").length).toBe(1);
    expect(findByClass(card, "sandbox-scene-formula-bar").length).toBe(0);
    expect(findByClass(card, "hl-result").length).toBe(0);

    // Clicking a prediction choice reveals highlights, focal KaTeX formula, and reveal note.
    const choiceBtns = findByClass(card, "sandbox-scene-choice-btn");
    expect(choiceBtns.length).toBe(2);
    choiceBtns[0].onclick?.();

    expect(findByClass(card, "sandbox-scene-formula-bar").length).toBe(1);
    expect(findByClass(card, "hl-result").length).toBe(1);
    expect(findByClass(card, "sandbox-scene-predict-reveal-note").length).toBe(1);

    // Clicking a cell with a derivation note displays the cell note banner.
    const dottedCells = findByClass(card, "has-note");
    expect(dottedCells.length).toBe(1);
    dottedCells[0].onclick?.();
    const noteBoxes = findByClass(card, "sandbox-scene-cell-note-box");
    expect(noteBoxes.length).toBe(1);

    // Clicking "Next" advances to step 2 (only matrix W visible) and Open in Lab reports step index 1.
    const nextBtn = findByClass(card, "sandbox-scene-ctrl").find((btn) =>
      btn.className.includes("is-primary"),
    );
    nextBtn?.onclick?.();
    expect(findByClass(card, "sandbox-scene-matrix").length).toBe(1);
    findByClass(card, "sandbox-scene-lab-btn")[0].onclick?.();
    expect(labOpenedAt).toBe(1);
  });

  it("preserves visible_matrices left-to-right order and renders inter-matrix operators", () => {
    (globalThis as { document?: unknown }).document = createFakeDocument();
    // Reverse declaration order (W before vT) to simulate left-multiplication order differing from matrices[].
    const ordered = resolveOrderedMatrices(SAMPLE_MATRIX_SPEC.matrices, ["W", "vT"]);
    expect(ordered.map((m) => m.id)).toEqual(["W", "vT"]);

    const custom: StoredMathScene = {
      ...SAMPLE_SCENE,
      scene_id: `mathscape:scene/${"d".repeat(64)}`,
      spec: {
        ...SAMPLE_MATRIX_SPEC,
        steps: [
          {
            id: "left_mul",
            title: "左乘顺序",
            caption: "验证 $W \\times v^\\top$",
            visible_matrices: ["W", "vT"],
            operators: ["×"],
            highlights: [],
          },
        ],
      },
    };
    const card = renderMathScenePlayer(custom) as unknown as FakeEl;
    const matrixEls = findByClass(card, "sandbox-scene-matrix");
    expect(matrixEls.map((m) => m.dataset.matrixId)).toEqual(["W", "vT"]);
    const ops = findByClass(card, "sandbox-scene-operator");
    expect(ops.length).toBe(1);
    expect(ops[0].innerHTML).toContain("katex");
  });

  it("parses and renders vector_space_3d with predict gate, slider/stop updates, and composite two-pane layout", async () => {
    (globalThis as { document?: unknown }).document = createFakeDocument();
    const v3dScene: StoredMathScene = {
      schema_version: MATH_SCENE_ARTIFACT_SCHEMA,
      scene_id: `mathscape:scene/${"e".repeat(64)}`,
      spec: {
        ir_version: MATH_SCENE_IR_VERSION,
        kind: "vector_space_3d",
        title: "广义投影 3D 轨线",
        epistemic_status: "numeric_check",
        caveats: ["仅展示 ℝ³ 实例，非一般证明。"],
        predict: {
          prompt: "把 $\\alpha$ 调到 1 时，$v^\\top w'(\\alpha)$ 等于多少？",
          choices: ["0（落入安全平面）", "1（不变）"],
          reveal_note: "正交投影正好消去沿 $v$ 的分量。",
        },
        params: [
          {
            id: "alpha",
            label: "\\alpha",
            min: 0,
            max: 6,
            step: 0.1,
            default: 0,
            stops: [
              { value: 1, label: "正交投影" },
              { value: 6, label: "强制动" },
            ],
          },
        ],
        planes: [{ id: "p", label: "v^\\perp", normal: [1 / 3, 2 / 3, 2 / 3] }],
        vectors: [
          {
            id: "w_alpha",
            label: "w'(\\alpha)",
            base: [1, 1, 0],
            terms: [{ param_id: "alpha", delta: [-1 / 3, -2 / 3, -2 / 3] }],
            show_trail: true,
            note: "沿 $v$ 方向线性滑动",
          },
        ],
        readouts: [{ label: "v^\\top w'(\\alpha)", base: 1, terms: [{ param_id: "alpha", coeff: -1 }] }],
      },
      created_at: "2026-12-07T00:00:00Z",
    };

    expect(parseStoredMathScene(JSON.stringify({ status: "ok", scene: v3dScene }))?.spec.kind).toBe(
      "vector_space_3d",
    );

    const observedParams: Array<Record<string, number>> = [];
    const card = renderMathScenePlayer(v3dScene, {
      load3dViewport: async () => ({
        mountVectorSpace3dViewport: (_host, _body, initial) => {
          observedParams.push({ ...initial });
          return {
            updateParams: (vals) => observedParams.push({ ...vals }),
            resetCamera: () => {},
            dispose: () => {},
          };
        },
      }),
    }) as unknown as FakeEl;

    // Wait one microtask for lazy viewport loader.
    await Promise.resolve();

    // Slider starts locked behind predict gate.
    expect(findByClass(card, "sandbox-3d-slider")[0].disabled).toBe(true);
    expect(findByClass(card, "sandbox-3d-readout-val")[0].textContent).toBe("1");

    // Pick a prediction => unlocks slider and stops.
    findByClass(card, "sandbox-scene-choice-btn")[0].onclick?.();
    const slider = findByClass(card, "sandbox-3d-slider")[0];
    expect(slider.disabled).toBe(false);

    // Click landmark stop 6 => updates live readout to -5 and forwards params to 3D handle.
    const stopBtns = findByClass(card, "sandbox-3d-stop-btn");
    stopBtns[1].onclick?.();
    expect(findByClass(card, "sandbox-3d-readout-val")[0].textContent).toBe("-5");
    expect(observedParams[observedParams.length - 1].alpha).toBe(6);

    // Composite two-pane scene parses and mounts both panes.
    const compositeScene: StoredMathScene = {
      schema_version: MATH_SCENE_ARTIFACT_SCHEMA,
      scene_id: `mathscape:scene/${"f".repeat(64)}`,
      spec: {
        ir_version: MATH_SCENE_IR_VERSION,
        kind: "composite",
        title: "实验 1 双视角",
        epistemic_status: "numeric_check",
        caveats: ["实例演示。"],
        layout: "split_horizontal",
        panels: [
          {
            id: "alg",
            title: "矩阵步进",
            kind: "matrix_stepper",
            matrices: SAMPLE_SCENE.spec.kind === "matrix_stepper" ? SAMPLE_SCENE.spec.matrices : [],
            steps: SAMPLE_SCENE.spec.kind === "matrix_stepper" ? SAMPLE_SCENE.spec.steps : [],
          },
          {
            id: "geo",
            title: "3D 子空间",
            kind: "vector_space_3d",
            vectors: [{ id: "v", label: "v", base: [1, 0, 0] }],
          },
        ],
      },
      created_at: "2026-12-07T00:00:00Z",
    };
    expect(parseStoredMathScene(JSON.stringify(compositeScene))?.spec.kind).toBe("composite");
    const compCard = renderMathScenePlayer(compositeScene, {
      mode: "lab",
      load3dViewport: async () => ({
        mountVectorSpace3dViewport: () => ({
          updateParams: () => {},
          resetCamera: () => {},
          dispose: () => {},
        }),
      }),
    }) as unknown as FakeEl;
    expect(findByClass(compCard, "sandbox-scene-composite-pane").length).toBe(2);
  });

  it("renders inline LaTeX in the assumptions and caveats footer", () => {
    (globalThis as { document?: unknown }).document = createFakeDocument();
    const card = renderMathScenePlayer({
      ...SAMPLE_SCENE,
      spec: {
        ...SAMPLE_MATRIX_SPEC,
        assumptions_shown: ["$u$ 是单位向量", "在 $\\mathbb Q(\\sqrt3)$ 上精确计算"],
        caveats: ["$\\alpha=6$ 的端点含 $\\sqrt3$"],
      },
    }) as unknown as FakeEl;
    const values = findByClass(card, "sandbox-scene-meta-val");
    expect(values).toHaveLength(2);
    for (const value of values) {
      expect(value.innerHTML).toContain("katex");
      expect(value.innerHTML).not.toContain("$");
    }
    expect(values[0].innerHTML).toContain("；");
  });

  it("keeps untrusted strings out of innerHTML while rendering KaTeX safely", () => {
    (globalThis as { document?: unknown }).document = createFakeDocument();
    const hostile: StoredMathScene = {
      ...SAMPLE_SCENE,
      scene_id: `mathscape:scene/${"c".repeat(64)}`,
      spec: {
        ...SAMPLE_MATRIX_SPEC,
        title: "<script>alert(1)</script>",
        caveats: ["<img src=x onerror=alert(2)>"],
        steps: [
          {
            id: "s0",
            title: "<b>step</b>",
            caption: "plain <i>text</i> and $x^2$",
            visible_matrices: ["W"],
            highlights: [],
          },
        ],
      },
    };
    const card = renderMathScenePlayer(hostile) as unknown as FakeEl;
    const htmlParts: string[] = [];
    const textParts: string[] = [];
    walk(card, (node) => {
      if (node.innerHTML) htmlParts.push(node.innerHTML);
      if (node.textContent) textParts.push(node.textContent);
    });
    expect(htmlParts.some((h) => h.includes("katex"))).toBe(true);
    const joinedHtml = htmlParts.join("\n");
    expect(joinedHtml).not.toContain("<script>");
    expect(joinedHtml).not.toContain("<img ");
    expect(joinedHtml).not.toContain("<b>step</b>");
    expect(textParts.join("\n")).toContain("计算检验 · 非形式证明");
  });

  it("supports ephemeral Side-Ask drawer: live anchor sync, cell deep-link, tool progress, KaTeX answer, multi-turn history, cancel, and Lab sync", async () => {
    (globalThis as { document?: unknown }).document = createFakeDocument();

    const startedRequests: SideAskRequestPayload[] = [];
    const activeHandlers = new Map<string, SideAskHandlers>();
    const cancelledIds: string[] = [];
    let seq = 0;

    const controller: MathSceneSideAskController = {
      async start(request, handlers) {
        seq += 1;
        const askId = `side-mock-${seq}`;
        startedRequests.push(request);
        activeHandlers.set(askId, handlers);
        return { askId, backend: "codex" };
      },
      async cancel(askId) {
        cancelledIds.push(askId);
        activeHandlers.get(askId)?.onFinished({ outcome: "cancelled" });
        activeHandlers.delete(askId);
        return true;
      },
    };

    const inlineCard = renderMathScenePlayer(SAMPLE_SCENE, {
      mode: "inline",
      sideAsk: controller,
    }) as unknown as FakeEl;

    // Drawer starts hidden; clicking toggle opens it with live step 1 anchor.
    const drawer = findByClass(inlineCard, "sandbox-sideask-drawer")[0];
    expect(drawer.hidden).toBe(true);
    findByClass(inlineCard, "sandbox-scene-sideask-btn")[0].onclick?.();
    expect(drawer.hidden).toBe(false);
    expect(findByClass(inlineCard, "sandbox-sideask-ephemeral-badge")[0].textContent).toBe("不入主线");
    expect(findByClass(inlineCard, "sandbox-sideask-anchor-val")[0].textContent).toContain("第 1 / 2 步");

    // Reveal step 1 and click dotted cell => clicking "追问这个元素 →" pre-fills the composer.
    findByClass(inlineCard, "sandbox-scene-choice-btn")[0].onclick?.();
    findByClass(inlineCard, "has-note")[0].onclick?.();
    const askCellBtn = findByClass(inlineCard, "sandbox-scene-note-ask-btn")[0];
    expect(askCellBtn).toBeTruthy();
    askCellBtn.onclick?.();
    const input = findByClass(inlineCard, "sandbox-sideask-input")[0];
    expect(input.value).toContain("(2, 2)");

    // ArrowRight inside the textarea must NOT hijack keyboard stepping!
    inlineCard.onkeydown?.({
      key: "ArrowRight",
      target: input,
      preventDefault: () => {},
    });
    expect(findByClass(inlineCard, "sandbox-sideask-anchor-val")[0].textContent).toContain("第 1 / 2 步");

    // Submit the pre-filled cell question.
    findByClass(inlineCard, "sandbox-sideask-composer")[0].onsubmit?.({ preventDefault: () => {} });
    await Promise.resolve();
    expect(startedRequests.length).toBe(1);
    expect(startedRequests[0].sceneId).toBe(SAMPLE_SCENE.scene_id);
    expect(startedRequests[0].stepContext).toContain("Selected cell note");
    expect(startedRequests[0].history).toEqual([]);

    // Emit read-only tool progress then completed KaTeX answer.
    activeHandlers.get("side-mock-1")?.onToolStep?.("sage.probe", "running");
    expect(findByClass(inlineCard, "sandbox-sideask-thinking")[0].textContent).toContain("sage.probe");
    activeHandlers.get("side-mock-1")?.onFinished({
      outcome: "completed",
      answer: "因为 $v^\\top u = 0$，所以投影对该列零干扰。",
    });
    const answers = findByClass(inlineCard, "sandbox-sideask-answer");
    expect(answers.length).toBe(1);
    expect(answers[0].innerHTML).toContain("katex");

    // Advance to step 2 => anchor pill updates live to Step 2.
    const nextBtn = findByClass(inlineCard, "sandbox-scene-ctrl").find((b) =>
      b.className.includes("is-primary"),
    );
    nextBtn?.onclick?.();
    expect(findByClass(inlineCard, "sandbox-sideask-anchor-val")[0].textContent).toContain("第 2 / 2 步");

    // Second follow-up via quick chip passes the completed first Q&A as ephemeral history, then cancel works.
    findByClass(inlineCard, "sandbox-sideask-chip")[0].onclick?.();
    await Promise.resolve();
    expect(startedRequests.length).toBe(2);
    expect(startedRequests[1].focusLabel).toContain("第 2 / 2 步");
    expect(startedRequests[1].history).toEqual([
      {
        question: startedRequests[0].question,
        answer: "因为 $v^\\top u = 0$，所以投影对该列零干扰。",
      },
    ]);

    findByClass(inlineCard, "sandbox-sideask-cancel")[0].onclick?.();
    await Promise.resolve();
    expect(cancelledIds).toEqual(["side-mock-2"]);
    expect(findByClass(inlineCard, "sandbox-sideask-status")[0].textContent).toContain("已取消");

    // Opening the same scene in Lab mode preserves open drawer and exchanges!
    const labCard = renderMathScenePlayer(SAMPLE_SCENE, {
      mode: "lab",
      sideAsk: controller,
    }) as unknown as FakeEl;
    expect(findByClass(labCard, "sandbox-sideask-drawer")[0].hidden).toBe(false);
    expect(findByClass(labCard, "sandbox-sideask-exchange").length).toBe(2);
  });

  it("serializes composite scene snapshots with both matrix step and live 3D parameter coordinates", () => {
    const compositeScene: StoredMathScene = {
      schema_version: MATH_SCENE_ARTIFACT_SCHEMA,
      scene_id: `mathscape:scene/${"9".repeat(64)}`,
      spec: {
        ir_version: MATH_SCENE_IR_VERSION,
        kind: "composite",
        title: "双栏投影对照",
        epistemic_status: "numeric_check",
        caveats: ["有限维实例。"],
        panels: [
          {
            id: "alg",
            title: "矩阵步进",
            kind: "matrix_stepper",
            matrices: SAMPLE_MATRIX_SPEC.matrices,
            steps: SAMPLE_MATRIX_SPEC.steps,
          },
          {
            id: "geo",
            title: "3D 子空间",
            kind: "vector_space_3d",
            params: [{ id: "alpha", label: "\\alpha", min: 0, max: 6, step: 0.5, default: 0 }],
            vectors: [
              {
                id: "w_alpha",
                label: "w'(\\alpha)",
                base: [1, 0, 0],
                terms: [{ param_id: "alpha", delta: [0, 1, 0] }],
              },
            ],
            readouts: [{ label: "v^\\top w'", base: 2, terms: [{ param_id: "alpha", coeff: -1 }] }],
          },
        ],
      },
      created_at: "2026-12-08T00:00:00Z",
    };

    const snap = buildSceneStepSnapshot(compositeScene, {
      stepIndex: 1,
      pickedChoices: new Map(),
      selectedNote: null,
      paramValuesByKey: new Map([["panel:geo", { alpha: 3 }]]),
      selected3dNoteByKey: new Map(),
    });
    expect(snap.focusLabel).toContain("第 2 / 2 步");
    expect(snap.focusLabel).toContain("\\alpha = 3");
    expect(snap.stepContext).toContain("tip=(1, 3, 0)");
    expect(snap.stepContext).toContain("v^\\top w' = -1");
    expect(snap.quickPrompts.length).toBeGreaterThanOrEqual(2);
  });
});
