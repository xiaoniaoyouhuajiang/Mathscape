import { expect, test, type Page } from "@playwright/test";

// A1 on the real app shell: a local Markdown file becomes a listed material
// that opens in the Reader; the picker and a window drop share one import.
const calls = (page: Page) => page.evaluate(() => window.appHarness.importedMarkdown.calls);
const answerNext = (page: Page, next: "ok" | "cancel" | "reject" | "duplicate") =>
  page.evaluate(value => { window.appHarness.importedMarkdown.next = value; }, next);

async function pickMarkdown(page: Page): Promise<void> {
  await page.locator("#import-more").click();
  await page.getByRole("menuitem", { name: "导入 Markdown 文件…" }).click();
}

test.beforeEach(async ({ page }) => {
  await page.goto("/tests/app.html");
  await page.waitForFunction(() => Boolean(window.appHarness));
  await expect(page.locator("#import-more")).toBeVisible();
  await expect(page.locator("#import-markdown")).toBeHidden();
  await expect(page.locator("#material-list")).toBeHidden();
});

test("picking a Markdown file lists it with its origin and opens it in the Reader", async ({ page }) => {
  await pickMarkdown(page);
  await expect(page.locator(".toast.is-visible")).toHaveText("已导入 扩散模型笔记.md");
  expect(await calls(page)).toEqual([{ command: "choose_and_import_markdown", paths: null }]);

  const material = page.locator("#material-list li");
  await expect(material).toHaveCount(1);
  await expect(material.locator(".material-open")).toHaveText("扩散模型笔记.md");
  await expect(material.locator(".material-origin")).toHaveText("用户导入");
  await expect(page.locator("#last-import")).toContainText("Markdown");

  const reader = page.locator("#reader");
  await expect(reader).toBeVisible();
  await expect(reader.locator("h1")).toHaveText("扩散模型笔记");
  await expect(reader.locator(".katex").first()).toBeVisible();
  // The image the file did not bring along is named, never fetched.
  await expect(reader).toContainText("图片未随文件入库：images/forward.png");
  await expect(reader.locator("img")).toHaveCount(0);

  // The list entry reopens it after the Reader was closed and the page reloaded.
  await page.reload();
  await expect(page.locator("#reader")).toBeHidden();
  await page.locator("#material-list .material-open").click();
  await expect(page.locator("#reader h1")).toHaveText("扩散模型笔记");
  expect(await page.evaluate(() => window.appHarness.unexpected)).toEqual([]);
});

test("dropping files on the window runs the same import with the dropped paths", async ({ page }) => {
  const listeners = await page.evaluate(() => window.appHarness.dropFiles(["/home/me/扩散模型笔记.md"]));
  expect(listeners).toBe(1);
  await expect(page.locator(".toast.is-visible")).toHaveText("已导入 扩散模型笔记.md");
  expect(await calls(page)).toEqual([{ command: "import_markdown_files", paths: ["/home/me/扩散模型笔记.md"] }]);
  await expect(page.locator("#material-list li")).toHaveCount(1);
  await expect(page.locator("#reader h1")).toHaveText("扩散模型笔记");
});

test("a cancelled picker, a duplicate and a rejected file each say what happened", async ({ page }) => {
  await answerNext(page, "cancel");
  await pickMarkdown(page);
  await expect(page.locator("#import-menu")).toBeHidden();
  await expect(page.locator(".toast.is-visible")).toHaveCount(0);
  await expect(page.locator("#material-list")).toBeHidden();

  await answerNext(page, "reject");
  await page.evaluate(() => window.appHarness.dropFiles(["/tmp/latin1.md"]));
  const toast = page.locator(".toast.is-visible");
  await expect(toast).toContainText("latin1.md 未导入");
  await expect(toast).toContainText("UTF-8");
  await expect(toast).toHaveAttribute("data-kind", "error");
  await expect(page.locator("#material-list")).toBeHidden();
  await expect(page.locator("#reader")).toBeHidden();

  // A rejected drop while reading leaves the Reader where it was.
  await page.locator('#graph').waitFor();
  await answerNext(page, "ok");
  await pickMarkdown(page);
  await expect(page.locator("#reader h1")).toHaveText("扩散模型笔记");
  await answerNext(page, "reject");
  await page.evaluate(() => window.appHarness.dropFiles(["/tmp/latin1.md"]));
  await expect(toast).toContainText("latin1.md 未导入");
  await expect(page.locator("#reader h1")).toHaveText("扩散模型笔记");

  await answerNext(page, "duplicate");
  await pickMarkdown(page);
  await expect(toast).toHaveText("扩散模型笔记.md 已存在，复用了原 Artifact");
  await expect(page.locator("#material-list li")).toHaveCount(1);
});
