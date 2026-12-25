import { expect, test, type Page } from "@playwright/test";

async function open(page: Page) {
  await page.goto("/tests/app.html");
  await page.getByRole("button", { name: "展开沙箱对话" }).click();
  const dock = page.locator(".sandbox-dock");
  await expect(dock.locator(".pi-thread-trigger")).toHaveAttribute("data-thread-id", "d1");
  return dock;
}

// Feed the actual desktop event shapes independently of navigation.
async function external(
  page: Page,
  id: string,
  round: string,
  action: "start" | "end" | "ask" | "late",
) {
  await page.evaluate(
    ({ id, round, action }) => {
      const { emitDialogue, dialogueThreads, transcript, pendingQuestions } =
        window.appHarness.dialogueFixture;
      const session = { sandbox_session_id: "workspace" };
      const line = (role: string, text: string) => {
        const entry = {
          ts: new Date().toISOString(),
          thread_id: id,
          round_id: round,
          role,
          text,
          ...(role === "agent" ? { outcome: "completed" } : {}),
        };
        transcript.push(entry);
        emitDialogue({ kind: "transcript", ...session, entry });
      };
      if (action === "start") {
        if (!dialogueThreads.threads.some((th) => th.thread_id === id)) {
          dialogueThreads.threads.push({ thread_id: id, created_at: new Date().toISOString() });
        }
        dialogueThreads.active = id;
        line("user", "〔检查〕正交投影与 Astra 权重干预");
        emitDialogue({
          kind: "round_started",
          ...session,
          round_id: round,
          thread_id: id,
          source: "pad",
        });
      } else if (action === "ask") {
        pendingQuestions.push({
          questionId: "ask-1",
          threadId: id,
          roundId: round,
          question: "向量已经单位化了吗？",
          inkRequested: false,
          createdAt: new Date().toISOString(),
          state: "pending",
        });
        emitDialogue({
          kind: "pending_questions",
          ...session,
          pending_questions: pendingQuestions,
          ink_snapshots: [],
        });
      } else {
        if (action === "end") line("agent", "投影分量已分离。");
        emitDialogue({ kind: "round_finished", ...session, round_id: round });
      }
    },
    { id, round, action },
  );
}

test("PI-1 list searches by title and old id, pins rail on wide dock, and keeps >= 480px prose width", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1800, height: 870 });
  await page.addInitScript(() =>
    localStorage.setItem("mathscape:sandbox-dialogue-sidebar-width", "760"),
  );
  const dock = await open(page);
  const input = dock.locator(".sandbox-dock-input");
  await input.fill("正交投影的唯一性");
  await input.press("Enter");
  await expect(dock.locator(".role-agent .sandbox-turn-status")).toHaveText("已完成");
  await dock.locator(".sandbox-dock-new-thread").click();
  const trigger = dock.locator(".pi-thread-trigger");
  await trigger.click();
  const list = dock.locator(".pi-threads");
  const search = list.getByRole("searchbox");
  await expect(list.locator(".pi-thread-item")).toHaveCount(2);
  await search.fill("Ｄ１");
  await expect(list.locator(".pi-thread-name")).toHaveText("正交投影的唯一性");
  await search.fill("对话 1");
  await expect(list.locator(".pi-thread-item")).toHaveCount(1);
  await search.fill("不存在");
  await expect(list.locator(".pi-thread-none")).toBeVisible();
  await search.fill("唯一性");
  await search.press("ArrowDown");
  await expect(list.locator(".pi-thread-item")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(trigger).toHaveAttribute("data-thread-id", "d1");
  await expect(dock.locator(".sandbox-dock-readonly")).toBeVisible();
  await trigger.click();
  await list.locator(".pi-thread-pin").click();
  await list.locator('.pi-thread-item[data-thread-id="d2"]').click();
  await expect(list).toBeVisible();
  await expect(input).toBeVisible();
  const listBox = (await list.boundingBox())!;
  const bodyBox = (await dock.locator(".sandbox-dock-body").boundingBox())!;
  expect(listBox.x + listBox.width).toBeLessThanOrEqual(bodyBox.x + 1);
  expect(bodyBox.width).toBeGreaterThanOrEqual(480);
  await page.setViewportSize({ width: 1200, height: 800 });
  await expect(list).toBeHidden();
  await trigger.click();
  await search.press("Escape");
  await expect(trigger).toBeFocused();
});

test("PI-1 conversation lifecycle: inline rename, pin, archive, recycle bin with undo, and non-reused IDs", async ({
  page,
}) => {
  const dock = await open(page);
  const input = dock.locator(".sandbox-dock-input");
  await input.fill("第一条：格拉姆矩阵");
  await input.press("Enter");
  await expect(dock.locator(".role-agent .sandbox-turn-status")).toHaveText("已完成");

  await dock.locator(".sandbox-dock-new-thread").click();
  await input.fill("第二条：最小二乘");
  await input.press("Enter");
  await expect(dock.locator(".role-agent .sandbox-turn-status")).toHaveText("已完成");

  const trigger = dock.locator(".pi-thread-trigger");
  await trigger.click();
  const list = dock.locator(".pi-threads");

  // Rename d1 inline and pin it to the top above the newer d2.
  const rowD1 = list.locator('.pi-thread-row[data-thread-id="d1"]');
  await rowD1.locator(".pi-thread-more").click();
  await rowD1.getByRole("menuitem", { name: "重命名" }).click();
  const renameInput = rowD1.locator(".pi-thread-rename-input");
  await expect(renameInput).toBeFocused();
  await renameInput.fill("格拉姆与正交基");
  await renameInput.press("Enter");
  await expect(rowD1.locator(".pi-thread-name")).toHaveText("格拉姆与正交基");

  await rowD1.locator(".pi-thread-more").click();
  await rowD1.getByRole("menuitem", { name: "置顶对话" }).click();
  await expect(list.locator(".pi-thread-item").first()).toHaveAttribute("data-thread-id", "d1");

  // Archive d1: hidden from default All list, still found via search and Archived pill.
  await rowD1.locator(".pi-thread-more").click();
  await rowD1.getByRole("menuitem", { name: "归档整理" }).click();
  await expect(list.locator(".pi-thread-item")).toHaveCount(1);
  await list.getByRole("searchbox").fill("格拉姆");
  await expect(list.locator('.pi-thread-item[data-thread-id="d1"]')).toBeVisible();
  await list.getByRole("searchbox").fill("");
  await list.locator('.pi-thread-scope[data-scope="archived"]').click();
  await expect(list.locator('.pi-thread-item[data-thread-id="d1"]')).toBeVisible();
  await rowD1.locator(".pi-thread-more").click();
  await rowD1.getByRole("menuitem", { name: "移出归档" }).click();
  await expect(list.locator(".pi-thread-item")).toHaveCount(2);

  // Move active d2 to recycle bin -> rotates active to d1 and offers one-click Undo.
  const rowD2 = list.locator('.pi-thread-row[data-thread-id="d2"]');
  await rowD2.locator(".pi-thread-more").click();
  await rowD2.getByRole("menuitem", { name: "移入回收站" }).click();
  await expect(list.locator(".pi-thread-undo")).toBeVisible();
  await expect(list.locator(".pi-thread-item")).toHaveCount(1);
  // Trashed thread is excluded from normal search.
  await list.getByRole("searchbox").fill("最小二乘");
  await expect(list.locator(".pi-thread-none")).toBeVisible();
  await list.getByRole("searchbox").fill("");

  // Click Undo -> d2 is restored cleanly without hijacking active d1.
  await list.locator(".pi-thread-undo-btn").click();
  await expect(list.locator(".pi-thread-undo")).toBeHidden();
  await expect(list.locator(".pi-thread-item")).toHaveCount(2);

  // Trash both d1 and d2 -> spawns fresh d3 without reusing d1 or d2!
  await rowD1.locator(".pi-thread-more").click();
  await rowD1.getByRole("menuitem", { name: "移入回收站" }).click();
  await rowD2.locator(".pi-thread-more").click();
  await rowD2.getByRole("menuitem", { name: "移入回收站" }).click();
  await expect(list.locator('.pi-thread-item[data-thread-id="d3"]')).toBeVisible();
  await list.locator('.pi-thread-scope[data-scope="trash"]').click();
  await expect(list.locator(".pi-thread-item")).toHaveCount(2);
  await list.locator('.pi-thread-row[data-thread-id="d1"] .pi-thread-restore').click();
  await list.locator('.pi-thread-scope[data-scope="all"]').click();
  await expect(list.locator('.pi-thread-item[data-thread-id="d1"]')).toBeVisible();
});

test("PI-1 history stays put and waiting takes priority over the live round", async ({ page }) => {
  const dock = await open(page);
  const trigger = dock.locator(".pi-thread-trigger");
  await external(page, "d1", "a", "start");
  await external(page, "d1", "a", "end");
  await dock.locator(".sandbox-dock-new-thread").click();
  await external(page, "d2", "b", "start");
  await trigger.click();
  const busy = dock.locator('.pi-thread-item[data-thread-id="d2"]');
  await expect(busy).toHaveAttribute("data-state", "ink");
  await dock.locator('.pi-thread-item[data-thread-id="d1"]').click();
  await expect(dock.locator(".sandbox-dock-readonly")).toBeVisible();
  await expect(dock.getByRole("button", { name: "继续此对话" })).toBeDisabled();
  await expect(dock.getByRole("button", { name: "停止对话 2" })).toBeVisible();
  const answer = dock.locator(".role-agent .sandbox-line-text").last();
  await answer.evaluate((el) => {
    const range = document.createRange();
    range.selectNodeContents(el);
    window.getSelection()!.removeAllRanges();
    window.getSelection()!.addRange(range);
  });
  await external(page, "d2", "a", "late");
  await expect(dock.locator(".pi-thread-signal")).toContainText("正在检查手稿");
  await external(page, "d2", "b", "ask");
  await external(page, "d2", "b", "end");
  await expect(trigger).toHaveAttribute("data-thread-id", "d1");
  expect(await page.evaluate(() => window.getSelection()?.toString())).toContain("投影分量");
  await expect(dock.locator(".pi-thread-signal")).toHaveText("对话 2 · 待回答 1");
  await dock.locator(".pi-thread-signal").click();
  await expect(dock.locator(".sandbox-question-card")).toContainText("单位化");
  await expect(trigger).toHaveAttribute("data-thread-id", "d2");
});

test("PI-1 tablet work does not open a collapsed dock or switch tabs and unread waits for the answer", async ({
  page,
}) => {
  const dock = await open(page);
  const handle = page.locator(".sandbox-dock-float");
  await dock.locator('[title="收起为浮动入口"]').click();
  await external(page, "d2", "pad-1", "start");
  await expect(dock).toBeHidden();
  await expect(handle).toHaveAttribute("data-state", "ink");
  await external(page, "d2", "pad-1", "end");
  await expect(handle).toHaveAttribute("data-state", "unread");
  await handle.click();
  await expect(dock.locator(".role-agent")).toContainText("投影分量");
  await expect(handle).toHaveAttribute("data-state", "idle");
  await dock.locator('[data-tab="inquiries"]').click();
  await external(page, "d3", "pad-2", "start");
  await external(page, "d3", "pad-2", "end");
  await expect(dock.locator('[data-tab="inquiries"]')).toHaveAttribute("aria-pressed", "true");
  await dock.locator('[data-tab="dialogue"]').click();
  await dock.locator(".pi-thread-trigger").click();
  const unread = dock.locator('.pi-thread-item[data-thread-id="d3"]');
  await expect(unread).toHaveAttribute("data-state", "unread");
  await unread.click();
  await expect(dock.locator(".pi-thread-signal")).toBeHidden();
  await expect(dock.locator(".role-agent")).toContainText("投影分量");
});

test("PI-1 readers above the end keep their scroll anchor across thread switches and jump on demand", async ({
  page,
}) => {
  const dock = await open(page);
  await page.evaluate(() => {
    window.appHarness.sandboxRound.replyText = "证明的一行。\n\n".repeat(60);
  });
  const input = dock.locator(".sandbox-dock-input");
  await input.fill("长证明");
  await input.press("Enter");
  await expect(dock.locator(".role-agent .sandbox-turn-status")).toHaveText("已完成");
  const log = dock.locator(".sandbox-dock-log");
  await log.evaluate((el) => {
    el.scrollTop = 120;
    el.dispatchEvent(new Event("scroll"));
  });

  // Switch to a new thread d2 and return to d1: reading position around 120px is restored!
  await dock.locator(".sandbox-dock-new-thread").click();
  await dock.locator(".pi-thread-trigger").click();
  await dock.locator('.pi-thread-item[data-thread-id="d1"]').click();
  expect(await log.evaluate((el) => el.scrollTop)).toBeGreaterThan(80);
  expect(await log.evaluate((el) => el.scrollTop)).toBeLessThan(180);

  await dock.getByRole("button", { name: "继续此对话" }).click();
  await log.evaluate((el) => {
    el.scrollTop = 20;
    el.dispatchEvent(new Event("scroll"));
  });
  await external(page, "d1", "pad-long", "start");
  await external(page, "d1", "pad-long", "end");
  await expect(dock.locator(".pi-thread-signal")).toContainText("新回复");
  expect(await log.evaluate((el) => el.scrollTop)).toBeCloseTo(20, 0);
  await dock.locator(".pi-thread-signal").click();
  await expect(dock.locator(".role-agent").last()).toContainText("投影分量");
  await expect(dock.locator(".pi-thread-signal")).toBeHidden();
});

test("PI-1 a normal send shows progress on a narrow dock without moving the heading", async ({
  page,
}) => {
  await page.setViewportSize({ width: 780, height: 650 });
  await page.emulateMedia({ reducedMotion: "reduce" });
  const dock = await open(page);
  await page.evaluate(() => {
    window.appHarness.sandboxRound.gapMs = 1250;
  });
  const input = dock.locator(".sandbox-dock-input");
  await input.fill("用一个例子解释正交补 ".repeat(12));
  await input.press("Enter");
  await expect(dock.locator(".pi-thread-signal")).toContainText("进行中");
  await dock.locator(".pi-thread-trigger").click();
  const row = dock.locator(".pi-thread-item").first();
  await expect(row).toHaveAttribute("data-state", "running");
  await expect(row.locator(".pi-thread-mark")).toHaveCSS("animation-name", "none");
  const search = dock.locator(".pi-thread-search");
  await search.dispatchEvent("keydown", { key: "Enter", isComposing: true });
  await expect(search).toBeFocused();
  await expect(row).toHaveAttribute("data-state", "unread", { timeout: 10000 });
  await expect(search).toBeFocused();
  expect(await row.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBeTruthy();
  await row.click();
  await expect(dock.locator(".pi-thread-signal")).toBeHidden();
  await expect(input).toBeVisible();
});

test("PI-1 per-thread drafts preserve @ cite chips across remote threads and window reloads", async ({
  page,
}) => {
  await page.goto("/tests/app.html");
  await page.locator("#sandbox-button").click();
  page.once("dialog", (dialog) => void dialog.accept());
  await Promise.all([
    page.waitForEvent("load"),
    page.getByRole("button", { name: "在本窗口打开…" }).click(),
  ]);
  await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
  const dock = page.locator(".sandbox-dock");
  const input = dock.locator(".sandbox-dock-input");
  await expect(dock.locator(".sandbox-dock-status")).toContainText("Codex");
  await expect(input).toBeFocused();

  // Pick a real @ mention chip (`引理 1.4`) into d1's unsent draft.
  // Commit CJK via insertText (like an IME) so WebKit contenteditable keeps caret order.
  await input.click();
  await page.keyboard.insertText("还没发出的想法 ");
  await page.keyboard.type("@");
  await expect(page.locator(".sandbox-composer-menu")).toBeVisible();
  await page.keyboard.insertText("引理");
  await page.keyboard.press("Enter");
  await expect(input.locator(".sandbox-composer-chip")).toHaveCount(1);
  await expect(input.locator(".sandbox-composer-chip")).toHaveText("引理 1.4");

  // Remote tablet starts a new active thread d2 on `sbx_demo`.
  await page.evaluate(() => {
    const { emitDialogue, dialogueThreads, transcript } = window.appHarness.dialogueFixture;
    const session = { sandbox_session_id: "sbx_demo" };
    dialogueThreads.threads.push({ thread_id: "d2", created_at: new Date().toISOString() });
    dialogueThreads.active = "d2";
    const user = { ts: new Date().toISOString(), thread_id: "d2", round_id: "pad-s1", role: "user", text: "〔检查〕手稿" };
    transcript.push(user);
    emitDialogue({ kind: "transcript", ...session, entry: user });
    emitDialogue({ kind: "round_started", ...session, round_id: "pad-s1", thread_id: "d2", source: "pad" });
    const agent = { ts: new Date().toISOString(), thread_id: "d2", round_id: "pad-s1", role: "agent", outcome: "completed", text: "已检查。" };
    transcript.push(agent);
    emitDialogue({ kind: "transcript", ...session, entry: agent });
    emitDialogue({ kind: "round_finished", ...session, round_id: "pad-s1" });
  });
  await expect(dock.locator(".pi-thread-trigger")).toHaveAttribute("data-thread-id", "d1");
  await dock.locator(".pi-thread-signal").click();
  await expect(input).not.toContainText("还没发出的想法");
  await expect(input.locator(".sandbox-composer-chip")).toHaveCount(0);

  // Reload window (simulating app restart) with backend still on d2, then reactivate d1:
  // both text and @ cite chip restore from persisted per-thread drafts!
  await page.reload();
  await expect(page.locator(".topbar .sandbox-banner")).toBeVisible();
  await page.evaluate(() => {
    const { dialogueThreads } = window.appHarness.dialogueFixture;
    dialogueThreads.threads.push({ thread_id: "d2", created_at: new Date().toISOString() });
    dialogueThreads.active = "d2";
  });
  await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
  await dock.locator(".pi-thread-trigger").click();
  await dock.locator('.pi-thread-item[data-thread-id="d1"]').click();
  await dock.getByRole("button", { name: "继续此对话" }).click();
  await expect(input).toContainText("还没发出的想法");
  await expect(input.locator(".sandbox-composer-chip")).toHaveCount(1);
  await expect(input.locator(".sandbox-composer-chip")).toHaveText("引理 1.4");
});
