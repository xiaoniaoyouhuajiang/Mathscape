import { expect, test, type Page } from "@playwright/test";

async function openAppWithDialogue(page: Page) {
  await page.addInitScript(() => sessionStorage.setItem("harness.richMap", "1"));
  await page.setViewportSize({ width: 1360, height: 840 });
  await page.goto("/tests/app.html");
  await page.getByRole("button", { name: "展开沙箱对话" }).click();
  const dock = page.locator(".sandbox-dock");
  await expect(dock.locator(".sandbox-dock-input")).toBeVisible();
  return dock;
}

test.describe("Batch 4A · Study assets (Pi excerpts + interactive visuals across Ink & Map)", () => {
  test("excerpt Pi KaTeX/table reply to Ink & Map, preview in Ink drawer, and jump back to dialogue", async ({
    page,
  }) => {
    const dock = await openAppWithDialogue(page);

    // Seed a finalized Xiao-Pi reply with KaTeX formula and Markdown table.
    const replyMd =
      "任意向量可分解为 $v = p + r$，其中 $p \\in U$ 且 $r \\perp U$。\n\n| 分量 | 含义 |\n| --- | --- |\n| $p$ | 正交投影 |\n| $r$ | 垂直残差 |";
    await page.evaluate((text) => {
      const { transcript, emitDialogue } = window.appHarness.dialogueFixture;
      const userEntry = {
        ts: "2026-12-27T08:00:00Z",
        role: "user" as const,
        text: "请用直觉讲一下正交分解",
        round_id: "r-ortho-1",
        thread_id: "d1",
      };
      const agentEntry = {
        ts: "2026-12-27T08:00:05Z",
        role: "agent" as const,
        text,
        round_id: "r-ortho-1",
        thread_id: "d1",
        outcome: "completed",
      };
      transcript.push(userEntry, agentEntry);
      emitDialogue({ kind: "transcript", sandbox_session_id: "workspace", entry: userEntry });
      emitDialogue({ kind: "transcript", sandbox_session_id: "workspace", entry: agentEntry });
    }, replyMd);

    const agentRow = dock.locator('.sandbox-line.role-agent[data-round-id="r-ortho-1"]');
    await expect(agentRow).toBeVisible();

    // Open Excerpt / Pin dialog from the assistant reply hover footer (zero model calls!).
    await agentRow.locator(".pi-action-excerpt").click({ force: true });
    const dialog = page.locator('[data-study-asset-dialog="promote"]');
    await expect(dialog).toBeVisible();
    await expect(dialog).toContainText("小π直观解释 · 非正式证明");
    // Excerpt preview must not collapse to zero height in flex layout, and inactive selection checkbox stays truly hidden.
    const previewBox = await dialog.locator(".study-asset-excerpt-preview").boundingBox();
    expect(previewBox && previewBox.height).toBeGreaterThanOrEqual(40);
    await expect(dialog.locator(".study-asset-selection-opt")).toBeHidden();

    // Customize short title & personal note, select Ink note + Map node (`引理 1.4`).
    await dialog.locator("input.study-asset-input").first().fill("正交分解双分量直觉");
    await dialog.locator("textarea.study-asset-textarea").fill("写习题 10.3.4 第 2 步时核对投影与残差");

    const inkCheck = dialog.locator(".study-asset-target-box").first().locator('input[type="checkbox"]').first();
    if (!(await inkCheck.isChecked())) await inkCheck.check();

    const mapNodeRow = dialog.locator(".study-asset-map-row", { hasText: "引理 1.4" }).locator('input[type="checkbox"]');
    await mapNodeRow.check();

    await dialog.getByRole("button", { name: "保存并挂载" }).click();
    await expect(dialog).toBeHidden();

    // Verify ZERO agent messages were sent by excerpting.
    expect(
      await page.evaluate(() => window.appHarness.sandboxCalls.filter((c) => c.command === "send").length),
    ).toBe(0);

    // Collapse Xiao-Pi dock, open Ink workspace, and inspect「本稿参考」drawer.
    await page.getByRole("button", { name: "收起为浮动入口" }).click();
    await expect(dock).toBeHidden();

    await page.getByRole("button", { name: "手写" }).click();
    const drawerToggle = page.locator("#ink-study-assets-toggle");
    await expect(drawerToggle).toBeVisible();
    await expect(drawerToggle).toHaveText("本稿参考（1）");
    await drawerToggle.click();

    const drawer = page.locator("#ink-study-assets-drawer");
    await expect(drawer).toBeVisible();
    const card = drawer.locator(".study-asset-card").first();
    await expect(card).toContainText("正交分解双分量直觉");
    await expect(card).toContainText("写习题 10.3.4 第 2 步时核对投影与残差");

    // Expand inline preview and verify KaTeX + Markdown table both rendered cleanly.
    await card.getByRole("button", { name: "展开预览" }).click();
    await expect(card.locator(".study-asset-card-body .katex")).toHaveCount(5);
    await expect(card.locator(".study-asset-card-body table")).toBeVisible();

    // Click「回原对话」-> slides out real sandbox-dock right beside Ink and jumps to round.
    await card.getByRole("button", { name: "回原对话" }).click();
    await expect(dock).toBeVisible();
    await expect(dock.locator('.sandbox-line.role-agent[data-round-id="r-ortho-1"]')).toBeVisible();
  });

  test("Map Inspector attaches unpromoted workspace Sketch, replays it, and survives Ink unlink", async ({
    page,
  }) => {
    const dock = await openAppWithDialogue(page);

    // Register an unpromoted workspace sketch and seed a promoted excerpt attached to both Ink & Map.
    await page.evaluate(async () => {
      window.appHarness.registerSketch({
        schema_version: "math_sketch_artifact v0",
        sketch_id: "mathscape:sketch/ortho-bipartite",
        spec: {
          title: "残差流二部图解",
          summary: "演示列向量与残差方向的几何对应",
          html: '<div class="ms-card"><strong>Bipartite Flow</strong></div>',
          epistemic_status: "illustration",
          caveats: ["仅作直觉示意，非形式证明"],
        },
        created_at: "2026-12-27T08:10:00Z",
      });
    });

    await page.evaluate(() => {
      const { transcript, emitDialogue } = window.appHarness.dialogueFixture;
      const entry = {
        ts: "2026-12-27T08:05:00Z",
        role: "agent" as const,
        text: "最小二乘解满足法方程 $A^\\top A x = A^\\top b$。",
        round_id: "r-lsq-1",
        thread_id: "d1",
        outcome: "completed",
      };
      transcript.push(entry);
      emitDialogue({ kind: "transcript", sandbox_session_id: "workspace", entry });
    });

    // Promote excerpt to both Ink note and Map node (`引理 1.4`).
    const row = dock.locator('.sandbox-line.role-agent[data-round-id="r-lsq-1"]');
    await row.locator(".pi-action-excerpt").click({ force: true });
    const promote = page.locator('[data-study-asset-dialog="promote"]');
    await promote.locator("input.study-asset-input").first().fill("法方程几何意义");
    const inkCheck = promote.locator(".study-asset-target-box").first().locator('input[type="checkbox"]').first();
    if (!(await inkCheck.isChecked())) await inkCheck.check();
    await promote.locator(".study-asset-map-row", { hasText: "引理 1.4" }).locator('input[type="checkbox"]').check();
    await promote.getByRole("button", { name: "保存并挂载" }).click();
    await expect(promote).toBeHidden();

    // Collapse dock and select `引理 1.4` on the map to inspect Map Inspector「学习参考」.
    await page.getByRole("button", { name: "收起为浮动入口" }).click();
    await page.evaluate(() => window.appHarness.selectNode("r-cite-unit"));

    const inspectorSection = page.locator(".detail-study-assets");
    await expect(inspectorSection).toBeVisible();
    await expect(inspectorSection).toContainText("学习参考（1）");
    await expect(inspectorSection).toContainText("法方程几何意义");

    // Attach the unpromoted workspace Sketch from Map Inspector library picker!
    await inspectorSection.getByRole("button", { name: "+ 挂接参考" }).click();
    const picker = page.locator('[data-study-asset-dialog="library"]');
    await expect(picker).toBeVisible();
    await picker.locator(".study-asset-library-row", { hasText: "残差流二部图解" }).click();
    await picker.locator("textarea.study-asset-textarea").fill("复习节点时直接看图解");
    await picker.getByRole("button", { name: "挂接到此处" }).click();
    await expect(picker).toBeHidden();

    await expect(inspectorSection).toContainText("学习参考（2）");
    const sketchCard = inspectorSection.locator(".study-asset-card", { hasText: "残差流二部图解" });
    await expect(sketchCard).toContainText("复习节点时直接看图解");

    // Replay the attached sketch inside the single-instance preview modal.
    await sketchCard.getByRole("button", { name: "回放图解" }).click();
    const previewModal = page.locator(".study-asset-preview-modal");
    await expect(previewModal).toBeVisible();
    await expect(previewModal).toContainText("小π直观解释 · 非正式证明");
    await expect(previewModal.locator("iframe")).toBeVisible();
    await previewModal.getByRole("button", { name: "关闭" }).click();

    // Unlink `法方程几何意义` from Ink workspace; verify Map Inspector's link stays intact!
    await page.getByRole("button", { name: "手写" }).click();
    await page.locator("#ink-study-assets-toggle").click();
    const inkCard = page.locator("#ink-study-assets-drawer .study-asset-card", { hasText: "法方程几何意义" });
    await expect(inkCard).toBeVisible();
    await inkCard.getByRole("button", { name: "解除挂载" }).click();
    await expect(inkCard).toHaveCount(0);

    await page.locator("#ink-close").click();
    await page.evaluate(() => window.appHarness.selectNode("r-cite-unit"));
    await expect(inspectorSection.locator(".study-asset-card", { hasText: "法方程几何意义" })).toBeVisible();
  });

  test("preserves readable copy when source turn disappears and degrades erased stroke anchor to page-level", async ({
    page,
  }) => {
    await openAppWithDialogue(page);

    // Seed an excerpt anchored to a specific stroke on Ink note `a`, then erase the stroke & remove source turn.
    await page.evaluate(async () => {
      const docA = window.appHarness.storedDocuments.get(window.appHarness.documents.a)!;
      const pageId = docA.pages[0].id;
      docA.operations.push({
        seq: 1,
        command_id: "cmd-s1",
        kind: "stroke",
        stroke: {
          id: "stroke-keep-1",
          page_id: pageId,
          capture_segment_id: "seg",
          pointer_type: "pen",
          status: "completed",
          brush: {
            renderer: "perfect-freehand@1.2.3",
            color: "#111111",
            width: 3,
            smoothing: 0.5,
            streamline: 0.5,
            thinning: 0.5,
            simulate_pressure: false,
          },
          points: [
            { x: 20, y: 20, t_us: 0, pressure: 0.5, tilt_x_deg: null, tilt_y_deg: null, buttons: 1 },
            { x: 60, y: 50, t_us: 1000, pressure: 0.5, tilt_x_deg: null, tilt_y_deg: null, buttons: 1 },
          ],
        },
      });
      const { createOrAttachStudyAsset } = await import("../src/study-assets/api");
      await createOrAttachStudyAsset({
        request_id: "req-degrade-1",
        kind: "dialogue_excerpt",
        title: "收敛半径边界注记",
        author_attribution: "小π",
        markdown_copy: "仅当 $|x| < 1$ 时几何级数 $\\sum_{n=0}^{\\infty} x^n = \\frac{1}{1-x}$ 绝对收敛。",
        dialogue_source: {
          session_id: "workspace",
          thread_id: "d1",
          round_id: "r-deleted-round",
          speaker: "agent",
          byte_start: 0,
          byte_end: 40,
        },
        targets: [
          {
            host_kind: "ink_note",
            host_id: window.appHarness.documents.a,
            reader_note: "检验 x=2 反例前先看这里",
            host_anchor: {
              page_id: pageId,
              captured_head_seq: 1,
              stroke_ids: ["stroke-keep-1"],
            },
          },
        ],
      });
      // Erase the stroke afterwards.
      docA.operations.push({
        seq: 2,
        command_id: "cmd-erase-s1",
        kind: "erase",
        stroke_ids: ["stroke-keep-1"],
      });
    });

    await page.getByRole("button", { name: "收起为浮动入口" }).click();
    await page.getByRole("button", { name: "手写" }).click();
    await page.locator("#ink-study-assets-toggle").click();

    const card = page.locator("#ink-study-assets-drawer .study-asset-card", { hasText: "收敛半径边界注记" });
    await expect(card).toBeVisible();
    await expect(card).toContainText("原圈选笔迹已擦除，保留第 1 页页级关联");
    await expect(card).toContainText("原对话回合已不可用，仍可阅读已保存的摘录副本");
    await expect(card.getByRole("button", { name: "回原对话" })).toBeDisabled();

    // Excerpt KaTeX copy is still 100% readable!
    await card.getByRole("button", { name: "展开预览" }).click();
    await expect(card.locator(".study-asset-card-body .katex")).toHaveCount(2);

    // Explicit delete copy via preview modal removes it cleanly after confirmation.
    await card.getByRole("button", { name: "编辑注记" }).click();
    const modal = page.locator(".study-asset-preview-modal");
    await expect(modal).toBeVisible();
    await modal.getByRole("button", { name: "删除副本" }).click();
    await expect(modal.locator(".study-asset-delete-warn")).toBeVisible();
    await modal.getByRole("button", { name: "确认删除副本" }).click();
    await expect(modal).toBeHidden();
    await expect(card).toHaveCount(0);
  });

  test("floating Reference Shelf quick-pins to focused inquiry and inserts highlighted LaTeX selection into receipt draft without auto-saving", async ({
    page,
  }) => {
    const dock = await openAppWithDialogue(page);

    // Seed an excerpt in the study reference library + a workspace sketch.
    await page.evaluate(async () => {
      window.appHarness.registerSketch({
        schema_version: "math_sketch_artifact v0",
        sketch_id: "mathscape:sketch/shelf-proj",
        spec: {
          title: "投影垂足动态图解",
          summary: "拖动向量观察投影与残差正交",
          html: "<div>Sketch</div>",
          epistemic_status: "illustration",
          caveats: [],
        },
        created_at: "2026-12-28T01:00:00Z",
      });
      const { createOrAttachStudyAsset } = await import("../src/study-assets/api");
      await createOrAttachStudyAsset({
        request_id: "req-shelf-seed-1",
        kind: "dialogue_excerpt",
        title: "最佳逼近与垂足条件",
        author_attribution: "小π",
        markdown_copy:
          "第一段铺垫说明。\n\n关键性质：投影满足 $v - p \\perp U$ 且距离最小。\n\n第三段补充说明。",
        targets: [],
      });
    });

    // Create a question in「我的问题」; creating auto-focuses it and returns to dialogue, so reopen「我的问题」.
    await dock.getByRole("button", { name: /我的问题/ }).click();
    const inquiryInput = dock.locator(".inquiry-inline-text");
    await expect(inquiryInput).toBeVisible();
    await inquiryInput.fill("为什么最佳逼近等价于残差正交？");
    await inquiryInput.press("Enter");
    await expect(dock.locator(".inquiry-focus-capsule")).toContainText("为什么最佳逼近等价于残差正交？");
    await dock.getByRole("button", { name: /我的问题/ }).click();

    const row = dock.locator(".inquiry-row", { hasText: "为什么最佳逼近等价于残差正交？" });
    await expect(row).toBeVisible();
    // Expand details and verify「学习参考」section sits above receipts with epistemic guard.
    await row.locator(".inquiry-row-more").click();
    const inquiryRefSection = row.locator(".inquiry-study-assets");
    await expect(inquiryRefSection).toBeVisible();
    await expect(inquiryRefSection).toContainText("不替代下方本人演绎回执");

    // Open the global floating Reference Shelf from the topbar trigger button.
    const shelfTrigger = page.locator("#study-shelf-button");
    await expect(shelfTrigger).toBeVisible();
    await shelfTrigger.click();

    const shelf = page.locator("#study-shelf-window");
    await expect(shelf).toBeVisible();
    await expect(shelf.locator(".study-shelf-context-strip")).toContainText("为什么最佳逼近等价于残差正交？");
    await expect(shelf.locator(".study-shelf-card")).toHaveCount(2);

    // Filter to「小π摘录」and verify only the excerpt remains.
    await shelf.locator(".study-shelf-filters").getByRole("button", { name: "小π摘录" }).click();
    await expect(shelf.locator(".study-shelf-card")).toHaveCount(1);

    const excerptCard = shelf.locator(".study-shelf-card", { hasText: "最佳逼近与垂足条件" });
    await expect(excerptCard).toBeVisible();

    // One-click「挂到当前问题」pins it directly to the expanded inquiry in place!
    await excerptCard.getByRole("button", { name: "挂到当前问题" }).click();
    await expect(inquiryRefSection).toContainText("学习参考（1）");
    await expect(inquiryRefSection.locator(".study-asset-card", { hasText: "最佳逼近与垂足条件" })).toBeVisible();

    // Expand excerpt body inside the floating shelf, select ONLY the middle paragraph with KaTeX!
    await excerptCard.getByRole("button", { name: "展开正文" }).click();
    const shelfBody = excerptCard.locator(".study-shelf-card-body");
    await expect(shelfBody.locator(".katex")).toHaveCount(1);

    await page.evaluate(() => {
      const body = document.querySelector("#study-shelf-window .study-shelf-card-body");
      if (!body) throw new Error("missing shelf body");
      const paragraphs = body.querySelectorAll("p");
      const mid = paragraphs[1];
      if (!mid) throw new Error("missing middle paragraph");
      const range = document.createRange();
      range.selectNodeContents(mid);
      const sel = window.getSelection();
      sel?.removeAllRanges();
      sel?.addRange(range);
    });

    // Click「插入回执草稿」-> inserts ONLY the highlighted LaTeX fragment into editable textarea, NEVER auto-saves!
    await excerptCard.getByRole("button", { name: "插入回执草稿" }).click();
    const receiptTextarea = dock.locator(".inquiry-receipt-body");
    await expect(receiptTextarea).toBeVisible();
    const draftValue = await receiptTextarea.inputValue();
    expect(draftValue).toContain("关键性质");
    expect(draftValue).toContain("$v - p \\perp U$");
    expect(draftValue).not.toContain("第一段铺垫说明");
    expect(draftValue).not.toContain("第三段补充说明");

    // Verify ZERO receipts were auto-saved by inserting.
    expect(
      await page.evaluate(() => window.appHarness.sandboxCalls.filter((c) => c.command === "create_receipt").length),
    ).toBe(0);

    // Close the shelf, verify「从参考夹取用」inside the receipt form re-opens it cleanly.
    await shelf.locator(".study-shelf-close-btn").click();
    await expect(shelf).toBeHidden();
    await dock.locator(".inquiry-receipt-open-shelf").click();
    await expect(shelf).toBeVisible();

    // Learner rewrites in their own words and saves manually -> receipt persists!
    await shelf.locator(".study-shelf-close-btn").click();
    await receiptTextarea.fill(`${draftValue}\n\n我自己的推导：展开 ||v - (p + u)||^2 交叉项消失。`);
    await dock.locator(".inquiry-receipt-save").click();
    await expect(dock.locator(".inquiry-receipt")).toHaveCount(1);
    expect(
      await page.evaluate(() => window.appHarness.sandboxCalls.filter((c) => c.command === "create_receipt").length),
    ).toBe(1);
  });
});
