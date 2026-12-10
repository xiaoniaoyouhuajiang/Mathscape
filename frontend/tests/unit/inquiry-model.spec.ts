import { describe, expect, it } from "vitest";
import {
  GROUP_FORMS, RECEIPT_GROUPS, canResolve, groupOf, lensObjects, modeHint, modeLabel, receiptCoveredObjects, modeRequirement, questionText, receiptMarkdown,
  receiptSummary, servesLines, understoodReceipts,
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

  it("lens objects: what serving proposals touch plus map anchors; receipts mark covered proposals", () => {
    const cs = (id: string, objects: string[]) => ({ changeSetId: id, investigationId: "i", title: id, state: "staged", origin: "proposal" as const, recordedAt: "t", objects });
    const view = {
      serving: [cs("cs-a", ["u1", "u2"]), cs("cs-b", ["u2", "u3"])],
      anchors: [{ kind: "map_object" as const, object_id: "u9" }, { kind: "ink_note" as const, document_id: "doc" }],
      receipts: [receipt({ covers: ["cs-b"] }), receipt({ receipt_id: "gone", covers: ["cs-a"], withdrawn_at: "t2" })],
    };
    expect(lensObjects(view).sort()).toEqual(["u1", "u2", "u3", "u9"]);
    expect(receiptCoveredObjects(view).sort()).toEqual(["u2", "u3"]);
  });
});
