/**
 * Keyed, message-level stable DOM controller for `<ol class="sandbox-dock-log">` (PI-2).
 *
 * Replaces full-list `replaceChildren()` / tail rebuilds in `dialogue.ts`:
 * - Every transcript line and live turn has a stable `data-message-key` (with a
 *   live round `turn:<roundId>` reusing the exact same `<li>` element when its
 *   finalized agent/system transcript entry arrives).
 * - Mounted interactive decks (`Sage`, `Math Scene`, `Math Sketch`) are tracked
 *   per turn by object ID so expanding tool steps, streaming tokens, or
 *   finishing a turn NEVER remounts canvases, Three.js players, or iframes.
 * - Fixed-height hover/focus-revealed message action footers provide zero
 *   vertical layout shift for Copy raw Markdown/LaTeX, Quote follow-up,
 *   Edit-and-resend, and Retry-as-new-round.
 */
import { t } from "../i18n/core";
import type { InquiryDock } from "../inquiry/inline";
import { routeOffer } from "../inquiry/study-route";
import { copyTextToClipboard } from "../reader/markdown-copy";
import type { CiteResolver } from "./cite";
import type { TranscriptEntry } from "./dialogue";
import { extractDialogueSelectionMarkdown } from "./formula-copy";
import { ROLE_LABEL, type AgentEventLike, type TranscriptRole } from "./format";
import { createPiIcon } from "./pi-icons";
import { openPiLab, openPiLabSketch } from "./pi-lab";
import { ProcessTimelineView } from "./process-timeline";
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
  type StoredMathScene,
} from "./scene-card";
import { compileRoundScenes } from "./scene/compile";
import type { SceneDraft } from "./scene/types";
import type { ScrollSteady } from "./scroll-steady";
import type { MathSceneSideAskController } from "./scene-context";
import {
  isSketchGetTool,
  isSketchProposeTool,
  parseStoredMathSketch,
  renderSketchCard,
  type StoredMathSketch,
} from "./sketch-card";
import {
  formatElapsed,
  type DialogueRow,
  type TurnView,
} from "./steps";
import { StreamMarkdownView } from "./stream-markdown";

export interface MessageListHost {
  log: HTMLElement;
  scrollSteady: ScrollSteady;
  inquiries: InquiryDock;
  sideAsk: MathSceneSideAskController;
  processOpen: Map<string, boolean>;
  stepOpen: Set<string>;
  hasScenes: () => boolean;
  onReplay: (drafts: SceneDraft[], resolve: CiteResolver | undefined) => void;
  onRequestSketchFix: (sketch: StoredMathSketch, errorMessage: string) => void;
  onQuoteExcerpt: (excerpt: string) => void;
  onExcerptMessage?: (excerpt: string, fullText: string, roundId?: string) => void;
  onPinSketch?: (sketch: StoredMathSketch, roundId?: string) => void;
  onPinScene?: (scene: StoredMathScene, roundId?: string) => void;
  onRetryPrompt: (prompt: string) => void;
  onEditResend: (prompt: string) => void;
  onLayoutCommit: () => void;
}

export interface MessageListRenderState {
  rows: DialogueRow[];
  allEvents: AgentEventLike[];
  liveText: ReadonlyMap<string, string>;
  resolverFor: (roundId: string | undefined) => CiteResolver | undefined;
  emptyMessage: string;
  busy: boolean;
  readonly: boolean;
  canSaveReceipt: boolean;
  citeRevision: number;
}

interface MountedRow {
  key: string;
  item: HTMLLIElement;
  role: TranscriptRole;
  roundId: string | undefined;
  roleEl: HTMLSpanElement;
  statusEl: HTMLDivElement | null;
  processView: ProcessTimelineView | null;
  sageDeck: HTMLDivElement | null;
  sceneDeck: HTMLDivElement | null;
  sketchDeck: HTMLDivElement | null;
  sageCards: Map<string, HTMLElement>;
  sceneCards: Map<string, HTMLElement>;
  sketchCards: Map<string, HTMLElement>;
  markdownView: StreamMarkdownView | null;
  systemTextEl: HTMLDivElement | null;
  pendingEl: HTMLDivElement | null;
  receiptBtn: HTMLButtonElement | null;
  footerEl: HTMLDivElement | null;
  copyBtn: HTMLButtonElement | null;
  quoteBtn: HTMLButtonElement | null;
  excerptBtn: HTMLButtonElement | null;
  retryBtn: HTMLButtonElement | null;
  editBtn: HTMLButtonElement | null;
  metaEl: HTMLSpanElement | null;
  copyTimer: ReturnType<typeof setTimeout> | null;
  rawText: string;
  retryPrompt: string | null;
  entry: TranscriptEntry | null;
  lastCiteRevision: number;
  lastRouteKey: string;
  routeCard: HTMLElement | null;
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

/** Listening and handwritten turns (`〔…〕` bubbles) are not the user's own prose. */
export function canKeepAsReceipt(text: string): boolean {
  return text.trim().length > 0 && !text.trimStart().startsWith("〔");
}

function earliestEventMs(events: readonly AgentEventLike[], roundId?: string): number | undefined {
  if (!roundId) return undefined;
  let min = Infinity;
  for (const event of events) {
    if (event.round_id !== roundId || !event.ts) continue;
    const ms = Date.parse(event.ts);
    if (Number.isFinite(ms) && ms < min) min = ms;
  }
  return Number.isFinite(min) ? min : undefined;
}

function buildRowKeys(rows: readonly DialogueRow[]): string[] {
  const seen = new Map<string, number>();
  return rows.map((row) => {
    let base: string;
    if (row.kind === "live") {
      base = `turn:${row.roundId}`;
    } else if (row.entry.role !== "user" && row.entry.round_id) {
      base = `turn:${row.entry.round_id}`;
    } else {
      base = `line:${row.entry.role}:${row.entry.ts}`;
    }
    const count = seen.get(base) ?? 0;
    seen.set(base, count + 1);
    return count === 0 ? base : `${base}#${count}`;
  });
}

function precedingUserTexts(rows: readonly DialogueRow[]): Array<string | null> {
  let lastUser: string | null = null;
  return rows.map((row) => {
    if (row.kind === "line" && row.entry.role === "user") {
      lastUser = row.entry.text;
      return null;
    }
    return lastUser;
  });
}

function formatQuoteExcerpt(text: string): string {
  const trimmed = text.trim();
  if (trimmed.length <= 600) return trimmed;
  return `${trimmed.slice(0, 599).trimEnd()}…`;
}

export class DialogueMessageList {
  private readonly mounted = new Map<string, MountedRow>();
  private emptyEl: HTMLLIElement | null = null;
  private busy = false;
  private readonlyThread = false;
  private canSaveReceipt = false;

  constructor(private readonly host: MessageListHost) {}

  render(state: MessageListRenderState): void {
    this.busy = state.busy;
    this.readonlyThread = state.readonly;
    this.canSaveReceipt = state.canSaveReceipt;

    if (state.rows.length === 0) {
      this.clearMountedRows();
      if (!this.emptyEl) {
        this.emptyEl = el("li", "sandbox-empty", state.emptyMessage);
        this.host.log.replaceChildren(this.emptyEl);
      } else {
        this.emptyEl.textContent = state.emptyMessage;
        if (this.emptyEl.parentNode !== this.host.log) {
          this.host.log.replaceChildren(this.emptyEl);
        }
      }
      return;
    }

    if (this.emptyEl) {
      this.emptyEl.remove();
      this.emptyEl = null;
    }

    const keys = buildRowKeys(state.rows);
    const prevUsers = precedingUserTexts(state.rows);
    const desiredKeys = new Set(keys);

    for (const [key, row] of this.mounted) {
      if (!desiredKeys.has(key)) {
        this.disposeRow(row);
        this.mounted.delete(key);
      }
    }

    state.rows.forEach((row, index) => {
      const key = keys[index];
      const roundId = row.kind === "live" ? row.roundId : (row.process?.roundId ?? row.entry.round_id);
      const resolve = state.resolverFor(roundId);
      let mounted = this.mounted.get(key);
      if (!mounted) {
        mounted = this.createRow(key, row.kind === "live" ? "agent" : row.entry.role);
        this.mounted.set(key, mounted);
        this.host.scrollSteady.observeItem(mounted.item);
      }

      if (row.kind === "live") {
        const streamed = state.liveText.get(row.roundId) ?? "";
        this.patchRow(mounted, {
          role: "agent",
          live: true,
          roundId: row.roundId,
          entry: null,
          text: streamed || null,
          process: row.process,
          allEvents: state.allEvents,
          resolve,
          retryPrompt: null,
          citeRevision: state.citeRevision,
        });
      } else {
        this.patchRow(mounted, {
          role: row.entry.role,
          live: false,
          roundId: row.process?.roundId ?? row.entry.round_id,
          entry: row.entry as TranscriptEntry,
          text: row.entry.text,
          process: row.process,
          allEvents: state.allEvents,
          resolve,
          retryPrompt: row.entry.role === "agent" ? prevUsers[index] : null,
          citeRevision: state.citeRevision,
        });
      }

      const currentAt = this.host.log.children[index];
      if (currentAt !== mounted.item) {
        this.host.log.insertBefore(mounted.item, currentAt ?? null);
      }
    });
  }

  /**
   * Fast-path streaming update for an already-mounted live round `<li>`.
   * Returns `false` if the live row is not yet mounted (caller triggers full `render`).
   */
  updateLiveText(
    roundId: string,
    text: string,
    reset: boolean,
    resolve: CiteResolver | undefined,
  ): boolean {
    const mounted = this.mounted.get(`turn:${roundId}`);
    if (!mounted || !mounted.item.classList.contains("is-live")) return false;
    mounted.rawText = text;
    if (text.length > 0) {
      if (mounted.pendingEl) {
        mounted.pendingEl.remove();
        mounted.pendingEl = null;
      }
      const view = this.ensureMarkdownView(mounted);
      view.updateStreaming(text, resolve, reset);
      this.placeChildren(mounted);
    } else if (reset) {
      if (mounted.markdownView) {
        mounted.markdownView.dispose();
        mounted.markdownView.element.remove();
        mounted.markdownView = null;
      }
      this.ensurePending(mounted, t("sandbox.msg.streaming"));
      this.placeChildren(mounted);
    }
    return true;
  }

  /** Updates replay/action disabled states in place without re-rendering message content. */
  syncInteractiveState(options: { busy: boolean; readonly: boolean; canSaveReceipt: boolean }): void {
    this.busy = options.busy;
    this.readonlyThread = options.readonly;
    this.canSaveReceipt = options.canSaveReceipt;
    for (const mounted of this.mounted.values()) {
      mounted.processView?.setReplayLocked(options.busy);
      this.syncReceiptButton(mounted);
      this.syncFooterButtons(mounted);
    }
  }

  reset(): void {
    this.clearMountedRows();
    if (this.emptyEl) {
      this.emptyEl.remove();
      this.emptyEl = null;
    }
  }

  dispose(): void {
    this.reset();
  }

  private clearMountedRows(): void {
    for (const row of this.mounted.values()) {
      this.disposeRow(row);
    }
    this.mounted.clear();
  }

  private disposeRow(row: MountedRow): void {
    if (row.copyTimer !== null) clearTimeout(row.copyTimer);
    row.processView?.dispose();
    row.markdownView?.dispose();
    this.host.scrollSteady.unobserveItem(row.item);
    row.item.remove();
  }

  private createRow(key: string, role: TranscriptRole): MountedRow {
    const item = el("li", `sandbox-line role-${role}`);
    item.dataset.messageKey = key;
    const roleEl = el("span", "sandbox-line-role", ROLE_LABEL[role] ?? role);
    item.append(roleEl);
    return {
      key,
      item,
      role,
      roundId: undefined,
      roleEl,
      statusEl: null,
      processView: null,
      sageDeck: null,
      sceneDeck: null,
      sketchDeck: null,
      sageCards: new Map(),
      sceneCards: new Map(),
      sketchCards: new Map(),
      markdownView: null,
      systemTextEl: null,
      pendingEl: null,
      receiptBtn: null,
      footerEl: null,
      copyBtn: null,
      quoteBtn: null,
      excerptBtn: null,
      retryBtn: null,
      editBtn: null,
      metaEl: null,
      copyTimer: null,
      rawText: "",
      retryPrompt: null,
      entry: null,
      lastCiteRevision: -1,
      lastRouteKey: "",
      routeCard: null,
    };
  }

  private patchRow(
    mounted: MountedRow,
    data: {
      role: TranscriptRole;
      live: boolean;
      roundId: string | undefined;
      entry: TranscriptEntry | null;
      text: string | null;
      process: TurnView | null;
      allEvents: AgentEventLike[];
      resolve: CiteResolver | undefined;
      retryPrompt: string | null;
      citeRevision: number;
    },
  ): void {
    mounted.role = data.role;
    mounted.roundId = data.roundId;
    mounted.entry = data.entry;
    mounted.rawText = data.text ?? "";
    mounted.retryPrompt = data.retryPrompt;

    const highlight = mounted.item.classList.contains("is-jump-highlight");
    mounted.item.className =
      `sandbox-line role-${data.role}${data.live ? " is-live" : ""}${highlight ? " is-jump-highlight" : ""}`;
    if (data.roundId) mounted.item.dataset.roundId = data.roundId;
    else delete mounted.item.dataset.roundId;

    const roleLabel = ROLE_LABEL[data.role] ?? data.role;
    if (mounted.roleEl.textContent !== roleLabel) mounted.roleEl.textContent = roleLabel;

    // 1. Turn status + vertical-rail process timeline + stable decks
    if (data.process) {
      if (!mounted.statusEl) {
        mounted.statusEl = el("div", "");
      }
      const statusClass = `sandbox-turn-status tone-${data.process.headerTone}${data.process.running ? " is-running" : ""}`;
      if (mounted.statusEl.className !== statusClass) mounted.statusEl.className = statusClass;
      if (mounted.statusEl.textContent !== data.process.header) {
        mounted.statusEl.textContent = data.process.header;
      }

      if (!mounted.processView) {
        mounted.processView = new ProcessTimelineView({
          processOpen: this.host.processOpen,
          stepOpen: this.host.stepOpen,
          sideAsk: this.host.sideAsk,
          onReplay: this.host.onReplay,
          onLayoutChange: this.host.onLayoutCommit,
        });
      }
      const roundEvents = data.process.roundId
        ? data.allEvents.filter((event) => event.round_id === data.process!.roundId)
        : [];
      const drafts =
        this.host.hasScenes() && data.process.roundId
          ? compileRoundScenes(roundEvents, data.allEvents)
          : [];
      mounted.processView.update({
        process: data.process,
        drafts,
        resolve: data.resolve,
        replayLocked: this.busy,
        startedAtMs: earliestEventMs(data.allEvents, data.process.roundId),
      });

      this.syncDecks(mounted, data.process);
    } else {
      mounted.statusEl?.remove();
      mounted.statusEl = null;
      if (mounted.processView) {
        mounted.processView.dispose();
        mounted.processView.element.remove();
        mounted.processView = null;
      }
      this.clearDecks(mounted);
    }

    // 2. Message body (system plain text / streaming Markdown / finalized Markdown)
    if (data.live) {
      mounted.systemTextEl?.remove();
      mounted.systemTextEl = null;
      if (data.text && data.text.length > 0) {
        if (mounted.pendingEl) {
          mounted.pendingEl.remove();
          mounted.pendingEl = null;
        }
        const view = this.ensureMarkdownView(mounted);
        view.updateStreaming(data.text, data.resolve, false);
      } else {
        if (mounted.markdownView) {
          mounted.markdownView.dispose();
          mounted.markdownView.element.remove();
          mounted.markdownView = null;
        }
        this.ensurePending(mounted, t("sandbox.msg.streaming"));
      }
    } else {
      mounted.pendingEl?.remove();
      mounted.pendingEl = null;
      if (data.role === "system") {
        if (mounted.markdownView) {
          mounted.markdownView.dispose();
          mounted.markdownView.element.remove();
          mounted.markdownView = null;
        }
        if (!mounted.systemTextEl) {
          mounted.systemTextEl = el("div", "sandbox-line-text", data.text ?? "");
        } else if (mounted.systemTextEl.textContent !== (data.text ?? "")) {
          mounted.systemTextEl.textContent = data.text ?? "";
        }
      } else {
        mounted.systemTextEl?.remove();
        mounted.systemTextEl = null;
        const view = this.ensureMarkdownView(mounted);
        const text = data.text ?? "";
        const suggestion = data.role === "agent" ? routeOffer(text) : null;
        const routeKey = suggestion ? JSON.stringify(suggestion.offer) : "";
        let card = mounted.routeCard;
        if (routeKey !== mounted.lastRouteKey) {
          mounted.lastRouteKey = routeKey;
          card = suggestion ? this.host.inquiries.routeSuggestion(suggestion.offer) : null;
          mounted.routeCard = card;
        }
        const prose = suggestion && card ? suggestion.prose : text;
        mounted.lastCiteRevision = data.citeRevision;
        view.setFinal(prose, data.resolve, data.citeRevision, card);
      }
    }

    // 3. Receipt button on user messages + zero-shift hover action footer
    this.syncReceiptButton(mounted);
    this.syncFooter(mounted, data.live, data.process);

    // 4. Maintain exact direct-child order (preserving `.role-agent > .sandbox-line-text` contract)
    this.placeChildren(mounted);
  }

  private ensureMarkdownView(mounted: MountedRow): StreamMarkdownView {
    if (!mounted.markdownView) {
      mounted.markdownView = new StreamMarkdownView(this.host.onLayoutCommit);
    }
    return mounted.markdownView;
  }

  private ensurePending(mounted: MountedRow, text: string): void {
    if (!mounted.pendingEl) {
      mounted.pendingEl = el("div", "sandbox-line-pending", text);
    } else if (mounted.pendingEl.textContent !== text) {
      mounted.pendingEl.textContent = text;
    }
  }

  private syncDecks(mounted: MountedRow, process: TurnView): void {
    // Sage receipts (keyed by step id so mounted cards never reset open state)
    const sageIds: string[] = [];
    for (const step of process.steps) {
      if (step.toolName && !isSageProbeTool(step.toolName)) continue;
      const receipt = parseSageProbeReceipt(step.rawOutput);
      if (!receipt) continue;
      const cardId = `${step.id}:${receipt.receipt_id ?? ""}`;
      sageIds.push(cardId);
      if (!mounted.sageCards.has(cardId)) {
        const card = renderSageReceiptCard(receipt, {
          code: extractSageProbeCode(step.rawInput),
          collapsible: true,
          defaultOpen: false,
        });
        mounted.sageCards.set(cardId, card);
      }
    }
    mounted.sageDeck = this.reconcileDeck(
      mounted.sageDeck,
      "sandbox-sage-deck",
      mounted.sageCards,
      sageIds,
    );

    // Math Scene players (keyed by scene_id — preserves canvas/3D camera & step index)
    const sceneIds: string[] = [];
    const seenScenes = new Set<string>();
    for (const step of process.steps) {
      if (step.toolName && !isSceneProposeTool(step.toolName) && !isSceneGetTool(step.toolName)) {
        continue;
      }
      const scene = parseStoredMathScene(step.rawOutput);
      if (!scene || seenScenes.has(scene.scene_id)) continue;
      seenScenes.add(scene.scene_id);
      sceneIds.push(scene.scene_id);
      if (!mounted.sceneCards.has(scene.scene_id)) {
        const card = renderMathScenePlayer(scene, {
          mode: "inline",
          sideAsk: this.host.sideAsk,
          onPinAsset: this.host.onPinScene
            ? (target) => this.host.onPinScene?.(target, mounted.roundId)
            : undefined,
          onOpenLab: (target, stepIndex) =>
            openPiLab(target, stepIndex, { sideAsk: this.host.sideAsk }),
        });
        mounted.sceneCards.set(scene.scene_id, card);
      }
    }
    mounted.sceneDeck = this.reconcileDeck(
      mounted.sceneDeck,
      "sandbox-scene-deck",
      mounted.sceneCards,
      sceneIds,
    );

    // Math Sketch iframes (keyed by sketch_id — preserves live sandboxed iframe)
    const sketchIds: string[] = [];
    const seenSketches = new Set<string>();
    for (const step of process.steps) {
      if (step.toolName && !isSketchProposeTool(step.toolName) && !isSketchGetTool(step.toolName)) {
        continue;
      }
      const sketch = parseStoredMathSketch(step.rawOutput);
      if (!sketch || seenSketches.has(sketch.sketch_id)) continue;
      seenSketches.add(sketch.sketch_id);
      sketchIds.push(sketch.sketch_id);
      if (!mounted.sketchCards.has(sketch.sketch_id)) {
        const card = renderSketchCard(sketch, {
          mode: "inline",
          onPinAsset: this.host.onPinSketch
            ? (target) => this.host.onPinSketch?.(target, mounted.roundId)
            : undefined,
          onOpenLab: (target) =>
            openPiLabSketch(target, { onRequestFix: this.host.onRequestSketchFix }),
          onRequestFix: this.host.onRequestSketchFix,
        });
        mounted.sketchCards.set(sketch.sketch_id, card);
      }
    }
    mounted.sketchDeck = this.reconcileDeck(
      mounted.sketchDeck,
      "sandbox-sketch-deck",
      mounted.sketchCards,
      sketchIds,
    );
  }

  private reconcileDeck(
    deck: HTMLDivElement | null,
    className: string,
    cards: Map<string, HTMLElement>,
    orderedIds: readonly string[],
  ): HTMLDivElement | null {
    const keep = new Set(orderedIds);
    for (const [id, node] of cards) {
      if (!keep.has(id)) {
        node.remove();
        cards.delete(id);
      }
    }
    if (orderedIds.length === 0) {
      deck?.remove();
      return null;
    }
    const target = deck ?? el("div", className);
    orderedIds.forEach((id, index) => {
      const card = cards.get(id);
      if (!card) return;
      if (target.children[index] !== card) {
        target.insertBefore(card, target.children[index] ?? null);
      }
    });
    return target;
  }

  private clearDecks(mounted: MountedRow): void {
    mounted.sageDeck?.remove();
    mounted.sageDeck = null;
    mounted.sageCards.clear();
    mounted.sceneDeck?.remove();
    mounted.sceneDeck = null;
    mounted.sceneCards.clear();
    mounted.sketchDeck?.remove();
    mounted.sketchDeck = null;
    mounted.sketchCards.clear();
  }

  private syncReceiptButton(mounted: MountedRow): void {
    const show =
      mounted.role === "user" &&
      mounted.entry !== null &&
      canKeepAsReceipt(mounted.rawText) &&
      this.canSaveReceipt;
    if (!show) {
      if (mounted.receiptBtn) {
        mounted.receiptBtn.remove();
        mounted.receiptBtn = null;
      }
      return;
    }
    if (!mounted.receiptBtn) {
      const btn = el("button", "sandbox-line-action", t("inquiry.receipt.fromMessage"));
      btn.type = "button";
      btn.title = t("inquiry.receipt.fromMessageTitle");
      btn.onclick = () => {
        if (mounted.entry) void this.host.inquiries.saveMessageReceipt(mounted.entry);
      };
      mounted.receiptBtn = btn;
      mounted.item.append(btn);
    }
  }

  private syncFooter(mounted: MountedRow, live: boolean, process: TurnView | null): void {
    const show = !live && (mounted.role === "agent" || mounted.role === "user") && mounted.rawText.trim().length > 0;
    if (!show) {
      if (mounted.footerEl) {
        mounted.footerEl.remove();
        mounted.footerEl = null;
        mounted.copyBtn = null;
        mounted.quoteBtn = null;
        mounted.excerptBtn = null;
        mounted.retryBtn = null;
        mounted.editBtn = null;
        mounted.metaEl = null;
      }
      return;
    }

    if (!mounted.footerEl) {
      const foot = el("div", "pi-msg-foot");
      const actions = el("div", "pi-msg-foot-actions");

      const copyBtn = this.makeActionButton("copy", t("sandbox.msg.copy"), t("sandbox.msg.copyTitle"), "pi-action-copy");
      copyBtn.onclick = () => {
        void copyTextToClipboard(mounted.rawText).then((ok) => {
          if (!ok) return;
          if (mounted.copyTimer !== null) clearTimeout(mounted.copyTimer);
          copyBtn.classList.add("is-copied");
          copyBtn.replaceChildren(createPiIcon("check"), el("span", "", t("sandbox.msg.copied")));
          mounted.copyTimer = setTimeout(() => {
            mounted.copyTimer = null;
            copyBtn.classList.remove("is-copied");
            copyBtn.replaceChildren(createPiIcon("copy"), el("span", "", t("sandbox.msg.copy")));
          }, 1500);
        });
      };
      mounted.copyBtn = copyBtn;
      actions.append(copyBtn);

      if (mounted.role === "agent") {
        const quoteBtn = this.makeActionButton("quote", t("sandbox.msg.quote"), t("sandbox.msg.quoteTitle"), "pi-action-quote");
        // Keep active selection inside this message alive until click reads it.
        quoteBtn.addEventListener("mousedown", (event) => event.preventDefault());
        quoteBtn.onclick = () => {
          const selected = this.selectedExcerptInRow(mounted);
          this.host.onQuoteExcerpt(selected || formatQuoteExcerpt(mounted.rawText));
        };
        mounted.quoteBtn = quoteBtn;
        actions.append(quoteBtn);

        if (this.host.onExcerptMessage) {
          const excerptBtn = this.makeActionButton(
            "bookmark",
            t("studyAssets.action.excerptMessage"),
            t("studyAssets.action.excerptMessageTitle"),
            "pi-action-excerpt",
          );
          excerptBtn.addEventListener("mousedown", (event) => event.preventDefault());
          excerptBtn.onclick = () => {
            const selected = this.selectedExcerptInRow(mounted);
            this.host.onExcerptMessage?.(selected || mounted.rawText, mounted.rawText, mounted.roundId);
          };
          mounted.excerptBtn = excerptBtn;
          actions.append(excerptBtn);
        }

        const retryBtn = this.makeActionButton("retry", t("sandbox.msg.retry"), t("sandbox.msg.retryTitle"), "pi-action-retry");
        retryBtn.onclick = () => {
          if (mounted.retryPrompt) this.host.onRetryPrompt(mounted.retryPrompt);
        };
        mounted.retryBtn = retryBtn;
        actions.append(retryBtn);
      } else {
        const editBtn = this.makeActionButton("edit", t("sandbox.msg.editResend"), t("sandbox.msg.editResendTitle"), "pi-action-edit");
        editBtn.onclick = () => this.host.onEditResend(mounted.rawText);
        mounted.editBtn = editBtn;
        actions.append(editBtn);
      }

      const meta = el("span", "pi-msg-meta");
      mounted.metaEl = meta;
      foot.append(actions, meta);
      mounted.footerEl = foot;
    }

    if (mounted.metaEl) {
      const elapsed = process && process.durationMs > 0 ? formatElapsed(process.durationMs) : "";
      if (mounted.metaEl.textContent !== elapsed) mounted.metaEl.textContent = elapsed;
    }

    this.syncFooterButtons(mounted);
  }

  private syncFooterButtons(mounted: MountedRow): void {
    if (mounted.quoteBtn) {
      mounted.quoteBtn.disabled = this.readonlyThread;
    }
    if (mounted.retryBtn) {
      const hasPrompt = Boolean(mounted.retryPrompt && mounted.retryPrompt.trim().length > 0);
      mounted.retryBtn.hidden = !hasPrompt;
      mounted.retryBtn.disabled = this.busy || this.readonlyThread || !hasPrompt;
    }
    if (mounted.editBtn) {
      mounted.editBtn.disabled = this.busy || this.readonlyThread;
    }
  }

  private makeActionButton(
    icon: "copy" | "quote" | "retry" | "edit" | "bookmark",
    label: string,
    title: string,
    extraClass: string,
  ): HTMLButtonElement {
    const btn = el("button", `pi-msg-btn ${extraClass}`);
    btn.type = "button";
    btn.title = title;
    btn.append(createPiIcon(icon), el("span", "", label));
    return btn;
  }

  private selectedExcerptInRow(mounted: MountedRow): string {
    const body = mounted.markdownView?.element;
    if (!body) return "";
    const selection = body.ownerDocument.getSelection();
    if (!selection || selection.isCollapsed || selection.rangeCount !== 1) return "";
    const range = selection.getRangeAt(0);
    const common =
      range.commonAncestorContainer instanceof Element
        ? range.commonAncestorContainer
        : range.commonAncestorContainer.parentElement;
    if (!common || !body.contains(common)) return "";
    return extractDialogueSelectionMarkdown(range) ?? selection.toString().trim();
  }

  /** Reconciles direct children of `mounted.item` in canonical order without moving stable nodes. */
  private placeChildren(mounted: MountedRow): void {
    const ordered: HTMLElement[] = [mounted.roleEl];
    if (mounted.statusEl) ordered.push(mounted.statusEl);
    if (mounted.processView) ordered.push(mounted.processView.element);
    if (mounted.sageDeck) ordered.push(mounted.sageDeck);
    if (mounted.sceneDeck) ordered.push(mounted.sceneDeck);
    if (mounted.sketchDeck) ordered.push(mounted.sketchDeck);
    if (mounted.markdownView) ordered.push(mounted.markdownView.element);
    if (mounted.systemTextEl) ordered.push(mounted.systemTextEl);
    if (mounted.pendingEl) ordered.push(mounted.pendingEl);
    if (mounted.footerEl) ordered.push(mounted.footerEl);
    if (mounted.receiptBtn) ordered.push(mounted.receiptBtn);

    let cursor: ChildNode | null = mounted.item.firstChild;
    for (const child of ordered) {
      if (cursor === child) {
        cursor = cursor.nextSibling;
        continue;
      }
      mounted.item.insertBefore(child, cursor);
    }
    while (cursor) {
      const next = cursor.nextSibling;
      mounted.item.removeChild(cursor);
      cursor = next;
    }
  }
}
