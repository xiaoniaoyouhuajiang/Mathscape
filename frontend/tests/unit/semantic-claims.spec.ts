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

  it("extracts checkable claims for E1 subclasses (mathematical_object, proof, method_pattern)", () => {
    const objClaims = semanticClaims("semantic_entity", {
      semantic_kind: "mathematical_object",
      mathematical_object: {
        canonical_type: { text: "$\\mathbb{N} \\to \\mathbb{Q}$" },
        defining_properties: [{ text: "$a_0 = 1$", evidence_spans: ["s1"] }],
        exclusions: [{ kind: "out_of_scope", case: { text: "$n < 0$" }, reason: "仅定义在自然数上" }],
      },
    }, [anchor("s1", "a_0 = 1")]);
    expect(objClaims.map((c) => c.label)).toEqual(["规范类型 / 域", "定义性质", "排除 · out_of_scope"]);
    expect(objClaims[1].anchors).toHaveLength(1);

    const proofClaims = semanticClaims("semantic_entity", {
      semantic_kind: "proof",
      proof: {
        required_assumptions: [{ text: "形式幂级数环" }],
        outline_steps: [{ step_id: "s1", label: "编码", summary: { text: "设 $A(x)=\\sum a_n x^n$" } }],
      },
    });
    expect(proofClaims.map((c) => c.label)).toEqual(["前提", "步骤 · 编码"]);

    const methodClaims = semanticClaims("semantic_entity", {
      semantic_kind: "method_pattern",
      method_pattern: {
        applicability_guards: [{ guard_id: "g1", label: "常系数", predicate: { text: "有限阶常系数" } }],
        input_contract: { text: "递推与初值" },
        output_contract: { text: "有理母函数" },
        skeleton_steps: [{ step_id: "encode", summary: { text: "乘 $x^n$ 求和" } }],
        trigger_cues: [{ text: "需要将离散和转成移位方程" }],
      },
    });
    expect(methodClaims.map((c) => c.label)).toEqual([
      "守卫 · 常系数", "输入契约", "输出契约", "步骤 · encode", "触发线索",
    ]);
  });

  it("extracts checkable claims for E2 proof-local objects and resolves source_spans", () => {
    const ctxClaims = semanticClaims("proof_context", {
      introduced_assumptions: [
        { assumption_id: "a_ne_0", surface_statement: { text: "$a \\neq 0$", evidence_spans: ["s1"] } },
      ],
    }, [anchor("s1", "a != 0")]);
    expect(ctxClaims.map((c) => c.label)).toEqual(["局部假设 · a_ne_0"]);
    expect(ctxClaims[0].anchors).toHaveLength(1);

    const trClaims = semanticClaims("proof_transition", {
      transition_kind: "apply",
      operator_label: "同除以 a",
      plain_note: "由非零元逆元",
    });
    expect(trClaims).toHaveLength(1);
    expect(trClaims[0].label).toBe("证明步骤 · apply");

    const exprClaims = semanticClaims("expression_candidate", {
      surface_latex: "x = b / a",
      source_spans: ["$new:s2"],
    }, [anchor("s2", "x = b / a")]);
    expect(exprClaims).toHaveLength(1);
    expect(exprClaims[0].text).toBe("$x = b / a$");
    expect(exprClaims[0].anchors).toHaveLength(1);
  });

  it("extracts checkable claims for E3 evidence and theory_adapter objects", () => {
    const evClaims = semanticClaims("evidence", {
      evidence_kind: "counterexample",
      summary: "x = 2 时发散",
      witness_summary: { expected_if_valid: "收敛", actual: "发散" },
      source_spans: ["$new:s1"],
    }, [anchor("s1", "当 |x| < 1 时收敛")]);
    expect(evClaims).toHaveLength(1);
    expect(evClaims[0].label).toBe("证据 · counterexample");
    expect(evClaims[0].text).toContain("发散");
    expect(evClaims[0].anchors).toHaveLength(1);

    const taClaims = semanticClaims("theory_adapter", {
      symbol_map: [{ source_symbol: "g(t)", source_symbol_id: "g_sym", target_expr: { text: "$F(X)$", evidence_spans: ["s1"] } }],
      lost_information: [{ short: "丢弃收敛域", claim: "仅保留形式系数" }],
    }, [anchor("s1", "g(t)")]);
    expect(taClaims.map((c) => c.label)).toEqual([
      "适配器符号 · g(t) (#g_sym)",
      "适配器信息损失 · 丢弃收敛域",
    ]);
    expect(taClaims[0].anchors).toHaveLength(1);
  });

  it("extracts checkable claims for E4 inference, transport, and macro objects", () => {
    const infClaims = semanticClaims("inference", {
      level: "tactic_level",
      operator_label: "分情况汇合",
    });
    expect(infClaims).toHaveLength(1);
    expect(infClaims[0].label).toBe("推理（AND）· tactic_level");

    const trClaims = semanticClaims("transport", {
      forward_map: { text: "$a_n \\mapsto \\sum a_n x^n$", evidence_spans: ["s1"] },
      reverse_map: { text: "$A(x) \\mapsto [x^n]A(x)$" },
      preconditions: [{ guard_id: "same_ring", predicate: { text: "同环" } }],
      lost_information: [{ short: "丢弃收敛", claim: "仅保留形式系数" }],
    }, [anchor("s1", "母函数")]);
    expect(trClaims.map((c) => c.label)).toEqual([
      "运输正向映射",
      "运输反向映射",
      "运输前置守卫 · same_ring",
      "运输信息损失 · 丢弃收敛",
    ]);
    expect(trClaims[0].anchors).toHaveLength(1);

    const macClaims = semanticClaims("macro", {
      contract: { text: "$a_n = c r^n$" },
    });
    expect(macClaims.map((c) => c.label)).toEqual(["宏契约"]);
  });
});
