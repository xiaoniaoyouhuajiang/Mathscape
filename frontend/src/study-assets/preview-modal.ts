/**
 * Lightweight single-instance preview & visual replay modal for study assets
 * (Batch 4A): renders signed Markdown/KaTeX/tables or lazy-loads persisted
 * `sketch` / `math_scene` visualizers with editable context-specific notes,
 * cross-session dialogue jump, unlink, and explicit copy deletion.
 */
import { eventBus } from "../core/events";
import { errorMessage } from "../core/ipc";
import { t } from "../i18n/core";
import { readMathScene, readMathSketch } from "../inquiry/api";
import { markdownRenderer } from "../reader/markdown";
import { copyTextToClipboard } from "../reader/markdown-copy";
import { openPiLab, openPiLabSketch } from "../sandbox/pi-lab";
import { renderMathScenePlayer } from "../sandbox/scene-card";
import { renderSketchCard } from "../sandbox/sketch-card";
import {
  createStudyAssetRequestId,
  deleteStudyAsset,
  getActiveInvestigationId,
  unlinkStudyAsset,
  updateStudyAssetLink,
  type ResolvedStudyAssetLink,
  type StudyAssetKind,
} from "./api";
import "./study-assets.css";

export interface StudyAssetPreviewOptions {
  item: ResolvedStudyAssetLink;
  onToast: (message: string, tone?: "success" | "error") => void;
  onChanged?: () => void;
  onLocateSelection?: (item: ResolvedStudyAssetLink) => void;
}

let activeModal: HTMLElement | null = null;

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

export function kindBadgeText(kind: StudyAssetKind): string {
  switch (kind) {
    case "dialogue_excerpt":
      return t("studyAssets.badge.excerpt");
    case "sketch":
      return t("studyAssets.badge.sketch");
    case "math_scene":
      return t("studyAssets.badge.scene");
  }
}

export function closeStudyAssetPreview(): void {
  if (activeModal) {
    activeModal.remove();
    activeModal = null;
  }
}

export function openStudyAssetPreview(options: StudyAssetPreviewOptions): void {
  closeStudyAssetPreview();
  let current = options.item;

  const backdrop = el("div", "study-asset-modal-backdrop");
  backdrop.setAttribute("role", "dialog");
  backdrop.setAttribute("aria-modal", "true");
  backdrop.dataset.studyAssetPreview = current.asset.asset_id;

  const card = el("div", "study-asset-modal study-asset-preview-modal");

  const header = el("header", "study-asset-modal-header");
  const titleWrap = el("div", "study-asset-modal-title-wrap");
  const badges = el("div", "study-asset-badges");
  badges.append(
    el("span", `study-asset-kind-badge is-${current.asset.kind}`, kindBadgeText(current.asset.kind)),
    el("span", "study-asset-epistemic-badge", t("studyAssets.badge.scaffold")),
  );
  const titleEl = el("h3", "study-asset-modal-title", current.asset.title);
  titleWrap.append(badges, titleEl);

  const closeBtn = el("button", "secondary-button", t("studyAssets.action.close"));
  closeBtn.type = "button";
  const close = () => {
    document.removeEventListener("keydown", onKeyDown);
    closeStudyAssetPreview();
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      event.preventDefault();
      close();
    }
  };
  closeBtn.onclick = close;
  backdrop.addEventListener("click", (event) => {
    if (event.target === backdrop) close();
  });
  document.addEventListener("keydown", onKeyDown);
  header.append(titleWrap, closeBtn);

  const body = el("div", "study-asset-modal-body");

  // Source & anchor status banners
  if (current.asset.kind === "dialogue_excerpt" && current.sourceStatus === "changed") {
    body.append(el("p", "study-asset-notice is-warn", t("studyAssets.status.sourceChanged")));
  } else if (current.asset.kind === "dialogue_excerpt" && current.sourceStatus === "missing") {
    body.append(el("p", "study-asset-notice is-muted", t("studyAssets.status.sourceMissing")));
  }

  if (current.link.host_kind === "ink_note") {
    const pageNum = current.inkPageIndex != null ? current.inkPageIndex + 1 : 1;
    if (current.inkAnchorStatus === "selection_erased") {
      body.append(
        el("p", "study-asset-notice is-warn", t("studyAssets.status.selectionErased", { page: pageNum })),
      );
    } else if (current.inkAnchorStatus === "page_missing") {
      body.append(el("p", "study-asset-notice is-muted", t("studyAssets.status.pageMissing")));
    }
  }

  // Primary content slot (Markdown/KaTeX copy or lazy visual player)
  const contentSlot = el("div", "study-asset-preview-content");
  if (current.asset.kind === "dialogue_excerpt") {
    const prose = el("div", "study-asset-markdown markdown-body");
    prose.innerHTML = markdownRenderer().render(current.asset.markdown_copy ?? "");
    contentSlot.append(prose);
  } else if (current.asset.kind === "sketch" && current.asset.external_ref_id) {
    const loading = el("p", "study-asset-notice is-muted", current.asset.summary || "…");
    contentSlot.append(loading);
    void readMathSketch(current.asset.external_ref_id, getActiveInvestigationId())
      .then((sketch) => {
        if (!contentSlot.isConnected) return;
        contentSlot.replaceChildren(
          renderSketchCard(sketch, {
            mode: "inline",
            onOpenLab: (target) => openPiLabSketch(target),
          }),
        );
      })
      .catch((error) => {
        if (!contentSlot.isConnected) return;
        contentSlot.replaceChildren(
          el("p", "study-asset-notice is-warn", t("studyAssets.toast.visualLoadFailed", { error: errorMessage(error) })),
        );
      });
  } else if (current.asset.kind === "math_scene" && current.asset.external_ref_id) {
    const loading = el("p", "study-asset-notice is-muted", current.asset.summary || "…");
    contentSlot.append(loading);
    void readMathScene(current.asset.external_ref_id, getActiveInvestigationId())
      .then((scene) => {
        if (!contentSlot.isConnected) return;
        contentSlot.replaceChildren(
          renderMathScenePlayer(scene, {
            mode: "inline",
            onOpenLab: (target, stepIndex) => openPiLab(target, stepIndex),
          }),
        );
      })
      .catch((error) => {
        if (!contentSlot.isConnected) return;
        contentSlot.replaceChildren(
          el("p", "study-asset-notice is-warn", t("studyAssets.toast.visualLoadFailed", { error: errorMessage(error) })),
        );
      });
  }
  body.append(contentSlot);

  // Editable personal note scoped to this link
  const noteSection = el("div", "study-asset-note-editor");
  const titleLabel = el("label", "study-asset-field-label", t("studyAssets.dialog.titleLabel"));
  const titleInput = el("input", "study-asset-input");
  titleInput.type = "text";
  titleInput.maxLength = 120;
  titleInput.value = current.asset.title;
  titleLabel.append(titleInput);

  const noteLabel = el("label", "study-asset-field-label", t("studyAssets.dialog.noteLabel"));
  const noteInput = el("textarea", "study-asset-textarea");
  noteInput.rows = 2;
  noteInput.placeholder = t("studyAssets.dialog.notePlaceholder");
  noteInput.value = current.link.reader_note;
  noteLabel.append(noteInput);

  const saveNoteBtn = el("button", "secondary-button", t("studyAssets.action.saveNote"));
  saveNoteBtn.type = "button";
  saveNoteBtn.onclick = () => {
    saveNoteBtn.disabled = true;
    void updateStudyAssetLink({
      link_id: current.link.link_id,
      reader_note: noteInput.value,
      title: titleInput.value.trim() || current.asset.title,
    })
      .then((updated) => {
        current = { ...current, asset: updated.asset, link: updated.link };
        titleEl.textContent = updated.asset.title;
        options.onToast(t("studyAssets.toast.noteSaved"), "success");
        options.onChanged?.();
      })
      .catch((error) => options.onToast(errorMessage(error), "error"))
      .finally(() => {
        saveNoteBtn.disabled = false;
      });
  };
  noteSection.append(titleLabel, noteLabel, saveNoteBtn);
  body.append(noteSection);

  // Footer actions (copy, jump to dialogue, locate selection, unlink, delete copy)
  const footer = el("footer", "study-asset-modal-footer");
  const leftActions = el("div", "study-asset-modal-actions");
  const rightActions = el("div", "study-asset-modal-actions");

  if (current.asset.kind === "dialogue_excerpt" && current.asset.markdown_copy) {
    const copyBtn = el("button", "secondary-button", t("studyAssets.action.copyMarkdown"));
    copyBtn.type = "button";
    copyBtn.onclick = () => {
      void copyTextToClipboard(current.asset.markdown_copy ?? "").then((ok) => {
        if (!ok) return;
        copyBtn.textContent = t("studyAssets.action.copied");
        window.setTimeout(() => {
          copyBtn.textContent = t("studyAssets.action.copyMarkdown");
        }, 1400);
      });
    };
    leftActions.append(copyBtn);
  }

  if (current.asset.dialogue_source) {
    const src = current.asset.dialogue_source;
    const jumpBtn = el("button", "secondary-button", t("studyAssets.action.jumpDialogue"));
    jumpBtn.type = "button";
    jumpBtn.disabled = current.sourceStatus === "missing";
    if (current.sourceStatus === "missing") {
      jumpBtn.title = t("studyAssets.status.sourceMissing");
    }
    jumpBtn.onclick = () => {
      close();
      eventBus.emit("jump-to-dialogue-round", {
        sessionId: src.session_id,
        threadId: src.thread_id,
        roundId: src.round_id,
        sourceStatus: current.sourceStatus,
      });
    };
    leftActions.append(jumpBtn);
  }

  if (
    current.link.host_kind === "ink_note" &&
    options.onLocateSelection &&
    (current.inkAnchorStatus === "selection_active" || current.inkAnchorStatus === "selection_erased")
  ) {
    const locBtn = el("button", "secondary-button", t("studyAssets.action.locateSelection"));
    locBtn.type = "button";
    locBtn.onclick = () => {
      close();
      options.onLocateSelection?.(current);
    };
    leftActions.append(locBtn);
  }

  const unlinkBtn = el("button", "secondary-button", t("studyAssets.action.unlink"));
  unlinkBtn.type = "button";
  unlinkBtn.title = t("studyAssets.status.unlinkHint");
  const unlinkReqId = createStudyAssetRequestId();
  unlinkBtn.onclick = () => {
    unlinkBtn.disabled = true;
    void unlinkStudyAsset(unlinkReqId, current.link.link_id)
      .then(() => {
        options.onToast(t("studyAssets.toast.unlinked"), "success");
        options.onChanged?.();
        close();
      })
      .catch((error) => {
        options.onToast(errorMessage(error), "error");
        unlinkBtn.disabled = false;
      });
  };
  rightActions.append(unlinkBtn);

  // Explicit delete excerpt copy (with inline confirmation so shared hosts are protected)
  if (current.asset.kind === "dialogue_excerpt") {
    const deleteWrap = el("div", "study-asset-delete-wrap");
    const deleteBtn = el("button", "secondary-button is-danger", t("studyAssets.action.deleteCopy"));
    deleteBtn.type = "button";
    let armed = false;
    const deleteReqId = createStudyAssetRequestId();
    deleteBtn.onclick = () => {
      if (!armed) {
        armed = true;
        const totalLinks = current.otherActiveLinkCount + 1;
        const warnText =
          totalLinks > 1
            ? t("studyAssets.status.deleteConfirm", { count: totalLinks })
            : t("studyAssets.status.deleteConfirmSingle");
        const warn = el("p", "study-asset-notice is-warn study-asset-delete-warn", warnText);
        body.append(warn);
        deleteBtn.textContent = t("studyAssets.action.confirmDelete");
        return;
      }
      deleteBtn.disabled = true;
      void deleteStudyAsset(deleteReqId, current.asset.asset_id)
        .then(() => {
          options.onToast(t("studyAssets.toast.deleted"), "success");
          options.onChanged?.();
          close();
        })
        .catch((error) => {
          options.onToast(errorMessage(error), "error");
          deleteBtn.disabled = false;
        });
    };
    deleteWrap.append(deleteBtn);
    rightActions.append(deleteWrap);
  }

  footer.append(leftActions, rightActions);
  card.append(header, body, footer);
  backdrop.append(card);
  document.body.append(backdrop);
  activeModal = backdrop;
}
