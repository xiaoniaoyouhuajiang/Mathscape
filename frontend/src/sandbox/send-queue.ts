/**
 * Context-bound follow-up send queue for Xiao-Pi (PI-3).
 *
 * Allows the learner to queue follow-up questions while a round is running,
 * binding each queued prompt to the `(sessionId, threadId, inquiryId)` context
 * active when it was queued. If the preceding round fails/stops, opens a
 * `user.ask` question, or the active thread / focused inquiry changes before
 * dispatch, the queue pauses cleanly and asks the learner to confirm rather
 * than firing into the wrong context.
 */
import { t } from "../i18n/core";
import { createPiIcon } from "./pi-icons";

export interface QueueContext {
  sessionId: string;
  threadId: string;
  inquiryId: string | null;
  inquiryLabel: string | null;
}

export interface QueuedPrompt {
  id: string;
  text: string;
  context: QueueContext;
  createdAt: number;
}

export type QueuePauseReason =
  | "none"
  | "context_drift"
  | "previous_failed"
  | "pending_question"
  | "manual";

export interface QueueDispatchDecision {
  action: "dispatch" | "pause" | "wait";
  item?: QueuedPrompt;
  reason?: QueuePauseReason;
}

const MAX_QUEUE_SIZE = 12;

export function sameQueueContext(a: QueueContext, b: QueueContext): boolean {
  return (
    a.sessionId === b.sessionId &&
    a.threadId === b.threadId &&
    (a.inquiryId ?? null) === (b.inquiryId ?? null)
  );
}

/** Pure state machine for the context-bound send queue (unit-testable). */
export class SendQueueModel {
  private items: QueuedPrompt[] = [];
  private seq = 0;
  pauseReason: QueuePauseReason = "none";

  list(): readonly QueuedPrompt[] {
    return this.items;
  }

  get length(): number {
    return this.items.length;
  }

  enqueue(text: string, context: QueueContext): QueuedPrompt | null {
    const trimmed = text.trim();
    if (!trimmed || this.items.length >= MAX_QUEUE_SIZE) return null;
    const item: QueuedPrompt = {
      id: `q-${++this.seq}`,
      text: trimmed,
      context: { ...context },
      createdAt: Date.now(),
    };
    this.items.push(item);
    return item;
  }

  remove(id: string): QueuedPrompt | null {
    const idx = this.items.findIndex((item) => item.id === id);
    if (idx < 0) return null;
    const [removed] = this.items.splice(idx, 1);
    if (this.items.length === 0) this.pauseReason = "none";
    return removed;
  }

  moveUp(id: string): boolean {
    const idx = this.items.findIndex((item) => item.id === id);
    if (idx <= 0) return false;
    const [item] = this.items.splice(idx, 1);
    this.items.splice(idx - 1, 0, item);
    return true;
  }

  shift(): QueuedPrompt | null {
    const next = this.items.shift() ?? null;
    if (this.items.length === 0) this.pauseReason = "none";
    return next;
  }

  rebindHead(context: QueueContext): void {
    if (this.items[0]) {
      this.items[0].context = { ...context };
    }
    this.pauseReason = "none";
  }

  pause(reason: QueuePauseReason): void {
    if (this.items.length === 0) {
      this.pauseReason = "none";
      return;
    }
    this.pauseReason = reason;
  }

  resume(): void {
    this.pauseReason = "none";
  }

  clear(): void {
    this.items = [];
    this.pauseReason = "none";
  }

  /**
   * Decides whether the head item may auto-dispatch now, must wait, or must
   * pause for explicit user confirmation.
   */
  evaluateDispatch(options: {
    current: QueueContext;
    busy: boolean;
    previousFailed?: boolean;
    hasPendingQuestions?: boolean;
  }): QueueDispatchDecision {
    const head = this.items[0];
    if (!head) {
      this.pauseReason = "none";
      return { action: "wait" };
    }
    if (options.previousFailed) {
      this.pauseReason = "previous_failed";
      return { action: "pause", item: head, reason: "previous_failed" };
    }
    if (options.hasPendingQuestions) {
      this.pauseReason = "pending_question";
      return { action: "pause", item: head, reason: "pending_question" };
    }
    if (!sameQueueContext(head.context, options.current)) {
      this.pauseReason = "context_drift";
      return { action: "pause", item: head, reason: "context_drift" };
    }
    if (this.pauseReason !== "none") {
      return { action: "pause", item: head, reason: this.pauseReason };
    }
    if (options.busy) {
      return { action: "wait", item: head };
    }
    return { action: "dispatch", item: head };
  }
}

export interface SendQueueTrayCallbacks {
  threadLabel: (threadId: string) => string;
  onEditItem: (item: QueuedPrompt) => void;
  onRemoveItem: (id: string) => void;
  onMoveUpItem: (id: string) => void;
  onClear: () => void;
  onResumeHere: () => void;
  onRestoreOriginalContext: (context: QueueContext) => void;
}

function previewPrompt(text: string): string {
  const clean = text.replace(/\s+/g, " ").trim();
  const chars = Array.from(clean);
  return chars.length > 76 ? `${chars.slice(0, 76).join("")}…` : clean;
}

export class SendQueueTray {
  readonly element: HTMLElement;
  private readonly titleEl: HTMLSpanElement;
  private readonly clearBtn: HTMLButtonElement;
  private readonly pauseBanner: HTMLDivElement;
  private readonly listEl: HTMLOListElement;

  constructor(private readonly cb: SendQueueTrayCallbacks) {
    this.element = document.createElement("section");
    this.element.className = "pi-queue-tray";
    this.element.setAttribute("aria-label", t("sandbox.queue.trayAria"));
    this.element.hidden = true;

    const head = document.createElement("div");
    head.className = "pi-queue-head";
    this.titleEl = document.createElement("span");
    this.titleEl.className = "pi-queue-title";
    this.clearBtn = document.createElement("button");
    this.clearBtn.type = "button";
    this.clearBtn.className = "sandbox-btn sandbox-btn-quiet pi-queue-clear";
    this.clearBtn.textContent = t("sandbox.queue.clear");
    this.clearBtn.onclick = () => this.cb.onClear();
    head.append(this.titleEl, this.clearBtn);

    this.pauseBanner = document.createElement("div");
    this.pauseBanner.className = "pi-queue-pause";
    this.pauseBanner.hidden = true;

    this.listEl = document.createElement("ol");
    this.listEl.className = "pi-queue-list";

    this.element.append(head, this.pauseBanner, this.listEl);
  }

  render(
    items: readonly QueuedPrompt[],
    pauseReason: QueuePauseReason,
    currentContext: QueueContext | null,
    canDispatchNow: boolean,
  ): void {
    this.element.hidden = items.length === 0;
    if (items.length === 0) return;

    this.titleEl.textContent =
      pauseReason === "none"
        ? t("sandbox.queue.heading", { count: items.length })
        : t("sandbox.queue.headingPaused", { count: items.length });

    const head = items[0];
    if (pauseReason !== "none" && head) {
      this.pauseBanner.hidden = false;
      this.pauseBanner.replaceChildren();
      const msg = document.createElement("span");
      msg.className = "pi-queue-pause-text";
      if (pauseReason === "context_drift") {
        const originParts = [
          this.cb.threadLabel(head.context.threadId),
          head.context.inquiryLabel,
        ].filter(Boolean);
        msg.textContent = t("sandbox.queue.pausedDrift", {
          origin: originParts.join(" · "),
        });
      } else if (pauseReason === "previous_failed") {
        msg.textContent = t("sandbox.queue.pausedFailed");
      } else if (pauseReason === "pending_question") {
        msg.textContent = t("sandbox.queue.pausedQuestion");
      } else {
        msg.textContent = t("sandbox.queue.pausedManual");
      }

      const actions = document.createElement("div");
      actions.className = "pi-queue-pause-actions";

      if (pauseReason === "context_drift") {
        const restoreBtn = document.createElement("button");
        restoreBtn.type = "button";
        restoreBtn.className = "sandbox-btn sandbox-btn-quiet pi-queue-action pi-queue-restore-ctx";
        restoreBtn.textContent = t("sandbox.queue.restoreContext");
        restoreBtn.onclick = () => this.cb.onRestoreOriginalContext(head.context);
        actions.append(restoreBtn);
      }

      const resumeBtn = document.createElement("button");
      resumeBtn.type = "button";
      resumeBtn.className = "sandbox-btn sandbox-btn-primary pi-queue-action pi-queue-resume";
      resumeBtn.textContent =
        pauseReason === "context_drift"
          ? t("sandbox.queue.sendInCurrentContext")
          : t("sandbox.queue.resume");
      resumeBtn.disabled = !canDispatchNow;
      resumeBtn.onclick = () => this.cb.onResumeHere();
      actions.append(resumeBtn);

      this.pauseBanner.append(createPiIcon("pause"), msg, actions);
    } else {
      this.pauseBanner.hidden = true;
      this.pauseBanner.replaceChildren();
    }

    this.listEl.replaceChildren(
      ...items.map((item, idx) => {
        const li = document.createElement("li");
        li.className = "pi-queue-item";
        li.dataset.queueId = item.id;

        const drifted = currentContext ? !sameQueueContext(item.context, currentContext) : false;
        li.classList.toggle("is-drifted", drifted);

        const num = document.createElement("span");
        num.className = "pi-queue-index";
        num.textContent = `#${idx + 1}`;

        const main = document.createElement("div");
        main.className = "pi-queue-item-main";
        const textEl = document.createElement("span");
        textEl.className = "pi-queue-item-text";
        textEl.textContent = previewPrompt(item.text);
        textEl.title = item.text;
        main.append(textEl);

        const ctxParts = [this.cb.threadLabel(item.context.threadId)];
        if (item.context.inquiryLabel) ctxParts.push(item.context.inquiryLabel);
        const ctxEl = document.createElement("span");
        ctxEl.className = "pi-queue-item-ctx";
        ctxEl.textContent = ctxParts.join(" · ");
        main.append(ctxEl);

        const ctrls = document.createElement("div");
        ctrls.className = "pi-queue-item-ctrls";

        if (idx > 0) {
          const up = document.createElement("button");
          up.type = "button";
          up.className = "pi-queue-icon-btn pi-queue-up";
          up.title = t("sandbox.queue.moveUp");
          up.setAttribute("aria-label", t("sandbox.queue.moveUp"));
          up.append(createPiIcon("arrow-up"));
          up.onclick = () => this.cb.onMoveUpItem(item.id);
          ctrls.append(up);
        }

        const edit = document.createElement("button");
        edit.type = "button";
        edit.className = "pi-queue-icon-btn pi-queue-edit";
        edit.title = t("sandbox.queue.edit");
        edit.setAttribute("aria-label", t("sandbox.queue.edit"));
        edit.append(createPiIcon("edit"));
        edit.onclick = () => this.cb.onEditItem(item);
        ctrls.append(edit);

        const del = document.createElement("button");
        del.type = "button";
        del.className = "pi-queue-icon-btn pi-queue-del";
        del.title = t("sandbox.queue.remove");
        del.setAttribute("aria-label", t("sandbox.queue.remove"));
        del.append(createPiIcon("close"));
        del.onclick = () => this.cb.onRemoveItem(item.id);
        ctrls.append(del);

        li.append(num, main, ctrls);
        return li;
      }),
    );
  }
}
