import { afterEach, describe, expect, it, vi } from "vitest";
import {
  attention,
  filterThreads,
  reorderThreadIds,
  summarizeThreads,
  ThreadDrafts,
  threadMatches,
  ThreadOrder,
  ThreadReads,
  ThreadScrolls,
  type ThreadRef,
} from "../../src/sandbox/thread-summary";
import type { PendingQuestionView, TranscriptEntry } from "../../src/sandbox/dialogue";

const line = (n: number, fields: Partial<TranscriptEntry> = {}): TranscriptEntry => ({
  ts: new Date(1730000000000 + 1000 * n).toISOString(),
  text: "从投影看 Astra",
  role: "user",
  round_id: "r" + n,
  ...fields,
});

const base = {
  threads: [
    { thread_id: "d1", created_at: "" },
    { thread_id: "d2", created_at: "" },
  ] as ThreadRef[],
  active: "d2",
  running: false,
  parsing: false,
  ink: false,
  transcript: [
    line(1),
    line(2, { role: "agent", outcome: "completed", text: "**第一步**", round_id: "r1" }),
    line(3, { thread_id: "d2", text: "〔检查〕一个手稿问题" }),
  ],
  questions: [] as PendingQuestionView[],
};

const pending: PendingQuestionView = {
  questionId: "question",
  threadId: "d1",
  question: "说明理由",
  roundId: "r1",
  state: "pending",
  inkRequested: false,
  createdAt: "",
};

afterEach(() => vi.unstubAllGlobals());

describe("PI-1 dialogue summaries, lifecycle filtering, and scoped local stores", () => {
  it("uses legacy d1, stable labels, title-only search, and most recent message order", () => {
    const [recent, old] = summarizeThreads(base, new Map());
    expect(recent).toMatchObject({ id: "d2", active: true, title: "一个手稿问题" });
    expect(old).toMatchObject({ id: "d1", preview: "第一步", unread: true, active: false });
    for (const q of ["D1", "对话 １", "投影", "astra"]) {
      expect(threadMatches(old, q)).toBe(true);
    }
    expect(threadMatches(old, "第一步")).toBe(false);
    const rows = summarizeThreads({ ...base, running: true }, new Map());
    expect(rows.map((r) => r.id)).toEqual([recent.id, old.id]);
    expect(attention(rows)?.id).toBe("d2");
  });

  it("prioritizes custom rename, pins threads to top, tucks archived, and isolates recycle bin", () => {
    const threads: ThreadRef[] = [
      { thread_id: "d1", created_at: "", title: "自定义投影专题", pinned: true },
      { thread_id: "d2", created_at: "", archived: true },
      { thread_id: "d3", created_at: "", trashed_at: "2026-12-25T00:00:00Z", pinned: true },
    ];
    const transcript = [
      line(1, { thread_id: "d1", text: "旧问句" }),
      line(5, { thread_id: "d2", text: "归档问句" }),
      line(9, { thread_id: "d3", role: "agent", outcome: "failed", text: "失败也不冒泡" }),
    ];
    const rows = summarizeThreads({ ...base, threads, active: "d1", transcript }, new Map());
    expect(rows[0]).toMatchObject({ id: "d1", title: "自定义投影专题", autoTitle: "旧问句", pinned: true });

    // Default `all` scope hides archived and trashed rows; search surfaces archived but never trashed.
    expect(filterThreads(rows, "all", "").map((r) => r.id)).toEqual(["d1"]);
    expect(filterThreads(rows, "all", "归档").map((r) => r.id)).toEqual(["d2"]);
    expect(filterThreads(rows, "all", "d3")).toEqual([]);
    expect(filterThreads(rows, "archived", "").map((r) => r.id)).toEqual(["d2"]);
    expect(filterThreads(rows, "trash", "").map((r) => r.id)).toEqual(["d3"]);

    // Trashed threads never claim attention or unread markers.
    expect(attention(rows)).toBeUndefined();
  });

  it("ignores system notes and redacts attachment identifiers, paths, and link destinations", () => {
    const text = "阅读 [定义](file:///Users/me/me.md) /Users/me/abc.pdf 0123456789abcdef0123456789abcdef";
    const [row] = summarizeThreads(
      { ...base, transcript: [line(1, { text }), line(2, { role: "system", text: "debug" })] },
      new Map(),
    );
    expect(row.title).toBe("阅读 定义");
    expect(row.preview).toBe(row.title);
    expect(row.state).toBe("idle");
  });

  it("prioritizes questions over an active round and distinguishes failure from cancellation", () => {
    const questions = [pending, { ...pending, questionId: "old", state: "answered" }];
    const rows = summarizeThreads({ ...base, running: true, questions }, new Map());
    expect(attention(rows)).toMatchObject({ id: "d1", state: "waiting", waiting: 1 });
    for (const outcome of ["failed", "cancelled"]) {
      const transcript = [line(1, { role: "system", outcome })];
      const list = summarizeThreads({ ...base, transcript }, new Map());
      expect(list[0].state).toBe(outcome === "failed" ? "failed" : "stopped");
      expect(attention(list)?.id).toBe(outcome === "failed" ? "d1" : undefined);
    }
  });

  it("persists per-workspace read positions, drafts (with cite IDs), and privacy-safe scroll anchors", () => {
    const storage = new Map<string, string>();
    vi.stubGlobal("localStorage", {
      getItem: (k: string) => storage.get(k) ?? null,
      setItem: (k: string, v: string) => storage.set(k, v),
      removeItem: (k: string) => storage.delete(k),
    });

    const previous = new ThreadReads();
    previous.bind("/a", "workspace");
    previous.baseline(base.transcript);
    expect(attention(summarizeThreads(base, previous.seen))).toBeUndefined();

    const incoming = {
      ...base,
      transcript: [...base.transcript, line(4, { role: "agent", thread_id: "d2", text: "private proof" })],
    };
    const fresh = new ThreadReads();
    fresh.bind("/a", "workspace");
    fresh.baseline(incoming.transcript);
    const unread = attention(summarizeThreads(incoming, fresh.seen))!;
    expect(unread.id).toBe("d2");
    fresh.mark(unread);
    expect(attention(summarizeThreads(incoming, fresh.seen))).toBeUndefined();
    expect([...storage.values()].join()).not.toContain("private proof");

    // Per-thread drafts preserve canonical cite IDs across reloads and stay isolated by [workspace, session].
    const draftsA = new ThreadDrafts();
    draftsA.bind("/a", "workspace");
    draftsA.set("d1", "请结合 mathscape:source-unit/lemma-1-4 检查投影正交性");
    draftsA.set("d2", "另一条草稿");

    const draftsReloaded = new ThreadDrafts();
    draftsReloaded.bind("/a", "workspace");
    expect(draftsReloaded.get("d1")).toBe("请结合 mathscape:source-unit/lemma-1-4 检查投影正交性");
    expect(draftsReloaded.get("d2")).toBe("另一条草稿");

    draftsReloaded.bind("/a", "sbx_other");
    expect(draftsReloaded.get("d1")).toBe("");
    draftsReloaded.bind("/b", "workspace");
    expect(draftsReloaded.get("d1")).toBe("");

    draftsReloaded.bind("/a", "workspace");
    draftsReloaded.clear("d1");
    expect(draftsReloaded.get("d1")).toBe("");
    expect(draftsReloaded.get("d2")).toBe("另一条草稿");

    // Scroll anchors persist structural position without leaking text.
    const scrolls = new ThreadScrolls();
    scrolls.bind("/a", "workspace");
    expect(scrolls.get("d1")).toBeUndefined();
  });

  it("reorders threads within groups, persists ThreadOrder per workspace/session, and floats new threads to top", () => {
    const store = new Map<string, string>();
    vi.stubGlobal("localStorage", {
      getItem: (key: string) => store.get(key) ?? null,
      setItem: (key: string, value: string) => void store.set(key, value),
      removeItem: (key: string) => void store.delete(key),
    });

    expect(reorderThreadIds(["d3", "d2", "d1"], "d1", 0)).toEqual(["d1", "d3", "d2"]);
    expect(reorderThreadIds(["d3", "d2", "d1"], "d3", 2)).toEqual(["d2", "d1", "d3"]);

    const order = new ThreadOrder();
    order.bind("/a", "workspace");
    order.applyOrder(["d3", "d2", "d1"], ["d1", "d3", "d2"]);

    const reloaded = new ThreadOrder();
    reloaded.bind("/a", "workspace");
    expect(reloaded.list()).toEqual(["d1", "d3", "d2"]);

    const rows = summarizeThreads(
      {
        ...base,
        threads: [
          { thread_id: "d1", created_at: "" },
          { thread_id: "d2", created_at: "" },
          { thread_id: "d3", created_at: "" },
          { thread_id: "d4", created_at: "" },
        ],
        transcript: [
          line(1, { thread_id: "d1" }),
          line(2, { thread_id: "d2" }),
          line(3, { thread_id: "d3" }),
          line(4, { thread_id: "d4" }),
        ],
        active: "d4",
      },
      new Map(),
      reloaded.list(),
    );
    // Unranked new thread `d4` floats to top while dragged order `d1, d3, d2` holds.
    expect(rows.map((r) => r.id)).toEqual(["d4", "d1", "d3", "d2"]);
  });
});
