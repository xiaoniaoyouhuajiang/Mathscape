/**
 * Learner view: pack list, problem cards and the review player.
 *
 * It renders `GymPlayState` and nothing else. Locked content is absent from that state, so there
 * is nothing to hide with CSS. No side-ask, no model call, no dialogue transcript.
 */
import { t, type MessageKey } from "../../i18n";
import { GymPlayController, type GymNotice, type GymPlayState, type PlayMemory } from "./controller";
import { choiceLabel, promptKey } from "./domains";
import { button, el, renderStatement } from "./dom";
import { renderFigure } from "./figures";
import type { GymPlayHost } from "./ipc";
import { normalizeRationalInput } from "./rational";
import { displayFactValue, factLabel, isRenderOp } from "./review-model";
import { ReviewPlayer } from "./review-player";
import type {
  ExposureKind,
  GymErrorCode,
  GymPlayView,
  ItemId,
  PacketHandle,
  PlayId,
  PlayControl,
  ReaderItemView,
  VisibleBlock,
} from "./types";

const EXPOSURE_KEYS: Record<ExposureKind, MessageKey> = {
  early_reveal: "gym.exposure.early_reveal",
  prior_research: "gym.exposure.prior_research",
  cross_pack_propagated: "gym.exposure.cross_pack_propagated",
  unknown: "gym.exposure.unknown",
};

const ERROR_KEYS: Partial<Record<GymErrorCode, MessageKey>> = {
  not_found: "gym.error.not_found",
  forbidden: "gym.error.forbidden",
  invalid_request: "gym.error.invalid_request",
  conflict: "gym.error.conflict",
  runtime_unavailable: "gym.error.runtime_unavailable",
};

export class GymReader {
  readonly element = el("div", "gym-reader");
  private readonly controller: GymPlayController;
  private readonly player: ReviewPlayer;
  private readonly status = el("p", "gym-notice");
  /** Cards are rebuilt on every change, so results are announced from a node that is not. */
  private readonly live = el("p", "sr-only");
  private readonly content = el("div", "gym-content");
  private readonly drafts = new Map<ItemId, string>();
  private readonly inputErrors = new Map<ItemId, MessageKey>();
  private draftsFor: PlayId | null = null;
  private confirmReturnKey: string | null = null;
  private confirmShown = false;

  constructor(host: GymPlayHost, memory: PlayMemory) {
    this.controller = new GymPlayController(host, memory);
    this.player = new ReviewPlayer({
      reveal: (target) => void this.controller.reveal(target),
      backToItems: () => this.focusItem(this.controller.state.view?.items[0]?.item_id),
    });
    this.status.setAttribute("role", "status");
    if (host.preview) this.element.append(el("p", "gym-preview-note", t("gym.preview.notice")));
    this.live.setAttribute("aria-live", "polite");
    this.element.append(this.status, this.live, this.content);
    this.controller.subscribe((state) => this.render(state));
  }

  start(target: { playId?: PlayId; packetHandle?: PacketHandle }): Promise<void> {
    return this.controller.start(target);
  }

  /** Escape closes an open confirmation first; only then may the overlay close. */
  handleEscape(): boolean {
    if (!this.controller.state.confirm) return false;
    this.controller.cancelEarly();
    return true;
  }

  dispose(): void {
    this.controller.dispose();
    this.player.dispose();
    this.element.replaceChildren();
  }

  private render(state: GymPlayState): void {
    const active = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>("[data-gym-key]");
    const activeKey = active && this.element.contains(active) ? active.dataset.gymKey! : null;

    this.status.textContent = state.notice ? this.noticeText(state.notice, state.view) : "";
    this.status.hidden = !state.notice;
    this.content.setAttribute("aria-busy", String(state.busy || state.phase === "loading"));

    if (state.phase === "play" && state.view) this.renderPlay(state, state.view);
    else if (state.phase === "list") this.content.replaceChildren(...this.renderList(state));
    else this.content.replaceChildren(el("p", "gym-muted", t("gym.loading")));

    this.restoreFocus(state, activeKey);
  }

  private restoreFocus(state: GymPlayState, activeKey: string | null): void {
    if (state.confirm) {
      if (!this.confirmShown) {
        this.confirmShown = true;
        this.confirmReturnKey = activeKey;
        this.focusKey("confirm-cancel");
      } else if (activeKey) {
        this.focusKey(activeKey);
      }
      return;
    }
    const returnKey = this.confirmShown ? this.confirmReturnKey : activeKey;
    this.confirmShown = false;
    if (state.opened && !state.busy) {
      const block = [...this.content.querySelectorAll<HTMLElement>("[data-gym-block]")].find(
        (node) => node.dataset.gymBlock === state.opened,
      );
      if (block && !block.contains(document.activeElement)) {
        block.focus();
        return;
      }
    }
    if (returnKey) this.focusKey(returnKey);
  }

  private focusKey(key: string): void {
    for (const node of this.content.querySelectorAll<HTMLElement>("[data-gym-key]")) {
      if (node.dataset.gymKey !== key) continue;
      node.focus();
      if (node instanceof HTMLInputElement && node.type === "text") node.setSelectionRange(node.value.length, node.value.length);
      return;
    }
  }

  private focusItem(itemId: ItemId | undefined): void {
    if (!itemId) return;
    const card = [...this.content.querySelectorAll<HTMLElement>(".gym-item")].find(
      (node) => node.dataset.gymItem === itemId,
    );
    card?.scrollIntoView({ block: "start" });
    card?.focus({ preventScroll: true });
  }

  private noticeText(notice: GymNotice, view: GymPlayView | null): string {
    if (notice.kind === "stale") return t("gym.notice.stale");
    if (notice.kind === "error") return t(ERROR_KEYS[notice.code] ?? "gym.error.internal");
    return notice.items.length > 0 && view
      ? t("gym.locked.items", { items: itemTitles(view, notice.items) })
      : t("gym.locked.blocks");
  }

  private renderList(state: GymPlayState): HTMLElement[] {
    const list = el("ul", "gym-pack-list");
    for (const pack of state.packs) {
      const open = el("button", "gym-pack");
      open.type = "button";
      open.dataset.gymKey = `pack-${pack.packet_handle}`;
      open.onclick = () => void this.controller.openPack(pack.packet_handle);
      const meta = el("span", "gym-pack-meta", t("gym.list.items", { count: pack.item_count }));
      open.append(el("strong", "", pack.title), meta);
      if (pack.prior_exposed) open.append(el("span", "gym-chip", t("gym.list.exposed")));
      if (this.controller.canResume(pack.packet_handle)) open.append(el("span", "gym-chip", t("gym.list.resume")));
      const row = el("li");
      row.append(open);
      list.append(row);
    }
    const nodes: HTMLElement[] = [el("h2", "", t("gym.list.heading")), el("p", "gym-muted", t("gym.list.lead")), list];
    if (state.packs.length === 0) nodes.push(el("p", "gym-muted", t("gym.list.empty")));
    if (state.nextCursor !== undefined) {
      const more = button(t("gym.list.more"), "list-more", () => void this.controller.loadMore());
      more.disabled = state.busy;
      nodes.push(more);
    }
    return nodes;
  }

  private renderPlay(state: GymPlayState, view: GymPlayView): void {
    if (this.draftsFor !== view.play_id) {
      this.draftsFor = view.play_id;
      this.drafts.clear();
      this.inputErrors.clear();
    }
    const closed = view.closed_ms !== undefined;
    const header = el("header", "gym-play-header");
    const done = view.items.filter((item) => item.state.answer === "submitted").length;
    header.append(
      button(t("gym.back"), "back", () => void this.controller.showList(), "quiet"),
      el("h2", "", view.title),
      el("span", "gym-muted", t("gym.play.progress", { done, total: view.items.length })),
    );
    const end = closed
      ? button(t("gym.redo"), "redo", () => void this.controller.redo())
      : button(t("gym.finish"), "finish", () => void this.controller.finish(), "quiet");
    end.disabled = state.busy;
    header.append(end);

    const items = el("div", "gym-items");
    for (const item of view.items) items.append(this.renderItem(state, view, item, closed));

    this.player.update(view, state.busy);
    const nodes: HTMLElement[] = [header];
    if (closed) nodes.push(el("p", "gym-muted", t("gym.closed")));
    nodes.push(items, this.player.element);
    if (state.confirm) {
      const dialog = this.renderConfirm(state, view);
      nodes.forEach((node) => node.setAttribute("inert", ""));
      nodes.push(dialog);
    } else {
      this.player.element.removeAttribute("inert");
    }
    this.content.replaceChildren(...nodes);
  }

  private renderItem(state: GymPlayState, view: GymPlayView, item: ReaderItemView, closed: boolean): HTMLElement {
    const id = item.item_id;
    const card = el("article", "gym-item");
    card.dataset.gymItem = id;
    card.tabIndex = -1;
    card.setAttribute("aria-label", item.prompt_title);

    const heading = el("header", "gym-item-header");
    heading.append(el("h3", "", item.prompt_title));
    heading.append(el("span", "gym-chip", t(`gym.item.${item.state.answer}`)));
    if (item.state.answer === "submitted") {
      heading.append(el("span", "gym-chip", t(`gym.verification.${item.state.verification}`)));
    }
    for (const entry of view.prior_exposure) {
      if (entry.item_id !== id) continue;
      const chip = el("span", "gym-chip gym-exposure", t(EXPOSURE_KEYS[entry.kind]));
      chip.title = t("gym.exposure.note");
      heading.append(chip);
    }
    card.append(heading, renderStatement(item.statement), renderFigure(item));
    card.append(this.renderAnswer(state, item, closed), this.renderHelp(state, view, item, closed));
    return card;
  }

  private renderAnswer(state: GymPlayState, item: ReaderItemView, closed: boolean): HTMLElement {
    const id = item.item_id;
    const spec = item.answer_spec;
    const form = el("form", "gym-answer");
    form.noValidate = true;
    const group = el("fieldset");
    group.disabled = closed;
    group.append(el("legend", "", t(promptKey(item))));
    const draft = this.drafts.get(id) ?? item.latest_prediction ?? "";

    if (spec.choices.length > 0) {
      for (const choice of spec.choices) {
        const label = el("label", "gym-choice");
        const input = el("input");
        input.type = "radio";
        input.name = `gym-${id}`;
        input.value = choice;
        input.checked = draft === choice;
        input.dataset.gymKey = `choice-${id}-${choice}`;
        input.onchange = () => this.setDraft(id, choice);
        label.append(input, el("span", "", choiceLabel(choice)));
        group.append(label);
      }
    } else {
      const label = el("label", "gym-value");
      const input = el("input", "sandbox-input");
      input.type = "text";
      input.autocomplete = "off";
      input.spellcheck = false;
      input.maxLength = 260;
      input.value = draft;
      input.dataset.gymKey = `value-${id}`;
      if (spec.accepts_rational_value) input.placeholder = t("gym.answer.valuePlaceholder");
      input.oninput = () => this.setDraft(id, input.value);
      label.append(el("span", "", t(spec.accepts_rational_value ? "gym.answer.valueLabel" : "gym.answer.textLabel")), input);
      group.append(label);
    }

    const submitted = item.state.answer === "submitted";
    const submit = el("button", "sandbox-btn sandbox-btn-primary", t(submitted ? "gym.answer.revise" : "gym.answer.submit"));
    submit.type = "submit";
    submit.dataset.gymKey = `submit-${id}`;
    // Stays focusable while busy; the controller drops the duplicate.
    submit.setAttribute("aria-disabled", String(state.busy));
    group.append(submit);
    form.append(group);
    form.onsubmit = (event) => {
      event.preventDefault();
      void this.submit(item);
    };

    const message = el("p", "gym-answer-status");
    const inputError = this.inputErrors.get(id);
    if (inputError) {
      message.textContent = t(inputError);
      message.classList.add("is-error");
    } else {
      message.textContent = this.answerStatus(state, item);
    }
    form.append(message);
    return form;
  }

  private answerStatus(state: GymPlayState, item: ReaderItemView): string {
    const parts: string[] = [];
    if (item.latest_prediction !== undefined) {
      const value = item.answer_spec.choices.length > 0 ? choiceLabel(item.latest_prediction) : item.latest_prediction;
      parts.push(t("gym.answer.saved", { value }));
    }
    const outcome = state.outcomes[item.item_id];
    if (outcome) {
      parts.push(t(`gym.submit.${outcome.status}`));
      if (outcome.judge) parts.push(t(`gym.judge.${outcome.judge.prediction_verdict}`));
    }
    return parts.join(" ");
  }

  private setDraft(id: ItemId, value: string): void {
    this.drafts.set(id, value);
    this.inputErrors.delete(id);
  }

  private async submit(item: ReaderItemView): Promise<void> {
    const id = item.item_id;
    if (this.controller.state.busy) return;
    const raw = (this.drafts.get(id) ?? item.latest_prediction ?? "").trim();
    const value = raw && item.answer_spec.accepts_rational_value ? normalizeRationalInput(raw) : raw;
    if (!value) {
      this.inputErrors.set(id, raw ? "gym.answer.invalid" : "gym.answer.empty");
      this.render(this.controller.state);
      this.live.textContent = t(raw ? "gym.answer.invalid" : "gym.answer.empty");
      return;
    }
    this.inputErrors.delete(id);
    this.drafts.set(id, value);
    this.live.textContent = "";
    if (!(await this.controller.submit(id, value))) return;
    const { state } = this.controller;
    const saved = state.view?.items.find((entry) => entry.item_id === id);
    if (saved) this.live.textContent = `${saved.prompt_title} · ${this.answerStatus(state, saved)}`;
  }

  private renderHelp(state: GymPlayState, view: GymPlayView, item: ReaderItemView, closed: boolean): HTMLElement {
    const id = item.item_id;
    const root = el("div", "gym-help");
    const own = (control: PlayControl) => control.item_id === id;
    const hints = view.controls.filter((control) => control.kind === "hint" && own(control));
    for (const control of hints) {
      const block = view.revealed_blocks.find((entry) => entry.block_id === control.block_id);
      if (block) root.append(this.renderHint(block));
    }
    const actions = el("div", "gym-help-actions");
    const next = hints.find((control) => control.state !== "revealed");
    if (next && next.state !== "locked" && !closed) {
      const level = next.level ?? 0;
      const open = button(
        t("gym.hint.open", { level: level + 1, total: item.hint_count }),
        `hint-${id}`,
        () => void this.controller.reveal({ kind: "hint", itemId: id, level }),
      );
      open.setAttribute("aria-disabled", String(state.busy));
      actions.append(open);
      if (next.state === "requires_early_confirm") actions.append(el("span", "gym-muted", t("gym.hint.exposing")));
    }

    const feedback = view.controls.find((control) => control.kind === "single_item_feedback" && own(control));
    const feedbackBlock = view.revealed_blocks.find((entry) => entry.block_id === feedback?.block_id);
    if (feedback?.state === "available" && !closed) {
      const open = button(
        t("gym.feedback.open"),
        `feedback-${id}`,
        () => void this.controller.reveal({ kind: "single_item_feedback", itemId: id }),
      );
      open.setAttribute("aria-disabled", String(state.busy));
      actions.append(open);
    } else if (feedback?.state === "locked") {
      const waiting = item.state.answer === "submitted" ? "gym.feedback.waiting" : "gym.feedback.locked";
      actions.append(el("span", "gym-muted", t(waiting)));
    }
    root.append(actions);
    if (feedbackBlock) root.append(renderFeedback(view, feedbackBlock));
    return root;
  }

  private renderHint(block: VisibleBlock): HTMLElement {
    const node = el("div", "gym-block");
    node.dataset.gymBlock = block.block_id;
    node.tabIndex = -1;
    node.append(el("strong", "", t("gym.hint.heading", { level: (block.level ?? 0) + 1 })), el("p", "", block.text ?? ""));
    return node;
  }

  private renderConfirm(state: GymPlayState, view: GymPlayView): HTMLElement {
    const { affected, unsubmitted } = state.confirm!;
    const layer = el("div", "gym-confirm-layer");
    const dialog = el("div", "gym-confirm");
    dialog.setAttribute("role", "alertdialog");
    dialog.setAttribute("aria-modal", "true");
    dialog.setAttribute("aria-labelledby", "gym-confirm-title");
    dialog.setAttribute("aria-describedby", "gym-confirm-body");
    const title = el("h3", "", t("gym.confirm.title"));
    title.id = "gym-confirm-title";
    const body = el("div");
    body.id = "gym-confirm-body";
    body.append(
      el("p", "", t("gym.confirm.affected", { items: itemTitles(view, affected) })),
      el("p", "", t("gym.confirm.unsubmitted", { items: itemTitles(view, unsubmitted) })),
      el("p", "gym-muted", t("gym.confirm.record")),
    );
    const actions = el("div", "gym-confirm-actions");
    const accept = button(t("gym.confirm.accept"), "confirm-accept", () => void this.controller.confirmEarly());
    accept.setAttribute("aria-disabled", String(state.busy));
    actions.append(button(t("gym.confirm.cancel"), "confirm-cancel", () => this.controller.cancelEarly(), "primary"), accept);
    dialog.append(title, body, actions);
    layer.append(dialog);
    return layer;
  }
}

function itemTitles(view: GymPlayView, ids: readonly ItemId[]): string {
  return ids
    .map((id) => view.items.find((item) => item.item_id === id)?.prompt_title ?? id)
    .join(t("gym.listSeparator"));
}

function renderFeedback(view: GymPlayView, block: VisibleBlock): HTMLElement {
  const node = el("div", "gym-block");
  node.dataset.gymBlock = block.block_id;
  node.tabIndex = -1;
  node.append(el("strong", "", t("gym.feedback.heading")));
  if (block.text) node.append(el("p", "", block.text));
  const facts = el("dl", "gym-facts");
  for (const op of block.ops) {
    if (!isRenderOp(op) || op.op !== "annotate" || !op.verified_text) continue;
    facts.append(el("dt", "", factLabel(op.text_key)), el("dd", "", displayFactValue(view, op.text_key, op.verified_text)));
  }
  node.append(facts);
  return node;
}
