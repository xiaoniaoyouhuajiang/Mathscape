import { afterEach, describe, expect, it, vi } from "vitest";
import { buildTurnProcess } from "../../src/sandbox/steps";
import {
  SKETCH_ARTIFACT_SCHEMA,
  SKETCH_INLINE_MAX_HEIGHT,
  SKETCH_INLINE_MIN_HEIGHT,
  buildSketchSrcdoc,
  isSketchGetTool,
  isSketchProposeTool,
  normalizeSketchFragment,
  parseStoredMathSketch,
  renderSketchCard,
  resetSketchCardStates,
  type StoredMathSketch,
} from "../../src/sandbox/sketch-card";

interface FakeEl {
  tagName: string;
  className: string;
  textContent: string;
  innerHTML: string;
  title: string;
  srcdoc: string;
  hidden: boolean;
  isConnected: boolean;
  tabIndex?: number;
  type?: string;
  dataset: Record<string, string>;
  attrs: Record<string, string>;
  style: Record<string, string>;
  children: FakeEl[];
  contentWindow?: unknown;
  onclick?: (() => void) | null;
  append: (...nodes: Array<FakeEl | string>) => void;
  setAttribute: (name: string, value: string) => void;
  getAttribute: (name: string) => string | null;
}

function makeFakeEl(tag: string): FakeEl {
  const node: FakeEl = {
    tagName: tag.toUpperCase(),
    className: "",
    textContent: "",
    innerHTML: "",
    title: "",
    srcdoc: "",
    hidden: false,
    isConnected: true,
    dataset: {},
    attrs: {},
    style: {},
    children: [],
    append(...nodes) {
      for (const n of nodes) {
        if (typeof n === "string") {
          node.children.push({ ...makeFakeEl("#text"), textContent: n });
        } else if (n.tagName === "#FRAGMENT") {
          node.children.push(...n.children);
        } else {
          node.children.push(n);
        }
      }
    },
    setAttribute(name, value) {
      node.attrs[name] = value;
    },
    getAttribute(name) {
      return name in node.attrs ? node.attrs[name] : null;
    },
  };
  return node;
}

function collectText(node: FakeEl): string {
  return (node.textContent || "") + node.children.map(collectText).join("");
}

function findByClass(root: FakeEl, cls: string): FakeEl[] {
  const hits: FakeEl[] = [];
  const visit = (n: FakeEl) => {
    if (n.className.split(/\s+/).includes(cls)) hits.push(n);
    for (const c of n.children) visit(c);
  };
  visit(root);
  return hits;
}

function installFakeDom(theme = "parchment"): {
  dispatchMessage: (event: { source: unknown; data: unknown }) => void;
  restore: () => void;
} {
  const listeners: Array<(ev: unknown) => void> = [];
  const docEl = makeFakeEl("html");
  docEl.setAttribute("data-theme", theme);

  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;

  (globalThis as unknown as { document: unknown }).document = {
    documentElement: docEl,
    createElement: (tag: string) => makeFakeEl(tag),
    createDocumentFragment: () => makeFakeEl("#fragment"),
    createTextNode: (text: string) => ({ ...makeFakeEl("#text"), textContent: text }),
  };
  (globalThis as unknown as { window: unknown }).window = {
    addEventListener: (type: string, fn: (ev: unknown) => void) => {
      if (type === "message") listeners.push(fn);
    },
  };

  return {
    dispatchMessage(event) {
      for (const fn of listeners) fn(event);
    },
    restore() {
      (globalThis as unknown as { document: unknown }).document = prevDoc;
      (globalThis as unknown as { window: unknown }).window = prevWin;
      resetSketchCardStates();
    },
  };
}

const SAMPLE_SKETCH: StoredMathSketch = {
  schema_version: SKETCH_ARTIFACT_SCHEMA,
  sketch_id: `mathscape:sketch/${"a".repeat(64)}`,
  spec: {
    title: "Astra MLP 二分图 ↔ $W_{\\text{down}}$ 矩阵列 ↔ 残差流",
    summary: "点击神经元或拖动 $a_j$ 观察二分图红线束与矩阵第 $j$ 列同步高亮。",
    html: `<div class="ms-grid-2">
  <div class="ms-card"><div id="eq" data-tex="h_{16} = \\sum_j a_j w_j"></div></div>
  <div class="ms-card"><input id="aj" class="ms-slider" type="range" value="1" /></div>
</div>
<script>const v = 1;</script>`,
    epistemic_status: "illustration",
    caveats: ["本图解为 3 维微型结构示意，仅建立空间同构直觉，非形式证明。"],
    illustrates: ["mathscape:semantic/mlp-down-proj"],
    inquiry_id: "mathscape:inquiry/astra-1",
    libs: ["katex"],
  },
  diagnostics: [],
  sage_receipt_provenance: {
    receipt_id: `mathscape:sage-receipt/${"b".repeat(64)}`,
    backend_kind: "sagemath",
    exactness: "exact_symbolic",
    version: "SageMath 10.10",
    elapsed_ms: 19,
  },
  created_at: "2026-12-12T00:00:00Z",
};

let cleanupDom: (() => void) | null = null;

afterEach(() => {
  cleanupDom?.();
  cleanupDom = null;
  resetSketchCardStates();
});

describe("sketch-card tool recognition, parsing, and srcdoc security", () => {
  it("recognizes bare and harness-prefixed sketch tool names", () => {
    expect(isSketchProposeTool("sketch.propose")).toBe(true);
    expect(isSketchProposeTool("mcp__mathscape__sketch.propose")).toBe(true);
    expect(isSketchProposeTool("mathscape_sketch_propose")).toBe(true);
    expect(isSketchProposeTool("sketch.get")).toBe(false);
    expect(isSketchGetTool("sketch.get")).toBe(true);
    expect(isSketchGetTool("mcp__mathscape__sketch_get")).toBe(true);
  });

  it("unwraps StoredMathSketch from MCP structuredContent and ignores rejected/non-illustration payloads", () => {
    expect(
      parseStoredMathSketch(
        JSON.stringify({
          structuredContent: { status: "ok", sketch_id: SAMPLE_SKETCH.sketch_id, sketch: SAMPLE_SKETCH },
        }),
      )?.sketch_id,
    ).toBe(SAMPLE_SKETCH.sketch_id);

    expect(
      parseStoredMathSketch(JSON.stringify({ status: "rejected", sketch_id: null, diagnostics: [] })),
    ).toBeNull();

    const forged = {
      ...SAMPLE_SKETCH,
      spec: { ...SAMPLE_SKETCH.spec, epistemic_status: "proof" },
    };
    expect(parseStoredMathSketch(JSON.stringify(forged))).toBeNull();
  });

  it("formats sketch.propose and sketch.get step titles in buildTurnProcess", () => {
    const view = buildTurnProcess(
      [
        {
          ts: "2026-12-12T00:00:01Z",
          type: "tool_call",
          seq: 1,
          round_id: "r1",
          payload: {
            call_id: "sk-1",
            tool: "sketch.propose",
            args_summary: "title=二分图与矩阵列联动",
            raw: { arguments: { title: "二分图与矩阵列联动" } },
          },
        },
        {
          ts: "2026-12-12T00:00:02Z",
          type: "tool_result",
          seq: 2,
          round_id: "r1",
          payload: {
            call_id: "sk-1",
            tool: "sketch.propose",
            status: "completed",
            raw: { result: { status: "ok", sketch: SAMPLE_SKETCH } },
          },
        },
      ],
      { running: false, outcome: "completed" },
    );
    expect(view.steps).toHaveLength(1);
    expect(view.steps[0].title).toContain("二分图与矩阵列联动");
    expect(parseStoredMathSketch(view.steps[0].rawOutput)?.sketch_id).toBe(SAMPLE_SKETCH.sketch_id);
  });

  it("unwraps accidental full HTML documents while keeping head styles and body", () => {
    const full = `<!DOCTYPE html><html><head><title>x</title><style>.a{color:red}</style></head><body><div class="a">hi</div></body></html>`;
    const fragment = normalizeSketchFragment(full);
    expect(fragment).toContain("<style>.a{color:red}</style>");
    expect(fragment).toContain('<div class="a">hi</div>');
    expect(fragment.toLowerCase()).not.toContain("<!doctype");
    expect(fragment.toLowerCase()).not.toContain("<body");
  });

  it("injects strict zero-network CSP, Sketch Kit tokens, and offline KaTeX shim", () => {
    const dom = installFakeDom("parchment");
    cleanupDom = dom.restore;

    const srcdoc = buildSketchSrcdoc(SAMPLE_SKETCH.spec);
    expect(srcdoc).toContain(
      `content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:;"`,
    );
    expect(srcdoc).toContain('data-theme="parchment"');
    expect(srcdoc).toContain("--ms-accent:");
    expect(srcdoc).toContain(".ms-grid-2");
    expect(srcdoc).toContain(".ms-flow");
    expect(srcdoc).toContain(".ms-bar-fill");
    expect(srcdoc).toContain(".ms-code-line");
    expect(srcdoc).toContain(".ms-timeline");
    expect(srcdoc).toContain("stepper: createStepper");
    expect(srcdoc).toContain("var katexOn = true;");
    expect(srcdoc).toContain(SAMPLE_SKETCH.spec.html);

    const noKatex = buildSketchSrcdoc({ ...SAMPLE_SKETCH.spec, libs: [] });
    expect(noKatex).toContain("var katexOn = false;");
  });
});

describe("sketch-card isolated iframe chrome, bridge clamping, error recovery, and KaTeX bridge", () => {
  it("mounts iframe with strict sandbox=\"allow-scripts\" only, permanent epistemic badge, and caveats", () => {
    const dom = installFakeDom("parchment");
    cleanupDom = dom.restore;

    const onOpenLab = vi.fn();
    const card = renderSketchCard(SAMPLE_SKETCH, { mode: "inline", onOpenLab }) as unknown as FakeEl;

    const iframe = findByClass(card, "sandbox-sketch-frame")[0];
    expect(iframe).toBeDefined();
    expect(iframe.getAttribute("sandbox")).toBe("allow-scripts");
    expect(iframe.getAttribute("referrerpolicy")).toBe("no-referrer");
    expect(iframe.getAttribute("sandbox")).not.toContain("allow-same-origin");
    expect(iframe.getAttribute("sandbox")).not.toContain("allow-popups");
    expect(iframe.getAttribute("sandbox")).not.toContain("allow-top-navigation");

    expect(findByClass(card, "sandbox-sketch-epistemic")[0].textContent).toContain("非形式证明");
    expect(findByClass(card, "sandbox-scene-provenance")[0].textContent).toContain("SageMath");
    expect(collectText(findByClass(card, "sandbox-sketch-caveats-list")[0])).toContain("3 维微型结构");

    // Toggle collapse/expand
    const stage = findByClass(card, "sandbox-sketch-stage")[0];
    const toggle = findByClass(card, "sandbox-sketch-toggle-btn")[0];
    expect(stage.hidden).toBe(false);
    toggle.onclick?.();
    expect(stage.hidden).toBe(true);
    toggle.onclick?.();
    expect(stage.hidden).toBe(false);

    // Open in Lab
    const labBtn = findByClass(card, "sandbox-scene-lab-btn")[0];
    labBtn.onclick?.();
    expect(onOpenLab).toHaveBeenCalledWith(SAMPLE_SKETCH);
  });

  it("clamps ms:resize, surfaces ms:error with fix action, and serves offline KaTeX MathML over ms:tex", () => {
    const dom = installFakeDom("obsidian");
    cleanupDom = dom.restore;

    const onRequestFix = vi.fn();
    const card = renderSketchCard(SAMPLE_SKETCH, { mode: "inline", onRequestFix }) as unknown as FakeEl;
    const iframe = findByClass(card, "sandbox-sketch-frame")[0];

    const posted: unknown[] = [];
    const fakeWin = {
      postMessage: (msg: unknown) => posted.push(msg),
    };
    iframe.contentWindow = fakeWin;

    // 1. Height clamping
    dom.dispatchMessage({ source: fakeWin, data: { type: "ms:resize", height: 42 } });
    expect(iframe.style.height).toBe(`${SKETCH_INLINE_MIN_HEIGHT}px`);

    dom.dispatchMessage({ source: fakeWin, data: { type: "ms:resize", height: 9999 } });
    expect(iframe.style.height).toBe(`${SKETCH_INLINE_MAX_HEIGHT}px`);

    // 2. Runtime error banner + one-click fix callback
    dom.dispatchMessage({
      source: fakeWin,
      data: { type: "ms:error", message: "Cannot read properties of null", line: 17 },
    });
    const errBanner = findByClass(card, "sandbox-sketch-error")[0];
    expect(errBanner.hidden).toBe(false);
    expect(collectText(errBanner)).toContain("line 17: Cannot read properties of null");
    findByClass(card, "sandbox-sketch-fix-btn")[0].onclick?.();
    expect(onRequestFix).toHaveBeenCalledWith(
      SAMPLE_SKETCH,
      "line 17: Cannot read properties of null",
    );

    // 3. Offline KaTeX MathML bridge
    dom.dispatchMessage({
      source: fakeWin,
      data: {
        type: "ms:tex",
        id: 7,
        items: [{ key: "k0", latex: "s_j = \\Delta a_j (u \\cdot w_j)", display: false }],
      },
    });
    expect(posted).toHaveLength(1);
    const reply = posted[0] as { type: string; id: number; results: Array<{ key: string; html: string }> };
    expect(reply.type).toBe("ms:tex-result");
    expect(reply.id).toBe(7);
    expect(reply.results[0].key).toBe("k0");
    expect(reply.results[0].html).toContain("<math");

    // 4. Stepper index persists across thread switches (remounts) via ms:stepper bridge
    dom.dispatchMessage({
      source: fakeWin,
      data: { type: "ms:stepper", index: 2 },
    });
    const remounted = renderSketchCard(SAMPLE_SKETCH, { mode: "inline" }) as unknown as FakeEl;
    const remountedIframe = findByClass(remounted, "sandbox-sketch-frame")[0];
    expect(remountedIframe.srcdoc).toContain("var INITIAL_STEP = 2;");
  });
});
