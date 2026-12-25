import { describe, expect, it } from "vitest";
import { mentionSuggestions, mentionTrigger } from "../../src/sandbox/composer-chips";
import {
  MATH_INTENTS,
  mathSlashCommands,
  slashSuggestions,
  slashTrigger,
  STARTER_INTENTS,
} from "../../src/sandbox/math-intents";
import { formatAnnotationsPrompt } from "../../src/sandbox/proof-annotations";
import { SendQueueModel, type QueueContext } from "../../src/sandbox/send-queue";
import { buildTurnOutline, searchDialogueTurns } from "../../src/sandbox/thread-navigator";
import type { DialogueRow } from "../../src/sandbox/steps";
import type { CiteTarget } from "../../src/sandbox/cite";

describe("PI-3 active learning pure logic", () => {
  it("shares starter intents with slash commands and triggers on ASCII / and full-width ／ only after whitespace", () => {
    expect(STARTER_INTENTS).toEqual(["source", "route", "try", "experiment"]);
    expect(MATH_INTENTS).toHaveLength(7);

    expect(slashTrigger("/反", 2)).toEqual({ start: 0, query: "反" });
    expect(slashTrigger("先看这一步 ／提示", 9)).toEqual({ start: 6, query: "提示" });
    // Fractions, paths, and URLs never trigger the slash palette.
    expect(slashTrigger("3/5", 3)).toBeNull();
    expect(slashTrigger("https://example.com/a", 21)).toBeNull();
    expect(slashTrigger("src/main", 8)).toBeNull();

    const commands = mathSlashCommands();
    expect(slashSuggestions(commands, "反例").map((c) => c.id)).toContain("counterexample");
    expect(slashSuggestions(commands, "ＥＸＰ").map((c) => c.id)[0]).toBe("experiment");
    expect(slashSuggestions(commands, "前置").map((c) => c.id)[0]).toBe("source");
  });

  it("recognizes full-width ＠ and CJK neighbors in mentionTrigger & NFKC queries in mentionSuggestions", () => {
    expect(mentionTrigger("看看＠引理", 5)).toEqual({ start: 2, query: "引理" });
    expect(mentionTrigger("（@正交", 4)).toEqual({ start: 1, query: "正交" });
    expect(mentionTrigger("foo@bar.com", 7)).toBeNull();

    const targets: CiteTarget[] = [
      { nodeId: "u1", domainId: "mathscape:source-unit/" + "a".repeat(64), label: "引理 1.4 正交分解", domainKind: "source_unit" },
      { nodeId: "u2", domainId: "mathscape:source-unit/" + "b".repeat(64), label: "定理 2.1 特征值", domainKind: "source_unit" },
    ];
    const hits = mentionSuggestions(targets, "引理\u3000１．４");
    expect(hits).toHaveLength(1);
    expect(hits[0].label).toContain("引理 1.4");
  });

  it("formats single and multi-excerpt proof annotations with preserved LaTeX and notes", () => {
    const single = formatAnnotationsPrompt([
      { id: "a1", excerpt: "令 $p = (u^T x) u$", note: "为什么要求单位化？" },
    ]);
    expect(single).toBe("> 令 $p = (u^T x) u$\n\n为什么要求单位化？");

    const bundle = formatAnnotationsPrompt([
      { id: "a1", excerpt: "交换极限 $\\lim_{n\\to\\infty} \\int f_n$", note: "这里为什么可以交换极限？" },
      { id: "a2", excerpt: "由紧致性得一致收敛", note: "这个条件在哪里用到了？" },
      { id: "a3", excerpt: "因此 $A = B$", note: "存在另一种证明吗？" },
    ]);
    expect(bundle).toContain("3 处");
    expect(bundle).toContain("1. > 交换极限 $\\lim_{n\\to\\infty} \\int f_n$");
    expect(bundle).toContain("2. > 由紧致性得一致收敛");
    expect(bundle).toContain("3. > 因此 $A = B$");
    expect(bundle).toContain("存在另一种证明吗？");
  });

  it("evaluates SendQueueModel context binding, drift pause, failure pause, and rebind resume", () => {
    const ctxA: QueueContext = {
      sessionId: "workspace",
      threadId: "d1",
      inquiryId: "inq-1",
      inquiryLabel: "正交分解",
    };
    const ctxB: QueueContext = {
      sessionId: "workspace",
      threadId: "d1",
      inquiryId: "inq-2",
      inquiryLabel: "特征值",
    };

    const q = new SendQueueModel();
    const first = q.enqueue("第一条追问", ctxA)!;
    const second = q.enqueue("第二条追问", ctxA)!;
    expect(q.length).toBe(2);
    expect(q.moveUp(second.id)).toBe(true);
    expect(q.list().map((i) => i.id)).toEqual([second.id, first.id]);

    // Still busy -> waits.
    expect(q.evaluateDispatch({ current: ctxA, busy: true })).toEqual({
      action: "wait",
      item: second,
    });

    // Previous turn failed -> pauses with previous_failed.
    expect(q.evaluateDispatch({ current: ctxA, busy: false, previousFailed: true }).reason).toBe(
      "previous_failed",
    );
    q.resume();

    // Pending user.ask -> pauses with pending_question.
    expect(
      q.evaluateDispatch({ current: ctxA, busy: false, hasPendingQuestions: true }).reason,
    ).toBe("pending_question");
    q.resume();

    // Context drifted to inq-2 -> pauses with context_drift.
    expect(q.evaluateDispatch({ current: ctxB, busy: false }).reason).toBe("context_drift");

    // Rebinding head to ctxB allows immediate dispatch.
    q.rebindHead(ctxB);
    expect(q.evaluateDispatch({ current: ctxB, busy: false })).toEqual({
      action: "dispatch",
      item: second,
    });
  });

  it("builds turn outline and searches both raw LaTeX formulas and prose", () => {
    const rows: DialogueRow[] = [
      {
        kind: "line",
        entry: { ts: "2026-12-25T00:00:01Z", role: "user", round_id: "r1", text: "请解释正交投影" },
        process: null,
      },
      {
        kind: "line",
        entry: {
          ts: "2026-12-25T00:00:05Z",
          role: "agent",
          round_id: "r1",
          text: "核心投影公式为：\n\n$$w' = w - \\alpha (u^T w) u$$\n\n注意单位向量约束。",
        },
        process: null,
      },
      {
        kind: "line",
        entry: { ts: "2026-12-25T00:01:01Z", role: "user", round_id: "r2", text: "换个例子再讲讲" },
        process: null,
      },
      {
        kind: "line",
        entry: {
          ts: "2026-12-25T00:01:05Z",
          role: "agent",
          round_id: "r2",
          text: "取二维平面上的基向量。",
        },
        process: null,
      },
    ];

    const outline = buildTurnOutline(rows);
    expect(outline).toHaveLength(2);
    expect(outline[0].title).toBe("请解释正交投影");
    expect(outline[0].hasFormula).toBe(true);
    expect(outline[1].hasFormula).toBe(false);

    const mathHits = searchDialogueTurns(rows, "u^T w");
    expect(mathHits).toHaveLength(1);
    expect(mathHits[0].turnIndex).toBe(1);
    expect(mathHits[0].inFormula).toBe(true);
    expect(mathHits[0].messageKey).toBe("turn:r1");

    const proseHits = searchDialogueTurns(rows, "二维平面");
    expect(proseHits).toHaveLength(1);
    expect(proseHits[0].turnIndex).toBe(2);
    expect(proseHits[0].inFormula).toBe(false);
  });
});
