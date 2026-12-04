import { describe, expect, it } from "vitest";
import { markdownImportSummary, materialOriginLabel } from "../../src/artifact/artifact-controller";
import type { MarkdownImportItem } from "../../src/artifact/types";

const item = (filename: string, outcome: MarkdownImportItem["outcome"] = "inserted"): MarkdownImportItem => ({
  artifact_id: "a-" + filename, content_hash: "sha256:x", byte_size: 1, filename, outcome, origin: "user_import",
});

describe("markdownImportSummary", () => {
  it("says nothing when nothing was picked", () => {
    expect(markdownImportSummary({ imported: [], failed: [] })).toBeNull();
  });

  it("names a single file and tells a new import from a reused one", () => {
    expect(markdownImportSummary({ imported: [item("a.md")], failed: [] }))
      .toEqual({ message: "已导入 a.md", kind: "success" });
    expect(markdownImportSummary({ imported: [item("a.md", "deduplicated")], failed: [] }))
      .toEqual({ message: "a.md 已存在，复用了原 Artifact", kind: "success" });
  });

  it("counts several files", () => {
    expect(markdownImportSummary({ imported: [item("a.md"), item("b.md")], failed: [] }))
      .toEqual({ message: "已导入 2 份 Markdown", kind: "success" });
  });

  it("puts a failure first even when other files went in", () => {
    const summary = markdownImportSummary({
      imported: [item("a.md")],
      failed: [{ filename: "b.md", reason: "不是有效的 UTF-8" }, { filename: "c.pdf", reason: "只能导入 .md" }],
    });
    expect(summary).toEqual({
      message: "已导入 1 份；b.md 未导入：不是有效的 UTF-8（另有 1 个文件未导入）",
      kind: "error",
    });
  });
});

describe("materialOriginLabel", () => {
  it("tells the three origins apart", () => {
    expect(materialOriginLabel("user_import")).toBe("用户导入");
    expect(materialOriginLabel("web_extract")).toBe("网页提取");
    expect(materialOriginLabel("agent_generated")).toBe("Agent 生成");
  });
});
