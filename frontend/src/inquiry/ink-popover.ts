/**
 * Lightweight popover opened from the Ink workspace (`#ink-link-bar`) so a
 * learner can either:
 * 1. Create a new question (top-level or sub-inquiry up to 3 levels) anchored
 *    to the current ink document (`InquiryAnchor::InkNote`), OR
 * 2. Attach / detach the current ink document on any existing inquiry without
 *    leaving the canvas.
 */
import { eventBus } from "../core/events";
import { errorMessage } from "../core/ipc";
import { t } from "../i18n";
import {
  INQUIRY_MODES, createInquiry, listInquiries, updateInquiry,
  type Inquiry, type InquiryMode, type InquiryView,
} from "./api";
import { MAX_INQUIRY_DEPTH, depthOf, modeLabel, questionText } from "./model";

export interface AskFromInkOptions {
  x: number;
  y: number;
  documentId: string;
  defaultParentId?: string | null;
  onCreated?: (inquiry: Inquiry) => void;
  onChanged?: () => void;
  toast?: (message: string, kind: "success" | "error") => void;
}

let activePopover: { root: HTMLElement; close: () => void } | null = null;

function closeActive(): void {
  activePopover?.close();
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className = "", text = ""): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text) node.textContent = text;
  return node;
}

function clampPopoverPosition(root: HTMLElement, x: number, y: number): void {
  const margin = 12;
  const maxX = Math.max(margin, window.innerWidth - root.offsetWidth - margin);
  const maxY = Math.max(margin, window.innerHeight - root.offsetHeight - margin);
  root.style.left = `${Math.max(margin, Math.min(x, maxX))}px`;
  root.style.top = `${Math.max(margin, Math.min(y, maxY))}px`;
}

function shortLabel(text: string, max = 38): string {
  const flat = text.replace(/\s+/g, " ").trim();
  return flat.length > max ? `${flat.slice(0, max)}…` : flat;
}

function isAnchoredTo(inquiry: InquiryView, documentId: string): boolean {
  return inquiry.anchors.some(anchor => anchor.kind === "ink_note" && anchor.document_id === documentId);
}

export function openAskFromInkPopover(options: AskFromInkOptions): void {
  closeActive();
  const root = el("div", "ink-link-popover ink-ask-inquiry-popover");
  root.setAttribute("role", "dialog");
  root.setAttribute("aria-label", t("inquiry.fromInk.title"));

  const heading = el("h3", "", t("inquiry.fromInk.title"));

  // Two-mode tab switcher: create new vs link existing inquiry.
  const tabs = el("div", "ink-popover-tabs");
  tabs.setAttribute("role", "tablist");
  const createTab = el("button", "ink-popover-tab is-active", t("inquiry.fromInk.tabCreate"));
  createTab.type = "button";
  createTab.setAttribute("role", "tab");
  createTab.setAttribute("aria-selected", "true");
  const linkTab = el("button", "ink-popover-tab", t("inquiry.fromInk.tabLink"));
  linkTab.type = "button";
  linkTab.setAttribute("role", "tab");
  linkTab.setAttribute("aria-selected", "false");
  tabs.append(createTab, linkTab);

  // --- Pane 1: Create new inquiry ---
  const createPane = el("div", "ink-link-fields");
  const text = el("textarea");
  text.rows = 3;
  text.placeholder = t("inquiry.fromInk.placeholder");
  text.setAttribute("aria-label", t("inquiry.fromInk.title"));

  const modeRow = el("label", "", t("inquiry.field.mode"));
  const modeSelect = el("select");
  for (const mode of INQUIRY_MODES) modeSelect.add(new Option(modeLabel(mode), mode));
  modeSelect.value = "unblock";
  modeRow.append(modeSelect);

  const parentRow = el("label", "", t("inquiry.fromInk.parent"));
  const parentSelect = el("select");
  parentSelect.add(new Option(t("inquiry.fromInk.topLevel"), ""));
  parentRow.append(parentSelect);

  const focusLabel = el("label", "ink-check");
  const focusCheck = el("input");
  focusCheck.type = "checkbox";
  focusCheck.checked = true;
  focusLabel.append(focusCheck, document.createTextNode(` ${t("inquiry.fromInk.focusAfter")}`));

  const submit = el("button", "primary-button", t("inquiry.fromInk.submit"));
  submit.type = "button";
  submit.disabled = true;
  const cancelCreate = el("button", "secondary-button", t("route.cancel"));
  cancelCreate.type = "button";
  const createActions = el("div", "ink-link-actions");
  createActions.append(submit, cancelCreate);
  createPane.append(text, modeRow, parentRow, focusLabel, createActions);

  // --- Pane 2: Link / unlink existing inquiries ---
  const linkPane = el("div", "ink-link-fields");
  linkPane.hidden = true;
  const search = el("input");
  search.type = "search";
  search.placeholder = t("inquiry.fromInk.searchExisting");
  search.setAttribute("aria-label", t("inquiry.fromInk.searchExisting"));
  const list = el("div", "ink-link-candidates");
  list.setAttribute("role", "listbox");
  list.setAttribute("aria-label", t("inquiry.fromInk.tabLink"));
  const closeLink = el("button", "secondary-button", t("route.cancel"));
  closeLink.type = "button";
  const linkActions = el("div", "ink-link-actions");
  linkActions.append(closeLink);
  linkPane.append(search, list, linkActions);

  const status = el("p", "ink-link-message");
  status.setAttribute("role", "status");

  root.append(heading, tabs, createPane, linkPane, status);
  document.body.append(root);
  clampPopoverPosition(root, options.x, options.y);

  const onOutside = (event: MouseEvent) => {
    if (!root.contains(event.target as Node)) close();
  };
  const onKey = (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      close();
    }
  };
  const close = () => {
    document.removeEventListener("mousedown", onOutside, true);
    document.removeEventListener("keydown", onKey, true);
    root.remove();
    if (activePopover?.root === root) activePopover = null;
  };
  activePopover = { root, close };
  cancelCreate.onclick = close;
  closeLink.onclick = close;
  setTimeout(() => {
    if (activePopover?.root !== root) return;
    document.addEventListener("mousedown", onOutside, true);
    document.addEventListener("keydown", onKey, true);
  }, 0);

  let mode: "create" | "link" = "create";
  let loaded = false;
  let loadedInquiries: InquiryView[] = [];
  const busyIds = new Set<string>();

  const setMode = (next: "create" | "link") => {
    mode = next;
    const isCreate = mode === "create";
    createPane.hidden = !isCreate;
    linkPane.hidden = isCreate;
    createTab.classList.toggle("is-active", isCreate);
    createTab.setAttribute("aria-selected", String(isCreate));
    linkTab.classList.toggle("is-active", !isCreate);
    linkTab.setAttribute("aria-selected", String(!isCreate));
    status.textContent = "";
    clampPopoverPosition(root, options.x, options.y);
    if (isCreate) text.focus();
    else { renderExistingList(); search.focus(); }
  };
  createTab.onclick = () => setMode("create");
  linkTab.onclick = () => setMode("link");

  const renderExistingList = () => {
    list.replaceChildren();
    if (!loaded) {
      list.append(el("p", "ink-related-meta", t("route.pending")));
      return;
    }
    const query = search.value.trim().toLowerCase();
    const candidates = loadedInquiries.filter(item => {
      const linked = isAnchoredTo(item, options.documentId);
      if (!linked && (item.status === "dropped" || item.status === "dormant")) return false;
      if (!query) return true;
      return questionText(item).toLowerCase().includes(query)
        || item.text.toLowerCase().includes(query);
    });
    if (candidates.length === 0) {
      list.append(el("p", "ink-related-meta", t("inquiry.fromInk.noExisting")));
      return;
    }
    for (const item of candidates) {
      const linked = isAnchoredTo(item, options.documentId);
      const depth = depthOf(loadedInquiries, item);
      const prefix = depth === 0 ? "" : depth === 1 ? "↳ " : "↳↳ ";
      const row = el("button", `ink-link-candidate ink-inquiry-pick-row${linked ? " is-linked" : ""}`);
      row.type = "button";
      row.setAttribute("role", "option");
      row.setAttribute("aria-selected", String(linked));
      row.dataset.inquiryId = item.inquiry_id;
      row.disabled = busyIds.has(item.inquiry_id);
      row.title = questionText(item);
      row.append(
        el("span", "", `${prefix}${shortLabel(questionText(item), 34)}`),
        el("span", "ink-inquiry-pick-badge", linked ? t("inquiry.fromInk.linkedBadge") : t("inquiry.fromInk.linkAction")),
      );
      row.onclick = () => void toggleLinkExisting(item);
      list.append(row);
    }
  };

  const toggleLinkExisting = async (item: InquiryView) => {
    if (busyIds.has(item.inquiry_id)) return;
    busyIds.add(item.inquiry_id);
    status.textContent = "";
    renderExistingList();
    const wasLinked = isAnchoredTo(item, options.documentId);
    const nextAnchors = wasLinked
      ? item.anchors.filter(a => !(a.kind === "ink_note" && a.document_id === options.documentId))
      : [...item.anchors, { kind: "ink_note" as const, document_id: options.documentId }];
    try {
      const updated = await updateInquiry({ inquiry_id: item.inquiry_id, anchors: nextAnchors }, null);
      item.anchors = updated.anchors;
      eventBus.emit("inquiries-changed", { source: "ink" });
      options.onChanged?.();
      options.toast?.(
        wasLinked ? t("inquiry.fromInk.unlinkedToast") : t("inquiry.fromInk.linkedToast"),
        "success",
      );
    } catch (error) {
      status.textContent = errorMessage(error);
    } finally {
      busyIds.delete(item.inquiry_id);
      if (activePopover?.root === root) renderExistingList();
    }
  };

  search.addEventListener("input", renderExistingList);

  void listInquiries(null).then(board => {
    if (activePopover?.root !== root) return;
    loaded = true;
    loadedInquiries = board.inquiries;
    for (const item of loadedInquiries) {
      const d = depthOf(loadedInquiries, item);
      if (d >= MAX_INQUIRY_DEPTH) continue;
      const prefix = d > 0 ? "↳ " : "";
      parentSelect.add(new Option(
        `${prefix}${t("inquiry.fromInk.subOf", { parent: shortLabel(questionText(item)) })}`,
        item.inquiry_id,
      ));
    }
    if (options.defaultParentId) {
      const candidate = loadedInquiries.find(i => i.inquiry_id === options.defaultParentId);
      if (candidate) {
        const attachId = depthOf(loadedInquiries, candidate) >= MAX_INQUIRY_DEPTH
          ? (candidate.parent_id ?? "")
          : candidate.inquiry_id;
        if ([...parentSelect.options].some(opt => opt.value === attachId)) {
          parentSelect.value = attachId;
        }
        modeSelect.value = candidate.mode;
      }
    }
    if (mode === "link") renderExistingList();
    clampPopoverPosition(root, options.x, options.y);
  }).catch(() => {
    loaded = true;
    if (mode === "link") renderExistingList();
  });

  text.addEventListener("input", () => {
    submit.disabled = !text.value.trim();
  });

  const doSubmit = async () => {
    const body = text.value.trim();
    if (!body) return;
    submit.disabled = true;
    status.textContent = "";
    try {
      const parentId = parentSelect.value || null;
      const created = await createInquiry({
        text: body,
        mode: modeSelect.value as InquiryMode,
        parent_id: parentId,
        anchors: [{ kind: "ink_note", document_id: options.documentId }],
      }, null);
      eventBus.emit("inquiries-changed", {
        focusInquiryId: focusCheck.checked ? created.inquiry_id : null,
        source: "ink",
      });
      options.toast?.(t("inquiry.fromInk.createdToast"), "success");
      options.onCreated?.(created);
      options.onChanged?.();
      close();
    } catch (error) {
      status.textContent = errorMessage(error);
      submit.disabled = false;
    }
  };

  submit.onclick = () => void doSubmit();
  text.addEventListener("keydown", event => {
    if (event.key === "Enter" && (event.metaKey || event.ctrlKey) && !event.isComposing) {
      event.preventDefault();
      void doSubmit();
    }
  });
  text.focus();
}
