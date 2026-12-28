import { expect, test } from "@playwright/test";

const EP1_EN = "Tutorial (I): Are Two Books Talking About the Same Thing?";
const EP2_EN = "Tutorial (II): Degenerate Branches & Representations";
const EP1_ZH = "教程（一）：两本书讲的是不是同一个东西";

test.describe("English UI & interactive tutorials", () => {
  test.beforeEach(async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
  });

  test("topbar quick switcher and Settings selector stay synced, persist across reload, and update main chrome", async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", error => errors.push(error.message));

    await page.addInitScript(() => {
      sessionStorage.setItem("harness.richMap", "1");
    });
    await page.goto("/tests/app.html");
    await expect(page.locator("#service-state")).toContainText("本地内核已连接");
    await expect(page.locator("html")).toHaveAttribute("lang", "zh-CN");
    await expect(page.locator("#locale-toggle-button")).toHaveAttribute("data-locale", "zh-CN");
    await expect(page.locator("#locale-toggle-button")).toHaveText("中/EN");

    // 1. Toggle to English via topbar quick switcher.
    await page.locator("#locale-toggle-button").click();
    await expect(page.locator("html")).toHaveAttribute("lang", "en");
    await expect(page.locator("#locale-toggle-button")).toHaveAttribute("data-locale", "en");
    await expect(page.locator("#service-state")).toContainText("Local kernel connected");
    await expect(page.locator(".tagline")).toHaveText("Math Landscape · Source View");
    await expect(page.locator("#workspace-search-button")).toContainText("Search");
    await expect(page.locator("#ink-button")).toHaveText("Ink");
    await expect(page.locator("#sandbox-button")).toHaveText("Sandbox");
    await expect(page.locator("#import-more")).toContainText("Import");
    await expect(page.locator(".source-panel h1")).toHaveText("Sources");
    await expect(page.locator("#graph-view-title")).toHaveText("Math Map");
    await expect(page.locator("#graph-legend")).toContainText("Content unit");
    await expect(page.locator("#graph-legend")).not.toContainText("内容单元");
    const topbarFitsEn = await page.evaluate(() => {
      const bar = document.querySelector<HTMLElement>(".topbar")!.getBoundingClientRect();
      return [...document.querySelectorAll<HTMLElement>(".topbar > *, .topbar-actions > *")]
        .filter((node) => node.offsetParent !== null && getComputedStyle(node).position !== "absolute")
        .every((node) => {
          const rect = node.getBoundingClientRect();
          return rect.top >= bar.top - 1 && rect.bottom <= bar.bottom + 1 && rect.right <= bar.right + 1;
        });
    });
    expect(topbarFitsEn).toBe(true);

    // 2. Workspace search modal renders in English.
    await page.locator("#workspace-search-button").click();
    const searchDialog = page.getByRole("dialog", { name: "Search workspace" });
    await expect(searchDialog).toBeVisible();
    await expect(searchDialog.locator("input[type='search']")).toHaveAttribute("placeholder", /Search notes/);
    await page.keyboard.press("Escape");
    await expect(searchDialog).toBeHidden();

    // 3. Settings modal shows Interface language synced to English and updates live.
    await page.locator("#llm-settings-button").click();
    const settingsDialog = page.getByRole("dialog", { name: "Settings" });
    await expect(settingsDialog).toBeVisible();
    await expect(settingsDialog.locator("#settings-locale-heading")).toHaveText("Interface language");
    await expect(settingsDialog.locator('[data-locale-choice="en"]')).toHaveAttribute("aria-checked", "true");
    await expect(settingsDialog.locator('[data-locale-choice="zh-CN"]')).toHaveAttribute("aria-checked", "false");
    await expect(settingsDialog.locator("#settings-theme-heading")).toHaveText("Display theme");
    await expect(settingsDialog.locator("#settings-mapstyle-heading")).toHaveText("Map style");

    // Switch back to zh-CN from Settings and confirm immediate re-render.
    await settingsDialog.locator('[data-locale-choice="zh-CN"]').click();
    await expect(page.locator("html")).toHaveAttribute("lang", "zh-CN");
    await expect(page.locator("#locale-toggle-button")).toHaveAttribute("data-locale", "zh-CN");
    const zhSettingsDialog = page.getByRole("dialog", { name: "设置" });
    await expect(zhSettingsDialog.locator("#settings-locale-heading")).toHaveText("界面语言");

    // Switch back to English and verify localStorage persistence across reload.
    await zhSettingsDialog.locator('[data-locale-choice="en"]').click();
    await expect(page.locator("html")).toHaveAttribute("lang", "en");
    await expect(settingsDialog).toBeVisible();
    expect(await page.evaluate(() => localStorage.getItem("mathscape.locale"))).toBe("en");
    await settingsDialog.locator(".settings-close").click();

    await page.reload();
    await expect(page.locator("html")).toHaveAttribute("lang", "en");
    await expect(page.locator("#service-state")).toContainText("Local kernel connected");
    await expect(page.locator("#locale-toggle-button")).toHaveAttribute("data-locale", "en");
    await expect(page.locator("#graph-view-title")).toHaveText("Math Map");
    expect(errors).toEqual([]);
  });

  test("interactive tutorials Episode 1 and Episode 2 render in English and switch live", async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", error => errors.push(error.message));

    await page.addInitScript(() => {
      localStorage.setItem("mathscape.locale", "en");
      localStorage.setItem("mathscape:reduce-motion", "on");
    });
    await page.goto("/tests/app.html");
    await expect(page.locator("html")).toHaveAttribute("lang", "en");

    // Open Episode 1 from English Help menu.
    await page.locator("#help-button").click();
    const menu = page.getByRole("menu");
    await expect(menu.getByRole("menuitem", { name: EP1_EN })).toBeVisible();
    await expect(menu.getByRole("menuitem", { name: EP2_EN })).toBeVisible();
    await menu.getByRole("menuitem", { name: EP1_EN }).click();

    const dialog = page.getByRole("dialog", { name: EP1_EN });
    await expect(dialog).toBeVisible();
    await expect(dialog.locator(".tutorial-counter")).toContainText("Step 1 / 13");
    await expect(dialog.locator(".tutorial-card")).toContainText("Two books on the map");
    await expect(dialog.locator(".tutorial-close")).toHaveText("Close tutorial");
    await expect(dialog.locator(".tutorial-next")).toHaveText("Next ›");
    await expect(dialog.locator(".tutorial-legend")).toContainText("Markdown material");

    // Advance to Shot 12 (Accept != Proof) to confirm epistemic copy in English.
    for (let i = 0; i < 11; i++) {
      await dialog.locator(".tutorial-next").click();
    }
    await expect(dialog.locator(".tutorial-card")).toHaveAttribute("data-shot", "accept");
    await expect(dialog.locator(".tutorial-banner")).toContainText("never marks proof status as verified");
    await expect(dialog.locator(".tutorial-badge")).toHaveText("Trust: candidate");

    // Switch to Episode 2 inside the player.
    await dialog.locator('[data-episode="ep2"]').click();
    const ep2Dialog = page.getByRole("dialog", { name: EP2_EN });
    await expect(ep2Dialog).toBeVisible();
    await expect(ep2Dialog.locator(".tutorial-counter")).toContainText("Step 1 / 10");
    await expect(ep2Dialog.locator(".tutorial-card")).toContainText("Two problems solved here");

    // Switch back to Episode 1 and test live locale toggle while open.
    await ep2Dialog.locator('[data-episode="ep1"]').click();
    await expect(dialog.locator(".tutorial-counter")).toContainText("Step 1 / 13");
    await dialog.locator(".tutorial-next").click();
    await expect(dialog.locator(".tutorial-counter")).toContainText("Step 2 / 13");

    await page.evaluate(() => {
      document.querySelector<HTMLButtonElement>("#locale-toggle-button")?.click();
    });
    await expect(page.locator("html")).toHaveAttribute("lang", "zh-CN");
    const zhDialog = page.getByRole("dialog", { name: EP1_ZH });
    await expect(zhDialog).toBeVisible();
    await expect(zhDialog.locator(".tutorial-counter")).toContainText("第 2 / 13 镜");
    await expect(zhDialog.locator(".tutorial-close")).toHaveText("关闭教程");

    await zhDialog.locator(".tutorial-close").click();
    await expect(zhDialog).toBeHidden();
    expect(errors).toEqual([]);
  });
});
