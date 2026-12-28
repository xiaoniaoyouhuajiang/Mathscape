import { Channel, invoke } from "@tauri-apps/api/core";
import "./discovery-task.css";
import { LOCALE_CHANGED, t } from "./i18n";
import { discoveryStageLabel, discoveryWorkflowStatusLabel } from "./discovery/labels";

let running = false;
let hasFinished = false;
let pausedForPatch = false;
let panel: HTMLElement | null = null;
let status: HTMLElement;
let result: HTMLElement;
let launcher: HTMLButtonElement;
let cancel: HTMLButtonElement;
let minimize: HTMLButtonElement;
let headerTitle: HTMLElement;
let timeline: HTMLOListElement;
let bottomToolbarObserver: ResizeObserver | undefined;
const attemptOutputs = new Map<number, { reasoning: HTMLElement; output: HTMLElement }>();
import type {
  DiscoveryProgress,
  WorkflowEvent,
  WorkflowStatus,
} from "./discovery/types";

function refreshStaticChrome(): void {
  if (!panel) return;
  panel.setAttribute("aria-label", t("discovery.task.title"));
  cancel.textContent = t("discovery.task.cancel");
  minimize.setAttribute("aria-label", t("discovery.task.minimize"));
  timeline.setAttribute("aria-label", t("discovery.task.stagesAria"));
  if (!running && !hasFinished) {
    launcher.textContent = t("discovery.task.launcher");
    headerTitle.textContent = t("discovery.task.title");
    status.textContent = t("discovery.task.idle");
  } else if (running) {
    launcher.textContent = t("discovery.task.launcherRunning");
  } else {
    launcher.textContent = pausedForPatch
      ? t("discovery.task.launcherPaused")
      : t("discovery.task.launcherResult");
  }
}

export function mountDiscoveryTask(): void {
  if (panel) return;
  launcher = document.createElement("button");
  launcher.className = "task-launcher";
  launcher.onclick = () => { if (panel) panel.hidden = false; };
  panel = document.createElement("section");
  panel.className = "discovery-task-window";
  panel.innerHTML = `<header><strong></strong><span><button class="task-cancel" type="button"></button><button class="task-minimize" type="button">—</button></span></header>
    <p class="task-status" role="status"></p>
    <ol class="task-timeline"></ol>
    <section class="task-attempts"></section>
    <section class="task-result"></section>`;
  headerTitle = panel.querySelector("header strong")!;
  minimize = panel.querySelector<HTMLButtonElement>(".task-minimize")!;
  minimize.onclick = () => { panel!.hidden = true; };
  cancel = panel.querySelector<HTMLButtonElement>(".task-cancel")!;
  cancel.disabled = true;
  cancel.onclick = () => void cancelDiscovery();
  status = panel.querySelector(".task-status")!;
  timeline = panel.querySelector(".task-timeline")!;
  result = panel.querySelector(".task-result")!;
  refreshStaticChrome();
  window.addEventListener(LOCALE_CHANGED, refreshStaticChrome);
  panel.hidden = true;
  document.body.append(launcher, panel);
}

export function reserveDiscoveryTaskSpace(bottomToolbar: HTMLElement): void {
  mountDiscoveryTask();
  bottomToolbarObserver ??= new ResizeObserver(entries => {
    for (const entry of entries) updateBottomInset(entry.target);
  });
  bottomToolbarObserver.disconnect();
  bottomToolbarObserver.observe(bottomToolbar);
  updateBottomInset(bottomToolbar);
}

function updateBottomInset(bottomToolbar: Element): void {
  const inset = `${bottomToolbar.getBoundingClientRect().height}px`;
  launcher.style.setProperty("--task-bottom-inset", inset);
  panel!.style.setProperty("--task-bottom-inset", inset);
}

/** Application lifetime owns the promise and output, independent of readers. */
export function runDiscoveryTask<T>(request: unknown): Promise<T> {
  return executeDiscoveryTask<T>("run_discovery", { request }, false);
}

/** Continues a run paused for Markdown patch review after its decision is recorded. */
export function resumeDiscoveryTask<T>(runId: string): Promise<T> {
  return executeDiscoveryTask<T>("resume_discovery_after_patch", { request: { run_id: runId } }, true);
}

async function executeDiscoveryTask<T>(command: string, args: Record<string, unknown>, resume: boolean): Promise<T> {
  mountDiscoveryTask();
  if (running) throw new Error(t("discovery.task.alreadyRunning"));
  running = true;
  hasFinished = false;
  pausedForPatch = false;
  let completed = false;
  panel!.hidden = false;
  headerTitle.textContent = t("discovery.task.title");
  status.textContent = resume ? t("discovery.task.resuming") : t("discovery.task.waitingModel");
  launcher.textContent = t("discovery.task.launcherRunning");
  if (resume) {
    // Earlier attempt numbers continue after the pause; keep their output.
    timelineStep(t("discovery.task.resumedStep"));
  } else {
    panel!.querySelector(".task-attempts")!.replaceChildren();
    timeline.replaceChildren();
    attemptOutputs.clear();
  }
  result.replaceChildren();
  cancel.disabled = false;
  const channel = new Channel<DiscoveryProgress>();
  channel.onmessage = event => {
    if (completed) return;
    if (event.kind === "started") {
      headerTitle.textContent = t("discovery.task.startedHeading", { profile: event.profile, model: event.model });
      return;
    }
    if (event.kind === "workflow_event") {
      applyWorkflowEvent(event.event);
      return;
    }
    const attempt = ensureAttempt(event.attempt, event.stage, event.batch_index, event.batch_total, false);
    if (event.kind === "response_completed") {
      status.textContent = t("discovery.task.decoding", { stage: discoveryStageLabel(event.stage) });
      return;
    }
    status.textContent = event.stream === "reasoning"
      ? t("discovery.task.receivingReasoning", { stage: discoveryStageLabel(event.stage) })
      : t("discovery.task.receivingOutput", { stage: discoveryStageLabel(event.stage) });
    const target = event.stream === "reasoning" ? attempt.reasoning : attempt.output;
    const remaining = Math.max(0, 200_000 - (target.textContent?.length ?? 0));
    if (remaining) target.append(document.createTextNode((event.text ?? "").slice(0, remaining)));
    target.scrollTop = target.scrollHeight;
  };
  try {
    const outcome = await invoke<T>(command, { ...args, onProgress: channel });
    completed = true;
    const value = outcome as { outcome?: WorkflowStatus; view?: { units?: unknown[]; relations?: unknown[]; references?: unknown[]; pending_tasks?: unknown[] }; run?: { requested_model?: string } };
    const units = value.view?.units?.length ?? 0;
    const relations = value.view?.relations?.length ?? 0;
    const references = value.view?.references?.length ?? 0;
    pausedForPatch = value.outcome === "awaiting_patch_review";
    status.textContent = value.outcome === "completed"
      ? t("discovery.task.completed", { model: value.run?.requested_model ?? "", units, relations })
      : pausedForPatch
        ? t("discovery.task.pausedPatch", { units })
        : t("discovery.task.finished", { status: discoveryWorkflowStatusLabel(value.outcome ?? "unknown") });
    const summaryCard = document.createElement("p");
    summaryCard.className = "task-result-summary";
    summaryCard.textContent = t("discovery.task.resultSummary", {
      units,
      relations,
      references,
      pending: value.view?.pending_tasks?.length ?? 0,
    });
    const details = document.createElement("details");
    const summary = document.createElement("summary"); summary.textContent = t("discovery.task.viewFullResult");
    const pre = document.createElement("pre"); pre.textContent = JSON.stringify(outcome, null, 2);
    details.append(summary, pre); result.append(summaryCard, details);
    return outcome;
  } catch (error) {
    completed = true;
    status.textContent = t("discovery.task.failed", { reason: String(error) });
    throw error;
  } finally {
    running = false;
    hasFinished = true;
    cancel.disabled = true;
    launcher.textContent = pausedForPatch ? t("discovery.task.launcherPaused") : t("discovery.task.launcherResult");
  }
}

function ensureAttempt(
  attempt: number,
  stage: string,
  batchIndex: number | null | undefined,
  batchTotal: number | null | undefined,
  repair: boolean,
): { reasoning: HTMLElement; output: HTMLElement } {
  const existing = attemptOutputs.get(attempt);
  if (existing) return existing;
  const card = document.createElement("article");
  card.className = "task-attempt";
  const batch = batchIndex && batchTotal ? t("discovery.task.batchSuffix", { index: batchIndex, total: batchTotal }) : "";
  card.append(Object.assign(document.createElement("strong"), {
    textContent: t("discovery.task.attemptCard", {
      attempt,
      stage: discoveryStageLabel(stage),
      batch,
      repair: repair ? t("discovery.ledger.repairTag") : "",
    }),
  }));
  const reasoningDetails = document.createElement("details");
  reasoningDetails.className = "task-reasoning";
  const reasoningSummary = document.createElement("summary");
  reasoningSummary.textContent = t("discovery.task.reasoningSummary");
  const reasoningPre = document.createElement("pre");
  reasoningDetails.append(reasoningSummary, reasoningPre);
  const outputDetails = document.createElement("details");
  outputDetails.open = true;
  const outputSummary = document.createElement("summary");
  outputSummary.textContent = t("discovery.task.liveOutput");
  const outputPre = document.createElement("pre");
  outputPre.className = "task-output";
  outputDetails.append(outputSummary, outputPre);
  card.append(reasoningDetails, outputDetails);
  panel!.querySelector(".task-attempts")!.append(card);
  const entry = {
    reasoning: reasoningPre,
    output: outputPre,
  };
  attemptOutputs.set(attempt, entry);
  return entry;
}

function applyWorkflowEvent(event: WorkflowEvent): void {
  if (event.kind === "attempt_started") {
    ensureAttempt(event.attempt ?? 0, event.stage ?? "", event.batch_index, event.batch_total, event.repair ?? false);
    const stage = discoveryStageLabel(event.stage ?? "");
    const batch = event.batch_index && event.batch_total ? t("discovery.task.batchSuffix", { index: event.batch_index, total: event.batch_total }) : "";
    status.textContent = t("discovery.task.stageStarted", { stage, batch });
    timelineStep(t("discovery.task.attemptStep", {
      attempt: event.attempt ?? 0,
      stage,
      repair: event.repair ? t("discovery.task.repairShort") : "",
    }));
  } else if (event.kind === "validation_started") {
    const stage = discoveryStageLabel(event.stage ?? "");
    status.textContent = t("discovery.task.validating", { stage });
    timelineStep(t("discovery.task.validateStep", { stage }));
  } else if (event.kind === "unit_checkpoint_created") {
    status.textContent = t("discovery.task.unitsFixed", { units: event.units ?? 0 });
    timelineStep(t("discovery.task.unitsFixedStep", { units: event.units ?? 0 }));
  } else if (event.kind === "fact_plan_created") {
    status.textContent = t("discovery.task.factPlan", { tasks: event.tasks ?? 0, batches: event.batches ?? 0 });
    timelineStep(t("discovery.task.factPlanStep", { tasks: event.tasks ?? 0, batches: event.batches ?? 0 }));
  } else if (event.kind === "fact_checkpoint_updated") {
    status.textContent = t("discovery.task.factCheckpoint", { done: event.completed_tasks ?? 0, total: event.total_tasks ?? 0 });
    timelineStep(t("discovery.task.factCheckpointStep", { done: event.completed_tasks ?? 0, total: event.total_tasks ?? 0 }));
  } else if (event.kind === "patch_review_requested") {
    status.textContent = t("discovery.task.patchRequested", { count: event.patches ?? 0 });
    timelineStep(t("discovery.task.patchRequestedStep", { count: event.patches ?? 0 }));
  } else if (event.kind === "patch_review_resolved") {
    const text = !event.applied
      ? t("discovery.task.patchRejected")
      : event.rebuild_units
        ? t("discovery.task.patchRebuilt")
        : t("discovery.task.patchRebound");
    status.textContent = `${text}…`;
    timelineStep(text);
  } else if (event.kind === "assembly_started") {
    status.textContent = t("discovery.task.assembling");
    timelineStep(t("discovery.task.assembleStep"));
  } else if (event.kind === "workflow_finished") {
    const label = t("discovery.task.workflowResult", { status: discoveryWorkflowStatusLabel(event.status ?? "unknown") });
    status.textContent = label;
    timelineStep(label, `status-${event.status ?? "unknown"}`);
  }
}

function timelineStep(text: string, className = ""): void {
  const item = document.createElement("li");
  item.textContent = text;
  item.className = className;
  timeline.append(item);
}

async function cancelDiscovery(): Promise<void> {
  if (!running || cancel.disabled) return;
  cancel.disabled = true;
  status.textContent = t("discovery.task.cancelling");
  try {
    const accepted = await invoke<boolean>("cancel_discovery");
    if (!accepted) status.textContent = t("discovery.task.alreadyEnded");
  } catch (error) {
    status.textContent = t("discovery.task.cancelFailed", { reason: String(error) });
    cancel.disabled = false;
  }
}

export function askAdmission(): Promise<"review_before_publish" | "automatic_candidate" | null> {
  return new Promise(resolve => {
    const dialog = document.createElement("dialog");
    dialog.className = "admission-dialog";
    const title = document.createElement("p"); title.textContent = t("discovery.task.askAdmission");
    dialog.append(title);
    const finish = (value: "review_before_publish" | "automatic_candidate" | null) => { dialog.close(); dialog.remove(); resolve(value); };
    for (const [label, value] of [[t("discovery.task.admissionManual"), "review_before_publish"], [t("discovery.task.admissionAuto"), "automatic_candidate"], [t("discovery.task.cancel"), null]] as const) {
      const button = document.createElement("button"); button.textContent = label; button.onclick = () => finish(value); dialog.append(button);
    }
    dialog.oncancel = event => { event.preventDefault(); finish(null); };
    document.body.append(dialog); dialog.showModal();
  });
}
