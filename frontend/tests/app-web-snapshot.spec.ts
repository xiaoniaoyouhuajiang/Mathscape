import { expect, test, type Page } from "@playwright/test";

// A2 on the real app shell: a saved static web page is a listed material that
// opens in the Reader as cleaned Markdown with its stored image. The fetching
// and cleaning are covered by the Rust tests; the backend is a stand-in here.
async function saveWebPage(page: Page, url: string): Promise<void> {
  await page.locator("#import-more").click();
  await page.locator("#import-web-url").fill(url);
  await page.locator("#import-web-submit").click();
}

test.beforeEach(async ({ page }) => {
  await page.goto("/tests/app.html");
  await page.waitForFunction(() => Boolean(window.appHarness));
  await expect(page.locator("#import-web-form")).toBeHidden();
});

test("the web import input and save button stay inside the import menu popover", async ({ page }) => {
  await page.locator("#import-more").click();
  const menu = page.locator("#import-menu");
  const input = page.locator("#import-web-url");
  const submit = page.locator("#import-web-submit");
  await expect(menu).toBeVisible();
  await expect(input).toBeVisible();
  await expect(submit).toBeVisible();

  const [menuBox, inputBox, submitBox] = await Promise.all([
    menu.boundingBox(),
    input.boundingBox(),
    submit.boundingBox(),
  ]);
  expect(menuBox).not.toBeNull();
  expect(inputBox).not.toBeNull();
  expect(submitBox).not.toBeNull();
  if (!menuBox || !inputBox || !submitBox) return;

  expect(inputBox.x).toBeGreaterThanOrEqual(menuBox.x);
  expect(submitBox.x).toBeGreaterThanOrEqual(inputBox.x + inputBox.width);
  expect(submitBox.x + submitBox.width).toBeLessThanOrEqual(menuBox.x + menuBox.width);
  expect(submitBox.y).toBeGreaterThanOrEqual(menuBox.y);
  expect(submitBox.y + submitBox.height).toBeLessThanOrEqual(menuBox.y + menuBox.height);
  expect(submitBox.width).toBeLessThan(inputBox.width);
});

test("saving a web page lists it as a web extract and opens the cleaned text with its stored image", async ({ page }) => {
  const remote: string[] = [];
  page.on("request", request => { if (request.url().startsWith("https://example.org")) remote.push(request.url()); });
  await saveWebPage(page, "  https://example.org/go  ");
  await expect(page.locator("#import-menu")).toBeHidden();
  await expect(page.locator(".toast.is-visible")).toHaveText("已保存网页：秩–零化度定理 | 线性代数笔记（1 张图片未能保存）");
  expect(await page.evaluate(() => window.appHarness.webSnapshot.calls)).toEqual(["https://example.org/go"]);

  const material = page.locator("#material-list li");
  await expect(material).toHaveCount(1);
  await expect(material.locator(".material-open")).toHaveText("秩–零化度定理 | 线性代数笔记");
  await expect(material.locator(".material-origin")).toHaveText("网页提取");
  await expect(material.locator(".material-origin")).toHaveAttribute("title", "https://example.org/post/rank-nullity");
  const last = page.locator("#last-import");
  await expect(last).toContainText("https://example.org/post/rank-nullity");
  await expect(last).toContainText("已保存 1 张，1 张未保存");
  await expect(last).toContainText("已归档（不渲染）");

  const reader = page.locator("#reader");
  await expect(reader.locator("h1")).toHaveText("秩–零化度定理");
  await expect(reader.locator(".katex").first()).toBeVisible();
  // The image comes from the stored artifact, not from the site.
  const image = reader.locator("img");
  await expect(image).toHaveCount(1);
  await expect(image).toHaveAttribute("src", /^blob:/);
  await expect(image).toHaveAttribute("alt", "核与像");
  await expect(reader).toContainText("图片未保存：交换图");
  expect(remote).toEqual([]);
  await expect(page.locator("#import-web-url")).toHaveValue("");

  // It reopens from the list after a reload.
  await page.reload();
  await page.locator("#material-list .material-open").click();
  await expect(page.locator("#reader h1")).toHaveText("秩–零化度定理");
  await expect(page.locator("#reader img")).toHaveCount(1);
  expect(await page.evaluate(() => window.appHarness.unexpected)).toEqual([]);
});

test("a page that needs scripts says so, keeps the address and adds nothing", async ({ page }) => {
  await page.evaluate(() => { window.appHarness.webSnapshot.next = "dynamic"; });
  await saveWebPage(page, "https://example.org/app");
  const toast = page.locator(".toast.is-visible");
  await expect(toast).toContainText("静态提取不到正文");
  await expect(toast).toContainText("Markdown");
  await expect(toast).toHaveAttribute("data-kind", "error");
  await expect(page.locator("#material-list")).toBeHidden();
  await expect(page.locator("#reader")).toBeHidden();
  await expect(page.locator("#import-web-url")).toHaveValue("https://example.org/app");
});

test("a saved web page can enter study mode and scaffold its heading outline", async ({ page }) => {
  await saveWebPage(page, "https://example.org/go");
  await expect(page.locator("#material-list .material-study")).toBeVisible();

  await page.locator("#material-list .material-study").click();
  const hud = page.locator("#study-hud");
  await expect(hud).toBeVisible();
  await expect(hud.locator(".study-material-select")).toHaveValue("md-web");
  await expect(hud.locator('[data-action="scaffold-outline"]')).toBeVisible();

  await hud.locator('[data-action="scaffold-outline"]').click();
  await expect(page.locator(".toast.is-visible")).toContainText("已按标题生成 1 个章节单元");
  await expect(hud.locator('[data-study-signal="all"]')).toContainText("全部 (1)");
});
