import { expect, test, type Locator, type Page } from "@playwright/test";

async function openWorkspaceDialogue(page: Page) {
  await page.setViewportSize({ width: 1360, height: 840 });
  await page.goto("/tests/app.html");
  await page.getByRole("button", { name: "展开沙箱对话" }).click();
  const dock = page.locator(".sandbox-dock");
  await expect(dock.locator(".sandbox-dock-input")).toBeVisible();
  return dock;
}

async function selectElement(locator: Locator) {
  await locator.evaluate((el) => {
    const range = document.createRange();
    range.selectNodeContents(el);
    const sel = window.getSelection()!;
    sel.removeAllRanges();
    sel.addRange(range);
  });
}

test.describe("PI-3 · math slash commands, proof annotations, context-bound queue & outline search", () => {
  test("slash commands edit draft without sending, full-width ＠ chips cleanly, and composer drag-resizes", async ({
    page,
  }) => {
    await page.addInitScript(() => sessionStorage.setItem("harness.richMap", "1"));
    const dock = await openWorkspaceDialogue(page);
    const input = dock.locator(".sandbox-dock-input");

    // 1. Typing `/` opens the math slash command palette; picking `/反例` only populates editable draft.
    await input.click();
    await page.keyboard.type("/");
    const menu = page.locator(".sandbox-composer-menu");
    await expect(menu).toBeVisible();
    await expect(menu).toHaveAttribute("data-palette-kind", "slash");
    await expect(menu.locator(".sandbox-composer-menu-item")).toHaveCount(7);

    await page.keyboard.insertText("反例");
    await expect(menu.locator(".sandbox-composer-menu-item")).toHaveCount(1);
    await page.keyboard.press("Enter");
    await expect(menu).toBeHidden();
    await expect(input).toContainText("构造一个尽量简单的反例");
    // Zero messages were auto-sent!
    expect(
      await page.evaluate(() => window.appHarness.sandboxCalls.filter((c) => c.command === "send").length),
    ).toBe(0);

    // 2. Full-width `／` works identically after whitespace.
    await page.keyboard.insertText(" ／提示");
    await expect(menu).toBeVisible();
    await expect(menu.locator(".sandbox-composer-menu-item")).toHaveCount(1);
    await page.keyboard.press("Tab");
    await expect(input).toContainText("只问我一步，先别说答案");
    expect(
      await page.evaluate(() => window.appHarness.sandboxCalls.filter((c) => c.command === "send").length),
    ).toBe(0);

    // 3. Full-width `＠` right after CJK opens landscape node mentions and creates a cite chip.
    await page.keyboard.insertText(" 看看＠引理");
    await expect(menu).toBeVisible();
    await expect(menu).toHaveAttribute("data-palette-kind", "mention");
    await page.keyboard.press("Enter");
    await expect(input.locator(".sandbox-composer-chip")).toHaveCount(1);
    await expect(input.locator(".sandbox-composer-chip")).toHaveText("引理 1.4");

    // 4. Dragging the top composer resizer upward increases composer height and persists it.
    const resizer = dock.locator(".pi-composer-resizer");
    const heightBefore = (await input.boundingBox())!.height;
    const handleBox = (await resizer.boundingBox())!;
    await page.mouse.move(handleBox.x + handleBox.width / 2, handleBox.y + handleBox.height / 2);
    await page.mouse.down();
    await page.mouse.move(handleBox.x + handleBox.width / 2, handleBox.y - 70, { steps: 6 });
    await page.mouse.up();
    const heightAfter = (await input.boundingBox())!.height;
    expect(heightAfter).toBeGreaterThan(heightBefore + 40);

    // Double-clicking resets back to default compact height.
    await resizer.dblclick();
    const heightReset = (await input.boundingBox())!.height;
    expect(heightReset).toBeLessThan(heightAfter - 30);
  });

  test("selecting three spots in a long proof annotates each and sends one structured follow-up with TeX", async ({
    page,
  }) => {
    const dock = await openWorkspaceDialogue(page);
    await page.evaluate(() => {
      window.appHarness.sandboxRound.replyText = [
        "第一步：交换极限与积分 $\\lim_{n\\to\\infty} \\int f_n = \\int f$。",
        "",
        "第二步：由紧致性保证序列在闭区间上一致收敛。",
        "",
        "第三步：合并正交残差项得到唯一分解。",
      ].join("\n");
    });

    await dock.locator(".sandbox-dock-input").fill("请给出完整证明");
    await dock.getByRole("button", { name: "发送" }).click();
    const agent = dock.locator(".sandbox-line.role-agent").last();
    await expect(agent.locator(".sandbox-turn-status")).toHaveText("已完成");

    const notes = [
      "这里为什么可以交换极限？",
      "这个条件在哪里用到了？",
      "这一步是否存在另一种证明？",
    ];

    for (let i = 0; i < 3; i += 1) {
      await selectElement(agent.locator(".sandbox-line-text p").nth(i));
      const pill = dock.locator(".pi-sel-pill");
      await expect(pill).toBeVisible();
      await pill.locator(".pi-sel-annotate").click();
      const noteInput = dock.locator(".pi-annot-item .pi-annot-note").nth(i);
      await expect(noteInput).toBeVisible();
      await noteInput.fill(notes[i]);
    }

    await expect(dock.locator(".pi-annot-item")).toHaveCount(3);
    await dock.locator(".pi-annot-send").click();

    await expect(dock.locator(".pi-annot-tray")).toBeHidden();
    await expect(dock.locator(".sandbox-line.role-user")).toHaveCount(2);
    const sent = await page.evaluate(() =>
      window.appHarness.sandboxCalls
        .filter((c) => c.command === "send")
        .map((c) => String((c.args as { text?: string }).text ?? "")),
    );
    expect(sent[1]).toContain("3 处");
    expect(sent[1]).toContain("\\lim_{n\\to\\infty} \\int f_n = \\int f");
    expect(sent[1]).toContain("这里为什么可以交换极限？");
    expect(sent[1]).toContain("这个条件在哪里用到了？");
    expect(sent[1]).toContain("这一步是否存在另一种证明？");
  });

  test("send queue binds inquiry context, pauses on context drift, and dispatches after confirming", async ({
    page,
  }) => {
    const dock = await openWorkspaceDialogue(page);

    // Create two inquiries and focus the first one.
    await dock.locator(".sandbox-dock-tab[data-tab='inquiries']").click();
    const panel = dock.locator(".inquiry-inline");
    await panel.locator(".inquiry-inline-text").fill("问题甲：正交投影");
    await panel.locator(".inquiry-inline-text").press("Enter");
    await dock.locator(".sandbox-dock-tab[data-tab='inquiries']").click();
    await panel.locator(".inquiry-inline-text").fill("问题乙：特征分解");
    await panel.locator(".inquiry-inline-text").press("Enter");

    // Hold round 1 live so we can enqueue follow-ups while it runs.
    await page.evaluate(() => {
      window.appHarness.sandboxRound.holdFinish = true;
      window.appHarness.sandboxRound.replyText = "第一轮回答。";
    });
    await dock.locator(".sandbox-dock-input").fill("先讲问题乙");
    await dock.getByRole("button", { name: "发送" }).click();
    await expect(dock.locator(".sandbox-line.is-live")).toBeVisible();
    await expect(dock.getByRole("button", { name: "加入队列" })).toBeEnabled();

    // Queue two follow-up prompts while round 1 runs under 问题乙.
    await dock.locator(".sandbox-dock-input").fill("队列追问一");
    await dock.getByRole("button", { name: "加入队列" }).click();
    await dock.locator(".sandbox-dock-input").fill("队列追问二");
    await dock.locator(".sandbox-dock-input").press("Enter");
    await expect(dock.locator(".pi-queue-item")).toHaveCount(2);

    // Switch focused inquiry from 问题乙 to 问题甲 while round 1 is still running!
    await dock.locator(".sandbox-dock-tab[data-tab='inquiries']").click();
    await panel.locator(".inquiry-row", { hasText: "问题甲" }).locator(".inquiry-row-main").click();
    await dock.locator(".sandbox-dock-tab[data-tab='dialogue']").click();

    // Finish round 1: queue must pause for context drift instead of auto-sending into 问题甲!
    await page.evaluate(() => {
      window.appHarness.sandboxRound.holdFinish = false;
      window.appHarness.sandboxRound.replyText = "追问回答。";
      window.appHarness.dialogueFixture.emitDialogue({
        kind: "transcript",
        sandbox_session_id: "workspace",
        entry: {
          ts: new Date().toISOString(),
          round_id: "r1",
          thread_id: "d1",
          role: "agent",
          outcome: "completed",
          text: "第一轮回答。",
        },
      });
      window.appHarness.dialogueFixture.emitDialogue({
        kind: "round_finished",
        sandbox_session_id: "workspace",
        round_id: "r1",
      });
    });

    await expect(dock.locator(".pi-queue-pause")).toBeVisible();
    await expect(dock.locator(".pi-queue-pause")).toContainText("问题乙");
    expect(
      await page.evaluate(() => window.appHarness.sandboxCalls.filter((c) => c.command === "send").length),
    ).toBe(1);

    // Restore original context (问题乙) and confirm dispatch: queued item #1 sends immediately!
    await dock.locator(".pi-queue-restore-ctx").click();
    await expect(dock.locator(".inquiry-focus-capsule")).toContainText("问题乙");
    await expect(dock.locator(".sandbox-line.role-user")).toHaveCount(3);
    await expect(dock.locator(".pi-queue-tray")).toBeHidden();
  });

  test("turn micro-outline and in-thread LaTeX search jump to historical formula and return to original spot", async ({
    page,
  }) => {
    const dock = await openWorkspaceDialogue(page);

    // Turn 1 contains a distinctive LaTeX formula.
    await page.evaluate(() => {
      window.appHarness.sandboxRound.replyText =
        "第一轮核心等式：\n\n$$w' = w - \\alpha (u_{\\text{loop}}^T w) u_{\\text{loop}}$$\n\n" +
        "补充说明段落。".repeat(25);
    });
    await dock.locator(".sandbox-dock-input").fill("循环方向干预公式是什么？");
    await dock.getByRole("button", { name: "发送" }).click();
    await expect(dock.locator(".sandbox-line.role-agent").last().locator(".sandbox-turn-status")).toHaveText("已完成");

    // Add 4 long turns so Turn 1 scrolls far above the viewport.
    for (let i = 2; i <= 5; i += 1) {
      await page.evaluate((idx) => {
        window.appHarness.sandboxRound.replyText = `第 ${idx} 轮长推导段落。`.repeat(55);
      }, i);
      await dock.locator(".sandbox-dock-input").fill(`后续推导问题 ${i}`);
      await dock.getByRole("button", { name: "发送" }).click();
      await expect(dock.locator(".sandbox-line.role-agent")).toHaveCount(i);
      await expect(dock.locator(".sandbox-line.role-agent").last().locator(".sandbox-turn-status")).toHaveText("已完成");
    }

    const log = dock.locator(".sandbox-dock-log");
    const originalScroll = await log.evaluate((el) => el.scrollTop);
    expect(originalScroll).toBeGreaterThan(500);

    // Open navigator: outline lists all 5 turns with formula badge on Turn 1.
    await dock.locator(".pi-nav-trigger").click();
    const navPanel = dock.locator(".pi-nav-panel");
    await expect(navPanel).toBeVisible();
    await expect(navPanel.locator(".pi-nav-turn")).toHaveCount(5);
    await expect(navPanel.locator(".pi-nav-turn").first().locator(".pi-nav-tag.is-formula")).toBeVisible();

    // Search raw LaTeX formula source (`u_{\text{loop}}^T w`) and jump to Turn 1!
    await navPanel.locator(".pi-nav-search").fill("u_{\\text{loop}}^T w");
    await expect(navPanel.locator(".pi-nav-hit")).toHaveCount(1);
    await expect(navPanel.locator(".pi-nav-hit .pi-nav-tag.is-formula")).toBeVisible();
    await navPanel.locator(".pi-nav-hit").first().click();

    const jumpedScroll = await log.evaluate((el) => el.scrollTop);
    expect(jumpedScroll).toBeLessThan(originalScroll - 300);

    // One-click return pill restores the exact original reading position!
    const returnPill = dock.locator(".pi-nav-return");
    await expect(returnPill).toBeVisible();
    await returnPill.click();
    await expect(returnPill).toBeHidden();
    const restoredScroll = await log.evaluate((el) => el.scrollTop);
    expect(Math.abs(restoredScroll - originalScroll)).toBeLessThanOrEqual(24);
  });
});
