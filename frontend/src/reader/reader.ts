import { contentInfo, getMarkdownUnitMarkers, readSmallFile, resolveProductPath, snapshotResourceArtifact, type ContentInfo } from "./content";
import { t } from "../i18n";
import { getSourceBacklink } from "./backlink";
import { markdownRenderer } from "./markdown";
import { canonicalReaderProjection, pagesLabel, projectionSummary, segmentLabel, splitByPageMarkers, type CanonicalReaderPiece, type CanonicalReaderProjection, type CanonicalReaderSegment, type PageRange } from "./canonical";
import { canonicalParseLeases, dismissGapParse, gapCardState, gapParseJob, onGapParseChange, renderGapCard, startGapParse, tickGapCards, type ParseLease } from "./canonical-gap";
import { isCanonicalMarkdownId } from "./openable";
import { focusMatchesBlock, pageIndexOfBlock, planCanonicalLanding, snapshotPageSpan, type CanonicalLanding } from "./canonical-landing";
import { blockLabel, centredTop, isInViewport, mountReturnPoint, pinToViewportTop, scrollParentOf, viewportTopOf } from "./reading-position";
import { markdownDocument, MarkdownSelection, type AnchoredMarkdown, type MarkdownBlock, type PatchReviewMode } from "./selection";
import { ReaderInkLinks } from "./ink-links";
import { CanonicalInkController, type CanonicalBlockItem } from "./canonical-ink";
import { bindReaderCopyShortcuts, copyTextToClipboard, fragmentToTexMarkdown } from "./markdown-copy";
import { mountMarkdownOutline, type OutlineBlockDescriptor } from "./markdown-outline";
import {
  buildBlockErrataLookup,
  closeErrataDiffPopover,
  computeErrataCoverRange,
  InlineErrataEditorController,
  listMarkdownErrata,
  openErrataDiffPopover,
  revertMarkdownErrata,
  type MarkdownBlockErrata,
} from "./markdown-errata";
import { mountPdfViewer, type MountedPdfViewer } from "./pdf-viewer";
import { showContextMenu } from "../graph/context-menu";
import { closeCreateSourceUnitPopover, openCreateSourceUnitPopover } from "./create-unit-popover";
import { eventBus } from "../core/events";
import { errorMessage } from "../core/ipc";
import {
  freezeMountedFiles,
  readMountedFile,
  readShelfFile,
  registerShelfItem,
  type MountedFilePreview,
  type ShelfFilePreview,
} from "../curation/api";
import { openInkSnapshot } from "../ink/persistence";
import { startInkCreateFromTarget, type InkLinkTargetRef } from "../ink/links";
import { mountInkSnapshotReader, type InkReaderFocus } from "../ink/snapshot-reader";
import "./reader.css";

function element<K extends keyof HTMLElementTagNameMap>(tag: K, text = ""): HTMLElementTagNameMap[K] {
  const result = document.createElement(tag);
  result.textContent = text;
  return result;
}

function safeStudyRich(text: string, inline = false): HTMLElement {
  const node = element(inline ? "span" : "div");
  node.className = "reader-study-banner-prose";
  const md = markdownRenderer();
  const tpl = document.createElement("template");
  tpl.innerHTML = inline ? md.renderInline(text) : md.render(text);
  for (const img of tpl.content.querySelectorAll("img")) img.replaceWith(img.alt);
  for (const link of tpl.content.querySelectorAll("a")) {
    const span = element("span", link.textContent ?? "");
    link.replaceWith(span);
  }
  node.append(tpl.content);
  return node;
}

/**
 * In-flow, collapsible study-route banner mounted above reader content
 * (0 px occlusion on both Markdown and PDF views).
 */
export function buildStudyContextBanner(ctx: ReaderStudyContext): HTMLElement {
  const banner = element("aside");
  banner.className = "reader-study-banner";
  banner.setAttribute("role", "note");
  banner.setAttribute("aria-label", t("route.banner.aria"));

  const bar = element("div");
  bar.className = "reader-study-banner-bar";

  const lead = element("div");
  lead.className = "reader-study-banner-lead";
  const badgeText = ctx.stepNumber
    ? (ctx.stepTotal
      ? t("route.banner.stepOf", { number: ctx.stepNumber, total: ctx.stepTotal })
      : t("route.step", { number: ctx.stepNumber }))
    : t("route.title");
  const pill = element("span", badgeText);
  pill.className = "reader-study-banner-pill";
  const title = element("span");
  title.className = "reader-study-banner-title";
  title.title = ctx.readingLabel;
  title.append(safeStudyRich(ctx.readingLabel, true));
  lead.append(pill, title);

  const actions = element("div");
  actions.className = "reader-study-banner-actions";

  let expanded = false;
  const body = element("div");
  body.className = "reader-study-banner-body";
  body.hidden = true;

  const hasDetails = Boolean(
    ctx.stepAction.trim() || ctx.stepCriterion?.trim() || ctx.stepNote?.trim() || ctx.routeGoal?.trim(),
  );
  if (hasDetails) {
    const toggleBtn = element("button", t("route.banner.showGuide"));
    toggleBtn.type = "button";
    toggleBtn.className = "reader-study-banner-btn reader-study-banner-toggle";
    toggleBtn.setAttribute("aria-expanded", "false");
    toggleBtn.onclick = () => {
      expanded = !expanded;
      body.hidden = !expanded;
      toggleBtn.setAttribute("aria-expanded", String(expanded));
      toggleBtn.textContent = expanded ? t("route.banner.hideGuide") : t("route.banner.showGuide");
    };
    actions.append(toggleBtn);
  }

  const inkBtn = element("button", t("route.banner.newInk"));
  inkBtn.type = "button";
  inkBtn.className = "reader-study-banner-btn is-primary reader-study-banner-ink";
  inkBtn.onclick = () => {
    if (ctx.inkTarget) {
      const rect = inkBtn.getBoundingClientRect();
      startInkCreateFromTarget({
        x: rect.left,
        y: rect.bottom + 6,
        target: ctx.inkTarget,
        targetLabel: ctx.readingLabel,
        excerpt: ctx.inkExcerpt,
      });
    } else {
      eventBus.emit("open-ink-split-from-reader", { title: ctx.readingLabel });
    }
  };
  actions.append(inkBtn);

  const backBtn = element("button", t("route.banner.backToPi"));
  backBtn.type = "button";
  backBtn.className = "reader-study-banner-btn reader-study-banner-back";
  backBtn.onclick = () => {
    eventBus.emit("reopen-sandbox-dialogue", { tab: "inquiries", inquiryId: ctx.inquiryId ?? null });
  };
  actions.append(backBtn);

  const closeBtn = element("button", "×");
  closeBtn.type = "button";
  closeBtn.className = "reader-study-banner-close";
  closeBtn.title = t("route.banner.dismiss");
  closeBtn.setAttribute("aria-label", t("route.banner.dismiss"));
  closeBtn.onclick = () => banner.remove();
  actions.append(closeBtn);

  bar.append(lead, actions);
  banner.append(bar);

  if (hasDetails) {
    if (ctx.stepAction.trim()) {
      body.append(safeStudyRich(ctx.stepAction));
    }
    if (ctx.stepCriterion?.trim()) {
      const crit = element("div");
      crit.className = "reader-study-banner-meta";
      crit.append(element("strong", t("review.colonPair", { label: t("route.criteria"), value: "" })), safeStudyRich(ctx.stepCriterion, true));
      body.append(crit);
    }
    if (ctx.stepNote?.trim()) {
      const note = element("blockquote");
      note.className = "reader-study-banner-note";
      note.textContent = t("review.colonPair", { label: t("route.note.label"), value: ctx.stepNote.trim() });
      body.append(note);
    }
    if (ctx.routeGoal?.trim()) {
      const goal = element("div");
      goal.className = "reader-study-banner-meta";
      goal.append(element("span", `${t("route.banner.goalPrefix")} `), safeStudyRich(ctx.routeGoal, true));
      body.append(goal);
    }
    banner.append(body);
  }

  return banner;
}

export interface ReaderFocus {
  start: number;
  end: number;
  blockIds?: string[];
  /** Physical snapshot the coordinates belong to. The 「规范解析正文」 view only
   * matches blocks of that snapshot when it is set. */
  artifactId?: string;
  /** Zero-based PDF page of the position: where the 「规范解析正文」 view lands
   * when it shows that page from another snapshot. */
  pdfPageIndex?: number;
  /** Put the block this many px below the top of the reader instead of
   * centering it, so a switch of view does not move what is being read. */
  viewportTop?: number;
  /** Names the block on the 「回到出发处」 chip. */
  label?: string;
}

/** The 「规范解析正文」 view a physical snapshot is stitched into. */
export interface CanonicalReadingTarget { id: string; title: string }

export interface ReaderReturnTarget {
  id: string;
  title: string;
  options?: ReaderOpenOptions;
  label?: string;
}

/** Non-occluding, collapsible study-route context mounted above reader content. */
export interface ReaderStudyContext {
  stepNumber?: number;
  stepTotal?: number;
  routeGoal?: string;
  readingLabel: string;
  stepAction: string;
  stepCriterion?: string;
  stepNote?: string;
  /** Ready-to-link target (Markdown block or SourceObject) for 1-click "新建手稿". */
  inkTarget?: InkLinkTargetRef | null;
  inkExcerpt?: string;
  /** Inquiry id to focus when jumping back to 小π / 学习路线. */
  inquiryId?: string | null;
}

export interface ReaderOpenOptions {
  focus?: ReaderFocus;
  /** Zero-based PDF page index used by provenance back-links. */
  pdfPageIndex?: number;
  /** Zero-based PDF page indices when an anchor spans or matches multiple pages. */
  candidatePages?: number[];
  /** Reason note shown when a PDF jump comes from a candidate multi-page mapping. */
  backlinkNote?: string;
  /** Optional plain/Markdown excerpt used to highlight the landing line inside PDF TextLayer. */
  focusExcerpt?: string;
  /** Optional round-trip target to jump right back to the Markdown block/view. */
  returnTo?: ReaderReturnTarget;
  /** Opens the Markdown patch review of a run instead of the latest pending one. */
  patch?: { runId: string; mode: PatchReviewMode };
  conversionId?: string | null;
  inkFocus?: InkReaderFocus;
  /** Reading, not discovery or review: a Markdown snapshot that belongs to a
   * 「规范解析正文」 opens there, at the same block. Ignored with `patch`. */
  preferCanonical?: boolean;
  /** Shown above a physical snapshot the reader fell back to. */
  notice?: string;
  /** Technical cause behind `notice`, shown on hover only. */
  noticeDetail?: string;
  /** Study-route guidance context rendered as a collapsible top banner (0 px occlusion). */
  studyContext?: ReaderStudyContext;
}

interface ErrataPdfReferenceTarget {
  pdfArtifactId: string;
  pdfPageIndex: number;
  candidatePages?: number[];
  backlinkNote?: string;
  focusExcerpt?: string;
  title?: string;
}

export class ArtifactReader {
  private generation = 0;
  private disposeDocument: (() => void) | undefined;
  private urls: string[] = [];
  private inkOpen = false;
  private state: "empty" | "loading" | "ready" | "error" = "empty";
  private error: string | undefined;
  /** Last successfully opened artifact — kept across close() for 并排阅读 restore. */
  private lastOpen: { id: string; title: string; options: ReaderOpenOptions } | undefined;
  private overlayCloseHandler: (() => void) | undefined;
  private mainPane: HTMLElement | null = null;
  private pdfRefGeneration = 0;
  private pdfRefPane: HTMLElement | null = null;
  private pdfRefViewer: MountedPdfViewer | null = null;
  private pdfRefCloseListeners = new Set<() => void>();
  private canonicalResolver: ((artifactId: string) => CanonicalReadingTarget | undefined) | undefined;

  constructor(private host: HTMLElement) {}

  /** Physical snapshot id → the 「规范解析正文」 view it belongs to, if any. */
  setCanonicalResolver(resolver: ((artifactId: string) => CanonicalReadingTarget | undefined) | undefined): void {
    this.canonicalResolver = resolver;
  }

  setOverlayCloseHandler(handler: (() => void) | undefined): void {
    this.overlayCloseHandler = handler;
  }

  private scrollContainer(): HTMLElement {
    return this.host.classList.contains("has-errata-pdf-pane") && this.mainPane
      ? this.mainPane
      : this.host;
  }

  private isPdfReferenceOpen(): boolean {
    return this.pdfRefPane !== null;
  }

  private currentPdfReferencePageIndex(): number | null {
    return this.pdfRefViewer ? Math.max(0, this.pdfRefViewer.currentPage() - 1) : null;
  }

  private closeErrataPdfReference(): void {
    this.pdfRefGeneration++;
    this.pdfRefViewer?.dispose();
    this.pdfRefViewer = null;
    this.pdfRefPane?.remove();
    this.pdfRefPane = null;
    this.host.classList.remove("has-errata-pdf-pane");
    const listeners = [...this.pdfRefCloseListeners];
    this.pdfRefCloseListeners.clear();
    listeners.forEach((fn) => fn());
  }

  private async openErrataPdfReference(
    target: ErrataPdfReferenceTarget,
    parentGeneration: number,
    onClosed?: () => void,
  ): Promise<boolean> {
    if (parentGeneration !== this.generation) return false;
    if (onClosed) this.pdfRefCloseListeners.add(onClosed);

    // If the same PDF is already mounted in the reference pane, just jump to the requested page.
    if (this.pdfRefPane && this.pdfRefViewer && this.pdfRefViewer.artifactId === target.pdfArtifactId) {
      await this.pdfRefViewer.jumpToPage(target.pdfPageIndex, {
        candidatePages: target.candidatePages,
        focusExcerpt: target.focusExcerpt,
        backlinkNote: target.backlinkNote,
        pulse: true,
      });
      return true;
    }

    const refGen = ++this.pdfRefGeneration;
    this.pdfRefViewer?.dispose();
    this.pdfRefViewer = null;
    this.pdfRefPane?.remove();

    const pane = element("aside");
    pane.className = "errata-pdf-reference-pane";
    pane.setAttribute("aria-label", t("reader.view.pdfRefPaneAria"));
    const loadingLine = element("p", t("reader.view.pdfRefLoading"));
    loadingLine.className = "errata-pdf-ref-loading";
    pane.append(loadingLine);

    this.pdfRefPane = pane;
    this.host.classList.add("has-errata-pdf-pane");
    this.host.append(pane);

    try {
      const pdfInfo = await contentInfo(target.pdfArtifactId);
      if (parentGeneration !== this.generation || refGen !== this.pdfRefGeneration) return false;
      if (pdfInfo.media_type !== "application/pdf") {
        throw new Error(t("reader.view.notPdfError", { type: pdfInfo.media_type }));
      }
      loadingLine.remove();
      const mounted = await mountPdfViewer(
        pane,
        pdfInfo,
        () => parentGeneration !== this.generation || refGen !== this.pdfRefGeneration,
        {
          pdfPageIndex: target.pdfPageIndex,
          candidatePages: target.candidatePages,
          backlinkNote: target.backlinkNote,
          focusExcerpt: target.focusExcerpt,
          referenceMode: true,
          referenceTitle: target.title ?? t("reader.errata.comparePdfPage", { page: target.pdfPageIndex + 1 }),
          onCloseReference: () => this.closeErrataPdfReference(),
        },
      );
      if (!mounted || parentGeneration !== this.generation || refGen !== this.pdfRefGeneration) {
        mounted?.dispose();
        return false;
      }
      this.pdfRefViewer = mounted;
      return true;
    } catch (error) {
      if (parentGeneration === this.generation && refGen === this.pdfRefGeneration && this.pdfRefPane === pane) {
        pane.replaceChildren();
        const header = element("div");
        header.className = "errata-pdf-ref-header";
        const heading = element("strong", t("reader.pdf.refDefaultTitle"));
        heading.className = "errata-pdf-ref-title";
        const closeBtn = element("button", t("reader.pdf.refCloseBtn"));
        closeBtn.type = "button";
        closeBtn.className = "errata-pdf-ref-close";
        closeBtn.onclick = () => this.closeErrataPdfReference();
        header.append(heading, closeBtn);
        const msg = element("p", t("reader.view.pdfRefLoadFailed", { reason: error instanceof Error ? error.message : String(error) }));
        msg.className = "errata-pdf-ref-error";
        pane.append(header, msg);
      }
      return false;
    }
  }

  private revokeImages(): void {
    this.urls.forEach(url => URL.revokeObjectURL(url));
    this.urls = [];
  }

  close(): void {
    this.generation++;
    this.closeErrataPdfReference();
    this.disposeDocument?.();
    this.disposeDocument = undefined;
    this.revokeImages();
    this.host.replaceChildren();
    this.mainPane = null;
    this.inkOpen = false;
    this.state = "empty";
    this.error = undefined;
  }

  isInkOpen(): boolean { return this.inkOpen; }

  /** Loading headings and error messages are not successfully opened content. */
  hasContent(): boolean { return this.state === "ready"; }
  isLoading(): boolean { return this.state === "loading"; }
  lastError(): string | undefined { return this.error; }

  lastOpened(): { id: string; title: string; options: ReaderOpenOptions } | undefined {
    return this.lastOpen ? { ...this.lastOpen, options: { ...this.lastOpen.options } } : undefined;
  }

  /** False means the read failed or was superseded by another open/close. */
  async open(id: string, title: string, options: ReaderOpenOptions = {}): Promise<boolean> {
    if (options.preferCanonical && !options.patch && !isCanonicalMarkdownId(id)) {
      const canonical = this.canonicalResolver?.(id);
      if (canonical) {
        const focus = options.focus ?? { start: 0, end: 0 };
        return this.openCanonicalAt(canonical, { ...focus, artifactId: focus.artifactId ?? id }, {
          id,
          title,
          options: { ...options, preferCanonical: false },
        });
      }
    }
    this.close();
    this.openCount += 1;
    this.state = "loading";
    eventBus.emit("reader-opened");
    const { focus, patch, conversionId } = options;
    const generation = this.generation;
    const mainPane = element("div");
    mainPane.className = "reader-main-pane";
    this.mainPane = mainPane;
    const heading = element("h2", title);
    const status = element("p", t("reader.view.loading"));
    if (this.overlayCloseHandler && this.host.parentElement?.id !== "ink-split-reader") {
      const headerRow = element("div");
      headerRow.className = "reader-heading-row";
      const closeBtn = element("button", t("reader.view.backToMap"));
      closeBtn.type = "button";
      closeBtn.className = "reader-close-overlay-btn";
      closeBtn.onclick = () => this.overlayCloseHandler?.();
      headerRow.append(heading, closeBtn);
      mainPane.append(headerRow);
    } else {
      mainPane.append(heading);
    }
    if (options.studyContext) {
      mainPane.append(buildStudyContextBanner(options.studyContext));
    }
    mainPane.append(status);
    this.host.append(mainPane);
    try {
      if (isCanonicalMarkdownId(id)) {
        // Logical canonical id: a stitched read-only view, never content_info.
        const landing = await this.canonical(id, title, generation, focus, mainPane);
        if (generation !== this.generation) return false;
        if (landing.kind === "snapshot" && focus?.artifactId) {
          // The position is not readable in the stitched view: keep the snapshot.
          const { artifactId, pdfPageIndex: _page, viewportTop: _top, ...snapshotFocus } = focus;
          const fallback = this.snapshotFallback;
          return this.open(artifactId, fallback?.id === artifactId ? fallback.title : title, {
            ...(fallback?.id === artifactId ? fallback.options : {}),
            focus: snapshotFocus,
            preferCanonical: false,
            studyContext: options.studyContext ?? fallback?.options.studyContext,
            notice: t("reader.canonical.noPositionNotice"),
          });
        }
        status.remove();
        // The loading line sat above the document; removing it moved the landing.
        this.settleLanding?.();
        this.state = "ready";
        this.lastOpen = { id, title, options: { ...options } };
        return true;
      }
      const info = await contentInfo(id);
      if (generation !== this.generation) return false;
      if (info.ink_snapshot_id) {
        const snapshot = await openInkSnapshot(info.ink_snapshot_id);
        if (generation !== this.generation) return false;
        if (!snapshot || snapshot.artifact_id !== id) throw new Error(t("reader.view.inkMismatch"));
        this.disposeDocument = mountInkSnapshotReader(mainPane, snapshot, options.inkFocus);
        this.inkOpen = true;
      } else if (info.media_type === "application/pdf") {
        await this.pdf(info, generation, options, mainPane);
      } else if (info.media_type === "text/markdown") {
        await this.markdown(info, title, generation, mainPane, focus, patch, conversionId, options.notice, options.noticeDetail);
      } else if (info.media_type === "application/json" || info.media_type.startsWith("text/")) {
        const bytes = await readSmallFile(info);
        if (generation !== this.generation) return false;
        const text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
        const pre = element("pre", info.media_type === "application/json" ? JSON.stringify(JSON.parse(text), null, 2) : text);
        pre.className = "reader-text";
        mainPane.append(pre);
      } else if (["image/png", "image/jpeg", "image/webp", "image/gif"].includes(info.media_type)) {
        const bytes = await readSmallFile(info);
        if (generation !== this.generation) return false;
        const img = element("img");
        img.src = this.blobUrl(bytes, info.media_type);
        img.alt = title;
        mainPane.append(img);
      } else {
        throw new Error(t("reader.view.unsupportedType", { type: info.media_type }));
      }
      if (generation !== this.generation) return false;
      if (this.error) throw new Error(this.error);
      status.remove();
      this.state = "ready";
      this.lastOpen = { id, title, options: { ...options } };
      return true;
    } catch (error) {
      if (generation === this.generation) {
        this.state = "error";
        this.error = error instanceof Error ? error.message : String(error);
        status.textContent = this.error;
      }
      return false;
    }
  }

  /**
   * Read-only preview of a workspace `shelf/` file (Markdown/KaTeX, code/text,
   * or PDF) without registering it on the map. Offers one-click registration
   * when the file belongs to an unregistered curation item.
   */
  async openShelfFile(
    sandboxSessionId: string | null,
    shelfPath: string,
    options: {
      title?: string;
      onRegistered?: () => void;
      onToast?: (message: string, kind: "success" | "error") => void;
    } = {},
  ): Promise<boolean> {
    this.close();
    this.openCount += 1;
    this.state = "loading";
    eventBus.emit("reader-opened");
    const generation = this.generation;
    const mainPane = element("div");
    mainPane.className = "reader-main-pane reader-shelf-preview";
    mainPane.dataset.shelfPath = shelfPath;
    this.mainPane = mainPane;

    const fallbackTitle = options.title || shelfPath.split("/").pop() || shelfPath;
    const heading = element("h2", fallbackTitle);
    const actions = element("div");
    actions.className = "reader-shelf-actions";
    const badge = element("span", t("curation.shelf.previewBadge"));
    badge.className = "reader-shelf-badge";
    actions.append(badge);

    if (this.overlayCloseHandler && this.host.parentElement?.id !== "ink-split-reader") {
      const closeBtn = element("button", t("curation.shelf.closeReader"));
      closeBtn.type = "button";
      closeBtn.className = "reader-close-overlay-btn";
      closeBtn.onclick = () => this.overlayCloseHandler?.();
      actions.append(closeBtn);
    }

    const headerRow = element("div");
    headerRow.className = "reader-heading-row";
    headerRow.append(heading, actions);
    const status = element("p", t("curation.shelf.loading"));
    mainPane.append(headerRow, status);
    this.host.append(mainPane);

    try {
      const preview = await readShelfFile(sandboxSessionId, shelfPath);
      if (generation !== this.generation) return false;
      heading.textContent = preview.title || preview.filename || fallbackTitle;
      this.mountShelfHeaderControls(actions, preview, sandboxSessionId, options);
      mainPane.append(this.buildShelfMeta(preview));

      if (preview.kind === "markdown") {
        const stage = element("div");
        stage.className = "md-paper-stage";
        const body = element("article");
        body.className = "markdown-body";
        body.innerHTML = markdownRenderer().render(preview.text ?? "");
        this.wireShelfMarkdownLinks(body, preview.shelfPath, sandboxSessionId, options);
        stage.append(body);
        mainPane.append(stage);
      } else if (preview.kind === "pdf") {
        const bytes = decodeBase64Bytes(preview.pdfBase64 ?? "");
        if (!bytes.byteLength) throw new Error(t("curation.shelf.pdfEmpty"));
        const syntheticInfo: ContentInfo = {
          artifact_id: `shelf:${preview.shelfPath}`,
          media_type: "application/pdf",
          byte_size: bytes.byteLength,
          contexts: [],
        };
        const mounted = await mountPdfViewer(
          mainPane,
          syntheticInfo,
          () => generation !== this.generation,
          {
            bytes,
            onError: (err) => {
              this.error = err.message;
            },
          },
        );
        if (generation !== this.generation) {
          mounted?.dispose();
          return false;
        }
        if (mounted) {
          this.disposeDocument = () => mounted.dispose();
        }
      } else {
        const pre = element("pre", preview.text ?? "");
        pre.className = "reader-text reader-shelf-code";
        if (preview.language) pre.dataset.language = preview.language;
        mainPane.append(pre);
      }

      if (generation !== this.generation) return false;
      if (this.error) throw new Error(this.error);
      status.remove();
      this.state = "ready";
      return true;
    } catch (error) {
      if (generation === this.generation) {
        this.state = "error";
        this.error = error instanceof Error ? error.message : String(error);
        status.textContent = this.error;
      }
      return false;
    }
  }

  /**
   * Read-only preview of a file inside an inquiry's mounted local root (Slice G).
   * Offers one-click Freeze to `shelf/` (and optional Register as Source Material)
   * without touching the original file on disk.
   */
  async openMountedFile(
    investigationId: string | null,
    sandboxSessionId: string | null,
    mountId: string,
    relPath: string,
    options: {
      targetInquiryId?: string | null;
      title?: string;
      onFrozen?: () => void;
      onRegistered?: () => void;
      onToast?: (message: string, kind: "success" | "error") => void;
    } = {},
  ): Promise<boolean> {
    this.close();
    this.openCount += 1;
    this.state = "loading";
    eventBus.emit("reader-opened");
    const generation = this.generation;
    const mainPane = element("div");
    mainPane.className = "reader-main-pane reader-shelf-preview reader-mounted-preview";
    mainPane.dataset.mountId = mountId;
    mainPane.dataset.relPath = relPath;
    this.mainPane = mainPane;

    const fallbackTitle = options.title || relPath.split("/").pop() || relPath;
    const heading = element("h2", fallbackTitle);
    const actions = element("div");
    actions.className = "reader-shelf-actions";
    const badge = element("span", t("inquiry.mount.previewBadge"));
    badge.className = "reader-shelf-badge";
    actions.append(badge);

    if (this.overlayCloseHandler && this.host.parentElement?.id !== "ink-split-reader") {
      const closeBtn = element("button", t("curation.shelf.closeReader"));
      closeBtn.type = "button";
      closeBtn.className = "reader-close-overlay-btn";
      closeBtn.onclick = () => this.overlayCloseHandler?.();
      actions.append(closeBtn);
    }

    const headerRow = element("div");
    headerRow.className = "reader-heading-row";
    headerRow.append(heading, actions);
    const status = element("p", t("curation.shelf.loading"));
    mainPane.append(headerRow, status);
    this.host.append(mainPane);

    try {
      const preview = await readMountedFile(
        mountId,
        relPath,
        investigationId,
        options.targetInquiryId ?? null,
      );
      if (generation !== this.generation) return false;
      heading.textContent = preview.filename || fallbackTitle;
      this.mountMountedHeaderControls(actions, preview, investigationId, sandboxSessionId, options);
      mainPane.append(this.buildMountedMeta(preview));

      if (preview.kind === "markdown") {
        const stage = element("div");
        stage.className = "md-paper-stage";
        const body = element("article");
        body.className = "markdown-body";
        body.innerHTML = markdownRenderer().render(preview.text ?? "");
        stage.append(body);
        mainPane.append(stage);
      } else if (preview.kind === "pdf") {
        const bytes = decodeBase64Bytes(preview.pdfBase64 ?? "");
        if (!bytes.byteLength) throw new Error(t("curation.shelf.pdfEmpty"));
        const syntheticInfo: ContentInfo = {
          artifact_id: `mounted:${preview.mountId}/${preview.relPath}`,
          media_type: "application/pdf",
          byte_size: bytes.byteLength,
          contexts: [],
        };
        const mounted = await mountPdfViewer(
          mainPane,
          syntheticInfo,
          () => generation !== this.generation,
          {
            bytes,
            onError: (err) => {
              this.error = err.message;
            },
          },
        );
        if (generation !== this.generation) {
          mounted?.dispose();
          return false;
        }
        if (mounted) {
          this.disposeDocument = () => mounted.dispose();
        }
      } else {
        const pre = element("pre", preview.text ?? "");
        pre.className = "reader-text reader-shelf-code";
        if (preview.language) pre.dataset.language = preview.language;
        mainPane.append(pre);
      }

      if (generation !== this.generation) return false;
      if (this.error) throw new Error(this.error);
      status.remove();
      this.state = "ready";
      return true;
    } catch (error) {
      if (generation === this.generation) {
        this.state = "error";
        this.error = error instanceof Error ? error.message : String(error);
        status.textContent = this.error;
      }
      return false;
    }
  }

  private mountMountedHeaderControls(
    actions: HTMLElement,
    preview: MountedFilePreview,
    investigationId: string | null,
    sandboxSessionId: string | null,
    options: {
      onFrozen?: () => void;
      onRegistered?: () => void;
      onToast?: (message: string, kind: "success" | "error") => void;
    },
  ): void {
    const closeBtn = actions.querySelector(".reader-close-overlay-btn");
    const displayName = preview.filename;

    const addRegisterButton = (itemId: string) => {
      if (!sandboxSessionId) return;
      const regBtn = element("button", t("curation.shelf.register"));
      regBtn.type = "button";
      regBtn.className = "reader-shelf-register-btn";
      regBtn.onclick = () => {
        regBtn.disabled = true;
        regBtn.textContent = t("curation.shelf.registering");
        void registerShelfItem(sandboxSessionId, itemId)
          .then((reg) => {
            eventBus.emit("source-map-changed", { reason: "curation", preserveReader: true });
            options.onRegistered?.();
            const done = element("span", t("curation.shelf.registered"));
            done.className = "reader-shelf-badge is-registered";
            regBtn.replaceWith(done);
            const msg = reg.fallbackNote
              ? t("curation.shelf.registeredWithFallback", { name: displayName, note: reg.fallbackNote })
              : t("curation.shelf.registeredToast", { name: displayName });
            options.onToast?.(msg, "success");
          })
          .catch((err) => {
            regBtn.disabled = false;
            regBtn.textContent = t("curation.shelf.register");
            options.onToast?.(errorMessage(err), "error");
          });
      };
      actions.insertBefore(regBtn, closeBtn);
    };

    if (preview.artifactId) {
      const done = element("span", t("curation.shelf.registered"));
      done.className = "reader-shelf-badge is-registered";
      actions.insertBefore(done, closeBtn);
      return;
    }
    if (preview.frozenShelfPath && preview.frozenItemId) {
      const frozenBadge = element("span", t("inquiry.mount.frozenBadge"));
      frozenBadge.className = "reader-shelf-badge is-frozen";
      actions.insertBefore(frozenBadge, closeBtn);
      addRegisterButton(preview.frozenItemId);
      return;
    }

    const freezeBtn = element("button", t("inquiry.mount.freezeToShelf"));
    freezeBtn.type = "button";
    freezeBtn.className = "reader-shelf-register-btn reader-mounted-freeze-btn";
    freezeBtn.onclick = () => {
      freezeBtn.disabled = true;
      freezeBtn.textContent = t("inquiry.mount.freezing");
      void freezeMountedFiles(
        preview.inquiryId,
        [{ mountId: preview.mountId, relPath: preview.relPath }],
        investigationId,
      )
        .then((outcome) => {
          options.onFrozen?.();
          const frozenBadge = element("span", t("inquiry.mount.frozenBadge"));
          frozenBadge.className = "reader-shelf-badge is-frozen";
          freezeBtn.replaceWith(frozenBadge);
          const item = outcome.frozen[0];
          if (item?.itemId) addRegisterButton(item.itemId);
          options.onToast?.(
            item?.reused
              ? t("inquiry.mount.reusedToast")
              : t("inquiry.mount.frozenToast", { count: outcome.frozen.length }),
            "success",
          );
        })
        .catch((err) => {
          freezeBtn.disabled = false;
          freezeBtn.textContent = t("inquiry.mount.freezeToShelf");
          options.onToast?.(errorMessage(err), "error");
        });
    };
    actions.insertBefore(freezeBtn, closeBtn);
  }

  private buildMountedMeta(preview: MountedFilePreview): HTMLElement {
    const meta = element("div");
    meta.className = "reader-shelf-meta";
    const pathCode = element("code", preview.absPath);
    pathCode.className = "reader-shelf-path";
    meta.append(pathCode);
    const rootLine = element("span", t("inquiry.mount.rootLabel", { path: preview.rootPath }));
    rootLine.className = "reader-shelf-meta-item";
    meta.append(rootLine);
    if (preview.frozenShelfPath) {
      const shelfCode = element("code", preview.frozenShelfPath);
      shelfCode.className = "reader-shelf-path";
      meta.append(shelfCode);
    }
    if (preview.truncated) {
      const warn = element("p", t("curation.shelf.truncatedHint", { bytes: preview.byteSize }));
      warn.className = "reader-shelf-truncated";
      meta.append(warn);
    }
    return meta;
  }

  private mountShelfHeaderControls(
    actions: HTMLElement,
    preview: ShelfFilePreview,
    sandboxSessionId: string | null,
    options: { onRegistered?: () => void; onToast?: (message: string, kind: "success" | "error") => void },
  ): void {
    const closeBtn = actions.querySelector(".reader-close-overlay-btn");
    if (!preview.itemId) return;
    if (preview.artifactId) {
      const done = element("span", t("curation.shelf.registered"));
      done.className = "reader-shelf-badge is-registered";
      actions.insertBefore(done, closeBtn);
      return;
    }
    if (!sandboxSessionId) return;
    const itemId = preview.itemId;
    const displayName = preview.title || preview.filename;
    const registerBtn = element("button", t("curation.shelf.register"));
    registerBtn.type = "button";
    registerBtn.className = "reader-shelf-register-btn";
    registerBtn.onclick = () => {
      registerBtn.disabled = true;
      registerBtn.textContent = t("curation.shelf.registering");
      void registerShelfItem(sandboxSessionId, itemId)
        .then((reg) => {
          eventBus.emit("source-map-changed", { reason: "curation", preserveReader: true });
          options.onRegistered?.();
          const done = element("span", t("curation.shelf.registered"));
          done.className = "reader-shelf-badge is-registered";
          registerBtn.replaceWith(done);
          const msg = reg.fallbackNote
            ? t("curation.shelf.registeredWithFallback", { name: displayName, note: reg.fallbackNote })
            : t("curation.shelf.registeredToast", { name: displayName });
          options.onToast?.(msg, "success");
        })
        .catch((err) => {
          registerBtn.disabled = false;
          registerBtn.textContent = t("curation.shelf.register");
          options.onToast?.(errorMessage(err), "error");
        });
    };
    actions.insertBefore(registerBtn, closeBtn);
  }

  private buildShelfMeta(preview: ShelfFilePreview): HTMLElement {
    const meta = element("div");
    meta.className = "reader-shelf-meta";
    const pathCode = element("code", preview.shelfPath);
    pathCode.className = "reader-shelf-path";
    meta.append(pathCode);
    if (preview.locator) {
      const src = element("span", t("curation.shelf.sourceLabel", { locator: preview.locator }));
      src.className = "reader-shelf-meta-item";
      meta.append(src);
    }
    if (preview.reason) {
      const reason = element("p", t("curation.shelf.reasonLabel", { reason: preview.reason }));
      reason.className = "reader-shelf-meta-line";
      meta.append(reason);
    }
    if (preview.focus) {
      const focus = element("p", t("curation.shelf.focusLabel", { focus: preview.focus }));
      focus.className = "reader-shelf-meta-line";
      meta.append(focus);
    }
    if (preview.truncated) {
      const warn = element("p", t("curation.shelf.truncatedHint", { bytes: preview.byteSize }));
      warn.className = "reader-shelf-truncated";
      meta.append(warn);
    }
    return meta;
  }

  private wireShelfMarkdownLinks(
    body: HTMLElement,
    currentShelfPath: string,
    sandboxSessionId: string | null,
    options: { onRegistered?: () => void; onToast?: (message: string, kind: "success" | "error") => void },
  ): void {
    const baseDir = currentShelfPath.includes("/") ? currentShelfPath.slice(0, currentShelfPath.lastIndexOf("/") + 1) : "shelf/";
    for (const code of body.querySelectorAll<HTMLElement>("code")) {
      const candidate = code.textContent?.trim() ?? "";
      if (!candidate.startsWith("shelf/") || /\s/.test(candidate) || candidate.includes("..")) continue;
      code.classList.add("reader-shelf-path-link");
      code.setAttribute("role", "button");
      code.tabIndex = 0;
      const openTarget = () => {
        void this.openShelfFile(sandboxSessionId, candidate, options);
      };
      code.addEventListener("click", openTarget);
      code.addEventListener("keydown", (event) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          openTarget();
        }
      });
    }
    for (const anchor of body.querySelectorAll<HTMLAnchorElement>("a[href]")) {
      const href = anchor.getAttribute("href")?.trim() ?? "";
      if (!href) continue;
      if (/^https?:\/\//i.test(href)) {
        anchor.target = "_blank";
        anchor.rel = "noopener noreferrer";
        continue;
      }
      if (href.startsWith("#")) continue;
      const resolved = resolveRelativeShelfPath(baseDir, href);
      if (!resolved) continue;
      anchor.addEventListener("click", (event) => {
        event.preventDefault();
        void this.openShelfFile(sandboxSessionId, resolved, options);
      });
    }
  }

  /** Re-applies the landing position of the open 规范解析正文 after late layout. */
  private settleLanding: (() => void) | undefined;
  private openCount = 0;

  /** Snapshot to go back to when the stitched view cannot show the position. */
  private snapshotFallback: { id: string; title: string; options: ReaderOpenOptions } | undefined;

  private async openCanonicalAt(
    canonical: CanonicalReadingTarget,
    focus: ReaderFocus,
    fallback: { id: string; title: string; options: ReaderOpenOptions },
  ): Promise<boolean> {
    this.snapshotFallback = fallback;
    const attempt = this.openCount + 1;
    try {
      const opened = await this.open(canonical.id, canonical.title, {
        focus,
        studyContext: fallback.options.studyContext,
      });
      if (opened || this.openCount !== attempt || this.state !== "error") return opened;
      // The stitched view could not be read (e.g. another segment's file is
      // missing); the snapshot the reader asked for is still readable.
      return await this.open(fallback.id, fallback.title, {
        ...fallback.options,
        preferCanonical: false,
        notice: t("reader.canonical.unreadableNotice"),
        noticeDetail: this.error,
      });
    } finally {
      if (this.snapshotFallback === fallback) this.snapshotFallback = undefined;
    }
  }

  /** The element that scrolls the open document. */
  private scrollerOf(element: HTMLElement): HTMLElement {
    return scrollParentOf(element, this.scrollContainer());
  }

  private blobUrl(bytes: Uint8Array, media: string): string {
    const url = URL.createObjectURL(new Blob([bytes.slice().buffer], { type: media }));
    this.urls.push(url);
    return url;
  }

  private async pdf(
    info: ContentInfo,
    generation: number,
    pdfOptions: ReaderOpenOptions = {},
    container: HTMLElement = this.host,
  ): Promise<void> {
    const mounted = await mountPdfViewer(
      container,
      info,
      () => generation !== this.generation,
      {
        pdfPageIndex: pdfOptions.pdfPageIndex,
        candidatePages: pdfOptions.candidatePages,
        backlinkNote: pdfOptions.backlinkNote,
        focusExcerpt: pdfOptions.focusExcerpt,
        returnTo: pdfOptions.returnTo,
        onReturnTo: (target) => {
          void this.open(target.id, target.title, target.options as ReaderOpenOptions | undefined);
        },
        onError: (error) => {
          if (generation !== this.generation) return;
          this.state = "error";
          this.error = error.message;
        },
      },
    );
    if (!mounted) return;
    if (generation !== this.generation) {
      mounted.dispose();
      return;
    }
    this.disposeDocument = () => mounted.dispose();
  }

  /**
   * 「规范解析正文」 unified view: every coverage segment in page order with
   * gaps marked. Each segment's blocks retain their immutable physical snapshot
   * coordinates so `✎ N` markers, `Shift+单击` selection, and direct ink-note
   * creation work seamlessly without writing a synthetic stitched Artifact.
   */
  private async canonical(
    id: string,
    title: string,
    generation: number,
    focus?: ReaderFocus,
    container: HTMLElement = this.host,
  ): Promise<CanonicalLanding> {
    const projection = await canonicalReaderProjection(id);
    if (generation !== this.generation) return { kind: "none" };
    let landing: CanonicalLanding = focus ? planCanonicalLanding(projection, focus) : { kind: "none" };
    if (focus?.artifactId && landing.kind === "needs_page") {
      // The block's page is shown from another snapshot; find which page it is.
      let pageIndex: number | undefined;
      try {
        const backlink = await getSourceBacklink({
          artifact_id: focus.artifactId,
          conversion_id: null,
          start: focus.start,
          end: focus.end,
          block_ids: focus.blockIds ?? [],
        });
        pageIndex = backlink.marker_page_ids?.[0] ?? backlink.pdf_page_indices?.[0];
      } catch { /* No page mapping: the snapshot stays the place to read it. */ }
      if (generation !== this.generation) return { kind: "none" };
      landing = pageIndex === undefined ? { kind: "snapshot" } : planCanonicalLanding(projection, focus, pageIndex);
    }
    if (landing.kind === "snapshot") return landing;
    const controls = element("div"); controls.className = "reader-controls";
    const summary = element("span", projectionSummary(projection));
    controls.append(summary);
    const openRootPdf = element("button", t("reader.view.openRootPdf"));
    openRootPdf.type = "button";
    openRootPdf.onclick = () => void this.open(projection.source_pdf_artifact_id, t("reader.view.rootPdfTitle", { title }), {
      returnTo: { id, title, label: t("reader.view.returnCanonical") },
    });
    const article = element("article"); article.className = "markdown-body canonical-reader";
    article.dataset.canonicalId = projection.canonical_id;
    const outlineHandle = mountMarkdownOutline(article, (domKey) =>
      article.querySelector<HTMLElement>(`[data-canonical-key="${CSS.escape(domKey)}"]`),
    );
    controls.append(outlineHandle.toggleButton, openRootPdf);

    const statusHint = element("p");
    statusHint.className = "canonical-status-hint";
    statusHint.setAttribute("role", "status");
    statusHint.hidden = true;
    const setStatusHint = (msg: string | null) => {
      statusHint.textContent = msg ?? "";
      statusHint.hidden = !msg;
    };

    const layout = element("div");
    layout.className = "md-reader-layout";
    const paperStage = element("div");
    paperStage.className = "md-paper-stage";
    paperStage.append(article);
    layout.append(outlineHandle.rail, paperStage);
    container.append(controls, statusHint, layout);

    const openCanonicalPdfPage = (pageIndex: number, candidatePages?: number[], returnFocus?: ReaderFocus) => {
      void this.open(projection.source_pdf_artifact_id, t("reader.view.pdfOriginTitle", { title }), {
        pdfPageIndex: pageIndex,
        candidatePages,
        returnTo: {
          id,
          title,
          options: returnFocus ? { focus: returnFocus } : undefined,
          label: t("reader.view.returnCanonical"),
        },
      });
    };

    const md = markdownRenderer();
    const decoder = new TextDecoder("utf-8", { fatal: true });
    interface CanonicalSegBlockEntry {
      domKey: string;
      block: MarkdownBlock;
      rawText: string;
      fallbackPdfPageIndex: number | null;
      wrapper: HTMLElement;
    }
    interface CanonicalSegState {
      /** Position among the shown segments; renumbered when a parse adds one before it. */
      segmentIndex: number;
      /** The index its blocks' labels were written for. */
      labelled: number;
      key: string;
      segment: CanonicalReaderSegment;
      section: HTMLElement;
      body: HTMLElement;
      env: Record<string, unknown>;
      allBlocks: CanonicalSegBlockEntry[];
      items: CanonicalBlockItem[];
      outline: OutlineBlockDescriptor[];
    }
    const stateBySection = new Map<HTMLElement, CanonicalSegState>();
    const gapCards = new Map<HTMLElement, PageRange>();
    const segments: CanonicalSegState[] = [];
    const canonicalItems: CanonicalBlockItem[] = [];
    const canonicalItemByDomKey = new Map<string, CanonicalBlockItem>();
    const outlineBlocks: OutlineBlockDescriptor[] = [];
    const outlineBlockByDomKey = new Map<string, OutlineBlockDescriptor>();
    const errataByArtifact = new Map<string, MarkdownBlockErrata[]>();
    const errataEditor = new InlineErrataEditorController();
    let loadedUnitMarkers: Awaited<ReturnType<typeof getMarkdownUnitMarkers>> = [];
    // Block keys stay unique when a later parse inserts a segment in the middle.
    let nextSegKey = 0;
    let built = false;

    /** Resolves to whether the segment had images to place (they shift the layout). */
    const resolveSegmentImages = async (segment: CanonicalReaderSegment, body: HTMLElement): Promise<boolean> => {
      const placeholders = body.querySelectorAll<HTMLElement>("[data-image-ref]");
      if (!placeholders.length) return false;
      let info: ContentInfo | undefined;
      try { info = await contentInfo(segment.artifact_id); } catch { /* shown per image */ }
      if (generation !== this.generation) return false;
      const context = info?.contexts.find(c => c.conversion_id === segment.conversion_id) ?? info?.contexts[0];
      const bases = context?.paths.filter(p => p.artifact_id === segment.artifact_id) ?? [];
      for (const placeholder of placeholders) {
        try {
          const candidates = new Set<string>();
          for (const base of bases) {
            const path = resolveProductPath(base.path, placeholder.dataset.imageRef ?? "");
            context?.paths.filter(p => p.path === path).forEach(p => candidates.add(p.artifact_id));
          }
          const stored = context ? null : snapshotResourceArtifact(info, placeholder.dataset.imageRef ?? "");
          if (stored) candidates.add(stored);
          if (candidates.size !== 1) throw new Error(t("reader.view.imageMappingMissing"));
          const imageInfo = await contentInfo([...candidates][0]);
          if (!["image/png", "image/jpeg", "image/webp", "image/gif"].includes(imageInfo.media_type)) throw new Error(t("reader.view.unsupportedImage"));
          const data = await readSmallFile(imageInfo);
          if (generation !== this.generation) return false;
          const img = element("img"); img.alt = placeholder.textContent ?? "";
          img.src = this.blobUrl(data, imageInfo.media_type);
          placeholder.replaceWith(img);
        } catch (error) {
          placeholder.textContent = "[" + String(error) + "]";
        }
      }
      return true;
    };

    const applyErrataUpdate = (artifactId: string, saved?: MarkdownBlockErrata, removeIds: readonly string[] = []) => {
      const drop = new Set(removeIds);
      const next = (errataByArtifact.get(artifactId) ?? []).filter(
        (item) => item.status === "active" && !drop.has(item.errata_id),
      );
      if (saved && saved.status === "active") {
        next.push(saved);
        next.sort((a, b) => a.base_byte_start - b.base_byte_start);
      }
      errataByArtifact.set(artifactId, next);
    };

    let openCanonicalErrataForRange!: (seg: CanonicalSegState, firstIdx: number, lastIdx: number) => void;
    let canonicalInk: CanonicalInkController | undefined;

    const renderCanonicalSegmentBlocks = (seg: CanonicalSegState, refreshChrome: boolean): void => {
      const activeList = errataByArtifact.get(seg.segment.artifact_id) ?? [];
      const lookup = buildBlockErrataLookup(activeList);

      for (let i = 0; i < seg.allBlocks.length; i++) {
        const entry = seg.allBlocks[i];
        if (entry.block.kind === "page_marker") continue;
        const wrapper = entry.wrapper;
        wrapper.classList.remove("has-errata", "is-errata-merged-hidden");
        delete wrapper.dataset.errataId;
        wrapper.querySelectorAll(".errata-block-badge").forEach((el) => el.remove());

        if (lookup.hiddenSecondaryBlockIds.has(entry.block.id)) {
          wrapper.classList.add("is-errata-merged-hidden");
          wrapper.replaceChildren();
          const ob = outlineBlockByDomKey.get(entry.domKey);
          if (ob) ob.text = "";
          continue;
        }

        const activeErrata = lookup.primaryByBlockId.get(entry.block.id);
        const effectiveText = activeErrata ? activeErrata.corrected_text : entry.rawText;
        const ci = canonicalItemByDomKey.get(entry.domKey);
        if (ci) ci.text = effectiveText;
        const ob = outlineBlockByDomKey.get(entry.domKey);
        if (ob) ob.text = effectiveText;

        wrapper.innerHTML = md.render(effectiveText, seg.env);
        if (!wrapper.innerHTML.trim()) wrapper.append(element("pre", effectiveText));
        wrapper.querySelectorAll("a").forEach((link) => {
          link.removeAttribute("href");
          link.title = t("reader.view.linkNavDisabled");
        });

        if (activeErrata) {
          wrapper.classList.add("has-errata");
          wrapper.dataset.errataId = activeErrata.errata_id;
          const badge = element("button", t("reader.view.errataBadge"));
          badge.type = "button";
          badge.className = "errata-block-badge";
          badge.title = t("reader.view.errataBadgeTitle");
          badge.setAttribute("aria-label", t("reader.view.errataBadgeAria"));
          const blockIdx = i;
          badge.addEventListener("click", (event) => {
            event.stopPropagation();
            openErrataDiffPopover({
              anchor: badge,
              errata: activeErrata,
              onEdit: () => openCanonicalErrataForRange(seg, blockIdx, blockIdx),
              onRevert: async () => {
                const prevScroll = this.host.scrollTop;
                const res = await revertMarkdownErrata(activeErrata.errata_id);
                applyErrataUpdate(seg.segment.artifact_id, undefined, [res.errata.errata_id]);
                renderCanonicalSegmentBlocks(seg, true);
                this.host.scrollTop = prevScroll;
                setStatusHint(t("reader.view.errataRevertedHint"));
              },
            });
          });
          badge.addEventListener("keydown", (event) => event.stopPropagation());
          wrapper.append(badge);
        }
      }

      if (refreshChrome) {
        outlineHandle.update(outlineBlocks, loadedUnitMarkers);
        canonicalInk?.decorate();
        void resolveSegmentImages(seg.segment, seg.body);
      }
    };

    const pieceKey = (piece: CanonicalReaderPiece): string => piece.kind === "gap"
      ? `gap|${piece.pages.from}-${piece.pages.to}`
      : [piece.conversion_id, piece.artifact_id, piece.pages?.from, piece.pages?.to, piece.byte_start].join("|");
    let shownPieces = projection.pieces.map(pieceKey);

    const mountGap = (pages: PageRange): HTMLElement => {
      const gap = element("div");
      gap.className = "canonical-gap";
      gap.dataset.pages = `${pages.from}-${pages.to}`;
      gapCards.set(gap, pages);
      return gap;
    };

    const mountSegment = (piece: CanonicalReaderSegment): CanonicalSegState => {
      const segKey = nextSegKey++;
      const segItems: CanonicalBlockItem[] = [];
      const segOutline: OutlineBlockDescriptor[] = [];
      if (!errataByArtifact.has(piece.artifact_id)) {
        errataByArtifact.set(piece.artifact_id, (piece.errata ?? []).filter((e) => e.status === "active"));
      }
      const segLbl = segmentLabel(piece);
      const section = element("section"); section.className = "canonical-segment";
      section.dataset.artifactId = piece.artifact_id;
      const header = element("div"); header.className = "canonical-segment-header";
      const headerActions = element("div"); headerActions.className = "canonical-segment-actions";
      if (piece.pages) {
        const jumpPdf = element("button", t("reader.view.viewPdfPages", { pages: pagesLabel(piece.pages) }));
        jumpPdf.type = "button";
        jumpPdf.title = t("reader.view.viewPdfSegmentTitle");
        const spanPages = piece.pages.to - piece.pages.from <= 7
          ? Array.from({ length: piece.pages.to - piece.pages.from + 1 }, (_, k) => piece.pages!.from - 1 + k)
          : undefined;
        jumpPdf.onclick = () => openCanonicalPdfPage(piece.pages!.from - 1, spanPages);
        headerActions.append(jumpPdf);
      }
      const open = element("button", t("reader.view.openSnapshotBtn"));
      open.type = "button";
      open.title = t("reader.view.openSnapshotTitle");
      open.onclick = () => void this.open(piece.artifact_id, title + " · " + segLbl);
      headerActions.append(open);
      header.append(element("span", segLbl), headerActions);
      const body = element("div");
      let activePageIndex: number | null = piece.pages ? piece.pages.from - 1 : null;
      const segEnv: Record<string, unknown> = {};
      const segAllBlocks: CanonicalSegBlockEntry[] = [];

      if (piece.blocks && piece.blocks.length > 0 && piece.content_hash) {
        md.parse(piece.markdown, segEnv);
        const segBytes = new TextEncoder().encode(piece.markdown);
        piece.blocks.forEach((b) => {
          const relStart = Math.max(0, b.range.start - piece.byte_start);
          const relEnd = Math.min(segBytes.length, Math.max(relStart, b.range.end - piece.byte_start));
          const text = decoder.decode(segBytes.subarray(relStart, relEnd));
          const domKey = `${segKey}:${b.id}`;
          if (b.kind === "page_marker") {
            const pageMatch = /^\s*\{(\d+)\}-{16,}\s*$/.exec(text)?.[1];
            if (pageMatch !== undefined) activePageIndex = Number(pageMatch);
            const marker = element("div");
            marker.className = "source-block source-page-marker";
            marker.dataset.canonicalKey = domKey;
            marker.dataset.sourceBlock = b.id;
            const pageNum = pageMatch !== undefined ? Number(pageMatch) : activePageIndex;
            if (pageNum !== null) marker.dataset.pdfPageIndex = String(pageNum);
            marker.append(element("span", pageNum !== null ? t("reader.pdfPage", { page: pageNum + 1 }) : t("reader.view.pdfPageBoundary")));
            if (pageNum !== null) {
              const jump = element("button", t("reader.view.viewOriginalPage"));
              jump.type = "button";
              jump.className = "page-marker-jump";
              const targetIdx = pageNum;
              jump.onclick = (event) => { event.stopPropagation(); openCanonicalPdfPage(targetIdx); };
              marker.append(jump);
            }
            body.append(marker);
            segAllBlocks.push({ domKey, block: b, rawText: text, fallbackPdfPageIndex: activePageIndex, wrapper: marker });
            return;
          }

          const wrapper = element("div");
          wrapper.className = "source-block";
          wrapper.dataset.canonicalKey = domKey;
          wrapper.dataset.sourceBlock = b.id;
          wrapper.dataset.segmentArtifactId = piece.artifact_id;
          wrapper.dataset.segmentLabel = segLbl;
          if (activePageIndex !== null) wrapper.dataset.pdfPageIndex = String(activePageIndex);
          const isFocused = Boolean(!built && focus && landing.kind === "block" && focusMatchesBlock(focus, piece.artifact_id, b));
          if (isFocused) wrapper.classList.add("source-block-focus");
          wrapper.tabIndex = 0;
          body.append(wrapper);

          const item: CanonicalBlockItem = {
            domKey,
            segmentIndex: 0,
            segmentLabel: segLbl,
            artifactId: piece.artifact_id,
            conversionId: piece.conversion_id,
            contentHash: piece.content_hash!,
            block: b,
            text,
            fallbackPdfPageIndex: activePageIndex,
          };
          segItems.push(item);
          canonicalItemByDomKey.set(domKey, item);
          const ob: OutlineBlockDescriptor = {
            id: b.id,
            domKey,
            artifactId: piece.artifact_id,
            range: b.range,
            text,
            kind: b.kind,
          };
          segOutline.push(ob);
          outlineBlockByDomKey.set(domKey, ob);
          segAllBlocks.push({ domKey, block: b, rawText: text, fallbackPdfPageIndex: activePageIndex, wrapper });
        });
      } else {
        let fallbackOrdinal = 0;
        for (const chunk of splitByPageMarkers(piece.markdown)) {
          if (chunk.kind === "page") {
            activePageIndex = chunk.pageId;
            const marker = element("div"); marker.className = "source-block source-page-marker";
            marker.dataset.pdfPageIndex = String(chunk.pageId);
            marker.append(element("span", t("reader.pdfPage", { page: chunk.pageId + 1 })));
            const jump = element("button", t("reader.view.viewOriginalPage"));
            jump.type = "button";
            jump.className = "page-marker-jump";
            const targetIdx = chunk.pageId;
            jump.onclick = (event) => { event.stopPropagation(); openCanonicalPdfPage(targetIdx); };
            marker.append(jump);
            body.append(marker);
            continue;
          }
          const domKey = `${segKey}:chunk-${fallbackOrdinal++}`;
          const block = element("div"); block.className = "source-block";
          block.dataset.canonicalKey = domKey;
          if (activePageIndex !== null) block.dataset.pdfPageIndex = String(activePageIndex);
          block.dataset.segmentArtifactId = piece.artifact_id;
          block.dataset.segmentLabel = segLbl;
          block.innerHTML = md.render(chunk.text, {});
          if (!block.innerHTML.trim()) block.append(element("pre", chunk.text));
          body.append(block);
          segOutline.push({
            id: domKey,
            domKey,
            artifactId: piece.artifact_id,
            range: { start: 0, end: 0 },
            text: chunk.text,
          });
        }
      }
      if (piece.pages) section.dataset.pages = `${piece.pages.from}-${piece.pages.to}`;
      section.append(header, body);
      const segState: CanonicalSegState = {
        segmentIndex: 0,
        labelled: -1,
        key: pieceKey(piece),
        segment: piece,
        section,
        body,
        env: segEnv,
        allBlocks: segAllBlocks,
        items: segItems,
        outline: segOutline,
      };
      stateBySection.set(section, segState);
      if (segAllBlocks.length > 0) {
        renderCanonicalSegmentBlocks(segState, false);
      }
      return segState;
    };

    /** Rebuilds the document-order lists from the sections now in the article. */
    const reindex = (): void => {
      segments.length = 0;
      canonicalItems.length = 0;
      outlineBlocks.length = 0;
      for (const section of article.querySelectorAll<HTMLElement>(":scope > .canonical-segment")) {
        const state = stateBySection.get(section);
        if (!state) continue;
        const index = segments.length;
        state.segmentIndex = index;
        segments.push(state);
        for (const item of state.items) { item.segmentIndex = index; canonicalItems.push(item); }
        for (const block of state.outline) outlineBlocks.push(block);
        if (state.labelled === index) continue;
        state.labelled = index;
        state.allBlocks.forEach((entry, blockOrdinal) => {
          if (entry.block.kind === "page_marker") return;
          entry.wrapper.setAttribute("aria-label", t("reader.view.canonicalBlockAria", { seg: index + 1, block: blockOrdinal + 1 }));
          entry.wrapper.title = t("reader.view.canonicalBlockTitle", { seg: index + 1, block: blockOrdinal + 1 });
        });
      }
    };

    for (const piece of projection.pieces) {
      article.append(piece.kind === "gap" ? mountGap(piece.pages) : mountSegment(piece).section);
    }
    reindex();
    built = true;

    const openCanonicalPdfForItems = (firstItem: CanonicalBlockItem, rangeItems: CanonicalBlockItem[]) => {
      void (async () => {
        const start = rangeItems[0].block.range.start;
        const end = rangeItems[rangeItems.length - 1].block.range.end;
        const blockIds = rangeItems.map((i) => i.block.id);
        const returnFocus: ReaderFocus = { start, end, blockIds, artifactId: firstItem.artifactId };
        try {
          const backlink = await getSourceBacklink({
            artifact_id: firstItem.artifactId,
            conversion_id: firstItem.conversionId,
            start,
            end,
            block_ids: blockIds,
          });
          if (generation !== this.generation) return;
          if (backlink.pdf_artifact_id && backlink.pdf_page_indices?.length) {
            await this.open(backlink.pdf_artifact_id, t("reader.view.pdfOriginTitle", { title }), {
              pdfPageIndex: backlink.pdf_page_indices[0],
              candidatePages: backlink.pdf_page_indices,
              backlinkNote: backlink.kind === "candidate_pdf_pages" ? backlink.reason : undefined,
              focusExcerpt: firstItem.text.slice(0, 240),
              returnTo: {
                id,
                title,
                options: { focus: returnFocus },
                label: t("reader.view.returnCanonical"),
              },
            });
            return;
          }
        } catch {
          /* Fall back to page marker index if available. */
        }
        if (firstItem.fallbackPdfPageIndex !== null) {
          openCanonicalPdfPage(firstItem.fallbackPdfPageIndex, undefined, returnFocus);
        } else {
          setStatusHint(t("reader.view.noPdfMapping"));
        }
      })();
    };

    openCanonicalErrataForRange = (seg: CanonicalSegState, firstIdx: number, lastIdx: number) => {
      const contentHash = seg.segment.content_hash;
      if (!contentHash) return;
      const activeList = errataByArtifact.get(seg.segment.artifact_id) ?? [];
      const cover = computeErrataCoverRange(
        seg.allBlocks.map((entry) => ({ block: entry.block, rawText: entry.rawText })),
        firstIdx,
        lastIdx,
        activeList,
      );
      if (!cover.ok) {
        setStatusHint(cover.reason);
        return;
      }
      setStatusHint(null);
      let anchorEl = seg.allBlocks[cover.startIdx].wrapper;
      for (let i = cover.endIdx; i >= cover.startIdx; i--) {
        if (!seg.allBlocks[i].wrapper.classList.contains("is-errata-merged-hidden")) {
          anchorEl = seg.allBlocks[i].wrapper;
          break;
        }
      }
      const rangeItems = seg.allBlocks
        .slice(cover.startIdx, cover.endIdx + 1)
        .map((e) => canonicalItemByDomKey.get(e.domKey))
        .filter((x): x is CanonicalBlockItem => Boolean(x));
      const fallbackPage = seg.allBlocks[cover.startIdx].fallbackPdfPageIndex;
      const toggleSidePdf = () => {
        if (this.isPdfReferenceOpen()) {
          this.closeErrataPdfReference();
          errataEditor.setPdfReferenceOpen(false);
          return;
        }
        void (async () => {
          let pdfArtifactId: string | null = projection.source_pdf_artifact_id || null;
          let targetPage: number | null = fallbackPage;
          let candidatePages: number[] | undefined;
          let backlinkNote: string | undefined;
          if (rangeItems.length > 0) {
            const firstItem = rangeItems[0];
            const start = rangeItems[0].block.range.start;
            const end = rangeItems[rangeItems.length - 1].block.range.end;
            const blockIds = rangeItems.map((i) => i.block.id);
            try {
              const backlink = await getSourceBacklink({
                artifact_id: firstItem.artifactId,
                conversion_id: firstItem.conversionId,
                start,
                end,
                block_ids: blockIds,
              });
              if (generation !== this.generation) return;
              if (backlink.pdf_artifact_id && backlink.pdf_page_indices?.length) {
                pdfArtifactId = backlink.pdf_artifact_id;
                targetPage = backlink.pdf_page_indices[0];
                candidatePages = backlink.pdf_page_indices;
                backlinkNote = backlink.kind === "candidate_pdf_pages" ? backlink.reason : undefined;
              }
            } catch {
              /* Fall back to canonical source PDF + marker page index. */
            }
          }
          if (!pdfArtifactId || targetPage === null) {
            setStatusHint(t("reader.view.noPdfMapping"));
            return;
          }
          errataEditor.setPdfReferenceOpen(true);
          await this.openErrataPdfReference(
            {
              pdfArtifactId,
              pdfPageIndex: targetPage,
              candidatePages,
              backlinkNote,
              focusExcerpt: cover.initialText.slice(0, 240),
              title: t("reader.errata.comparePdfPage", { page: targetPage + 1 }),
            },
            generation,
            () => errataEditor.setPdfReferenceOpen(false),
          );
        })();
      };
      errataEditor.open({
        anchorElement: anchorEl,
        artifactId: seg.segment.artifact_id,
        baseContentHash: contentHash,
        target: cover,
        verifiedPdfPage: fallbackPage,
        getVerifiedPdfPage: () => this.currentPdfReferencePageIndex(),
        isPdfReferenceOpen: () => this.isPdfReferenceOpen(),
        onOpenPdf: (rangeItems.length > 0 || (projection.source_pdf_artifact_id && fallbackPage !== null))
          ? toggleSidePdf
          : undefined,
        onClosePdf: () => this.closeErrataPdfReference(),
        onClose: () => this.closeErrataPdfReference(),
        onSaved: (res) => {
          const scroller = this.scrollContainer();
          const prevScroll = scroller.scrollTop;
          applyErrataUpdate(seg.segment.artifact_id, res.errata, res.superseded_ids);
          renderCanonicalSegmentBlocks(seg, true);
          scroller.scrollTop = prevScroll;
          const unitHint = res.affected_unit_ids.length > 0
            ? t("reader.view.errataAffectedUnits", { count: res.affected_unit_ids.length })
            : "";
          setStatusHint(t("reader.view.errataSavedHint", { units: unitHint }));
        },
        onReverted: (res) => {
          const scroller = this.scrollContainer();
          const prevScroll = scroller.scrollTop;
          applyErrataUpdate(seg.segment.artifact_id, undefined, [res.errata.errata_id]);
          renderCanonicalSegmentBlocks(seg, true);
          scroller.scrollTop = prevScroll;
          setStatusHint(t("reader.view.errataRevertedHint"));
        },
      });
    };

    let fallbackMenuListener: ((event: MouseEvent) => void) | undefined;
    let offFallbackCopy: (() => void) | undefined;
    const mountInk = (): void => {
      canonicalInk = new CanonicalInkController(canonicalItems, article, {
        onStatusHint: setStatusHint,
        coveredBlockIdsFor: (artifactId, blockId) => {
          const active = errataByArtifact.get(artifactId) ?? [];
          const match = active.find((e) => e.status === "active" && e.first_block_id === blockId);
          return match?.covered_block_ids.length ? match.covered_block_ids : [blockId];
        },
        hasPageMarkerBetween: (firstItem, lastItem) => {
          const seg = segments[firstItem.segmentIndex];
          if (!seg) return false;
          const a = seg.allBlocks.findIndex((e) => e.block.id === firstItem.block.id);
          const b = seg.allBlocks.findIndex((e) => e.block.id === lastItem.block.id);
          if (a < 0 || b < a) return false;
          return seg.allBlocks.slice(a, b + 1).some((e) => e.block.kind === "page_marker");
        },
        onEditErrata: (rangeItems) => {
          const seg = segments[rangeItems[0].segmentIndex];
          if (!seg) return;
          const firstIdx = seg.allBlocks.findIndex((e) => e.block.id === rangeItems[0].block.id);
          const lastIdx = seg.allBlocks.findIndex((e) => e.block.id === rangeItems[rangeItems.length - 1].block.id);
          if (firstIdx >= 0 && lastIdx >= firstIdx) {
            openCanonicalErrataForRange(seg, firstIdx, lastIdx);
          }
        },
        onOpenSnapshot: (artifactId, segLbl, rangeItems) => {
          const start = rangeItems[0].block.range.start;
          const end = rangeItems[rangeItems.length - 1].block.range.end;
          const blockIds = rangeItems.map((i) => i.block.id);
          void this.open(artifactId, `${title} · ${segLbl}`, {
            focus: { start, end, blockIds },
          });
        },
        onOpenPdfRange: openCanonicalPdfForItems,
        onCreateUnit: (contentItems, x, y, overlappingInkCount, excerptText) => {
          if (!contentItems.length) return;
          const first = contentItems[0];
          const last = contentItems[contentItems.length - 1];
          openCreateSourceUnitPopover({
            x,
            y,
            artifactId: first.artifactId,
            conversionId: first.conversionId,
            firstBlockId: first.block.id,
            lastBlockId: last.block.id,
            blockCount: contentItems.length,
            byteStart: first.block.range.start,
            byteEnd: last.block.range.end,
            excerptText,
            unitMarkers: loadedUnitMarkers,
            overlappingInkCount,
            onCreated: async (receipt) => {
              const segArtifacts = [...new Set(segments.map((s) => s.segment.artifact_id))];
              loadedUnitMarkers = await getMarkdownUnitMarkers(segArtifacts);
              if (generation === this.generation) {
                outlineHandle.update(outlineBlocks, loadedUnitMarkers);
                canonicalInk?.setUnitMarkers(loadedUnitMarkers);
              }
              eventBus.emit("source-map-changed", { reason: "manual-source-unit", preserveReader: true });
              if (receipt.linked_ink_count > 0) eventBus.emit("ink-links-changed");
              setStatusHint(
                receipt.existing
                  ? t("reader.createUnit.existingToast", { title: receipt.display_title })
                  : receipt.linked_ink_count > 0
                    ? t("reader.createUnit.createdWithInkToast", { title: receipt.display_title, count: receipt.linked_ink_count })
                    : t("reader.createUnit.createdToast", { title: receipt.display_title }),
              );
            },
            onClose: () => {
              article.querySelectorAll<HTMLElement>(".is-ink-menu-target").forEach(el => el.classList.remove("is-ink-menu-target"));
            },
          });
        },
      });
    };
    if (canonicalItems.length > 0) {
      mountInk();
    } else {
      offFallbackCopy = bindReaderCopyShortcuts({
        article,
        getSelectedBlocksCopy: () => null,
        onCopied: () => setStatusHint(t("reader.copy.copiedSingle")),
        onCopyFailed: () => setStatusHint(t("reader.copy.failed")),
      });
      fallbackMenuListener = (event: MouseEvent): void => {
        const block = (event.target as Element).closest<HTMLElement>(".source-block:not(.source-page-marker)");
        if (!block || !article.contains(block)) return;
        const pageAttr = block.dataset.pdfPageIndex;
        const segArt = block.dataset.segmentArtifactId;
        const segLbl = block.dataset.segmentLabel ?? "";
        event.preventDefault();
        block.classList.add("is-ink-menu-target");
        const clearHighlight = () => block.classList.remove("is-ink-menu-target");
        const items: Array<{ label: string; onSelect: () => void }> = [
          {
            label: t("reader.copy.menuSingle"),
            onSelect: () => {
              clearHighlight();
              const frag = document.createDocumentFragment();
              frag.append(block.cloneNode(true));
              const text = fragmentToTexMarkdown(frag);
              void copyTextToClipboard(text).then((ok) => {
                setStatusHint(ok ? t("reader.copy.copiedSingle") : t("reader.copy.failed"));
              });
            },
          },
        ];
        if (pageAttr !== undefined) {
          const idx = Number(pageAttr);
          items.push({
            label: t("reader.ink.menuLocatePdfPage", { page: idx + 1 }),
            onSelect: () => { clearHighlight(); openCanonicalPdfPage(idx); },
          });
        }
        if (segArt) {
          items.push({
            label: t("reader.ink.menuOpenSnapshot"),
            onSelect: () => { clearHighlight(); void this.open(segArt, `${title} · ${segLbl}`); },
          });
        }
        showContextMenu(event.clientX, event.clientY, items, clearHighlight);
      };
      article.addEventListener("contextmenu", fallbackMenuListener);
    }

    // 「解析这几页」: the gap cards, the parse they wait for, and its pages
    // arriving in place.
    const pdfId = projection.source_pdf_artifact_id;
    let leases: ParseLease[] = [];
    let pollTimer: ReturnType<typeof setTimeout> | undefined;
    let liveParses = new Set<string>();
    const renderGaps = (): void => {
      const job = gapParseJob(id);
      for (const [card, pages] of gapCards) {
        const hasBefore = Boolean(card.previousElementSibling?.classList.contains("canonical-segment"));
        const hasAfter = Boolean(card.nextElementSibling?.classList.contains("canonical-segment"));
        const state = gapCardState(pages, pdfId, job, leases);
        // Untouched while nothing changed: an open 「技术详情」 or a focused button stays.
        const stamp = JSON.stringify([state, hasBefore, hasAfter]);
        if (card.dataset.stamp === stamp) continue;
        // A card that grows or shrinks (status line, failure) must not push the
        // text being read: below it when the pages asked for end the gap
        // (the reader came up from there), otherwise above it.
        if ("pages" in state) card.dataset.keeps = hasAfter && state.pages.to === pages.to ? "below" : "above";
        const scroller = this.scrollerOf(card);
        const below = card.nextElementSibling as HTMLElement | null;
        const anchor = card.dataset.keeps === "below" && below && isInViewport(below, scroller) ? below : firstVisibleBlock();
        const anchorTop = anchor ? viewportTopOf(anchor, scroller) : 0;
        renderGapCard(card, {
          gap: pages,
          hasBefore,
          hasAfter,
          state,
          onParse: (range) => {
            startGapParse(id, pdfId, range);
            renderGaps();
            void pollLeases();
          },
          onDismiss: () => { dismissGapParse(id); renderGaps(); },
          onOpenPdf: (pageIndex) => openCanonicalPdfPage(pageIndex, undefined, {
            start: 0,
            end: 0,
            pdfPageIndex: pageIndex,
            viewportTop: viewportTopOf(card, this.scrollerOf(card)),
          }),
        });
        card.dataset.stamp = stamp;
        if (anchor) scroller.scrollTop += viewportTopOf(anchor, scroller) - anchorTop;
      }
    };
    const pollLeases = async (): Promise<void> => {
      clearTimeout(pollTimer);
      pollTimer = undefined;
      let live: ParseLease[] = [];
      try { live = await canonicalParseLeases(); } catch { /* No signal: the cards stay actionable. */ }
      if (generation !== this.generation) return;
      leases = live;
      const parses = new Set(live.filter(lease => lease.pdfId === pdfId).map(lease => `${lease.pages.from}-${lease.pages.to}`));
      const job = gapParseJob(id);
      // A parse of this book ended, whoever started it (an agent's read too): show its pages.
      if ([...liveParses].some(pages => !parses.has(pages))) void refresh({ syncMap: true });
      liveParses = parses;
      renderGaps();
      // Slower while nothing runs: an agent's read may start a parse of this book at any time.
      if (gapCards.size) pollTimer = setTimeout(() => void pollLeases(), parses.size || (job && !job.failure) ? 3000 : 10_000);
    };
    const elapsedTimer = setInterval(() => { for (const card of gapCards.keys()) tickGapCards(card); }, 1000);

    const disableLinks = (root: HTMLElement): void => {
      root.querySelectorAll("a").forEach(link => { link.removeAttribute("href"); link.title = t("reader.view.linkNavDisabled"); });
    };

    /** First block on screen: what the reader is looking at. */
    const firstVisibleBlock = (): HTMLElement | null => {
      const scroller = this.scrollerOf(article);
      for (const state of segments) {
        if (!isInViewport(state.section, scroller)) continue;
        for (const child of state.body.children) {
          if (isInViewport(child as HTMLElement, scroller)) return child as HTMLElement;
        }
      }
      return null;
    };

    /**
     * Brings the view up to `next` without redrawing what is already shown:
     * segments keep their DOM (formulas, images, selection, an open errata
     * editor), only the gaps and the newly parsed segments are placed.
     */
    const applyProjection = async (next: CanonicalReaderProjection): Promise<void> => {
      const nextKeys = next.pieces.map(pieceKey);
      if (nextKeys.length === shownPieces.length && nextKeys.every((key, index) => key === shownPieces[index])) {
        renderGaps();
        return;
      }
      const scroller = this.scrollerOf(article);
      // What stays where it is on screen. A gap on screen that is being filled
      // grows from the end that was asked for: the text below it stays when its
      // last pages arrive, otherwise the new text starts where the card was.
      let anchor: HTMLElement | null = firstVisibleBlock();
      let anchorAfter: Element | null | undefined;
      const filled = [...gapCards].find(([card, pages]) =>
        !nextKeys.includes(pieceKey({ kind: "gap", pages })) && isInViewport(card, scroller))?.[0];
      if (filled) {
        const below = filled.nextElementSibling as HTMLElement | null;
        if (filled.dataset.keeps === "below" && below && isInViewport(below, scroller)) {
          anchor = below;
        } else {
          anchor = filled;
          anchorAfter = filled.previousElementSibling;
        }
      }
      const anchorTop = anchor ? viewportTopOf(anchor, scroller) : 0;
      // Every shown segment must still be shown, unchanged and in the same order.
      let cursor = 0;
      const kept = segments.every((state) => {
        const at = nextKeys.indexOf(state.key, cursor);
        cursor = at + 1;
        return at >= 0;
      });
      if (!kept) {
        const reading = firstVisibleBlock();
        const key = reading?.dataset.canonicalKey;
        const item = key ? canonicalItemByDomKey.get(key) : undefined;
        void this.open(id, title, item ? {
          focus: {
            start: item.block.range.start,
            end: item.block.range.end,
            blockIds: [item.block.id],
            artifactId: item.artifactId,
            viewportTop: viewportTopOf(reading!, scroller),
          },
        } : {});
        return;
      }
      const shown = new Map(segments.map(state => [state.key, state]));
      const sections = segments.map(state => state.section);
      const firstPiece = (): Element | null => article.querySelector(":scope > .canonical-segment, :scope > .canonical-gap");
      for (const card of gapCards.keys()) card.remove();
      gapCards.clear();
      const added: CanonicalSegState[] = [];
      let upcoming = 0;
      for (const piece of next.pieces) {
        const before = sections[upcoming] ?? null;
        if (piece.kind === "gap") {
          article.insertBefore(mountGap(piece.pages), before);
        } else if (shown.has(pieceKey(piece))) {
          upcoming += 1;
        } else {
          const state = mountSegment(piece);
          disableLinks(state.section);
          added.push(state);
          article.insertBefore(state.section, before);
        }
      }
      shownPieces = nextKeys;
      summary.textContent = projectionSummary(next);
      if (canonicalInk) {
        canonicalInk.reindex(reindex);
      } else {
        reindex();
        if (canonicalItems.length > 0) {
          if (fallbackMenuListener) article.removeEventListener("contextmenu", fallbackMenuListener);
          fallbackMenuListener = undefined;
          offFallbackCopy?.();
          offFallbackCopy = undefined;
          mountInk();
        }
      }
      outlineHandle.update(outlineBlocks, loadedUnitMarkers);
      if (anchorAfter !== undefined) anchor = (anchorAfter ? anchorAfter.nextElementSibling : firstPiece()) as HTMLElement | null;
      renderGaps();
      if (anchor) {
        const held = anchor;
        // WebKit does not anchor scrolling: what was being read stays where it was.
        pin?.dispose();
        pin = pinToViewportTop(() => held, anchorTop, (target) => this.scrollerOf(target), this.host);
        pin.apply();
        pin.watch(article);
        this.settleLanding = pin.apply;
      }
      if (!added.length) return;
      const markers = await getMarkdownUnitMarkers([...new Set(added.map(state => state.segment.artifact_id))]);
      if (generation !== this.generation) return;
      loadedUnitMarkers = [...loadedUnitMarkers, ...markers];
      outlineHandle.update(outlineBlocks, loadedUnitMarkers);
      canonicalInk?.setUnitMarkers(loadedUnitMarkers);
      pin?.apply();
      for (const state of added) {
        const placed = await resolveSegmentImages(state.segment, state.body);
        if (generation !== this.generation) return;
        if (placed) pin?.apply();
      }
    };
    let refreshing: Promise<void> = Promise.resolve();
    // `syncMap`: pages that arrived from a parse this reader did not start (it
    // tells the map itself when it did) also change the map's summary of the book.
    const refresh = (options: { syncMap?: boolean } = {}): Promise<void> => {
      refreshing = refreshing.then(async () => {
        if (generation !== this.generation) return;
        try {
          const next = await canonicalReaderProjection(id);
          if (generation !== this.generation) return;
          const before = new Set(shownPieces);
          const arrived = options.syncMap
            && next.pieces.some(piece => piece.kind === "segment" && !before.has(pieceKey(piece)));
          if (arrived) eventBus.emit("source-map-changed", { reason: "canonical-pages-parsed", preserveReader: true });
          await applyProjection(next);
        } catch { /* The view keeps what it shows; the next parse event tries again. */ }
      });
      return refreshing;
    };
    const offGapParse = onGapParseChange((event) => {
      if (event.canonicalId !== id || generation !== this.generation) return;
      if (event.filled) void refresh();
      else renderGaps();
      void pollLeases();
    });

    // Where the reader arrived: the block itself, or the start of its PDF page
    // when that page is shown from another snapshot.
    const landingTarget = (): HTMLElement | null => {
      if (landing.kind === "block") return article.querySelector<HTMLElement>(".source-block-focus");
      if (landing.kind === "segment") {
        return article.querySelector<HTMLElement>(`.canonical-segment[data-artifact-id="${CSS.escape(landing.artifactId)}"]`);
      }
      if (landing.kind !== "page") return null;
      const marker = article.querySelector<HTMLElement>(`.source-page-marker[data-pdf-page-index="${landing.pageIndex}"]`);
      if (marker) return marker;
      // Not parsed (yet): the gap card the reader left for the PDF page.
      return [...article.querySelectorAll<HTMLElement>(".canonical-segment[data-pages], .canonical-gap[data-pages]")].find((section) => {
        const [from, to] = (section.dataset.pages ?? "").split("-").map(Number);
        return from <= landing.pageIndex + 1 && landing.pageIndex + 1 <= to;
      }) ?? null;
    };
    let pin: ReturnType<typeof pinToViewportTop> | undefined;
    let disposeReturnPoint: (() => void) | undefined;

    this.disposeDocument = () => {
      errataEditor.close();
      closeErrataDiffPopover();
      closeCreateSourceUnitPopover();
      canonicalInk?.dispose();
      outlineHandle.dispose();
      pin?.dispose();
      this.settleLanding = undefined;
      disposeReturnPoint?.();
      if (fallbackMenuListener) article.removeEventListener("contextmenu", fallbackMenuListener);
      offFallbackCopy?.();
      offGapParse();
      clearTimeout(pollTimer);
      clearInterval(elapsedTimer);
    };

    if (!projection.pieces.length) article.append(element("p", t("reader.view.noReadableSnapshot")));
    renderGaps();
    const arrivedAt = landingTarget();
    if (focus && arrivedAt) {
      if (landing.kind === "page" && focus.artifactId) {
        const snapshotId = focus.artifactId;
        const { pdfPageIndex: _page, viewportTop: _top, artifactId: _artifact, ...snapshotFocus } = focus;
        // Said where the reader lands, not at the top of a long document.
        const note = element("div");
        note.className = "canonical-landing-note";
        note.setAttribute("role", "status");
        note.append(element("span", t("reader.canonical.pageFromOtherSnapshot", { page: landing.pageIndex + 1 })));
        const openSnapshot = element("button", t("reader.canonical.viewInSnapshot"));
        openSnapshot.type = "button";
        openSnapshot.onclick = () => void this.open(snapshotId, t("reader.snapshotTitle", { title }), { focus: snapshotFocus });
        note.append(openSnapshot);
        if (arrivedAt.classList.contains("canonical-segment")) arrivedAt.prepend(note);
        else arrivedAt.after(note);
      }
      // A page start reads from the top; a block keeps the height it had, or is centred.
      // Back from the PDF to a place without a block (a gap card): where it was on screen.
      const backToPlace = landing.kind === "page" && !focus.artifactId && focus.viewportTop !== undefined;
      const top = landing.kind === "block" ? focus.viewportTop ?? centredTop : backToPlace ? focus.viewportTop! : 12;
      // Coming from a snapshot with more above its first block than this view has:
      // the block keeps its height by leaving that much room above the document.
      let lead = 0;
      const makeRoom = landing.kind === "block" && focus.viewportTop !== undefined
        ? (px: number) => { lead += px; layout.style.marginTop = `${lead}px`; }
        : undefined;
      pin = pinToViewportTop(landingTarget, top, (target) => this.scrollerOf(target), this.host, makeRoom);
      pin.apply();
      pin.watch(article);
      this.settleLanding = pin.apply;
      if (landing.kind !== "segment") {
        disposeReturnPoint = mountReturnPoint({
          container,
          listenOn: this.host,
          label: focus.label ?? (landing.kind === "page" ? t("reader.pdfPage", { page: landing.pageIndex + 1 }) : blockLabel(arrivedAt)),
          find: landingTarget,
          scrollerOf: (target) => this.scrollerOf(target),
        });
      }
    }
    disableLinks(article);

    const uniqueSegArtifacts = [...new Set(segments.map((s) => s.segment.artifact_id))];
    if (gapCards.size) void pollLeases();
    loadedUnitMarkers = await getMarkdownUnitMarkers(uniqueSegArtifacts);
    if (generation !== this.generation) return landing;
    outlineHandle.update(outlineBlocks, loadedUnitMarkers);
    canonicalInk?.setUnitMarkers(loadedUnitMarkers);
    pin?.apply();
    for (const seg of segments) {
      const placed = await resolveSegmentImages(seg.segment, seg.body);
      if (generation !== this.generation) return landing;
      if (placed) pin?.apply();
    }
    return landing;
  }

  private async markdown(
    info: ContentInfo,
    title: string,
    generation: number,
    container: HTMLElement = this.host,
    focus?: ReaderFocus,
    patch?: ReaderOpenOptions["patch"],
    conversionId?: string | null,
    notice?: string,
    noticeDetail?: string,
  ): Promise<void> {
    const [initialDoc, initialUnitMarkers, initialErrata] = await Promise.all([
      markdownDocument(info.artifact_id, conversionId ?? info.contexts[0]?.conversion_id ?? null),
      getMarkdownUnitMarkers([info.artifact_id]),
      listMarkdownErrata(info.artifact_id),
    ]);
    let document = initialDoc;
    let unitMarkers = initialUnitMarkers;
    let latestOutlineBlocks: OutlineBlockDescriptor[] = [];
    let activeErrata: MarkdownBlockErrata[] = initialErrata.filter((e) => e.status === "active");
    if (generation !== this.generation) return;
    const controls = element("div"); controls.className = "reader-controls";
    const raw = element("button", t("reader.view.viewRaw"));
    const contextSelect = element("select");
    contextSelect.setAttribute("aria-label", t("reader.view.conversionSourceAria"));
    info.contexts.forEach((context, i) => contextSelect.add(new Option(t("reader.view.conversionSourceOption", { index: i + 1 }), String(i))));
    if (conversionId) {
      const idx = info.contexts.findIndex(c => c.conversion_id === conversionId);
      if (idx >= 0) contextSelect.value = String(idx);
    }
    const article = element("article"); article.className = "markdown-body";
    const outlineHandle = mountMarkdownOutline(article, (domKey) =>
      article.querySelector<HTMLElement>(`[data-source-block="${CSS.escape(domKey)}"]`),
    );
    controls.append(outlineHandle.toggleButton, raw);
    if (info.contexts.length > 1) controls.append(contextSelect);
    const layout = element("div");
    layout.className = "md-reader-layout";
    const paperStage = element("div");
    paperStage.className = "md-paper-stage";
    paperStage.append(article);
    layout.append(outlineHandle.rail, paperStage);
    container.append(controls, layout);
    if (notice) {
      const note = element("p");
      // Stays on screen until dismissed: the located block is usually far below the top.
      note.className = "canonical-status-hint is-arrival-notice";
      note.setAttribute("role", "status");
      if (noticeDetail) note.title = noticeDetail;
      const dismiss = element("button", t("reader.notice.dismiss"));
      dismiss.type = "button";
      dismiss.onclick = () => note.remove();
      note.append(element("span", notice), dismiss);
      controls.after(note);
    }
    let rawMode = false, version = 0;
    let initialFocusScrolled = false;
    let inkLinks: ReaderInkLinks | undefined;
    let selection!: MarkdownSelection;
    const errataEditor = new InlineErrataEditorController();
    const currentConversionId = (): string | null =>
      info.contexts[Number(contextSelect.value) || 0]?.conversion_id ?? conversionId ?? null;

    // Reading on past this snapshot: it is one parse run's pages, while the
    // 「规范解析正文」 view stitches every run. Review of a patch stays here.
    const canonicalTarget = patch ? undefined : this.canonicalResolver?.(info.artifact_id);
    let encoded: { of: AnchoredMarkdown; bytes: Uint8Array } | undefined;
    const blockText = (index: number): string => {
      if (encoded?.of !== document) encoded = { of: document, bytes: new TextEncoder().encode(document.source) };
      const { range } = document.blocks[index];
      return new TextDecoder().decode(encoded.bytes.subarray(range.start, range.end));
    };
    const blockElement = (index: number): HTMLElement | null =>
      article.querySelector<HTMLElement>(`[data-source-block="${CSS.escape(document.blocks[index].id)}"]`);
    const enterCanonical = (index: number | null): void => {
      if (!canonicalTarget) return;
      const block = index === null ? undefined : document.blocks[index];
      const wrapper = index === null ? null : blockElement(index);
      const snapshotFocus = block ? { start: block.range.start, end: block.range.end, blockIds: [block.id] } : undefined;
      void this.openCanonicalAt(
        canonicalTarget,
        snapshotFocus
          ? {
              ...snapshotFocus,
              artifactId: info.artifact_id,
              pdfPageIndex: pageIndexOfBlock(document.blocks, blockText, index!),
              viewportTop: wrapper ? viewportTopOf(wrapper, this.scrollerOf(wrapper)) : undefined,
            }
          : { start: 0, end: 0, artifactId: info.artifact_id },
        { id: info.artifact_id, title, options: { conversionId: currentConversionId(), focus: snapshotFocus } },
      );
    };
    /** The block being read: the selection or located block when it is on
     * screen, otherwise the first block showing in the reader. */
    const currentReadingBlock = (): number | null => {
      if (rawMode) return null;
      const onScreen = (index: number): boolean => {
        const wrapper = document.blocks[index].kind === "page_marker" ? null : blockElement(index);
        return Boolean(wrapper && isInViewport(wrapper, this.scrollerOf(wrapper)));
      };
      const range = selection.targetRange();
      if (range) {
        for (let index = range.first; index <= range.last; index++) if (onScreen(index)) return index;
      }
      const located = article.querySelector<HTMLElement>(".source-block-focus")?.dataset.sourceBlock;
      const locatedIndex = located ? document.blocks.findIndex(block => block.id === located) : -1;
      if (locatedIndex >= 0 && onScreen(locatedIndex)) return locatedIndex;
      const first = document.blocks.findIndex((_, index) => onScreen(index));
      return first >= 0 ? first : null;
    };
    const boundaryCard = (edge: "start" | "end"): { card: HTMLElement; text: HTMLElement; button: HTMLButtonElement } => {
      const card = element("div");
      card.className = `reader-boundary-card is-${edge}`;
      card.setAttribute("role", "note");
      card.hidden = true;
      const text = element("span");
      const button = element("button", t(edge === "start" ? "reader.boundary.readUp" : "reader.boundary.readDown"));
      button.type = "button";
      button.title = t("reader.boundary.buttonTitle");
      card.append(text, button);
      return { card, text, button };
    };
    const startCard = canonicalTarget ? boundaryCard("start") : undefined;
    const endCard = canonicalTarget ? boundaryCard("end") : undefined;
    if (canonicalTarget && startCard && endCard) {
      const continueReading = element("button", t("reader.canonical.continue"));
      continueReading.type = "button";
      continueReading.className = "reader-canonical-entry";
      continueReading.title = t("reader.canonical.continueTitle");
      continueReading.onclick = () => enterCanonical(currentReadingBlock());
      controls.append(continueReading);
      paperStage.prepend(startCard.card);
      paperStage.append(endCard.card);
    }
    const refreshBoundaryCards = (): void => {
      if (!startCard || !endCard) return;
      const content = document.blocks.map((block, index) => (block.kind === "page_marker" ? -1 : index)).filter(index => index >= 0);
      const span = snapshotPageSpan(document.blocks, blockText);
      const usable = !rawMode && content.length > 0;
      // A snapshot that starts on the first PDF page has nothing before it.
      startCard.card.hidden = !usable || span?.first === 0;
      endCard.card.hidden = !usable;
      startCard.text.textContent = span
        ? t("reader.boundary.startsAtPage", { page: span.first + 1 })
        : t("reader.boundary.startUnknown");
      endCard.text.textContent = span
        ? t("reader.boundary.endsAtPage", { page: span.last + 1 })
        : t("reader.boundary.endUnknown");
      startCard.button.onclick = () => enterCanonical(content[0]);
      endCard.button.onclick = () => enterCanonical(content[content.length - 1]);
    };
    let disposeReturnPoint: (() => void) | undefined;
    const resolveFocusedBlockRange = (doc: AnchoredMarkdown): { first: number; last: number } | null => {
      if (!focus) return null;
      const matched: number[] = [];
      doc.blocks.forEach((block, index) => {
        if (block.kind === "page_marker") return;
        const byId = Boolean(focus.blockIds?.length && focus.blockIds.includes(block.id));
        const byBytes = !focus.blockIds?.length && focus.end > focus.start && block.range.start < focus.end && block.range.end > focus.start;
        if (byId || byBytes) matched.push(index);
      });
      return matched.length ? { first: matched[0], last: matched[matched.length - 1] } : null;
    };
    const handwrite = (range: { first: number; last: number }, anchor: HTMLElement) => {
      const bounds = anchor.getBoundingClientRect();
      inkLinks?.create(range, bounds.left, bounds.bottom + 4);
    };
    const applyLocalErrataState = (saved?: MarkdownBlockErrata, removeIds: readonly string[] = []) => {
      const drop = new Set(removeIds);
      const next = activeErrata.filter((item) => item.status === "active" && !drop.has(item.errata_id));
      if (saved && saved.status === "active") {
        next.push(saved);
        next.sort((a, b) => a.base_byte_start - b.base_byte_start);
      }
      activeErrata = next;
    };
    const openPdfForRange = async (range: { first: number; last: number }, preferredPageIndex?: number): Promise<void> => {
      const contentBlocks = document.blocks.slice(range.first, range.last + 1).filter(b => b.kind !== "page_marker");
      if (!contentBlocks.length) {
        selection.notifyFeedback(t("reader.view.onlyPageMarkersFeedback"));
        return;
      }
      const start = contentBlocks[0].range.start;
      const end = contentBlocks[contentBlocks.length - 1].range.end;
      const blockIds = contentBlocks.map(b => b.id);
      try {
        const backlink = await getSourceBacklink({
          artifact_id: info.artifact_id,
          conversion_id: currentConversionId(),
          start,
          end,
          block_ids: blockIds,
        });
        if (generation !== this.generation) return;
        if (backlink.kind === "markdown_only" || !backlink.pdf_artifact_id || !backlink.pdf_page_indices?.length) {
          selection.notifyFeedback(backlink.reason ?? t("reader.view.noPdfMapping"));
          return;
        }
        const pages = backlink.pdf_page_indices;
        const targetPage = preferredPageIndex !== undefined && pages.includes(preferredPageIndex)
          ? preferredPageIndex
          : pages[0];
        const lookup = buildBlockErrataLookup(activeErrata);
        const firstErrata = lookup.byAnyBlockId.get(contentBlocks[0].id);
        let focusExcerpt = "";
        if (firstErrata) {
          focusExcerpt = firstErrata.corrected_text.slice(0, 240);
        } else {
          const excerptBytes = new TextEncoder().encode(document.source).subarray(start, Math.min(end, start + 360));
          try { focusExcerpt = new TextDecoder("utf-8", { fatal: false }).decode(excerptBytes); } catch { /* optional */ }
        }
        await this.open(backlink.pdf_artifact_id, t("reader.view.pdfOriginTitle", { title }), {
          pdfPageIndex: targetPage,
          candidatePages: pages,
          backlinkNote: backlink.kind === "candidate_pdf_pages" ? backlink.reason : undefined,
          focusExcerpt,
          returnTo: {
            id: info.artifact_id,
            title,
            options: {
              conversionId: currentConversionId(),
              focus: { start, end, blockIds },
            },
            label: t("reader.pdf.returnMarkdownDefault"),
          },
        });
      } catch (error) {
        if (generation === this.generation) {
          selection.notifyFeedback(t("reader.view.pdfBacklinkFailed", { reason: error instanceof Error ? error.message : String(error) }));
        }
      }
    };
    let render!: () => Promise<void>;
    const openErrataForRange = (range: { first: number; last: number }): void => {
      if (rawMode) return;
      const sourceBytes = new TextEncoder().encode(document.source);
      const decoder = new TextDecoder("utf-8", { fatal: true });
      const items = document.blocks.map((block) => ({
        block,
        rawText: decoder.decode(sourceBytes.subarray(block.range.start, block.range.end)),
      }));
      const cover = computeErrataCoverRange(items, range.first, range.last, activeErrata);
      if (!cover.ok) {
        selection.notifyFeedback(cover.reason);
        return;
      }
      let anchorEl = article.querySelector<HTMLElement>(`[data-source-block="${CSS.escape(cover.firstBlockId)}"]`);
      for (let idx = cover.endIdx; idx >= cover.startIdx; idx--) {
        const candidate = article.querySelector<HTMLElement>(`[data-source-block="${CSS.escape(document.blocks[idx].id)}"]`);
        if (candidate && !candidate.classList.contains("is-errata-merged-hidden")) {
          anchorEl = candidate;
          break;
        }
      }
      if (!anchorEl) return;
      let inferredPage: number | null = null;
      for (let idx = cover.startIdx - 1; idx >= 0; idx--) {
        if (document.blocks[idx].kind === "page_marker") {
          const m = /^\s*\{(\d+)\}-{16,}\s*$/.exec(items[idx].rawText);
          if (m) inferredPage = Number(m[1]);
          break;
        }
      }
      const toggleSidePdf = () => {
        if (this.isPdfReferenceOpen()) {
          this.closeErrataPdfReference();
          errataEditor.setPdfReferenceOpen(false);
          return;
        }
        void (async () => {
          const contentBlocks = document.blocks.slice(cover.startIdx, cover.endIdx + 1).filter((b) => b.kind !== "page_marker");
          if (!contentBlocks.length) return;
          const start = contentBlocks[0].range.start;
          const end = contentBlocks[contentBlocks.length - 1].range.end;
          const blockIds = contentBlocks.map((b) => b.id);
          try {
            const backlink = await getSourceBacklink({
              artifact_id: info.artifact_id,
              conversion_id: currentConversionId(),
              start,
              end,
              block_ids: blockIds,
            });
            if (generation !== this.generation) return;
            if (backlink.kind === "markdown_only" || !backlink.pdf_artifact_id || !backlink.pdf_page_indices?.length) {
              selection.notifyFeedback(backlink.reason ?? t("reader.view.noPdfMapping"));
              return;
            }
            const pages = backlink.pdf_page_indices;
            const targetPage = inferredPage !== null && pages.includes(inferredPage) ? inferredPage : pages[0];
            errataEditor.setPdfReferenceOpen(true);
            await this.openErrataPdfReference(
              {
                pdfArtifactId: backlink.pdf_artifact_id,
                pdfPageIndex: targetPage,
                candidatePages: pages,
                backlinkNote: backlink.kind === "candidate_pdf_pages" ? backlink.reason : undefined,
                focusExcerpt: cover.initialText.slice(0, 240),
                title: t("reader.errata.comparePdfPage", { page: targetPage + 1 }),
              },
              generation,
              () => errataEditor.setPdfReferenceOpen(false),
            );
          } catch (error) {
            if (generation === this.generation) {
              selection.notifyFeedback(t("reader.view.pdfBacklinkFailed", { reason: error instanceof Error ? error.message : String(error) }));
            }
          }
        })();
      };
      errataEditor.open({
        anchorElement: anchorEl,
        artifactId: document.snapshot.artifact_id,
        baseContentHash: document.snapshot.content_hash,
        target: cover,
        verifiedPdfPage: inferredPage,
        getVerifiedPdfPage: () => this.currentPdfReferencePageIndex(),
        isPdfReferenceOpen: () => this.isPdfReferenceOpen(),
        onOpenPdf: toggleSidePdf,
        onClosePdf: () => this.closeErrataPdfReference(),
        onClose: () => this.closeErrataPdfReference(),
        onSaved: async (res) => {
          const scroller = this.scrollContainer();
          const prevScroll = scroller.scrollTop;
          applyLocalErrataState(res.errata, res.superseded_ids);
          await render();
          scroller.scrollTop = prevScroll;
          const unitHint = res.affected_unit_ids.length > 0
            ? t("reader.view.errataAffectedUnits", { count: res.affected_unit_ids.length })
            : "";
          selection.notifyFeedback(t("reader.view.errataSavedHint", { units: unitHint }));
        },
        onReverted: async (res) => {
          const scroller = this.scrollContainer();
          const prevScroll = scroller.scrollTop;
          applyLocalErrataState(undefined, [res.errata.errata_id]);
          await render();
          scroller.scrollTop = prevScroll;
          selection.notifyFeedback(t("reader.view.errataRevertedHint"));
        },
      });
    };
    selection = new MarkdownSelection(
      document,
      article,
      patch,
      handwrite,
      (range) => void openPdfForRange(range),
      resolveFocusedBlockRange(document),
    );
    controls.after(selection.panel);
    inkLinks = new ReaderInkLinks(
      document,
      article,
      () => selection,
      () => rawMode,
      (range) => void openPdfForRange(range),
      unitMarkers,
      (range) => openErrataForRange(range),
      (blockId) => {
        const match = activeErrata.find((e) => e.status === "active" && e.first_block_id === blockId);
        return match?.covered_block_ids.length ? match.covered_block_ids : [blockId];
      },
      canonicalTarget
        ? (range) => {
            const index = document.blocks.findIndex((block, i) => i >= range.first && i <= range.last && block.kind !== "page_marker");
            enterCanonical(index >= 0 ? index : null);
          }
        : undefined,
      () => activeErrata,
      (range, x, y, overlappingInkCount, excerptText) => {
        const contentBlocks = document.blocks.slice(range.first, range.last + 1).filter(b => b.kind !== "page_marker");
        if (!contentBlocks.length) return;
        const first = contentBlocks[0];
        const last = contentBlocks[contentBlocks.length - 1];
        openCreateSourceUnitPopover({
          x,
          y,
          artifactId: document.snapshot.artifact_id,
          conversionId: document.snapshot.conversion_id,
          firstBlockId: first.id,
          lastBlockId: last.id,
          blockCount: contentBlocks.length,
          byteStart: first.range.start,
          byteEnd: last.range.end,
          excerptText,
          unitMarkers,
          overlappingInkCount,
          onCreated: async (receipt) => {
            unitMarkers = await getMarkdownUnitMarkers([info.artifact_id]);
            if (generation === this.generation) {
              outlineHandle.update(latestOutlineBlocks, unitMarkers);
              inkLinks?.setUnitMarkers(unitMarkers);
            }
            eventBus.emit("source-map-changed", { reason: "manual-source-unit", preserveReader: true });
            if (receipt.linked_ink_count > 0) eventBus.emit("ink-links-changed");
            selection.notifyFeedback(
              receipt.existing
                ? t("reader.createUnit.existingToast", { title: receipt.display_title })
                : receipt.linked_ink_count > 0
                  ? t("reader.createUnit.createdWithInkToast", { title: receipt.display_title, count: receipt.linked_ink_count })
                  : t("reader.createUnit.createdToast", { title: receipt.display_title }),
            );
          },
          onClose: () => {
            article.querySelectorAll<HTMLElement>(".is-ink-menu-target").forEach(el => el.classList.remove("is-ink-menu-target"));
          },
        });
      },
    );
    selection.setOnSelectionChange(() => inkLinks?.syncActionPill());
    selection.setOnEditErrata((range) => openErrataForRange(range));
    controls.after(inkLinks.hint);
    this.disposeDocument = () => {
      errataEditor.close();
      closeErrataDiffPopover();
      closeCreateSourceUnitPopover();
      selection.dispose();
      inkLinks?.dispose();
      outlineHandle.dispose();
      disposeReturnPoint?.();
    };
    render = async (): Promise<void> => {
      const current = ++version;
      errataEditor.close();
      closeErrataDiffPopover();
      this.revokeImages();
      refreshBoundaryCards();
      if (rawMode) {
        outlineHandle.setHiddenForRaw(true);
        article.replaceChildren(element("pre", document.source));
        inkLinks?.decorate();
        return;
      }
      outlineHandle.setHiddenForRaw(false);
      const md = markdownRenderer();
      const environment = {};
      // Parse the full source once to retain reference-style link/image definitions.
      md.parse(document.source, environment);
      const sourceBytes = new TextEncoder().encode(document.source);
      const decoder = new TextDecoder("utf-8", { fatal: true });
      const errataLookup = buildBlockErrataLookup(activeErrata);
      const outlineBlocks: OutlineBlockDescriptor[] = [];
      article.replaceChildren();
      document.blocks.forEach((block, i) => {
        const wrapper = element("div");
        wrapper.className = "source-block";
        wrapper.dataset.sourceBlock = block.id;
        const isFocused = Boolean(
          focus && (
            focus.blockIds?.length
              ? focus.blockIds.includes(block.id)
              : focus.end > focus.start && block.kind !== "page_marker" && block.range.start < focus.end && block.range.end > focus.start
          ),
        );
        if (isFocused) wrapper.classList.add("source-block-focus");
        wrapper.tabIndex = 0;
        wrapper.setAttribute("aria-label", t("reader.view.sourceBlockAria", { index: i + 1 }));
        wrapper.title = t("reader.view.sourceBlockTitle", { index: i + 1 });
        const text = decoder.decode(sourceBytes.subarray(block.range.start, block.range.end));
        if (block.kind === "page_marker") {
          const page = /^\s*\{(\d+)\}-{16,}\s*$/.exec(text)?.[1];
          wrapper.classList.add("source-page-marker");
          wrapper.setAttribute("aria-label", page ? t("reader.pdfPage", { page: Number(page) + 1 }) : t("reader.view.pdfPageBoundary"));
          wrapper.title = page ? t("reader.view.pageMarkerTitle", { page: Number(page) + 1, id: page }) : t("reader.view.pdfPageBoundary");
          wrapper.append(element("span", page ? t("reader.pdfPage", { page: Number(page) + 1 }) : t("reader.view.pdfPageBoundary")));
          if (page !== undefined && info.contexts.length > 0) {
            const jump = element("button", t("reader.view.viewOriginalPage"));
            jump.type = "button";
            jump.className = "page-marker-jump";
            jump.onclick = (event) => {
              event.stopPropagation();
              let adj = -1;
              for (let j = i + 1; j < document.blocks.length; j++) {
                if (document.blocks[j].kind !== "page_marker") { adj = j; break; }
              }
              if (adj < 0) {
                for (let j = i - 1; j >= 0; j--) {
                  if (document.blocks[j].kind !== "page_marker") { adj = j; break; }
                }
              }
              if (adj >= 0) void openPdfForRange({ first: adj, last: adj }, Number(page));
              else selection.notifyFeedback(t("reader.view.noContentBlocksForMapping"));
            };
            wrapper.append(jump);
          }
          article.append(wrapper);
          return;
        }
        if (errataLookup.hiddenSecondaryBlockIds.has(block.id)) {
          wrapper.classList.add("is-errata-merged-hidden");
          article.append(wrapper);
          return;
        }
        const blockErrata = errataLookup.primaryByBlockId.get(block.id);
        const effectiveText = blockErrata ? blockErrata.corrected_text : text;
        wrapper.innerHTML = md.render(effectiveText, environment);
        if (!wrapper.innerHTML.trim()) wrapper.append(element("pre", effectiveText));
        if (blockErrata) {
          wrapper.classList.add("has-errata");
          wrapper.dataset.errataId = blockErrata.errata_id;
          const badge = element("button", t("reader.view.errataBadge"));
          badge.type = "button";
          badge.className = "errata-block-badge";
          badge.title = t("reader.view.errataBadgeTitle");
          badge.setAttribute("aria-label", t("reader.view.errataBadgeAria"));
          const blockIdx = i;
          badge.addEventListener("click", (event) => {
            event.stopPropagation();
            openErrataDiffPopover({
              anchor: badge,
              errata: blockErrata,
              onEdit: () => openErrataForRange({ first: blockIdx, last: blockIdx }),
              onRevert: async () => {
                const prevScroll = this.host.scrollTop;
                const res = await revertMarkdownErrata(blockErrata.errata_id);
                applyLocalErrataState(undefined, [res.errata.errata_id]);
                await render();
                this.host.scrollTop = prevScroll;
                selection.notifyFeedback(t("reader.view.errataRevertedHint"));
              },
            });
          });
          badge.addEventListener("keydown", (event) => event.stopPropagation());
          wrapper.append(badge);
        }
        article.append(wrapper);
        outlineBlocks.push({
          id: block.id,
          domKey: block.id,
          artifactId: info.artifact_id,
          range: block.range,
          text: effectiveText,
          kind: block.kind,
        });
      });
      latestOutlineBlocks = outlineBlocks;
      outlineHandle.update(outlineBlocks, unitMarkers);
      if (focus && !initialFocusScrolled) {
        initialFocusScrolled = true;
        const located = article.querySelector<HTMLElement>(".source-block-focus");
        located?.scrollIntoView({ behavior: "smooth", block: "center" });
        if (located) {
          disposeReturnPoint = mountReturnPoint({
            container,
            listenOn: this.host,
            label: focus.label ?? blockLabel(located),
            find: () => article.querySelector<HTMLElement>(".source-block-focus"),
            scrollerOf: (target) => this.scrollerOf(target),
          });
        }
      }
      selection.refresh();
      inkLinks?.decorate();
      article.querySelectorAll("a").forEach(link => {
        link.removeAttribute("href");
        link.title = t("reader.view.linkNavDisabled");
      });
      const context = info.contexts[Number(contextSelect.value) || 0];
      const bases = context?.paths.filter(p => p.artifact_id === info.artifact_id) ?? [];
      const placeholders = article.querySelectorAll<HTMLElement>("[data-image-ref]");
      for (const placeholder of placeholders) {
        if (generation !== this.generation || current !== version) return;
        const stored = context ? null : snapshotResourceArtifact(info, placeholder.dataset.imageRef ?? "");
        if (!context && !stored) {
          // A material with no conversion run and no stored resource: say which one is missing.
          placeholder.textContent = t("reader.image.notStored", { ref: placeholder.dataset.imageRef ?? "" });
          continue;
        }
        try {
          const candidates = new Set<string>();
          for (const base of bases) {
            const path = resolveProductPath(base.path, placeholder.dataset.imageRef ?? "");
            context?.paths.filter(p => p.path === path).forEach(p => candidates.add(p.artifact_id));
          }
          if (stored) candidates.add(stored);
          if (candidates.size !== 1) throw new Error(t("reader.view.imageMappingMissing"));
          const imageInfo = await contentInfo([...candidates][0]);
          if (!["image/png", "image/jpeg", "image/webp", "image/gif"].includes(imageInfo.media_type)) throw new Error(t("reader.view.unsupportedImage"));
          const data = await readSmallFile(imageInfo);
          if (generation !== this.generation || current !== version) return;
          const img = element("img"); img.alt = placeholder.textContent ?? "";
          img.src = this.blobUrl(data, imageInfo.media_type);
          placeholder.replaceWith(img);
        } catch (error) {
          placeholder.textContent = "[" + String(error) + "]";
        }
      }
    };
    raw.onclick = () => { rawMode = !rawMode; raw.textContent = rawMode ? t("reader.view.viewRendered") : t("reader.view.viewRaw"); void render(); };
    contextSelect.onchange = () => {
      const current = ++version;
      errataEditor.close();
      closeErrataDiffPopover();
      selection.dispose();
      this.revokeImages();
      article.textContent = t("reader.view.switchingConversion");
      raw.disabled = true;
      void markdownDocument(info.artifact_id, info.contexts[Number(contextSelect.value)]?.conversion_id ?? null).then(data => {
        if (generation !== this.generation || current !== version) return;
        document = data;
        selection = new MarkdownSelection(
          document,
          article,
          patch,
          handwrite,
          (range) => void openPdfForRange(range),
          resolveFocusedBlockRange(document),
        );
        controls.after(selection.panel);
        selection.setOnSelectionChange(() => inkLinks?.syncActionPill());
        selection.setOnEditErrata((range) => openErrataForRange(range));
        inkLinks?.setDocument(document);
        raw.disabled = false;
        return render();
      }).catch(error => {
        if (generation === this.generation && current === version) article.textContent = String(error);
      });
    };
    // Discovery patch approvals land as errata on this snapshot; reload the
    // effective text in place (manual saves already update local state).
    const stopErrataSync = eventBus.on("markdown-errata-changed", (detail) => {
      if (generation !== this.generation) { stopErrataSync(); return; }
      if (detail.action !== "discovery_patch" || detail.artifactId !== info.artifact_id) return;
      void listMarkdownErrata(info.artifact_id).then((items) => {
        if (generation !== this.generation) return;
        activeErrata = items.filter((item) => item.status === "active");
        return render();
      });
    });
    await render();
  }
}

function decodeBase64Bytes(encoded: string): Uint8Array {
  const cleaned = encoded.replace(/\s+/g, "");
  if (!cleaned) return new Uint8Array(0);
  const binary = atob(cleaned);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes;
}

function resolveRelativeShelfPath(baseDir: string, href: string): string | null {
  const withoutHash = href.split("#")[0]?.split("?")[0]?.trim() ?? "";
  if (!withoutHash) return null;
  const raw = withoutHash.startsWith("shelf/") ? withoutHash : baseDir + withoutHash;
  const segments: string[] = [];
  for (const part of raw.split("/")) {
    if (!part || part === ".") continue;
    if (part === "..") {
      if (segments.length <= 1) return null;
      segments.pop();
    } else {
      segments.push(part);
    }
  }
  if (segments[0] !== "shelf" || segments.length < 2) return null;
  return segments.join("/");
}
