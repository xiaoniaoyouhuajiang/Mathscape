import { t } from "../i18n/core";
import type { TranscriptEntry, PendingQuestionView } from "./dialogue";

export interface ThreadRef {
  thread_id: string;
  created_at: string;
  title?: string | null;
  pinned?: boolean;
  archived?: boolean;
  trashed_at?: string | null;
}

export type ThreadState =
  | "idle"
  | "waiting"
  | "running"
  | "ink"
  | "failed"
  | "stopped"
  | "unread"
  | "processing";

export type ThreadScope = "all" | "archived" | "trash";

export interface ThreadSummary {
  id: string;
  label: string;
  title: string;
  customTitle: string;
  autoTitle: string;
  preview: string;
  timestamp: string;
  active: boolean;
  pinned: boolean;
  archived: boolean;
  trashed: boolean;
  trashedAt: string;
  waiting: number;
  state: ThreadState;
  unread: boolean;
  resultKey?: string;
  resultRound?: string;
}

export function threadLabel(id: string): string {
  const n = /^d(\d+)$/.exec(id)?.[1];
  return n ? t("sandbox.threads.number", { n }) : id;
}

function excerpt(text: string, length: number): string {
  const plain = text
    .slice(0, 1200)
    .replace(/^〔[^〕\n]+〕\s*/u, "")
    .replace(/!\[[^\]]*\]\([^)]*\)/g, " ")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(
      /(?:https?|file):\/\/\S+|(?:^|\s)(?:[a-z]:[\\/]|\/(?:Users|home|Volumes|private|tmp)\/)\S+|\b[\da-f-]{24,}\b/gi,
      " ",
    )
    .replace(/^[#>\s]+|[*\x60]+/g, "")
    .replace(/\s+/g, " ")
    .trim();
  const chars = Array.from(plain);
  return chars.length > length ? chars.slice(0, length).join("") + "…" : plain;
}

function resultKey(line: TranscriptEntry): string {
  return JSON.stringify([line.round_id ?? "", line.ts, line.role, line.outcome ?? ""]);
}

export interface ThreadSource {
  threads: readonly ThreadRef[];
  transcript: readonly TranscriptEntry[];
  questions: readonly PendingQuestionView[];
  active: string;
  running: boolean;
  ink: boolean;
  parsing: boolean;
}

export function summarizeThreads(
  source: ThreadSource,
  seen: ReadonlyMap<string, string>,
  customOrder?: readonly string[],
): ThreadSummary[] {
  const byId = new Map<string, ThreadSummary>();
  const order = new Map<string, number>();
  const ensure = (id: string, meta?: ThreadRef): ThreadSummary => {
    let row = byId.get(id);
    if (!row) {
      const customTitle = (meta?.title ?? "").trim();
      const trashedAt = (meta?.trashed_at ?? "").trim();
      row = {
        id,
        label: threadLabel(id),
        title: "",
        customTitle,
        autoTitle: "",
        preview: "",
        timestamp: meta?.created_at ?? "",
        active: id === source.active,
        pinned: Boolean(meta?.pinned) && !trashedAt,
        archived: Boolean(meta?.archived) && !trashedAt,
        trashed: trashedAt.length > 0,
        trashedAt,
        waiting: 0,
        state: "idle",
        unread: false,
      };
      order.set(id, byId.size);
      byId.set(id, row);
    } else if (meta) {
      const customTitle = (meta.title ?? "").trim();
      const trashedAt = (meta.trashed_at ?? "").trim();
      row.customTitle = customTitle;
      row.pinned = Boolean(meta.pinned) && !trashedAt;
      row.archived = Boolean(meta.archived) && !trashedAt;
      row.trashed = trashedAt.length > 0;
      row.trashedAt = trashedAt;
      if (!row.timestamp && meta.created_at) row.timestamp = meta.created_at;
    }
    return row;
  };

  for (const thread of source.threads) ensure(thread.thread_id, thread);
  ensure(source.active);

  const last = new Map<string, TranscriptEntry>();
  for (const line of source.transcript) {
    if (line.role === "system" && !line.outcome) continue;
    const row = ensure(line.thread_id ?? "d1");
    if (!row.autoTitle && line.role === "user") {
      row.autoTitle = excerpt(line.text, 64);
      if (!row.autoTitle && line.text.startsWith("〔")) {
        row.autoTitle = t("sandbox.threads.fromInk");
      }
    }
    if (line.role !== "user") {
      row.resultKey = resultKey(line);
      row.resultRound = line.round_id;
    }
    row.timestamp = line.ts;
    last.set(row.id, line);
  }

  for (const q of source.questions) {
    if (q.state === "pending") ensure(q.threadId || "d1").waiting++;
  }

  for (const row of byId.values()) {
    const line = last.get(row.id);
    row.title = row.customTitle || row.autoTitle || row.label;
    row.preview = !line
      ? t("sandbox.threads.empty")
      : line.role === "system"
        ? ""
        : excerpt(line.text, 105);
    if (row.trashed) {
      row.unread = false;
      row.state = "idle";
      continue;
    }
    row.unread = !!row.resultKey && seen.get(row.id) !== row.resultKey;
    if (row.waiting) row.state = "waiting";
    else if (row.active && source.running) row.state = source.ink ? "ink" : "running";
    else if (line?.outcome === "failed") row.state = "failed";
    else if (line?.outcome === "cancelled") {
      row.state = "stopped";
      row.unread = false;
    } else if (row.active && source.parsing) row.state = "processing";
    else if (row.unread) row.state = "unread";
  }

  const rank = new Map<string, number>();
  if (customOrder) {
    customOrder.forEach((id, idx) => {
      if (!rank.has(id)) rank.set(id, idx);
    });
  }

  return [...byId.values()].sort((a, b) => {
    if (a.trashed !== b.trashed) return a.trashed ? 1 : -1;
    if (!a.trashed && a.pinned !== b.pinned) return a.pinned ? -1 : 1;
    if (!a.trashed && rank.size > 0) {
      const ra = rank.get(a.id);
      const rb = rank.get(b.id);
      if (ra !== undefined && rb !== undefined && ra !== rb) return ra - rb;
      if (ra === undefined && rb !== undefined) return -1;
      if (ra !== undefined && rb === undefined) return 1;
    }
    const ta = Date.parse(a.trashed ? a.trashedAt || a.timestamp : a.timestamp) || 0;
    const tb = Date.parse(b.trashed ? b.trashedAt || b.timestamp : b.timestamp) || 0;
    if (tb !== ta) return tb - ta;
    return (order.get(b.id) ?? 0) - (order.get(a.id) ?? 0);
  });
}

/** Moves `fromId` to `toIndex` within `ids`, returning a fresh ordered array. */
export function reorderThreadIds(
  ids: readonly string[],
  fromId: string,
  toIndex: number,
): string[] {
  const fromIdx = ids.indexOf(fromId);
  if (fromIdx < 0) return [...ids];
  const clamped = Math.max(0, Math.min(toIndex, ids.length - 1));
  if (clamped === fromIdx) return [...ids];
  const next = [...ids];
  next.splice(fromIdx, 1);
  next.splice(clamped, 0, fromId);
  return next;
}

export function threadMatches(row: ThreadSummary, query: string): boolean {
  const norm = (s: string) => s.normalize("NFKC").toLowerCase().replace(/\s+/g, "");
  const needle = norm(query);
  if (!needle) return true;
  return [row.title, row.autoTitle, row.label, row.id].some(
    (text) => text && norm(text).includes(needle),
  );
}

/**
 * Filter rows by scope (`all` / `archived` / `trash`) and search query.
 * In `all` scope, archived conversations stay tucked away by default, but
 * remain discoverable when a non-empty search query matches them; trashed
 * conversations never appear outside `trash` scope.
 */
export function filterThreads(
  rows: readonly ThreadSummary[],
  scope: ThreadScope,
  query: string,
): ThreadSummary[] {
  const hasQuery = query.trim().length > 0;
  return rows.filter((row) => {
    if (scope === "trash") return row.trashed && threadMatches(row, query);
    if (row.trashed) return false;
    if (scope === "archived") return row.archived && threadMatches(row, query);
    if (row.archived && !hasQuery) return false;
    return threadMatches(row, query);
  });
}

export function attention(rows: readonly ThreadSummary[]): ThreadSummary | undefined {
  const live = rows.filter((r) => !r.trashed);
  return (
    live.find((r) => r.waiting > 0) ??
    live.find((r) => r.state === "failed" && r.unread) ??
    live.find((r) => r.state === "running" || r.state === "ink") ??
    live.find((r) => r.unread) ??
    live.find((r) => r.state === "processing")
  );
}

export function stateText(row: ThreadSummary): string {
  if (row.state === "idle") return "";
  if (row.state === "waiting") return t("sandbox.threads.waiting", { n: row.waiting });
  return t(`sandbox.threads.${row.state}`);
}

function scopedStorageKey(kind: string, workspace: string, session: string): string {
  return `mathscape:pi:${kind}:${JSON.stringify([workspace, session])}`;
}

/** Persist read markers only (no message text). Existing replies on first upgrade form the baseline. */
export class ThreadReads {
  readonly seen = new Map<string, string>();
  private key = "";
  private initialized = false;

  bind(workspace: string, session: string): void {
    const key = scopedStorageKey("read", workspace, session);
    if (this.key === key) return;
    this.key = key;
    this.seen.clear();
    this.initialized = false;
    try {
      const saved = localStorage.getItem(key);
      if (saved === null) return;
      const data: unknown = JSON.parse(saved);
      if (data && typeof data === "object" && !Array.isArray(data)) {
        for (const [id, value] of Object.entries(data)) {
          if (typeof value === "string") this.seen.set(id, value);
        }
        this.initialized = true;
      }
    } catch {
      /* Storage is optional. */
    }
  }

  baseline(lines: readonly TranscriptEntry[]): void {
    if (this.initialized) return;
    this.initialized = true;
    for (const line of lines) {
      if (line.role === "agent" || (line.role === "system" && line.outcome)) {
        this.seen.set(line.thread_id ?? "d1", resultKey(line));
      }
    }
    this.persist();
  }

  mark(row: ThreadSummary): void {
    if (!row.resultKey || this.seen.get(row.id) === row.resultKey) return;
    this.seen.set(row.id, row.resultKey);
    this.persist();
  }

  private persist(): void {
    if (!this.key) return;
    try {
      localStorage.setItem(this.key, JSON.stringify(Object.fromEntries(this.seen)));
    } catch {
      /* in-memory only */
    }
  }
}

const MAX_PERSISTED_DRAFT_CHARS = 20_000;

/**
 * Per-thread composer drafts scoped by `[workspace, session]`.
 * Stores the expanded `ChipComposer` text (including canonical `@` cite IDs and
 * quoted question starters) so chips re-materialize cleanly across switches and restarts.
 */
export class ThreadDrafts {
  private readonly drafts = new Map<string, string>();
  private key = "";

  bind(workspace: string, session: string): void {
    const key = scopedStorageKey("draft", workspace, session);
    if (this.key === key) return;
    this.key = key;
    this.drafts.clear();
    try {
      const saved = localStorage.getItem(key);
      if (!saved) return;
      const data: unknown = JSON.parse(saved);
      if (data && typeof data === "object" && !Array.isArray(data)) {
        for (const [id, value] of Object.entries(data)) {
          if (typeof value === "string" && value.length > 0) {
            this.drafts.set(id, value.slice(0, MAX_PERSISTED_DRAFT_CHARS));
          }
        }
      }
    } catch {
      /* Storage is optional. */
    }
  }

  get(threadId: string): string {
    return this.drafts.get(threadId) ?? "";
  }

  set(threadId: string, text: string): void {
    if (!threadId) return;
    const capped = text.slice(0, MAX_PERSISTED_DRAFT_CHARS);
    const prev = this.drafts.get(threadId) ?? "";
    if (capped === prev) return;
    if (capped.length === 0) this.drafts.delete(threadId);
    else this.drafts.set(threadId, capped);
    this.persist();
  }

  clear(threadId: string): void {
    if (!this.drafts.delete(threadId)) return;
    this.persist();
  }

  private persist(): void {
    if (!this.key) return;
    try {
      if (this.drafts.size === 0) localStorage.removeItem(this.key);
      else localStorage.setItem(this.key, JSON.stringify(Object.fromEntries(this.drafts)));
    } catch {
      /* in-memory only */
    }
  }
}

export interface ScrollAnchor {
  /** True when the reader left the thread parked at the bottom. */
  atBottom: boolean;
  /** Index of the top-visible `<li>` row inside `.sandbox-dock-log`. */
  rowIndex: number;
  /** `data-round-id` of that row if present (survives prepends/edits). */
  roundId?: string;
  /** Role class (`role-user` | `role-agent` | `role-system`) to disambiguate user vs agent rows of the same round. */
  roleClass?: string;
  /** Pixel offset from the row's top to the viewport's top edge. */
  offsetPx: number;
}

/**
 * Per-thread reading scroll anchors scoped by `[workspace, session]`.
 * Stores structural indices/offsets only — never message text.
 */
export class ThreadScrolls {
  private readonly anchors = new Map<string, ScrollAnchor>();
  private key = "";

  bind(workspace: string, session: string): void {
    const key = scopedStorageKey("scroll", workspace, session);
    if (this.key === key) return;
    this.key = key;
    this.anchors.clear();
    try {
      const saved = localStorage.getItem(key);
      if (!saved) return;
      const data: unknown = JSON.parse(saved);
      if (data && typeof data === "object" && !Array.isArray(data)) {
        for (const [id, raw] of Object.entries(data)) {
          if (!raw || typeof raw !== "object") continue;
          const obj = raw as Partial<ScrollAnchor>;
          if (typeof obj.atBottom === "boolean" && typeof obj.rowIndex === "number") {
            this.anchors.set(id, {
              atBottom: obj.atBottom,
              rowIndex: Math.max(0, Math.floor(obj.rowIndex)),
              roundId: typeof obj.roundId === "string" && obj.roundId ? obj.roundId : undefined,
              roleClass: typeof obj.roleClass === "string" && obj.roleClass ? obj.roleClass : undefined,
              offsetPx: typeof obj.offsetPx === "number" && Number.isFinite(obj.offsetPx) ? Math.round(obj.offsetPx) : 0,
            });
          }
        }
      }
    } catch {
      /* Storage is optional. */
    }
  }

  get(threadId: string): ScrollAnchor | undefined {
    return this.anchors.get(threadId);
  }

  capture(threadId: string, viewport: HTMLElement): void {
    if (!threadId || viewport.clientHeight <= 0) return;
    const atBottom = viewport.scrollHeight - viewport.scrollTop - viewport.clientHeight < 48;
    const children = Array.from(viewport.children).filter(
      (el): el is HTMLElement => el instanceof HTMLElement && !el.classList.contains("sandbox-empty"),
    );
    if (children.length === 0) return;
    if (atBottom) {
      this.set(threadId, { atBottom: true, rowIndex: Math.max(0, children.length - 1), offsetPx: 0 });
      return;
    }
    const viewTop = viewport.getBoundingClientRect().top;
    let pickedIdx = 0;
    for (let i = 0; i < children.length; i++) {
      if (children[i].getBoundingClientRect().bottom > viewTop + 2) {
        pickedIdx = i;
        break;
      }
    }
    const target = children[pickedIdx];
    const roleClass = ["role-user", "role-agent", "role-system"].find((cls) => target.classList.contains(cls));
    const offsetPx = Math.round(viewTop - target.getBoundingClientRect().top);
    this.set(threadId, {
      atBottom: false,
      rowIndex: pickedIdx,
      roundId: target.dataset.roundId || undefined,
      roleClass,
      offsetPx,
    });
  }

  restore(threadId: string, viewport: HTMLElement): boolean {
    const anchor = this.anchors.get(threadId);
    if (!anchor) return false;
    if (anchor.atBottom) {
      viewport.scrollTop = viewport.scrollHeight;
      return true;
    }
    const children = Array.from(viewport.children).filter(
      (el): el is HTMLElement => el instanceof HTMLElement && !el.classList.contains("sandbox-empty"),
    );
    if (children.length === 0) return false;
    const byRound = anchor.roundId
      ? children.find(
          (el) =>
            el.dataset.roundId === anchor.roundId &&
            (!anchor.roleClass || el.classList.contains(anchor.roleClass)),
        )
      : undefined;
    const target = byRound ?? children[Math.min(anchor.rowIndex, children.length - 1)];
    if (!target) return false;
    const viewTop = viewport.getBoundingClientRect().top;
    const targetTop = target.getBoundingClientRect().top;
    viewport.scrollTop += targetTop - viewTop + anchor.offsetPx;
    return true;
  }

  private set(threadId: string, anchor: ScrollAnchor): void {
    const prev = this.anchors.get(threadId);
    if (
      prev &&
      prev.atBottom === anchor.atBottom &&
      prev.rowIndex === anchor.rowIndex &&
      prev.roundId === anchor.roundId &&
      prev.roleClass === anchor.roleClass &&
      Math.abs(prev.offsetPx - anchor.offsetPx) <= 2
    ) {
      return;
    }
    this.anchors.set(threadId, anchor);
    if (!this.key) return;
    try {
      localStorage.setItem(this.key, JSON.stringify(Object.fromEntries(this.anchors)));
    } catch {
      /* in-memory only */
    }
  }
}

/**
 * Per-session user-dragged conversation order scoped by `[workspace, session]`.
 * Stores thread IDs only — never message text.
 */
export class ThreadOrder {
  private ids: string[] = [];
  private key = "";

  bind(workspace: string, session: string): void {
    const key = scopedStorageKey("order", workspace, session);
    if (this.key === key) return;
    this.key = key;
    this.ids = [];
    try {
      const saved = localStorage.getItem(key);
      if (!saved) return;
      const data: unknown = JSON.parse(saved);
      if (Array.isArray(data)) {
        const seen = new Set<string>();
        for (const raw of data) {
          if (typeof raw === "string" && raw && !seen.has(raw)) {
            seen.add(raw);
            this.ids.push(raw);
          }
        }
      }
    } catch {
      /* Storage is optional. */
    }
  }

  list(): readonly string[] {
    return this.ids;
  }

  /**
   * Merges a newly reordered slice (`orderedGroupIds`) back into the saved
   * order while preserving IDs from other scopes (e.g. archived/pinned).
   */
  applyOrder(allCurrentIds: readonly string[], orderedVisibleIds: readonly string[]): void {
    const visibleSet = new Set(orderedVisibleIds);
    const merged: string[] = [];
    const seen = new Set<string>();
    let visCursor = 0;
    for (const id of allCurrentIds) {
      const pick = visibleSet.has(id) ? orderedVisibleIds[visCursor++] : id;
      if (pick && !seen.has(pick)) {
        seen.add(pick);
        merged.push(pick);
      }
    }
    while (visCursor < orderedVisibleIds.length) {
      const pick = orderedVisibleIds[visCursor++];
      if (pick && !seen.has(pick)) {
        seen.add(pick);
        merged.push(pick);
      }
    }
    this.ids = merged;
    if (!this.key) return;
    try {
      if (this.ids.length === 0) localStorage.removeItem(this.key);
      else localStorage.setItem(this.key, JSON.stringify(this.ids));
    } catch {
      /* in-memory only */
    }
  }
}
