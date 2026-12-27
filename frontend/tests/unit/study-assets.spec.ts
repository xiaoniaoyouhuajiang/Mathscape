import { describe, expect, it } from "vitest";
import {
  createStudyAssetRequestId,
  locateExcerptUtf8Range,
  suggestAssetTitle,
} from "../../src/study-assets/api";

describe("Batch 4A study-assets pure helpers", () => {
  it("computes exact UTF-8 left-closed right-open byte ranges across CJK and LaTeX", () => {
    const md = "前提：设 $v = p + r$，其中 $p \\in U$ 且 $r \\perp U$。";
    const needle = "$p \\in U$ 且 $r \\perp U$";
    const range = locateExcerptUtf8Range(md, needle);
    expect(range).not.toBeNull();

    const encoded = new TextEncoder().encode(md);
    const decoded = new TextDecoder().decode(encoded.slice(range!.byteStart, range!.byteEnd));
    expect(decoded).toBe(needle);
  });

  it("returns null when excerpt is missing, blank, or ambiguous", () => {
    expect(locateExcerptUtf8Range("重复 $x$ 和 重复 $x$", "重复 $x$")).toBeNull();
    expect(locateExcerptUtf8Range("仅有正交分解", "不存在")).toBeNull();
    expect(locateExcerptUtf8Range("内容", "   ")).toBeNull();
  });

  it("suggests clean short titles stripped of Markdown prefixes", () => {
    expect(
      suggestAssetTitle("### **正交分解**直觉\n\n| 分量 | 意义 |\n| --- | --- |", "fallback"),
    ).toBe("正交分解直觉");
    expect(suggestAssetTitle("   \n", "小π摘录")).toBe("小π摘录");
  });

  it("generates unique non-empty request ids", () => {
    const a = createStudyAssetRequestId();
    const b = createStudyAssetRequestId();
    expect(a.startsWith("study-asset-req-")).toBe(true);
    expect(a).not.toBe(b);
  });
});
