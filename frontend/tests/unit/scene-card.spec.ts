import { afterEach, describe, expect, it } from "vitest";

import {
  MATH_SCENE_ARTIFACT_SCHEMA,
  MATH_SCENE_IR_VERSION,
  cellHighlightTone,
  isSceneGetTool,
  isSceneProposeTool,
  parseStoredMathScene,
  renderMathScenePlayer,
  resetSceneViewStates,
  resolveOrderedMatrices,
  type StoredMathScene,
} from "../../src/sandbox/scene-card";
import { buildTurnProcess } from "../../src/sandbox/steps";

interface FakeEl {
  tagName: string;
  className: string;
  textContent: string;
  innerHTML: string;
  title: string;
  type?: string;
  disabled?: boolean;
  tabIndex?: number;
  dataset: Record<string, string>;
  children: FakeEl[];
  onclick?: ((ev?: { stopPropagation?: () => void }) => void) | null;
  onkeydown?: ((ev: { key: string; preventDefault: () => void }) => void) | null;
  append: (...nodes: FakeEl[]) => void;
  replaceChildren: (...nodes: FakeEl[]) => void;
  setAttribute: (name: string, value: string) => void;
}

function createFakeDocument(): { createElement: (tag: string) => FakeEl } {
  const make = (tag: string): FakeEl => ({
    tagName: tag.toUpperCase(),
    className: "",
    textContent: "",
    innerHTML: "",
    title: "",
    dataset: {},
    children: [],
    append(...nodes: FakeEl[]) {
      this.children.push(...nodes);
    },
    replaceChildren(...nodes: FakeEl[]) {
      this.children = [...nodes];
    },
    setAttribute() {},
  });
  return { createElement: make };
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

const SAMPLE_SCENE: StoredMathScene = {
  schema_version: MATH_SCENE_ARTIFACT_SCHEMA,
  scene_id: `mathscape:scene/${"a".repeat(64)}`,
  spec: {
    ir_version: MATH_SCENE_IR_VERSION,
    kind: "matrix_stepper",
    title: "秩一投影 W'(α) = W - α v (v^T W) 逐列拆解",
    subtitle: "Weight-Space Programming · 零干扰演示",
    epistemic_status: "numeric_check",
    assumptions_shown: ["v^T v = 1", "u ⊥ v"],
    caveats: ["有限维实例示意，非一般形式化证明。"],
    sage_receipt_ref: `mathscape:sage-receipt/${"b".repeat(64)}`,
    matrices: [
      {
        id: "vT",
        label: "v^\\top",
        role: "input",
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
        role: "input",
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
          { matrix_id: "vT", target: { scope: "row", index: 0 }, tone: "primary" },
          { matrix_id: "W", target: { scope: "col", index: 1 }, tone: "secondary" },
          { matrix_id: "W", target: { scope: "cell", row: 1, col: 1 }, tone: "result" },
        ],
        formula_latex: "v^\\top u = 0",
        callouts: [{ label: "c_2", latex: "0", tone: "result" }],
        focus_matrix_id: "W",
      },
      {
        id: "step2",
        title: "结论步骤",
        caption: "完成两列对比。",
        visible_matrices: ["W"],
        highlights: [{ matrix_id: "W", target: { scope: "all" }, tone: "mute" }],
      },
    ],
  },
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
    expect(
      parseStoredMathScene(
        JSON.stringify({
          content: [{ type: "text", text: JSON.stringify({ status: "ok", scene: SAMPLE_SCENE }) }],
        }),
      )?.spec.steps.length,
    ).toBe(2);
    expect(
      parseStoredMathScene(JSON.stringify({ status: "rejected", diagnostics: [] })),
    ).toBeNull();
  });

  it("applies cell > row/col > all highlight precedence", () => {
    const hls = SAMPLE_SCENE.spec.steps[0].highlights!;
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
    const ordered = resolveOrderedMatrices(SAMPLE_SCENE.spec.matrices, ["W", "vT"]);
    expect(ordered.map((m) => m.id)).toEqual(["W", "vT"]);

    const custom: StoredMathScene = {
      ...SAMPLE_SCENE,
      scene_id: `mathscape:scene/${"d".repeat(64)}`,
      spec: {
        ...SAMPLE_SCENE.spec,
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

  it("keeps untrusted strings out of innerHTML while rendering KaTeX safely", () => {
    (globalThis as { document?: unknown }).document = createFakeDocument();
    const hostile: StoredMathScene = {
      ...SAMPLE_SCENE,
      scene_id: `mathscape:scene/${"c".repeat(64)}`,
      spec: {
        ...SAMPLE_SCENE.spec,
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
});
