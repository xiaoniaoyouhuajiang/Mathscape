import { expect,test,type Browser,type Page } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { control, writeLine, lassoAll } from "./support/ink-pad";

async function chooseStyle(page: Page, style: string): Promise<void> {
  await page.locator('[data-action="paper"]').click();
  await page.locator('.ink-paper-dialog [data-action="' + style + '"]').click();
  await page.locator('[data-action="apply-paper"]').click();
}

test.beforeEach(async({page})=>{const fixture=await control("fresh");await page.goto(fixture.url);await expect(page.locator("#pad-connection")).toContainText("电脑已连接");});
test.afterEach(async()=>{await control("resume");});

test("HTTPS InkPad automatically persists writing and creates a desktop snapshot",async({page})=>{
  await writeLine(page);await expect(page.locator("#pad-local-status")).toContainText("待同步 0");await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  const state=await control("status");expect(state.document.document.operations).toHaveLength(1);
  await page.getByRole("button",{name:"保存快照",exact:true}).click();await expect(page.locator("#pad-status")).toContainText("电脑已保存快照");
  expect((await control("status")).snapshots).toHaveLength(1);
  await page.reload();await expect(page.locator("#pad-desktop-status")).toContainText("head 1");await expect(page.locator("#pad-connection")).toContainText("电脑已连接");
});

test("the tablet writing surface refits when changing from landscape to portrait",async({page})=>{
  await page.setViewportSize({width:1280,height:800});
  await page.setViewportSize({width:800,height:1280});
  await expect.poll(()=>page.locator("#pad-board .ink-paper").evaluate((element)=>{
    const canvas=element as HTMLCanvasElement;
    return canvas.getContext("2d")!.getImageData(Math.floor(canvas.width/2),Math.floor(canvas.height/2),1,1).data[3];
  })).toBe(255);
  await writeLine(page);await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  expect((await control("status")).document.document.operations).toHaveLength(1);
});

test("offline handwriting survives page reload and drains after the computer returns",async({page,context})=>{
  await writeLine(page,-30);await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  await expect.poll(()=>page.evaluate(()=>!!navigator.serviceWorker.controller)).toBe(true);
  await control("pause");await context.setOffline(true);await writeLine(page,30);await expect(page.locator("#pad-local-status")).toContainText("待同步 1");
  await page.reload();await expect(page.locator("#pad-local-status")).toContainText("待同步 1");
  await context.setOffline(false);await control("resume");await expect(page.locator("#pad-desktop-status")).toContainText("head 2");await expect(page.locator("#pad-local-status")).toContainText("待同步 0");
  expect((await control("status")).document.document.operations).toHaveLength(2);
});

test("desktop process restart restores the same authenticated writer and operation history",async({page})=>{
  await writeLine(page);await expect(page.locator("#pad-desktop-status")).toContainText("head 1");await control("restart");await expect(page.locator("#pad-connection")).toContainText("电脑已连接");
  await writeLine(page,40);await expect(page.locator("#pad-desktop-status")).toContainText("head 2");expect((await control("status")).document.document.operations).toHaveLength(2);
});

test("cached drafts retain their own writer and history when switching documents",async({page})=>{
  await writeLine(page);await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  const original=await page.locator("#pad-drafts").inputValue();
  const next=await control("fresh");await page.goto(next.url);await expect(page.locator("#pad-connection")).toContainText("电脑已连接");
  await expect(page.locator("#pad-desktop-status")).toContainText("head 0");const second=await page.locator("#pad-drafts").inputValue();
  await writeLine(page,30);await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  await page.locator("#pad-drafts").selectOption(original);await expect(page.locator("#pad-connection")).toContainText("电脑已连接");await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  await writeLine(page,-30);await expect(page.locator("#pad-desktop-status")).toContainText("head 2");
  await page.locator("#pad-drafts").selectOption(second);await expect(page.locator("#pad-connection")).toContainText("电脑已连接");await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  expect((await control("status")).document.document.operations).toHaveLength(1);
});

test("an old epoch keeps its offline draft after the desktop takes back writing",async({page,context})=>{
  await writeLine(page,-30);await expect(page.locator("#pad-desktop-status")).toContainText("head 1");await context.setOffline(true);await control("pause");await writeLine(page,30);await expect(page.locator("#pad-local-status")).toContainText("待同步 1");
  await control("reclaim");await control("resume");await context.setOffline(false);await expect(page.locator("#pad-connection")).toContainText("会话");
  await expect(page.locator("#pad-local-status")).toContainText("待同步 1");expect((await control("status")).document.document.operations).toHaveLength(1);
  const downloaded=page.waitForEvent("download");await page.getByRole("button",{name:"导出恢复草稿"}).click();const file=await downloaded;const json=JSON.parse(await readFile((await file.path())!,"utf8"));expect(json.operations).toHaveLength(2);
});

test("a failed local transaction preserves the drawing and retries the original operation",async({page})=>{
  await page.evaluate(()=>{
    const original=IDBDatabase.prototype.transaction;
    const state=globalThis as typeof globalThis & {restoreInkStorage?:()=>void};
    IDBDatabase.prototype.transaction=function(...args:Parameters<typeof original>){
      const transaction=original.apply(this,args);
      if(args[1]==="readwrite"&&Array.from(transaction.objectStoreNames).includes("operations"))queueMicrotask(()=>transaction.abort());
      return transaction;
    };
    state.restoreInkStorage=()=>{IDBDatabase.prototype.transaction=original;};
  });
  await writeLine(page);await expect(page.locator("#pad-local-status")).toContainText("未保存");
  await expect(page.locator("#pad-status")).toContainText("本机保存失败");
  await expect(page.getByRole("button",{name:"笔",exact:true})).toBeDisabled();
  expect((await control("status")).document.document.operations).toHaveLength(0);
  const downloaded=page.waitForEvent("download");await page.getByRole("button",{name:"导出恢复草稿"}).click();
  expect(JSON.parse(await readFile((await (await downloaded).path())!,"utf8")).operations).toHaveLength(1);
  await page.evaluate(()=>(globalThis as typeof globalThis & {restoreInkStorage?:()=>void}).restoreInkStorage?.());
  await page.getByRole("button",{name:"立即同步",exact:true}).click();
  await expect(page.locator("#pad-desktop-status")).toContainText("head 1");await expect(page.locator("#pad-local-status")).toContainText("待同步 0");
  await page.reload();await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  expect((await control("status")).document.document.operations).toHaveLength(1);
});

test("first-time setup downloads the public CA, detects HTTPS trust and reports readiness",async({page})=>{
  const fixture=await control("setup");
  await page.goto(fixture.setup_url);
  await expect(page.getByRole("heading",{name:"保存电脑的信任证书"})).toBeVisible();
  const downloaded=page.waitForEvent("download");await page.getByRole("link",{name:"下载证书"}).click();
  const file=await downloaded;expect(file.suggestedFilename()).toMatch(/^Mathscape-InkPad-[0-9a-f]{8}\.crt$/);
  expect((await readFile((await file.path())!)).toString("latin1")).not.toContain("PRIVATE KEY");
  await expect(page.locator("#setup-trust")).toContainText("已信任当前电脑");
  await page.getByRole("link",{name:"完成安装检测"}).click();
  await expect(page.getByRole("heading",{name:"设置完成"})).toBeVisible();
  await expect(page.locator("#setup-summary")).toContainText("生成书写二维码");
  const status=(await control("status")).setup;
  expect(status).toMatchObject({opened:true,certificate_downloaded:true,https_trusted:true,complete:true});
});

/** A second tablet: its own IndexedDB, so it holds no credential for the manuscript. */
async function otherDevice(browser:Browser):Promise<Page>{const context=await browser.newContext({ignoreHTTPSErrors:true,acceptDownloads:true,viewport:{width:1100,height:820}});return context.newPage();}
async function finishSetup(page:Page,url:string){
  await page.goto(url);await expect(page.locator("#setup-trust")).toContainText("已信任当前电脑");
  await page.getByRole("link",{name:"完成安装检测"}).click();await expect(page.getByRole("heading",{name:"设置完成"})).toBeVisible();
}

test("setup on the tablet that already holds the manuscript resumes it without a second QR code",async({page})=>{
  await writeLine(page);await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  const fixture=await control("setup_bound");await finishSetup(page,fixture.setup_url);
  await expect(page.locator("#setup-start-text")).toContainText("已持有这份手稿的书写权");
  await page.getByRole("button",{name:"开始书写",exact:true}).click();
  await expect(page.locator("#pad-connection")).toContainText("电脑已连接");await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  expect(new URL(page.url()).hash).toBe("");
  await writeLine(page,40);await expect(page.locator("#pad-desktop-status")).toContainText("head 2");
  expect((await control("status")).setup.handoff).toBe("resumed");
});

test("setup on a new tablet waits for desktop confirmation, then takes over writing",async({page,browser})=>{
  await writeLine(page);await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  const fixture=await control("setup_bound");const tablet=await otherDevice(browser);await finishSetup(tablet,fixture.setup_url);
  await expect(tablet.locator("#setup-start-text")).toContainText("等待电脑");
  expect((await control("prepare_handoff")).setup).toMatchObject({handoff:"requested",transfer_confirmation:true});
  await expect(tablet.locator("#setup-start-text")).toContainText("确认转交");
  await expect(tablet.getByRole("button",{name:"开始书写",exact:true})).toBeDisabled();
  await writeLine(page,40);await expect(page.locator("#pad-desktop-status")).toContainText("head 2");
  await control("confirm_handoff");
  await tablet.getByRole("button",{name:"开始书写",exact:true}).click();
  await expect(tablet.locator("#pad-connection")).toContainText("电脑已连接");await expect(tablet.locator("#pad-desktop-status")).toContainText("head 2");
  await expect(page.locator("#pad-connection")).toContainText("写入权已转移");
  await writeLine(tablet,-40);await expect(tablet.locator("#pad-desktop-status")).toContainText("head 3");
  const state=await control("status");expect(state.setup.handoff).toBe("claimed");expect(state.document.document.operations).toHaveLength(3);
  await tablet.context().close();
});

test("a resume link reopens the stored session and a transfer QR moves writing to another device",async({page,browser})=>{
  await writeLine(page);await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  const fixture=await control("status");
  await page.goto(`${fixture.base}/pad/#doc=missing-document`);await expect(page.locator("#pad-status")).toContainText("没有这份手稿的书写授权");
  await page.goto(`${fixture.base}/pad/#doc=${encodeURIComponent(fixture.document_id)}`);
  await expect(page.locator("#pad-connection")).toContainText("电脑已连接");await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  const offer=await control("transfer");const tablet=await otherDevice(browser);
  await writeLine(page,40);await expect(page.locator("#pad-desktop-status")).toContainText("head 2");
  await tablet.goto(offer.transfer_url);await expect(tablet.locator("#pad-connection")).toContainText("电脑已连接");await expect(tablet.locator("#pad-desktop-status")).toContainText("head 2");
  await expect(page.locator("#pad-connection")).toContainText("写入权已转移");
  await tablet.context().close();
});

async function renameOnPad(page:Page,title:string){await page.getByRole("button",{name:"改名",exact:true}).click();await page.locator("#pad-rename-input").fill(title);await page.getByRole("button",{name:"保存标题",exact:true}).click();}

test("N1 a desktop rename reaches the tablet and a tablet rename reaches the desktop",async({page})=>{
  await control("rename",{title:"电脑上的标题"});await expect(page.locator("#pad-title")).toHaveText("电脑上的标题");
  await writeLine(page);await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  expect((await control("status")).note.title).toBe("电脑上的标题");
  await renameOnPad(page,"  平板上的标题 ");await expect(page.locator("#pad-status")).toContainText("标题已同步");
  await expect(page.locator("#pad-title")).toHaveText("平板上的标题");
  expect((await control("status")).note).toMatchObject({title:"平板上的标题",title_mode:"manual",title_revision:2});
  await page.reload();await expect(page.locator("#pad-connection")).toContainText("电脑已连接");await expect(page.locator("#pad-title")).toHaveText("平板上的标题");
});

test("N1 an offline tablet rename is kept locally and a conflicting desktop rename asks first",async({page,context})=>{
  await writeLine(page);await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  await control("pause");await context.setOffline(true);await expect(page.locator("#pad-connection")).not.toContainText("电脑已连接");
  await renameOnPad(page,"平板离线标题");await expect(page.locator("#pad-status")).toContainText("连接电脑后自动同步");
  await writeLine(page,40);await expect(page.locator("#pad-local-status")).toContainText("待同步 1");
  await control("rename",{title:"电脑同时改的"});
  await context.setOffline(false);await control("resume");await expect(page.locator("#pad-connection")).toContainText("电脑已连接");
  await expect(page.locator("#pad-title-choice")).toBeVisible();await expect(page.locator("#pad-title-choice-text")).toContainText("电脑同时改的");
  // Replayed queued metadata must not overwrite the server's title.
  await expect(page.locator("#pad-desktop-status")).toContainText("head 2");expect((await control("status")).note.title).toBe("电脑同时改的");
  await page.getByRole("button",{name:"使用「平板离线标题」"}).click();await expect(page.locator("#pad-title")).toHaveText("平板离线标题");
  expect((await control("status")).note.title).toBe("平板离线标题");
});

test("N1 trashing a connected note fences the tablet and restoring it requires re-pairing",async({page,context})=>{
  await writeLine(page,-30);await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  await control("pause");await context.setOffline(true);await writeLine(page,30);await expect(page.locator("#pad-local-status")).toContainText("待同步 1");
  await control("resume");await context.setOffline(false);await expect(page.locator("#pad-connection")).toContainText("电脑已连接");
  await expect(page.locator("#pad-desktop-status")).toContainText("head 2");
  await control("trash");await expect(page.locator("#pad-status")).toContainText("回收站");
  await expect(page.getByRole("button",{name:"笔",exact:true})).toBeDisabled();await expect(page.getByRole("button",{name:"改名",exact:true})).toBeDisabled();
  expect((await control("status")).note.lifecycle).toBe("trashed");
  const receipt=(await control("restore")).lifecycle_receipt;expect(receipt.requires_repairing).toBe(true);
  await page.reload();await expect(page.getByRole("button",{name:"笔",exact:true})).toBeDisabled();
  expect((await control("status")).document.document.operations).toHaveLength(2);
});

test("N1 a tablet that was offline when the note was trashed keeps its pending writing and can export it",async({page,context})=>{
  await writeLine(page,-30);await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  await control("pause");await context.setOffline(true);await writeLine(page,30);await expect(page.locator("#pad-local-status")).toContainText("待同步 1");
  await control("trash");await context.setOffline(false);await control("resume");
  await expect(page.locator("#pad-status")).toContainText("回收站");await expect(page.getByRole("button",{name:"笔",exact:true})).toBeDisabled();
  await expect(page.locator("#pad-local-status")).toContainText("待同步 1");expect((await control("status")).document.document.operations).toHaveLength(1);
  const downloaded=page.waitForEvent("download");await page.getByRole("button",{name:"导出恢复草稿"}).click();
  expect(JSON.parse(await readFile((await (await downloaded).path())!,"utf8")).operations).toHaveLength(2);
});

test("N3.0 the tablet palette offers six presets, defaults to #193a66 and remembers its own choice",async({page})=>{
  const palette=page.getByRole("group",{name:"笔迹颜色"});
  await expect(palette.locator(".ink-swatch")).toHaveCount(6);await expect(palette).toHaveAttribute("data-color","#193a66");
  await writeLine(page,-45);await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  await palette.getByRole("button",{name:"绿"}).click();await expect(palette.getByRole("button",{name:"绿"})).toHaveAttribute("aria-pressed","true");
  await writeLine(page,45);await expect(page.locator("#pad-desktop-status")).toContainText("head 2");
  const colors=(await control("status")).document.document.operations.map((operation:{stroke:{brush:{color:string}}})=>operation.stroke.brush.color);
  expect(colors).toEqual(["#193a66","#2e7d32"]);
  await page.reload();await expect(page.locator("#pad-connection")).toContainText("电脑已连接");
  await expect(page.getByRole("group",{name:"笔迹颜色"})).toHaveAttribute("data-color","#2e7d32");
  expect(await page.evaluate(()=>localStorage.getItem("mathscape:ink-pad-color"))).toBe("#2e7d32");
  await expect(page.getByRole("combobox",{name:"最近手稿"})).toBeVisible();
  await expect(page.locator("#pad-drafts option").first()).toContainText("最近手稿");
});
test("N3.0 the tablet deletes a lasso selection with one erase that a single undo restores",async({page})=>{
  const remove=page.locator('.ink-lasso-menu [data-action="delete"]');
  await writeLine(page,-45);await writeLine(page,45);await expect(page.locator("#pad-desktop-status")).toContainText("head 2");
  await expect(remove).toBeHidden();
  await page.getByRole("button",{name:"套索选择",exact:true}).click();await lassoAll(page);
  await expect(remove).toBeEnabled();await remove.click();await expect(remove).toBeHidden();
  await expect(page.locator("#pad-desktop-status")).toContainText("head 3");
  const erase=(await control("status")).document.document.operations.at(-1);
  expect(erase.kind).toBe("erase");expect(erase.stroke_ids).toHaveLength(2);
  await page.getByRole("button",{name:"撤销",exact:true}).click();await expect(page.locator("#pad-desktop-status")).toContainText("head 4");
  const projection=(await control("status")).document.document.operations.at(-1);expect(projection.kind).toBe("undo");
});

test("N3a the tablet restyles a lasso selection with one undoable command",async({page})=>{
  const restyle=page.locator('.ink-lasso-menu [data-action="recolor"]');
  const palette=page.getByRole("group",{name:"笔迹颜色"});
  await writeLine(page,-45);await writeLine(page,45);await expect(page.locator("#pad-desktop-status")).toContainText("head 2");
  await expect(restyle).toBeHidden();
  await page.getByRole("button",{name:"套索选择",exact:true}).click();await lassoAll(page);
  await expect(restyle).toBeEnabled();
  await palette.getByRole("button",{name:"红"}).click();
  await restyle.click();
  await page.locator('.ink-lasso-menu [data-action="current-color"]').click();
  await expect(page.locator("#pad-desktop-status")).toContainText("head 3");
  const restyleOp=(await control("status")).document.document.operations.at(-1);
  expect(restyleOp.kind).toBe("restyle");expect(restyleOp.stroke_ids).toHaveLength(2);expect(restyleOp.color).toBe("#c62828");
  await page.getByRole("button",{name:"撤销",exact:true}).click();await expect(page.locator("#pad-desktop-status")).toContainText("head 4");
  expect((await control("status")).document.document.operations.at(-1).kind).toBe("undo");
});

test("N3a push-switch enters the new note without a pages error and keeps A switchable",async({page})=>{
  await writeLine(page,-30);await writeLine(page,30);
  await expect(page.locator("#pad-local-status")).toContainText("待同步 0");
  await expect(page.locator("#pad-desktop-status")).toContainText("head 2");
  const titleA=await page.locator("#pad-title").textContent();
  expect(titleA).toBeTruthy();
  const draftA=await page.locator("#pad-drafts").inputValue();

  page.once("dialog",dialog=>dialog.accept());
  const pushed=await control("push");
  expect(pushed.push.pushed).toBe(true);
  const titleB=pushed.push_title as string;

  await expect(page.locator("#pad-title")).toHaveText(titleB,{timeout:15000});
  await expect(page.locator("#pad-connection")).toContainText("电脑已连接");
  await expect(page.locator("#pad-connection")).not.toContainText("Cannot read properties");
  await expect(page.locator("#pad-status")).not.toContainText("Cannot read properties");
  await expect(page.locator("#pad-status")).toContainText(titleB);
  // Fresh note B starts empty (or at least not showing A's two strokes as the only content).
  await expect(page.locator("#pad-desktop-status")).toContainText("head 0");

  // A's strokes remain and are reachable via 最近手稿.
  await page.locator("#pad-drafts").selectOption(draftA);
  await expect(page.locator("#pad-title")).toHaveText(titleA!);
  await expect(page.locator("#pad-connection")).toContainText("电脑已连接");
  await expect(page.locator("#pad-desktop-status")).toContainText("head 2");
  const stateA=await control("status");
  expect(stateA.document.document.operations.filter((op:{kind:string})=>op.kind==="stroke")).toHaveLength(2);
});

test("N3b problem card shows from session_context, updates, clears, and follows a switch",async({page})=>{
  await expect(page.locator("#pad-problem-card")).toBeHidden();
  const linked=await control("link_primary",{target_title:"极限习题"});
  expect(linked.problem_card).toMatchObject({
    status:"unsupported",
    target_label:expect.any(String),
    body:expect.stringContaining("关联手稿"),
  });
  await expect(page.locator("#pad-problem-card")).toBeVisible({timeout:10000});
  await expect(page.locator("#pad-problem-card-body")).toContainText("关联手稿");
  await expect(page.locator("#pad-problem-card-meta")).toContainText("主关联");

  // Collapsed state persists across toggle.
  const details=page.locator("#pad-problem-card");
  await details.evaluate((el:HTMLDetailsElement)=>{el.open=false;el.dispatchEvent(new Event("toggle"));});
  expect(await page.evaluate(()=>localStorage.getItem("mathscape:ink-pad-problem-card-collapsed"))).toBe("1");

  await control("clear_primary");
  await expect(page.locator("#pad-problem-card")).toBeHidden({timeout:10000});

  await control("link_primary",{target_title:"再关联"});
  await expect(page.locator("#pad-problem-card")).toBeVisible({timeout:10000});
  await expect(page.locator("#pad-problem-card-body")).toContainText("再关联");

  const draftA=await page.locator("#pad-drafts").inputValue();
  const titleA=await page.locator("#pad-title").textContent();
  page.once("dialog",dialog=>dialog.accept());
  const pushed=await control("push");
  expect(pushed.push.pushed).toBe(true);
  await expect(page.locator("#pad-title")).toHaveText(pushed.push_title as string,{timeout:15000});
  // Fresh push note has no primary link → card clears.
  await expect(page.locator("#pad-problem-card")).toBeHidden({timeout:10000});

  await page.locator("#pad-drafts").selectOption(draftA);
  await expect(page.locator("#pad-title")).toHaveText(titleA!);
  await expect(page.locator("#pad-connection")).toContainText("电脑已连接");
  await expect(page.locator("#pad-problem-card")).toBeVisible({timeout:10000});
  await expect(page.locator("#pad-problem-card-body")).toContainText("再关联");
});

for(const target_kind of ["source_object","markdown"]){
  test(`problem card renders original text and math for ${target_kind}`,async({page,context})=>{
    const external:string[]=[];
    page.on("request",request=>{if(request.url().startsWith("https://example.com/"))external.push(request.url());});
    const linked=await control("link_primary_content",{target_kind});
    expect(linked.problem_card).toMatchObject({status:"ok",body_format:"markdown"});
    const card=page.locator("#pad-problem-card"),body=page.locator("#pad-problem-card-body");
    await expect(card).toBeVisible();
    await expect(page.locator("#pad-problem-card-title")).toHaveText(linked.problem_card.target_label);
    await expect(page.locator("#pad-problem-card-meta")).toContainText("尝试 · 主关联");
    await expect(body.locator("h2")).toHaveText("求极限");
    await expect(body.locator("strong")).toHaveText("数列");
    await expect(body.locator(".katex")).toHaveCount(2);
    await expect(body.locator(".katex-display")).toHaveCount(1);
    await expect(body.locator(".katex-error")).toHaveCount(0);
    await expect(body).not.toContainText("不属于主关联");
    expect(external).toEqual([]);
    await page.evaluate(()=>document.fonts.ready);
    expect(await page.evaluate(()=>document.fonts.check("16px KaTeX_Main"))).toBe(true);
    await writeLine(page);
    await expect(page.locator("#pad-desktop-status")).toContainText("head 1");

    // Formula fonts are bundled and recoverable through the pad's service worker.
    await expect.poll(()=>page.evaluate(()=>!!navigator.serviceWorker.controller)).toBe(true);
    const font=await page.evaluate(async()=>{
      const name=(await caches.keys()).find(name=>name.startsWith("mathscape-inkpad-static-"))!;
      const cache=await caches.open(name);
      return (await cache.keys()).find(request=>request.url.endsWith(".woff2"))?.url;
    });
    expect(font).toBeTruthy();
    await context.setOffline(true);
    expect(await page.evaluate(async url=>(await fetch(url!)).ok,font)).toBe(true);
    await context.setOffline(false);
  });
}

test("problem card missing text can be retried without losing writing",async({page})=>{
  await control("link_primary_content",{target_kind:"source_object",missing:true});
  await expect(page.locator("#pad-problem-card-status")).toContainText("原文暂时无法读取");
  await expect(page.locator("#pad-problem-card-body")).toBeHidden();
  const retry=page.getByRole("button",{name:"重新读取原文",exact:true});
  await expect(retry).toBeVisible();
  await writeLine(page);
  await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  await control("repair_card_source");
  await retry.click();
  await expect(page.locator("#pad-problem-card-body .katex")).toHaveCount(2);
  await expect(page.locator("#pad-problem-card-status")).toBeHidden();
  await expect(retry).toBeHidden();
  await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  await expect(page.locator("#pad-local-status")).toContainText("待同步 0");
});

test("reclaimed tablet stays online in standby, accepts re-auth push, and deduplicates old epochs",async({page})=>{
  await writeLine(page,-25);
  await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  await expect(page.locator("#pad-local-status")).toContainText("待同步 0");
  const titleA=(await page.locator("#pad-title").textContent())!;
  const oldKey=await page.locator("#pad-drafts").inputValue();

  await control("reclaim");
  await expect(page.locator("#pad-connection")).toContainText("已在线待命",{timeout:10000});
  await expect(page.locator("#pad-connection")).toContainText("会话");
  await expect(page.locator("#pad-connection")).toContainText("写入权已转移");
  await expect(page.getByRole("button",{name:"笔",exact:true})).toBeDisabled();
  await expect.poll(async()=>(await control("status")).lan_status.online_tablets).toBe(1);

  // Desktop pushes Note A itself back to the standby tablet without rescanning a QR code.
  page.once("dialog",dialog=>dialog.accept());
  const pushed=await control("push_current");
  expect(pushed.push.pushed).toBe(true);
  expect(pushed.push.online).toBe(1);

  await expect(page.locator("#pad-connection")).toContainText("电脑已连接",{timeout:15000});
  await expect(page.getByRole("button",{name:"笔",exact:true})).toBeEnabled();
  await expect(page.locator("#pad-title")).toHaveText(titleA);
  await expect(page.locator("#pad-desktop-status")).toContainText("head 1");

  // Superseded zero-pending old epoch of Note A was automatically pruned.
  const newKey=await page.locator("#pad-drafts").inputValue();
  expect(newKey).not.toBe(oldKey);
  const matchingLabels=await page.locator("#pad-drafts option").allTextContents();
  expect(matchingLabels.filter(text=>text.startsWith(titleA))).toHaveLength(1);
});

test("one-tap stale cache cleanup removes zero-pending revoked shells while keeping active note",async({page})=>{
  await writeLine(page,-25);
  await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  await expect(page.locator("#pad-local-status")).toContainText("待同步 0");
  const titleA=(await page.locator("#pad-title").textContent())!;

  await control("reclaim");
  await expect(page.locator("#pad-connection")).toContainText("已在线待命",{timeout:10000});

  // Push a fresh Note B from desktop while tablet is in standby.
  page.once("dialog",dialog=>dialog.accept());
  const pushed=await control("push");
  expect(pushed.push.pushed).toBe(true);
  const titleB=pushed.push_title as string;
  await expect(page.locator("#pad-title")).toHaveText(titleB,{timeout:15000});
  await expect(page.locator("#pad-connection")).toContainText("电脑已连接");

  // Revoked zero-pending Note A is now a cleanable stale shell; active Note B stays usable.
  const cleanBtn=page.locator("#pad-clean-stale");
  await expect(cleanBtn).toBeVisible({timeout:10000});
  await expect(cleanBtn).toContainText("清理旧缓存");
  await cleanBtn.click();

  await expect(cleanBtn).toBeHidden();
  await expect(page.locator("#pad-status")).toContainText("已清理");
  const remaining=await page.locator("#pad-drafts option").allTextContents();
  expect(remaining.some(text=>text.startsWith(titleA))).toBe(false);
  expect(remaining.some(text=>text.startsWith(titleB))).toBe(true);
});

test("Slice 1a lasso micro-menu supports inline recolor and delete with single undo on InkPad",async({page})=>{
  await writeLine(page,-35);await writeLine(page,35);
  await expect(page.locator("#pad-desktop-status")).toContainText("head 2");
  await page.getByRole("button",{name:"套索选择",exact:true}).click();
  await lassoAll(page);

  const menu=page.locator("#pad-board .ink-lasso-menu");
  await expect(menu).toBeVisible();
  await expect(menu.getByRole("button",{name:"收进小π",exact:true})).toBeVisible();
  await expect(menu.getByRole("button",{name:"直发小π",exact:true})).toBeVisible();
  await expect(menu.getByRole("button",{name:"改色",exact:true})).toBeVisible();
  await expect(menu.getByRole("button",{name:"删除",exact:true})).toBeVisible();

  await menu.getByRole("button",{name:"改色",exact:true}).click();
  const swatches=menu.locator(".ink-lasso-swatch");
  await expect(swatches).toHaveCount(6);
  await menu.locator('.ink-lasso-swatch[data-recolor-swatch="#c62828"]').click();
  await expect(page.locator("#pad-desktop-status")).toContainText("head 3");
  const restyleOp=(await control("status")).document.document.operations.at(-1);
  expect(restyleOp.kind).toBe("restyle");
  expect(restyleOp.color).toBe("#c62828");
  expect(restyleOp.stroke_ids).toHaveLength(2);

  await menu.getByRole("button",{name:"删除",exact:true}).click();
  await expect(menu).toBeHidden();
  await expect(page.locator("#pad-desktop-status")).toContainText("head 4");
  const eraseOp=(await control("status")).document.document.operations.at(-1);
  expect(eraseOp.kind).toBe("erase");
  expect(eraseOp.stroke_ids).toHaveLength(2);

  await page.getByRole("button",{name:"撤销",exact:true}).click();
  await expect(page.locator("#pad-desktop-status")).toContainText("head 5");
  expect((await control("status")).document.document.operations.at(-1).kind).toBe("undo");
});

test("offline selections replay once and survive clearing the tablet tray cache", async ({ page, context }) => {
  await writeLine(page, -35);
  await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  await expect.poll(() => page.evaluate(() => !!navigator.serviceWorker.controller)).toBe(true);
  await control("pause");
  await context.setOffline(true);
  await writeLine(page, 35);
  await expect(page.locator("#pad-local-status")).toContainText("待同步 1");
  await page.locator("#pad-pi-badge").click();
  await page.locator('[data-action="stage-page"]').click();
  await expect(page.locator(".ink-clip-card")).toHaveCount(1);
  await page.reload();
  await expect(page.locator("#pad-local-status")).toContainText("待同步 1");
  await context.setOffline(false);
  await control("resume");
  await expect(page.locator("#pad-desktop-status")).toContainText("head 2");
  await expect.poll(async () => (await control("status")).clip_revision).toBe(1);
  await page.evaluate(() => {
    for (const key of Object.keys(localStorage)) {
      if (key.startsWith("mathscape:ink-pad-clips")) localStorage.removeItem(key);
    }
  });
  await page.reload();
  await expect(page.locator("#pad-connection")).toContainText("电脑已连接");
  await page.locator("#pad-pi-badge").click();
  await expect(page.locator(".ink-clip-card")).toHaveCount(1);
  await expect(page.locator(".ink-clip-meta-text")).toContainText("2 笔");
  await expect(page.locator(".ink-clip-thumb")).toBeVisible();
  await page.locator(".ink-clip-remove").click();
  await expect.poll(async () => (await control("status")).clip_revision).toBe(2);
});

test("Slice 1a drag-to-Pi captures clip without moving original strokes and Xiao-Pi tray persists across reload",async({page})=>{
  const badge=page.locator("#pad-pi-badge");
  await expect(badge).toBeVisible();
  await expect(badge.locator(".pi-mascot-svg")).toBeVisible();

  await writeLine(page,-25);
  await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  await page.getByRole("button",{name:"套索选择",exact:true}).click();
  await lassoAll(page);

  // Drag from selection center directly onto Xiao-Pi's corner badge.
  const canvasBox=(await page.locator("#pad-board .ink-input").boundingBox())!;
  const badgeBox=(await badge.boundingBox())!;
  const startX=canvasBox.x+canvasBox.width/2;
  const startY=canvasBox.y+canvasBox.height/2-25;
  const dropX=badgeBox.x+badgeBox.width/2;
  const dropY=badgeBox.y+badgeBox.height/2;

  await page.mouse.move(startX,startY);
  await page.mouse.down();
  await page.mouse.move(dropX,dropY,{steps:12});
  await expect(page.locator("#pad-board .ink-pi-dock")).toHaveClass(/is-receiving/);
  await page.mouse.up();

  // Original stroke MUST NOT move: still only 1 operation (no transform op).
  await expect(badge.locator(".ink-pi-count")).toHaveText("1");
  await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  const opsAfterDrop=(await control("status")).document.document.operations;
  expect(opsAfterDrop).toHaveLength(1);
  expect(opsAfterDrop[0].kind).toBe("stroke");

  // Draw a second stroke, lasso it, and click "收进小π": silently stages without opening the tray.
  await page.getByRole("button",{name:"笔",exact:true}).click();
  await writeLine(page,45);
  await expect(page.locator("#pad-desktop-status")).toContainText("head 2");
  await page.getByRole("button",{name:"套索选择",exact:true}).click();
  await lassoAll(page);
  await page.locator("#pad-board .ink-lasso-menu").getByRole("button",{name:"收进小π",exact:true}).click();

  const tray=page.locator("#pad-pi-tray");
  await expect(tray).toBeHidden();
  await expect(badge.locator(".ink-pi-count")).toHaveText("2");

  // This desktop fixture has no dialogue handler. Both send paths must
  // report the same refusal and preserve the staged clips.
  const unavailable = "电脑端小π对话尚未就绪，请稍后重试，草稿已保留。";
  await page.locator("#pad-board .ink-lasso-menu").getByRole("button",{name:"直发小π",exact:true}).click();
  await expect(tray).toBeVisible();
  await expect(tray.locator(".ink-pi-feedback")).toHaveText(unavailable);
  await expect(tray.locator(".ink-clip-card")).toHaveCount(2);
  const firstThumbSrc=await tray.locator(".ink-clip-thumb").first().getAttribute("src");
  expect(firstThumbSrc).toMatch(/^data:image\/png;base64,/);

  // Rename clip #1, switch posture & thread mode, add note, and retry via tray submit.
  const labelInput=tray.locator(".ink-clip-label-input").first();
  await labelInput.fill("关键卡壳步");
  await labelInput.press("Enter");
  await tray.getByRole("button",{name:"卡壳点拨",exact:true}).click();
  await tray.getByRole("button",{name:"开新对话",exact:true}).click();
  await tray.locator(".ink-pi-note-input").fill("这一步奇异值分解怎么对应到权重");

  await tray.locator('[data-action="submit-pi"]').click();
  await expect(tray.locator(".ink-pi-feedback")).toHaveText(unavailable);
  await expect(tray.locator(".ink-clip-card")).toHaveCount(2);
  await expect(tray.locator(".ink-pi-note-input")).toHaveValue("这一步奇异值分解怎么对应到权重");
  await expect(page.locator("#pad-board .ink-pi-dock")).not.toHaveClass(/is-busy/);
  // Nothing was written to the manuscript.
  expect((await control("status")).document.document.operations).toHaveLength(2);

  // Reload preserves clips, renamed label, posture, and thread preference.
  await page.reload();
  await expect(page.locator("#pad-connection")).toContainText("电脑已连接");
  await expect(page.locator("#pad-pi-badge .ink-pi-count")).toHaveText("2");
  await page.locator("#pad-pi-badge").click();
  await expect(page.locator("#pad-pi-tray .ink-clip-label-input").first()).toHaveValue("关键卡壳步");
  await expect(page.locator("#pad-pi-tray").getByRole("button",{name:"卡壳点拨",exact:true})).toHaveAttribute("aria-pressed","true");
  await expect(page.locator("#pad-pi-tray").getByRole("button",{name:"开新对话",exact:true})).toHaveAttribute("aria-pressed","true");
});

test("tablet paper and cut/paste survive LAN replay, reload and snapshot", async ({ page, context }) => {
  await expect.poll(() => page.evaluate(() => !!navigator.serviceWorker.controller)).toBe(true);
  await chooseStyle(page,"night");
  await writeLine(page, -45);
  await writeLine(page, 45);
  await page.locator("#pad-select").click();
  await lassoAll(page);
  await expect(page.locator("#pad-desktop-status")).toContainText("head 3");
  await control("pause");
  await context.setOffline(true);
  await page.locator('.ink-lasso-menu [data-action="cut"]').click();
  await expect(page.locator("#pad-local-status")).toContainText("待同步 1");
  const canvas = page.locator("#pad-board .ink-input");
  const box = (await canvas.boundingBox())!;
  const touch = { pointerType: "touch", pointerId: 101, clientX: box.x + box.width / 2, clientY: box.y + box.height / 2 };
  await canvas.dispatchEvent("pointerdown", touch);
  await expect(page.locator(".ink-paste-bar")).toBeVisible();
  await canvas.dispatchEvent("pointerup", touch);
  await page.locator('[data-action="place"]').click();
  await expect(page.locator("#pad-local-status")).toContainText("待同步 2");
  await page.reload();
  await expect(page.locator("#pad-local-status")).toContainText("待同步 2");
  await expect(page.locator('[data-action="paper"]')).toHaveAttribute("data-dark", "true");
  await control("resume");
  await context.setOffline(false);
  await expect(page.locator("#pad-desktop-status")).toContainText("head 5", { timeout: 15000 });
  const ops = (await control("status")).document.document.operations;
  expect(ops.map((op: {kind: string}) => op.kind)).toEqual(["layout", "stroke", "stroke", "erase", "paste"]);
  expect(ops[4].strokes).toHaveLength(2);
  expect(ops[4].strokes[0].brush.color).toBe("#f4f1e9");
  await page.reload();
  await expect(page.locator("#pad-connection")).toContainText("电脑已连接");
  await expect(page.locator('[data-action="paper"]')).toHaveAttribute("data-dark", "true");
  await page.getByRole("button",{name:"保存快照",exact:true}).click();
  await expect(page.locator("#pad-status")).toContainText("电脑已保存快照");
});

test("infinite tablet keeps negative world coordinates, texture and local view on offline reload", async ({page,context}) => {
  await expect.poll(() => page.evaluate(() => !!navigator.serviceWorker.controller)).toBe(true);
  await page.locator('[data-action="paper"]').click();
  await page.locator('[data-action="chalk"]').click();
  await page.locator('[data-paper="infinite"]').check();
  await page.locator('[data-paper="ruling"]').selectOption("dots");
  await page.locator('[data-action="apply-paper"]').click();
  await expect(page.locator("#pad-desktop-status")).toContainText("head 2");
  const board = page.locator("#pad-board");
  await expect(board).toHaveAttribute("data-infinite", "true");
  await expect(page.locator("#pad-fit")).toHaveText("返回内容");
  const canvas = board.locator(".ink-input");
  await canvas.dispatchEvent("wheel", {deltaX:-1900, deltaY:-1700, deltaMode:0});
  await control("pause");
  await context.setOffline(true);
  await writeLine(page);
  await expect(page.locator("#pad-local-status")).toContainText("待同步 1");
  await page.reload();
  await expect(board).toHaveAttribute("data-infinite", "true");
  await expect(page.locator("#pad-local-status")).toContainText("待同步 1");
  await writeLine(page, 35);
  await expect(page.locator("#pad-local-status")).toContainText("待同步 2");
  await control("resume"); await context.setOffline(false);
  await expect(page.locator("#pad-desktop-status")).toContainText("head 4", {timeout:15000});
  const ops = (await control("status")).document.document.operations;
  expect(ops[0]).toMatchObject({ kind:"layout", grain:true, ruling:"dots", color:"#143e35" });
  expect(ops[1]).toMatchObject({ kind:"canvas", infinite:true });
  expect(ops[2].stroke.points[0].x).toBeLessThan(0);
  expect(ops[2].stroke.points[0].y).toBeLessThan(0);
  expect(ops[3].stroke.points[0].x).toBeCloseTo(ops[2].stroke.points[0].x, 0);
  await page.locator("#pad-fit").click();
  await expect(page.locator("#pad-desktop-status")).toContainText("head 4");
});

test("InkPad focus fullscreen mode hides chrome, keeps minimal pen pill and Xiao-Pi dock, and writes cleanly", async ({ page }) => {
  await page.setViewportSize({ width: 1180, height: 820 });
  const beforeBoard = (await page.locator("#pad-board").boundingBox())!;

  // Enter focus mode
  await page.locator("#pad-focus-enter").click();
  await expect(page.locator(".lab-pad")).toHaveClass(/is-focus-mode/);
  await expect(page.locator(".pad-header")).toBeHidden();
  await expect(page.locator(".ink-toolbar")).toBeHidden();
  await expect(page.locator(".pad-footer")).toBeHidden();
  await expect(page.locator("#pad-focus-dock")).toBeVisible();
  await expect(page.locator("#pad-pi-badge")).toBeVisible();

  // Canvas expands to occupy nearly the full viewport height
  await expect.poll(async () => (await page.locator("#pad-board").boundingBox())!.height).toBeGreaterThan(beforeBoard.height + 80);

  // Switch quick color swatch, write a stroke, undo & redo inside focus pill
  const secondSwatch = page.locator("#pad-focus-swatches .pad-focus-swatch").nth(1);
  await secondSwatch.click();
  await expect(secondSwatch).toHaveAttribute("aria-pressed", "true");

  await writeLine(page, 40);
  await expect.poll(async () => (await control("status")).document.document.operations.length).toBe(1);

  await page.locator("#pad-focus-undo").click();
  await expect.poll(async () => (await control("status")).document.document.operations.length).toBe(2);

  await page.locator("#pad-focus-redo").click();
  await expect.poll(async () => (await control("status")).document.document.operations.length).toBe(3);

  // Collapse pill into minimal chip, expand back, open overflow popover
  await page.locator("#pad-focus-collapse").click();
  await expect(page.locator("#pad-focus-pill")).toBeHidden();
  await expect(page.locator("#pad-focus-expand")).toBeVisible();
  await page.locator("#pad-focus-expand").click();
  await expect(page.locator("#pad-focus-pill")).toBeVisible();

  await page.locator("#pad-focus-more").click();
  await expect(page.locator("#pad-focus-popover")).toBeVisible();

  // Exit focus mode cleanly restores full chrome
  await page.locator("#pad-focus-exit").click();
  await expect(page.locator(".lab-pad")).not.toHaveClass(/is-focus-mode/);
  await expect(page.locator(".pad-header")).toBeVisible();
  await expect(page.locator(".ink-toolbar")).toBeVisible();
  await expect(page.locator(".pad-footer")).toBeVisible();
});

test("Batch 4B pinned study sticker pushes live to InkPad beneath strokes and syncs tablet collapse back to desktop", async ({ page }) => {
  await page.setViewportSize({ width: 1180, height: 820 });
  const pinned = await control("pin_study_card", {
    title: "平板正交贴纸",
    markdown: "正交分解满足 $v = p + r$ 且 $p \\perp r$。",
    x: 220,
    y: 220,
    width: 360,
  });

  // Live WSS push renders the KaTeX sticker on the tablet canvas
  const sticker = page.locator(`#pad-board .ink-study-sticker[data-sticker-link-id="${pinned.pinned_link_id}"]`);
  await expect(sticker).toBeVisible();
  await expect(sticker.locator(".katex")).toHaveCount(2);

  // Verify strict layering: sticker content (z=1, pointer-events: none) < settled strokes (z=2) < input (z=4)
  const layers = await page.evaluate(() => {
    const content = document.querySelector("#pad-board .ink-sticker-content-layer")!;
    const settled = document.querySelector("#pad-board .ink-settled")!;
    const input = document.querySelector("#pad-board .ink-input")!;
    return {
      contentZ: Number(getComputedStyle(content).zIndex),
      contentPe: getComputedStyle(content).pointerEvents,
      settledZ: Number(getComputedStyle(settled).zIndex),
      inputZ: Number(getComputedStyle(input).zIndex),
    };
  });
  expect(layers.contentPe).toBe("none");
  expect(layers.contentZ).toBeLessThan(layers.settledZ);
  expect(layers.settledZ).toBeLessThan(layers.inputZ);

  // Drawing a stroke across the canvas still commits normally and leaves sticker untouched
  await writeLine(page, 0);
  await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  await expect(sticker).toBeVisible();

  // Folding the sticker on the tablet syncs `collapsed: true` back to desktop SQLite and survives reload
  const handle = page.locator(`#pad-board .ink-sticker-handle[data-sticker-handle-link-id="${pinned.pinned_link_id}"]`);
  await handle.getByRole("button", { name: "折叠" }).click();
  await expect(sticker).toHaveClass(/is-collapsed/);
  await expect.poll(async () => (await control("status")).study_cards?.[0]?.canvas_card?.collapsed).toBe(true);

  await page.reload();
  await expect(page.locator("#pad-connection")).toContainText("电脑已连接");
  await expect(page.locator(`#pad-board .ink-study-sticker[data-sticker-link-id="${pinned.pinned_link_id}"]`)).toHaveClass(/is-collapsed/);
});
