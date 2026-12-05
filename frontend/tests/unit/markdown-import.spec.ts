import { describe, expect, it } from "vitest";
import { markdownImportSummary, materialOriginLabel, webImportSummary } from "../../src/artifact/artifact-controller";
import type { MarkdownImportItem, WebImportItem } from "../../src/artifact/types";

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

  it("names every rejected file with its own reason, even when other files went in", () => {
    const summary = markdownImportSummary({
      imported: [item("a.md")],
      failed: [{ filename: "b.md", reason: "不是有效的 UTF-8" }, { filename: "c.pdf", reason: "只能导入 .md" }],
    });
    expect(summary).toEqual({
      message: "已导入 1 份；b.md 未导入：不是有效的 UTF-8；c.pdf 未导入：只能导入 .md",
      kind: "error",
    });
  });

  it("counts the rest once the list would get too long", () => {
    const failed = ["a", "b", "c", "d", "e"].map(name => ({ filename: name + ".md", reason: "空" }));
    expect(markdownImportSummary({ imported: [], failed })?.message)
      .toBe("a.md 未导入：空；b.md 未导入：空；c.md 未导入：空；另有 2 个文件未导入");
  });
});

describe("materialOriginLabel", () => {
  it("tells the three origins apart", () => {
    expect(materialOriginLabel("user_import")).toBe("用户导入");
    expect(materialOriginLabel("web_extract")).toBe("网页提取");
    expect(materialOriginLabel("agent_generated")).toBe("Agent 生成");
  });
});

describe("webImportSummary", () => {
  const page = (outcome: WebImportItem["outcome"], skipped: number): WebImportItem => ({
    artifact_id: "md-web", title: "秩–零化度定理", outcome, origin: "web_extract",
    detail: {
      requested_url: "https://example.org/go", final_url: "https://example.org/post", fetched_at: "unix:1",
      title: "秩–零化度定理", author: null, extractor: "mathscape-web-extract/1", raw_html: null, resources: [],
      skipped_resources: Array.from({ length: skipped }, (_, index) => ({ reference: `img/${index}.svg`, reason: "不支持" })),
    },
  });

  it("tells a new snapshot from an unchanged page", () => {
    expect(webImportSummary(page("inserted", 0)).message).toBe("已保存网页：秩–零化度定理");
    expect(webImportSummary(page("deduplicated", 0)).message).toBe("秩–零化度定理 与上次保存的内容相同，复用了原快照");
  });

  it("never hides images that could not be stored", () => {
    expect(webImportSummary(page("inserted", 2)).message).toBe("已保存网页：秩–零化度定理（2 张图片未能保存）");
  });
});
