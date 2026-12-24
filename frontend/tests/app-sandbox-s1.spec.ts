import { expect, test } from "@playwright/test";

test.describe("S1 sandbox shell", () => {
  test.beforeEach(async ({ page }) => {
    await page.setViewportSize({ width: 1400, height: 860 });
    await page.goto("/tests/app.html");
    await expect(page.locator("#sandbox-button")).toBeVisible();
  });

  test("mother window has no sandbox banner", async ({ page }) => {
    await expect(page.locator(".sandbox-banner")).toHaveCount(0);
    await expect(page.locator(".shell")).not.toHaveClass(/is-sandbox/);
  });

  test("harness selector switches to OpenCode and explains approval-layer isolation", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    await dock.locator(".pi-runtime-trigger").click();
    const selector = dock.getByRole("combobox", { name: "选择执行器" });
    await expect(selector).toHaveValue("codex");
    const warning = dock.locator(".sandbox-dock-backend-warning");
    await expect(warning).toBeHidden();
    await selector.selectOption("opencode");
    await expect(warning).toBeVisible();
    await expect(warning).toContainText("隔离弱于 Codex");
    await expect(warning).toContainText("可读取工作区和已授权目录");
    await expect(warning).toContainText("仅可写入 scratch（由 Mathscape 审批层检查）");
    await expect(warning).toContainText("shell 和网络工具已禁用");
    await expect(warning).toContainText("没有系统级沙箱");
    await expect(dock.locator(".sandbox-dock-status")).toContainText("本机 OpenCode 1.19.6");
    await expect(dock.locator(".sandbox-dock-effort-select")).toBeHidden();
    await dock.locator(".sandbox-dock-model-select").selectOption("gpt-alt");
    await expect(dock.locator(".sandbox-dock-model-select")).toHaveValue("gpt-alt");
    await expect(selector).toHaveValue("opencode");
    await page.screenshot({ path: "../.test-runs/opencode-dialogue.png" });
    await selector.selectOption("codex");
    await expect(warning).toBeHidden();
    await expect(dock.locator(".sandbox-dock-status")).toContainText("本机 Codex");
  });

  test("unavailable harness is labelled and cannot be selected", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.waitForFunction(() => Boolean(window.appHarness));
    await page.evaluate(() => {
      const backend = window.appHarness.harnessBackends.find((item) => item.backend === "opencode")!;
      backend.available = false;
      backend.probes[0].state = "missing";
    });
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    await page.locator(".sandbox-dock .pi-runtime-trigger").click();
    const selector = page.getByRole("combobox", { name: "选择执行器" });
    await expect(selector).toHaveValue("codex");
    const option = selector.locator('option[value="opencode"]');
    await expect(option).toHaveJSProperty("disabled", true);
    await expect(option).toHaveText("OpenCode（未安装或不可用）");
    await selector.press("ArrowDown");
    await expect(selector).toHaveValue("codex");
  });

  test("entering asks first; declining keeps the mother workspace", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    const messages: string[] = [];
    page.once("dialog", (dialog) => { messages.push(dialog.message()); void dialog.dismiss(); });
    await page.getByRole("button", { name: "在本窗口打开…" }).click();
    await expect.poll(() => messages.length).toBe(1);
    expect(messages[0]).toContain("sbx_demo");
    expect(messages[0]).toContain("/sandbox/sessions/sbx_demo/workspace");
    expect(await page.evaluate(() => window.appHarness.sandboxCalls.length)).toBe(0);
    await expect(page.locator(".sandbox-banner")).toHaveCount(0);
  });

  test("enter → banner in top bar → dialogue round with process cards → return", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);

    const banner = page.locator(".topbar .sandbox-banner");
    await expect(banner).toBeVisible();
    await expect(banner).toContainText("沙箱");
    await expect(banner).toContainText("sbx_demo");
    await expect(page.locator(".shell")).toHaveClass(/is-sandbox/);

    await banner.getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    await expect(dock).toBeVisible();
    await expect(dock.locator(".sandbox-dock-status")).toHaveText("本机 Codex 0.124.0 · 8 个 Mathscape 工具");
    const runtimeTrigger = dock.locator(".pi-runtime-trigger");
    await expect(runtimeTrigger).toContainText("gpt-test");
    await runtimeTrigger.click();
    const modelSelect = dock.locator(".sandbox-dock-model-select");
    await expect(modelSelect).toBeVisible();
    await expect(modelSelect).toHaveValue("gpt-test");
    await modelSelect.selectOption("gpt-alt");
    await expect(modelSelect).toHaveValue("gpt-alt");
    await expect(runtimeTrigger).toContainText("gpt-alt");
    await runtimeTrigger.click();
    await expect.poll(async () => {
      const calls = await page.evaluate(() => window.appHarness.sandboxCalls.map((c) => c.command));
      return calls;
    }).toContain("set_model");
    // A2: sidebar by default — beside the map, not over it.
    await expect(dock).toHaveClass(/is-sidebar/);
    await expect(page.locator(".shell")).toHaveClass(/has-sandbox-sidebar/);
    await expect(dock.locator(".sandbox-dock-side-resize")).toBeVisible();
    await expect(dock.locator(".sandbox-dock-resize")).toBeHidden();
    await expect.poll(async () => {
      const grid = (await page.locator(".workspace-grid").boundingBox())!;
      const side = (await dock.boundingBox())!;
      return grid.x + grid.width <= side.x + 1;
    }).toBe(true);
    await dock.getByRole("button", { name: "改为浮动窗口" }).click();
    await expect(dock).toHaveClass(/is-floating/);
    await expect(page.locator(".shell")).not.toHaveClass(/has-sandbox-sidebar/);
    await expect(dock.locator(".sandbox-dock-resize")).toBeVisible();
    await dock.getByRole("button", { name: "停靠到右侧栏（与地图同屏）" }).click();
    await expect(dock).toHaveClass(/is-sidebar/);
    await dock.locator("button[title=\"收起为浮动入口\"]").click();
    await expect(page.locator(".shell")).not.toHaveClass(/has-sandbox-sidebar/);
    await expect(dock).toBeHidden();
    const floatHandle = page.getByRole("button", { name: "展开沙箱对话" });
    await expect(floatHandle).toBeVisible();
    await expect(floatHandle.locator("svg.pi-mascot-svg")).toBeVisible();
    await expect(floatHandle.locator(".pi-bot-variant--obsidian")).toBeVisible();
    await expect(floatHandle.locator(".pi-bot-variant--parchment")).toBeHidden();
    await page.locator("#theme-toggle-button").click();
    await expect(floatHandle.locator(".pi-bot-variant--parchment")).toBeVisible();
    await expect(floatHandle.locator(".pi-bot-variant--obsidian")).toBeHidden();
    await page.locator("#theme-toggle-button").click();
    await expect(floatHandle.locator(".pi-bot-variant--slate")).toBeVisible();
    await page.locator("#theme-toggle-button").click();
    await expect(floatHandle.locator(".pi-bot-variant--obsidian")).toBeVisible();
    await floatHandle.click();
    await expect(dock).toBeVisible();
    await expect(dock).toHaveClass(/is-sidebar/);
    await page.evaluate(() => {
      window.appHarness.sandboxRound.delayMs = 40;
      window.appHarness.sandboxRound.gapMs = 1200;
    });
    await dock.locator(".sandbox-dock-input").fill("紧集在哪？");
    await dock.getByRole("button", { name: "发送" }).click();
    await expect(dock.locator(".sandbox-line.role-user")).toHaveText(/紧集在哪？/);
    const live = dock.locator(".sandbox-line.is-live");
    await expect(live.locator(".sandbox-turn-status")).toHaveText("正在调用 workspace.search");
    await expect(live.locator(".sandbox-step.is-running .sandbox-step-badge")).toHaveText("进行中");
    await expect(live.locator(".sandbox-step-title")).toHaveText(["MCP 工具 8/8", "workspace.search"]);
    const agent = dock.locator(".sandbox-line.role-agent");
    await expect(agent.locator(".sandbox-line-text")).toHaveText(/定理 3\.2/);
    await expect(agent.locator(".sandbox-turn-status")).toHaveText("已完成");
    const summary = agent.locator(".sandbox-process-summary");
    await expect(summary).toContainText("已完成 1 步");
    await expect(summary).toContainText("120/30 tokens");
    await expect(agent.locator(".sandbox-step")).toHaveCount(0);
    await summary.click();
    await expect(agent.locator(".sandbox-step-title")).toHaveText(["MCP 工具 8/8", "workspace.search"]);
    await expect(agent.locator(".sandbox-process-usage")).toHaveText("用量：输入 120 · 输出 30");
    await agent.locator(".sandbox-step-head").nth(1).click();
    await expect(agent.locator(".sandbox-step-pre").first()).toContainText("query=紧集");
    await expect(dock.getByRole("button", { name: "发送" })).toBeEnabled();
    await page.evaluate(() => {
      window.appHarness.sandboxRound.delayMs = 30;
      window.appHarness.sandboxRound.gapMs = 0;
    });
    await page.screenshot({ path: "../.test-runs/sandbox-s1.png" });

    const prompts: string[] = [];
    page.once("dialog", (dialog) => { prompts.push(dialog.message()); void dialog.accept(); });
    await Promise.all([page.waitForEvent("load"), banner.getByRole("button", { name: "返回母工作区" }).click()]);
    expect(prompts[0]).toContain("返回母工作区");
    await expect(page.locator("#sandbox-button")).toBeVisible();
    await expect(page.locator(".sandbox-banner")).toHaveCount(0);
  });

  test("new dialogue thread clears the agent context but keeps the sandbox copy", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    await page.evaluate(() => {
      window.appHarness.sandboxRound.delayMs = 20;
      window.appHarness.sandboxRound.gapMs = 0;
    });
    const picker = dock.locator(".pi-thread-trigger");
    const view = async (id: string) => {
      await picker.click();
      await dock.locator(`.pi-thread-item[data-thread-id="${id}"]`).click();
    };
    await expect(picker).toHaveText("对话 1");
    await picker.click();
    await expect(dock.locator(".pi-thread-item")).toHaveCount(1);
    await dock.locator(".pi-thread-search").press("Escape");

    await dock.locator(".sandbox-dock-input").fill("调试旧功能");
    await dock.getByRole("button", { name: "发送" }).click();
    await expect(dock.locator(".sandbox-line.role-agent .sandbox-turn-status")).toHaveText("已完成");

    await dock.getByRole("button", { name: "新对话" }).click();
    await expect(picker).toHaveText("对话 2");
    await expect(picker).toHaveAttribute("data-thread-id", "d2");
    await expect(dock.locator(".sandbox-line")).toHaveCount(0);
    await expect(dock.locator(".sandbox-empty")).toContainText("沙箱副本里的状态都还在");

    await dock.locator(".sandbox-dock-input").fill("新问题");
    await dock.getByRole("button", { name: "发送" }).click();
    await expect(dock.locator(".sandbox-line.role-agent .sandbox-turn-status")).toHaveText("已完成");
    await expect(dock.locator(".sandbox-line.role-user")).toHaveText([/新问题/]);

    // Inactive thread preview: offers both "继续此对话" and "回到当前对话".
    await view("d1");
    await expect(dock.locator(".sandbox-line.role-user")).toHaveText([/调试旧功能/]);
    await expect(dock.locator(".sandbox-dock-readonly")).toBeVisible();
    await expect(dock.getByRole("button", { name: "继续此对话" })).toBeEnabled();
    await expect(dock.getByRole("button", { name: "发送" })).toBeDisabled();
    await dock.getByRole("button", { name: "回到当前对话" }).click();
    await expect(picker).toHaveAttribute("data-thread-id", "d2");
    await expect(dock.locator(".sandbox-dock-readonly")).toBeHidden();
    await expect(dock.getByRole("button", { name: "发送" })).toBeEnabled();

    // Reactivate earlier thread d1 and continue chatting on d1 without mixing into d2.
    await view("d1");
    await dock.getByRole("button", { name: "继续此对话" }).click();
    await expect(picker).toHaveText("调试旧功能");
    await expect(picker).toHaveAttribute("data-thread-id", "d1");
    await expect(dock.locator(".sandbox-dock-readonly")).toBeHidden();
    await expect(dock.getByRole("button", { name: "发送" })).toBeEnabled();

    await dock.locator(".sandbox-dock-input").fill("回到对话1追问");
    await dock.getByRole("button", { name: "发送" }).click();
    await expect(dock.locator(".sandbox-line.role-agent .sandbox-turn-status").last()).toHaveText("已完成");
    await expect(dock.locator(".sandbox-line.role-user")).toHaveText([/调试旧功能/, /回到对话1追问/]);

    // Switching view back to d2 shows d2's isolated messages and is now inactive until switched.
    await view("d2");
    await expect(dock.locator(".sandbox-line.role-user")).toHaveText([/新问题/]);
    await expect(dock.locator(".sandbox-dock-readonly")).toBeVisible();

    const commands = await page.evaluate(() => window.appHarness.sandboxCalls.map((c) => c.command));
    expect(commands.filter((c) => c === "new_thread")).toHaveLength(1);
    expect(commands.filter((c) => c === "activate_thread")).toHaveLength(1);
  });

  test("default desktop keeps the dock, reader and wrapped controls in separate space", async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 820 });
    await page.evaluate(() => localStorage.setItem("mathscape.theme", "parchment"));
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    const grid = page.locator(".workspace-grid");
    const canvas = page.locator(".canvas-panel");
    await expect(grid).toHaveClass(/sources-compact/);
    await expect(grid).toHaveClass(/sources-collapsed/);
    const main = (await canvas.boundingBox())!;
    expect(main.width).toBeGreaterThanOrEqual(500);
    const side = (await dock.boundingBox())!;
    const inspector = (await page.locator(".detail-panel").boundingBox())!;
    expect(main.x + main.width).toBeLessThanOrEqual(inspector.x + 1);
    expect(inspector.x + inspector.width).toBeLessThanOrEqual(side.x + 1);
    const toolbar = (await page.locator(".canvas-toolbar").boundingBox())!;
    expect(toolbar.height).toBeLessThan(150);
    for (const button of await page.locator(".preset-button").all()) {
      const box = (await button.boundingBox())!;
      expect(box.x).toBeGreaterThanOrEqual(toolbar.x);
      expect(box.x + box.width).toBeLessThanOrEqual(toolbar.x + toolbar.width);
      expect(box.y + box.height).toBeLessThanOrEqual(toolbar.y + toolbar.height);
    }
    const headerFits = await page.locator(".topbar").evaluate((header) => {
      const boxes = Array.from(header.children).map((child) => child.getBoundingClientRect());
      return boxes.every((box, index) => !index || box.left >= boxes[index - 1].right - 1);
    });
    expect(headerFits).toBe(true);
    await expect(page.locator(".topbar-actions #ink-button")).toBeVisible();
    await expect(page.locator('.preset-button[data-preset="study"]')).toBeVisible();

    // The temporary source drawer remains usable without narrowing the content
    // or overwriting the normal directory preference.
    const sourceToggle = page.locator("#toggle-sources");
    await sourceToggle.click();
    await expect(sourceToggle).toHaveAttribute("aria-expanded", "true");
    expect((await canvas.boundingBox())!.width).toBe(main.width);
    expect(await page.evaluate(() => localStorage.getItem("mathscape:sources-collapsed"))).toBeNull();
    await page.keyboard.press("Escape");
    await expect(sourceToggle).toHaveAttribute("aria-expanded", "false");
    await page.evaluate(() => window.dispatchEvent(new CustomEvent("mathscape:open-source", {
      detail: { artifactId: "md-1", conversionId: "c1", title: "正确表述.md" },
    })));
    const reader = page.locator("#reader");
    await expect(reader).toBeVisible();
    const paper = (await reader.boundingBox())!;
    expect((await page.locator(".canvas-toolbar").boundingBox())!.height).toBeLessThan(150);
    expect(paper.width).toBeGreaterThanOrEqual(500);
    expect(paper.y).toBeGreaterThanOrEqual(toolbar.y + toolbar.height - 1);
    expect(paper.x + paper.width).toBeLessThanOrEqual(side.x);

    await dock.getByRole("button", { name: "关闭对话", exact: true }).click();
    await expect(grid).not.toHaveClass(/sources-compact/);
    await expect(sourceToggle).toHaveAttribute("aria-expanded", "true");
  });

  test("sidebar width and dock mode persist across reloads; floating still drags", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    const banner = page.locator(".topbar .sandbox-banner");
    await banner.getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    await expect(dock).toHaveClass(/is-sidebar/);
    const before = (await dock.boundingBox())!;
    expect(Math.round(before.width)).toBe(420);
    const topbar = (await page.locator(".topbar").boundingBox())!;
    expect(Math.round(before.y)).toBe(Math.round(topbar.y + topbar.height));
    const gridBefore = (await page.locator(".workspace-grid").boundingBox())!;

    const handle = dock.locator(".sandbox-dock-side-resize");
    const hb = (await handle.boundingBox())!;
    await page.mouse.move(hb.x + hb.width / 2, hb.y + 200);
    await page.mouse.down();
    await page.mouse.move(hb.x + hb.width / 2 - 100, hb.y + 200, { steps: 5 });
    await page.mouse.up();
    await expect.poll(async () => Math.round((await dock.boundingBox())!.width)).toBe(520);
    await expect.poll(async () => Math.round((await page.locator(".workspace-grid").boundingBox())!.width))
      .toBe(Math.round(gridBefore.width) - 100);
    await handle.focus();
    await page.keyboard.press("ArrowRight");
    await expect.poll(async () => Math.round((await dock.boundingBox())!.width)).toBe(496);
    expect(await page.evaluate(() => localStorage.getItem("mathscape:sandbox-dialogue-sidebar-width"))).toBe("496");

    // Header does not drag the sidebar.
    const header = dock.locator(".sandbox-dock-header");
    const h = (await header.boundingBox())!;
    await page.mouse.move(h.x + 20, h.y + 8);
    await page.mouse.down();
    await page.mouse.move(h.x - 200, h.y + 100, { steps: 4 });
    await page.mouse.up();
    expect(Math.round((await dock.boundingBox())!.x)).toBe(1400 - 496);

    await page.reload();
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    await expect(dock).toHaveClass(/is-sidebar/);
    await expect.poll(async () => Math.round((await dock.boundingBox())!.width)).toBe(496);

    await dock.getByRole("button", { name: "改为浮动窗口" }).click();
    await expect(dock).toHaveClass(/is-floating/);
    const floatX = Math.round((await dock.boundingBox())!.x);
    const f = (await header.boundingBox())!;
    await page.mouse.move(f.x + 20, f.y + 8);
    await page.mouse.down();
    await page.mouse.move(f.x - 160, f.y - 60, { steps: 4 });
    await page.mouse.up();
    await expect.poll(async () => Math.round((await dock.boundingBox())!.x)).toBe(floatX - 180);
    await page.reload();
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    await expect(dock).toHaveClass(/is-floating/);
    await expect(page.locator(".shell")).not.toHaveClass(/has-sandbox-sidebar/);
    expect(await page.evaluate(() => localStorage.getItem("mathscape:sandbox-dialogue-mode"))).toBe("floating");
  });

  test("Xiao-Pi float handle is visible on startup at map bottom-right and remembers dragged coordinates across expand/collapse", async ({ page }) => {
    const floatHandle = page.getByRole("button", { name: "展开沙箱对话" });
    await expect(floatHandle).toBeVisible();

    const dockedBottomRight = async () =>
      page.evaluate(() => {
        const canvas = document.querySelector<HTMLElement>(".canvas-panel")!.getBoundingClientRect();
        const handle = document.querySelector<HTMLElement>(".sandbox-dock-float")!.getBoundingClientRect();
        return (
          handle.left + handle.width <= canvas.right &&
          handle.left > canvas.right - 140 &&
          handle.top > canvas.top + canvas.height * 0.6 &&
          handle.top + handle.height <= canvas.bottom
        );
      });

    // Startup at 1400×860 and subsequent viewport shrink to 1360×860 both keep Xiao-Pi anchored inside .canvas-panel bottom-right
    await expect.poll(dockedBottomRight).toBe(true);
    await page.setViewportSize({ width: 1360, height: 860 });
    await expect.poll(dockedBottomRight).toBe(true);

    // Enter sandbox: Xiao-Pi is immediately visible without clicking topbar [对话] first
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await expect(floatHandle).toBeVisible();
    await expect.poll(dockedBottomRight).toBe(true);

    // Drag Xiao-Pi to a custom spot and verify expanding + collapsing preserves that exact coordinate.
    // Read CSS left/top rather than boundingBox() after mouseup because :hover applies transform: translateY(-2px) scale(1.04).
    const readFloatPos = () =>
      page.evaluate(() => {
        const el = document.querySelector<HTMLElement>(".sandbox-dock-float")!;
        const cs = getComputedStyle(el);
        return { left: Math.round(parseFloat(cs.left)), top: Math.round(parseFloat(cs.top)) };
      });

    const originPos = await readFloatPos();
    const hb = (await floatHandle.boundingBox())!;
    const startX = Math.round(hb.x + hb.width / 2);
    const startY = Math.round(hb.y + hb.height / 2);
    const dx = -240;
    const dy = -180;
    const targetPos = { left: originPos.left + dx, top: originPos.top + dy };

    await page.mouse.move(startX, startY);
    await page.mouse.down();
    await page.mouse.move(startX + dx, startY + dy, { steps: 5 });
    await page.mouse.up();

    await expect.poll(readFloatPos).toEqual(targetPos);

    // Click Xiao-Pi to open dialogue, then collapse back to float: coordinate must NOT reset!
    await floatHandle.click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    await expect(dock).toBeVisible();
    await expect(floatHandle).toBeHidden();
    await dock.locator('button[title="收起为浮动入口"]').click();
    await expect(floatHandle).toBeVisible();
    await expect.poll(readFloatPos).toEqual(targetPos);

    // Reload: coordinate stays persisted
    await page.reload();
    await expect(floatHandle).toBeVisible();
    await expect.poll(readFloatPos).toEqual(targetPos);
  });

  test("a narrow window renders the sidebar preference as floating", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    await expect(dock).toHaveClass(/is-sidebar/);
    await page.setViewportSize({ width: 740, height: 760 });
    await expect(dock).toHaveClass(/is-floating/);
    await expect(page.locator(".shell")).not.toHaveClass(/has-sandbox-sidebar/);
    await page.setViewportSize({ width: 1400, height: 860 });
    await expect(dock).toHaveClass(/is-sidebar/);
    await expect(page.locator(".shell")).toHaveClass(/has-sandbox-sidebar/);
  });

  test("a real click on the model bar reaches the native picker (header drag must not swallow it)", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    await dock.locator(".pi-runtime-trigger").click();
    const modelSelect = dock.locator(".sandbox-dock-model-select");
    await expect(modelSelect).toBeEnabled();
    await expect(modelSelect.locator("option")).toHaveCount(2);
    await expect(dock.locator(".sandbox-dock-model-hint")).toBeHidden();
    await modelSelect.evaluate((select) => {
      const seen: string[] = [];
      (window as unknown as { __selectSeen: string[] }).__selectSeen = seen;
      // Bubble-phase listener on document runs after the header's handler.
      document.addEventListener("pointerdown", (event) => {
        if (event.target === select) seen.push(`pointerdown:${event.defaultPrevented ? "prevented" : "ok"}`);
      });
      select.addEventListener("mousedown", () => seen.push("mousedown"));
    });
    const box = (await modelSelect.boundingBox())!;
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await page.mouse.down();
    await expect(dock.locator(".sandbox-dock-header")).not.toHaveClass(/is-dragging/);
    await page.mouse.up();
    await page.keyboard.press("Escape");
    const seen = await page.evaluate(() => (window as unknown as { __selectSeen: string[] }).__selectSeen);
    expect(seen).toEqual(["pointerdown:ok", "mousedown"]);
  });

  test("effort follows the selected model, persists via set_effort, and locks during a round", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    await dock.locator(".pi-runtime-trigger").click();
    const modelSelect = dock.locator(".sandbox-dock-model-select");
    const effortSelect = dock.locator(".sandbox-dock-effort-select");
    await expect(effortSelect).toBeVisible();
    await expect(effortSelect).toBeEnabled();
    await expect(effortSelect).toHaveValue("high");
    await expect(effortSelect.locator("option")).toHaveText([
      "low · 低（默认）", "medium · 中", "high · 高", "xhigh · 超高", "max · 最大", "ultra · 极限",
    ]);

    await effortSelect.selectOption("ultra");
    await expect(effortSelect).toHaveValue("ultra");
    await expect.poll(() => page.evaluate(() => window.appHarness.sandboxCalls.filter((c) => c.command === "set_effort").map((c) => c.args.effort)))
      .toEqual(["ultra"]);

    // gpt-alt has no ultra: the list is rebuilt and the effort falls back to its default.
    await modelSelect.selectOption("gpt-alt");
    await expect(effortSelect.locator("option")).toHaveCount(5);
    await expect(effortSelect).toHaveValue("medium");
    await expect(effortSelect.locator("option", { hasText: "ultra" })).toHaveCount(0);

    await page.evaluate(() => { window.appHarness.sandboxRound.delayMs = 1500; });
    await dock.locator(".sandbox-dock-input").fill("紧集在哪？");
    await dock.getByRole("button", { name: "发送" }).click();
    await expect(effortSelect).toBeDisabled();
    await expect(dock.locator(".sandbox-starters")).toBeHidden();
    await expect(modelSelect).toBeDisabled();
    await expect(dock.locator(".sandbox-line.role-agent")).toHaveText(/定理 3\.2/);
    await expect(effortSelect).toBeEnabled();
    await expect(modelSelect).toBeEnabled();
    await page.evaluate(() => { window.appHarness.sandboxRound.delayMs = 30; });
  });
  test("A-PR3: cite chips jump to the map, the read path echoes, and bubbles render LaTeX", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    await expect(dock).toHaveClass(/is-sidebar/);
    const unitId = await page.evaluate(() => window.appHarness.citeUnitId);
    await page.evaluate(() => { Object.assign(window.appHarness.sandboxRound, { cite: true, delayMs: 30, gapMs: 1200 }); });

    await dock.locator(".sandbox-dock-input").fill(`看看 ${unitId} 和 $x^2$`);
    await dock.getByRole("button", { name: "发送" }).click();

    // tool_call: the seed lights up on the map while the call runs.
    await expect.poll(() => page.evaluate(() => window.appHarness.nodeClasses("r-cite-unit"))).toContain("sandbox-echo-seed");
    // tool_result: the returned node is flashed as a hit (the seed pulse is replaced).
    await expect.poll(() => page.evaluate(() => window.appHarness.nodeClasses("r-cite-unit"))).toContain("sandbox-echo-hit");

    const user = dock.locator(".sandbox-line.role-user").last();
    await expect(user.locator(".sandbox-line-text.markdown-body .katex")).toHaveCount(1);
    await expect(user.locator("button.sandbox-cite.is-map")).toHaveText("引理 1.4");

    const agent = dock.locator(".sandbox-line.role-agent").last();
    const body = agent.locator(".sandbox-line-text.markdown-body");
    await expect(body.locator(".katex")).toHaveCount(1);
    const chip = body.locator("button.sandbox-cite.is-map");
    await expect(chip).toHaveText("引理 1.4");
    await expect(chip).toHaveAttribute("data-cite-id", unitId);
    await expect(chip).toHaveAttribute("title", /source-unit\/ab12ab12…/);
    const unknown = body.locator(".sandbox-cite.is-unknown");
    await expect(unknown).toHaveCount(1);
    await expect(unknown).toHaveAttribute("title", /未在地图或本轮工具结果中找到/);
    await expect(body.locator("button.sandbox-cite.is-unknown")).toHaveCount(0);

    // Process card args are chip-ified too, with the full id kept on the chip.
    await agent.locator(".sandbox-process-summary").click();
    await agent.locator(".sandbox-step-head").nth(1).click();
    await expect(agent.locator(".sandbox-step-pre").first().locator("button.sandbox-cite")).toHaveText("引理 1.4");

    // Clicking the chip selects the node and keeps the sidebar dialogue open.
    await expect.poll(() => page.evaluate(() => window.appHarness.nodeView("r-cite-unit")?.selected)).toBe(false);
    await chip.click();
    await expect.poll(() => page.evaluate(() => window.appHarness.nodeView("r-cite-unit")?.selected)).toBe(true);
    await expect(dock).toBeVisible();
    await expect(dock).toHaveClass(/is-sidebar/);
    await expect(page.locator(".shell")).toHaveClass(/has-sandbox-sidebar/);

    await page.evaluate(() => { Object.assign(window.appHarness.sandboxRound, { cite: false, gapMs: 0 }); });
  });

  test("Composer chips: known ids chip in the input, send expands them, unknown ids stay text", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    const unitId = await page.evaluate(() => window.appHarness.citeUnitId);
    const stranger = `mathscape:source-unit/${"f".repeat(64)}`;
    const input = dock.locator(".sandbox-dock-input");
    await expect(input).toHaveClass(/is-empty/);

    // Paste: the landscape-known id becomes a short-label chip, the unknown one stays text.
    await input.click();
    await input.evaluate((el, text) => {
      const data = new DataTransfer();
      data.setData("text/plain", text);
      el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
    }, `看看 ${unitId} 和 ${stranger}`);
    const chip = input.locator(".sandbox-composer-chip");
    await expect(chip).toHaveCount(1);
    await expect(chip).toHaveText("引理 1.4");
    await expect(chip).toHaveAttribute("data-cite-id", unitId);
    await expect(chip).toHaveAttribute("contenteditable", "false");
    await expect(input).toContainText(stranger);
    await expect(input).not.toContainText(unitId);

    // Copy puts the full ids on the clipboard.
    const copied = await input.evaluate((el) => {
      const range = document.createRange();
      range.selectNodeContents(el);
      const selection = window.getSelection()!;
      selection.removeAllRanges();
      selection.addRange(range);
      const data = new DataTransfer();
      el.dispatchEvent(new ClipboardEvent("copy", { clipboardData: data, bubbles: true, cancelable: true }));
      return data.getData("text/plain");
    });
    expect(copied).toBe(`看看 ${unitId} 和 ${stranger}`);

    // Clicking the chip jumps the map to its node.
    await chip.click();
    await expect.poll(() => page.evaluate(() => window.appHarness.nodeView("r-cite-unit")?.selected)).toBe(true);

    // Typing: an id is chipped once a delimiter follows it.
    await input.evaluate((el) => {
      const range = document.createRange();
      range.selectNodeContents(el);
      range.collapse(false);
      window.getSelection()!.removeAllRanges();
      window.getSelection()!.addRange(range);
    });
    await page.keyboard.type(` 再看 ${unitId}`);
    await expect(chip).toHaveCount(1);
    await page.keyboard.type(" ");
    await expect(chip).toHaveCount(2);

    // Backspace removes a chip whole (caret right after the second chip, past the space).
    await page.keyboard.press("Backspace");
    await page.keyboard.press("Backspace");
    await expect(chip).toHaveCount(1);
    await page.keyboard.type("。");
    // Shift+Enter is a line break, not a send.
    await page.keyboard.press("Shift+Enter");
    await page.keyboard.type("第二行");

    // Double-click turns a chip back into its raw id for editing.
    await chip.first().dblclick();
    await expect(chip).toHaveCount(0);
    await expect(input).toContainText(unitId);
    // Leaving the composer chips it again.
    await dock.locator(".sandbox-dock-status").click();
    await expect(chip).toHaveCount(1);

    await page.keyboard.press("Tab");
    await input.focus();
    await page.keyboard.press("Enter");
    await expect.poll(() => page.evaluate(() => window.appHarness.sandboxCalls.filter((c) => c.command === "send").map((c) => c.args.text)))
      .toEqual([`看看 ${unitId} 和 ${stranger} 再看 。\n第二行`]);
    await expect(input).toHaveClass(/is-empty/);
    await expect(input.locator(".sandbox-composer-chip")).toHaveCount(0);
    // The sent bubble renders the full id as a reply-style chip.
    await expect(dock.locator(".sandbox-line.role-user").last().locator("button.sandbox-cite.is-map")).toHaveText("引理 1.4");
  });

  test("Composer chips: token model — trailing space, ←/→ select the chip, Backspace/Delete remove it whole", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    const unitId = await page.evaluate(() => window.appHarness.citeUnitId);
    const input = dock.locator(".sandbox-dock-input");
    const chip = input.locator(".sandbox-composer-chip");
    const selected = input.locator(".sandbox-composer-chip.is-selected");
    // Where the caret is: collapsed in a text node (an element-level position
    // right after a chip is painted at line start in WebKit), its x versus
    // the chips, the visible text, and whether any U+FEFF anchor is in the DOM.
    const caretInfo = () => input.evaluate((el) => {
      const range = window.getSelection()!.getRangeAt(0);
      const rect = range.collapsed ? range.getClientRects()[0] ?? null : null;
      const chips = Array.from(el.querySelectorAll(".sandbox-composer-chip")).map((c) => c.getBoundingClientRect());
      return {
        collapsed: range.collapsed,
        inText: range.collapsed && range.startContainer.nodeType === Node.TEXT_NODE && el.contains(range.startContainer),
        x: rect ? rect.left : null,
        chipLeft: chips.map((c) => c.left),
        chipRight: chips.map((c) => c.right),
        text: el.textContent ?? "",
        anchors: ((el.textContent ?? "").match(/\uFEFF/g) ?? []).length,
      };
    });
    const paste = (text: string) => input.evaluate((el, text) => {
      const data = new DataTransfer();
      data.setData("text/plain", text);
      el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
    }, text);
    const reset = async () => {
      await input.evaluate((el) => el.replaceChildren());
      await input.focus();
    };
    /** Caret collapsed in text right of chip `i` (and no anchor needed for it). */
    const expectAfter = async (i: number) => {
      const info = await caretInfo();
      expect(info.collapsed).toBe(true);
      expect(info.inText).toBe(true);
      expect(info.x).not.toBeNull();
      expect(info.x!).toBeGreaterThanOrEqual(info.chipRight[i] - 1);
      return info;
    };

    // Paste an id alone, then with text before it: chip + one space, caret after the space, no anchors.
    await input.click();
    for (const text of [unitId, `看看 ${unitId}`]) {
      await reset();
      await paste(text);
      await expect(chip).toHaveCount(1);
      const info = await expectAfter(0);
      expect(info.text).toBe(text === unitId ? "引理 1.4 " : "看看 引理 1.4 ");
      expect(info.anchors).toBe(0);
      expect(info.x!).toBeGreaterThan(info.chipRight[0] + 1); // past the space
    }
    // Typing continues after the space.
    await page.keyboard.type("好");
    await expect.poll(async () => (await caretInfo()).text).toBe("看看 引理 1.4 好");

    // ← from after the space: caret right after the chip, then the chip selected, then before it.
    await reset();
    await paste(`看看 ${unitId}`);
    await page.keyboard.press("ArrowLeft");
    const justAfter = await expectAfter(0);
    expect(justAfter.x!).toBeLessThanOrEqual(justAfter.chipRight[0] + 2);
    await expect(selected).toHaveCount(0);
    await page.keyboard.press("ArrowLeft");
    await expect(selected).toHaveCount(1);
    expect((await caretInfo()).collapsed).toBe(false);
    await page.keyboard.press("ArrowLeft");
    await expect(selected).toHaveCount(0);
    const before = await caretInfo();
    expect(before.collapsed).toBe(true);
    expect(before.x!).toBeLessThanOrEqual(before.chipLeft[0] + 1);
    // → mirrors: select, then right after the chip, then past the space (native).
    await page.keyboard.press("ArrowRight");
    await expect(selected).toHaveCount(1);
    await page.keyboard.press("ArrowRight");
    await expect(selected).toHaveCount(0);
    const back = await expectAfter(0);
    expect(back.x!).toBeLessThanOrEqual(back.chipRight[0] + 2);
    await page.keyboard.press("ArrowRight");
    expect((await expectAfter(0)).x!).toBeGreaterThan(back.x! + 1);

    // Backspace on the selected chip removes it whole; re-pasting lands after the chip again.
    await page.keyboard.press("ArrowLeft");
    await page.keyboard.press("ArrowLeft");
    await expect(selected).toHaveCount(1);
    await page.keyboard.press("Backspace");
    await expect(chip).toHaveCount(0);
    await expect.poll(async () => (await caretInfo()).text).toBe("看看  ");
    await paste(unitId);
    await expect(chip).toHaveCount(1);
    const repasted = await expectAfter(0);
    expect(repasted.text).toBe("看看 引理 1.4 "); // the existing space is reused
    expect(repasted.anchors).toBe(0);

    // Delete everything, then paste again: the caret is after the new chip, not at line start.
    await reset();
    await paste(unitId);
    await page.keyboard.press("Backspace"); // the space
    await page.keyboard.press("Backspace"); // the chip, whole
    await expect(chip).toHaveCount(0);
    expect((await caretInfo()).text).toBe("");
    await paste(unitId);
    await expect(chip).toHaveCount(1);
    expect((await expectAfter(0)).text).toBe("引理 1.4 ");
    await paste(unitId);
    await expect(chip).toHaveCount(2);
    await expectAfter(1);

    // Delete with the caret right before a chip removes it whole.
    await reset();
    await paste(unitId);
    for (let i = 0; i < 3; i += 1) await page.keyboard.press("ArrowLeft"); // after → selected → before
    await expect(selected).toHaveCount(0);
    await page.keyboard.press("Delete");
    await expect(chip).toHaveCount(0);
    expect((await caretInfo()).text).toBe(" ");

    // Typing over a selected chip replaces it.
    await reset();
    await paste(`看看 ${unitId}`);
    await page.keyboard.press("ArrowLeft");
    await page.keyboard.press("ArrowLeft");
    await expect(selected).toHaveCount(1);
    await page.keyboard.type("它");
    await expect(chip).toHaveCount(0);
    await expect.poll(async () => (await caretInfo()).text).toBe("看看 它 ");

    // Two chips: the caret follows the second; Backspace ×2 removes its space then the chip whole.
    await reset();
    await paste(`${unitId} ${unitId}`);
    await expect(chip).toHaveCount(2);
    await expectAfter(1);
    await page.keyboard.press("Backspace");
    await page.keyboard.press("Backspace");
    await expect(chip).toHaveCount(1);
    await expectAfter(0);

    await page.keyboard.press("Enter");
    await expect.poll(() => page.evaluate(() => window.appHarness.sandboxCalls.filter((c) => c.command === "send").map((c) => c.args.text)))
      .toEqual([unitId]); // send trims
  });

  test("Composer @ mentions: @ opens landscape suggestions, keywords filter, picking inserts a full-id chip", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    const { unitId, artId } = await page.evaluate(() => ({ unitId: window.appHarness.citeUnitId, artId: window.appHarness.citeArtId }));
    const input = dock.locator(".sandbox-dock-input");
    const chip = input.locator(".sandbox-composer-chip");
    const menu = page.locator(".sandbox-composer-menu");
    const options = menu.getByRole("option");
    const sends = () => page.evaluate(() => window.appHarness.sandboxCalls.filter((c) => c.command === "send").map((c) => c.args.text));
    const caretInfo = () => input.evaluate((el) => {
      const range = window.getSelection()!.getRangeAt(0);
      const rect = range.getClientRects()[0] ?? null;
      const chips = Array.from(el.querySelectorAll(".sandbox-composer-chip")).map((c) => c.getBoundingClientRect());
      return {
        inText: range.collapsed && range.startContainer.nodeType === Node.TEXT_NODE && el.contains(range.startContainer),
        x: rect ? rect.left : null,
        chipRight: chips.map((c) => c.right),
      };
    });

    await input.click();
    await expect(menu).toHaveCount(0);
    // Canonical-id map nodes (2) + active 32-hex live ink notes (2) are offered.
    // Commit the CJK prefix like an IME; zero-delay repeated WebKit insertText
    // commands can leave the caret between the identical characters.
    await page.keyboard.insertText("看看 ");
    await page.keyboard.type("@");
    await expect(menu).toBeVisible();
    await expect(options).toHaveCount(4);
    await expect(input).toHaveAttribute("aria-expanded", "true");
    // Filter by label, by type (中文 kind label) and by short id.
    await page.keyboard.type("紧集");
    await expect(options).toHaveCount(1);
    await expect(options.first().locator(".sandbox-composer-menu-label")).toHaveText("紧集讲义.pdf");
    await expect(options.first().locator(".sandbox-composer-menu-meta")).toHaveText(/材料文件 · artifact\/cd34cd34…/);
    for (let i = 0; i < 2; i += 1) await page.keyboard.press("Backspace");
    await expect(options).toHaveCount(4);
    await page.keyboard.type("内容单元");
    await expect(options).toHaveCount(1);
    await expect(options.first()).toHaveAttribute("data-domain-id", unitId);
    for (let i = 0; i < 4; i += 1) await page.keyboard.press("Backspace");
    await page.keyboard.type("ab12ab");
    await expect(options).toHaveCount(1);
    await expect(options.first()).toHaveAttribute("data-domain-id", unitId);
    await page.keyboard.type("zz");
    await expect(menu).toHaveCount(0);
    for (let i = 0; i < 8; i += 1) await page.keyboard.press("Backspace");
    await expect(options).toHaveCount(4);

    // ↑/↓ move the active option (wrapping); Enter picks it and does not send.
    await expect(options.nth(0)).toHaveAttribute("aria-selected", "true");
    await page.keyboard.press("ArrowDown");
    await expect(options.nth(1)).toHaveAttribute("aria-selected", "true");
    await page.keyboard.press("ArrowDown");
    await expect(options.nth(2)).toHaveAttribute("aria-selected", "true");
    await page.keyboard.press("ArrowDown");
    await expect(options.nth(3)).toHaveAttribute("aria-selected", "true");
    await page.keyboard.press("ArrowDown");
    await expect(options.nth(0)).toHaveAttribute("aria-selected", "true");
    await page.keyboard.press("ArrowUp");
    await expect(options.nth(3)).toHaveAttribute("aria-selected", "true");
    await page.keyboard.press("ArrowDown");
    await expect(options.nth(0)).toHaveAttribute("aria-selected", "true");
    await page.keyboard.type("引理");
    await expect(options).toHaveCount(1);
    await page.keyboard.press("Enter");
    await expect(menu).toHaveCount(0);
    await expect(chip).toHaveCount(1);
    await expect(chip).toHaveText("引理 1.4");
    await expect(chip).toHaveAttribute("data-cite-id", unitId);
    await expect(chip).toHaveAttribute("data-cite-node", "r-cite-unit");
    expect(await sends()).toEqual([]);
    // The caret sits in text after the chip (and the space the pick added).
    const info = await caretInfo();
    expect(info.inText).toBe(true);
    expect(info.x!).toBeGreaterThanOrEqual(info.chipRight[0] - 1);
    await page.keyboard.type("好");
    await expect.poll(() => input.evaluate((el) => (el.textContent ?? "").replace(/\uFEFF/g, ""))).toBe("看看 引理 1.4 好");

    // Tab picks too; a CJK character right before @ still opens the menu.
    await page.keyboard.type(" 和@讲义");
    await expect(options).toHaveCount(1);
    await page.keyboard.press("Tab");
    await expect(chip).toHaveCount(2);
    await expect(chip.nth(1)).toHaveAttribute("data-cite-id", artId);
    await expect(input).toBeFocused();
    const second = await caretInfo();
    expect(second.inText).toBe(true);
    expect(second.x!).toBeGreaterThanOrEqual(second.chipRight[1] - 1);

    // A mouse pick keeps focus in the composer.
    await page.keyboard.type("@");
    await options.filter({ hasText: "引理 1.4" }).click();
    await expect(chip).toHaveCount(3);
    await expect(chip.nth(2)).toHaveAttribute("data-cite-id", unitId);
    await expect(input).toBeFocused();

    // An email-ish @ does not open the menu.
    await page.keyboard.type("a@b");
    await expect(menu).toHaveCount(0);
    for (let i = 0; i < 3; i += 1) await page.keyboard.press("Backspace");

    // Click-away dismisses.
    await page.keyboard.type("@");
    await expect(menu).toBeVisible();
    await dock.locator(".sandbox-dock-status").click();
    await expect(menu).toHaveCount(0);
    // Esc dismisses (without closing the dock) and that @ stays closed while typing on.
    await input.evaluate((el) => {
      el.focus();
      const range = document.createRange();
      range.selectNodeContents(el);
      range.collapse(false);
      window.getSelection()!.removeAllRanges();
      window.getSelection()!.addRange(range);
    });
    await expect(menu).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(menu).toHaveCount(0);
    await expect(dock).toBeVisible();
    await page.keyboard.type("引");
    await expect(menu).toHaveCount(0);
    await page.keyboard.press("Backspace");
    await page.keyboard.press("Backspace");

    // Paste chipify and Backspace-deletes-chip still work alongside mentions.
    await page.keyboard.press("Backspace");
    await page.keyboard.press("Backspace");
    await expect(chip).toHaveCount(2);
    await page.keyboard.type(" ");

    // Send expands every chip back to its full id.
    await page.keyboard.press("Enter");
    await expect.poll(sends).toEqual([`看看 ${unitId} 好 和${artId}`]);
    await expect(input).toHaveClass(/is-empty/);
  });

  test("Map Scene Player: live HUD + isolate, settle restores, per-step and whole-turn replay", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    await expect(dock).toHaveClass(/is-sidebar/);
    const unitId = await page.evaluate(() => window.appHarness.citeUnitId);
    await page.evaluate(() => { Object.assign(window.appHarness.sandboxRound, { cite: true, delayMs: 30, gapMs: 1200 }); });
    const viewBefore = await page.evaluate(() => window.appHarness.viewport());

    await dock.locator(".sandbox-dock-input").fill(`看看 ${unitId}`);
    await dock.getByRole("button", { name: "发送" }).click();

    // Announce: HUD on the map with the Chinese title (map label while running).
    const hud = page.locator(".canvas-panel .scene-hud");
    await expect(hud).toBeVisible();
    await expect(hud.locator(".scene-hud-title")).toHaveText("查看节点 · 引理 1.4");
    // Isolate: the focus stays lit, everything else uses the focus-mode dim.
    await expect.poll(() => page.evaluate(() => window.appHarness.nodeClasses("r-cite-unit"))).toContain("sandbox-echo-seed");
    expect(await page.evaluate(() => window.appHarness.nodeClasses("r-cite-unit"))).not.toContain("is-out-of-focus");
    expect(await page.evaluate(() => window.appHarness.nodeClasses("r-pdf-notes"))).toContain("is-out-of-focus");
    // The map is locked while a scene plays.
    await expect(page.locator("#graph")).toHaveClass(/is-scene-playing/);
    await expect.poll(() => page.evaluate(() => window.appHarness.nodeClasses("r-cite-unit"))).toContain("sandbox-echo-hit");
    await expect(hud.locator(".scene-hud-summary")).toContainText("地图上 1 个");

    // Settle: HUD gone, dim and lock cleared, camera back where it was.
    await expect(hud).toBeHidden({ timeout: 8000 });
    await expect(page.locator("#graph")).not.toHaveClass(/is-scene-playing/);
    expect(await page.evaluate(() => window.appHarness.nodeClasses("r-pdf-notes"))).not.toContain("is-out-of-focus");
    await expect.poll(() => page.evaluate(() => window.appHarness.viewport())).toEqual(viewBefore);

    // Per-step replay from the process card.
    const agent = dock.locator(".sandbox-line.role-agent").last();
    await expect(agent.locator(".sandbox-turn-status")).toHaveText("已完成");
    await agent.locator(".sandbox-process-summary").click();
    const stepReplay = agent.locator(".sandbox-step-replay");
    await expect(stepReplay).toHaveCount(1);
    await expect(stepReplay).toBeEnabled();
    await stepReplay.click();
    await expect(hud).toBeVisible();
    await expect(hud.locator(".scene-hud-title")).toHaveText("查看节点 · 引理 1.4");
    await expect(hud.locator(".scene-hud-step")).toBeHidden();
    await expect.poll(() => page.evaluate(() => window.appHarness.nodeClasses("r-cite-unit"))).toContain("sandbox-echo-hit");
    await expect(hud).toBeHidden({ timeout: 8000 });

    // Whole-turn replay; 停止 ends it at once and restores the camera.
    const all = agent.locator(".sandbox-process-replay");
    await expect(all).toHaveText("▶ 回放全部");
    await all.click();
    await expect(hud).toBeVisible();
    await expect(page.locator("#graph")).toHaveClass(/is-scene-playing/);
    await hud.getByRole("button", { name: "停止" }).click();
    await expect(hud).toBeHidden();
    await expect(page.locator("#graph")).not.toHaveClass(/is-scene-playing/);
    expect(await page.evaluate(() => window.appHarness.nodeClasses("r-pdf-notes"))).not.toContain("is-out-of-focus");
    expect(await page.evaluate(() => window.appHarness.viewport())).toEqual(viewBefore);

    await page.evaluate(() => { Object.assign(window.appHarness.sandboxRound, { cite: false, gapMs: 0 }); });
  });
  /** Enter the sandbox, open the sidebar dock, set the harness round. */
  async function sandboxDock(page: import("@playwright/test").Page, round: Record<string, unknown>) {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    await expect(dock).toHaveClass(/is-sidebar/);
    await page.evaluate((value) => { Object.assign(window.appHarness.sandboxRound, value); }, round);
    return dock;
  }

  test("Scene Act: workspace.search types the query in the HUD, then hits land", async ({ page }) => {
    const dock = await sandboxDock(page, { act: "search", delayMs: 30, gapMs: 2500 });
    await dock.locator(".sandbox-dock-input").fill("搜一下紧集");
    await dock.getByRole("button", { name: "发送" }).click();
    const hud = page.locator(".canvas-panel .scene-hud");
    const typed = hud.locator(".scene-hud-type");
    await expect(typed).toBeVisible();
    await expect(hud.locator(".scene-hud-title")).toHaveText("搜索 · 紧集 开覆盖");
    // Mid-typing the line holds a prefix of the query; then the whole query.
    await expect(typed).toHaveClass(/is-typing/);
    const partial = await typed.locator(".scene-hud-type-text").textContent();
    expect("紧集 开覆盖".startsWith(partial ?? "x")).toBe(true);
    await expect(typed.locator(".scene-hud-type-text")).toHaveText("紧集 开覆盖");
    await expect(typed).not.toHaveClass(/is-typing/);
    // Nothing is lit before the result; then the hits light on the map.
    expect(await page.evaluate(() => window.appHarness.nodeClasses("r-cite-unit"))).not.toContain("sandbox-echo-hit");
    await expect.poll(() => page.evaluate(() => window.appHarness.nodeClasses("r-cite-unit")), { timeout: 6000 }).toContain("sandbox-echo-hit");
    await expect(typed.locator(".scene-hud-type-text")).toHaveText("紧集 开覆盖");
    await expect(hud).toBeHidden({ timeout: 8000 });
    await expect(typed).toBeHidden();
  });

  test("Scene clump: a sparse multi-node focus is pulled together while playing and glides back on settle; replay clumps again", async ({ page }) => {
    const dock = await sandboxDock(page, { act: "search", delayMs: 30, gapMs: 1500 });
    const unit = "r-cite-unit";
    const pdf = "r-pdf-notes";
    // Make the two search hits a sparse pair.
    const start = await page.evaluate(({ unit }) => window.appHarness.nodePosition(unit), { unit });
    expect(start).not.toBeNull();
    await page.evaluate(({ pdf, x, y }) => window.appHarness.setNodePosition(pdf, x, y), { pdf, x: start!.x + 1400, y: start!.y + 600 });
    const before = await page.evaluate(({ unit, pdf }) => ({ unit: window.appHarness.nodePosition(unit)!, pdf: window.appHarness.nodePosition(pdf)! }), { unit, pdf });
    const gap = (p: { unit: { x: number; y: number }; pdf: { x: number; y: number } }) => Math.hypot(p.unit.x - p.pdf.x, p.unit.y - p.pdf.y);
    const positions = () => page.evaluate(({ unit, pdf }) => ({ unit: window.appHarness.nodePosition(unit)!, pdf: window.appHarness.nodePosition(pdf)! }), { unit, pdf });
    const viewBefore = await page.evaluate(() => window.appHarness.viewport());

    await dock.locator(".sandbox-dock-input").fill("搜一下紧集");
    await dock.getByRole("button", { name: "发送" }).click();
    const hud = page.locator(".canvas-panel .scene-hud");
    await expect.poll(() => page.evaluate(() => window.appHarness.nodeClasses("r-cite-unit")), { timeout: 6000 }).toContain("sandbox-echo-hit");
    // While the hits are lit the pair sits much closer together (capped pull).
    await expect.poll(async () => gap(await positions())).toBeLessThan(gap(before) * 0.75);
    const during = await positions();
    expect(Math.hypot(during.pdf.x - before.pdf.x, during.pdf.y - before.pdf.y)).toBeLessThanOrEqual(521);
    // Settle: positions tween back to the snapshot, camera returns.
    await expect(hud).toBeHidden({ timeout: 8000 });
    await expect.poll(positions).toEqual(before);
    await expect.poll(() => page.evaluate(() => window.appHarness.viewport())).toEqual(viewBefore);

    // Replay takes the same path: clumps again, 停止 brings everything home.
    const agent = dock.locator(".sandbox-line.role-agent").last();
    await expect(agent.locator(".sandbox-turn-status")).toHaveText("已完成");
    await agent.locator(".sandbox-process-summary").click();
    await agent.locator(".sandbox-step-replay").last().click();
    await expect(hud).toBeVisible();
    await expect.poll(async () => gap(await positions())).toBeLessThan(gap(before) * 0.75);
    await hud.getByRole("button", { name: "停止" }).click();
    await expect(hud).toBeHidden();
    await expect.poll(positions).toEqual(before);
    expect(await page.evaluate(() => window.appHarness.viewport())).toEqual(viewBefore);
  });

  test("Scene Act: pdf.outline opens a 目录 window beside the PDF; settle closes it; replay reopens it", async ({ page }) => {
    const dock = await sandboxDock(page, { act: "outline", delayMs: 30, gapMs: 400 });
    await dock.locator(".sandbox-dock-input").fill("看看目录");
    await dock.getByRole("button", { name: "发送" }).click();
    const hud = page.locator(".canvas-panel .scene-hud");
    await expect(hud.locator(".scene-hud-title")).toHaveText("PDF 目录 · notes.pdf");
    const win = page.locator(".canvas-panel .scene-act[data-act='outline']");
    await expect(win).toBeVisible();
    await expect(win).toHaveClass(/is-anchored/);
    await expect(win).toHaveAttribute("data-anchor", "r-pdf-notes");
    await expect(win.locator(".scene-act-row")).toHaveCount(2);
    await expect(win.locator(".scene-act-row").nth(0)).toContainText("第一章 拓扑空间");
    await expect(win.locator(".scene-act-row").nth(0)).toContainText("第 1 页");
    await expect(win.locator(".scene-act-row").nth(1)).toContainText("1.1 紧集");
    await expect(win.locator(".scene-act-row").nth(1)).toContainText("第 2 页");
    await expect(win.locator(".scene-act-row").nth(1)).toHaveAttribute("data-level", "2");
    expect(await page.evaluate(() => window.appHarness.nodeClasses("r-pdf-notes"))).toContain("sandbox-echo-seed");
    await expect(hud).toBeHidden({ timeout: 10000 });
    await expect(win).toHaveCount(0);

    // Replay from the process card rebuilds the window from the round's events.
    const agent = dock.locator(".sandbox-line.role-agent").last();
    await expect(agent.locator(".sandbox-turn-status")).toHaveText("已完成");
    await agent.locator(".sandbox-process-replay").click();
    await expect(win).toBeVisible();
    await expect(win.locator(".scene-act-row")).toHaveCount(2);
    await hud.getByRole("button", { name: "停止" }).click();
    await expect(win).toHaveCount(0);
  });

  test("Sync ensure: a scanned-page material.read waiting on Marker plays as 解析中 until the body lands", async ({ page }) => {
    const dock = await sandboxDock(page, { act: "parsing", delayMs: 30, gapMs: 6500 });
    await dock.locator(".sandbox-dock-input").fill("读第 3–4 页");
    await dock.getByRole("button", { name: "发送" }).click();
    const hud = page.locator(".canvas-panel .scene-hud");
    await expect(hud.locator(".scene-hud-title")).toHaveText("阅读材料 · notes.pdf · 第 3–4 页");
    // The map PDF node says 解析中 → the in-flight read becomes a parsing block.
    const chip = hud.locator(".scene-hud-parsing");
    await expect(chip).toBeVisible({ timeout: 6000 });
    await expect(chip).toHaveText("解析中");
    await expect(hud).toHaveClass(/is-parsing/);
    await expect(hud.locator(".scene-hud-summary")).toContainText("解析中 第3–4页 · 等待 Marker 完成");
    expect(await page.evaluate(() => window.appHarness.nodeClasses("r-pdf-notes"))).toContain("scene-parsing");
    await expect(dock.locator(".sandbox-step-title").filter({ hasText: "解析中" })).toHaveCount(1);
    // The result lands: the chip goes, the result frame records the parse.
    await expect(hud.locator(".scene-hud-summary")).toContainText("解析完成 第3–4页", { timeout: 8000 });
    await expect(chip).toBeHidden();
    await expect(dock.locator(".sandbox-step-title").filter({ hasText: "解析中" })).toHaveCount(0);
    await expect(hud).toBeHidden({ timeout: 10000 });
    expect(await page.evaluate(() => window.appHarness.nodeClasses("r-pdf-notes"))).not.toContain("scene-parsing");
  });

  test("Scene Act: ink.page_image shows the page image at the stage corner (note is not a map node)", async ({ page }) => {
    const dock = await sandboxDock(page, { act: "page_image", delayMs: 30, gapMs: 400 });
    await dock.locator(".sandbox-dock-input").fill("看看手稿");
    await dock.getByRole("button", { name: "发送" }).click();
    const hud = page.locator(".canvas-panel .scene-hud");
    await expect(hud.locator(".scene-hud-title")).toHaveText("手稿页图 · 手稿 A · 第 1/3 页");
    const win = page.locator(".canvas-panel .scene-act[data-act='page_image']");
    await expect(win).toBeVisible();
    await expect(win).toHaveClass(/is-stage/);
    await expect(win.locator(".scene-act-title")).toHaveText("手稿 A");
    await expect(win.locator(".scene-act-meta")).toHaveText("第 1/3 页");
    const img = win.locator("img.scene-act-image");
    await expect(img).toHaveAttribute("src", /^data:image\/png;base64,/);
    await expect.poll(() => img.evaluate((node: HTMLImageElement) => node.naturalWidth)).toBe(1);
    // No fake map node for the note's document id.
    expect(await page.evaluate(() => window.appHarness.nodeClasses("ink-doc-1"))).toBeNull();
    await expect(hud).toBeHidden({ timeout: 10000 });
    await expect(win).toHaveCount(0);
  });

  test("Scene Act: ink.page_image without image bytes degrades to text meta", async ({ page }) => {
    const dock = await sandboxDock(page, { act: "page_image_meta", delayMs: 30, gapMs: 400 });
    await dock.locator(".sandbox-dock-input").fill("看看手稿");
    await dock.getByRole("button", { name: "发送" }).click();
    const hud = page.locator(".canvas-panel .scene-hud");
    await expect(hud.locator(".scene-hud-summary")).toContainText("仅元数据（无页图）");
    const win = page.locator(".canvas-panel .scene-act[data-act='page_image']");
    await expect(win).toBeVisible();
    await expect(win.locator(".scene-act-empty")).toHaveText("未取得页图（仅元数据）");
    await expect(win.locator("img")).toHaveCount(0);
  });

  test("Scene Act: pdf.page_image shows the page image beside the PDF node", async ({ page }) => {
    const dock = await sandboxDock(page, { act: "pdf_page_image", delayMs: 30, gapMs: 400 });
    await dock.locator(".sandbox-dock-input").fill("看看 PDF 页");
    await dock.getByRole("button", { name: "发送" }).click();
    const hud = page.locator(".canvas-panel .scene-hud");
    await expect(hud.locator(".scene-hud-title")).toContainText("PDF 页图");
    await expect(hud.locator(".scene-hud-title")).toContainText("第 2/5 页");
    const win = page.locator(".canvas-panel .scene-act[data-act='page_image']");
    await expect(win).toBeVisible();
    await expect(win.locator(".scene-act-title")).toHaveText("PDF 页图");
    await expect(win.locator(".scene-act-meta")).toHaveText("第 2/5 页");
    const img = win.locator("img.scene-act-image");
    await expect(img).toHaveAttribute("src", /^data:image\/png;base64,/);
    await expect.poll(() => img.evaluate((node: HTMLImageElement) => node.naturalWidth)).toBe(1);
    await expect(hud).toBeHidden({ timeout: 10000 });
    await expect(win).toHaveCount(0);
  });

  test("Scene Act: pdf.page_image without image bytes degrades to text meta", async ({ page }) => {
    const dock = await sandboxDock(page, { act: "pdf_page_image_meta", delayMs: 30, gapMs: 400 });
    await dock.locator(".sandbox-dock-input").fill("看看 PDF 页");
    await dock.getByRole("button", { name: "发送" }).click();
    const hud = page.locator(".canvas-panel .scene-hud");
    await expect(hud.locator(".scene-hud-summary")).toContainText("仅元数据（无页图）");
    const win = page.locator(".canvas-panel .scene-act[data-act='page_image']");
    await expect(win).toBeVisible();
    await expect(win.locator(".scene-act-empty")).toHaveText("未取得页图（仅元数据）");
    await expect(win.locator("img")).toHaveCount(0);
  });

  test("My questions: a deferred map refresh doesn't swallow the exploration disclosure click", async ({ page }) => {
    await page.getByRole("button", { name: "展开沙箱对话" }).click();
    const dock = page.locator(".sandbox-dock");
    await dock.getByRole("button", { name: "我的问题" }).click();
    const panel = dock.locator(".inquiry-inline");
    const input = panel.locator(".inquiry-inline-text");
    await expect(input).toBeFocused();
    await input.fill("unfinished question");
    await page.evaluate(() => {
      window.appHarness.inquiryBoard.explorations[0].title = "updated exploration";
      window.appHarness.mapChanged();
    });
    const disclosure = panel.locator(".inquiry-inline-disclosure");
    await disclosure.hover();
    await page.mouse.down();
    // Let the focusout task run between press and release. WebKit doesn't
    // focus buttons on pointer clicks, so focus alone can't protect the target.
    await page.evaluate(() => new Promise<void>(resolve => setTimeout(resolve, 0)));
    await page.mouse.up();
    await expect(disclosure).toHaveAttribute("aria-expanded", "true");
    await expect(panel.locator(".inquiry-exploration")).toContainText("updated exploration");
    await expect(input).toHaveValue("unfinished question");
  });

  test("My questions: inline panel records a question, focuses it above the composer and sends it with the message", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    const toggle = dock.getByRole("button", { name: "我的问题" });
    const panel = dock.locator(".inquiry-inline");
    await expect(toggle).toHaveAttribute("aria-expanded", "false");
    await toggle.click();
    await expect(panel).toHaveClass(/is-open/);
    await expect(toggle).toHaveAttribute("aria-expanded", "true");
    // Inline, not a modal: no dialog overlay is opened.
    await expect(page.locator(".settings-overlay.inquiry-overlay")).toHaveCount(0);
    const text = panel.locator(".inquiry-inline-text");
    await expect(text).toBeFocused();
    // Esc collapses and returns focus to the toolbar button.
    await page.keyboard.press("Escape");
    await expect(panel).not.toHaveClass(/is-open/);
    await expect(toggle).toBeFocused();

    await toggle.click();
    // Only the selected mode is explained.
    const hint = panel.locator(".inquiry-mode-hint");
    await expect(hint).toContainText("卡壳解锁");
    await expect(hint).not.toContainText("系统掌握");
    await panel.getByRole("radio", { name: "视角拓展" }).click();
    await expect(hint).toContainText("视角拓展");
    await expect(hint).not.toContainText("卡壳解锁");
    await text.fill("定理 8 的分母为什么是特征多项式？");
    await text.press("Enter");
    await expect(panel).not.toHaveClass(/is-open/);
    const capsule = dock.locator(".inquiry-focus-capsule");
    await expect(capsule).toContainText("定理 8 的分母为什么是特征多项式？");
    await expect(capsule).toContainText("视角拓展");
    await page.screenshot({ path: "../.test-runs/inquiry-focus-capsule.png" });
    // Desktop learns the focus too, so answers and handwritten turns carry it.
    await expect.poll(() => page.evaluate(() => window.appHarness.sandboxCalls.filter((c) => c.command === "set_focus").map((c) => c.args.inquiryId).at(-1)))
      .toBe("mathscape:inquiry/1");

    // The message carries the focused inquiry.
    await dock.getByRole("textbox", { name: "向沙箱里的 Agent 提问" }).fill("从哪里开始看？");
    await dock.getByRole("button", { name: "发送" }).click();
    await expect.poll(() => page.evaluate(() => window.appHarness.sandboxCalls.filter((c) => c.command === "send").map((c) => c.args.inquiryId)))
      .toEqual(["mathscape:inquiry/1"]);

    // Exploration records attach to the focused question; clearing the focus removes the capsule.
    await capsule.locator(".inquiry-focus-main").click();
    await expect(panel).toHaveClass(/is-open/);
    await panel.getByRole("button", { name: /探索记录（1）/ }).click();
    await page.screenshot({ path: "../.test-runs/inquiry-inline-panel.png" });
    await panel.getByRole("button", { name: "挂到聚焦问题" }).click();
    await expect(panel.locator(".inquiry-exploration")).toHaveCount(0);
    await expect(panel.locator(".inquiry-row")).toContainText("1 份提案");

    // Map lens: only what was built for this question stays in focus on the map.
    await panel.locator(".inquiry-row-more").click();
    await panel.getByRole("button", { name: "在地图上查看" }).click();
    const lensBar = page.locator(".inquiry-lens-bar");
    await expect(lensBar).toBeVisible();
    await expect(lensBar).toContainText("定理 8 的分母为什么是特征多项式？");
    // The harness sandbox map has the unit but not the semantic object.
    await expect(lensBar).toContainText("1/2 个对象在当前地图上");
    await expect.poll(() => page.evaluate(() => window.appHarness.nodeClasses("r-unit-thm"))).not.toContain("is-out-of-focus");
    await expect.poll(() => page.evaluate(() => window.appHarness.nodeClasses("r-pdf-notes"))).toContain("is-out-of-focus");
    await expect(capsule.getByRole("button", { name: "地图" })).toHaveAttribute("aria-pressed", "true");
    await page.screenshot({ path: "../.test-runs/inquiry-map-lens.png" });
    // A node focus and the lens share the focus bar: entering one leaves the other.
    await page.evaluate(() => window.appHarness.selectNode("r-unit-thm"));
    await page.locator("#node-detail").getByRole("button", { name: "以此为中心聚焦" }).click();
    await expect(page.locator("#focus-bar")).toBeVisible();
    await expect(lensBar).toBeHidden();
    await expect(capsule.getByRole("button", { name: "地图" })).toHaveAttribute("aria-pressed", "false");
    expect(await page.evaluate(() => window.appHarness.withClass("is-focus-root"))).toEqual(["r-unit-thm"]);
    await capsule.getByRole("button", { name: "地图" }).click();
    await expect(lensBar).toBeVisible();
    await expect(page.locator("#focus-bar")).toBeHidden();
    expect(await page.evaluate(() => window.appHarness.withClass("is-focus-root"))).toEqual([]);
    await expect.poll(() => page.evaluate(() => window.appHarness.nodeClasses("r-pdf-notes"))).toContain("is-out-of-focus");
    await lensBar.getByRole("button", { name: "退出透镜" }).click();
    await expect(lensBar).toBeHidden();
    await expect.poll(() => page.evaluate(() => window.appHarness.nodeClasses("r-pdf-notes"))).not.toContain("is-out-of-focus");
    await expect(capsule.getByRole("button", { name: "地图" })).toHaveAttribute("aria-pressed", "false");
    await expect(panel.getByRole("button", { name: "在地图上查看" })).toBeVisible();
    await page.keyboard.press("Escape");
    await capsule.getByRole("button", { name: "取消聚焦" }).click();
    await expect(dock.locator(".inquiry-focus-capsule")).toHaveCount(0);
    await expect.poll(() => page.evaluate(() => window.appHarness.sandboxCalls.filter((c) => c.command === "set_focus").map((c) => c.args.inquiryId).at(-1)))
      .toBeNull();
  });

  test("Receipts: keep a message, tell 小π, self-assess and mark the question understood", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    const panel = dock.locator(".inquiry-inline");
    const toggle = dock.getByRole("button", { name: "我的问题" });
    await toggle.click();
    await panel.locator(".inquiry-inline-text").fill("形式幂级数的除法为什么不需要收敛？");
    await panel.locator(".inquiry-inline-text").press("Enter");
    await expect(dock.locator(".inquiry-focus-capsule")).toBeVisible();

    // The user's own message can be kept as a receipt of the focused question.
    await dock.getByRole("textbox", { name: "向沙箱里的 Agent 提问" }).fill("因为 $Q(0)=1$，可以逐系数解出逆元，不涉及极限。");
    await dock.getByRole("button", { name: "发送" }).click();
    const userLine = dock.locator(".sandbox-line.role-user").last();
    await expect(userLine).toContainText("逐系数");
    await userLine.hover();
    await userLine.getByRole("button", { name: "存为回执" }).click();
    await expect(page.locator("#toast")).toContainText("的回执");

    await toggle.click();
    await expect(panel).toHaveClass(/is-open/);
    const receipt = panel.locator(".inquiry-receipt").first();
    await expect(receipt).toContainText("复述");
    await expect(receipt).toContainText("来自对话消息");
    await expect(receipt.locator(".katex").first()).toBeVisible();
    // No understood receipt yet: marking understood is refused.
    await expect(panel.getByRole("button", { name: "标为已理解" })).toBeDisabled();

    // Tell 小π: a listening round in the dialogue; its reply comes back to the receipt.
    await receipt.getByRole("button", { name: "讲给小π听" }).click();
    await expect(panel).not.toHaveClass(/is-open/);
    await expect.poll(() => page.evaluate(() => window.appHarness.sandboxCalls.filter((c) => c.command === "listen").map((c) => c.args.receiptId)))
      .toEqual(["mathscape:inquiry-receipt/1"]);
    await expect(dock.locator(".sandbox-line.role-user").last()).toContainText("〔讲给小π听 · 复述〕");
    // Listening bubbles are not offered as receipts.
    await expect(dock.locator(".sandbox-line.role-user").last().getByRole("button", { name: "存为回执" })).toHaveCount(0);
    await expect(dock.locator(".sandbox-line.role-agent").last()).toContainText("你讲对的骨架");

    await toggle.click();
    const feedbackToggle = receipt.getByRole("button", { name: "小π的倾听反馈（1）" });
    await expect(feedbackToggle).toBeVisible();
    await feedbackToggle.click();
    await expect(receipt.locator(".inquiry-receipt-feedback")).toContainText("还缺一点");

    // The user, not 小π, decides: self-assess, then mark understood with a summary.
    await receipt.getByRole("radio", { name: "已理解" }).click();
    await expect(receipt).toHaveClass(/assess-understood/);
    await panel.getByRole("button", { name: "标为已理解" }).click();
    const summary = panel.locator(".inquiry-resolve-summary-input");
    await expect(summary).toBeFocused();
    await summary.fill("Q(0)=1 时形式逆存在");
    await summary.press("Enter");
    await expect(panel.locator(".inquiry-resolve")).toContainText("你已把这个问题标为已理解");
    await expect(panel.locator(".inquiry-resolve")).toContainText("Q(0)=1 时形式逆存在");
    await expect(panel.locator(".inquiry-row")).toContainText("已理解");

    // A code receipt keeps its indentation; a handwritten one cites a snapshot.
    await panel.getByRole("button", { name: "＋ 记一条回执" }).click();
    await panel.getByRole("radio", { name: "代码" }).click();
    await panel.getByRole("radio", { name: "Lean" }).click();
    await panel.locator(".inquiry-receipt-body").fill("theorem t : (1 : ℕ) = 1 := by\n  rfl");
    await panel.getByRole("button", { name: "保存回执" }).click();
    await expect(panel.locator(".inquiry-receipt.group-code")).toContainText("rfl");
    await panel.getByRole("button", { name: "＋ 记一条回执" }).click();
    await panel.getByRole("radio", { name: "手稿" }).first().click();
    await panel.getByRole("radio", { name: "第一章手稿 · 习题 8" }).click();
    await panel.getByRole("button", { name: "保存回执" }).click();
    await expect(panel.locator(".inquiry-receipt.group-ink")).toContainText("手稿快照：第一章手稿 · 习题 8");
    await expect.poll(() => page.evaluate(() => window.appHarness.sandboxCalls.filter((c) => c.command === "create_receipt").map((c) => (c.args.input as { form: string }).form)))
      .toEqual(["explain_back", "lean", "ink"]);
    await page.screenshot({ path: "../.test-runs/inquiry-receipts.png" });

    // Reopening keeps the receipts.
    await panel.getByRole("button", { name: "重新打开" }).click();
    await expect(panel.getByRole("button", { name: "标为已理解" })).toBeEnabled();
    await expect(panel.locator(".inquiry-receipt")).toHaveCount(3);
  });

  test("R3: a receipt covers accepted objects only, pinned to the revision the user confirmed", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    const panel = dock.locator(".inquiry-inline");
    const toggle = dock.getByRole("button", { name: "我的问题" });
    await toggle.click();
    await panel.locator(".inquiry-inline-text").fill("两本书里的 1/(1-x) 是同一个对象吗？");
    await panel.locator(".inquiry-inline-text").press("Enter");
    await expect(dock.locator(".inquiry-focus-capsule")).toBeVisible();
    if (!(await panel.evaluate(node => node.classList.contains("is-open")))) await toggle.click();
    await expect(panel).toHaveClass(/is-open/);
    if (await panel.getByRole("button", { name: "＋ 记一条回执" }).count() === 0) await panel.getByRole("button", { name: "展开详情" }).click();
    await panel.getByRole("button", { name: "＋ 记一条回执" }).click();
    await panel.locator(".inquiry-receipt-body").fill("形式幂级数只看系数，不需要收敛。");
    await panel.getByRole("button", { name: "保存回执" }).click();
    const receipt = panel.locator(".inquiry-receipt").first();
    await expect(receipt).toContainText("提案接受后");

    // After a partial accept: A and B are in the map, C is still staged; an
    // older receipt linked the whole proposal.
    const reopen = async () => {
      await toggle.click();
      await expect(panel).not.toHaveClass(/is-open/);
      await toggle.click();
      await expect(panel).toHaveClass(/is-open/);
      if (await panel.locator(".inquiry-receipt").count() === 0) await panel.getByRole("button", { name: "展开详情" }).click();
    };
    const seed = (revisionA: string) => page.evaluate((revision) => {
      const inquiry = window.appHarness.inquiryBoard.inquiries[0] as Record<string, unknown> & { serving: unknown[]; receipts: Array<Record<string, unknown>> };
      inquiry.serving = [{ changeSetId: "mathscape:change-set/r3", investigationId: "sandbox:sbx_demo", title: "【共享对齐】两种 1/(1-x)", state: "staged",
        origin: "proposal", recordedAt: "t1", objects: ["obj-a", "obj-b", "obj-c"], acceptedObjects: ["obj-a", "obj-b"] }];
      inquiry.objects = [
        { objectId: "obj-a", label: "形式幂级数 1/(1-x)", kind: "SemanticEntity", currentRevision: revision, retired: false },
        { objectId: "obj-b", label: "收敛域 |x|<1", kind: "SemanticEntity", currentRevision: "rev-b1", retired: false },
      ];
      if (!inquiry.receipts[0].legacy_seeded) {
        inquiry.receipts[0].covers = ["mathscape:change-set/r3"];
        inquiry.receipts[0].legacy_seeded = true;
      }
    }, revisionA);
    // The review page announces the accept; the open panel follows without a reopen.
    await seed("rev-a1");
    await page.evaluate(() => window.appHarness.mapChanged());
    const chips = receipt.locator(".inquiry-receipt-covers").first();
    await expect(chips.locator(".inquiry-cover-chip")).toHaveText(["形式幂级数 1/(1-x)", "收敛域 |x|<1"]);
    await expect(receipt.locator(".inquiry-cover-chip.is-legacy")).toContainText("两种 1/(1-x)");
    // Typing a new question is never re-rendered away; the refresh waits until the box loses focus.
    const box = panel.locator(".inquiry-inline-text");
    await box.fill("还没写完的问题");
    await page.evaluate(() => {
      const inquiry = window.appHarness.inquiryBoard.inquiries[0] as Record<string, unknown>;
      (inquiry.objects as Array<Record<string, unknown>>).push({ objectId: "obj-d", label: "新接受的对象 D", kind: "SemanticEntity", currentRevision: "rev-d1", retired: false });
      ((inquiry.serving as Array<Record<string, unknown>>)[0].acceptedObjects as string[]).push("obj-d");
      window.appHarness.mapChanged();
    });
    await expect(box).toBeFocused();
    await expect(box).toHaveValue("还没写完的问题");
    await expect(chips.locator(".inquiry-cover-chip")).toHaveCount(2);
    await panel.locator(".inquiry-receipt-body-view").first().click();
    await expect(chips.locator(".inquiry-cover-chip")).toHaveCount(3);
    await expect(box).toHaveValue("还没写完的问题");
    // The legacy link marks nothing on the map lens.
    const covered = () => page.evaluate(() => (window.appHarness.inquiryBoard.inquiries[0].receipts[0].covered_objects ?? []) as Array<{ object_id: string; revision_id: string }>);

    // Acting inside the panel keeps the user's place instead of jumping to the top.
    const scroller = panel.locator(".inquiry-inline-content");
    await page.setViewportSize({ width: 1400, height: 620 });
    const chipA = chips.getByRole("button", { name: "形式幂级数 1/(1-x)" });
    await chipA.scrollIntoViewIfNeeded();
    const before = await scroller.evaluate(node => node.scrollTop);
    expect(before).toBeGreaterThan(0);
    await chipA.click();
    await expect(chipA).toHaveAttribute("aria-pressed", "true");
    expect(Math.abs((await scroller.evaluate(node => node.scrollTop)) - before)).toBeLessThan(4);
    await expect.poll(covered).toEqual([{ object_id: "obj-a", revision_id: "rev-a1" }]);

    // The object is edited later: the receipt still points at what the user explained.
    await seed("rev-a2");
    await reopen();
    await expect(receipt).toContainText("对象已修改，覆盖的是旧版本");
    await expect(receipt.locator(".inquiry-cover-chip.is-changed")).toHaveCount(1);
    await receipt.screenshot({ path: "../.test-runs/inquiry-receipt-cover-changed.png" });
    await receipt.getByRole("button", { name: "按当前版本确认" }).click();
    await expect.poll(covered).toEqual([{ object_id: "obj-a", revision_id: "rev-a2" }]);
    await expect(receipt).not.toContainText("覆盖的是旧版本");

    // The earlier whole-proposal link can be removed, never re-added.
    await receipt.locator(".inquiry-cover-chip.is-legacy").click();
    await expect(receipt.locator(".inquiry-cover-chip.is-legacy")).toHaveCount(0);
    await expect.poll(() => page.evaluate(() => window.appHarness.inquiryBoard.inquiries[0].receipts[0].covers)).toEqual([]);
  });

  test("Curation: start from a question, pick from the list and import; the agent's request waits for approval", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    const panel = dock.locator(".inquiry-inline");
    const toggle = dock.getByRole("button", { name: "我的问题" });
    await toggle.click();
    await panel.locator(".inquiry-inline-text").fill("注意力为什么除以根号 d？");
    await panel.locator(".inquiry-inline-text").press("Enter");
    await toggle.click();
    await panel.locator(".inquiry-row-more").click();

    // The user's request is their approval: pick a directory and start.
    await panel.getByRole("button", { name: "取材", exact: true }).click();
    const form = panel.locator(".inquiry-curation-form");
    await expect(form.getByRole("textbox", { name: "一句话说明要找什么" })).toHaveValue("注意力为什么除以根号 d？");
    await form.getByRole("button", { name: "开始取材" }).click();
    await expect(page.locator("#toast")).toContainText("至少选一个目录");
    await form.getByRole("button", { name: "＋ 选择目录" }).click();
    await expect(form.locator(".curation-root")).toContainText("/Users/demo/notes");
    await form.getByRole("button", { name: "开始取材" }).click();
    await expect(form).toHaveCount(0);
    const created = await page.evaluate(() => window.appHarness.sandboxCalls.find((c) => c.command === "create_curation")?.args.input as Record<string, unknown>);
    expect(created).toMatchObject({ roots: ["/Users/demo/notes"], network: false, inquiry_id: "mathscape:inquiry/1" });

    await page.keyboard.press("Escape");
    await expect(panel).not.toHaveClass(/is-open/);
    // Dialogue tab stays uncluttered: only a compact single-line curation banner sits above the composer.
    const banner = dock.locator(".curation-banner");
    await expect(banner).toContainText("取材完成 · 2 份材料");
    await expect(dock.locator(".curation-deck")).toBeHidden();
    // Clicking 「查看清单」 opens the full-height 「取材」 tab.
    await banner.getByRole("button", { name: "查看清单" }).click();
    const deck = dock.locator(".curation-deck");
    await expect(deck).toBeVisible();
    const card = deck.locator(".curation-card").first();
    await expect(card).toContainText("取材 · 你发起");
    await expect(card).toContainText("取材完成");
    await expect(card.locator(".curation-summary code")).toHaveText("attn/");
    // The list lands on the shelf by itself: files the agent reads, not map material.
    await expect(card).toContainText("取材区（2）");
    await expect(card.locator(".curation-item.state-shelved")).toHaveCount(2);
    await expect(card.locator(".curation-item").first()).toContainText("/01-attention.md");
    const failed = card.locator(".curation-item.state-failed");
    await expect(failed).toContainText("未能放入取材区：请求超时");
    await failed.getByRole("button", { name: "重试" }).click();
    await expect(card).toContainText("取材区（3）");
    // Registering as source material is explicit, per item.
    await card.locator(".curation-item").first().getByRole("button", { name: "登记为来源材料" }).click();
    await expect(card.locator(".curation-item").first()).toContainText("已登记为来源材料");
    await expect(page.locator("#toast")).toContainText("已登记为来源材料");
    await card.locator(".curation-item").nth(1).getByRole("button", { name: "从取材区移除" }).click();
    await expect(card).toContainText("已从取材区移除 1 项");
    await expect(card.locator(".curation-item")).toHaveCount(2);
    const calls = await page.evaluate(() => window.appHarness.sandboxCalls.map((c) => c.command));
    expect(calls).toEqual(expect.arrayContaining(["shelve_curation", "register_shelf", "remove_shelf"]));
    await page.screenshot({ path: "../.test-runs/curation-list.png" });
    // Dismissed cards stay in the history and can be reopened.
    await card.getByRole("button", { name: "收起" }).click();
    await expect(deck.locator(".curation-card")).toHaveCount(0);
    await deck.getByRole("button", { name: "取材记录（1）" }).click();
    await deck.locator(".curation-history-row").getByRole("button", { name: "展开" }).click();
    await expect(deck.locator(".curation-card")).toHaveCount(1);
    await deck.locator(".curation-card").getByRole("button", { name: "收起" }).click();

    // Return to Dialogue tab: an agent's pending curation request still surfaces inline for approval.
    await page.keyboard.press("Escape");
    await expect(deck).toBeHidden();
    await page.evaluate(() => window.appHarness.agentCuration("sbx_demo", ["/Users/demo/notes", "/Users/demo"]));
    const request = dock.locator(".curation-banner-slot .curation-card.state-pending");
    await expect(request).toContainText("取材请求 · 来自小π");
    await expect(request).toContainText("等你批准");
    await request.locator(".curation-root").filter({ hasText: /^\/Users\/demo×$/ }).getByRole("button", { name: "移除这个目录" }).click();
    await expect(request.locator(".curation-root")).toHaveCount(1);
    await page.screenshot({ path: "../.test-runs/curation-request.png" });
    await request.getByRole("button", { name: "批准并开始" }).click();
    const decided = await page.evaluate(() => window.appHarness.sandboxCalls.find((c) => c.command === "decide_curation")?.args);
    expect(decided).toMatchObject({ approve: true, scope: { roots: ["/Users/demo/notes"] } });
    await expect(dock.locator(".curation-banner")).toContainText("取材完成");
  });

  test("Materials can be taken off the map and put back", async ({ page }) => {
    await expect.poll(() => page.evaluate(() => window.appHarness.labels()["r-md-1"])).toBeTruthy();
    page.once("dialog", (dialog) => void dialog.accept());
    await page.evaluate(() => window.appHarness.nodeContextMenu("r-md-1"));
    await page.locator(".graph-context-menu button", { hasText: "移出地图" }).click();
    await expect(page.locator("#toast")).toContainText("已移出地图");
    await expect.poll(() => page.evaluate(() => window.appHarness.labels()["r-md-1"])).toBeUndefined();
    // Only material nodes offer it (cited materials are refused by Desktop).
    await page.evaluate(() => window.appHarness.nodeContextMenu("r-unit-thm"));
    await expect(page.locator(".graph-context-menu button", { hasText: "移出地图" })).toHaveCount(0);
    await page.keyboard.press("Escape");
    // Put back from the map's own menu.
    const box = await page.locator("#graph").boundingBox();
    await page.mouse.click(box!.x + 12, box!.y + box!.height - 12, { button: "right" });
    await page.locator(".graph-context-menu button", { hasText: "恢复移出地图的材料（1）" }).click();
    await expect(page.locator("#toast")).toContainText("已恢复 1 份材料");
    await expect.poll(() => page.evaluate(() => window.appHarness.labels()["r-md-1"])).toBeTruthy();
  });

  test("user.ask Question Card: renders options + ink snapshot + note, submits structured answer, and supports dismiss", async ({ page }) => {
    const dock = await sandboxDock(page, {
      delayMs: 20,
      gapMs: 60,
      script: [
        {
          id: "ask-1",
          tool: "user.ask",
          args: {
            question: "习题 8 提到的 **定理 4** 指哪一章？是否附上你的演算草稿？",
            options: ["第一章 · 母函数定理 4", "第二章 · 计数定理 4"],
            ink_requested: true,
          },
          callAt: 10,
          resultAt: 30,
          result: {
            structuredContent: {
              status: "ok",
              question_id: "mathscape:question/q_r1_ask-1",
              state: "pending",
              next: "end_turn",
            },
          },
        },
      ],
    });

    await dock.locator(".sandbox-dock-input").fill("帮我整理习题 8");
    await dock.getByRole("button", { name: "发送" }).click();

    const card = dock.locator(".sandbox-question-card");
    await expect(card).toBeVisible();
    await expect(dock.locator(".sandbox-starters")).toBeHidden();
    await expect(card.locator(".sandbox-question-badge")).toHaveText("待你确认");
    await expect(card.locator(".sandbox-question-body")).toContainText("定理 4");

    // Pick first option, select ink snapshot, add note, and submit answer.
    const firstOpt = card.getByRole("radio").filter({ hasText: "第一章 · 母函数定理 4" });
    await firstOpt.click();
    await expect(firstOpt).toHaveAttribute("aria-checked", "true");

    const inkSelect = card.locator(".sandbox-question-ink-select");
    await expect(inkSelect).toBeVisible();
    await inkSelect.selectOption("mathscape:ink-snapshot/snap_demo_01");

    await card.locator(".sandbox-question-note").fill("以第一章有限数列母函数为准");
    await card.getByRole("button", { name: "发送回答" }).click();

    await expect(card).toHaveCount(0);
    await expect(dock.locator(".sandbox-dock-log")).toContainText("【确认：第一章 · 母函数定理 4】");
    await expect(dock.locator(".sandbox-dock-log")).toContainText("已根据你的确认继续整理提案。");

    const answerCalls = await page.evaluate(() =>
      window.appHarness.sandboxCalls.filter((c) => c.command === "answer_question").map((c) => c.args),
    );
    expect(answerCalls).toEqual([
      {
        sandboxSessionId: "sbx_demo",
        questionId: "mathscape:question/q_r1_ask-1",
        selectedOption: "第一章 · 母函数定理 4",
        text: "以第一章有限数列母函数为准",
        inkSnapshotRef: "mathscape:ink-snapshot/snap_demo_01",
      },
    ]);

    // Trigger a second question and verify "跳过" dismisses it without sending a turn.
    await dock.locator(".sandbox-dock-input").fill("顺便看看第 9 题");
    await dock.getByRole("button", { name: "发送" }).click();
    await expect(card).toBeVisible();
    await card.getByRole("button", { name: "跳过" }).click();
    await expect(card).toHaveCount(0);
    await expect(dock.locator(".sandbox-starters")).toBeVisible();
    const dismissCalls = await page.evaluate(() =>
      window.appHarness.sandboxCalls.filter((c) => c.command === "dismiss_question").map((c) => c.args),
    );
    expect(dismissCalls).toHaveLength(1);
  });

  test("workspace-native Xiao-Pi works directly on the mother workspace without entering a sandbox", async ({ page }) => {
    await expect(page.locator(".sandbox-banner")).toHaveCount(0);
    await expect(page.locator(".shell")).not.toHaveClass(/is-sandbox/);

    const floatHandle = page.getByRole("button", { name: "展开沙箱对话" });
    await expect(floatHandle).toBeVisible();
    await floatHandle.click();

    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    await expect(dock).toBeVisible();
    await expect(dock.locator(".sandbox-dock-title")).toHaveText("小π · 当前工作区");
    await expect(dock.locator(".sandbox-empty")).toContainText("本工作区的材料与地图");

    // Send a round directly in the mother workspace.
    await dock.locator(".sandbox-dock-input").fill("解释定理 3.2");
    await dock.getByRole("button", { name: "发送" }).click();
    await expect(dock.locator(".sandbox-line.role-user")).toHaveText(/解释定理 3\.2/);
    await expect(dock.locator(".sandbox-line.role-agent .sandbox-line-text")).toHaveText(/定理 3\.2/);

    const sendCalls = await page.evaluate(() =>
      window.appHarness.sandboxCalls.filter((c) => c.command === "send").map((c) => c.args),
    );
    expect(sendCalls[0]?.sandboxSessionId).toBe("workspace");

    // Create an inquiry and trigger curation directly from the mother workspace dialogue.
    const inquiryToggle = dock.getByRole("button", { name: "我的问题" });
    await inquiryToggle.click();
    const panel = dock.locator(".inquiry-inline");
    await expect(panel).toHaveClass(/is-open/);
    await panel.locator(".inquiry-inline-text").fill("为什么紧性保证极值存在？");
    await panel.locator(".inquiry-inline-text").press("Enter");
    // Adding a question focuses it and collapses the inline panel; reopen to expand details & start curation.
    await inquiryToggle.click();
    await expect(panel.locator(".inquiry-row")).toContainText("为什么紧性保证极值存在？");
    await panel.locator(".inquiry-row-more").click();
    await panel.getByRole("button", { name: "取材", exact: true }).click();
    const form = panel.locator(".inquiry-curation-form");
    await form.getByRole("button", { name: "＋ 选择目录" }).click();
    await form.getByRole("button", { name: "开始取材" }).click();
    await page.keyboard.press("Escape");
    await expect(panel).not.toHaveClass(/is-open/);
    await expect(dock.locator(".curation-banner")).toContainText("取材完成");
    await dock.getByRole("button", { name: "取材", exact: true }).click();
    await expect(dock.locator(".curation-deck .curation-card")).toBeVisible();
    await expect(dock.locator(".curation-deck .curation-item")).toHaveCount(3);
    const curationCalls = await page.evaluate(() =>
      window.appHarness.sandboxCalls.filter((c) => c.command === "create_curation").map((c) => c.args),
    );
    expect(curationCalls[0]?.sandboxSessionId).toBe("workspace");

    // Open proposal review directly against workspace:main without entering a sandbox.
    await dock.getByRole("button", { name: "审核变更" }).click();
    await expect(page.locator(".review-workspace")).toBeVisible();
    const invCalls = await page.evaluate(() =>
      window.appHarness.proposalReview.calls.filter((c) => c.command === "investigation").map((c) => c.args),
    );
    expect(invCalls.at(-1)).toEqual({ sandboxSessionId: "workspace" });
  });

  test("Slice E & F: URL prefill, dossier/INDEX shelf preview, handoff to 小π, and resolved inquiry material archive", async ({ page }) => {
    await page.getByRole("button", { name: "展开沙箱对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    await expect(dock).toBeVisible();

    // 1. Add a question containing a URL; opening 「取材」 auto-extracts the URL & enables network.
    const inquiryToggle = dock.getByRole("button", { name: "我的问题", exact: true });
    await inquiryToggle.click();
    const panel = dock.locator(".inquiry-inline");
    await panel.locator(".inquiry-inline-text").fill("请结合 https://example.org/weight-space，解释权重空间里的缩放因子");
    await panel.locator(".inquiry-inline-text").press("Enter");
    await inquiryToggle.click();
    await panel.locator(".inquiry-row-more").click();
    await panel.getByRole("button", { name: "取材", exact: true }).click();
    const form = panel.locator(".inquiry-curation-form");
    await expect(form.getByRole("textbox", { name: "网址，每行一个（需要联网）" })).toHaveValue("https://example.org/weight-space");
    await expect(form.getByRole("checkbox", { name: "允许联网" })).toBeChecked();
    await form.getByRole("button", { name: "开始取材" }).click();
    await expect(form).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(panel).not.toHaveClass(/is-open/);

    // 2. Dialogue tab shows compact banner; full header & window controls stay locked at top in every tab.
    const assertHeaderLocked = async () => {
      const dockBox = (await dock.boundingBox())!;
      const headerBox = (await dock.locator(".sandbox-dock-header").boundingBox())!;
      const modeBox = (await dock.locator(".sandbox-dock-mode").boundingBox())!;
      expect(headerBox.y).toBeGreaterThanOrEqual(dockBox.y - 1);
      expect(headerBox.height).toBeGreaterThan(40);
      expect(modeBox.y).toBeGreaterThanOrEqual(dockBox.y);
      expect(modeBox.height).toBeGreaterThanOrEqual(24);
    };
    const banner = dock.locator(".curation-banner");
    await expect(banner).toContainText("取材完成 · 2 份材料");
    await expect(dock.locator(".curation-deck")).toBeHidden();
    await assertHeaderLocked();

    // Switch to full 「取材」 tab via the banner button; verify dossier premise check, gaps, follow-ups, and locked header.
    await banner.getByRole("button", { name: "查看清单" }).click();
    const deck = dock.locator(".curation-deck");
    await expect(deck).toBeVisible();
    await assertHeaderLocked();
    const card = deck.locator(".curation-card").first();
    await expect(card).toContainText("取材完成");
    await expect(card.locator(".curation-premise")).toContainText("前提校准");
    await expect(card.locator(".curation-dossier-gap")).toContainText("LayerNorm");
    await expect(card.locator(".curation-followup-row")).toContainText("cosine attention");

    // 3. Clicking 「打开资料导览 (INDEX.md)」 opens read-only shelf preview without registering to map;
    //    clicking the inline `shelf/...` link inside INDEX.md opens the sibling shelf Markdown with KaTeX.
    await card.getByRole("button", { name: "打开资料导览 (INDEX.md)" }).click();
    const reader = page.locator("#reader");
    await expect(reader).toBeVisible();
    await expect(reader.locator(".reader-shelf-badge")).toContainText("取材区 · 只读");
    await expect(reader).toContainText("问题资料导览");
    await reader.locator(".reader-shelf-path-link").first().click();
    await expect(reader).toContainText("Scaled Dot-Product");
    await expect(reader.locator(".reader-shelf-register-btn")).toBeVisible();
    await reader.getByRole("button", { name: "← 返回当前地图" }).click();
    await expect(reader).toBeHidden();

    // 4. Clicking 「记为我的问题」 creates a user-owned sub-question; 「带着这批材料问小π」 auto-returns to Dialogue tab and sends.
    await card.locator(".curation-followup-add").click();
    await card.getByRole("button", { name: "带着这批材料问小π" }).click();
    await expect(deck).toBeHidden();
    await expect(dock.locator(".sandbox-dock-body")).toBeVisible();
    await expect(dock.locator(".sandbox-line.role-user").last()).toContainText("INDEX.md");

    // 5. Mark the original inquiry as understood (with an understood receipt); its 「问题资料区」 remains accessible!
    await inquiryToggle.click();
    await assertHeaderLocked();
    const origRow = panel.locator(".inquiry-row").filter({ hasText: "权重空间里的缩放因子" });
    await expect(panel.locator(".inquiry-row")).toHaveCount(2);
    // Ensure details are expanded for the original inquiry.
    if (await origRow.locator(".inquiry-row-details").count() === 0) {
      await origRow.locator(".inquiry-row-more").click();
    }
    await origRow.getByRole("button", { name: "记一条回执" }).click();
    await origRow.locator(".inquiry-receipt-body").fill("我用方差推导验证了除以根号 d 的原因。");
    await origRow.getByRole("button", { name: "保存回执" }).click();
    await origRow.locator(".inquiry-receipt").getByRole("radio", { name: "已理解" }).click();
    await origRow.getByRole("button", { name: "标为已理解" }).click();
    await origRow.getByRole("button", { name: "确认", exact: true }).click();
    await expect(origRow.locator(".inquiry-resolve")).toContainText("已理解");

    // Even after resolution, the learner can still open INDEX.md and shelved files directly from 「问题资料区」.
    const materials = origRow.locator(".inquiry-materials");
    await expect(materials).toBeVisible();
    await expect(materials).toContainText("问题资料区（2）");
    await materials.getByRole("button", { name: "阅读" }).first().click();
    await expect(reader).toBeVisible();
    await expect(reader).toContainText("Scaled Dot-Product");
  });

  test("sketch.propose renders isolated Astra interactive explainer with offline KaTeX, live theme sync, Pi-Lab expand, and inquiry archive replay", async ({ page }) => {
    const sketchId = `mathscape:sketch/${"7".repeat(64)}`;
    const astraSketch = {
      schema_version: "math_sketch_artifact v0",
      sketch_id: sketchId,
      spec: {
        title: "MLP 二分图连线 ↔ $W_{\\text{down}}$ 矩阵列 ↔ 残差流 $h_{16}$",
        summary: "选择 MLP 神经元 $j$ 并拖动激活标量 $a_j$，同步高亮红线束、第 $j$ 列 $w_j$ 与残差写入项。",
        html: `<style>
  .col-grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 6px; font-family: ui-monospace, monospace; font-size: 12px; }
  .col-box { border: 1px solid var(--ms-border); border-radius: 7px; padding: 6px; text-align: center; background: var(--ms-panel-deep); transition: all 140ms ease; }
  .col-box.is-hot { border-color: var(--ms-star-gold); background: var(--ms-current-bg); color: var(--ms-text); font-weight: 700; }
  .vec-val { font-size: 11px; color: var(--ms-text-muted); margin-top: 4px; }
</style>
<div id="timeline"></div>
<div class="ms-controls">
  <span class="ms-pill">选择神经元 j</span>
  <button type="button" class="ms-btn is-active" data-j="0">神经元 #1 (w₁)</button>
  <button type="button" class="ms-btn" data-j="1">神经元 #2 (w₂)</button>
  <button type="button" class="ms-btn" data-j="2">神经元 #3 (w₃)</button>
  <label class="ms-control">
    <span>a_j</span>
    <input id="aj" class="ms-slider" type="range" min="-2" max="2" step="0.5" value="1.5" />
    <span id="aj-val" class="ms-readout">1.5</span>
  </label>
</div>
<div class="ms-grid-2">
  <div class="ms-card">
    <h5 class="ms-card-title"><span>全连接二分图视角</span><span class="ms-pill">红线束 = w_j</span></h5>
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 120" width="100%">
      <g id="edges"></g>
      <circle cx="38" cy="24" r="10" fill="var(--ms-control)" stroke="var(--ms-accent)" stroke-width="1.5" id="n0" />
      <circle cx="38" cy="60" r="10" fill="var(--ms-control)" stroke="var(--ms-accent)" stroke-width="1.5" id="n1" />
      <circle cx="38" cy="96" r="10" fill="var(--ms-control)" stroke="var(--ms-accent)" stroke-width="1.5" id="n2" />
      <text x="38" y="28" text-anchor="middle" font-size="10">1</text>
      <text x="38" y="64" text-anchor="middle" font-size="10">2</text>
      <text x="38" y="100" text-anchor="middle" font-size="10">3</text>
      <rect x="178" y="16" width="44" height="88" rx="7" fill="var(--ms-panel-deep)" stroke="var(--ms-border)" />
      <text x="200" y="56" text-anchor="middle" font-size="11">h₁₆</text>
      <text x="200" y="73" text-anchor="middle" font-size="10" id="h-dim">R³</text>
    </svg>
    <div data-tex="h_{16}^{\\text{mlp}} = \\sum_{j=1}^{3} a_j w_j"></div>
  </div>
  <div class="ms-card">
    <h5 class="ms-card-title"><span>W_down 矩阵列 & 执行代码</span><span id="dyn-tex" data-tex="a_1 w_1"></span></h5>
    <div class="col-grid" id="cols"></div>
    <div id="bars"></div>
    <pre class="ms-code"><code class="ms-code-line" data-step="0">dh = h_loop - h_norm          # [d]</code><code class="ms-code-line" data-step="1">proj = u @ W_down             # [n_mlp], u · w_j</code><code class="ms-code-line" data-step="2">s = delta_a * proj            # [n_mlp], 写入打分</code></pre>
    <div id="residual-out" class="ms-readout">Δh = [1.5, 0.75, -0.75]</div>
  </div>
</div>
<script>
const W = [[1.0, 0.5, -0.5], [-0.4, 1.2, 0.2], [0.2, -0.6, 1.0]];
const scores = [0.42, 0.93, 0.18];
let active = 0;
let stepIdx = 0;
const slider = document.getElementById("aj");
const valEl = document.getElementById("aj-val");
const edgesG = document.getElementById("edges");
const colsEl = document.getElementById("cols");
const barsEl = document.getElementById("bars");
const outEl = document.getElementById("residual-out");
const dynTex = document.getElementById("dyn-tex");
const btns = Array.from(document.querySelectorAll("button[data-j]"));
const codeLines = Array.from(document.querySelectorAll(".ms-code-line"));

function render() {
  const a = Number(slider.value);
  valEl.textContent = a.toFixed(1);
  btns.forEach((b, i) => b.classList.toggle("is-active", i === active));
  codeLines.forEach((line, i) => line.classList.toggle("is-active", i === stepIdx));
  const ys = [24, 60, 96];
  const targets = [32, 60, 88];
  let svg = "";
  for (let j = 0; j < 3; j++) {
    const hot = j === active;
    for (let r = 0; r < 3; r++) {
      svg += '<line class="' + (hot ? 'ms-flow' : '') + '" x1="48" y1="' + ys[j] + '" x2="178" y2="' + targets[r] + '" stroke="' +
        (hot ? 'var(--ms-star-gold)' : 'var(--ms-border)') + '" stroke-width="' + (hot ? '2.4' : '1') + '" opacity="' + (hot ? '0.95' : '0.45') + '" />';
    }
    const circ = document.getElementById("n" + j);
    if (circ) {
      circ.setAttribute("fill", hot ? "var(--ms-selected)" : "var(--ms-control)");
      circ.setAttribute("class", hot ? "ms-pulse" : "");
    }
  }
  edgesG.innerHTML = svg;
  colsEl.innerHTML = W.map((col, j) =>
    '<div class="col-box' + (j === active ? ' is-hot' : '') + '"><div>w_' + (j + 1) + '</div><div class="vec-val">[' + col.join(", ") + ']ᵀ</div></div>'
  ).join("");
  barsEl.innerHTML = scores.map((s, j) =>
    '<div class="ms-bar-row"><span>j=' + (j + 1) + '</span><div class="ms-bar"><div class="ms-bar-fill ' + (j === active ? 'is-gold' : '') + '" style="width:' + Math.round(s * 100) + '%"></div></div><span class="ms-pill">' + s.toFixed(2) + '</span></div>'
  ).join("");
  const scaled = W[active].map((v) => (v * a).toFixed(2));
  outEl.textContent = "a_" + (active + 1) + " w_" + (active + 1) + " = [" + scaled.join(", ") + "]ᵀ";
  if (window.ms && window.ms.tex) {
    window.ms.tex(dynTex, "a_" + (active + 1) + " = " + a.toFixed(1) + ",\\; s_" + (active + 1) + " = a_" + (active + 1) + " w_" + (active + 1));
  }
}
btns.forEach((b) => b.addEventListener("click", () => { active = Number(b.dataset.j); render(); }));
slider.addEventListener("input", render);
window.ms.stepper({
  mount: "#timeline",
  steps: [
    { title: "1. 残差方向 u", caption: "循环样本减去正常样本得到 Δh" },
    { title: "2. 矩阵列投影", caption: "二分图第 j 束红线对应 W_down 第 j 列" },
    { title: "3. 锁定峰值神经元", caption: "乘以 Δa_j 后 j=2 写入分数最高" }
  ],
  onStep(idx) { stepIdx = idx; if (idx === 2) active = 1; render(); }
});
</script>`,
        epistemic_status: "illustration",
        caveats: ["本图解为 3 维微型网络示意，用于建立二分图连线与矩阵列向量 w_j 的空间同构直觉，非形式证明。"],
        illustrates: ["mathscape:semantic/mlp-down-proj"],
        inquiry_id: "mathscape:inquiry/1",
        libs: ["katex"],
      },
      diagnostics: [],
      sage_receipt_provenance: null,
      created_at: "2026-12-12T00:00:00Z",
    };

    const dock = await sandboxDock(page, {
      delayMs: 15,
      gapMs: 40,
      script: [
        {
          id: "sk-1",
          tool: "sketch.propose",
          args: { title: astraSketch.spec.title, inquiry_id: "mathscape:inquiry/1" },
          callAt: 10,
          resultAt: 30,
          result: {
            structuredContent: {
              status: "ok",
              sketch_id: sketchId,
              diagnostics: [],
              sketch: astraSketch,
            },
          },
        },
      ],
      reply: "先用这张交互图解把二分图出边束和矩阵列向量对齐，然后我们再进矩阵公式。",
    });

    await page.evaluate((s) => {
      document.documentElement.setAttribute("data-theme", "parchment");
      (window as unknown as { appHarness: { registerSketch: (sk: unknown) => void } }).appHarness.registerSketch(s);
    }, astraSketch);

    // Create mathscape:inquiry/1 so the anchored sketch appears in its archive after the turn.
    await dock.locator(".sandbox-dock-tab[data-tab='inquiries']").click();
    await dock.locator(".inquiry-inline-text").fill("Astra 博客里二分图连线和 W_down 矩阵列怎么对应？");
    await dock.locator(".inquiry-inline-text").press("Enter");
    await expect(dock.locator(".sandbox-dock-body")).toBeVisible();

    await dock.locator(".sandbox-dock-input").fill("帮我直观解释二分图连线怎么对应 W_down 的矩阵列？");
    await dock.getByRole("button", { name: "发送" }).click();
    await expect(dock.locator(".sandbox-turn-status").last()).toContainText("已完成");

    // 1. Sketch card renders inside strict sandbox="allow-scripts" iframe with epistemic badge.
    const card = dock.locator(".sandbox-sketch-card").first();
    await expect(card).toBeVisible();
    await expect(card.locator(".sandbox-sketch-epistemic")).toContainText("非形式证明");
    const iframe = card.locator("iframe.sandbox-sketch-frame");
    await expect(iframe).toHaveAttribute("sandbox", "allow-scripts");
    await expect(iframe).toHaveAttribute("referrerpolicy", "no-referrer");

    // 2. Inside the real sandboxed iframe: offline KaTeX MathML, stepper timeline, code highlight, flow edges, and non-collapsed score bars all work!
    const frame = card.frameLocator("iframe.sandbox-sketch-frame");
    await expect(frame.locator("math").first()).toBeVisible();
    await expect(frame.locator(".ms-timeline")).toContainText("1 / 3");
    await expect(frame.locator(".ms-code-line.is-active")).toContainText("dh = h_loop - h_norm");
    await expect(frame.locator("line.ms-flow")).toHaveCount(3);
    const barBox = await frame.locator(".ms-bar").first().boundingBox();
    expect(barBox && barBox.width).toBeGreaterThanOrEqual(50);

    // Step forward through the timeline -> code line & active peak neuron sync together!
    await frame.locator(".ms-timeline").getByRole("button", { name: "›" }).click();
    await expect(frame.locator(".ms-code-line.is-active")).toContainText("proj = u @ W_down");
    await frame.locator(".ms-timeline").getByRole("button", { name: "›" }).click();
    await expect(frame.locator(".ms-timeline")).toContainText("3 / 3");
    await expect(frame.locator(".ms-code-line.is-active")).toContainText("s = delta_a * proj");
    await expect(frame.locator("#residual-out")).toContainText("a_2 w_2 = [-0.60, 1.80, 0.30]ᵀ");

    await page.screenshot({ path: "../.test-runs/sketch-astra-parchment.png" });

    // 3. Expand in Pi-Lab modal and test live theme sync to Obsidian!
    await card.getByRole("button", { name: "实验台放大" }).click();
    const lab = page.locator(".pi-lab-dialog.is-sketch");
    await expect(lab).toBeVisible();
    await page.evaluate(() => document.documentElement.setAttribute("data-theme", "obsidian"));
    await expect.poll(async () => {
      return await lab.frameLocator("iframe.sandbox-sketch-frame").locator("html").getAttribute("data-theme");
    }).toBe("obsidian");
    await page.screenshot({ path: "../.test-runs/sketch-astra-lab-obsidian.png" });
    await page.keyboard.press("Escape");
    await expect(lab).toHaveCount(0);

    // 4. Inquiry archive replay: 「我的问题」 lists the anchored sketch and reopens it via read_math_sketch.
    await page.evaluate(() => document.documentElement.setAttribute("data-theme", "parchment"));
    await dock.locator(".sandbox-dock-tab[data-tab='inquiries']").click();
    const row = dock.locator(".inquiry-row").first();
    await row.locator(".inquiry-row-more").click();
    const sketchesBox = row.locator(".inquiry-sketches");
    await expect(sketchesBox).toBeVisible();
    await expect(sketchesBox).toContainText("可视化与计算实验档案（1）");
    await sketchesBox.getByRole("button", { name: "展开查看" }).click();
    await expect(page.locator(".pi-lab-dialog.is-sketch")).toBeVisible();
    const called = await page.evaluate(() =>
      window.appHarness.sandboxCalls.some((c) => c.command === "read_math_sketch"),
    );
    expect(called).toBe(true);
  });

  test("Slice G: mounted local root browse/preview/freeze, receipt shelf citations, jump-to-round, archive replay and shelf search", async ({ page }) => {
    const dock = await sandboxDock(page, { delayMs: 15, gapMs: 30, reply: "已结合挂载目录说明。" });
    await page.evaluate(() => document.documentElement.setAttribute("data-theme", "parchment"));

    // Seed one declarative Math Scene and one Sage receipt anchored to mathscape:inquiry/1.
    await page.evaluate(() => {
      const h = (window as unknown as {
        appHarness: {
          registerScene: (scene: unknown) => void;
          registerSageReceipt: (receipt: unknown) => void;
        };
      }).appHarness;
      h.registerScene({
        schema_version: "math_scene_artifact v0",
        scene_id: "mathscape:scene/" + "a".repeat(64),
        spec: {
          ir_version: "math_scene_ir v0",
          kind: "matrix_stepper",
          title: "稀疏列权重更新示意",
          subtitle: "W = W_0 - 6 u v^T",
          inquiry_id: "mathscape:inquiry/1",
          epistemic_status: "illustration",
          caveats: ["微型 2x2 矩阵示意，非形式证明"],
          matrices: [
            { id: "W", label: "W", role: "input", rows: [[{ latex: "1" }, { latex: "0" }], [{ latex: "0" }, { latex: "1" }]] },
          ],
          steps: [
            { id: "s1", title: "初始权重", caption: "修改前的权重矩阵", visible_matrices: ["W"] },
          ],
        },
        diagnostics: [],
        sage_receipt_provenance: null,
        created_at: "2026-12-15T00:00:00Z",
      });
      h.registerSageReceipt({
        schema_version: "sage_probe_receipt v0",
        receipt_id: "mathscape:sage-receipt/" + "b".repeat(64),
        profile: { id: "sympy-local", backend_kind: "sympy_fallback", version: "SymPy 1.13", fingerprint: "sha256:abc" },
        purpose: "verify_identity",
        target_refs: [],
        inquiry_id: "mathscape:inquiry/1",
        status: "ok",
        epistemic_grade: "computational_probe",
        exactness: "exact_symbolic",
        assertions: [{ name: "rank1_edit", passed: true, latex: "W = W_0 - 6 u v^\\top" }],
        structured_outputs: { latex_blocks: { W: "W_0 - 6 u v^\\top" }, numeric_tables: {} },
        diagnostics: [],
        stdout_excerpt: "",
        error_message: null,
        elapsed_ms: 14,
        code_sha256: "c".repeat(64),
        created_at: "2026-12-15T00:01:00Z",
      });
    });

    // 1. Create inquiry & mount a local directory read-only.
    await dock.locator(".sandbox-dock-tab[data-tab='inquiries']").click();
    const panel = dock.locator(".inquiry-inline");
    await panel.locator(".inquiry-inline-text").fill("本地 exp8 目录如何定位并修复循环神经元？");
    await panel.locator(".inquiry-inline-text").press("Enter");
    await dock.locator(".sandbox-dock-tab[data-tab='inquiries']").click();

    const row = panel.locator(".inquiry-row").first();
    await row.locator(".inquiry-row-more").click();
    await row.locator(".inquiry-mount-add").click();
    await expect(row.locator(".inquiry-mount-row")).toHaveCount(1);

    // 2. Browse mounted directory, preview one file in Reader, and freeze another directly.
    await row.locator(".inquiry-mount-browse").click();
    await expect(row.locator(".inquiry-mount-entry")).toHaveCount(2);
    await row.locator(".inquiry-mount-entry[data-rel-path='trajectory.md'] .inquiry-mount-preview").click();
    await expect(page.locator(".reader-mounted-preview")).toBeVisible();
    await expect(page.locator(".reader-mounted-preview")).toContainText("Exp8 Trajectory");

    // Freeze trajectory.md right from the Reader header!
    await page.locator(".reader-mounted-freeze-btn").click();
    await expect(page.locator(".reader-mounted-preview .reader-shelf-badge.is-frozen")).toBeVisible();
    await page.locator(".reader-close-overlay-btn").click();

    // Navigate into subdirectory runs/p50c and preview edit.py (left unfrozen to test resolve checklist!).
    await row.locator(".inquiry-mount-entry[data-rel-path='runs/p50c'] .inquiry-mount-entry-name").click();
    await expect(row.locator(".inquiry-mount-entry[data-rel-path='runs/p50c/edit.py']")).toBeVisible();
    await row.locator(".inquiry-mount-entry[data-rel-path='runs/p50c/edit.py'] .inquiry-mount-preview").click();
    await expect(page.locator(".reader-mounted-preview")).toContainText("def edit");
    await page.locator(".reader-close-overlay-btn").click();

    // 3. Replay anchored Math Scene and Sage Probe from the unified experiments archive.
    const archive = row.locator(".inquiry-experiments");
    await expect(archive).toContainText("可视化与计算实验档案（2）");
    await archive.locator(".inquiry-scene-replay").click();
    await expect(page.locator(".pi-lab-dialog")).toBeVisible();
    await expect(page.locator(".pi-lab-dialog")).toContainText("稀疏列权重更新示意");
    await page.keyboard.press("Escape");
    await expect(page.locator(".pi-lab-dialog")).toHaveCount(0);

    await archive.locator(".inquiry-sage-replay").click();
    await expect(page.locator(".pi-lab-dialog.is-sage")).toBeVisible();
    await expect(page.locator(".pi-lab-dialog.is-sage")).toContainText("rank1_edit");
    await page.screenshot({ path: "../.test-runs/slice-g-sage-replay.png" });
    await page.keyboard.press("Escape");

    // 4. Create a receipt citing the frozen shelf file, tell 小π, then jump back to that dialogue round!
    await row.locator(".inquiry-receipt-new").click();
    const draftBox = row.locator(".inquiry-receipt-draft");
    await draftBox.locator(".inquiry-receipt-body").fill("残差差给出方向 u，再对 MLP 输出列做稀疏秩一编辑。");
    await draftBox.locator(".inquiry-cover-chip[data-shelf-path='shelf/inq-demo/local/repo/trajectory.md']").click();
    await draftBox.locator(".inquiry-receipt-save").click();

    const receiptCard = row.locator(".inquiry-receipt").first();
    await expect(receiptCard.locator(".inquiry-shelf-ref-chip")).toContainText("trajectory.md");
    await receiptCard.getByRole("button", { name: "讲给小π听" }).click();
    await expect(dock.locator(".sandbox-line.role-agent").last()).toContainText("你讲对的骨架");

    // Open inquiry details, expand feedback, and click 「跳回原对话轮次」.
    await dock.locator(".sandbox-dock-tab[data-tab='inquiries']").click();
    await receiptCard.getByRole("button", { name: "小π的倾听反馈（1）" }).click();
    await expect(receiptCard.locator(".inquiry-feedback-jump")).toBeVisible();
    await page.screenshot({ path: "../.test-runs/slice-g-inquiry-archive.png" });
    await receiptCard.locator(".inquiry-feedback-jump").click();
    await expect(dock.locator(".sandbox-dock-body")).toBeVisible();
    await expect(dock.locator(".sandbox-line.is-jump-highlight")).toHaveCount(1);

    // 5. Self-assess Understood and resolve with optional freeze checklist containing runs/p50c/edit.py!
    await dock.locator(".sandbox-dock-tab[data-tab='inquiries']").click();
    await receiptCard.getByRole("radio", { name: "已理解" }).click();
    await row.locator(".inquiry-resolve-action").click();
    await expect(row.locator(".inquiry-resolve-freeze")).toContainText("runs/p50c/edit.py");
    await expect(row.locator(".inquiry-resolve-confirm")).toContainText("冻结所选（1）并标为已理解");
    await row.locator(".inquiry-resolve-summary-input").fill("已确认稀疏秩一编辑闭环");
    await row.locator(".inquiry-resolve-confirm").click();
    await expect(row.locator(".inquiry-resolve.is-answered")).toBeVisible();

    // 6. Workspace Search (⌘K) includes shelf hits when "包含问题资料区" is checked and opens read-only preview!
    await page.locator("#workspace-search-button").click();
    await expect(page.locator("#workspace-search-shelf")).toBeChecked();
    await page.locator("#workspace-search-input").fill("trajectory");
    const shelfGroup = page.locator(".workspace-search-group[data-kind='shelf']");
    await expect(shelfGroup).toBeVisible();
    await expect(shelfGroup.locator(".workspace-search-group-title")).toContainText("问题资料区");
    await page.screenshot({ path: "../.test-runs/slice-g-search-shelf.png" });
    await shelfGroup.locator("[role='option']").first().click();
    await expect(page.locator(".reader-shelf-preview")).toBeVisible();
  });

  test("2-level sub-inquiry decomposition, inherited read-only mounts, cleaned UI, and parent resolution (D20-D22)", async ({ page }) => {
    const dock = await sandboxDock(page, { delayMs: 15, gapMs: 30, reply: "已结合父子问题脉络说明。" });
    await page.evaluate(() => document.documentElement.setAttribute("data-theme", "parchment"));
    await dock.locator(".sandbox-dock-tab[data-tab='inquiries']").click();

    // 1. Create a broad umbrella inquiry in mastery mode.
    await dock.locator(".inquiry-inline-form .inquiry-pill", { hasText: "系统掌握" }).click();
    await dock.locator(".inquiry-inline-text").fill("补充完整机器视觉项目下的理论基础");
    await dock.locator(".inquiry-inline-form .sandbox-btn-primary").click();

    // Reopen inquiries panel and expand the umbrella inquiry.
    await dock.locator(".sandbox-dock-tab[data-tab='inquiries']").click();
    const parentRow = dock.locator(".inquiry-row").first();
    await parentRow.locator(".inquiry-row-more").click();

    // Verify D22 cleanup: no "已收窄" button in status controls, and switching mode leaves no noisy "模式变化" trail.
    await expect(parentRow.getByRole("radio", { name: "已收窄" })).toHaveCount(0);
    await parentRow.locator(".inquiry-row-details").getByRole("radio", { name: "卡壳解锁" }).first().click();
    await parentRow.locator(".inquiry-row-details").getByRole("radio", { name: "系统掌握" }).first().click();
    await expect(parentRow).not.toContainText("模式变化");

    // 2. Mount local folder on parent inquiry.
    await parentRow.locator(".inquiry-mount-add").click();
    await expect(parentRow.locator(".inquiry-mount-row")).toHaveCount(1);

    // 3. Split 2 sub-inquiries with distinct modes (unblock + perspective).
    const subSection = parentRow.locator(".inquiry-sub-section");
    await subSection.locator(".inquiry-sub-input").fill("相机径向畸变标定的投影模型");
    await subSection.getByRole("radio", { name: "卡壳解锁" }).click();
    await subSection.locator(".inquiry-sub-add-btn").click();

    await subSection.locator(".inquiry-sub-input").fill("缺陷检测里的表示视角");
    await subSection.getByRole("radio", { name: "视角拓展" }).click();
    await subSection.locator(".inquiry-sub-add-btn").click();

    // Verify 2-level indented tree and parent count badge.
    const subList = dock.locator(".inquiry-sublist");
    await expect(subList.locator(".inquiry-row.is-child")).toHaveCount(2);
    await expect(parentRow.locator(".inquiry-sub-progress")).toContainText("2 个子问题");
    await page.screenshot({ path: "../.test-runs/inquiry-sub-tree.png" });

    // 4. Focus the first sub-inquiry -> verify focus capsule breadcrumb with parent prefix.
    const firstChildRow = subList.locator(".inquiry-row.is-child").first();
    await firstChildRow.locator(".inquiry-row-main").click();
    await expect(dock.locator(".inquiry-focus-parent")).toContainText("补充完整机器视觉项目下的理论基础");
    await expect(dock.locator(".inquiry-focus-text")).toContainText("相机径向畸变标定的投影模型");

    // Open sub-inquiry details -> verify parent banner, 3-level sub-inquiry composer, and inherited read-only mount without detach.
    await dock.locator(".sandbox-dock-tab[data-tab='inquiries']").click();
    await firstChildRow.locator(".inquiry-row-more").click();
    await expect(firstChildRow.locator(".inquiry-parent-banner")).toContainText("所属上级问题");
    await expect(firstChildRow.locator(".inquiry-sub-section")).toHaveCount(1);
    const inheritedMount = firstChildRow.locator(".inquiry-mount-row.is-inherited");
    await expect(inheritedMount).toHaveCount(1);
    await expect(inheritedMount.locator(".inquiry-mount-badge.is-inherited")).toContainText("继承自父问题");
    await expect(inheritedMount.locator(".inquiry-mount-detach")).toHaveCount(0);

    // Split out a level-3 leaf sub-inquiry -> verify 3-level cap (no level-4 composer) and ancestor mount inheritance.
    await firstChildRow.locator(".inquiry-sub-input").fill("畸变系数标定的数值稳定性");
    await firstChildRow.locator(".inquiry-sub-add-btn").click();
    const grandRow = dock.locator(".inquiry-row.is-grandchild").first();
    await expect(grandRow).toBeVisible();
    await grandRow.locator(".inquiry-row-more").click();
    await expect(grandRow.locator(".inquiry-parent-banner")).toContainText("补充完整机器视觉项目下的理论基础");
    await expect(grandRow.locator(".inquiry-sub-section")).toHaveCount(0);
    await expect(grandRow.locator(".inquiry-mount-row.is-inherited")).toHaveCount(1);
    // Return to level-2 child for remaining checks.
    await firstChildRow.locator(".inquiry-row-more").click();

    // Browse & freeze a file from the inherited parent mount into the child's shelf.
    await inheritedMount.locator(".inquiry-mount-browse").click();
    await inheritedMount.locator(".inquiry-mount-entry[data-rel-path='trajectory.md'] .inquiry-mount-freeze").click();
    await expect(firstChildRow.locator(".inquiry-materials")).toContainText("trajectory.md");

    // 5. Record understood receipt on child & resolve child.
    await firstChildRow.locator(".inquiry-receipt-new").click();
    await firstChildRow.locator(".inquiry-receipt-body").fill("针孔模型叠加径向畸变项，用 LM 最小化重投影误差。");
    await firstChildRow.locator(".inquiry-receipt-save").click();
    await firstChildRow.locator(".inquiry-receipt").first().getByRole("radio", { name: "已理解" }).click();
    await firstChildRow.locator(".inquiry-resolve-action").click();
    await firstChildRow.locator(".inquiry-resolve-confirm").click();
    await expect(firstChildRow.locator(".inquiry-resolve.is-answered")).toBeVisible();

    // 6. Jump back to parent via banner -> verify 1/3 descendant progress & direct parent resolution backed by answered child!
    await firstChildRow.locator(".inquiry-parent-back").click();
    await expect(parentRow.locator(".inquiry-sub-progress")).toContainText("1/3 子问题已理解");
    await expect(parentRow.locator(".inquiry-resolve")).toContainText("已有 1/3 个子问题标为已理解");
    await parentRow.locator(".inquiry-resolve-action").click();
    await parentRow.locator(".inquiry-resolve-summary-input").fill("已打通标定核心理论链路");
    await parentRow.locator(".inquiry-resolve-confirm").click();
    await expect(parentRow.locator(".inquiry-resolve.is-answered")).toBeVisible();
    await page.screenshot({ path: "../.test-runs/inquiry-parent-resolved.png" });
  });

});
