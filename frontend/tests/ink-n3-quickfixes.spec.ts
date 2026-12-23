import { expect, test, type Page } from "@playwright/test";

// N3.0 quick fixes on the desktop Ink workspace: shared preset palette and
// deleting a lasso selection with one undoable erase.

async function writeLine(page: Page, dy = 0): Promise<void> {
  const box = (await page.locator("#desktop-ink-board .ink-input").boundingBox())!;
  const x = box.x + box.width / 2, y = box.y + box.height / 2 + dy;
  await page.mouse.move(x - 60, y); await page.mouse.down(); await page.mouse.move(x + 60, y, { steps: 8 }); await page.mouse.up();
}

async function lassoAll(page: Page): Promise<void> {
  const box = (await page.locator("#desktop-ink-board .ink-input").boundingBox())!;
  const x = box.x + box.width / 2, y = box.y + box.height / 2;
  await page.mouse.move(x - 110, y - 90); await page.mouse.down();
  for (const [px, py] of [[x + 110, y - 90], [x + 110, y + 90], [x - 110, y + 90], [x - 110, y - 85]]) await page.mouse.move(px, py, { steps: 6 });
  await page.mouse.up();
}

/** Operations of the document that received writing in this test. */
async function operations(page: Page): Promise<Array<{ kind: string; stroke?: { brush: { color: string } }; stroke_ids?: string[]; color?: string }>> {
  return page.evaluate(() => [...window.inkDesktopHarness.storedDocuments.values()].flatMap(document => document.operations).map(operation => structuredClone(operation)) as never);
}

async function chooseStyle(page: Page, style: string): Promise<void> {
  await page.locator('[data-action="paper"]').click();
  await page.locator('.ink-paper-dialog [data-action="' + style + '"]').click();
  await page.locator('[data-action="apply-paper"]').click();
}

test.beforeEach(async ({ page }) => {
  await page.goto("/tests/ink-desktop.html");
  await expect(page.locator("#ink-session-list .ink-session-item")).toHaveCount(2);
});

test("N3.0 the desktop palette defaults to #193a66, remembers its choice and never recolours old strokes", async ({ page }) => {
  const palette = page.getByRole("group", { name: "笔迹颜色" });
  await expect(palette.locator(".ink-swatch")).toHaveCount(6);
  await expect(palette).toHaveAttribute("data-color", "#193a66");
  await expect(palette.getByRole("button", { name: "深蓝（默认）" })).toHaveAttribute("aria-pressed", "true");
  await writeLine(page, -45);
  await expect(page.locator("#ink-save-badge")).toContainText("head 1");

  await palette.getByRole("button", { name: "红" }).click();
  await expect(palette.getByRole("button", { name: "红" })).toHaveAttribute("aria-pressed", "true");
  await expect(palette.getByRole("button", { name: "深蓝（默认）" })).toHaveAttribute("aria-pressed", "false");
  await writeLine(page, 45);
  await expect(page.locator("#ink-save-badge")).toContainText("head 2");
  expect((await operations(page)).filter(operation => operation.kind === "stroke").map(operation => operation.stroke!.brush.color)).toEqual(["#193a66", "#c62828"]);

  await page.locator("#desktop-ink-color").evaluate((input: HTMLInputElement) => { input.value = "#123456"; input.dispatchEvent(new Event("input", { bubbles: true })); });
  await expect(palette).toHaveAttribute("data-color", "#123456");
  await expect(palette.locator(".ink-swatch[aria-pressed='true']")).toHaveCount(0);
  await page.reload();
  await expect(page.getByRole("group", { name: "笔迹颜色" })).toHaveAttribute("data-color", "#123456");
  await expect(page.locator("#desktop-ink-color")).toHaveValue("#123456");
  expect(await page.evaluate(() => localStorage.getItem("mathscape:ink-desktop-color"))).toBe("#123456");
  expect(await page.evaluate(() => localStorage.getItem("mathscape:ink-pad-color"))).toBeNull();
});

test("N3.0 deleting a lasso selection is one erase that a single undo restores", async ({ page }) => {
  const remove = page.locator('.ink-lasso-menu [data-action="delete"]');
  await writeLine(page, -45); await writeLine(page, 45);
  await expect(page.locator("#ink-save-badge")).toContainText("head 2");
  await expect(remove).toBeHidden();
  await page.getByRole("button", { name: "套索选择", exact: true }).click();
  await expect(remove).toBeHidden();
  await lassoAll(page);
  await expect(remove).toBeEnabled();
  await remove.click();
  await expect(page.locator("#desktop-ink-summary")).toContainText("0 笔");
  await expect(remove).toBeHidden();
  await expect(page.locator("#ink-save-badge")).toContainText("head 3");
  const erase = (await operations(page)).at(-1)!;
  expect(erase.kind).toBe("erase");
  expect(erase.stroke_ids).toHaveLength(2);
  await page.getByRole("button", { name: "撤销", exact: true }).click();
  await expect(page.locator("#desktop-ink-summary")).toContainText("2 笔");
  await expect(page.locator("#ink-save-badge")).toContainText("head 4");
});

test("N3.0 Delete/Backspace remove the selection but never while typing in a field", async ({ page }) => {
  await writeLine(page, -45); await writeLine(page, 45);
  await expect(page.locator("#ink-save-badge")).toContainText("head 2");
  // Outside the select tool the shortcut does nothing.
  await page.keyboard.press("Delete");
  await expect(page.locator("#desktop-ink-summary")).toContainText("2 笔");
  await page.getByRole("button", { name: "套索选择", exact: true }).click();
  await lassoAll(page);
  await expect(page.locator('.ink-lasso-menu [data-action="delete"]')).toBeEnabled();

  const title = page.locator("#desktop-ink-title");
  await title.focus();
  await title.press("End");
  await title.press("Backspace");
  await title.press("Delete");
  await title.press("Escape");
  await expect(page.locator("#desktop-ink-summary")).toContainText("2 笔");
  expect((await operations(page)).some(operation => operation.kind === "erase")).toBe(false);

  await page.locator("#desktop-ink-board .ink-input").focus().catch(() => undefined);
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  await page.keyboard.press("Backspace");
  await expect(page.locator("#desktop-ink-summary")).toContainText("0 笔");
  await page.getByRole("button", { name: "撤销", exact: true }).click();
  await expect(page.locator("#desktop-ink-summary")).toContainText("2 笔");
});

test("N3.0 pairing offers LAN addresses by default, keeps others behind a toggle and remembers a manual pick", async ({ page }) => {
  const address = page.locator("[data-address]"), link = page.locator("[data-link]");
  const toggle = page.getByRole("checkbox", { name: /显示其他地址/ }).first();
  await page.getByRole("button", { name: "平板书写", exact: true }).click();
  await page.getByRole("button", { name: "生成配对二维码", exact: true }).click();
  await expect(page.locator("[data-qr]")).toBeVisible();
  await expect(address.locator("option")).toHaveCount(1);
  await expect(link).toHaveValue(/^https:\/\/192\.168\.31\.20:1443\/pad\/#pair=/);
  await expect(page.locator("[data-address-hint='pair']")).toBeHidden();

  await toggle.check();
  await expect(address.locator("option")).toHaveCount(3);
  await expect(address.locator("optgroup[label='其他地址'] option")).toHaveText(["100.90.0.2（VPN / Tailscale）", "127.0.0.1（本机测试）"]);
  await expect(link).toHaveValue(/192\.168\.31\.20/);
  await address.selectOption({ label: "100.90.0.2（VPN / Tailscale）" });
  await expect(link).toHaveValue(/^https:\/\/100\.90\.0\.2:1443\//);
  expect(await page.evaluate(() => localStorage.getItem("mathscape:ink-lan-preferred-host"))).toBe("100.90.0.2");

  await page.getByRole("button", { name: "取消待配对", exact: true }).click();
  await expect(page.locator("#ink-mode-badge")).toHaveText("当前手稿");
  await page.reload();
  await expect(page.locator("#ink-session-list .ink-session-item")).toHaveCount(2);
  await page.getByRole("button", { name: "平板书写", exact: true }).click();
  await page.getByRole("button", { name: "生成配对二维码", exact: true }).click();
  await expect(link).toHaveValue(/^https:\/\/100\.90\.0\.2:1443\//);
  await expect(page.getByRole("checkbox", { name: /显示其他地址/ }).first()).toBeChecked();
});

test("N3.0 without a LAN address no QR is drawn until an address is picked by hand", async ({ page }) => {
  await page.evaluate(() => { (window.inkDesktopHarness.behavior as { noLanAddress: boolean }).noLanAddress = true; });
  const address = page.locator("[data-address]"), link = page.locator("[data-link]");
  await page.getByRole("button", { name: "平板书写", exact: true }).click();
  await page.getByRole("button", { name: "生成配对二维码", exact: true }).click();
  await expect(page.locator("[data-address-hint='pair']")).toContainText("未发现局域网地址");
  await expect(link).toHaveValue("");
  await expect(address).toHaveValue("");
  await page.getByRole("checkbox", { name: /显示其他地址/ }).first().check();
  await expect(address).toHaveValue("");
  await address.selectOption({ label: "192.168.31.20（VPN / Tailscale）" });
  await expect(link).toHaveValue(/^https:\/\/192\.168\.31\.20:1443\/pad\/#pair=/);
});

test("N3a restyle recolours a lasso selection in one undoable command", async ({ page }) => {
  const restyle = page.locator('.ink-lasso-menu [data-action="recolor"]');
  const palette = page.getByRole("group", { name: "笔迹颜色" });
  await writeLine(page, -45); await writeLine(page, 45);
  await expect(page.locator("#ink-save-badge")).toContainText("head 2");
  await expect(restyle).toBeHidden();
  await page.getByRole("button", { name: "套索选择", exact: true }).click();
  await lassoAll(page);
  await expect(restyle).toBeEnabled();
  await palette.getByRole("button", { name: "红" }).click();
  await restyle.click();
  await page.locator('.ink-lasso-menu [data-action="current-color"]').click();
  await expect(page.locator("#ink-save-badge")).toContainText("head 3");
  const ops = await operations(page);
  const last = ops.at(-1)!;
  expect(last.kind).toBe("restyle");
  expect(last.stroke_ids).toHaveLength(2);
  expect(last.color).toBe("#c62828");
  await page.getByRole("button", { name: "撤销", exact: true }).click();
  await expect(page.locator("#ink-save-badge")).toContainText("head 4");
  expect((await operations(page)).at(-1)!.kind).toBe("undo");
});

test("N3a push to tablet falls back to the QR when the tablet is offline", async ({ page }) => {
  await page.evaluate(() => { (window.inkDesktopHarness.behavior as { pushOffline: boolean }).pushOffline = true; });
  await page.getByRole("button", { name: "推送到平板", exact: true }).click();
  await expect(page.locator("#ink-lan-panel")).toBeVisible();
  await expect(page.locator("[data-qr]")).toBeVisible();
  await expect(page.locator("[data-link]")).toHaveValue(/#pair=/);
});

test("N3a push asks before taking over a remote writer", async ({ page }) => {
  await page.evaluate(() => { (window.inkDesktopHarness.behavior as { pushNeedsTakeover: boolean }).pushNeedsTakeover = true; });
  const push = page.getByRole("button", { name: "推送到平板", exact: true });
  await push.click();
  await expect(page.getByRole("button", { name: /仍然推送/ })).toBeVisible();
  await page.getByRole("button", { name: /仍然推送/ }).click();
  await expect.poll(() => page.evaluate(() => (window.inkDesktopHarness.behavior as { pushArgs: unknown[] }).pushArgs.length)).toBe(2);
  const args = await page.evaluate(() => (window.inkDesktopHarness.behavior as { pushArgs: Array<{ allowTransfer?: boolean }> }).pushArgs);
  expect(args[0].allowTransfer).toBeFalsy();
  expect(args[1].allowTransfer).toBe(true);
});

test("N3a mirror mode still allows push to tablet", async ({ page }) => {
  // Enter mirror the same way pairing does.
  await page.getByRole("button", { name: "平板书写", exact: true }).click();
  await page.getByRole("button", { name: "生成配对二维码", exact: true }).click();
  await expect(page.locator("#ink-mode-badge")).toHaveText("平板镜像");
  await expect(page.locator("#ink-editability-badge")).toHaveText("电脑只读");
  const push = page.getByRole("button", { name: "推送到平板", exact: true });
  await expect(push).toBeEnabled();
  await expect(push).toHaveAttribute("title", /平板/);

  // Offline tablet → QR fallback still works from mirror (P2 regression).
  await page.evaluate(() => { (window.inkDesktopHarness.behavior as { pushOffline: boolean }).pushOffline = true; });
  await push.click();
  await expect(page.locator("#ink-lan-panel")).toBeVisible();
  await expect(page.locator("[data-qr]")).toBeVisible();
  await expect(page.locator("[data-link]")).toHaveValue(/#pair=/);
});

test("dark paper and the clipboard preserve brush data, cancel safely and undo a whole paste", async ({ page }) => {
  const palette = page.locator(".ink-palette");
  await chooseStyle(page,"night");
  await expect(palette).toHaveAttribute("data-color", "#f4f1e9");
  await writeLine(page, -40);
  await palette.locator('[data-color="#ff8680"]').click();
  await writeLine(page, 40);
  await chooseStyle(page,"white");
  await expect(palette).toHaveAttribute("data-color", "#193a66");
  await chooseStyle(page,"night");
  await expect(palette).toHaveAttribute("data-color", "#ff8680");
  await page.locator("#desktop-ink-select").click();
  await lassoAll(page);
  await expect(page.locator('.ink-lasso-menu [data-action="copy"]')).toBeVisible();
  await page.keyboard.press("Control+c");
  await page.keyboard.press("Control+v");
  const place = page.locator('[data-action="place"]');
  await expect(place).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(place).toBeHidden();
  await expect(page.locator("#ink-save-badge")).toContainText("head 5");
  await page.locator("#desktop-ink-add-page").click();
  await page.locator('[data-action="paste"]').click();
  const box = (await page.locator(".ink-input").boundingBox())!;
  const x = box.x + box.width / 2, y = box.y + box.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 30, y + 50, { steps: 4 });
  await page.mouse.up();
  await place.click();
  await expect(page.locator("#ink-save-badge")).toContainText("head 7");
  const ops = await page.evaluate(() => [...window.inkDesktopHarness.storedDocuments.values()].flatMap(d => d.operations));
  const paste = ops.at(-1);
  if (paste?.kind !== "paste" || ops[5].kind !== "page_add" || ops[1].kind !== "stroke") throw Error("unexpected history");
  expect(paste.strokes.map(s => s.brush.color)).toEqual(["#f4f1e9", "#ff8680"]);
  expect(paste.strokes[0].id).not.toBe(ops[1].stroke.id);
  expect(paste.strokes[0].points[0].x).toBeGreaterThan(ops[1].stroke.points[0].x);
  expect(paste.strokes[0].page_id).toBe(ops[5].page.id);
  await page.keyboard.press("Control+x");
  await expect(page.locator("#ink-save-badge")).toContainText("head 8");
  expect((await operations(page)).at(-1)?.stroke_ids).toHaveLength(2);
  // The summary counts all pages. The two originals remain on page one.
  await page.locator("#desktop-ink-undo").click();
  await expect(page.locator("#desktop-ink-summary")).toContainText("4 笔");
  await page.locator("#desktop-ink-undo").click();
  await expect(page.locator("#desktop-ink-summary")).toContainText("2 笔");
});

test("copy from a read-only snapshot to a different manuscript retains source and targets a new segment", async ({page}) => {
  await chooseStyle(page,"night");
  await writeLine(page);
  await expect(page.locator("#ink-save-badge")).toContainText("head 2");
  await page.getByRole("button", { name: "保存快照" }).click();
  await page.locator("#ink-dialog [data-choice=ok]").click();
  await page.locator("#ink-snapshot-list .ink-session-item").click();
  await expect(page.locator("#ink-editability-badge")).toHaveText("只读");
  await page.getByRole("button", { name: "选择本页全部笔迹" }).click();
  const menu = page.locator("#desktop-ink-board .ink-lasso-menu");
  await expect(menu.locator('[data-action="cut"]')).toBeHidden();
  await menu.locator('[data-action="copy"]').click();
  await page.keyboard.press("Meta+v");
  await expect(page.locator(".ink-paste-bar")).toBeHidden();
  await page.getByRole("button", { name: /手稿 B/ }).click();
  await expect(page.locator("#ink-editability-badge")).toHaveText("可编辑");
  await expect(page.locator('[data-action="paper"]')).toHaveAttribute("data-dark", "false");
  await page.locator("#desktop-ink-title").focus();
  await page.keyboard.press("Control+v");
  await expect(page.locator(".ink-paste-bar")).toBeHidden();
  await page.keyboard.press("Escape");
  await page.locator(".ink-input").click({ button: "right" });
  await page.locator('[data-action="place"]').click();
  await expect(page.locator("#ink-save-badge")).toContainText("head 1");
  await expect(page.locator('[data-action="paper"]')).toHaveAttribute("data-adapt", "true");
  const docs = await page.evaluate(() => [...window.inkDesktopHarness.storedDocuments.values()]);
  const source = docs.find(d => d.operations[0]?.kind === "layout")!;
  const target = docs.find(d => d.operations[0]?.kind === "paste")!;
  const first = source.operations[1], paste = target.operations[0];
  if (first.kind !== "stroke" || paste.kind !== "paste") throw Error("unexpected history");
  expect(source.operations).toHaveLength(2);
  expect(paste.strokes[0].capture_segment_id).not.toBe(first.stroke.capture_segment_id);
  expect(paste.strokes[0].brush).toEqual(first.stroke.brush);
});

test("infinite paper keeps a distant selection, inverse page toggle and bounded PNG", async ({page}) => {
  const open = page.locator('[data-action="paper"]');
  const apply = page.locator('[data-action="apply-paper"]');
  const infinite = page.locator('[data-paper="infinite"]');
  const board = page.locator("#desktop-ink-board");
  const view = () => page.evaluate(() => window.inkDesktopHarness.workspace.viewport()!);
  await open.click();
  await page.locator('[data-action="scroll"]').click();
  await page.locator('[data-paper="ruling"]').selectOption("grid");
  await infinite.check();
  await apply.click();
  await expect(board).toHaveAttribute("data-infinite","true");
  await expect(page.locator("#desktop-ink-fit")).toHaveText("返回内容");
  await board.locator(".ink-input").dispatchEvent("wheel", {deltaX:-2400,deltaY:-1700});
  const distant = await view();
  await writeLine(page, -30); await writeLine(page, 30);
  await expect(page.locator("#ink-save-badge")).toContainText("head 4");
  const ops = await page.evaluate(() => [...window.inkDesktopHarness.storedDocuments.values()].flatMap(d => d.operations));
  expect(ops[0]).toMatchObject({kind:"layout",color:"#eedbb6",grain:true,ruling:"grid"});
  if (ops[2].kind !== "stroke") throw Error("missing stroke");
  expect(ops[2].stroke.points[0].x).toBeLessThan(0);
  expect(ops[2].stroke.points[0].y).toBeLessThan(0);
  await page.locator("#desktop-ink-select").click();
  await lassoAll(page);
  await expect(board.locator('[data-action="copy"]')).toBeVisible();
  await page.locator("#desktop-ink-export-png").click();
  const scope = page.locator(".ink-paper-dialog select");
  await expect(scope).toHaveValue("selection");
  await expect(scope.locator("option")).toHaveCount(2);
  await page.locator('[data-paper="clean"]').check();
  await page.locator('[data-action="save-png"]').click();
  await expect.poll(() => page.evaluate(() => window.inkDesktopHarness.exports.length)).toBe(1);
  const pixels = await page.evaluate(async () => {
    const data = new Uint8Array(JSON.parse(window.inkDesktopHarness.exports[0].contents));
    const img = new Image();
    img.src = URL.createObjectURL(new Blob([data],{type:"image/png"}));
    await img.decode();
    const c = document.createElement("canvas");
    c.width=img.width; c.height=img.height;
    const ctx = c.getContext("2d")!;
    ctx.drawImage(img,0,0);
    URL.revokeObjectURL(img.src);
    const rgb = ctx.getImageData(0,0,c.width,c.height).data;
    return {width:c.width,height:c.height,bg:Array.from(rgb.slice(0,4)),ink:rgb.some(v => v<120)};
  });
  expect(pixels.bg).toEqual([255,255,255,255]);
  expect(pixels.ink).toBe(true);
  expect(Math.max(pixels.width, pixels.height)).toBeLessThanOrEqual(3200);
  await page.keyboard.press("Escape");
  await open.click(); await infinite.uncheck(); await apply.click();
  await expect(board).toHaveAttribute("data-infinite","false");
  await open.click(); await infinite.check(); await apply.click();
  expect((await view()).offsetX).toBeCloseTo(distant.offsetX, 0);
  await page.locator("#desktop-ink-add-page").click();
  await expect(board).toHaveAttribute("data-infinite","false");
  await page.locator("#desktop-ink-page").selectOption({index:0});
  await expect(board).toHaveAttribute("data-infinite","true");
  expect((await view()).offsetY).toBeCloseTo(distant.offsetY, 0);
  await page.locator("#desktop-ink-fit").click();
  expect((await view()).scale).toBeGreaterThan(distant.scale);
  await expect(page.locator("#ink-save-badge")).toContainText("head 7");
});

test("paper preview cancels cleanly and prior snapshots retain their own style", async ({page}) => {
  const open = page.locator('[data-action="paper"]');
  await open.click(); await page.locator('[data-action="math"]').click();
  await page.locator('[data-action="dismiss"]').click();
  expect(await operations(page)).toHaveLength(0);
  await chooseStyle(page,"night");
  await page.getByRole("button",{name:"保存快照"}).click();
  await page.locator("#ink-dialog [data-choice=ok]").click();
  await chooseStyle(page,"plain");
  await expect(open).toHaveAttribute("data-dark","false");
  await page.locator("#ink-snapshot-list .ink-session-item").click();
  await expect(open).toHaveAttribute("data-dark","true");
  await expect(open).toBeDisabled();
});
