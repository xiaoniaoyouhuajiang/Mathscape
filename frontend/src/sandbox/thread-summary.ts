import { t } from "../i18n/core";
import type { TranscriptEntry, PendingQuestionView } from "./dialogue";

export interface ThreadRef { thread_id: string; created_at: string }
export type ThreadState = "idle" | "waiting" | "running" | "ink" | "failed" | "stopped" | "unread" | "processing";
export interface ThreadSummary {
  id: string;
  label: string;
  title: string;
  preview: string;
  timestamp: string;
  active: boolean;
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
  const plain = text.slice(0, 1200)
    .replace(/^〔[^〕\n]+〕\s*/u, "")
    .replace(/!\[[^\]]*\]\([^)]*\)/g, " ")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/(?:https?|file):\/\/\S+|(?:^|\s)(?:[a-z]:[\\/]|\/(?:Users|home|Volumes|private|tmp)\/)\S+|\b[\da-f-]{24,}\b/gi, " ")
    .replace(/^[#>\s]+|[*\x60]+/g, "").replace(/\s+/g, " ").trim();
  const chars = Array.from(plain);
  return chars.length > length ? chars.slice(0, length).join("") + "…" : plain;
}

function resultKey(line: TranscriptEntry): string {
  return JSON.stringify([line.round_id ?? "", line.ts, line.role, line.outcome ?? ""]);
}

interface ThreadSource {
  threads: readonly ThreadRef[];
  transcript: readonly TranscriptEntry[];
  questions: readonly PendingQuestionView[];
  active: string;
  running: boolean;
  ink: boolean;
  parsing: boolean;
}

export function summarizeThreads(source: ThreadSource, seen: ReadonlyMap<string,string>): ThreadSummary[] {
  const byId = new Map<string, ThreadSummary>();
  const ensure = (id: string, timestamp = "") => {
    let row = byId.get(id);
    if (!row) {
      row = { id, label: threadLabel(id), title:"", preview:"", timestamp, active:id === source.active,
        waiting:0, state:"idle", unread:false };
      byId.set(id,row);
    }
    return row;
  };
  for (const thread of source.threads) ensure(thread.thread_id, thread.created_at);
  ensure(source.active);
  // Only extract the initial title and last preview. Ignore tool events.
  const last = new Map<string, TranscriptEntry>();
  for (const line of source.transcript) {
    if (line.role === "system" && !line.outcome) continue;
    const row = ensure(line.thread_id ?? "d1");
    if (!row.title && line.role === "user") {
      row.title = excerpt(line.text, 64);
      if (!row.title && line.text.startsWith("〔")) row.title = t("sandbox.threads.fromInk");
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
    row.title ||= row.label;
    row.preview = !line ? t("sandbox.threads.empty") : line.role === "system" ? "" : excerpt(line.text, 105);
    row.unread = !!row.resultKey && seen.get(row.id) !== row.resultKey;
    if (row.waiting) row.state = "waiting";
    else if (row.active && source.running) row.state = source.ink ? "ink" : "running";
    else if (line?.outcome === "failed") row.state = "failed";
    else if (line?.outcome === "cancelled") { row.state = "stopped"; row.unread = false; }
    else if (row.active && source.parsing) row.state = "processing";
    else if (row.unread) row.state = "unread";
  }
  return [...byId.values()].sort((a,b) => (Date.parse(b.timestamp)||0) - (Date.parse(a.timestamp)||0));
}

export function threadMatches(row: ThreadSummary, query: string): boolean {
  const normalize = (s: string) => s.normalize("NFKC").toLowerCase().replace(/\s+/g, "");
  return [row.title,row.label,row.id].some(text => normalize(text).includes(normalize(query)));
}

export function attention(rows: readonly ThreadSummary[]): ThreadSummary | undefined {
  return rows.find(r => r.waiting) ?? rows.find(r => r.state === "failed" && r.unread)
    ?? rows.find(r => r.state === "running" || r.state === "ink")
    ?? rows.find(r => r.unread) ?? rows.find(r => r.state === "processing");
}

export function stateText(row: ThreadSummary): string {
  if (row.state === "idle") return "";
  if (row.state === "waiting") return t("sandbox.threads.waiting", { n: row.waiting });
  return t(`sandbox.threads.${row.state}`);
}

// Persist position markers only. Existing replies on first upgrade form the baseline.
export class ThreadReads {
  readonly seen = new Map<string,string>();
  private key = "";
  private initialized = false;
  bind(workspace: string, session: string): void {
    const key = "mathscape:pi:read:" + JSON.stringify([workspace,session]);
    if (this.key === key) return;
    this.key = key;
    this.seen.clear();
    this.initialized = false;
    try {
      const saved = localStorage.getItem(key);
      if (saved === null) return;
      const data: unknown = JSON.parse(saved);
      if (data && typeof data === "object" && !Array.isArray(data)) {
        for (const [id, value] of Object.entries(data)) if (typeof value === "string") this.seen.set(id,value);
        this.initialized = true;
      }
    } catch { /* Storage is optional. */ }
  }
  baseline(lines: readonly TranscriptEntry[]): void {
    if (this.initialized) return;
    this.initialized = true;
    for (const line of lines) {
      if (line.role === "agent" || (line.role === "system" && line.outcome)) this.seen.set(line.thread_id ?? "d1", resultKey(line));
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
    try { localStorage.setItem(this.key,JSON.stringify(Object.fromEntries(this.seen))); } catch { /* in-memory only */ }
  }
}
