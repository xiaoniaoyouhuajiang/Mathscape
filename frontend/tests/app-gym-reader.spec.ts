/**
 * Gym learner view (PR 2a) over the in-memory preview host and `fixtures/gym/`:
 * answering, hints, the early-look confirmation, the five-step player and overlay isolation.
 */
import { expect, test, type Locator, type Page } from "@playwright/test";

const LINEAR = "仪器读数 · 第 1 组";

async function openGym(page: Page, options: Record<string, unknown> = { mode: "play" }): Promise<Locator> {
  await page.evaluate(async (value) => {
    const path = "/src/sandbox/pi-lab.ts";
    const lab = await import(/* @vite-ignore */ path);
    lab.openPiLabGym(value);
  }, options);
  const gym = page.locator(".pi-lab-dialog.is-gym");
  await expect(gym).toBeVisible();
  return gym;
}

const item = (gym: Locator, n: number) => gym.locator(`.gym-item[data-gym-item="item_${n}"]`);

async function answer(gym: Locator, n: number, choice: string): Promise<void> {
  await item(gym, n).getByRole("radio", { name: choice, exact: true }).check();
  await item(gym, n).getByRole("button", { name: "提交" }).click();
  await expect(item(gym, n).locator(".gym-item-header")).toContainText("已作答");
}

test.describe("gym reader", () => {
  let errors: string[];

  test.beforeEach(async ({ page }) => {
    errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.setViewportSize({ width: 1400, height: 900 });
    await page.goto("/tests/app.html");
    await expect(page.locator("#sandbox-button")).toBeVisible();
  });

  test.afterEach(() => expect(errors).toEqual([]));

  test("opens from the lab toolbar entry and returns focus there", async ({ page }) => {
    await page.locator("#sandbox-button").click();
    page.once("dialog", (dialog) => void dialog.accept());
    await Promise.all([page.waitForEvent("load"), page.getByRole("button", { name: "在本窗口打开…" }).click()]);
    await page.locator(".topbar .sandbox-banner").getByRole("button", { name: "对话" }).click();
    const dock = page.getByRole("complementary", { name: "沙箱对话" });
    const entry = dock.getByRole("button", { name: "演练场" });
    await entry.click();
    const gym = page.locator(".pi-lab-dialog.is-gym");
    await expect(gym.locator(".gym-pack")).toHaveCount(9);
    await expect(gym).toContainText("离线预览");

    // Learner views carry no side-ask, and nothing reaches the dialogue log.
    const turns = await dock.locator(".sandbox-dock-log > li").count();
    await gym.getByRole("button", { name: LINEAR }).click();
    await answer(gym, 1, "能唯一确定");
    await expect(gym.locator("textarea, [class*='side-ask'], iframe")).toHaveCount(0);
    expect(await dock.locator(".sandbox-dock-log > li").count()).toBe(turns);

    await page.keyboard.press("Escape");
    await expect(gym).toHaveCount(0);
    await expect(entry).toBeFocused();
  });

  test("answers, reads feedback for that problem only, and steps through hints", async ({ page }) => {
    const gym = await openGym(page);
    await gym.getByRole("button", { name: LINEAR }).click();
    await expect(gym.locator(".gym-item")).toHaveCount(2);

    // Locked text is absent from the page, not hidden.
    const html = await gym.innerHTML();
    for (const secret of ["（1，-1，1）", "（0，6，4，11）", "recipe:", "builtin:", "certificate"]) expect(html).not.toContain(secret);

    await item(gym, 1).getByRole("button", { name: "提交" }).click();
    await expect(item(gym, 1)).toContainText("先选一项或填一个答案");
    await answer(gym, 1, "能唯一确定");
    await expect(item(gym, 1)).toContainText("你的判断与已核对的结论一致");
    await item(gym, 1).getByRole("button", { name: "看本题反馈" }).click();
    const feedback = item(gym, 1).locator(".gym-block");
    await expect(feedback).toContainText("（1，-1，1）");
    await expect(feedback).toBeFocused();
    await expect(gym).not.toContainText("（0，6，4，11）");
    await expect(item(gym, 2)).toContainText("作答后可看本题反馈");

    for (let level = 1; level <= 4; level += 1) {
      await item(gym, 2).getByRole("button", { name: `看提示 ${level} / 5` }).click();
      await expect(item(gym, 2).locator(".gym-block")).toHaveCount(level);
    }
    await expect(gym.locator(".gym-exposure")).toHaveCount(0);

    // The last hint gives the result away: a second confirmation, then a mark.
    const last = item(gym, 2).getByRole("button", { name: "看提示 5 / 5" });
    await last.click();
    const confirm = gym.getByRole("alertdialog");
    await expect(confirm).toContainText("问题 2");
    await expect(confirm).not.toContainText("问题 1");
    await expect(confirm.getByRole("button", { name: "先自己试" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(confirm).toHaveCount(0);
    await expect(gym).toBeVisible();
    await expect(last).toBeFocused();
    await expect(gym.locator(".gym-exposure")).toHaveCount(0);

    await last.click();
    await confirm.getByRole("button", { name: "仍然现在看" }).click();
    await expect(item(gym, 2).locator(".gym-exposure")).toHaveText("提前看过");
    await expect(item(gym, 2).locator(".gym-item-header")).toContainText("未作答");
    await expect(item(gym, 1).locator(".gym-exposure")).toHaveCount(0);
  });

  test("an early review names every affected problem and its mark survives finish, redo and reopen", async ({ page }) => {
    let gym = await openGym(page, { mode: "play", packetHandle: "preview-9" });
    await answer(gym, 2, "不能唯一确定");
    await expect(gym.getByRole("button", { name: /^2 ·/ })).toBeDisabled();
    await gym.getByRole("button", { name: /^1 ·/ }).click();
    const confirm = gym.getByRole("alertdialog");
    await expect(confirm).toContainText("会透露：问题 1、问题 2、问题 3");
    await expect(confirm).toContainText("还没作答：问题 1、问题 3");
    await expect(gym.locator(".gym-stage")).toHaveCount(0);
    await page.screenshot({ path: "../.test-runs/gym-confirm.png" });
    await confirm.getByRole("button", { name: "仍然现在看" }).click();
    await expect(gym.locator(".gym-stage")).toBeFocused();
    await expect(gym.locator(".gym-exposure")).toHaveCount(2);

    await gym.getByRole("button", { name: "结束本次试做" }).click();
    await expect(gym).toContainText("记录只读");
    await gym.getByRole("button", { name: "重做这一组" }).click();
    await expect(gym).toContainText("已作答 0 / 3");
    await expect(gym.locator(".gym-stage")).toHaveCount(0);
    await expect(item(gym, 1).locator(".gym-exposure")).toHaveText("提前看过");

    await gym.getByRole("button", { name: "关闭实验台" }).click();
    gym = await openGym(page);
    const pack = gym.getByRole("button", { name: "仪器读数 · 第 2 组" });
    await expect(pack).toContainText("看过部分内容");
    await expect(pack).toContainText("可继续");
  });

  test("plays the five steps with pause, back, keyboard and a matching text version", async ({ page }) => {
    const gym = await openGym(page, { mode: "play", packetHandle: "preview-1" });
    await answer(gym, 1, "能唯一确定");
    await answer(gym, 2, "能唯一确定");
    await expect(item(gym, 2)).toContainText("不一致");

    for (let level = 1; level <= 5; level += 1) {
      await gym.getByRole("button", { name: new RegExp(`^${level} ·`) }).click();
      await expect(gym.locator(`.gym-stage[data-gym-block="stage_${level}"]`)).toBeVisible();
      await expect(gym.getByRole("alertdialog")).toHaveCount(0);
      if (level < 5) await expect(gym).not.toContainText("二楼和三楼");
    }
    await expect(gym.locator(".gym-exposure")).toHaveCount(0);

    await gym.getByRole("button", { name: /^2 ·/ }).click();
    const stage = gym.locator(".gym-stage");
    const position = stage.locator(".gym-position");
    await expect(position).toHaveText(/^1 \/ /);
    await stage.focus();
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("ArrowRight");
    await expect(position).toHaveText(/^3 \/ /);
    await page.keyboard.press("ArrowLeft");
    await expect(position).toHaveText(/^2 \/ /);
    await expect(stage.locator(".gym-facts:visible")).toHaveCount(0);

    await page.keyboard.press("Space");
    await expect(stage.getByRole("button", { name: "暂停" })).toBeVisible();
    await expect(position).toHaveText(/^3 \/ /, { timeout: 4000 });
    await stage.getByRole("button", { name: "暂停" }).click();
    const held = await position.textContent();
    await page.waitForTimeout(1900);
    await expect(position).toHaveText(held!);

    await stage.focus();
    await page.keyboard.press("End");
    await expect(stage.locator('[data-gym-target="item_1.result"]')).toHaveText("11");
    await expect(stage).toContainText("（0，6，4，11）");
    await stage.getByText("文字版").click();
    const total = Number((await position.textContent())!.split("/")[1]);
    await expect(stage.locator(".gym-transcript li")).toHaveCount(total);
    await expect(stage.locator(".gym-transcript")).toContainText("（0，6，4，11）");

    await gym.getByRole("button", { name: /^3 ·/ }).click();
    await stage.focus();
    await page.keyboard.press("End");
    await expect(stage.locator(".gym-compare")).toContainText("不能唯一确定");
    await expect(stage.locator(".gym-figure .is-highlighted")).toHaveCount(2);
    await expect(stage).toContainText("只改动了 所求目标");
    await expect(stage).not.toContainText(/item_\d|recoverable|ambiguous/);
    await stage.scrollIntoViewIfNeeded();
    await page.screenshot({ path: "../.test-runs/gym-review.png" });

    await gym.getByRole("button", { name: /^5 ·/ }).click();
    await stage.getByRole("button", { name: "回到原题" }).click();
    await expect(item(gym, 1)).toBeFocused();
  });

  test("reduced motion shows the finished picture without a play button", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    const gym = await openGym(page, { mode: "play", packetHandle: "preview-4" });
    await gym.getByRole("button", { name: /^1 ·/ }).click();
    await gym.getByRole("button", { name: "仍然现在看" }).click();
    const stage = gym.locator(".gym-stage");
    await expect(stage).toContainText("已减弱动画");
    await expect(stage.getByRole("button", { name: "播放", exact: true })).toHaveCount(0);
    await expect(stage.getByRole("button", { name: "前进" })).toBeDisabled();
    await stage.getByRole("button", { name: "后退" }).click();
    await expect(stage.getByRole("button", { name: "前进" })).toBeEnabled();
  });

  test("every pack opens, lays out without overflow, and checks a typed number exactly", async ({ page }) => {
    const gym = await openGym(page);
    for (let index = 0; index < 9; index += 1) {
      await gym.locator(".gym-pack").nth(index).click();
      await expect(gym.locator(".gym-item .gym-figure").first()).toBeVisible();
      const overflow = await gym.locator(".pi-lab-body").evaluate((node) => node.scrollWidth - node.clientWidth);
      expect(overflow, `pack ${index + 1}`).toBeLessThanOrEqual(0);
      await page.screenshot({ path: `../.test-runs/gym-pack-${index + 1}.png` });
      await gym.getByRole("button", { name: "返回题组" }).click();
    }
    await gym.getByRole("button", { name: "按钮递推" }).click();
    const field = item(gym, 2).getByRole("textbox");
    await field.fill("1.5");
    await field.press("Enter");
    await expect(item(gym, 2)).toContainText("请输入整数或分数");
    await field.fill(" 2040/2 ");
    await field.press("Enter");
    await expect(item(gym, 2)).toContainText("与已核对的结论一致");
    await expect(field).toHaveValue("1020");
  });

  test("switching or closing the overlay drops a host that is still loading", async ({ page }) => {
    await page.evaluate(async () => {
      const path = "/src/sandbox/pi-lab.ts";
      const lab = await import(/* @vite-ignore */ path);
      lab.openPiLabGym({ mode: "play" });
      lab.openPiLabGym({ mode: "research" });
    });
    await page.waitForTimeout(400);
    await expect(page.locator(".pi-lab-overlay")).toHaveCount(1);
    await expect(page.locator(".gym-root")).toHaveText("研究视图尚未开放。");
    await expect(page.locator(".gym-reader")).toHaveCount(0);

    await page.evaluate(async () => {
      const path = "/src/sandbox/pi-lab.ts";
      const lab = await import(/* @vite-ignore */ path);
      lab.openPiLabGym({ mode: "play" });
      lab.closePiLab();
    });
    await page.waitForTimeout(400);
    await expect(page.locator(".pi-lab-overlay")).toHaveCount(0);
  });

  test("a stray click outside keeps the typed answer", async ({ page }) => {
    const gym = await openGym(page, { mode: "play", packetHandle: "preview-2" });
    await item(gym, 1).getByRole("textbox").fill("32");
    await page.mouse.click(5, 450);
    await expect(item(gym, 1).getByRole("textbox")).toHaveValue("32");
  });

  test("speaks English when the app does", async ({ page }) => {
    await page.locator("#locale-toggle-button").click();
    await expect(page.locator("html")).toHaveAttribute("lang", "en");
    const gym = await openGym(page);
    await gym.getByRole("button", { name: "Instrument readings · Set 1" }).click();
    await expect(item(gym, 1).getByRole("radio", { name: "Uniquely determined", exact: true })).toBeVisible();
    await gym.getByRole("button", { name: /^1 · Where it gets stuck/ }).click();
    await expect(gym.getByRole("alertdialog")).toContainText("Look now?");
  });
});
