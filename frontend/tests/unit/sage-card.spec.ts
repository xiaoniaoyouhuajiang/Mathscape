import { afterEach, describe, expect, it } from "vitest";

import {
  SAGE_RECEIPT_SCHEMA,
  extractSageProbeCode,
  isSageDocsTool,
  isSageProbeTool,
  parseSageProbeReceipt,
  renderSageReceiptCard,
  type SageProbeReceipt,
} from "../../src/sandbox/sage-card";
import { buildTurnProcess } from "../../src/sandbox/steps";

interface FakeEl {
  tagName: string;
  className: string;
  textContent: string;
  innerHTML: string;
  title: string;
  open?: boolean;
  dataset: Record<string, string>;
  children: FakeEl[];
  append: (...nodes: FakeEl[]) => void;
}

function createFakeDocument(): { createElement: (tag: string) => FakeEl } {
  const make = (tag: string): FakeEl => {
    const node: FakeEl = {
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
    };
    if (tag.toLowerCase() === "details") node.open = false;
    return node;
  };
  return { createElement: make };
}

function walk(node: FakeEl, visit: (el: FakeEl) => void): void {
  visit(node);
  for (const child of node.children) walk(child, visit);
}

const SAMPLE_RECEIPT: SageProbeReceipt = {
  schema_version: SAGE_RECEIPT_SCHEMA,
  receipt_id:
    "mathscape:sage-receipt/abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
  profile: {
    id: "sage-10.10-local",
    backend_kind: "sagemath",
    version: "SageMath version 10.10",
    fingerprint: "sha256:deadbeef",
  },
  purpose: "check_cross_domain_bridge",
  target_refs: ["mathscape:semantic/wsp"],
  status: "ok",
  epistemic_grade: "computational_probe",
  exactness: "exact_symbolic",
  assertions: [
    {
      name: "orthogonality_zero_damage",
      passed: true,
      latex: "P_\\alpha u = u",
    },
    {
      name: "oblique_idempotent",
      passed: true,
      latex: "P_M^2 = P_M",
    },
  ],
  structured_outputs: {
    latex_blocks: {
      P_alpha: "\\left(\\begin{array}{rr} 1 & 0 \\\\ 0 & 1 - \\alpha \\end{array}\\right)",
    },
    numeric_tables: {
      norms: [1, 0],
    },
  },
  diagnostics: [],
  stdout_excerpt: "",
  elapsed_ms: 42,
  code_sha256: "1234567890",
  created_at: "2026-12-06T00:00:00Z",
};

const origDocument = (globalThis as { document?: unknown }).document;
afterEach(() => {
  if (origDocument === undefined) {
    delete (globalThis as { document?: unknown }).document;
  } else {
    (globalThis as { document?: unknown }).document = origDocument;
  }
});

describe("sage-card tool recognition and parsing", () => {
  it("recognizes Codex and OpenCode tool name variants", () => {
    expect(isSageProbeTool("sage.probe")).toBe(true);
    expect(isSageProbeTool("mcp__mathscape__sage_probe")).toBe(true);
    expect(isSageProbeTool("mathscape/sage.probe")).toBe(true);
    expect(isSageProbeTool("workspace.search")).toBe(false);

    expect(isSageDocsTool("sage.docs")).toBe(true);
    expect(isSageDocsTool("mcp__mathscape__sage_docs")).toBe(true);
    expect(isSageDocsTool("sage.probe")).toBe(false);
  });

  it("unwraps SageProbeReceipt from direct, envelope, structuredContent, and content[] payloads", () => {
    expect(parseSageProbeReceipt(JSON.stringify(SAMPLE_RECEIPT))?.receipt_id).toBe(
      SAMPLE_RECEIPT.receipt_id,
    );
    expect(
      parseSageProbeReceipt(JSON.stringify({ status: "ok", receipt: SAMPLE_RECEIPT }))?.elapsed_ms,
    ).toBe(42);
    expect(
      parseSageProbeReceipt(
        JSON.stringify({ structuredContent: { status: "ok", receipt: SAMPLE_RECEIPT } }),
      )?.profile.backend_kind,
    ).toBe("sagemath");
    expect(
      parseSageProbeReceipt(
        JSON.stringify({
          content: [
            { type: "text", text: JSON.stringify({ status: "ok", receipt: SAMPLE_RECEIPT }) },
          ],
        }),
      )?.assertions.length,
    ).toBe(2);
    expect(parseSageProbeReceipt("plain text")).toBeNull();
  });

  it("extracts pure-Python code from rawInput JSON", () => {
    expect(
      extractSageProbeCode(JSON.stringify({ purpose: "verify_identity", code: "assert_eq('a', 1, 1)" })),
    ).toBe("assert_eq('a', 1, 1)");
    expect(extractSageProbeCode("not-json")).toBeNull();
  });
});

describe("sage-card step titles and KaTeX rendering", () => {
  it("labels sage.probe and sage.docs steps cleanly in buildTurnProcess", () => {
    const view = buildTurnProcess([
      {
        type: "tool_call",
        seq: 1,
        round_id: "r1",
        payload: {
          call_id: "c1",
          tool: "sage.docs",
          args_summary: "symbol=Matrix",
        },
      },
      {
        type: "tool_result",
        seq: 2,
        round_id: "r1",
        payload: { call_id: "c1", status: "ok", duration_ms: 8 },
      },
      {
        type: "tool_call",
        seq: 3,
        round_id: "r1",
        payload: {
          call_id: "c2",
          tool: "sage.probe",
          raw: { arguments: { purpose: "find_counterexample", code: "assert_true('c', True)" } },
        },
      },
      {
        type: "tool_result",
        seq: 4,
        round_id: "r1",
        payload: {
          call_id: "c2",
          status: "ok",
          raw: { result: { status: "ok", receipt: SAMPLE_RECEIPT } },
        },
      },
      { type: "turn_end", seq: 5, round_id: "r1", payload: { outcome: "completed" } },
    ]);
    expect(view.steps[0].kind).toBe("search");
    expect(view.steps[0].toolName).toBe("sage.docs");
    expect(view.steps[1].toolName).toBe("sage.probe");
    expect(view.steps[1].title).toContain("反例搜寻");
    expect(parseSageProbeReceipt(view.steps[1].rawOutput)?.receipt_id).toBe(
      SAMPLE_RECEIPT.receipt_id,
    );
  });

  it("renders KaTeX assertions, latex blocks, epistemic badges, and keeps untrusted text out of innerHTML", () => {
    (globalThis as { document?: unknown }).document = createFakeDocument();
    const card = renderSageReceiptCard(
      {
        ...SAMPLE_RECEIPT,
        profile: { ...SAMPLE_RECEIPT.profile, backend_kind: "sympy_fallback" },
        exactness: "numeric_float",
        status: "assertion_failed",
        assertions: [
          {
            name: "<script>alert(1)</script>",
            passed: false,
            latex: "1/3 \\neq 0.33",
            detail: "<b>mismatch</b>",
          },
        ],
        diagnostics: [
          {
            code: "float_detected_in_symbolic_mode",
            severity: "warning",
            message: "Downgraded to numeric_float",
          },
        ],
        stdout_excerpt: "<img src=x onerror=alert(2)>",
      },
      { code: "x = 1/3", collapsible: true, defaultOpen: false },
    ) as unknown as FakeEl;

    expect(card.tagName).toBe("DETAILS");
    expect(card.open).toBe(false);
    expect(card.className).toContain("tone-warn");
    expect(card.dataset.receiptId).toBe(SAMPLE_RECEIPT.receipt_id);

    const katexHtmlBlocks: string[] = [];
    const allTexts: string[] = [];
    const allInnerHtml: string[] = [];
    walk(card, (node) => {
      if (node.textContent) allTexts.push(node.textContent);
      if (node.innerHTML) {
        allInnerHtml.push(node.innerHTML);
        if (node.innerHTML.includes("katex")) katexHtmlBlocks.push(node.innerHTML);
      }
    });

    // KaTeX HTML rendered for both assertion formula and latex_blocks matrix
    expect(katexHtmlBlocks.length).toBe(2);
    // Epistemic & fallback badges present in safe textContent
    const joinedText = allTexts.join("\n");
    expect(joinedText).toContain("SymPy 降级");
    expect(joinedText).toContain("数值抽查");
    expect(joinedText).toContain("计算探针 · 非形式证明");
    expect(joinedText).toContain("<script>alert(1)</script>");
    expect(joinedText).toContain("<b>mismatch</b>");
    expect(joinedText).toContain("<img src=x onerror=alert(2)>");
    // Untrusted strings must never leak into innerHTML
    const joinedHtml = allInnerHtml.join("\n");
    expect(joinedHtml).not.toContain("<script>");
    expect(joinedHtml).not.toContain("<img ");
    expect(joinedHtml).not.toContain("<b>mismatch</b>");
  });
});
