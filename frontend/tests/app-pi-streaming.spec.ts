import { expect, test, type Page } from "@playwright/test";

async function openDialogue(page: Page) {
  await page.setViewportSize({ width: 1400, height: 860 });
  await page.goto("/tests/app.html");
  await expect(page.locator("#sandbox-button")).toBeVisible();
  await page.locator("#sandbox-button").click();
  page.once("dialog", (dialog) => void dialog.accept());
  await Promise.all([
    page.waitForEvent("load"),
    page.getByRole("button", { name: "在本窗口打开…" }).click(),
  ]);
  await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
  const dock = page.getByRole("complementary", { name: "沙箱对话" });
  await expect(dock).toBeVisible();
  await page.evaluate(() => {
    window.appHarness.sandboxRound.delayMs = 15;
    window.appHarness.sandboxRound.gapMs = 0;
  });
  return dock;
}

test.describe("PI-2 · stable message DOM, streaming math, scroll-steady & timeline", () => {
  test("streaming protects unclosed TeX, freezes settled chunks, preserves selection, and reconciles cleanly", async ({ page }) => {
    const dock = await openDialogue(page);

    await page.evaluate(() => {
      window.appHarness.sandboxRound.holdFinish = true;
    });

    await dock.locator(".sandbox-dock-input").fill("推导正交分解");
    await dock.getByRole("button", { name: "发送" }).click();

    const live = dock.locator(".sandbox-line.is-live");
    await expect(live).toBeVisible();
    await expect(live.locator(".sandbox-step")).toHaveCount(2);

    const chunk1 = [
      "第一段：设 $V$ 为有限维欧氏空间，子空间 $U \\subset V$ 有一组标准正交基。",
      "",
      "第二段：对于任意向量 $x \\in V$，定义正交投影 $p = \\sum_i \\langle x, e_i \\rangle e_i$。",
      "",
      "第三段：接下来验证误差项 $x - p$ 与 $U$ 正交。",
      "",
      "$$\n\\begin{aligned}\n\\langle x - p, e_j \\rangle &= \\langle x, e_j \\rangle - \\frac{1",
    ].join("\n");

    const chunk2 = [
      "}{1} \\langle x, e_j \\rangle = 0\n\\end{aligned}\n$$",
      "",
      "第四段：由此得唯一分解 $V = U \\oplus U^\\perp$。",
    ].join("");

    const fullText = chunk1 + chunk2;

    // Emit chunk 1 with an unclosed multiline display formula at the tail.
    await page.evaluate((delta) => {
      const fx = window.appHarness.dialogueFixture;
      fx.emitDialogue({
        kind: "text_delta",
        sandbox_session_id: "sbx_demo",
        round_id: "r1",
        thread_id: "d1",
        delta,
      });
    }, chunk1);

    const body = live.locator(".sandbox-line-text.markdown-body");
    await expect(body).toHaveClass(/is-streaming/);
    await expect(body.locator(".pi-math-pending.pi-math-pending-block")).toContainText("\\begin{aligned}");
    await expect(body.locator(".katex-error")).toHaveCount(0);

    // Wait for smooth pacer to settle chunk 0 and stamp it + select text inside it.
    const settledFirst = body.locator('.pi-md-chunk[data-chunk-settled="1"]').first();
    await expect(settledFirst).toContainText("第一段");
    await settledFirst.evaluate((node) => {
      (node as unknown as { __piChunkIdentity?: string }).__piChunkIdentity = "settled-p1";
      const p = node.querySelector("p")!;
      const range = document.createRange();
      range.selectNodeContents(p.firstChild!);
      const sel = window.getSelection()!;
      sel.removeAllRanges();
      sel.addRange(range);
    });

    // Emit chunk 2 closing the display formula and adding paragraph 4.
    await page.evaluate((delta) => {
      const fx = window.appHarness.dialogueFixture;
      fx.emitDialogue({
        kind: "text_delta",
        sandbox_session_id: "sbx_demo",
        round_id: "r1",
        thread_id: "d1",
        delta,
      });
    }, chunk2);

    await expect(body.locator(".pi-math-pending")).toHaveCount(0);
    await expect(body.locator(".pi-math-block .katex-display")).toHaveCount(1);
    await expect(body).toContainText("第四段：由此得唯一分解");
    await expect(body.locator(".katex-error")).toHaveCount(0);

    // Settled chunk 0 DOM node and its reader selection survived streaming untouched!
    const duringStream = await body.evaluate((el) => {
      const first = el.querySelector('.pi-md-chunk[data-chunk-settled="1"]') as
        | (HTMLElement & { __piChunkIdentity?: string })
        | null;
      const sel = window.getSelection();
      return {
        identity: first?.__piChunkIdentity ?? null,
        selected: sel?.toString() ?? "",
      };
    });
    expect(duringStream.identity).toBe("settled-p1");
    expect(duringStream.selected).toContain("第一段");

    // Finalize the turn with canonical transcript + round_finished.
    await page.evaluate((text) => {
      const fx = window.appHarness.dialogueFixture;
      const evResult = {
        round_id: "r1",
        turn_id: "t1",
        seq: 4,
        ts: "2026-10-31T09:01:02+08:00",
        backend: "codex",
        type: "tool_result",
        payload: { call_id: "c1", status: "ok", duration_ms: 42 },
      };
      const evEnd = {
        round_id: "r1",
        turn_id: "t1",
        seq: 5,
        ts: "2026-10-31T09:01:03+08:00",
        backend: "codex",
        type: "turn_end",
        payload: { outcome: "completed" },
      };
      fx.sandboxEvents.push(evResult, evEnd);
      fx.emitDialogue({ kind: "agent_event", sandbox_session_id: "sbx_demo", event: evResult });
      fx.emitDialogue({ kind: "agent_event", sandbox_session_id: "sbx_demo", event: evEnd });
      const reply = {
        ts: "2026-10-31T09:01:03+08:00",
        role: "agent",
        text,
        round_id: "r1",
        outcome: "completed",
        thread_id: "d1",
      };
      fx.transcript.push(reply);
      fx.emitDialogue({ kind: "transcript", sandbox_session_id: "sbx_demo", entry: reply });
      fx.emitDialogue({ kind: "round_finished", sandbox_session_id: "sbx_demo", round_id: "r1" });
    }, fullText);

    const finalized = dock.locator(".sandbox-line.role-agent").last();
    await expect(finalized).not.toHaveClass(/is-live/);
    await expect(finalized.locator(".sandbox-line-text")).not.toHaveClass(/is-streaming/);
    await expect(finalized.locator(".sandbox-turn-status")).toHaveText("已完成");
    // Process timeline auto-collapsed cleanly to 1-line summary (0 steps in DOM).
    await expect(finalized.locator(".sandbox-step")).toHaveCount(0);

    // Settled chunk 0 STILL preserved the exact DOM node across live -> final reconciliation!
    const afterFinal = await finalized.locator(".sandbox-line-text").evaluate((el) => {
      const first = el.querySelector('.pi-md-chunk[data-chunk-settled="1"]') as
        | (HTMLElement & { __piChunkIdentity?: string })
        | null;
      return first?.__piChunkIdentity ?? null;
    });
    expect(afterFinal).toBe("settled-p1");

    await page.evaluate(() => {
      window.appHarness.sandboxRound.holdFinish = false;
    });
  });

  test("toggling historical tool steps never remounts Scene, Sketch iframe, or Sage cards and keeps selection", async ({ page }) => {
    const dock = await openDialogue(page);

    await page.evaluate(() => {
      const sageReceipt = {
        schema_version: "sage_probe_receipt v0",
        receipt_id: "mathscape:sage-receipt/" + "1".repeat(64),
        profile: {
          id: "sympy-local",
          backend_kind: "sympy_fallback",
          version: "SymPy 1.13",
          fingerprint: "sha256:pi2",
        },
        purpose: "verify_identity",
        target_refs: [],
        status: "ok",
        epistemic_grade: "computational_probe",
        exactness: "exact_symbolic",
        assertions: [{ name: "orthogonality", passed: true, latex: "\\|x - p\\|^2 = 0" }],
        structured_outputs: { latex_blocks: { residual: "\\|x - p\\|^2 = 0" }, numeric_tables: {} },
        diagnostics: [],
        stdout_excerpt: "0",
        error_message: null,
        elapsed_ms: 15,
        code_sha256: "2".repeat(64),
        created_at: "2026-12-25T00:00:00Z",
      };
      const mathScene = {
        schema_version: "math_scene_artifact v0",
        scene_id: "mathscape:scene/" + "3".repeat(64),
        spec: {
          ir_version: "math_scene_ir v0",
          kind: "matrix_stepper",
          title: "正交投影示意图",
          subtitle: "W' = W - u u^T W",
          epistemic_status: "illustration",
          caveats: ["微型 2x2 矩阵示意，非形式证明"],
          matrices: [
            {
              id: "P",
              label: "P",
              role: "input",
              rows: [
                [{ latex: "1" }, { latex: "0" }],
                [{ latex: "0" }, { latex: "0" }],
              ],
            },
          ],
          steps: [
            { id: "s1", title: "正交投影", caption: "沿基底正交分解", visible_matrices: ["P"] },
          ],
        },
        diagnostics: [],
        sage_receipt_provenance: null,
        created_at: "2026-12-25T00:00:00Z",
      };
      const mathSketch = {
        schema_version: "math_sketch_artifact v0",
        sketch_id: "mathscape:sketch/" + "4".repeat(64),
        spec: {
          title: "互动投影草图",
          summary: "拖动参数观察误差",
          html: "<p id='sketch-alive'>ready</p>",
          epistemic_status: "illustration",
          caveats: ["交互式图解示意，非形式证明"],
        },
        diagnostics: [],
        sage_receipt_provenance: null,
        created_at: "2026-12-25T00:00:00Z",
      };
      window.appHarness.registerSageReceipt(sageReceipt);
      window.appHarness.registerScene(mathScene);
      window.appHarness.registerSketch(mathSketch);
      window.appHarness.sandboxRound.replyText = "完成。";
      window.appHarness.sandboxRound.script = [
        {
          id: "s-sage",
          tool: "sage.probe",
          args: { code: "print(0)", purpose: "verify_identity" },
          result: { structuredContent: { status: "ok", receipt: sageReceipt }, isError: false },
          callAt: 10,
          resultAt: 30,
        },
        {
          id: "s-scene",
          tool: "scene.propose",
          args: { title: "正交投影示意图" },
          result: { structuredContent: { status: "ok", scene: mathScene }, isError: false },
          callAt: 35,
          resultAt: 55,
        },
        {
          id: "s-sketch",
          tool: "sketch.propose",
          args: { title: "互动投影草图" },
          result: { structuredContent: { status: "ok", sketch: mathSketch }, isError: false },
          callAt: 60,
          resultAt: 80,
        },
      ];
    });

    await dock.locator(".sandbox-dock-input").fill("展示可视化卡片");
    await dock.getByRole("button", { name: "发送" }).click();

    const agent = dock.locator(".sandbox-line.role-agent").last();
    await expect(agent.locator(".sandbox-turn-status")).toHaveText("已完成");
    await expect(agent.locator(".sandbox-sage-deck")).toBeVisible();
    await expect(agent.locator(".sandbox-scene-deck")).toBeVisible();
    await expect(agent.locator(".sandbox-sketch-deck iframe")).toBeVisible();

    // Stamp live DOM identity tokens on Sage, Scene, and Sketch iframe + create text selection.
    await agent.evaluate((row) => {
      const sage = row.querySelector(".sandbox-sage-deck > *") as (HTMLElement & { __stable?: number }) | null;
      const scene = row.querySelector(".sandbox-scene-deck > *") as (HTMLElement & { __stable?: number }) | null;
      const iframe = row.querySelector(".sandbox-sketch-deck iframe") as (HTMLIFrameElement & { __stable?: number }) | null;
      if (sage) sage.__stable = 101;
      if (scene) scene.__stable = 202;
      if (iframe) iframe.__stable = 303;
      const text = row.querySelector(".sandbox-line-text p");
      if (text?.firstChild) {
        const range = document.createRange();
        range.selectNodeContents(text.firstChild);
        const sel = window.getSelection()!;
        sel.removeAllRanges();
        sel.addRange(range);
      }
    });

    // Expand process timeline, toggle an individual step open & closed, then collapse timeline.
    await agent.locator(".sandbox-process-summary").click();
    await expect(agent.locator(".sandbox-step")).toHaveCount(3);
    await agent.locator(".sandbox-step-head").nth(0).click();
    await expect(agent.locator(".sandbox-step-detail")).toHaveCount(1);
    await agent.locator(".sandbox-step-head").nth(0).click();
    await expect(agent.locator(".sandbox-step-detail")).toHaveCount(0);
    await agent.locator(".sandbox-process-summary").click();
    await expect(agent.locator(".sandbox-step")).toHaveCount(0);

    // Every deck DOM node + selection remained 100% intact (zero remount!).
    const survived = await agent.evaluate((row) => {
      const sage = row.querySelector(".sandbox-sage-deck > *") as (HTMLElement & { __stable?: number }) | null;
      const scene = row.querySelector(".sandbox-scene-deck > *") as (HTMLElement & { __stable?: number }) | null;
      const iframe = row.querySelector(".sandbox-sketch-deck iframe") as (HTMLIFrameElement & { __stable?: number }) | null;
      return {
        sage: sage?.__stable ?? null,
        scene: scene?.__stable ?? null,
        iframe: iframe?.__stable ?? null,
        selection: window.getSelection()?.toString() ?? "",
      };
    });
    expect(survived).toEqual({
      sage: 101,
      scene: 202,
      iframe: 303,
      selection: "完成。",
    });

    await page.evaluate(() => {
      window.appHarness.sandboxRound.script = null;
    });
  });

  test("scroll-steady keeps scrolled-up proof reading anchored when above-fold steps expand or tail streams", async ({ page }) => {
    const dock = await openDialogue(page);

    // Seed 4 substantial turns so the log overflows nicely.
    for (let i = 1; i <= 4; i++) {
      await page.evaluate((idx) => {
        window.appHarness.sandboxRound.replyText = [
          `第 ${idx} 轮结论：设序列满足收敛判别条件。`,
          "",
          `详细推导段落 A-${idx}：`.padEnd(180, "正交投影与最佳逼近性质推导过程。"),
          "",
          `详细推导段落 B-${idx}：`.padEnd(180, "利用勾股定理拆解残差范数平方。"),
        ].join("\n");
      }, i);
      await dock.locator(".sandbox-dock-input").fill(`问题 ${i}`);
      await dock.getByRole("button", { name: "发送" }).click();
      await expect(dock.locator(".sandbox-line.role-agent")).toHaveCount(i);
      await expect(dock.locator(".sandbox-line.role-agent").last().locator(".sandbox-turn-status")).toHaveText("已完成");
    }

    // Scroll to the middle (reading turn 3 while turn 1 & 2 are above fold).
    const log = dock.locator(".sandbox-dock-log");
    const anchorBefore = await log.evaluate((el) => {
      const target = el.querySelectorAll<HTMLElement>(".sandbox-line.role-agent")[2];
      const top = target.offsetTop - 16;
      el.scrollTop = top;
      el.dispatchEvent(new Event("scroll"));
      const view = el.getBoundingClientRect();
      return {
        scrollTop: el.scrollTop,
        maxScroll: el.scrollHeight - el.clientHeight,
        targetTop: target.getBoundingClientRect().top - view.top,
      };
    });
    expect(anchorBefore.maxScroll - anchorBefore.scrollTop).toBeGreaterThan(80);

    // Wait a frame for ResizeObserver / scroll-steady marks to register.
    await page.waitForTimeout(50);

    // Expand turn 1's tool timeline ABOVE the viewport without scrolling it into view!
    await dock
      .locator(".sandbox-line.role-agent")
      .first()
      .locator(".sandbox-process-summary")
      .evaluate((btn) => (btn as HTMLButtonElement).click());
    await expect(dock.locator(".sandbox-line.role-agent").first().locator(".sandbox-step")).not.toHaveCount(0);
    await page.waitForTimeout(60);

    const afterExpand = await log.evaluate((el) => {
      const target = el.querySelectorAll<HTMLElement>(".sandbox-line.role-agent")[2];
      const view = el.getBoundingClientRect();
      return {
        scrollTop: el.scrollTop,
        targetTop: target.getBoundingClientRect().top - view.top,
      };
    });
    expect(afterExpand.scrollTop).toBeGreaterThan(anchorBefore.scrollTop + 15);
    expect(Math.abs(afterExpand.targetTop - anchorBefore.targetTop)).toBeLessThanOrEqual(2.5);

    // Also stream a new live round at the bottom while reader stays scrolled up.
    await page.evaluate(() => {
      const fx = window.appHarness.dialogueFixture;
      fx.emitDialogue({
        kind: "round_started",
        sandbox_session_id: "sbx_demo",
        round_id: "r-bg-stream",
        thread_id: "d1",
        source: "pad",
      });
      fx.emitDialogue({
        kind: "text_delta",
        sandbox_session_id: "sbx_demo",
        round_id: "r-bg-stream",
        thread_id: "d1",
        delta: "后台流式输出一段很长的推导内容。\n\n第二段内容继续增长，不应把上翻阅读的读者拉回底部。",
      });
    });
    await page.waitForTimeout(80);

    const anchorAfterStream = await log.evaluate((el) => {
      const target = el.querySelectorAll<HTMLElement>(".sandbox-line.role-agent")[2];
      const view = el.getBoundingClientRect();
      return target.getBoundingClientRect().top - view.top;
    });
    expect(Math.abs(anchorAfterStream - anchorBefore.targetTop)).toBeLessThanOrEqual(2.5);
  });

  test("formula TeX copy, wide equation scroll, zero-shift hover footer, quote, edit-resend, and retry", async ({ page }) => {
    const dock = await openDialogue(page);

    const wideEq =
      "w' = w - \\alpha_1 (u_1^T w) u_1 - \\alpha_2 (u_2^T w) u_2 - \\alpha_3 (u_3^T w) u_3 - \\alpha_4 (u_4^T w) u_4 - \\alpha_5 (u_5^T w) u_5";
    const reply = `这是包含独立公式的回答：\n\n$$\n${wideEq}\n$$\n\n以及行内公式 $a^2 + b^2 = c^2$。`;

    await page.evaluate((text) => {
      window.appHarness.sandboxRound.replyText = text;
    }, reply);

    await dock.locator(".sandbox-dock-input").fill("请写出展开式");
    await dock.getByRole("button", { name: "发送" }).click();

    const agent = dock.locator(".sandbox-line.role-agent").last();
    await expect(agent.locator(".sandbox-turn-status")).toHaveText("已完成");

    // 1. Wide display formula scrolls inside `.pi-math-scroll` without stretching the dock.
    const scrollInfo = await agent.locator(".pi-math-scroll").evaluate((el) => ({
      scrollWidth: el.scrollWidth,
      clientWidth: el.clientWidth,
      overflowX: getComputedStyle(el).overflowX,
    }));
    expect(scrollInfo.overflowX).toBe("auto");
    expect(scrollInfo.scrollWidth).toBeGreaterThan(scrollInfo.clientWidth);

    // 2. Display formula copy button copies exact `$$...$$` TeX source.
    await agent.locator(".pi-math-block").hover();
    await agent.locator(".pi-math-copy-btn").click();
    await expect.poll(() => page.evaluate(() => window.appHarness.lastCopiedText())).toBe(`$$${wideEq}$$`);

    // 3. Hovering the message reveals the action footer with 0px vertical layout shift!
    const heightBeforeHover = (await agent.boundingBox())!.height;
    await agent.hover();
    await expect(agent.locator(".pi-msg-foot-actions")).toHaveCSS("opacity", "1");
    const heightDuringHover = (await agent.boundingBox())!.height;
    expect(Math.abs(heightDuringHover - heightBeforeHover)).toBeLessThanOrEqual(0.5);

    // 4. Copy button copies raw Markdown/LaTeX.
    await agent.locator(".pi-action-copy").click();
    await expect.poll(() => page.evaluate(() => window.appHarness.lastCopiedText())).toBe(reply);

    // 5. Quote button quotes selected excerpt into composer without auto-sending.
    await agent.locator(".sandbox-line-text p").first().evaluate((p) => {
      const range = document.createRange();
      range.selectNodeContents(p);
      const sel = window.getSelection()!;
      sel.removeAllRanges();
      sel.addRange(range);
    });
    const sendCountBefore = await page.evaluate(
      () => window.appHarness.sandboxCalls.filter((c) => c.command === "send").length,
    );
    await agent.locator(".pi-action-quote").click();
    await expect(dock.locator(".sandbox-dock-input")).toContainText("> 这是包含独立公式的回答：");
    expect(
      await page.evaluate(() => window.appHarness.sandboxCalls.filter((c) => c.command === "send").length),
    ).toBe(sendCountBefore);

    // 6. Edit & resend on user message loads original prompt into composer.
    const userLine = dock.locator(".sandbox-line.role-user").first();
    await userLine.hover();
    await userLine.locator(".pi-action-edit").click();
    await expect(dock.locator(".sandbox-dock-input")).toHaveText("请写出展开式");

    // 7. Retry on agent message sends a brand new round without mutating history.
    await agent.hover();
    await agent.locator(".pi-action-retry").click();
    await expect(dock.locator(".sandbox-line.role-agent")).toHaveCount(2);
    await expect(dock.locator(".sandbox-line.role-agent").last().locator(".sandbox-turn-status")).toHaveText("已完成");
    expect(
      await page.evaluate(() => window.appHarness.sandboxCalls.filter((c) => c.command === "send").length),
    ).toBe(sendCountBefore + 1);
  });

  test("reduced-motion disables streaming caret animation and snaps streamed text immediately", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    const dock = await openDialogue(page);
    await page.evaluate(() => {
      window.appHarness.sandboxRound.holdFinish = true;
    });

    await dock.locator(".sandbox-dock-input").fill("验证降动效");
    await dock.getByRole("button", { name: "发送" }).click();
    await expect(dock.locator(".sandbox-line.is-live")).toBeVisible();

    const longDelta = "在开启减少动态效果偏好时，流式文本应当零缓冲立即呈现且呼吸尾光标保持静止。".repeat(3);
    await page.evaluate((delta) => {
      window.appHarness.dialogueFixture.emitDialogue({
        kind: "text_delta",
        sandbox_session_id: "sbx_demo",
        round_id: "r1",
        thread_id: "d1",
        delta,
      });
    }, longDelta);

    const body = dock.locator(".sandbox-line.is-live .sandbox-line-text");
    await expect(body).toContainText(longDelta);
    const caretAnim = await body.locator("p").last().evaluate((p) => getComputedStyle(p, "::after").animationName);
    expect(caretAnim).toBe("none");

    await page.evaluate(() => {
      window.appHarness.sandboxRound.holdFinish = false;
    });
  });
});
