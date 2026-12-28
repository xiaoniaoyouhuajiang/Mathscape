/**
 * Shared Batch 4A dialogs:
 * 1. `openPromoteStudyAssetDialog` — invoked from Xiao-Pi dialogue selection,
 *    message footer, Sketch card, or Math Scene card to save a signed study
 *    asset and attach it to 0, 1, or N hosts (Ink note + page/selection,
 *    Math Map nodes, My Questions) with stable `request_id` idempotency.
 * 2. `openAttachLibraryAssetDialog` — invoked from Ink「本稿参考」drawer or
 *    Map Inspector「学习参考」section to search saved excerpts + workspace
 *    sketches/scenes and pin one to the current host with a custom note.
 */
import { errorMessage } from "../core/ipc";
import { t } from "../i18n/core";
import { listInkDocuments, openInkDocument } from "../ink/persistence";
import { listInquiries } from "../inquiry/api";
import { questionText } from "../inquiry/model";
import { markdownRenderer } from "../reader/markdown";
import {
  attachStudyAsset,
  createOrAttachStudyAsset,
  createStudyAssetRequestId,
  getActiveInkContext,
  getActiveInvestigationId,
  getMapNodeOptions,
  listStudyAssetLibrary,
  suggestAssetTitle,
  type ActiveInkAttachContext,
  type StudyAssetAttachTarget,
  type StudyAssetDialogueSource,
  type StudyAssetHostAnchor,
  type StudyAssetHostKind,
  type StudyAssetKind,
  type StudyAssetLibraryItem,
} from "./api";
import { kindBadgeText } from "./preview-modal";
import "./study-assets.css";

export interface PromoteStudyAssetOptions {
  kind: StudyAssetKind;
  markdownCopy?: string | null;
  externalRefId?: string | null;
  initialTitle?: string;
  initialSummary?: string;
  dialogueSource?: StudyAssetDialogueSource | null;
  onToast: (message: string, tone?: "success" | "error") => void;
  onSaved?: () => void;
}

export interface AttachLibraryAssetOptions {
  hostKind: StudyAssetHostKind;
  hostId: string;
  hostLabel: string;
  defaultAnchor?: StudyAssetHostAnchor | null;
  activeInkSelection?: {
    pageId: string;
    headSeq: number;
    strokeIds: string[];
    bbox: { min_x: number; min_y: number; max_x: number; max_y: number } | null;
  } | null;
  onToast: (message: string, tone?: "success" | "error") => void;
  onAttached?: () => void;
}

let activeDialog: HTMLElement | null = null;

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

export function closeStudyAssetDialog(): void {
  if (activeDialog) {
    activeDialog.remove();
    activeDialog = null;
  }
}

export function openPromoteStudyAssetDialog(options: PromoteStudyAssetOptions): void {
  closeStudyAssetDialog();
  // Stable request_id for this dialog instance: retrying never creates duplicates.
  const requestId = createStudyAssetRequestId();
  const activeInk: ActiveInkAttachContext | null = getActiveInkContext();

  const backdrop = el("div", "study-asset-modal-backdrop");
  backdrop.setAttribute("role", "dialog");
  backdrop.setAttribute("aria-modal", "true");
  backdrop.dataset.studyAssetDialog = "promote";

  const card = el("div", "study-asset-modal study-asset-promote-modal");

  const header = el("header", "study-asset-modal-header");
  const titleWrap = el("div", "study-asset-modal-title-wrap");
  const badges = el("div", "study-asset-badges");
  badges.append(
    el("span", `study-asset-kind-badge is-${options.kind}`, kindBadgeText(options.kind)),
    el("span", "study-asset-epistemic-badge", t("studyAssets.badge.scaffold")),
  );
  titleWrap.append(badges, el("h3", "study-asset-modal-title", t("studyAssets.dialog.promoteTitle")));

  const closeBtn = el("button", "secondary-button", t("studyAssets.action.cancel"));
  closeBtn.type = "button";
  const close = () => {
    document.removeEventListener("keydown", onKeyDown);
    closeStudyAssetDialog();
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
  body.append(el("p", "study-asset-hint", t("studyAssets.dialog.promoteHint")));

  // Preview block
  if (options.kind === "dialogue_excerpt" && options.markdownCopy) {
    const preview = el("div", "study-asset-excerpt-preview markdown-body");
    preview.innerHTML = markdownRenderer().render(options.markdownCopy);
    body.append(preview);
  } else if (options.initialSummary) {
    body.append(el("p", "study-asset-visual-summary", options.initialSummary));
  }

  // Title + custom reader note
  const titleLabel = el("label", "study-asset-field-label", t("studyAssets.dialog.titleLabel"));
  const titleInput = el("input", "study-asset-input");
  titleInput.type = "text";
  titleInput.maxLength = 120;
  titleInput.placeholder = t("studyAssets.dialog.titlePlaceholder");
  titleInput.value =
    options.initialTitle?.trim() ||
    suggestAssetTitle(options.markdownCopy ?? "", kindBadgeText(options.kind));
  titleLabel.append(titleInput);

  const noteLabel = el("label", "study-asset-field-label", t("studyAssets.dialog.noteLabel"));
  const noteInput = el("textarea", "study-asset-textarea");
  noteInput.rows = 2;
  noteInput.placeholder = t("studyAssets.dialog.notePlaceholder");
  noteLabel.append(noteInput);

  body.append(titleLabel, noteLabel);

  // Target selection block
  const targetsHeading = el("div", "study-asset-section-heading", t("studyAssets.dialog.targetsHeading"));
  body.append(targetsHeading);

  // 1. Ink Note target
  const inkSection = el("section", "study-asset-target-box");
  const inkToggleLabel = el("label", "study-asset-check-row");
  const inkCheckbox = el("input");
  inkCheckbox.type = "checkbox";
  inkCheckbox.checked = Boolean(activeInk);
  inkToggleLabel.append(inkCheckbox, el("strong", "", t("studyAssets.dialog.inkSection")));
  inkSection.append(inkToggleLabel);

  const inkControls = el("div", "study-asset-ink-controls");
  const inkSelect = el("select", "study-asset-select");
  inkSelect.setAttribute("aria-label", t("studyAssets.dialog.inkSection"));
  const pageSelect = el("select", "study-asset-select");
  pageSelect.setAttribute("aria-label", t("studyAssets.dialog.inkPageLabel"));

  const selectionRow = el("label", "study-asset-check-row study-asset-selection-opt");
  const includeSelectionCheckbox = el("input");
  includeSelectionCheckbox.type = "checkbox";
  const selectionLabelText = el("span", "");
  selectionRow.append(includeSelectionCheckbox, selectionLabelText);
  selectionRow.hidden = true;

  const selectionHint = el("p", "study-asset-muted", t("studyAssets.dialog.inkSelectionHint"));
  selectionHint.hidden = true;

  const inkEmpty = el("p", "study-asset-muted", t("studyAssets.dialog.noWritableInk"));
  inkEmpty.hidden = true;
  inkControls.append(inkSelect, pageSelect, selectionRow, selectionHint, inkEmpty);
  inkSection.append(inkControls);
  body.append(inkSection);

  const syncSelectionOption = () => {
    const matchesActive =
      Boolean(activeInk) &&
      inkSelect.value === activeInk!.documentId &&
      pageSelect.value === activeInk!.currentPageId &&
      activeInk!.selectedStrokeIds.length > 0;
    selectionRow.hidden = !matchesActive;
    selectionHint.hidden = matchesActive || !inkSelect.value || inkSelect.hidden;
    if (matchesActive) {
      selectionLabelText.textContent = t("studyAssets.dialog.inkIncludeSelection", {
        count: activeInk!.selectedStrokeIds.length,
      });
      includeSelectionCheckbox.checked = true;
    } else {
      includeSelectionCheckbox.checked = false;
    }
  };

  const loadPagesForNote = async (docId: string) => {
    pageSelect.replaceChildren();
    if (!docId) {
      syncSelectionOption();
      return;
    }
    if (activeInk && activeInk.documentId === docId && activeInk.pages.length > 0) {
      for (const page of activeInk.pages) {
        pageSelect.add(
          new Option(t("studyAssets.dialog.inkPageOption", { index: page.index + 1 }), page.id),
        );
      }
      pageSelect.value = activeInk.currentPageId;
      syncSelectionOption();
      return;
    }
    try {
      const opened = await openInkDocument(docId);
      const pages = opened?.document.pages ?? [];
      pages.forEach((page, idx) => {
        pageSelect.add(new Option(t("studyAssets.dialog.inkPageOption", { index: idx + 1 }), page.id));
      });
      if (pages.length > 0) pageSelect.value = pages[0].id;
    } catch {
      pageSelect.add(new Option(t("studyAssets.dialog.inkPageOption", { index: 1 }), "page-1"));
    }
    syncSelectionOption();
  };

  inkSelect.onchange = () => {
    if (inkSelect.value) inkCheckbox.checked = true;
    void loadPagesForNote(inkSelect.value);
    updateSummary();
  };
  pageSelect.onchange = () => syncSelectionOption();
  inkCheckbox.onchange = () => updateSummary();

  void listInkDocuments()
    .then((docs) => {
      if (!inkSelect.isConnected) return;
      const writable = docs.filter((doc) => doc.lifecycle !== "trashed");
      inkSelect.replaceChildren();
      if (writable.length === 0) {
        inkCheckbox.checked = false;
        inkCheckbox.disabled = true;
        inkSelect.hidden = true;
        pageSelect.hidden = true;
        inkEmpty.hidden = false;
        updateSummary();
        return;
      }
      inkSelect.add(new Option(t("studyAssets.dialog.inkSelectPlaceholder"), ""));
      for (const doc of writable) {
        inkSelect.add(new Option(doc.title, doc.document_id));
      }
      if (activeInk && writable.some((d) => d.document_id === activeInk.documentId)) {
        inkSelect.value = activeInk.documentId;
        inkCheckbox.checked = true;
        void loadPagesForNote(activeInk.documentId);
      } else {
        inkSelect.value = writable[0].document_id;
        void loadPagesForNote(writable[0].document_id);
      }
      updateSummary();
    })
    .catch(() => {
      inkCheckbox.checked = false;
      inkCheckbox.disabled = true;
      inkSelect.hidden = true;
      pageSelect.hidden = true;
      inkEmpty.hidden = false;
      updateSummary();
    });

  // 2. Map Object multi-select
  const mapSection = el("section", "study-asset-target-box");
  mapSection.append(el("strong", "study-asset-box-title", t("studyAssets.dialog.mapSection")));
  const mapSearch = el("input", "study-asset-input study-asset-input-sm");
  mapSearch.type = "search";
  mapSearch.placeholder = t("studyAssets.dialog.mapSearchPlaceholder");
  const mapList = el("div", "study-asset-map-list");
  mapSection.append(mapSearch, mapList);
  body.append(mapSection);

  const allNodes = getMapNodeOptions();
  const selectedMapIds = new Set<string>();
  const renderMapList = () => {
    const q = mapSearch.value.trim().toLowerCase();
    const filtered = allNodes
      .filter((node) => !q || node.label.toLowerCase().includes(q) || node.kind.toLowerCase().includes(q))
      .slice(0, 40);
    mapList.replaceChildren();
    if (filtered.length === 0) {
      mapList.append(el("p", "study-asset-muted", t("studyAssets.dialog.emptyMapMatches")));
      return;
    }
    for (const node of filtered) {
      const row = el("label", "study-asset-map-row");
      const cb = el("input");
      cb.type = "checkbox";
      cb.checked = selectedMapIds.has(node.objectId);
      cb.onchange = () => {
        if (cb.checked) selectedMapIds.add(node.objectId);
        else selectedMapIds.delete(node.objectId);
        updateSummary();
      };
      row.append(
        cb,
        el("span", "study-asset-map-label", node.label),
        el("span", "study-asset-map-kind", node.kind),
      );
      mapList.append(row);
    }
  };
  mapSearch.oninput = renderMapList;
  renderMapList();

  // 3. Optional Inquiry attachment
  const inqSection = el("section", "study-asset-target-box");
  inqSection.append(el("strong", "study-asset-box-title", t("studyAssets.dialog.inquirySection")));
  const inqSelect = el("select", "study-asset-select");
  inqSelect.setAttribute("aria-label", t("studyAssets.dialog.inquirySection"));
  inqSelect.add(new Option(t("studyAssets.dialog.inquiryNone"), ""));
  inqSelect.onchange = () => updateSummary();
  inqSection.append(inqSelect);
  body.append(inqSection);

  void listInquiries(getActiveInvestigationId())
    .then((board) => {
      if (!inqSelect.isConnected) return;
      for (const view of board.inquiries) {
        const label = questionText(view);
        inqSelect.add(new Option(label.length > 52 ? `${label.slice(0, 51)}…` : label, view.inquiry_id));
      }
    })
    .catch(() => { /* Optional inquiry target */ });

  // Footer
  const footer = el("footer", "study-asset-modal-footer");
  const summaryNote = el("span", "study-asset-footer-summary");
  const footerActions = el("div", "study-asset-modal-actions");
  const cancelFooterBtn = el("button", "secondary-button", t("studyAssets.action.cancel"));
  cancelFooterBtn.type = "button";
  cancelFooterBtn.onclick = close;
  const submitBtn = el("button", "primary-button", t("studyAssets.action.confirmAttach"));
  submitBtn.type = "button";
  footerActions.append(cancelFooterBtn, submitBtn);
  footer.append(summaryNote, footerActions);

  const countTargets = (): number => {
    let count = selectedMapIds.size;
    if (inkCheckbox.checked && inkSelect.value) count += 1;
    if (inqSelect.value) count += 1;
    return count;
  };
  const updateSummary = () => {
    const count = countTargets();
    summaryNote.textContent =
      count > 0
        ? t("studyAssets.dialog.selectedCount", { count })
        : t("studyAssets.dialog.libraryOnlyNote");
  };
  updateSummary();

  submitBtn.onclick = () => {
    const title = titleInput.value.trim() || kindBadgeText(options.kind);
    const readerNote = noteInput.value.trim();
    const targets: StudyAssetAttachTarget[] = [];

    if (inkCheckbox.checked && inkSelect.value) {
      const pageId = pageSelect.value || null;
      const useSel =
        includeSelectionCheckbox.checked &&
        Boolean(activeInk) &&
        inkSelect.value === activeInk!.documentId &&
        pageId === activeInk!.currentPageId &&
        activeInk!.selectedStrokeIds.length > 0;
      const anchor: StudyAssetHostAnchor = {
        page_id: pageId,
        captured_head_seq: useSel ? activeInk!.headSeq : null,
        stroke_ids: useSel ? [...activeInk!.selectedStrokeIds] : [],
        bbox: useSel ? activeInk!.selectionBbox : null,
      };
      targets.push({
        host_kind: "ink_note",
        host_id: inkSelect.value,
        reader_note: readerNote,
        host_anchor: anchor,
      });
    }

    for (const objectId of selectedMapIds) {
      const node = allNodes.find((n) => n.objectId === objectId);
      targets.push({
        host_kind: "map_object",
        host_id: objectId,
        reader_note: readerNote,
        host_anchor: node?.revision ? { object_revision: node.revision } : null,
      });
    }

    if (inqSelect.value) {
      targets.push({
        host_kind: "inquiry",
        host_id: inqSelect.value,
        reader_note: readerNote,
        host_anchor: null,
      });
    }

    submitBtn.disabled = true;
    submitBtn.textContent = t("studyAssets.dialog.saving");
    void createOrAttachStudyAsset({
      request_id: requestId,
      kind: options.kind,
      title,
      summary: options.initialSummary ?? "",
      author_attribution: "",
      markdown_copy: options.markdownCopy ?? null,
      external_ref_id: options.externalRefId ?? null,
      dialogue_source: options.dialogueSource ?? null,
      targets,
    })
      .then((receipt) => {
        if (receipt.replayed) {
          options.onToast(t("studyAssets.toast.replayed"), "success");
        } else if (receipt.links.length > 0) {
          options.onToast(t("studyAssets.toast.saved", { count: receipt.links.length }), "success");
        } else {
          options.onToast(t("studyAssets.toast.savedLibraryOnly"), "success");
        }
        options.onSaved?.();
        close();
      })
      .catch((error) => {
        options.onToast(errorMessage(error), "error");
        submitBtn.disabled = false;
        submitBtn.textContent = t("studyAssets.action.confirmAttach");
      });
  };

  card.append(header, body, footer);
  backdrop.append(card);
  document.body.append(backdrop);
  activeDialog = backdrop;
  titleInput.focus();
  titleInput.select();
}

export function openAttachLibraryAssetDialog(options: AttachLibraryAssetOptions): void {
  closeStudyAssetDialog();
  const requestId = createStudyAssetRequestId();

  const backdrop = el("div", "study-asset-modal-backdrop");
  backdrop.setAttribute("role", "dialog");
  backdrop.setAttribute("aria-modal", "true");
  backdrop.dataset.studyAssetDialog = "library";

  const card = el("div", "study-asset-modal study-asset-library-modal");

  const header = el("header", "study-asset-modal-header");
  const titleWrap = el("div", "study-asset-modal-title-wrap");
  titleWrap.append(
    el("h3", "study-asset-modal-title", `${t("studyAssets.dialog.libraryTitle")} · ${options.hostLabel}`),
  );
  const closeBtn = el("button", "secondary-button", t("studyAssets.action.cancel"));
  closeBtn.type = "button";
  const close = () => {
    document.removeEventListener("keydown", onKeyDown);
    closeStudyAssetDialog();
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
  body.append(el("p", "study-asset-hint", t("studyAssets.dialog.libraryHint")));

  // Filter tabs + search box
  const filterRow = el("div", "study-asset-filter-row");
  let activeKind: StudyAssetKind | null = null;
  const filterDefs: Array<{ kind: StudyAssetKind | null; label: string }> = [
    { kind: null, label: t("studyAssets.dialog.filterAll") },
    { kind: "dialogue_excerpt", label: t("studyAssets.badge.excerpt") },
    { kind: "sketch", label: t("studyAssets.badge.sketch") },
    { kind: "math_scene", label: t("studyAssets.badge.scene") },
  ];
  const filterButtons: HTMLButtonElement[] = [];
  for (const def of filterDefs) {
    const btn = el("button", `study-asset-filter-btn${def.kind === null ? " is-active" : ""}`, def.label);
    btn.type = "button";
    btn.onclick = () => {
      activeKind = def.kind;
      filterButtons.forEach((b, idx) => b.classList.toggle("is-active", filterDefs[idx].kind === activeKind));
      void refresh();
    };
    filterButtons.push(btn);
    filterRow.append(btn);
  }

  const searchInput = el("input", "study-asset-input study-asset-input-sm");
  searchInput.type = "search";
  searchInput.placeholder = t("studyAssets.dialog.librarySearchPlaceholder");

  const listEl = el("div", "study-asset-library-list");
  body.append(filterRow, searchInput, listEl);

  const noteLabel = el("label", "study-asset-field-label", t("studyAssets.dialog.noteLabel"));
  const noteInput = el("textarea", "study-asset-textarea");
  noteInput.rows = 2;
  noteInput.placeholder = t("studyAssets.dialog.notePlaceholder");
  noteLabel.append(noteInput);
  body.append(noteLabel);

  const includeSelRow = el("label", "study-asset-check-row study-asset-selection-opt");
  const includeSelCb = el("input");
  includeSelCb.type = "checkbox";
  if (options.hostKind === "ink_note" && options.activeInkSelection && options.activeInkSelection.strokeIds.length > 0) {
    includeSelCb.checked = true;
    includeSelRow.append(
      includeSelCb,
      el("span", "", t("studyAssets.dialog.inkIncludeSelection", { count: options.activeInkSelection.strokeIds.length })),
    );
    body.append(includeSelRow);
  }

  let selected: StudyAssetLibraryItem | null = null;
  let loadToken = 0;

  const footer = el("footer", "study-asset-modal-footer");
  const footerActions = el("div", "study-asset-modal-actions");
  const cancelBtn = el("button", "secondary-button", t("studyAssets.action.cancel"));
  cancelBtn.type = "button";
  cancelBtn.onclick = close;
  const attachBtn = el("button", "primary-button", t("studyAssets.action.confirmPick"));
  attachBtn.type = "button";
  attachBtn.disabled = true;
  footerActions.append(cancelBtn, attachBtn);
  footer.append(el("span", "study-asset-footer-summary", t("studyAssets.badge.scaffold")), footerActions);

  const renderItems = (items: StudyAssetLibraryItem[]) => {
    listEl.replaceChildren();
    if (items.length === 0) {
      listEl.append(el("p", "study-asset-muted", t("studyAssets.dialog.emptyLibrary")));
      selected = null;
      attachBtn.disabled = true;
      return;
    }
    for (const item of items) {
      const key = item.assetId ?? `${item.kind}:${item.externalRefId ?? ""}`;
      const selectedKey = selected
        ? (selected.assetId ?? `${selected.kind}:${selected.externalRefId ?? ""}`)
        : null;
      const row = el("button", `study-asset-library-row${key === selectedKey ? " is-selected" : ""}`);
      row.type = "button";
      const top = el("div", "study-asset-library-row-top");
      top.append(
        el("span", `study-asset-kind-badge is-${item.kind}`, kindBadgeText(item.kind)),
        el("strong", "study-asset-library-row-title", item.title),
      );
      if (!item.promoted) {
        top.append(el("span", "study-asset-pill-subtle", t("studyAssets.badge.unpromoted")));
      } else if (item.activeLinkCount > 0) {
        top.append(
          el("span", "study-asset-pill-subtle", t("studyAssets.status.otherLinks", { count: item.activeLinkCount })),
        );
      }
      const summary = el("p", "study-asset-library-row-summary", item.summary);
      row.append(top, summary);
      row.onclick = () => {
        selected = item;
        attachBtn.disabled = false;
        listEl.querySelectorAll(".study-asset-library-row").forEach((n) => n.classList.remove("is-selected"));
        row.classList.add("is-selected");
      };
      listEl.append(row);
    }
  };

  const refresh = async () => {
    const token = ++loadToken;
    try {
      const items = await listStudyAssetLibrary(searchInput.value.trim() || null, activeKind);
      if (token !== loadToken || !listEl.isConnected) return;
      renderItems(items);
    } catch (error) {
      if (token !== loadToken || !listEl.isConnected) return;
      listEl.replaceChildren(el("p", "study-asset-notice is-warn", errorMessage(error)));
    }
  };

  searchInput.oninput = () => void refresh();
  void refresh();

  attachBtn.onclick = () => {
    if (!selected) return;
    attachBtn.disabled = true;
    attachBtn.textContent = t("studyAssets.dialog.saving");
    let hostAnchor = options.defaultAnchor ?? null;
    if (
      options.hostKind === "ink_note" &&
      options.activeInkSelection &&
      includeSelCb.checked &&
      options.activeInkSelection.strokeIds.length > 0
    ) {
      hostAnchor = {
        page_id: options.activeInkSelection.pageId,
        captured_head_seq: options.activeInkSelection.headSeq,
        stroke_ids: [...options.activeInkSelection.strokeIds],
        bbox: options.activeInkSelection.bbox,
      };
    }
    void attachStudyAsset({
      request_id: requestId,
      asset_id: selected.assetId ?? null,
      kind: selected.kind,
      external_ref_id: selected.externalRefId ?? null,
      target: {
        host_kind: options.hostKind,
        host_id: options.hostId,
        reader_note: noteInput.value.trim(),
        host_anchor: hostAnchor,
      },
    })
      .then((receipt) => {
        options.onToast(
          receipt.replayed ? t("studyAssets.toast.replayed") : t("studyAssets.toast.attached"),
          "success",
        );
        options.onAttached?.();
        close();
      })
      .catch((error) => {
        options.onToast(errorMessage(error), "error");
        attachBtn.disabled = false;
        attachBtn.textContent = t("studyAssets.action.confirmPick");
      });
  };

  card.append(header, body, footer);
  backdrop.append(card);
  document.body.append(backdrop);
  activeDialog = backdrop;
  searchInput.focus();
}
