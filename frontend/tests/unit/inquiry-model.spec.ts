import { describe, expect, it } from "vitest";
import {
  GROUP_FORMS, MAX_INQUIRY_DEPTH, RECEIPT_GROUPS, ancestorsOf, canResolve, childrenOf, depthOf, descendantsOf, focusCapsuleParts, groupOf, inquiryBreadcrumb, lensObjects, modeHint, modeLabel,
  parentOf, receiptCoveredObjects, coverState, coverableObjects, modeRequirement, questionText, receiptMarkdown,
  receiptSummary, servesLines, subInquiryProgress, understoodReceipts,
} from "../../src/inquiry/model";
import type { InquiryReceipt } from "../../src/inquiry/api";

describe("inquiry model", () => {
  it("names the question a proposal answers, preferring the refined wording", () => {
    const lines = servesLines({
      exploration: false,
      inquiries: [
        { inquiryId: "q1", text: "为什么分母是特征多项式？", refinedText: "为什么 Q·f 次数小于 k", mode: "unblock", status: "open", origin: "proposal" },
        { inquiryId: "q2", text: "母函数是什么", refinedText: null, mode: "mastery", status: "open", origin: "user" },
      ],
    });
    expect(lines.map(line => line.kind)).toEqual(["serves", "serves"]);
    expect(lines[0].text).toContain("为什么 Q·f 次数小于 k");
    expect(lines[0].text).toContain(modeLabel("unblock"));
    expect(lines[1].text).toContain("由你挂接");
  });

  it("marks explorations and questions that no longer exist", () => {
    expect(servesLines({ exploration: true, inquiries: [] }).map(line => line.kind)).toEqual(["exploration"]);
    // An exploration the user attached to a question is no longer shown as an exploration.
    expect(servesLines({ exploration: true, inquiries: [
      { inquiryId: "q", text: "x", refinedText: null, mode: "perspective", status: "open", origin: "user" },
    ] }).map(line => line.kind)).toEqual(["serves"]);
    expect(servesLines({ exploration: false, inquiries: [
      { inquiryId: "gone", text: null, refinedText: null, mode: null, status: null, origin: "proposal" },
    ] })[0]).toMatchObject({ kind: "missing" });
    expect(servesLines(undefined)).toEqual([]);
    expect(questionText({ text: " a ", refined_text: null })).toBe("a");
  });

  it("groups every receipt form once", () => {
    const forms = RECEIPT_GROUPS.flatMap(group => GROUP_FORMS[group]);
    expect(new Set(forms).size).toBe(forms.length);
    expect(groupOf("exercise")).toBe("example");
    expect(groupOf("lean")).toBe("code");
    expect(modeRequirement("unblock")).toContain("前提");
  });

  const receipt = (over: Partial<InquiryReceipt>): InquiryReceipt => ({
    receipt_id: "r", inquiry_id: "q", form: "explain_back", body: "Q(0)=1，所以可逆", source: { kind: "typed" },
    covers: [], self_assessment: null, listener_feedback: [], created_by: "u", created_at: "t", updated_at: "t", ...over,
  });

  it("allows marking understood only with an understood, live receipt of the user", () => {
    expect(canResolve({ status: "open", receipts: [] })).toBe(false);
    expect(canResolve({ status: "open", receipts: [receipt({ self_assessment: "partly" })] })).toBe(false);
    expect(canResolve({ status: "open", receipts: [receipt({ self_assessment: "understood", withdrawn_at: "t2" })] })).toBe(false);
    expect(canResolve({ status: "open", receipts: [receipt({ self_assessment: "understood" })] })).toBe(true);
    expect(canResolve({ status: "answered", receipts: [receipt({ self_assessment: "understood" })] })).toBe(false);
    expect(understoodReceipts({ receipts: [receipt({ self_assessment: "understood" }), receipt({ receipt_id: "r2" })] })).toHaveLength(1);
  });

  it("summarises receipts and fences code", () => {
    expect(receiptSummary(receipt({ body: "a\n\n  b" }))).toBe("a b");
    expect(receiptSummary(receipt({ body: "x".repeat(80) }), 10)).toBe(`${"x".repeat(10)}…`);
    expect(receiptSummary(receipt({ form: "ink", body: "", source: { kind: "ink_snapshot", snapshot_id: "s", document_id: "d", document_title: "第一章", label: "习题 8" } })))
      .toBe("第一章 · 习题 8");
    expect(receiptMarkdown(receipt({ form: "lean", body: "theorem t : 1 = 1 := rfl" }))).toBe("```lean\ntheorem t : 1 = 1 := rfl\n```");
    expect(receiptMarkdown(receipt({ form: "sage", body: "print('```')" }))).toMatch(/^~~~~python\n/);
    expect(receiptMarkdown(receipt({ body: "$x$" }))).toBe("$x$");
  });

  it("explains only the selected mode", () => {
    expect(modeHint("unblock")).toContain("卡壳解锁");
    expect(modeHint("unblock")).not.toContain("系统掌握");
  });

  it("lens objects: what serving proposals touch plus map anchors; receipts mark only objects they explicitly cover", () => {
    const cs = (id: string, objects: string[]) => ({ changeSetId: id, investigationId: "i", title: id, state: "staged", origin: "proposal" as const, recordedAt: "t", objects });
    const pin = (object_id: string, revision_id = "r1") => ({ object_id, revision_id });
    const view = {
      serving: [cs("cs-a", ["u1", "u2"]), cs("cs-b", ["u2", "u3"])],
      anchors: [{ kind: "map_object" as const, object_id: "u9" }, { kind: "ink_note" as const, document_id: "doc" }],
      receipts: [
        // An older whole-proposal cover is not spread over that proposal's objects (V1).
        receipt({ covers: ["cs-b"], covered_objects: [pin("u3")] }),
        receipt({ receipt_id: "gone", covered_objects: [pin("u1")], withdrawn_at: "t2" }),
      ],
    };
    expect(lensObjects(view).sort()).toEqual(["u1", "u2", "u3", "u9"]);
    expect(receiptCoveredObjects(view)).toEqual(["u3"]);
  });

  it("offers accepted, live, non-span objects for covering and flags covers that moved on", () => {
    const brief = (objectId: string, over: Partial<{ kind: string; currentRevision: string; retired: boolean }> = {}) =>
      ({ objectId, label: objectId, kind: "SemanticEntity", currentRevision: "r1", retired: false, ...over });
    const view = {
      serving: [{ changeSetId: "cs", investigationId: "i", title: "cs", state: "staged", origin: "proposal" as const, recordedAt: "t",
        objects: ["a", "staged", "span", "old"], acceptedObjects: ["a", "span", "old"] }],
      anchors: [{ kind: "map_object" as const, object_id: "anchor" }],
      objects: [brief("a"), brief("span", { kind: "SourceSpan" }), brief("old", { retired: true }), brief("anchor"), brief("elsewhere")],
    };
    expect(coverableObjects(view).map(object => object.objectId)).toEqual(["a", "anchor"]);
    expect(coverState({ object_id: "a", revision_id: "r1" }, view.objects)).toBe("current");
    expect(coverState({ object_id: "a", revision_id: "r0" }, view.objects)).toBe("changed");
    expect(coverState({ object_id: "old", revision_id: "r1" }, view.objects)).toBe("retired");
    expect(coverState({ object_id: "gone", revision_id: "r1" }, view.objects)).toBe("missing");
  });

  it("supports 2-level sub-inquiry progress, parent lens aggregation, parent resolution, and capsule breadcrumbs", () => {
    const cs = (id: string, objects: string[]) => ({ changeSetId: id, investigationId: "i", title: id, state: "staged", origin: "proposal" as const, recordedAt: "t", objects });
    const parent = {
      inquiry_id: "q-parent",
      parent_id: null,
      text: "补充完整机器视觉项目下的理论基础",
      refined_text: null,
      status: "open" as const,
      serving: [cs("cs-p", ["u-p"])],
      anchors: [{ kind: "map_object" as const, object_id: "u-anchor" }],
      receipts: [] as InquiryReceipt[],
    };
    const child1 = {
      inquiry_id: "q-c1",
      parent_id: "q-parent",
      text: "相机径向畸变标定",
      refined_text: null,
      status: "open" as const,
      serving: [cs("cs-c1", ["u-c1"])],
      anchors: [],
      receipts: [receipt({ receipt_id: "r-c1", inquiry_id: "q-c1", covered_objects: [{ object_id: "u-c1", revision_id: "r1" }], self_assessment: "understood" })],
    };
    const child2 = {
      inquiry_id: "q-c2",
      parent_id: "q-parent",
      text: "特征检测视角",
      refined_text: null,
      status: "open" as const,
      serving: [cs("cs-c2", ["u-c2"])],
      anchors: [],
      receipts: [] as InquiryReceipt[],
    };
    const all = [parent, child1, child2];

    expect(childrenOf(all, "q-parent").map(c => c.inquiry_id)).toEqual(["q-c1", "q-c2"]);
    expect(parentOf(all, child1)?.inquiry_id).toBe("q-parent");
    expect(parentOf(all, parent)).toBeNull();
    expect(subInquiryProgress(all, "q-parent")).toEqual({ total: 2, answered: 0 });

    // Parent cannot resolve while child1 is still open even though child1 has an understood receipt.
    expect(canResolve(parent, all)).toBe(false);
    // Once child1 is answered, parent becomes resolvable backed by child1's understood receipt.
    const allAnswered = [parent, { ...child1, status: "answered" as const }, child2];
    expect(subInquiryProgress(allAnswered, "q-parent")).toEqual({ total: 2, answered: 1 });
    expect(canResolve(parent, allAnswered)).toBe(true);

    // Map lens: parent aggregates parent + children; child stays scoped to itself.
    expect(lensObjects(parent, all).sort()).toEqual(["u-anchor", "u-c1", "u-c2", "u-p"]);
    expect(receiptCoveredObjects(parent, all)).toEqual(["u-c1"]);
    expect(lensObjects(child1, all)).toEqual(["u-c1"]);
    expect(lensObjects(child2, all)).toEqual(["u-c2"]);

    // Focus capsule breadcrumbs.
    expect(focusCapsuleParts(parent, all)).toEqual({ parentLabel: null, label: "补充完整机器视觉项目下的理论基础" });
    expect(focusCapsuleParts(child1, all, 10)).toEqual({ parentLabel: "补充完整机器视觉项目…", label: "相机径向畸变标定" });

    // 3-level hierarchy (root -> stage -> focused leaf) ancestry, depth, lens & resolution.
    const leaf = {
      inquiry_id: "q-leaf",
      parent_id: "q-c2",
      text: "有限维前提在正交分解中的作用",
      refined_text: null,
      status: "answered" as const,
      serving: [cs("cs-leaf", ["u-leaf"])],
      anchors: [],
      receipts: [receipt({ receipt_id: "r-leaf", inquiry_id: "q-leaf", covered_objects: [{ object_id: "u-leaf", revision_id: "r1" }], self_assessment: "understood" })],
    };
    const threeLevel = [parent, child1, child2, leaf];
    expect(MAX_INQUIRY_DEPTH).toBe(2);
    expect(depthOf(threeLevel, parent)).toBe(0);
    expect(depthOf(threeLevel, child2)).toBe(1);
    expect(depthOf(threeLevel, leaf)).toBe(2);
    expect(ancestorsOf(threeLevel, leaf).map(a => a.inquiry_id)).toEqual(["q-c2", "q-parent"]);
    expect(descendantsOf(threeLevel, "q-parent").map(d => d.inquiry_id)).toEqual(["q-c1", "q-c2", "q-leaf"]);
    expect(inquiryBreadcrumb(leaf, threeLevel)).toBe("补充完整机器视觉项目下的理论基础 / 特征检测视角 / 有限维前提在正交分解中的作用");
    expect(canResolve(child2, threeLevel)).toBe(true);
    expect(canResolve(parent, threeLevel)).toBe(true);
    expect(lensObjects(parent, threeLevel)).toContain("u-leaf");
    expect(lensObjects(child2, threeLevel).sort()).toEqual(["u-c2", "u-leaf"]);
    expect(receiptCoveredObjects(parent, threeLevel).sort()).toEqual(["u-c1", "u-leaf"]);
  });
});
