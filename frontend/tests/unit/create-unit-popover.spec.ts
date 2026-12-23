import { describe, expect, it } from "vitest";
import {
  findContainingParentUnit,
  findExactMatchingUnit,
  inferSourceUnitKind,
  suggestSourceUnitTitle,
} from "../../src/reader/create-unit-popover";
import type { MarkdownUnitMarker } from "../../src/reader/content";

describe("create-unit-popover heuristics", () => {
  it("infers common math unit kinds from passage lead and enclosing exercise section", () => {
    expect(inferSourceUnitKind("### 习题 10.3 第 4 题\n求投影")).toBe("problem");
    expect(inferSourceUnitKind("**定理 1** 设 $U$ 是有限维子空间")).toBe("statement");
    expect(inferSourceUnitKind("定义 1 称 $U^\\perp$ 为正交补")).toBe("definition");
    expect(inferSourceUnitKind("例 2 计算内积")).toBe("example");
    expect(inferSourceUnitKind("证明：由直和分解知…")).toBe("proof");
    expect(inferSourceUnitKind("## §10.3 正交补与正交投影")).toBe("section");
    expect(inferSourceUnitKind("4. 在欧几里得空间 $\\mathbb R^3$ 中…", "习题 10.3")).toBe("problem");
    expect(inferSourceUnitKind("任意一段普通陈述")).toBe("statement");
  });

  it("strips Markdown formatting and truncates long default titles cleanly", () => {
    expect(suggestSourceUnitTitle("### **习题 10.3** `第 4 题`\n第二行内容")).toBe("习题 10.3 第 4 题");
    expect(suggestSourceUnitTitle("> 定理 2：最佳逼近性质")).toBe("定理 2：最佳逼近性质");
    const longTitle = suggestSourceUnitTitle("一".repeat(80), 20);
    expect([...longTitle].length).toBe(21);
    expect(longTitle.endsWith("…")).toBe(true);
  });

  it("picks the tightest enclosing section as default parent and detects exact span matches", () => {
    const markers: MarkdownUnitMarker[] = [
      {
        unit_id: "u-chapter",
        title: "第十章",
        unit_kind: "section",
        artifact_id: "art-1",
        byte_range: { start: 0, end: 1000 },
        block_ids: ["b0"],
      },
      {
        unit_id: "u-sec",
        title: "习题 10.3",
        unit_kind: "section",
        artifact_id: "art-1",
        byte_range: { start: 300, end: 900 },
        block_ids: ["b3"],
      },
      {
        unit_id: "u-other-stmt",
        title: "宽范围陈述",
        unit_kind: "statement",
        artifact_id: "art-1",
        byte_range: { start: 350, end: 850 },
        block_ids: ["b4"],
      },
      {
        unit_id: "u-exact",
        title: "习题 10.3 第 4 题",
        unit_kind: "problem",
        artifact_id: "art-1",
        byte_range: { start: 400, end: 520 },
        block_ids: ["b5"],
      },
    ];
    expect(findContainingParentUnit(markers, "art-1", 400, 520)?.unit_id).toBe("u-sec");
    expect(findExactMatchingUnit(markers, "art-1", 400, 520)?.unit_id).toBe("u-exact");
    expect(findExactMatchingUnit(markers, "art-1", 520, 620)).toBeNull();
  });
});
