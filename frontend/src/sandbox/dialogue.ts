/**
 * S1 dialogue shell (docs/sandbox-flow.md §4.2, §5 S1): a plain chat over one
 * sandbox session, backed by the selected local harness with Mathscape MCP tools,
 * plus a per-turn process timeline (collapsible cards before the answer).
 *
 * A2 (A-PR2): the same shell renders in one of two dock modes. `sidebar`
 * (default) pins it to the right edge below the top bar and shrinks the map
 * pane so map and dialogue share the screen; `floating` is the S1 window
 * (draggable, corner-resizable). The header button switches modes; the
 * mode, sidebar width, and floating size/position are all remembered. When
 * collapsed it becomes a draggable float handle that reopens in the last
 * mode. A window too narrow for a sidebar renders floating. The status
 * line shows harness availability; when the adapter supports selection a
 * model <select> and a reasoning-effort <select> (levels from the selected
 * model's catalog entry) let the user pick before the next round. Both are
 * disabled while a round runs.
 *
 * A-PR3: agent and user bubbles render Markdown + KaTeX (bubble.ts); ids in
 * bubbles and in process-card args/results become cite chips (cite.ts) that
 * select the node on the map through `setCiteContext().jump`.
 *
 * Composer chips: the input (composer.ts) shows the same chips for ids the
 * landscape or this session's tool results know; sending expands them back
 * to the full ids, so the agent receives exactly what was pasted or typed.
 *
 * Map Scene Player (first slice): every live tool_call / tool_result compiles
 * to a map scene (scene/compile.ts) played through `setCiteContext().scenes`;
 * process cards replay one step (▶ per step) or the whole turn (回放全部),
 * recompiled from the round's persisted events.
 *
 * Everything the agent reads or writes is the session's isolated copy; the
 * shell never touches the checkpoint. The reply is only shown once the round
 * has an event stream — no fake "connected" state.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import { errorMessage } from "../core/ipc";
import { eventBus } from "../core/events";
import { t } from "../i18n";
import { createPiIcon } from "./pi-icons";
import { RuntimePopover } from "./runtime-popover";
import { ThreadList, type ThreadMutationPatch } from "./thread-list";
import {
  summarizeThreads,
  threadLabel,
  ThreadDrafts,
  ThreadReads,
  ThreadScrolls,
  type ThreadRef,
} from "./thread-summary";
import {
  agentStatusLine,
  effortOptionLabel,
  effortOptions,
  modelCatalogHint,
  modelOptionLabel,
  ROLE_LABEL,
  type AgentEventLike,
  type AgentStatusLike,
  type TranscriptRole,
} from "./format";
import type { IncidenceNode } from "../graph/projection";
import { renderBubbleHtml } from "./bubble";
import {
  buildCiteIndex,
  buildRoundCiteIndex,
  citeResolver,
  citeTextHtml,
  INK_NOTE_CITE_PREFIX,
  type CiteIndex,
  type CiteResolver,
  type CiteTarget,
} from "./cite";
import { QuestionStarters, starterDraft } from "./question-starters";
import { ChipComposer } from "./composer";
import { mentionTargets } from "./composer-chips";
import { createPiMascotSvg } from "./pi-mascot";
import {
  compileRoundScenes,
  compileToolScene,
  isParsingSummary,
  parsingScene,
  readPdfPages,
  resolveScene,
} from "./scene/compile";
import type { SceneDraft, SceneResolve, ToolScene } from "./scene/types";
import {
  clampSidebarWidth,
  effectiveDockMode,
  parseDockMode,
  parseSidebarWidth,
  type DockMode,
} from "./layout";
import {
  KIND_ICON,
  STATUS_LABEL,
  dialogueRows,
  type ToolStep,
  type TurnUsage,
  type TurnView,
} from "./steps";
import {
  extractSageProbeCode,
  isSageProbeTool,
  parseSageProbeReceipt,
  renderSageReceiptCard,
} from "./sage-card";
import { closePiLab, openPiLab, openPiLabSketch } from "./pi-lab";
import {
  isSceneGetTool,
  isSceneProposeTool,
  parseStoredMathScene,
  renderMathScenePlayer,
} from "./scene-card";
import {
  isSketchGetTool,
  isSketchProposeTool,
  parseStoredMathSketch,
  renderSketchCard,
  type StoredMathSketch,
} from "./sketch-card";
import { createSandboxSideAskController } from "./side-ask-client";
import { openProposalReview, reviewBeforeLeaving } from "../review/change-sets";
import { INQUIRY_FOCUS_EVENT, InquiryDock } from "../inquiry/inline";
import { routeOffer } from "../inquiry/study-route";
import { CurationDeck, type CurationTabSummary } from "../curation/deck";
import { createCuration, type CurationScope } from "../curation/api";
import { WORKSPACE_DIALOGUE_ID, dialogueInvestigationId } from "./chrome";
import "../review/change-sets.css";

export const DIALOGUE_EVENT = "sandbox://dialogue";
export const DIALOGUE_SIZE_KEY = "mathscape:sandbox-dialogue-size";
export const DIALOGUE_POS_KEY = "mathscape:sandbox-dialogue-pos";
export const DIALOGUE_FLOAT_POS_KEY = "mathscape:sandbox-float-pos";
export const DIALOGUE_MODE_KEY = "mathscape:sandbox-dialogue-mode";
export const DIALOGUE_SIDEBAR_WIDTH_KEY = "mathscape:sandbox-dialogue-sidebar-width";
/** Set on `.shell` while the sidebar is showing; layout CSS reads the width var. */
export const SIDEBAR_SHELL_CLASS = "has-sandbox-sidebar";
const SIDEBAR_WIDTH_VAR = "--sandbox-sidebar-width";
const SIDEBAR_KEY_STEP = 24;

const DEFAULT_WIDTH = 460;
const DEFAULT_HEIGHT = 520;
const MIN_WIDTH = 320;
const MIN_HEIGHT = 280;
const HANDLE_SIZE = 56;
const NO_EXTRA_TARGETS: readonly CiteTarget[] = [];

export interface TranscriptEntry {
  ts: string;
  role: TranscriptRole;
  text: string;
  round_id?: string;
  outcome?: string;
  /** Absent on lines written before dialogue threads existed (= "d1"). */
  thread_id?: string;
}

type DialogueThread = ThreadRef;

export interface PendingQuestionView {
  questionId: string;
  roundId: string;
  threadId: string;
  question: string;
  options?: string[];
  inkRequested: boolean;
  state: string;
  createdAt: string;
}

export interface SandboxInkSnapshotChoice {
  snapshotId: string;
  documentId: string;
  documentTitle: string;
  label?: string;
  createdAt: string;
}

interface QuestionDraft {
  selectedOption: string | null;
  note: string;
  inkSnapshotRef: string;
}

interface SessionDialogue {
  sandboxSessionId: string;
  /** Every thread's lines; the dock filters by the viewed thread. */
  transcript: TranscriptEntry[];
  threads: DialogueThread[];
  activeThreadId: string;
  events: AgentEventLike[];
  activeRoundId: string | null;
  pendingQuestions?: PendingQuestionView[];
  inkSnapshots?: SandboxInkSnapshotChoice[];
}

interface SendOutcome {
  roundId: string;
  userEntry: TranscriptEntry;
  activeThreadId?: string;
  pendingQuestions?: PendingQuestionView[];
  inkSnapshots?: SandboxInkSnapshotChoice[];
}

type DialogueUpdate =
  | { kind: "agent_event"; sandbox_session_id: string; event: AgentEventLike }
  | { kind: "transcript"; sandbox_session_id: string; entry: TranscriptEntry }
  | {
      kind: "pending_questions";
      sandbox_session_id: string;
      pending_questions: PendingQuestionView[];
      ink_snapshots: SandboxInkSnapshotChoice[];
    }
  | { kind: "round_started"; sandbox_session_id: string; round_id: string; thread_id: string; source: string }
  | { kind: "round_finished"; sandbox_session_id: string; round_id: string }
  | { kind: "curation"; sandbox_session_id: string; request_id: string; tool?: string; status?: string; detail?: string };

type Toast = (message: string, kind: "success" | "error") => void;

/** How the dock reaches the map without importing main (A-PR3). */
export interface CiteContext {
  /** Landscape projection nodes currently on the map. */
  nodes: () => readonly IncidenceNode[];
  /** Additional non-map cite targets (e.g. active live handwrite notes in `ink_documents`). */
  extraTargets?: () => readonly CiteTarget[];
  /** Select + reveal a projection node (or open a live ink note); the dock stays open. */
  jump: (nodeId: string) => void;
  /** Map Scene Player: live tool events and process-card replays. */
  scenes?: {
    live: (scene: ToolScene, part: "call" | "result") => void;
    replay: (scenes: ToolScene[]) => void;
    /** The round ended (or the session changed): forget in-flight calls. */
    idle?: () => void;
  };
  /**
   * Sync ensure (「解析中」): read a map node's current summary from a fresh
   * snapshot (re-rendering the map only if it changed). A long-running
   * scanned-PDF `material.read` polls this to tell parsing from reading.
   */
  probeSummary?: (nodeId: string) => Promise<string | null>;
}

/** First 「解析中」 probe after a scanned-page read starts, then every … */
/** The old textarea's maxLength, now checked on send (chips expand). */
const COMPOSER_MAX_LENGTH = 20_000;
/** Implicit first dialogue thread (mirrors `mathscape_sandbox::FIRST_THREAD_ID`). */
const FIRST_THREAD_ID = "d1";

export const PARSING_PROBE = { firstMs: 2500, everyMs: 3000 };

/** Cite resolver → scene resolver: unique map hits only (skip synthetic ink notes; no wrong flash). */
function sceneResolve(resolve: CiteResolver): SceneResolve {
  return (id) => {
    const hit = resolve(id);
    if (hit.status !== "map" || !hit.target) return null;
    if (hit.target.nodeId.startsWith(INK_NOTE_CITE_PREFIX)) return null;
    return { nodeId: hit.target.nodeId, label: hit.target.label };
  };
}

interface SizePref {
  width: number;
  height: number;
}

interface PosPref {
  left: number;
  top: number;
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className = "", text = ""): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text) node.textContent = text;
  return node;
}

function loadSize(): SizePref {
  try {
    const raw = localStorage.getItem(DIALOGUE_SIZE_KEY);
    if (!raw) return { width: DEFAULT_WIDTH, height: DEFAULT_HEIGHT };
    const parsed = JSON.parse(raw) as Partial<SizePref>;
    return {
      width: clamp(Number(parsed.width) || DEFAULT_WIDTH, MIN_WIDTH, maxWidth()),
      height: clamp(Number(parsed.height) || DEFAULT_HEIGHT, MIN_HEIGHT, maxHeight()),
    };
  } catch {
    return { width: DEFAULT_WIDTH, height: DEFAULT_HEIGHT };
  }
}

function saveSize(size: SizePref): void {
  try {
    localStorage.setItem(DIALOGUE_SIZE_KEY, JSON.stringify(size));
  } catch {
    /* Optional preference. */
  }
}

function loadPos(key = DIALOGUE_POS_KEY): PosPref | null {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<PosPref>;
    const left = Number(parsed.left);
    const top = Number(parsed.top);
    if (!Number.isFinite(left) || !Number.isFinite(top)) return null;
    return { left, top };
  } catch {
    return null;
  }
}

function savePos(pos: PosPref, key = DIALOGUE_POS_KEY): void {
  try {
    localStorage.setItem(key, JSON.stringify(pos));
  } catch {
    /* Optional preference. */
  }
}

function readPref(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writePref(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* Optional preference. */
  }
}

function clamp(value: number, min: number, max: number): number {
  return Math.round(Math.min(max, Math.max(min, value)));
}

function maxWidth(): number {
  return Math.max(MIN_WIDTH, window.innerWidth - 24);
}

function maxHeight(): number {
  return Math.max(MIN_HEIGHT, window.innerHeight - 24);
}

function defaultPos(size: SizePref): PosPref {
  return {
    left: Math.max(12, window.innerWidth - size.width - 20),
    top: Math.max(12, window.innerHeight - size.height - 20),
  };
}

export class SandboxDialogueDock {
  private readonly root: HTMLElement;
  private readonly title: HTMLElement;
  private readonly status: HTMLElement;
  private readonly backendSelect: HTMLSelectElement;
  private readonly backendWarning: HTMLElement;
  private readonly modelRow: HTMLElement;
  private readonly modelSelect: HTMLSelectElement;
  private readonly modelHint: HTMLElement;
  private readonly effortRow: HTMLElement;
  private readonly effortSelect: HTMLSelectElement;
  private readonly log: HTMLElement;
  private readonly starters: QuestionStarters;
  private readonly input: ChipComposer;
  private readonly sendButton: HTMLButtonElement;
  private readonly cancelButton: HTMLButtonElement;
  private readonly collapseButton: HTMLButtonElement;
  private readonly floatHandle: HTMLButtonElement;
  private readonly resizeHandle: HTMLElement;
  private readonly sideResizeHandle: HTMLElement;
  private readonly modeButton: HTMLButtonElement;
  private readonly runtime: RuntimePopover;
  private readonly threadRow: HTMLElement;
  private readonly threadList: ThreadList;
  private readonly reads = new ThreadReads();
  private readonly drafts = new ThreadDrafts();
  private readonly scrolls = new ThreadScrolls();
  private readonly finishedRounds = new Set<string>();
  private workspaceScope = "";
  private composerThreadId = "";
  private restoringDraft = false;
  private inkRound: string | null = null;
  private logPending = false;
  private renderedEntries: TranscriptEntry[] = [];
  private renderedRound: string | null = null;
  private readFrame = 0;
  private readonly newThreadButton: HTMLButtonElement;
  private readonly reviewButton: HTMLButtonElement;
  private readonly dialogueTabButton: HTMLButtonElement;
  private readonly inquiryButton: HTMLButtonElement;
  private readonly inquiryTabBadge: HTMLSpanElement;
  private readonly curationTabButton: HTMLButtonElement;
  private readonly curationTabBadge: HTMLSpanElement;
  private readonly curationTabDot: HTMLSpanElement;
  private readonly body: HTMLDivElement;
  private readonly inquiries: InquiryDock;
  private readonly curation: CurationDeck;
  private activeTab: "dialogue" | "inquiries" | "curation" = "dialogue";
  /** Last `${session}\0${inquiry}` sent to `sandbox_set_inquiry_focus`. */
  private sentInquiryFocus: string | null = null;
  private readonly questionDeck: HTMLElement;
  private readonly readonlyNote: HTMLElement;
  private readonly readonlyNoteText: HTMLElement;
  private readonly activateThreadButton: HTMLButtonElement;
  /** Element that gives the map pane room for the sidebar (`.shell`). */
  private readonly layoutHost: HTMLElement;

  private sessionId: string | null = null;
  private readonly sideAsk = createSandboxSideAskController(() => this.sessionId);
  private pinnedSessionId: string | null = null;
  private fallbackOpen: (() => void) | null = null;
  private transcript: TranscriptEntry[] = [];
  private events: AgentEventLike[] = [];
  private activeRoundId: string | null = null;
  /** Dialogue threads on this session's one isolated copy (§3.3). */
  private threads: DialogueThread[] = [];
  private activeThreadId: string = FIRST_THREAD_ID;
  /** Thread on screen; anything but the active one is read-only history. */
  private viewThreadId: string = FIRST_THREAD_ID;
  private pendingQuestions: PendingQuestionView[] = [];
  private inkSnapshots: SandboxInkSnapshotChoice[] = [];
  private readonly questionDrafts = new Map<string, QuestionDraft>();
  private switchingThread = false;
  private sending = false;
  private unlisten: Promise<UnlistenFn> | null = null;
  /** User override for a round's process section. Absent means follow running/done. */
  private readonly processOpen = new Map<string, boolean>();
  /** Step cards the user has expanded, keyed by round + step id. */
  private readonly stepOpen = new Set<string>();
  private size = loadSize();
  private pos: PosPref = loadPos(DIALOGUE_POS_KEY) ?? defaultPos(this.size);
  private floatPos: PosPref | null = loadPos(DIALOGUE_FLOAT_POS_KEY);
  private mode: DockMode = parseDockMode(readPref(DIALOGUE_MODE_KEY));
  private sidebarWidth = parseSidebarWidth(readPref(DIALOGUE_SIDEBAR_WIDTH_KEY), window.innerWidth);
  /** Last sidebar footprint pushed to the shell; avoids resize feedback loops. */
  private layoutKey = "none";
  private cite: CiteContext | null = null;
  private citeIndexCache: { nodes: readonly IncidenceNode[]; extra: readonly CiteTarget[]; index: CiteIndex } | null = null;
  /** Composer resolver: map index + every tool id this session has seen. */
  private mentionCache: { index: CiteIndex | null; targets: CiteTarget[] } | null = null;
  private composerCache: { index: CiteIndex; events: number; session: string | null; resolve: CiteResolver } | null = null;
  /** In-flight scanned-page `material.read` calls → probe timer. */
  private readonly parseWatch = new Map<string, ReturnType<typeof setTimeout>>();
  /** Calls the map currently shows as 「解析中」 (process card label). */
  private readonly parsingCalls = new Set<string>();

  constructor(
    host: HTMLElement,
    private readonly toast: Toast,
  ) {
    this.layoutHost = host.closest<HTMLElement>(".shell") ?? document.body;
    eventBus.on("insert-agent-feedback", ({ text, accept }) => {
      if (this.insertFeedback(text)) accept();
    });
    eventBus.on("collapse-sandbox-dialogue", () => {
      if (!this.root.hidden && this.effectiveMode() === "floating") {
        this.collapseToFloat();
      }
    });
    eventBus.on("reopen-sandbox-dialogue", (detail) => {
      if (this.root.hidden) this.expandFromFloat();
      if (detail?.inquiryId) {
        this.inquiries.focusInquiry(detail.inquiryId, true);
        this.syncInquiryFocus();
      }
      if (detail?.tab) this.setTab(detail.tab);
    });
    this.root = el("aside", "sandbox-dock");
    this.root.hidden = true;
    this.root.setAttribute("aria-label", "沙箱对话");

    const header = el("header", "sandbox-dock-header");
    const heading = el("div", "sandbox-dock-heading");
    this.title = el("strong", "sandbox-dock-title", "沙箱对话");
    this.status = el("span", "sandbox-dock-status", t("sandbox.backend.detecting"));
    const backendRow = el("label", "sandbox-dock-model");
    backendRow.append(el("span", "sandbox-dock-model-label", t("sandbox.backend.label")));
    this.backendSelect = el("select", "sandbox-dock-backend-select");
    this.backendSelect.setAttribute("aria-label", t("sandbox.backend.select"));
    this.backendSelect.title = t("sandbox.backend.nextRound");
    this.backendSelect.disabled = true;
    this.backendSelect.onchange = () => void this.onBackendChange();
    backendRow.append(this.backendSelect);
    this.backendWarning = el("p", "sandbox-dock-backend-warning",
      t("sandbox.backend.warning"));
    this.backendWarning.hidden = true;
    this.modelRow = el("label", "sandbox-dock-model");
    this.modelRow.hidden = true;
    this.modelRow.append(el("span", "sandbox-dock-model-label", t("sandbox.runtime.modelLabel")));
    this.modelSelect = el("select", "sandbox-dock-model-select");
    this.modelSelect.setAttribute("aria-label", t("sandbox.model.select"));
    this.modelSelect.disabled = true;
    this.modelSelect.onchange = () => void this.onModelChange();
    this.modelRow.append(this.modelSelect);
    // Reasoning effort sits next to the model picker and is rebuilt from the
    // selected model's catalog entry whenever the model changes.
    this.effortRow = el("label", "sandbox-dock-model sandbox-dock-effort");
    this.effortRow.hidden = true;
    this.effortRow.append(el("span", "sandbox-dock-model-label", t("sandbox.runtime.effortLabel")));
    this.effortSelect = el("select", "sandbox-dock-effort-select");
    this.effortSelect.setAttribute("aria-label", t("sandbox.runtime.effortAria"));
    this.effortSelect.disabled = true;
    this.effortSelect.onchange = () => void this.onEffortChange();
    this.effortRow.append(this.effortSelect);
    this.modelHint = el("span", "sandbox-dock-model-hint");
    this.modelHint.hidden = true;
    this.runtime = new RuntimePopover({
      backendRow,
      backendSelect: this.backendSelect,
      modelRow: this.modelRow,
      modelSelect: this.modelSelect,
      effortRow: this.effortRow,
      effortSelect: this.effortSelect,
      modelHint: this.modelHint,
    });
    // Dialogue threads: same sandbox copy, fresh agent context per thread.
    this.threadRow = el("div", "sandbox-dock-threads");
    this.newThreadButton = el("button", "sandbox-btn sandbox-btn-quiet sandbox-dock-new-thread");
    this.newThreadButton.type = "button";
    this.newThreadButton.title = t("sandbox.threads.newTitle");
    this.newThreadButton.append(createPiIcon("plus"), el("span", "", t("sandbox.threads.new")));
    this.newThreadButton.onclick = () => void this.newThread();
    this.reviewButton = el("button", "sandbox-btn sandbox-btn-quiet sandbox-dock-review");
    this.reviewButton.type = "button";
    this.reviewButton.title = t("sandbox.threads.reviewTitle");
    this.reviewButton.append(createPiIcon("review"), el("span", "", t("sandbox.threads.review")));
    this.reviewButton.onclick = () => void this.reviewChanges();
    this.dialogueTabButton = el("button", "sandbox-dock-tab is-active", t("sandbox.tabs.dialogue"));
    this.dialogueTabButton.type = "button";
    this.dialogueTabButton.dataset.tab = "dialogue";
    this.dialogueTabButton.setAttribute("aria-pressed", "true");
    this.dialogueTabButton.onclick = () => this.setTab("dialogue");

    this.inquiryButton = el("button", "sandbox-dock-tab sandbox-dock-inquiries");
    this.inquiryButton.type = "button";
    this.inquiryButton.dataset.tab = "inquiries";
    this.inquiryButton.setAttribute("aria-label", t("sandbox.tabs.inquiries"));
    this.inquiryButton.setAttribute("aria-pressed", "false");
    this.inquiryButton.title = t("inquiry.panel.openTitle");
    this.inquiryTabBadge = el("span", "sandbox-tab-badge", "");
    this.inquiryTabBadge.setAttribute("aria-hidden", "true");
    this.inquiryTabBadge.hidden = true;
    this.inquiryButton.append(el("span", "", t("sandbox.tabs.inquiries")), this.inquiryTabBadge);
    this.inquiryButton.onclick = () => this.setTab(this.activeTab === "inquiries" ? "dialogue" : "inquiries");

    this.curationTabButton = el("button", "sandbox-dock-tab sandbox-dock-curation-tab");
    this.curationTabButton.type = "button";
    this.curationTabButton.dataset.tab = "curation";
    this.curationTabButton.setAttribute("aria-label", t("sandbox.tabs.curation"));
    this.curationTabButton.setAttribute("aria-pressed", "false");
    this.curationTabDot = el("span", "sandbox-tab-dot");
    this.curationTabDot.setAttribute("aria-hidden", "true");
    this.curationTabDot.hidden = true;
    this.curationTabBadge = el("span", "sandbox-tab-badge", "");
    this.curationTabBadge.setAttribute("aria-hidden", "true");
    this.curationTabBadge.hidden = true;
    this.curationTabButton.append(this.curationTabDot, el("span", "", t("sandbox.tabs.curation")), this.curationTabBadge);
    this.curationTabButton.onclick = () => this.setTab(this.activeTab === "curation" ? "dialogue" : "curation");

    this.inquiries = new InquiryDock(
      this.inquiryButton,
      this.toast,
      () => this.inquiryButton.focus(),
      (receiptId) => this.listenReceipt(receiptId),
      (scope) => this.startCuration(scope),
      {
        getSessionId: () => this.sessionId,
        onAskPrompt: (prompt, inquiryId) => void this.sendAutomatedPrompt(prompt, inquiryId),
        onShelfChanged: () => void this.curation.refresh(),
        onJumpToRound: (threadId, roundId) => this.jumpToRound(threadId, roundId),
        onOpenChange: (open) => {
          if (open && this.activeTab !== "inquiries") this.setTab("inquiries");
          else if (!open && this.activeTab === "inquiries") this.setTab("dialogue");
        },
        onCountChange: (count) => {
          this.inquiryTabBadge.textContent = count > 0 ? String(count) : "";
          this.inquiryTabBadge.hidden = count <= 0;
        },
      },
    );
    this.curation = new CurationDeck(this.toast, {
      onAskPi: (request, shelvedCount) => {
        const prompt = request.index_shelf_path
          ? t("curation.handoff.promptWithIndex", { index: request.index_shelf_path, count: shelvedCount })
          : t("curation.handoff.prompt", { count: shelvedCount });
        void this.sendAutomatedPrompt(prompt, request.inquiry_id ?? null);
      },
      onAskPrompt: (prompt, inquiryId) => void this.sendAutomatedPrompt(prompt, inquiryId),
      onCreateInquiry: async (question, parentInquiryId) => {
        await this.inquiries.createSubInquiry(question, parentInquiryId);
      },
      onShelfChanged: () => this.inquiries.refresh(),
      onOpenTab: () => this.setTab("curation"),
      onSummaryChange: (summary) => this.updateCurationTabBadge(summary),
    });
    this.curation.element.hidden = true;
    this.curation.element.addEventListener("keydown", (event) => {
      if (event.key === "Escape" && this.activeTab === "curation") {
        event.preventDefault();
        event.stopPropagation();
        this.setTab("dialogue");
        this.curationTabButton.focus();
      }
    });
    // A background round also refreshes the capsule. Keep a reader's selection
    // unless the availability of message receipt actions actually changed.
    let canSave = this.inquiries.canSaveMessage();
    this.inquiries.capsule.addEventListener(INQUIRY_FOCUS_EVENT, () => {
      if (!this.sessionId) return;
      const next = this.inquiries.canSaveMessage();
      if (next !== canSave) {
        canSave = next;
        this.renderLog(false);
      }
      this.syncInquiryFocus();
    });
    this.threadRow.append(this.newThreadButton, this.reviewButton);
    heading.append(
      this.title,
      this.status,
      this.backendWarning,
    );
    this.collapseButton = el("button", "sandbox-dock-icon");
    this.collapseButton.type = "button";
    this.collapseButton.title = "收起为浮动入口";
    this.collapseButton.setAttribute("aria-label", "收起为浮动入口");
    this.collapseButton.append(createPiIcon("minimize"));
    this.collapseButton.onclick = () => this.collapseToFloat();
    const close = el("button", "sandbox-dock-icon");
    close.type = "button";
    close.title = "关闭对话（不会取消正在进行的一轮）";
    close.setAttribute("aria-label", "关闭对话");
    close.append(createPiIcon("close"));
    close.onclick = () => this.close();
    this.modeButton = el("button", "sandbox-dock-icon sandbox-dock-mode");
    this.modeButton.type = "button";
    this.modeButton.onclick = () => this.setMode(this.mode === "sidebar" ? "floating" : "sidebar");
    const windowControls = el("div", "sandbox-dock-window-controls");
    windowControls.append(this.modeButton, this.collapseButton, close);
    header.append(heading, windowControls);
    this.bindDrag(header, () => ({ width: this.size.width, height: this.size.height }), false, () =>
      this.effectiveMode() === "floating",
    );

    const tabs = el("div", "sandbox-dock-tabs");
    tabs.setAttribute("role", "group");
    tabs.setAttribute("aria-label", t("sandbox.tabs.aria"));
    tabs.append(this.dialogueTabButton, this.inquiryButton, this.curationTabButton);

    this.body = el("div", "sandbox-dock-body");
    const body = this.body;
    this.log = el("ol", "sandbox-dock-log");
    this.log.setAttribute("aria-live", "polite");
    this.log.addEventListener("click", (event) => this.onLogClick(event));

    const composer = el("form", "sandbox-dock-composer");
    this.input = new ChipComposer({
      placeholder: "向沙箱里的 Agent 提问（Enter 发送，Shift+Enter 换行）",
      ariaLabel: "向沙箱里的 Agent 提问",
      resolver: () => this.composerResolver(),
      onJump: (nodeId) => this.cite?.jump(nodeId),
      onSubmit: () => void this.send(),
      onChange: () => this.saveCurrentDraft(),
      mentions: () => this.mentionTargets(),
    });
    const actions = el("div", "sandbox-actions");
    this.cancelButton = el("button", "sandbox-btn sandbox-btn-quiet", "取消本轮");
    this.cancelButton.type = "button";
    this.cancelButton.onclick = () => void this.cancel();
    this.sendButton = el("button", "sandbox-btn sandbox-btn-primary", "发送");
    this.sendButton.type = "submit";
    this.starters = new QuestionStarters(this.log, (excerpt, prompt) => {
      const draft = starterDraft(this.input.value, excerpt, prompt);
      if (draft.length > COMPOSER_MAX_LENGTH) {
        this.toast(t("sandbox.starters.tooLong", { limit: COMPOSER_MAX_LENGTH }), "error");
        this.input.focus();
        return;
      }
      this.input.value = draft;
      this.saveCurrentDraft();
      this.input.focusEnd();
    });
    actions.append(this.starters.element, this.runtime.root);
    actions.append(el("span", "sandbox-actions-spacer"), this.cancelButton, this.sendButton);
    this.questionDeck = el("div", "sandbox-question-deck");
    this.questionDeck.hidden = true;
    this.questionDeck.addEventListener("click", (event) => this.onLogClick(event));
    this.readonlyNote = el("div", "sandbox-dock-readonly", "");
    this.readonlyNote.hidden = true;
    this.readonlyNoteText = el("span", "sandbox-dock-readonly-text", t("sandbox.thread.inactiveNote"));
    const readonlyActions = el("div", "sandbox-dock-readonly-actions");
    this.activateThreadButton = el(
      "button",
      "sandbox-btn sandbox-btn-primary sandbox-dock-activate-thread",
      t("sandbox.thread.activate"),
    );
    this.activateThreadButton.type = "button";
    this.activateThreadButton.title = t("sandbox.thread.activateTitle");
    this.activateThreadButton.onclick = () => void this.activateViewedThread();
    const backToActive = el("button", "sandbox-btn sandbox-btn-quiet", t("sandbox.thread.backToActive"));
    backToActive.type = "button";
    backToActive.onclick = () => {
      this.viewThreadId = this.activeThreadId;
      this.renderAll();
      this.input.focus();
    };
    readonlyActions.append(this.activateThreadButton, backToActive);
    this.readonlyNote.append(this.readonlyNoteText, readonlyActions);
    composer.append(this.curation.bannerElement, this.questionDeck, this.readonlyNote, this.input.element, actions);
    composer.addEventListener("submit", (event) => {
      event.preventDefault();
      void this.send();
    });

    body.append(this.log, composer);

    this.resizeHandle = el("div", "sandbox-dock-resize");
    this.resizeHandle.setAttribute("role", "separator");
    this.resizeHandle.setAttribute("aria-orientation", "both");
    this.resizeHandle.setAttribute("aria-label", "调整对话窗口大小");
    this.resizeHandle.title = "拖动调整大小";
    this.bindResize(this.resizeHandle);

    this.sideResizeHandle = el("div", "sandbox-dock-side-resize");
    this.sideResizeHandle.setAttribute("role", "separator");
    this.sideResizeHandle.setAttribute("aria-orientation", "vertical");
    this.sideResizeHandle.setAttribute("aria-label", "调整侧栏宽度");
    this.sideResizeHandle.tabIndex = 0;
    this.sideResizeHandle.title = "拖动调整侧栏宽度（←/→ 微调）";
    this.bindSideResize(this.sideResizeHandle);

    this.root.append(
      header,
      tabs,
      this.threadRow,
      this.inquiries.capsule,
      this.body,
      this.inquiries.panel,
      this.curation.element,
      this.resizeHandle,
      this.sideResizeHandle,
    );

    this.floatHandle = el("button", "sandbox-dock-float", "");
    this.floatHandle.append(createPiMascotSvg());
    this.floatHandle.type = "button";
    this.floatHandle.hidden = false;
    this.floatHandle.title = "展开沙箱对话（可拖动）";
    this.floatHandle.setAttribute("aria-label", "展开沙箱对话");
    this.floatHandle.addEventListener("click", (event) => {
      if (this.floatHandle.dataset.dragged === "1") {
        event.preventDefault();
        this.floatHandle.dataset.dragged = "0";
        return;
      }
      this.expandFromFloat();
    });
    this.bindFloatDrag(this.floatHandle);
    this.threadList = new ThreadList(this.root, this.floatHandle, {
      onView: (id, jump) => this.showThread(id, jump),
      onMutate: (id, patch) => this.mutateThread(id, patch),
      onVisibility: () => this.scheduleRead(),
    });
    this.threadRow.prepend(this.threadList.trigger);
    heading.prepend(this.threadList.signal, this.threadList.caption);
    this.log.addEventListener("scroll", () => {
      this.scheduleRead();
      if (!this.root.hidden && this.activeTab === "dialogue") {
        this.scrolls.capture(this.viewThreadId, this.log);
      }
    });
    document.addEventListener("visibilitychange", () => this.scheduleRead());

    host.append(this.root, this.floatHandle);
    this.applyGeometry();
    this.syncControls();
    requestAnimationFrame(() => this.applyGeometry());
    const canvasPanel = this.layoutHost.querySelector<HTMLElement>(".canvas-panel");
    const legend = this.layoutHost.querySelector<HTMLElement>("#graph-legend");
    if (typeof ResizeObserver !== "undefined") {
      const observer = new ResizeObserver(() => {
        if (this.floatPos === null) this.applyGeometry();
      });
      if (canvasPanel) observer.observe(canvasPanel);
      if (legend) observer.observe(legend);
    }
    window.addEventListener("resize", () => this.clampIntoViewport());
  }

  /** Fallback action when clicking Xiao-Pi in the mother workspace before selecting a session. */
  setFallbackOpen(handler: () => void): void {
    this.fallbackOpen = handler;
  }

  private dialogueTitle(sessionId: string): string {
    return sessionId === WORKSPACE_DIALOGUE_ID
      ? t("sandbox.dialogue.workspaceTitle")
      : `沙箱对话 · ${sessionId}`;
  }

  /** Bind the window's active dialogue session on startup so Xiao-Pi opens directly. */
  bindWindowSession(sessionId: string | null, workspaceScope = ""): void {
    if (workspaceScope) this.workspaceScope = workspaceScope;
    this.pinnedSessionId = sessionId;
    if (!sessionId) return;
    if (!this.sessionId) {
      this.sessionId = sessionId;
      this.bindScopedStores(sessionId);
      this.title.textContent = this.dialogueTitle(sessionId);
      this.ensureListening();
      void invoke<SessionDialogue>("sandbox_session_dialogue", { sandboxSessionId: sessionId })
        .then((dialogue) => {
          if (this.sessionId === sessionId && this.root.hidden) {
            this.adopt(dialogue, false);
            this.syncControls();
          }
        })
        .catch(() => {
          /* Non-fatal idle status prefetch. */
        });
    } else {
      this.bindScopedStores(this.sessionId);
    }
    this.syncControls();
    this.applyGeometry();
  }

  private bindScopedStores(sessionId: string): void {
    this.reads.bind(this.workspaceScope, sessionId);
    this.drafts.bind(this.workspaceScope, sessionId);
    this.scrolls.bind(this.workspaceScope, sessionId);
    if (!this.composerThreadId) {
      this.bindComposerDraft(this.activeThreadId, true);
    }
  }

  private saveCurrentDraft(): void {
    if (this.restoringDraft || !this.sessionId || !this.composerThreadId) return;
    this.drafts.set(this.composerThreadId, this.input.value);
  }

  private bindComposerDraft(nextThreadId: string, forceReload = false): void {
    if (!nextThreadId) return;
    if (!forceReload && nextThreadId === this.composerThreadId) return;
    if (!forceReload && this.composerThreadId && this.sessionId) {
      this.drafts.set(this.composerThreadId, this.input.value);
    }
    this.composerThreadId = nextThreadId;
    const saved = this.drafts.get(nextThreadId);
    this.restoringDraft = true;
    try {
      if (saved) this.input.value = saved;
      else this.input.clear();
    } finally {
      this.restoringDraft = false;
    }
  }

  /** The persisted preference (what the user picked last). */
  get dockMode(): DockMode {
    return this.mode;
  }

  /** What is actually rendered: a too-narrow window falls back to floating. */
  private effectiveMode(): DockMode {
    return effectiveDockMode(this.mode, window.innerWidth);
  }

  setMode(mode: DockMode): void {
    if (mode !== this.mode) {
      this.mode = mode;
      writePref(DIALOGUE_MODE_KEY, mode);
    }
    this.applyGeometry();
  }

  /**
   * 「反馈给 agent」：把引用追加到输入框并聚焦。**只插入、不发送**；
   * 没有打开的会话或正在看只读线程时返回 false。
   */
  insertFeedback(text: string): boolean {
    if (!this.sessionId || this.viewThreadId !== this.activeThreadId) return false;
    this.floatHandle.hidden = true;
    this.root.hidden = false;
    this.root.classList.remove("is-collapsed");
    this.syncControls();
    this.applyGeometry();
    const current = this.input.value.trimEnd();
    this.input.value = current ? `${current}\n\n${text}` : text;
    this.saveCurrentDraft();
    this.input.focus();
    return true;
  }

  get currentSessionId(): string | null {
    if (this.root.hidden && this.floatHandle.hidden) return null;
    return this.sessionId;
  }

  /**
   * Show `sessionId`. Switching away from another session first runs the
   * blocking batch review of that session's proposals; resolves `false`
   * when the user cancels the switch.
   */
  async open(sessionId: string): Promise<boolean> {
    const leaving = this.sessionId;
    if (leaving && leaving !== sessionId && !await reviewBeforeLeaving(leaving, "switch_session", this.toast)) return false;
    this.ensureListening();
    this.floatHandle.hidden = true;
    this.root.hidden = false;
    this.root.classList.remove("is-collapsed");
    if (this.sessionId !== sessionId) {
      this.saveCurrentDraft();
      this.starters.close();
      this.runtime.close();
      this.threadList.close(false);
      closePiLab();
      for (const timer of this.parseWatch.values()) clearTimeout(timer);
      this.parseWatch.clear();
      this.parsingCalls.clear();
      this.cite?.scenes?.idle?.();
      this.finishedRounds.clear();
      this.inkRound = null;
      this.renderedEntries = [];
      this.renderedRound = null;
      this.sessionId = sessionId;
      this.bindScopedStores(sessionId);
      this.transcript = [];
      this.events = [];
      this.activeRoundId = null;
      this.threads = [];
      this.activeThreadId = FIRST_THREAD_ID;
      this.viewThreadId = FIRST_THREAD_ID;
      this.composerThreadId = "";
      this.bindComposerDraft(FIRST_THREAD_ID, true);
      this.pendingQuestions = [];
      this.inkSnapshots = [];
      this.questionDrafts.clear();
      this.setTab("dialogue");
    } else {
      this.bindScopedStores(sessionId);
      if (!this.input.value && this.drafts.get(this.activeThreadId)) {
        this.bindComposerDraft(this.activeThreadId, true);
      }
    }
    this.title.textContent = this.dialogueTitle(sessionId);
    this.applyGeometry();
    void this.refreshStatus();
    try {
      const dialogue = await invoke<SessionDialogue>("sandbox_session_dialogue", { sandboxSessionId: sessionId });
      if (this.sessionId !== sessionId) return true;
      this.adopt(dialogue, true);
    } catch (error) {
      this.toast(errorMessage(error), "error");
    }
    this.renderAll();
    const viewed = this.threadList.viewed;
    if (viewed && !viewed.unread && !viewed.waiting) {
      this.scrolls.restore(this.viewThreadId, this.log);
    }
    this.input.focus();
    return true;
  }

  close(): void {
    this.saveCurrentDraft();
    this.runtime.close();
    this.threadList.close(false);
    this.root.hidden = true;
    this.floatHandle.hidden = false;
    if (!this.pinnedSessionId) {
      this.sessionId = null;
    }
    this.syncControls();
    this.applyGeometry();
  }

  /** Close if showing `sessionId` (e.g. after it was discarded). */
  forget(sessionId: string): void {
    if (this.sessionId === sessionId) {
      this.runtime.close();
      this.threadList.close(false);
      closePiLab();
      this.sessionId = this.pinnedSessionId === sessionId ? null : this.pinnedSessionId;
      this.root.hidden = true;
      this.floatHandle.hidden = false;
      this.syncControls();
      this.applyGeometry();
    }
  }

  private collapseToFloat(): void {
    this.saveCurrentDraft();
    this.runtime.close();
    this.threadList.close(false);
    this.starters.close();
    this.root.hidden = true;
    this.floatHandle.hidden = false;
    this.applyGeometry();
  }

  private expandFromFloat(): void {
    const targetSession = this.sessionId ?? this.pinnedSessionId;
    if (!targetSession) {
      this.fallbackOpen?.();
      return;
    }
    const target = this.threadList.target;
    void this.open(targetSession).then((opened) => {
      if (opened && target && this.sessionId === targetSession && !this.root.hidden) {
        this.showThread(target.id, true);
      }
    });
  }

  private defaultFloatPos(): PosPref {
    const canvas = this.layoutHost.querySelector<HTMLElement>(".canvas-panel");
    const legend = this.layoutHost.querySelector<HTMLElement>("#graph-legend");
    const rect = canvas?.getBoundingClientRect();
    if (rect && rect.width > HANDLE_SIZE + 32 && rect.height > HANDLE_SIZE + 32) {
      const legendRect = legend && legend.offsetParent !== null ? legend.getBoundingClientRect() : null;
      const bottomLimit = legendRect && legendRect.width > 0 && legendRect.height > 0
        ? Math.min(rect.bottom - 18, legendRect.top - 14)
        : rect.bottom - 24;
      return this.clampPos(
        { left: rect.right - HANDLE_SIZE - 22, top: bottomLimit - HANDLE_SIZE },
        { width: HANDLE_SIZE, height: HANDLE_SIZE },
      );
    }
    return this.clampPos(
      { left: window.innerWidth - 300 - HANDLE_SIZE - 22, top: window.innerHeight - HANDLE_SIZE - 72 },
      { width: HANDLE_SIZE, height: HANDLE_SIZE },
    );
  }

  private currentFloatPos(): PosPref {
    return this.floatPos !== null
      ? this.clampPos(this.floatPos, { width: HANDLE_SIZE, height: HANDLE_SIZE })
      : this.defaultFloatPos();
  }

  private applyGeometry(): void {
    this.size = {
      width: clamp(this.size.width, MIN_WIDTH, maxWidth()),
      height: clamp(this.size.height, MIN_HEIGHT, maxHeight()),
    };
    this.pos = this.clampPos(this.pos, this.size);
    const sidebar = this.effectiveMode() === "sidebar";
    this.root.classList.toggle("is-sidebar", sidebar);
    this.root.classList.toggle("is-floating", !sidebar);
    this.root.dataset.dockMode = sidebar ? "sidebar" : "floating";
    this.resizeHandle.hidden = sidebar;
    this.sideResizeHandle.hidden = !sidebar;
    this.modeButton.replaceChildren(createPiIcon(sidebar ? "dock-float" : "dock-sidebar"));
    this.modeButton.title = sidebar ? "改为浮动窗口" : "停靠到右侧栏（与地图同屏）";
    this.modeButton.setAttribute("aria-label", this.modeButton.title);
    this.modeButton.setAttribute("aria-pressed", sidebar ? "true" : "false");
    if (sidebar) {
      this.sidebarWidth = clampSidebarWidth(this.sidebarWidth, window.innerWidth);
      this.root.style.width = `${this.sidebarWidth}px`;
      this.root.style.height = "auto";
      this.root.style.left = "auto";
      this.root.style.right = "0px";
      this.root.style.top = `${this.sidebarTop()}px`;
      this.root.style.bottom = "0px";
    } else {
      this.root.style.width = `${this.size.width}px`;
      this.root.style.height = `${this.size.height}px`;
      this.root.style.left = `${this.pos.left}px`;
      this.root.style.top = `${this.pos.top}px`;
      this.root.style.right = "auto";
      this.root.style.bottom = "auto";
    }
    const handlePos = this.currentFloatPos();
    this.floatHandle.style.left = `${handlePos.left}px`;
    this.floatHandle.style.top = `${handlePos.top}px`;
    this.floatHandle.style.right = "auto";
    this.floatHandle.style.bottom = "auto";
    this.syncShellLayout(sidebar && !this.root.hidden);
  }

  /** Sidebar starts under the top bar so the banner and controls stay reachable. */
  private sidebarTop(): number {
    const topbar = this.layoutHost.querySelector<HTMLElement>(".topbar");
    const bottom = topbar?.getBoundingClientRect().bottom ?? 0;
    return Math.max(0, Math.round(bottom));
  }

  /**
   * Give the map pane room for the sidebar (it shrinks rather than being
   * covered) and nudge listeners such as the graph canvas to re-measure.
   */
  private syncShellLayout(showing: boolean): void {
    const key = showing ? `sidebar:${this.sidebarWidth}` : "none";
    if (key === this.layoutKey) return;
    this.layoutKey = key;
    this.layoutHost.classList.toggle(SIDEBAR_SHELL_CLASS, showing);
    if (showing) this.layoutHost.style.setProperty(SIDEBAR_WIDTH_VAR, `${this.sidebarWidth}px`);
    else this.layoutHost.style.removeProperty(SIDEBAR_WIDTH_VAR);
    this.scheduleRelayout();
  }

  private relayoutFrame: number | null = null;

  private scheduleRelayout(): void {
    if (this.relayoutFrame !== null) return;
    this.relayoutFrame = requestAnimationFrame(() => {
      this.relayoutFrame = null;
      window.dispatchEvent(new Event("resize"));
    });
  }

  private bindSideResize(handle: HTMLElement): void {
    let dragging: number | undefined;
    let startX = 0;
    let origin = 0;
    handle.addEventListener("pointerdown", (event) => {
      if (event.button !== 0) return;
      event.preventDefault();
      event.stopPropagation();
      dragging = event.pointerId;
      startX = event.clientX;
      origin = this.sidebarWidth;
      try {
        handle.setPointerCapture(event.pointerId);
      } catch {
        /* Synthetic pointers. */
      }
      handle.classList.add("is-dragging");
      this.root.classList.add("is-resizing");
    });
    handle.addEventListener("pointermove", (event) => {
      if (event.pointerId !== dragging) return;
      // The handle is on the left edge: dragging left widens the sidebar.
      this.sidebarWidth = clampSidebarWidth(origin - (event.clientX - startX), window.innerWidth);
      this.applyGeometry();
    });
    const finish = (event: PointerEvent) => {
      if (event.pointerId !== dragging) return;
      dragging = undefined;
      handle.classList.remove("is-dragging");
      this.root.classList.remove("is-resizing");
      writePref(DIALOGUE_SIDEBAR_WIDTH_KEY, String(this.sidebarWidth));
    };
    handle.addEventListener("pointerup", finish);
    handle.addEventListener("pointercancel", finish);
    handle.addEventListener("keydown", (event) => {
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      event.preventDefault();
      const delta = event.key === "ArrowLeft" ? SIDEBAR_KEY_STEP : -SIDEBAR_KEY_STEP;
      this.sidebarWidth = clampSidebarWidth(this.sidebarWidth + delta, window.innerWidth);
      this.applyGeometry();
      writePref(DIALOGUE_SIDEBAR_WIDTH_KEY, String(this.sidebarWidth));
    });
  }

  private clampIntoViewport(): void {
    this.applyGeometry();
  }

  private clampPos(pos: PosPref, box: { width: number; height: number }): PosPref {
    return {
      left: clamp(pos.left, 8, Math.max(8, window.innerWidth - box.width - 8)),
      top: clamp(pos.top, 8, Math.max(8, window.innerHeight - box.height - 8)),
    };
  }

  private bindDrag(
    target: HTMLElement,
    box: () => { width: number; height: number },
    markClickSuppress = false,
    enabled: () => boolean = () => true,
  ): void {
    let dragging: number | undefined;
    let startX = 0;
    let startY = 0;
    let origin: PosPref = { left: 0, top: 0 };
    let moved = false;
    target.addEventListener("pointerdown", (event) => {
      if (event.button !== 0 || !enabled()) return;
      // Interactive controls inside the drag handle (the model <select> lives in
      // the header) must keep their native pointer behaviour: preventDefault +
      // pointer capture here suppresses the compat mousedown that opens the
      // native picker, so clicking the model bar showed no options.
      if (event.target !== target && isInteractive(event.target)) return;
      event.preventDefault();
      dragging = event.pointerId;
      moved = false;
      startX = event.clientX;
      startY = event.clientY;
      origin = { ...this.pos };
      try {
        target.setPointerCapture(event.pointerId);
      } catch {
        /* Synthetic pointers. */
      }
      target.classList.add("is-dragging");
    });
    target.addEventListener("pointermove", (event) => {
      if (event.pointerId !== dragging) return;
      const dx = event.clientX - startX;
      const dy = event.clientY - startY;
      if (Math.abs(dx) + Math.abs(dy) > 3) moved = true;
      this.pos = this.clampPos({ left: origin.left + dx, top: origin.top + dy }, box());
      this.applyGeometry();
    });
    const finish = (event: PointerEvent) => {
      if (event.pointerId !== dragging) return;
      dragging = undefined;
      target.classList.remove("is-dragging");
      savePos(this.pos);
      if (markClickSuppress && moved) {
        target.dataset.dragged = "1";
        setTimeout(() => {
          target.dataset.dragged = "0";
        }, 0);
      }
    };
    target.addEventListener("pointerup", finish);
    target.addEventListener("pointercancel", finish);
  }

  private bindFloatDrag(target: HTMLElement): void {
    let dragging: number | undefined;
    let startX = 0;
    let startY = 0;
    let origin: PosPref = { left: 0, top: 0 };
    let moved = false;
    target.addEventListener("pointerdown", (event) => {
      if (event.button !== 0) return;
      event.preventDefault();
      dragging = event.pointerId;
      moved = false;
      startX = event.clientX;
      startY = event.clientY;
      origin = this.currentFloatPos();
      try {
        target.setPointerCapture(event.pointerId);
      } catch {
        /* Synthetic pointers. */
      }
      target.classList.add("is-dragging");
    });
    target.addEventListener("pointermove", (event) => {
      if (event.pointerId !== dragging) return;
      const dx = event.clientX - startX;
      const dy = event.clientY - startY;
      if (Math.abs(dx) + Math.abs(dy) > 3) moved = true;
      this.floatPos = this.clampPos(
        { left: origin.left + dx, top: origin.top + dy },
        { width: HANDLE_SIZE, height: HANDLE_SIZE },
      );
      this.applyGeometry();
    });
    const finish = (event: PointerEvent) => {
      if (event.pointerId !== dragging) return;
      dragging = undefined;
      target.classList.remove("is-dragging");
      if (moved && this.floatPos) {
        savePos(this.floatPos, DIALOGUE_FLOAT_POS_KEY);
        target.dataset.dragged = "1";
        setTimeout(() => {
          target.dataset.dragged = "0";
        }, 0);
      }
    };
    target.addEventListener("pointerup", finish);
    target.addEventListener("pointercancel", finish);
  }

  private bindResize(handle: HTMLElement): void {
    let dragging: number | undefined;
    let startX = 0;
    let startY = 0;
    let origin: SizePref = { width: 0, height: 0 };
    handle.addEventListener("pointerdown", (event) => {
      if (event.button !== 0) return;
      event.preventDefault();
      event.stopPropagation();
      dragging = event.pointerId;
      startX = event.clientX;
      startY = event.clientY;
      origin = { ...this.size };
      try {
        handle.setPointerCapture(event.pointerId);
      } catch {
        /* Synthetic pointers. */
      }
      handle.classList.add("is-dragging");
    });
    handle.addEventListener("pointermove", (event) => {
      if (event.pointerId !== dragging) return;
      this.size = {
        width: clamp(origin.width + (event.clientX - startX), MIN_WIDTH, maxWidth()),
        height: clamp(origin.height + (event.clientY - startY), MIN_HEIGHT, maxHeight()),
      };
      this.applyGeometry();
    });
    const finish = (event: PointerEvent) => {
      if (event.pointerId !== dragging) return;
      dragging = undefined;
      handle.classList.remove("is-dragging");
      saveSize(this.size);
      savePos(this.pos);
    };
    handle.addEventListener("pointerup", finish);
    handle.addEventListener("pointercancel", finish);
  }

  private ensureListening(): void {
    if (this.unlisten) return;
    this.unlisten = listen<DialogueUpdate>(DIALOGUE_EVENT, (message) => this.apply(message.payload));
    this.unlisten.catch((error: unknown) => {
      this.unlisten = null;
      this.toast(`无法订阅对话事件流：${errorMessage(error)}`, "error");
    });
  }

  private async refreshStatus(): Promise<void> {
    try {
      const status = await invoke<AgentStatusLike>("sandbox_agent_status");
      this.applyAgentStatus(status);
    } catch (error) {
      this.status.textContent = errorMessage(error);
      this.status.classList.add("is-unavailable");
      this.modelRow.hidden = true;
      this.modelSelect.disabled = true;
      this.effortRow.hidden = true;
      this.effortSelect.disabled = true;
      this.runtime.syncSummary(true);
    }
  }

  private applyAgentStatus(status: AgentStatusLike): void {
    const backends = status.backends ?? [{ backend: status.backend, available: status.available, program: status.program ?? status.codexProgram, probes: status.probes }];
    this.backendSelect.replaceChildren();
    for (const backend of backends) {
      const option = document.createElement("option");
      option.value = backend.backend;
      const name = backend.backend === "opencode" ? "OpenCode" : "Codex";
      option.textContent = `${name}${backend.available ? "" : t("sandbox.backend.unavailable")}`;
      option.disabled = !backend.available;
      option.title = backend.probes.filter((probe) => probe.state !== "available")
        .map((probe) => probe.install_hint ?? t("sandbox.backend.programUnavailable", { program: backend.program })).join("; ");
      this.backendSelect.append(option);
    }
    this.backendSelect.value = status.backend;
    this.backendSelect.disabled = status.backendSelection === false;
    this.backendWarning.hidden = status.backend !== "opencode";
    this.status.textContent = agentStatusLine(status);
    this.status.classList.toggle("is-unavailable", !status.available);
    this.currentEffort = status.effort?.trim() || null;
    this.applyEffort(status);
    const canSelect = Boolean(status.modelSelection) && status.available;
    if (!canSelect) {
      this.modelRow.hidden = true;
      this.modelHint.hidden = true;
      this.modelSelect.disabled = true;
      this.runtime.syncSummary(!status.available);
      return;
    }
    const models = [...(status.models ?? [])];
    const current = status.model?.trim() || "";
    if (current && !models.some((model) => model.id === current)) {
      models.unshift({ id: current });
    }
    this.modelSelect.replaceChildren();
    const hint = modelCatalogHint(models, current, status.backend);
    this.modelHint.textContent = hint ?? "";
    this.modelHint.hidden = hint === null;
    if (models.length === 0) {
      const empty = document.createElement("option");
      empty.value = "";
      empty.textContent = "（未设置）";
      this.modelSelect.append(empty);
      this.modelSelect.disabled = true;
      this.modelRow.hidden = false;
      this.runtime.syncSummary(!status.available);
      return;
    }
    for (const model of models) {
      const option = document.createElement("option");
      option.value = model.id;
      option.textContent = modelOptionLabel(model);
      this.modelSelect.append(option);
    }
    this.modelSelect.value = current && models.some((m) => m.id === current) ? current : models[0].id;
    this.modelSelect.title = `${models.length} 个可选模型`;
    this.modelSelect.disabled =
      Boolean(this.activeRoundId) || this.sending || models.length < 2;
    this.modelRow.hidden = false;
    this.runtime.syncSummary(!status.available);
  }

  private currentEffort: string | null = null;

  /** Rebuild the effort <select> from the current model's advertised levels. */
  private applyEffort(status: AgentStatusLike): void {
    const options = effortOptions(status.efforts, status.effort);
    const canSelect = Boolean(status.effortSelection) && status.available && options.length > 0;
    this.effortSelect.replaceChildren();
    if (!canSelect) {
      this.effortRow.hidden = true;
      this.effortSelect.disabled = true;
      return;
    }
    const model = status.models?.find((m) => m.id === status.model?.trim());
    const fallback = model?.defaultReasoningEffort ?? null;
    const current = status.effort?.trim() || "";
    if (!current) {
      const placeholder = document.createElement("option");
      placeholder.value = "";
      placeholder.textContent = t("sandbox.model.defaultEffort");
      this.effortSelect.append(placeholder);
    }
    for (const effort of options) {
      const option = document.createElement("option");
      option.value = effort.id;
      option.textContent = effortOptionLabel(effort, fallback);
      if (effort.description) option.title = effort.description;
      this.effortSelect.append(option);
    }
    this.effortSelect.value = current;
    const selected = options.find((effort) => effort.id === current);
    this.effortSelect.title = selected?.description ?? `${options.length} 个推理强度`;
    this.effortSelect.disabled =
      Boolean(this.activeRoundId) || this.sending || options.length < 2;
    this.effortRow.hidden = false;
  }

  private async onEffortChange(): Promise<void> {
    const effort = this.effortSelect.value.trim();
    if (!effort || this.effortSelect.disabled) return;
    this.effortSelect.disabled = true;
    try {
      const status = await invoke<AgentStatusLike>("sandbox_set_effort", { effort });
      this.applyAgentStatus(status);
      this.toast(`已切换推理强度：${effort}`, "success");
    } catch (error) {
      this.toast(`切换推理强度失败：${errorMessage(error)}`, "error");
      await this.refreshStatus();
    }
  }

  private async onBackendChange(): Promise<void> {
    const backend = this.backendSelect.value;
    this.backendSelect.disabled = true;
    this.modelSelect.disabled = true;
    this.effortSelect.disabled = true;
    try {
      const status = await invoke<AgentStatusLike>("sandbox_set_backend", { backend });
      this.applyAgentStatus(status);
      this.toast(t("sandbox.backend.changed"), "success");
    } catch (error) {
      this.toast(t("sandbox.backend.changeFailed", { error: errorMessage(error) }), "error");
      await this.refreshStatus();
    }
  }

  private async onModelChange(): Promise<void> {
    const id = this.modelSelect.value.trim();
    if (!id || this.modelSelect.disabled) return;
    this.modelSelect.disabled = true;
    this.effortSelect.disabled = true;
    const previousEffort = this.currentEffort;
    try {
      const status = await invoke<AgentStatusLike>("sandbox_set_model", { modelId: id });
      this.applyAgentStatus(status);
      const effort = status.effort?.trim() || null;
      const note =
        effort && previousEffort && effort !== previousEffort
          ? `（推理强度 ${previousEffort} → ${effort}）`
          : "";
      this.toast(`已切换模型：${id}${note}`, "success");
    } catch (error) {
      this.toast(`切换模型失败：${errorMessage(error)}`, "error");
      await this.refreshStatus();
    }
  }

  /** Wire cite chips and echo to the map (main.ts, after the graph exists). */
  setCiteContext(context: CiteContext): void {
    this.cite = context;
    this.refreshCites();
  }

  /** The landscape changed: re-resolve chips against the new map. */
  refreshCites(): void {
    this.citeIndexCache = null;
    this.composerCache = null;
    this.input.refresh();
    if (!this.root.hidden && this.sessionId) {
      const selection = window.getSelection();
      if (selection && !selection.isCollapsed && this.log.contains(selection.anchorNode)) return;
      this.renderLog(false);
    }
  }

  private citeIndex(): CiteIndex | null {
    if (!this.cite) return null;
    const nodes = this.cite.nodes();
    const extra = this.cite.extraTargets?.() ?? NO_EXTRA_TARGETS;
    if (this.citeIndexCache?.nodes !== nodes || this.citeIndexCache?.extra !== extra) {
      this.citeIndexCache = { nodes, extra, index: buildCiteIndex(nodes, extra) };
    }
    return this.citeIndexCache.index;
  }

  /** `@` menu source: the current landscape's nodes (same index as cite chips). */
  private mentionTargets(): CiteTarget[] {
    const index = this.citeIndex();
    if (this.mentionCache?.index !== index) this.mentionCache = { index, targets: mentionTargets(index) };
    return this.mentionCache.targets;
  }

  /** Composer chips: the map plus every round's tool ids and labels (the
   * user cites what the agent showed them anywhere in this session). */
  private composerResolver(): CiteResolver | undefined {
    const index = this.citeIndex();
    if (!index) return undefined;
    const cached = this.composerCache;
    if (cached && cached.index === index && cached.events === this.events.length && cached.session === this.sessionId) {
      return cached.resolve;
    }
    const resolve = citeResolver(index, buildRoundCiteIndex(this.events));
    this.composerCache = { index, events: this.events.length, session: this.sessionId, resolve };
    return resolve;
  }

  /** Resolver per round: the map plus that round's tool ids and labels. */
  private resolvers(): (roundId: string | undefined) => CiteResolver | undefined {
    const index = this.citeIndex();
    const cache = new Map<string, CiteResolver>();
    return (roundId) => {
      if (!index) return undefined;
      const key = roundId ?? "";
      let resolver = cache.get(key);
      if (!resolver) {
        const round = roundId ? buildRoundCiteIndex(this.events.filter((event) => event.round_id === roundId)) : undefined;
        resolver = citeResolver(index, round);
        cache.set(key, resolver);
      }
      return resolver;
    };
  }

  private onLogClick(event: MouseEvent): void {
    const target = event.target instanceof Element ? event.target : null;
    const chip = target?.closest<HTMLElement>("[data-cite-node]");
    if (!chip || !this.cite) return;
    event.preventDefault();
    event.stopPropagation();
    const nodeId = chip.dataset.citeNode;
    if (nodeId) this.cite.jump(nodeId);
  }

  /** Live tool events play as map scenes: call → seeds, result → layers. */
  private sceneEvent(event: AgentEventLike): void {
    const scenes = this.cite?.scenes;
    if (!scenes || (event.type !== "tool_call" && event.type !== "tool_result")) return;
    const callId = event.payload?.call_id;
    if (typeof callId !== "string") return;
    const step = this.events.filter((item) => item.round_id === event.round_id && item.payload?.call_id === callId);
    const call = step.find((item) => item.type === "tool_call");
    const draft = compileToolScene(call, event.type === "tool_result" ? event : undefined, this.events.slice(0, this.events.indexOf(event)));
    const resolve = this.resolvers()(event.round_id);
    if (!draft || !resolve) return;
    scenes.live(resolveScene(draft, sceneResolve(resolve)), event.type === "tool_call" ? "call" : "result");
    if (event.type === "tool_call" && readPdfPages(call)) this.watchParsing(callId);
    if (event.type === "tool_result") this.stopParsing(callId);
  }

  /**
   * A scanned-page `material.read` blocks while Marker parses (sync ensure).
   * Until its result arrives, probe the PDF node: once the map says 「解析中」
   * the call plays as a parsing block (HUD chip + process-card label).
   */
  private watchParsing(callId: string): void {
    if (!this.cite?.probeSummary || this.parseWatch.has(callId)) return;
    this.parseWatch.set(callId, setTimeout(() => void this.probeParsing(callId), PARSING_PROBE.firstMs));
  }

  private stopParsing(callId: string): void {
    clearTimeout(this.parseWatch.get(callId));
    this.parseWatch.delete(callId);
    if (this.parsingCalls.delete(callId)) {
      this.renderThreadPicker();
      if (this.viewThreadId === this.activeThreadId) this.renderIncoming();
      // The lease is gone: let the map drop its 「解析中」 summary.
      const node = this.parsingNode(callId);
      if (node) void this.cite?.probeSummary?.(node).catch(() => null);
    }
  }

  private inFlightRead(callId: string): AgentEventLike | undefined {
    const step = this.events.filter((item) => item.payload?.call_id === callId);
    if (step.some((item) => item.type === "tool_result")) return undefined;
    return step.find((item) => item.type === "tool_call");
  }

  /** Map node of the PDF an in-flight read targets (its first seed). */
  private parsingNode(callId: string): string | undefined {
    const call = this.events.find((item) => item.type === "tool_call" && item.payload?.call_id === callId);
    const draft = compileToolScene(call);
    const resolve = this.resolvers()(call?.round_id);
    const seed = draft?.seeds[0];
    if (!seed || !resolve) return undefined;
    return sceneResolve(resolve)(seed)?.nodeId;
  }

  private async probeParsing(callId: string): Promise<void> {
    if (!this.parseWatch.has(callId)) return;
    const call = this.inFlightRead(callId);
    const node = this.parsingNode(callId);
    const probe = this.cite?.probeSummary;
    if (!call || !node || !probe) {
      this.stopParsing(callId);
      return;
    }
    let summary: string | null = null;
    try {
      summary = await probe(node);
    } catch {
      /* transient: try again next tick */
    }
    // The result may have landed (or the session changed) while probing.
    if (!this.parseWatch.has(callId) || !this.inFlightRead(callId)) return;
    const parsing = isParsingSummary(summary ?? undefined);
    if (parsing !== this.parsingCalls.has(callId)) {
      if (parsing) this.parsingCalls.add(callId);
      else this.parsingCalls.delete(callId);
      this.renderThreadPicker();
      if (this.viewThreadId === this.activeThreadId) this.renderIncoming();
    }
    const draft = compileToolScene(call);
    const resolve = this.resolvers()(call.round_id);
    if (parsing && draft && resolve && this.cite?.scenes) {
      this.cite.scenes.live(resolveScene(parsingScene(draft, readPdfPages(call)), sceneResolve(resolve)), "call");
    }
    this.parseWatch.set(callId, setTimeout(() => void this.probeParsing(callId), PARSING_PROBE.everyMs));
  }

  private replay(drafts: SceneDraft[], resolve: CiteResolver | undefined): void {
    if (!this.cite?.scenes || !resolve || drafts.length === 0) return;
    const map = sceneResolve(resolve);
    this.cite.scenes.replay(drafts.map((draft) => resolveScene(draft, map)));
  }

  private apply(update: DialogueUpdate): void {
    if (update.sandbox_session_id !== this.sessionId) return;
    switch (update.kind) {
      case "agent_event":
        this.events.push(update.event);
        if (this.viewThreadId === this.activeThreadId) this.renderIncoming();
        this.sceneEvent(update.event);
        break;
      case "transcript":
        if (!this.transcript.some((entry) => sameEntry(entry, update.entry))) {
          this.transcript.push(update.entry);
          if (threadOf(update.entry) === this.viewThreadId) this.renderIncoming();
          this.renderThreadPicker();
        }
        break;
      case "pending_questions":
        this.pendingQuestions = update.pending_questions ?? [];
        this.inkSnapshots = update.ink_snapshots ?? [];
        this.renderQuestionDeck();
        this.syncControls();
        break;
      case "round_started":
        this.showExternalRound(update.round_id, update.thread_id, update.source);
        break;
      case "round_finished":
        this.finishedRounds.add(update.round_id);
        if (this.activeRoundId && this.activeRoundId !== update.round_id) return;
        this.activeRoundId = null;
        this.inkRound = null;
        this.cite?.scenes?.idle?.();
        this.syncControls();
        // Ids this round's tools returned can now chip in the composer.
        this.input.refresh();
        // Leave the history thread untouched when a different round ends.
        if (this.viewThreadId === this.activeThreadId) this.renderIncoming();
        this.renderQuestionDeck();
        // A listening round copies its reply into the receipt.
        this.inquiries.refresh();
        void this.curation.refresh();
        break;
      case "curation":
        this.curation.onUpdate(update);
        break;
    }
  }

  /**
   * Handwriting can start a new round while another tab, proof, or reader owns
   * focus. Tablet (`source !== "desktop"`) updates stay quietly in the
   * background without hijacking tabs, collapse state, or scroll position;
   * an explicit desktop ink submission reveals the dock to follow the turn.
   */
  private showExternalRound(roundId: string, threadId: string, source: string): void {
    if (!this.sessionId || this.finishedRounds.has(roundId)) return;
    if (this.activeRoundId && this.activeRoundId !== roundId) return;
    this.activeRoundId = roundId;
    this.inkRound = roundId;
    if (this.activeThreadId !== threadId) {
      this.bindComposerDraft(threadId);
      this.activeThreadId = threadId;
    }
    if (!this.threads.some((thread) => thread.thread_id === threadId)) {
      this.threads.push({ thread_id: threadId, created_at: new Date().toISOString() });
    }
    if (source === "desktop") {
      this.floatHandle.hidden = true;
      this.root.hidden = false;
      this.root.classList.remove("is-collapsed");
      this.viewThreadId = threadId;
      this.setTab("dialogue");
      this.applyGeometry();
      this.renderAll();
      return;
    }
    this.syncControls();
    if (this.viewThreadId === threadId) this.renderIncoming();
  }

  private async send(): Promise<void> {
    // Chips expand to their full ids: the agent gets the exact id strings.
    const text = this.input.value.trim();
    if (!text) return;
    await this.sendText(text, true);
  }

  private async sendAutomatedPrompt(prompt: string, inquiryId: string | null): Promise<void> {
    const trimmed = prompt.trim();
    if (!trimmed || !this.sessionId) return;
    if (inquiryId) {
      this.inquiries.focusInquiry(inquiryId, true);
      this.syncInquiryFocus();
    }
    this.setTab("dialogue");
    if (this.viewThreadId !== this.activeThreadId) {
      this.viewThreadId = this.activeThreadId;
      this.renderAll();
    }
    if (this.sending || this.activeRoundId || this.switchingThread) {
      const current = this.input.value.trimEnd();
      this.input.value = current ? `${current}\n\n${trimmed}` : trimmed;
      this.saveCurrentDraft();
      this.input.focus();
      this.toast(t("curation.handoff.busyInserted"), "success");
      return;
    }
    await this.sendText(trimmed, false);
  }

  private async sendText(text: string, clearComposer: boolean): Promise<void> {
    const sessionId = this.sessionId;
    if (!text || !sessionId || this.sending || this.activeRoundId || this.switchingThread) return;
    if (this.viewThreadId !== this.activeThreadId) return;
    if (text.length > COMPOSER_MAX_LENGTH) {
      this.toast(`消息过长（${text.length} / ${COMPOSER_MAX_LENGTH} 字符）`, "error");
      return;
    }
    this.sending = true;
    this.syncControls();
    try {
      const outcome = await invoke<SendOutcome>("sandbox_send_message", {
        sandboxSessionId: sessionId,
        text,
        inquiryId: this.inquiries.focusedInquiryId(),
      });
      if (this.sessionId === sessionId) {
        const sentThread = outcome.activeThreadId ?? this.activeThreadId;
        this.activeRoundId = this.finishedRounds.has(outcome.roundId) ? null : outcome.roundId;
        if (outcome.activeThreadId) {
          this.bindComposerDraft(outcome.activeThreadId);
          this.activeThreadId = outcome.activeThreadId;
        }
        if (outcome.pendingQuestions) this.pendingQuestions = outcome.pendingQuestions;
        if (outcome.inkSnapshots) this.inkSnapshots = outcome.inkSnapshots;
        if (!this.transcript.some((entry) => sameEntry(entry, outcome.userEntry))) {
          this.transcript.push(outcome.userEntry);
        }
        if (clearComposer) {
          this.input.clear();
          this.drafts.clear(sentThread);
        }
      }
    } catch (error) {
      this.toast(errorMessage(error), "error");
      // A failed start still appends user + system lines on disk; reload them.
      if (this.sessionId === sessionId) {
        try {
          const dialogue = await invoke<SessionDialogue>("sandbox_session_dialogue", { sandboxSessionId: sessionId });
          if (this.sessionId === sessionId) this.adopt(dialogue, false);
        } catch {
          /* keep what we have */
        }
      }
    } finally {
      this.sending = false;
      this.renderAll();
    }
  }

  /**
   * Tells Desktop which question is in focus, so `user.ask` answers and
   * handwritten turns (also from the tablet) carry it like messages do.
   */
  private syncInquiryFocus(): void {
    const sessionId = this.sessionId;
    if (!sessionId) return;
    const inquiryId = this.inquiries.focusedInquiryId();
    const key = `${sessionId}\u0000${inquiryId ?? ""}`;
    if (key === this.sentInquiryFocus) return;
    if (this.sentInquiryFocus === null && inquiryId === null) {
      this.sentInquiryFocus = key;
      return;
    }
    this.sentInquiryFocus = key;
    void invoke("sandbox_set_inquiry_focus", { sandboxSessionId: sessionId, inquiryId }).catch(() => {
      this.sentInquiryFocus = null;
    });
  }

  private readonly onCurationTabEscape = (event: KeyboardEvent): void => {
    if (this.activeTab !== "curation" || this.root.hidden || event.key !== "Escape" || event.defaultPrevented) return;
    for (const modal of document.querySelectorAll<HTMLElement>(".pi-lab-overlay, [role='dialog'][aria-modal='true']")) {
      if (!modal.closest("[hidden]") && getComputedStyle(modal).display !== "none") return;
    }
    const active = document.activeElement as HTMLElement | null;
    if (
      active &&
      active !== document.body &&
      !this.curation.element.contains(active) &&
      active !== this.curationTabButton &&
      (active.tagName === "INPUT" || active.tagName === "TEXTAREA" || active.isContentEditable)
    ) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    this.setTab("dialogue");
    this.curationTabButton.focus();
  };

  /** Active sandbox / workspace dialogue session id, if open. */
  getSessionId(): string | null {
    return this.sessionId;
  }

  /** Jump from a receipt's listener feedback directly back to its dialogue round. */
  jumpToRound(threadId: string | null | undefined, roundId: string): void {
    const targetRound = roundId.trim();
    if (!targetRound) return;
    let resolvedThread = threadId?.trim() || null;
    if (!resolvedThread || !this.threads.some((item) => item.thread_id === resolvedThread)) {
      const fromTranscript = this.transcript.find((entry) => entry.round_id === targetRound)?.thread_id;
      resolvedThread = fromTranscript ?? resolvedThread;
    }
    if (resolvedThread && this.threads.some((item) => item.thread_id === resolvedThread) && this.viewThreadId !== resolvedThread) {
      this.viewThreadId = resolvedThread;
      this.threadList.close(false);
      this.renderAll();
    }
    this.setTab("dialogue");
    requestAnimationFrame(() => {
      const selector = `[data-round-id="${typeof CSS !== "undefined" && CSS.escape ? CSS.escape(targetRound) : targetRound.replace(/"/g, '\\"')}"]`;
      const target = this.log.querySelector<HTMLElement>(selector);
      if (!target) {
        this.toast(t("inquiry.receipt.jumpNotFound"), "error");
        return;
      }
      target.scrollIntoView({ behavior: "smooth", block: "center" });
      target.classList.remove("is-jump-highlight");
      void target.offsetWidth;
      target.classList.add("is-jump-highlight");
      window.setTimeout(() => target.classList.remove("is-jump-highlight"), 2200);
    });
  }

  private setTab(tab: "dialogue" | "inquiries" | "curation"): void {
    this.activeTab = tab;
    if (tab === "inquiries") {
      if (!this.inquiries.isOpen) void this.inquiries.expand();
    } else if (this.inquiries.isOpen) {
      this.inquiries.collapse(false);
    }
    if (tab !== "dialogue") {
      this.starters.close();
      this.runtime.close();
    }
    this.body.hidden = tab !== "dialogue";
    if (tab === "dialogue" && this.logPending) this.renderLog();
    this.scheduleRead();
    this.inquiries.panel.hidden = tab !== "inquiries";
    this.curation.element.hidden = tab !== "curation";
    document.removeEventListener("keydown", this.onCurationTabEscape);
    if (tab === "curation") document.addEventListener("keydown", this.onCurationTabEscape);

    const buttons: Array<["dialogue" | "inquiries" | "curation", HTMLButtonElement]> = [
      ["dialogue", this.dialogueTabButton],
      ["inquiries", this.inquiryButton],
      ["curation", this.curationTabButton],
    ];
    for (const [id, btn] of buttons) {
      const active = id === tab;
      btn.classList.toggle("is-active", active);
      btn.setAttribute("aria-pressed", String(active));
    }
    if (tab === "curation") {
      void this.curation.refresh();
    }
  }

  private updateCurationTabBadge(summary: CurationTabSummary): void {
    const count = summary.visible > 0 ? summary.visible : summary.total;
    this.curationTabBadge.textContent = count > 0 ? String(count) : "";
    this.curationTabBadge.hidden = count <= 0;
    const showDot = summary.running > 0 || summary.pending > 0;
    this.curationTabDot.hidden = !showDot;
    this.curationTabDot.classList.toggle("is-attention", summary.pending > 0);
  }

  /** 「取材」 from a question: the user's request is their approval. */
  private async startCuration(scope: CurationScope): Promise<boolean> {
    const sessionId = this.sessionId;
    if (!sessionId) return false;
    try {
      await createCuration(sessionId, scope);
      void this.curation.refresh();
      this.toast(t("curation.form.started"), "success");
      return true;
    } catch (error) {
      this.toast(errorMessage(error), "error");
      return false;
    }
  }

  /** "讲给小π听" from the inquiry panel: one listening round in the active thread. */
  private async listenReceipt(receiptId: string): Promise<boolean> {
    const sessionId = this.sessionId;
    if (!sessionId || this.sending || this.switchingThread) return false;
    if (this.activeRoundId) {
      this.toast(t("inquiry.receipt.listenBusy"), "error");
      return false;
    }
    if (this.viewThreadId !== this.activeThreadId) this.viewThreadId = this.activeThreadId;
    this.sending = true;
    this.syncControls();
    try {
      const outcome = await invoke<SendOutcome>("sandbox_listen_receipt", { sandboxSessionId: sessionId, receiptId });
      if (this.sessionId !== sessionId) return false;
      this.activeRoundId = this.finishedRounds.has(outcome.roundId) ? null : outcome.roundId;
      if (outcome.activeThreadId) {
        this.bindComposerDraft(outcome.activeThreadId);
        this.activeThreadId = outcome.activeThreadId;
      }
      this.viewThreadId = this.activeThreadId;
      if (!this.transcript.some((entry) => sameEntry(entry, outcome.userEntry))) {
        this.transcript.push(outcome.userEntry);
      }
      return true;
    } catch (error) {
      this.toast(errorMessage(error), "error");
      return false;
    } finally {
      this.sending = false;
      this.renderAll();
    }
  }

  private getQuestionDraft(questionId: string): QuestionDraft {
    let draft = this.questionDrafts.get(questionId);
    if (!draft) {
      draft = { selectedOption: null, note: "", inkSnapshotRef: "" };
      this.questionDrafts.set(questionId, draft);
    }
    return draft;
  }

  private async answerQuestion(question: PendingQuestionView, noteInput?: HTMLInputElement): Promise<void> {
    const sessionId = this.sessionId;
    if (!sessionId || this.sending || this.activeRoundId || this.switchingThread) return;
    const draft = this.getQuestionDraft(question.questionId);
    let noteText = draft.note.trim();
    let usedComposerFallback = false;
    if (!noteText && this.viewThreadId === this.activeThreadId) {
      const composerText = this.input.value.trim();
      if (composerText) {
        noteText = composerText;
        usedComposerFallback = true;
      }
    }
    if (!draft.selectedOption && !noteText && !draft.inkSnapshotRef) {
      this.toast(t("sandbox.ask.emptyError"), "error");
      noteInput?.focus();
      return;
    }
    if (noteText.length > COMPOSER_MAX_LENGTH) {
      this.toast(`消息过长（${noteText.length} / ${COMPOSER_MAX_LENGTH} 字符）`, "error");
      return;
    }
    this.sending = true;
    this.syncControls();
    try {
      const outcome = await invoke<SendOutcome>("sandbox_answer_question", {
        sandboxSessionId: sessionId,
        questionId: question.questionId,
        text: noteText || null,
        selectedOption: draft.selectedOption,
        inkSnapshotRef: draft.inkSnapshotRef || null,
      });
      if (this.sessionId === sessionId) {
        const sentThread = outcome.activeThreadId ?? this.activeThreadId;
        this.activeRoundId = this.finishedRounds.has(outcome.roundId) ? null : outcome.roundId;
        if (outcome.activeThreadId) {
          this.bindComposerDraft(outcome.activeThreadId);
          this.activeThreadId = outcome.activeThreadId;
          this.viewThreadId = outcome.activeThreadId;
        }
        this.pendingQuestions = outcome.pendingQuestions ?? [];
        this.inkSnapshots = outcome.inkSnapshots ?? [];
        this.questionDrafts.delete(question.questionId);
        if (!this.transcript.some((entry) => sameEntry(entry, outcome.userEntry))) {
          this.transcript.push(outcome.userEntry);
        }
        if (usedComposerFallback) {
          this.input.clear();
          this.drafts.clear(sentThread);
        }
      }
    } catch (error) {
      this.toast(errorMessage(error), "error");
    } finally {
      this.sending = false;
      this.renderAll();
    }
  }

  private async dismissQuestion(questionId: string): Promise<void> {
    const sessionId = this.sessionId;
    if (!sessionId || this.sending || this.activeRoundId || this.switchingThread) return;
    this.sending = true;
    this.syncControls();
    try {
      const dialogue = await invoke<SessionDialogue>("sandbox_dismiss_question", {
        sandboxSessionId: sessionId,
        questionId,
      });
      if (this.sessionId === sessionId) {
        this.questionDrafts.delete(questionId);
        this.adopt(dialogue, false);
      }
    } catch (error) {
      this.toast(errorMessage(error), "error");
    } finally {
      this.sending = false;
      this.renderAll();
    }
  }

  /** Take a backend snapshot; `follow` jumps the view to the active thread. */
  private adopt(dialogue: SessionDialogue, follow: boolean): void {
    this.reads.baseline(dialogue.transcript);
    const viewingActive = this.viewThreadId === this.activeThreadId;
    const nextActive = dialogue.activeThreadId ?? FIRST_THREAD_ID;
    this.bindComposerDraft(nextActive);
    this.transcript = dialogue.transcript;
    this.events = dialogue.events;
    this.activeRoundId =
      dialogue.activeRoundId && this.finishedRounds.has(dialogue.activeRoundId)
        ? null
        : dialogue.activeRoundId;
    if (this.inkRound !== this.activeRoundId) this.inkRound = null;
    this.threads = dialogue.threads ?? [];
    this.activeThreadId = nextActive;
    this.pendingQuestions = dialogue.pendingQuestions ?? [];
    this.inkSnapshots = dialogue.inkSnapshots ?? [];
    const knownLive = this.threads.some(
      (thread) => thread.thread_id === this.viewThreadId && !thread.trashed_at,
    );
    if (follow || viewingActive || !knownLive) this.viewThreadId = this.activeThreadId;
  }

  /** 「新对话」: fresh agent context on the same isolated copy. */
  private async newThread(): Promise<void> {
    const sessionId = this.sessionId;
    if (!sessionId || this.sending || this.activeRoundId || this.switchingThread) return;
    // A thread is metadata of the session's investigation: switching threads
    // keeps proposals staged and is not a review trigger.
    this.saveCurrentDraft();
    this.switchingThread = true;
    this.syncControls();
    try {
      const dialogue = await invoke<SessionDialogue>("sandbox_new_dialogue_thread", { sandboxSessionId: sessionId });
      if (this.sessionId === sessionId) {
        this.adopt(dialogue, true);
      }
    } catch (error) {
      this.toast(errorMessage(error), "error");
    } finally {
      this.switchingThread = false;
      this.renderAll();
      this.input.focus();
    }
  }

  /** 「继续此对话」: reactivate an existing thread on the same isolated copy. */
  private async activateViewedThread(): Promise<void> {
    const sessionId = this.sessionId;
    const targetThreadId = this.viewThreadId;
    if (!sessionId || targetThreadId === this.activeThreadId || this.sending || this.activeRoundId || this.switchingThread) {
      return;
    }
    this.saveCurrentDraft();
    this.switchingThread = true;
    this.syncControls();
    try {
      const dialogue = await invoke<SessionDialogue>("sandbox_activate_dialogue_thread", {
        sandboxSessionId: sessionId,
        threadId: targetThreadId,
      });
      if (this.sessionId === sessionId) {
        this.adopt(dialogue, true);
      }
    } catch (error) {
      this.toast(errorMessage(error), "error");
    } finally {
      this.switchingThread = false;
      this.renderAll();
      if (this.viewThreadId === this.activeThreadId) {
        this.input.focus();
      }
    }
  }

  /** Rename, pin, archive, soft-delete to recycle bin, or restore a thread. */
  private async mutateThread(threadId: string, patch: ThreadMutationPatch): Promise<boolean> {
    const sessionId = this.sessionId;
    if (!sessionId) return false;
    this.saveCurrentDraft();
    try {
      const dialogue = await invoke<SessionDialogue>("sandbox_update_dialogue_thread", {
        sandboxSessionId: sessionId,
        threadId,
        patch,
      });
      if (this.sessionId === sessionId) {
        this.adopt(dialogue, false);
        this.renderAll();
        if (patch.trashed === false) {
          this.toast(t("sandbox.threads.restoredToast"), "success");
        }
      }
      return true;
    } catch (error) {
      this.toast(errorMessage(error), "error");
      return false;
    }
  }

  private async reviewChanges(): Promise<void> {
    if (!this.sessionId) return;
    try {
      await openProposalReview(this.sessionId, this.toast);
    } catch (error) {
      this.toast(`无法打开提案审核：${errorMessage(error)}`, "error");
    }
  }

  private async cancel(): Promise<void> {
    if (!this.sessionId || !this.activeRoundId) return;
    try {
      await invoke<boolean>("sandbox_cancel_round", { sandboxSessionId: this.sessionId });
    } catch (error) {
      this.toast(errorMessage(error), "error");
    }
  }

  private renderAll(): void {
    this.renderLog();
    this.renderQuestionDeck();
    this.syncControls();
  }

  private renderQuestionDeck(): void {
    const visible = this.pendingQuestions.filter(
      (q) => q.state === "pending" && (q.threadId || FIRST_THREAD_ID) === this.viewThreadId,
    );
    if (visible.length === 0) {
      this.questionDeck.hidden = true;
      this.questionDeck.replaceChildren();
      return;
    }
    const busy = this.activeRoundId !== null || this.sending || this.switchingThread || !this.sessionId;
    const readonly = this.viewThreadId !== this.activeThreadId;
    const resolverFor = this.resolvers();
    this.questionDeck.hidden = false;
    this.questionDeck.replaceChildren(
      ...visible.map((q) => {
        const draft = this.getQuestionDraft(q.questionId);
        const resolve = resolverFor(q.roundId);
        const card = el("section", "sandbox-question-card");
        card.dataset.questionId = q.questionId;

        const head = el("div", "sandbox-question-head");
        head.append(el("span", "sandbox-question-badge", t("sandbox.ask.badge")));
        const dismissBtn = el(
          "button",
          "sandbox-btn sandbox-btn-quiet sandbox-question-dismiss",
          t("sandbox.ask.dismiss"),
        );
        dismissBtn.type = "button";
        dismissBtn.title = t("sandbox.ask.dismissTitle");
        dismissBtn.disabled = busy;
        dismissBtn.onclick = () => void this.dismissQuestion(q.questionId);
        head.append(dismissBtn);
        card.append(head);

        const body = el("div", "sandbox-question-body sandbox-line-text markdown-body");
        body.innerHTML = renderBubbleHtml(q.question, resolve);
        card.append(body);

        if (q.options && q.options.length > 0) {
          const group = el("div", "sandbox-question-options");
          group.setAttribute("role", "radiogroup");
          group.setAttribute("aria-label", t("sandbox.ask.optionsLabel"));
          for (const opt of q.options) {
            const row = el(
              "div",
              `sandbox-question-option${draft.selectedOption === opt ? " is-selected" : ""}${busy ? " is-disabled" : ""}`,
            );
            row.setAttribute("role", "radio");
            row.setAttribute("aria-checked", draft.selectedOption === opt ? "true" : "false");
            row.tabIndex = busy ? -1 : 0;
            row.dataset.optionValue = opt;
            const dot = el("span", "sandbox-question-radio");
            const textSpan = el("span", "sandbox-question-option-text markdown-body");
            textSpan.innerHTML = renderBubbleHtml(opt, resolve);
            row.append(dot, textSpan);
            const toggleOption = () => {
              if (busy) return;
              draft.selectedOption = draft.selectedOption === opt ? null : opt;
              this.renderQuestionDeck();
            };
            row.addEventListener("click", (event) => {
              const target = event.target instanceof Element ? event.target : null;
              if (target?.closest("[data-cite-node]")) return;
              toggleOption();
            });
            row.addEventListener("keydown", (event) => {
              if (event.key === " " || event.key === "Enter") {
                event.preventDefault();
                toggleOption();
              }
            });
            group.append(row);
          }
          card.append(group);
        }

        if (q.inkRequested) {
          const inkRow = el("div", "sandbox-question-ink");
          inkRow.append(el("span", "sandbox-question-field-label", t("sandbox.ask.inkLabel")));
          if (this.inkSnapshots.length > 0) {
            const select = el("select", "sandbox-question-ink-select");
            select.disabled = busy;
            const noneOpt = el("option", "", t("sandbox.ask.inkNone"));
            noneOpt.value = "";
            select.append(noneOpt);
            for (const snap of this.inkSnapshots) {
              const shortId = snap.snapshotId.slice(-8);
              const label = snap.label
                ? `${snap.documentTitle} · ${snap.label} (${shortId})`
                : `${snap.documentTitle} (${shortId})`;
              const option = el("option", "", label);
              option.value = snap.snapshotId;
              select.append(option);
            }
            select.value = draft.inkSnapshotRef;
            select.onchange = () => {
              draft.inkSnapshotRef = select.value;
            };
            inkRow.append(select);
          } else {
            inkRow.append(el("span", "sandbox-question-ink-empty", t("sandbox.ask.inkEmptyHint")));
          }
          card.append(inkRow);
        }

        const replyRow = el("div", "sandbox-question-reply-row");
        const noteInput = el("input", "sandbox-question-note");
        noteInput.type = "text";
        noteInput.value = draft.note;
        noteInput.disabled = busy;
        noteInput.placeholder =
          q.options && q.options.length > 0
            ? t("sandbox.ask.notePlaceholder")
            : t("sandbox.ask.answerPlaceholder");
        noteInput.addEventListener("input", () => {
          draft.note = noteInput.value;
        });
        noteInput.addEventListener("keydown", (event) => {
          if (event.key === "Enter" && !event.isComposing) {
            event.preventDefault();
            event.stopPropagation();
            void this.answerQuestion(q, noteInput);
          }
        });
        const submitBtn = el(
          "button",
          "sandbox-btn sandbox-btn-primary sandbox-question-submit",
          readonly ? t("sandbox.ask.submitAndActivate") : t("sandbox.ask.submit"),
        );
        submitBtn.type = "button";
        submitBtn.disabled = busy;
        submitBtn.onclick = () => void this.answerQuestion(q, noteInput);
        replyRow.append(noteInput, submitBtn);
        card.append(replyRow);

        return card;
      }),
    );
  }

  private renderLog(stick = true, incremental = false): void {
    this.logPending = false;
    this.scheduleRead();
    const nearBottom = this.log.scrollHeight - this.log.scrollTop - this.log.clientHeight < 48;
    const view = threadView(this.transcript, this.events, this.viewThreadId, this.activeThreadId, this.activeRoundId);
    const rows = dialogueRows(view.transcript, view.events, view.activeRoundId, undefined, this.parsingCalls);
    // Keep settled history attached, including its selection, expanded cards,
    // and form state. Rebuild only the previous/current live tail. Snapshot
    // replacement and explicit navigation still request a complete render.
    let keep = 0;
    if (incremental && !this.log.querySelector(".sandbox-empty")) {
      while (keep < view.transcript.length && view.transcript[keep] === this.renderedEntries[keep]) {
        const line = view.transcript[keep];
        if (
          line.role !== "user" &&
          line.round_id &&
          (line.round_id === this.renderedRound || line.round_id === view.activeRoundId)
        ) {
          break;
        }
        keep++;
      }
    }
    this.renderedEntries = view.transcript;
    this.renderedRound = view.activeRoundId;
    if (rows.length === 0) {
      const continued = this.threads.length > 1 && this.viewThreadId !== FIRST_THREAD_ID;
      const isWorkspace = this.sessionId === WORKSPACE_DIALOGUE_ID;
      this.log.replaceChildren(
        el(
          "li",
          "sandbox-empty",
          isWorkspace
            ? (continued
              ? t("sandbox.dialogue.workspaceEmptyNew")
              : t("sandbox.dialogue.workspaceEmpty"))
            : (continued
              ? "新对话：Agent 不会看到之前对话的内容，但沙箱副本里的状态都还在。"
              : "还没有对话。Agent 只能读写这个沙箱的隔离副本；检查点不会被修改。"),
        ),
      );
      return;
    }
    const resolverFor = this.resolvers();
    while (this.log.childElementCount > keep) this.log.lastElementChild?.remove();
    this.log.append(
      ...rows.slice(keep).map((row) => {
        if (row.kind === "live") {
          return this.renderTurn("agent", null, row.process, resolverFor(row.process.roundId), "正在生成回复…");
        }
        const entry = row.entry;
        const resolve = resolverFor(row.process?.roundId ?? entry.round_id);
        if (!row.process) {
          const item = el("li", `sandbox-line role-${entry.role}`);
          if (entry.round_id) item.dataset.roundId = entry.round_id;
          item.append(el("span", "sandbox-line-role", ROLE_LABEL[entry.role] ?? entry.role), messageBody(entry.role, entry.text, resolve, this.inquiries));
          if (entry.role === "user" && canKeepAsReceipt(entry.text) && this.inquiries.canSaveMessage()) {
            const keepBtn = el("button", "sandbox-line-action", t("inquiry.receipt.fromMessage"));
            keepBtn.type = "button";
            keepBtn.title = t("inquiry.receipt.fromMessageTitle");
            keepBtn.onclick = () => void this.inquiries.saveMessageReceipt(entry);
            item.append(keepBtn);
          }
          return item;
        }
        return this.renderTurn(entry.role, entry.text, row.process, resolve);
      }),
    );
    if (stick && nearBottom) this.log.scrollTop = this.log.scrollHeight;
  }

  private renderTurn(
    role: TranscriptRole,
    text: string | null,
    process: TurnView,
    resolve: CiteResolver | undefined,
    pending?: string,
  ): HTMLLIElement {
    const item = el("li", `sandbox-line role-${role}${pending ? " is-live" : ""}`);
    if (process.roundId) item.dataset.roundId = process.roundId;
    item.append(el("span", "sandbox-line-role", ROLE_LABEL[role] ?? role));
    const status = el("div", `sandbox-turn-status tone-${process.headerTone}`, process.header);
    if (process.running) status.classList.add("is-running");
    item.append(status);
    item.append(this.renderProcess(process, resolve));
    const sageDeck = this.renderSageDeck(process);
    if (sageDeck) item.append(sageDeck);
    const sceneDeck = this.renderSceneDeck(process);
    if (sceneDeck) item.append(sceneDeck);
    const sketchDeck = this.renderSketchDeck(process);
    if (sketchDeck) item.append(sketchDeck);
    if (text !== null) item.append(messageBody(role, text, resolve, this.inquiries));
    else if (pending) item.append(el("div", "sandbox-line-pending", pending));
    return item;
  }

  /** Interactive declarative Math Scene cards (`scene.propose` / `scene.get`, Slice 2a). */
  private renderSceneDeck(process: TurnView): HTMLElement | null {
    const cards: HTMLElement[] = [];
    const seen = new Set<string>();
    for (const step of process.steps) {
      if (step.toolName && !isSceneProposeTool(step.toolName) && !isSceneGetTool(step.toolName)) {
        continue;
      }
      const scene = parseStoredMathScene(step.rawOutput);
      if (!scene || seen.has(scene.scene_id)) continue;
      seen.add(scene.scene_id);
      cards.push(
        renderMathScenePlayer(scene, {
          mode: "inline",
          sideAsk: this.sideAsk,
          onOpenLab: (target, stepIndex) =>
            openPiLab(target, stepIndex, { sideAsk: this.sideAsk }),
        }),
      );
    }
    if (cards.length === 0) return null;
    const deck = el("div", "sandbox-scene-deck");
    deck.append(...cards);
    return deck;
  }

  /** Controlled sandboxed interactive sketch explainers (`sketch.propose` / `sketch.get`, Proposal 1 §9). */
  private renderSketchDeck(process: TurnView): HTMLElement | null {
    const cards: HTMLElement[] = [];
    const seen = new Set<string>();
    const onRequestFix = (sketch: StoredMathSketch, errorMessage: string) => {
      const prompt = t("sandbox.sketch.fixPrompt", {
        title: sketch.spec.title,
        id: sketch.sketch_id,
        error: errorMessage,
      });
      this.setTab("dialogue");
      const current = this.input.value.trimEnd();
      this.input.value = current ? `${current}\n\n${prompt}` : prompt;
      this.input.focus();
    };
    for (const step of process.steps) {
      if (step.toolName && !isSketchProposeTool(step.toolName) && !isSketchGetTool(step.toolName)) {
        continue;
      }
      const sketch = parseStoredMathSketch(step.rawOutput);
      if (!sketch || seen.has(sketch.sketch_id)) continue;
      seen.add(sketch.sketch_id);
      cards.push(
        renderSketchCard(sketch, {
          mode: "inline",
          onOpenLab: (target) => openPiLabSketch(target, { onRequestFix }),
          onRequestFix,
        }),
      );
    }
    if (cards.length === 0) return null;
    const deck = el("div", "sandbox-sketch-deck");
    deck.append(...cards);
    return deck;
  }

  /** Default-collapsed KaTeX probe receipt badges directly in the turn bubble (Proposal 1 SP-D3). */
  private renderSageDeck(process: TurnView): HTMLElement | null {
    const cards: HTMLElement[] = [];
    for (const step of process.steps) {
      if (step.toolName && !isSageProbeTool(step.toolName)) continue;
      const receipt = parseSageProbeReceipt(step.rawOutput);
      if (!receipt) continue;
      cards.push(
        renderSageReceiptCard(receipt, {
          code: extractSageProbeCode(step.rawInput),
          collapsible: true,
          defaultOpen: false,
        }),
      );
    }
    if (cards.length === 0) return null;
    const deck = el("div", "sandbox-sage-deck");
    deck.append(...cards);
    return deck;
  }

  private renderProcess(process: TurnView, resolve: CiteResolver | undefined): HTMLElement {
    const key = process.roundId ?? "live";
    const open = this.processOpen.has(key) ? this.processOpen.get(key)! : process.expandedByDefault;
    const section = el("section", "sandbox-process");
    const toggle = el("button", "sandbox-process-summary", `${open ? "▾" : "▸"} ${process.summary}`);
    toggle.type = "button";
    toggle.setAttribute("aria-expanded", open ? "true" : "false");
    toggle.onclick = () => {
      this.processOpen.set(key, !open);
      this.renderLog(false);
    };
    const drafts = this.cite?.scenes && process.roundId
      ? compileRoundScenes(this.events.filter((event) => event.round_id === process.roundId), this.events)
      : [];
    if (drafts.length > 0) {
      const head = el("div", "sandbox-process-head");
      const all = el("button", "sandbox-process-replay", "▶ 回放全部");
      all.type = "button";
      all.title = `在地图上连续回放本轮 ${drafts.length} 步`;
      all.disabled = process.running || this.activeRoundId !== null;
      all.onclick = () => this.replay(drafts, resolve);
      head.append(toggle, all);
      section.append(head);
    } else {
      section.append(toggle);
    }
    if (!open) return section;
    if (process.steps.length === 0) {
      section.append(el("p", "sandbox-process-live", process.running ? "正在处理…" : "这一轮没有工具步骤"));
    } else {
      const list = el("ol", "sandbox-steps");
      const byCall = new Map(drafts.map((draft) => [draft.callId, draft] as const));
      const locked = process.running || this.activeRoundId !== null;
      for (const step of process.steps) {
        const item = this.renderStep(key, step, resolve);
        const draft = byCall.get(step.id);
        if (draft) {
          const replay = el("button", "sandbox-step-replay", "▶");
          replay.type = "button";
          replay.title = "在地图上回放这一步";
          replay.setAttribute("aria-label", `回放 ${step.title}`);
          replay.disabled = locked;
          replay.onclick = () => this.replay([draft], resolve);
          item.classList.add("has-replay");
          item.firstElementChild?.after(replay);
        }
        list.append(item);
      }
      section.append(list);
    }
    if (process.usage) section.append(this.renderUsage(process.usage));
    return section;
  }

  private renderUsage(usage: TurnUsage): HTMLElement {
    const cached = usage.cachedInputTokens ? `（缓存 ${usage.cachedInputTokens}）` : "";
    const line = el(
      "p",
      "sandbox-process-usage",
      `用量：输入 ${usage.inputTokens}${cached} · 输出 ${usage.outputTokens}`,
    );
    line.title = usage.raw;
    return line;
  }

  private renderStep(roundKey: string, step: ToolStep, resolve: CiteResolver | undefined): HTMLLIElement {
    const openKey = `${roundKey}:${step.id}`;
    const open = this.stepOpen.has(openKey);
    const item = el("li", `sandbox-step is-${step.status}`);
    const head = el("button", "sandbox-step-head");
    head.type = "button";
    head.setAttribute("aria-expanded", open ? "true" : "false");
    head.append(
      el("span", "sandbox-step-kind", KIND_ICON[step.kind]),
      el("span", "sandbox-step-title", step.title),
      el("span", `sandbox-step-badge tone-${step.status}`, STATUS_LABEL[step.status]),
    );
    head.onclick = () => {
      if (open) this.stepOpen.delete(openKey);
      else this.stepOpen.add(openKey);
      this.renderLog(false);
    };
    item.append(head);
    if (open) item.append(this.renderStepDetail(step, resolve));
    return item;
  }

  private renderStepDetail(step: ToolStep, resolve: CiteResolver | undefined): HTMLElement {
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
          sideAsk: this.sideAsk,
          onOpenLab: (target, stepIndex) =>
            openPiLab(target, stepIndex, { sideAsk: this.sideAsk }),
        }),
      );
      return detail;
    }
    const block = (label: string, value: string | undefined) => {
      if (!value) return;
      const pre = el("pre", "sandbox-step-pre");
      // citeTextHtml escapes every non-chip piece.
      pre.innerHTML = citeTextHtml(value, resolve);
      detail.append(el("div", "sandbox-step-label", label), pre);
    };
    block("参数", step.rawInput);
    block("结果", step.rawOutput);
    block("错误", step.error);
    if (!detail.childElementCount) detail.append(el("div", "sandbox-step-label", "没有更多细节"));
    return detail;
  }

  private renderThreadPicker(): void {
    const rows = this.sessionId
      ? summarizeThreads(
          {
            threads: this.threads,
            transcript: this.transcript,
            questions: this.pendingQuestions,
            active: this.activeThreadId,
            running: !!this.activeRoundId || this.sending,
            ink: !!this.inkRound && this.inkRound === this.activeRoundId,
            parsing: this.parsingCalls.size > 0,
          },
          this.reads.seen,
        )
      : [];
    this.threadList.update(rows, this.viewThreadId);
    this.scheduleRead();
  }

  private scheduleRead(): void {
    if (this.readFrame || !this.threadList?.viewed?.unread) return;
    this.readFrame = requestAnimationFrame(() => {
      this.readFrame = 0;
      const row = this.threadList.viewed;
      if (
        !row?.unread ||
        this.root.hidden ||
        document.hidden ||
        this.threadList.overlayOpen ||
        this.activeTab !== "dialogue" ||
        this.logPending ||
        row.id !== this.viewThreadId
      ) {
        return;
      }
      const answers = this.log.querySelectorAll<HTMLElement>(".role-agent, .role-system");
      const answer = Array.from(answers)
        .reverse()
        .find((item) => item.dataset.roundId === row.resultRound && !item.querySelector(".sandbox-line-pending"));
      if (!answer) return;
      const viewport = this.log.getBoundingClientRect();
      const rect = answer.getBoundingClientRect();
      if (!rect.height || rect.bottom <= viewport.top || rect.bottom > viewport.bottom + 2) return;
      this.reads.mark(row);
      this.renderThreadPicker();
    });
  }

  private showThread(id: string, jump: boolean): void {
    if (!this.sessionId) return;
    const changed = this.viewThreadId !== id;
    if (changed && !this.root.hidden && this.activeTab === "dialogue") {
      this.scrolls.capture(this.viewThreadId, this.log);
    }
    this.viewThreadId = id;
    this.setTab("dialogue");
    if (changed) this.renderAll();
    if (!jump && !changed) return;
    const question = this.questionDeck.querySelector<HTMLElement>(".sandbox-question-card");
    if (question && jump) {
      question.tabIndex = -1;
      question.focus({ preventScroll: true });
      this.questionDeck.scrollTop = 0;
    } else if (jump || !this.scrolls.restore(id, this.log)) {
      this.log.scrollTop = this.log.scrollHeight;
    }
    this.scheduleRead();
  }

  private renderIncoming(): void {
    if (this.root.hidden || this.activeTab !== "dialogue") {
      this.logPending = true;
      return;
    }
    const selection = window.getSelection();
    const reading = selection && !selection.isCollapsed && this.log.contains(selection.anchorNode);
    this.renderLog(!reading, true);
  }

  private syncControls(): void {
    const running = this.activeRoundId !== null;
    const readonly = this.viewThreadId !== this.activeThreadId;
    this.root.classList.toggle("is-running", running || this.sending);
    this.root.classList.toggle("is-readonly-thread", readonly);
    for (const replay of this.log.querySelectorAll<HTMLButtonElement>(".sandbox-step-replay, .sandbox-process-replay")) {
      replay.disabled = running;
    }
    this.cancelButton.textContent =
      running && readonly
        ? t("sandbox.threads.stop", { label: threadLabel(this.activeThreadId) })
        : t("sandbox.threads.cancel");
    this.sendButton.disabled = running || this.sending || this.switchingThread || readonly || !this.sessionId;
    this.starters.setAvailable(!this.sendButton.disabled && this.questionDeck.hidden && !this.root.hidden);
    this.sendButton.textContent = running ? "进行中…" : "发送";
    this.cancelButton.hidden = !running;
    this.readonlyNote.hidden = !readonly;
    this.readonlyNoteText.textContent = running
      ? t("sandbox.thread.inactiveBusyNote")
      : t("sandbox.thread.inactiveNote");
    this.activateThreadButton.disabled = running || this.sending || this.switchingThread || !this.sessionId;
    this.input.element.hidden = readonly;
    this.runtime.root.hidden = readonly;
    if (readonly) this.runtime.close();
    this.renderThreadPicker();
    this.newThreadButton.disabled = running || this.sending || this.switchingThread || !this.sessionId;
    this.reviewButton.disabled = running || this.sending || this.switchingThread || !this.sessionId;
    this.reviewButton.title = this.reviewButton.disabled
      ? (this.sessionId ? "本轮对话进行中，结束后才能审核提案" : "没有打开沙箱会话")
      : t("sandbox.threads.reviewTitle");
    this.inquiryButton.disabled = !this.sessionId;
    this.curationTabButton.disabled = !this.sessionId;
    if (!this.sessionId && this.activeTab !== "dialogue") {
      this.setTab("dialogue");
    }
    this.inquiries.setInvestigation(this.sessionId ? dialogueInvestigationId(this.sessionId) : null);
    this.curation.setSession(this.sessionId);
    if (!this.modelRow.hidden) {
      this.modelSelect.disabled = running || this.sending || this.modelSelect.options.length < 2;
    }
    if (!this.effortRow.hidden) {
      this.effortSelect.disabled = running || this.sending || this.effortSelect.options.length < 2;
    }
    this.runtime.syncSummary(this.status.classList.contains("is-unavailable"));
    const busy = running || this.sending || this.switchingThread || !this.sessionId;
    for (const control of this.questionDeck.querySelectorAll<
      HTMLButtonElement | HTMLInputElement | HTMLSelectElement
    >("button, input, select")) {
      control.disabled = busy;
    }
  }
}

/** Thread id of a transcript line (legacy lines belong to the first thread). */
export function threadOf(entry: { thread_id?: string }): string {
  return entry.thread_id ?? FIRST_THREAD_ID;
}

export { threadLabel } from "./thread-summary";

/**
 * Lines + events of one thread. Events belong to the rounds whose lines are
 * in that thread; the live round (no reply line yet) only shows on the
 * active thread.
 */
export function threadView<E extends { round_id?: string }>(
  transcript: TranscriptEntry[],
  events: E[],
  viewThreadId: string,
  activeThreadId: string,
  activeRoundId: string | null,
): { transcript: TranscriptEntry[]; events: E[]; activeRoundId: string | null } {
  const lines = transcript.filter((entry) => threadOf(entry) === viewThreadId);
  const rounds = new Set(lines.map((entry) => entry.round_id).filter((id): id is string => Boolean(id)));
  const live = viewThreadId === activeThreadId ? activeRoundId : null;
  if (live) rounds.add(live);
  return {
    transcript: lines,
    events: events.filter((event) => event.round_id !== undefined && rounds.has(event.round_id)),
    activeRoundId: live,
  };
}

/** User/agent text as Markdown + KaTeX with cite chips; system lines and
 * process summaries stay plain text. */
function messageBody(role: TranscriptRole, text: string, resolve: CiteResolver | undefined, dock: InquiryDock): HTMLElement {
  if (role === "system") return el("div", "sandbox-line-text", text);
  const body = el("div", "sandbox-line-text markdown-body");
  const suggestion = role === "agent" ? routeOffer(text) : null;
  const card = suggestion && dock.routeSuggestion(suggestion.offer);
  body.innerHTML = renderBubbleHtml(suggestion && card ? suggestion.prose : text, resolve);
  if (card) body.append(card);
  return body;
}

/** Form controls that must not start a dock drag. */
function isInteractive(target: EventTarget | null): boolean {
  return (
    target instanceof Element &&
    target.closest("button, select, option, input, textarea, a, label, [contenteditable], [data-no-drag]") !==
      null
  );
}

/** Listening and handwritten turns (〔…〕 bubbles) are not the user's own words. */
function canKeepAsReceipt(text: string): boolean {
  return text.trim().length > 0 && !text.trimStart().startsWith("〔");
}

function sameEntry(a: TranscriptEntry, b: TranscriptEntry): boolean {
  return (
    a.ts === b.ts &&
    a.role === b.role &&
    a.text === b.text &&
    a.round_id === b.round_id &&
    threadOf(a) === threadOf(b)
  );
}
