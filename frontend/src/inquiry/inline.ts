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
 * - Receipts (details of a question): the user's own demonstrations. Body
 *   and source are frozen once saved; the user self-assesses them, tells
 *   小π (a `feynman_align` listening round in the dialogue, whose reply is
 *   copied back here) and marks the question understood only with an
 *   understood receipt.
 *
 * Only the user writes inquiries and receipts; agents read them with
 * `inquiry.list`.
 */
import { textElement } from "../core/dom";
import { eventBus } from "../core/events";
import { errorMessage } from "../core/ipc";
import { t, type MessageKey } from "../i18n";
import { renderBubbleHtml } from "../sandbox/bubble";
import { openPiLab, openPiLabSage, openPiLabSketch } from "../sandbox/pi-lab";
import {
  extractUrlsFromText, freezeMountedFiles, lines, listMountedRootEntries, pickCurationDirectory,
  registerShelfItem, shortLocator,
  type CurationItem, type CurationScope, type MountedDirListing, type MountedRootEntry,
} from "../curation/api";
import {
  INQUIRY_MODES, SELF_ASSESSMENTS, SETTABLE_STATUSES, attachChangeSet, createInquiry, createReceipt,
  detachInquiryRoot, listInquiries, mountInquiryRoot, readMathScene, readMathSketch, readSageReceipt,
  resolveInquiry, updateInquiry, updateReceipt, withdrawReceipt,
  type InquiryBoard, type InquiryMode, type InquiryMountedRoot, type InquiryReceipt,
  type InquiryStatus, type InquiryView, type ReceiptForm, type ReceiptUpdate, type SelfAssessment,
} from "./api";
import {
  GROUP_FORMS, MAX_INQUIRY_DEPTH, RECEIPT_GROUPS, ancestorsOf, assessmentLabel, canResolve, childrenOf, coverState, coverableObjects, depthOf, focusCapsuleParts, formLabel, groupLabel, groupOf, inquiryBreadcrumb, isCodeForm,
  lensObjects, lensScopeViews, modeHint, modeLabel, modeRequirement, parentOf, questionText, receiptCoveredObjects, receiptMarkdown, receiptSummary,
  statusLabel, subInquiryProgress, understoodReceipts,
  type ReceiptGroup,
} from "./model";
import { listInkDocuments, type StoredInkDocumentSummary } from "../ink/persistence";
import {
  listHostStudyAssets,
  type FocusedInquiryContext,
  type ResolvedStudyAssetLink,
} from "../study-assets/api";
import { renderStudyAssetCard } from "../study-assets/asset-card";
import { openAttachLibraryAssetDialog } from "../study-assets/attach-dialog";
import { offerCard, RoutePanel } from "./route-panel";
import { WorkingClaimPanel } from "./working-claim";
import { newRoute, type RouteOffer } from "./study-route";
import "./inline.css";

type Toast = (message: string, kind: "success" | "error") => void;
/** Starts a listening round for a receipt in the dialogue; false when refused. */
type Listen = (receiptId: string) => Promise<boolean>;
/** Starts a curation round the user asked for; false when refused. */
type Curate = (scope: CurationScope) => Promise<boolean>;

export interface InquiryDockExtras {
  getSessionId?: () => string | null;
  onAskPrompt?: (prompt: string, inquiryId: string) => void;
  onShelfChanged?: () => void;
  onJumpToRound?: (threadId: string | null, roundId: string) => void;
  onOpenChange?: (open: boolean) => void;
  onCountChange?: (count: number) => void;
}

interface CurationDraft {
  inquiryId: string;
  roots: string[];
  alsoMount: boolean;
  urls: string;
  queries: string;
  network: boolean;
  reason: string;
}

/** A transcript line the user may keep as a receipt. */
export interface MessageForReceipt {
  text: string;
  ts: string;
  thread_id?: string | null;
}

interface ReceiptDraft {
  inquiryId: string;
  group: ReceiptGroup;
  form: ReceiptForm;
  body: string;
  snapshotId: string | null;
  referencedShelfPaths: string[];
}

interface MountListingState {
  relDir: string;
  loading: boolean;
  error: string | null;
  listing: MountedDirListing | null;
}

interface FreezeCandidate {
  mountId: string;
  relPath: string;
  name: string;
}

const FOCUS_KEY = "mathscape:inquiry-focus:";
/** Fired on `capsule` whenever the focused question (or its board) changes. */
export const INQUIRY_FOCUS_EVENT = "inquiry-focus-change";
const SUMMARY_CHARS = 42;
let lastFocusedInquiryId: string | null = null;

/** Most recently focused inquiry id across the dock (for Ink -> Inquiry prefill). */
export function getLastFocusedInquiryId(): string | null {
  return lastFocusedInquiryId;
}

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, className = "", text = "") => textElement(tag, className, text);

function button(label: string, className: string, onClick: () => void): HTMLButtonElement {
  const node = el("button", className, label);
  node.type = "button";
  node.onclick = onClick;
  return node;
}

/** Pill segmented control (no native select). */
function segmented<T extends string>(
  values: T[], current: T | null, label: (value: T) => string, onPick: (value: T) => void, ariaLabel: string,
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
    const index = Math.max(0, pills.findIndex(pill => pill.classList.contains("is-selected")));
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
  if (!pills.some(pill => pill.tabIndex === 0) && pills[0]) pills[0].tabIndex = 0;
  group.append(...pills);
  return group;
}

const summary = (text: string) => (text.length > SUMMARY_CHARS ? `${text.slice(0, SUMMARY_CHARS)}…` : text);

export class InquiryDock {
  /** Collapsible region; mount it between the dock header and body. */
  readonly panel = el("section", "inquiry-inline");
  /** Focus capsule; mount it right above the composer input. */
  readonly capsule = el("div", "inquiry-focus-slot");
  private readonly capsuleInner = el("div", "inquiry-focus-inner");
  private readonly claimBarSlot = el("div", "working-claim-slot");
  private readonly inner = el("div", "inquiry-inline-inner");
  private investigationId: string | null = null;
  private board: InquiryBoard | null = null;
  private focused: string | null = null;
  private mode: InquiryMode = "unblock";
  private expandedId: string | null = null;
  private showExplorations = false;
  private busy = false;
  private draft: ReceiptDraft | null = null;
  private readonly openFeedback = new Set<string>();
  private pendingWithdraw: string | null = null;
  private resolving: { inquiryId: string; summary: string; freezeKeys: Set<string> } | null = null;
  /** The question whose map lens is on. */
  private lensId: string | null = null;
  private curationDraft: CurationDraft | null = null;
  private readonly workingShelfItems = new Set<string>();
  private readonly addedFollowUps = new Set<string>();
  private readonly expandedMounts = new Set<string>();
  private readonly mountListings = new Map<string, MountListingState>();
  private readonly freezingFiles = new Set<string>();
  private readonly browsedMountedFiles = new Map<string, Map<string, FreezeCandidate>>();
  private readonly subDraftMode = new Map<string, InquiryMode>();
  private readonly subDraftText = new Map<string, string>();
  /** Persistent open/closed states for collapsible sections across re-renders. */
  private readonly openShelfPickers = new Set<string>();
  private readonly materialsOpenPref = new Map<string, boolean>();
  private readonly experimentsOpenPref = new Map<string, boolean>();
  /** Cached active ink documents for 「关联手稿」 chips and picker. */
  private inkDocsCache: StoredInkDocumentSummary[] | null = null;
  private inkPickerForInquiry: string | null = null;
  /** Cached Batch 4A study assets attached to inquiries (rendered in place to protect receipt drafts). */
  private readonly studyAssetsCache = new Map<string, ResolvedStudyAssetLink[]>();
  private readonly studyAssetsTokens = new Map<string, number>();
  /** Unsent text of the new-question box, kept across re-renders. */
  private newText = "";
  /** Background updates wait for typing or a pending button click to finish. */
  private refreshPending = false;
  private pendingPress: AbortController | null = null;
  private routes: RoutePanel | null = null;
  private claims: WorkingClaimPanel | null = null;

  routeSuggestion(offer: RouteOffer): HTMLElement | null {
    if (!this.investigationId) return null;
    const id = this.investigationId;
    return offerCard(offer, id, {
      focusedInquiryId: () => this.focused,
      onAdopt: async (accepted, inquiryId, mode) => {
        if (this.investigationId !== id || !this.routes) return "error";
        return this.routes.adoptOffer(accepted, inquiryId, mode);
      },
      onPreview: index => {
        if (this.investigationId === id) this.previewRoute(offer, index);
      },
      toast: this.toast,
    });
  }

  private previewRoute(offer: RouteOffer, index: number): void {
    if (!this.routes) return;
    this.setOpen(true);
    const route = newRoute(this.focused ?? "", offer);
    this.routes.begin(route, true, route.steps[index]?.id);
    if (!this.board) void this.reload();
  }
  /** Rendered focus-capsule signature; skips DOM replacement when unchanged so clicks aren't swallowed mid-refresh. */
  private capsuleKey: string | null = null;

  private mountKey(inquiryId: string, mountId: string): string {
    return `${inquiryId}\u0000${mountId}`;
  }
  private readonly onDocumentKeydown = (event: KeyboardEvent): void => {
    if (!this.isOpen || event.key !== "Escape" || event.defaultPrevented) return;
    for (const modal of document.querySelectorAll<HTMLElement>(".pi-lab-overlay, [role='dialog'][aria-modal='true']")) {
      if (!modal.closest("[hidden]") && getComputedStyle(modal).display !== "none") return;
    }
    const active = document.activeElement as HTMLElement | null;
    if (
      active &&
      active !== document.body &&
      !this.panel.contains(active) &&
      active !== this.toggleButton &&
      (active.tagName === "INPUT" || active.tagName === "TEXTAREA" || active.isContentEditable)
    ) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    this.collapse(true);
  };

  constructor(
    private readonly toggleButton: HTMLButtonElement,
    private readonly toast: Toast,
    private readonly returnFocus: () => void,
    private readonly listen: Listen,
    private readonly curate: Curate,
    private readonly extras: InquiryDockExtras = {},
  ) {
    this.panel.id = "sandbox-inquiry-panel";
    this.panel.tabIndex = -1;
    this.panel.setAttribute("aria-label", t("inquiry.panel.title"));
    this.panel.append(this.inner);
    this.capsule.append(this.capsuleInner, this.claimBarSlot);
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
    eventBus.on("inquiry-map-lens-closed", () => {
      if (this.lensId === null) return;
      this.lensId = null;
      this.renderCapsule(false);
      if (this.isOpen) this.render();
    });
    // Accepting or discarding proposals elsewhere changes what each question
    // serves; keep an open panel and an active lens in step without waiting
    // for a reopen. Never re-render under the user's cursor.
    eventBus.on("source-map-changed", () => {
      if (!this.isOpen && this.lensId === null) return;
      this.refresh();
    });
    eventBus.on("inquiries-changed", detail => {
      if (detail?.focusInquiryId) this.setFocus(detail.focusInquiryId, true);
      if (detail?.source !== "dock" && this.investigationId) void this.reload();
    });
    eventBus.on("ink-notes-changed", () => {
      this.inkDocsCache = null;
      if (this.isOpen && this.expandedId) this.render();
    });
    eventBus.on("study-assets-changed", (detail) => {
      if (detail && detail.hostKind === "inquiry" && detail.hostId) {
        this.studyAssetsCache.delete(detail.hostId);
      } else {
        this.studyAssetsCache.clear();
      }
      if (this.isOpen && this.expandedId) {
        this.refreshStudyAssetsSectionInPlace(this.expandedId);
      }
    });
    this.panel.addEventListener("focusout", () => this.flushAfterInteraction());
    this.claimBarSlot.addEventListener("focusout", () => this.flushAfterInteraction());
    // WebKit can focus the panel instead of a pressed button. Keep the target
    // alive through click, but don't treat focus on the panel as ongoing input.
    this.panel.addEventListener("pointerdown", event => {
      if (!event.isPrimary || event.button !== 0 || !(event.target instanceof Element) || !event.target.closest("button, summary")) return;
      this.pendingPress?.abort();
      const press = new AbortController();
      this.pendingPress = press;
      const finish = (end: Event) => {
        if (end instanceof PointerEvent && end.pointerId !== event.pointerId) return;
        press.abort();
        this.pendingPress = null;
        this.flushAfterInteraction();
      };
      const options = { capture: true, signal: press.signal };
      window.addEventListener("pointerup", finish, options);
      window.addEventListener("pointercancel", finish, options);
      window.addEventListener("blur", finish, { signal: press.signal });
    }, true);
  }

  private flushAfterInteraction(): void {
    if (!this.refreshPending) return;
    setTimeout(() => {
      if (this.refreshPending && !this.hasActivePanelControl()) this.refresh();
    }, 0);
  }

  private hasActivePanelControl(): boolean {
    if (this.pendingPress) return true;
    const active = document.activeElement;
    return active instanceof HTMLElement
      && (this.panel.contains(active) || this.claimBarSlot.contains(active))
      && (active.matches("textarea, input, select, button") || active.isContentEditable);
  }

  get isOpen(): boolean {
    return this.panel.classList.contains("is-open");
  }

  /** The inquiry the next message is about, if the user focused one. */
  focusedInquiryId(): string | null {
    return this.focused;
  }

  /** Short human label of the currently focused inquiry, if any. */
  focusedInquiryLabel(): string | null {
    const view = this.focusedView();
    if (!view) return null;
    const raw = questionText(view).trim();
    return raw ? summary(raw) : null;
  }

  /** Active inquiry context (focused question, falling back to expanded detail card) for quick-pinning. */
  focusedInquiryContext(): FocusedInquiryContext | null {
    const view =
      this.focusedView() ??
      (this.expandedId
        ? this.board?.inquiries.find((item) => item.inquiry_id === this.expandedId) ?? null
        : null);
    if (!view) return null;
    const raw = questionText(view).trim();
    return { inquiryId: view.inquiry_id, label: raw ? summary(raw) : view.inquiry_id };
  }

  private resolveReceiptTargetInquiryId(explicitInquiryId?: string | null): string | null {
    const inquiries = this.board?.inquiries ?? [];
    const has = (id: string | null | undefined): id is string =>
      Boolean(id && inquiries.some((item) => item.inquiry_id === id));
    if (has(explicitInquiryId)) return explicitInquiryId;
    if (this.draft && has(this.draft.inquiryId)) return this.draft.inquiryId;
    if (has(this.focused)) return this.focused;
    if (has(this.expandedId)) return this.expandedId;
    return null;
  }

  /**
   * Inserts a study-asset excerpt (or highlighted sub-selection) into the target
   * inquiry's editable deduction receipt draft for learner rewriting.
   * Never auto-saves a receipt.
   */
  async insertStudyAssetIntoReceipt(detail: {
    text: string;
    inquiryId?: string | null;
    isSelection?: boolean;
  }): Promise<boolean> {
    const snippet = detail.text.trim();
    if (!snippet) return false;
    if (!this.board && this.investigationId) {
      await this.reload(true);
    }
    const targetId = this.resolveReceiptTargetInquiryId(detail.inquiryId);
    if (!targetId) {
      this.toast(t("studyAssets.toast.noInquiryForReceipt"), "error");
      return false;
    }
    this.expandedId = targetId;
    if (this.draft && this.draft.inquiryId === targetId) {
      const existing = this.draft.body.trimEnd();
      this.draft.body = existing ? `${existing}\n\n${snippet}` : snippet;
    } else {
      this.draft = {
        inquiryId: targetId,
        group: "explanation",
        form: "explain_back",
        body: snippet,
        snapshotId: null,
        referencedShelfPaths: [],
      };
    }
    if (!this.isOpen) this.setOpen(true);
    this.render();
    eventBus.emit("study-shelf-context-changed");
    this.focusReceiptBody();
    this.toast(
      detail.isSelection
        ? t("studyAssets.toast.insertedSelectionToReceipt")
        : t("studyAssets.toast.insertedToReceipt"),
      "success",
    );
    return true;
  }

  /** Focuses the active deduction receipt textarea and places the caret at the end. */
  focusReceiptBody(): void {
    const ta = this.inner.querySelector<HTMLTextAreaElement>(".inquiry-receipt-body");
    if (!ta) return;
    ta.focus();
    const end = ta.value.length;
    try {
      ta.setSelectionRange(end, end);
    } catch {
      /* Ignore selection errors on detached controls. */
    }
    ta.scrollIntoView({ block: "nearest" });
  }

  /** Programmatically focuses a question (e.g. curation handoff to 小π). */
  focusInquiry(inquiryId: string | null, pulse = false): void {
    this.setFocus(inquiryId, pulse);
  }

  /** Creates a user-owned sub-question (3-level cap: root -> stage -> focused leaf). */
  async createSubInquiry(question: string, parentInquiryId: string | null, explicitMode?: InquiryMode): Promise<boolean> {
    const trimmed = question.trim();
    if (!trimmed || !this.investigationId) return false;
    const all = this.board?.inquiries ?? [];
    const rawParent = parentInquiryId ? all.find(item => item.inquiry_id === parentInquiryId) : null;
    const effectiveParentId = rawParent && depthOf(all, rawParent) >= MAX_INQUIRY_DEPTH
      ? (rawParent.parent_id ?? parentInquiryId)
      : parentInquiryId;
    const effectiveParent = effectiveParentId
      ? all.find(item => item.inquiry_id === effectiveParentId) ?? rawParent
      : null;
    const mode = explicitMode ?? effectiveParent?.mode ?? this.mode;
    const ok = await this.run(() =>
      createInquiry({ text: trimmed, mode, parent_id: effectiveParentId }, this.investigationId));
    if (ok) {
      this.toast(t("inquiry.sub.addedToast", { question: summary(trimmed) }), "success");
    }
    return ok;
  }

  /** Whether a dialogue message can be kept as a receipt (a question is focused). */
  canSaveMessage(): boolean {
    return this.focusedView() !== null;
  }

  /** Keeps one of the user's own dialogue messages as a receipt of the focused question. */
  async saveMessageReceipt(message: MessageForReceipt): Promise<void> {
    const focused = this.focusedView();
    if (!focused || !this.investigationId) return;
    let saved: InquiryReceipt | null = null;
    const ok = await this.run(async () => {
      saved = await createReceipt({
        inquiry_id: focused.inquiry_id,
        form: "explain_back",
        body: message.text,
        source: { kind: "message", thread_id: message.thread_id || "d1", ts: message.ts },
      }, this.investigationId);
    });
    if (!ok || !saved) return;
    this.expandedId = focused.inquiry_id;
    if (this.isOpen) this.render();
    this.toast(t("inquiry.receipt.saved", { question: summary(questionText(focused)) }), "success");
  }

  /** Re-reads the board (a listening round may have added feedback). */
  refresh(): void {
    if (this.hasActivePanelControl()) { this.refreshPending = true; return; }
    if (this.investigationId && this.board) {
      this.refreshPending = false;
      void this.reload();
    }
  }

  /** Binds the dock's sandbox session; restores that session's focus. */
  setInvestigation(investigationId: string | null): void {
    if (investigationId === this.investigationId) return;
    this.investigationId = investigationId;
    this.refreshPending = false;
    this.pendingPress?.abort();
    this.pendingPress = null;
    const panel: RoutePanel | null = investigationId ? new RoutePanel(investigationId, id => {
      if (this.routes !== panel) return;
      if (id) this.expandedId = id;
      this.render();
      if (id) this.inner.querySelector(".route-list")?.scrollIntoView({ block: "nearest" });
    }, this.toast) : null;
    this.routes = panel;
    const claimsPanel: WorkingClaimPanel | null = investigationId ? new WorkingClaimPanel(investigationId, {
      onChanged: () => {
        if (this.claims !== claimsPanel) return;
        this.renderClaimBar();
        if (this.isOpen) this.render();
      },
      onPromote: (prompt, inquiryId) => {
        this.setFocus(inquiryId, true);
        this.collapse(false);
        this.extras.onAskPrompt?.(prompt, inquiryId);
      },
      onFocusInquiry: inquiryId => {
        this.setFocus(inquiryId, true);
        this.collapse(true);
      },
      onLocateMapObject: objectId => {
        eventBus.emit("collapse-sandbox-dialogue");
        eventBus.emit("locate-domain-object", { objectId });
      },
      toast: this.toast,
    }) : null;
    this.claims = claimsPanel;
    this.board = null;
    this.draft = null;
    this.curationDraft = null;
    this.studyAssetsCache.clear();
    this.studyAssetsTokens.clear();
    this.setLens(null);
    this.resolving = null;
    this.focused = investigationId ? localStorage.getItem(FOCUS_KEY + investigationId) : null;
    lastFocusedInquiryId = this.focused;
    this.extras.onCountChange?.(0);
    this.collapse(false);
    this.renderCapsule(false);
    eventBus.emit("study-shelf-context-changed");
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
    const changed = this.isOpen !== open;
    this.panel.hidden = !open;
    this.panel.classList.toggle("is-open", open);
    this.panel.toggleAttribute("inert", !open);
    this.panel.setAttribute("aria-hidden", String(!open));
    this.toggleButton.setAttribute("aria-expanded", String(open));
    this.toggleButton.classList.toggle("is-active", open);
    document.removeEventListener("keydown", this.onDocumentKeydown);
    if (open) document.addEventListener("keydown", this.onDocumentKeydown);
    if (changed) this.extras.onOpenChange?.(open);
  }

  private async reload(force = false): Promise<void> {
    const investigation = this.investigationId;
    try {
      const board = await listInquiries(investigation);
      if (investigation !== this.investigationId) return;
      this.board = board;
      this.extras.onCountChange?.(board.inquiries.length);
    } catch (error) {
      this.toast(errorMessage(error), "error");
      return;
    }
    // The user may have started interacting while listInquiries was in flight.
    // Both setFocus and setLens can rebuild the panel, so guard them too.
    if (!force && this.hasActivePanelControl()) {
      this.refreshPending = true;
      this.renderCapsule(false);
      return;
    }
    this.refreshPending = false;
    if (this.focused && !this.board.inquiries.some(item => item.inquiry_id === this.focused)) this.setFocus(null, false);
    // Keep an open lens in step with new proposals and receipts.
    if (this.lensId) this.setLens(this.board.inquiries.find(item => item.inquiry_id === this.lensId) ?? null, true);
    this.render();
    this.renderCapsule(false);
    eventBus.emit("study-shelf-context-changed");
    if (this.claims) {
      if (this.focused) void this.claims.load(this.focused);
      if (this.expandedId && this.expandedId !== this.focused) void this.claims.load(this.expandedId);
    }
  }

  private async run(work: () => Promise<unknown>): Promise<boolean> {
    if (this.busy) return false;
    this.busy = true;
    try {
      await work();
      await this.reload(true);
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
    lastFocusedInquiryId = inquiryId;
    if (this.investigationId) {
      if (inquiryId) localStorage.setItem(FOCUS_KEY + this.investigationId, inquiryId);
      else localStorage.removeItem(FOCUS_KEY + this.investigationId);
    }
    this.renderCapsule(pulse);
    eventBus.emit("study-shelf-context-changed");
    if (inquiryId && this.claims) void this.claims.load(inquiryId);
    if (this.isOpen) this.render();
  }

  /**
   * Turns the map lens on for `view` (off for `null`). `quiet` refreshes an
   * open lens without the empty-question hint.
   */
  private setLens(view: InquiryView | null, quiet = false): void {
    const all = this.board?.inquiries ?? [];
    const objects = view ? lensObjects(view, all) : [];
    if (!view || objects.length === 0) {
      if (view && !quiet) this.toast(t("inquiry.lens.empty"), "error");
      if (this.lensId === null) return;
      this.lensId = null;
      eventBus.emit("inquiry-map-lens", { active: false, domainIds: [], receiptDomainIds: [] });
    } else {
      this.lensId = view.inquiry_id;
      eventBus.emit("inquiry-map-lens", {
        active: true,
        question: summary(questionText(view)),
        domainIds: objects,
        receiptDomainIds: receiptCoveredObjects(view, all),
        changedReceiptDomainIds: this.changedCoverage(view, all),
      });
    }
    this.renderCapsule(false);
    if (this.isOpen) this.render();
  }

  /** Covered objects in the lens scope that moved on since the user confirmed them. */
  private changedCoverage(view: InquiryView, all: readonly InquiryView[]): string[] {
    const ids = new Set<string>();
    for (const item of lensScopeViews(view, all)) {
      for (const receipt of item.receipts) {
        if (receipt.withdrawn_at) continue;
        for (const covered of receipt.covered_objects ?? []) {
          const state = coverState(covered, item.objects);
          if (state === "changed" || state === "retired") ids.add(covered.object_id);
        }
      }
    }
    return [...ids];
  }

  private toggleLens(view: InquiryView): void {
    this.setLens(this.lensId === view.inquiry_id ? null : view);
  }

  private focusedView(): InquiryView | null {
    return this.board?.inquiries.find(item => item.inquiry_id === this.focused) ?? null;
  }

  private renderCapsule(pulse: boolean): void {
    // The dialogue offers "存为回执" on messages only while a question is focused.
    this.capsule.dispatchEvent(new CustomEvent(INQUIRY_FOCUS_EVENT));
    const view = this.focusedView();
    this.capsule.classList.toggle("is-visible", view !== null);
    if (!view) {
      this.capsuleKey = null;
      this.capsuleInner.replaceChildren();
      this.claimBarSlot.replaceChildren();
      return;
    }
    const { parentLabel, label } = focusCapsuleParts(view, this.board?.inquiries ?? []);
    const shortLabel = summary(label);
    const lensOn = this.lensId === view.inquiry_id;
    const eyebrow = t("inquiry.focus.eyebrow");
    const key = JSON.stringify([eyebrow, view.inquiry_id, parentLabel ?? "", shortLabel, view.mode, lensOn]);
    if (pulse || this.capsuleKey !== key || !this.capsuleInner.firstElementChild) {
      this.capsuleKey = key;
      const capsule = el("div", "inquiry-focus-capsule");
      capsule.setAttribute("role", "group");
      capsule.setAttribute("aria-label", t("inquiry.focus.label"));
      const main = button("", "inquiry-focus-main", () => void this.expand());
      const fullTrail = inquiryBreadcrumb(view, this.board?.inquiries ?? []);
      main.title = fullTrail ? `${fullTrail}\n${t("inquiry.focus.switch")}` : t("inquiry.focus.switch");
      main.append(el("span", "inquiry-focus-eyebrow", eyebrow));
      if (parentLabel) {
        main.append(
          el("span", "inquiry-focus-parent", parentLabel),
          el("span", "inquiry-focus-sep", "/"),
        );
      }
      main.append(
        el("span", "inquiry-focus-text", shortLabel),
        el("span", `inquiry-mode-chip mode-${view.mode}`, modeLabel(view.mode)),
      );
      const lens = button(t("inquiry.lens.capsule"), `inquiry-focus-lens${lensOn ? " is-on" : ""}`, () => {
        const current = this.focusedView();
        if (current) this.toggleLens(current);
      });
      lens.setAttribute("aria-pressed", String(lensOn));
      lens.title = lensOn ? t("inquiry.lens.hide") : t("inquiry.lens.showTitle");
      const clear = button("×", "inquiry-focus-clear", () => this.setFocus(null, false));
      clear.setAttribute("aria-label", t("inquiry.focus.clear"));
      clear.title = t("inquiry.focus.clear");
      capsule.append(main, lens, clear);
      this.capsuleInner.replaceChildren(capsule);
      if (pulse) {
        capsule.classList.add("is-pulsing");
        capsule.addEventListener("animationend", () => capsule.classList.remove("is-pulsing"), { once: true });
      }
    }
    this.renderClaimBar();
  }

  private renderClaimBar(): void {
    const view = this.focusedView();
    const bar = this.claims?.focusBar(view) ?? null;
    if (bar) this.claimBarSlot.replaceChildren(bar);
    else this.claimBarSlot.replaceChildren();
  }

  private render(): void {
    const hadFocus = this.panel.contains(document.activeElement);
    // The scroll container is rebuilt below; keep the user's place in it.
    const scrollTop = this.inner.querySelector<HTMLElement>(".inquiry-inline-content")?.scrollTop ?? 0;
    const board = this.board;
    const content = el("div", "inquiry-inline-content");
    content.append(this.newForm());
    if (board) {
      const editor = this.routes?.form(board.inquiries);
      if (editor) content.append(editor);
      if (this.routes) content.append(this.routes.overview(board.inquiries));
      content.append(this.questionList(board));
      if (board.explorations.length > 0) content.append(this.explorationList(board));
    }
    this.inner.replaceChildren(content);
    content.scrollTop = scrollTop;
    if (hadFocus && this.isOpen && !this.panel.contains(document.activeElement)) {
      this.panel.focus({ preventScroll: true });
    }
  }

  private newForm(): HTMLElement {
    const form = el("div", "inquiry-inline-form");
    const text = el("textarea", "sandbox-input inquiry-inline-text");
    text.rows = 2;
    text.value = this.newText;
    text.placeholder = t("inquiry.new.placeholder");
    text.setAttribute("aria-label", t("inquiry.new.heading"));
    text.addEventListener("input", () => { this.newText = text.value; });
    const submit = async () => {
      const value = text.value.trim();
      if (!value || !this.investigationId) return;
      let created: string | null = null;
      const ok = await this.run(async () => {
        created = (await createInquiry({ text: value, mode: this.mode }, this.investigationId)).inquiry_id;
      });
      if (!ok || !created) return;
      text.value = "";
      this.newText = "";
      if (this.routes?.chooseNewOwner(created)) return;
      this.collapse(true);
      this.setFocus(created, true);
    };
    text.addEventListener("keydown", event => {
      if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
        event.preventDefault();
        void submit();
      }
    });
    const hint = el("p", "inquiry-inline-hint inquiry-mode-hint", modeHint(this.mode));
    hint.id = "inquiry-mode-hint";
    hint.setAttribute("aria-live", "polite");
    const modes = segmented<InquiryMode>(INQUIRY_MODES, this.mode, modeLabel, value => {
      this.mode = value;
      hint.textContent = modeHint(value);
    }, t("inquiry.field.mode"));
    modes.setAttribute("aria-describedby", hint.id);
    const row = el("div", "inquiry-inline-row");
    row.append(
      modes,
      el("span", "inquiry-inline-spacer"),
      button(t("inquiry.new.add"), "sandbox-btn sandbox-btn-primary", () => void submit()),
    );
    form.append(el("div", "inquiry-inline-heading", t("inquiry.new.heading")), text, row, hint);
    return form;
  }

  private questionList(board: InquiryBoard): HTMLElement {
    const section = el("div", "inquiry-inline-list");
    if (board.inquiries.length === 0) {
      section.append(el("p", "inquiry-inline-hint", t("inquiry.list.empty")));
      return section;
    }
    section.append(el("div", "inquiry-inline-heading", t("inquiry.list.heading", { count: board.inquiries.length })));
    const byId = new Set(board.inquiries.map(item => item.inquiry_id));
    const topLevel = board.inquiries.filter(item => !item.parent_id || !byId.has(item.parent_id));
    const renderSubtree = (parent: InquiryView, depth: number): HTMLElement => {
      const container = el("div", depth === 0 ? "inquiry-tree-node" : "inquiry-tree-branch");
      container.append(this.questionRow(parent, board.inquiries, depth));
      const children = childrenOf(board.inquiries, parent.inquiry_id);
      if (children.length > 0 && depth < MAX_INQUIRY_DEPTH) {
        const subList = el("div", `inquiry-sublist${depth >= 1 ? " is-depth-2" : ""}`);
        for (const child of children) {
          subList.append(renderSubtree(child, depth + 1));
        }
        container.append(subList);
      }
      return container;
    };
    for (const inquiry of [...topLevel].reverse()) {
      section.append(renderSubtree(inquiry, 0));
    }
    return section;
  }

  private questionRow(inquiry: InquiryView, allInquiries: InquiryView[], depth: number): HTMLElement {
    const isChild = depth > 0;
    const row = el("div", `inquiry-row status-${inquiry.status}${isChild ? " is-child" : ""}${depth >= 2 ? " is-grandchild" : ""}`);
    row.dataset.inquiryId = inquiry.inquiry_id;
    row.dataset.depth = String(depth);
    if (inquiry.parent_id) row.dataset.parentId = inquiry.parent_id;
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
    if (depth < MAX_INQUIRY_DEPTH) {
      const prog = subInquiryProgress(allInquiries, inquiry.inquiry_id);
      if (prog.total > 0) {
        const badgeText = prog.answered > 0
          ? t("inquiry.sub.progress", { answered: prog.answered, total: prog.total })
          : t("inquiry.sub.countShort", { count: prog.total });
        main.append(el("span", `inquiry-sub-progress${prog.answered === prog.total ? " is-complete" : ""}`, badgeText));
      }
    }
    const open = this.expandedId === inquiry.inquiry_id;
    const more = button("⋯", "inquiry-row-more", () => {
      this.expandedId = open ? null : inquiry.inquiry_id;
      this.render();
      eventBus.emit("study-shelf-context-changed");
    });
    more.setAttribute("aria-expanded", String(open));
    more.setAttribute("aria-label", t("inquiry.action.details"));
    row.append(main, more);
    if (open) row.append(this.questionDetails(inquiry));
    return row;
  }

  private questionDetails(inquiry: InquiryView): HTMLElement {
    const details = el("div", "inquiry-row-details");
    const all = this.board?.inquiries ?? [];
    const ancestors = ancestorsOf(all, inquiry);
    const parent = ancestors[0] ?? null;
    if (parent) {
      const trail = [...ancestors].reverse().map(a => summary(questionText(a))).join(" / ");
      const banner = el("div", "inquiry-parent-banner");
      banner.append(
        el("span", "inquiry-parent-banner-text", t("inquiry.sub.parentBanner", { parent: trail })),
        button(t("inquiry.sub.backToParent"), "sandbox-btn sandbox-btn-quiet inquiry-parent-back", () => {
          this.expandedId = parent.inquiry_id;
          this.render();
        }),
      );
      details.append(banner);
    }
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
    if (inquiry.serving.length > 0) {
      const list = el("ul", "inquiry-serving");
      for (const changeSet of inquiry.serving) {
        list.append(el("li", "", `${changeSet.title || changeSet.changeSetId}${changeSet.state ? ` · ${changeSet.state}` : ""}`));
      }
      details.append(list);
    }
    const lensOn = this.lensId === inquiry.inquiry_id;
    const lens = button(lensOn ? t("inquiry.lens.hide") : t("inquiry.lens.show"),
      `sandbox-btn sandbox-btn-quiet inquiry-lens-toggle${lensOn ? " is-on" : ""}`, () => this.toggleLens(inquiry));
    lens.setAttribute("aria-pressed", String(lensOn));
    lens.title = t("inquiry.lens.showTitle");
    const curating = this.curationDraft?.inquiryId === inquiry.inquiry_id;
    const curate = button(t("curation.form.open"), `sandbox-btn sandbox-btn-quiet inquiry-curate-toggle${curating ? " is-on" : ""}`, () => {
      if (curating) {
        this.curationDraft = null;
      } else {
        const extracted = extractUrlsFromText(`${inquiry.text}\n${inquiry.refined_text ?? ""}`);
        this.curationDraft = {
          inquiryId: inquiry.inquiry_id,
          roots: [],
          alsoMount: true,
          urls: extracted.join("\n"),
          queries: "",
          network: extracted.length > 0,
          reason: questionText(inquiry),
        };
      }
      this.render();
    });
    curate.title = t("curation.form.openTitle");
    curate.setAttribute("aria-expanded", String(curating));
    const mountBtn = button(t("inquiry.mount.add"), "sandbox-btn sandbox-btn-quiet inquiry-mount-add", () => {
      void this.pickAndMountRoot(inquiry.inquiry_id);
    });
    mountBtn.title = t("inquiry.mount.addTitle");
    const tools = el("div", "inquiry-inline-row");
    tools.append(lens, curate, mountBtn);
    details.append(tools);
    if (curating && this.curationDraft) details.append(this.curationForm(this.curationDraft));
    details.append(this.inkAnchorsSection(inquiry));
    if (depthOf(all, inquiry) < MAX_INQUIRY_DEPTH) {
      details.append(this.subInquiriesSection(inquiry));
    }
    const mounted = this.mountedRootsSection(inquiry);
    if (mounted) details.append(mounted);
    const materials = this.materialsSection(inquiry);
    if (materials) details.append(materials);
    const experiments = this.experimentsSection(inquiry);
    if (experiments) details.append(experiments);
    if (this.routes) details.append(this.routes.section(inquiry));
    if (this.claims) details.append(this.claims.section(inquiry));
    details.append(this.studyAssetsSection(inquiry), this.receiptSection(inquiry), this.resolveSection(inquiry));
    return details;
  }

  /** Batch 4A study references attached directly to this inquiry (`host_kind = "inquiry"`). */
  private studyAssetsSection(inquiry: InquiryView): HTMLElement {
    const section = el("div", "inquiry-study-assets");
    section.dataset.inquiryId = inquiry.inquiry_id;

    const head = el("div", "inquiry-study-assets-head");
    const cached = this.studyAssetsCache.get(inquiry.inquiry_id);
    const title = el(
      "div",
      "inquiry-inline-heading inquiry-study-assets-title",
      cached && cached.length > 0
        ? t("studyAssets.inquiry.headingCount", { count: cached.length })
        : t("studyAssets.inquiry.heading"),
    );
    const actions = el("div", "inquiry-study-assets-actions");
    const attachBtn = button(
      `+ ${t("studyAssets.action.attachLibrary")}`,
      "sandbox-btn sandbox-btn-quiet inquiry-study-assets-attach",
      () => {
        openAttachLibraryAssetDialog({
          hostKind: "inquiry",
          hostId: inquiry.inquiry_id,
          hostLabel: questionText(inquiry),
          onToast: (message, tone) => this.toast(message, tone ?? "success"),
          onAttached: () => this.refreshStudyAssetsSectionInPlace(inquiry.inquiry_id),
        });
      },
    );
    const shelfBtn = button(
      t("studyAssets.inquiry.openShelf"),
      "sandbox-btn sandbox-btn-quiet inquiry-study-assets-shelf",
      () => eventBus.emit("toggle-study-shelf", { open: true }),
    );
    shelfBtn.title = t("studyAssets.shelf.triggerTitle");
    actions.append(attachBtn, shelfBtn);
    head.append(title, actions);

    const guard = el("p", "inquiry-inline-hint", t("studyAssets.inquiry.guard"));
    const list = el("div", "inquiry-study-assets-list");
    section.append(head, guard, list);

    if (cached !== undefined) {
      this.populateStudyAssetsSection(section, inquiry.inquiry_id, cached);
    } else {
      void this.loadStudyAssetsForSection(section, inquiry.inquiry_id);
    }
    return section;
  }

  private populateStudyAssetsSection(
    section: HTMLElement,
    inquiryId: string,
    items: ResolvedStudyAssetLink[],
  ): void {
    const title = section.querySelector<HTMLElement>(".inquiry-study-assets-title");
    if (title) {
      title.textContent =
        items.length > 0
          ? t("studyAssets.inquiry.headingCount", { count: items.length })
          : t("studyAssets.inquiry.heading");
    }
    const list = section.querySelector<HTMLElement>(".inquiry-study-assets-list");
    if (!list) return;
    list.replaceChildren();
    if (items.length === 0) {
      list.append(el("p", "inquiry-inline-hint", t("studyAssets.inquiry.empty")));
      return;
    }
    for (const item of items) {
      list.append(
        renderStudyAssetCard({
          item,
          onToast: (message, tone) => this.toast(message, tone ?? "success"),
          onChanged: () => this.refreshStudyAssetsSectionInPlace(inquiryId),
          onInsertIntoReceipt: ({ text, isSelection }) => {
            void this.insertStudyAssetIntoReceipt({
              text,
              inquiryId,
              isSelection,
            });
          },
        }),
      );
    }
  }

  private async loadStudyAssetsForSection(section: HTMLElement, inquiryId: string): Promise<void> {
    const token = (this.studyAssetsTokens.get(inquiryId) ?? 0) + 1;
    this.studyAssetsTokens.set(inquiryId, token);
    try {
      const items = await listHostStudyAssets("inquiry", inquiryId, this.investigationId);
      if (this.studyAssetsTokens.get(inquiryId) !== token) return;
      this.studyAssetsCache.set(inquiryId, items);
      if (section.isConnected) {
        this.populateStudyAssetsSection(section, inquiryId, items);
      }
    } catch {
      /* Non-fatal: keep inquiry panel usable even if reference lookup fails. */
    }
  }

  private refreshStudyAssetsSectionInPlace(inquiryId: string): void {
    this.studyAssetsCache.delete(inquiryId);
    const sections = this.inner.querySelectorAll<HTMLElement>(".inquiry-study-assets");
    for (const section of sections) {
      if (section.dataset.inquiryId === inquiryId) {
        void this.loadStudyAssetsForSection(section, inquiryId);
      }
    }
  }

  /** Clickable `ink_note` anchors (own + inherited from ancestors) + inline "+ 关联手稿" picker. */
  private inkAnchorsSection(inquiry: InquiryView): HTMLElement {
    const section = el("div", "inquiry-ink-anchors");
    const inkAnchors = inquiry.anchors.filter(
      (anchor): anchor is { kind: "ink_note"; document_id: string } => anchor.kind === "ink_note",
    );
    const seenInkIds = new Set(inkAnchors.map(a => a.document_id));
    const inheritedInkAnchors: Array<{ document_id: string; parentLabel: string }> = [];
    for (const ancestor of ancestorsOf(this.board?.inquiries ?? [], inquiry)) {
      const parentLabel = questionText(ancestor);
      for (const anchor of ancestor.anchors) {
        if (anchor.kind !== "ink_note" || seenInkIds.has(anchor.document_id)) continue;
        seenInkIds.add(anchor.document_id);
        inheritedInkAnchors.push({ document_id: anchor.document_id, parentLabel });
      }
    }
    const pickerOpen = this.inkPickerForInquiry === inquiry.inquiry_id;
    if ((inkAnchors.length > 0 || inheritedInkAnchors.length > 0 || pickerOpen) && this.inkDocsCache === null) {
      void listInkDocuments().then(docs => {
        this.inkDocsCache = docs.filter(doc => !doc.trashed_at);
        if (this.isOpen && this.expandedId === inquiry.inquiry_id) this.render();
      }).catch(() => {
        this.inkDocsCache = [];
      });
    }
    const docs = this.inkDocsCache ?? [];
    const titleOf = (documentId: string) =>
      docs.find(d => d.document_id === documentId)?.title || documentId.slice(-10);

    const row = el("div", "inquiry-ink-anchors-row");
    if (inkAnchors.length > 0 || inheritedInkAnchors.length > 0) {
      row.append(el("span", "inquiry-inline-label", t("inquiry.inkAnchors.heading")));
      for (const anchor of inkAnchors) {
        const pair = el("span", "inquiry-ink-anchor-pair");
        const openBtn = button(`✍️ ${summary(titleOf(anchor.document_id))}`, "inquiry-ink-anchor-chip", () => {
          this.collapse(false);
          eventBus.emit("collapse-sandbox-dialogue");
          eventBus.emit("open-ink-document", { documentId: anchor.document_id });
        });
        openBtn.title = t("inquiry.inkAnchors.openTitle");
        openBtn.dataset.inkDocumentId = anchor.document_id;
        const detachBtn = button("×", "inquiry-shelf-ref-remove", () => {
          const next = inquiry.anchors.filter(
            a => !(a.kind === "ink_note" && a.document_id === anchor.document_id),
          );
          void this.run(() => updateInquiry({ inquiry_id: inquiry.inquiry_id, anchors: next }, this.investigationId))
            .then(ok => {
              if (ok) {
                eventBus.emit("inquiries-changed", { source: "dock" });
                this.toast(t("inquiry.inkAnchors.detachedToast"), "success");
              }
            });
        });
        detachBtn.setAttribute("aria-label", titleOf(anchor.document_id));
        pair.append(openBtn, detachBtn);
        row.append(pair);
      }
      for (const inherited of inheritedInkAnchors) {
        const openBtn = button(
          `✍️ ${t("inquiry.receipt.sharedFromParent", { label: summary(titleOf(inherited.document_id)) })}`,
          "inquiry-ink-anchor-chip is-inherited",
          () => {
            this.collapse(false);
            eventBus.emit("collapse-sandbox-dialogue");
            eventBus.emit("open-ink-document", { documentId: inherited.document_id });
          },
        );
        openBtn.title = t("inquiry.inkAnchors.inheritedTitle", { parent: inherited.parentLabel });
        openBtn.dataset.inkDocumentId = inherited.document_id;
        row.append(openBtn);
      }
    }
    const togglePicker = button(
      t("inquiry.inkAnchors.attach"),
      `sandbox-btn sandbox-btn-quiet inquiry-ink-attach-btn${pickerOpen ? " is-on" : ""}`,
      () => {
        this.inkPickerForInquiry = pickerOpen ? null : inquiry.inquiry_id;
        this.inkDocsCache = null;
        this.render();
      },
    );
    togglePicker.setAttribute("aria-expanded", String(pickerOpen));
    row.append(togglePicker);
    section.append(row);

    if (pickerOpen) {
      const picker = el("div", "inquiry-ink-picker");
      const anchoredIds = new Set(inkAnchors.map(a => a.document_id));
      const candidates = docs.filter(d => !anchoredIds.has(d.document_id));
      if (this.inkDocsCache === null) {
        picker.append(el("span", "inquiry-inline-hint", t("route.pending")));
      } else if (candidates.length === 0) {
        picker.append(el("span", "inquiry-inline-hint", t("inquiry.inkAnchors.empty")));
      } else {
        for (const doc of candidates) {
          const pick = button(`+ ${summary(doc.title)}`, "inquiry-cover-chip", () => {
            const next = [...inquiry.anchors, { kind: "ink_note" as const, document_id: doc.document_id }];
            void this.run(() => updateInquiry({ inquiry_id: inquiry.inquiry_id, anchors: next }, this.investigationId))
              .then(ok => {
                if (ok) {
                  this.inkPickerForInquiry = null;
                  eventBus.emit("inquiries-changed", { source: "dock" });
                  this.toast(t("inquiry.inkAnchors.attachedToast"), "success");
                }
              });
          });
          pick.title = doc.title;
          picker.append(pick);
        }
      }
      section.append(picker);
    }
    return section;
  }

  /** Sub-inquiry decomposition workbench (3-level cap: root -> stage -> focused leaf). */
  private subInquiriesSection(parent: InquiryView): HTMLElement {
    const section = el("div", "inquiry-sub-section");
    const children = childrenOf(this.board?.inquiries ?? [], parent.inquiry_id);
    section.append(el("div", "inquiry-inline-heading", t("inquiry.sub.heading", { count: children.length })));
    if (children.length > 0) {
      const list = el("ul", "inquiry-sub-cards");
      for (const child of children) {
        const item = el("li", `inquiry-sub-card status-${child.status}`);
        item.dataset.inquiryId = child.inquiry_id;
        const titleBtn = button(questionText(child), "inquiry-sub-card-title", () => {
          this.expandedId = child.inquiry_id;
          this.render();
        });
        const meta = el("div", "inquiry-sub-card-meta");
        meta.append(
          el("span", `inquiry-mode-chip mode-${child.mode}`, modeLabel(child.mode)),
          el("span", "inquiry-row-meta", statusLabel(child.status)),
          button(t("inquiry.sub.focus"), "sandbox-btn sandbox-btn-quiet inquiry-sub-focus-btn", () => {
            this.setFocus(child.inquiry_id, true);
            this.collapse(true);
          }),
        );
        item.append(titleBtn, meta);
        list.append(item);
      }
      section.append(list);
    }

    const chosenMode = this.subDraftMode.get(parent.inquiry_id) ?? parent.mode;
    const input = el("input", "sandbox-input inquiry-sub-input");
    input.value = this.subDraftText.get(parent.inquiry_id) ?? "";
    input.placeholder = t("inquiry.sub.placeholder");
    input.setAttribute("aria-label", t("inquiry.sub.placeholder"));
    input.addEventListener("input", () => {
      this.subDraftText.set(parent.inquiry_id, input.value);
    });
    const submit = async () => {
      const text = input.value.trim();
      if (!text) return;
      const mode = this.subDraftMode.get(parent.inquiry_id) ?? parent.mode;
      const ok = await this.createSubInquiry(text, parent.inquiry_id, mode);
      if (ok) {
        this.subDraftText.delete(parent.inquiry_id);
        input.value = "";
        this.render();
      }
    };
    input.addEventListener("keydown", event => {
      if (event.key === "Enter" && !event.isComposing) {
        event.preventDefault();
        void submit();
      }
    });
    const modePicker = segmented<InquiryMode>(INQUIRY_MODES, chosenMode, modeLabel, value => {
      this.subDraftMode.set(parent.inquiry_id, value);
    }, t("inquiry.field.mode"));
    const addBtn = button(t("inquiry.sub.add"), "sandbox-btn sandbox-btn-quiet inquiry-sub-add-btn", () => void submit());
    const composerRow = el("div", "inquiry-inline-row inquiry-sub-composer-row");
    composerRow.append(modePicker, el("span", "inquiry-inline-spacer"), addBtn);
    section.append(input, composerRow, el("p", "inquiry-inline-hint", t("inquiry.sub.hint")));
    return section;
  }

  private async pickAndMountRoot(inquiryId: string): Promise<void> {
    if (!this.investigationId) return;
    try {
      const picked = await pickCurationDirectory();
      if (!picked) return;
      const base = picked.replace(/\/+$/, "").split("/").pop() || picked;
      const ok = await this.run(async () => {
        await mountInquiryRoot(inquiryId, picked, base, this.investigationId);
      });
      if (ok) this.toast(t("inquiry.mount.mountedToast", { name: base }), "success");
    } catch (error) {
      this.toast(errorMessage(error), "error");
    }
  }

  /** Problem-level strictly read-only mounted local roots + inline directory browser (Slice G §4). */
  private mountedRootsSection(inquiry: InquiryView): HTMLElement | null {
    const roots = inquiry.mountedRoots ?? [];
    if (roots.length === 0) return null;

    const section = el("div", "inquiry-mounts");
    section.append(
      el("div", "inquiry-inline-heading", t("inquiry.mount.heading", { count: roots.length })),
    );
    const list = el("ul", "inquiry-mounts-list");
    for (const mount of roots) {
      list.append(this.mountedRootRow(inquiry, mount));
    }
    section.append(list);
    return section;
  }

  private mountedRootRow(inquiry: InquiryView, mount: InquiryMountedRoot): HTMLElement {
    const row = el("li", `inquiry-mount-row${mount.exists ? "" : " is-missing"}${mount.inherited ? " is-inherited" : ""}`);
    row.dataset.mountId = mount.mount_id;
    const baseName = mount.label?.trim() || mount.root_path.replace(/\/+$/, "").split("/").pop() || mount.root_path;
    const head = el("div", "inquiry-mount-head");
    const info = el("div", "inquiry-mount-info");
    info.append(el("span", "inquiry-mount-label", baseName));
    if (mount.inherited) {
      const inheritedBadge = el("span", "inquiry-mount-badge is-inherited", t("inquiry.mount.inheritedBadge"));
      inheritedBadge.title = t("inquiry.mount.inheritedHint");
      info.append(inheritedBadge);
    }
    if (!mount.exists) {
      info.append(el("span", "inquiry-mount-badge is-missing", t("inquiry.mount.missing")));
    }
    const actions = el("div", "inquiry-mount-actions");
    const mKey = this.mountKey(inquiry.inquiry_id, mount.mount_id);
    const expanded = this.expandedMounts.has(mKey);
    if (mount.exists) {
      const browseBtn = button(
        expanded ? t("inquiry.mount.collapse") : t("inquiry.mount.browse"),
        "sandbox-btn sandbox-btn-quiet inquiry-mount-browse",
        () => {
          if (expanded) {
            this.expandedMounts.delete(mKey);
            this.render();
          } else {
            this.expandedMounts.add(mKey);
            void this.loadMountDir(inquiry.inquiry_id, mount.mount_id, this.mountListings.get(mKey)?.relDir ?? "");
          }
        },
      );
      browseBtn.setAttribute("aria-expanded", String(expanded));
      actions.append(browseBtn);
    }
    if (!mount.inherited) {
      const detachBtn = button(t("inquiry.mount.detach"), "inquiry-receipt-withdraw inquiry-mount-detach", () => {
        void this.run(async () => {
          await detachInquiryRoot(mount.mount_id, this.investigationId);
          this.expandedMounts.delete(mKey);
          this.mountListings.delete(mKey);
          this.toast(t("inquiry.mount.detachedToast", { name: baseName }), "success");
        });
      });
      actions.append(detachBtn);
    }
    head.append(info, actions);
    row.append(head, el("code", "inquiry-material-path", mount.root_path));
    if (expanded && mount.exists) {
      row.append(this.mountBrowser(inquiry, mount));
    }
    return row;
  }

  private async loadMountDir(inquiryId: string, mountId: string, relDir: string): Promise<void> {
    const mKey = this.mountKey(inquiryId, mountId);
    this.mountListings.set(mKey, {
      relDir,
      loading: true,
      error: null,
      listing: this.mountListings.get(mKey)?.listing ?? null,
    });
    this.render();
    try {
      const listing = await listMountedRootEntries(mountId, relDir || null, this.investigationId, inquiryId);
      this.mountListings.set(mKey, { relDir: listing.relDir, loading: false, error: null, listing });
    } catch (error) {
      this.mountListings.set(mKey, {
        relDir,
        loading: false,
        error: errorMessage(error),
        listing: null,
      });
    }
    this.render();
  }

  private mountBrowser(inquiry: InquiryView, mount: InquiryMountedRoot): HTMLElement {
    const box = el("div", "inquiry-mount-browser");
    const state = this.mountListings.get(this.mountKey(inquiry.inquiry_id, mount.mount_id));
    if (!state || state.loading) {
      box.append(el("p", "inquiry-inline-hint", t("inquiry.mount.loading")));
      return box;
    }
    if (state.error) {
      box.append(el("p", "inquiry-inline-hint is-error", state.error));
      return box;
    }
    const listing = state.listing;
    if (!listing) return box;

    if (listing.relDir) {
      const nav = el("div", "inquiry-mount-nav");
      const parentDir = listing.relDir.includes("/")
        ? listing.relDir.slice(0, listing.relDir.lastIndexOf("/"))
        : "";
      nav.append(
        button(t("inquiry.mount.upDir"), "sandbox-btn sandbox-btn-quiet inquiry-mount-up", () => {
          void this.loadMountDir(inquiry.inquiry_id, mount.mount_id, parentDir);
        }),
        el("code", "inquiry-mount-rel", listing.relDir),
      );
      box.append(nav);
    }

    if (listing.entries.length === 0) {
      box.append(el("p", "inquiry-inline-hint", t("inquiry.mount.emptyDir")));
      return box;
    }

    const list = el("ul", "inquiry-mount-entries");
    for (const entry of listing.entries) {
      list.append(this.mountEntryRow(inquiry, mount, entry));
    }
    box.append(list);
    if (listing.truncated) {
      box.append(el("p", "inquiry-inline-hint", t("inquiry.mount.truncated")));
    }
    return box;
  }

  private rememberBrowsedMountedFile(inquiryId: string, mountId: string, relPath: string, name: string): void {
    let bucket = this.browsedMountedFiles.get(inquiryId);
    if (!bucket) {
      bucket = new Map();
      this.browsedMountedFiles.set(inquiryId, bucket);
    }
    bucket.set(`${mountId}\u0000${relPath}`, { mountId, relPath, name });
  }

  private mountEntryRow(inquiry: InquiryView, mount: InquiryMountedRoot, entry: MountedRootEntry): HTMLElement {
    const row = el("li", `inquiry-mount-entry${entry.isDir ? " is-dir" : ""}`);
    row.dataset.relPath = entry.relPath;
    if (entry.isDir) {
      const dirBtn = button(`📁 ${entry.name}/`, "inquiry-mount-entry-name", () => {
        void this.loadMountDir(inquiry.inquiry_id, mount.mount_id, entry.relPath);
      });
      row.append(dirBtn);
      return row;
    }

    const nameBtn = button(entry.name, "inquiry-mount-entry-name", () => {
      this.openMountedPreview(inquiry.inquiry_id, mount.mount_id, entry.relPath, entry.name);
    });
    const actions = el("div", "inquiry-mount-entry-actions");
    actions.append(
      button(t("inquiry.mount.preview"), "sandbox-btn sandbox-btn-quiet inquiry-mount-preview", () => {
        this.openMountedPreview(inquiry.inquiry_id, mount.mount_id, entry.relPath, entry.name);
      }),
    );
    if (entry.frozenShelfPath) {
      actions.append(el("span", "curation-chip is-done", t("inquiry.mount.frozenBadge")));
    } else if (entry.supported) {
      const key = `${inquiry.inquiry_id}\u0000${mount.mount_id}\u0000${entry.relPath}`;
      const busy = this.freezingFiles.has(key);
      const freezeBtn = button(
        busy ? t("inquiry.mount.freezing") : t("inquiry.mount.freeze"),
        "sandbox-btn sandbox-btn-quiet inquiry-mount-freeze",
        () => void this.freezeOneMountedFile(inquiry.inquiry_id, mount.mount_id, entry.relPath),
      );
      freezeBtn.disabled = busy;
      actions.append(freezeBtn);
    } else {
      actions.append(el("span", "inquiry-row-meta", t("inquiry.mount.unsupported")));
    }
    row.append(nameBtn, actions);
    return row;
  }

  private openMountedPreview(inquiryId: string, mountId: string, relPath: string, title?: string): void {
    this.rememberBrowsedMountedFile(inquiryId, mountId, relPath, title || relPath.split("/").pop() || relPath);
    const mKey = this.mountKey(inquiryId, mountId);
    eventBus.emit("open-mounted-file", {
      investigationId: this.investigationId,
      sandboxSessionId: this.extras.getSessionId?.() ?? null,
      mountId,
      relPath,
      targetInquiryId: inquiryId,
      title,
      onFrozen: () => {
        this.refresh();
        this.extras.onShelfChanged?.();
        const cur = this.mountListings.get(mKey);
        if (cur && this.expandedMounts.has(mKey)) void this.loadMountDir(inquiryId, mountId, cur.relDir);
      },
      onRegistered: () => {
        this.refresh();
        this.extras.onShelfChanged?.();
      },
    });
  }

  private async freezeOneMountedFile(inquiryId: string, mountId: string, relPath: string): Promise<void> {
    const key = `${inquiryId}\u0000${mountId}\u0000${relPath}`;
    if (this.freezingFiles.has(key)) return;
    this.freezingFiles.add(key);
    this.render();
    try {
      const outcome = await freezeMountedFiles(inquiryId, [{ mountId, relPath }], this.investigationId);
      const reused = outcome.frozen.length > 0 && outcome.frozen.every(item => item.reused);
      this.toast(
        reused
          ? t("inquiry.mount.reusedToast")
          : t("inquiry.mount.frozenToast", { count: outcome.frozen.length }),
        "success",
      );
      await this.reload();
      this.extras.onShelfChanged?.();
      const mKey = this.mountKey(inquiryId, mountId);
      const cur = this.mountListings.get(mKey);
      if (cur && this.expandedMounts.has(mKey)) await this.loadMountDir(inquiryId, mountId, cur.relDir);
    } catch (error) {
      this.toast(errorMessage(error), "error");
    } finally {
      this.freezingFiles.delete(key);
      this.render();
    }
  }

  /**
   * Unified long-term replay archive of interactive sketches (`sketch.propose`),
   * declarative Math Scenes (`scene.propose`), and Sage probe receipts
   * (`sage.probe`) anchored to this inquiry (Slice G §6).
   */
  private experimentsSection(inquiry: InquiryView): HTMLElement | null {
    const sketches = inquiry.sketches ?? [];
    const scenes = inquiry.scenes ?? [];
    const sageProbes = inquiry.sageProbes ?? [];
    const total = sketches.length + scenes.length + sageProbes.length;
    if (total === 0) return null;

    const section = el("details", "inquiry-sketches inquiry-experiments inquiry-collapsible-section");
    const defaultOpen = total <= 2;
    section.open = this.experimentsOpenPref.get(inquiry.inquiry_id) ?? defaultOpen;
    section.ontoggle = () => {
      if (section.isConnected) this.experimentsOpenPref.set(inquiry.inquiry_id, section.open);
    };
    const heading = el("summary", "inquiry-collapsible-summary", t("inquiry.experiments.collapseSummary", { count: total }));
    section.append(heading);
    const list = el("ul", "inquiry-sketches-list");

    for (const sketch of sketches) {
      const row = el("li", "inquiry-sketch-row");
      row.dataset.archiveKind = "sketch";
      row.dataset.sketchId = sketch.sketchId;
      const info = el("div", "inquiry-sketch-info");
      const titleRow = el("div", "inquiry-archive-title-row");
      titleRow.append(
        el("span", "inquiry-archive-badge kind-sketch", t("inquiry.experiments.sketchBadge")),
        el("span", "inquiry-sketch-title", sketch.title),
      );
      info.append(titleRow);
      if (sketch.summary) {
        info.append(el("span", "inquiry-sketch-summary", sketch.summary));
      }
      const openBtn = button(t("inquiry.sketches.open"), "sandbox-btn sandbox-btn-quiet", () => {
        void readMathSketch(sketch.sketchId, this.investigationId)
          .then((loaded) => openPiLabSketch(loaded))
          .catch((err) => {
            this.toast(t("inquiry.sketches.loadError", { error: errorMessage(err) }), "error");
          });
      });
      row.append(info, openBtn);
      list.append(row);
    }

    for (const scene of scenes) {
      const row = el("li", "inquiry-sketch-row inquiry-scene-archive-row");
      row.dataset.archiveKind = "scene";
      row.dataset.sceneId = scene.sceneId;
      const info = el("div", "inquiry-sketch-info");
      const titleRow = el("div", "inquiry-archive-title-row");
      titleRow.append(
        el("span", "inquiry-archive-badge kind-scene", t("inquiry.experiments.sceneBadge")),
        el("span", "inquiry-sketch-title", scene.title),
      );
      info.append(titleRow);
      if (scene.subtitle) {
        info.append(el("span", "inquiry-sketch-summary", scene.subtitle));
      }
      const openBtn = button(t("inquiry.experiments.openScene"), "sandbox-btn sandbox-btn-quiet inquiry-scene-replay", () => {
        void readMathScene(scene.sceneId, this.investigationId)
          .then((loaded) => openPiLab(loaded, 0))
          .catch((err) => {
            this.toast(t("inquiry.experiments.loadSceneError", { error: errorMessage(err) }), "error");
          });
      });
      row.append(info, openBtn);
      list.append(row);
    }

    for (const probe of sageProbes) {
      const row = el("li", "inquiry-sketch-row inquiry-sage-archive-row");
      row.dataset.archiveKind = "sage";
      row.dataset.receiptId = probe.receiptId;
      const info = el("div", "inquiry-sketch-info");
      const titleRow = el("div", "inquiry-archive-title-row");
      titleRow.append(
        el("span", "inquiry-archive-badge kind-sage", t("inquiry.experiments.sageBadge")),
        el("span", "inquiry-sketch-title", `${probe.purpose} · ${probe.receiptId.slice(-8)}`),
      );
      info.append(
        titleRow,
        el(
          "span",
          "inquiry-sketch-summary",
          t("inquiry.experiments.sageSummary", {
            backend: probe.backendKind,
            exactness: probe.exactness,
            passed: probe.passedCount,
            total: probe.assertionCount,
          }),
        ),
      );
      const openBtn = button(t("inquiry.experiments.openSage"), "sandbox-btn sandbox-btn-quiet inquiry-sage-replay", () => {
        void readSageReceipt(probe.receiptId, this.investigationId)
          .then((loaded) => openPiLabSage(loaded))
          .catch((err) => {
            this.toast(t("inquiry.experiments.loadSageError", { error: errorMessage(err) }), "error");
          });
      });
      row.append(info, openBtn);
      list.append(row);
    }

    section.append(list);
    return section;
  }

  /**
   * Read-only archive of curation materials & dossier anchored to this inquiry.
   * Shown for both active and resolved (`answered`) questions so the learner
   * can always trace back the primary sources behind their receipts.
   */
  private materialsSection(inquiry: InquiryView): HTMLElement | null {
    const materials = inquiry.materials;
    if (!materials) return null;
    const items = materials.items ?? [];
    const indexPath = materials.indexShelfPath ?? null;
    const dossier = materials.dossier ?? null;
    if (!indexPath && !dossier && items.length === 0) return null;

    const section = el("details", "inquiry-materials inquiry-collapsible-section");
    const defaultOpen = items.length <= 2;
    section.open = this.materialsOpenPref.get(inquiry.inquiry_id) ?? defaultOpen;
    section.ontoggle = () => {
      if (section.isConnected) this.materialsOpenPref.set(inquiry.inquiry_id, section.open);
    };
    section.append(el(
      "summary",
      "inquiry-collapsible-summary",
      items.length > 0
        ? t("inquiry.materials.collapseSummary", { count: items.length })
        : t("inquiry.materials.headingIndexOnly"),
    ));

    if (dossier?.premise_note?.trim()) {
      const premise = el("div", "inquiry-materials-premise");
      premise.append(el("span", "inquiry-materials-premise-label", t("curation.dossier.premiseLabel")));
      const body = el("div", "markdown-body");
      body.innerHTML = renderBubbleHtml(dossier.premise_note);
      premise.append(body);
      section.append(premise);
    }

    if (indexPath) {
      section.append(button(t("inquiry.materials.openIndex"), "sandbox-btn sandbox-btn-quiet inquiry-materials-index", () => {
        this.openShelfPreview(indexPath, "INDEX.md");
      }));
    }

    if (items.length > 0) {
      const list = el("ul", "inquiry-materials-list");
      for (const item of items) list.append(this.materialRow(item));
      section.append(list);
    }

    if (dossier?.follow_up_questions?.length) {
      const block = el("div", "inquiry-materials-followups");
      block.append(el("span", "inquiry-inline-label", t("curation.dossier.followUpsHeading")));
      const list = el("ul", "inquiry-materials-followup-list");
      for (const followUp of dossier.follow_up_questions) {
        const row = el("li", "inquiry-materials-followup");
        row.append(el("span", "inquiry-materials-followup-q", followUp.question));
        if (followUp.reason) row.append(el("p", "inquiry-inline-hint", followUp.reason));
        const actions = el("div", "inquiry-inline-row");
        if (this.extras.onAskPrompt) {
          actions.append(button(t("curation.dossier.askFollowUp"), "sandbox-btn sandbox-btn-quiet inquiry-followup-ask", () => {
            this.collapse(false);
            this.extras.onAskPrompt?.(followUp.question, inquiry.inquiry_id);
          }));
        }
        const key = `${inquiry.inquiry_id}\u0000${followUp.question}`;
        const addBtn = button(t("curation.dossier.addAsInquiry"), "curation-link inquiry-followup-add", () => {
          if (this.addedFollowUps.has(key)) return;
          this.addedFollowUps.add(key);
          this.render();
          void this.createSubInquiry(followUp.question, inquiry.inquiry_id);
        });
        addBtn.disabled = this.addedFollowUps.has(key);
        actions.append(addBtn);
        row.append(actions);
        list.append(row);
      }
      block.append(list);
      section.append(block);
    }

    return section;
  }

  private materialRow(item: CurationItem): HTMLElement {
    const row = el("li", `inquiry-material-row${item.artifact_id ? " is-registered" : ""}`);
    row.dataset.itemId = item.item_id;
    const { name } = shortLocator(item);
    const displayName = item.title || name;
    const shelfPath = item.shelf_path ?? "";
    const head = el("div", "inquiry-material-head");
    head.append(el("span", `curation-media media-${item.media}`, t(`curation.media.${item.media}` as MessageKey)));
    if (shelfPath) {
      head.append(button(displayName, "inquiry-material-name-btn", () => this.openShelfPreview(shelfPath, displayName)));
    } else {
      head.append(el("span", "inquiry-material-name", displayName));
    }
    row.append(head);
    if (shelfPath) row.append(el("code", "inquiry-material-path", shelfPath));
    const actions = el("div", "inquiry-material-actions");
    if (shelfPath) {
      actions.append(button(t("curation.shelf.preview"), "sandbox-btn sandbox-btn-quiet inquiry-material-preview", () =>
        this.openShelfPreview(shelfPath, displayName)));
    }
    if (item.artifact_id) {
      actions.append(el("span", "curation-chip is-done", t("inquiry.materials.registered")));
    } else {
      const sessionId = this.extras.getSessionId?.() ?? null;
      if (sessionId) {
        const busy = this.workingShelfItems.has(item.item_id);
        const regBtn = button(
          busy ? t("curation.shelf.registering") : t("curation.shelf.register"),
          "sandbox-btn sandbox-btn-quiet inquiry-material-register",
          () => void this.registerMaterialItem(sessionId, item, displayName),
        );
        regBtn.disabled = busy;
        actions.append(regBtn);
      }
    }
    row.append(actions);
    return row;
  }

  private openShelfPreview(shelfPath: string, title?: string): void {
    eventBus.emit("open-shelf-file", {
      sandboxSessionId: this.extras.getSessionId?.() ?? null,
      shelfPath,
      title,
      onRegistered: () => {
        this.refresh();
        this.extras.onShelfChanged?.();
      },
    });
  }

  private async registerMaterialItem(sessionId: string, item: CurationItem, displayName: string): Promise<void> {
    if (this.workingShelfItems.has(item.item_id)) return;
    this.workingShelfItems.add(item.item_id);
    this.render();
    try {
      const reg = await registerShelfItem(sessionId, item.item_id);
      eventBus.emit("source-map-changed", { reason: "curation", preserveReader: true });
      const msg = reg.fallbackNote
        ? t("curation.shelf.registeredWithFallback", { name: displayName, note: reg.fallbackNote })
        : t("curation.shelf.registeredToast", { name: displayName });
      this.toast(msg, "success");
    } catch (error) {
      this.toast(errorMessage(error), "error");
    } finally {
      this.workingShelfItems.delete(item.item_id);
      await this.reload();
      this.extras.onShelfChanged?.();
    }
  }

  private curationForm(draft: CurationDraft): HTMLElement {
    const form = el("div", "inquiry-receipt-draft inquiry-curation-form");
    form.append(el("div", "inquiry-inline-heading", t("curation.form.heading")));
    const roots = el("ul", "curation-roots");
    roots.setAttribute("aria-label", t("curation.scope.roots"));
    for (const root of draft.roots) {
      const row = el("li", "curation-root");
      row.append(el("code", "", root));
      const remove = button("×", "curation-root-remove", () => {
        draft.roots = draft.roots.filter(item => item !== root);
        this.render();
      });
      remove.setAttribute("aria-label", t("curation.scope.removeRoot"));
      row.append(remove);
      roots.append(row);
    }
    const add = button(t("curation.scope.addRoot"), "sandbox-btn sandbox-btn-quiet inquiry-curation-pick", () => void (async () => {
      try {
        const picked = await pickCurationDirectory();
        if (picked && !draft.roots.includes(picked)) draft.roots.push(picked);
        this.render();
      } catch (error) {
        this.toast(errorMessage(error), "error");
      }
    })());
    form.append(this.labelled(t("curation.scope.roots"), roots, add));
    if (draft.roots.length > 0) {
      const alsoMountLabel = el("label", "curation-network");
      const alsoMountCheck = el("input");
      alsoMountCheck.type = "checkbox";
      alsoMountCheck.checked = draft.alsoMount;
      alsoMountCheck.onchange = () => { draft.alsoMount = alsoMountCheck.checked; };
      alsoMountLabel.append(alsoMountCheck, el("span", "", t("inquiry.mount.alsoMount")));
      form.append(alsoMountLabel);
    }
    const textarea = (value: string, placeholder: string, onInput: (value: string) => void) => {
      const node = el("textarea", "sandbox-input inquiry-receipt-body");
      node.rows = 2;
      node.value = value;
      node.placeholder = placeholder;
      node.setAttribute("aria-label", placeholder);
      node.addEventListener("input", () => onInput(node.value));
      return node;
    };
    const network = el("label", "curation-network");
    const check = el("input");
    check.type = "checkbox";
    check.checked = draft.network;
    check.onchange = () => { draft.network = check.checked; };
    network.append(check, el("span", "", t("curation.scope.network")));
    form.append(
      textarea(draft.urls, t("curation.form.urlsPlaceholder"), value => {
        draft.urls = value;
        if (value.trim() && !draft.network) { draft.network = true; check.checked = true; }
      }),
      textarea(draft.queries, t("curation.form.queriesPlaceholder"), value => {
        draft.queries = value;
        if (value.trim() && !draft.network) { draft.network = true; check.checked = true; }
      }),
      network,
    );
    const reason = el("input", "sandbox-input inquiry-inline-refined");
    reason.value = draft.reason;
    reason.placeholder = t("curation.form.reasonPlaceholder");
    reason.setAttribute("aria-label", t("curation.form.reasonPlaceholder"));
    reason.addEventListener("input", () => { draft.reason = reason.value; });
    form.append(reason);
    const start = async () => {
      const scope: CurationScope = {
        inquiry_id: draft.inquiryId,
        roots: draft.roots,
        urls: lines(draft.urls),
        queries: lines(draft.queries),
        network: draft.network,
        reason: draft.reason.trim(),
      };
      if (!scope.roots.length && !scope.urls.length && !scope.queries.length) {
        this.toast(t("curation.form.needScope"), "error");
        return;
      }
      if (await this.curate(scope)) {
        if (draft.alsoMount && draft.roots.length > 0 && this.investigationId) {
          for (const rootPath of draft.roots) {
            const base = rootPath.replace(/\/+$/, "").split("/").pop() || rootPath;
            try {
              await mountInquiryRoot(draft.inquiryId, rootPath, base, this.investigationId);
            } catch {
              /* curation already started; ignore mount error if directory is ineligible */
            }
          }
          void this.reload();
        }
        this.curationDraft = null;
        this.render();
        if (this.isOpen) this.panel.focus({ preventScroll: true });
      }
    };
    const footer = el("div", "inquiry-inline-row");
    footer.append(
      el("span", "inquiry-inline-spacer"),
      button(t("inquiry.receipt.cancel"), "sandbox-btn sandbox-btn-quiet", () => { this.curationDraft = null; this.render(); }),
      button(t("curation.form.start"), "sandbox-btn sandbox-btn-primary inquiry-curation-start", () => void start()),
    );
    form.append(footer);
    return form;
  }

  private receiptSection(inquiry: InquiryView): HTMLElement {
    const section = el("div", "inquiry-receipts");
    section.append(
      el("div", "inquiry-inline-heading", t("inquiry.receipt.heading", { count: inquiry.receipts.length })),
      el("p", "inquiry-inline-hint", `${modeRequirement(inquiry.mode)} ${t("inquiry.receipt.requirementNote")}`),
    );
    if (inquiry.receipts.length === 0) section.append(el("p", "inquiry-inline-hint", t("inquiry.receipt.intro")));
    for (const receipt of [...inquiry.receipts].reverse()) section.append(this.receiptCard(inquiry, receipt));
    if (this.draft?.inquiryId === inquiry.inquiry_id) {
      section.append(this.receiptForm(inquiry, this.draft));
    } else {
      section.append(button(t("inquiry.receipt.new"), "sandbox-btn sandbox-btn-quiet inquiry-receipt-new", () => {
        this.draft = {
          inquiryId: inquiry.inquiry_id,
          group: "explanation",
          form: "explain_back",
          body: "",
          snapshotId: null,
          referencedShelfPaths: [],
        };
        this.render();
        this.inner.querySelector<HTMLTextAreaElement>(".inquiry-receipt-body")?.focus();
      }));
    }
    return section;
  }

  private availableShelfFiles(inquiry: InquiryView): Array<{ path: string; label: string }> {
    const out: Array<{ path: string; label: string }> = [];
    const seen = new Set<string>();
    const collect = (source: InquiryView, sharedFromAncestor: boolean) => {
      const formatLabel = (raw: string) =>
        sharedFromAncestor ? t("inquiry.receipt.sharedFromParent", { label: raw }) : raw;
      const indexPath = source.materials?.indexShelfPath;
      if (indexPath && !seen.has(indexPath)) {
        seen.add(indexPath);
        out.push({ path: indexPath, label: formatLabel("INDEX.md") });
      }
      for (const item of source.materials?.items ?? []) {
        const path = item.shelf_path;
        if (!path || seen.has(path)) continue;
        seen.add(path);
        const { name } = shortLocator(item);
        out.push({ path, label: formatLabel(item.title || name) });
      }
    };
    collect(inquiry, false);
    for (const ancestor of ancestorsOf(this.board?.inquiries ?? [], inquiry)) {
      collect(ancestor, true);
    }
    return out;
  }

  private receiptCard(inquiry: InquiryView, receipt: InquiryReceipt): HTMLElement {
    const card = el("article", `inquiry-receipt group-${groupOf(receipt.form)} assess-${receipt.self_assessment ?? "none"}`);
    card.dataset.receiptId = receipt.receipt_id;
    const head = el("div", "inquiry-receipt-head");
    head.append(el("span", "inquiry-receipt-form", formLabel(receipt.form)));
    if (receipt.source.kind === "message") head.append(el("span", "inquiry-row-meta", t("inquiry.receipt.source.message")));
    head.append(el("span", "inquiry-inline-spacer"));
    const confirming = this.pendingWithdraw === receipt.receipt_id;
    const withdraw = button(confirming ? t("inquiry.receipt.withdrawConfirmShort") : t("inquiry.receipt.withdraw"),
      `inquiry-receipt-withdraw${confirming ? " is-confirming" : ""}`, () => {
        if (!confirming) {
          this.pendingWithdraw = receipt.receipt_id;
          this.render();
          return;
        }
        this.pendingWithdraw = null;
        void this.run(() => withdrawReceipt(receipt.receipt_id, this.investigationId));
      });
    if (confirming) withdraw.title = t("inquiry.receipt.withdrawConfirm");
    head.append(withdraw);
    card.append(head);

    if (receipt.source.kind === "ink_snapshot") {
      card.append(el("p", "inquiry-receipt-ink", t("inquiry.receipt.source.ink", { name: receiptSummary(receipt) })));
    }
    if (receipt.body.trim()) {
      const body = el("div", `inquiry-receipt-body-view sandbox-line-text markdown-body${isCodeForm(receipt.form) ? " is-code" : ""}`);
      body.innerHTML = renderBubbleHtml(receiptMarkdown(receipt));
      card.append(body);
    }

    card.append(this.labelled(t("inquiry.receipt.field.assessment"),
      segmented<SelfAssessment>(SELF_ASSESSMENTS, receipt.self_assessment ?? null, assessmentLabel, value => {
        if (value !== receipt.self_assessment) {
          void this.run(() => updateReceipt({ receipt_id: receipt.receipt_id, self_assessment: value }, this.investigationId));
        }
      }, t("inquiry.receipt.field.assessment"))));

    card.append(...this.receiptCoverRows(inquiry, receipt));

    const shelfChoices = this.availableShelfFiles(inquiry);
    const citedPaths = receipt.referenced_shelf_paths ?? [];
    if (citedPaths.length > 0 || shelfChoices.length > 0) {
      const shelfWrap = el("div", "inquiry-receipt-shelf-wrap");
      if (citedPaths.length > 0) {
        const citedRow = el("div", "inquiry-receipt-shelf-refs");
        for (const path of citedPaths) {
          const label = shelfChoices.find(c => c.path === path)?.label || path.split("/").pop() || path;
          const pair = el("span", "inquiry-shelf-ref-pair");
          const openChip = button(`📄 ${summary(label)}`, "inquiry-shelf-ref-chip", () => {
            this.openShelfPreview(path, label);
          });
          openChip.dataset.shelfPath = path;
          openChip.title = t("inquiry.receipt.openShelfRefTitle", { path });
          const detach = button("×", "inquiry-shelf-ref-remove", () => {
            const next = citedPaths.filter(p => p !== path);
            void this.run(() => updateReceipt({ receipt_id: receipt.receipt_id, referenced_shelf_paths: next }, this.investigationId));
          });
          detach.title = path;
          detach.setAttribute("aria-label", label);
          pair.append(openChip, detach);
          citedRow.append(pair);
        }
        shelfWrap.append(citedRow);
      }
      if (shelfChoices.length > 0) {
        const pickerKey = `receipt:${receipt.receipt_id}`;
        const picker = el("details", "inquiry-collapsible-picker");
        picker.open = this.openShelfPickers.has(pickerKey);
        picker.ontoggle = () => {
          if (!picker.isConnected) return;
          if (picker.open) this.openShelfPickers.add(pickerKey);
          else this.openShelfPickers.delete(pickerKey);
        };
        picker.append(el(
          "summary",
          "inquiry-collapsible-picker-summary",
          t("inquiry.receipt.shelfPickerSummary", { selected: citedPaths.length, total: shelfChoices.length }),
        ));
        const grid = el("div", "inquiry-receipt-shelf-refs");
        for (const choice of shelfChoices) {
          const on = citedPaths.includes(choice.path);
          const chip = button(
            on ? `✓ ${summary(choice.label)}` : `+ ${summary(choice.label)}`,
            `inquiry-cover-chip inquiry-shelf-ref-toggle${on ? " is-on" : ""}`,
            () => {
              const next = on
                ? citedPaths.filter(p => p !== choice.path)
                : [...citedPaths, choice.path];
              void this.run(() => updateReceipt({ receipt_id: receipt.receipt_id, referenced_shelf_paths: next }, this.investigationId));
            },
          );
          chip.dataset.shelfPath = choice.path;
          chip.setAttribute("aria-pressed", String(on));
          chip.title = choice.path;
          grid.append(chip);
        }
        picker.append(grid);
        shelfWrap.append(picker);
      }
      card.append(this.labelled(t("inquiry.receipt.field.shelfRefs"), shelfWrap));
    }

    const actions = el("div", "inquiry-receipt-actions");
    const listen = button(t("inquiry.receipt.listen"), "sandbox-btn sandbox-btn-primary inquiry-receipt-listen", () => {
      void this.listen(receipt.receipt_id).then(started => { if (started) this.collapse(false); });
    });
    listen.title = t("inquiry.receipt.listenTitle");
    actions.append(listen);
    const rounds = receipt.listener_feedback.length;
    if (rounds === 0) {
      actions.append(el("span", "inquiry-row-meta", t("inquiry.receipt.feedbackNone")));
    } else {
      const open = this.openFeedback.has(receipt.receipt_id);
      const toggle = button(t("inquiry.receipt.feedback", { count: rounds }), "inquiry-inline-disclosure", () => {
        if (open) this.openFeedback.delete(receipt.receipt_id);
        else this.openFeedback.add(receipt.receipt_id);
        this.render();
      });
      toggle.setAttribute("aria-expanded", String(open));
      actions.append(toggle);
    }
    card.append(actions);
    if (rounds > 0 && this.openFeedback.has(receipt.receipt_id)) card.append(this.feedbackList(receipt));
    return card;
  }

  private feedbackList(receipt: InquiryReceipt): HTMLElement {
    const list = el("div", "inquiry-receipt-feedback");
    for (const feedback of [...receipt.listener_feedback].reverse()) {
      const item = el("div", "inquiry-feedback-item");
      const text = el("div", "sandbox-line-text markdown-body");
      text.innerHTML = renderBubbleHtml(feedback.text);
      item.append(text);
      if (feedback.machine_checks.length > 0) {
        const checks = el("div", "inquiry-feedback-checks");
        checks.append(el("span", "inquiry-row-meta", t("inquiry.receipt.checks")));
        for (const check of feedback.machine_checks) {
          const chip = el("span", `inquiry-check-chip status-${check.status}`, `${check.tool} · ${check.status}`);
          chip.title = check.args_summary;
          checks.append(chip);
        }
        item.append(checks);
      }
      if (feedback.round_id && this.extras.onJumpToRound) {
        const jumpRow = el("div", "inquiry-feedback-actions");
        const jumpBtn = button(
          t("inquiry.receipt.jumpToRound"),
          "sandbox-btn sandbox-btn-quiet inquiry-feedback-jump",
          () => this.extras.onJumpToRound?.(feedback.thread_id ?? null, feedback.round_id),
        );
        jumpBtn.dataset.roundId = feedback.round_id;
        jumpRow.append(jumpBtn);
        item.append(jumpRow);
      }
      list.append(item);
    }
    return list;
  }

  private receiptForm(inquiry: InquiryView, draft: ReceiptDraft): HTMLElement {
    const form = el("div", "inquiry-receipt-draft");
    const draftHead = el("div", "inquiry-receipt-draft-head");
    draftHead.append(el("div", "inquiry-inline-heading", t("inquiry.receipt.newHeading")));
    const shelfBtn = button(
      t("studyAssets.shelf.openFromReceipt"),
      "sandbox-btn sandbox-btn-quiet inquiry-receipt-open-shelf",
      () => eventBus.emit("toggle-study-shelf", { open: true }),
    );
    shelfBtn.title = t("studyAssets.shelf.openFromReceiptTitle");
    draftHead.append(shelfBtn);
    form.append(draftHead);
    form.append(this.labelled(t("inquiry.receipt.field.group"), segmented<ReceiptGroup>(RECEIPT_GROUPS, draft.group, groupLabel, value => {
      if (value === draft.group) return;
      draft.group = value;
      draft.form = GROUP_FORMS[value][0];
      this.render();
    }, t("inquiry.receipt.field.group"))));
    const forms = GROUP_FORMS[draft.group];
    if (forms.length > 1) {
      form.append(this.labelled(t("inquiry.receipt.field.form"), segmented<ReceiptForm>(forms, draft.form, formLabel, value => {
        draft.form = value;
        this.render();
      }, t("inquiry.receipt.field.form"))));
    }
    const save = async () => {
      const body = draft.body.trim();
      const ink = draft.group === "ink";
      if (ink ? !draft.snapshotId : !body) return;
      const snapshot = ink ? this.board?.inkSnapshots.find(item => item.snapshotId === draft.snapshotId) : undefined;
      const ok = await this.run(() => createReceipt({
        inquiry_id: draft.inquiryId,
        form: draft.form,
        body: isCodeForm(draft.form) ? draft.body : body,
        source: snapshot ? { kind: "ink_snapshot", snapshot_id: snapshot.snapshotId, document_id: snapshot.documentId } : { kind: "typed" },
        referenced_shelf_paths: draft.referencedShelfPaths.length > 0 ? draft.referencedShelfPaths : undefined,
      }, this.investigationId));
      if (!ok) return;
      this.draft = null;
      this.render();
    };
    if (draft.group === "ink") {
      const snapshots = this.board?.inkSnapshots ?? [];
      if (snapshots.length === 0) {
        form.append(el("p", "inquiry-inline-hint", t("inquiry.receipt.inkEmpty")));
      } else {
        form.append(el("p", "inquiry-inline-hint", t("inquiry.receipt.inkPick")));
        const list = el("div", "inquiry-ink-choices");
        list.setAttribute("role", "radiogroup");
        list.setAttribute("aria-label", t("inquiry.receipt.inkPick"));
        for (const snapshot of snapshots) {
          const on = snapshot.snapshotId === draft.snapshotId;
          const name = [snapshot.documentTitle, snapshot.label].filter(part => part && part.trim()).join(" · ") || snapshot.snapshotId;
          const pill = button(name, `inquiry-pill${on ? " is-selected" : ""}`, () => {
            draft.snapshotId = snapshot.snapshotId;
            this.render();
          });
          pill.setAttribute("role", "radio");
          pill.setAttribute("aria-checked", String(on));
          list.append(pill);
        }
        form.append(list);
      }
    }
    const text = el("textarea", `sandbox-input inquiry-receipt-body${isCodeForm(draft.form) ? " is-code" : ""}`);
    text.rows = draft.group === "ink" ? 1 : 4;
    text.value = draft.body;
    text.spellcheck = !isCodeForm(draft.form);
    text.placeholder = t(draft.group === "ink"
      ? "inquiry.receipt.placeholder.caption"
      : draft.group === "code" ? "inquiry.receipt.placeholder.code"
        : draft.group === "example" ? "inquiry.receipt.placeholder.example" : "inquiry.receipt.placeholder.explanation");
    text.setAttribute("aria-label", t("inquiry.receipt.newHeading"));
    text.addEventListener("input", () => { draft.body = text.value; });
    text.addEventListener("keydown", event => {
      if (event.key === "Enter" && (event.metaKey || event.ctrlKey) && !event.isComposing) {
        event.preventDefault();
        void save();
      }
    });
    form.append(text, el("p", "inquiry-inline-hint", t("inquiry.receipt.frozenHint")));
    const shelfChoices = this.availableShelfFiles(inquiry);
    if (shelfChoices.length > 0) {
      const pickerKey = `draft:${inquiry.inquiry_id}`;
      const picker = el("details", "inquiry-collapsible-picker");
      picker.open = this.openShelfPickers.has(pickerKey) || shelfChoices.length <= 3;
      picker.ontoggle = () => {
        if (!picker.isConnected) return;
        if (picker.open) this.openShelfPickers.add(pickerKey);
        else this.openShelfPickers.delete(pickerKey);
      };
      picker.append(el(
        "summary",
        "inquiry-collapsible-picker-summary",
        t("inquiry.receipt.shelfPickerSummary", { selected: draft.referencedShelfPaths.length, total: shelfChoices.length }),
      ));
      const chips = el("div", "inquiry-receipt-covers");
      for (const choice of shelfChoices) {
        const on = draft.referencedShelfPaths.includes(choice.path);
        const chip = button(summary(choice.label), `inquiry-cover-chip${on ? " is-on" : ""}`, () => {
          draft.referencedShelfPaths = on
            ? draft.referencedShelfPaths.filter(p => p !== choice.path)
            : [...draft.referencedShelfPaths, choice.path];
          this.openShelfPickers.add(pickerKey);
          this.render();
        });
        chip.dataset.shelfPath = choice.path;
        chip.setAttribute("aria-pressed", String(on));
        chip.title = choice.path;
        chips.append(chip);
      }
      picker.append(chips);
      form.append(this.labelled(t("inquiry.receipt.field.shelfRefsPick"), picker));
    }
    const footer = el("div", "inquiry-inline-row");
    footer.append(
      el("span", "inquiry-inline-spacer"),
      button(t("inquiry.receipt.cancel"), "sandbox-btn sandbox-btn-quiet", () => { this.draft = null; this.render(); }),
      button(t("inquiry.receipt.save"), "sandbox-btn sandbox-btn-primary inquiry-receipt-save", () => void save()),
    );
    form.append(footer);
    return form;
  }

  private unfrozenCandidatesForResolve(inquiry: InquiryView): FreezeCandidate[] {
    const activeMountIds = new Set((inquiry.mountedRoots ?? []).filter(m => m.exists).map(m => m.mount_id));
    if (activeMountIds.size === 0) return [];
    const seen = new Map<string, FreezeCandidate>();
    const alreadyFrozenNames = new Set(
      (inquiry.materials?.items ?? [])
        .map(item => item.locator)
        .filter(Boolean),
    );
    const browsed = this.browsedMountedFiles.get(inquiry.inquiry_id);
    if (browsed) {
      for (const [key, candidate] of browsed.entries()) {
        if (!activeMountIds.has(candidate.mountId)) continue;
        const mount = inquiry.mountedRoots?.find(m => m.mount_id === candidate.mountId);
        const full = mount ? `${mount.root_path.replace(/\/+$/, "")}/${candidate.relPath}` : "";
        if (full && alreadyFrozenNames.has(full)) continue;
        seen.set(key, candidate);
      }
    }
    for (const mountId of activeMountIds) {
      const listing = this.mountListings.get(this.mountKey(inquiry.inquiry_id, mountId))?.listing;
      if (!listing) continue;
      for (const entry of listing.entries) {
        if (entry.isDir || !entry.supported || entry.frozenShelfPath) continue;
        const key = `${mountId}\u0000${entry.relPath}`;
        if (!seen.has(key)) {
          seen.set(key, { mountId, relPath: entry.relPath, name: entry.name });
        }
      }
    }
    return [...seen.values()];
  }

  private resolveSection(inquiry: InquiryView): HTMLElement {
    const section = el("div", "inquiry-resolve");
    if (inquiry.status === "answered") {
      section.classList.add("is-answered");
      section.append(el("span", "inquiry-resolve-done", t("inquiry.resolve.done")));
      const summaryText = inquiry.resolution?.summary;
      if (summaryText) section.append(el("span", "inquiry-resolve-summary", t("inquiry.resolve.summary", { summary: summaryText })));
      section.append(el("span", "inquiry-inline-spacer"));
      const reopen = button(t("inquiry.resolve.reopen"), "sandbox-btn sandbox-btn-quiet", () =>
        void this.run(() => updateInquiry({ inquiry_id: inquiry.inquiry_id, status: "open" }, this.investigationId)));
      reopen.title = t("inquiry.resolve.reopenTitle");
      section.append(reopen);
      return section;
    }
    const all = this.board?.inquiries ?? [];
    const resolvable = canResolve(inquiry, all);
    const hasOwnUnderstood = understoodReceipts(inquiry).length > 0;
    const prog = subInquiryProgress(all, inquiry.inquiry_id);
    if (this.resolving?.inquiryId === inquiry.inquiry_id) {
      const state = this.resolving;
      const candidates = this.unfrozenCandidatesForResolve(inquiry);
      const wrap = el("div", "inquiry-resolve-panel");
      if (candidates.length > 0) {
        const freezeBox = el("div", "inquiry-resolve-freeze");
        freezeBox.append(
          el("div", "inquiry-resolve-freeze-title", t("inquiry.resolve.freezeHeading")),
          el("p", "inquiry-inline-hint", t("inquiry.resolve.freezeHint")),
        );
        const list = el("div", "inquiry-resolve-freeze-list");
        for (const candidate of candidates) {
          const key = `${candidate.mountId}\u0000${candidate.relPath}`;
          const label = el("label", "inquiry-resolve-freeze-item");
          const check = el("input");
          check.type = "checkbox";
          check.checked = state.freezeKeys.has(key);
          check.onchange = () => {
            if (check.checked) state.freezeKeys.add(key);
            else state.freezeKeys.delete(key);
            this.render();
          };
          label.append(check, el("code", "", candidate.relPath));
          list.append(label);
        }
        freezeBox.append(list);
        wrap.append(freezeBox);
      }
      const input = el("input", "sandbox-input inquiry-resolve-summary-input");
      input.value = state.summary;
      input.placeholder = t("inquiry.resolve.summaryPlaceholder");
      input.setAttribute("aria-label", t("inquiry.resolve.summaryPlaceholder"));
      input.addEventListener("input", () => { state.summary = input.value; });
      const selectedFiles = candidates.filter(c => state.freezeKeys.has(`${c.mountId}\u0000${c.relPath}`));
      const confirm = async () => {
        const ok = await this.run(async () => {
          if (selectedFiles.length > 0) {
            await freezeMountedFiles(
              inquiry.inquiry_id,
              selectedFiles.map(c => ({ mountId: c.mountId, relPath: c.relPath })),
              this.investigationId,
            );
            this.extras.onShelfChanged?.();
          }
          await resolveInquiry(inquiry.inquiry_id, state.summary.trim() || null, this.investigationId);
        });
        if (ok) {
          this.resolving = null;
          this.render();
        }
      };
      input.addEventListener("keydown", event => {
        if (event.key === "Enter" && !event.isComposing) { event.preventDefault(); void confirm(); }
      });
      const actionsRow = el("div", "inquiry-inline-row");
      const confirmLabel = selectedFiles.length > 0
        ? t("inquiry.resolve.freezeConfirm", { count: selectedFiles.length })
        : t("inquiry.resolve.confirm");
      actionsRow.append(
        input,
        button(t("inquiry.receipt.cancel"), "sandbox-btn sandbox-btn-quiet", () => { this.resolving = null; this.render(); }),
        button(confirmLabel, "sandbox-btn sandbox-btn-primary inquiry-resolve-confirm", () => void confirm()),
      );
      wrap.append(actionsRow);
      section.append(wrap);
      return section;
    }
    const action = button(t("inquiry.resolve.action"), "sandbox-btn sandbox-btn-quiet inquiry-resolve-action", () => {
      const defaults = new Set(
        this.unfrozenCandidatesForResolve(inquiry).map(c => `${c.mountId}\u0000${c.relPath}`),
      );
      this.resolving = { inquiryId: inquiry.inquiry_id, summary: "", freezeKeys: defaults };
      this.render();
      this.inner.querySelector<HTMLInputElement>(".inquiry-resolve-summary-input")?.focus();
    });
    action.disabled = !resolvable;
    const needMsg = prog.total > 0
      ? t("inquiry.resolve.needReceiptOrChild")
      : t("inquiry.resolve.needReceipt");
    if (!resolvable) action.title = needMsg;
    section.append(action);
    if (!resolvable) {
      section.append(el("span", "inquiry-inline-hint", needMsg));
    } else if (!hasOwnUnderstood && prog.answered > 0) {
      section.append(el("span", "inquiry-inline-hint", t("inquiry.resolve.childrenBacked", { answered: prog.answered, total: prog.total })));
    }
    return section;
  }

  /**
   * What a receipt covers: accepted objects of the question, each pinned to the
   * revision the user confirmed (expansion flow v0.2, V1). Older whole-proposal
   * covers stay visible and can only be removed.
   */
  private receiptCoverRows(inquiry: InquiryView, receipt: InquiryReceipt): HTMLElement[] {
    const rows: HTMLElement[] = [];
    const covered = receipt.covered_objects ?? [];
    const coveredIds = covered.map(object => object.object_id);
    const ids = [...coveredIds, ...coverableObjects(inquiry).map(object => object.objectId).filter(id => !coveredIds.includes(id))];
    const update = (patch: Omit<ReceiptUpdate, "receipt_id">) =>
      void this.run(() => updateReceipt({ receipt_id: receipt.receipt_id, ...patch }, this.investigationId));
    const chips = el("div", "inquiry-receipt-covers");
    for (const id of ids) {
      const pinned = covered.find(object => object.object_id === id);
      const state = pinned ? coverState(pinned, inquiry.objects) : "current";
      const label = inquiry.objects?.find(object => object.objectId === id)?.label || id;
      const chip = button(summary(label), `inquiry-cover-chip${pinned ? " is-on" : ""}${state === "current" ? "" : ` is-${state}`}`, () => {
        update({ covered_objects: pinned ? coveredIds.filter(other => other !== id) : [...coveredIds, id] });
      });
      chip.dataset.objectId = id;
      chip.setAttribute("aria-pressed", String(!!pinned));
      chip.title = label;
      chips.append(chip);
      if (state === "changed") {
        chips.append(
          el("span", "inquiry-cover-note", t("inquiry.receipt.cover.changed")),
          button(t("inquiry.receipt.cover.reconfirm"), "inquiry-cover-reconfirm", () => update({ reconfirm_objects: [id] })),
        );
      } else if (state === "retired" || state === "missing") {
        chips.append(el("span", "inquiry-cover-note", t(`inquiry.receipt.cover.${state}`)));
      }
    }
    if (ids.length === 0) chips.append(el("span", "inquiry-inline-hint", t("inquiry.receipt.cover.none")));
    rows.push(this.labelled(t("inquiry.receipt.field.covers"), chips));
    if (receipt.covers.length > 0) {
      const legacy = el("div", "inquiry-receipt-covers inquiry-receipt-legacy");
      for (const id of receipt.covers) {
        const title = inquiry.serving.find(changeSet => changeSet.changeSetId === id)?.title || id;
        const chip = button(`${summary(title)} ×`, "inquiry-cover-chip is-legacy", () => {
          update({ covers: receipt.covers.filter(other => other !== id) });
        });
        chip.dataset.changeSetId = id;
        chip.title = t("inquiry.receipt.cover.legacyRemove");
        legacy.append(chip);
      }
      rows.push(this.labelled(t("inquiry.receipt.field.legacyCovers"), legacy));
    }
    return rows;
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
