/**
 * Five-step review player. Renders `ReviewScript` states only: no HTML from the host, no URLs,
 * no expression evaluation. A stage that is not unlocked has no data here at all.
 */
import { t } from "../../i18n";
import { MOTION_CHANGED, reducedMotion } from "../../core/motion";
import type { RevealTarget } from "./controller";
import { button, el } from "./dom";
import { renderFigure, visibleTarget } from "./figures";
import { ReviewScript, type ReviewSceneState } from "./review-model";
import type { GymPlayView, PlayControl } from "./types";

const FRAME_MS = 1600;

export interface ReviewPlayerCallbacks {
  reveal(target: RevealTarget): void;
  backToItems(): void;
}

export class ReviewPlayer {
  readonly element = el("section", "gym-review");
  private readonly body = el("div", "gym-review-body");
  /** Stays in place across renders; a rebuilt live region is not announced. */
  private readonly live = el("p", "sr-only");
  private view: GymPlayView | null = null;
  private script: ReviewScript | null = null;
  private busy = false;
  private stage = -1;
  private position = 0;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private transcriptOpen = false;
  private readonly motionQuery = globalThis.matchMedia?.("(prefers-reduced-motion: reduce)");

  constructor(private readonly callbacks: ReviewPlayerCallbacks) {
    this.element.setAttribute("aria-label", t("gym.review.heading"));
    this.live.setAttribute("aria-live", "polite");
    this.element.append(this.body, this.live);
    this.element.addEventListener("keydown", this.onKeydown);
    window.addEventListener(MOTION_CHANGED, this.onMotionChange);
    this.motionQuery?.addEventListener("change", this.onMotionChange);
  }

  dispose(): void {
    this.pause();
    this.element.removeEventListener("keydown", this.onKeydown);
    window.removeEventListener(MOTION_CHANGED, this.onMotionChange);
    this.motionQuery?.removeEventListener("change", this.onMotionChange);
    this.element.remove();
  }

  update(view: GymPlayView, busy: boolean): void {
    if (this.view === view && this.busy === busy) return;
    const samePlay = this.view?.play_id === view.play_id;
    const before = samePlay ? (this.script?.stages.length ?? 0) : 0;
    this.view = view;
    this.busy = busy;
    this.script = new ReviewScript(view);
    const count = this.script.stages.length;
    if (count !== before) this.select(count - 1, false);
    this.render();
  }

  private focusStage(): void {
    this.element.querySelector<HTMLElement>(".gym-stage")?.focus();
  }

  private get lastPosition(): number {
    return Math.max(0, (this.script?.stages[this.stage]?.ops.length ?? 1) - 1);
  }

  private select(stage: number, render = true): void {
    this.pause();
    this.stage = stage;
    // Reduced motion shows the finished picture; stepping back still works.
    this.position = reducedMotion() ? this.lastPosition : 0;
    if (render) this.render();
  }

  private step(to: number): void {
    this.pause();
    this.position = Math.min(this.lastPosition, Math.max(0, to));
    this.render();
    this.announce();
  }

  private play(): void {
    if (reducedMotion()) {
      this.step(this.lastPosition);
      return;
    }
    if (this.position >= this.lastPosition) this.position = 0;
    const tick = () => {
      if (this.position >= this.lastPosition) {
        this.timer = null;
      } else {
        this.position += 1;
        this.timer = this.position < this.lastPosition ? setTimeout(tick, FRAME_MS) : null;
      }
      this.render();
      this.announce();
    };
    this.timer = setTimeout(tick, FRAME_MS);
    this.render();
    this.announce();
  }

  private pause(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
  }

  private toggle(): void {
    if (this.timer === null) {
      this.play();
    } else {
      this.pause();
      this.render();
    }
  }

  private announce(): void {
    const op = this.script?.stages[this.stage]?.ops[this.position];
    this.live.textContent = op ? this.script!.describe(op) : "";
  }

  private readonly onMotionChange = (): void => {
    if (reducedMotion() && this.timer !== null) this.step(this.lastPosition);
    else this.render();
  };

  private readonly onKeydown = (event: KeyboardEvent): void => {
    if (this.stage < 0 || event.altKey || event.ctrlKey || event.metaKey) return;
    const target = event.target as HTMLElement;
    if (event.key === "ArrowRight") this.step(this.position + 1);
    else if (event.key === "ArrowLeft") this.step(this.position - 1);
    else if (event.key === "Home") this.step(0);
    else if (event.key === "End") this.step(this.lastPosition);
    // Space keeps its native meaning on buttons and on the transcript toggle.
    else if (event.key === " " && !target.closest("button, summary")) this.toggle();
    else return;
    event.preventDefault();
  };

  private render(): void {
    const { view, script } = this;
    if (!view || !script) return;
    const focused = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>("[data-gym-key]");
    const focusKey = focused && this.element.contains(focused) ? focused.dataset.gymKey : undefined;

    const controls = view.controls.filter((control) => control.kind === "review_stage");
    const children: HTMLElement[] = [el("h3", "", t("gym.review.heading")), this.renderLead(view), this.renderSteps(controls)];
    if (script.stages[this.stage]) children.push(this.renderStage(view, script));
    this.body.replaceChildren(...children);

    if (focusKey) this.focusKey(focusKey);
  }

  private focusKey(key: string): void {
    for (const node of this.element.querySelectorAll<HTMLElement>("[data-gym-key]")) {
      if (node.dataset.gymKey === key && !(node as HTMLButtonElement).disabled) return node.focus();
    }
    this.focusStage();
  }

  private renderLead(view: GymPlayView): HTMLElement {
    const allAnswered = view.items.every((item) => item.state.answer === "submitted");
    return el("p", "gym-muted", t(allAnswered ? "gym.review.leadReady" : "gym.review.leadEarly"));
  }

  private renderSteps(controls: readonly PlayControl[]): HTMLElement {
    const list = el("ol", "gym-steps");
    const closed = this.view?.closed_ms !== undefined;
    controls.forEach((control) => {
      const level = control.level ?? 0;
      const index = this.script!.stages.findIndex((stage) => stage.block.block_id === control.block_id);
      const open = index >= 0;
      const node = button(
        t("gym.review.stepLabel", { stage: level, name: t(`gym.review.stage${level as 1 | 2 | 3 | 4 | 5}`) }),
        `stage-${level}`,
        () => (open ? this.select(index) : this.callbacks.reveal({ kind: "review_stage", level })),
        "quiet",
      );
      node.classList.add("gym-step");
      node.dataset.state = control.state;
      if (open) {
        if (index === this.stage) node.setAttribute("aria-current", "step");
      } else {
        node.disabled = this.busy || closed || control.state === "locked";
        node.title = t(control.state === "locked" ? "gym.review.stepLocked" : "gym.review.stepOpen", { stage: level });
      }
      const item = el("li");
      item.append(node);
      list.append(item);
    });
    return list;
  }

  private renderStage(view: GymPlayView, script: ReviewScript): HTMLElement {
    const { block, ops } = script.stages[this.stage];
    const state = script.stateAt(this.stage, this.position);
    const root = el("article", "gym-stage");
    root.tabIndex = -1;
    root.dataset.gymBlock = block.block_id;
    root.dataset.gymKey = "stage";
    root.append(el("h4", "", block.title ?? t("gym.review.stageN", { stage: block.level ?? this.stage + 1 })));
    for (const line of script.prose(block).split("\n")) if (line.trim()) root.append(el("p", "gym-stage-text", line));
    root.append(this.renderPicture(view, script, state), this.renderControls(ops.length));

    const transcript = el("details", "gym-transcript");
    transcript.open = this.transcriptOpen;
    transcript.ontoggle = () => {
      this.transcriptOpen = transcript.open;
    };
    const summary = el("summary", "", t("gym.player.transcript"));
    summary.dataset.gymKey = "transcript";
    const lines = el("ol");
    ops.forEach((op, index) => {
      const line = el("li", "", script.describe(op));
      if (index === this.position) line.setAttribute("aria-current", "step");
      lines.append(line);
    });
    transcript.append(summary, lines);
    root.append(transcript);
    if (block.level === 5) root.append(button(t("gym.player.backToItems"), "back-to-items", () => this.callbacks.backToItems()));
    return root;
  }

  private renderPicture(view: GymPlayView, script: ReviewScript, state: ReviewSceneState): HTMLElement {
    const root = el("div", "gym-picture");
    const panes = el("div", "gym-panes");
    for (const item of view.items) {
      const pane = el("div", "gym-pane");
      pane.dataset.gymTarget = item.item_id;
      pane.append(el("strong", "", item.prompt_title), renderFigure(item), renderNotes(state, item.item_id));
      panes.append(pane);
    }
    root.append(panes, renderNotes(state, "group"));
    for (const comparison of state.comparisons) {
      const table = el("table", "gym-compare");
      const head = el("tr");
      head.append(el("td"), el("th", "", script.itemTitle(comparison.left)), el("th", "", script.itemTitle(comparison.right)));
      table.append(head);
      for (const row of comparison.rows) {
        const line = el("tr");
        line.append(el("th", "", row.label), el("td", "", row.left), el("td", "", row.right));
        table.append(line);
      }
      root.append(table);
    }

    const nodes = [...root.querySelectorAll<HTMLElement>("[data-gym-target]")];
    const onScreen = new Set(nodes.map((node) => node.dataset.gymTarget!));
    // A whole field with no node of its own (`item.public.P`) lights up its rows instead.
    const highlights = state.highlights.map((name) =>
      nodes.some((node) => node.dataset.gymTarget!.startsWith(`${name}.`)) ? name : visibleTarget(name, onScreen),
    );
    for (const node of nodes) {
      const target = node.dataset.gymTarget!;
      const value = state.substitutions.get(target);
      if (value !== undefined) {
        node.textContent = value;
        node.classList.add("is-filled");
      }
      if (highlights.some((name) => name === target || (name.includes(".public.") && target.startsWith(`${name}.`)))) {
        node.classList.add("is-highlighted");
      }
    }
    return root;
  }

  private renderControls(total: number): HTMLElement {
    const bar = el("div", "gym-player-controls");
    bar.setAttribute("role", "group");
    bar.setAttribute("aria-label", t("gym.player.controls"));
    const back = button(t("gym.player.back"), "player-back", () => this.step(this.position - 1));
    back.disabled = this.position === 0;
    const forward = button(t("gym.player.forward"), "player-forward", () => this.step(this.position + 1));
    forward.disabled = this.position >= this.lastPosition;
    const reduced = reducedMotion();
    const playing = this.timer !== null;
    bar.append(back);
    if (!reduced) bar.append(button(t(playing ? "gym.player.pause" : "gym.player.play"), "player-toggle", () => this.toggle(), "primary"));
    bar.append(forward, el("span", "gym-position", t("gym.player.position", { index: this.position + 1, total: Math.max(1, total) })));
    bar.append(el("span", "gym-muted", t(reduced ? "gym.player.reduced" : "gym.player.keys")));
    return bar;
  }
}

function renderNotes(state: ReviewSceneState, target: string): HTMLElement {
  const list = el("dl", "gym-facts");
  for (const note of state.notes) {
    if (note.target !== target) continue;
    list.append(el("dt", "", note.label), el("dd", "", note.value));
  }
  list.hidden = list.childElementCount === 0;
  return list;
}
