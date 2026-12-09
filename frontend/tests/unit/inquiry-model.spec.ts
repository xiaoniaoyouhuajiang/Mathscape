import { describe, expect, it } from "vitest";
import { modeLabel, questionText, servesLines } from "../../src/inquiry/model";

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
});
