import { expect, test, type Locator, type Page } from "@playwright/test";

async function openWorkspace(page: Page) {
  await page.goto("/tests/app.html");
  await page.getByRole("button", { name: "展开沙箱对话" }).click();
  const dock = page.locator(".sandbox-dock");
  const input = dock.locator(".sandbox-dock-input");
  const toggle = dock.locator(".sandbox-starters > button");
  await expect(toggle).toBeVisible();
  return { dock, input, toggle, panel: dock.locator(".sandbox-starters-panel") };
}

async function selectContent(locator: Locator) {
  await locator.evaluate(el => {
    const range = document.createRange();
    range.selectNodeContents(el);
    const selection = window.getSelection()!;
    selection.removeAllRanges();
    selection.addRange(range);
  });
}

test("workspace starters keep the draft and quote only the selected answer with TeX and chip ids", async ({ page }) => {
  const { input, toggle, dock, panel } = await openWorkspace(page);
  const id = await page.evaluate(() => {
    const h = window.appHarness;
    Object.assign(h.sandboxRound, { cite: true, replyText: `先看这里。\n\n依据 ${h.citeUnitId}，读出 $x^2$。\n\n不用选我。` });
    return h.citeUnitId;
  });
  await input.fill("第一问");
  await input.press("Enter");
  const para = dock.locator(".role-agent > .sandbox-line-text p").nth(1);
  await expect(para.locator(".katex")).toBeVisible();
  await expect(toggle).toBeVisible();
  await input.fill(`还想看 ${id} 的条件`);
  await input.blur();
  await selectContent(para);
  await toggle.click();
  const quote = `依据 ${id}，读出 $x^2$。`;
  await expect(panel.locator("blockquote")).toHaveText(quote);
  await panel.getByRole("button", { name: /在教材里找依据/ }).click();
  await expect(input).toBeFocused();
  await expect(input.locator("[data-cite-id]")).toHaveCount(2);
  await expect(input).toContainText("数学性质");
  await expect(input).not.toContainText("不用选我");
  await expect(dock.locator(".role-user")).toHaveCount(1);
  await page.keyboard.insertText("补充");
  await input.press("Enter");
  await expect(dock.locator(".role-user")).toHaveCount(2);
  const calls = await page.evaluate(() => window.appHarness.sandboxCalls.filter(c => c.command === "send"));
  expect(calls[1].args.text).toBe(`还想看 ${id} 的条件\n\n> ${quote}\n\n这一步用了什么数学性质？请在我的教材里找到对应的定义或定理，对照这里的符号说明需要哪些条件。补充`);
});

test("keyboard, dismissal and every starter only edit the draft", async ({ page }) => {
  const { input, toggle, panel } = await openWorkspace(page);
  await input.fill("我有自己的写法");
  await toggle.press("Enter");
  await expect(panel.getByRole("button")).toHaveCount(4);
  await expect(panel.getByRole("button").first()).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(toggle).toBeFocused();
  await expect(toggle).toHaveAttribute("aria-expanded", "false");
  await expect(input).toHaveText("我有自己的写法");
  await toggle.click();
  await input.click();
  await expect(panel).toBeHidden();
  for (const [index, term] of ["数学性质", "阅读位置", "先别说答案", "先让我预测"].entries()) {
    await input.fill("保持原样");
    await toggle.click();
    await panel.getByRole("button").nth(index).press("Enter");
    await expect(panel).toBeHidden();
    await expect(input).toContainText("保持原样");
    await expect(input).toContainText(term);
  }
  await input.fill("x".repeat(19_999));
  await toggle.click();
  await panel.getByRole("button").first().click();
  await expect(input).toHaveText("x".repeat(19_999));
  expect(await page.evaluate(() => window.appHarness.sandboxCalls.filter(c => c.command === "send"))).toHaveLength(0);
});

test("the picker ignores user text and clears a quoted answer on thread changes", async ({ page }) => {
  const { input, toggle, dock, panel } = await openWorkspace(page);
  await input.fill("我的原话");
  await input.press("Enter");
  await expect(dock.locator(".role-agent > .sandbox-line-text")).toBeVisible();
  await expect(toggle).toBeVisible();
  await selectContent(dock.locator(".role-user > .sandbox-line-text"));
  await toggle.click();
  await expect(panel.locator("blockquote")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await selectContent(dock.locator(".role-agent > .sandbox-line-text"));
  await toggle.click();
  await expect(panel.locator("blockquote")).toHaveCount(1);
  await dock.locator(".sandbox-dock-new-thread").click();
  await expect(dock.locator(".pi-thread-trigger")).toHaveAttribute("data-thread-id", "d2");
  await toggle.click();
  await expect(panel.locator("blockquote")).toHaveCount(0);
  await panel.getByRole("button").last().click();
  await expect(input).not.toContainText("定理 3.2");
  await dock.locator(".pi-thread-trigger").click();
  await dock.locator('.pi-thread-item[data-thread-id="d1"]').click();
  await expect(toggle).toBeHidden();
});

test("English picker and draft in a narrow view", async ({ page }) => {
  await page.setViewportSize({ width: 780, height: 650 });
  await page.addInitScript(() => localStorage.setItem("mathscape.locale", "en"));
  const { toggle, input, panel } = await openWorkspace(page);
  await expect(toggle).toHaveText("Ways to ask");
  await toggle.click();
  await expect(panel).toBeInViewport({ ratio: 1 });
  const bounds = await panel.boundingBox();
  expect(bounds!.y + bounds!.height).toBeLessThanOrEqual((await input.boundingBox())!.y);
  await panel.getByRole("button", { name: /Try an experiment/ }).click();
  await expect(input).toContainText("let me predict");
});
