/**
 * Global non-blocking floating Study Reference Shelf window (Batch 4A).
 *
 * Lets the learner keep saved Xiao-Pi excerpts and workspace interactive
 * sketches/scenes open beside the Map, Ink workspace, or Deduction Receipt
 * form — supporting live search, KaTeX/table expansion, selection-aware
 * LaTeX copy, one-click insertion into receipt drafts for learner rewriting,
 * and one-click contextual pinning to the active Ink note, selected Map node,
 * or focused Inquiry.
 */
import { eventBus } from "../core/events";
import { errorMessage } from "../core/ipc";
import { LOCALE_CHANGED, t, type MessageKey } from "../i18n/core";
import { applyDomI18n } from "../i18n/dom";
import { readMathScene, readMathSketch } from "../inquiry/api";
import { markdownRenderer } from "../reader/markdown";
import { copyTextToClipboard } from "../reader/markdown-copy";
import { createPiIcon } from "../sandbox/pi-icons";
import { openPiLab, openPiLabSketch } from "../sandbox/pi-lab";
import {
  attachStudyAsset,
  createStudyAssetRequestId,
  getActiveInkContext,
  getActiveInvestigationId,
  getFocusedInquiryContext,
  getSelectedMapNode,
  listStudyAssetLibrary,
  type StudyAssetHostAnchor,
  type StudyAssetHostKind,
  type StudyAssetKind,
  type StudyAssetLibraryItem,
} from "./api";
import { bindStudyAssetMathCopy, extractSelectionFromElement } from "./asset-card";
import { kindBadgeText } from "./preview-modal";
import "./study-assets.css";

const POS_STORAGE_KEY = "mathscape:study-shelf-pos";
const SHELF_WIDTH = 376;

interface ShelfPos {
  left: number;
  top: number;
}

export interface StudyShelfWindowOptions {
  onToast: (message: string, tone?: "success" | "error") => void;
  triggerButton?: HTMLButtonElement | null;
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

function itemKeyOf(item: StudyAssetLibraryItem): string {
  return item.assetId ?? `${item.kind}:${item.externalRefId ?? item.title}`;
}

function loadSavedPos(): ShelfPos | null {
  try {
    const raw = localStorage.getItem(POS_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<ShelfPos>;
    if (typeof parsed.left === "number" && typeof parsed.top === "number") {
      return { left: parsed.left, top: parsed.top };
    }
  } catch {
    /* Optional presentation preference. */
  }
  return null;
}

function savePos(pos: ShelfPos): void {
  try {
    localStorage.setItem(POS_STORAGE_KEY, JSON.stringify(pos));
  } catch {
    /* Ignore storage quota errors. */
  }
}

export class StudyShelfWindow {
  private readonly root: HTMLElement;
  private readonly header: HTMLElement;
  private readonly countBadge: HTMLElement;
  private readonly searchInput: HTMLInputElement;
  private readonly contextStrip: HTMLElement;
  private readonly listEl: HTMLElement;
  private readonly filterButtons: Array<{ kind: StudyAssetKind | null; button: HTMLButtonElement }> = [];
  private activeKind: StudyAssetKind | null = null;
  private items: StudyAssetLibraryItem[] = [];
  private readonly expandedKeys = new Set<string>();
  private loadToken = 0;
  private pos: ShelfPos | null = loadSavedPos();

  constructor(private readonly options: StudyShelfWindowOptions) {
    this.root = el("aside", "study-shelf-window");
    this.root.id = "study-shelf-window";
    this.root.hidden = true;
    this.root.dataset.studyShelfWindow = "true";
    this.root.setAttribute("role", "dialog");
    this.root.setAttribute("aria-modal", "false");
    this.root.setAttribute("aria-label", t("studyAssets.shelf.aria"));

    // Draggable header
    this.header = el("header", "study-shelf-header");
    const titleGroup = el("div", "study-shelf-title-group");
    const titleEl = el("strong", "study-shelf-title", t("studyAssets.shelf.title"));
    titleEl.dataset.i18n = "studyAssets.shelf.title";
    titleGroup.append(createPiIcon("bookmark", "study-shelf-title-icon"), titleEl);
    this.countBadge = el("span", "study-asset-pill-subtle study-shelf-count", t("studyAssets.shelf.count", { count: 0 }));
    titleGroup.append(this.countBadge);

    const headerActions = el("div", "study-shelf-header-actions");
    const refreshBtn = el("button", "secondary-button study-shelf-icon-btn", t("studyAssets.shelf.refresh"));
    refreshBtn.type = "button";
    refreshBtn.dataset.i18n = "studyAssets.shelf.refresh";
    refreshBtn.onclick = () => void this.refresh();
    const closeBtn = el("button", "secondary-button study-shelf-icon-btn study-shelf-close-btn", "×");
    closeBtn.type = "button";
    closeBtn.dataset.i18nAria = "studyAssets.action.close";
    closeBtn.dataset.i18nTitle = "studyAssets.action.close";
    closeBtn.setAttribute("aria-label", t("studyAssets.action.close"));
    closeBtn.title = t("studyAssets.action.close");
    closeBtn.onclick = () => this.close();
    headerActions.append(refreshBtn, closeBtn);
    this.header.append(titleGroup, headerActions);

    // Epistemic guard + search + filters + live context strip
    const controls = el("div", "study-shelf-controls");
    const guardEl = el("p", "study-shelf-guard", t("studyAssets.shelf.guard"));
    guardEl.dataset.i18n = "studyAssets.shelf.guard";
    controls.append(guardEl);

    this.searchInput = el("input", "study-asset-input study-asset-input-sm study-shelf-search");
    this.searchInput.type = "search";
    this.searchInput.dataset.i18nPlaceholder = "studyAssets.shelf.searchPlaceholder";
    this.searchInput.dataset.i18nAria = "studyAssets.shelf.searchPlaceholder";
    this.searchInput.placeholder = t("studyAssets.shelf.searchPlaceholder");
    this.searchInput.setAttribute("aria-label", t("studyAssets.shelf.searchPlaceholder"));
    this.searchInput.oninput = () => void this.refresh();
    controls.append(this.searchInput);

    const filterRow = el("div", "study-asset-filter-row study-shelf-filters");
    const filters: Array<[StudyAssetKind | null, MessageKey]> = [
      [null, "studyAssets.dialog.filterAll"],
      ["dialogue_excerpt", "studyAssets.badge.excerpt"],
      ["sketch", "studyAssets.badge.sketch"],
      ["math_scene", "studyAssets.badge.scene"],
    ];
    for (const [kind, key] of filters) {
      const btn = el("button", `study-asset-filter-btn${kind === null ? " is-active" : ""}`, t(key));
      btn.type = "button";
      btn.dataset.i18n = key;
      btn.onclick = () => {
        this.activeKind = kind;
        for (const entry of this.filterButtons) {
          entry.button.classList.toggle("is-active", entry.kind === kind);
        }
        void this.refresh();
      };
      this.filterButtons.push({ kind, button: btn });
      filterRow.append(btn);
    }
    controls.append(filterRow);

    this.contextStrip = el("div", "study-shelf-context-strip");
    controls.append(this.contextStrip);

    // Scrollable card list
    this.listEl = el("div", "study-shelf-body");
    bindStudyAssetMathCopy(this.listEl);

    this.root.append(this.header, controls, this.listEl);
    document.body.append(this.root);

    this.bindDragging();
    this.bindEvents();
  }

  isOpen(): boolean {
    return !this.root.hidden;
  }

  open(): void {
    const wasHidden = this.root.hidden;
    this.root.hidden = false;
    this.syncTriggerExpanded(true);
    this.applyPosition();
    this.updateContextStrip();
    void this.refresh();
    if (wasHidden) {
      this.searchInput.focus({ preventScroll: true });
    }
  }

  close(): void {
    if (this.root.hidden) return;
    this.root.hidden = true;
    this.syncTriggerExpanded(false);
  }

  toggle(): void {
    if (this.isOpen()) this.close();
    else this.open();
  }

  private syncTriggerExpanded(open: boolean): void {
    const trigger = this.options.triggerButton;
    if (!trigger) return;
    trigger.setAttribute("aria-expanded", String(open));
    trigger.classList.toggle("is-active", open);
  }

  private defaultPosition(): ShelfPos {
    const dock = document.querySelector<HTMLElement>(".sandbox-dock:not([hidden])");
    if (dock) {
      const rect = dock.getBoundingClientRect();
      if (rect.width > 120 && rect.left > SHELF_WIDTH + 24) {
        return { left: Math.round(rect.left - SHELF_WIDTH - 14), top: 84 };
      }
    }
    return { left: Math.max(16, window.innerWidth - SHELF_WIDTH - 20), top: 84 };
  }

  private clampPosition(pos: ShelfPos): ShelfPos {
    const width = this.root.offsetWidth || SHELF_WIDTH;
    const maxLeft = Math.max(8, window.innerWidth - width - 8);
    const maxTop = Math.max(8, window.innerHeight - 96);
    return {
      left: Math.min(maxLeft, Math.max(8, Math.round(pos.left))),
      top: Math.min(maxTop, Math.max(8, Math.round(pos.top))),
    };
  }

  private applyPosition(): void {
    const clamped = this.clampPosition(this.pos ?? this.defaultPosition());
    this.root.style.left = `${clamped.left}px`;
    this.root.style.top = `${clamped.top}px`;
  }

  private bindDragging(): void {
    let dragging = false;
    let pointerId = -1;
    let startX = 0;
    let startY = 0;
    let originLeft = 0;
    let originTop = 0;

    this.header.addEventListener("pointerdown", (event) => {
      if (event.button !== 0) return;
      const target = event.target instanceof Element ? event.target : null;
      if (target?.closest("button, input, a")) return;
      dragging = true;
      pointerId = event.pointerId;
      const rect = this.root.getBoundingClientRect();
      startX = event.clientX;
      startY = event.clientY;
      originLeft = rect.left;
      originTop = rect.top;
      this.header.setPointerCapture(pointerId);
      event.preventDefault();
    });

    this.header.addEventListener("pointermove", (event) => {
      if (!dragging || event.pointerId !== pointerId) return;
      const next = this.clampPosition({
        left: originLeft + (event.clientX - startX),
        top: originTop + (event.clientY - startY),
      });
      this.pos = next;
      this.root.style.left = `${next.left}px`;
      this.root.style.top = `${next.top}px`;
    });

    const endDrag = (event: PointerEvent) => {
      if (!dragging || event.pointerId !== pointerId) return;
      dragging = false;
      if (this.header.hasPointerCapture(pointerId)) {
        this.header.releasePointerCapture(pointerId);
      }
      if (this.pos) savePos(this.pos);
    };
    this.header.addEventListener("pointerup", endDrag);
    this.header.addEventListener("pointercancel", endDrag);
  }

  private bindEvents(): void {
    eventBus.on("toggle-study-shelf", (detail) => {
      if (detail?.open === true) this.open();
      else if (detail?.open === false) this.close();
      else this.toggle();
    });
    eventBus.on("study-assets-changed", () => {
      if (this.isOpen()) void this.refresh();
    });
    eventBus.on("study-shelf-context-changed", () => {
      if (this.isOpen()) this.refreshContextInPlace();
    });
    window.addEventListener("resize", () => {
      if (this.isOpen()) this.applyPosition();
    });
    window.addEventListener(LOCALE_CHANGED, () => {
      this.root.setAttribute("aria-label", t("studyAssets.shelf.aria"));
      applyDomI18n(this.root);
      this.countBadge.textContent = t("studyAssets.shelf.count", { count: this.items.length });
      this.updateContextStrip();
      if (this.isOpen()) this.renderList();
    });
    this.root.addEventListener("keydown", (event) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        this.close();
        this.options.triggerButton?.focus();
      }
    });
  }

  async refresh(): Promise<void> {
    const token = ++this.loadToken;
    this.updateContextStrip();
    try {
      const items = await listStudyAssetLibrary(this.searchInput.value.trim() || null, this.activeKind);
      if (token !== this.loadToken || !this.listEl.isConnected) return;
      this.items = items;
      this.countBadge.textContent = t("studyAssets.shelf.count", { count: items.length });
      this.renderList();
    } catch (error) {
      if (token !== this.loadToken || !this.listEl.isConnected) return;
      this.listEl.replaceChildren(el("p", "study-asset-notice is-warn", errorMessage(error)));
    }
  }

  /** Updates active-target indicators and per-card quick-pin rows without disturbing expanded bodies or text selections. */
  private refreshContextInPlace(): void {
    this.updateContextStrip();
    const cards = this.listEl.querySelectorAll<HTMLElement>(".study-shelf-card");
    for (const card of cards) {
      const key = card.dataset.shelfItemKey;
      const item = this.items.find((entry) => itemKeyOf(entry) === key);
      const pinSlot = card.querySelector<HTMLElement>(".study-shelf-pin-row");
      if (item && pinSlot) {
        this.populateQuickPinRow(pinSlot, item);
      }
    }
  }

  private updateContextStrip(): void {
    const ink = getActiveInkContext();
    const node = getSelectedMapNode();
    const inquiry = getFocusedInquiryContext();
    const parts: string[] = [];
    if (ink) parts.push(t("studyAssets.shelf.contextInk", { name: ink.title }));
    if (node) parts.push(t("studyAssets.shelf.contextMap", { name: node.label }));
    if (inquiry) parts.push(t("studyAssets.shelf.contextInquiry", { name: inquiry.label }));
    if (parts.length === 0) {
      this.contextStrip.textContent = t("studyAssets.shelf.contextEmpty");
      this.contextStrip.classList.add("is-empty");
    } else {
      this.contextStrip.textContent = `${t("studyAssets.shelf.contextPrefix")}${parts.join(" · ")}`;
      this.contextStrip.classList.remove("is-empty");
    }
  }

  private renderList(): void {
    this.listEl.replaceChildren();
    if (this.items.length === 0) {
      this.listEl.append(el("p", "study-asset-muted", t("studyAssets.dialog.emptyLibrary")));
      return;
    }
    for (const item of this.items) {
      this.listEl.append(this.renderCard(item));
    }
  }

  private renderCard(item: StudyAssetLibraryItem): HTMLElement {
    const key = itemKeyOf(item);
    const card = el("article", "study-asset-card study-shelf-card");
    card.dataset.shelfItemKey = key;
    card.dataset.assetKind = item.kind;
    if (item.assetId) card.dataset.assetId = item.assetId;

    const top = el("div", "study-asset-card-top");
    top.append(
      el("span", `study-asset-kind-badge is-${item.kind}`, kindBadgeText(item.kind)),
      el("span", "study-asset-pill-subtle", item.authorAttribution),
    );
    if (!item.promoted) {
      top.append(el("span", "study-asset-pill-subtle", t("studyAssets.badge.unpromoted")));
    } else if (item.activeLinkCount > 0) {
      top.append(
        el("span", "study-asset-pill-subtle", t("studyAssets.shelf.linkCount", { count: item.activeLinkCount })),
      );
    } else {
      top.append(el("span", "study-asset-pill-subtle", t("studyAssets.shelf.notLinkedYet")));
    }

    const title = el("div", "study-asset-card-title", item.title);
    card.append(top, title);

    if (item.summary.trim() && item.summary.trim() !== item.title.trim()) {
      card.append(el("p", "study-asset-card-summary", item.summary));
    }

    let bodyEl: HTMLDivElement | null = null;
    const isExpanded = this.expandedKeys.has(key);
    if (item.kind === "dialogue_excerpt" && item.markdownCopy) {
      bodyEl = el("div", "study-asset-card-body study-shelf-card-body markdown-body");
      bodyEl.hidden = !isExpanded;
      if (isExpanded) {
        bodyEl.innerHTML = markdownRenderer().render(item.markdownCopy);
      }
      card.append(bodyEl);
    }

    const actions = el("div", "study-asset-card-actions");

    if (item.kind === "dialogue_excerpt" && bodyEl && item.markdownCopy) {
      let rendered = isExpanded;
      const toggleBtn = el(
        "button",
        "secondary-button",
        isExpanded ? t("studyAssets.shelf.collapse") : t("studyAssets.shelf.expand"),
      );
      toggleBtn.type = "button";
      toggleBtn.onclick = () => {
        if (!bodyEl) return;
        const nextOpen = bodyEl.hidden;
        if (nextOpen && !rendered) {
          bodyEl.innerHTML = markdownRenderer().render(item.markdownCopy ?? "");
          rendered = true;
        }
        bodyEl.hidden = !nextOpen;
        if (nextOpen) this.expandedKeys.add(key);
        else this.expandedKeys.delete(key);
        toggleBtn.textContent = nextOpen ? t("studyAssets.shelf.collapse") : t("studyAssets.shelf.expand");
      };
      actions.append(toggleBtn);

      const copyBtn = el("button", "secondary-button", t("studyAssets.shelf.copySelectionOrAll"));
      copyBtn.type = "button";
      copyBtn.title = t("studyAssets.shelf.copySelectionHint");
      copyBtn.addEventListener("mousedown", (event) => event.preventDefault());
      copyBtn.onclick = () => {
        const picked = extractSelectionFromElement(bodyEl);
        const text = picked?.text ?? (item.markdownCopy ?? "").trim();
        if (!text) return;
        void copyTextToClipboard(text).then((ok) => {
          if (!ok) return;
          this.options.onToast(
            picked?.isSelection ? t("studyAssets.toast.copiedSelection") : t("studyAssets.toast.copiedExcerpt"),
            "success",
          );
          copyBtn.textContent = t("studyAssets.action.copied");
          window.setTimeout(() => {
            copyBtn.textContent = t("studyAssets.shelf.copySelectionOrAll");
          }, 1300);
        });
      };
      actions.append(copyBtn);

      const insertBtn = el("button", "secondary-button study-shelf-insert-btn", t("studyAssets.shelf.insertReceipt"));
      insertBtn.type = "button";
      insertBtn.title = t("studyAssets.shelf.insertReceiptTitle");
      insertBtn.addEventListener("mousedown", (event) => event.preventDefault());
      insertBtn.onclick = () => {
        const picked = extractSelectionFromElement(bodyEl);
        const text = picked?.text ?? (item.markdownCopy ?? "").trim();
        if (!text) return;
        eventBus.emit("insert-study-asset-into-receipt", {
          text,
          assetId: item.assetId ?? null,
          title: item.title,
          isSelection: Boolean(picked?.isSelection),
        });
      };
      actions.append(insertBtn);
    } else if (item.externalRefId) {
      const replayBtn = el("button", "secondary-button", t("studyAssets.action.replay"));
      replayBtn.type = "button";
      replayBtn.onclick = () => {
        replayBtn.disabled = true;
        const refId = item.externalRefId!;
        const invId = getActiveInvestigationId();
        const work =
          item.kind === "sketch"
            ? readMathSketch(refId, invId).then((sketch) => openPiLabSketch(sketch))
            : readMathScene(refId, invId).then((scene) => openPiLab(scene));
        void work
          .catch((error) => {
            this.options.onToast(
              t("studyAssets.toast.visualLoadFailed", { error: errorMessage(error) }),
              "error",
            );
          })
          .finally(() => {
            replayBtn.disabled = false;
          });
      };
      actions.append(replayBtn);
    }

    if (item.dialogueSource) {
      const src = item.dialogueSource;
      const jumpBtn = el("button", "secondary-button", t("studyAssets.action.jumpDialogue"));
      jumpBtn.type = "button";
      jumpBtn.disabled = item.sourceStatus === "missing";
      if (item.sourceStatus === "missing") {
        jumpBtn.title = t("studyAssets.status.sourceMissing");
      }
      jumpBtn.onclick = () => {
        eventBus.emit("jump-to-dialogue-round", {
          sessionId: src.session_id,
          threadId: src.thread_id,
          roundId: src.round_id,
          sourceStatus: item.sourceStatus,
        });
      };
      actions.append(jumpBtn);
    }

    card.append(actions);

    const pinRow = el("div", "study-asset-card-actions study-shelf-pin-row");
    this.populateQuickPinRow(pinRow, item);
    card.append(pinRow);
    return card;
  }

  private populateQuickPinRow(pinRow: HTMLElement, item: StudyAssetLibraryItem): void {
    pinRow.replaceChildren();
    const ink = getActiveInkContext();
    const node = getSelectedMapNode();
    const inquiry = getFocusedInquiryContext();

    if (ink) {
      const selCount = ink.selectedStrokeIds.length;
      const label =
        selCount > 0
          ? t("studyAssets.shelf.quickPinInkSel", { count: selCount })
          : t("studyAssets.shelf.quickPinInk");
      const btn = el("button", "secondary-button study-shelf-pin-btn", label);
      btn.type = "button";
      btn.dataset.pinKind = "ink_note";
      btn.title = t("studyAssets.shelf.contextInk", { name: ink.title });
      btn.onclick = () => {
        const anchor: StudyAssetHostAnchor = {
          page_id: ink.currentPageId,
          captured_head_seq: selCount > 0 ? ink.headSeq : null,
          stroke_ids: selCount > 0 ? [...ink.selectedStrokeIds] : [],
          bbox: selCount > 0 ? ink.selectionBbox : null,
        };
        this.quickPin(btn, item, "ink_note", ink.documentId, ink.title, anchor);
      };
      pinRow.append(btn);
    }

    if (node) {
      const btn = el("button", "secondary-button study-shelf-pin-btn", t("studyAssets.shelf.quickPinMap"));
      btn.type = "button";
      btn.dataset.pinKind = "map_object";
      btn.title = t("studyAssets.shelf.contextMap", { name: node.label });
      btn.onclick = () => {
        const anchor: StudyAssetHostAnchor | null = node.revision ? { object_revision: node.revision } : null;
        this.quickPin(btn, item, "map_object", node.objectId, node.label, anchor);
      };
      pinRow.append(btn);
    }

    if (inquiry) {
      const btn = el("button", "secondary-button study-shelf-pin-btn", t("studyAssets.shelf.quickPinInquiry"));
      btn.type = "button";
      btn.dataset.pinKind = "inquiry";
      btn.title = t("studyAssets.shelf.contextInquiry", { name: inquiry.label });
      btn.onclick = () => {
        this.quickPin(btn, item, "inquiry", inquiry.inquiryId, inquiry.label, null);
      };
      pinRow.append(btn);
    }

    pinRow.hidden = pinRow.childElementCount === 0;
  }

  private quickPin(
    button: HTMLButtonElement,
    item: StudyAssetLibraryItem,
    hostKind: StudyAssetHostKind,
    hostId: string,
    targetLabel: string,
    hostAnchor: StudyAssetHostAnchor | null,
  ): void {
    button.disabled = true;
    void attachStudyAsset({
      request_id: createStudyAssetRequestId(),
      asset_id: item.assetId ?? null,
      kind: item.kind,
      external_ref_id: item.externalRefId ?? null,
      target: {
        host_kind: hostKind,
        host_id: hostId,
        reader_note: "",
        host_anchor: hostAnchor,
      },
    })
      .then((receipt) => {
        this.options.onToast(
          receipt.replayed
            ? t("studyAssets.toast.replayed")
            : t("studyAssets.toast.quickPinned", { target: targetLabel }),
          "success",
        );
      })
      .catch((error) => {
        this.options.onToast(errorMessage(error), "error");
      })
      .finally(() => {
        button.disabled = false;
      });
  }
}
