import { expect, test, type Page } from "@playwright/test";

async function writeLine(page: Page, dy = 0): Promise<void> {
  const box = (await page.locator("#desktop-ink-board .ink-input").boundingBox())!;
  const x = box.x + box.width / 2, y = box.y + box.height / 2 + dy;
  await page.mouse.move(x - 60,y); await page.mouse.down(); await page.mouse.move(x + 60,y,{steps:8}); await page.mouse.up();
}

test.beforeEach(async ({ page }) => {
  await page.goto("/tests/ink-desktop.html");
  await expect(page.locator("#ink-session-list .ink-session-item")).toHaveCount(2);
});

test("JSON and PNG exports report the selected full path", async ({ page }) => {
  // The session list renders before the current document finishes opening.
  await expect.poll(() => page.evaluate(() => window.inkDesktopHarness.workspace.currentDocumentId())).toBeTruthy();
  const id = await page.evaluate(() => window.inkDesktopHarness.workspace.currentDocumentId());
  await page.locator("#desktop-ink-export-json").click();
  await expect(page.locator("#desktop-ink-status")).toHaveText(`当前手稿 Ink JSON 已保存到 /tmp/mathscape-ink-${id}-current.json。`);
  await page.locator("#desktop-ink-export-png").click();
  await page.locator('[data-action="save-png"]').click();
  await expect(page.locator("#desktop-ink-status")).toHaveText(`当前页面 PNG 预览已保存到 /tmp/mathscape-ink-${id}-current.png；完整编辑历史请使用 Ink JSON。`);
  const files = await page.evaluate(() => window.inkDesktopHarness.exports);
  expect(JSON.parse(files[0].contents).document_id).toBe(id);
  expect(JSON.parse(files[1].contents).slice(0, 8)).toEqual([137, 80, 78, 71, 13, 10, 26, 10]);
});

test("export cancellation is neutral and writes nothing", async ({ page }) => {
  await page.evaluate(() => { window.inkDesktopHarness.exportBehavior.cancelExport = true; });
  for (const format of ["json", "png"]) {
    await page.locator(`#desktop-ink-export-${format}`).click();
    await expect(page.locator("#desktop-ink-status")).toHaveText("已取消导出。");
  }
  expect(await page.evaluate(() => window.inkDesktopHarness.exports)).toHaveLength(0);
});

test("export errors use the error status", async ({ page }) => {
  await page.evaluate(() => { window.inkDesktopHarness.exportBehavior.failExport = true; });
  await page.locator("#desktop-ink-export-json").click();
  await expect(page.locator("#desktop-ink-status")).toContainText("Ink JSON 导出失败：");
  expect(await page.evaluate(() => window.inkDesktopHarness.exports)).toHaveLength(0);
});

test("saved snapshots follow their document across session switches", async ({ page }) => {
  await page.getByRole("button", { name: "保存快照" }).click(); await page.locator("#ink-dialog [data-choice=ok]").click();
  await expect(page.locator("#ink-snapshot-list .ink-session-item")).toHaveCount(1);
  await expect(page.locator("#ink-snapshot-list")).not.toContainText("Invalid Date");

  await page.getByRole("button", { name: /手稿 B/ }).click();
  await expect(page.locator("#ink-session-list .ink-session-item.is-active")).toContainText("手稿 B");
  await expect(page.locator("#ink-snapshot-list")).toContainText("还没有历史快照");

  await page.getByRole("button", { name: /手稿 A/ }).click();
  await expect(page.locator("#ink-session-list .ink-session-item.is-active")).toContainText("手稿 A");
  await expect(page.locator("#ink-snapshot-list .ink-session-item")).toHaveCount(1);
  await expect(page.locator("#ink-snapshot-list")).toContainText("第 0 步");
  await expect(page.locator("#ink-snapshot-list .ink-session-item")).toHaveAttribute("title", "快照截止 head 0");
  await expect(page.locator("#ink-snapshot-list")).not.toContainText("head 0");
});

test("an older snapshot query cannot overwrite the current document list", async ({ page }) => {
  await page.getByRole("button", { name: "保存快照" }).click(); await page.locator("#ink-dialog [data-choice=ok]").click();
  await page.evaluate(() => {
    const harness = (window as unknown as { inkDesktopHarness: { documents: { a: string }; behavior: { delayedDocumentId: string; delayMs: number } } }).inkDesktopHarness;
    harness.behavior.delayedDocumentId = harness.documents.a;
    harness.behavior.delayMs = 250;
  });
  await page.getByRole("button", { name: /手稿 A/ }).click();
  await page.getByRole("button", { name: /手稿 B/ }).click();
  await expect(page.locator("#ink-session-list .ink-session-item.is-active")).toContainText("手稿 B");
  await expect(page.locator("#ink-snapshot-list")).toContainText("还没有历史快照");
  await page.waitForTimeout(300);
  await expect(page.locator("#ink-snapshot-list")).toContainText("还没有历史快照");
});

test("the reader makes snapshot mode and persistence state explicit", async ({ page }) => {
  await expect(page.locator("#ink-mode-badge")).toHaveText("当前手稿");
  await expect(page.locator("#ink-editability-badge")).toHaveText("可编辑");
  await page.getByRole("button", { name: "保存快照" }).click(); await page.locator("#ink-dialog [data-choice=ok]").click();
  const snapshot = page.locator("#ink-snapshot-list .ink-session-item");
  await expect(snapshot).toHaveCount(1);
  await snapshot.click();
  await expect(page.locator("#ink-mode-badge")).toHaveText("历史快照");
  await expect(page.locator("#ink-editability-badge")).toHaveText("只读");
  await expect(page.getByRole("button", { name: "继续编辑当前手稿" })).toBeVisible();
  await expect(page.locator("#desktop-ink-pen")).toBeDisabled();
  await expect(page.locator("#desktop-ink-export-json")).toBeEnabled();
  await page.getByRole("button", { name: "继续编辑当前手稿" }).click();
  await expect(page.locator("#ink-mode-badge")).toHaveText("当前手稿");
  await expect(page.locator("#ink-editability-badge")).toHaveText("可编辑");
});

test("snapshot selection registers evidence and reopens it from the map after later erasing", async ({ page }) => {
  await writeLine(page,-45); await writeLine(page,45);
  await expect(page.locator("#ink-save-badge")).toContainText("桌面已保存 · head 2");
  await page.getByRole("button",{name:"保存快照",exact:true}).click(); await page.locator("#ink-dialog [data-choice=ok]").click();
  await page.locator("#ink-snapshot-list .ink-session-item").click();
  await page.getByRole("button",{name:"选择本页全部笔迹"}).click();
  await expect(page.locator("#desktop-ink-evidence .ink-selection-summary")).toContainText("已选 2 笔");
  await page.evaluate(() => { window.inkDesktopHarness.behavior.loseEvidenceAck = true; });
  await page.getByRole("button",{name:"登记选区为来源证据"}).click();
  await expect(page.locator(".ink-evidence-message")).toContainText("响应丢失");
  await page.getByRole("button",{name:"登记选区为来源证据"}).click();
  await expect(page.locator(".ink-evidence-message")).toContainText("已登记");
  expect(await page.evaluate(() => window.inkDesktopHarness.evidenceRequests.map(request => request.request_id))).toEqual(expect.arrayContaining([expect.any(String)]));
  expect(await page.evaluate(() => new Set(window.inkDesktopHarness.evidenceRequests.map(request => request.request_id)).size)).toBe(1);
  await page.getByRole("button",{name:"继续编辑当前手稿"}).click();
  await page.getByRole("button",{name:"整笔擦除",exact:true}).click();
  const box = (await page.locator("#desktop-ink-board .ink-input").boundingBox())!;
  await page.mouse.click(box.x + box.width / 2,box.y + box.height / 2 - 45);
  await expect(page.locator("#ink-save-badge")).toContainText("head 3");
  await page.getByRole("button",{name:"返回地图"}).click();
  await page.getByRole("button",{name:"查看地图证据"}).click();
  await page.getByRole("button",{name:"打开并定位手稿证据"}).click();
  await expect(page.locator("#ink-reader-test")).toContainText("历史快照 · 只读 · 截止 head 2");
  await expect(page.locator("#ink-reader-test .ink-selection-summary")).toContainText("已选 2 笔");
  await expect(page.locator("#ink-reader-test .ink-input")).toBeVisible();
  await page.getByRole("button",{name:"继续编辑当前手稿"}).click();
  await expect(page.locator("#ink-save-badge")).toContainText("head 3");
  await expect(page.locator("#desktop-ink-summary")).toContainText("1 笔");
});

test("snapshot waits for operations added during an in-flight save", async ({ page }) => {
  await page.evaluate(() => {window.inkDesktopHarness.behavior.appendDelay = 180;});
  await writeLine(page,-25); await writeLine(page,25);
  await page.getByRole("button",{name:"保存快照",exact:true}).click(); await page.locator("#ink-dialog [data-choice=ok]").click();
  await expect(page.locator("#ink-snapshot-list")).toContainText("第 2 步");
  const saved = await page.evaluate(() => {
    const h = window.inkDesktopHarness;
    return { operations: h.storedDocuments.get(h.documents.a)!.operations.length, snapshot: JSON.parse(h.snapshots.get(h.documents.a)![0].manifest_json).document.operations.length };
  });
  expect(saved).toEqual({operations:2,snapshot:2});
});

test("a delayed snapshot open cannot override a newer document selection", async ({ page }) => {
  await page.getByRole("button",{name:"保存快照",exact:true}).click(); await page.locator("#ink-dialog [data-choice=ok]").click();
  await page.evaluate(() => {window.inkDesktopHarness.behavior.snapshotDelay = 250;});
  await page.locator("#ink-snapshot-list .ink-session-item").click();
  await page.getByRole("button",{name:/手稿 B/}).click();
  await expect(page.locator("#ink-document-heading")).toHaveText("手稿 B");
  await page.waitForTimeout(300);
  await expect(page.locator("#ink-document-heading")).toHaveText("手稿 B");
  await expect(page.locator("#ink-mode-badge")).toHaveText("当前手稿");
});

test("P3 pairing displays a QR and switches the desktop into a read-only mirror",async({page})=>{
  await page.getByRole("button",{name:"平板书写",exact:true}).click();
  await page.getByRole("button",{name:"生成配对二维码",exact:true}).click();
  await expect(page.locator("[data-qr]")).toBeVisible();
  expect(await page.locator("[data-link]").inputValue()).toContain("#pair=");
  await expect(page.locator("#ink-mode-badge")).toHaveText("平板镜像");
  await expect(page.locator("#desktop-ink-pen")).toBeDisabled();
  await page.getByRole("button",{name:"取消待配对",exact:true}).click();
  await expect(page.locator("#ink-mode-badge")).toHaveText("当前手稿");await expect(page.locator("#desktop-ink-pen")).toBeEnabled();
});

test("P3.1 setup shows a separate QR and tracks tablet trust progress",async({page})=>{
  // The tablet has not asked to start writing, so the desktop stays editable.
  await page.evaluate(()=>{(window as unknown as {inkDesktopHarness:{behavior:{autoRequest:boolean}}}).inkDesktopHarness.behavior.autoRequest=false;});
  await page.getByRole("button",{name:"平板书写",exact:true}).click();
  await page.getByRole("button",{name:"首次设置平板",exact:true}).click();
  await expect(page.locator("[data-setup-qr]")).toBeVisible();
  expect(await page.locator("[data-setup-link]").inputValue()).toContain("#setup=");
  await expect(page.locator("[data-setup-address] option")).toHaveCount(1);
  await expect(page.locator('[data-setup-step="complete"]')).toHaveClass(/is-done/);
  await expect(page.locator("[data-setup-status]")).toContainText("等待平板进入手稿");
  await expect(page.locator("#ink-mode-badge")).toHaveText("当前手稿");
  await page.getByRole("button",{name:"结束设置",exact:true}).click();
  await expect(page.locator(".ink-lan-setup")).toBeHidden();
});

type Harness={behavior:Record<string,unknown>&{pairingArgs:Array<Record<string,unknown>>};documents:{a:string}};
async function setBehavior(page:Page,values:Record<string,unknown>){await page.evaluate(values=>{Object.assign((window as unknown as {inkDesktopHarness:Harness}).inkDesktopHarness.behavior,values);},values);}
async function remoteHolder(page:Page,values:Record<string,unknown>={}){
  await page.evaluate(values=>{const harness=(window as unknown as {inkDesktopHarness:Harness}).inkDesktopHarness;Object.assign(harness.behavior,{remoteDocumentId:harness.documents.a,strictPairing:true,...values});},values);
  await expect(page.locator("#ink-mode-badge")).toHaveText("平板镜像");
}

test("collect rectangles and two-tap rows across a pan without editing the page", async ({ page }) => {
  await writeLine(page, -40);
  await writeLine(page, 40);
  await expect(page.locator("#ink-save-badge")).toContainText("head 2");
  const board = page.locator("#desktop-ink-board .ink-input");
  const count = page.locator("#desktop-ink-pi-badge .ink-pi-count");
  await page.locator('[data-action="select-rect"]').click();
  await page.locator('[data-action="collect"]').click();
  const box = (await board.boundingBox())!;
  const x = box.x + box.width / 2, y = box.y + box.height / 2;
  await page.mouse.move(x + 85, y - 15);
  await page.mouse.down();
  await page.mouse.move(x - 85, y - 65, { steps: 5 });
  await page.mouse.up();
  await expect(count).toHaveText("1");
  const band = page.locator('[data-action="select-band"]');
  await band.click();
  await page.mouse.click(x, y + 15);
  await expect(band).toHaveText("点终点");
  await page.mouse.wheel(0, 20);
  await page.mouse.click(x, y + 75);
  await expect(count).toHaveText("2");
  await page.locator("#desktop-ink-pi-badge").click();
  const tray = page.locator("#desktop-ink-pi-tray");
  await tray.locator('[data-action="stage-viewport"]').click();
  await tray.locator('[data-action="stage-page"]').click();
  await expect(tray.locator(".ink-clip-card")).toHaveCount(3);
  await expect(tray.locator(".ink-clip-meta-text")).toHaveText([/1 笔/, /1 笔/, /2 笔/]);
  await expect(page.locator("#ink-save-badge")).toContainText("head 2");
});

test("a tablet clip reaches the read-only mirror and can be sent with a desktop note", async ({ page }) => {
  await writeLine(page);
  await expect(page.locator("#ink-save-badge")).toContainText("head 1");
  await remoteHolder(page);
  await page.locator("#desktop-ink-pi-badge").click();
  const tray = page.locator("#desktop-ink-pi-tray");
  await tray.locator(".ink-pi-note-input").fill("为什么这一步成立？");
  await page.evaluate(() => {
    const h = window.inkDesktopHarness;
    const id = h.documents.a;
    const op = h.storedDocuments.get(id)!.operations[0];
    if (op.kind !== "stroke") throw new Error("missing stroke");
    h.clipTrays.set(id, {revision: 1, clips: [{
      clip_id: "pad-1", captured_head_seq: 1, page_id: op.stroke.page_id,
      stroke_ids: [op.stroke.id], label: "第一行", created_at: "t1",
    }]});
  });
  await expect(tray.locator(".ink-clip-thumb")).toBeVisible();
  await expect(tray.locator(".ink-pi-note-input")).toBeFocused();
  await expect(tray.locator(".ink-clip-check")).not.toBeChecked();
  await tray.locator(".ink-clip-check").check();
  await tray.locator('[data-action="submit-pi"]').click();
  await expect(tray.locator(".ink-clip-sent-badge")).toHaveText("已发");
  expect(await page.evaluate(() => window.inkDesktopHarness.piTurns)).toMatchObject([
    { note: "为什么这一步成立？", source_device: "desktop", clips: [{ label: "第一行" }] },
  ]);
  await expect(page.locator("#ink-mode-badge")).toHaveText("平板镜像");
});

test("P3.1.1 a tablet-held manuscript offers continue and transfer instead of a raw error",async({page})=>{
  await remoteHolder(page);
  await page.getByRole("button",{name:"平板书写",exact:true}).click();
  await expect(page.locator(".ink-lan-writer")).toBeVisible();
  await expect(page.locator("[data-writer-detail]")).toContainText("平板已连接");
  await expect(page.getByRole("button",{name:"生成配对二维码",exact:true})).toBeHidden();
  await page.getByRole("button",{name:"在这台平板继续",exact:true}).click();
  const resume=await page.locator("[data-link]").inputValue();
  expect(resume).toContain("#doc=");expect(resume).not.toContain("pair=");
  await page.getByRole("button",{name:"换一台设备书写",exact:true}).click();
  expect(await page.locator("[data-link]").inputValue()).toContain("#pair=");
  await expect(page.locator("[data-link-note]")).toContainText("原平板仍可继续书写");
  const args=await page.evaluate(()=>(window as unknown as {inkDesktopHarness:Harness}).inkDesktopHarness.behavior.pairingArgs);
  expect(args.at(-1)).toMatchObject({allowTransfer:true});
  await expect(page.locator(".ink-lan-panel")).not.toContainText("takeover_required");
});

test("P3.1.1 transferring away from an offline or unsynced tablet asks first",async({page})=>{
  await remoteHolder(page,{remoteConnected:false});
  await page.getByRole("button",{name:"平板书写",exact:true}).click();
  await expect(page.locator("[data-writer-detail]")).toContainText("平板当前未连接");
  await page.getByRole("button",{name:"换一台设备书写",exact:true}).click();
  await expect(page.locator("[data-transfer-warning]")).toContainText("导出恢复草稿");
  await expect(page.locator(".ink-lan-pairing")).toBeHidden();
  await page.getByRole("button",{name:"先去原平板同步",exact:true}).click();
  await setBehavior(page,{remoteConnected:true,remotePending:3});
  await expect(page.locator("[data-writer-detail]")).toContainText("待同步 3");
  await page.getByRole("button",{name:"换一台设备书写",exact:true}).click();
  await expect(page.locator("[data-transfer-warning]")).toContainText("3 个操作未同步");
  await page.getByRole("button",{name:"仍然转交",exact:true}).click();
  await expect(page.locator(".ink-lan-pairing")).toBeVisible();
  expect(await page.locator("[data-link]").inputValue()).toContain("#pair=");
});

test("P3.1.1 setup is bound to the manuscript and hands the tablet straight into writing",async({page})=>{
  await page.getByRole("button",{name:"平板书写",exact:true}).click();
  await page.getByRole("button",{name:"首次设置平板",exact:true}).click();
  await expect(page.locator('[data-setup-step="writing"]')).toBeVisible();
  await expect(page.locator("[data-setup-status]")).toContainText("平板上点击“开始书写”");
  const args=await page.evaluate(()=>(window as unknown as {inkDesktopHarness:Harness}).inkDesktopHarness.behavior.pairingArgs);
  expect(args.at(-1)).toMatchObject({setup:true,confirmTransfer:false,expectedHead:0});
  await expect(page.locator("#ink-mode-badge")).toHaveText("平板镜像");
  await setBehavior(page,{handoff:"claimed"});
  await expect(page.locator('[data-setup-step="writing"]')).toHaveClass(/is-done/);
  await expect(page.locator("[data-status]")).toContainText("平板已接手这份手稿");
});

test("P3.1.1 setup for a manuscript held by another tablet needs an explicit transfer",async({page})=>{
  await remoteHolder(page);
  await page.getByRole("button",{name:"平板书写",exact:true}).click();
  await page.getByRole("button",{name:"首次设置平板",exact:true}).click();
  await expect(page.locator("[data-setup-transfer]")).toBeVisible();
  await expect(page.locator("[data-setup-status]")).toContainText("正在由另一台设备书写");
  await page.getByRole("button",{name:"转交给这台平板",exact:true}).click();
  await expect(page.locator("[data-setup-status]")).toContainText("平板上点击“开始书写”");
  const args=await page.evaluate(()=>(window as unknown as {inkDesktopHarness:Harness}).inkDesktopHarness.behavior.pairingArgs);
  expect(args.at(-1)).toMatchObject({setup:true,confirmTransfer:true});
});

async function lassoCenter(page: Page): Promise<void> {
  const box = (await page.locator("#desktop-ink-board .ink-input").boundingBox())!;
  const x = box.x + box.width / 2, y = box.y + box.height / 2;
  await page.mouse.move(x - 110, y - 90);
  await page.mouse.down();
  for (const [px, py] of [[x + 110, y - 90], [x + 110, y + 90], [x - 110, y + 90], [x - 110, y - 85]]) {
    await page.mouse.move(px, py, { steps: 6 });
  }
  await page.mouse.up();
}

test("Slice 1a desktop lasso micro-menu, drag-to-Pi without moving strokes, and read-only snapshot gating", async ({ page }) => {
  await expect.poll(() => page.evaluate(() => window.inkDesktopHarness.workspace.currentDocumentId())).toBeTruthy();
  const badge = page.locator("#desktop-ink-pi-badge");
  await expect(badge).toBeVisible();
  await expect(badge.locator(".pi-mascot-svg")).toBeVisible();

  // Draw a stroke and lasso-select it.
  await writeLine(page, 0);
  await expect(page.locator("#ink-save-badge")).toContainText("head 1");
  await page.locator("#desktop-ink-select").click();
  await lassoCenter(page);

  const menu = page.locator("#desktop-ink-board .ink-lasso-menu");
  await expect(menu).toBeVisible();
  await expect(menu.getByRole("button", { name: "收进小π", exact: true })).toBeVisible();
  await expect(menu.getByRole("button", { name: "直发小π", exact: true })).toBeVisible();
  await expect(menu.getByRole("button", { name: "改色", exact: true })).toBeVisible();
  await expect(menu.getByRole("button", { name: "删除", exact: true })).toBeVisible();

  // Inline recolor via micro-menu commits one restyle op.
  await menu.getByRole("button", { name: "改色", exact: true }).click();
  await menu.locator('.ink-lasso-swatch[data-recolor-swatch="#2e7d32"]').click();
  await expect(page.locator("#ink-save-badge")).toContainText("head 2");
  const lastOpKind = await page.evaluate(() => {
    const h = window.inkDesktopHarness;
    const ops = h.storedDocuments.get(h.documents.a)!.operations;
    return { count: ops.length, last: ops.at(-1) };
  });
  expect(lastOpKind.count).toBe(2);
  expect(lastOpKind.last).toMatchObject({ kind: "restyle", color: "#2e7d32" });

  // Drag selected stroke directly onto Xiao-Pi badge: captures clip WITHOUT moving strokes (no transform op).
  const canvasBox = (await page.locator("#desktop-ink-board .ink-input").boundingBox())!;
  const badgeBox = (await badge.boundingBox())!;
  await page.mouse.move(canvasBox.x + canvasBox.width / 2, canvasBox.y + canvasBox.height / 2);
  await page.mouse.down();
  await page.mouse.move(badgeBox.x + badgeBox.width / 2, badgeBox.y + badgeBox.height / 2, { steps: 12 });
  await expect(page.locator("#desktop-ink-board .ink-pi-dock")).toHaveClass(/is-receiving/);
  await page.mouse.up();

  await expect(badge.locator(".ink-pi-count")).toHaveText("1");
  await expect(page.locator("#ink-save-badge")).toContainText("head 2");
  const opCountAfterDrop = await page.evaluate(() => {
    const h = window.inkDesktopHarness;
    return h.storedDocuments.get(h.documents.a)!.operations.length;
  });
  expect(opCountAfterDrop).toBe(2);

  // Open Xiao-Pi tray, verify thumbnail + postures + submit payload.
  await badge.click();
  const tray = page.locator("#desktop-ink-pi-tray");
  await expect(tray).toBeVisible();
  await expect(tray.locator(".ink-clip-card")).toHaveCount(1);
  expect(await tray.locator(".ink-clip-thumb").first().getAttribute("src")).toMatch(/^data:image\/png;base64,/);

  await tray.getByRole("button", { name: "帮审漏洞", exact: true }).click();
  // Slice 1b: the desktop entry calls the shared submission service with ids
  // and the capture head only (no pixels, boxes or colours).
  await tray.locator('[data-action="submit-pi"]').click();
  await expect(tray.locator(".ink-pi-feedback")).toContainText("电脑已接收");
  const sent = await page.evaluate(() => window.inkDesktopHarness.piTurns);
  expect(sent).toHaveLength(1);
  expect(sent[0]).toMatchObject({ posture: "audit_gaps", thread_mode: "continue", source_device: "desktop", captured_head_seq: 2, note: "" });
  expect(Object.keys(sent[0]).sort()).toEqual(["captured_head_seq", "clips", "document_id", "note", "posture", "request_id", "source_device", "thread_mode"]);
  expect(Object.keys((sent[0].clips as object[])[0]).sort()).toEqual(["label", "page_id", "stroke_ids"]);
  expect((sent[0].clips as Array<{ label?: string }>)[0].label).toBe("片段 #1");

  // Accepted clips STAY in the tray as unchecked "已发" bookmarks so they can be reused.
  await expect(tray.locator(".ink-clip-card")).toHaveCount(1);
  await expect(tray.locator(".ink-clip-sent-badge").first()).toHaveText("已发");
  await expect(tray.locator(".ink-clip-check").first()).not.toBeChecked();
  await expect(tray.locator('[data-action="clear-sent-clips"]')).toBeVisible();
  await tray.locator('[data-action="close-tray"]').click();
  await expect(tray).toBeHidden();

  // Direct-send `[ 直发小π ]` sends ONLY the newly selected clip immediately
  // without dragging along unrelated staged drafts and without forcing the tray open.
  await page.locator("#desktop-ink-pen").click();
  await writeLine(page, 65);
  await expect(page.locator("#ink-save-badge")).toContainText("head 3");
  await page.locator("#desktop-ink-select").click();
  // Re-check clip #1 inside the tray? No, stage an unsent clip on stroke 1, then direct-send stroke 2!
  const box = (await page.locator("#desktop-ink-board .ink-input").boundingBox())!;
  const cx = box.x + box.width / 2, cy = box.y + box.height / 2;
  await page.mouse.move(cx - 110, cy + 35);
  await page.mouse.down();
  for (const [px, py] of [[cx + 110, cy + 35], [cx + 110, cy + 95], [cx - 110, cy + 95], [cx - 110, cy + 40]]) {
    await page.mouse.move(px, py, { steps: 6 });
  }
  await page.mouse.up();
  await expect(menu).toBeVisible();
  await menu.getByRole("button", { name: "直发小π", exact: true }).click();
  await expect.poll(() => page.evaluate(() => window.inkDesktopHarness.piTurns.length)).toBe(2);
  const directTurn = await page.evaluate(() => window.inkDesktopHarness.piTurns[1]);
  expect(directTurn).toMatchObject({ posture: "audit_gaps", thread_mode: "continue", source_device: "desktop" });
  expect(directTurn.clips).toHaveLength(1);
  // Tray did not force-open over the canvas; opening it shows both sent clips and supports clearSent.
  await expect(tray).toBeHidden();
  await badge.click();
  await expect(tray.locator(".ink-clip-card")).toHaveCount(2);
  await expect(tray.locator(".ink-clip-sent-badge")).toHaveCount(2);
  await tray.locator('[data-action="clear-sent-clips"]').click();
  await expect(tray.locator(".ink-clip-card")).toHaveCount(0);
  await tray.locator('[data-action="close-tray"]').click();

  // Web Speech API graceful fallback: hidden when unsupported, visible & transcribes when available.
  await page.evaluate(() => {
    const host = window as unknown as { SpeechRecognition?: unknown; webkitSpeechRecognition?: unknown };
    host.SpeechRecognition = undefined;
    host.webkitSpeechRecognition = undefined;
  });
  await badge.click();
  const micBtn = tray.locator('[data-action="voice-dictate"]');
  await expect(micBtn).toBeHidden();
  await tray.locator('[data-action="close-tray"]').click();

  await page.evaluate(() => {
    class MockRecognition {
      lang = "";
      continuous = false;
      interimResults = false;
      maxAlternatives = 1;
      onstart: (() => void) | null = null;
      onresult: ((e: unknown) => void) | null = null;
      onerror: ((e: unknown) => void) | null = null;
      onend: (() => void) | null = null;
      start() {
        this.onstart?.();
        setTimeout(() => {
          this.onresult?.({ results: [{ isFinal: true, length: 1, 0: { transcript: "这里 SVD 怎么对应权重" } }] });
          this.onend?.();
        }, 20);
      }
      stop() { this.onend?.(); }
      abort() { this.onend?.(); }
    }
    (window as unknown as { webkitSpeechRecognition?: unknown }).webkitSpeechRecognition = MockRecognition;
  });
  await badge.click();
  await expect(micBtn).toBeVisible();
  await micBtn.click();
  await expect(tray.locator(".ink-pi-note-input")).toHaveValue("这里 SVD 怎么对应权重");
  await tray.locator('[data-action="close-tray"]').click();

  await badge.click();
  const trayTop = (await tray.boundingBox())!.y;
  await page.evaluate(() => {
    class InterruptedSpeech {
      onerror?: (event: { error: string }) => void;
      onend?: () => void;
      start() {
        (window as any).interruptSpeech = () => {
          this.onerror?.({ error: "aborted" });
          this.onend?.();
        };
      }
    }
    (window as any).webkitSpeechRecognition = InterruptedSpeech;
  });
  await micBtn.click();
  await expect(micBtn).toBeDisabled();
  await expect(micBtn).toHaveAttribute("aria-pressed", "false");
  await page.evaluate(() => (window as any).interruptSpeech());
  await expect(tray.locator(".ink-pi-feedback")).toContainText("aborted");
  expect((await tray.boundingBox())!.y).toBeCloseTo(trayTop, 0);
  await tray.getByRole("button", { name: "用键盘听写" }).click();
  await expect(tray.locator(".ink-pi-note-input")).toBeFocused();
  await expect(tray.locator(".ink-pi-note-input")).toHaveValue("这里 SVD 怎么对应权重");
  await tray.locator('[data-action="close-tray"]').click();

  // In read-only snapshot mode, recolor & delete are hidden while stage/send to Pi stay available.
  await page.getByRole("button", { name: "保存快照", exact: true }).click();
  await page.locator("#ink-dialog [data-choice=ok]").click();
  await page.locator("#ink-snapshot-list .ink-session-item").click();
  await expect(page.locator("#ink-editability-badge")).toHaveText("只读");
  await lassoCenter(page);
  await expect(menu).toBeVisible();
  await expect(menu.getByRole("button", { name: "收进小π", exact: true })).toBeVisible();
  await expect(menu.getByRole("button", { name: "直发小π", exact: true })).toBeVisible();
  await expect(menu.getByRole("button", { name: "改色", exact: true })).toBeHidden();
  await expect(menu.getByRole("button", { name: "删除", exact: true })).toBeHidden();
});
