import { choosePaper, chooseExport, type ExportOptions } from "./paper-picker";
import { isInfinite } from "./model";
import { InkClipboard } from "./clipboard";
import { paperOf, preferredPaper } from "./paper";
import { listInquiries, updateInquiry, type InquiryView } from "../inquiry/api";
import { getLastFocusedInquiryId } from "../inquiry/inline";
import { openAskFromInkPopover } from "../inquiry/ink-popover";
import { questionText } from "../inquiry/model";
import { EDITING_SHORTCUTS, inkShortcut, isTypingTarget } from "./keys";
import { createInkPalette, DESKTOP_COLOR_KEY, loadInkColor, type InkPalette } from "./palette";
import { InkCanvas, type CanvasMetrics, type InkTool } from "./canvas";
import {
  INK_TITLE_MAX,
  appendInk,
  autoInkTitle,
  encodeInk,
  inkId,
  newDocument,
  normalizeInkTitle,
  parseInkDocument,
  parseInkSnapshotManifest,
  projectInk,
  type CaptureSegment,
  type InkBrush,
  type InkDocument,
  type InkPage,
  type InkStroke,
} from "./model";
import {
  InkDesktopTransport,
  cleanBlankInkNotes,
  createInkSnapshot,
  createInkDocument,
  getInkNote,
  getInkTrashImpact,
  inkOutboxItem,
  listInkDocuments,
  listInkSessions,
  listInkSnapshots,
  listTrashedInkDocuments,
  openInkDocument,
  renameInkNote,
  restoreInkNote,
  startInkSession,
  openInkSnapshot,
  renameInkSnapshot,
  inkSnapshotLabelText,
  normalizeInkSnapshotLabel,
  INK_SNAPSHOT_LABEL_PRESETS,
  trashInkNote,
  type StoredInkSnapshotSummary,
  type InkNoteReceipt,
  type InkNoteState,
  type StoredInkDocumentSummary,
  type StoredInkSnapshot,
} from "./persistence";
import { InkOutbox, InkOutboxFlushError, type InkOutboxItem } from "./outbox";
import { InkEvidencePanel } from "./evidence-panel";
import { LOCALE_CHANGED, t } from "../i18n/core";
import { type ClipTraySnapshot, buildInkClip, DESKTOP_CLIPS_KEY, InkClipTrayStore, piTurnPayload, piTurnStateMessage, postureLabel, type InkClip, type PiSubmissionDraft, type PiTurnStatus } from "./clips";
import type { ClipArea } from "./canvas";
import { SelectionTools } from "./selection-tools";
import type { SelectionShape } from "./lasso";
import { InkLassoMenu } from "./lasso-menu";
import { InkPiDock } from "./pi-dock";
import "./pi-clip-ui.css";
import { eventBus } from "../core/events";
import type { InkSelection } from "./persistence";
import { errorCode, safeInvoke } from "../core/ipc";
import {
  DEFAULT_CANVAS_CARD_WIDTH,
  listHostStudyAssets,
  setStudyAssetCanvasCard,
  type ActiveInkAttachContext,
  type ResolvedStudyAssetLink,
  type StudyAssetCanvasCard,
  type StudyAssetWorldBbox,
} from "../study-assets/api";
import { renderStudyAssetCard } from "../study-assets/asset-card";
import { openAttachLibraryAssetDialog } from "../study-assets/attach-dialog";
import { openStudyAssetPreview } from "../study-assets/preview-modal";
import {
  STUDY_LINK_DRAG_MIME,
  StudyStickerLayer,
  drawStudyStickersOnCanvas,
  type CanvasStudySticker,
} from "./study-stickers";
import {
  INK_LINK_ROLES,
  exportInkUnsavedWriting,
  exportInkFile,
  linkInkNote,
  listInkNoteLinks,
  openAddLinkPopover,
  openInkLinkTarget,
  roleLabel,
  setInkPrimaryLink,
  targetStatusLabel,
  unlinkInkNote,
  type InkLinkReceipt,
  type InkLinkRole,
  type InkNoteLink,
} from "./links";
import { InkLanPanel,inkLanMirror,type InkWriterPresence,type InkWriterView } from "./lan";

/** Older hosts return only the first fields; N1 adds the note columns. */
type SessionSummary = Pick<StoredInkDocumentSummary, "document_id" | "title" | "head_seq" | "active_session_id" | "updated_at"> & Partial<StoredInkDocumentSummary>;

interface SessionListRow {
  element: HTMLDivElement;
  button: HTMLButtonElement;
  action: HTMLButtonElement;
  title: HTMLElement;
  detail: HTMLElement;
  context: HTMLElement;
  summary: SessionSummary;
  trashed: boolean;
}

interface DialogChoice { id: string; label: string; primary?: boolean }

/** How long the "撤销" bar stays after moving a document to the trash. */
const UNDO_TRASH_MS = 10_000;
/** N3c: the notes list remembers expanded/collapsed per layout (normal vs 并排). */
export const INK_LIST_KEYS = { normal: "mathscape:ink-list-expanded", split: "mathscape:ink-list-expanded-split" } as const;
type InkListMode = keyof typeof INK_LIST_KEYS;
function storedListExpanded(mode: InkListMode): boolean | undefined {
  try {
    const value = localStorage.getItem(INK_LIST_KEYS[mode]);
    return value === "1" ? true : value === "0" ? false : undefined;
  } catch { return undefined; }
}
const isSpaceKey = (event: KeyboardEvent) => (event.code === "Space" || event.key === " ") && !event.ctrlKey && !event.metaKey && !event.altKey;

interface SessionRecord {
  session_id: string;
  document_id: string;
  writer_id: string;
  writer_epoch: number;
  status: string;
}

function element<T extends HTMLElement>(root: HTMLElement, selector: string): T {
  return root.querySelector<T>(selector)!;
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function displayMillis(value: number | null | undefined): string {
  return value ? new Date(value).toLocaleString() : "";
}

function displayTimestamp(value: string): string {
  const unix = /^unix:(\d+)$/.exec(value);
  const date = unix ? new Date(Number(unix[1]) * 1000) : new Date(value);
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString();
}

type PersistenceState = "loading" | "saved" | "pending" | "syncing" | "error";

/** H5: how long closing waits for the save before asking. */
const CLOSE_FLUSH_TIMEOUT_MS = 4000;

export class DesktopInkWorkspace {
  private documentState: InkDocument | undefined;
  private currentPage = "";
  private currentSession: SessionRecord | undefined;
  private currentSnapshot: StoredInkSnapshot | undefined;
  private readOnly = false;
  private currentSegment: CaptureSegment | undefined;
  private board: InkCanvas | undefined;
  private outbox: InkOutbox | undefined;
  private readonly transport = new InkDesktopTransport();
  private readonly writerId = "desktop-local";
  private tool: InkTool = "pen";
  /** Hand tool chosen from the toolbar; Space holds it temporarily. Neither creates operations. */
  private panTool = false;
  private spaceHeld = false;
  private listMode: InkListMode = "normal";
  private logicalHead = 0;
  private listReload: Promise<void> | undefined;
  private listReloadAgain = false;
  private sessionSummaries: SessionSummary[] = [];
  private readonly sessionRows = new Map<string, SessionListRow>();
  private snapshotListRevision = 0;
  /** Last loaded snapshot list of the open document (N3d naming). */
  private snapshotSummaries: StoredInkSnapshotSummary[] = [];
  private snapshotLabelRequest: { requestId: string; snapshotId: string; label: string; expected: number } | undefined;
  private dialogBeforeClose: ((choice: string) => boolean) | undefined;
  private persistenceState: PersistenceState = "loading";
  private pendingCount = 0;
  private brushColor = loadInkColor(DESKTOP_COLOR_KEY);
  private readonly clipboard = new InkClipboard(() => this.board);
  private palette?: InkPalette;
  private readonly clipStore = new InkClipTrayStore(DESKTOP_CLIPS_KEY);
  private piDock: InkPiDock | undefined;
  private selectionTools!: SelectionTools;
  private lassoMenu: InkLassoMenu | undefined;
  private gestureActive = false;
  private brushWidth = 4;
  private fingerWriting = false;
  private metrics: CanvasMetrics = { pointerEvents: 0, coalescedSamples: 0, cancelled: 0, lastPointer: "—", frameMs: 0, activePoints: 0 };
  private rendered = false;
  private selectedStrokeIds: string[] = [];
  private selectionMode: InkSelection["selection_mode"] = "lasso";
  private evidencePanel: InkEvidencePanel | undefined;
  private enqueueTail: Promise<void> = Promise.resolve();
  private bufferedOperations = new Map<string, InkOutboxItem>();
  /** H5: the leave prompt in progress (shared by repeated close requests). */
  private leaving?: Promise<boolean>;
  private activeFlush: Promise<boolean> | undefined;
  private readonly confirmedHeads = new Map<string, number>();
  private navigationRevision = 0;
  private mirrorMode=false;
  private remotePreview:InkStroke|undefined;
  private writerView:InkWriterView|undefined;
  private writerPresence:InkWriterPresence|undefined;
  private lanPanel:InkLanPanel|undefined;
  private mirrorTimer:ReturnType<typeof setInterval>|undefined;
  private mirrorPolling=false;
  private snapshotCount=-1;
  private followPadPage=true;
  /** Authoritative title and lifecycle of the open document. */
  private note: InkNoteState | undefined;
  private trashedSummaries: SessionSummary[] = [];
  private listView: "active" | "trash" = "active";
  /** A specific document was requested; do not auto-open the first one. */
  private targetDocumentId: string | undefined;
  /** Read-only view of a trashed document. */
  private trashedView = false;
  /** Reused on retry so a lost reply never creates a second document (D12). */
  private pendingCreate: { requestId: string; sessionId: string; document: InkDocument } | undefined;
  private renameRequest: { requestId: string; documentId: string; title: string; expected: number } | undefined;
  private titleOriginal = "";
  private titleCancelled = false;
  private titleBusy = false;
  private undoTimer: ReturnType<typeof setTimeout> | undefined;
  private dialogResolve: ((value: string | null) => void) | undefined;
  private noteLinks: InkNoteLink[] = [];
  private anchoredInquiries: InquiryView[] = [];
  private linksRevision = 0;
  private studyAssets: ResolvedStudyAssetLink[] = [];
  private studyAssetsRevision = 0;
  private studyAssetsOpen = false;
  private studyAssetsFilterPageOnly = false;
  private stickersHidden = false;
  private focusCanvasMode = false;
  private stickerLayer: StudyStickerLayer | undefined;
  private tabletOnlineCount = 0;
  private lanPresenceTimer: ReturnType<typeof setInterval> | undefined;

  constructor(
    private readonly host: HTMLElement,
    private readonly onClose: () => void,
    private readonly showToast: (message: string, kind: "success" | "error") => void,
    private readonly onFooterMount?: (footer: HTMLElement) => void,
    private readonly workspaceScope: () => string = () => "",
  ) {}

  async open(): Promise<void> {
    this.host.hidden = false;
    if (!this.rendered) {
      this.rendered = true;
      this.render();
      eventBus.on("ink-links-changed", () => void this.refreshLinks());
      // Links to a note that was trashed or renamed change their status/label.
      eventBus.on("ink-notes-changed", () => void this.refreshLinks());
      // Block-level Markdown errata updates projected link labels & excerpts live.
      eventBus.on("markdown-errata-changed", () => void this.refreshLinks());
      eventBus.on("inquiries-changed", () => void this.refreshLinks());
      eventBus.on("study-assets-changed", () => void this.refreshStudyAssets());
      this.outbox = await InkOutbox.openDefault();
      if (!this.outbox.persistent) this.status("本地恢复队列不可用；当前窗口关闭前请保持应用运行。", true);
    }
    await this.refreshDocuments(true);
    void this.refreshTabletPresence();
    if(!this.mirrorTimer)this.mirrorTimer=setInterval(()=>void this.refreshMirror(),300);
    if(!this.lanPresenceTimer)this.lanPresenceTimer=setInterval(()=>void this.refreshTabletPresence(),4000);
  }

  /**
   * H5: close the workspace. Finishes the gesture in progress, waits for the
   * save, and asks before leaving while operations are still unsaved. Resolves
   * `false` (and keeps the workspace open) when the user keeps editing.
   */
  async close(): Promise<boolean> {
    if (!await this.confirmLeave("close")) return false;
    this.navigationRevision++;
    if(this.mirrorTimer){clearInterval(this.mirrorTimer);this.mirrorTimer=undefined;}
    if(this.lanPresenceTimer){clearInterval(this.lanPresenceTimer);this.lanPresenceTimer=undefined;}
    this.onClose();
    return true;
  }

  /**
   * H5: flush, then — if operations are still not saved to the workspace —
   * ask whether to keep editing, retry or leave anyway. `window` is the Tauri
   * window close. Concurrent calls share one prompt.
   */
  confirmLeave(reason: "close" | "window"): Promise<boolean> {
    if (this.leaving) return this.leaving;
    const task = this.confirmLeaveOnce(reason).finally(() => { if (this.leaving === task) this.leaving = undefined; });
    this.leaving = task;
    return task;
  }

  /**
   * H5: operations not yet acknowledged by the workspace, after one save
   * attempt. Quarantined operations count only when the outbox is not
   * persistent: a persistent outbox keeps them for recovery, an in-memory one
   * loses them when the window goes away.
   */
  async unsavedAfterFlush(): Promise<number> {
    const { retryable, quarantined } = await this.unsavedBreakdownAfterFlush();
    return retryable + quarantined;
  }

  /** H5: `retryable` = pending + buffered; `quarantined` only for a non-persistent outbox. */
  private async unsavedBreakdownAfterFlush(): Promise<{ retryable: number; quarantined: number }> {
    this.board?.resetTransientInteraction();
    if (!this.outbox) return { retryable: 0, quarantined: 0 };
    const flushed = this.flush(undefined, true).catch(() => false);
    await Promise.race([flushed, new Promise(resolve => setTimeout(resolve, CLOSE_FLUSH_TIMEOUT_MS))]);
    await this.enqueueTail.catch(() => undefined);
    const retryable = (await this.outbox.pending()).length + this.bufferedOperations.size;
    const quarantined = this.outbox.persistent ? 0 : (await this.outbox.quarantined()).length;
    return { retryable, quarantined };
  }

  /** H5: cheap synchronous hint for `beforeunload` (no awaiting possible there). */
  hasUnsavedHint(): boolean {
    return this.bufferedOperations.size > 0 || this.pendingCount > 0 || Boolean(this.board?.gestureActive());
  }

  private async confirmLeaveOnce(reason: "close" | "window"): Promise<boolean> {
    for (;;) {
      const { retryable, quarantined } = await this.unsavedBreakdownAfterFlush();
      if (!retryable && !quarantined) return true;
      // `quarantined` is only non-zero for a non-persistent outbox.
      const parts: string[] = [];
      if (retryable) parts.push(`还有 ${retryable} 个手稿操作尚未保存到工作区。`);
      if (quarantined) parts.push(`${retryable ? "另有" : "有"} ${quarantined} 个手稿操作已被工作区拒绝，无法重试保存。`);
      const kept = this.outbox?.persistent
        ? "它们仍保留在本机恢复队列中，下次打开手稿时会继续保存。"
        : "本机恢复队列不可用，现在离开会丢失这些操作。";
      const choices: DialogChoice[] = [{ id: "stay", label: "继续编辑", primary: true }];
      if (retryable) choices.push({ id: "retry", label: "重试保存" });
      choices.push({ id: "leave", label: reason === "window" ? "仍然关闭窗口" : "仍然离开" });
      const choice = await this.choose(parts.join("") + kept, choices);
      if (choice === "retry") continue;
      if (choice !== "leave") this.status(retryable ? "尚未保存的操作仍在等待保存；可点“立即保存”重试。" : "被拒绝的操作只保留在当前窗口中，关闭窗口会丢失。", true);
      return choice === "leave";
    }
  }

  /** N3c: document currently shown in the 手稿 pane (if any). */
  currentDocumentId(): string | undefined { return this.documentState?.document_id; }

  activeAttachContext(): ActiveInkAttachContext | null {
    const doc = this.documentState;
    if (!doc || this.trashedView || this.currentSnapshot) return null;
    const pageId = this.currentPage || doc.pages[0]?.id || "";
    if (!pageId) return null;
    const strokeIds = [...(this.board?.selectedIds() ?? this.selectedStrokeIds)];
    let selectionBbox: StudyAssetWorldBbox | null = null;
    if (strokeIds.length > 0) {
      const wanted = new Set(strokeIds);
      const visible = projectInk(doc).visible.filter(
        s => s.page_id === pageId && wanted.has(s.id),
      );
      let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
      for (const stroke of visible) {
        for (const pt of stroke.points) {
          if (pt.x < minX) minX = pt.x;
          if (pt.y < minY) minY = pt.y;
          if (pt.x > maxX) maxX = pt.x;
          if (pt.y > maxY) maxY = pt.y;
        }
      }
      if (Number.isFinite(minX)) {
        selectionBbox = { min_x: minX, min_y: minY, max_x: maxX, max_y: maxY };
      }
    }
    return {
      documentId: doc.document_id,
      title: this.note?.title ?? doc.title,
      pages: doc.pages.map((p, index) => ({ id: p.id, index })),
      currentPageId: pageId,
      headSeq: this.confirmedHeads.get(doc.document_id) ?? doc.operations.length,
      selectedStrokeIds: strokeIds,
      selectionBbox,
    };
  }

  /** N3c: active primary link of the open note, if any. */
  primaryLink(): InkNoteLink | undefined {
    return this.noteLinks.find(link => link.is_primary && link.state === "active");
  }

  async openDocumentId(documentId: string): Promise<void> {
    this.targetDocumentId = documentId;
    try { await this.open(); } finally { this.targetDocumentId = undefined; }
    const summary = this.sessionSummaries.find(item => item.document_id === documentId);
    if (summary) { await this.openDocument(summary); return; }
    const trashed = this.trashedSummaries.find(item => item.document_id === documentId);
    if (trashed) { await this.openTrashed(trashed); return; }
    this.status("手稿不存在或已被移除。", true);
  }

  /**
   * N2 "用平板书写" from a context menu: when a tablet is already connected,
   * push a `switch_offer` directly so the user keeps writing continuously
   * without rescanning a QR code; fall back to the pairing panel when offline.
   */
  async pairTablet(documentId: string): Promise<void> {
    if (this.documentState?.document_id !== documentId || !this.lanPanel) return;
    try {
      this.board?.finish();
      if (await this.flush()) {
        const result = await safeInvoke<{
          pushed: boolean; online: number; requires_takeover: boolean; message: string;
        }>("push_ink_to_tablet", { documentId, allowTransfer: false });
        if (result.pushed) {
          this.tabletOnlineCount = Math.max(1, result.online);
          this.renderPushButtonState();
          this.status(result.message, false);
          this.showToast("已推送至在线平板，请在平板上确认切换（无需重新扫码）。", "success");
          return;
        }
        if (result.requires_takeover) {
          await this.pushToTablet(documentId, false);
          return;
        }
        this.tabletOnlineCount = 0;
        this.renderPushButtonState();
      }
    } catch {
      /* Offline or LAN unavailable: fall back to the pairing panel below. */
    }
    await this.lanPanel.open(documentId).catch(error => this.status(errorText(error), true));
  }

  private render(): void {
    const studyAssetsNav =
      `<button id="ink-study-assets-toggle" class="secondary-button" type="button" aria-expanded="false" aria-controls="ink-study-assets-drawer">${t("studyAssets.ink.drawerToggle")}</button>`
      + `<button id="ink-stickers-toggle" class="secondary-button" type="button" aria-pressed="true" hidden>${t("studyAssets.sticker.hideAll")}</button>`
      + `<button id="ink-focus-toggle" class="secondary-button" type="button" aria-pressed="false" title="${t("ink.focus.desktopTitle")}">${t("ink.focus.desktopEnter")}</button>`
      + `<button id="ink-open-pi-dock" class="secondary-button" type="button" title="${t("studyAssets.action.openPiTitle")}">${t("studyAssets.ink.openPiShort")}</button>`;
    this.host.innerHTML = [
      '<div class="ink-desktop-shell">',
      `<header class="ink-desktop-header"><div class="ink-document-heading"><span class="eyebrow">手写</span><h2 id="ink-document-heading">未打开手稿</h2><div class="ink-state-row"><span id="ink-mode-badge" class="ink-state-badge">未打开</span><span id="ink-editability-badge" class="ink-state-badge">—</span><span id="ink-save-badge" class="ink-state-badge">正在加载</span></div></div><nav class="ink-document-nav" aria-label="手稿导航">${studyAssetsNav}<button id="ink-split-toggle" class="secondary-button" type="button" aria-pressed="false" title="左侧阅读原文，右侧手稿">并排阅读</button><button id="ink-close" class="secondary-button" type="button">返回地图</button></nav>`,
      '<div id="ink-undo-bar" class="ink-undo-bar" role="status" hidden><span id="ink-undo-text"></span><button id="ink-undo-trash" class="secondary-button" type="button">撤销</button></div><div class="ink-desktop-actions"><div class="ink-command-group" role="group" aria-label="手稿管理"><button id="ink-list-toggle" class="secondary-button" type="button" aria-expanded="true" aria-controls="ink-session-panel" title="收起或展开手稿列表（最近手稿、回收站、历史快照）">手稿列表</button><button id="ink-new-document-compact" class="secondary-button" type="button" title="新建手稿" hidden>＋ 新建</button></div><div class="ink-command-group" role="group" aria-label="保存"><button id="ink-save-now" class="secondary-button" type="button">立即保存</button><button id="ink-snapshot" class="secondary-button" type="button">保存快照</button><button id="ink-continue-current" class="secondary-button" type="button" hidden>继续编辑当前手稿</button></div><div class="ink-command-group" role="group" aria-label="平板连接"><button id="ink-lan" class="secondary-button" type="button">平板书写</button><button id="ink-push-tablet" class="secondary-button" type="button" title="把这份手稿推送到已连接的平板">推送到平板</button></div><span id="ink-persistence-status" class="ink-persistence-status">正在加载本地手稿…</span></div></header>',
      '<div class="ink-desktop-body"><aside id="ink-session-panel" class="ink-session-panel" aria-label="手稿列表"><div class="ink-session-heading"><strong>手稿</strong><button id="ink-new-document" class="secondary-button" type="button">新建</button></div><div class="ink-session-tabs" role="tablist" aria-label="手稿列表"><button id="ink-tab-active" role="tab" type="button" aria-selected="true">最近手稿</button><button id="ink-tab-trash" role="tab" type="button" aria-selected="false">回收站</button></div><div class="ink-session-tools"><button id="ink-import-recovery" class="secondary-button" type="button">导入恢复草稿</button><button id="ink-clean-blank" class="secondary-button" type="button">清理空白稿</button></div><div id="ink-session-list" class="ink-session-list"><p>正在读取…</p></div><div class="ink-snapshot-heading"><strong>历史快照</strong></div><div id="ink-snapshot-list" class="ink-session-list"><p>请选择手稿。</p></div></aside>',
      '<main class="ink-desktop-main"><nav class="ink-desktop-toolbar" aria-label="手稿工具"><div class="ink-tool-buttons"><div class="ink-tool-group" role="group" aria-label="书写与选择">',
      '<button id="desktop-ink-pen" class="is-active" type="button" title="笔（P）">笔</button><button id="desktop-ink-erase" type="button" title="整笔擦除（E）">整笔擦除</button><button id="desktop-ink-partial_erase" type="button" title="局部擦除（Shift+E）">局部擦除</button><button id="desktop-ink-select" type="button" title="套索选择（L）；Esc 取消选择">套索选择</button><button id="desktop-ink-pan" type="button" aria-pressed="false" title="手形工具（H）：拖动平移视图，不改动笔迹（也可按住空格临时平移）">平移</button></div><div class="ink-tool-group" role="group" aria-label="编辑历史"><button id="desktop-ink-undo" type="button" disabled title="撤销（Ctrl/⌘+Z）">撤销</button><button id="desktop-ink-redo" type="button" disabled title="重做（Ctrl/⌘+Shift+Z 或 Ctrl+Y）">重做</button>',
      '</div></div><div class="ink-brush-controls"><span id="desktop-ink-palette-host"></span><label title="之后创建的笔迹使用此笔宽">笔宽<input id="desktop-ink-width" type="range" min="1" max="16" step="0.5" value="4" aria-label="笔迹宽度"><output id="desktop-ink-width-value">4</output></label><label class="ink-check-control"><input id="desktop-ink-finger" type="checkbox">手指书写</label></div><div class="ink-page-controls"><label id="desktop-ink-follow-label" hidden><input id="desktop-ink-follow-pad" type="checkbox" checked>跟随平板页</label><select id="desktop-ink-page" aria-label="手稿页面"></select><button id="desktop-ink-add-page" class="secondary-button" type="button">新增页面</button><button id="desktop-ink-zoom-out" class="secondary-button" type="button" aria-label="缩小" title="缩小（Ctrl/⌘+−）">−</button><button id="desktop-ink-fit" class="secondary-button" type="button" title="整页（Ctrl/⌘+0）">整页</button><button id="desktop-ink-zoom-in" class="secondary-button" type="button" aria-label="放大" title="放大（Ctrl/⌘+＋）">＋</button></div></nav>',
      '<div id="ink-trash-banner" class="ink-trash-banner" role="status" hidden><span>这份手稿在回收站中，只能查看和导出。</span><button id="ink-trash-restore" class="secondary-button" type="button">恢复手稿</button></div><div id="ink-link-bar" class="ink-link-bar" aria-label="手稿关联" hidden></div><div id="desktop-ink-evidence" hidden></div><div id="ink-empty-state" class="ink-empty-state" hidden><p>还没有打开的手稿。</p><button id="ink-empty-create" class="secondary-button" type="button">新建手稿</button></div><div id="desktop-ink-board" class="ink-desktop-board" aria-label="手稿画板"></div><footer class="ink-desktop-footer"><input id="desktop-ink-title" class="ink-desktop-title" maxlength="'+INK_TITLE_MAX+'" value="" placeholder="留空恢复自动标题" aria-label="手稿标题" title="点击改名；回车保存，Esc 取消" readonly><span id="desktop-ink-status">请选择一个手稿或新建手稿。</span><span id="desktop-ink-summary">—</span><div class="ink-export-actions"><button id="desktop-ink-export-json" class="secondary-button" type="button">导出 Ink JSON</button><button id="desktop-ink-export-png" class="secondary-button" type="button">导出 PNG</button></div></footer></main>'
        + `<aside id="ink-study-assets-drawer" class="ink-study-assets-drawer" aria-label="${t("studyAssets.ink.drawerAria")}" hidden></aside>`
        + '</div><section id="ink-lan-panel" hidden></section><div id="ink-dialog" class="ink-dialog" role="dialog" aria-modal="true" aria-labelledby="ink-dialog-text" hidden><div class="ink-dialog-box"><p id="ink-dialog-text"></p><div id="ink-dialog-extra" class="ink-dialog-extra"></div><div id="ink-dialog-actions" class="ink-dialog-actions"></div></div></div></div>',
    ].join("");
    this.onFooterMount?.(element(this.host, ".ink-desktop-footer"));
    element<HTMLButtonElement>(this.host, "#ink-close").addEventListener("click", () => void this.close());
    element<HTMLButtonElement>(this.host, "#ink-study-assets-toggle").addEventListener("click", () => {
      this.studyAssetsOpen = !this.studyAssetsOpen;
      this.renderStudyAssetsDrawer();
      if (this.studyAssetsOpen) void this.refreshStudyAssets();
    });
    element<HTMLButtonElement>(this.host, "#ink-stickers-toggle").addEventListener("click", () => {
      this.stickersHidden = !this.stickersHidden;
      this.stickerLayer?.setHidden(this.stickersHidden);
      this.syncStickersToggleButton();
    });
    element<HTMLButtonElement>(this.host, "#ink-focus-toggle").addEventListener("click", () => {
      this.setFocusCanvasMode(!this.focusCanvasMode);
    });
    element<HTMLButtonElement>(this.host, "#ink-open-pi-dock").addEventListener("click", () => {
      eventBus.emit("reopen-sandbox-dialogue", { tab: "dialogue" });
    });
    const boardHost = element(this.host, "#desktop-ink-board");
    boardHost.addEventListener("dragover", (event) => {
      if (!this.canEditCanvasStickers() || !this.board) return;
      if (!event.dataTransfer?.types.includes(STUDY_LINK_DRAG_MIME)) return;
      event.preventDefault();
      event.dataTransfer.dropEffect = "copy";
      boardHost.classList.add("is-sticker-drop");
    });
    boardHost.addEventListener("dragleave", (event) => {
      if (!boardHost.contains(event.relatedTarget as Node | null)) {
        boardHost.classList.remove("is-sticker-drop");
      }
    });
    boardHost.addEventListener("drop", (event) => {
      boardHost.classList.remove("is-sticker-drop");
      if (!this.canEditCanvasStickers() || !this.board) return;
      const linkId = event.dataTransfer?.getData(STUDY_LINK_DRAG_MIME);
      if (!linkId) return;
      event.preventDefault();
      const item = this.studyAssets.find((entry) => entry.link.link_id === linkId);
      if (!item) return;
      const worldPt = this.board.screenToWorld(event.clientX, event.clientY);
      const width = item.link.host_anchor?.canvas_card?.width ?? DEFAULT_CANVAS_CARD_WIDTH;
      void this.persistCanvasCard(linkId, this.currentPage, {
        x: Math.round((worldPt.x - width / 2) * 10) / 10,
        y: Math.round((worldPt.y - 24) * 10) / 10,
        width,
        height: item.link.host_anchor?.canvas_card?.height ?? null,
        collapsed: false,
      });
    });
    const splitBtn = element<HTMLButtonElement>(this.host, "#ink-split-toggle");
    if (this.listMode === "split") {
      splitBtn.setAttribute("aria-pressed", "true");
      splitBtn.textContent = "退出并排";
    }
    splitBtn.addEventListener("click", () => eventBus.emit("ink-split-toggle"));
    element<HTMLButtonElement>(this.host, "#ink-save-now").addEventListener("click", () => void this.flush("手动保存完成。"));
    element<HTMLButtonElement>(this.host, "#ink-snapshot").addEventListener("click", () => void this.createSnapshot());
    this.lanPanel=new InkLanPanel(element(this.host,"#ink-lan-panel"),documentId=>this.preparePad(documentId),()=>this.writerView,()=>this.refreshMirror(true),()=>this.writerView?.remote?this.writerPresence:undefined);
    element<HTMLButtonElement>(this.host,"#ink-lan").onclick=()=>{if(this.documentState)void this.lanPanel!.open(this.documentState.document_id).catch(error=>this.status(errorText(error),true));};
    element<HTMLButtonElement>(this.host,"#ink-push-tablet").onclick=()=>{if(this.documentState)void this.pushToTablet(this.documentState.document_id).catch(error=>this.status(errorText(error),true));};
    element<HTMLButtonElement>(this.host, "#ink-continue-current").addEventListener("click", () => void this.continueCurrentDocument());
    element<HTMLButtonElement>(this.host, "#ink-new-document").addEventListener("click", () => void this.createDocument());
    element<HTMLButtonElement>(this.host, "#ink-new-document-compact").addEventListener("click", () => void this.createDocument());
    element<HTMLButtonElement>(this.host, "#ink-list-toggle").addEventListener("click", () => {
      const expanded = !this.listExpanded();
      try { localStorage.setItem(INK_LIST_KEYS[this.listMode], expanded ? "1" : "0"); } catch { /* preference only */ }
      this.applyListState();
    });
    this.applyListState();
    element<HTMLButtonElement>(this.host, "#ink-empty-create").addEventListener("click", () => void this.createDocument());
    element<HTMLButtonElement>(this.host, "#ink-tab-active").addEventListener("click", () => this.showList("active"));
    element<HTMLButtonElement>(this.host, "#ink-tab-trash").addEventListener("click", () => this.showList("trash"));
    element<HTMLButtonElement>(this.host, "#ink-clean-blank").addEventListener("click", () => void this.cleanBlank());
    element<HTMLButtonElement>(this.host, "#ink-trash-restore").addEventListener("click", () => { if (this.note) void this.restoreDocument(this.note.document_id, this.note.lifecycle_revision); });
    const title = element<HTMLInputElement>(this.host, "#desktop-ink-title");
    title.addEventListener("focus", () => { this.titleOriginal = title.value; this.titleCancelled = false; });
    title.addEventListener("keydown", event => {
      if (event.key === "Enter") { event.preventDefault(); title.blur(); }
      else if (event.key === "Escape") { event.preventDefault(); this.titleCancelled = true; title.value = this.titleOriginal; title.blur(); }
    });
    title.addEventListener("blur", () => { if (this.titleCancelled) { this.titleCancelled = false; return; } void this.commitTitle(); });
    this.host.addEventListener("keydown", event => { if (event.key === "Escape" && this.dialogResolve) { event.preventDefault(); this.closeDialog(null); } });
    element<HTMLButtonElement>(this.host,"#ink-import-recovery").onclick=()=>void this.importRecovery();
    element<HTMLButtonElement>(this.host, "#desktop-ink-add-page").addEventListener("click", () => this.addPage());
    element<HTMLSelectElement>(this.host, "#desktop-ink-page").addEventListener("change", event => {
      const value = (event.target as HTMLSelectElement).value;
      if (!this.documentState || !value) return;
      this.board?.resetTransientInteraction();
      this.currentPage = value;
      if(this.mirrorMode){this.followPadPage=false;element<HTMLInputElement>(this.host,"#desktop-ink-follow-pad").checked=false;}
      this.board?.setSelection([]);
      this.board?.fit();
      this.renderSummary();
      if (this.studyAssetsOpen && this.studyAssetsFilterPageOnly) this.renderStudyAssetsDrawer();
    });
    element<HTMLInputElement>(this.host,"#desktop-ink-follow-pad").onchange=event=>{this.followPadPage=(event.target as HTMLInputElement).checked;};
    // N3.0: shared presets + custom colour; the desktop remembers its own choice.
    this.palette = createInkPalette({ storageKey: DESKTOP_COLOR_KEY, idPrefix: "desktop-ink", onPaper: () => this.openPaper(), onChange: color => { this.brushColor = color; } });
    this.brushColor = this.palette.value();
    element(this.host, "#desktop-ink-palette-host").replaceWith(this.palette.element);
    element(this.host, "#desktop-ink-redo").after(this.clipboard.button);
    this.initPiWidgets();
    element<HTMLInputElement>(this.host, "#desktop-ink-width").addEventListener("input", event => {
      this.brushWidth = Number((event.target as HTMLInputElement).value);
      element<HTMLOutputElement>(this.host, "#desktop-ink-width-value").value = String(this.brushWidth);
    });
    element<HTMLInputElement>(this.host, "#desktop-ink-finger").addEventListener("change", event => {
      this.fingerWriting = (event.target as HTMLInputElement).checked;
    });
    element<HTMLButtonElement>(this.host, "#desktop-ink-zoom-out").addEventListener("click", () => this.board?.zoom(1 / 1.3));
    element<HTMLButtonElement>(this.host, "#desktop-ink-fit").addEventListener("click", () => this.board?.fit());
    element<HTMLButtonElement>(this.host, "#desktop-ink-zoom-in").addEventListener("click", () => this.board?.zoom(1.3));
    element<HTMLButtonElement>(this.host, "#desktop-ink-export-json").addEventListener("click", () => void this.exportJson());
    element<HTMLButtonElement>(this.host, "#desktop-ink-export-png").addEventListener("click", () => void this.exportPng());
    for (const type of ["pen", "erase", "partial_erase", "select"] as const) {
      element<HTMLButtonElement>(this.host, "#desktop-ink-" + type).addEventListener("click", () => {
        this.board?.resetTransientInteraction();
        this.panTool = false;
        this.setTool(type);
      });
    }
    element<HTMLButtonElement>(this.host, "#desktop-ink-pan").addEventListener("click", () => {
      this.board?.resetTransientInteraction();
      this.panTool = !this.panTool;
      this.setTool(this.tool, this.selectionTools.shape);
    });
    // Hold Space to pan; releasing returns to the previous tool. Typing keeps Space.
    window.addEventListener("keydown", event => {
      if (!isSpaceKey(event) || !this.spacePanAllowed(event)) return;
      event.preventDefault();
      if (this.spaceHeld) return;
      this.spaceHeld = true;
      this.renderPanState();
    });
    window.addEventListener("keyup", event => {
      if (!isSpaceKey(event) || !this.spaceHeld) return;
      event.preventDefault(); // Do not also "click" a focused toolbar button.
      this.spaceHeld = false;
      this.renderPanState();
    });
    window.addEventListener("blur", () => { if (this.spaceHeld) { this.spaceHeld = false; this.renderPanState(); } });
    // N3.0: delete the lasso selection with one multi-stroke erase (one undo restores it).
    // M1: canvas shortcuts. Capture phase so the split reader's own Ctrl/⌘ zoom
    // (which checks defaultPrevented) does not also fire for the ink pane.
    window.addEventListener("keydown", event => this.onShortcut(event), true);
    for (const kind of ["undo", "redo"] as const) {
      element<HTMLButtonElement>(this.host, "#desktop-ink-" + kind).addEventListener("click", () => this.history(kind));
    }
  }

  /**
   * Reloads both lists. Overlapping calls coalesce into one more reload rather
   * than being dropped, so a list never stays stale after trash or restore.
   * Only opening the panel picks a document automatically; after the open
   * document is trashed the empty state stays until the user chooses (§6).
   */
  private async refreshDocuments(autoOpen = false): Promise<void> {
    await this.reloadLists();
    if (this.documentState) return;
    const first = this.sessionSummaries[0];
    if (autoOpen && first && !this.targetDocumentId) await this.openDocument(first);
    else if (!this.targetDocumentId) this.renderEmpty();
  }

  private reloadLists(): Promise<void> {
    if (this.listReload) { this.listReloadAgain = true; return this.listReload; }
    const task = (async () => {
      do {
        this.listReloadAgain = false;
        try {
          const [documents, trashed] = await Promise.all([
            listInkDocuments(),
            listTrashedInkDocuments().catch(() => [] as SessionSummary[]),
          ]);
          // The store lists active documents only; older hosts may still mix them.
          this.sessionSummaries = documents.filter(item => item.lifecycle !== "trashed");
          this.trashedSummaries = trashed;
          this.renderSessionList(this.sessionSummaries);
        } catch (error) {
          this.status("读取手稿失败：" + errorText(error), true);
        }
      } while (this.listReloadAgain);
    })();
    this.listReload = task.finally(() => { this.listReload = undefined; });
    return this.listReload;
  }


  private showList(view: "active" | "trash"): void {
    this.listView = view;
    this.renderSessionList(this.sessionSummaries);
  }

  private renderSessionList(documents: SessionSummary[]): void {
    const list = element(this.host, "#ink-session-list");
    const trashView = this.listView === "trash";
    element(this.host, "#ink-tab-active").setAttribute("aria-selected", String(!trashView));
    element(this.host, "#ink-tab-trash").setAttribute("aria-selected", String(trashView));
    element(this.host, "#ink-tab-active").classList.toggle("is-active", !trashView);
    element(this.host, "#ink-tab-trash").classList.toggle("is-active", trashView);
    element<HTMLButtonElement>(this.host, "#ink-clean-blank").hidden = trashView;
    const items = trashView ? this.trashedSummaries : documents;
    const visible = new Set(items.map(summary => summary.document_id));
    for (const [id, row] of this.sessionRows) {
      if (visible.has(id)) continue;
      row.element.remove();
      this.sessionRows.delete(id);
    }
    if (!items.length) {
      const empty = list.querySelector("p") ?? document.createElement("p");
      empty.textContent = trashView ? "回收站是空的。" : "还没有手稿。点击“新建”开始书写。";
      if (!empty.isConnected) list.append(empty);
      return;
    }
    list.querySelector("p")?.remove();
    for (const [index, summary] of items.entries()) {
      let row = this.sessionRows.get(summary.document_id);
      if (!row) {
        row = this.createSessionRow(summary, trashView);
        this.sessionRows.set(summary.document_id, row);
      }
      row.summary = summary;
      row.trashed = trashView;
      const { button, action, context } = row;
      const isCurrentDocument = summary.document_id === this.documentState?.document_id;
      context.hidden = !isCurrentDocument;
      context.textContent = isCurrentDocument ? this.currentSessionContext() : "";
      button.classList.toggle("is-active", isCurrentDocument && !this.readOnly);
      button.classList.toggle("is-context", isCurrentDocument && this.readOnly);
      if (isCurrentDocument) button.setAttribute("aria-current", this.readOnly ? "location" : "true");
      else button.removeAttribute("aria-current");
      if (row.title.textContent !== summary.title) row.title.textContent = summary.title;
      const detail = trashView
        ? "移到回收站于 " + displayMillis(summary.trashed_at)
        : summary.head_seq + " 个已保存操作 · " + (summary.last_used_at ? displayMillis(summary.last_used_at) : displayTimestamp(summary.updated_at));
      if (row.detail.textContent !== detail) row.detail.textContent = detail;
      if (trashView) {
        action.textContent = "恢复";
        action.setAttribute("aria-label", "恢复");
        action.title = "恢复「" + summary.title + "」";
      } else {
        action.textContent = "🗑";
        action.setAttribute("aria-label", "移到回收站");
        action.title = "将「" + summary.title + "」移到回收站";
      }
      // Reuse buttons across mirror polls so pointer-down and pointer-up reach
      // the same element, even when counts, titles or selection have changed.
      if (list.children[index] !== row.element) list.insertBefore(row.element, list.children[index] ?? null);
    }
  }

  private createSessionRow(summary: SessionSummary, trashed: boolean): SessionListRow {
    const container = document.createElement("div");
    container.className = "ink-session-row";
    const button = document.createElement("button");
    button.type = "button";
    button.className = "ink-session-item";
    const title = document.createElement("strong");
    const detail = document.createElement("span");
    const context = document.createElement("span");
    context.className = "ink-session-context";
    context.hidden = true;
    button.append(title, context, detail);
    const action = document.createElement("button");
    action.type = "button";
    action.className = "ink-session-action";
    const row = { element: container, button, action, title, detail, context, summary, trashed };
    button.addEventListener("click", () => void (row.trashed ? this.openTrashed(row.summary) : this.openDocument(row.summary)));
    action.addEventListener("click", () => void (row.trashed
      ? this.restoreDocument(row.summary.document_id, row.summary.lifecycle_revision ?? 0)
      : this.trashDocument(row.summary)));
    container.append(button, action);
    return row;
  }

  private renderEmpty(): void {
    const empty = !this.documentState;
    element(this.host, "#ink-empty-state").hidden = !empty;
    element(this.host, "#desktop-ink-board").hidden = empty;
    if (!empty) return;
    element(this.host, "#ink-document-heading").textContent = "未打开手稿";
    element(this.host, "#ink-mode-badge").textContent = "未打开";
    element(this.host, "#ink-editability-badge").textContent = "—";
    element(this.host, "#ink-save-badge").textContent = "—";
    const title = element<HTMLInputElement>(this.host, "#desktop-ink-title");
    title.value = ""; title.readOnly = true;
    for (const selector of ["#ink-lan", "#ink-save-now", "#ink-snapshot", "#desktop-ink-export-json", "#desktop-ink-export-png"]) element<HTMLButtonElement>(this.host, selector).disabled = true;
    element(this.host, "#ink-trash-banner").hidden = true;
    element(this.host, "#ink-snapshot-list").replaceChildren();
    element(this.host, "#desktop-ink-status").textContent = this.sessionSummaries.length ? "请选择一个手稿，或新建手稿。" : "还没有手稿。点击“新建手稿”开始。";
  }

  /** Clears the open document, e.g. after it moved to the trash. */
  private unmountDocument(): void {
    this.navigationRevision++;
    this.board?.finish();
    this.board?.dispose();
    this.stickerLayer?.dispose();
    this.stickerLayer = undefined;
    this.board = undefined;
    this.gestureActive = false;
    this.lassoMenu?.hide();
    this.piDock?.setReceiving(false);
    this.evidencePanel?.dispose();
    this.evidencePanel = undefined;
    element(this.host, "#desktop-ink-evidence").hidden = true;
    this.documentState = undefined;
    this.currentSession = undefined;
    this.currentSnapshot = undefined;
    this.note = undefined;
    this.trashedView = false;
    this.readOnly = false;
    this.mirrorMode = false;
    this.writerView = undefined;
    this.noteLinks = [];
    this.anchoredInquiries = [];
    this.linksRevision++;
    this.studyAssets = [];
    this.studyAssetsRevision++;
    this.renderLinks();
    this.renderStudyAssetsDrawer();
    this.renderEmpty();
  }

  /** N2 note-page links (§6.2): primary first, then by creation. Hidden for
   * historical snapshots; read-only in the trash (trashed notes reject every
   * link operation). */
  private async refreshLinks(): Promise<void> {
    const documentId = this.documentState?.document_id;
    const revision = ++this.linksRevision;
    if (!documentId || this.currentSnapshot) {
      this.noteLinks = [];
      this.anchoredInquiries = [];
      this.renderLinks();
      return;
    }
    const [linksResult, inquiriesResult] = await Promise.allSettled([
      listInkNoteLinks(documentId),
      listInquiries(null),
    ]);
    if (revision !== this.linksRevision || this.documentState?.document_id !== documentId) return;
    this.noteLinks = linksResult.status === "fulfilled"
      ? linksResult.value.filter(link => link.state === "active")
      : [];
    this.anchoredInquiries = inquiriesResult.status === "fulfilled"
      ? inquiriesResult.value.inquiries.filter(inq =>
        inq.anchors.some(a => a.kind === "ink_note" && a.document_id === documentId))
      : [];
    this.renderLinks();
    void this.refreshStudyAssets();
  }

  private async refreshStudyAssets(): Promise<void> {
    const documentId = this.documentState?.document_id;
    const rev = ++this.studyAssetsRevision;
    if (!documentId || this.currentSnapshot) {
      this.studyAssets = [];
      this.renderStudyAssetsDrawer();
      this.syncStudyStickers();
      return;
    }
    try {
      const items = await listHostStudyAssets("ink_note", documentId);
      if (rev !== this.studyAssetsRevision || this.documentState?.document_id !== documentId) return;
      this.studyAssets = items;
    } catch {
      if (rev !== this.studyAssetsRevision) return;
      this.studyAssets = [];
    }
    this.renderStudyAssetsDrawer();
    this.syncStudyStickers();
  }

  private setFocusCanvasMode(enabled: boolean): void {
    this.focusCanvasMode = enabled;
    const shell = this.host.querySelector<HTMLElement>(".ink-desktop-shell");
    shell?.classList.toggle("is-focus-canvas", enabled);
    const btn = this.host.querySelector<HTMLButtonElement>("#ink-focus-toggle");
    if (btn) {
      btn.setAttribute("aria-pressed", String(enabled));
      btn.textContent = enabled ? t("ink.focus.desktopExit") : t("ink.focus.desktopEnter");
    }
    requestAnimationFrame(() => {
      this.board?.refresh();
      this.stickerLayer?.syncViewport();
    });
  }

  private syncStickersToggleButton(): void {
    const btn = this.host.querySelector<HTMLButtonElement>("#ink-stickers-toggle");
    if (!btn) return;
    const count = this.studyAssets.filter((item) => Boolean(item.link.host_anchor?.canvas_card)).length;
    btn.hidden = count === 0 || !this.documentState || Boolean(this.currentSnapshot);
    btn.setAttribute("aria-pressed", String(!this.stickersHidden));
    btn.textContent = this.stickersHidden
      ? t("studyAssets.sticker.showAll", { count })
      : t("studyAssets.sticker.hideAll");
  }

  private toCanvasStickers(): CanvasStudySticker[] {
    const fallbackPage = this.documentState?.pages[0]?.id ?? this.currentPage;
    return this.studyAssets
      .filter((item) => Boolean(item.link.host_anchor?.canvas_card))
      .map((item) => ({
        linkId: item.link.link_id,
        assetId: item.asset.asset_id,
        kind: item.asset.kind,
        title: item.asset.title,
        summary: item.asset.summary,
        authorAttribution: item.asset.author_attribution,
        markdownCopy: item.asset.markdown_copy,
        readerNote: item.link.reader_note,
        pageId: item.link.host_anchor?.page_id || fallbackPage,
        card: { ...item.link.host_anchor!.canvas_card! },
        source: item.asset.dialogue_source,
        sourceStatus: item.sourceStatus,
      }));
  }

  private syncStudyStickers(): void {
    this.syncStickersToggleButton();
    if (!this.stickerLayer) return;
    this.stickerLayer.setHidden(this.stickersHidden);
    this.stickerLayer.setStickers(this.toCanvasStickers());
    this.stickerLayer.syncViewport();
  }

  private async persistCanvasCard(
    linkId: string,
    pageId: string | null,
    canvasCard: StudyAssetCanvasCard | null,
  ): Promise<void> {
    try {
      await setStudyAssetCanvasCard({
        link_id: linkId,
        page_id: pageId,
        canvas_card: canvasCard,
      });
      if (canvasCard) {
        this.stickersHidden = false;
        this.showToast(t("studyAssets.toast.stickerPinned"), "success");
      } else {
        this.showToast(t("studyAssets.toast.stickerUnpinned"), "success");
      }
      await this.refreshStudyAssets();
    } catch (error) {
      this.showToast(errorText(error), "error");
    }
  }

  /**
   * Batch 4B canvas stickers live in `study_asset_links.host_anchor_json`, never in
   * `InkLabOperation`. Editing/pinning them on Desktop is therefore safe even while
   * the tablet holds the ink stroke lease (`mirrorMode` / `readOnly`), and pushes live
   * to the paired iPad via `Control::StudyCards`. Only trashed notes and frozen
   * historical snapshots disallow sticker edits.
   */
  private canEditCanvasStickers(): boolean {
    return Boolean(this.documentState && !this.trashedView && !this.currentSnapshot);
  }

  private toggleCanvasPin(item: ResolvedStudyAssetLink): void {
    if (!this.canEditCanvasStickers() || !this.board || !this.documentState) return;
    if (item.link.host_anchor?.canvas_card) {
      void this.persistCanvasCard(item.link.link_id, null, null);
      return;
    }
    const view = this.board.viewport();
    const centerWorld = {
      x: (view.width / 2 - view.offsetX) / Math.max(0.05, view.scale),
      y: (view.height / 2 - view.offsetY) / Math.max(0.05, view.scale),
    };
    const existingCount = this.studyAssets.filter(
      (entry) =>
        entry.link.host_anchor?.canvas_card &&
        entry.link.host_anchor?.page_id === this.currentPage,
    ).length;
    const width = DEFAULT_CANVAS_CARD_WIDTH;
    const cascade = (existingCount % 5) * 28;
    void this.persistCanvasCard(item.link.link_id, this.currentPage, {
      x: Math.round((centerWorld.x - width / 2 + cascade) * 10) / 10,
      y: Math.round((centerWorld.y - 110 + cascade) * 10) / 10,
      width,
      height: null,
      collapsed: false,
    });
  }

  private locateStudyAssetSelection(item: ResolvedStudyAssetLink): void {
    const doc = this.documentState;
    const anchor = item.link.host_anchor;
    if (!doc || !anchor?.page_id) return;
    const pageExists = doc.pages.some(p => p.id === anchor.page_id);
    if (!pageExists) {
      this.showToast(t("studyAssets.toast.pageMissing"), "error");
      return;
    }
    if (this.currentPage !== anchor.page_id) {
      this.currentPage = anchor.page_id;
      const select = element<HTMLSelectElement>(this.host, "#desktop-ink-page");
      select.value = anchor.page_id;
      this.board?.fit();
    }
    const visibleIds = new Set(
      projectInk(doc).visible.filter(s => s.page_id === anchor.page_id).map(s => s.id),
    );
    const activeIds = (anchor.stroke_ids ?? []).filter(id => visibleIds.has(id));
    if (activeIds.length > 0 && item.inkAnchorStatus === "selection_active") {
      this.board?.setSelection(activeIds);
      this.selectedStrokeIds = activeIds;
      this.renderSummary();
    } else if (item.inkAnchorStatus === "selection_erased") {
      this.board?.setSelection([]);
      this.showToast(t("studyAssets.toast.selectionErased"), "success");
    }
  }

  private renderStudyAssetsDrawer(): void {
    const toggle = this.host.querySelector<HTMLButtonElement>("#ink-study-assets-toggle");
    const drawer = this.host.querySelector<HTMLElement>("#ink-study-assets-drawer");
    if (!toggle || !drawer) return;
    const doc = this.documentState;
    const available = Boolean(doc && !this.currentSnapshot);
    toggle.hidden = !available;
    toggle.textContent = this.studyAssets.length > 0
      ? t("studyAssets.ink.drawerToggleCount", { count: this.studyAssets.length })
      : t("studyAssets.ink.drawerToggle");
    toggle.setAttribute("aria-expanded", String(available && this.studyAssetsOpen));
    const wasHidden = drawer.hidden;
    drawer.hidden = !(available && this.studyAssetsOpen);
    drawer.closest(".ink-desktop-body")?.classList.toggle("has-study-drawer", !drawer.hidden);
    if (wasHidden !== drawer.hidden) {
      requestAnimationFrame(() => {
        this.board?.refresh();
        this.stickerLayer?.syncViewport();
      });
    }
    if (drawer.hidden || !doc) {
      drawer.replaceChildren();
      return;
    }

    const head = document.createElement("header");
    head.className = "ink-study-assets-head";
    const heading = document.createElement("strong");
    heading.textContent = t("studyAssets.ink.drawerTitle");
    const headBtns = document.createElement("div");
    headBtns.className = "study-asset-modal-actions";
    if (!this.trashedView) {
      const attachBtn = document.createElement("button");
      attachBtn.type = "button";
      attachBtn.className = "secondary-button";
      attachBtn.id = "ink-attach-study-asset";
      attachBtn.textContent = `+ ${t("studyAssets.action.attachLibrary")}`;
      attachBtn.onclick = () => {
        const ctx = this.activeAttachContext();
        openAttachLibraryAssetDialog({
          hostKind: "ink_note",
          hostId: doc.document_id,
          hostLabel: this.note?.title ?? doc.title,
          defaultAnchor: { page_id: this.currentPage || doc.pages[0]?.id || null },
          activeInkSelection: ctx && ctx.selectedStrokeIds.length > 0
            ? {
                pageId: ctx.currentPageId,
                headSeq: ctx.headSeq,
                strokeIds: ctx.selectedStrokeIds,
                bbox: ctx.selectionBbox,
              }
            : null,
          onToast: (message, tone) => this.showToast(message, tone ?? "success"),
          onAttached: () => void this.refreshStudyAssets(),
        });
      };
      headBtns.append(attachBtn);
    }
    const openPiBtn = document.createElement("button");
    openPiBtn.type = "button";
    openPiBtn.className = "secondary-button";
    openPiBtn.textContent = t("studyAssets.action.openPi");
    openPiBtn.onclick = () => eventBus.emit("reopen-sandbox-dialogue", { tab: "dialogue" });
    headBtns.append(openPiBtn);
    head.append(heading, headBtns);

    const subbar = document.createElement("div");
    subbar.className = "ink-study-assets-subbar";
    const filterAll = document.createElement("button");
    filterAll.type = "button";
    filterAll.className = `study-asset-filter-btn${!this.studyAssetsFilterPageOnly ? " is-active" : ""}`;
    filterAll.textContent = t("studyAssets.ink.filterAll");
    filterAll.onclick = () => {
      this.studyAssetsFilterPageOnly = false;
      this.renderStudyAssetsDrawer();
    };
    const filterPage = document.createElement("button");
    filterPage.type = "button";
    filterPage.className = `study-asset-filter-btn${this.studyAssetsFilterPageOnly ? " is-active" : ""}`;
    filterPage.textContent = t("studyAssets.ink.filterCurrentPage");
    filterPage.onclick = () => {
      this.studyAssetsFilterPageOnly = true;
      this.renderStudyAssetsDrawer();
    };
    subbar.append(filterAll, filterPage);

    const list = document.createElement("div");
    list.className = "ink-study-assets-list";
    const visibleItems = this.studyAssetsFilterPageOnly
      ? this.studyAssets.filter(item => item.link.host_anchor?.page_id === this.currentPage)
      : this.studyAssets;

    if (visibleItems.length === 0) {
      const empty = document.createElement("p");
      empty.className = "study-asset-muted";
      empty.textContent = t("studyAssets.ink.empty");
      list.append(empty);
    } else {
      const canPinToCanvas = this.canEditCanvasStickers();
      for (const item of visibleItems) {
        list.append(renderStudyAssetCard({
          item,
          draggableToCanvas: canPinToCanvas,
          onToggleCanvasPin: canPinToCanvas ? (target) => this.toggleCanvasPin(target) : undefined,
          onToast: (message, tone) => this.showToast(message, tone ?? "success"),
          onChanged: () => void this.refreshStudyAssets(),
          onLocateSelection: (target) => this.locateStudyAssetSelection(target),
        }));
      }
    }

    drawer.replaceChildren(head, subbar, list);
  }

  private renderLinks(): void {
    const bar = element(this.host, "#ink-link-bar");
    const documentId = this.documentState?.document_id;
    if (!documentId || this.currentSnapshot) { bar.hidden = true; bar.replaceChildren(); return; }
    const editable = !this.trashedView;
    bar.hidden = false;
    const label = document.createElement("strong");
    label.textContent = "关联";
    const list = document.createElement("ul");
    list.className = "ink-link-list";
    const ordered = [...this.noteLinks].sort((a, b) => Number(b.is_primary) - Number(a.is_primary) || a.created_at - b.created_at);
    for (const link of ordered) {
      const item = document.createElement("li");
      item.className = "ink-link-chip" + (link.is_primary ? " is-primary" : "") + (link.target_status !== "active" ? " is-stale" : "");
      item.dataset.linkId = link.link_id;
      const open = document.createElement("button");
      open.type = "button"; open.className = "link-button";
      open.textContent = link.target_label;
      open.title = "打开关联目标";
      open.disabled = link.target_status === "missing";
      open.onclick = () => openInkLinkTarget(link);
      const meta = document.createElement("span");
      meta.className = "ink-related-meta";
      const status = targetStatusLabel(link.target_status);
      meta.textContent = [link.is_primary ? "主关联" : "", status].filter(Boolean).join(" · ");
      if (!editable) {
        meta.textContent = `${roleLabel(link.role)}${link.is_primary ? " · 主关联" : ""}${status ? ` · ${status}` : ""}`;
        item.append(open, meta);
        list.append(item);
        continue;
      }
      const role = document.createElement("select");
      role.setAttribute("aria-label", "用途");
      for (const option of INK_LINK_ROLES) role.add(new Option(option.label, option.role));
      role.value = link.role;
      role.onchange = () => void this.linkAction(documentId, () =>
        linkInkNote(inkId(), documentId, this.linkTargetRef(link), role.value as InkLinkRole, link.is_primary, link.link_id), "改用途",
        receipt => receipt.merged ? `已合并到已有的「${roleLabel(receipt.link?.role ?? (role.value as InkLinkRole))}」关联${receipt.primary_changed ? "，并设为主关联" : ""}。` : undefined);
      item.append(open, role, meta);
      if (!link.is_primary) {
        const primary = document.createElement("button");
        primary.type = "button"; primary.className = "secondary-button";
        primary.textContent = "设为主关联";
        primary.onclick = () => void this.linkAction(documentId, () => setInkPrimaryLink(inkId(), documentId, link.link_id), "设为主关联");
        item.append(primary);
      }
      const remove = document.createElement("button");
      remove.type = "button"; remove.className = "secondary-button";
      remove.textContent = "解除";
      remove.onclick = () => void this.linkAction(documentId, () => unlinkInkNote(inkId(), documentId, link.link_id), "解除关联");
      item.append(remove);
      list.append(item);
    }
    for (const inq of this.anchoredInquiries) {
      const item = document.createElement("li");
      item.className = "ink-link-chip ink-inquiry-chip";
      item.dataset.inquiryId = inq.inquiry_id;
      const openInq = document.createElement("button");
      openInq.type = "button";
      openInq.className = "link-button";
      const labelText = questionText(inq);
      openInq.textContent = `❓ ${labelText.length > 28 ? `${labelText.slice(0, 28)}…` : labelText}`;
      openInq.title = labelText;
      openInq.onclick = () => {
        eventBus.emit("reopen-sandbox-dialogue", { tab: "inquiries", inquiryId: inq.inquiry_id });
      };
      item.append(openInq);
      if (editable) {
        const unlink = document.createElement("button");
        unlink.type = "button";
        unlink.className = "secondary-button";
        unlink.textContent = t("inquiry.fromInk.unlinkAction");
        unlink.onclick = () => void (async () => {
          unlink.disabled = true;
          try {
            const nextAnchors = inq.anchors.filter(
              a => !(a.kind === "ink_note" && a.document_id === documentId),
            );
            await updateInquiry({ inquiry_id: inq.inquiry_id, anchors: nextAnchors }, null);
            eventBus.emit("inquiries-changed", { source: "ink" });
            this.showToast(t("inquiry.fromInk.unlinkedToast"), "success");
            await this.refreshLinks();
          } catch (error) {
            this.showToast(errorText(error), "error");
            unlink.disabled = false;
          }
        })();
        item.append(unlink);
      }
      list.append(item);
    }
    if (!ordered.length && !this.anchoredInquiries.length) {
      const empty = document.createElement("li");
      empty.className = "ink-related-meta";
      empty.textContent = editable ? "还没有关联。" : "没有关联。";
      list.append(empty);
    }
    bar.replaceChildren(label, list);
    if (editable) {
      const add = document.createElement("button");
      add.type = "button"; add.className = "secondary-button"; add.id = "ink-add-link";
      add.textContent = "添加关联";
      add.onclick = () => {
        const bounds = add.getBoundingClientRect();
        openAddLinkPopover({
          x: bounds.left, y: bounds.bottom + 4, documentId,
          hasPrimary: this.noteLinks.some(link => link.is_primary),
          onLinked: receipt => this.afterLink(documentId, receipt, !receipt.existing ? "已添加关联。" : receipt.primary_changed ? "这条关联已存在，已设为主关联。" : "这条关联已存在。"),
          onInquiryLinked: () => {
            this.showToast(t("inquiry.fromInk.linkedToast"), "success");
            void this.refreshLinks();
          },
        });
      };
      const askInquiry = document.createElement("button");
      askInquiry.type = "button"; askInquiry.className = "secondary-button"; askInquiry.id = "ink-ask-inquiry";
      askInquiry.textContent = `+ ${t("inquiry.fromInk.button")}`;
      askInquiry.title = t("inquiry.fromInk.title");
      askInquiry.onclick = () => {
        const bounds = askInquiry.getBoundingClientRect();
        openAskFromInkPopover({
          x: bounds.left,
          y: bounds.bottom + 4,
          documentId,
          defaultParentId: getLastFocusedInquiryId(),
          onCreated: () => void this.refreshLinks(),
          onChanged: () => void this.refreshLinks(),
          toast: this.showToast,
        });
      };
      bar.append(add, askInquiry);
    }
  }

  /** The stored target as a request target; Markdown keeps its block range. */
  private linkTargetRef(link: InkNoteLink) {
    const target = link.target;
    if (target.kind === "markdown") {
      return { kind: "markdown" as const, artifact_id: target.artifact_id, content_hash: target.content_hash, first_block: target.first_block, last_block: target.last_block };
    }
    return target;
  }

  private async linkAction(documentId: string, action: () => Promise<InkLinkReceipt>, label: string, describe?: (receipt: InkLinkReceipt) => string | undefined): Promise<void> {
    try {
      const receipt = await action();
      this.afterLink(documentId, receipt, describe?.(receipt) ?? `已${label}。`);
    } catch (error) {
      this.status(`${label}失败：` + errorText(error), true);
      void this.refreshLinks();
    }
  }

  private afterLink(documentId: string, receipt: InkLinkReceipt, message: string): void {
    if (receipt.note.document_id === documentId) this.applyNote(receipt.note);
    this.status(message + (receipt.title_changed ? `标题已更新为「${receipt.note.title}」。` : ""), false);
    eventBus.emit("ink-links-changed");
  }

  /** Small in-page dialog; resolves to the chosen id or `null` (Esc). */
  private choose(text: string, choices: DialogChoice[], extra: HTMLElement[] = [], beforeClose?: (choice: string) => boolean): Promise<string | null> {
    this.closeDialog(null);
    const dialog = element(this.host, "#ink-dialog");
    element(this.host, "#ink-dialog-text").textContent = text;
    element(this.host, "#ink-dialog-extra").replaceChildren(...extra);
    const actions = element(this.host, "#ink-dialog-actions");
    actions.replaceChildren();
    for (const choice of choices) {
      const button = document.createElement("button");
      button.type = "button";
      button.className = choice.primary ? "primary-button" : "secondary-button";
      button.textContent = choice.label;
      button.dataset.choice = choice.id;
      button.addEventListener("click", () => this.requestDialogClose(choice.id));
      actions.append(button);
    }
    dialog.hidden = false;
    this.dialogBeforeClose = beforeClose;
    const input = extra.length ? dialog.querySelector<HTMLInputElement>("#ink-dialog-extra input") : null;
    if (input) { input.focus(); input.select(); } else actions.querySelector<HTMLButtonElement>("button")?.focus();
    return new Promise(resolve => { this.dialogResolve = resolve; });
  }

  /** Lets a dialog veto closing (e.g. an invalid snapshot name). */
  private requestDialogClose(value: string): void {
    if (this.dialogBeforeClose && !this.dialogBeforeClose(value)) return;
    this.closeDialog(value);
  }

  private closeDialog(value: string | null): void {
    const resolve = this.dialogResolve;
    this.dialogResolve = undefined;
    this.dialogBeforeClose = undefined;
    element(this.host, "#ink-dialog").hidden = true;
    element(this.host, "#ink-dialog-extra").replaceChildren();
    resolve?.(value);
  }

  /** Name input with optional presets. Resolves to the trimmed name ("" =
   * none) or `null` when cancelled. Nothing is ever named automatically. */
  private async askSnapshotLabel(text: string, initial: string, confirm: string): Promise<string | null> {
    const wrap = document.createElement("div");
    wrap.className = "ink-snapshot-label-field";
    const input = document.createElement("input");
    input.id = "ink-snapshot-label-input";
    input.className = "ink-snapshot-label-input";
    input.type = "text";
    input.value = initial;
    input.placeholder = "可留空";
    input.setAttribute("aria-label", "快照名称");
    input.maxLength = 120;
    const presets = document.createElement("div");
    presets.className = "ink-snapshot-label-presets";
    presets.setAttribute("role", "group");
    presets.setAttribute("aria-label", "常用名称");
    for (const preset of INK_SNAPSHOT_LABEL_PRESETS) {
      const chip = document.createElement("button");
      chip.type = "button";
      chip.className = "ink-snapshot-label-preset";
      chip.textContent = preset;
      chip.addEventListener("click", () => { input.value = preset; error.hidden = true; input.focus(); });
      presets.append(chip);
    }
    const error = document.createElement("p");
    error.className = "ink-snapshot-label-error";
    error.setAttribute("role", "alert");
    error.hidden = true;
    wrap.append(input, presets, error);
    const validate = (choice: string): boolean => {
      if (choice !== "ok") return true;
      try { normalizeInkSnapshotLabel(input.value); error.hidden = true; return true; }
      catch (failure) { error.textContent = errorText(failure); error.hidden = false; input.focus(); return false; }
    };
    input.addEventListener("keydown", event => {
      if (event.key === "Enter" && !event.isComposing) { event.preventDefault(); this.requestDialogClose("ok"); }
    });
    input.addEventListener("input", () => { error.hidden = true; });
    const choice = await this.choose(text, [{ id: "cancel", label: "取消" }, { id: "ok", label: confirm, primary: true }], [wrap], validate);
    if (choice !== "ok") return null;
    return normalizeInkSnapshotLabel(input.value);
  }

  /** Renames a snapshot with optimistic concurrency, like note titles. */
  private async submitSnapshotLabel(snapshotId: string, label: string, expected: number): Promise<StoredInkSnapshotSummary | null> {
    const previous = this.snapshotLabelRequest;
    const request = previous && previous.snapshotId === snapshotId && previous.label === label && previous.expected === expected
      ? previous : { requestId: inkId(), snapshotId, label, expected };
    this.snapshotLabelRequest = request;
    try {
      const receipt = await renameInkSnapshot(request.requestId, snapshotId, label, expected);
      this.snapshotLabelRequest = undefined;
      if (this.currentSnapshot?.snapshot_id === snapshotId) {
        this.currentSnapshot = { ...this.currentSnapshot, label: receipt.snapshot.label ?? null, label_revision: receipt.snapshot.label_revision };
      }
      eventBus.emit("source-map-changed", { reason: "ink-snapshot-label" });
      this.status(label ? `快照名称已更新为「${label}」。` : "已清除快照名称。", false);
      await this.refreshSnapshots();
      return receipt.snapshot;
    } catch (error) {
      this.snapshotLabelRequest = undefined;
      if (errorCode(error) === "snapshot_label_conflict") {
        const details = (error as { details?: Record<string, unknown> }).details ?? {};
        const current = typeof details.current_label === "string" ? details.current_label : "";
        const revision = Number(details.current_label_revision ?? expected);
        const shown = (value: string) => value ? `「${value}」` : "未命名";
        const choice = await this.choose(`快照名称已在别处改为${shown(current)}。要保留哪一个？`, [
          { id: "theirs", label: `保留${shown(current)}` },
          { id: "mine", label: `使用${shown(label)}`, primary: true },
        ]);
        if (choice === "mine") return await this.submitSnapshotLabel(snapshotId, label, revision);
        await this.refreshSnapshots();
        return null;
      }
      this.status("快照命名失败：" + errorText(error), true);
      return null;
    }
  }

  private async renameSnapshotFromList(snapshot: StoredInkSnapshotSummary): Promise<void> {
    const label = await this.askSnapshotLabel(
      `为「第 ${snapshot.through_seq} 步」的快照命名。名称只用于辨认和搜索，不改变快照内容；留空清除名称。`,
      snapshot.label ?? "", "保存名称");
    if (label === null || label === (snapshot.label ?? "")) return;
    await this.submitSnapshotLabel(snapshot.snapshot_id, label, snapshot.label_revision ?? 0);
  }

  /** Applies the server note to the open document, list and header. */
  private applyNote(note: InkNoteState): void {
    let changed = false;
    for (const summary of [...this.sessionSummaries, ...this.trashedSummaries]) {
      if (summary.document_id !== note.document_id) continue;
      changed ||= summary.title !== note.title || summary.lifecycle !== note.lifecycle;
      summary.title = note.title; summary.title_mode = note.title_mode; summary.title_revision = note.title_revision;
      summary.lifecycle = note.lifecycle; summary.lifecycle_revision = note.lifecycle_revision; summary.trashed_at = note.trashed_at;
    }
    if (this.documentState?.document_id === note.document_id) {
      this.note = note;
      this.documentState.title = note.title;
      const title = element<HTMLInputElement>(this.host, "#desktop-ink-title");
      if (document.activeElement !== title) title.value = note.title;
      this.renderViewState();
    }
    this.renderSessionList(this.sessionSummaries);
    if (changed) this.notesChanged();
  }

  /** Map overlay, inspector lists and reader markers filter by lifecycle and
   * show titles, so every successful lifecycle or title write tells them. */
  private notesChanged(): void {
    eventBus.emit("ink-notes-changed");
  }

  private async commitTitle(): Promise<void> {
    const input = element<HTMLInputElement>(this.host, "#desktop-ink-title");
    const note = this.note;
    if (!note || input.readOnly || this.titleBusy || this.documentState?.document_id !== note.document_id) return;
    let requested: string;
    try { requested = normalizeInkTitle(input.value) ?? ""; }
    catch (error) { input.value = note.title; this.status(errorText(error), true); return; }
    if (requested === note.title || (!requested && note.title_mode === "auto")) { input.value = note.title; return; }
    await this.submitRename(note.document_id, requested, note.title_revision);
  }

  private async submitRename(documentId: string, title: string, expected: number): Promise<void> {
    const previous = this.renameRequest;
    const request = previous && previous.documentId === documentId && previous.title === title && previous.expected === expected
      ? previous : { requestId: inkId(), documentId, title, expected };
    this.renameRequest = request;
    this.titleBusy = true;
    try {
      const receipt = await renameInkNote(request.requestId, documentId, title, expected);
      this.renameRequest = undefined;
      this.applyNote(receipt.note);
      // The summary may already show the typed title, so do not rely on
      // applyNote's diff: a committed rename always refreshes the views.
      this.notesChanged();
      this.status(title ? "标题已更新。" : "已恢复自动标题。", false);
    } catch (error) {
      if (errorCode(error) === "title_conflict") {
        this.renameRequest = undefined;
        const details = (error as { details?: Record<string, unknown> }).details ?? {};
        const current = String(details.current_title ?? "");
        const revision = Number(details.current_title_revision ?? expected);
        const choice = await this.choose(`标题已在别处改为「${current}」。要保留哪一个？`, [
          { id: "theirs", label: `保留「${current}」` },
          { id: "mine", label: `使用「${title || "自动标题"}」`, primary: true },
        ]);
        if (choice === "mine") { this.titleBusy = false; await this.submitRename(documentId, title, revision); return; }
        const latest = await getInkNote(documentId).catch(() => null);
        if (latest) { this.applyNote(latest); this.notesChanged(); }
      } else {
        if (this.note) element<HTMLInputElement>(this.host, "#desktop-ink-title").value = this.note.title;
        this.status("改名失败：" + errorText(error), true);
      }
    } finally {
      this.titleBusy = false;
    }
  }

  /** Quarantined writes are still unconfirmed and must also block cleanup. */
  private async unsavedFor(documentId: string): Promise<number> {
    const stored = this.outbox
      ? (await this.outbox.pending(documentId)).length + (await this.outbox.quarantined(documentId)).length
      : 0;
    const buffered = [...this.bufferedOperations.values()].filter(item => item.document_id === documentId).length;
    return stored + buffered;
  }

  /** Every locally held, unconfirmed item of a document (A1). */
  private async unsavedItems(documentId: string): Promise<InkOutboxItem[]> {
    const stored = this.outbox
      ? [...await this.outbox.pending(documentId), ...await this.outbox.quarantined(documentId)]
      : [];
    const buffered = [...this.bufferedOperations.values()].filter(item => item.document_id === documentId);
    const seen = new Set<string>();
    return [...stored, ...buffered].filter(item => !seen.has(item.request_id) && (seen.add(item.request_id), true));
  }

  /**
   * A1 export: the saved document with the unsaved operations chained on top,
   * importable through "导入恢复草稿". When the items do not chain (for example
   * they belong to an older writer epoch), the raw items are exported instead
   * so nothing is lost.
   */
  private async exportUnsaved(documentId: string, items: InkOutboxItem[]): Promise<boolean> {
    let contents: string;
    try {
      const stored = await openInkDocument(documentId);
      if (!stored) throw new Error("missing");
      const recovery = structuredClone(stored.document);
      const ordered = [...items].sort((a, b) => a.operation.seq - b.operation.seq || a.client_seq - b.client_seq);
      let applied = 0;
      for (const item of ordered) {
        if (item.operation.seq !== recovery.operations.length + 1) continue;
        recovery.pages = structuredClone(item.metadata.pages);
        recovery.capture_segments = structuredClone(item.metadata.capture_segments);
        recovery.operations.push(structuredClone(item.operation));
        applied++;
      }
      if (applied !== items.length) throw new Error("unchained");
      parseInkDocument(recovery);
      contents = encodeInk(recovery);
    } catch {
      contents = JSON.stringify({ format: "mathscape-ink-unsaved-operations", version: 1, document_id: documentId, exported_at: new Date().toISOString(), items }, null, 2);
    }
    try {
      const path = await exportInkUnsavedWriting(`mathscape-ink-${documentId}-unsaved.json`, contents);
      if (!path) return false;
      this.status(`未保存的笔迹已导出到 ${path}。`, false);
      return true;
    } catch (error) {
      this.status("导出未保存的笔迹失败：" + errorText(error), true);
      return false;
    }
  }

  /** D6: sync first, report what is affected, then trash and offer undo.
   * A1: unsaved or quarantined writing can be discarded explicitly, after a
   * second confirmation and an optional export. */
  private async trashDocument(summary: SessionSummary): Promise<void> {
    const documentId = summary.document_id;
    if (this.documentState?.document_id === documentId) this.board?.finish();
    let discard: Set<string> | undefined;
    for (;;) {
      await this.flush(undefined, true);
      const unsaved = await this.unsavedItems(documentId);
      if (!unsaved.length) break;
      const choice = await this.choose(`这份手稿还有 ${unsaved.length} 个操作尚未确认保存，暂时不能移到回收站。可以重试保存；也可以放弃这些笔迹后移入回收站。`, [
        { id: "retry", label: "重试保存", primary: true },
        { id: "discard", label: "放弃这些未保存的笔迹并移入回收站" },
        { id: "cancel", label: "取消" },
      ]);
      if (choice === "retry") continue;
      if (choice !== "discard") return;
      for (;;) {
        const second = await this.choose(`确定放弃 ${unsaved.length} 个未保存的操作？放弃后无法从本机恢复。可以先把它们导出到文件。`, [
          { id: "export", label: "导出到文件…" },
          { id: "discard", label: "放弃并移入回收站", primary: true },
          { id: "cancel", label: "取消" },
        ]);
        if (second === "export") { await this.exportUnsaved(documentId, unsaved); continue; }
        if (second !== "discard") return;
        break;
      }
      discard = new Set(unsaved.map(item => item.request_id));
      break;
    }
    let impact;
    try { impact = await getInkTrashImpact(documentId); }
    catch (error) { this.status("读取手稿状态失败：" + errorText(error), true); return; }
    const lines = [`将「${impact.note.title}」移到回收站？`, `${impact.page_count} 页 · ${impact.head_seq} 个已保存操作 · ${impact.snapshot_count} 个快照 · ${impact.evidence_count} 条来源证据。快照和证据仍可查看。`];
    const tablet = impact.remote_session || impact.connected || impact.device_credentials > 0 || impact.pairing_pending;
    if (impact.remote_session || impact.connected) {
      let padPending: number | null = null;
      try { padPending = (await inkLanMirror(documentId, impact.head_seq)).client?.pending_count ?? null; } catch { /* Presence is advisory. */ }
      if (padPending) {
        const choice = await this.choose(`平板上还有 ${padPending} 个操作没有同步到电脑。建议先在平板上点“立即同步”。`, [
          { id: "cancel", label: "先去平板同步", primary: true },
          { id: "force", label: "仍移到回收站（平板保留未同步内容，可导出恢复草稿）" },
        ]);
        if (choice !== "force") return;
      } else if (!impact.connected) {
        lines.push("平板当前离线，可能还有未同步的内容留在平板上。");
      }
    }
    if (tablet) lines.push("平板连接会被关闭；恢复后需要在电脑重新配对才能继续书写。");
    const confirmed = await this.choose(lines.join("\n"), [
      { id: "trash", label: "移到回收站", primary: true },
      { id: "cancel", label: "取消" },
    ]);
    if (confirmed !== "trash") return;
    try {
      if (this.documentState?.document_id === documentId) this.board?.finish();
      await this.enqueueTail;
      // A3: one more flush so writing added while the dialog was open gets a
      // chance to land before the recheck.
      await this.flush(undefined, true);
      if (discard) {
        await this.outbox?.discard(discard);
        for (const requestId of discard) this.bufferedOperations.delete(requestId);
      }
      if (await this.unsavedFor(documentId)) {
        if (discard && this.documentState?.document_id === documentId) {
          const reopened = this.sessionSummaries.find(item => item.document_id === documentId);
          if (reopened) await this.openDocument(reopened);
        }
        this.status("确认期间又有笔迹尚未保存，手稿没有移到回收站。请保存后重试。", true);
        return;
      }
      const receipt = await trashInkNote(inkId(), documentId, impact.note.lifecycle_revision);
      this.notesChanged();
      if (this.documentState?.document_id === documentId) this.unmountDocument();
      await this.refreshDocuments();
      this.showUndo(receipt);
      const quarantined = this.outbox ? (await this.outbox.quarantined(documentId)).length + (await this.outbox.pending(documentId)).length : 0;
      this.status(`已将「${receipt.note.title}」移到回收站。` + (quarantined ? `${quarantined} 个未保存操作保留在本机恢复队列。` : ""), false);
    } catch (error) {
      await this.refreshDocuments();
      // The discarded writing is gone; show the stored state, not the stale board.
      if (discard && this.documentState?.document_id === documentId) {
        const reopened = this.sessionSummaries.find(item => item.document_id === documentId);
        if (reopened) await this.openDocument(reopened);
      }
      this.status("移到回收站失败：" + errorText(error), true);
    }
  }

  private showUndo(receipt: InkNoteReceipt): void {
    const bar = element(this.host, "#ink-undo-bar");
    element(this.host, "#ink-undo-text").textContent = `「${receipt.note.title}」已移到回收站。`;
    bar.hidden = false;
    if (this.undoTimer) clearTimeout(this.undoTimer);
    const hide = () => { bar.hidden = true; this.undoTimer = undefined; };
    this.undoTimer = setTimeout(hide, UNDO_TRASH_MS);
    element<HTMLButtonElement>(this.host, "#ink-undo-trash").onclick = () => {
      hide();
      if (this.undoTimer) clearTimeout(this.undoTimer);
      // Undo is a normal restore (§13.5): sessions and credentials stay closed.
      void this.restoreDocument(receipt.note.document_id, receipt.note.lifecycle_revision, true);
    };
  }

  private async restoreDocument(documentId: string, expectedRevision: number, reopen = false): Promise<void> {
    try {
      const receipt = await restoreInkNote(inkId(), documentId, expectedRevision);
      this.notesChanged();
      const viewing = this.trashedView && this.documentState?.document_id === documentId;
      if (viewing) this.unmountDocument();
      await this.refreshDocuments();
      const summary = this.sessionSummaries.find(item => item.document_id === documentId);
      if (summary && (viewing || reopen || !this.documentState)) { this.listView = "active"; await this.openDocument(summary); }
      this.status(`「${receipt.note.title}」已恢复。` + (receipt.requires_repairing ? "之前连接的平板需要在电脑重新配对后才能继续书写。" : ""), false);
    } catch (error) {
      this.status("恢复手稿失败：" + errorText(error), true);
      await this.refreshDocuments();
    }
  }

  /** D10: never touches the open document, local pending writes or devices. */
  private async cleanBlank(): Promise<void> {
    const candidates: string[] = [];
    for (const summary of this.sessionSummaries) {
      if (summary.document_id === this.documentState?.document_id) continue;
      if (summary.title_mode !== "auto" || summary.head_seq !== 0 || (summary.snapshot_count ?? 0) > 0 || summary.remote_active) continue;
      if (await this.unsavedFor(summary.document_id)) continue;
      candidates.push(summary.document_id);
    }
    if (!candidates.length) { this.status("没有可清理的空白稿。当前打开的手稿、写过内容或改过名的手稿不会被清理。", false); return; }
    const choice = await this.choose(`将 ${candidates.length} 份空白稿移到回收站？当前打开的手稿、有平板连接的手稿不会被清理。`, [
      { id: "clean", label: "移到回收站", primary: true },
      { id: "cancel", label: "取消" },
    ]);
    if (choice !== "clean") return;
    try {
      const receipt = await cleanBlankInkNotes(inkId(), candidates);
      if (receipt.trashed.length) this.notesChanged();
      await this.refreshDocuments();
      this.status(`已将 ${receipt.trashed.length} 份空白稿移到回收站。` + (receipt.skipped.length ? `${receipt.skipped.length} 份因状态变化被跳过。` : ""), false);
    } catch (error) {
      this.status("清理空白稿失败：" + errorText(error), true);
    }
  }

  private async openTrashed(summary: SessionSummary): Promise<void> {
    const revision = ++this.navigationRevision;
    this.board?.finish();
    try {
      await this.flush();
      const stored = await openInkDocument(summary.document_id);
      if (revision !== this.navigationRevision) return;
      if (!stored) throw new Error("手稿不存在或已被移除");
      this.note = stored.note;
      if (stored.note && stored.note.lifecycle !== "trashed") {
        await this.refreshDocuments();
        const active = this.sessionSummaries.find(item => item.document_id === summary.document_id);
        if (active) { await this.openDocument(active); return; }
      }
      this.listView = "trash";
      await this.mountDocument(stored.document, undefined, stored.head_seq, true, undefined, revision, true);
      this.status("这份手稿在回收站中，只能查看；恢复后才能继续书写。", false);
    } catch (error) {
      this.status("打开手稿失败：" + errorText(error), true);
    }
  }

  private async createDocument(): Promise<void> {
    const revision = ++this.navigationRevision;
    this.board?.finish();
    await this.flush();
    this.status("正在创建本地手稿…", false);
    if (!this.pendingCreate) {
      const draft = newDocument();
      draft.title = autoInkTitle(draft.created_at);
      this.pendingCreate = { requestId: inkId(), sessionId: inkId(), document: draft };
    }
    const pending = this.pendingCreate;
    try {
      const receipt = await createInkDocument(structuredClone(pending.document), pending.sessionId, this.writerId, { source: "desktop" }, { requestId: pending.requestId, titleMode: "auto" });
      if (this.pendingCreate === pending) this.pendingCreate = undefined;
      if (revision !== this.navigationRevision) return;
      const documentState = structuredClone(pending.document);
      if (receipt.note) documentState.title = receipt.note.title;
      this.note = receipt.note;
      this.listView = "active";
      await this.mountDocument(documentState, receipt, 0, false, undefined, revision);
      if (revision !== this.navigationRevision) return;
      const paper = preferredPaper();
      if (paper.layout) this.commit({kind:"layout", ...paper.layout});
      else if (paper.dark || paper.adapt) this.commit({ kind: "paper", dark: paper.dark, adapt: paper.adapt });
      this.status("手稿已创建，书写后会自动保存。", false);
      await this.refreshDocuments();
      this.notesChanged();
    } catch (error) {
      // The same request id is reused on the next attempt.
      this.status("创建手稿失败，可重试：" + errorText(error), true);
    }
  }

  private async openDocument(summary: SessionSummary): Promise<void> {
    const revision = ++this.navigationRevision;
    this.board?.finish();
    this.status("正在恢复手稿…", false);
    try {
      await this.flush();
      const stored = await openInkDocument(summary.document_id);
      if (revision !== this.navigationRevision) return;
      if (!stored) throw new Error("手稿不存在或已被移除");
      if (stored.note?.lifecycle === "trashed") { await this.openTrashed(summary); return; }
      this.note = stored.note ?? this.summaryNote(summary, stored.document);
      const mirror=await inkLanMirror(summary.document_id,stored.head_seq);
      if(revision!==this.navigationRevision)return;
      this.writerView=mirror.delta.writer;this.writerPresence={connected:mirror.connected,pending:mirror.client?.pending_count??null};
      if(mirror.delta.writer.remote||mirror.delta.writer.pairing_pending){
        await this.mountDocument(stored.document,mirror.delta.writer.session??undefined,stored.head_seq,true,undefined,revision);
        this.status("电脑显示手稿镜像，平板书写后会自动同步。",false);return;
      }
      const sessions = summary.active_session_id ? [] : await listInkSessions(summary.document_id);
      const sessionId = mirror.delta.writer.session?.session_id ?? sessions.find(session=>session.writer_id===this.writerId&&session.writer_epoch===mirror.delta.writer.writer_epoch)?.session_id ?? inkId();
      const session = await startInkSession(summary.document_id, sessionId, this.writerId, { source: "desktop" });
      if (revision !== this.navigationRevision) return;
      await this.mountDocument(stored.document, session, stored.head_seq, false, undefined, revision);
      this.status("手稿已恢复；新操作会自动进入本地保存队列。", false);
    } catch (error) {
      this.status("恢复手稿失败：" + errorText(error), true);
    }
  }

  /** Fallback note for hosts that predate N1. */
  private summaryNote(summary: SessionSummary, document: InkDocument): InkNoteState {
    return { document_id: summary.document_id, title: document.title, title_mode: summary.title_mode ?? "manual", title_revision: summary.title_revision ?? 0, lifecycle: "active", lifecycle_revision: summary.lifecycle_revision ?? 0, trashed_at: null, last_used_at: summary.last_used_at ?? 0, created_at: document.created_at };
  }

  private async openSnapshot(snapshotId: string): Promise<void> {
    const revision = ++this.navigationRevision;
    try {
      this.board?.finish();
      await this.flush();
      const stored = await openInkSnapshot(snapshotId);
      if (revision !== this.navigationRevision) return;
      if (!stored) throw new Error("快照不存在或已被移除");
      const manifest = parseInkSnapshotManifest(JSON.parse(stored.manifest_json));
      await this.mountDocument(manifest.document, undefined, manifest.through_document_seq, true, stored, revision);
      this.status(`当前正在查看只读历史快照${inkSnapshotLabelText(stored)}。`, false);
    } catch (error) {
      this.status("打开快照失败：" + errorText(error), true);
    }
  }

  private async mountDocument(documentState: InkDocument, session: SessionRecord | undefined, head: number, readOnly = false, snapshot?: StoredInkSnapshot, revision = this.navigationRevision, trashed = false): Promise<void> {
    const localHead = !readOnly && session ? await this.replayPending(documentState, session.session_id, head) : head;
    if (revision !== this.navigationRevision) return;
    this.board?.finish();
    this.board?.dispose();
    this.stickerLayer?.dispose();
    this.stickerLayer = undefined;
    this.gestureActive = false;
    this.lassoMenu?.hide();
    this.piDock?.setReceiving(false);
    this.evidencePanel?.dispose();
    this.evidencePanel = undefined;
    this.selectedStrokeIds = [];
    this.selectionTools.stopCollecting();
    this.documentState = documentState;
    this.currentPage = documentState.pages[0]?.id ?? "";
    this.currentSession = session;
    if(this.writerView?.document_id!==documentState.document_id)this.writerView=undefined;
    this.currentSnapshot = snapshot;
    this.readOnly = readOnly;
    this.trashedView = trashed;
    this.mirrorMode=readOnly&&!snapshot&&!trashed;
    if (this.note?.document_id !== documentState.document_id) this.note = undefined;
    element(this.host, "#ink-empty-state").hidden = true;
    element(this.host, "#desktop-ink-board").hidden = false;
    element(this.host, "#ink-trash-banner").hidden = !trashed;
    for (const selector of ["#desktop-ink-export-json", "#desktop-ink-export-png"]) element<HTMLButtonElement>(this.host, selector).disabled = false;
    element(this.host,"#desktop-ink-follow-label").hidden=!this.mirrorMode;
    this.remotePreview=undefined;
    this.snapshotCount=-1;
    this.setTool(readOnly ? "select" : "pen");
    this.currentSegment = undefined;
    this.logicalHead = localHead;
    this.confirmedHeads.set(documentState.document_id, head);
    this.clipStore.bind(documentState, this.workspaceScope(), () => void this.syncClips(), () => !!this.piDock?.composing());
    if (!trashed) void this.syncClips();
    this.renderSessionList(this.sessionSummaries);
    element<HTMLInputElement>(this.host, "#desktop-ink-title").value = documentState.title;
    this.renderPages();
    this.clipboard.bind(this.workspaceScope());
    this.board = new InkCanvas(element(this.host, "#desktop-ink-board"), {
      document: () => this.documentState!,
      page: () => this.documentState!.pages.find(page => page.id === this.currentPage)!,
      segmentId: () => this.segmentId(),
      clipboard: this.clipboard,
      writable: () => !this.readOnly && !!this.currentSession && !!this.outbox,
      onPaste: strokes => {
        this.panTool = false;
        this.setTool("select");
        this.commit({ kind: "paste", strokes });
      },
      brush: () => this.brush(),
      tool: () => this.tool,
      fingerWriting: () => this.fingerWriting,
      readOnly,
      pan: () => this.panning(),
      externalPreview:()=>this.remotePreview,
      onStroke: stroke => this.commit({ kind: "stroke", stroke }),
      onErase: strokeIds => this.commit({ kind: "erase", stroke_ids: strokeIds }),
      onPartialErase: (sourceStrokeId, fragments) => this.commit(fragments.length ? { kind: "partial_erase", source_stroke_id: sourceStrokeId, fragments } : { kind: "erase", stroke_ids: [sourceStrokeId] }),
      onTransform: (strokeIds, matrix) => this.commit({ kind: "transform", stroke_ids: strokeIds, matrix }),
      onCollect: () => this.selectionTools.collecting && this.stageSelectionToPi(),
      selectionShape: () => this.selectionTools.shape,
      onBandStart: active => this.selectionTools.markStart(active),
      onSelection: ids => { this.selectedStrokeIds = ids; this.selectionMode = "lasso"; this.evidencePanel?.update(); this.lassoMenu?.update(); this.renderSummary(); eventBus.emit("study-shelf-context-changed"); },
      fitButton: element(this.host, "#desktop-ink-fit"),
      onViewportChange: () => { this.lassoMenu?.update(); this.stickerLayer?.syncViewport(); },
      onGestureChange: active => { this.gestureActive = active; this.stickerLayer?.setGestureActive(active); if (active) this.lassoMenu?.hide(); else this.lassoMenu?.update(); },
      drawUnderlay: (ctx, box, paper) => {
        const stickers = this.stickerLayer?.visibleStickersForPage(this.currentPage) ?? [];
        drawStudyStickersOnCanvas(
          ctx,
          stickers,
          box,
          paper,
          (id) => this.stickerLayer?.measuredWorldHeight(id) ?? null,
        );
      },
      onSelectionDragMove: (clientX, clientY) => { const hit = this.piDock?.hitTestDropZone(clientX, clientY) ?? false; this.piDock?.setReceiving(hit); return hit; },
      onSelectionDragDrop: (_ids, clientX, clientY) => { const hit = this.piDock?.hitTestDropZone(clientX, clientY) ?? false; this.piDock?.setReceiving(false); if (!hit) return false; this.stageSelectionToPi(); return true; },
      onSelectionDragCancel: () => { this.piDock?.setReceiving(false); },
      onMessage: message => this.status(message, false),
      onMetrics: metrics => { this.metrics = metrics; this.renderSummary(); },
    });
    this.stickerLayer = new StudyStickerLayer({
      host: element(this.host, "#desktop-ink-board"),
      viewport: () => this.board?.viewport() ?? { scale: 1, offsetX: 0, offsetY: 0, width: 1, height: 1 },
      pageId: () => this.currentPage,
      isDarkPaper: () => Boolean(this.board?.currentPaper().dark),
      readOnly: () => !this.canEditCanvasStickers(),
      canUnpin: true,
      canJumpDialogue: true,
      canReplayVisual: true,
      onUpdatePlacement: (linkId, pageId, card) => {
        void setStudyAssetCanvasCard({ link_id: linkId, page_id: pageId, canvas_card: card })
          .then(() => void this.refreshStudyAssets())
          .catch((error) => this.showToast(errorText(error), "error"));
      },
      onUnpin: (linkId) => void this.persistCanvasCard(linkId, null, null),
      onJumpDialogue: (sticker) => {
        if (!sticker.source) return;
        eventBus.emit("jump-to-dialogue-round", {
          sessionId: sticker.source.session_id,
          threadId: sticker.source.thread_id,
          roundId: sticker.source.round_id,
          sourceStatus: sticker.sourceStatus,
        });
      },
      onReplayVisual: (sticker) => {
        const match = this.studyAssets.find((entry) => entry.link.link_id === sticker.linkId);
        if (!match) return;
        openStudyAssetPreview({
          item: match,
          onToast: (message, tone) => this.showToast(message, tone ?? "success"),
          onChanged: () => void this.refreshStudyAssets(),
        });
      },
      onToast: (message, tone) => this.showToast(message, tone ?? "success"),
    });
    this.piDock?.render();
    this.board.refresh();
    this.syncStudyStickers();
    this.renderStudyAssetsDrawer();
    this.lassoMenu?.update();
    this.renderPanState();
    this.renderSummary();
    this.setReadOnlyControls(readOnly);
    eventBus.emit("study-shelf-context-changed");
    void this.refreshLinks();
    const evidenceHost = element(this.host, "#desktop-ink-evidence");
    evidenceHost.hidden = !snapshot;
    evidenceHost.replaceChildren();
    if (snapshot) this.evidencePanel = new InkEvidencePanel(evidenceHost, snapshot, () => ({ page_id: this.currentPage, stroke_ids: this.selectedStrokeIds, selection_mode: this.selectionMode }), selected => {
      this.board?.resetTransientInteraction();
      this.currentPage = selected.page_id;
      this.renderPages();
      this.board?.fit();
      this.board?.setSelection(selected.stroke_ids);
      this.board?.focusSelection();
      this.selectionMode = selected.selection_mode;
      this.evidencePanel?.update();
    });
    this.renderViewState();
    void this.refreshSnapshots();
    if (!readOnly) {
      this.persistenceState = "saved";
      void this.flush();
    }
  }

  private setReadOnlyControls(readOnly: boolean): void {
    for (const selector of ["#desktop-ink-pen", "#desktop-ink-erase", "#desktop-ink-partial_erase", "#desktop-ink-undo", "#desktop-ink-redo", "#desktop-ink-add-page", "#ink-save-now", "#ink-snapshot"]) {
      element<HTMLButtonElement>(this.host, selector).disabled = readOnly;
    }
    element<HTMLButtonElement>(this.host, "#desktop-ink-select").disabled = false;
    this.palette?.setDisabled(readOnly);
    for (const selector of ["#desktop-ink-width", "#desktop-ink-finger"]) {
      element<HTMLInputElement>(this.host, selector).disabled = readOnly;
    }
    element<HTMLButtonElement>(this.host, "#ink-continue-current").hidden = !this.currentSnapshot;
    element<HTMLButtonElement>(this.host,"#ink-lan").disabled=!!this.currentSnapshot||this.trashedView;
    element<HTMLButtonElement>(this.host,"#ink-snapshot").disabled=!!this.currentSnapshot||this.trashedView;
    element<HTMLButtonElement>(this.host,"#ink-save-now").disabled=readOnly;
    // Renaming is note metadata, so it also works while a tablet holds the lease.
    element<HTMLInputElement>(this.host,"#desktop-ink-title").readOnly=!this.note||!!this.currentSnapshot||this.trashedView;
    element<HTMLButtonElement>(this.host,"#ink-snapshot").textContent=this.mirrorMode?"保存已同步快照":"保存快照";
  }

  private async refreshSnapshots(): Promise<void> {
    const documentId = this.documentState?.document_id;
    if (!documentId) return;
    const revision = ++this.snapshotListRevision;
    const list = element(this.host, "#ink-snapshot-list");
    list.replaceChildren();
    const loading = document.createElement("p");
    loading.textContent = "正在读取历史快照…";
    list.append(loading);
    try {
      const snapshots = await listInkSnapshots(documentId);
      if (revision !== this.snapshotListRevision || this.documentState?.document_id !== documentId) return;
      this.snapshotSummaries = snapshots;
      list.replaceChildren();
      if (!snapshots.length) {
        const empty = document.createElement("p");
        empty.textContent = "还没有历史快照。";
        list.append(empty);
        return;
      }
      for (const snapshot of snapshots) {
        const row = document.createElement("div");
        row.className = "ink-snapshot-row";
        row.dataset.snapshotId = snapshot.snapshot_id;
        const button = document.createElement("button");
        button.type = "button";
        button.className = "ink-session-item";
        button.classList.toggle("is-active", snapshot.snapshot_id === this.currentSnapshot?.snapshot_id);
        button.innerHTML = "<strong></strong><span></span>";
        // N3.0 (M10): a friendly label; the raw head stays in the tooltip.
        // N3d: a name replaces it as the heading; step and time stay visible
        // because names need not be unique.
        const step = "第 " + snapshot.through_seq + " 步";
        button.querySelector("strong")!.textContent = snapshot.label || step;
        button.title = (snapshot.label ? `「${snapshot.label}」 · ` : "") + "快照截止 head " + snapshot.through_seq;
        button.querySelector("span")!.textContent = (snapshot.snapshot_id === this.currentSnapshot?.snapshot_id ? "正在查看 · " : "") + (snapshot.label ? step + " · " : "") + displayTimestamp(snapshot.created_at);
        button.addEventListener("click", () => void this.openSnapshot(snapshot.snapshot_id));
        const rename = document.createElement("button");
        rename.type = "button";
        rename.className = "ink-snapshot-rename";
        rename.textContent = "命名";
        rename.setAttribute("aria-label", `为${snapshot.label ? `「${snapshot.label}」` : step}快照命名`);
        rename.title = "命名或改名（不改变快照内容）";
        rename.disabled = this.trashedView;
        rename.addEventListener("click", () => void this.renameSnapshotFromList(snapshot));
        row.append(button, rename);
        list.append(row);
      }
    } catch (error) {
      if (revision !== this.snapshotListRevision || this.documentState?.document_id !== documentId) return;
      list.replaceChildren();
      this.status("读取历史快照失败：" + errorText(error), true);
    }
  }

  private async replayPending(documentState: InkDocument, sessionId: string, head: number): Promise<number> {
    if (!this.outbox) return head;
    let logicalHead = head;
    const pending = [...await this.outbox.pending(), ...this.bufferedOperations.values()]
      .filter(item => item.document_id === documentState.document_id && item.session_id === sessionId)
      .sort((a, b) => a.client_seq - b.client_seq);
    for (const item of pending) {
      if (item.operation.seq <= head || item.operation.seq !== logicalHead + 1) continue;
      // The queued title is a stale copy; the store's note owns the title (H1).
      documentState.version = item.metadata.version;
      documentState.exported_at = item.metadata.exported_at;
      documentState.pages = structuredClone(item.metadata.pages);
      documentState.capture_segments = structuredClone(item.metadata.capture_segments);
      documentState.operations.push(structuredClone(item.operation));
      parseInkDocument(documentState);
      logicalHead = item.operation.seq;
    }
    return logicalHead;
  }

  private segmentId(): string {
    if (!this.documentState) throw new Error("没有打开手稿");
    if (!this.currentSegment) {
      this.currentSegment = {
        id: inkId(),
        started_at: new Date().toISOString(),
        user_agent: navigator.userAgent,
        secure_context: window.isSecureContext,
        coalesced_events: typeof PointerEvent.prototype.getCoalescedEvents === "function",
        pointer_raw_update: "onpointerrawupdate" in window,
        device_pixel_ratio: window.devicePixelRatio || 1,
        time_origin_ms: performance.timeOrigin,
        pressure_capability: "unknown",
        tilt_capability: "unknown",
      };
      this.documentState.capture_segments.push(this.currentSegment);
    }
    return this.currentSegment.id;
  }

  private brush(): InkBrush {
    return { renderer: "perfect-freehand@1.2.3", color: this.brushColor, width: this.brushWidth, smoothing: 0.35, streamline: 0.15, thinning: 0.4, simulate_pressure: false };
  }

  private commit(command: Parameters<typeof appendInk>[1]): void {
    if (this.readOnly || !this.documentState || !this.currentSession || !this.outbox) return;
    try {
      appendInk(this.documentState, command);
      const operation = this.documentState.operations.at(-1)!;
      const item = inkOutboxItem(this.documentState, operation, inkId(), this.currentSession.session_id, this.currentSession.writer_epoch, this.logicalHead, operation.seq);
      this.logicalHead = operation.seq;
      this.persistenceState = "pending";
      this.pendingCount = Math.max(1, this.logicalHead - (this.confirmedHeads.get(this.documentState.document_id) ?? 0));
      this.renderViewState();
      this.bufferedOperations.set(item.request_id, item);
      this.enqueueTail = this.enqueueTail.then(async () => {
        try { await this.outbox!.enqueue(item); this.bufferedOperations.delete(item.request_id); }
        catch (error) { this.persistenceState = "error"; this.status("本地保存队列失败：" + errorText(error), true); }
      });
      void this.enqueueTail.then(() => this.flush());
      this.board?.refresh();
      this.renderSummary();
    } catch (error) {
      this.status(errorText(error), true);
    }
  }

  private async flush(message?: string, retryBuffered = false): Promise<boolean> {
    if (!this.outbox) return false;
    if ((message || retryBuffered) && this.bufferedOperations.size) {
      for (const item of this.bufferedOperations.values()) {
        this.enqueueTail = this.enqueueTail.then(async () => {
          try { await this.outbox!.enqueue(item); this.bufferedOperations.delete(item.request_id); }
          catch { /* The original item stays available for an explicit retry. */ }
        });
      }
    }
    if (this.activeFlush) return this.activeFlush;
    const task = this.flushAll(message);
    this.activeFlush = task;
    try { return await task; }
    finally { if (this.activeFlush === task) this.activeFlush = undefined; }
  }

  private async flushAll(message?: string): Promise<boolean> {
    if (!this.outbox) return false;
    const documentId = this.documentState?.document_id;
    if (!this.readOnly) { this.persistenceState = "syncing"; this.renderViewState(); }
    try {
      let sent = 0;
      for (;;) {
        await this.enqueueTail;
        if (this.bufferedOperations.size) throw new Error("仍有操作未成功写入本地恢复队列，请重试立即保存。");
        const result = await this.outbox.flush({ submit: async item => {
          const ack = await this.transport.submit(item);
          if (ack.durable && ack.request_id === item.request_id && ack.document_id === item.document_id && ack.seq === item.operation.seq && ack.command_id === item.operation.command_id) {
            this.confirmedHeads.set(ack.document_id, Math.max(this.confirmedHeads.get(ack.document_id) ?? 0, ack.seq));
            const summary = this.sessionSummaries.find(summary => summary.document_id === ack.document_id);
            if (summary) { summary.head_seq = ack.seq; summary.updated_at = new Date().toISOString(); }
          }
          return ack;
        }});
        sent += result.sent;
        await this.enqueueTail;
        if (!(await this.outbox.pending()).length && !this.bufferedOperations.size) break;
      }
      await this.updatePendingState("saved");
      this.renderSessionList(this.sessionSummaries);
      if (!this.readOnly && this.documentState?.document_id === documentId && (sent || message)) this.status(message ?? "桌面已保存所有已完成操作。", false);
      return true;
    } catch (error) {
      // Each document syncs on its own; a failure elsewhere does not mark the
      // open document as failed (§13.7).
      const failures = error instanceof InkOutboxFlushError ? error.failures : [];
      const own = failures.find(failure => failure.document_id === documentId);
      if (failures.length && !own && documentId && !(await this.outbox.pending(documentId)).length && ![...this.bufferedOperations.values()].some(item => item.document_id === documentId)) {
        await this.updatePendingState("saved");
        this.renderSessionList(this.sessionSummaries);
        return true;
      }
      await this.updatePendingState("error");
      if (!this.readOnly && this.documentState?.document_id === documentId) {
        if (own?.quarantined || errorCode(own?.error) === "document_trashed") this.status("这份手稿已移到回收站，未保存的操作保留在本机恢复队列。", true);
        else this.status("保存暂时失败，待处理操作已保留；可稍后重试。" + errorText(own?.error ?? error), true);
      }
      return false;
    }
  }

  private async createSnapshot(): Promise<void> {
    if (!this.documentState || this.currentSnapshot) return;
    this.board?.finish();
    const documentId = this.documentState.document_id;
    const expectedHead = this.logicalHead;
    // Saving the same head yields the same snapshot, so a name typed here
    // names (or renames) that existing snapshot. Say so up front.
    const existing = this.snapshotSummaries.find(item => item.document_id === documentId && item.through_seq === expectedHead);
    const text = existing
      ? `当前进度（第 ${expectedHead} 步）已保存为快照${inkSnapshotLabelText(existing)}。再次保存不会新建快照；填写名称会给这个快照${existing.label ? "改名，留空则保留原名" : "命名"}。`
      : `把当前进度（第 ${expectedHead} 步）保存为只读快照。可以起个名字方便以后辨认和搜索，也可以留空；以后可在“历史快照”里改名。`;
    const label = await this.askSnapshotLabel(text, existing?.label ?? "", "保存");
    if (label === null) return;
    if (this.documentState?.document_id !== documentId || this.currentSnapshot) return;
    const saved = await this.flush();
    if (!saved) return;
    try {
      const snapshot = await createInkSnapshot(inkId(), documentId, expectedHead);
      eventBus.emit("source-map-changed", { reason: "ink-snapshot" });
      this.status("快照已保存：第 " + snapshot.through_seq + " 步" + inkSnapshotLabelText(snapshot) + "。", false);
      await this.refreshSnapshots();
      if (label && label !== (snapshot.label ?? "")) {
        const named = await this.submitSnapshotLabel(snapshot.snapshot_id, label, snapshot.label_revision ?? 0);
        if (named) this.status("快照已保存：第 " + snapshot.through_seq + " 步" + inkSnapshotLabelText(named) + "。", false);
      }
    } catch (error) {
      this.status("保存快照失败：" + errorText(error), true);
    }
  }

  private async continueCurrentDocument(): Promise<void> {
    if (!this.documentState) return;
    const id = this.documentState.document_id;
    const summary = this.sessionSummaries.find(item => item.document_id === id);
    if (summary) { await this.openDocument(summary); return; }
    const trashed = this.trashedSummaries.find(item => item.document_id === id);
    if (trashed) await this.openTrashed(trashed);
    else this.status("当前手稿列表尚未加载完成。", true);
  }

  private async exportJson(): Promise<void> {
    if (!this.documentState) return;
    try {
      const json = encodeInk(this.documentState);
      const suffix = this.readOnly ? `snapshot-head-${this.logicalHead}` : "current";
      const label = this.readOnly ? "历史快照" : "当前手稿";
      const path = await exportInkFile(`mathscape-ink-${this.documentState.document_id}-${suffix}.json`, "json", new TextEncoder().encode(json));
      this.status(path ? `${label} Ink JSON 已保存到 ${path}。` : "已取消导出。", false);
    } catch (error) {
      this.status("Ink JSON 导出失败：" + errorText(error), true);
    }
  }

  private exportPng(): void {
    const board = this.board, page = this.currentPage;
    if (!board || !this.documentState) return;
    chooseExport(isInfinite(this.documentState, page), !!board.selectionCount(), options => {
      if (this.board === board && this.currentPage === page) void this.savePng(options);
    });
  }

  private async savePng(options: ExportOptions): Promise<void> {
    if (!this.board || !this.documentState) return;
    try {
      const canvas = this.board.png(options);
      const blob = await new Promise<Blob | null>(resolve => canvas.toBlob(resolve, "image/png"));
      if (!blob) throw new Error("PNG 生成失败");
      const suffix = this.readOnly ? `snapshot-head-${this.logicalHead}` : "current";
      const path = await exportInkFile(`mathscape-ink-${this.documentState.document_id}-${suffix}.png`, "png", new Uint8Array(await blob.arrayBuffer()));
      this.status(path ? `当前页面 PNG 预览已保存到 ${path}；完整编辑历史请使用 Ink JSON。` : "已取消导出。", false);
    } catch (error) {
      this.status("PNG 导出失败：" + errorText(error), true);
    }
  }

  private addPage(): void {
    if (!this.documentState) return;
    const page: InkPage = { id: inkId(), width: 1200, height: 1600 };
    this.documentState.pages.push(page);
    this.commit({ kind: "page_add", page });
    this.currentPage = page.id;
    this.renderPages();
    this.board?.fit();
  }

  private canDeleteSelection(): boolean {
    return !this.readOnly && this.tool === "select" && Boolean(this.board?.selectionCount());
  }

  private deleteSelection(): void {
    if (!this.canDeleteSelection()) return;
    this.board?.deleteSelection();
    this.renderSummary();
  }

  private initPiWidgets(): void {
    this.selectionTools = new SelectionTools(element<HTMLButtonElement>(this.host, "#desktop-ink-select"), shape => {
      this.board?.resetTransientInteraction();
      this.panTool = false;
      this.setTool("select", shape);
      this.board?.setSelection([]);
      if (shape === "band") this.status(t("ink.pi.bandHint"), false);
    });
    const boardHost = element(this.host, "#desktop-ink-board");
    this.piDock?.dispose();
    this.lassoMenu?.dispose();
    this.piDock = new InkPiDock({
      host: boardHost,
      store: this.clipStore,
      sourceDevice: "desktop",
      idPrefix: "desktop-ink-pi",
      storageKeyPrefix: "mathscape:ink-desktop-pi",
      currentDocumentId: () => this.documentState?.document_id,
      onStageArea: area => this.stageSelectionToPi(area),
      onLocateClip: clip => this.locateClip(clip),
      onSubmit: draft => this.submitToPi(draft),
      onStatus: message => this.status(message, false),
    });
    this.lassoMenu = new InkLassoMenu({
      host: boardHost,
      getAnchorRect: () => this.board?.selectionHostRect(),
      getSelectionCount: () => this.board?.selectionCount() ?? 0,
      isReadOnly: () => this.readOnly,
      isVisible: () => Boolean(this.documentState && this.board && this.tool === "select" && !this.panning() && !this.gestureActive),
      onCopy: cut => this.clipboard.copy(cut),
      isDark: () => !!this.documentState && paperOf(this.documentState).dark,
      getCurrentColor: () => this.brushColor,
      getSendPostureLabel: () => postureLabel(this.piDock?.getPosture() ?? "feynman_align"),
      onStageToPi: () => { this.stageSelectionToPi(); },
      onSendToPi: () => { void this.sendSelectionDirectlyToPi(); },
      onRecolor: color => {
        this.palette?.set(color);
        this.restyleSelection(color);
      },
      onDelete: () => this.deleteSelection(),
    });
    window.addEventListener(LOCALE_CHANGED, () => {
      this.selectionTools.refreshCopy();
      this.lassoMenu?.refreshCopy();
      this.piDock?.refreshCopy();
    });
  }

  private async syncClips(revision?: number): Promise<void> {
    const doc = this.documentState;
    if (!doc || this.trashedView) return;
    const saved = this.confirmedHeads.get(doc.document_id) ?? 0;
    try {
      await this.clipStore.sync(doc, saved, request => safeInvoke<ClipTraySnapshot | null>("sync_ink_clips", {
        documentId: doc.document_id, requestId: request.request_id,
        known: request.known ?? null, edit: request.edit ?? null,
      }), revision);
      if (doc === this.documentState) this.piDock?.setClipStatus(this.clipStore.syncStatus());
    } catch {
      if (doc === this.documentState) this.piDock?.setClipStatus(t("ink.pi.clipSyncError"));
    }
  }

  /** Slice 1b: same backend service as the tablet's `submit_pi_turn`; the reply streams in the 小π dock. */
  private async submitToPi(draft: PiSubmissionDraft): Promise<void> {
    const documentId = this.documentState?.document_id;
    const payload = piTurnPayload(draft, documentId, inkId());
    if (!this.readOnly && !await this.flush()) throw new Error(t("ink.pi.submitNeedSync"));
    if (documentId !== this.documentState?.document_id ||
        (this.mirrorMode && payload.captured_head_seq > this.logicalHead)) throw new Error(t("ink.pi.submitNeedSync"));
    let status: PiTurnStatus;
    try {
      status = await safeInvoke<PiTurnStatus>("submit_pi_ink_turn", { request: { ...payload, document_id: documentId, source_device: "desktop" } });
    } catch (error) {
      const message = (error as { message?: unknown } | null)?.message;
      throw new Error(typeof message === "string" ? message : String(error));
    }
    this.clipStore.markSent(draft.clips.map(clip => clip.clip_id));
    const message = piTurnStateMessage(status);
    this.piDock?.setFeedback(message);
    this.status(message, false);
  }

  private captureSelectionClip(area: ClipArea = "selection"): { clip: InkClip; duplicate: boolean } | undefined {
    if (!this.documentState || !this.board) return undefined;
    const strokes = this.board.clipStrokes(area);
    if (!strokes.length || strokes.length > 5000) {
      const message = t(strokes.length ? "ink.pi.clipLimit" : area === "selection" ? "ink.pi.statusNoSelection" : "ink.pi.emptyArea");
      this.piDock?.setFeedback(message);
      this.status(message, true);
      return undefined;
    }
    const pageIndex = Math.max(1, this.documentState.pages.findIndex(page => page.id === this.currentPage) + 1);
    const clip = buildInkClip({
      paper: paperOf(this.documentState),
      documentId: this.documentState.document_id,
      documentTitle: this.documentState.title,
      pageId: this.currentPage,
      pageIndex,
      capturedHeadSeq: this.documentState.operations.length,
      strokes,
      defaultIndex: this.clipStore.nextIndex(),
    });
    if (!clip) return undefined;
    return this.clipStore.add(clip);
  }

  private stageSelectionToPi(area: ClipArea = "selection"): boolean {
    const added = this.captureSelectionClip(area);
    if (!added) return false;
    this.piDock?.pulseReceived();
    const msg = added.duplicate ? t("ink.pi.statusDuplicate") : t("ink.pi.statusStaged", { count: this.clipStore.count() });
    this.status(msg, false);
    this.piDock?.setFeedback(msg);
    return true;
  }

  private async sendSelectionDirectlyToPi(): Promise<void> {
    const added = this.captureSelectionClip();
    if (!added) return;
    this.piDock?.pulseReceived();
    await this.piDock?.submitDirect(added.clip);
  }

  private locateClip(clip: InkClip): void {
    if (!this.documentState || clip.document_id !== this.documentState.document_id) {
      const msg = t("ink.pi.statusOtherDocLocate", { title: clip.document_title || t("ink.pi.clipOtherDoc") });
      this.piDock?.setFeedback(msg);
      this.status(msg, false);
      return;
    }
    this.panTool = false;
    this.setTool("select");
    if (this.currentPage !== clip.page_id && this.documentState.pages.some(page => page.id === clip.page_id)) {
      this.currentPage = clip.page_id;
      this.renderPages();
      this.board?.fit();
    }
    this.board?.setSelection(clip.stroke_ids);
    this.board?.focusSelection();
    if (!(this.board?.selectionCount() ?? 0)) {
      const msg = t("ink.pi.statusStrokesMissing");
      this.piDock?.setFeedback(msg);
      this.status(msg, false);
    }
    this.board?.refresh();
    this.lassoMenu?.update();
    this.renderSummary();
  }

  private restyleSelection(color = this.brushColor): void {
    if (!this.canDeleteSelection() || !this.documentState) return;
    const ids = this.board?.selectedIds() ?? this.selectedStrokeIds;
    if (!ids.length) return;
    this.commit({ kind: "restyle", stroke_ids: ids, color });
    this.board?.setSelection(ids);
    this.lassoMenu?.update();
    this.renderSummary();
  }

  /** N3a: push the note to every connected tablet; fall back to the QR when offline. */
  private async pushToTablet(documentId: string, allowTransfer = false): Promise<void> {
    if (this.trashedView || this.note?.lifecycle === "trashed") {
      this.status("回收站中的手稿不能推送到平板。", true);
      return;
    }
    this.board?.finish();
    if (!await this.flush()) throw new Error("请先完成本机保存，再推送到平板。");
    const result = await safeInvoke<{
      pushed: boolean; online: number; requires_takeover: boolean; message: string; title?: string;
    }>("push_ink_to_tablet", { documentId, allowTransfer });
    if (result.requires_takeover && !allowTransfer) {
      const choice = await this.choose(result.message, [
        { id: "cancel", label: "取消", primary: true },
        { id: "force", label: "仍然推送（对方未同步内容会被隔离）" },
      ]);
      if (choice !== "force") return;
      return this.pushToTablet(documentId, true);
    }
    if (!result.pushed) {
      this.tabletOnlineCount = 0;
      this.renderPushButtonState();
      this.status(result.message + " 正在打开配对二维码。", false);
      await this.lanPanel?.openWithPairing(documentId, this.documentState?.operations.length ?? 0);
      return;
    }
    this.tabletOnlineCount = Math.max(1, result.online);
    this.renderPushButtonState();
    this.status(result.message, false);
    this.showToast("已推送至在线平板，请在平板上确认切换（无需重新扫码）。", "success");
  }

  private openPaper(): void {
    const doc = this.documentState, page = this.currentPage;
    if (!doc || this.readOnly) return;
    this.board?.resetTransientInteraction();
    const previous = isInfinite(doc, page);
    choosePaper(paperOf(doc), previous, true, (layout, infinite) => {
      if (doc !== this.documentState || page !== this.currentPage || this.readOnly) {
        this.status(t("ink.layout.changed"), true);
        return false;
      }
      if (layout) this.commit({ kind: "layout", ...layout });
      if (previous !== infinite) {
        this.board?.setSelection([]);
        this.commit({ kind: "canvas", page_id: page, infinite });
      }
      return true;
    });
  }

  private setTool(tool: InkTool, shape: SelectionShape = "lasso"): void {
    this.tool = tool;
    this.selectionTools.activate(tool === "select" && !this.panTool, shape);
    for (const value of ["pen", "erase", "partial_erase"] as const) {
      const button = element<HTMLButtonElement>(this.host, "#desktop-ink-" + value);
      button.classList.toggle("is-active", value === tool && !this.panTool);
    }
    this.renderPanState();
    this.renderSummary();
  }

  private panning(): boolean { return this.panTool || this.spaceHeld; }

  private renderPanState(): void {
    const button = this.host.querySelector<HTMLButtonElement>("#desktop-ink-pan");
    if (button) {
      button.classList.toggle("is-active", this.panTool);
      button.setAttribute("aria-pressed", String(this.panTool));
    }
    const board = this.host.querySelector<HTMLElement>("#desktop-ink-board");
    if (board) board.dataset.pan = this.panning() ? (this.spaceHeld ? "space" : "tool") : "off";
    this.board?.refreshCursor();
    this.lassoMenu?.update();
  }

  /**
   * M1 keyboard shortcuts. Ignored while typing (inputs, selects,
   * contenteditable), while a dialog is open, when the workspace is hidden and
   * — in the split view — while the reader pane has focus. Editing shortcuts
   * are disabled on read-only boards (pad mirror, snapshot, trash).
   */
  private onShortcut(event: KeyboardEvent): void {
    if (event.defaultPrevented) return;
    if (!this.shortcutsAllowed(event)) return;
    if (this.clipboard.shortcut(event)) { event.preventDefault(); return; }
    const shortcut = inkShortcut(event);
    if (!shortcut) return;
    if (this.readOnly && EDITING_SHORTCUTS.has(shortcut)) return;
    const board = this.board;
    if (!board) return;
    switch (shortcut) {
      case "undo": case "redo": {
        const target = this.documentState && projectInk(this.documentState)[shortcut].at(-1);
        event.preventDefault();
        if (!target || board.gestureActive()) return;
        this.history(shortcut);
        return;
      }
      case "delete":
        if (!this.canDeleteSelection()) return;
        event.preventDefault();
        this.deleteSelection();
        return;
      case "escape":
        // Cancel a gesture in progress first, then the selection, then the hand tool.
        if (board.cancelGesture()) { event.preventDefault(); this.renderSummary(); return; }
        if (this.tool === "select" && board.selectionCount()) { event.preventDefault(); board.setSelection([]); this.renderSummary(); return; }
        if (this.panTool) { event.preventDefault(); this.panTool = false; this.setTool(this.tool, this.selectionTools.shape); }
        return;
      case "zoom-in": event.preventDefault(); board.zoom(1.3); return;
      case "zoom-out": event.preventDefault(); board.zoom(1 / 1.3); return;
      case "zoom-fit": event.preventDefault(); board.fit(); return;
      case "tool-pan":
        event.preventDefault();
        board.resetTransientInteraction();
        this.panTool = !this.panTool;
        this.setTool(this.tool, this.selectionTools.shape);
        return;
      default: {
        const tool: InkTool = shortcut === "tool-pen" ? "pen" : shortcut === "tool-erase" ? "erase" : shortcut === "tool-partial-erase" ? "partial_erase" : "select";
        event.preventDefault();
        board.resetTransientInteraction();
        this.panTool = false;
        this.setTool(tool);
      }
    }
  }

  private shortcutsAllowed(event: KeyboardEvent): boolean {
    if (document.querySelector(".ink-paper-dialog[open]") || isTypingTarget(event.target) || this.dialogResolve || !this.board || !this.documentState) return false;
    if (!this.host.isConnected || !this.host.getClientRects().length) return false;
    // Another modal (search panel, LAN panel dialogs) or the split reader owns the keys.
    const target = event.target as Element | null;
    if (target && typeof target.closest === "function" && target.closest('[role="dialog"], #ink-split-reader, #ink-lan-panel')) return false;
    if (document.querySelector('#workspace-search:not([hidden])')) return false;
    const inkFocused = (window as unknown as { __mathscapeInkPaneFocused?: () => boolean }).__mathscapeInkPaneFocused;
    return typeof inkFocused !== "function" || inkFocused();
  }

  private spacePanAllowed(event: KeyboardEvent): boolean {
    if (document.querySelector(".ink-paper-dialog[open]") || isTypingTarget(event.target) || this.dialogResolve || !this.board || !this.documentState) return false;
    if (!this.host.isConnected || !this.host.getClientRects().length) return false;
    // N3c: Space in the reader pane scrolls the reader.
    const inkFocused = (window as unknown as { __mathscapeInkPaneFocused?: () => boolean }).__mathscapeInkPaneFocused;
    return typeof inkFocused !== "function" || inkFocused();
  }

  private listExpanded(): boolean {
    return storedListExpanded(this.listMode) ?? this.listMode === "normal";
  }

  private applyListState(): void {
    const panel = this.host.querySelector<HTMLElement>("#ink-session-panel");
    if (!panel) return;
    const expanded = this.listExpanded();
    panel.hidden = !expanded;
    panel.closest(".ink-desktop-body")?.classList.toggle("is-list-collapsed", !expanded);
    const toggle = element<HTMLButtonElement>(this.host, "#ink-list-toggle");
    toggle.setAttribute("aria-expanded", String(expanded));
    toggle.classList.toggle("is-active", expanded);
    element<HTMLButtonElement>(this.host, "#ink-new-document-compact").hidden = expanded;
  }

  /**
   * N3c: the shell switched between the normal and 并排 layouts. Each layout has
   * its own list preference; entering 并排 fits the page to the narrower canvas
   * (later size changes keep the viewed centre, see InkCanvas.resized).
   */
  setSplitMode(split: boolean): void {
    const mode: InkListMode = split ? "split" : "normal";
    if (mode === this.listMode) return;
    this.listMode = mode;
    this.applyListState();
    if (split && this.documentState && !isInfinite(this.documentState, this.currentPage)) requestAnimationFrame(() => this.board?.fit());
  }

  /** Viewport of the open board (tests / diagnostics). */
  viewport(): ReturnType<InkCanvas["viewport"]> | undefined { return this.board?.viewport(); }

  private history(kind: "undo" | "redo"): void {
    if (!this.documentState) return;
    const target = projectInk(this.documentState)[kind].at(-1);
    if (!target) return;
    this.commit({ kind, target_command_id: target });
  }

  private renderPages(): void {
    if (!this.documentState) return;
    const select = element<HTMLSelectElement>(this.host, "#desktop-ink-page");
    select.replaceChildren();
    this.documentState.pages.forEach((page, index) => {
      const option = document.createElement("option");
      option.value = page.id;
      option.textContent = "第 " + (index + 1) + " 页";
      select.append(option);
    });
    select.value = this.currentPage;
  }

  private async refreshTabletPresence(): Promise<void> {
    if (!this.rendered || this.host.hidden) return;
    try {
      const status = await safeInvoke<{ running?: boolean; online_tablets?: number }>("get_ink_lan_status");
      const next = status?.running ? Math.max(0, Number(status.online_tablets ?? 0)) : 0;
      if (next !== this.tabletOnlineCount) {
        this.tabletOnlineCount = next;
        this.renderPushButtonState();
      }
    } catch { /* Optional presence indicator. */ }
  }

  private renderPushButtonState(): void {
    const push = this.host.querySelector<HTMLButtonElement>("#ink-push-tablet");
    if (!push) return;
    const online = this.tabletOnlineCount > 0 || Boolean(this.writerPresence?.connected);
    push.classList.toggle("is-tablet-online", online);
    push.dataset.tabletOnline = online ? "true" : "false";
    push.disabled = this.trashedView || !!this.currentSnapshot || !this.documentState;
    push.title = this.trashedView
      ? "回收站中的手稿不能推送到平板"
      : this.currentSnapshot
        ? "历史快照不能推送到平板"
        : online
          ? (this.mirrorMode
            ? "平板已在线：把这份手稿推送到已连接的平板（若平板正在书写，需确认转交）"
            : "平板已在线：点击把当前手稿直接推送到平板切换，无需重新扫码")
          : "当前无在线平板：点击后将打开配对二维码";
  }

  private renderSummary(): void {
    if (!this.documentState) return;
    this.clipboard.refresh();
    this.palette?.setPaper(paperOf(this.documentState), this.readOnly);
    const projection = this.board?.projection() ?? projectInk(this.documentState);
    element<HTMLButtonElement>(this.host, "#desktop-ink-undo").disabled = this.readOnly || !projection.undo.length;
    element<HTMLButtonElement>(this.host, "#desktop-ink-redo").disabled = this.readOnly || !projection.redo.length;
    this.lassoMenu?.update();
    this.renderPushButtonState();
    element(this.host, "#desktop-ink-summary").textContent = projection.visible.length + " 笔 · " + (projection.pointCount + this.metrics.activePoints) + " 点 · head " + this.logicalHead;
    this.renderViewState();
  }

  private async updatePendingState(preferred: PersistenceState): Promise<void> {
    if (!this.documentState || !this.outbox || this.readOnly) return;
    const documentId = this.documentState.document_id;
    const sessionId = this.currentSession?.session_id;
    const pending = (await this.outbox.pending()).filter(item => item.document_id === documentId && (!sessionId || item.session_id === sessionId));
    if (this.documentState?.document_id !== documentId || this.currentSession?.session_id !== sessionId || this.readOnly) return;
    const buffered = [...this.bufferedOperations.values()].filter(item => item.document_id === documentId).length;
    this.pendingCount = Math.max(pending.length + buffered, this.logicalHead - (this.confirmedHeads.get(documentId) ?? 0));
    this.persistenceState = this.pendingCount ? (preferred === "error" ? "error" : "pending") : "saved";
    this.renderViewState();
  }

  private status(message: string, error: boolean): void {
    element(this.host, "#desktop-ink-status").textContent = message;
    if (error) {
      this.renderViewState();
      this.showToast(message, "error");
    } else {
      const status = element(this.host, "#ink-persistence-status");
      status.textContent = message;
      status.title = message;
    }
  }

  private currentSessionContext(): string {
    if (this.currentSnapshot) return "当前查看 · 历史快照 · 只读";
    if (this.trashedView) return "当前查看 · 回收站 · 只读";
    if (this.mirrorMode) {
      const connection = this.writerView?.pairing_pending ? "等待平板配对" : this.writerPresence?.connected ? "平板已连接" : "平板离线";
      return `当前查看 · ${connection} · 电脑只读`;
    }
    return this.readOnly ? "当前查看 · 只读" : "当前查看 · 可编辑";
  }

  private renderViewState(): void {
    if (!this.documentState) return;
    const heading = element(this.host, "#ink-document-heading");
    heading.textContent = this.documentState.title;
    heading.title = this.documentState.title;
    const currentRow = this.sessionRows.get(this.documentState.document_id);
    if (currentRow) currentRow.context.textContent = this.currentSessionContext();
    const mode = element(this.host, "#ink-mode-badge");
    const editable = element(this.host, "#ink-editability-badge");
    const saved = element(this.host, "#ink-save-badge");
    mode.textContent = this.currentSnapshot ? "历史快照" : this.trashedView ? "回收站" : this.mirrorMode?"平板镜像":"当前手稿";
    mode.className = "ink-state-badge " + (this.currentSnapshot ? "is-snapshot" : "is-current");
    editable.textContent = this.mirrorMode?"电脑只读":this.readOnly ? "只读" : "可编辑";
    editable.className = "ink-state-badge " + (this.readOnly ? "is-readonly" : "is-editable");
    if (this.trashedView) {
      saved.textContent = "已保存 · head " + this.logicalHead;
      saved.className = "ink-state-badge is-snapshot";
    } else if (this.readOnly && this.currentSnapshot) {
      saved.textContent = "截止 head " + this.currentSnapshot.through_seq + " · " + displayTimestamp(this.currentSnapshot.created_at);
      saved.className = "ink-state-badge is-snapshot";
    } else if(this.mirrorMode){
      saved.textContent="电脑已保存 · head "+this.logicalHead;
      saved.className="ink-state-badge is-saved";
    } else {
      const labels: Record<PersistenceState, string> = {
        loading: "正在加载",
        saved: "桌面已保存 · head " + this.logicalHead,
        pending: "待保存 " + this.pendingCount + " 个操作",
        syncing: "保存中…",
        error: "保存失败 · 待处理 " + this.pendingCount,
      };
      saved.textContent = labels[this.persistenceState];
      saved.className = "ink-state-badge " + (this.persistenceState === "saved" ? "is-saved" : this.persistenceState === "error" ? "is-error" : "is-pending");
    }
  }

  /** With `documentId`, a setup hand-off may target a manuscript that is not
   * open for editing; local writes are flushed and the service reads its head. */
  private async preparePad(documentId?:string):Promise<{documentId:string;head:number|null}> {
    if(documentId&&(this.documentState?.document_id!==documentId||this.currentSnapshot)){
      this.board?.finish();if(!await this.flush())throw new Error("请先完成本机保存，再交给平板书写。");
      return {documentId,head:null};
    }
    if(!this.documentState||this.currentSnapshot)throw new Error("请先打开当前可编辑手稿。");
    this.board?.finish();if(!await this.flush())throw new Error("请先完成本机保存，再交给平板书写。");
    return {documentId:this.documentState.document_id,head:this.logicalHead};
  }
  private async importRecovery():Promise<void> {
    try{
      this.board?.finish();await this.flush();
      // An Ink JSON document or the A1 unsaved-operations export; the latter
      // yields one recovery draft per writer queue (rebuilt on its own prefix).
      const result=await safeInvoke<{source:string;sessions:SessionRecord[]}|null>("choose_ink_recovery",{requestId:inkId()});
      const session=result?.sessions[0];
      if(!session)return;
      const stored=await openInkDocument(session.document_id);if(!stored)throw new Error("恢复草稿不存在。");
      this.note=stored.note;this.listView="active";this.navigationRevision++;await this.mountDocument(stored.document,session,stored.head_seq);
      await this.refreshDocuments();
      const count=result.sessions.length;
      this.status(result.source==="unsaved_operations"
        ?`未保存的笔迹已恢复为${count>1?` ${count} 份`:""}独立草稿（按它们写入时的原历史重建），原手稿保持不变。`
        :"恢复文件已导入为独立草稿，原手稿与旧会话保持原有记录。",false);
    }catch(error){this.status("导入恢复草稿失败："+errorText(error),true);}
  }
  private async refreshMirror(force=false):Promise<void> {
    if(!this.documentState||this.currentSnapshot||this.trashedView||this.mirrorPolling)return;
    this.mirrorPolling=true;const id=this.documentState.document_id,revision=this.navigationRevision;
    try {
      const after=Math.min(this.logicalHead,this.confirmedHeads.get(id)??this.logicalHead);
      const mirror=await inkLanMirror(id,after);
      if(this.documentState?.document_id!==id||revision!==this.navigationRevision||this.currentSnapshot)return;
      this.writerView=mirror.delta.writer;this.writerPresence={connected:mirror.connected,pending:mirror.client?.pending_count??null};
      const note=mirror.delta.note;
      if(note&&note.document_id===id&&this.note&&note.title_revision>this.note.title_revision)this.applyNote(note);
      if(mirror.delta.snapshot_count!==this.snapshotCount){this.snapshotCount=mirror.delta.snapshot_count;void this.refreshSnapshots();}
      void this.syncClips(mirror.delta.clip_revision);
      const observe=mirror.delta.writer.remote||mirror.delta.writer.pairing_pending;
      if(!observe){
        if(this.mirrorMode){const summary=this.sessionSummaries.find(item=>item.document_id===id);if(summary)await this.openDocument(summary);}
        return;
      }
      if(!this.mirrorMode){
        const stored=await openInkDocument(id);if(stored&&revision===this.navigationRevision)await this.mountDocument(stored.document,mirror.delta.writer.session??undefined,stored.head_seq,true);
      }else{
        for(const operation of mirror.delta.operations){if(operation.seq>this.documentState!.operations.length){if(operation.seq!==this.documentState!.operations.length+1)throw new Error("镜像历史出现序号缺口，请重新打开手稿。");this.documentState!.operations.push(operation);}}
        Object.assign(this.documentState!,mirror.delta.metadata);
        if(this.note)this.documentState!.title=this.note.title;
        this.logicalHead=this.documentState!.operations.length;this.confirmedHeads.set(id,this.logicalHead);
        if(!this.documentState!.pages.some(page=>page.id===this.currentPage))this.currentPage=this.documentState!.pages[0].id;
        const oldPage=this.currentPage;
        const padPage=mirror.preview?.page_id??mirror.client?.page_id;
        if(this.followPadPage&&padPage&&this.documentState!.pages.some(page=>page.id===padPage))this.currentPage=padPage;
        this.renderPages();this.remotePreview=mirror.preview??undefined;if(this.currentPage!==oldPage)this.board?.fit();else this.board?.refresh();this.renderSummary();
        const summary=this.sessionSummaries.find(item=>item.document_id===id);if(summary){summary.head_seq=mirror.delta.server_head;summary.updated_at=new Date().toISOString();this.renderSessionList(this.sessionSummaries);}
      }
      element<HTMLButtonElement>(this.host,"#ink-snapshot").disabled=this.logicalHead!==mirror.delta.server_head;
      this.status(mirror.delta.writer.pairing_pending?"等待平板扫码。":mirror.connected?`平板已连接，电脑显示镜像；平板待同步 ${mirror.client?.pending_count??0} 个操作。`:"平板暂时离线；已同步笔迹保留，恢复连接后继续同步。",false);
    }catch(error){if(force)this.status(errorText(error),true);}
    finally{this.mirrorPolling=false;}
  }
}
