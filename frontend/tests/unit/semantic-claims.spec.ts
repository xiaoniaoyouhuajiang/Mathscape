import { describe, expect, it } from "vitest";
import { semanticClaims } from "../../src/semantic/claims";
import type { ProposalAnchor } from "../../src/review/proposal-model";

const anchor = (span_ref: string, excerpt: string, span_id: string | null = null): ProposalAnchor => ({
  span_ref, span_id, origin: span_id ? "head" : "new", artifact: "mathscape:artifact/sha256/a", conversion: null,
  range: { start: 0, end: excerpt.length }, block_ids: [], page: null, granularity: "inline", excerpt, verified: true, compiled: true,
});

describe("semantic claims (逐条对照)", () => {
  // Regression: sandbox change set a8cdc8 (定理 8). The procedural "branch"
  // sits next to the remark it cites, so a reader sees it is not in 定理 8.
  it("pairs every guard, branch and exclusion of a declaration with its own evidence", () => {
    const claims = semanticClaims("semantic_entity", {
      semantic_kind: "declaration",
      declaration: {
        assumptions: [{ text: "$c_k \\neq 0$", evidence_spans: ["$new:s.theorem8"] }],
        guards: [
          { guard_id: "homogeneous", label: "齐次分支", predicate: { text: "没有自由项", evidence_spans: ["$new:s.homogeneous"] } },
        ],
        branches: [
          { branch_id: "ordinary", label: "有理母函数", evidence_spans: ["$new:s.theorem8"],
            assumptions: [{ text: "数列满足关系 (80)。" }],
            conclusion: { text: "$f(x)=P(x)/Q(x)$", evidence_spans: ["$new:s.theorem8"] } },
          { branch_id: "free_term_adjustment", label: "自由项修正",
            conclusion: { text: "定理 8 的分式不能直接使用", evidence_spans: ["$new:s.homogeneous"] } },
        ],
        exclusions: [{ kind: "out_of_scope", reason: "原文限于 (80)", case: { text: "非齐次直接代入" }, evidence_spans: ["$new:s.homogeneous"] }],
      },
    }, [
      anchor("s.theorem8", "**定理 8** 设 k 阶线性循环数列……"),
      anchor("s.homogeneous", "这种递推关系式和(80)的差别……"),
    ]);
    expect(claims.map(claim => claim.label)).toEqual([
      "前提", "守卫 · 齐次分支", "分支 · 有理母函数 · 前提", "分支 · 有理母函数 · 结论",
      "分支 · 自由项修正 · 结论", "排除 · out_of_scope",
    ]);
    // A branch assumption without its own evidence falls back to the branch's.
    expect(claims[2].evidenceRefs).toEqual(["s.theorem8"]);
    const fake = claims[4];
    expect(fake.anchors.map(a => a.excerpt)).toEqual(["这种递推关系式和(80)的差别……"]);
    expect(claims[5].text).toBe("非齐次直接代入\n\n理由：原文限于 (80)");
  });

  // Regression: sandbox change set 8f0c3344 — the problem schema's task and
  // the exercise text it cites are shown side by side, which is enough for a
  // learner to see they are two different exercises.
  it("puts a problem schema task next to the exercise text it cites (existing head span)", () => {
    const head = "mathscape:source-span/ea9a52";
    const claims = semanticClaims("semantic_entity", {
      semantic_kind: "problem_schema",
      problem_schema: { task: { text: "在 100 和 1000000 之间有多少个整数，其数字之和等于 5？", evidence_spans: [head] } },
    }, [anchor("mathscape:source-span/ea9a52", "证明 $1 + \\frac{1}{2} C_n^1 + \\dots = \\frac{2^{n+1}-1}{n+1}$", head)]);
    expect(claims).toHaveLength(1);
    expect(claims[0].label).toBe("任务");
    expect(claims[0].anchors[0].excerpt).toContain("\\frac{2^{n+1}-1}{n+1}");
  });

  it("covers debts and convention cards, and reports claims without evidence", () => {
    expect(semanticClaims("debt", { obligation: "证明 $f_k = F_k$", evidence_spans: ["s1"] }, [anchor("s1", "f_k")])[0].anchors).toHaveLength(1);
    const scope = semanticClaims("dialect_scope", {
      conventions: [{ key: "sequence_index_origin", text: "从 a_0 起编", evidence_spans: ["missing"] }],
      local_symbols: [{ symbol: "f(x)", meaning: "普通母函数" }],
    });
    expect(scope.map(claim => [claim.label, claim.evidenceRefs, claim.anchors.length])).toEqual([
      ["约定 · sequence_index_origin", ["missing"], 0],
      ["符号 · f(x)", [], 0],
    ]);
    expect(semanticClaims("alignment", { relation: "expresses" })).toEqual([]);
  });
});
