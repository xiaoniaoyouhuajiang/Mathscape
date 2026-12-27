import { expect, test, type Page } from "@playwright/test";

// Regression (PR #4 review, bug 2) on the real app shell (src/main.ts):
// create a linked note from a source node, switch between the map and the
// 手写 workspace, and check the map overlay cache and the inspector follow
// trash / undo / restore / rename without a restart.
const map = {
  label: (page: Page) => page.evaluate(() => window.appHarness?.labels()["r-unit-thm"]),
  inkCount: (page: Page) => page.evaluate(() => window.appHarness?.inkCounts()["r-unit-thm"] ?? 0),
  hasInkClass: (page: Page) => page.evaluate(() => window.appHarness?.withClass("has-ink-notes").includes("r-unit-thm") ?? false),
  notes: (page: Page) => page.evaluate(() => window.appHarness?.inkNodes()),
};
const rowAction = (page: Page, title: string) => page.locator(".ink-session-row", { hasText: title }).locator(".ink-session-action");
const choose = async (page: Page, label: string) => {
  await expect(page.locator("#ink-dialog")).toBeVisible();
  await page.locator("#ink-dialog").getByRole("button", { name: label, exact: true }).click();
};
const toMap = async (page: Page) => {
  await page.locator("#ink-close").click();
  await expect(page.locator("#graph, .graph-container").first()).toBeVisible();
};
const toInk = async (page: Page) => {
  await page.getByRole("button", { name: "手写", exact: true }).click();
  await expect(page.locator("#ink-session-list")).toBeVisible();
};

test("N2 the map and inspector follow note lifecycle and renames across workspace switches", async ({ page }) => {
  await page.goto("/tests/app.html");
  await expect.poll(() => map.label(page)).toBe("定理 3.2");
  await page.getByRole("checkbox", { name: "我的手稿" }).check();

  // From the source node: 新建手稿 → 在电脑上书写 opens the new linked note.
  await page.evaluate(() => window.appHarness.selectNode("r-unit-thm"));
  await page.getByRole("button", { name: "新建手稿" }).click();
  await page.locator(".ink-create-popover").getByRole("button", { name: "在电脑上书写" }).click();
  await expect(page.locator("#ink-document-heading")).toHaveText("尝试 · 定理 3.2");
  await toMap(page);
  await expect.poll(() => map.label(page)).toBe("定理 3.2");
  await expect.poll(() => map.inkCount(page)).toBe(1);
  await expect.poll(() => map.hasInkClass(page)).toBe(true);
  await expect.poll(() => map.notes(page)).toEqual([expect.stringMatching(/=尝试 · 定理 3\.2$/)]);
  await expect(page.getByText("相关手稿（1）")).toBeVisible();

  // Trash in the workspace: the cached overlay is already updated before
  // returning to the map (event path), and stays correct after switching.
  await toInk(page);
  await rowAction(page, "尝试 · 定理 3.2").click();
  await choose(page, "移到回收站");
  await expect.poll(() => map.notes(page)).toEqual([]);
  await expect.poll(() => map.label(page)).toBe("定理 3.2");
  await expect.poll(() => map.inkCount(page)).toBe(0);
  await expect.poll(() => map.hasInkClass(page)).toBe(false);
  await toMap(page);
  await expect.poll(() => map.notes(page)).toEqual([]);
  await expect(page.getByText("还没有相关手稿")).toBeVisible();

  // Undo the trash.
  await toInk(page);
  await page.locator("#ink-undo-trash").click();
  await expect.poll(() => map.label(page)).toBe("定理 3.2");
  await expect.poll(() => map.inkCount(page)).toBe(1);
  await expect.poll(() => map.hasInkClass(page)).toBe(true);
  await toMap(page);
  await expect.poll(() => map.notes(page)).toHaveLength(1);
  await expect(page.getByText("相关手稿（1）")).toBeVisible();

  // Trash again, then restore from the 回收站 tab.
  await toInk(page);
  await rowAction(page, "尝试 · 定理 3.2").click();
  await choose(page, "移到回收站");
  await page.locator("#ink-tab-trash").click();
  await rowAction(page, "尝试 · 定理 3.2").click();
  await expect(page.locator("#desktop-ink-status")).toContainText("「尝试 · 定理 3.2」已恢复");
  await toMap(page);
  await expect.poll(() => map.notes(page)).toEqual([expect.stringMatching(/=尝试 · 定理 3\.2$/)]);

  // Rename: the note node and the inspector list show the new title.
  await toInk(page);
  await page.locator("#ink-tab-active").click();
  // Restoring reopened the note (status above is set after the reopen).
  await expect(page.locator("#ink-document-heading")).toHaveText("尝试 · 定理 3.2");
  const title = page.locator("#desktop-ink-title");
  await expect(title).toHaveValue("尝试 · 定理 3.2");
  await expect(title).toBeEditable();
  await title.fill("我的证明");
  await title.press("Enter");
  await expect(page.locator("#ink-document-heading")).toHaveText("我的证明");
  await toMap(page);
  await expect.poll(() => map.notes(page)).toEqual([expect.stringMatching(/=我的证明$/)]);
  await expect(page.getByText("我的证明").first()).toBeVisible();
});

test("Ink -> Inquiry popover anchors a new question to the note and syncs chips both ways", async ({ page }) => {
  await page.goto("/tests/app.html");
  await expect.poll(() => map.label(page)).toBe("定理 3.2");

  // Open an ink note from the source node.
  await page.evaluate(() => window.appHarness.selectNode("r-unit-thm"));
  await page.getByRole("button", { name: "新建手稿" }).click();
  await page.locator(".ink-create-popover").getByRole("button", { name: "在电脑上书写" }).click();
  await expect(page.locator("#ink-document-heading")).toHaveText("尝试 · 定理 3.2");

  // Create a question directly from #ink-link-bar via "+ 记为问题".
  await page.locator("#ink-ask-inquiry").click();
  const popover = page.locator(".ink-ask-inquiry-popover");
  await expect(popover).toBeVisible();
  await popover.locator("textarea").fill("为什么正交分解唯一？");
  await popover.getByRole("button", { name: "加入我的问题" }).click();
  await expect(popover).toHaveCount(0);

  // The Ink link bar immediately shows the ❓ inquiry chip.
  const chip = page.locator("#ink-link-bar .ink-link-chip.ink-inquiry-chip");
  await expect(chip).toHaveCount(1);
  await expect(chip).toContainText("为什么正交分解唯一？");

  // Clicking the ❓ chip opens 小π directly on 「我的问题」; verify the ✍️ ink anchor chip jumps back to the ink note.
  await toMap(page);
  await page.getByRole("button", { name: "展开沙箱对话" }).click();
  const dock = page.locator(".sandbox-dock");
  await dock.locator(".sandbox-dock-tab[data-tab='inquiries']").click();
  const row = dock.locator(".inquiry-row", { hasText: "为什么正交分解唯一？" });
  await expect(row).toBeVisible();
  await row.locator(".inquiry-row-more").click();
  const inkChip = row.locator(".inquiry-ink-anchor-chip");
  await expect(inkChip).toHaveCount(1);
  await expect(inkChip).toContainText("尝试 · 定理 3.2");

  // Split a level-2 sub-inquiry under the root inquiry -> verify it inherits the parent's ink chip read-only.
  await row.locator(".inquiry-sub-input").fill("手稿第 2 步的正交性怎么证？");
  await row.locator(".inquiry-sub-add-btn").click();
  const childRow = dock.locator(".inquiry-row.is-child", { hasText: "手稿第 2 步的正交性怎么证？" });
  await expect(childRow).toBeVisible();
  await childRow.locator(".inquiry-row-more").click();
  const inheritedInk = childRow.locator(".inquiry-ink-anchor-chip.is-inherited");
  await expect(inheritedInk).toHaveCount(1);
  await expect(inheritedInk).toContainText("尝试 · 定理 3.2");

  // Also create another independent inquiry to test linking an existing inquiry from the Ink workspace.
  await dock.locator(".inquiry-inline-text").fill("已有独立问题：有限维条件用在哪里？");
  await dock.locator(".inquiry-inline-text").press("Enter");
  await dock.locator(".sandbox-dock-tab[data-tab='inquiries']").click();

  // Jump back to the ink note from the inherited chip!
  await inheritedInk.click();
  await expect(page.locator("#ink-document-heading")).toHaveText("尝试 · 定理 3.2");

  // Link the existing independent inquiry via the "关联已有问题" tab inside #ink-ask-inquiry.
  await page.locator("#ink-ask-inquiry").click();
  const linkPopover = page.locator(".ink-ask-inquiry-popover");
  await linkPopover.getByRole("tab", { name: "关联已有问题" }).click();
  const existingPick = linkPopover.locator(".ink-inquiry-pick-row", { hasText: "已有独立问题：有限维条件用在哪里？" });
  await expect(existingPick).toBeVisible();
  await existingPick.click();
  await expect(existingPick).toHaveClass(/is-linked/);
  await page.keyboard.press("Escape");
  await expect(linkPopover).toHaveCount(0);

  // Both anchored inquiries now appear as ❓ chips in #ink-link-bar; unlink the second one right from the bar.
  const secondChip = page.locator("#ink-link-bar .ink-link-chip.ink-inquiry-chip", { hasText: "已有独立问题" });
  await expect(secondChip).toHaveCount(1);
  await secondChip.getByRole("button", { name: "解除" }).click();
  await expect(secondChip).toHaveCount(0);

  // Re-link the same existing inquiry via the main "添加关联" popover (#ink-add-link).
  await page.locator("#ink-add-link").click();
  const addLink = page.locator(".ink-add-link-popover");
  await addLink.locator(".ink-link-candidate", { hasText: "已有独立问题：有限维条件用在哪里？" }).click();
  await addLink.getByRole("button", { name: "关联", exact: true }).click();
  await expect(secondChip).toHaveCount(1);
});
