/**
 * Shared compact study-asset reference card rendered inside the Ink workspace
 *「本稿参考」drawer, Map Inspector「学习参考」section, and Inquiry「学习参考」section.
 */
import { eventBus } from "../core/events";
import { errorMessage } from "../core/ipc";
import { t } from "../i18n/core";
import { markdownRenderer } from "../reader/markdown";
import { extractDialogueSelectionMarkdown } from "../sandbox/formula-copy";
import {
  createStudyAssetRequestId,
  unlinkStudyAsset,
  type ResolvedStudyAssetLink,
} from "./api";
import { STUDY_LINK_DRAG_MIME } from "../ink/study-stickers";
import { kindBadgeText, openStudyAssetPreview } from "./preview-modal";

export interface RenderStudyAssetCardOptions {
  item: ResolvedStudyAssetLink;
  onToast: (message: string, tone?: "success" | "error") => void;
  onChanged?: () => void;
  onLocateSelection?: (item: ResolvedStudyAssetLink) => void;
  /** Optional Batch 4B: enable dragging from Ink drawer onto canvas and pin/unpin button. */
  draggableToCanvas?: boolean;
  onToggleCanvasPin?: (item: ResolvedStudyAssetLink) => void;
  /** Optional Inquiry-context action: insert highlighted sub-selection or full excerpt into receipt draft. */
  onInsertIntoReceipt?: (
    payload: { text: string; isSelection: boolean },
    item: ResolvedStudyAssetLink,
  ) => void;
}

/**
 * Extracts a non-collapsed user selection strictly inside `container`, restoring
 * `$...$` / `$$...$$` LaTeX source when KaTeX atoms are selected.
 */
export function extractSelectionFromElement(
  container: HTMLElement | null,
): { text: string; isSelection: boolean } | null {
  if (!container || container.hidden) return null;
  const sel = container.ownerDocument.getSelection();
  if (!sel || sel.isCollapsed || sel.rangeCount === 0) return null;
  const range = sel.getRangeAt(0);
  if (!container.contains(range.startContainer) || !container.contains(range.endContainer)) {
    return null;
  }
  const rich = extractDialogueSelectionMarkdown(range);
  if (rich && rich.trim()) return { text: rich.trim(), isSelection: true };
  const plain = range.toString().trim();
  return plain ? { text: plain, isSelection: true } : null;
}

/** Ensures native `⌘/Ctrl+C` over rendered KaTeX inside study-asset cards copies clean LaTeX source. */
export function bindStudyAssetMathCopy(container: HTMLElement): () => void {
  const onCopy = (event: ClipboardEvent): void => {
    if (event.defaultPrevented || !event.clipboardData) return;
    const target = event.target instanceof Element ? event.target : null;
    if (target?.closest("input, textarea, [contenteditable]")) return;
    const sel = container.ownerDocument.getSelection();
    if (!sel || sel.isCollapsed || sel.rangeCount !== 1) return;
    const range = sel.getRangeAt(0);
    if (!container.contains(range.startContainer) || !container.contains(range.endContainer)) return;
    const rich = extractDialogueSelectionMarkdown(range);
    if (!rich) return;
    event.clipboardData.setData("text/plain", rich);
    event.preventDefault();
  };
  container.addEventListener("copy", onCopy);
  return () => container.removeEventListener("copy", onCopy);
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

export function renderStudyAssetCard(options: RenderStudyAssetCardOptions): HTMLElement {
  const { item } = options;
  const card = el("article", "study-asset-card");
  card.dataset.assetId = item.asset.asset_id;
  card.dataset.linkId = item.link.link_id;
  card.dataset.assetKind = item.asset.kind;
  const isPinnedOnCanvas = Boolean(item.link.host_anchor?.canvas_card);
  if (options.draggableToCanvas) {
    card.draggable = true;
    card.classList.add("is-draggable-to-canvas");
    card.title = t("studyAssets.sticker.dragFromDrawerHint");
    card.addEventListener("dragstart", (event) => {
      if (!event.dataTransfer) return;
      event.dataTransfer.setData(STUDY_LINK_DRAG_MIME, item.link.link_id);
      event.dataTransfer.setData("text/plain", item.link.link_id);
      event.dataTransfer.effectAllowed = "copyMove";
      card.classList.add("is-dragging");
    });
    card.addEventListener("dragend", () => {
      card.classList.remove("is-dragging");
    });
  }

  // Top badges row
  const top = el("div", "study-asset-card-top");
  top.append(
    el("span", `study-asset-kind-badge is-${item.asset.kind}`, kindBadgeText(item.asset.kind)),
    el("span", "study-asset-pill-subtle", item.asset.author_attribution),
  );
  if (isPinnedOnCanvas) {
    top.append(el("span", "study-asset-pill-subtle is-canvas-pinned", t("studyAssets.sticker.pinnedBadge")));
  }
  if (item.link.host_kind === "ink_note" && item.inkPageIndex != null) {
    top.append(
      el("span", "study-asset-pill-subtle", t("studyAssets.status.pageOnly", { page: item.inkPageIndex + 1 })),
    );
  }
  if (item.otherActiveLinkCount > 0) {
    top.append(
      el("span", "study-asset-pill-subtle", t("studyAssets.status.otherLinks", { count: item.otherActiveLinkCount })),
    );
  }

  const title = el("div", "study-asset-card-title", item.asset.title);
  card.append(top, title);

  if (item.link.reader_note.trim()) {
    card.append(el("p", "study-asset-card-note", item.link.reader_note));
  }

  if (item.asset.summary.trim() && item.asset.summary.trim() !== item.asset.title.trim()) {
    card.append(el("p", "study-asset-card-summary", item.asset.summary));
  }

  // Live anchor & dialogue origin status lines
  if (item.link.host_kind === "ink_note") {
    const pageNum = item.inkPageIndex != null ? item.inkPageIndex + 1 : 1;
    if (item.inkAnchorStatus === "selection_active") {
      card.append(el("p", "study-asset-card-status", t("studyAssets.status.selectionActive", { page: pageNum })));
    } else if (item.inkAnchorStatus === "selection_erased") {
      card.append(
        el("p", "study-asset-card-status is-warn", t("studyAssets.status.selectionErased", { page: pageNum })),
      );
    } else if (item.inkAnchorStatus === "page_missing") {
      card.append(el("p", "study-asset-card-status is-warn", t("studyAssets.status.pageMissing")));
    }
  }

  if (item.asset.kind === "dialogue_excerpt") {
    if (item.sourceStatus === "changed") {
      card.append(el("p", "study-asset-card-status is-warn", t("studyAssets.status.sourceChanged")));
    } else if (item.sourceStatus === "missing") {
      card.append(el("p", "study-asset-card-status", t("studyAssets.status.sourceMissing")));
    }
  }

  // Inline expandable KaTeX / table copy for dialogue excerpts
  let inlineBody: HTMLDivElement | null = null;
  if (item.asset.kind === "dialogue_excerpt" && item.asset.markdown_copy) {
    inlineBody = el("div", "study-asset-card-body markdown-body");
    inlineBody.hidden = true;
    bindStudyAssetMathCopy(inlineBody);
    card.append(inlineBody);
  }

  const actions = el("div", "study-asset-card-actions");

  if (item.asset.kind === "dialogue_excerpt" && inlineBody) {
    const toggleBtn = el("button", "secondary-button", t("studyAssets.action.preview"));
    toggleBtn.type = "button";
    let rendered = false;
    toggleBtn.onclick = () => {
      if (!inlineBody) return;
      if (!rendered) {
        inlineBody.innerHTML = markdownRenderer().render(item.asset.markdown_copy ?? "");
        rendered = true;
      }
      inlineBody.hidden = !inlineBody.hidden;
    };
    actions.append(toggleBtn);

    if (options.onInsertIntoReceipt) {
      const insertBtn = el("button", "secondary-button study-asset-insert-receipt-btn", t("studyAssets.shelf.insertReceipt"));
      insertBtn.type = "button";
      insertBtn.title = t("studyAssets.shelf.insertReceiptTitle");
      insertBtn.addEventListener("mousedown", (event) => event.preventDefault());
      insertBtn.onclick = () => {
        const picked = extractSelectionFromElement(inlineBody);
        const text = picked?.text ?? (item.asset.markdown_copy ?? "").trim();
        if (!text) return;
        options.onInsertIntoReceipt?.({ text, isSelection: Boolean(picked?.isSelection) }, item);
      };
      actions.append(insertBtn);
    }
  } else {
    const replayBtn = el("button", "secondary-button", t("studyAssets.action.replay"));
    replayBtn.type = "button";
    replayBtn.onclick = () =>
      openStudyAssetPreview({
        item,
        onToast: options.onToast,
        onChanged: options.onChanged,
        onLocateSelection: options.onLocateSelection,
      });
    actions.append(replayBtn);
  }

  if (options.onToggleCanvasPin) {
    const pinBtn = el(
      "button",
      `secondary-button study-asset-canvas-pin-btn${isPinnedOnCanvas ? " is-pinned" : ""}`,
      isPinnedOnCanvas ? t("studyAssets.sticker.unpin") : t("studyAssets.sticker.pinToCanvas"),
    );
    pinBtn.type = "button";
    pinBtn.onclick = () => options.onToggleCanvasPin?.(item);
    actions.append(pinBtn);
  }

  if (
    item.link.host_kind === "ink_note" &&
    options.onLocateSelection &&
    (item.inkAnchorStatus === "selection_active" || item.inkAnchorStatus === "selection_erased")
  ) {
    const locateBtn = el("button", "secondary-button", t("studyAssets.action.locateSelection"));
    locateBtn.type = "button";
    locateBtn.onclick = () => options.onLocateSelection?.(item);
    actions.append(locateBtn);
  }

  if (item.asset.dialogue_source) {
    const src = item.asset.dialogue_source;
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

  const detailBtn = el("button", "secondary-button", t("studyAssets.action.editNote"));
  detailBtn.type = "button";
  detailBtn.onclick = () =>
    openStudyAssetPreview({
      item,
      onToast: options.onToast,
      onChanged: options.onChanged,
      onLocateSelection: options.onLocateSelection,
    });
  actions.append(detailBtn);

  const unlinkBtn = el("button", "secondary-button", t("studyAssets.action.unlink"));
  unlinkBtn.type = "button";
  unlinkBtn.title = t("studyAssets.status.unlinkHint");
  const unlinkReqId = createStudyAssetRequestId();
  unlinkBtn.onclick = () => {
    unlinkBtn.disabled = true;
    void unlinkStudyAsset(unlinkReqId, item.link.link_id)
      .then(() => {
        options.onToast(t("studyAssets.toast.unlinked"), "success");
        options.onChanged?.();
      })
      .catch((error) => {
        options.onToast(errorMessage(error), "error");
        unlinkBtn.disabled = false;
      });
  };
  actions.append(unlinkBtn);

  card.append(actions);
  return card;
}
