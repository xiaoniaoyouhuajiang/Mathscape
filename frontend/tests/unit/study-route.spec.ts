import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { eventBus } from "../../src/core/events";
import { setLocale } from "../../src/i18n";
import { changeStep, newRoute, routeOffer, validPin } from "../../src/inquiry/study-route";
import { sameRouteOffer } from "../../src/inquiry/route-panel";
import { buildStudyContextBanner } from "../../src/reader/reader";

const gap = { label: "exercise", pin: null };
const offer = { goal: "Projection", steps: ["derive", "compute", "explain"].map(action => ({ action, readings: [gap, gap] })) };
const block = (data: unknown) => "Before\n\n```mathscape-route-v1\n" + JSON.stringify(data) + "\n```";

describe("learner route", () => {
  it("requires an explicit final offer; rejects injected ownership, guesses and trailing instructions", () => {
    expect(routeOffer(block(offer))).toEqual({ prose: "Before", offer });
    expect(routeOffer(block(offer).replaceAll("\n", "\r\n"))?.offer).toEqual(offer);
    for (const text of ["1. Compute\n2. Explain", JSON.stringify(offer), block(offer) + "\nmore", block({ ...offer, inquiry_id: "q" }),
      block({ ...offer, steps: [{ ...offer.steps[0], skipped: true }] }), block({ ...offer, steps: [] }), block({ goal: "x", steps: [{ action: "a", readings: [] }] })]) {
      expect(routeOffer(text)).toBeNull();
    }
  });
  it("keeps the attempt with the step; restoring or deleting never guesses a resume point", () => {
    const path = newRoute("q", offer);
    const step = path.steps[1];
    step.last_attempt = "sign";
    path.resume_step_id = step.id;
    changeStep(path, step.id, "down");
    expect(path.steps[2]).toBe(step);
    expect(path.resume_step_id).toBe(step.id);
    changeStep(path, step.id, "skip");
    changeStep(path, step.id, "skip");
    expect(path.resume_step_id).toBeNull();
    expect(step.last_attempt).toBe("sign");
    path.resume_step_id = step.id;
    changeStep(path, step.id, "remove");
    expect(path.resume_step_id).toBeNull();
    expect(offer.steps).toHaveLength(3);
  });
  it("uses nonempty half-open byte ranges and inclusive one-based pages", () => {
    const base = { artifact_id: "mathscape:artifact/sha256/" + "a".repeat(64), content_hash: "sha256:" + "a".repeat(64) };
    expect(validPin({ ...base, kind: "markdown", start: 0, end: 3 })).toBe(true);
    expect(validPin({ ...base, kind: "markdown", start: 3, end: 3 })).toBe(false);
    expect(validPin({ ...base, kind: "pdf", first: 0, last: 1 })).toBe(false);
    expect(validPin({ ...base, kind: "pdf", first: 1, last: 1 })).toBe(true);
  });
});

it("keeps optional completion criteria, estimates and explicit gap reasons out of legacy offers", () => {
  const current = { goal: "Projection", steps: [{ action: "Draw", criterion: "Two perpendicular components", minutes: 8,
    readings: [{ label: "Exercise", pin: null, gap_reason: "Unregistered" }] }] };
  expect(routeOffer(block(current))?.offer).toEqual(current);
  expect(routeOffer(block(offer))?.offer).toEqual(offer);
  current.steps[0].minutes = -2;
  expect(routeOffer(block(current))).toBeNull();
});

it("matches duplicate study route offers after whitespace normalization", () => {
  const saved = newRoute("q1", offer);
  expect(sameRouteOffer(saved, offer)).toBe(true);
  expect(sameRouteOffer(saved, { ...offer, goal: "  Projection  " })).toBe(true);
  expect(sameRouteOffer(saved, { ...offer, goal: "Different goal" })).toBe(false);
});

interface FakeBannerNode {
  tagName: string;
  className: string;
  title: string;
  type: string;
  hidden: boolean;
  attrs: Record<string, string>;
  children: FakeBannerNode[];
  _text: string;
  _html: string;
  content?: FakeBannerNode;
  removed: boolean;
  onclick?: (() => void) | null;
  textContent: string;
  innerHTML: string;
  append: (...nodes: FakeBannerNode[]) => void;
  setAttribute: (k: string, v: string) => void;
  querySelectorAll: (sel: string) => FakeBannerNode[];
  querySelector: (sel: string) => FakeBannerNode | null;
  click: () => void;
  remove: () => void;
  replaceWith: (other: FakeBannerNode | string) => void;
  getBoundingClientRect: () => { left: number; bottom: number };
}

function makeFakeNode(tag: string): FakeBannerNode {
  const node: FakeBannerNode = {
    tagName: tag.toUpperCase(),
    className: "",
    title: "",
    type: "",
    hidden: false,
    attrs: {},
    children: [],
    _text: "",
    _html: "",
    removed: false,
    onclick: null,
    get textContent(): string {
      if (this.children.length === 0) return this._text || this._html;
      return this._text + this.children.map(c => c.textContent).join("");
    },
    set textContent(next: string) {
      this._text = next;
      this.children = [];
    },
    get innerHTML(): string {
      return this._html;
    },
    set innerHTML(next: string) {
      this._html = next;
      if (this.content) this.content._text = next;
    },
    append(...nodes: FakeBannerNode[]) {
      this.children.push(...nodes);
    },
    setAttribute(k: string, v: string) {
      this.attrs[k] = v;
    },
    querySelectorAll() {
      return [];
    },
    querySelector(sel: string): FakeBannerNode | null {
      const cls = sel.startsWith(".") ? sel.slice(1) : "";
      const walk = (el: FakeBannerNode): FakeBannerNode | null => {
        for (const child of el.children) {
          if (cls && child.className.split(/\s+/).includes(cls)) return child;
          const found = walk(child);
          if (found) return found;
        }
        return null;
      };
      return walk(this);
    },
    click() {
      this.onclick?.();
    },
    remove() {
      this.removed = true;
    },
    replaceWith() {},
    getBoundingClientRect: () => ({ left: 20, bottom: 80 }),
  };
  if (tag === "template") {
    node.content = makeFakeNode("fragment");
  }
  return node;
}

describe("Reader study-route collapsible banner", () => {
  const originalDocument = globalThis.document;

  beforeEach(() => {
    setLocale("zh-CN");
    (globalThis as unknown as { document: { createElement: (tag: string) => FakeBannerNode } }).document = {
      createElement: makeFakeNode,
    };
  });

  afterEach(() => {
    if (originalDocument === undefined) {
      delete (globalThis as unknown as { document?: Document }).document;
    } else {
      globalThis.document = originalDocument;
    }
  });

  it("starts collapsed in-flow, toggles guidance, emits ink split and back-to-pi events, and dismisses cleanly", () => {
    const reopenSpy = vi.fn();
    const inkSplitSpy = vi.fn();
    const offReopen = eventBus.on("reopen-sandbox-dialogue", reopenSpy);
    const offSplit = eventBus.on("open-ink-split-from-reader", inkSplitSpy);
    try {
      const banner = buildStudyContextBanner({
        stepNumber: 1,
        stepTotal: 3,
        routeGoal: "掌握正交补与投影",
        readingLabel: "§10.3.1 定义 1 正交补",
        stepAction: "画出二维正交补与分解",
        stepNote: "注意有限维假设",
        inquiryId: "mathscape:inquiry/orth",
      }) as unknown as FakeBannerNode;

      const body = banner.querySelector(".reader-study-banner-body")!;
      expect(body.hidden).toBe(true);
      expect(banner.textContent).toContain("路线 第 1/3 步");
      expect(banner.textContent).toContain("§10.3.1 定义 1 正交补");

      const toggle = banner.querySelector(".reader-study-banner-toggle")!;
      toggle.click();
      expect(body.hidden).toBe(false);
      expect(toggle.attrs["aria-expanded"]).toBe("true");
      expect(body.textContent).toContain("画出二维正交补与分解");
      expect(body.textContent).toContain("注意有限维假设");

      toggle.click();
      expect(body.hidden).toBe(true);

      banner.querySelector(".reader-study-banner-ink")!.click();
      expect(inkSplitSpy).toHaveBeenCalledTimes(1);

      banner.querySelector(".reader-study-banner-back")!.click();
      expect(reopenSpy).toHaveBeenCalledWith({ tab: "inquiries", inquiryId: "mathscape:inquiry/orth" });

      banner.querySelector(".reader-study-banner-close")!.click();
      expect(banner.removed).toBe(true);
    } finally {
      offReopen();
      offSplit();
    }
  });
});
