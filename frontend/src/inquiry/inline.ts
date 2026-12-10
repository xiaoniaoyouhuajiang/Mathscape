/**
 * 「我的问题」 inline in the dialogue dock (learner layer,
 * docs/proposals/inquiry-anchored-learning-map-v0.1.md §2).
 *
 * - `panel` sits right under the dock toolbar and expands / collapses with a
 *   height transition (~220 ms; instant under 减少动效), pushing the log down.
 * - `capsule` sits right above the composer: the focused question (summary +
 *   main mode). Clicking it reopens the panel to switch; × clears the focus.
 *   The dialogue sends the focused inquiry id with every message, so the
 *   Agent gets it as turn context.
 * - Keyboard: Esc collapses (focus returns to the toolbar button), Enter in
 *   the text box records the question (Shift+Enter: new line).
 *
 * Only the user writes inquiries; agents read them with `inquiry.list`.
 */
import { textElement } from "../core/dom";
import { errorMessage } from "../core/ipc";
import { t } from "../i18n";
import {
  INQUIRY_MODES, SETTABLE_STATUSES, attachChangeSet, createInquiry, listInquiries, updateInquiry,
  type InquiryBoard, type InquiryMode, type InquiryStatus, type InquiryView,
} from "./api";
import { modeLabel, questionText, statusLabel } from "./model";
import "./inline.css";

type Toast = (message: string, kind: "success" | "error") => void;

const FOCUS_KEY = "mathscape:inquiry-focus:";
const SUMMARY_CHARS = 42;

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, className = "", text = "") => textElement(tag, className, text);

function button(label: string, className: string, onClick: () => void): HTMLButtonElement {
  const node = el("button", className, label);
  node.type = "button";
  node.onclick = onClick;
  return node;
}

/** Pill segmented control (no native select). */
function segmented<T extends string>(
  values: T[], current: T, label: (value: T) => string, onPick: (value: T) => void, ariaLabel: string,
): HTMLElement {
  const group = el("div", "inquiry-segmented");
  group.setAttribute("role", "radiogroup");
  group.setAttribute("aria-label", ariaLabel);
  const pills = values.map(value => {
    const pill = button(label(value), "inquiry-pill", () => pick(value));
    pill.setAttribute("role", "radio");
    pill.dataset.value = value;
    return pill;
  });
  const pick = (value: T) => {
    for (const pill of pills) {
      const on = pill.dataset.value === value;
      pill.classList.toggle("is-selected", on);
      pill.setAttribute("aria-checked", String(on));
      pill.tabIndex = on ? 0 : -1;
    }
    onPick(value);
  };
  group.addEventListener("keydown", event => {
    if (event.key !== "ArrowRight" && event.key !== "ArrowLeft") return;
    const index = pills.findIndex(pill => pill.classList.contains("is-selected"));
    const next = pills[(index + (event.key === "ArrowRight" ? 1 : pills.length - 1)) % pills.length];
    event.preventDefault();
    next.click();
    next.focus();
  });
  for (const pill of pills) {
    const on = pill.dataset.value === current;
    pill.classList.toggle("is-selected", on);
    pill.setAttribute("aria-checked", String(on));
    pill.tabIndex = on ? 0 : -1;
  }
  group.append(...pills);
  return group;
}

const summary = (text: string) => (text.length > SUMMARY_CHARS ? `${text.slice(0, SUMMARY_CHARS)}…` : text);

export class InquiryDock {
  /** Collapsible region; mount it between the dock header and body. */
  readonly panel = el("section", "inquiry-inline");
  /** Focus capsule; mount it right above the composer input. */
  readonly capsule = el("div", "inquiry-focus-slot");
  private readonly inner = el("div", "inquiry-inline-inner");
  private investigationId: string | null = null;
  private board: InquiryBoard | null = null;
  private focused: string | null = null;
  private mode: InquiryMode = "unblock";
  private expandedId: string | null = null;
  private showExplorations = false;
  private busy = false;

  constructor(
    private readonly toggleButton: HTMLButtonElement,
    private readonly toast: Toast,
    private readonly returnFocus: () => void,
  ) {
    this.panel.id = "sandbox-inquiry-panel";
    this.panel.setAttribute("aria-label", t("inquiry.panel.title"));
    this.panel.append(this.inner);
    this.setOpen(false);
    this.toggleButton.setAttribute("aria-controls", this.panel.id);
    this.panel.addEventListener("keydown", event => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        this.collapse(true);
      }
    });
    this.renderCapsule(false);
  }

  get isOpen(): boolean {
    return this.panel.classList.contains("is-open");
  }

  /** The inquiry the next message is about, if the user focused one. */
  focusedInquiryId(): string | null {
    return this.focused;
  }

  /** Binds the dock's sandbox session; restores that session's focus. */
  setInvestigation(investigationId: string | null): void {
    if (investigationId === this.investigationId) return;
    this.investigationId = investigationId;
    this.board = null;
    this.focused = investigationId ? localStorage.getItem(FOCUS_KEY + investigationId) : null;
    this.collapse(false);
    this.renderCapsule(false);
    if (investigationId) void this.reload();
  }

  toggle(): void {
    if (this.isOpen) this.collapse(true);
    else void this.expand();
  }

  async expand(): Promise<void> {
    if (!this.investigationId) return;
    this.setOpen(true);
    this.render();
    await this.reload();
    this.inner.querySelector<HTMLTextAreaElement>(".inquiry-inline-text")?.focus();
  }

  collapse(returnFocus: boolean): void {
    if (!this.isOpen) return;
    this.setOpen(false);
    if (returnFocus) this.returnFocus();
  }

  private setOpen(open: boolean): void {
    this.panel.classList.toggle("is-open", open);
    this.panel.toggleAttribute("inert", !open);
    this.panel.setAttribute("aria-hidden", String(!open));
    this.toggleButton.setAttribute("aria-expanded", String(open));
    this.toggleButton.classList.toggle("is-active", open);
  }

  private async reload(): Promise<void> {
    const investigation = this.investigationId;
    try {
      const board = await listInquiries(investigation);
      if (investigation !== this.investigationId) return;
      this.board = board;
    } catch (error) {
      this.toast(errorMessage(error), "error");
      return;
    }
    if (this.focused && !this.board.inquiries.some(item => item.inquiry_id === this.focused)) this.setFocus(null, false);
    this.render();
    this.renderCapsule(false);
  }

  private async run(work: () => Promise<unknown>): Promise<boolean> {
    if (this.busy) return false;
    this.busy = true;
    try {
      await work();
      await this.reload();
      return true;
    } catch (error) {
      this.toast(errorMessage(error), "error");
      return false;
    } finally {
      this.busy = false;
    }
  }

  private setFocus(inquiryId: string | null, pulse: boolean): void {
    this.focused = inquiryId;
    if (this.investigationId) {
      if (inquiryId) localStorage.setItem(FOCUS_KEY + this.investigationId, inquiryId);
      else localStorage.removeItem(FOCUS_KEY + this.investigationId);
    }
    this.renderCapsule(pulse);
    if (this.isOpen) this.render();
  }

  private focusedView(): InquiryView | null {
    return this.board?.inquiries.find(item => item.inquiry_id === this.focused) ?? null;
  }

  private renderCapsule(pulse: boolean): void {
    const view = this.focusedView();
    this.capsule.classList.toggle("is-visible", view !== null);
    if (!view) {
      this.capsule.replaceChildren();
      return;
    }
    const capsule = el("div", "inquiry-focus-capsule");
    capsule.setAttribute("role", "group");
    capsule.setAttribute("aria-label", t("inquiry.focus.label"));
    const main = button("", "inquiry-focus-main", () => void this.expand());
    main.title = t("inquiry.focus.switch");
    main.append(
      el("span", "inquiry-focus-eyebrow", t("inquiry.focus.eyebrow")),
      el("span", "inquiry-focus-text", summary(questionText(view))),
      el("span", `inquiry-mode-chip mode-${view.mode}`, modeLabel(view.mode)),
    );
    const clear = button("×", "inquiry-focus-clear", () => this.setFocus(null, false));
    clear.setAttribute("aria-label", t("inquiry.focus.clear"));
    clear.title = t("inquiry.focus.clear");
    capsule.append(main, clear);
    this.capsule.replaceChildren(el("div", "inquiry-focus-inner"));
    this.capsule.firstElementChild!.append(capsule);
    if (pulse) {
      capsule.classList.add("is-pulsing");
      capsule.addEventListener("animationend", () => capsule.classList.remove("is-pulsing"), { once: true });
    }
  }

  private render(): void {
    const board = this.board;
    const content = el("div", "inquiry-inline-content");
    content.append(this.newForm());
    if (board) {
      content.append(this.questionList(board));
      if (board.explorations.length > 0) content.append(this.explorationList(board));
    }
    this.inner.replaceChildren(content);
  }

  private newForm(): HTMLElement {
    const form = el("div", "inquiry-inline-form");
    const text = el("textarea", "sandbox-input inquiry-inline-text");
    text.rows = 2;
    text.placeholder = t("inquiry.new.placeholder");
    text.setAttribute("aria-label", t("inquiry.new.heading"));
    const submit = async () => {
      const value = text.value.trim();
      if (!value || !this.investigationId) return;
      let created: string | null = null;
      const ok = await this.run(async () => {
        created = (await createInquiry({ text: value, mode: this.mode }, this.investigationId)).inquiry_id;
      });
      if (!ok || !created) return;
      text.value = "";
      this.collapse(true);
      this.setFocus(created, true);
    };
    text.addEventListener("keydown", event => {
      if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
        event.preventDefault();
        void submit();
      }
    });
    const row = el("div", "inquiry-inline-row");
    row.append(
      segmented<InquiryMode>(INQUIRY_MODES, this.mode, modeLabel, value => { this.mode = value; }, t("inquiry.field.mode")),
      el("span", "inquiry-inline-spacer"),
      button(t("inquiry.new.add"), "sandbox-btn sandbox-btn-primary", () => void submit()),
    );
    form.append(el("div", "inquiry-inline-heading", t("inquiry.new.heading")), text, row,
      el("p", "inquiry-inline-hint", t("inquiry.mode.hint")));
    return form;
  }

  private questionList(board: InquiryBoard): HTMLElement {
    const section = el("div", "inquiry-inline-list");
    if (board.inquiries.length === 0) {
      section.append(el("p", "inquiry-inline-hint", t("inquiry.list.empty")));
      return section;
    }
    section.append(el("div", "inquiry-inline-heading", t("inquiry.list.heading", { count: board.inquiries.length })));
    for (const inquiry of [...board.inquiries].reverse()) section.append(this.questionRow(inquiry));
    return section;
  }

  private questionRow(inquiry: InquiryView): HTMLElement {
    const row = el("div", `inquiry-row status-${inquiry.status}`);
    row.dataset.inquiryId = inquiry.inquiry_id;
    const focused = inquiry.inquiry_id === this.focused;
    row.classList.toggle("is-focused", focused);
    const main = button("", "inquiry-row-main", () => {
      this.setFocus(focused ? null : inquiry.inquiry_id, !focused);
      if (!focused) this.collapse(true);
    });
    main.title = focused ? t("inquiry.focus.clear") : t("inquiry.focus.pick");
    main.setAttribute("aria-pressed", String(focused));
    main.append(
      el("span", "inquiry-row-text", questionText(inquiry)),
      el("span", `inquiry-mode-chip mode-${inquiry.mode}`, modeLabel(inquiry.mode)),
      el("span", "inquiry-row-meta", `${statusLabel(inquiry.status)} · ${t("inquiry.field.servingShort", { count: inquiry.serving.length })}`),
    );
    const open = this.expandedId === inquiry.inquiry_id;
    const more = button("⋯", "inquiry-row-more", () => {
      this.expandedId = open ? null : inquiry.inquiry_id;
      this.render();
    });
    more.setAttribute("aria-expanded", String(open));
    more.setAttribute("aria-label", t("inquiry.action.details"));
    row.append(main, more);
    if (open) row.append(this.questionDetails(inquiry));
    return row;
  }

  private questionDetails(inquiry: InquiryView): HTMLElement {
    const details = el("div", "inquiry-row-details");
    if (inquiry.refined_text && inquiry.refined_text !== inquiry.text) {
      details.append(el("p", "inquiry-inline-hint", t("inquiry.field.original", { text: inquiry.text })));
    }
    const statuses: InquiryStatus[] = SETTABLE_STATUSES.includes(inquiry.status) ? SETTABLE_STATUSES : [inquiry.status, ...SETTABLE_STATUSES];
    details.append(
      this.labelled(t("inquiry.field.mode"), segmented<InquiryMode>(INQUIRY_MODES, inquiry.mode, modeLabel,
        value => { if (value !== inquiry.mode) void this.run(() => updateInquiry({ inquiry_id: inquiry.inquiry_id, mode: value }, this.investigationId)); },
        t("inquiry.field.mode"))),
      this.labelled(t("inquiry.field.status"), segmented<InquiryStatus>(statuses, inquiry.status, statusLabel,
        value => { if (value !== inquiry.status) void this.run(() => updateInquiry({ inquiry_id: inquiry.inquiry_id, status: value }, this.investigationId)); },
        t("inquiry.field.status"))),
    );
    const refined = el("input", "sandbox-input inquiry-inline-refined");
    refined.value = inquiry.refined_text ?? "";
    refined.placeholder = t("inquiry.action.refinePrompt");
    refined.setAttribute("aria-label", t("inquiry.action.refine"));
    const save = () => {
      const next = refined.value.trim() || null;
      if (next === (inquiry.refined_text ?? null)) return;
      void this.run(() => updateInquiry({ inquiry_id: inquiry.inquiry_id, refined_text: next }, this.investigationId));
    };
    refined.addEventListener("keydown", event => {
      if (event.key === "Enter" && !event.isComposing) { event.preventDefault(); save(); }
    });
    details.append(this.labelled(t("inquiry.action.refine"), refined, button(t("inquiry.action.save"), "sandbox-btn sandbox-btn-quiet", save)));
    if (inquiry.mode_history.length > 1) {
      details.append(el("p", "inquiry-inline-hint", t("inquiry.field.modeHistory", { modes: inquiry.mode_history.map(change => modeLabel(change.mode)).join(" → ") })));
    }
    if (inquiry.serving.length > 0) {
      const list = el("ul", "inquiry-serving");
      for (const changeSet of inquiry.serving) {
        list.append(el("li", "", `${changeSet.title || changeSet.changeSetId}${changeSet.state ? ` · ${changeSet.state}` : ""}`));
      }
      details.append(list);
    }
    return details;
  }

  private labelled(label: string, ...controls: HTMLElement[]): HTMLElement {
    const row = el("div", "inquiry-inline-row");
    row.append(el("span", "inquiry-inline-label", label), ...controls);
    return row;
  }

  private explorationList(board: InquiryBoard): HTMLElement {
    const section = el("div", "inquiry-inline-explorations");
    const head = button(t("inquiry.explorations.heading", { count: board.explorations.length }), "inquiry-inline-disclosure",
      () => { this.showExplorations = !this.showExplorations; this.render(); });
    head.setAttribute("aria-expanded", String(this.showExplorations));
    section.append(head);
    if (!this.showExplorations) return section;
    const focused = this.focusedView();
    section.append(el("p", "inquiry-inline-hint", focused ? t("inquiry.explorations.hintFocused") : t("inquiry.explorations.hintNoFocus")));
    for (const exploration of board.explorations) {
      const row = el("div", "inquiry-exploration");
      row.dataset.changeSetId = exploration.changeSetId;
      row.append(el("span", "inquiry-row-text", exploration.title || exploration.note || exploration.changeSetId));
      const attach = button(t("inquiry.action.attachFocused"), "sandbox-btn sandbox-btn-quiet", () => {
        if (focused) void this.run(() => attachChangeSet(exploration.changeSetId, focused.inquiry_id, this.investigationId));
      });
      attach.disabled = !focused;
      row.append(attach);
      section.append(row);
    }
    return section;
  }
}
