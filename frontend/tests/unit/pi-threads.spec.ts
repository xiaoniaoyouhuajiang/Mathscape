import { describe, expect, it, vi, afterEach } from "vitest";
import { attention, summarizeThreads, threadMatches, ThreadReads } from "../../src/sandbox/thread-summary";
import type { PendingQuestionView, TranscriptEntry } from "../../src/sandbox/dialogue";

const line = (n: number, fields: Partial<TranscriptEntry> = {}): TranscriptEntry => ({
  ts: new Date(1730000000000 + 1000*n).toISOString(), text: "从投影看 Astra", role: "user",
  round_id:"r"+n, ...fields,
});
const base = {
  threads: [{thread_id:"d1", created_at:""}, {thread_id:"d2",created_at:""}],
  active:"d2", running:false, parsing:false, ink:false,
  transcript:[line(1),line(2,{role:"agent",outcome:"completed",text:"**第一步**",round_id:"r1"}),
    line(3,{thread_id:"d2",text:"〔检查〕一个手稿问题"})],
  questions:[] as PendingQuestionView[],
};
const pending: PendingQuestionView = {
  questionId:"question",threadId:"d1",question:"说明理由",roundId:"r1",state:"pending",inkRequested:false,createdAt:"",
};

afterEach(() => vi.unstubAllGlobals());

describe("PI-01 dialogue summaries", () => {
  it("uses legacy d1, stable labels, title-only search and most recent message order", () => {
    const [recent,old] = summarizeThreads(base,new Map());
    expect(recent).toMatchObject({id:"d2",active:true,title:"一个手稿问题"});
    expect(old).toMatchObject({id:"d1",preview:"第一步",unread:true,active:false});
    for (const q of ["D1","对话 １","投影","astra"]) expect(threadMatches(old,q)).toBe(true);
    expect(threadMatches(old,"第一步")).toBe(false);
    const rows = summarizeThreads({...base,running:true},new Map());
    expect(rows.map(r=>r.id)).toEqual([recent.id,old.id]);
    expect(attention(rows)?.id).toBe("d2");
  });

  it("ignores system notes and redacts attachment identifiers, paths and link destinations", () => {
    const text = "阅读 [定义](file:///Users/me/me.md) /Users/me/abc.pdf 0123456789abcdef0123456789abcdef";
    const [row] = summarizeThreads({...base,transcript:[line(1,{text}),line(2,{role:"system",text:"debug"})]},new Map());
    expect(row.title).toBe("阅读 定义");
    expect(row.preview).toBe(row.title);
    expect(row.state).toBe("idle");
  });

  it("prioritizes questions over an active round, and distinguishes failure from cancellation", () => {
    const questions = [pending,{...pending,questionId:"old",state:"answered"}];
    const rows = summarizeThreads({...base,running:true,questions},new Map());
    expect(attention(rows)).toMatchObject({id:"d1",state:"waiting",waiting:1});
    for (const outcome of ["failed","cancelled"]) {
      const transcript = [line(1,{role:"system",outcome})];
      const list = summarizeThreads({...base,transcript},new Map());
      expect(list[0].state).toBe(outcome === "failed" ? "failed" : "stopped");
      expect(attention(list)?.id).toBe(outcome === "failed" ? "d1" : undefined);
    }
  });

  it("persists per-workspace read positions without storing message text or merging equal ids", () => {
    const storage = new Map<string,string>();
    vi.stubGlobal("localStorage",{getItem:(k:string)=>storage.get(k)??null,setItem:(k:string,v:string)=>storage.set(k,v)});
    const previous = new ThreadReads();
    previous.bind("/a","workspace");
    previous.baseline(base.transcript);
    expect(attention(summarizeThreads(base,previous.seen))).toBeUndefined();
    const incoming = {...base,transcript:[...base.transcript,line(4,{role:"agent",thread_id:"d2",text:"private proof"})]};
    const fresh = new ThreadReads();
    fresh.bind("/a","workspace"); fresh.baseline(incoming.transcript);
    const unread = attention(summarizeThreads(incoming,fresh.seen))!;
    expect(unread.id).toBe("d2");
    fresh.mark(unread);
    expect(attention(summarizeThreads(incoming,fresh.seen))).toBeUndefined();
    expect([...storage.values()].join()).not.toContain("private proof");
    fresh.bind("/b","workspace");
    expect(fresh.seen.size).toBe(0);
    fresh.bind("/a","other");
    expect(fresh.seen.size).toBe(0);
    fresh.bind("/a","workspace");
    expect(fresh.seen.get("d2")).toBe(unread.resultKey);
  });
});
