import { expect, test } from "@playwright/test";

const offer = {
  goal: "解释方向干预",
  steps: [
    { action: "推导正交分解", readings: ["定义", "定理", "维数练习"].map(label => ({ label, pin: null })) },
    { action: "手算投影", readings: [{ label: "投影公式", pin: { kind: "markdown", artifact_id: "mathscape:artifact/sha256/" + "a".repeat(64), content_hash: "sha256:" + "a".repeat(64), start: 0, end: 6 } }, { label: "三维练习", pin: null }] },
    { action: "核对最小改动前提", readings: [{ label: "最佳逼近", pin: null }] },
  ],
};
const message = "先试试这三步。\n\n```mathscape-route-v1\n" + JSON.stringify(offer) + "\n```";

test.beforeEach(async ({ page }) => {
  await page.goto("/tests/app.html");
  await page.getByRole("button", { name: "展开沙箱对话" }).click();
});

test("explicit suggestion without focus, owner selection, reorder, skip and unavailable reading", async ({ page }) => {
  const dock = page.locator(".sandbox-dock");
  const input = dock.locator(".sandbox-dock-input");
  await page.evaluate(replyText => Object.assign(window.appHarness.sandboxRound, { replyText }), message);
  await input.fill("安排学习路线");
  await input.press("Enter");
  const proposal = dock.locator(".route-offer");
  await expect(proposal.locator(".route-step")).toHaveCount(3);
  await expect(proposal.locator(".route-step[open]")).toHaveCount(1);
  await proposal.getByRole("button", { name: "预览路线" }).click();
  const editor = dock.locator(".route-editor");
  await editor.getByText("保存路线", { exact: true }).click();
  await expect(editor.getByRole("status")).toContainText("请选择问题");
  const question = dock.locator(".inquiry-inline-text");
  await question.fill("为什么能投影？");
  await question.press("Enter");
  await expect(editor.locator("select").first()).not.toHaveValue("");
  await expect(dock.locator(".route-saved")).toHaveCount(0);
  await expect(editor.locator("textarea")).toHaveCount(0);
  const middle = editor.locator(".route-step").nth(1);
  await middle.locator("summary").first().click();
  await editor.getByRole("button", { name: "编辑路线" }).click();
  await expect(editor.locator(".route-step[open]")).toHaveCount(1);
  await middle.getByLabel("上次尝试").fill("算到内积，符号待查");
  await middle.getByText("下次从这里继续").click();
  await middle.getByText("下移").click();
  await editor.getByText("保存路线", { exact: true }).click();
  const card = dock.locator(".route-saved");
  await expect(card).toHaveCount(1);
  await expect(card.locator(".route-step").last()).toHaveAttribute("open", "");
  await expect(card.locator(".route-step").last()).toContainText("算到内积");
  await card.locator(".route-step").first().locator("summary").click();
  await card.getByRole("button", { name: "标记完成" }).click();
  await expect(dock.locator(".route-saved")).toContainText("已处理 1/3 步");
  await card.locator(".route-step").last().locator("summary").click();
  await card.getByRole("button", { name: "查看材料" }).click();
  await expect(page.getByRole("dialog")).toContainText("位置失效");
  await page.getByRole("button", { name: "关闭阅读" }).click();
  await card.getByRole("button", {name:"编辑路线",exact:true}).click();
  await editor.locator(".route-step").last().getByText("跳过").click();
  await expect(editor.getByRole("status")).toContainText("重新选择");
  await editor.getByText("保存路线", { exact: true }).click();
  await expect(card).toContainText("尚未选择续学点");
  await expect(card).toContainText("算到内积");
  await expect(dock.locator(".inquiry-row")).toHaveCount(1);
});

test("manual route cancellation and stale-window recovery preserve both edits", async ({ page }) => {
  const dock = page.locator(".sandbox-dock");
  const tab = dock.getByRole("button", { name: "我的问题" });
  await tab.click();
  const input = dock.locator(".inquiry-inline-text");
  await input.fill("向量分解");
  await input.press("Enter");
  await tab.click();
  await dock.locator(".inquiry-row-more").click();
  await dock.getByText("新建路线").click();
  const editor = dock.locator(".route-editor");
  await editor.getByLabel("这一步要做什么？").fill("画图");
  await editor.getByText("取消", { exact: true }).click();
  await expect(dock.locator(".route-saved")).toHaveCount(0);
  await dock.getByText("新建路线").click();
  await editor.getByLabel("这一步要做什么？").fill("分解向量");
  await editor.getByText("保存路线", { exact: true }).click();
  const card = dock.locator(".route-saved");
  await expect(card).toContainText("分解向量");
  await card.getByRole("button", { name: "编辑路线" }).click();
  await editor.getByLabel("上次尝试").fill("本地推导");
  await page.evaluate(() => window.appHarness.advanceRouteRevision());
  await editor.getByRole("button", { name: "保存路线" }).click();
  await expect(editor.getByRole("status")).toContainText("已有新版本");
  await expect(editor.getByLabel("上次尝试")).toHaveValue("本地推导");
  await editor.getByRole("button", { name: "另存为新路线" }).click();
  await expect(card).toHaveCount(2);
  await expect(card.first()).toContainText("另一窗口的目标");
  await expect(card.last()).toContainText("本地推导");
});

// A complete, synthetic two-page PDF; no dependency on a local textbook.
function twoPages(): number[] {
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
    ...[5, 6].map(i => `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 120 160] /Resources << >> /Contents ${i} 0 R >>`),
    ...[20, 70].map(x => {
      const body = `${x} 30 20 50 re f\n`;
      return `<< /Length ${body.length} >>\nstream\n${body}endstream`;
    }),
  ];
  let pdf = "%PDF-1.4\n";
  let refs = "0000000000 65535 f \n";
  objects.forEach((obj, i) => {
    refs += `${String(pdf.length).padStart(10, "0")} 00000 n \n`;
    pdf += `${i + 1} 0 obj\n${obj}\nendobj\n`;
  });
  const offset = pdf.length;
  pdf += `xref\n0 7\n${refs}trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n${offset}\n%%EOF`;
  return [1, 2, 0, 0, 0, 2, 0, 0, 0, ...new TextEncoder().encode(pdf)];
}

for (const width of [1280, 540]) {
  test(`reading before save and while editing preserves step, formula and draft at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 850 });
    const md = offer.steps[1].readings[0].pin!;
    const pdf = { kind: "pdf", artifact_id: "mathscape:artifact/sha256/" + "b".repeat(64),
      content_hash: "sha256:" + "b".repeat(64), first: 2, last: 2 };
    const suggestion = { goal: "解释 $P^2=P$", steps: [
      { action: "画出分解", minutes: 5, criterion: "两部分垂直", readings: [{ label: "分解定理", pin: md }] },
      { action: "计算投影", readings: [{ label: "投影练习", pin: pdf }, { label: "实验记录", pin: null, gap_reason: "尚未登记" }] },
    ] };
    await page.evaluate(({ replyText, mdId, pdfId, pdfBytes }) => {
      const h = window.appHarness;
      h.sandboxRound.replyText = replyText;
      h.routeReadings.set(mdId, new TextEncoder().encode("\0正交分解：$a+b$").buffer);
      h.routeReadings.set(pdfId, new Uint8Array(pdfBytes).buffer);
    }, { replyText: "```mathscape-route-v1\n" + JSON.stringify(suggestion) + "\n```", mdId: md.artifact_id,
      pdfId: pdf.artifact_id, pdfBytes: twoPages() });
    const dock = page.locator(".sandbox-dock");
    const input = dock.locator(".sandbox-dock-input");
    await input.fill("安排学习路线");
    await input.press("Enter");
    const offerCard = dock.locator(".route-offer");
    await expect(offerCard.locator(".katex")).toHaveCount(1);
    await expect(offerCard).toContainText("两部分垂直");
    await offerCard.getByRole("button", { name: "查看材料" }).click();
    const reader = page.getByRole("dialog", { name: "材料阅读" });
    await expect(reader.locator("article .katex")).toBeVisible();
    await expect(reader.getByText(/sha256:/)).not.toBeVisible();
    await reader.getByRole("button", { name: "关闭阅读" }).click();
    await offerCard.getByRole("button", { name: "预览路线" }).click();
    const editor = dock.locator(".route-editor");
    await editor.locator(".route-step-title").nth(1).click();
    await expect(editor.locator(".route-step[open]")).toHaveCount(1);
    await expect(editor).toContainText("尚未登记");
    await expect(editor.locator("input,textarea")).toHaveCount(0);
    await editor.getByRole("button", { name: "编辑路线" }).click();
    await editor.getByLabel("上次尝试").fill("先查方向");
    await editor.getByRole("button", { name: "查看材料" }).click();
    await expect(reader.locator('canvas[aria-label="PDF 2"]')).toBeVisible();
    await expect(reader.locator(".route-page-annotation")).toContainText("计算投影");
    expect(await reader.evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBeTruthy();
    await page.keyboard.press("Escape");
    await expect(reader).toHaveCount(0);
    await expect(editor.locator(".route-step[open]")).toContainText("计算投影");
    await expect(editor.getByLabel("上次尝试")).toHaveValue("先查方向");
    await editor.getByRole("button", { name: "返回预览" }).click();
    await expect(editor.getByRole("button", { name: "保存路线" })).toBeInViewport();
    await expect(editor).toContainText("先查方向");
    await expect(dock.locator(".route-saved")).toHaveCount(0);
  });
}

test("direct save from overview and compact question detail on reopen", async ({ page }) => {
  const dock = page.locator(".sandbox-dock");
  const tab = dock.getByRole("button", { name: "我的问题" });
  await tab.click();
  const q = dock.locator(".inquiry-inline-text");
  await q.fill("如何计算正交投影？");
  await q.press("Enter");
  await page.evaluate(replyText => { window.appHarness.sandboxRound.replyText = replyText; }, message);
  const input = dock.locator(".sandbox-dock-input");
  await input.fill("帮我安排学习路线");
  await input.press("Enter");
  await dock.getByRole("button", { name: "预览路线" }).click();
  const preview = dock.locator(".route-editor");
  await expect(preview.locator("input,textarea")).toHaveCount(0);
  await expect(preview.getByText("推导正交分解", { exact: true })).toHaveCount(1);
  await preview.getByRole("button", { name: "保存路线" }).click();
  const saved = dock.locator(".route-saved");
  await expect(saved).toHaveCount(1);
  const overview = dock.locator(".route-overview");
  // Finishing a draft by clicking the disclosure must not close it again
  // when the deferred refresh rebuilds the question list.
  await q.fill("未提交的新问题");
  await page.evaluate(() => {
    window.appHarness.inquiryBoard.inquiries[0].text = "投影问题（已更新）";
    window.appHarness.mapChanged();
  });
  await overview.locator(":scope > summary").click();
  await expect(dock.locator(".inquiry-row-text").first()).toContainText("投影问题（已更新）");
  await expect(q).toHaveValue("未提交的新问题");
  await expect(overview).toHaveAttribute("open", "");
  await expect(overview).toContainText("学习路线（1）");
  await expect(overview).toContainText("解释方向干预");
  await overview.getByRole("button", { name: "打开路线" }).click();
  await expect(dock.locator(".route-editor")).toBeVisible();
  await dock.getByText("取消", { exact: true }).click();
  await saved.locator(":scope > summary").click();
  await expect(saved.locator(".route-steps")).toBeHidden();
  await expect(saved.locator(":scope > summary")).toContainText("解释方向干预");
  await expect(dock.locator(".inquiry-row")).toHaveCount(1);
});
