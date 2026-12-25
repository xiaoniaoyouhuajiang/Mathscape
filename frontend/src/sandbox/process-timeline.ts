/**
 * Kettu-inspired 30px vertical-rail tool timeline for one dialogue turn (PI-2).
 *
 * Key invariants:
 * - Mutates ONLY its own `<section class="sandbox-process">` in place so
 *   expanding/collapsing steps or receiving live tool events NEVER rebuilds
 *   the parent turn `<li>`, sibling `Scene`/`Sketch`/`Sage` decks, or text
 *   selection.
 * - While `running`, an independent text node ticks elapsed seconds once per
 *   second without touching the rest of the DOM; when `running` finishes, the
 *   timeline auto-collapses to a quiet 1-line summary (unless the user
 *   explicitly pinned it open).
 * - Collapsed steps stay detached from the DOM (preserving the zero-step
 *   collapsed contract) while caching step DOM state cleanly when expanded.
 */
import { t } from "../i18n/core";
import { citeTextHtml, type CiteResolver } from "./cite";
import { createPiIcon, type PiIconName } from "./pi-icons";
import { openPiLab } from "./pi-lab";
import {
  extractSageProbeCode,
  isSageProbeTool,
  parseSageProbeReceipt,
  renderSageReceiptCard,
} from "./sage-card";
import {
  isSceneGetTool,
  isSceneProposeTool,
  parseStoredMathScene,
  renderMathScenePlayer,
} from "./scene-card";
import type { SceneDraft } from "./scene/types";
import type { MathSceneSideAskController } from "./scene-context";
import {
  formatElapsed,
  STATUS_LABEL,
  usageLabel,
  type StepKind,
  type ToolStep,
  type TurnUsage,
  type TurnView,
} from "./steps";

const STEP_ICON: Record<StepKind, PiIconName> = {
  search: "step-search",
  read: "step-read",
  execute: "step-execute",
  file: "step-file",
  think: "step-think",
  approval: "step-approval",
  error: "step-error",
  mcp: "step-mcp",
  tool: "step-tool",
};

export interface ProcessTimelineCallbacks {
  processOpen: Map<string, boolean>;
  stepOpen: Set<string>;
  sideAsk: MathSceneSideAskController;
  onReplay: (drafts: SceneDraft[], resolve: CiteResolver | undefined) => void;
  onLayoutChange: () => void;
}

export interface ProcessTimelineUpdate {
  process: TurnView;
  drafts: SceneDraft[];
  resolve: CiteResolver | undefined;
  replayLocked: boolean;
  /** Earliest event timestamp (ms) for accurate live elapsed clock ticking. */
  startedAtMs?: number;
}

interface MountedStep {
  item: HTMLLIElement;
  row: HTMLDivElement;
  head: HTMLButtonElement;
  kindSlot: HTMLSpanElement;
  titleEl: HTMLSpanElement;
  badgeEl: HTMLSpanElement;
  replayBtn: HTMLButtonElement | null;
  detailEl: HTMLDivElement | null;
  lastKind: StepKind;
  lastDetailKey: string;
  draft: SceneDraft | undefined;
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

export class ProcessTimelineView {
  readonly element: HTMLElement;
  private readonly head: HTMLDivElement;
  private readonly toggle: HTMLButtonElement;
  private readonly chevron: HTMLSpanElement;
  private readonly summaryText: HTMLSpanElement;
  private readonly elapsedNode: HTMLSpanElement;
  private replayAllBtn: HTMLButtonElement | null = null;
  private readonly list: HTMLOListElement;
  private emptyNote: HTMLParagraphElement | null = null;
  private usageLine: HTMLParagraphElement | null = null;
  private readonly mountedSteps = new Map<string, MountedStep>();

  private roundKey = "live";
  private latestProcess: TurnView | null = null;
  private latestDrafts: SceneDraft[] = [];
  private latestResolve: CiteResolver | undefined;
  private replayLocked = false;
  private startedAtMs: number | null = null;
  private clockTimer: ReturnType<typeof setInterval> | null = null;

  constructor(private readonly cb: ProcessTimelineCallbacks) {
    this.element = el("section", "sandbox-process");
    this.head = el("div", "sandbox-process-head");
    this.toggle = el("button", "sandbox-process-summary");
    this.toggle.type = "button";
    this.chevron = el("span", "pi-process-chevron");
    this.chevron.append(createPiIcon("chevron-down"));
    this.summaryText = el("span", "pi-process-summary-text");
    this.elapsedNode = el("span", "pi-process-elapsed");
    this.toggle.append(this.chevron, this.summaryText, this.elapsedNode);
    this.toggle.onclick = () => {
      if (!this.latestProcess) return;
      const next = !this.isOpen();
      this.cb.processOpen.set(this.roundKey, next);
      this.syncBody();
      this.cb.onLayoutChange();
    };
    this.head.append(this.toggle);
    this.element.append(this.head);

    this.list = el("ol", "sandbox-steps");
  }

  update(next: ProcessTimelineUpdate): void {
    this.roundKey = next.process.roundId ?? "live";
    this.latestProcess = next.process;
    this.latestDrafts = next.drafts;
    this.latestResolve = next.resolve;
    this.replayLocked = next.replayLocked;

    if (next.process.running) {
      if (typeof next.startedAtMs === "number" && Number.isFinite(next.startedAtMs)) {
        this.startedAtMs = next.startedAtMs;
      } else if (this.startedAtMs === null) {
        this.startedAtMs = Date.now() - Math.max(0, next.process.durationMs);
      }
      this.startClock();
    } else {
      this.stopClock();
      this.startedAtMs = null;
    }

    this.element.dataset.running = next.process.running ? "true" : "false";
    this.syncHeader();
    this.syncBody();
  }

  setReplayLocked(locked: boolean): void {
    if (this.replayLocked === locked) return;
    this.replayLocked = locked;
    if (this.replayAllBtn) this.replayAllBtn.disabled = locked;
    for (const step of this.mountedSteps.values()) {
      if (step.replayBtn) step.replayBtn.disabled = locked;
    }
  }

  dispose(): void {
    this.stopClock();
    this.mountedSteps.clear();
  }

  private isOpen(): boolean {
    if (!this.latestProcess) return false;
    return this.cb.processOpen.has(this.roundKey)
      ? Boolean(this.cb.processOpen.get(this.roundKey))
      : this.latestProcess.expandedByDefault;
  }

  private syncHeader(): void {
    const process = this.latestProcess;
    if (!process) return;
    if (process.running) {
      const workSteps = process.steps.filter((step) => step.kind !== "mcp").length;
      const base = workSteps > 0 ? `进行中 · ${workSteps} 步` : "进行中";
      const extras = [
        process.usage ? usageLabel(process.usage) : "",
        process.mcpAlert ?? "",
      ].filter(Boolean);
      this.summaryText.textContent = extras.length > 0 ? `${base} · ${extras.join(" · ")}` : base;
      this.updateLiveClockText();
    } else {
      this.summaryText.textContent = process.summary;
      this.elapsedNode.textContent = "";
    }

    if (this.latestDrafts.length > 0) {
      if (!this.replayAllBtn) {
        this.replayAllBtn = el("button", "sandbox-process-replay", "▶ 回放全部");
        this.replayAllBtn.type = "button";
        this.replayAllBtn.onclick = () => this.cb.onReplay(this.latestDrafts, this.latestResolve);
        this.head.append(this.replayAllBtn);
      }
      this.replayAllBtn.title = `在地图上连续回放本轮 ${this.latestDrafts.length} 步`;
      this.replayAllBtn.disabled = process.running || this.replayLocked;
    } else if (this.replayAllBtn) {
      this.replayAllBtn.remove();
      this.replayAllBtn = null;
    }
  }

  private syncBody(): void {
    const process = this.latestProcess;
    if (!process) return;
    const open = this.isOpen();
    this.element.dataset.open = open ? "true" : "false";
    this.toggle.setAttribute("aria-expanded", open ? "true" : "false");
    this.toggle.title = open ? t("sandbox.process.collapse") : t("sandbox.process.expand");

    if (!open) {
      this.list.remove();
      this.emptyNote?.remove();
      this.usageLine?.remove();
      return;
    }

    if (process.steps.length === 0) {
      this.list.remove();
      const noteText = process.running ? "正在处理…" : "这一轮没有工具步骤";
      if (!this.emptyNote) {
        this.emptyNote = el("p", "sandbox-process-live", noteText);
      } else {
        this.emptyNote.textContent = noteText;
      }
      if (this.emptyNote.parentNode !== this.element) {
        this.element.append(this.emptyNote);
      }
    } else {
      this.emptyNote?.remove();
      this.syncSteps(process);
      if (this.list.parentNode !== this.element) {
        this.element.append(this.list);
      }
    }

    if (process.usage) {
      this.syncUsage(process.usage);
      if (this.usageLine && this.usageLine.parentNode !== this.element) {
        this.element.append(this.usageLine);
      }
    } else if (this.usageLine) {
      this.usageLine.remove();
    }
  }

  private syncSteps(process: TurnView): void {
    const byCall = new Map(this.latestDrafts.map((draft) => [draft.callId, draft] as const));
    const liveIds = new Set(process.steps.map((step) => step.id));
    for (const [id, mounted] of this.mountedSteps) {
      if (!liveIds.has(id)) {
        mounted.item.remove();
        this.mountedSteps.delete(id);
      }
    }

    const locked = process.running || this.replayLocked;
    process.steps.forEach((step, index) => {
      const draft = byCall.get(step.id);
      let mounted = this.mountedSteps.get(step.id);
      if (!mounted) {
        mounted = this.createStepNode(step);
        this.mountedSteps.set(step.id, mounted);
      }
      this.patchStepNode(mounted, step, draft, locked);
      const currentAt = this.list.children[index];
      if (currentAt !== mounted.item) {
        this.list.insertBefore(mounted.item, currentAt ?? null);
      }
    });
  }

  private createStepNode(step: ToolStep): MountedStep {
    const item = el("li", `sandbox-step is-${step.status}`);
    item.dataset.stepId = step.id;
    const row = el("div", "pi-step-row");
    const head = el("button", "sandbox-step-head");
    head.type = "button";
    const kindSlot = el("span", "sandbox-step-kind");
    kindSlot.append(createPiIcon(STEP_ICON[step.kind] ?? "step-tool"));
    const titleEl = el("span", "sandbox-step-title", step.title);
    const badgeEl = el("span", `sandbox-step-badge tone-${step.status}`, STATUS_LABEL[step.status]);
    const chevron = el("span", "pi-step-chevron");
    chevron.append(createPiIcon("chevron-down"));
    head.append(kindSlot, titleEl, badgeEl, chevron);
    row.append(head);
    item.append(row);

    const mounted: MountedStep = {
      item,
      row,
      head,
      kindSlot,
      titleEl,
      badgeEl,
      replayBtn: null,
      detailEl: null,
      lastKind: step.kind,
      lastDetailKey: "",
      draft: undefined,
    };

    head.onclick = () => {
      const openKey = `${this.roundKey}:${step.id}`;
      const wasOpen = this.cb.stepOpen.has(openKey);
      if (wasOpen) this.cb.stepOpen.delete(openKey);
      else this.cb.stepOpen.add(openKey);
      const latestStep = this.latestProcess?.steps.find((candidate) => candidate.id === step.id);
      if (latestStep) {
        this.syncStepDetail(mounted, latestStep);
      }
      this.cb.onLayoutChange();
    };
    return mounted;
  }

  private patchStepNode(
    mounted: MountedStep,
    step: ToolStep,
    draft: SceneDraft | undefined,
    locked: boolean,
  ): void {
    mounted.draft = draft;
    const hasReplay = Boolean(draft);
    mounted.item.className = `sandbox-step is-${step.status}${hasReplay ? " has-replay" : ""}`;
    if (mounted.lastKind !== step.kind) {
      mounted.lastKind = step.kind;
      mounted.kindSlot.replaceChildren(createPiIcon(STEP_ICON[step.kind] ?? "step-tool"));
    }
    if (mounted.titleEl.textContent !== step.title) {
      mounted.titleEl.textContent = step.title;
    }
    const badgeClass = `sandbox-step-badge tone-${step.status}`;
    if (mounted.badgeEl.className !== badgeClass) mounted.badgeEl.className = badgeClass;
    const badgeText = STATUS_LABEL[step.status];
    if (mounted.badgeEl.textContent !== badgeText) mounted.badgeEl.textContent = badgeText;

    if (draft) {
      if (!mounted.replayBtn) {
        const btn = el("button", "sandbox-step-replay", "▶");
        btn.type = "button";
        btn.title = "在地图上回放这一步";
        btn.onclick = () => {
          if (mounted.draft) this.cb.onReplay([mounted.draft], this.latestResolve);
        };
        mounted.replayBtn = btn;
        mounted.row.append(btn);
      }
      mounted.replayBtn.setAttribute("aria-label", `回放 ${step.title}`);
      mounted.replayBtn.disabled = locked;
    } else if (mounted.replayBtn) {
      mounted.replayBtn.remove();
      mounted.replayBtn = null;
    }

    this.syncStepDetail(mounted, step);
  }

  private syncStepDetail(mounted: MountedStep, step: ToolStep): void {
    const openKey = `${this.roundKey}:${step.id}`;
    const open = this.cb.stepOpen.has(openKey);
    mounted.item.dataset.open = open ? "true" : "false";
    mounted.head.setAttribute("aria-expanded", open ? "true" : "false");

    if (!open) {
      if (mounted.detailEl) {
        mounted.detailEl.remove();
        mounted.detailEl = null;
        mounted.lastDetailKey = "";
      }
      return;
    }

    const detailKey = `${step.toolName ?? ""}\u0000${step.rawInput ?? ""}\u0000${step.rawOutput ?? ""}\u0000${step.error ?? ""}`;
    if (mounted.detailEl && mounted.lastDetailKey === detailKey) return;
    mounted.lastDetailKey = detailKey;

    const detail = this.renderStepDetail(step, this.latestResolve);
    if (mounted.detailEl) mounted.detailEl.replaceWith(detail);
    else mounted.item.append(detail);
    mounted.detailEl = detail;
  }

  private renderStepDetail(step: ToolStep, resolve: CiteResolver | undefined): HTMLDivElement {
    const detail = el("div", "sandbox-step-detail");
    const sageReceipt =
      !step.toolName || isSageProbeTool(step.toolName)
        ? parseSageProbeReceipt(step.rawOutput)
        : null;
    if (sageReceipt) {
      detail.append(
        renderSageReceiptCard(sageReceipt, {
          code: extractSageProbeCode(step.rawInput),
          collapsible: false,
        }),
      );
      return detail;
    }
    const mathScene =
      !step.toolName || isSceneProposeTool(step.toolName) || isSceneGetTool(step.toolName)
        ? parseStoredMathScene(step.rawOutput)
        : null;
    if (mathScene) {
      detail.append(
        renderMathScenePlayer(mathScene, {
          mode: "inline",
          sideAsk: this.cb.sideAsk,
          onOpenLab: (target, stepIndex) =>
            openPiLab(target, stepIndex, { sideAsk: this.cb.sideAsk }),
        }),
      );
      return detail;
    }
    const block = (label: string, value: string | undefined) => {
      if (!value) return;
      const pre = el("pre", "sandbox-step-pre");
      pre.innerHTML = citeTextHtml(value, resolve);
      detail.append(el("div", "sandbox-step-label", label), pre);
    };
    block("参数", step.rawInput);
    block("结果", step.rawOutput);
    block("错误", step.error);
    if (!detail.childElementCount) {
      detail.append(el("div", "sandbox-step-label", "没有更多细节"));
    }
    return detail;
  }

  private syncUsage(usage: TurnUsage): void {
    const cached = usage.cachedInputTokens ? `（缓存 ${usage.cachedInputTokens}）` : "";
    const text = `用量：输入 ${usage.inputTokens}${cached} · 输出 ${usage.outputTokens}`;
    if (!this.usageLine) {
      this.usageLine = el("p", "sandbox-process-usage", text);
    } else if (this.usageLine.textContent !== text) {
      this.usageLine.textContent = text;
    }
    this.usageLine.title = usage.raw;
  }

  private startClock(): void {
    if (this.clockTimer !== null) return;
    this.clockTimer = setInterval(() => this.updateLiveClockText(), 1000);
  }

  private stopClock(): void {
    if (this.clockTimer !== null) {
      clearInterval(this.clockTimer);
      this.clockTimer = null;
    }
  }

  private updateLiveClockText(): void {
    if (!this.latestProcess?.running || this.startedAtMs === null) {
      this.elapsedNode.textContent = "";
      return;
    }
    const ms = Math.max(0, Date.now() - this.startedAtMs);
    const label = formatElapsed(ms);
    this.elapsedNode.textContent = label ? ` · ${label}` : "";
  }
}
