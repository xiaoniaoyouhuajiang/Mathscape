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

test("explicit suggestion without focus, guide-first step notes/menu, skip and unavailable reading toast", async ({ page }) => {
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
  // Minutes input is removed; legacy empty criterion input is not rendered.
  await expect(middle.getByLabel("预计用时（分钟）")).toHaveCount(0);
  await middle.getByLabel("笔记").fill("算到内积，符号待查");
  await middle.getByText("下次从这里继续").click();
  await middle.getByText("下移").click();
  await editor.getByText("保存路线", { exact: true }).click();
  const card = dock.locator(".route-saved");
  await expect(card).toHaveCount(1);
  await expect(card.locator(".route-step").last()).toHaveAttribute("open", "");
  await expect(card.locator(".route-step").last()).toContainText("算到内积");
  // Guide-first view renders zero form inputs until user opts in.
  await expect(card.locator("textarea, input")).toHaveCount(0);
  await card.locator(".route-step").first().locator("summary").click();
  await card.getByRole("button", { name: "标记完成" }).click();
  await expect(dock.locator(".route-saved")).toContainText("已处理 1/3 步");
  await card.locator(".route-step").last().locator("summary").click();
  await card.getByRole("button", { name: "查看材料" }).click();
  await expect(page.locator("#toast")).toContainText("位置失效");
  // Inline step menu supports skipping directly without opening a full-page form.
  const lastStep = card.locator(".route-step").last();
  await lastStep.locator(".route-step-menu-toggle").click();
  await lastStep.getByRole("button", { name: "跳过" }).click();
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
  await editor.getByLabel("笔记").fill("本地推导");
  await page.evaluate(() => window.appHarness.advanceRouteRevision());
  await editor.getByRole("button", { name: "保存路线" }).click();
  await expect(editor.getByRole("status")).toContainText("已有新版本");
  await expect(editor.getByLabel("笔记")).toHaveValue("本地推导");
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
  test(`reading opens main ArtifactReader with collapsible non-occluding banner at ${width}px`, async ({ page }) => {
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
    // Main reader opens unobstructed; docked sidebar stays open at desktop width,
    // while floating dialogue (narrow viewport) collapses out of the way.
    const readerHost = page.locator("#reader");
    await expect(readerHost).toBeVisible();
    if (width >= 1140) {
      await expect(dock).toBeVisible();
    } else {
      await expect(dock).toBeHidden();
    }
    const banner = readerHost.locator(".reader-study-banner");
    await expect(banner).toBeVisible();
    await expect(banner.locator(".reader-study-banner-body")).toBeHidden();
    await banner.locator(".reader-study-banner-toggle").click();
    await expect(banner.locator(".reader-study-banner-body")).toBeVisible();
    await expect(banner.locator(".reader-study-banner-body")).toContainText("画出分解");
    await expect(banner.getByRole("button", { name: "新建手稿" })).toBeVisible();
    await banner.locator(".reader-study-banner-back").click();
    await expect(dock).toBeVisible();
  });
}

test("opening study reading from docked sidebar while single-pane Ink is open enters split view and keeps sidebar", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 850 });
  const md = offer.steps[1].readings[0].pin!;
  const suggestion = { goal: "核对投影", steps: [
    { action: "阅读投影定义", readings: [{ label: "投影公式", pin: md }] },
  ] };
  await page.evaluate(({ replyText, mdId }) => {
    const h = window.appHarness;
    h.sandboxRound.replyText = replyText;
    h.routeReadings.set(mdId, new TextEncoder().encode("\0正交投影公式：$P(w)=(u^Tw)u$").buffer);
  }, { replyText: "```mathscape-route-v1\n" + JSON.stringify(suggestion) + "\n```", mdId: md.artifact_id });

  const dock = page.locator(".sandbox-dock");
  const input = dock.locator(".sandbox-dock-input");
  await input.fill("给投影阅读材料");
  await input.press("Enter");
  const offerCard = dock.locator(".route-offer");
  await expect(offerCard).toBeVisible();

  // Switch center to single-pane Ink workspace while chat remains docked in the right sidebar.
  await page.getByRole("button", { name: "手写", exact: true }).click();
  const inkWorkspace = page.locator("#ink-workspace");
  await expect(inkWorkspace).toBeVisible();
  await expect(inkWorkspace).not.toHaveClass(/is-split/);
  await expect(dock).toBeVisible();

  // Click 「查看材料」 from the docked sidebar: Ink automatically enters split view
  // (left reader, right Ink) AND the docked sidebar stays open!
  await offerCard.getByRole("button", { name: "查看材料" }).click();
  await expect(inkWorkspace).toBeVisible();
  await expect(inkWorkspace).toHaveClass(/is-split/);
  const splitReader = page.locator("#ink-split-reader #reader");
  await expect(splitReader).toBeVisible();
  await expect(splitReader.locator(".reader-study-banner")).toBeVisible();
  await expect(dock).toBeVisible();
});

test("one-click adopt on focused question and guide-first inline note + overview reopen", async ({ page }) => {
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
  // One-click adopt straight from offer card when a question is focused.
  await dock.getByRole("button", { name: "收入当前问题" }).click();
  await expect(dock.getByRole("button", { name: "已收入问题" })).toBeDisabled();
  await tab.click();
  const saved = dock.locator(".route-saved");
  await expect(saved).toHaveCount(1);
  // Add an inline note without opening a full-page edit form.
  await saved.getByRole("button", { name: "记笔记" }).click();
  await saved.locator("textarea").fill("先看正交补再看投影");
  await saved.getByRole("button", { name: "保存笔记" }).click();
  await expect(saved).toContainText("先看正交补再看投影");
  const overview = dock.locator(".route-overview");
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
  await expect(saved).toHaveAttribute("open", "");
  await expect(dock.locator(".route-editor")).toHaveCount(0);
  await expect(dock.locator(".inquiry-row")).toHaveCount(1);
  // Deleting a saved route uses a two-click inline confirm and removes it cleanly.
  await saved.getByRole("button", { name: "删除路线" }).click();
  await saved.getByRole("button", { name: "确认删除" }).click();
  await expect(dock.locator(".route-saved")).toHaveCount(0);
});

test("adopting a different route offers replace vs keep-both and deduplicates identical offers", async ({ page }) => {
  const dock = page.locator(".sandbox-dock");
  const tab = dock.getByRole("button", { name: "我的问题" });
  await tab.click();
  const q = dock.locator(".inquiry-inline-text");
  await q.fill("正交补与最小改动");
  await q.press("Enter");
  const input = dock.locator(".sandbox-dock-input");

  // Round 1: adopt first route.
  await page.evaluate(replyText => { window.appHarness.sandboxRound.replyText = replyText; }, message);
  await input.fill("路线 1");
  await input.press("Enter");
  await expect(dock.locator(".route-offer")).toHaveCount(1);
  await dock.locator(".route-offer").nth(0).getByRole("button", { name: "收入当前问题" }).click();
  await expect(dock.locator(".route-offer").nth(0).getByRole("button", { name: "已收入问题" })).toBeDisabled();

  // Round 2: identical offer deduplicates instead of stacking.
  await input.fill("再给一次同样路线");
  await input.press("Enter");
  await expect(dock.locator(".route-offer")).toHaveCount(2);
  await dock.locator(".route-offer").nth(1).getByRole("button", { name: "收入当前问题" }).click();
  await expect(page.locator("#toast")).toContainText("已在当前问题下");

  // Round 3: different route prompts replace vs keep-both; replacing keeps route count at 1.
  const revised = { goal: "新版精简路线", steps: [{ action: "直接验证投影幂等性", readings: [{ label: "投影定义", pin: null }] }] };
  await page.evaluate(replyText => { window.appHarness.sandboxRound.replyText = replyText; },
    "```mathscape-route-v1\n" + JSON.stringify(revised) + "\n```");
  await input.fill("换一条更短的路线");
  await input.press("Enter");
  await expect(dock.locator(".route-offer")).toHaveCount(3);
  const lastOffer = dock.locator(".route-offer").nth(2);
  await lastOffer.getByRole("button", { name: "收入当前问题" }).click();
  await expect(lastOffer.locator(".route-adopt-choice")).toBeVisible();
  await lastOffer.getByRole("button", { name: "替换当前路线" }).click();
  await expect(page.locator("#toast")).toContainText("已替换");

  await tab.click();
  await expect(dock.locator(".route-saved")).toHaveCount(1);
  await expect(dock.locator(".route-saved")).toContainText("新版精简路线");
});
