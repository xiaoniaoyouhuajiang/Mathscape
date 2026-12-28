import { invoke } from "@tauri-apps/api/core";
import { askAdmission, resumeDiscoveryTask, runDiscoveryTask } from "../discovery-task";
import { markdownPatchSource, markdownRenderer } from "./markdown";
import { openReviewWorkspace } from "../review/workspace";
import { workflowStatusLabel } from "../review/labels";
import type { DiscoveryOutcome } from "../review/types";
import {
  getWorkspaceSettings,
  WORKSPACE_SETTINGS_CHANGED,
  type DiscoveryAdmissionPreference,
  type WorkspaceSettings,
} from "../workspace-settings";
import { eventBus } from "../core/events";
import { LOCALE_CHANGED, t, type MessageKey } from "../i18n";

export interface TextRange { start: number; end: number }
export interface MarkdownSnapshot {
  artifact_id: string; conversion_id: string | null; content_hash: string;
  anchor_scheme: string; fingerprint: string;
}
export interface MarkdownBlock { id: string; range: TextRange; kind: string }
export interface AnchoredMarkdown { snapshot: MarkdownSnapshot; source: string; blocks: MarkdownBlock[] }
export type SourceSelector = { kind: "whole_document" } | { kind: "block_range"; first: string; last: string }
  | { kind: "quote_range"; first: string; start_quote: string; last: string; end_quote: string };
export interface SelectionRequest {
  version: "mathscape-discovery-selection-1";
  snapshot: MarkdownSnapshot;
  selector: SourceSelector;
  admission: "review_before_publish" | "automatic_candidate";
}
export type DiscoveryInputSegment = {
  segment_kind: "block"; block_id: string; structural_kind: string;
  physical_range: TextRange; source_range: TextRange; text: string;
} | { segment_kind: "gap"; source_range: TextRange; text: string };
export interface DiscoveryInput {
  version: "mathscape-discovery-input-2";
  snapshot: MarkdownSnapshot;
  selection_fingerprint: string;
  fingerprint: string;
  requested: { source_range: TextRange; segments: DiscoveryInputSegment[] };
  context: { source_range: TextRange; segments: DiscoveryInputSegment[] }[];
  boundary: {
    at_document_start: boolean; at_document_end: boolean;
  };
}

interface ActiveDiscoveryTask {
  artifact_id: string;
  input_fingerprint: string;
  profile_id: string;
  request_timeout_seconds: number;
  phase: string;
  attempt: number;
  batch_index: number | null;
  batch_total: number | null;
  unit_count: number;
  completed_tasks: number;
  total_tasks: number;
  cancellation_requested: boolean;
}

interface MarkdownPatchProposalView {
  patch_ref: string;
  issue_ref: string;
  range: TextRange;
  old_text: string;
  old_text_hash: string;
  replacement: string;
  replacement_hash: string;
  rationale: string;
  status: string;
}

interface MarkdownPatchSetView {
  version: string;
  run_id: string;
  base_snapshot: MarkdownSnapshot;
  base_input_fingerprint: string;
  patches: MarkdownPatchProposalView[];
  fingerprint: string;
}

interface MarkdownPatchReviewView {
  run_id: string;
  patch_set_id: string | null;
  input_fingerprint: string;
  status: string;
  patch_set: MarkdownPatchSetView | null;
  provider_model: string | null;
  message: string | null;
}

interface MarkdownPatchSafetyView {
  status: string;
  diagnostics: { code: string; path: string; message: string }[];
}

interface MarkdownPatchPreviewView {
  run_id: string;
  patch_set_id: string;
  patch_set_fingerprint: string;
  original: string;
  revised: string;
  safety: MarkdownPatchSafetyView;
}

interface MarkdownPatchReceiptView {
  status: string;
  base_artifact_id?: string;
  patched_artifact_id: string | null;
  conversion_id: string | null;
  safety: MarkdownPatchSafetyView;
  /** Present when the approval was persisted as Markdown errata (no new artifact). */
  applied_errata_ids?: string[];
}

function textElement<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className: string,
  text: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  node.className = className;
  node.textContent = text;
  return node;
}

const PATCH_STATUS_KEYS: Record<string, MessageKey> = {
  awaiting_patch_review: "reader.sel.patchStatus.awaiting_patch_review",
  no_patchable_issue: "reader.sel.patchStatus.no_patchable_issue",
  no_patch_proposed: "reader.sel.patchStatus.no_patch_proposed",
  proposed: "reader.sel.patchStatus.proposed",
  accepted: "reader.sel.patchStatus.accepted",
  applied: "reader.sel.patchStatus.applied",
  rejected: "reader.sel.patchStatus.rejected",
  stale: "reader.sel.patchStatus.stale",
  failed: "reader.sel.patchStatus.failed",
};

const DISCOVERY_PHASE_KEYS: Record<string, MessageKey> = {
  starting: "reader.sel.phase.starting",
  discovering_units: "reader.sel.phase.discovering_units",
  validating_units: "reader.sel.phase.validating_units",
  reviewing_patches: "reader.sel.phase.reviewing_patches",
  awaiting_patch_review: "reader.sel.phase.awaiting_patch_review",
  applying_patches: "reader.sel.phase.applying_patches",
  rebuilding_units: "reader.sel.phase.rebuilding_units",
  planning_facts: "reader.sel.phase.planning_facts",
  discovering_facts: "reader.sel.phase.discovering_facts",
  validating_facts: "reader.sel.phase.validating_facts",
  repairing: "reader.sel.phase.repairing",
  assembling: "reader.sel.phase.assembling",
  cancelling: "reader.sel.phase.cancelling",
  finishing: "reader.sel.phase.finishing",
};

function markdownPatchStatusLabel(status: string): string {
  const key = PATCH_STATUS_KEYS[status];
  return key ? t(key) : status;
}

export type PatchReviewMode = "manual" | "workflow";

export function openDiscoveryPatchReview(
  runId: string,
  artifactId: string,
  conversionId: string | null,
  title: string,
): void {
  eventBus.emit("open-source", {
    artifactId,
    conversionId,
    title,
    patchRunId: runId,
    patchMode: "workflow",
  });
}

const DECIDED_PATCH_STATUSES = new Set(["accepted", "applied", "rejected"]);

export function markdownDocument(id: string, conversion: string | null): Promise<AnchoredMarkdown> {
  return invoke("get_markdown_document", { artifactId: id, conversionId: conversion });
}

/** UI selects only backend-issued blocks. Never derive offsets from KaTeX/DOM text. */
export class MarkdownSelection {
  readonly panel = document.createElement("section");
  private current = -1;
  private first = -1;
  private last = -1;
  private shiftAnchor = -1;
  private selectedViaShift = false;
  private whole = false;
  private drawerOpen = true;
  private userToggledDrawer = false;
  private version = 0;
  private disposed = false;
  private pending = false;
  private launching = false;
  private feedback: string | null = null;
  private discoveryFeedback: string | null = null;
  private activeDiscovery: ActiveDiscoveryTask | null = null;
  private pollingDiscovery = false;
  private discoveryTimer: number;
  private status = document.createElement("p");
  private result = document.createElement("pre");
  private discoveryStatus = document.createElement("p");
  private discoveryResult = document.createElement("section");
  // Survives selection changes: a paused run is not tied to the current range.
  private patchReviewHost = document.createElement("section");
  private discoveryDrawer = document.createElement("div");
  private drawerToggle!: HTMLButtonElement;
  private policy = document.createElement("select");
  private policyTouched = false;
  private askEachRun = false;
  private lastAdmissionPreference: DiscoveryAdmissionPreference = "review_before_publish";
  private policyLabel = document.createElement("span");
  private discoveryTimeoutSeconds = 600;
  private validate = document.createElement("button");
  private discover: HTMLButtonElement;
  private startButton: HTMLButtonElement;
  private endButton: HTMLButtonElement;
  private wholeButton: HTMLButtonElement;
  private clearButton: HTMLButtonElement;
  private settingsButton: HTMLButtonElement;
  private helpBadge: HTMLSpanElement;
  private indexes: Map<string, number>;
  private unsubscribeSettings?: () => void;
  private handwriteButton?: HTMLButtonElement;
  private openPdfButton?: HTMLButtonElement;
  private onSelectionChange?: () => void;
  private onEditErrata?: (range: { first: number; last: number }) => void;

  constructor(
    private data: AnchoredMarkdown,
    private article: HTMLElement,
    patch?: { runId: string; mode: PatchReviewMode },
    /** N2 "手写这段": same target rule and request as the right-click menu. */
    private readonly handwrite?: (range: { first: number; last: number }, anchor: HTMLElement) => void,
    private readonly openPdf?: (range: { first: number; last: number }) => void,
    private readonly fallbackPdfRange?: { first: number; last: number } | null,
  ) {
    this.indexes = new Map(data.blocks.map((b, i) => [b.id, i]));
    this.panel.className = "selection-panel";
    this.panel.setAttribute("aria-label", t("reader.sel.panelAria"));

    const primaryBar = document.createElement("div");
    primaryBar.className = "selection-primary-bar";
    const primaryActions = document.createElement("div");
    primaryActions.className = "selection-primary-actions";

    this.discoveryDrawer.className = "selection-discovery-drawer reader-controls";
    const addButton = (host: HTMLElement, text: string, run: () => void, className = ""): HTMLButtonElement => {
      const b = document.createElement("button");
      b.type = "button";
      b.textContent = text;
      if (className) b.className = className;
      b.onclick = run;
      host.append(b);
      return b;
    };

    this.startButton = addButton(this.discoveryDrawer, t("reader.sel.setStart"), () => {
      this.first = this.current;
      this.shiftAnchor = this.current;
      this.selectedViaShift = false;
      this.whole = false;
      this.changed();
    });
    this.endButton = addButton(this.discoveryDrawer, t("reader.sel.setEnd"), () => {
      this.last = this.current;
      this.selectedViaShift = false;
      this.whole = false;
      this.changed();
    });
    this.wholeButton = addButton(this.discoveryDrawer, t("reader.sel.selectWhole"), () => {
      this.whole = true;
      this.selectedViaShift = false;
      this.first = 0;
      this.last = data.blocks.length - 1;
      this.changed();
    });
    this.clearButton = addButton(this.discoveryDrawer, t("reader.sel.clear"), () => this.clearSelection());
    this.policy.setAttribute("aria-label", t("reader.sel.policyAria"));
    this.policy.add(new Option(t("reader.sel.policyAskOption"), ""));
    this.policy.add(new Option(t("reader.sel.policyManualOption"), "review_before_publish"));
    this.policy.add(new Option(t("reader.sel.policyAutoOption"), "automatic_candidate"));
    this.policy.value = "review_before_publish";
    this.policy.onchange = () => { this.policyTouched = true; this.changed(); };
    this.policyLabel.className = "selection-policy-label";
    this.discoveryDrawer.append(this.policyLabel);
    this.settingsButton = addButton(this.discoveryDrawer, t("reader.sel.openSettings"), () => eventBus.emit("open-settings"));
    this.validate = addButton(this.discoveryDrawer, t("reader.sel.buildInput"), () => void this.resolve());
    this.discover = addButton(this.discoveryDrawer, t("reader.sel.runDiscovery"), () => void this.runDiscovery());

    if (handwrite) {
      this.handwriteButton = addButton(primaryActions, t("reader.sel.handwrite"), () => {
        const range = this.targetRange();
        if (range) handwrite(range, this.handwriteButton!);
      }, "selection-handwrite-btn");
      this.handwriteButton.title = t("reader.sel.handwriteTitle");
    }
    if (openPdf) {
      this.openPdfButton = addButton(primaryActions, t("reader.sel.locatePdf"), () => {
        const range = this.targetRange() ?? this.fallbackPdfRange ?? null;
        if (range) openPdf(range);
      });
      this.openPdfButton.title = t("reader.sel.locatePdfTitle");
    }
    this.drawerToggle = addButton(primaryActions, t("reader.sel.collapseTools"), () => {
      this.userToggledDrawer = true;
      this.drawerOpen = !this.drawerOpen;
      this.applyDrawerState();
    }, "selection-drawer-toggle");
    this.drawerToggle.title = t("reader.sel.drawerToggleTitle");

    this.helpBadge = textElement("span", "selection-help-badge", "?");
    this.helpBadge.tabIndex = 0;
    this.helpBadge.setAttribute("aria-label", t("reader.sel.helpAria"));
    this.helpBadge.title = t("reader.sel.helpTitle");
    primaryActions.append(this.helpBadge);

    this.status.className = "selection-status-text";
    this.status.setAttribute("role", "status");
    primaryBar.append(this.status, primaryActions);

    this.discoveryStatus.setAttribute("aria-live", "polite");
    this.discoveryStatus.className = "discovery-status";
    this.result.className = "selection-source";
    this.result.hidden = true;
    this.discoveryResult.className = "discovery-result";
    this.discoveryResult.hidden = true;
    this.patchReviewHost.className = "markdown-patch-host";
    this.patchReviewHost.hidden = true;
    this.panel.append(
      primaryBar,
      this.discoveryDrawer,
      this.discoveryStatus,
      this.result,
      this.patchReviewHost,
      this.discoveryResult,
    );
    article.addEventListener("click", this.onClick);
    article.addEventListener("keydown", this.onKey);
    window.addEventListener("resize", this.onWindowResize);
    window.addEventListener(LOCALE_CHANGED, this.onLocaleChange);
    this.unsubscribeSettings = eventBus.on("workspace-settings-changed", (settings) => {
      this.onWorkspaceSettings(new CustomEvent(WORKSPACE_SETTINGS_CHANGED, { detail: settings }));
    });
    this.discoveryTimer = window.setInterval(() => void this.syncActiveDiscovery(), 1200);
    void this.syncActiveDiscovery();
    void this.loadWorkspacePolicy();
    this.syncDrawerForEnvironment();
    this.refresh();
    if (patch?.mode === "manual") void this.openSidecarPatchReview(patch.runId);
    else if (patch) void this.openWorkflowPatchReview(patch.runId);
    else void this.loadPendingPatchReview();
  }

  private async openSidecarPatchReview(runId: string): Promise<void> {
    try {
      const review = await invoke<MarkdownPatchReviewView>("get_markdown_patch_review", { runId });
      if (this.disposed) return;
      this.patchReviewHost.hidden = false;
      this.patchReviewHost.replaceChildren(textElement("h3", "", t("reader.sel.patchCalibrationHeading")));
      if (review.patch_set && review.patch_set_id && review.status === "proposed") this.renderMarkdownPatchReview(review, "manual");
      else this.patchReviewHost.append(textElement("p", "markdown-patch-review-status", review.message ?? markdownPatchStatusLabel(review.status)));
    } catch (error) {
      if (!this.disposed) {
        this.patchReviewHost.hidden = false;
        this.patchReviewHost.replaceChildren(textElement("p", "markdown-patch-review-status", t("reader.sel.patchReadFailed", { reason: String(error) })));
      }
    }
  }

  private async loadPendingPatchReview(): Promise<void> {
    try {
      const review = await invoke<MarkdownPatchReviewView | null>("get_pending_markdown_patch_review", {
        artifactId: this.data.snapshot.artifact_id,
      });
      if (this.disposed || review === null || !this.patchReviewHost.hidden) return;
      this.showWorkflowPatchReview(review, t("reader.sel.pendingPatchIntro"));
    } catch {
      // Recovery is best effort; the run stays paused in SQLite.
    }
  }

  private async openWorkflowPatchReview(runId: string): Promise<void> {
    try {
      const review = await invoke<MarkdownPatchReviewView>("get_markdown_patch_review", { runId });
      if (!this.disposed) this.showWorkflowPatchReview(review, t("reader.sel.workflowPatchIntro"));
    } catch (error) {
      if (!this.disposed) {
        this.patchReviewHost.hidden = false;
        this.patchReviewHost.replaceChildren(textElement("p", "markdown-patch-review-status", t("reader.sel.pendingPatchReadFailed", { reason: String(error) })));
      }
    }
  }

  private showWorkflowPatchReview(review: MarkdownPatchReviewView, intro: string): void {
    this.patchReviewHost.hidden = false;
    this.patchReviewHost.replaceChildren(
      textElement("h3", "", t("reader.sel.pausedPatchHeading")),
      textElement("p", "discovery-summary", intro),
    );
    if (review.patch_set && review.patch_set_id && review.status === "proposed") {
      this.renderMarkdownPatchReview(review, "workflow");
      return;
    }
    const status = textElement("p", "markdown-patch-review-status", review.message ?? markdownPatchStatusLabel(review.status));
    this.patchReviewHost.append(status);
    if (DECIDED_PATCH_STATUSES.has(review.status)) {
      const actions = textElement("div", "markdown-patch-actions", "");
      const resume = textElement("button", "", t("reader.sel.resumeRecorded"));
      resume.type = "button";
      resume.onclick = () => { resume.disabled = true; void this.resumeAfterPatch(review.run_id, status); };
      actions.append(resume);
      this.patchReviewHost.append(actions);
    }
  }

  private async resumeAfterPatch(runId: string, status: HTMLElement): Promise<void> {
    if (this.pending || this.activeDiscovery !== null) {
      status.textContent = t("reader.sel.discoveryAlreadyRunning");
      return;
    }
    this.pending = true;
    this.discoveryFeedback = t("reader.sel.resumingFeedback");
    status.textContent = t("reader.sel.resumingShort");
    this.refresh();
    try {
      const outcome = await resumeDiscoveryTask<DiscoveryOutcome>(runId);
      eventBus.emit("discovery-runs-changed");
      const source = outcome.view.source;
      // A run finished on the patched artifact introduces new map objects.
      if (source && source.content_hash !== this.data.snapshot.content_hash) {
        eventBus.emit("source-map-changed");
      }
      if (!this.disposed) {
        this.patchReviewHost.hidden = true;
        this.patchReviewHost.replaceChildren();
      }
      this.renderDiscovery(outcome);
    } catch (error) {
      if (!this.disposed) {
        const msg = t("reader.sel.resumeFailed", { reason: String(error) });
        status.textContent = msg;
        this.discoveryFeedback = msg;
        const retry = textElement("button", "discovery-anchor-button", t("reader.sel.retryResume"));
        retry.type = "button";
        retry.onclick = () => { retry.remove(); void this.resumeAfterPatch(runId, status); };
        status.after(retry);
      }
    } finally {
      if (!this.disposed) {
        this.pending = false;
        this.activeDiscovery = null;
        this.refresh();
        void this.syncActiveDiscovery();
      }
    }
  }

  setOnSelectionChange(listener: (() => void) | undefined): void {
    this.onSelectionChange = listener;
  }

  setOnEditErrata(listener: ((range: { first: number; last: number }) => void) | undefined): void {
    this.onEditErrata = listener;
  }

  isWholeSelection(): boolean {
    return this.whole;
  }

  clearSelection(): void {
    this.current = this.first = this.last = this.shiftAnchor = -1;
    this.selectedViaShift = false;
    this.whole = false;
    this.changed();
  }

  private inSplitReader(): boolean {
    return Boolean(this.panel.closest("#ink-split-reader"));
  }

  private syncDrawerForEnvironment(): void {
    if (this.activeDiscovery !== null || !this.result.hidden) {
      this.drawerOpen = true;
    } else if (!this.userToggledDrawer) {
      this.drawerOpen = !this.inSplitReader();
    }
    this.applyDrawerState();
  }

  private applyDrawerState(): void {
    this.discoveryDrawer.hidden = !this.drawerOpen;
    this.drawerToggle.setAttribute("aria-expanded", String(this.drawerOpen));
    this.drawerToggle.textContent = this.drawerOpen ? t("reader.sel.collapseTools") : t("reader.sel.expandTools");
  }

  private onWindowResize = (): void => {
    if (!this.disposed) this.syncDrawerForEnvironment();
  };

  private onLocaleChange = (): void => {
    if (this.disposed) return;
    this.panel.setAttribute("aria-label", t("reader.sel.panelAria"));
    this.startButton.textContent = t("reader.sel.setStart");
    this.endButton.textContent = t("reader.sel.setEnd");
    this.wholeButton.textContent = t("reader.sel.selectWhole");
    this.clearButton.textContent = t("reader.sel.clear");
    this.policy.setAttribute("aria-label", t("reader.sel.policyAria"));
    if (this.policy.options[0]) this.policy.options[0].text = t("reader.sel.policyAskOption");
    if (this.policy.options[1]) this.policy.options[1].text = t("reader.sel.policyManualOption");
    if (this.policy.options[2]) this.policy.options[2].text = t("reader.sel.policyAutoOption");
    this.settingsButton.textContent = t("reader.sel.openSettings");
    this.validate.textContent = t("reader.sel.buildInput");
    this.discover.textContent = t("reader.sel.runDiscovery");
    if (this.handwriteButton) {
      this.handwriteButton.textContent = t("reader.sel.handwrite");
      this.handwriteButton.title = t("reader.sel.handwriteTitle");
    }
    if (this.openPdfButton) {
      this.openPdfButton.textContent = t("reader.sel.locatePdf");
      this.openPdfButton.title = t("reader.sel.locatePdfTitle");
    }
    this.drawerToggle.title = t("reader.sel.drawerToggleTitle");
    this.helpBadge.setAttribute("aria-label", t("reader.sel.helpAria"));
    this.helpBadge.title = t("reader.sel.helpTitle");
    this.updatePolicyLabelText();
    this.applyDrawerState();
    this.refresh();
  };

  dispose(): void {
    this.disposed = true; this.version++;
    this.article.removeEventListener("click", this.onClick);
    this.article.removeEventListener("keydown", this.onKey);
    window.removeEventListener("resize", this.onWindowResize);
    window.removeEventListener(LOCALE_CHANGED, this.onLocaleChange);
    this.unsubscribeSettings?.();
    window.clearInterval(this.discoveryTimer);
    this.panel.remove();
  }

  private onClick = (event: Event): void => {
    const target = event.target as Element | null;
    if (!target || target.closest(".block-action-pill, .ink-block-marker, .page-marker-jump, .unit-map-badge-row, .errata-block-badge, .errata-inline-editor, .errata-diff-popover")) return;
    const block = target.closest<HTMLElement>("[data-source-block]");
    if (!block || !this.article.contains(block)) return;
    const index = this.indexes.get(block.dataset.sourceBlock ?? "") ?? -1;
    if (index < 0) return;

    const isShift = event instanceof MouseEvent && event.shiftKey;
    if (isShift && this.data.blocks[index]?.kind !== "page_marker") {
      window.getSelection()?.removeAllRanges();
      const rawAnchor = this.shiftAnchor >= 0
        ? this.shiftAnchor
        : this.first >= 0
          ? this.first
          : this.current >= 0
            ? this.current
            : index;
      const anchor = this.data.blocks[rawAnchor]?.kind === "page_marker" ? index : rawAnchor;
      this.shiftAnchor = anchor;
      this.current = index;
      this.first = Math.min(anchor, index);
      this.last = Math.max(anchor, index);
      this.whole = false;
      this.selectedViaShift = true;
      this.changed();
      return;
    }

    this.current = index;
    if (this.data.blocks[index]?.kind !== "page_marker") {
      this.shiftAnchor = index;
    }
    if (this.selectedViaShift) {
      this.first = -1;
      this.last = -1;
      this.whole = false;
      this.selectedViaShift = false;
      this.changed();
      return;
    }
    this.refresh();
  };
  private onKey = (event: KeyboardEvent): void => {
    const target = event.target as HTMLElement | null;
    if (target && (target.closest(".errata-inline-editor, .errata-diff-popover") || ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName) || target.isContentEditable)) {
      return;
    }
    if (event.key === "Escape" && !event.defaultPrevented && (this.current >= 0 || this.first >= 0 || this.last >= 0)) {
      event.preventDefault();
      this.clearSelection();
      return;
    }
    if ((event.key === "e" || event.key === "E") && !event.ctrlKey && !event.metaKey && !event.altKey && this.onEditErrata) {
      const range = this.targetRange();
      if (range && !this.whole) {
        event.preventDefault();
        this.onEditErrata(range);
        return;
      }
    }
    if ((event.key === "Enter" || event.key === " ") && target?.hasAttribute("data-source-block")) {
      event.preventDefault(); this.onClick(event);
    }
  };

  private changed(): void {
    this.version++; this.pending = false; this.feedback = null;
    this.discoveryFeedback = null;
    this.result.hidden = true; this.result.textContent = ""; this.refresh();
    this.discoveryResult.hidden = true; this.discoveryResult.replaceChildren();
  }

  private onWorkspaceSettings = (event: Event): void => {
    this.applyWorkspaceSettings((event as CustomEvent<WorkspaceSettings>).detail);
  };

  private async loadWorkspacePolicy(): Promise<void> {
    try {
      const settings = await getWorkspaceSettings();
      if (!this.disposed) {
        this.discoveryTimeoutSeconds = settings.discovery_timeout_seconds;
        if (!this.policyTouched) {
          this.applyAdmissionPreference(settings.discovery_admission);
        }
      }
    } catch {
      // The safe review-before-publish default remains selected.
    }
  }

  private applyWorkspaceSettings(settings: WorkspaceSettings): void {
    this.discoveryTimeoutSeconds = settings.discovery_timeout_seconds;
    this.applyAdmissionPreference(settings.discovery_admission);
  }

  private updatePolicyLabelText(): void {
    this.policyLabel.textContent = this.askEachRun
      ? t("reader.sel.policyLabelAsk")
      : this.lastAdmissionPreference === "automatic_candidate"
        ? t("reader.sel.policyLabelAuto")
        : t("reader.sel.policyLabelManual");
  }

  private applyAdmissionPreference(preference: DiscoveryAdmissionPreference): void {
    this.lastAdmissionPreference = preference;
    this.askEachRun = preference === "ask_each_run";
    this.policy.value = this.askEachRun ? "review_before_publish" : preference;
    this.updatePolicyLabelText();
    this.policyTouched = false;
    this.refresh();
  }

  /**
   * Block range for a note (§6.5). Without `index`: the block selection, or
   * else the current block. With `index` (a right-click): the selection when
   * the click is inside it, otherwise only that block. Ranges made only of
   * page markers are not linkable.
   */
  targetRange(index?: number): { first: number; last: number } | null {
    const valid = this.first >= 0 && this.last >= this.first && this.last < this.data.blocks.length;
    let range: { first: number; last: number } | null;
    if (index === undefined) range = valid ? { first: this.first, last: this.last } : this.current >= 0 ? { first: this.current, last: this.current } : null;
    else if (index < 0 || index >= this.data.blocks.length) range = null;
    else range = valid && index >= this.first && index <= this.last ? { first: this.first, last: this.last } : { first: index, last: index };
    if (!range) return null;
    const blocks = this.data.blocks.slice(range.first, range.last + 1);
    return blocks.some(block => block.kind !== "page_marker") ? range : null;
  }

  notifyFeedback(message: string): void {
    this.feedback = message;
    this.refresh();
  }

  refresh(): void {
    const valid = this.first >= 0 && this.last >= this.first && this.data.blocks.length > 0;
    if (this.handwriteButton) this.handwriteButton.disabled = this.targetRange() === null;
    if (this.openPdfButton) {
      this.openPdfButton.disabled = (this.targetRange() ?? this.fallbackPdfRange ?? null) === null;
    }
    const admissionSelected = this.policy.value === "review_before_publish"
      || this.policy.value === "automatic_candidate";
    this.validate.disabled = !valid || !admissionSelected || this.pending;
    this.discover.disabled = !valid || !admissionSelected || this.pending || this.launching || this.activeDiscovery !== null;
    this.policy.disabled = this.pending || this.activeDiscovery !== null;
    this.startButton.disabled = this.endButton.disabled = this.current < 0;
    this.article.querySelectorAll<HTMLElement>("[data-source-block]").forEach(block => {
      const i = this.indexes.get(block.dataset.sourceBlock ?? "") ?? -1;
      block.classList.toggle("is-current-block", i === this.current);
      block.classList.toggle("is-selected-block", valid && i >= this.first && i <= this.last);
    });
    this.status.textContent = this.feedback ?? (valid
      ? admissionSelected
        ? t("reader.sel.statusSelected", {
            range: this.whole
              ? t("reader.sel.wholeLabel")
              : t("reader.sel.blockRangeLabel", { first: this.first + 1, last: this.last + 1 }),
          })
        : t("reader.sel.statusChoosePolicy")
      : this.first >= 0 && this.last >= 0
        ? t("reader.sel.statusEndBeforeStart")
        : this.current >= 0
          ? t("reader.sel.statusCurrentBlock", { index: this.current + 1 })
          : t("reader.sel.statusEmpty"));
    this.discoveryStatus.textContent = this.activeDiscovery !== null
      ? this.activeDiscoveryText(this.activeDiscovery)
      : this.discoveryFeedback ?? "";
    this.syncDrawerForEnvironment();
    this.onSelectionChange?.();
  }

  private activeDiscoveryText(task: ActiveDiscoveryTask): string {
    const phaseKey = DISCOVERY_PHASE_KEYS[task.phase];
    const phase = phaseKey ? t(phaseKey) : task.phase;
    const batch = task.batch_index && task.batch_total
      ? t("reader.sel.activeBatch", { index: task.batch_index, total: task.batch_total })
      : "";
    const facts = task.total_tasks > 0
      ? t("reader.sel.activeFacts", { done: task.completed_tasks, total: task.total_tasks })
      : "";
    return t("reader.sel.activeSummary", {
      phase,
      batch,
      facts,
      profile: task.profile_id,
      seconds: task.request_timeout_seconds,
    });
  }

  private async resolve(): Promise<void> {
    if (this.pending || this.disposed || this.first < 0 || this.last < this.first) return;
    const version = ++this.version;
    const request = this.selectionRequest();
    if (request === null) return;
    this.pending = true; this.feedback = t("reader.sel.verifyingAnchors"); this.refresh();
    try {
      const result = await invoke<DiscoveryInput>("prepare_discovery_input", { request });
      if (this.disposed || version !== this.version) return;
      const range = result.requested.source_range;
      const blockCount = result.requested.segments.filter(segment => segment.segment_kind === "block").length;
      this.feedback = t("reader.sel.inputBuilt", {
        blocks: blockCount,
        bytes: range.end - range.start,
        start: range.start,
        end: range.end,
      });
      this.result.textContent = result.requested.segments.map(segment => segment.text).join("");
      this.result.hidden = false;
    } catch (error) {
      if (!this.disposed && version === this.version) this.feedback = t("reader.sel.inputBuildFailed", { reason: String(error) });
    } finally {
      if (!this.disposed && version === this.version) { this.pending = false; this.refresh(); }
    }
  }

  private selectionRequest(): SelectionRequest | null {
    if (this.first < 0 || this.last < this.first || this.data.blocks.length === 0) return null;
    if (this.policy.value !== "review_before_publish" && this.policy.value !== "automatic_candidate") {
      this.feedback = t("reader.sel.needPolicy");
      this.refresh();
      return null;
    }
    return {
      version: "mathscape-discovery-selection-1",
      snapshot: this.data.snapshot,
      selector: this.whole
        ? { kind: "whole_document" }
        : {
            kind: "block_range",
            first: this.data.blocks[this.first].id,
            last: this.data.blocks[this.last].id,
          },
      admission: this.policy.value as SelectionRequest["admission"],
    };
  }

  private async syncActiveDiscovery(): Promise<void> {
    if (this.disposed || this.pending || this.pollingDiscovery) return;
    this.pollingDiscovery = true;
    try {
      const active = await invoke<ActiveDiscoveryTask | null>("get_active_discovery");
      if (this.disposed || this.pending) return;
      if (JSON.stringify(active) !== JSON.stringify(this.activeDiscovery)) {
        this.activeDiscovery = active;
        this.refresh();
      }
    } catch {
      // Keep the last known state across transient IPC failures.
    } finally {
      this.pollingDiscovery = false;
    }
  }

  private async runDiscovery(): Promise<void> {
    if (this.pending || this.launching || this.disposed || this.activeDiscovery !== null) return;
    this.launching = true; this.refresh();
    // Read the latest policy even if a settings event was missed.
    try { this.applyWorkspaceSettings(await getWorkspaceSettings()); }
    catch { this.launching = false; this.discoveryFeedback = t("reader.sel.settingsReadFailed"); this.refresh(); return; }
    if (this.disposed) return;
    if (this.askEachRun) {
      const admission = await askAdmission();
      if (admission === null || this.disposed) { this.launching = false; this.refresh(); return; }
      this.policy.value = admission;
    }
    this.launching = false;
    const selection = this.selectionRequest();
    if (selection === null) return;
    const version = ++this.version;
    this.pending = true;
    this.discoveryFeedback = t("reader.sel.runningFeedback", { seconds: this.discoveryTimeoutSeconds });
    this.discoveryResult.hidden = true;
    this.discoveryResult.replaceChildren();
    this.refresh();
    try {
      const outcome = await runDiscoveryTask<DiscoveryOutcome>({ selection, profile_id: null });
      eventBus.emit("discovery-runs-changed");
      if (this.disposed || version !== this.version) return;
      this.renderDiscovery(outcome);
    } catch (error) {
      if (!this.disposed && version === this.version) {
        this.discoveryFeedback = t("reader.sel.startFailed", { reason: String(error) });
      }
    } finally {
      if (!this.disposed && version === this.version) {
        this.pending = false;
        this.activeDiscovery = null;
        this.refresh();
        void this.syncActiveDiscovery();
      }
    }
  }

  private renderDiscovery(outcome: DiscoveryOutcome): void {
    const view = outcome.view;
    if (outcome.outcome === "awaiting_patch_review") {
      this.discoveryFeedback = t("reader.sel.awaitingPatchFeedback", { units: view.units.length });
      if (outcome.run.run_id) void this.openWorkflowPatchReview(outcome.run.run_id);
      return;
    }
    this.discoveryFeedback = t("reader.sel.doneFeedback", {
      status: workflowStatusLabel(outcome.outcome),
      units: view.units.length,
      relations: view.relations.length,
      references: view.references.length,
    });
    const open = textElement("button", "discovery-anchor-button", t("reader.sel.openReviewBtn"));
    open.type = "button";
    open.onclick = () => openReviewWorkspace(outcome);
    this.discoveryResult.replaceChildren(
      textElement("p", "discovery-summary", t("reader.sel.doneSummary", {
        status: workflowStatusLabel(outcome.outcome),
        units: view.units.length,
        pending: view.pending_tasks.length,
      })),
      open,
    );
    this.discoveryResult.hidden = false;
    openReviewWorkspace(outcome);
  }

  /**
   * The patch's enclosing physical block in the base Markdown, split around
   * the patched bytes. Null when the reader shows a different snapshot.
   */
  private patchBlockContext(patchSet: MarkdownPatchSetView, patch: MarkdownPatchProposalView): { before: string; after: string } | null {
    const base = patchSet.base_snapshot;
    const snapshot = this.data.snapshot;
    if (base.artifact_id !== snapshot.artifact_id || base.content_hash !== snapshot.content_hash) return null;
    const block = this.data.blocks.find(candidate => candidate.range.start <= patch.range.start && patch.range.end <= candidate.range.end);
    if (!block) return null;
    const bytes = new TextEncoder().encode(this.data.source);
    const decoder = new TextDecoder("utf-8", { fatal: true });
    try {
      if (decoder.decode(bytes.subarray(patch.range.start, patch.range.end)) !== patch.old_text) return null;
      return {
        before: decoder.decode(bytes.subarray(block.range.start, patch.range.start)),
        after: decoder.decode(bytes.subarray(patch.range.end, block.range.end)),
      };
    } catch {
      return null;
    }
  }

  private patchComparison(patchSet: MarkdownPatchSetView, patch: MarkdownPatchProposalView, replacement: HTMLTextAreaElement): HTMLElement {
    const context = this.patchBlockContext(patchSet, patch) ?? { before: "", after: "" };
    const md = markdownRenderer();
    const compare = textElement("div", "markdown-patch-compare", "");
    const pane = (label: string): HTMLElement => {
      const column = textElement("div", "markdown-patch-pane", "");
      const body = textElement("div", "markdown-body", "");
      column.append(textElement("span", "markdown-patch-pane-label", label), body);
      compare.append(column);
      return body;
    };
    const original = pane(t("reader.sel.paneOriginal"));
    const revised = pane(t("reader.sel.paneRevised"));
    const inline = textElement("pre", "markdown-patch-inline", "");
    const render = (): void => {
      // Keep the complete enclosing block so Markdown and KaTeX retain their
      // original context, but inject renderer-only anchors around the changed
      // fragment. The renderer turns those anchors into old/new highlights.
      original.innerHTML = md.render(markdownPatchSource(context.before, patch.old_text, context.after, "old"));
      revised.innerHTML = md.render(markdownPatchSource(context.before, replacement.value, context.after, "new"));
      inline.replaceChildren(
        document.createTextNode(this.tail(context.before, 80)),
        textElement("del", "", patch.old_text),
        textElement("ins", "", replacement.value),
        document.createTextNode(this.head(context.after, 80)),
      );
    };
    replacement.addEventListener("input", render);
    render();
    const wrapper = textElement("div", "markdown-patch-comparison", "");
    wrapper.append(inline, compare);
    return wrapper;
  }

  private renderMarkdownPatchReview(review: MarkdownPatchReviewView, mode: "manual" | "workflow" = "manual"): void {
    const patchSet = review.patch_set;
    if (!patchSet || !review.patch_set_id) return;
    const workflow = mode === "workflow";
    const section = textElement("section", "markdown-patch-review", "");
    const heading = textElement("div", "markdown-patch-heading", "");
    heading.append(
      textElement("h4", "", t("reader.sel.patchReviewHeading")),
      textElement("span", "markdown-patch-meta", t("reader.sel.patchMeta", { count: patchSet.patches.length, fingerprint: patchSet.fingerprint })),
    );
    section.append(
      heading,
      textElement("p", "markdown-patch-help", t("reader.sel.patchHelp")),
    );
    const rows = textElement("div", "markdown-patch-list", "");
    const replacements = new Map<string, HTMLTextAreaElement>();
    const selected = new Map<string, HTMLInputElement>();
    for (const patch of patchSet.patches) {
      const row = textElement("article", "markdown-patch-item", "");
      const top = textElement("div", "markdown-patch-item-heading", "");
      const checkbox = document.createElement("input");
      checkbox.type = "checkbox";
      checkbox.checked = true;
      checkbox.setAttribute("aria-label", t("reader.sel.acceptPatchAria", { ref: patch.patch_ref }));
      selected.set(patch.patch_ref, checkbox);
      top.append(
        checkbox,
        textElement("strong", "", `${patch.patch_ref} · ${patch.issue_ref}`),
        textElement("span", "markdown-patch-range", `[${patch.range.start}, ${patch.range.end})`),
      );
      const old = textElement("pre", "markdown-patch-old", patch.old_text);
      const textarea = document.createElement("textarea");
      textarea.className = "markdown-patch-replacement";
      textarea.value = patch.replacement;
      textarea.rows = Math.max(2, Math.min(8, patch.replacement.split("\n").length + 1));
      textarea.setAttribute("aria-label", `${patch.patch_ref} replacement`);
      replacements.set(patch.patch_ref, textarea);
      row.append(
        top,
        textElement("span", "markdown-patch-rationale", patch.rationale),
        old,
        textarea,
        this.patchComparison(patchSet, patch, textarea),
      );
      rows.append(row);
    }
    const actions = textElement("div", "markdown-patch-actions", "");
    const previewButton = textElement("button", "", t("reader.sel.previewCheckBtn"));
    const acceptButton = textElement("button", "", workflow ? t("reader.sel.applyAndContinueBtn") : t("reader.sel.applyBtn"));
    const rejectButton = textElement("button", "", workflow ? t("reader.sel.rejectAndContinueBtn") : t("reader.sel.rejectAllBtn"));
    const status = textElement("p", "markdown-patch-review-status", "");
    const diff = textElement("details", "markdown-patch-diff", "");
    const diffSummary = document.createElement("summary"); diffSummary.textContent = t("reader.sel.viewRawDiff");
    const original = textElement("pre", "markdown-patch-original", "");
    const revised = textElement("pre", "markdown-patch-revised", "");
    diff.append(diffSummary, original, revised);
    const values = (): Record<string, string> => Object.fromEntries(
      [...replacements.entries()].map(([ref, input]) => [ref, input.value]),
    );
    const chosen = (): string[] => [...selected.entries()]
      .filter(([, checkbox]) => checkbox.checked)
      .map(([ref]) => ref);
    const showSafety = (safety: MarkdownPatchSafetyView): void => {
      const sep = t("review.sep.semi");
      const diagnostics = safety.diagnostics.length > 0
        ? `${sep}${safety.diagnostics.map(item => `${item.code}: ${item.message}`).join(sep)}`
        : "";
      status.textContent = `${safety.status === "safe_for_b" ? t("reader.sel.safeForB") : t("reader.sel.needRebuildUnits")}${diagnostics}`;
    };
    previewButton.onclick = async () => {
      previewButton.disabled = acceptButton.disabled = rejectButton.disabled = true;
      status.textContent = t("reader.sel.checkingPreview");
      try {
        const preview = await invoke<MarkdownPatchPreviewView>("preview_markdown_patch", {
          request: { run_id: review.run_id, patch_set_id: review.patch_set_id, replacements: values() },
        });
        patchSet.fingerprint = preview.patch_set_fingerprint;
        const meta = heading.querySelector<HTMLElement>(".markdown-patch-meta");
        if (meta) meta.textContent = t("reader.sel.patchMeta", { count: patchSet.patches.length, fingerprint: patchSet.fingerprint });
        original.textContent = preview.original;
        revised.textContent = preview.revised;
        showSafety(preview.safety);
      } catch (error) {
        status.textContent = t("reader.sel.previewFailed", { reason: String(error) });
      } finally {
        previewButton.disabled = acceptButton.disabled = rejectButton.disabled = false;
      }
    };
    const submit = async (acceptedPatchRefs: string[]): Promise<void> => {
      previewButton.disabled = acceptButton.disabled = rejectButton.disabled = true;
      status.textContent = acceptedPatchRefs.length > 0 ? t("reader.sel.applyingPatches") : t("reader.sel.recordingReject");
      try {
        const receipt = await invoke<MarkdownPatchReceiptView>("submit_markdown_patch_decision", {
          request: {
            run_id: review.run_id,
            patch_set_id: review.patch_set_id,
            expected_patch_fingerprint: patchSet.fingerprint,
            accepted_patch_refs: acceptedPatchRefs,
            replacements: values(),
          },
        });
        section.classList.add("is-finished");
        acceptButton.disabled = rejectButton.disabled = true;
        const errataIds = receipt.applied_errata_ids ?? [];
        const asErrata = receipt.status === "applied"
          && (errataIds.length > 0 || receipt.patched_artifact_id === receipt.base_artifact_id);
        if (asErrata && errataIds.length > 0) {
          // The canonical reader, ink cards and map review badges reload the
          // effective text; the physical snapshot itself is unchanged.
          eventBus.emit("markdown-errata-changed", {
            artifactId: receipt.base_artifact_id ?? this.data.snapshot.artifact_id,
            errataId: errataIds[0],
            action: "discovery_patch",
            affectedUnitIds: [],
          });
        }
        // Legacy promotion only: a map refresh closes this reader.
        if (receipt.status === "applied" && !asErrata && !workflow) eventBus.emit("source-map-changed");
        const appliedText = asErrata
          ? t("reader.sel.appliedAsErrata", { count: errataIds.length })
          : t("reader.sel.appliedNewMarkdown", { id: receipt.patched_artifact_id ?? "" });
        if (workflow) {
          status.textContent = receipt.status === "applied"
            ? t("reader.sel.workflowApplied", { applied: appliedText })
            : t("reader.sel.workflowRejected");
          void this.resumeAfterPatch(review.run_id, status);
          return;
        }
        status.textContent = receipt.status === "applied"
          ? (asErrata
              ? t("reader.sel.manualAppliedErrata", { applied: appliedText })
              : t("reader.sel.manualAppliedNew", { id: receipt.patched_artifact_id ?? t("reader.sel.newMarkdownFallback") }))
          : t("reader.sel.manualRejected");
      } catch (error) {
        status.textContent = t("reader.sel.submitFailed", { reason: String(error) });
        previewButton.disabled = acceptButton.disabled = rejectButton.disabled = false;
      }
    };
    acceptButton.onclick = () => void submit(chosen());
    rejectButton.onclick = () => void submit([]);
    actions.append(previewButton, acceptButton, rejectButton);
    section.append(rows, actions, status, diff);
    this.patchReviewHost.append(section);
    void previewButton.click();
  }

  private head(value: string, count: number): string {
    return [...value].slice(0, count).join("");
  }

  private tail(value: string, count: number): string {
    const characters = [...value];
    return characters.slice(Math.max(0, characters.length - count)).join("");
  }
}
