import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setLocale } from "../../src/i18n";
import { WorkingClaimPanel, buildPromoteClaimPrompt, type WorkingClaim } from "../../src/inquiry/working-claim";
import type { InquiryView } from "../../src/inquiry/api";

const { invokeMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
}));

vi.mock("../../src/core/ipc", () => ({
  safeInvoke: (...args: unknown[]) => invokeMock(...args),
  errorMessage: (error: unknown) => String(error),
}));

interface FakeNode {
  tagName: string;
  className: string;
  title: string;
  type: string;
  value: string;
  rows?: number;
  placeholder?: string;
  dataset: Record<string, string>;
  attrs: Record<string, string>;
  children: FakeNode[];
  listeners: Record<string, Array<(ev?: unknown) => void>>;
  _ownText: string;
  textContent: string;
  append: (...nodes: FakeNode[]) => void;
  replaceChildren: (...nodes: FakeNode[]) => void;
  setAttribute: (name: string, value: string) => void;
  addEventListener: (event: string, listener: (ev?: unknown) => void) => void;
  click: () => void;
  dispatchEvent: (ev: { type: string }) => boolean;
  querySelector: <T = FakeNode>(selector: string) => T | null;
}

function makeFakeElement(tag: string): FakeNode {
  const node: FakeNode = {
    tagName: tag.toUpperCase(),
    className: "",
    title: "",
    type: "",
    value: "",
    dataset: {},
    attrs: {},
    children: [],
    listeners: {},
    _ownText: "",
    get textContent(): string {
      if (this.children.length === 0) return this._ownText;
      return this._ownText + this.children.map(child => child.textContent).join("");
    },
    set textContent(next: string) {
      this._ownText = next;
      this.children = [];
    },
    append(...nodes: FakeNode[]) {
      this.children.push(...nodes);
    },
    replaceChildren(...nodes: FakeNode[]) {
      this.children = [...nodes];
    },
    setAttribute(name: string, value: string) {
      this.attrs[name] = value;
    },
    addEventListener(event: string, listener: (ev?: unknown) => void) {
      (this.listeners[event] ??= []).push(listener);
    },
    click() {
      for (const fn of this.listeners.click ?? []) fn({ type: "click" });
    },
    dispatchEvent(ev: { type: string }) {
      for (const fn of this.listeners[ev.type] ?? []) fn(ev);
      return true;
    },
    querySelector<T = FakeNode>(selector: string): T | null {
      const cls = selector.startsWith(".") ? selector.slice(1) : null;
      const walk = (el: FakeNode): FakeNode | null => {
        for (const child of el.children) {
          if (cls && child.className.split(/\s+/).includes(cls)) return child;
          const nested = walk(child);
          if (nested) return nested;
        }
        return null;
      };
      return walk(this) as T | null;
    },
  };
  return node;
}

const originalDocument = globalThis.document;

const SAMPLE_INQUIRY: InquiryView = {
  inquiry_id: "mathscape:inquiry/pow2",
  text: "为什么 1/(1-2x) 在 x=1 不能代值？",
  refined_text: null,
  mode: "unblock",
  status: "open",
  parent_id: null,
  anchors: [],
  mode_history: [],
  serving: [],
  objects: [],
  receipts: [],
  mountedRoots: [],
  resolution: null,
  created_by: "mathscape-desktop-user",
  created_at: "2026-12-21T00:00:00Z",
  updated_at: "2026-12-21T00:00:00Z",
};

function makeClaim(overrides: Partial<WorkingClaim> = {}): WorkingClaim {
  return {
    claim_id: "mathscape:working-claim/abc123",
    inquiry_id: SAMPLE_INQUIRY.inquiry_id,
    status: "probing",
    is_active: true,
    user_claim: "A(x) = 1/(1-2x) 可以直接代任意实数",
    agent_mirror: "我读到你画了一根箭头，允许在任意实数代值。",
    active_probe: "取 x=1 时左边是 1+2+4+…，右边是 -1——你要补什么条件？",
    probe_evidence_ref: "mathscape:sage-receipt/s1",
    gap_note: null,
    ink_ref: { snapshot_id: "mathscape:ink-snapshot/p0", page_index: 0, label: "手稿第 1 页" },
    history: [],
    promoted_change_set_id: null,
    revision: 1,
    created_at: "2026-12-21T00:00:00Z",
    updated_at: "2026-12-21T00:00:00Z",
    ...overrides,
  };
}

describe("WorkingClaimPanel (C1)", () => {
  beforeEach(() => {
    setLocale("zh-CN");
    invokeMock.mockReset();
    (globalThis as unknown as { document: { createElement: (tag: string) => FakeNode } }).document = {
      createElement: makeFakeElement,
    };
  });

  afterEach(() => {
    if (originalDocument === undefined) {
      delete (globalThis as unknown as { document?: Document }).document;
    } else {
      globalThis.document = originalDocument;
    }
  });

  it("renders collapsed single-focus bar, expands to show mirror/probe, and submits mirror correction", async () => {
    let claims: WorkingClaim[] = [makeClaim()];
    invokeMock.mockImplementation(async (cmd: string, args: Record<string, unknown>) => {
      if (cmd === "list_working_claims") return claims;
      if (cmd === "apply_working_claim_action") {
        const action = args.action as { kind: string; user_claim?: string };
        expect(action.kind).toBe("correct_mirror");
        claims = [makeClaim({
          status: "sketching",
          user_claim: action.user_claim ?? "",
          agent_mirror: null,
          active_probe: null,
          revision: 2,
        })];
        return claims[0];
      }
      throw new Error(`unexpected cmd ${cmd}`);
    });

    const onChanged = vi.fn();
    const panel = new WorkingClaimPanel("sandbox:test", {
      onChanged,
      onPromote: vi.fn(),
      onFocusInquiry: vi.fn(),
      toast: vi.fn(),
    });
    await panel.load(SAMPLE_INQUIRY.inquiry_id);

    const collapsed = panel.focusBar(SAMPLE_INQUIRY)!;
    expect(collapsed).not.toBeNull();
    expect(collapsed.querySelector(".working-claim-bar-body")).toBeNull();
    expect(collapsed.textContent).toContain("待检验");
    expect(collapsed.textContent).toContain("手稿第 1 页");

    // Expand bar
    collapsed.querySelector<HTMLButtonElement>(".working-claim-bar-toggle")!.click();
    const expanded = panel.focusBar(SAMPLE_INQUIRY)!;
    expect(expanded.querySelector(".working-claim-bar-body")).not.toBeNull();
    expect(expanded.textContent).toContain("取 x=1 时左边是");
    expect(expanded.textContent).toContain("mathscape:sage-receipt/s1");

    // Click "看错了" and save revised claim
    expanded.querySelector<HTMLButtonElement>(".working-claim-correct-btn")!.click();
    const editing = panel.focusBar(SAMPLE_INQUIRY)!;
    const input = editing.querySelector<HTMLTextAreaElement>(".working-claim-mirror-input")!;
    input.value = "形式环只对系数，实数求值需要 |x| < 1/2";
    input.dispatchEvent({ type: "input" } as Event);
    editing.querySelector<HTMLButtonElement>(".working-claim-correct-save")!.click();
    await new Promise(resolve => setTimeout(resolve, 0));

    const after = panel.focusBar(SAMPLE_INQUIRY)!;
    expect(after.dataset.claimStatus).toBe("sketching");
    expect(after.textContent).toContain("形式环只对系数");
  });

  it("offers promote button when converged and resumes parked drafts from the inquiry section", async () => {
    let claims: WorkingClaim[] = [
      makeClaim({
        status: "converged",
        is_active: true,
        active_probe: null,
        gap_note: "|x|<1/2 的收敛证明暂记为欠账",
      }),
      makeClaim({
        claim_id: "mathscape:working-claim/parked1",
        status: "archived",
        is_active: false,
        user_claim: "隔夜暂存的系数提取想法",
        active_probe: null,
      }),
    ];
    invokeMock.mockImplementation(async (cmd: string, args: Record<string, unknown>) => {
      if (cmd === "list_working_claims") return claims;
      if (cmd === "apply_working_claim_action") {
        const action = args.action as { kind: string; claim_id?: string };
        if (action.kind === "resume") {
          claims = claims.map(c => ({
            ...c,
            is_active: c.claim_id === action.claim_id,
            status: c.claim_id === action.claim_id ? "sketching" : c.status,
          }));
          return claims.find(c => c.claim_id === action.claim_id);
        }
      }
      throw new Error(`unexpected cmd ${cmd}`);
    });

    const onPromote = vi.fn();
    const onFocusInquiry = vi.fn();
    const panel = new WorkingClaimPanel("sandbox:test", {
      onChanged: vi.fn(),
      onPromote,
      onFocusInquiry,
      toast: vi.fn(),
    });
    await panel.load(SAMPLE_INQUIRY.inquiry_id);

    const bar = panel.focusBar(SAMPLE_INQUIRY)!;
    bar.querySelector<HTMLButtonElement>(".working-claim-promote-btn")!.click();
    expect(onPromote).toHaveBeenCalledTimes(1);
    const [prompt, inqId] = onPromote.mock.calls[0] as [string, string];
    expect(inqId).toBe(SAMPLE_INQUIRY.inquiry_id);
    expect(prompt).toContain("mathscape:working-claim/abc123");
    expect(prompt).toContain("|x|<1/2");

    // Resume archived draft from Tier 2 section
    const section = panel.section(SAMPLE_INQUIRY);
    const resumeBtn = section.querySelector<HTMLButtonElement>(".working-claim-resume-btn")!;
    expect(resumeBtn).not.toBeNull();
    resumeBtn.click();
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(onFocusInquiry).toHaveBeenCalledWith(SAMPLE_INQUIRY.inquiry_id);
    expect(panel.activeClaim(SAMPLE_INQUIRY.inquiry_id)?.claim_id).toBe("mathscape:working-claim/parked1");
  });

  it("builds a complete promote prompt including origin_draft_id, ink snapshot, and gap note", () => {
    const prompt = buildPromoteClaimPrompt(
      makeClaim({ status: "converged", gap_note: "需补收敛半径证明" }),
      "形式幂级数求值边界",
    );
    expect(prompt).toContain("形式幂级数求值边界");
    expect(prompt).toContain("需补收敛半径证明");
    expect(prompt).toContain("mathscape:ink-snapshot/p0");
    expect(prompt).toContain("origin_draft_id");
    expect(prompt).toContain("mathscape:working-claim/abc123");
  });

  it("renders locate-on-map buttons for promoted claims in Tier 2 section (C2)", async () => {
    invokeMock.mockResolvedValue([
      makeClaim({
        claim_id: "mathscape:working-claim/promoted1",
        status: "promoted",
        is_active: false,
        active_probe: null,
        promoted_change_set_id: "mathscape:change-set/cs-p1",
        promoted_object_ids: [
          "mathscape:semantic-entity/obj1",
          "mathscape:alignment/obj2",
        ],
      }),
    ]);

    const onLocateMapObject = vi.fn();
    const panel = new WorkingClaimPanel("sandbox:test", {
      onChanged: vi.fn(),
      onPromote: vi.fn(),
      onFocusInquiry: vi.fn(),
      onLocateMapObject,
      toast: vi.fn(),
    });
    await panel.load(SAMPLE_INQUIRY.inquiry_id);

    const section = panel.section(SAMPLE_INQUIRY);
    expect(section.textContent).toContain("已沉淀入图 2 个对象");
    const locateBtn = section.querySelector<HTMLButtonElement>(".working-claim-locate-btn")!;
    expect(locateBtn).not.toBeNull();
    locateBtn.click();
    expect(onLocateMapObject).toHaveBeenCalledWith("mathscape:semantic-entity/obj1");
  });
});
