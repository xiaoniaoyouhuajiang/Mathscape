/**
 * Lightweight popover opened from the Ink workspace (`#ink-link-bar`) so a
 * learner can capture a sudden question while writing without leaving the canvas,
 * attach it under an existing inquiry (up to 3 levels), and anchor it to the
 * current ink document (`InquiryAnchor::InkNote`).
 */
import { eventBus } from "../core/events";
import { errorMessage } from "../core/ipc";
import { t } from "../i18n";
import {
  INQUIRY_MODES, createInquiry, listInquiries,
  type Inquiry, type InquiryMode, type InquiryView,
} from "./api";
import { MAX_INQUIRY_DEPTH, depthOf, modeLabel, questionText } from "./model";

export interface AskFromInkOptions {
  x: number;
  y: number;
  documentId: string;
  defaultParentId?: string | null;
  onCreated?: (inquiry: Inquiry) => void;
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

export function openAskFromInkPopover(options: AskFromInkOptions): void {
  closeActive();
  const root = el("div", "ink-link-popover ink-ask-inquiry-popover");
  root.setAttribute("role", "dialog");
  root.setAttribute("aria-label", t("inquiry.fromInk.title"));

  const heading = el("h3", "", t("inquiry.fromInk.title"));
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

  const status = el("p", "ink-link-message");
  status.setAttribute("role", "status");

  const submit = el("button", "primary-button", t("inquiry.fromInk.submit"));
  submit.type = "button";
  submit.disabled = true;
  const cancel = el("button", "secondary-button", t("route.cancel"));
  cancel.type = "button";

  const actions = el("div", "ink-link-actions");
  actions.append(submit, cancel);

  root.append(heading, text, modeRow, parentRow, focusLabel, status, actions);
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
  cancel.onclick = close;
  setTimeout(() => {
    if (activePopover?.root !== root) return;
    document.addEventListener("mousedown", onOutside, true);
    document.addEventListener("keydown", onKey, true);
  }, 0);

  let loadedInquiries: InquiryView[] = [];
  void listInquiries(null).then(board => {
    if (activePopover?.root !== root) return;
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
    clampPopoverPosition(root, options.x, options.y);
  }).catch(() => { /* Keep top-level option available even if board fails to load. */ });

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
      });
      options.toast?.(t("inquiry.fromInk.createdToast"), "success");
      options.onCreated?.(created);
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
