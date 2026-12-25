import { describe, expect, it } from "vitest";
import {
  alignStreamCut,
  computeSmoothStep,
  partitionStreamingBlocks,
  protectUnclosedMath,
  splitMarkdownBlocks,
} from "../../src/sandbox/stream-markdown";
import { formatFormulaTex } from "../../src/sandbox/formula-copy";

describe("PI-2 smooth streaming helpers", () => {
  it("alignStreamCut preserves surrogate pairs, TeX/Markdown delimiters, and LaTeX command names", () => {
    // Mathematical double-struck R (U+211D is BMP; use U+1D54D = 𝕄 surrogate pair)
    const withSurrogate = "设 𝕄 为流形";
    const hiIdx = withSurrogate.indexOf("\uD835");
    expect(alignStreamCut(withSurrogate, 0, hiIdx + 1)).toBe(hiIdx + 2);

    // Repeated delimiters (`$$`, ```` ``` ````) stay intact
    const withDisplay = "结论：\n$$\nx^2\n$$";
    const dollarStart = withDisplay.indexOf("$$");
    expect(alignStreamCut(withDisplay, 0, dollarStart + 1)).toBe(dollarStart + 2);

    // LaTeX macro name `\operatorname` is not split mid-identifier
    const withMacro = "考虑 \\operatorname{rank}(A) = r";
    const midMacro = withMacro.indexOf("operator") + 4;
    const aligned = alignStreamCut(withMacro, 0, midMacro);
    expect(aligned).toBe(withMacro.indexOf("{rank}"));
  });

  it("computeSmoothStep advances smoothly under burst and drains cleanly when finished", () => {
    const text = "这是一个用于验证流式平滑推进的长推导文本，包含 $a^2 + b^2 = c^2$ 等表达式。".repeat(4);
    const step1 = computeSmoothStep(text, 0, 32, true);
    expect(step1).toBeGreaterThan(0);
    expect(step1).toBeLessThan(text.length);

    // Tiny trickle snaps directly with no lag
    expect(computeSmoothStep("abc", 1, 32, true)).toBe(3);

    // Finishing drains remaining tiny tail immediately
    expect(computeSmoothStep("abcdef", 1, 32, false)).toBe(6);
  });

  it("protectUnclosedMath peels trailing unclosed inline and display formulas without trapping valid prose", () => {
    expect(protectUnclosedMath("设 $x^2 + \\frac{1")).toEqual({
      safe: "设 ",
      pendingTex: "$x^2 + \\frac{1",
      pendingDisplay: false,
    });

    expect(protectUnclosedMath("设 $x^2 + \\frac{1}{2}$ 成立")).toEqual({
      safe: "设 $x^2 + \\frac{1}{2}$ 成立",
      pendingTex: "",
      pendingDisplay: false,
    });

    expect(protectUnclosedMath("由正交分解：\n\n$$\n\\begin{aligned}\nw' &= w - \\alpha")).toEqual({
      safe: "由正交分解：\n\n",
      pendingTex: "$$\n\\begin{aligned}\nw' &= w - \\alpha",
      pendingDisplay: true,
    });

    expect(protectUnclosedMath("考虑 \\[\\int_0^1 f(x)")).toEqual({
      safe: "考虑 ",
      pendingTex: "\\[\\int_0^1 f(x)",
      pendingDisplay: true,
    });

    expect(protectUnclosedMath("记 \\(u_1 + u_2")).toEqual({
      safe: "记 ",
      pendingTex: "\\(u_1 + u_2",
      pendingDisplay: false,
    });

    // Stray currency `$5` in an earlier paragraph must not trap a later paragraph's math.
    const currencyDoc = "费用约 $5 美元。\n\n下一段证明 $a_n \\to 0$。";
    expect(protectUnclosedMath(currencyDoc)).toEqual({
      safe: currencyDoc,
      pendingTex: "",
      pendingDisplay: false,
    });

    // Escaped dollars and code fences/spans are ignored.
    const codeAndEscaped = "转义 \\$100，行内 `$$unclosed`：\n```tex\n$$\n\\frac{1\n```\n最后 $y$。";
    expect(protectUnclosedMath(codeAndEscaped)).toEqual({
      safe: codeAndEscaped,
      pendingTex: "",
      pendingDisplay: false,
    });
  });

  it("splitMarkdownBlocks and partitionStreamingBlocks preserve exact source concatenation and freeze settled blocks", () => {
    const doc = [
      "第一段：设 $V$ 为有限维欧氏空间。",
      "",
      "$$\nV = U \\oplus U^\\perp\n$$",
      "",
      "```python\ndef proj(x, u):\n\n    return x - u\n```",
      "",
      "第四段：唯一性由 $U \\cap U^\\perp = \\{0\\}$ 推出。",
      "",
      "第五段正在流出 $w' = w - \\alpha",
    ].join("\n");

    const blocks = splitMarkdownBlocks(doc);
    expect(blocks.join("")).toBe(doc);
    // Code fence containing an internal blank line must remain one single block.
    expect(blocks).toHaveLength(5);
    expect(blocks[2]).toContain("def proj");
    expect(blocks[2]).toContain("return x - u");

    const streaming = partitionStreamingBlocks(doc, true);
    expect(streaming.settled).toHaveLength(3);
    expect(streaming.settled.join("") + streaming.live).toBe(doc);

    const finalized = partitionStreamingBlocks(doc, false);
    expect(finalized.settled).toHaveLength(5);
    expect(finalized.live).toBe("");

    // Reference link definitions fall back to a single block so cross-block links resolve.
    const refDoc = "见[定理][thm]。\n\n第二段。\n\n[thm]: https://example.org";
    expect(splitMarkdownBlocks(refDoc)).toEqual([refDoc]);
  });

  it("formatFormulaTex formats inline, single-line display, and multiline display TeX cleanly", () => {
    expect(formatFormulaTex(" x^2 + y^2 ", false)).toBe("$x^2 + y^2$");
    expect(formatFormulaTex(" w' = w - \\alpha (u^T w) u ", true)).toBe("$$w' = w - \\alpha (u^T w) u$$");
    expect(formatFormulaTex("a &= b \\\\\nc &= d", true)).toBe("$$\na &= b \\\\\nc &= d\n$$");
    expect(formatFormulaTex("   ", true)).toBe("");
  });
});
