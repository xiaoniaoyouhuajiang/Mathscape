/**
 * Batch 4B: Pinned Canvas Reference Sticker Layer (`StudyStickerLayer`) +
 * pure Canvas 2D underlay compositor (`drawStudyStickersOnCanvas`).
 *
 * Layering inside `.ink-desktop-board` / `#pad-board`:
 * - z-index 0: `.ink-paper` (paper fill, ruling, grain)
 * - z-index 1: `.ink-sticker-content-layer` (world-space crisp KaTeX / Markdown
 *              cards, `pointer-events: none` so user ink ALWAYS draws above them
 *              and erasers NEVER damage pinned cards)
 * - z-index 2–4: `.ink-settled`, `.ink-preview`, `.ink-input` (all user strokes)
 * - z-index 5: `.ink-sticker-handles-layer` (screen-space slim drag/resize/action
 *              bars anchored to each sticker's top edge; disabled automatically
 *              during active pen/eraser/lasso gestures)
 */
import { t } from "../i18n/core";
import { markdownRenderer } from "../reader/markdown";
import { copyTextToClipboard } from "../reader/markdown-copy";
import {
  MAX_CANVAS_CARD_WIDTH,
  MIN_CANVAS_CARD_WIDTH,
  type StudyAssetCanvasCard,
  type StudyAssetDialogueSource,
  type StudyAssetKind,
  type StudyAssetSourceStatus,
} from "../study-assets/api";
import type { InkPaper } from "./paper";
import type { WorldRect } from "./paper-render";
import "./study-stickers.css";

export const STUDY_LINK_DRAG_MIME = "application/x-mathscape-study-link";

export interface CanvasStudySticker {
  linkId: string;
  assetId: string;
  kind: StudyAssetKind;
  title: string;
  summary: string;
  authorAttribution: string;
  markdownCopy?: string | null;
  readerNote: string;
  pageId: string;
  card: StudyAssetCanvasCard;
  source?: StudyAssetDialogueSource | null;
  sourceStatus?: StudyAssetSourceStatus;
}

export interface StudyStickerLayerOptions {
  host: HTMLElement;
  viewport: () => { scale: number; offsetX: number; offsetY: number; width: number; height: number };
  pageId: () => string;
  isDarkPaper: () => boolean;
  readOnly?: () => boolean;
  canUnpin?: boolean;
  canJumpDialogue?: boolean;
  canReplayVisual?: boolean;
  onUpdatePlacement?: (linkId: string, pageId: string, card: StudyAssetCanvasCard) => void;
  onUnpin?: (linkId: string) => void;
  onJumpDialogue?: (sticker: CanvasStudySticker) => void;
  onReplayVisual?: (sticker: CanvasStudySticker) => void;
  onToast?: (message: string, tone?: "success" | "error") => void;
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = "",
  text = "",
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text) node.textContent = text;
  return node;
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function kindTagText(kind: StudyAssetKind): string {
  switch (kind) {
    case "dialogue_excerpt":
      return t("studyAssets.badge.excerpt");
    case "sketch":
      return t("studyAssets.badge.sketch");
    case "math_scene":
      return t("studyAssets.badge.scene");
  }
}

interface MountedSticker {
  sticker: CanvasStudySticker;
  cardEl: HTMLElement;
  handleEl: HTMLElement;
  resizeEl: HTMLElement;
}

export class StudyStickerLayer {
  private readonly contentLayer: HTMLDivElement;
  private readonly worldContainer: HTMLDivElement;
  private readonly handlesLayer: HTMLDivElement;
  private stickers: CanvasStudySticker[] = [];
  private mounted = new Map<string, MountedSticker>();
  private hidden = false;
  private gestureActive = false;
  private lastRenderKey = "";
  private activeDragLinkId: string | null = null;
  private readonly htmlCache = new Map<string, string>();

  constructor(private readonly options: StudyStickerLayerOptions) {
    this.contentLayer = el("div", "ink-sticker-content-layer");
    this.contentLayer.setAttribute("aria-hidden", "true");
    this.worldContainer = el("div", "ink-sticker-world");
    this.contentLayer.append(this.worldContainer);

    this.handlesLayer = el("div", "ink-sticker-handles-layer");

    this.options.host.append(this.contentLayer, this.handlesLayer);
  }

  setHidden(hidden: boolean): void {
    this.hidden = hidden;
    this.contentLayer.hidden = hidden;
    this.handlesLayer.hidden = hidden;
    if (!hidden) this.syncViewport();
  }

  isHidden(): boolean {
    return this.hidden;
  }

  setGestureActive(active: boolean): void {
    this.gestureActive = active;
    this.handlesLayer.classList.toggle("is-gesture-active", active);
  }

  /** Returns currently mounted stickers for the active page (for PNG compositing). */
  visibleStickersForPage(pageId: string): CanvasStudySticker[] {
    if (this.hidden) return [];
    return this.stickers.filter((item) => item.pageId === pageId);
  }

  /** Measures rendered world height of a sticker card if currently mounted. */
  measuredWorldHeight(linkId: string): number | null {
    const entry = this.mounted.get(linkId);
    if (!entry) return null;
    const h = entry.cardEl.offsetHeight;
    return Number.isFinite(h) && h > 0 ? Math.round(h) : null;
  }

  setStickers(stickers: CanvasStudySticker[]): void {
    // Keep any actively dragged sticker's live preview coordinates until pointerup commits.
    if (this.activeDragLinkId) {
      const live = this.mounted.get(this.activeDragLinkId)?.sticker.card;
      this.stickers = stickers.map((item) =>
        item.linkId === this.activeDragLinkId && live ? { ...item, card: { ...live } } : item,
      );
    } else {
      this.stickers = stickers;
    }
    this.rebuildIfNeeded(true);
  }

  syncViewport(): void {
    if (this.hidden) return;
    this.rebuildIfNeeded(false);

    const dark = this.options.isDarkPaper();
    this.contentLayer.classList.toggle("is-dark-paper", dark);
    this.handlesLayer.classList.toggle("is-dark-paper", dark);

    const view = this.options.viewport();
    this.worldContainer.style.transform = `translate(${view.offsetX}px, ${view.offsetY}px) scale(${view.scale})`;

    for (const { sticker, cardEl, handleEl, resizeEl } of this.mounted.values()) {
      const { x, y, width, collapsed } = sticker.card;
      cardEl.style.left = `${x}px`;
      cardEl.style.top = `${y}px`;
      cardEl.style.width = `${width}px`;
      cardEl.classList.toggle("is-collapsed", collapsed);

      const screenLeft = view.offsetX + x * view.scale;
      const screenTop = view.offsetY + y * view.scale;
      const screenWidth = Math.max(120, width * view.scale);
      const cardHeightWorld = cardEl.offsetHeight || (collapsed ? 40 : 140);
      const screenHeight = Math.max(28, cardHeightWorld * view.scale);

      // Anchor slim screen-space drag/action bar directly above the card's top edge.
      const handleHeight = 26;
      const clampedTop = Math.max(4, screenTop - handleHeight - 2);
      handleEl.style.left = `${screenLeft}px`;
      handleEl.style.top = `${clampedTop}px`;
      handleEl.style.width = `${Math.max(screenWidth, 168)}px`;

      // Right-edge resize grip aligned in screen coordinates along the card's right edge.
      resizeEl.hidden = collapsed || Boolean(this.options.readOnly?.());
      resizeEl.style.left = `${screenLeft + width * view.scale - 6}px`;
      resizeEl.style.top = `${screenTop}px`;
      resizeEl.style.height = `${screenHeight}px`;
    }
  }

  private renderMarkdown(key: string, markdown: string): string {
    const cached = this.htmlCache.get(key);
    if (cached !== undefined) return cached;
    const rendered = markdownRenderer().render(markdown);
    this.htmlCache.set(key, rendered);
    return rendered;
  }

  private rebuildIfNeeded(force: boolean): void {
    const activePage = this.options.pageId();
    const pageStickers = this.stickers.filter((item) => item.pageId === activePage);
    const readOnly = Boolean(this.options.readOnly?.());
    const signature = JSON.stringify([
      activePage,
      readOnly,
      pageStickers.map((s) => [
        s.linkId,
        s.title,
        s.readerNote,
        s.markdownCopy ?? "",
        s.summary,
        s.card.collapsed,
        s.sourceStatus ?? "",
      ]),
    ]);
    if (!force && signature === this.lastRenderKey) return;
    this.lastRenderKey = signature;

    this.worldContainer.replaceChildren();
    this.handlesLayer.replaceChildren();
    this.mounted.clear();

    for (const sticker of pageStickers) {
      const cardEl = this.buildCardEl(sticker);
      const { handleEl, resizeEl } = this.buildHandleEls(sticker, readOnly);
      this.worldContainer.append(cardEl);
      this.handlesLayer.append(handleEl, resizeEl);
      this.mounted.set(sticker.linkId, { sticker, cardEl, handleEl, resizeEl });
    }
    this.handlesLayer.classList.toggle("is-gesture-active", this.gestureActive);
  }

  private buildCardEl(sticker: CanvasStudySticker): HTMLElement {
    const cardEl = el("article", `ink-study-sticker is-${sticker.kind}`);
    cardEl.dataset.stickerLinkId = sticker.linkId;
    cardEl.dataset.stickerAssetId = sticker.assetId;
    if (sticker.card.collapsed) cardEl.classList.add("is-collapsed");

    const head = el("div", "ink-study-sticker-head");
    head.append(
      el("span", "ink-study-sticker-badge", sticker.authorAttribution || "π"),
      el("span", "ink-study-sticker-kind", kindTagText(sticker.kind)),
      el("strong", "ink-study-sticker-title", sticker.title),
    );
    cardEl.append(head);

    if (!sticker.card.collapsed) {
      if (sticker.readerNote.trim()) {
        cardEl.append(el("p", "ink-study-sticker-note", sticker.readerNote));
      }
      if (sticker.kind === "dialogue_excerpt" && sticker.markdownCopy) {
        const body = el("div", "ink-study-sticker-body markdown-body");
        body.innerHTML = this.renderMarkdown(
          `${sticker.assetId}:${sticker.markdownCopy.length}:${sticker.markdownCopy.slice(0, 24)}`,
          sticker.markdownCopy,
        );
        cardEl.append(body);
      } else if (sticker.summary.trim()) {
        cardEl.append(el("p", "ink-study-sticker-summary", sticker.summary));
      }
    }
    return cardEl;
  }

  private buildHandleEls(
    sticker: CanvasStudySticker,
    readOnly: boolean,
  ): { handleEl: HTMLElement; resizeEl: HTMLElement } {
    const handleEl = el("div", "ink-sticker-handle");
    handleEl.dataset.stickerHandleLinkId = sticker.linkId;
    handleEl.setAttribute("role", "toolbar");
    handleEl.setAttribute("aria-label", sticker.title);

    const dragLabel = el("span", "ink-sticker-handle-drag", `${sticker.authorAttribution || "π"} · ${sticker.title}`);
    dragLabel.title = t("studyAssets.sticker.dragHint");
    handleEl.append(dragLabel);

    const actions = el("div", "ink-sticker-handle-actions");

    // Collapse / Expand button
    const collapseBtn = el(
      "button",
      "ink-sticker-btn",
      sticker.card.collapsed ? t("studyAssets.sticker.expand") : t("studyAssets.sticker.collapse"),
    );
    collapseBtn.type = "button";
    collapseBtn.disabled = readOnly;
    collapseBtn.onclick = (event) => {
      event.stopPropagation();
      const nextCollapsed = !sticker.card.collapsed;
      sticker.card = {
        ...sticker.card,
        collapsed: nextCollapsed,
        height: nextCollapsed ? 42 : null,
      };
      this.rebuildIfNeeded(true);
      this.syncViewport();
      const measured = this.measuredWorldHeight(sticker.linkId);
      this.options.onUpdatePlacement?.(sticker.linkId, sticker.pageId, {
        ...sticker.card,
        height: measured ?? sticker.card.height ?? null,
      });
    };
    actions.append(collapseBtn);

    if (sticker.kind === "dialogue_excerpt" && sticker.markdownCopy) {
      const copyBtn = el("button", "ink-sticker-btn", t("studyAssets.sticker.copyLatex"));
      copyBtn.type = "button";
      copyBtn.onclick = (event) => {
        event.stopPropagation();
        void copyTextToClipboard(sticker.markdownCopy ?? "").then((ok) => {
          if (!ok) return;
          this.options.onToast?.(t("studyAssets.toast.copiedExcerpt"), "success");
          copyBtn.textContent = t("studyAssets.action.copied");
          window.setTimeout(() => {
            copyBtn.textContent = t("studyAssets.sticker.copyLatex");
          }, 1200);
        });
      };
      actions.append(copyBtn);
    } else if (this.options.canReplayVisual && this.options.onReplayVisual) {
      const replayBtn = el("button", "ink-sticker-btn", t("studyAssets.action.replay"));
      replayBtn.type = "button";
      replayBtn.onclick = (event) => {
        event.stopPropagation();
        this.options.onReplayVisual?.(sticker);
      };
      actions.append(replayBtn);
    }

    if (this.options.canJumpDialogue && sticker.source && this.options.onJumpDialogue) {
      const jumpBtn = el("button", "ink-sticker-btn", t("studyAssets.action.jumpDialogue"));
      jumpBtn.type = "button";
      jumpBtn.disabled = sticker.sourceStatus === "missing";
      jumpBtn.onclick = (event) => {
        event.stopPropagation();
        this.options.onJumpDialogue?.(sticker);
      };
      actions.append(jumpBtn);
    }

    if (this.options.canUnpin && !readOnly && this.options.onUnpin) {
      const unpinBtn = el("button", "ink-sticker-btn is-unpin", "×");
      unpinBtn.type = "button";
      unpinBtn.title = t("studyAssets.sticker.unpin");
      unpinBtn.setAttribute("aria-label", t("studyAssets.sticker.unpin"));
      unpinBtn.onclick = (event) => {
        event.stopPropagation();
        this.options.onUnpin?.(sticker.linkId);
      };
      actions.append(unpinBtn);
    }

    handleEl.append(actions);

    // Drag to reposition sticker in world coordinates
    if (!readOnly && this.options.onUpdatePlacement) {
      let dragging = false;
      let pointerId = -1;
      let startClientX = 0;
      let startClientY = 0;
      let startWorldX = 0;
      let startWorldY = 0;
      let moved = false;

      handleEl.addEventListener("pointerdown", (event) => {
        if (event.button !== 0 && event.pointerType === "mouse") return;
        const target = event.target instanceof Element ? event.target : null;
        if (target?.closest("button")) return;
        dragging = true;
        moved = false;
        pointerId = event.pointerId;
        startClientX = event.clientX;
        startClientY = event.clientY;
        startWorldX = sticker.card.x;
        startWorldY = sticker.card.y;
        this.activeDragLinkId = sticker.linkId;
        handleEl.classList.add("is-dragging");
        handleEl.setPointerCapture(pointerId);
        event.preventDefault();
        event.stopPropagation();
      });

      handleEl.addEventListener("pointermove", (event) => {
        if (!dragging || event.pointerId !== pointerId) return;
        const dxScreen = event.clientX - startClientX;
        const dyScreen = event.clientY - startClientY;
        if (!moved && Math.hypot(dxScreen, dyScreen) < 3) return;
        moved = true;
        const scale = Math.max(0.05, this.options.viewport().scale);
        sticker.card = {
          ...sticker.card,
          x: Math.round((startWorldX + dxScreen / scale) * 10) / 10,
          y: Math.round((startWorldY + dyScreen / scale) * 10) / 10,
        };
        this.syncViewport();
        event.stopPropagation();
      });

      const endDrag = (event: PointerEvent) => {
        if (!dragging || event.pointerId !== pointerId) return;
        dragging = false;
        this.activeDragLinkId = null;
        handleEl.classList.remove("is-dragging");
        if (handleEl.hasPointerCapture(pointerId)) {
          handleEl.releasePointerCapture(pointerId);
        }
        if (moved) {
          const measured = this.measuredWorldHeight(sticker.linkId);
          this.options.onUpdatePlacement?.(sticker.linkId, sticker.pageId, {
            ...sticker.card,
            height: measured ?? sticker.card.height ?? null,
          });
        }
      };
      handleEl.addEventListener("pointerup", endDrag);
      handleEl.addEventListener("pointercancel", endDrag);
    }

    // Right-edge width resize handle
    const resizeEl = el("div", "ink-sticker-resize");
    resizeEl.title = t("studyAssets.sticker.resizeHint");
    if (!readOnly && this.options.onUpdatePlacement) {
      let resizing = false;
      let pointerId = -1;
      let startClientX = 0;
      let startWidth = 0;
      let moved = false;

      resizeEl.addEventListener("pointerdown", (event) => {
        if (event.button !== 0 && event.pointerType === "mouse") return;
        resizing = true;
        moved = false;
        pointerId = event.pointerId;
        startClientX = event.clientX;
        startWidth = sticker.card.width;
        this.activeDragLinkId = sticker.linkId;
        resizeEl.classList.add("is-resizing");
        resizeEl.setPointerCapture(pointerId);
        event.preventDefault();
        event.stopPropagation();
      });

      resizeEl.addEventListener("pointermove", (event) => {
        if (!resizing || event.pointerId !== pointerId) return;
        const dxScreen = event.clientX - startClientX;
        if (!moved && Math.abs(dxScreen) < 3) return;
        moved = true;
        const scale = Math.max(0.05, this.options.viewport().scale);
        sticker.card = {
          ...sticker.card,
          width: Math.round(clamp(startWidth + dxScreen / scale, MIN_CANVAS_CARD_WIDTH, MAX_CANVAS_CARD_WIDTH)),
        };
        this.syncViewport();
        event.stopPropagation();
      });

      const endResize = (event: PointerEvent) => {
        if (!resizing || event.pointerId !== pointerId) return;
        resizing = false;
        this.activeDragLinkId = null;
        resizeEl.classList.remove("is-resizing");
        if (resizeEl.hasPointerCapture(pointerId)) {
          resizeEl.releasePointerCapture(pointerId);
        }
        if (moved) {
          const measured = this.measuredWorldHeight(sticker.linkId);
          this.options.onUpdatePlacement?.(sticker.linkId, sticker.pageId, {
            ...sticker.card,
            height: measured ?? sticker.card.height ?? null,
          });
        }
      };
      resizeEl.addEventListener("pointerup", endResize);
      resizeEl.addEventListener("pointercancel", endResize);
    }

    return { handleEl, resizeEl };
  }

  dispose(): void {
    this.contentLayer.remove();
    this.handlesLayer.remove();
    this.mounted.clear();
  }
}

function wrapCanvasLines(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
  maxLines: number,
): string[] {
  const clean = text
    .replace(/\$\$([\s\S]*?)\$\$/g, " $1 ")
    .replace(/\$([^$]+)\$/g, "$1")
    .replace(/^#+\s*/gm, "")
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .trim();
  if (!clean) return [];
  const paragraphs = clean.split(/\r?\n/);
  const lines: string[] = [];
  for (const para of paragraphs) {
    const trimmed = para.trim();
    if (!trimmed) continue;
    let current = "";
    for (const ch of trimmed) {
      const candidate = current + ch;
      if (ctx.measureText(candidate).width > maxWidth && current) {
        lines.push(current);
        current = ch;
        if (lines.length >= maxLines) break;
      } else {
        current = candidate;
      }
    }
    if (lines.length >= maxLines) break;
    if (current) lines.push(current);
    if (lines.length >= maxLines) break;
  }
  return lines.slice(0, maxLines);
}

/**
 * Pure Canvas 2D underlay renderer for PNG export (zero SVG `foreignObject`
 * canvas-tainting risk on Safari/WebKit). Draws pinned reference cards beneath
 * all user ink strokes so circles, arrows, and highlights stay crisp on top.
 */
export function drawStudyStickersOnCanvas(
  ctx: CanvasRenderingContext2D,
  stickers: readonly CanvasStudySticker[],
  box: WorldRect,
  paper: InkPaper,
  measureHeight?: (linkId: string) => number | null,
): void {
  const dark = Boolean(paper.dark);
  for (const item of stickers) {
    const { x, y, width, collapsed } = item.card;
    const height =
      measureHeight?.(item.linkId) ??
      item.card.height ??
      (collapsed ? 40 : 160);
    if (x + width < box.x || x > box.x + box.width || y + height < box.y || y > box.y + box.height) {
      continue;
    }

    ctx.save();
    // Card container
    ctx.fillStyle = dark ? "rgba(38, 45, 56, 0.90)" : "rgba(246, 250, 247, 0.94)";
    ctx.strokeStyle = dark ? "rgba(118, 178, 165, 0.65)" : "rgba(44, 137, 118, 0.45)";
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    if (typeof ctx.roundRect === "function") {
      ctx.roundRect(x, y, width, height, 10);
    } else {
      ctx.rect(x, y, width, height);
    }
    ctx.fill();
    ctx.stroke();

    // Header band
    const padX = 12;
    const headerH = 28;
    ctx.fillStyle = dark ? "rgba(56, 108, 98, 0.34)" : "rgba(44, 137, 118, 0.11)";
    ctx.fillRect(x + 1, y + 1, width - 2, Math.min(headerH, height - 2));

    // Badge + Title
    ctx.fillStyle = dark ? "#8ad6c4" : "#245f55";
    ctx.font = '600 12px "PingFang SC", Inter, system-ui, sans-serif';
    ctx.textBaseline = "middle";
    const badge = `[${item.authorAttribution || "π"}] `;
    const badgeW = ctx.measureText(badge).width;
    ctx.fillText(badge, x + padX, y + headerH / 2 + 1);

    ctx.fillStyle = dark ? "#e9f0f4" : "#1f3230";
    ctx.font = '600 13px "PingFang SC", Inter, system-ui, sans-serif';
    const titleLines = wrapCanvasLines(ctx, item.title, Math.max(40, width - padX * 2 - badgeW), 1);
    if (titleLines[0]) {
      ctx.fillText(titleLines[0], x + padX + badgeW, y + headerH / 2 + 1);
    }

    if (!collapsed && height > headerH + 16) {
      let cursorY = y + headerH + 14;
      const maxTextW = Math.max(60, width - padX * 2);
      if (item.readerNote.trim()) {
        ctx.fillStyle = dark ? "#c9dcd6" : "#3a5a52";
        ctx.font = 'italic 11.5px "PingFang SC", Inter, system-ui, sans-serif';
        const noteLines = wrapCanvasLines(ctx, item.readerNote, maxTextW, 2);
        for (const line of noteLines) {
          if (cursorY > y + height - 10) break;
          ctx.fillText(line, x + padX, cursorY);
          cursorY += 16;
        }
        cursorY += 4;
      }

      const bodySource = item.markdownCopy || item.summary;
      if (bodySource.trim()) {
        ctx.fillStyle = dark ? "#d8e2e8" : "#243536";
        ctx.font = '400 12.5px "PingFang SC", Inter, system-ui, sans-serif';
        const remainingLines = Math.max(1, Math.floor((y + height - cursorY - 6) / 18));
        const bodyLines = wrapCanvasLines(ctx, bodySource, maxTextW, remainingLines);
        for (const line of bodyLines) {
          if (cursorY > y + height - 8) break;
          ctx.fillText(line, x + padX, cursorY);
          cursorY += 18;
        }
      }
    }
    ctx.restore();
  }
}
