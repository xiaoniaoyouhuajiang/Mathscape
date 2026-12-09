/**
 * 「我的问题」: the user's own learning questions and the exploration records
 * that serve none yet (docs/proposals/inquiry-anchored-learning-map-v0.1.md
 * §2). Only the user writes here; agents read inquiries and cite them in
 * `propose_changes.serves`.
 */
import { textElement } from "../core/dom";
import { errorMessage } from "../core/ipc";
import { t } from "../i18n";
import {
  INQUIRY_MODES, SETTABLE_STATUSES, attachChangeSet, createInquiry, detachChangeSet, listInquiries, updateInquiry,
  type InquiryBoard, type InquiryMode, type InquiryStatus, type InquiryView,
} from "./api";
import { modeLabel, questionText, statusLabel } from "./model";
import "./inquiry.css";

type Toast = (message: string, kind: "success" | "error") => void;

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, className = "", text = "") => textElement(tag, className, text);

function button(label: string, onClick: () => void, className = ""): HTMLButtonElement {
  const node = el("button", `sandbox-btn ${className}`.trim(), label);
  node.type = "button";
  node.onclick = onClick;
  return node;
}

function select<T extends string>(values: T[], current: T | null, label: (value: T) => string): HTMLSelectElement {
  const node = el("select", "inquiry-select");
  for (const value of values) {
    const option = el("option", "", label(value));
    option.value = value;
    option.selected = value === current;
    node.append(option);
  }
  return node;
}

/** Opens the inquiry board for `investigationId` (a sandbox session) or the window's workspace. */
export function openInquiryPanel(investigationId: string | null, toast: Toast): InquiryPanel {
  const panel = new InquiryPanel(investigationId, toast);
  panel.open();
  return panel;
}

export class InquiryPanel {
  private readonly overlay = el("div", "settings-overlay inquiry-overlay");
  private readonly body = el("div", "inquiry-body");
  private board: InquiryBoard | null = null;
  private busy = false;

  constructor(private readonly investigationId: string | null, private readonly toast: Toast) {}

  open(): void {
    const dialog = el("section", "settings-dialog inquiry-dialog");
    dialog.setAttribute("role", "dialog");
    dialog.setAttribute("aria-modal", "true");
    dialog.setAttribute("aria-label", t("inquiry.panel.title"));
    const header = el("header", "settings-header");
    const heading = el("div");
    heading.append(el("h2", "", t("inquiry.panel.title")), el("p", "", t("inquiry.panel.intro")));
    const close = el("button", "settings-close", "×");
    close.type = "button";
    close.setAttribute("aria-label", t("inquiry.panel.close"));
    close.onclick = () => this.close();
    header.append(heading, close);
    dialog.append(header, this.body);
    this.overlay.append(dialog);
    this.overlay.addEventListener("click", event => { if (event.target === this.overlay) this.close(); });
    document.body.append(this.overlay);
    void this.reload();
  }

  close(): void {
    this.overlay.remove();
  }

  private async run(work: () => Promise<unknown>): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    try {
      await work();
      await this.reload();
    } catch (error) {
      this.toast(errorMessage(error), "error");
    } finally {
      this.busy = false;
    }
  }

  async reload(): Promise<void> {
    try {
      this.board = await listInquiries(this.investigationId);
    } catch (error) {
      this.body.replaceChildren(el("p", "review-stale", errorMessage(error)));
      return;
    }
    this.render();
  }

  private render(): void {
    const board = this.board!;
    this.body.replaceChildren(this.newForm(), ...this.inquiryList(board), ...this.explorationList(board));
  }

  private newForm(): HTMLElement {
    const form = el("section", "inquiry-new");
    const text = el("textarea", "inquiry-text");
    text.rows = 3;
    text.placeholder = t("inquiry.new.placeholder");
    const mode = select<InquiryMode>(INQUIRY_MODES, "unblock", modeLabel);
    const add = button(t("inquiry.new.add"), () => {
      const value = text.value.trim();
      if (!value) return;
      void this.run(() => createInquiry({ text: value, mode: mode.value as InquiryMode }, this.investigationId));
    }, "sandbox-btn-primary");
    const row = el("div", "inquiry-row");
    row.append(el("span", "inquiry-label", t("inquiry.field.mode")), mode, add);
    form.append(el("h3", "", t("inquiry.new.heading")), text, row, el("p", "review-note", t("inquiry.mode.hint")));
    return form;
  }

  private inquiryList(board: InquiryBoard): HTMLElement[] {
    if (board.inquiries.length === 0) return [el("p", "review-empty", t("inquiry.list.empty"))];
    return [el("h3", "", t("inquiry.list.heading", { count: board.inquiries.length })), ...board.inquiries.map(inquiry => this.inquiryCard(inquiry))];
  }

  private inquiryCard(inquiry: InquiryView): HTMLElement {
    const card = el("article", `inquiry-card status-${inquiry.status}`);
    card.dataset.inquiryId = inquiry.inquiry_id;
    card.append(el("p", "inquiry-question", inquiry.text));
    if (inquiry.refined_text) card.append(el("p", "inquiry-refined", t("inquiry.field.refined", { text: inquiry.refined_text })));
    const mode = select<InquiryMode>(INQUIRY_MODES, inquiry.mode, modeLabel);
    mode.onchange = () => void this.run(() => updateInquiry({ inquiry_id: inquiry.inquiry_id, mode: mode.value as InquiryMode }, this.investigationId));
    const statuses: InquiryStatus[] = SETTABLE_STATUSES.includes(inquiry.status) ? SETTABLE_STATUSES : [inquiry.status, ...SETTABLE_STATUSES];
    const status = select<InquiryStatus>(statuses, inquiry.status, statusLabel);
    status.onchange = () => void this.run(() => updateInquiry({ inquiry_id: inquiry.inquiry_id, status: status.value as InquiryStatus }, this.investigationId));
    const refine = button(t("inquiry.action.refine"), () => {
      const next = window.prompt(t("inquiry.action.refinePrompt"), inquiry.refined_text ?? "");
      if (next === null) return;
      void this.run(() => updateInquiry({ inquiry_id: inquiry.inquiry_id, refined_text: next.trim() || null }, this.investigationId));
    }, "sandbox-btn-quiet");
    const row = el("div", "inquiry-row");
    row.append(el("span", "inquiry-label", t("inquiry.field.mode")), mode, el("span", "inquiry-label", t("inquiry.field.status")), status, refine);
    card.append(row);
    if (inquiry.mode_history.length > 1) {
      card.append(el("p", "review-item-meta", t("inquiry.field.modeHistory", { modes: inquiry.mode_history.map(change => modeLabel(change.mode)).join(" → ") })));
    }
    const serving = el("ul", "inquiry-serving");
    for (const changeSet of inquiry.serving) {
      const item = el("li", "", `${changeSet.title || changeSet.changeSetId}${changeSet.state ? ` · ${changeSet.state}` : ""}`);
      if (changeSet.origin === "user") {
        item.append(button(t("inquiry.action.detach"), () => void this.run(() => detachChangeSet(changeSet.changeSetId, inquiry.inquiry_id, this.investigationId)), "sandbox-btn-quiet"));
      }
      serving.append(item);
    }
    card.append(el("p", "inquiry-label", inquiry.serving.length > 0 ? t("inquiry.field.serving", { count: inquiry.serving.length }) : t("inquiry.field.servingNone")));
    if (inquiry.serving.length > 0) card.append(serving);
    return card;
  }

  private explorationList(board: InquiryBoard): HTMLElement[] {
    if (board.explorations.length === 0) return [];
    const open = board.inquiries.filter(inquiry => inquiry.status !== "dropped");
    const section = el("section", "inquiry-explorations");
    section.append(el("h3", "", t("inquiry.explorations.heading", { count: board.explorations.length })), el("p", "review-note", t("inquiry.explorations.hint")));
    for (const exploration of board.explorations) {
      const row = el("article", "inquiry-exploration");
      row.dataset.changeSetId = exploration.changeSetId;
      row.append(el("p", "inquiry-question", exploration.title || exploration.note || exploration.changeSetId));
      if (exploration.state) row.append(el("span", "review-item-meta", exploration.state));
      if (open.length > 0) {
        const target = el("select", "inquiry-select");
        for (const inquiry of open) {
          const option = el("option", "", questionText(inquiry).slice(0, 60));
          option.value = inquiry.inquiry_id;
          target.append(option);
        }
        row.append(target, button(t("inquiry.action.attach"), () => void this.run(() => attachChangeSet(exploration.changeSetId, target.value, this.investigationId))));
      }
      section.append(row);
    }
    return [section];
  }
}
