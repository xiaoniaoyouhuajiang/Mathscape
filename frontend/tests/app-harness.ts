// The real app shell (src/main.ts) over the in-memory Ink store: map ↔ 手写
// workspace switching, the shared overlay cache and the inspector run exactly
// as in the desktop app; only the Tauri commands are mocked.
import type { Core } from "cytoscape";
import type { InvestigationSnapshot } from "../src/artifact/types";
import { mockWindows } from "@tauri-apps/api/mocks";
import { eventBus } from "../src/core/events";
import { getLastReaderCopiedText } from "../src/reader/markdown-copy";
import { projectInk } from "../src/ink/model";
import { a, b, behavior, documents, extraCommands, links, noteCalls, notes, snapshots, snapshotLabelCalls, sourceLabels } from "./ink-mock-store";

const mdSource = "# 正确表述\n\n设 $a_n$ 为数列。\n";
const snapshot = {
  workspace_id: "w", workspace_root: "/w", artifact_count: 1, conversion_count: 0,
  marker: { configured: false, ready: false, executable: null, version: null, problem: null },
  lean: { root: null, source: null, root_exists: false, profiles: [], problem: "未找到 Lean profile 目录" },
  pdf_artifacts: [{ artifact_id: "pdf-notes", filename: "notes.pdf", page_count: 2 }],
  landscape_graph: { schema_version: "mathscape.graph-projection.v1", lens: "source", edges: [], nodes: [
    ...[...sourceLabels].map(([id, label]) => ({
      id: "r-" + id, element_kind: "entity", domain_id: id, domain_kind: "SourceSemanticUnit", relation_kind: null, layer: "source", label, summary: null, lifecycle: "active", parent: null, boundary: false,
    })),
    { id: "r-pdf-notes", element_kind: "entity", domain_id: "pdf-notes", domain_kind: "SourceArtifact", relation_kind: null, layer: "source", label: "notes.pdf", summary: null, lifecycle: "active", parent: null, boundary: false },
    { id: "r-md-1", element_kind: "entity", domain_id: "md-1", domain_kind: "SourceArtifact", relation_kind: null, layer: "source", label: "正确表述.md", summary: null, lifecycle: "active", parent: null, boundary: false },
  ] },
};
const unexpected: string[] = [];
// A-PR3: inside the sandbox the map also holds one unit with a canonical
// stable id, so cite chips and the read-path echo have something to hit.
const citeUnitId = "mathscape:source-unit/" + "ab12".repeat(16);
const citeNode = { id: "r-cite-unit", element_kind: "entity", domain_id: citeUnitId, domain_kind: "SourceSemanticUnit", relation_kind: null, layer: "source", label: "引理 1.4", summary: null, lifecycle: "active", parent: null, boundary: false };
// Composer @ mentions: a second canonical node so the menu has something to filter.
const citeArtId = "mathscape:artifact/" + "cd34".repeat(16);
const citeArtNode = { id: "r-cite-art", element_kind: "entity", domain_id: citeArtId, domain_kind: "SourceArtifact", relation_kind: null, layer: "source", label: "紧集讲义.pdf", summary: null, lifecycle: "active", parent: null, boundary: false };
const richMapNodes = [
  { id: "r-meta-1", element_kind: "entity", domain_id: "meta-1", domain_kind: "SourceArtifact", relation_kind: null, layer: "source", label: "notes · PDF 1-2 页 · 解析元数据", summary: "application/json · 128 bytes · available", lifecycle: "active", parent: null, boundary: false },
  { id: "r-span-1", element_kind: "entity", domain_id: "span-1", domain_kind: "SourceSpan", relation_kind: null, layer: "source", label: "来源范围", summary: "Markdown 字节范围", lifecycle: "active", parent: null, boundary: true },
  { id: "r-sem-t", element_kind: "entity", domain_id: "sem-t", domain_kind: "SemanticEntity", relation_kind: null, layer: "global_semantic", label: "理论：实数与序列", summary: "理论", lifecycle: "active", parent: null, boundary: false },
  { id: "r-sem-c", element_kind: "entity", domain_id: "sem-c", domain_kind: "SemanticEntity", relation_kind: null, layer: "global_semantic", label: "概念：收敛数列", summary: "概念", lifecycle: "active", parent: null, boundary: false },
  { id: "rel-loc-1", element_kind: "relation", domain_id: "rel:loc:1", domain_kind: "Evidence", relation_kind: "located_in", layer: "source", label: "来源于 Markdown", summary: null, lifecycle: "active", parent: null, boundary: false },
  { id: "rel-cs-1", element_kind: "relation", domain_id: "rel:cs:1", domain_kind: "SourceUnitRelation", relation_kind: "contains_span", layer: "source", label: "对应原文", summary: null, lifecycle: "active", parent: null, boundary: false },
  { id: "rel-it-1", element_kind: "relation", domain_id: "rel:it:1", domain_kind: "SemanticEntity", relation_kind: "in_theory", layer: "global_semantic", label: "属于理论", summary: null, lifecycle: "active", parent: null, boundary: false },
  { id: "rel-al-1", element_kind: "relation", domain_id: "rel:al:1", domain_kind: "Alignment", relation_kind: "aligns", layer: "alignment", label: "说的就是它", summary: null, lifecycle: "active", parent: null, boundary: false },
];
const richMapEdges = [
  { id: "e-loc-in", source: "r-span-1", target: "rel-loc-1", relation_id: "rel:loc:1", role: "span", ordinal: null, direction: "into_relation", directed: true },
  { id: "e-loc-out", source: "rel-loc-1", target: "r-md-1", relation_id: "rel:loc:1", role: "artifact", ordinal: null, direction: "out_of_relation", directed: true },
  { id: "e-cs-in", source: "r-cite-unit", target: "rel-cs-1", relation_id: "rel:cs:1", role: "unit", ordinal: null, direction: "into_relation", directed: true },
  { id: "e-cs-out", source: "rel-cs-1", target: "r-span-1", relation_id: "rel:cs:1", role: "span", ordinal: null, direction: "out_of_relation", directed: true },
  { id: "e-it-in", source: "r-sem-c", target: "rel-it-1", relation_id: "rel:it:1", role: "member", ordinal: null, direction: "into_relation", directed: true },
  { id: "e-it-out", source: "rel-it-1", target: "r-sem-t", relation_id: "rel:it:1", role: "theory", ordinal: null, direction: "out_of_relation", directed: true },
  { id: "e-al-in", source: "r-cite-unit", target: "rel-al-1", relation_id: "rel:al:1", role: "source", ordinal: null, direction: "into_relation", directed: true },
  { id: "e-al-out", source: "rel-al-1", target: "r-sem-c", relation_id: "rel:al:1", role: "target", ordinal: null, direction: "out_of_relation", directed: true },
];
const canonicalMarkdownId = "mathscape:canonical-markdown/v1/mathscape.marker.math-ocr.v1/marker-1/pdf-notes";
// md-long is an earlier parse run (PDF pages 1–3); md-1 continues on page 4.
// 「解析这几页」 (harness.canonicalGap): pages 5–6 are a gap until they are parsed.
const canonicalGap = { requests: [] as unknown[], parsed: false, snapshotLoads: 0 };
const gapSource = "## 续篇\n\n新解析出的第 5–6 页。\n";
extraCommands.set("get_canonical_parse_leases", () => ({ now_ms: Date.now(), leases: [] }));
extraCommands.set("parse_canonical_pages", (args) => {
  canonicalGap.requests.push(args.request);
  canonicalGap.parsed = true;
  const pages = { from: 5, to: 6 };
  return { status: "expanded", requested: pages, missing: [pages], marker_ranges: [pages], waited_ms: 1, message: "" };
});
const gapPieces = (): unknown[] => {
  if (sessionStorage.getItem("harness.canonicalGap") !== "1") return [];
  if (!canonicalGap.parsed) return [{ kind: "gap", pages: { from: 5, to: 6 } }];
  return [{
    kind: "segment", conversion_id: "c-new", artifact_id: "md-new",
    snapshot_pages: { from: 5, to: 6 }, pages: { from: 5, to: 6 }, overlap: null, overlap_trimmed: false,
    is_head: false, byte_start: 0, content_hash: "sha256:new",
    blocks: [{ id: "nb1", kind: "heading", range: { start: 0, end: new TextEncoder().encode(gapSource).length } }], markdown: gapSource,
  }];
};
extraCommands.set("get_canonical_reader_projection", () => ({
  canonical_id: canonicalMarkdownId, source_pdf_artifact_id: "pdf-notes", head_artifact_id: "md-1", total_pages: 4,
  coverage: { covered: [{ from: 1, to: 4 }], missing: [], head_covered: [{ from: 4, to: 4 }] },
  skipped: [],
  pieces: [
    {
      kind: "segment", conversion_id: "c-long", artifact_id: "md-long",
      snapshot_pages: { from: 1, to: 3 }, pages: { from: 1, to: 3 }, overlap: null, overlap_trimmed: false,
      is_head: false, byte_start: 0, content_hash: "sha256:long", blocks: longBlocks, markdown: longSource,
    },
    {
      kind: "segment", conversion_id: "c1", artifact_id: "md-1",
      snapshot_pages: { from: 4, to: 4 }, pages: { from: 4, to: 4 }, overlap: null, overlap_trimmed: false,
      is_head: true, byte_start: 0, content_hash: "sha256:test",
      blocks: [{ id: "b1", kind: "heading", range: { start: 0, end: mdBytes.length } }], markdown: mdSource,
    },
    ...gapPieces(),
  ],
}));
// A1: local Markdown import. The picker and a drop both answer with a batch;
// the imported file then exists as a conversion-less text/markdown artifact.
const importedParts = ["# 扩散模型笔记\n", "前向过程 $q(x_t\\mid x_0)$ 是确定的加噪。\n", "![示意图](images/forward.png)\n"];
const importedSource = importedParts.join("\n");
const importedBlocks = (() => {
  const encoder = new TextEncoder();
  let offset = 0;
  return importedParts.map((part, index) => {
    const length = encoder.encode(part).length;
    const block = { id: "imp-b" + (index + 1), kind: index === 0 ? "heading" : "text", range: { start: offset, end: offset + length } };
    offset += length + 1;
    return block;
  });
})();
const importedMarkdown = {
  artifactId: "md-imported", filename: "扩散模型笔记.md", source: importedSource,
  bytes: new TextEncoder().encode(importedSource),
  // Survives a reload, like the workspace does.
  get imported() { return sessionStorage.getItem("harness.markdownImported") === "1"; },
  set imported(value: boolean) { sessionStorage.setItem("harness.markdownImported", value ? "1" : "0"); },
  calls: [] as Array<{ command: string; paths: string[] | null }>,
  /** What the next import answers: null = picker cancelled. */
  next: "ok" as "ok" | "cancel" | "reject" | "duplicate",
};
const withImportedMaterial = <T extends { artifact_count: number; landscape_graph: { nodes: unknown[] } }>(value: T): T => {
  if (!importedMarkdown.imported) return value;
  value.artifact_count += 1;
  value.landscape_graph.nodes.push({ id: "r-md-imported", element_kind: "entity", domain_id: importedMarkdown.artifactId, domain_kind: "SourceArtifact", relation_kind: null, layer: "source", label: importedMarkdown.filename, summary: "text/markdown · 80 bytes · available", lifecycle: "active", parent: null, boundary: false });
  Object.assign(value, { materials: [{ artifact_id: importedMarkdown.artifactId, filename: importedMarkdown.filename, media_type: "text/markdown", origin: "user_import", recorded_at: "unix:1" }] });
  return value;
};
const answerMarkdownImport = (command: string, paths: string[] | null) => {
  importedMarkdown.calls.push({ command, paths });
  if (importedMarkdown.next === "cancel") return null;
  if (importedMarkdown.next === "reject") {
    return { imported: [], failed: [{ filename: "latin1.md", reason: "Markdown 不是有效的 UTF-8 文本：/tmp/latin1.md" }], snapshot: withImportedMaterial(structuredClone(snapshot)) };
  }
  const outcome = importedMarkdown.next === "duplicate" ? "deduplicated" : "inserted";
  importedMarkdown.imported = true;
  return {
    imported: [{ artifact_id: importedMarkdown.artifactId, content_hash: "sha256:imported", byte_size: importedMarkdown.bytes.length, filename: importedMarkdown.filename, outcome, origin: "user_import" }],
    failed: [],
    snapshot: withImportedMaterial(structuredClone(snapshot)),
  };
};
// A2: a saved static web page. The backend did the fetching and cleaning; here
// it answers with the stored snapshot (Markdown + one image + an unsaved one).
const webSource = "# 秩–零化度定理\n\n维数公式 $\\dim V = \\operatorname{rank} T + \\operatorname{nullity} T$。\n\n![核与像](resources/0123abcd.png)\n\n*[图片未保存：交换图]*\n";
const webBlocks = (() => {
  const encoder = new TextEncoder();
  let offset = 0;
  return webSource.trimEnd().split("\n\n").map((part, index) => {
    const length = encoder.encode(part).length;
    const block = { id: "web-b" + (index + 1), kind: index === 0 ? "heading" : "text", range: { start: offset, end: offset + length } };
    offset += length + 2;
    return block;
  });
})();
const webPng = Uint8Array.from(atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYGBgAAAABQABh6FO1AAAAABJRU5ErkJggg=="), c => c.charCodeAt(0));
const webSnapshot = {
  artifactId: "md-web", imageId: "img-web", title: "秩–零化度定理 | 线性代数笔记", url: "https://example.org/post/rank-nullity",
  source: webSource, bytes: new TextEncoder().encode(webSource),
  get imported() { return sessionStorage.getItem("harness.webImported") === "1"; },
  set imported(value: boolean) { sessionStorage.setItem("harness.webImported", value ? "1" : "0"); },
  get scaffolded() { return sessionStorage.getItem("harness.webScaffolded") === "1"; },
  set scaffolded(value: boolean) { sessionStorage.setItem("harness.webScaffolded", value ? "1" : "0"); },
  calls: [] as string[],
  next: "ok" as "ok" | "dynamic",
};
const withWebMaterial = <T extends { artifact_count: number; landscape_graph?: { nodes: unknown[] } }>(value: T): T => {
  if (!webSnapshot.imported) return value;
  value.artifact_count += 3;
  const existing = (value as { materials?: unknown[] }).materials ?? [];
  Object.assign(value, { materials: [...existing, { artifact_id: webSnapshot.artifactId, filename: webSnapshot.title, media_type: "text/markdown", origin: "web_extract", recorded_at: "unix:2", source_url: webSnapshot.url }] });
  if (value.landscape_graph && !value.landscape_graph.nodes.some((n) => (n as { id?: string }).id === "r-md-web")) {
    value.landscape_graph.nodes.push({
      id: "r-md-web", element_kind: "entity", domain_id: webSnapshot.artifactId, domain_kind: "SourceArtifact",
      relation_kind: null, layer: "source", label: webSnapshot.title, summary: "text/markdown · web_extract",
      lifecycle: "active", parent: null, boundary: false,
    });
  }
  if (value.landscape_graph && webSnapshot.scaffolded && !value.landscape_graph.nodes.some((n) => (n as { id?: string }).id === "r-web-sec-1")) {
    value.landscape_graph.nodes.push({
      id: "r-web-sec-1", element_kind: "entity", domain_id: "mathscape:source-unit/outline-web-1", domain_kind: "SourceSemanticUnit",
      relation_kind: null, layer: "source", label: "秩–零化度定理", summary: "section",
      lifecycle: "active", parent: null, boundary: false,
    });
  }
  return value;
};
extraCommands.set("scaffold_markdown_outline", (args) => {
  const artifactId = String(args.artifactId ?? args.artifact_id ?? "");
  const already = webSnapshot.scaffolded;
  if (artifactId === webSnapshot.artifactId) webSnapshot.scaffolded = true;
  return {
    artifact_id: artifactId,
    created_units: already ? 0 : 1,
    skipped_existing: already ? 1 : 0,
    total_units: 1,
    snapshot: withWebMaterial(withImportedMaterial(structuredClone(snapshot))),
  };
});
extraCommands.set("import_web_page", (args) => {
  webSnapshot.calls.push(String(args.url));
  if (webSnapshot.next === "dynamic") {
    throw new Error("静态提取不到正文：这个页面的内容多半要靠脚本生成。可以把内容另存为 Markdown 后导入");
  }
  webSnapshot.imported = true;
  return {
    imported: {
      artifact_id: webSnapshot.artifactId, title: webSnapshot.title, outcome: "inserted", origin: "web_extract",
      detail: {
        requested_url: String(args.url), final_url: webSnapshot.url, fetched_at: "unix:2", title: webSnapshot.title, author: null,
        extractor: "mathscape-web-extract/1", raw_html: { artifact_id: "html-web", byte_size: 2048 },
        resources: [{ path: "resources/0123abcd.png", artifact_id: webSnapshot.imageId, source_url: "https://example.org/post/img/kernel.png" }],
        skipped_resources: [{ reference: "img/diagram.svg", reason: "不是可显示的 PNG / JPEG / GIF / WebP 图片" }],
      },
    },
    snapshot: withWebMaterial(withImportedMaterial(structuredClone(snapshot))),
  };
});
extraCommands.set("choose_and_import_markdown", () => answerMarkdownImport("choose_and_import_markdown", null));
extraCommands.set("import_markdown_files", (args) => answerMarkdownImport("import_markdown_files", args.paths as string[]));
const dropFiles = (paths: string[]) => {
  const internals = (window as unknown as { __TAURI_INTERNALS__: { runCallback: (id: number, data: unknown) => void } }).__TAURI_INTERNALS__;
  const targets = windowEvents.listeners.filter(listener => listener.event === "tauri://drag-drop");
  for (const { handler } of targets) internals.runCallback(handler, { event: "tauri://drag-drop", id: handler, payload: { paths, position: { x: 10, y: 10 } } });
  return targets.length;
};

extraCommands.set("get_desktop_snapshot", () => {
  canonicalGap.snapshotLoads += 1;
  const custom = (window as unknown as { __CUSTOM_BUNDLE__?: { snapshot: unknown } }).__CUSTOM_BUNDLE__;
  if (custom?.snapshot) return structuredClone(custom.snapshot);
  const value = withWebMaterial(withImportedMaterial(structuredClone(snapshot)));
  if (sessionStorage.getItem("harness.sandbox") === "1") value.landscape_graph.nodes.push(structuredClone(citeNode), structuredClone(citeArtNode));
  // The Markdown snapshots folded into one 「规范解析正文」 node, as the real map shows them.
  if (sessionStorage.getItem("harness.canonical") === "1") {
    const md = (value.landscape_graph.nodes as { id: string }[]).find(node => node.id === "r-md-1");
    Object.assign(md!, {
      domain_id: canonicalMarkdownId, label: "notes.pdf · 规范解析正文",
      openable_artifact_id: "md-1", aliased_artifact_ids: ["md-long", "md-1"],
    });
  }
  if (sessionStorage.getItem("harness.richMap") === "1") {
    (value.landscape_graph.nodes as unknown[]).push(structuredClone(citeNode), ...structuredClone(richMapNodes));
    (value.landscape_graph.edges as unknown[]).push(...structuredClone(richMapEdges));
  }
  // Same backend projection/marks contract as real investigation maps.
  if (sessionStorage.getItem("harness.themeStates") === "1") {
    (value.landscape_graph.nodes as unknown[]).push(
      { id: "r-theme-candidate", element_kind: "entity", domain_id: "theme-candidate", domain_kind: "SemanticEntity", relation_kind: null, layer: "global_semantic", label: "有界性", summary: "概念", lifecycle: "active", parent: null, boundary: false },
      { id: "r-theme-debt", element_kind: "entity", domain_id: "theme-debt", domain_kind: "Debt", relation_kind: null, layer: "global_semantic", label: "Debt：待补假设", summary: "待补紧性条件", lifecycle: "active", parent: null, boundary: false },
    );
    (value as typeof value & { investigation: InvestigationSnapshot }).investigation = {
      investigation_id: "theme-investigation",
      staged: { "theme-candidate": { staged: true, change_set_id: "theme-proposal", change_set_version: 1, change_sets: ["theme-proposal@1"], replaces_revision: null } },
      conflicts: [],
    };
  }
  // Sync ensure: while the harness "Marker" runs, the PDF node says 解析中.
  if (sandboxRound.parsingNow) {
    const pdf = value.landscape_graph.nodes.find((node: { id: string }) => node.id === "r-pdf-notes");
    if (pdf) (pdf as { summary: string | null }).summary = "PDF · 解析中 第3–4页";
  }
  // 「移出地图」: hidden materials leave the map.
  const hiddenNow = hiddenMaterials();
  if (hiddenNow.length) {
    value.landscape_graph.nodes = value.landscape_graph.nodes.filter((node: { domain_id?: string | null }) => !hiddenNow.includes(node.domain_id ?? ""));
  }
  (value as Record<string, unknown>).hidden_materials = hiddenNow;
  return value;
});
const hiddenMaterials = (): string[] => JSON.parse(sessionStorage.getItem("harness.hidden") ?? "[]");
extraCommands.set("hide_materials", (args) => {
  const ids = args.artifactIds as string[];
  sessionStorage.setItem("harness.hidden", JSON.stringify([...new Set([...hiddenMaterials(), ...ids])]));
  return (extraCommands.get("get_desktop_snapshot") as (a: Record<string, unknown>) => unknown)({});
});
extraCommands.set("restore_hidden_materials", () => {
  sessionStorage.removeItem("harness.hidden");
  return (extraCommands.get("get_desktop_snapshot") as (a: Record<string, unknown>) => unknown)({});
});
for (const command of ["list_discovery_runs", "list_parse_jobs", "list_review_items"]) extraCommands.set(command, () => []);
extraCommands.set("get_llm_settings_summary", () => ({ configured: false }));
const mdBytes = new TextEncoder().encode(mdSource);
function tinySamplePdf(): Uint8Array {
  const s1 = "0 0 0 rg BT /F1 14 Tf 24 340 Td (Page 1 Original Statement) Tj ET\n";
  const s2 = "0 0 0 rg BT /F1 14 Tf 24 340 Td (Page 2 Formula C_n^r + C_n^{r+1}) Tj ET\n";
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] /Resources << /Font << /F1 7 0 R >> >> /Contents 5 0 R >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] /Resources << /Font << /F1 7 0 R >> >> /Contents 6 0 R >>",
    `<< /Length ${s1.length} >>\nstream\n${s1}\nendstream`,
    `<< /Length ${s2.length} >>\nstream\n${s2}\nendstream`,
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
  ];
  let data = "%PDF-1.4\n";
  const offsets = [0];
  objects.forEach((body, i) => { offsets.push(data.length); data += `${i + 1} 0 obj\n${body}\nendobj\n`; });
  const xref = data.length;
  data += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  offsets.slice(1).forEach((offset) => { data += `${String(offset).padStart(10, "0")} 00000 n \n`; });
  data += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF`;
  return new TextEncoder().encode(data);
}
const pdfBytes = tinySamplePdf();
const errataState = {
  items: [] as Array<{
    errata_id: string; artifact_id: string; base_content_hash: string;
    first_block_id: string; last_block_id: string; covered_block_ids: string[];
    base_byte_start: number; base_byte_end: number; base_text_hash: string;
    original_text: string; corrected_text: string; status: "active" | "reverted" | "superseded";
    source_kind: "manual" | "discovery_patch"; actor: string; note: string | null;
    verified_pdf_page: number | null; created_at: string; updated_at: string;
  }>,
  reviews: new Map<string, "acknowledged" | "sent_to_sandbox">(),
  seq: 1,
};
const syncMockMarkdownLinkLabels = () => {
  const active = errataState.items.find((e) => e.artifact_id === "md-1" && e.status === "active");
  const label = active ? active.corrected_text.replace(/^#+\s*/, "").trim().slice(0, 32) : "正确表述";
  for (const link of links) {
    if (link.target_kind === "markdown" && link.target_id === "md-1") {
      link.target_label = label;
      if (link.target.kind === "markdown") {
        link.target.label = label;
        link.target.excerpt = active ? active.corrected_text : mdSource;
      }
    }
  }
};
extraCommands.set("list_markdown_errata", (args) =>
  structuredClone(errataState.items.filter((e) => e.artifact_id === String(args.artifactId) && e.status === "active")),
);
extraCommands.set("save_markdown_errata", (args) => {
  const req = args.request as { artifact_id: string; first_block_id: string; last_block_id: string; corrected_text: string; note?: string | null; verified_pdf_page?: number | null };
  const superseded: string[] = [];
  for (const prev of errataState.items) {
    if (prev.artifact_id === req.artifact_id && prev.status === "active") {
      prev.status = "superseded";
      superseded.push(prev.errata_id);
    }
  }
  const entry = {
    errata_id: `mathscape:markdown-errata/app-${errataState.seq++}`,
    artifact_id: req.artifact_id,
    base_content_hash: "sha256:test",
    first_block_id: req.first_block_id,
    last_block_id: req.last_block_id,
    covered_block_ids: [req.first_block_id],
    base_byte_start: 0,
    base_byte_end: mdBytes.length,
    base_text_hash: "sha256:orig",
    original_text: mdSource,
    corrected_text: req.corrected_text,
    status: "active" as const,
    source_kind: "manual" as const,
    actor: "mathscape:actor/desktop-user",
    note: req.note ?? null,
    verified_pdf_page: req.verified_pdf_page ?? null,
    created_at: "2026-11-19T00:00:00Z",
    updated_at: "2026-11-19T00:00:00Z",
  };
  errataState.items.push(entry);
  syncMockMarkdownLinkLabels();
  return { errata: structuredClone(entry), superseded_ids: superseded, affected_unit_ids: ["unit-thm"] };
});
extraCommands.set("revert_markdown_errata", (args) => {
  const target = errataState.items.find((e) => e.errata_id === String(args.errataId));
  if (!target) throw new Error("未找到勘误记录");
  target.status = "reverted";
  syncMockMarkdownLinkLabels();
  return { errata: structuredClone(target), affected_unit_ids: ["unit-thm"] };
});
extraCommands.set("mark_errata_unit_reviewed", (args) => {
  const unitId = String(args.unitId);
  const errataIds = (args.errataIds as string[]) ?? [];
  const decision = String(args.decision) as "acknowledged" | "sent_to_sandbox";
  for (const eid of errataIds) errataState.reviews.set(`${unitId}:${eid}`, decision);
  return errataIds.length;
});
extraCommands.set("list_unreviewed_errata_units", () => {
  const active = errataState.items.filter((e) => e.artifact_id === "md-1" && e.status === "active");
  const unreviewed = active.filter((e) => errataState.reviews.get(`unit-thm:${e.errata_id}`) !== "acknowledged");
  return unreviewed.length ? { "unit-thm": unreviewed.length } : {};
});
const contentFailures = new Set<string>();
const contentRequests: string[] = [];
const detailRequests: string[] = [];
const sourceDetailBehavior = { delayMs: 0, failIds: [] as string[] };
extraCommands.set("get_source_node_detail", async (args) => {
  const id = String(args.nodeId);
  detailRequests.push(id);
  if (sourceDetailBehavior.delayMs) await new Promise(resolve => setTimeout(resolve, sourceDetailBehavior.delayMs));
  if (sourceDetailBehavior.failIds.includes(id)) throw new Error("来源对象读取失败");
  const active = errataState.items.filter((e) => e.artifact_id === "md-1" && e.status === "active");
  const unreviewed = active.filter((e) => errataState.reviews.get(`${id}:${e.errata_id}`) !== "acknowledged");
  const effectiveExcerpt = active.length ? active[active.length - 1].corrected_text : mdSource;
  return {
    node_id: id, kind: "SourceSemanticUnit", display_title: "定理 3.2", unit_kind: "statement", parent: null,
    artifact_id: "md-1", byte_range: { start: 0, end: mdBytes.length }, excerpt: effectiveExcerpt,
    markdown_block_ids: ["b1"], payload: {},
    pdf_backlink: { kind: "exact_pdf_pages", pdf_artifact_id: "pdf-notes", pdf_page_indices: [1], marker_page_ids: [1] },
    errata_review: unreviewed.length ? {
      unit_id: id,
      items: unreviewed.map((e) => ({
        errata_id: e.errata_id,
        artifact_id: e.artifact_id,
        first_block_id: e.first_block_id,
        last_block_id: e.last_block_id,
        original_text: e.original_text,
        corrected_text: e.corrected_text,
        source_kind: e.source_kind,
        updated_at: e.updated_at,
        sent_to_sandbox: errataState.reviews.get(`${id}:${e.errata_id}`) === "sent_to_sandbox",
      })),
    } : undefined,
  };
});
extraCommands.set("get_source_backlink", () => ({
  kind: "exact_pdf_pages", pdf_artifact_id: "pdf-notes", pdf_page_indices: [1], marker_page_ids: [1],
}));
const harnessStudyMarks = new Map<string, string>();
extraCommands.set("set_study_marks", (args) => {
  const updates = (args.updates as Array<{ object_id: string; status: string }>) ?? [];
  for (const u of updates) harnessStudyMarks.set(u.object_id, u.status);
  return updates.map((u) => ({ object_id: u.object_id, status: u.status, updated_at: "unix:1", note: null }));
});
extraCommands.set("semantic_learning_view", () => {
  const custom = (window as unknown as { __CUSTOM_BUNDLE__?: { learningView: unknown } }).__CUSTOM_BUNDLE__;
  if (custom?.learningView) return structuredClone(custom.learningView);
  const materials: unknown[] = [
    {
      artifact_id: "md-1",
      units: [
        {
          unit_id: citeUnitId,
          unit_title: "引理 1.4",
          alignment_id: "rel:al:1",
          entity_id: "sem-c",
          entity_label: "概念：收敛数列",
          relation: "expresses",
          label: "新的",
          seen_in: [],
          only_differs_by: ["仅在度量空间下给出"],
        },
      ],
      new_conventions: [],
      conventions_detail: [],
      open_debts: [],
      outline_units: [
        {
          unit_id: "unit-thm",
          unit_title: "定理 3.2",
          unit_kind: "section",
          parent_unit: null,
          study_status: harnessStudyMarks.get("unit-thm") ?? "unread",
          category: "unaligned",
          targets: [],
        },
        {
          unit_id: citeUnitId,
          unit_title: "引理 1.4",
          unit_kind: "statement",
          parent_unit: "unit-thm",
          study_status: harnessStudyMarks.get(citeUnitId) ?? "unread",
          category: "fresh",
          targets: [
            {
              alignment_id: "rel:al:1",
              entity_id: "sem-c",
              entity_label: "概念：收敛数列",
              relation: "expresses",
              only_differs_by: ["仅在度量空间下给出"],
              seen_in: [],
              mastered_in: [],
            },
          ],
        },
        {
          unit_id: "unit-ex",
          unit_title: "例 4",
          unit_kind: "example",
          parent_unit: "unit-thm",
          study_status: harnessStudyMarks.get("unit-ex") ?? "unread",
          category: "unaligned",
          targets: [],
        },
      ],
    },
  ];
  if (webSnapshot.imported) {
    materials.push({
      artifact_id: webSnapshot.artifactId,
      units: [],
      new_conventions: [],
      conventions_detail: [],
      open_debts: [],
      outline_units: webSnapshot.scaffolded
        ? [{
            unit_id: "mathscape:source-unit/outline-web-1",
            unit_title: "秩–零化度定理",
            unit_kind: "section",
            parent_unit: null,
            study_status: "unread",
            category: "unaligned",
            targets: [],
          }]
        : [],
    });
  }
  return { materials };
});
const longParts = Array.from({ length: 30 }, (_, i) => `## 第 ${i + 1} 节\n\n这是第 ${i + 1} 段用于验证长文档滚动锚定不漂移的正文内容，包含公式 $a_{${i + 1}} = ${i + 1}^2$。\n\n`);
const longSource = longParts.join("");
const longBytes = new TextEncoder().encode(longSource);
const longBlocks = (() => {
  const out: Array<{ id: string; kind: string; range: { start: number; end: number } }> = [];
  let cursor = 0;
  longParts.forEach((part, idx) => {
    const len = new TextEncoder().encode(part).length;
    out.push({ id: `lb-${idx + 1}`, kind: "text", range: { start: cursor, end: cursor + len } });
    cursor += len;
  });
  return out;
})();

extraCommands.set("get_artifact_content_info", (args) => {
  const id = String(args.artifactId);
  contentRequests.push(id);
  if (contentFailures.has(id)) throw new Error("Artifact 不存在");
  if (id === "md-1") return { artifact_id: id, media_type: "text/markdown", byte_size: mdBytes.length, contexts: [{ conversion_id: "c1", paths: [{ path: "notes.md", artifact_id: "md-1" }] }] };
  if (id === "md-long") return { artifact_id: id, media_type: "text/markdown", byte_size: longBytes.length, contexts: [{ conversion_id: "c-long", paths: [{ path: "long.md", artifact_id: "md-long" }] }] };
  if (id === "pdf-notes") return { artifact_id: id, media_type: "application/pdf", byte_size: pdfBytes.length, contexts: [] };
  if (id === importedMarkdown.artifactId && importedMarkdown.imported) return { artifact_id: id, media_type: "text/markdown", byte_size: importedMarkdown.bytes.length, contexts: [] };
  if (id === webSnapshot.artifactId && webSnapshot.imported) return { artifact_id: id, media_type: "text/markdown", byte_size: webSnapshot.bytes.length, contexts: [], resources: [{ path: "resources/0123abcd.png", artifact_id: webSnapshot.imageId }] };
  if (id === webSnapshot.imageId && webSnapshot.imported) return { artifact_id: id, media_type: "image/png", byte_size: webPng.length, contexts: [] };
  const routeBuf = routeReadings.get(id);
  if (routeBuf) {
    const view = new DataView(routeBuf);
    if (view.getUint8(0) === 0) {
      return { artifact_id: id, media_type: "text/markdown", byte_size: routeBuf.byteLength - 1, contexts: [] };
    }
    if (view.getUint8(0) === 1) {
      return { artifact_id: id, media_type: "application/pdf", byte_size: routeBuf.byteLength - 9, contexts: [] };
    }
  }
  throw new Error("artifact not found: " + id);
});
extraCommands.set("read_artifact_bytes", (args) => {
  const id = String(args.artifactId);
  const offset = Number(args.offset ?? 0);
  const length = Number(args.length ?? 0);
  if (id === "md-1") return mdBytes.slice(offset, offset + length).buffer;
  if (id === "md-long") return longBytes.slice(offset, offset + length).buffer;
  if (id === importedMarkdown.artifactId) return importedMarkdown.bytes.slice(offset, offset + length).buffer;
  if (id === webSnapshot.artifactId) return webSnapshot.bytes.slice(offset, offset + length).buffer;
  if (id === webSnapshot.imageId) return webPng.slice(offset, offset + length).buffer;
  if (id === "pdf-notes") return pdfBytes.slice(offset, offset + length).buffer;
  const routeBuf = routeReadings.get(id);
  if (routeBuf) {
    const view = new DataView(routeBuf);
    const body = view.getUint8(0) === 0 ? new Uint8Array(routeBuf, 1) : new Uint8Array(routeBuf, 9);
    return body.slice(offset, offset + length).buffer;
  }
  return new ArrayBuffer(0);
});
extraCommands.set("get_markdown_document", (args) => {
  const routeId = String(args.artifactId);
  const routeBuf = routeReadings.get(routeId);
  if (routeBuf && new DataView(routeBuf).getUint8(0) === 0) {
    const raw = new Uint8Array(routeBuf, 1);
    const text = new TextDecoder().decode(raw);
    const hash = routeId.replace(/^mathscape:artifact\/sha256\//, "sha256:");
    return {
      schema_version: "mathscape.anchored-markdown.v1",
      artifact_id: routeId,
      conversion_id: null,
      source: text,
      blocks: [{ id: "b-route-0", kind: "paragraph", range: { start: 0, end: raw.byteLength } }],
      snapshot: { artifact_id: routeId, conversion_id: null, content_hash: hash, anchor_scheme: "mathscape-markdown-blocks-1", fingerprint: "fp-route", byte_size: raw.byteLength },
    };
  }
  if (String(args.artifactId) === webSnapshot.artifactId) {
    return {
      schema_version: "mathscape.anchored-markdown.v1",
      artifact_id: webSnapshot.artifactId,
      conversion_id: null,
      source: webSnapshot.source,
      blocks: webBlocks,
      snapshot: { artifact_id: webSnapshot.artifactId, conversion_id: null, content_hash: "sha256:web", anchor_scheme: "mathscape-markdown-blocks-1", fingerprint: "fp-web", byte_size: webSnapshot.bytes.length },
    };
  }
  if (String(args.artifactId) === importedMarkdown.artifactId) {
    return {
      schema_version: "mathscape.anchored-markdown.v1",
      artifact_id: importedMarkdown.artifactId,
      conversion_id: null,
      source: importedMarkdown.source,
      blocks: importedBlocks,
      snapshot: { artifact_id: importedMarkdown.artifactId, conversion_id: null, content_hash: "sha256:imported", anchor_scheme: "mathscape-markdown-blocks-1", fingerprint: "fp-imported", byte_size: importedMarkdown.bytes.length },
    };
  }
  if (String(args.artifactId) === "md-long") {
    return {
      schema_version: "mathscape.anchored-markdown.v1",
      artifact_id: "md-long",
      conversion_id: "c-long",
      source: longSource,
      blocks: longBlocks,
      snapshot: { artifact_id: "md-long", conversion_id: "c-long", content_hash: "sha256:long", anchor_scheme: "mathscape-markdown-blocks-1", fingerprint: "fp-md-long", byte_size: longBytes.length },
    };
  }
  return {
    schema_version: "mathscape.anchored-markdown.v1",
    artifact_id: "md-1",
    conversion_id: "c1",
    source: mdSource,
    blocks: [{ id: "b1", kind: "heading", range: { start: 0, end: mdBytes.length } }],
    snapshot: { artifact_id: "md-1", conversion_id: "c1", content_hash: "sha256:test", anchor_scheme: "mathscape-markdown-blocks-1", fingerprint: "fp-md-1", byte_size: mdBytes.length },
  };
});

// N3d: a stand-in for search_workspace. Ranking is covered by the Rust
// tests; this returns real target shapes so navigation runs end to end.
const searchBehavior = { delayMs: 0, delays: {} as Record<string, number>, failNext: "", calls: [] as Array<{ text: string; include_trashed?: boolean; include_shelf?: boolean }> };
const materials = [{ id: "pdf-notes", title: "notes" }, { id: "md-1", title: "正确表述.md" }];
extraCommands.set("search_workspace", async (args) => {
  const query = args.query as { text: string; include_trashed?: boolean; include_shelf?: boolean };
  searchBehavior.calls.push(structuredClone(query));
  const delay = searchBehavior.delays[query.text] ?? searchBehavior.delayMs;
  if (delay) await new Promise(resolve => setTimeout(resolve, delay));
  if (searchBehavior.failNext) { const message = searchBehavior.failNext; searchBehavior.failNext = ""; throw new Error(message); }
  const needle = query.text.trim().toLowerCase();
  const hit = (kind: string, id: string, title: string, subtitle: string, target: unknown, trashed = false) => {
    const at = title.toLowerCase().indexOf(needle);
    return at < 0 ? [] : [{ kind, id, title, subtitle, matched_alias: null, score: 50, highlights: [[at, at + needle.length]], trashed, target }];
  };
  const shelfHits = query.include_shelf
    ? curationBoard.requests.flatMap(entry =>
        entry.items
          .filter(item => item.state === "shelved" && item.shelf_path)
          .flatMap(item => hit(
            "shelf",
            String(item.shelf_path),
            String(item.title ?? item.shelf_path),
            `问题资料区 · ${String(item.shelf_path)}`,
            { kind: "shelf_file", shelf_path: String(item.shelf_path), inquiry_id: entry.request.inquiry_id ?? null, title: String(item.title ?? item.shelf_path) },
          )),
      )
    : [];
  const groups = [
    { kind: "note", label: "手稿", hits: [...documents.values()].filter(d => query.include_trashed || notes.get(d.document_id)?.lifecycle !== "trashed")
      .flatMap(d => hit("note", d.document_id, d.title, notes.get(d.document_id)?.lifecycle === "trashed" ? "手稿 · 回收站" : "手稿", { kind: "ink_note", document_id: d.document_id }, notes.get(d.document_id)?.lifecycle === "trashed")) },
    { kind: "source_unit", label: "来源单元", hits: [...sourceLabels, ["unit-ghost", "定理 9.9（不在地图）"]].flatMap(([id, label]) => hit("source_unit", id, label, "命题", { kind: "source_object", object_id: id })) },
    { kind: "material", label: "材料", hits: materials.flatMap(m => hit("material", m.id, m.title, "材料", { kind: "artifact", artifact_id: m.id })) },
    { kind: "snapshot", label: "命名快照", hits: [...snapshots.values()].flat().filter(sn => sn.label && (query.include_trashed || notes.get(sn.document_id)?.lifecycle !== "trashed"))
      .flatMap(sn => hit("snapshot", sn.snapshot_id, sn.label!, `${documents.get(sn.document_id)!.title} · 第 ${sn.through_seq} 步`, { kind: "ink_snapshot", snapshot_id: sn.snapshot_id, artifact_id: sn.artifact_id, document_id: sn.document_id })) },
    { kind: "shelf", label: "问题资料区", hits: shelfHits },
  ].filter(group => needle && group.hits.length).map(group => ({ ...group, total: group.hits.length }));
  return { query: query.text, total: groups.reduce((sum, group) => sum + group.total, 0), groups };
});

// H5: the Tauri window. getCurrentWindow().onCloseRequested registers through
// plugin:event|listen; a test fires the close request with requestWindowClose()
// and checks whether the app let the window be destroyed.
mockWindows("main");
const windowEvents = { listeners: [] as Array<{ event: string; handler: number }>, destroyed: 0 };
extraCommands.set("plugin:event|listen", (args) => {
  const handler = Number(args.handler);
  windowEvents.listeners.push({ event: String(args.event), handler });
  return handler;
});
extraCommands.set("plugin:event|unlisten", () => null);
extraCommands.set("plugin:window|destroy", () => { windowEvents.destroyed += 1; return null; });
const requestWindowClose = () => {
  const internals = (window as unknown as { __TAURI_INTERNALS__: { runCallback: (id: number, data: unknown) => void } }).__TAURI_INTERNALS__;
  const targets = windowEvents.listeners.filter(listener => listener.event === "tauri://close-requested");
  for (const { handler } of targets) internals.runCallback(handler, { event: "tauri://close-requested", id: handler, payload: null });
  return targets.length;
};

// S1 sandbox: the in-window binding survives the reload the switch triggers
// (sessionStorage), like DesktopState survives a webview reload.
const sandboxSession = { sandbox_session_id: "sbx_demo", state: "active", checkpoint_id: "ckpt_demo", checkpoint_digest: null,
  created_at: "2026-10-31T09:00:00+08:00", last_exported_at: null, export_count: 0, discarded_at: null, workspace_root: "/sandbox/sessions/sbx_demo/workspace" };
const sandboxCalls: Array<{ command: string; args: Record<string, unknown> }> = [];
const workspaceStatus = () => {
  const inSandbox = sessionStorage.getItem("harness.sandbox") === "1";
  return {
    motherWorkspaceRoot: "/w",
    currentWorkspaceRoot: inSandbox ? sandboxSession.workspace_root : "/w",
    dialogueSessionId: inSandbox ? "sbx_demo" : "workspace",
    sandbox: inSandbox ? { sandboxSessionId: "sbx_demo", checkpointId: "ckpt_demo", workspaceRoot: sandboxSession.workspace_root } : null,
  };
};
const transcript: Array<Record<string, unknown>> = [];
type HarnessThreadRecord = {
  thread_id: string;
  created_at: string;
  title?: string | null;
  pinned?: boolean;
  archived?: boolean;
  trashed_at?: string | null;
};
// Dialogue threads share the one sandbox copy; only the active one takes messages.
const dialogueThreads: { threads: HarnessThreadRecord[]; active: string; rounds: number } = {
  threads: [{ thread_id: "d1", created_at: "2026-10-31T09:00:00+08:00" }],
  active: "d1",
  rounds: 0,
};
const sandboxEvents: Array<Record<string, unknown>> = [];
const emitDialogue = (payload: Record<string, unknown>) => {
  const internals = (window as unknown as { __TAURI_INTERNALS__: { runCallback: (id: number, data: unknown) => void } }).__TAURI_INTERNALS__;
  for (const { handler } of windowEvents.listeners.filter(listener => listener.event === "sandbox://dialogue")) {
    internals.runCallback(handler, { event: "sandbox://dialogue", id: handler, payload });
  }
};
extraCommands.set("sandbox_workspace_status", () => workspaceStatus());
extraCommands.set("sandbox_overview", () => ({
  sandboxRoot: "/sandbox", defaultExportDir: "/sandbox/exports", currentWorkspaceRoot: workspaceStatus().currentWorkspaceRoot,
  workspace: workspaceStatus(),
  checkpoints: [{ checkpoint_id: "ckpt_demo", label: "demo", root: "/w", registered_at: "2026-10-31T08:59:00+08:00" }],
  sessions: [sandboxSession],
}));
extraCommands.set("sandbox_enter_session", (args) => { sandboxCalls.push({ command: "enter", args }); sessionStorage.setItem("harness.sandbox", "1"); return workspaceStatus(); });
extraCommands.set("sandbox_return_to_mother", (args) => { sandboxCalls.push({ command: "return", args }); sessionStorage.removeItem("harness.sandbox"); return workspaceStatus(); });
let harnessModel = "gpt-test";
let harnessBackend = "codex";
const harnessBackends = [
  { backend: "codex", program: "codex", available: true, probes: [{ capability: "codex", state: "available", found_version: "0.124.0", install_hint: null }] },
  { backend: "opencode", program: "opencode", available: true, probes: [{ capability: "opencode", state: "available", found_version: "1.19.6", install_hint: null }] },
];
// Placeholder catalog in the real models_cache.json shape (levels + default).
const levels = (...ids: string[]) => ids.map((id) => ({ id, description: `harness ${id}` }));
const harnessModels: { id: string; displayName: string; reasoningEfforts?: { id: string; description: string }[]; defaultReasoningEffort?: string }[] = [
  { id: "gpt-test", displayName: "GPT Test", reasoningEfforts: levels("low", "medium", "high", "xhigh", "max", "ultra"), defaultReasoningEffort: "low" },
  { id: "gpt-alt", displayName: "GPT Alt", reasoningEfforts: levels("low", "medium", "high", "xhigh", "max"), defaultReasoningEffort: "medium" },
];
let harnessEffort: string | null = "high";
const harnessEntry = () => harnessModels.find((model) => model.id === harnessModel);
const agentStatus = () => {
  const entry = harnessEntry();
  const efforts = entry?.reasoningEfforts ?? [];
  return {
    backend: harnessBackend,
    program: harnessBackend,
    backends: harnessBackends,
    backendSelection: true,
    codexProgram: "codex",
    mcpProgram: "mathscape",
    tools: ["1", "2", "3", "4", "5", "6", "7", "8"],
    probes: harnessBackends.find((item) => item.backend === harnessBackend)!.probes,
    available: harnessBackends.find((item) => item.backend === harnessBackend)!.available,
    model: harnessModel,
    models: harnessModels,
    modelSelection: true,
    effort: harnessEffort,
    efforts: harnessBackend === "opencode" ? [] : efforts,
    effortSelection: harnessBackend !== "opencode" && efforts.length > 0,
  };
};
extraCommands.set("sandbox_agent_status", () => agentStatus());
extraCommands.set("sandbox_set_backend", (args) => {
  const backend = harnessBackends.find((item) => item.backend === args.backend);
  if (!backend?.available) throw new Error("执行器未安装或不可用");
  harnessBackend = backend.backend;
  sandboxCalls.push({ command: "set_backend", args });
  return agentStatus();
});
extraCommands.set("sandbox_set_model", (args) => {
  const id = String(args.modelId ?? "").trim();
  if (!id) throw new Error("model id required");
  harnessModel = id;
  if (!harnessModels.some((model) => model.id === id)) {
    harnessModels.push({ id, displayName: id });
  }
  // Same rule as the Codex adapter: an effort the new model does not list
  // falls back to that model's default.
  const entry = harnessEntry();
  if (harnessEffort && entry?.reasoningEfforts?.length && !entry.reasoningEfforts.some((e) => e.id === harnessEffort)) {
    harnessEffort = entry.defaultReasoningEffort ?? harnessEffort;
  }
  sandboxCalls.push({ command: "set_model", args });
  return agentStatus();
});
extraCommands.set("sandbox_set_effort", (args) => {
  const effort = String(args.effort ?? "").trim();
  const entry = harnessEntry();
  if (!effort) throw new Error("effort required");
  if (entry?.reasoningEfforts?.length && !entry.reasoningEfforts.some((e) => e.id === effort)) {
    throw new Error(`model ${harnessModel} does not support reasoning effort ${effort}`);
  }
  harnessEffort = effort;
  sandboxCalls.push({ command: "set_effort", args });
  return agentStatus();
});
/** `cite`: the round reads the canonical unit with graph.get and answers
 * with its id plus LaTeX (A-PR3 chips / echo / KaTeX). */
/** `act` (Map Scene Player second slice): the round instead runs one
 * Act tool — search typewriter, pdf.outline 目录 window, ink/pdf.page_image 页图 window. */
type SandboxAct = "" | "search" | "outline" | "outline_empty" | "page_image" | "page_image_meta" | "pdf_page_image" | "pdf_page_image_meta" | "parsing";
/** `script` (fourth slice): the round replays real tool steps (from
 * tests/fixtures/scene-tool-events.json) with their own call / result times. */
interface ScriptStep { id: string; tool: string; args: unknown; result?: unknown; status?: string; callAt: number; resultAt?: number }
const sandboxRound: { delayMs: number; gapMs: number; cite: boolean; act: SandboxAct; parsingNow: boolean; script: ScriptStep[] | null; replyText?: string; holdFinish?: boolean } = { delayMs: 30, gapMs: 0, cite: false, act: "", parsingNow: false, script: null };
/** 1×1 PNG for the page-image window. */
const tinyPng = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
function actStep(act: Exclude<SandboxAct, "">): { tool: string; args: Record<string, unknown>; result: Record<string, unknown> } {
  switch (act) {
    case "search": {
      const structured = { status: "ok", query: "紧集 开覆盖", total: 2, groups: [
        { kind: "source_unit", hits: [{ id: "h1", target: { kind: "source_object", object_id: citeUnitId } }] },
        { kind: "artifact", hits: [{ id: "h2", target: { kind: "artifact", artifact_id: "pdf-notes" } }] },
      ] };
      return { tool: "workspace.search", args: { query: "紧集 开覆盖" }, result: { content: [{ type: "text", text: JSON.stringify(structured) }], structuredContent: structured, isError: false } };
    }
    case "outline":
    case "outline_empty": {
      const entries = act === "outline" ? [
        { title: "第一章 拓扑空间", level: 1, pdf_page_index: 0 },
        { title: "1.1 紧集", level: 2, pdf_page_index: 1 },
      ] : [];
      const structured = { status: "ok", artifact_id: "pdf-notes", entries, total_entries: entries.length, total_pages: 2 };
      return { tool: "pdf.outline", args: { artifact_id: "pdf-notes" }, result: { content: [{ type: "text", text: JSON.stringify(structured) }], structuredContent: structured, isError: false } };
    }
    case "parsing": {
      // Scanned pages: material.read blocks while Marker parses (sync ensure).
      const structured = {
        status: "ok", artifact_id: "pdf-notes", content_type: "markdown", total_pages: 12,
        details: {
          ensure: { status: "expanded", requested: { from: 3, to: 4 }, marker_range: { from: 3, to: 4 } },
          map_signal: { kind: "parsing", label: "解析中", node_id: "pdf-notes", pages: { from: 3, to: 4 }, phase: "done", waited_ms: 0 },
        },
      };
      return { tool: "material.read", args: { artifact_id: "pdf-notes", locator: { pdf_pages: { from: 3, to: 4 } } }, result: { content: [{ type: "text", text: JSON.stringify(structured) }], structuredContent: structured, isError: false } };
    }
    case "page_image":
    case "page_image_meta": {
      const meta = { status: "ok", truncated: false, node_id: "ink-doc-1", source: { kind: "note", node_id: "ink-doc-1", document_id: "ink-doc-1", note_title: "手稿 A" }, page: { id: "p0", index: 0, width: 800, height: 1000 }, page_count: 3, image: { format: "png", width: 1, height: 1, scale: 1 } };
      const content: unknown[] = [{ type: "text", text: JSON.stringify(meta) }];
      if (act === "page_image") content.push({ type: "image", data: tinyPng, mimeType: "image/png" });
      return { tool: "ink.page_image", args: { node_id: "ink-doc-1", page_index: 0 }, result: { content, isError: false } };
    }
    case "pdf_page_image":
    case "pdf_page_image_meta": {
      const meta = { status: "ok", truncated: false, artifact_id: "pdf-notes", page: 2, page_count: 5, page_size: { width: 612, height: 792, unit: "pt", rotation: 0 }, image: { format: "png", width: 1, height: 1, scale: 1, bytes: 68, sha256: "x" }, renderer: "hayro-0.8" };
      const content: unknown[] = [{ type: "text", text: JSON.stringify(meta) }];
      if (act === "pdf_page_image") content.push({ type: "image", data: tinyPng, mimeType: "image/png" });
      return { tool: "pdf.page_image", args: { artifact_id: "pdf-notes", page: 2 }, result: { content, isError: false } };
    }
  }
}
interface HarnessPendingQuestion {
  questionId: string;
  roundId: string;
  threadId: string;
  question: string;
  options?: string[];
  inkRequested: boolean;
  state: string;
  createdAt: string;
}
const pendingQuestions: HarnessPendingQuestion[] = [];
const inkSnapshots = [
  {
    snapshotId: "mathscape:ink-snapshot/snap_demo_01",
    documentId: "ink-doc-1",
    documentTitle: "手稿 A",
    label: "第一步恒等变形",
    createdAt: "2026-11-23T10:00:00Z",
  },
];
const activePendingQuestions = () => structuredClone(pendingQuestions.filter((q) => q.state === "pending"));
const activeInkSnapshots = () =>
  pendingQuestions.some((q) => q.state === "pending" && q.inkRequested) ? structuredClone(inkSnapshots) : [];

const sessionDialogue = (args: Record<string, unknown>) => ({
  sandboxSessionId: String(args.sandboxSessionId),
  transcript: structuredClone(transcript),
  events: structuredClone(sandboxEvents),
  activeRoundId: null,
  threads: structuredClone(dialogueThreads.threads),
  activeThreadId: dialogueThreads.active,
  pendingQuestions: activePendingQuestions(),
  inkSnapshots: activeInkSnapshots(),
});
extraCommands.set("sandbox_session_dialogue", sessionDialogue);
const nextHarnessThreadId = () => {
  const max = dialogueThreads.threads.reduce((acc, item) => {
    const n = Number(/^d(\d+)$/.exec(item.thread_id)?.[1] ?? 0);
    return Math.max(acc, n);
  }, 1);
  return `d${max + 1}`;
};
extraCommands.set("sandbox_new_dialogue_thread", (args) => {
  sandboxCalls.push({ command: "new_thread", args });
  const activeMeta = dialogueThreads.threads.find((t) => t.thread_id === dialogueThreads.active);
  const reusable = activeMeta && !activeMeta.trashed_at && !activeMeta.archived && !activeMeta.title;
  const used = transcript.some((entry) => (entry.thread_id ?? "d1") === dialogueThreads.active && entry.role === "user");
  if (!reusable || used) {
    const last = dialogueThreads.threads.at(-1);
    if (
      last &&
      last.thread_id !== dialogueThreads.active &&
      !last.trashed_at &&
      !last.archived &&
      !last.title &&
      !transcript.some((entry) => (entry.thread_id ?? "d1") === last.thread_id)
    ) {
      dialogueThreads.active = last.thread_id;
    } else {
      const id = nextHarnessThreadId();
      dialogueThreads.threads.push({ thread_id: id, created_at: new Date().toISOString() });
      dialogueThreads.active = id;
    }
  }
  return sessionDialogue(args);
});
extraCommands.set("sandbox_activate_dialogue_thread", (args) => {
  sandboxCalls.push({ command: "activate_thread", args });
  const target = String(args.threadId);
  const found = dialogueThreads.threads.find((t) => t.thread_id === target);
  if (!found) {
    throw new Error(`未知对话：${target}`);
  }
  if (found.trashed_at) {
    throw new Error(`对话 ${target} 已在回收站中，请先恢复后再继续此对话`);
  }
  found.archived = false;
  dialogueThreads.active = target;
  return sessionDialogue(args);
});
extraCommands.set("sandbox_update_dialogue_thread", (args) => {
  sandboxCalls.push({ command: "update_thread", args });
  const target = String(args.threadId);
  const patch = (args.patch ?? {}) as {
    title?: string;
    pinned?: boolean;
    archived?: boolean;
    trashed?: boolean;
  };
  const found = dialogueThreads.threads.find((t) => t.thread_id === target);
  if (!found) throw new Error(`未知对话：${target}`);
  const hiding = patch.trashed === true || patch.archived === true;
  if (hiding && pendingQuestions.some((q) => q.state === "pending" && (q.threadId || "d1") === target)) {
    throw new Error("该对话还有待回答的问题，请先回答或取消后再操作");
  }
  if (patch.trashed === true) {
    if (!found.trashed_at) found.trashed_at = new Date().toISOString();
    found.pinned = false;
    found.archived = false;
  } else if (patch.trashed === false) {
    found.trashed_at = null;
  }
  if (typeof patch.title === "string") {
    const trimmed = patch.title.trim();
    found.title = trimmed.length > 0 ? trimmed.slice(0, 120) : null;
  }
  if (typeof patch.pinned === "boolean") {
    if (patch.pinned && found.trashed_at) throw new Error("回收站中的对话请先恢复后再置顶");
    found.pinned = patch.pinned;
  }
  if (typeof patch.archived === "boolean") {
    if (patch.archived && found.trashed_at) throw new Error("回收站中的对话请先恢复后再归档");
    found.archived = patch.archived;
  }
  if ((found.trashed_at || found.archived) && dialogueThreads.active === target) {
    const candidate =
      [...dialogueThreads.threads].reverse().find((t) => !t.trashed_at && !t.archived && t.thread_id !== target) ??
      [...dialogueThreads.threads].reverse().find((t) => !t.trashed_at && t.thread_id !== target);
    if (candidate) {
      dialogueThreads.active = candidate.thread_id;
    } else if (found.trashed_at) {
      const id = nextHarnessThreadId();
      dialogueThreads.threads.push({ thread_id: id, created_at: new Date().toISOString() });
      dialogueThreads.active = id;
    }
  }
  return sessionDialogue(args);
});
// "讲给小π听": one listening round; the reply is copied into the receipt
// before `round_finished`, as Desktop does.
// Curation (docs/proposals/inquiry-curation-v0.1.md): an in-memory board;
// an approved round "runs" for 150 ms, then proposes two items.
type HarnessCuration = { request: Record<string, unknown> & { request_id: string; state: string }; items: Array<Record<string, unknown> & { item_id: string; state: string }> };
const curationBoard = {
  requests: [] as HarnessCuration[],
  policy: { network: "allowed", grantScope: "round", maxItems: 30, maxFileBytes: 8 * 1024 * 1024 },
};
const curationUpdate = (sessionId: string, requestId: string, extra: Record<string, unknown> = {}) =>
  emitDialogue({ kind: "curation", sandbox_session_id: sessionId, request_id: requestId, ...extra });
const runCuration = (sessionId: string, entry: HarnessCuration) => {
  entry.request.state = "running";
  curationUpdate(sessionId, entry.request.request_id);
  setTimeout(() => curationUpdate(sessionId, entry.request.request_id, { tool: "shell", status: "running", detail: "rg scaled dot-product" }), 30);
  setTimeout(() => {
    const roots = entry.request.roots as string[];
    const root = roots[0] ?? "/Users/demo/notes";
    const id = entry.request.request_id;
    entry.request.state = "completed";
    entry.request.summary = "在 `attn/` 里找到了实现和一篇笔记。";
    entry.request.dossier = {
      premise_note: "注意：缩放因子 $\\frac{1}{\\sqrt{d_k}}$ 控制点积方差，与激活函数本身无关。",
      sections: [
        { sub_question: "为什么除以根号 d？", item_indices: [0, 1], reading_note: "先看笔记推导，再核对代码。" },
      ],
      gaps: ["缺少 LayerNorm 与缩放因子交互的消融实验"],
      follow_up_questions: [
        { question: "如果换成 cosine attention，还需要温度参数吗？", reason: "对比单位球面归一化与方差缩放的等价性" },
      ],
    };
    entry.items = [
      { item_id: `${id}/1`, request_id: id, ordinal: 0, kind: "file", locator: `${root}/attention.md`, media: "markdown", reason: "笔记里推导了缩放因子", focus: "## Scaled dot-product", state: "proposed" },
      { item_id: `${id}/2`, request_id: id, ordinal: 1, kind: "file", locator: `${root}/attn.py`, media: "text", reason: "实现里的 scale = d ** -0.5", state: "proposed" },
      { item_id: `${id}/3`, request_id: id, ordinal: 2, kind: "url", locator: "https://example.org/assets/benchmarks.json", media: "web", reason: "基准数据", state: "proposed" },
    ];
    curationUpdate(sessionId, id);
    // Desktop shelves the list by itself, with progress.
    curationUpdate(sessionId, id, { tool: "shelve", status: "0/3" });
    setTimeout(() => {
      Object.assign(entry.items[0], { state: "shelved", shelf_path: `shelf/${id.slice(-8)}/01-attention.md`, title: "Scaled Dot-Product 推导笔记" });
      Object.assign(entry.items[1], { state: "shelved", shelf_path: `shelf/${id.slice(-8)}/02-attn.py`, title: "attn.py" });
      Object.assign(entry.items[2], { state: "failed", error: "请求超时" });
      entry.request.index_shelf_path = `shelf/${id.slice(-8)}/INDEX.md`;
      curationUpdate(sessionId, id, { tool: "shelve", status: "3/3" });
    }, 120);
  }, 150);
};
extraCommands.set("sandbox_curation_board", () => structuredClone(curationBoard));
extraCommands.set("pick_curation_directory", () => "/Users/demo/notes");
extraCommands.set("sandbox_create_curation", (args) => {
  sandboxCalls.push({ command: "create_curation", args });
  const input = args.input as Record<string, unknown>;
  const entry: HarnessCuration = {
    request: { request_id: `mathscape:curation/${curationBoard.requests.length + 1}`, investigation_id: "sandbox:x", origin: "user", state: "approved", created_at: "t", ...input },
    items: [],
  };
  curationBoard.requests.push(entry);
  runCuration(String(args.sandboxSessionId), entry);
  return entry.request;
});
extraCommands.set("sandbox_decide_curation", (args) => {
  sandboxCalls.push({ command: "decide_curation", args });
  const entry = curationBoard.requests.find(item => item.request.request_id === args.requestId)!;
  if (args.approve) {
    Object.assign(entry.request, args.scope ?? {});
    runCuration(String(args.sandboxSessionId), entry);
  } else {
    entry.request.state = "declined";
  }
  return entry.request;
});
extraCommands.set("sandbox_cancel_curation", () => true);
const curationItem = (itemId: unknown) => {
  for (const entry of curationBoard.requests) {
    const item = entry.items.find(candidate => candidate.item_id === itemId);
    if (item) return item;
  }
  throw new Error(`未找到取材条目 ${String(itemId)}`);
};
extraCommands.set("sandbox_shelve_curation_items", (args) => {
  sandboxCalls.push({ command: "shelve_curation", args });
  for (const itemId of args.itemIds as string[]) {
    Object.assign(curationItem(itemId), { state: "shelved", error: null, shelf_path: `shelf/retry/${String(itemId).slice(-1)}-benchmarks.json`, media: "text" });
  }
  return null;
});
extraCommands.set("sandbox_register_shelf_item", (args) => {
  sandboxCalls.push({ command: "register_shelf", args });
  const item = curationItem(args.itemId);
  item.artifact_id = `mathscape:artifact/sha256/${String(args.itemId).length}`;
  return { itemId: args.itemId, artifactId: item.artifact_id };
});
extraCommands.set("sandbox_remove_shelf_item", (args) => {
  sandboxCalls.push({ command: "remove_shelf", args });
  curationItem(args.itemId).state = "removed";
  return null;
});
extraCommands.set("read_shelf_file", (args) => {
  sandboxCalls.push({ command: "read_shelf_file", args });
  const shelfPath = String(args.shelfPath ?? "");
  const filename = shelfPath.split("/").pop() || shelfPath;
  for (const entry of curationBoard.requests) {
    if (entry.request.index_shelf_path === shelfPath) {
      const firstPath = String(entry.items[0]?.shelf_path ?? "");
      return {
        shelfPath,
        filename: "INDEX.md",
        kind: "markdown",
        text: `# 问题资料导览（INDEX）\n\n> **前提校准**：缩放因子控制方差。\n\n- **\`${firstPath}\`**（Scaled Dot-Product 推导笔记）：先看推导\n`,
        byteSize: 220,
        truncated: false,
        title: "INDEX.md",
      };
    }
    const item = entry.items.find(candidate => candidate.shelf_path === shelfPath);
    if (item) {
      const isPy = shelfPath.endsWith(".py");
      return {
        shelfPath,
        filename,
        kind: isPy ? "text" : "markdown",
        language: isPy ? "python" : undefined,
        text: isPy
          ? "def scaled_dot_product(q, k, d):\n    return (q @ k.T) * (d ** -0.5)\n"
          : "# Scaled Dot-Product\n\n方差推导：$\\operatorname{Var}(q \\cdot k) = d_k$，因此除以 $\\sqrt{d_k}$。\n",
        byteSize: 160,
        truncated: false,
        itemId: item.item_id,
        locator: item.locator,
        title: item.title ?? filename,
        reason: item.reason,
        focus: item.focus ?? null,
        artifactId: item.artifact_id ?? null,
      };
    }
  }
  throw new Error(`找不到取材区文件：${shelfPath}`);
});
/** The agent called `curation.request` in its round. */
const agentCuration = (sessionId: string, roots: string[]) => {
  const entry: HarnessCuration = {
    request: { request_id: `mathscape:curation/agent-${curationBoard.requests.length + 1}`, investigation_id: "sandbox:x", origin: "agent", state: "pending", roots, urls: [], queries: [], network: false, reason: "需要读你 notebook 里的 attention 实现", created_at: "t" },
    items: [],
  };
  curationBoard.requests.push(entry);
  curationUpdate(sessionId, entry.request.request_id);
};
extraCommands.set("sandbox_set_inquiry_focus", (args) => {
  sandboxCalls.push({ command: "set_focus", args });
  return null;
});
extraCommands.set("sandbox_listen_receipt", (args) => {
  sandboxCalls.push({ command: "listen", args });
  const id = String(args.sandboxSessionId);
  const rid = `r${++dialogueThreads.rounds}`;
  const thread = dialogueThreads.active;
  const { receipt } = findReceipt(args.receiptId);
  const userEntry = { ts: new Date().toISOString(), role: "user", text: `〔讲给小π听 · 复述〕\n\n${receipt.body}`, round_id: rid, thread_id: thread };
  transcript.push(userEntry);
  setTimeout(() => {
    const text = "你讲对的骨架：$Q(0)=1$ 保证形式逆存在。还缺一点：为什么逐系数比较就够了？";
    const reply = { ts: new Date().toISOString(), role: "agent", text, round_id: rid, outcome: "completed", thread_id: thread };
    transcript.push(reply);
    receipt.listener_feedback.push({ text, round_id: rid, thread_id: thread, outcome: "completed", machine_checks: [], at: "t4" });
    emitDialogue({ kind: "transcript", sandbox_session_id: id, entry: reply });
    emitDialogue({ kind: "round_finished", sandbox_session_id: id, round_id: rid });
  }, 120);
  return { roundId: rid, userEntry, activeThreadId: thread, pendingQuestions: activePendingQuestions(), inkSnapshots: activeInkSnapshots() };
});
extraCommands.set("sandbox_send_message", (args) => {
  sandboxCalls.push({ command: "send", args });
  const id = String(args.sandboxSessionId);
  const rid = `r${++dialogueThreads.rounds}`;
  const thread = dialogueThreads.active;
  for (const q of pendingQuestions) {
    if (q.state === "pending" && q.threadId === thread) {
      q.state = "answered";
    }
  }
  const userEntry = { ts: new Date().toISOString(), role: "user", text: String(args.text), round_id: rid, thread_id: thread };
  transcript.push(userEntry);
  // Stream the round after the command resolves, as the Rust pump does.
  // The tool call lands first so the dialogue can show an in-progress card
  // before the answer.
  const roundBackend = harnessBackend;
  const event = (seq: number, type: string, payload: Record<string, unknown>) => {
    const value = { round_id: rid, turn_id: "t1", seq, ts: "2026-10-31T09:01:00+08:00", backend: roundBackend, type, payload };
    sandboxEvents.push(value);
    emitDialogue({ kind: "agent_event", sandbox_session_id: id, event: value });
  };
  const gap = sandboxRound.gapMs > 0 ? sandboxRound.gapMs : Math.min(400, Math.max(80, sandboxRound.delayMs));
  if (sandboxRound.script) {
    const script = sandboxRound.script;
    let seq = 0;
    event(seq++, "turn_start", { input_ref: "x" });
    const started = new Map<string, number>();
    const timeline: Array<{ at: number; run: () => void }> = [];
    for (const step of script) {
      timeline.push({ at: step.callAt, run: () => {
        started.set(step.id, Date.now());
        const raw = { type: "mcpToolCall", id: step.id, server: "mathscape", tool: step.tool, arguments: step.args, startedAtMs: Date.now() };
        event(seq++, "tool_call", { call_id: step.id, tool: step.tool, server: "mathscape", args_summary: "", raw });
      } });
      if (step.resultAt !== undefined) timeline.push({ at: step.resultAt, run: () => {
        const duration = Date.now() - (started.get(step.id) ?? Date.now());
        const raw = { type: "mcpToolCall", id: step.id, server: "mathscape", tool: step.tool, arguments: step.args, status: "completed", result: step.result, durationMs: duration };
        event(seq++, "tool_result", { call_id: step.id, status: step.status ?? "ok", duration_ms: duration, raw });
      } });
    }
    const end = Math.max(0, ...timeline.map((item) => item.at)) + 120;
    for (const item of timeline) setTimeout(item.run, item.at);
    setTimeout(() => {
      for (const step of script) {
        if (step.tool === "user.ask" && step.args && typeof step.args === "object") {
          const a = step.args as Record<string, unknown>;
          const qid = `mathscape:question/q_${rid}_${step.id}`;
          pendingQuestions.push({
            questionId: qid,
            roundId: rid,
            threadId: thread,
            question: String(a.question ?? ""),
            options: Array.isArray(a.options) ? a.options.map(String) : undefined,
            inkRequested: Boolean(a.ink_requested),
            state: "pending",
            createdAt: new Date().toISOString(),
          });
        }
      }
      event(seq++, "turn_end", { outcome: "completed" });
      const reply = { ts: new Date().toISOString(), role: "agent", text: "完成。", round_id: rid, outcome: "completed", thread_id: thread };
      transcript.push(reply);
      emitDialogue({ kind: "transcript", sandbox_session_id: id, entry: reply });
      emitDialogue({
        kind: "pending_questions",
        sandbox_session_id: id,
        pending_questions: activePendingQuestions(),
        ink_snapshots: activeInkSnapshots(),
      });
      emitDialogue({ kind: "round_finished", sandbox_session_id: id, round_id: rid });
    }, end);
    return {
      roundId: rid,
      userEntry,
      activeThreadId: thread,
      pendingQuestions: activePendingQuestions(),
      inkSnapshots: activeInkSnapshots(),
    };
  }
  setTimeout(() => {
    const tools = ["workspace.search", "material.read", "material.grep", "pdf.outline", "graph.get", "graph.neighborhood", "ink.page_image", "pdf.page_image"];
    const mcp = { mcp: { server: "mathscape", status: "ready", tools, expected: tools, missing: [], error: null } };
    event(0, "turn_start", { input_ref: "x" });
    event(1, "tool_call", { call_id: "mcp-startup", tool: "mcp.startup", server: "codex", args_summary: "mathscape", raw: mcp });
    event(2, "tool_result", { call_id: "mcp-startup", status: "ok", duration_ms: 40, raw: mcp });
    if (sandboxRound.act) {
      const { tool, args } = actStep(sandboxRound.act);
      const raw = { type: "mcpToolCall", id: "c1", server: "mathscape", tool, arguments: args };
      if (sandboxRound.act === "parsing") sandboxRound.parsingNow = true;
      event(3, "tool_call", { call_id: "c1", tool, server: "mathscape", args_summary: "", raw });
    } else if (sandboxRound.cite) {
      const raw = { type: "mcpToolCall", id: "c1", server: "mathscape", tool: "graph.get", arguments: { node_id: citeUnitId } };
      event(3, "tool_call", { call_id: "c1", tool: "graph.get", server: "mathscape", args_summary: `node_id=${citeUnitId}`, raw });
    } else {
      event(3, "tool_call", { call_id: "c1", tool: "workspace.search", server: "mathscape", args_summary: "query=紧集" });
    }
    if (sandboxRound.holdFinish) {
      return;
    }
  }, sandboxRound.delayMs);
  if (sandboxRound.holdFinish) {
    return {
      roundId: rid,
      userEntry,
      activeThreadId: thread,
      pendingQuestions: activePendingQuestions(),
      inkSnapshots: activeInkSnapshots(),
    };
  }
  setTimeout(() => {
    if (sandboxRound.act) {
      const { tool, args, result } = actStep(sandboxRound.act);
      const raw = { type: "mcpToolCall", id: "c1", server: "mathscape", tool, arguments: args, status: "completed", result };
      sandboxRound.parsingNow = false;
      event(4, "tool_result", { call_id: "c1", status: "ok", duration_ms: 12, raw });
    } else if (sandboxRound.cite) {
      const result = { structuredContent: { status: "ok", node: { id: citeUnitId, kind: "source_unit", label: "引理 1.4", content_ref: null } }, isError: false };
      const raw = { type: "mcpToolCall", id: "c1", server: "mathscape", tool: "graph.get", arguments: { node_id: citeUnitId }, status: "completed", result };
      event(4, "tool_result", { call_id: "c1", status: "ok", duration_ms: 12, raw });
    } else {
      event(4, "tool_result", { call_id: "c1", status: "ok", duration_ms: 12 });
    }
    event(5, "usage", { input_tokens: 120, output_tokens: 30 });
    event(6, "turn_end", { outcome: "completed" });
    const text = sandboxRound.replyText ?? (sandboxRound.cite
      ? `依据 ${citeUnitId}，有 $\\sum_{n=1}^{\\infty} a_n < \\infty$。未知对象 ${"f".repeat(64)}。`
      : "找到 1 条：定理 3.2。");
    const reply = { ts: new Date().toISOString(), role: "agent", text, round_id: rid, outcome: "completed", thread_id: thread };
    transcript.push(reply);
    emitDialogue({ kind: "transcript", sandbox_session_id: id, entry: reply });
    emitDialogue({
      kind: "pending_questions",
      sandbox_session_id: id,
      pending_questions: activePendingQuestions(),
      ink_snapshots: activeInkSnapshots(),
    });
    emitDialogue({ kind: "round_finished", sandbox_session_id: id, round_id: rid });
  }, sandboxRound.delayMs + gap);
  return {
    roundId: rid,
    userEntry,
    activeThreadId: thread,
    pendingQuestions: activePendingQuestions(),
    inkSnapshots: activeInkSnapshots(),
  };
});
extraCommands.set("sandbox_answer_question", (args) => {
  sandboxCalls.push({ command: "answer_question", args });
  const id = String(args.sandboxSessionId);
  const qid = String(args.questionId);
  const target = pendingQuestions.find((q) => q.questionId === qid && q.state === "pending");
  if (!target) throw new Error(`未找到待答问题 ${qid}`);
  target.state = "answered";
  dialogueThreads.active = target.threadId;
  const rid = `r${++dialogueThreads.rounds}`;
  const lines: string[] = [];
  if (args.selectedOption) lines.push(`【确认：${String(args.selectedOption)}】`);
  if (args.text) lines.push(String(args.text));
  if (args.inkSnapshotRef) lines.push(`（演算快照：${String(args.inkSnapshotRef)}）`);
  const userEntry = {
    ts: new Date().toISOString(),
    role: "user",
    text: lines.join("\n"),
    round_id: rid,
    thread_id: target.threadId,
  };
  transcript.push(userEntry);
  setTimeout(() => {
    const reply = {
      ts: new Date().toISOString(),
      role: "agent",
      text: "已根据你的确认继续整理提案。",
      round_id: rid,
      outcome: "completed",
      thread_id: target.threadId,
    };
    transcript.push(reply);
    emitDialogue({ kind: "transcript", sandbox_session_id: id, entry: reply });
    emitDialogue({
      kind: "pending_questions",
      sandbox_session_id: id,
      pending_questions: activePendingQuestions(),
      ink_snapshots: activeInkSnapshots(),
    });
    emitDialogue({ kind: "round_finished", sandbox_session_id: id, round_id: rid });
  }, 40);
  return {
    roundId: rid,
    userEntry,
    activeThreadId: target.threadId,
    pendingQuestions: activePendingQuestions(),
    inkSnapshots: activeInkSnapshots(),
  };
});
extraCommands.set("sandbox_dismiss_question", (args) => {
  sandboxCalls.push({ command: "dismiss_question", args });
  const qid = String(args.questionId);
  const target = pendingQuestions.find((q) => q.questionId === qid && q.state === "pending");
  if (!target) throw new Error(`未找到待答问题 ${qid}`);
  target.state = "cancelled";
  return sessionDialogue(args);
});
extraCommands.set("sandbox_cancel_round", () => false);


// Phase2 proposal review: a queue of one staged proposal over a snapshot
// that only the sandbox copy has (served by get_change_set_snapshot).
const proposalSource = "# 引理 C\n\n设 $x^2 \\ge 0$ 对一切实数成立。\n";
const proposalBytes = new TextEncoder().encode(proposalSource);
const proposalQuote = "设 $x^2 \\ge 0$ 对一切实数成立。";
const proposalStart = new TextEncoder().encode(proposalSource.slice(0, proposalSource.indexOf(proposalQuote))).length;
const proposalEnd = proposalStart + new TextEncoder().encode(proposalQuote).length;
const proposalReview = { failSnapshot: "", calls: [] as Array<{ command: string; args: Record<string, unknown> }>, accepted: false };
const proposalItem = () => ({
  changeSetId: "mathscape:change-set/demo", version: 3, state: "staged", investigationId: "sandbox:sbx_demo", roundId: "r1",
  proposedBy: "agent:codex", createdAt: "2026-11-10T09:00:00+08:00", proposalFingerprint: "fp-demo", baseCommit: null,
  proposal: {
    rationale: "登记引理 C",
    proposed_objects: [
      { local_ref: "s", kind: "source_span", op: "create", payload: { artifact_id: "md-sbx", md_byte_range: { start: proposalStart, end: proposalEnd }, granularity: "inline", quote: proposalQuote } },
      { local_ref: "u", kind: "source_unit", op: "create", payload: { kind: "lemma", display_title: "引理 C", parent: null, source_spans: ["$new:s"], completeness: "complete" } },
    ],
  },
  result: {
    debts: [{ kind: "unresolved", value: { id: "chapter-pages-1-7", kind: "locator", summary: "PDF 第 2–7 页所在快照缺少分页标记" } }],
    diagnostics: [{ level: "warn", code: "head_integrity", message: "工作区已有对象存在问题；不阻塞", local_ref: null, target_id: "mathscape:source-unit/old" }],
  },
  dependencies: [],
  anchors: [{
    span_ref: "s", span_id: "mathscape:source-span/demo", origin: "new", artifact: "md-sbx", conversion: null,
    range: { start: proposalStart, end: proposalEnd }, block_ids: ["pb2"], page: { pdf_page_index: 1, page_number: 2 },
    granularity: "inline", excerpt: proposalQuote, verified: true, compiled: true,
  }],
  history: [
    { version: 2, state: "superseded", createdAt: "2026-11-10T08:30:00+08:00", diagnostics: [{ code: "invalid_locator", message: "x" }] },
    { version: 1, state: "superseded", createdAt: "2026-11-10T08:00:00+08:00", diagnostics: [] },
  ],
  targetTitles: { "mathscape:source-unit/old": "旧定理" },
});
// Multi-snapshot proposal (sessionStorage harness.multiSnapshot = "1"): units in
// three snapshots, two cross-snapshot relations and one from an existing object.
const multiSnapshotItem = () => {
  const spanOf = (ref: string, artifact: string) => ({ local_ref: ref, kind: "source_span", op: "create", payload: { artifact_id: artifact, md_byte_range: { start: proposalStart, end: proposalEnd }, granularity: "inline", quote: proposalQuote } });
  const unitOf = (ref: string, title: string, span: string) => ({ local_ref: ref, kind: "source_unit", op: "create", payload: { kind: "lemma", display_title: title, parent: null, source_spans: [`$new:${span}`], completeness: "complete" } });
  const relOf = (ref: string, relation: string, source: string, target: string) => ({ local_ref: ref, kind: "source_relation", op: "create", relation, source, target, evidence_spans: [] });
  const anchorOf = (ref: string, artifact: string) => ({
    span_ref: ref, span_id: `mathscape:source-span/${ref}`, origin: "new", artifact, conversion: null,
    range: { start: proposalStart, end: proposalEnd }, block_ids: ["pb2"], page: null,
    granularity: "inline", excerpt: proposalQuote, verified: true, compiled: true,
  });
  return {
    ...proposalItem(),
    changeSetId: "mathscape:change-set/multi", version: 2, proposalFingerprint: "fp-multi", history: [],
    proposal: {
      rationale: "习题 8 前置知识",
      proposed_objects: [
        spanOf("sa", "md-a"), spanOf("sb", "md-a"), spanOf("sc", "md-b"), spanOf("sd", "md-c"),
        unitOf("a", "定义 1", "sa"), unitOf("b", "定理 2", "sb"), unitOf("c", "例 3", "sc"), unitOf("d", "推论 4", "sd"),
      ],
      proposed_relations: [
        relOf("r_ab", "explains", "$new:a", "$new:b"),
        relOf("r_bc", "applies_method", "$new:b", "$new:c"),
        relOf("r_cd", "applies_method", "$new:c", "$new:d"),
        relOf("r_old", "explains", "mathscape:source-unit/old", "$new:a"),
      ],
    },
    result: { debts: [{ kind: "unresolved", value: { kind: "locator", summary: "页码待核" } }], diagnostics: [] },
    anchors: [anchorOf("sa", "md-a"), anchorOf("sb", "md-a"), anchorOf("sc", "md-b"), anchorOf("sd", "md-c")],
  };
};
// Mixed source + semantic proposal (sessionStorage harness.fineGrained = "1") for Slice 4 testing.
const fineGrainedInitialItem = (): Record<string, unknown> => ({
  ...proposalItem(),
  changeSetId: "mathscape:change-set/fg",
  version: 1,
  proposalFingerprint: "fp-fg-v1",
  history: [],
  proposal: {
    rationale: "登记引理 C 及其注记与语义概念对齐",
    target_object: "$new:u1",
    proposed_objects: [
      { local_ref: "s1", kind: "source_span", op: "create", payload: { artifact_id: "md-sbx", md_byte_range: { start: proposalStart, end: proposalEnd }, granularity: "inline", quote: proposalQuote } },
      { local_ref: "u1", kind: "source_unit", op: "create", payload: { kind: "lemma", display_title: "引理 C", parent: null, source_spans: ["$new:s1"], completeness: "complete" } },
      { local_ref: "u2", kind: "source_unit", op: "create", payload: { kind: "remark", display_title: "引理 C 的注记", parent: "$new:u1", source_spans: ["$new:s1"], completeness: "complete" } },
      { local_ref: "e1", kind: "semantic_entity", op: "create", payload: { semantic_kind: "concept", plain_label: "正交投影", preferred_labels: [{ lang: "zh", label: "正交投影" }, { lang: "en", label: "Orthogonal Projection" }], description: "引理 C 对应的核心概念" } },
      { local_ref: "a1", kind: "alignment", op: "create", payload: { source: "$new:u1", target: "$new:e1", relation: "expresses", evidence_spans: ["$new:s1"], status: "partially_aligned" } },
    ],
    proposed_relations: [],
  },
  result: {
    staged_ids: {
      s1: "mathscape:source-span/fg-s1",
      u1: "mathscape:source-unit/fg-u1",
      u2: "mathscape:source-unit/fg-u2",
      e1: "mathscape:semantic-entity/fg-e1",
      a1: "mathscape:alignment/fg-a1",
    },
    debts: [],
    diagnostics: [
      { level: "warn", code: "mathlib_baseline_unchecked", message: "mathlib 名称未核对", local_ref: "e1", target_id: null },
    ],
  },
  anchors: [{
    span_ref: "s1", span_id: "mathscape:source-span/fg-s1", origin: "new", artifact: "md-sbx", conversion: null,
    range: { start: proposalStart, end: proposalEnd }, block_ids: ["pb2"], page: { pdf_page_index: 1, page_number: 2 },
    granularity: "inline", excerpt: proposalQuote, verified: true, compiled: true,
  }],
  targetTitles: { "mathscape:source-unit/fg-u1": "引理 C" },
});
let fineGrainedState: Record<string, unknown> | null = null;
const ensureFineGrained = () => {
  if (!fineGrainedState) fineGrainedState = fineGrainedInitialItem();
  return fineGrainedState;
};
const fgAtomDeps: Record<string, string[]> = { u1: [], u2: ["u1"], e1: [], a1: ["u1", "e1"] };
const fgRemainingRefs = (item: Record<string, unknown>): string[] =>
  (((item.proposal as Record<string, unknown>).proposed_objects as Array<Record<string, unknown>>) ?? [])
    .filter(o => o.kind !== "source_span")
    .map(o => String(o.local_ref));
const fgSelectClosure = (refs: string[], available: Set<string>): string[] => {
  const visited = new Set<string>();
  const stack = refs.filter(r => available.has(r));
  while (stack.length) {
    const cur = stack.pop()!;
    if (visited.has(cur)) continue;
    visited.add(cur);
    for (const dep of fgAtomDeps[cur] ?? []) if (available.has(dep)) stack.push(dep);
  }
  return ["u1", "u2", "e1", "a1"].filter(r => visited.has(r));
};
const fgRejectClosure = (refs: string[], available: Set<string>): string[] => {
  const visited = new Set<string>(refs.filter(r => available.has(r)));
  let changed = true;
  while (changed) {
    changed = false;
    for (const ref of available) {
      if (!visited.has(ref) && (fgAtomDeps[ref] ?? []).some(dep => visited.has(dep))) {
        visited.add(ref);
        changed = true;
      }
    }
  }
  return ["u1", "u2", "e1", "a1"].filter(r => visited.has(r));
};
extraCommands.set("get_change_set_investigation", (args) => {
  proposalReview.calls.push({ command: "investigation", args });
  const sid = args.sandboxSessionId as string | null | undefined;
  if (sid === "workspace") return "workspace:main";
  if (sid) return `sandbox:${String(sid)}`;
  return sessionStorage.getItem("harness.sandbox") === "1" ? "sandbox:sbx_demo" : "workspace:main";
});
// Learner-layer inquiries (slice 2) and receipts (slice 3): an in-memory
// board with one exploration record and one ink snapshot.
type HarnessReceipt = Record<string, unknown> & { receipt_id: string; inquiry_id: string; body: string; self_assessment: string | null; listener_feedback: Array<Record<string, unknown>> };
const inquiryBoard = {
  inquiries: [] as Array<Record<string, unknown> & { inquiry_id: string; serving: Array<Record<string, unknown>>; receipts: HarnessReceipt[] }>,
  explorations: [{ changeSetId: "mathscape:change-set/explore", investigationId: "sandbox:sbx_demo", title: "【表示建模】试试表示核", state: "staged", origin: "proposal", recordedAt: "t0", note: null, objects: ["unit-thm", "sem-c"] }] as Array<Record<string, unknown>>,
  inkSnapshots: [{ snapshotId: "mathscape:ink-snapshot/s1", documentId: "doc-1", documentTitle: "第一章手稿", label: "习题 8", createdAt: "t0" }],
};
/** Current revision of an object as some inquiry view names it (V1 pinning in the harness). */
const harnessRevision = (objectId: string): string => {
  for (const inquiry of inquiryBoard.inquiries) {
    const brief = (inquiry.objects as Array<{ objectId: string; currentRevision: string }> | undefined)?.find(object => object.objectId === objectId);
    if (brief) return brief.currentRevision;
  }
  return "rev-1";
};
const findReceipt = (receiptId: unknown) => {
  for (const inquiry of inquiryBoard.inquiries) {
    const receipt = inquiry.receipts.find(item => item.receipt_id === receiptId);
    if (receipt) return { inquiry, receipt };
  }
  throw new Error(`未找到回执 ${String(receiptId)}`);
};
const storedSketches = new Map<string, Record<string, unknown>>();
const storedScenes = new Map<string, Record<string, unknown>>();
const storedSageReceipts = new Map<string, Record<string, unknown>>();
const mountedRoots: Array<{
  mount_id: string;
  inquiry_id: string;
  root_path: string;
  label: string | null;
  status: "active" | "detached";
  created_at: string;
  detached_at: string | null;
  exists: boolean;
}> = [];
const mountedFilesByPath = new Map<string, { name: string; content: string; media: "markdown" | "text" }>([
  ["trajectory.md", { name: "trajectory.md", content: "# Exp8 Trajectory\n\n$W = W_0 - 6 \\, u v^\\top$", media: "markdown" }],
  ["runs/p50c/edit.py", { name: "edit.py", content: "def edit(W0, u, mask64):\n    return W0 - 6 * outer(u, mask64)\n", media: "text" }],
]);
const frozenShelfByRel = new Map<string, { itemId: string; shelfPath: string }>();

extraCommands.set("read_math_sketch", (args) => {
  sandboxCalls.push({ command: "read_math_sketch", args });
  const id = String(args.sketchId ?? "");
  const found = storedSketches.get(id);
  if (!found) throw new Error(`sketch not found: ${id}`);
  return structuredClone(found);
});
extraCommands.set("read_math_scene", (args) => {
  sandboxCalls.push({ command: "read_math_scene", args });
  const id = String(args.sceneId ?? "");
  const found = storedScenes.get(id);
  if (!found) throw new Error(`scene not found: ${id}`);
  return structuredClone(found);
});
extraCommands.set("read_sage_receipt", (args) => {
  sandboxCalls.push({ command: "read_sage_receipt", args });
  const id = String(args.receiptId ?? "");
  const found = storedSageReceipts.get(id);
  if (!found) throw new Error(`sage receipt not found: ${id}`);
  return structuredClone(found);
});

// Batch 4A: study_assets mock store with idempotent request replay, live
// dialogue-source status checks, and live Ink stroke-erasure degradation.
type MockStudyAsset = {
  asset_id: string;
  kind: "dialogue_excerpt" | "sketch" | "math_scene";
  title: string;
  summary: string;
  author_attribution: string;
  epistemic_role: string;
  markdown_copy: string | null;
  external_ref_id: string | null;
  dialogue_source: {
    session_id: string;
    thread_id: string;
    round_id: string;
    speaker: string;
    content_hash?: string | null;
    byte_start?: number | null;
    byte_end?: number | null;
  } | null;
  created_at: number;
  updated_at: number;
  deleted_at: number | null;
};
type MockStudyAssetLink = {
  link_id: string;
  asset_id: string;
  host_kind: "ink_note" | "map_object" | "inquiry";
  host_id: string;
  reader_note: string;
  host_anchor: {
    page_id?: string | null;
    captured_head_seq?: number | null;
    stroke_ids?: string[];
    bbox?: { min_x: number; min_y: number; max_x: number; max_y: number } | null;
    object_revision?: string | null;
  } | null;
  created_at: number;
  updated_at: number;
  removed_at: number | null;
};
const mockStudyAssets = new Map<string, MockStudyAsset>();
const mockStudyAssetLinks = new Map<string, MockStudyAssetLink>();
const mockStudyAssetWrites = new Map<string, unknown>();
let mockStudyAssetSeq = 0;

function resolveMockSourceStatus(asset: MockStudyAsset): "available" | "changed" | "missing" {
  if (asset.kind === "sketch") {
    return asset.external_ref_id && storedSketches.has(asset.external_ref_id) ? "available" : "missing";
  }
  if (asset.kind === "math_scene") {
    return asset.external_ref_id && storedScenes.has(asset.external_ref_id) ? "available" : "missing";
  }
  const src = asset.dialogue_source;
  if (!src) return "missing";
  const found = transcript.find(
    (entry) => entry.round_id === src.round_id && entry.role === "agent",
  );
  if (!found) return "missing";
  if (src.content_hash && src.content_hash !== `hash:${found.text}`) return "changed";
  return "available";
}

function resolveMockInkAnchor(
  hostId: string,
  anchor: MockStudyAssetLink["host_anchor"],
): { status: "none" | "page_only" | "selection_active" | "selection_erased" | "page_missing"; pageIndex: number | null } {
  if (!anchor?.page_id) return { status: "none", pageIndex: null };
  const doc = documents.get(hostId);
  if (!doc) return { status: "page_missing", pageIndex: null };
  const pageIndex = doc.pages.findIndex((p) => p.id === anchor.page_id);
  if (pageIndex === -1) return { status: "page_missing", pageIndex: null };
  const strokeIds = anchor.stroke_ids ?? [];
  if (strokeIds.length === 0) return { status: "page_only", pageIndex };
  const visibleIds = new Set(
    projectInk(doc).visible.filter((s) => s.page_id === anchor.page_id).map((s) => s.id),
  );
  const allPresent = strokeIds.every((id) => visibleIds.has(id));
  return { status: allPresent ? "selection_active" : "selection_erased", pageIndex };
}

function upsertMockLink(assetId: string, target: Record<string, unknown>, now: number): MockStudyAssetLink {
  const hostKind = String(target.host_kind) as MockStudyAssetLink["host_kind"];
  const hostId = String(target.host_id);
  const readerNote = String(target.reader_note ?? "").trim();
  const hostAnchor = (target.host_anchor ?? null) as MockStudyAssetLink["host_anchor"];
  const targetPage = hostAnchor?.page_id ?? null;
  for (const existing of mockStudyAssetLinks.values()) {
    if (existing.removed_at !== null) continue;
    if (existing.asset_id !== assetId || existing.host_kind !== hostKind || existing.host_id !== hostId) continue;
    if (hostKind === "ink_note" && (existing.host_anchor?.page_id ?? null) !== targetPage) continue;
    if (readerNote) existing.reader_note = readerNote;
    if (hostAnchor) existing.host_anchor = structuredClone(hostAnchor);
    existing.updated_at = now;
    return structuredClone(existing);
  }
  const link: MockStudyAssetLink = {
    link_id: `mathscape:study-asset-link/mock-${++mockStudyAssetSeq}`,
    asset_id: assetId,
    host_kind: hostKind,
    host_id: hostId,
    reader_note: readerNote,
    host_anchor: hostAnchor ? structuredClone(hostAnchor) : null,
    created_at: now,
    updated_at: now,
    removed_at: null,
  };
  mockStudyAssetLinks.set(link.link_id, link);
  return structuredClone(link);
}

extraCommands.set("create_or_attach_study_asset", (args) => {
  sandboxCalls.push({ command: "create_or_attach_study_asset", args });
  const req = args.request as Record<string, unknown>;
  const reqId = String(req.request_id);
  if (mockStudyAssetWrites.has(reqId)) {
    const cached = structuredClone(mockStudyAssetWrites.get(reqId)) as Record<string, unknown>;
    cached.replayed = true;
    return cached;
  }
  const now = Date.now();
  const kind = String(req.kind) as MockStudyAsset["kind"];
  const extRef = req.external_ref_id ? String(req.external_ref_id) : null;
  let asset: MockStudyAsset | undefined;
  let created = false;
  if (extRef) {
    asset = [...mockStudyAssets.values()].find(
      (a) => a.deleted_at === null && a.kind === kind && a.external_ref_id === extRef,
    );
  }
  if (!asset) {
    let title = String(req.title ?? "").trim();
    let summary = String(req.summary ?? "").trim();
    if (kind === "sketch" && extRef && storedSketches.has(extRef)) {
      const sk = storedSketches.get(extRef) as { spec: { title: string; summary: string } };
      title = title || sk.spec.title;
      summary = summary || sk.spec.summary;
    } else if (kind === "math_scene" && extRef && storedScenes.has(extRef)) {
      const sc = storedScenes.get(extRef) as { spec: { title: string; subtitle?: string } };
      title = title || sc.spec.title;
      summary = summary || sc.spec.subtitle || sc.spec.title;
    }
    const mdCopy = req.markdown_copy ? String(req.markdown_copy) : null;
    summary = summary || (mdCopy ?? title).replace(/\s+/g, " ").slice(0, 140);
    const rawSrc = (req.dialogue_source ?? null) as MockStudyAsset["dialogue_source"];
    const enrichedSrc = rawSrc ? structuredClone(rawSrc) : null;
    if (enrichedSrc) {
      const found = transcript.find(
        (entry) => entry.round_id === enrichedSrc.round_id && entry.role === "agent",
      );
      if (found) enrichedSrc.content_hash = `hash:${found.text}`;
    }
    asset = {
      asset_id: `mathscape:study-asset/mock-${++mockStudyAssetSeq}`,
      kind,
      title: title || "学习参考",
      summary,
      author_attribution: String(req.author_attribution || "小π"),
      epistemic_role: "pi_scaffold",
      markdown_copy: mdCopy,
      external_ref_id: extRef,
      dialogue_source: enrichedSrc,
      created_at: now,
      updated_at: now,
      deleted_at: null,
    };
    mockStudyAssets.set(asset.asset_id, asset);
    created = true;
  }
  const targets = (req.targets as Array<Record<string, unknown>>) ?? [];
  const createdLinks = targets.map((target) => upsertMockLink(asset!.asset_id, target, now));
  const receipt = {
    request_id: reqId,
    asset: structuredClone(asset),
    links: createdLinks,
    created_asset: created,
    replayed: false,
  };
  mockStudyAssetWrites.set(reqId, structuredClone(receipt));
  return receipt;
});

extraCommands.set("attach_study_asset", (args) => {
  sandboxCalls.push({ command: "attach_study_asset", args });
  const req = args.request as Record<string, unknown>;
  const reqId = String(req.request_id);
  if (mockStudyAssetWrites.has(reqId)) {
    const cached = structuredClone(mockStudyAssetWrites.get(reqId)) as Record<string, unknown>;
    cached.replayed = true;
    return cached;
  }
  if (req.asset_id) {
    const asset = mockStudyAssets.get(String(req.asset_id));
    if (!asset || asset.deleted_at !== null) throw new Error("study_asset_not_found");
    const link = upsertMockLink(asset.asset_id, req.target as Record<string, unknown>, Date.now());
    const receipt = {
      request_id: reqId,
      asset: structuredClone(asset),
      links: [link],
      created_asset: false,
      replayed: false,
    };
    mockStudyAssetWrites.set(reqId, structuredClone(receipt));
    return receipt;
  }
  return extraCommands.get("create_or_attach_study_asset")!({
    request: {
      request_id: reqId,
      kind: req.kind,
      title: "",
      summary: "",
      author_attribution: "小π",
      external_ref_id: req.external_ref_id,
      targets: [req.target],
    },
  });
});

extraCommands.set("update_study_asset_link", (args) => {
  const req = args.request as { link_id: string; reader_note: string; title?: string | null };
  const link = mockStudyAssetLinks.get(req.link_id);
  if (!link || link.removed_at !== null) throw new Error("study_asset_link_not_found");
  const asset = mockStudyAssets.get(link.asset_id);
  if (!asset || asset.deleted_at !== null) throw new Error("study_asset_not_found");
  link.reader_note = req.reader_note.trim();
  link.updated_at = Date.now();
  if (req.title?.trim()) {
    asset.title = req.title.trim();
    asset.updated_at = link.updated_at;
  }
  return { asset: structuredClone(asset), link: structuredClone(link) };
});

extraCommands.set("set_study_asset_canvas_card", (args) => {
  sandboxCalls.push({ command: "set_study_asset_canvas_card", args });
  const req = args.request as {
    link_id: string;
    page_id?: string | null;
    canvas_card?: { x: number; y: number; width: number; height?: number | null; collapsed: boolean } | null;
  };
  const link = mockStudyAssetLinks.get(req.link_id);
  if (!link || link.removed_at !== null) throw new Error("study_asset_link_not_found");
  if (link.host_kind !== "ink_note") throw new Error("study_asset_canvas_card_requires_ink_note");
  const asset = mockStudyAssets.get(link.asset_id);
  if (!asset || asset.deleted_at !== null) throw new Error("study_asset_not_found");
  const anchor: Record<string, unknown> = link.host_anchor ? { ...(link.host_anchor as Record<string, unknown>) } : {};
  if (req.page_id) anchor.page_id = req.page_id;
  if (req.canvas_card) {
    anchor.canvas_card = {
      x: req.canvas_card.x,
      y: req.canvas_card.y,
      width: Math.min(720, Math.max(180, req.canvas_card.width)),
      ...(typeof req.canvas_card.height === "number" ? { height: req.canvas_card.height } : {}),
      collapsed: Boolean(req.canvas_card.collapsed),
    };
  } else {
    delete anchor.canvas_card;
  }
  link.host_anchor = Object.keys(anchor).length > 0 ? anchor : null;
  link.updated_at = Date.now();
  return { asset: structuredClone(asset), link: structuredClone(link) };
});

extraCommands.set("unlink_study_asset", (args) => {
  const reqId = String(args.requestId);
  if (mockStudyAssetWrites.has(reqId)) {
    const cached = structuredClone(mockStudyAssetWrites.get(reqId)) as Record<string, unknown>;
    cached.replayed = true;
    return cached;
  }
  const link = mockStudyAssetLinks.get(String(args.linkId));
  if (!link) throw new Error("study_asset_link_not_found");
  link.removed_at = Date.now();
  const remaining = [...mockStudyAssetLinks.values()].filter(
    (l) => l.asset_id === link.asset_id && l.removed_at === null,
  ).length;
  const receipt = {
    request_id: reqId,
    link_id: link.link_id,
    asset_id: link.asset_id,
    remaining_active_links: remaining,
    replayed: false,
  };
  mockStudyAssetWrites.set(reqId, structuredClone(receipt));
  return receipt;
});

extraCommands.set("delete_study_asset", (args) => {
  const reqId = String(args.requestId);
  if (mockStudyAssetWrites.has(reqId)) {
    const cached = structuredClone(mockStudyAssetWrites.get(reqId)) as Record<string, unknown>;
    cached.replayed = true;
    return cached;
  }
  const asset = mockStudyAssets.get(String(args.assetId));
  if (!asset) throw new Error("study_asset_not_found");
  const now = Date.now();
  asset.deleted_at = now;
  let removed = 0;
  for (const link of mockStudyAssetLinks.values()) {
    if (link.asset_id === asset.asset_id && link.removed_at === null) {
      link.removed_at = now;
      removed += 1;
    }
  }
  const receipt = {
    request_id: reqId,
    asset_id: asset.asset_id,
    removed_links: removed,
    replayed: false,
  };
  mockStudyAssetWrites.set(reqId, structuredClone(receipt));
  return receipt;
});

extraCommands.set("list_host_study_assets", (args) => {
  const hostKind = String(args.hostKind);
  const hostId = String(args.hostId);
  const results = [];
  for (const link of mockStudyAssetLinks.values()) {
    if (link.removed_at !== null || link.host_kind !== hostKind || link.host_id !== hostId) continue;
    const asset = mockStudyAssets.get(link.asset_id);
    if (!asset || asset.deleted_at !== null) continue;
    const total = [...mockStudyAssetLinks.values()].filter(
      (l) => l.asset_id === asset.asset_id && l.removed_at === null,
    ).length;
    const inkAnchor = hostKind === "ink_note"
      ? resolveMockInkAnchor(hostId, link.host_anchor)
      : { status: "none" as const, pageIndex: null };
    results.push({
      asset: structuredClone(asset),
      link: structuredClone(link),
      sourceStatus: resolveMockSourceStatus(asset),
      inkAnchorStatus: inkAnchor.status,
      inkPageIndex: inkAnchor.pageIndex,
      otherActiveLinkCount: Math.max(0, total - 1),
    });
  }
  return results.sort((x, y) => y.link.created_at - x.link.created_at);
});

extraCommands.set("list_study_asset_library", (args) => {
  const query = typeof args.query === "string" ? args.query.trim().toLowerCase() : "";
  const kindFilter = typeof args.kindFilter === "string" ? args.kindFilter : null;
  const seenExt = new Set<string>();
  const out = [];
  for (const asset of mockStudyAssets.values()) {
    if (asset.deleted_at !== null) continue;
    if (asset.external_ref_id) seenExt.add(`${asset.kind}:${asset.external_ref_id}`);
    if (kindFilter && asset.kind !== kindFilter) continue;
    if (query && !`${asset.title} ${asset.summary} ${asset.markdown_copy ?? ""}`.toLowerCase().includes(query)) {
      continue;
    }
    const activeLinks = [...mockStudyAssetLinks.values()].filter(
      (l) => l.asset_id === asset.asset_id && l.removed_at === null,
    ).length;
    out.push({
      assetId: asset.asset_id,
      kind: asset.kind,
      title: asset.title,
      summary: asset.summary,
      authorAttribution: asset.author_attribution,
      epistemicRole: asset.epistemic_role,
      markdownCopy: asset.markdown_copy,
      externalRefId: asset.external_ref_id,
      dialogueSource: asset.dialogue_source,
      sourceStatus: resolveMockSourceStatus(asset),
      promoted: true,
      activeLinkCount: activeLinks,
      createdAtLabel: String(asset.created_at),
    });
  }
  if (!kindFilter || kindFilter === "sketch") {
    for (const [id, raw] of storedSketches.entries()) {
      if (seenExt.has(`sketch:${id}`)) continue;
      const sk = raw as { spec: { title: string; summary: string }; created_at?: string };
      if (query && !`${sk.spec.title} ${sk.spec.summary} ${id}`.toLowerCase().includes(query)) continue;
      out.push({
        assetId: null,
        kind: "sketch",
        title: sk.spec.title,
        summary: sk.spec.summary,
        authorAttribution: "小π",
        epistemicRole: "pi_scaffold",
        markdownCopy: null,
        externalRefId: id,
        dialogueSource: null,
        sourceStatus: "available",
        promoted: false,
        activeLinkCount: 0,
        createdAtLabel: sk.created_at ?? "",
      });
    }
  }
  if (!kindFilter || kindFilter === "math_scene") {
    for (const [id, raw] of storedScenes.entries()) {
      if (seenExt.has(`math_scene:${id}`)) continue;
      const sc = raw as { spec: { title: string; subtitle?: string }; created_at?: string };
      const summary = sc.spec.subtitle ?? sc.spec.title;
      if (query && !`${sc.spec.title} ${summary} ${id}`.toLowerCase().includes(query)) continue;
      out.push({
        assetId: null,
        kind: "math_scene",
        title: sc.spec.title,
        summary,
        authorAttribution: "小π",
        epistemicRole: "pi_scaffold",
        markdownCopy: null,
        externalRefId: id,
        dialogueSource: null,
        sourceStatus: "available",
        promoted: false,
        activeLinkCount: 0,
        createdAtLabel: sc.created_at ?? "",
      });
    }
  }
  return out;
});
extraCommands.set("mount_inquiry_root", (args) => {
  sandboxCalls.push({ command: "mount_inquiry_root", args });
  const inquiryId = String(args.inquiryId);
  const rootPath = String(args.rootPath);
  const existing = mountedRoots.find(m => m.inquiry_id === inquiryId && m.root_path === rootPath);
  if (existing) {
    existing.status = "active";
    existing.detached_at = null;
    if (args.label) existing.label = String(args.label);
    return structuredClone(existing);
  }
  const created = {
    mount_id: `mathscape:mount/${mountedRoots.length + 1}`,
    inquiry_id: inquiryId,
    root_path: rootPath,
    label: args.label ? String(args.label) : null,
    status: "active" as const,
    created_at: "t1",
    detached_at: null,
    exists: true,
  };
  mountedRoots.push(created);
  return structuredClone(created);
});
extraCommands.set("detach_inquiry_root", (args) => {
  sandboxCalls.push({ command: "detach_inquiry_root", args });
  const found = mountedRoots.find(m => m.mount_id === args.mountId);
  if (found) {
    found.status = "detached";
    found.detached_at = "t9";
  }
  return structuredClone(found ?? {});
});
extraCommands.set("list_mounted_root_entries", (args) => {
  sandboxCalls.push({ command: "list_mounted_root_entries", args });
  const mount = mountedRoots.find(m => m.mount_id === args.mountId);
  if (!mount) throw new Error(`mount not found: ${String(args.mountId)}`);
  const relDir = String(args.relDir ?? "");
  if (relDir === "runs/p50c") {
    const f = frozenShelfByRel.get("runs/p50c/edit.py");
    return {
      mountId: mount.mount_id,
      rootPath: mount.root_path,
      relDir,
      entries: [
        { relPath: "runs/p50c/edit.py", name: "edit.py", isDir: false, byteSize: 64, media: "text", supported: true, frozenShelfPath: f?.shelfPath ?? null },
      ],
      truncated: false,
    };
  }
  const t = frozenShelfByRel.get("trajectory.md");
  return {
    mountId: mount.mount_id,
    rootPath: mount.root_path,
    relDir: "",
    entries: [
      { relPath: "runs/p50c", name: "runs/p50c", isDir: true, byteSize: null, media: null, supported: true, frozenShelfPath: null },
      { relPath: "trajectory.md", name: "trajectory.md", isDir: false, byteSize: 42, media: "markdown", supported: true, frozenShelfPath: t?.shelfPath ?? null },
    ],
    truncated: false,
  };
});
extraCommands.set("read_mounted_file", (args) => {
  sandboxCalls.push({ command: "read_mounted_file", args });
  const mount = mountedRoots.find(m => m.mount_id === args.mountId);
  if (!mount) throw new Error(`mount not found: ${String(args.mountId)}`);
  const relPath = String(args.relPath);
  const file = mountedFilesByPath.get(relPath);
  if (!file) throw new Error(`mounted file not found: ${relPath}`);
  const ownerInquiryId = args.targetInquiryId ? String(args.targetInquiryId) : mount.inquiry_id;
  const frozen = frozenShelfByRel.get(relPath);
  return {
    mountId: mount.mount_id,
    inquiryId: ownerInquiryId,
    rootPath: mount.root_path,
    relPath,
    absPath: `${mount.root_path}/${relPath}`,
    filename: file.name,
    kind: file.media,
    language: file.media === "text" ? "python" : null,
    text: file.content,
    pdfBase64: null,
    byteSize: file.content.length,
    truncated: false,
    frozenShelfPath: frozen?.shelfPath ?? null,
    frozenItemId: frozen?.itemId ?? null,
    artifactId: null,
  };
});
extraCommands.set("freeze_mounted_files", (args) => {
  sandboxCalls.push({ command: "freeze_mounted_files", args });
  const inquiryId = String(args.inquiryId);
  const files = (args.files as Array<{ mountId: string; relPath: string }>) ?? [];
  const frozen: Array<Record<string, unknown>> = [];
  const reqId = `mathscape:curation/freeze-${curationBoard.requests.length + 1}`;
  const items: Array<Record<string, unknown> & { item_id: string; state: string }> = [];
  for (const f of files) {
    const existing = frozenShelfByRel.get(f.relPath);
    if (existing) {
      frozen.push({ mountId: f.mountId, relPath: f.relPath, itemId: existing.itemId, shelfPath: existing.shelfPath, sha256: "sha-reused", byteSize: 42, reused: true });
      continue;
    }
    const mount = mountedRoots.find(m => m.mount_id === f.mountId);
    const meta = mountedFilesByPath.get(f.relPath) ?? { name: f.relPath.split("/").pop() || f.relPath, content: "frozen", media: "markdown" as const };
    const shelfPath = `shelf/inq-demo/local/repo/${f.relPath}`;
    const itemId = `item-freeze-${frozenShelfByRel.size + 1}`;
    frozenShelfByRel.set(f.relPath, { itemId, shelfPath });
    items.push({
      item_id: itemId,
      request_id: reqId,
      ordinal: items.length,
      kind: "file",
      locator: `${mount?.root_path ?? "/work/exp8"}/${f.relPath}`,
      media: meta.media,
      byte_size: meta.content.length,
      reason: `从挂载目录冻结：${f.relPath}`,
      focus: null,
      state: "shelved",
      shelf_path: shelfPath,
      title: meta.name,
      artifact_id: null,
    });
    frozen.push({ mountId: f.mountId, relPath: f.relPath, itemId, shelfPath, sha256: "sha-frozen", byteSize: meta.content.length, reused: false });
  }
  if (items.length > 0) {
    curationBoard.requests.push({
      request: {
        request_id: reqId,
        investigation_id: "sandbox:sbx_demo",
        inquiry_id: inquiryId,
        origin: "user",
        roots: [],
        urls: [],
        queries: [],
        network: false,
        reason: "冻结本地参考文件",
        state: "completed",
        index_shelf_path: "shelf/inq-demo/INDEX.md",
        created_at: "t2",
      },
      items,
    });
  }
  return { inquiryId, frozen, indexShelfPath: "shelf/inq-demo/INDEX.md" };
});
// Model independent desktop windows against the same synthetic investigation.
type TestRoute = import("../src/inquiry/study-route").StudyRoute;
const routes = new Map<string, TestRoute>();
const writes = new Map<string, string>();
extraCommands.set("list_study_routes", args => structuredClone([...routes.entries()]
  .filter(([key, route]) => key.startsWith(`${args.investigationId}/`) && route.inquiry_id === args.inquiryId)
  .map(([, route]) => route)));
extraCommands.set("save_study_route", args => {
  const route = structuredClone(args.route as TestRoute);
  const key = `${args.investigationId}/${route.id}`;
  const write = `${args.investigationId}/${args.requestId}`;
  const payload = JSON.stringify(route);
  if (writes.get(write) === payload) return;
  if (writes.has(write) || (routes.get(key)?.revision ?? 0) !== route.revision) throw new Error("study_route_conflict");
  writes.set(write, payload);
  route.revision++;
  routes.set(key, route);
});
extraCommands.set("delete_study_route", args => {
  const key = `${args.investigationId}/${args.routeId}`;
  const existing = routes.get(key);
  if (!existing || existing.inquiry_id !== args.inquiryId) return false;
  routes.delete(key);
  return true;
});
const routeReadings = new Map<string, ArrayBuffer>();
extraCommands.set("open_study_reading", args => {
  const id = (args.pin as { artifact_id: string }).artifact_id;
  const bytes = routeReadings.get(id);
  if (!bytes) throw new Error("unavailable");
  return bytes.slice(0);
});
extraCommands.set("resolve_study_reading", args => {
  const pin = args.pin as { kind: string; artifact_id?: string; content_hash?: string; start?: number; end?: number; first?: number; last?: number };
  const id = pin.artifact_id ?? "";
  const bytes = routeReadings.get(id);
  if (!bytes) throw new Error("study_reading_unavailable");
  const view = new DataView(bytes);
  if (view.getUint8(0) === 0) {
    const raw = new Uint8Array(bytes, 1);
    const text = new TextDecoder().decode(raw);
    const hash = pin.content_hash ?? id.replace(/^mathscape:artifact\/sha256\//, "sha256:");
    return {
      artifact_id: id,
      title: "route-reading.md",
      prefer_canonical: true,
      upgraded_to_canonical: false,
      focus_start: pin.start ?? 0,
      focus_end: pin.end ?? raw.byteLength,
      focus_artifact_id: id,
      block_ids: ["b-route-0"],
      ink_markdown_target: {
        artifact_id: id,
        content_hash: hash,
        first_block: "b-route-0",
        last_block: "b-route-0",
      },
      excerpt: text.slice(0, 120),
    };
  }
  if (view.getUint8(0) === 1) {
    const first = view.getUint32(1, true);
    const last = view.getUint32(5, true);
    return {
      artifact_id: id,
      title: "route-reading.pdf",
      prefer_canonical: false,
      upgraded_to_canonical: false,
      pdf_page_index: Math.max(0, first - 1),
      pdf_last_page_index: Math.max(0, last - 1),
    };
  }
  throw new Error("study_reading_unavailable");
});
type TestWorkingClaim = import("../src/inquiry/working-claim").WorkingClaim;
const workingClaims = new Map<string, TestWorkingClaim>();
extraCommands.set("list_working_claims", args => structuredClone([...workingClaims.entries()]
  .filter(([key, claim]) => key.startsWith(`${args.investigationId}/`) && claim.inquiry_id === args.inquiryId)
  .map(([, claim]) => claim)));
extraCommands.set("apply_working_claim_action", args => {
  const inv = String(args.investigationId ?? "");
  const action = args.action as Record<string, unknown>;
  const now = new Date().toISOString();
  if (action.kind === "create") {
    const inquiryId = String(action.inquiry_id);
    for (const [k, existing] of workingClaims) {
      if (k.startsWith(`${inv}/`) && existing.inquiry_id === inquiryId) existing.is_active = false;
    }
    const id = `mathscape:working-claim/${Math.random().toString(16).slice(2, 14)}`;
    const claim: TestWorkingClaim = {
      claim_id: id,
      inquiry_id: inquiryId,
      status: "sketching",
      is_active: true,
      user_claim: String(action.user_claim ?? ""),
      agent_mirror: null,
      active_probe: null,
      probe_evidence_ref: null,
      gap_note: null,
      ink_ref: (action.ink_ref as TestWorkingClaim["ink_ref"]) ?? null,
      history: [{ at: now, actor: "user", action: "user_created", summary: "created" }],
      promoted_change_set_id: null,
      revision: 1,
      created_at: now,
      updated_at: now,
    };
    workingClaims.set(`${inv}/${id}`, claim);
    return structuredClone(claim);
  }
  const key = `${inv}/${String(action.claim_id ?? "")}`;
  const current = workingClaims.get(key);
  if (!current) throw new Error(`unknown_working_claim: ${String(action.claim_id ?? "")}`);
  if (action.kind === "correct_mirror") {
    current.user_claim = String(action.user_claim ?? current.user_claim);
    current.agent_mirror = null;
    current.active_probe = null;
    current.status = "sketching";
    current.is_active = true;
  } else if (action.kind === "mark_gap") {
    current.gap_note = String(action.gap_note ?? "");
    current.active_probe = null;
    current.status = "agreed_gap";
    current.is_active = true;
  } else if (action.kind === "park") {
    current.status = "archived";
    current.is_active = false;
  } else if (action.kind === "resume") {
    for (const [k, other] of workingClaims) {
      if (k.startsWith(`${inv}/`) && other.inquiry_id === current.inquiry_id) other.is_active = false;
    }
    current.status = current.active_probe ? "probing" : current.gap_note ? "agreed_gap" : "sketching";
    current.is_active = true;
  }
  current.revision += 1;
  current.updated_at = now;
  return structuredClone(current);
});
extraCommands.set("list_inquiries", () => {
  const snapshot = structuredClone(inquiryBoard);
  for (const inquiry of snapshot.inquiries as Array<Record<string, unknown>>) {
    const id = String(inquiry.inquiry_id);
    let indexShelfPath: string | null = null;
    let dossier: unknown = null;
    const items: Array<Record<string, unknown> & { item_id: string; state: string }> = [];
    for (const entry of curationBoard.requests) {
      if (entry.request.inquiry_id !== id) continue;
      if (entry.request.index_shelf_path) indexShelfPath = String(entry.request.index_shelf_path);
      if (entry.request.dossier) dossier = structuredClone(entry.request.dossier);
      for (const item of entry.items) {
        if (item.state === "shelved" && item.shelf_path) items.push(structuredClone(item));
      }
    }
    inquiry.materials = {
      ...(indexShelfPath ? { indexShelfPath } : {}),
      ...(dossier ? { dossier } : {}),
      items,
    };
    const ownMounts = mountedRoots
      .filter(m => m.inquiry_id === id && m.status === "active")
      .map(m => ({ ...structuredClone(m), inherited: false }));
    let ancestorId = inquiry.parent_id ? String(inquiry.parent_id) : null;
    const seenAncestors = new Set<string>([id]);
    while (ancestorId && !seenAncestors.has(ancestorId)) {
      seenAncestors.add(ancestorId);
      for (const pm of mountedRoots.filter(m => m.inquiry_id === ancestorId && m.status === "active")) {
        if (!ownMounts.some(m => m.root_path === pm.root_path)) {
          ownMounts.push({ ...structuredClone(pm), inherited: true });
        }
      }
      const ancestor = (snapshot.inquiries as Array<Record<string, unknown>>).find(item => String(item.inquiry_id) === ancestorId);
      ancestorId = ancestor?.parent_id ? String(ancestor.parent_id) : null;
    }
    inquiry.mountedRoots = ownMounts;
    const sketches: Array<Record<string, unknown>> = [];
    for (const sketch of storedSketches.values()) {
      const spec = sketch.spec as Record<string, unknown> | undefined;
      if (spec?.inquiry_id === id) {
        sketches.push({
          sketchId: sketch.sketch_id,
          title: spec.title,
          summary: spec.summary,
          createdAt: sketch.created_at,
          ...(spec.sage_receipt_ref ? { sageReceiptRef: spec.sage_receipt_ref } : {}),
        });
      }
    }
    inquiry.sketches = sketches;
    const scenes: Array<Record<string, unknown>> = [];
    for (const scene of storedScenes.values()) {
      const spec = scene.spec as Record<string, unknown> | undefined;
      if (spec?.inquiry_id === id) {
        scenes.push({
          sceneId: scene.scene_id,
          kind: spec.kind,
          title: spec.title,
          subtitle: spec.subtitle ?? null,
          createdAt: scene.created_at,
          ...(spec.sage_receipt_ref ? { sageReceiptRef: spec.sage_receipt_ref } : {}),
        });
      }
    }
    inquiry.scenes = scenes;
    const sageProbes: Array<Record<string, unknown>> = [];
    for (const r of storedSageReceipts.values()) {
      if (r.inquiry_id === id) {
        const assertions = (r.assertions as Array<{ passed: boolean }>) ?? [];
        const profile = (r.profile as { backend_kind?: string }) ?? {};
        sageProbes.push({
          receiptId: r.receipt_id,
          purpose: r.purpose,
          status: r.status,
          exactness: r.exactness,
          backendKind: profile.backend_kind ?? "sympy_fallback",
          assertionCount: assertions.length,
          passedCount: assertions.filter(a => a.passed).length,
          createdAt: r.created_at,
        });
      }
    }
    inquiry.sageProbes = sageProbes;
  }
  return snapshot;
});
extraCommands.set("create_inquiry", (args) => {
  const input = args.input as { text: string; mode: string; parent_id?: string | null; anchors?: unknown[] };
  const inquiry = { inquiry_id: `mathscape:inquiry/${inquiryBoard.inquiries.length + 1}`, text: input.text, refined_text: null, mode: input.mode,
    status: "open", parent_id: input.parent_id ?? null, anchors: input.anchors ?? [], mode_history: [{ mode: input.mode, at: "t1" }], created_by: "mathscape-desktop-user",
    created_at: "t1", updated_at: "t1", status_history: [{ status: "open", at: "t1" }], resolution: null,
    serving: [] as Array<Record<string, unknown>>, receipts: [] as HarnessReceipt[] };
  inquiryBoard.inquiries.push(inquiry);
  return inquiry;
});
extraCommands.set("update_inquiry", (args) => {
  const update = args.update as Record<string, unknown> & { inquiry_id: string };
  const inquiry = inquiryBoard.inquiries.find(item => item.inquiry_id === update.inquiry_id)!;
  for (const key of ["mode", "status", "refined_text", "text", "anchors"]) if (key in update) inquiry[key] = update[key];
  if ("status" in update) inquiry.resolution = null;
  return inquiry;
});
extraCommands.set("create_inquiry_receipt", (args) => {
  sandboxCalls.push({ command: "create_receipt", args });
  const input = args.input as Record<string, unknown> & { inquiry_id: string; body?: string };
  const inquiry = inquiryBoard.inquiries.find(item => item.inquiry_id === input.inquiry_id)!;
  const source = input.source as Record<string, unknown>;
  const snapshot = inquiryBoard.inkSnapshots.find(item => item.snapshotId === source.snapshot_id);
  const receipt: HarnessReceipt = {
    receipt_id: `mathscape:inquiry-receipt/${inquiry.receipts.length + 1}`, inquiry_id: inquiry.inquiry_id, form: input.form,
    body: String(input.body ?? "").trim(), source: snapshot ? { ...source, document_title: snapshot.documentTitle, label: snapshot.label } : source,
    covers: [], covered_objects: ((input.covered_objects as string[] | undefined) ?? []).map(id => ({ object_id: id, revision_id: harnessRevision(id) })),
    referenced_shelf_paths: input.referenced_shelf_paths ?? [], self_assessment: (input.self_assessment as string | null | undefined) ?? null, listener_feedback: [],
    created_by: "mathscape-desktop-user", created_at: "t2", updated_at: "t2",
  };
  inquiry.receipts.push(receipt);
  return receipt;
});
extraCommands.set("update_inquiry_receipt", (args) => {
  const update = args.update as Record<string, unknown>;
  const { receipt } = findReceipt(update.receipt_id);
  if ("self_assessment" in update) receipt.self_assessment = update.self_assessment as string | null;
  if ("covers" in update) receipt.covers = update.covers;
  const pinned = (receipt.covered_objects as Array<{ object_id: string; revision_id: string }> | undefined) ?? [];
  const requested = (update.covered_objects as string[] | undefined) ?? pinned.map(object => object.object_id);
  const again = (update.reconfirm_objects as string[] | undefined) ?? [];
  receipt.covered_objects = requested.map(id => ({
    object_id: id,
    revision_id: again.includes(id) ? harnessRevision(id) : pinned.find(object => object.object_id === id)?.revision_id ?? harnessRevision(id),
  }));
  if ("referenced_shelf_paths" in update) receipt.referenced_shelf_paths = update.referenced_shelf_paths;
  return receipt;
});
extraCommands.set("withdraw_inquiry_receipt", (args) => {
  const { inquiry, receipt } = findReceipt(args.receiptId);
  inquiry.receipts = inquiry.receipts.filter(item => item !== receipt);
  return { ...receipt, withdrawn_at: "t9" };
});
extraCommands.set("resolve_inquiry", (args) => {
  sandboxCalls.push({ command: "resolve", args });
  const inquiry = inquiryBoard.inquiries.find(item => item.inquiry_id === args.inquiryId)!;
  let understood = inquiry.receipts.filter(item => item.self_assessment === "understood").map(item => item.receipt_id);
  if (understood.length === 0) {
    const descendantIds = new Set<string>();
    const queue = [inquiry.inquiry_id];
    while (queue.length > 0) {
      const current = queue.shift()!;
      for (const item of inquiryBoard.inquiries) {
        if (item.parent_id === current && !descendantIds.has(item.inquiry_id)) {
          descendantIds.add(item.inquiry_id);
          queue.push(item.inquiry_id);
        }
      }
    }
    understood = inquiryBoard.inquiries
      .filter(child => descendantIds.has(child.inquiry_id) && child.status === "answered")
      .flatMap(child => child.receipts.filter(r => r.self_assessment === "understood").map(r => r.receipt_id));
  }
  if (understood.length === 0) throw new Error("需要自评为已理解的回执");
  inquiry.status = "answered";
  inquiry.resolution = { summary: args.summary ?? null, receipt_ids: understood, at: "t3" };
  return inquiry;
});
extraCommands.set("attach_change_set_to_inquiry", (args) => {
  const index = inquiryBoard.explorations.findIndex(item => item.changeSetId === args.changeSetId);
  const [exploration] = inquiryBoard.explorations.splice(index, 1);
  inquiryBoard.inquiries.find(item => item.inquiry_id === args.inquiryId)!.serving.push({ ...exploration, origin: "user" });
  return {};
});
extraCommands.set("list_pending_change_sets", (args) => {
  const failure = sessionStorage.getItem("harness.failQueue");
  if (failure) throw new Error(failure);
  return listPendingChangeSets(args);
});
const listPendingChangeSets = (args: Record<string, unknown>) => ({
  // Only specs that opt in (sessionStorage harness.proposals) see a pending proposal.
  investigationId: String(args.investigationId), baseCommit: null,
  items: proposalReview.accepted || sessionStorage.getItem("harness.proposals") !== "1" ? []
    : sessionStorage.getItem("harness.fineGrained") === "1" ? [structuredClone(ensureFineGrained())]
      : [sessionStorage.getItem("harness.multiSnapshot") === "1" ? multiSnapshotItem() : proposalItem()],
});
extraCommands.set("get_change_set_snapshot", (args) => {
  proposalReview.calls.push({ command: "snapshot", args });
  const failure = proposalReview.failSnapshot || sessionStorage.getItem("harness.failSnapshot");
  if (failure) throw new Error(failure);
  const heading = new TextEncoder().encode("# 引理 C").length;
  return {
    conversionId: null,
    document: {
      source: proposalSource,
      blocks: [
        { id: "pb1", kind: "heading", range: { start: 0, end: heading } },
        { id: "pb2", kind: "paragraph", range: { start: proposalStart, end: proposalBytes.length - 1 } },
      ],
      snapshot: { content_hash: "sha256:sbx", byte_size: proposalBytes.length },
    },
  };
});
extraCommands.set("preview_change_set_impact", () => ({
  changeSetId: "mathscape:change-set/demo", version: 3, plannedWith: [],
  impact: { plan_fingerprint: "p", status: "ready", base_commit: null, direct_changes: [{ object_id: "a", kind: "SourceSpan", action: "create" }, { object_id: "b", kind: "SourceSemanticUnit", action: "create" }], affected_objects: [], diagnostics: [] },
}));
extraCommands.set("plan_change_set_batch", (args) => {
  proposalReview.calls.push({ command: "plan", args });
  return { investigationId: String(args.investigationId), baseCommit: null, selections: args.selections, impact: { plan_fingerprint: "p", status: "ready", base_commit: null, direct_changes: [], affected_objects: [], diagnostics: [] }, perChangeSet: [], batchPlanFingerprint: "bp" };
});
extraCommands.set("accept_change_set_batch", (args) => {
  proposalReview.calls.push({ command: "accept", args });
  proposalReview.accepted = true;
  return { commitId: "c", accepted: args.selections, receipt: {} };
});
extraCommands.set("plan_change_set_items", (args) => {
  proposalReview.calls.push({ command: "plan_items", args });
  const item = ensureFineGrained();
  const available = new Set(fgRemainingRefs(item));
  const selected = fgSelectClosure((args.selectedRefs as string[]) ?? [], available);
  const selectedSet = new Set(selected);
  const remaining = [...available].filter(r => !selectedSet.has(r));
  return {
    investigationId: String(args.investigationId),
    changeSetId: String(item.changeSetId),
    version: Number(item.version),
    proposalFingerprint: String(item.proposalFingerprint),
    baseCommit: null,
    selectedRefs: selected,
    remainingRefs: remaining,
    willSplit: remaining.length > 0,
    missingUpstream: [],
    planFingerprint: `item-plan-${selected.join(",")}`,
    impact: {
      plan_fingerprint: `item-plan-${selected.join(",")}`,
      status: "ready",
      base_commit: null,
      direct_changes: selected.map(ref => ({ object_id: ref, kind: "SourceSemanticUnit", action: "create" })),
      affected_objects: [],
      diagnostics: [],
    },
  };
});
extraCommands.set("accept_change_set_items", (args) => {
  proposalReview.calls.push({ command: "accept_items", args });
  const item = ensureFineGrained();
  const available = new Set(fgRemainingRefs(item));
  const accepted = fgSelectClosure((args.selectedRefs as string[]) ?? [], available);
  const acceptedSet = new Set(accepted);
  const remaining = [...available].filter(r => !acceptedSet.has(r));
  const oldVersion = Number(item.version);
  if (remaining.length === 0) {
    proposalReview.accepted = true;
    return { commitId: `c-v${oldVersion}`, changeSetId: item.changeSetId, version: oldVersion, acceptedRefs: accepted, splitVersion: null, receipt: {} };
  }
  const nextVersion = oldVersion + 1;
  const history = [
    {
      version: oldVersion, state: "accepted", createdAt: "2026-11-10T09:00:00+08:00",
      proposedBy: item.proposedBy, diagnostics: [], proposal: structuredClone(item.proposal),
      decision: { kind: "accepted", partial: true, accepted_refs: accepted, split_to_version: nextVersion },
    },
    ...((item.history as Array<Record<string, unknown>>) ?? []),
  ];
  const oldProposal = item.proposal as Record<string, unknown>;
  const keepSet = new Set(remaining);
  const nextObjects = ((oldProposal.proposed_objects as Array<Record<string, unknown>>) ?? [])
    .filter(o => keepSet.has(String(o.local_ref)))
    .map(o => {
      const copy = structuredClone(o);
      const payload = copy.payload as Record<string, unknown> | undefined;
      if (payload) {
        if (payload.parent === "$new:u1" && acceptedSet.has("u1")) payload.parent = "mathscape:source-unit/fg-u1";
        if (payload.source === "$new:u1" && acceptedSet.has("u1")) payload.source = "mathscape:source-unit/fg-u1";
        if (Array.isArray(payload.source_spans)) payload.source_spans = (payload.source_spans as string[]).map(s => s === "$new:s1" ? "mathscape:source-span/fg-s1" : s);
        if (Array.isArray(payload.evidence_spans)) payload.evidence_spans = (payload.evidence_spans as string[]).map(s => s === "$new:s1" ? "mathscape:source-span/fg-s1" : s);
      }
      return copy;
    });
  const oldResult = item.result as Record<string, unknown>;
  fineGrainedState = {
    ...item,
    version: nextVersion,
    proposedBy: "system:split",
    proposalFingerprint: `fp-fg-v${nextVersion}`,
    proposal: { ...oldProposal, proposed_objects: nextObjects },
    result: {
      ...oldResult,
      diagnostics: ((oldResult.diagnostics as Array<Record<string, unknown>>) ?? []).filter(d => !d.local_ref || keepSet.has(String(d.local_ref))),
    },
    anchors: [{
      span_ref: "mathscape:source-span/fg-s1", span_id: "mathscape:source-span/fg-s1", origin: "head", artifact: "md-sbx", conversion: null,
      range: { start: proposalStart, end: proposalEnd }, block_ids: ["pb2"], page: { pdf_page_index: 1, page_number: 2 },
      granularity: "inline", excerpt: proposalQuote, verified: true, compiled: true,
    }],
    history,
  };
  return { commitId: `c-v${oldVersion}`, changeSetId: item.changeSetId, version: oldVersion, acceptedRefs: accepted, splitVersion: nextVersion, receipt: {} };
});
extraCommands.set("reject_change_set_items", (args) => {
  proposalReview.calls.push({ command: "reject_items", args });
  const item = ensureFineGrained();
  const available = new Set(fgRemainingRefs(item));
  const rejected = fgRejectClosure((args.rejectedRefs as string[]) ?? [], available);
  const rejectedSet = new Set(rejected);
  const remaining = [...available].filter(r => !rejectedSet.has(r));
  const oldVersion = Number(item.version);
  if (remaining.length === 0) {
    proposalReview.accepted = true;
    return { changeSetId: item.changeSetId, version: oldVersion, rejectedRefs: rejected, splitVersion: null, discardedDependents: [], blockedDependents: [] };
  }
  const nextVersion = oldVersion + 1;
  const history = [
    {
      version: oldVersion, state: "discarded", createdAt: "2026-11-10T09:05:00+08:00",
      proposedBy: item.proposedBy, diagnostics: [], proposal: structuredClone(item.proposal),
      decision: { kind: "discarded", partial: true, rejected_refs: rejected, split_to_version: nextVersion, reason: args.reason ?? null },
    },
    ...((item.history as Array<Record<string, unknown>>) ?? []),
  ];
  const oldProposal = item.proposal as Record<string, unknown>;
  const keepSet = new Set(remaining);
  const nextObjects = ((oldProposal.proposed_objects as Array<Record<string, unknown>>) ?? [])
    .filter(o => o.kind === "source_span" || keepSet.has(String(o.local_ref)));
  const oldResult = item.result as Record<string, unknown>;
  fineGrainedState = {
    ...item,
    version: nextVersion,
    proposedBy: "system:split",
    proposalFingerprint: `fp-fg-v${nextVersion}`,
    proposal: { ...oldProposal, proposed_objects: nextObjects },
    result: {
      ...oldResult,
      diagnostics: ((oldResult.diagnostics as Array<Record<string, unknown>>) ?? []).filter(d => !d.local_ref || keepSet.has(String(d.local_ref))),
    },
    history,
  };
  return { changeSetId: item.changeSetId, version: oldVersion, rejectedRefs: rejected, splitVersion: nextVersion, discardedDependents: [], blockedDependents: [] };
});
extraCommands.set("preview_amend_change_set_item", (args) => {
  proposalReview.calls.push({ command: "preview_amend_item", args });
  const item = ensureFineGrained();
  const localRef = String(args.localRef ?? "");
  const edited = (args.editedItem as Record<string, unknown>) ?? {};
  const oldProposal = item.proposal as Record<string, unknown>;
  const existing = ((oldProposal.proposed_objects as Array<Record<string, unknown>>) ?? [])
    .find(o => String(o.local_ref) === localRef);
  const oldPayload = (existing?.payload as Record<string, unknown>) ?? {};
  const newPayload = (edited.payload as Record<string, unknown>) ?? {};
  const diffs: Array<{ field: string; isIdentity: boolean; before: unknown; after: unknown }> = [];
  for (const key of new Set([...Object.keys(oldPayload), ...Object.keys(newPayload)])) {
    if (JSON.stringify(oldPayload[key]) !== JSON.stringify(newPayload[key])) {
      diffs.push({ field: key, isIdentity: key === "kind" || key === "declaration", before: oldPayload[key] ?? null, after: newPayload[key] ?? null });
    }
  }
  const identityChanged = diffs.some(d => d.isIdentity);
  const objectId = ((item.result as Record<string, unknown>).staged_ids as Record<string, string> | undefined)?.[localRef] ?? `mathscape:staged/${localRef}`;
  return {
    status: "staged",
    localRef,
    objectId,
    kind: String(edited.kind ?? existing?.kind ?? "source_unit"),
    op: String(edited.op ?? existing?.op ?? "create"),
    identityChanged,
    diffs,
    diagnostics: [],
    retargetedDependents: [],
    blockedDependents: [],
  };
});
extraCommands.set("amend_change_set_item", (args) => {
  proposalReview.calls.push({ command: "amend_item", args });
  const item = ensureFineGrained();
  const localRef = String(args.localRef ?? "");
  const edited = (args.editedItem as Record<string, unknown>) ?? {};
  const reason = typeof args.reason === "string" ? args.reason : null;
  const oldVersion = Number(item.version);
  const nextVersion = oldVersion + 1;
  const oldProposal = item.proposal as Record<string, unknown>;
  const oldObjects = (oldProposal.proposed_objects as Array<Record<string, unknown>>) ?? [];
  const existing = oldObjects.find(o => String(o.local_ref) === localRef);
  const oldPayload = (existing?.payload as Record<string, unknown>) ?? {};
  const newPayload = (edited.payload as Record<string, unknown>) ?? {};
  const diffs: Array<{ field: string; isIdentity: boolean; before: unknown; after: unknown }> = [];
  for (const key of new Set([...Object.keys(oldPayload), ...Object.keys(newPayload)])) {
    if (JSON.stringify(oldPayload[key]) !== JSON.stringify(newPayload[key])) {
      diffs.push({ field: key, isIdentity: key === "kind" || key === "declaration", before: oldPayload[key] ?? null, after: newPayload[key] ?? null });
    }
  }
  const identityChanged = diffs.some(d => d.isIdentity);
  const oldResult = item.result as Record<string, unknown>;
  const objectId = (oldResult.staged_ids as Record<string, string> | undefined)?.[localRef] ?? `mathscape:staged/${localRef}`;
  const summary = {
    amendedBy: "user:amend",
    fromVersion: oldVersion,
    localRef,
    objectId,
    kind: String(edited.kind ?? existing?.kind ?? "source_unit"),
    op: String(edited.op ?? existing?.op ?? "create"),
    identityChanged,
    reason,
    diffs,
    amendedAt: "2026-12-20T00:00:00Z",
  };
  const nextObjects = oldObjects.map(o => (String(o.local_ref) === localRef ? structuredClone(edited) : o));
  const prevAmendments = (oldResult.user_amendments as Record<string, unknown> | undefined) ?? {};
  const history = [
    {
      version: oldVersion, state: "superseded", createdAt: "2026-11-10T09:00:00+08:00",
      proposedBy: item.proposedBy, diagnostics: [], proposal: structuredClone(item.proposal),
    },
    ...((item.history as Array<Record<string, unknown>>) ?? []),
  ];
  const extraDiags = sessionStorage.getItem("harness.overrideWarning") === "1"
    ? [{ level: "warn", code: "overrides_user_amendment", local_ref: localRef, message: "覆盖了你之前修改的字段" }]
    : [];
  fineGrainedState = {
    ...item,
    version: nextVersion,
    proposedBy: "user:amend",
    proposalFingerprint: `fp-fg-v${nextVersion}`,
    proposal: { ...oldProposal, proposed_objects: nextObjects },
    result: {
      ...oldResult,
      amendment: summary,
      user_amendments: { ...prevAmendments, [objectId]: summary },
      diagnostics: [...((oldResult.diagnostics as Array<Record<string, unknown>>) ?? []), ...extraDiags],
    },
    history,
  };
  return {
    changeSetId: item.changeSetId,
    version: nextVersion,
    proposalFingerprint: `fp-fg-v${nextVersion}`,
    localRef,
    objectId,
    identityChanged,
    diffs,
    diagnostics: extraDiags,
    retargetedDependents: [],
    blockedDependents: [],
  };
});

await import("../src/main");

const core = (): Core => (document.querySelector("#graph") as unknown as { _cyreg: { cy: Core } } | null)?._cyreg?.cy
  ?? ([...document.querySelectorAll<HTMLElement>("div")].find(div => (div as unknown as { _cyreg?: unknown })._cyreg) as unknown as { _cyreg: { cy: Core } })._cyreg.cy;
const appHarness = {
  agentCuration,
  registerSketch: (sketch: Record<string, unknown>) => {
    storedSketches.set(String(sketch.sketch_id), structuredClone(sketch));
  },
  registerScene: (scene: Record<string, unknown>) => {
    storedScenes.set(String(scene.scene_id), structuredClone(scene));
  },
  registerSageReceipt: (receipt: Record<string, unknown>) => {
    storedSageReceipts.set(String(receipt.receipt_id), structuredClone(receipt));
  },
  studyAssets: { assets: mockStudyAssets, links: mockStudyAssetLinks },
  documents: { a: a.document_id, b: b.document_id }, notes, links, behavior, storedDocuments: documents, noteCalls, unexpected,
  windowEvents, requestWindowClose,
  importedMarkdown, dropFiles, webSnapshot,
  sandboxCalls,
  inquiryBoard,
  routeReadings,
  advanceRouteRevision() {
    const route = [...routes.values()][0];
    route.revision++;
    route.goal = "另一窗口的目标";
  },
  /** What the review page announces after accepting a change set. */
  mapChanged: () => eventBus.emit("source-map-changed", { reason: "change-set-accepted" }),
  harnessBackends,
  sandboxRound,
  lastCopiedText: () => getLastReaderCopiedText(),
  dialogueFixture: { emitDialogue, transcript, sandboxEvents, dialogueThreads, pendingQuestions },
  canonicalGap,
  proposalReview,
  contentFailures, contentRequests, detailRequests, sourceDetailBehavior, searchBehavior, snapshots, snapshotLabelCalls,
  /** Cytoscape state of a node: selected flag and distance from the canvas centre. */
  nodeView: (id: string) => {
    const cy = core(), node = cy.getElementById(id);
    if (node.empty()) return null;
    // cy.center() centres the bounding box (node + label), so compare that.
    const box = node.renderedBoundingBox({});
    return { selected: node.selected(), dx: (box.x1 + box.x2) / 2 - cy.width() / 2, dy: (box.y1 + box.y2) / 2 - cy.height() / 2, width: cy.width(), height: cy.height() };
  },
  graphPaint: () => ({
    nodes: core().nodes().map(node => ({ id: node.id(), type: node.data("nodeType"), staged: node.hasClass("is-staged"), label: node.data("label"), shape: node.style("shape"), border: node.style("border-style"), borderColor: node.style("border-color"), color: node.style("color"), labelBackground: node.style("text-background-opacity"), labelOpacity: node.style("text-opacity"), renderedFontSize: Number.parseFloat(node.style("font-size")) * core().zoom(), width: node.width(), position: node.position() })),
    edges: core().edges().map(edge => ({ id: edge.id(), color: edge.style("line-color") })),
  }),
  zoomTo: (level: number) => { const cy = core(); cy.zoom({ level, renderedPosition: { x: cy.width() / 2, y: cy.height() / 2 } }); },
  labels: () => Object.fromEntries(core().nodes().map(node => [node.id(), String(node.data("label"))])),
  inkNodes: () => core().nodes(".ink-note-node").map(node => `${node.id()}=${String(node.data("label"))}`),
  selectNode: (id: string) => { core().getElementById(id).emit("tap"); },
  nodeClasses: (id: string) => { const node = core().getElementById(id); return node.empty() ? null : node.classes(); },
  citeUnitId,
  citeArtId,
  panTo: (x: number, y: number) => { core().pan({ x, y }); },
  /** Model position (rounded), to check the scene clump moves and restores nodes. */
  /** Right-clicks a map node (cytoscape `cxttap`). */
  nodeContextMenu: (id: string) => { core().getElementById(id).emit("cxttap"); },
  nodePosition: (id: string) => { const node = core().getElementById(id); if (node.empty()) return null; const p = node.position(); return { x: Math.round(p.x), y: Math.round(p.y) }; },
  /** Place a node (sets up a sparse focus before a scene). */
  setNodePosition: (id: string, x: number, y: number) => { core().getElementById(id).position({ x, y }); },
  /** Proposal scene ghosts (transient Cytoscape elements). */
  ghosts: () => core().nodes(".scene-ghost").map(node => ({ id: node.id(), label: String(node.data("label")), classes: node.classes(), x: node.position("x"), y: node.position("y") })),
  ghostEdges: () => core().edges(".scene-ghost-edge").map(edge => ({ id: edge.id(), label: String(edge.data("label")), source: edge.source().id(), target: edge.target().id(), classes: edge.classes() })),
  withClass: (cls: string) => core().elements(`.${cls}`).map(element => element.id()),
  inkCounts: () => Object.fromEntries(core().nodes().map(node => [node.id(), Number(node.data("inkCount") ?? 0)])),
  /** Rounded zoom/pan, to check the scene player restores the camera. */
  viewport: () => { const cy = core(), pan = cy.pan(); return { zoom: Math.round(cy.zoom() * 1000) / 1000, x: Math.round(pan.x), y: Math.round(pan.y) }; },
};
declare global { interface Window { appHarness: typeof appHarness } }
window.appHarness = appHarness;
