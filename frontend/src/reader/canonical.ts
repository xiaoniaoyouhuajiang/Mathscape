import { invoke } from "@tauri-apps/api/core";
import { t } from "../i18n";
import type { MarkdownBlockErrata } from "./markdown-errata";
import type { MarkdownBlock } from "./selection";

/**
 * Unified read-only view of a canonical markdown node (「… · 规范解析正文」).
 *
 * The backend (`get_canonical_reader_projection`) plans the registered coverage
 * ledger into page-ordered pieces: snapshot segments and uncovered gaps. Each
 * segment's text is read from its immutable physical snapshot; nothing is
 * written. See docs/canonical-markdown.md §「统一阅读投影」.
 */
export interface PageRange { from: number; to: number }

export interface CanonicalReaderSegment {
  kind: "segment";
  conversion_id: string;
  artifact_id: string;
  snapshot_pages: PageRange | null;
  pages: PageRange | null;
  overlap: PageRange | null;
  overlap_trimmed: boolean;
  is_head: boolean;
  byte_start: number;
  content_hash?: string;
  blocks?: MarkdownBlock[];
  errata?: MarkdownBlockErrata[];
  markdown: string;
}
export interface CanonicalReaderGap { kind: "gap"; pages: PageRange }
export type CanonicalReaderPiece = CanonicalReaderSegment | CanonicalReaderGap;

export interface CanonicalReaderProjection {
  canonical_id: string;
  source_pdf_artifact_id: string;
  head_artifact_id: string | null;
  total_pages: number | null;
  coverage: { covered: PageRange[]; missing: PageRange[]; head_covered: PageRange[] };
  pieces: CanonicalReaderPiece[];
  skipped: { conversion_id: string; markdown_artifact_id: string; pages: PageRange; is_head: boolean }[];
}

export function canonicalReaderProjection(canonicalId: string): Promise<CanonicalReaderProjection> {
  return invoke("get_canonical_reader_projection", { canonicalId });
}

export function pagesLabel(range: PageRange): string {
  return range.from === range.to
    ? t("reader.canonical.singlePage", { page: range.from })
    : t("reader.canonical.pageRange", { from: range.from, to: range.to });
}

export function shortArtifactId(id: string): string {
  const tail = id.split(/[/:]/).pop() ?? id;
  return tail.length > 12 ? tail.slice(0, 12) : tail;
}

/** Header line shown above one stitched segment. */
export function segmentLabel(segment: CanonicalReaderSegment): string {
  const parts = [segment.pages ? pagesLabel(segment.pages) : t("reader.canonical.unknownPages")];
  parts.push(t("reader.canonical.snapshotTag", {
    id: shortArtifactId(segment.artifact_id),
    head: segment.is_head ? t("reader.canonical.headSuffix") : "",
  }));
  if (segment.overlap) {
    parts.push(segment.overlap_trimmed
      ? t("reader.canonical.overlapTrimmed", { pages: pagesLabel(segment.overlap) })
      : t("reader.canonical.overlapRepeated", { pages: pagesLabel(segment.overlap) }));
  }
  return parts.join(" · ");
}

export function gapLabel(gap: CanonicalReaderGap): string {
  return t("reader.canonical.gapLabel", { pages: pagesLabel(gap.pages) });
}

export type MarkdownChunk = { kind: "text"; text: string } | { kind: "page"; pageId: number };

const PAGE_MARKER = /^\s*\{(\d+)\}-{16,}\s*$/;

/** Splits Marker output on `{N}----` page markers (N = 0-based PDF page). */
export function splitByPageMarkers(markdown: string): MarkdownChunk[] {
  const chunks: MarkdownChunk[] = [];
  let buffer: string[] = [];
  const flush = () => {
    const text = buffer.join("\n");
    if (text.trim()) chunks.push({ kind: "text", text });
    buffer = [];
  };
  for (const line of markdown.split("\n")) {
    const match = PAGE_MARKER.exec(line);
    if (match) { flush(); chunks.push({ kind: "page", pageId: Number(match[1]) }); }
    else buffer.push(line);
  }
  flush();
  return chunks;
}

/** One-line summary of the stitched view. */
export function projectionSummary(projection: CanonicalReaderProjection): string {
  const segments = projection.pieces.filter(piece => piece.kind === "segment").length;
  const missing = projection.coverage.missing.reduce((sum, range) => sum + range.to - range.from + 1, 0);
  const total = projection.total_pages === null
    ? t("reader.canonical.totalUnknown")
    : t("reader.canonical.totalPages", { count: projection.total_pages });
  const parts = [t("reader.canonical.summaryLead", { segments }), total];
  if (missing) parts.push(t("reader.canonical.missingPages", { count: missing }));
  if (projection.skipped.length) parts.push(t("reader.canonical.skippedSnapshots", { count: projection.skipped.length }));
  return parts.join(" · ");
}
