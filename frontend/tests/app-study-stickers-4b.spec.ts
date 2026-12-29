import { expect, test, type Page } from "@playwright/test";

async function openInkWithSeededExcerpt(page: Page) {
  await page.addInitScript(() => sessionStorage.setItem("harness.richMap", "1"));
  await page.setViewportSize({ width: 1360, height: 840 });
  await page.goto("/tests/app.html");
  await expect(page.getByRole("button", { name: "手写" })).toBeVisible();

  const seeded = await page.evaluate(async () => {
    const docId = window.appHarness.documents.a;
    const doc = window.appHarness.storedDocuments.get(docId)!;
    const pageId = doc.pages[0].id;
    const { createOrAttachStudyAsset } = await import("../src/study-assets/api");
    const receipt = await createOrAttachStudyAsset({
      request_id: "req-4b-seed-1",
      kind: "dialogue_excerpt",
      title: "正交投影贴纸参考",
      author_attribution: "小π",
      markdown_copy: "任意向量分解为 $v = p + r$，其中 $p \\in U$ 且 $r \\perp U$。",
      targets: [
        {
          host_kind: "ink_note",
          host_id: docId,
          reader_note: "推导第 2 步前先核对垂足条件",
          host_anchor: {
            page_id: pageId,
          },
        },
      ],
    });
    return { docId, pageId, linkId: receipt.links[0].link_id };
  });

  await page.getByRole("button", { name: "手写" }).click();
  await expect(page.locator("#desktop-ink-board .ink-input")).toBeVisible();
  return seeded;
}

test.describe("Batch 4B · Pinned Canvas Reference Stickers & Focus Mode", () => {
  test("pins excerpt beneath ink strokes, survives drawing & erasing, drags/folds/hides, exports PNG, and unpins without deleting link", async ({
    page,
  }) => {
    const { docId, linkId } = await openInkWithSeededExcerpt(page);

    // Open「本稿参考」drawer and verify it docks cleanly on the RIGHT side beside the canvas (never wrapping to row 2)
    await page.locator("#ink-study-assets-toggle").click();
    const drawer = page.locator("#ink-study-assets-drawer");
    await expect(drawer).toBeVisible();
    const [boardRect, drawerRect] = await Promise.all([
      page.locator("#desktop-ink-board").boundingBox(),
      drawer.boundingBox(),
    ]);
    expect(boardRect && drawerRect).toBeTruthy();
    expect(drawerRect!.x).toBeGreaterThanOrEqual(boardRect!.x + boardRect!.width - 4);
    expect(drawerRect!.height).toBeGreaterThanOrEqual(boardRect!.height);

    const drawerCard = drawer.locator(".study-asset-card", { hasText: "正交投影贴纸参考" });
    await expect(drawerCard).toBeVisible();

    await drawerCard.getByRole("button", { name: "贴到画布" }).click();
    await expect(drawerCard).toContainText("已贴画布");

    // Verify world-space KaTeX sticker renders beneath strokes (`pointer-events: none`, z-index 1 < 2 < 4)
    const sticker = page.locator(`#desktop-ink-board .ink-study-sticker[data-sticker-link-id="${linkId}"]`);
    await expect(sticker).toBeVisible();
    await expect(sticker.locator(".katex")).toHaveCount(3);

    const zInfo = await page.evaluate(() => {
      const paper = document.querySelector("#desktop-ink-board .ink-paper")!;
      const content = document.querySelector("#desktop-ink-board .ink-sticker-content-layer")!;
      const settled = document.querySelector("#desktop-ink-board .ink-settled")!;
      const input = document.querySelector("#desktop-ink-board .ink-input")!;
      const handles = document.querySelector("#desktop-ink-board .ink-sticker-handles-layer")!;
      return {
        paperZ: Number(getComputedStyle(paper).zIndex),
        contentZ: Number(getComputedStyle(content).zIndex),
        contentPe: getComputedStyle(content).pointerEvents,
        settledZ: Number(getComputedStyle(settled).zIndex),
        inputZ: Number(getComputedStyle(input).zIndex),
        handlesZ: Number(getComputedStyle(handles).zIndex),
      };
    });
    expect(zInfo.contentPe).toBe("none");
    expect(zInfo.paperZ).toBeLessThan(zInfo.contentZ);
    expect(zInfo.contentZ).toBeLessThan(zInfo.settledZ);
    expect(zInfo.settledZ).toBeLessThan(zInfo.inputZ);
    expect(zInfo.inputZ).toBeLessThan(zInfo.handlesZ);

    // Draw a real stroke directly over the sticker body
    const stickerBox = (await sticker.boundingBox())!;
    const cx = stickerBox.x + stickerBox.width * 0.5;
    const cy = stickerBox.y + stickerBox.height * 0.6;
    await page.mouse.move(cx - 40, cy);
    await page.mouse.down();
    await page.mouse.move(cx + 40, cy + 12, { steps: 10 });
    await page.mouse.up();

    await expect.poll(async () =>
      page.evaluate((id) => window.appHarness.storedDocuments.get(id)!.operations.length, docId),
    ).toBe(1);

    // Whole-stroke eraser across the sticker erases ONLY the ink stroke and NEVER damages the sticker
    await page.locator("#desktop-ink-erase").click();
    await page.mouse.move(cx - 40, cy);
    await page.mouse.down();
    await page.mouse.move(cx + 40, cy + 12, { steps: 8 });
    await page.mouse.up();

    await expect.poll(async () =>
      page.evaluate((id) => window.appHarness.storedDocuments.get(id)!.operations.length, docId),
    ).toBe(2);
    await expect(sticker).toBeVisible();

    // Drag sticker via screen-space handle bar to reposition
    await page.locator("#desktop-ink-pen").click();
    const handle = page.locator(`#desktop-ink-board .ink-sticker-handle[data-sticker-handle-link-id="${linkId}"]`);
    const beforeLeft = await sticker.evaluate((el) => Number.parseFloat((el as HTMLElement).style.left));
    const handleDrag = handle.locator(".ink-sticker-handle-drag");
    const hBox = (await handleDrag.boundingBox())!;
    await page.mouse.move(hBox.x + hBox.width / 2, hBox.y + hBox.height / 2);
    await page.mouse.down();
    await page.mouse.move(hBox.x + hBox.width / 2 + 90, hBox.y + hBox.height / 2 + 40, { steps: 8 });
    await page.mouse.up();

    await expect.poll(async () =>
      sticker.evaluate((el) => Number.parseFloat((el as HTMLElement).style.left)),
    ).toBeGreaterThan(beforeLeft + 40);

    // Fold / unfold sticker via handle button
    await handle.getByRole("button", { name: "折叠" }).click();
    await expect(sticker).toHaveClass(/is-collapsed/);
    await handle.getByRole("button", { name: "展开" }).click();
    await expect(sticker).not.toHaveClass(/is-collapsed/);

    // Hide & show all stickers toggle
    const hideToggle = page.locator("#ink-stickers-toggle");
    await expect(hideToggle).toBeVisible();
    await hideToggle.click();
    await expect(sticker).toBeHidden();
    await expect(hideToggle).toContainText("显示贴纸（1）");
    await hideToggle.click();
    await expect(sticker).toBeVisible();

    // Export PNG while sticker is visible — must succeed without canvas taint (Safari/WebKit safe)
    await page.locator("#desktop-ink-export-png").click();
    await page.locator('[data-action="save-png"]').click();
    await expect(page.locator("#desktop-ink-status")).toContainText("PNG 预览已保存");

    // Unpin from canvas via handle `×` removes sticker while keeping the reference card in the drawer
    await handle.locator(".ink-sticker-btn.is-unpin").click();
    await expect(sticker).toHaveCount(0);
    await expect(drawerCard).toBeVisible();
    await expect(drawerCard.getByRole("button", { name: "贴到画布" })).toBeVisible();
  });

  test("drag-and-drop from Note References drawer pins card onto canvas and Desktop Focus toggle expands board", async ({
    page,
  }) => {
    const { linkId } = await openInkWithSeededExcerpt(page);

    await page.locator("#ink-study-assets-toggle").click();
    const drawerCard = page.locator("#ink-study-assets-drawer .study-asset-card", {
      hasText: "正交投影贴纸参考",
    });
    await expect(drawerCard).toHaveAttribute("draggable", "true");

    // Dispatch HTML5 dragover + drop carrying the study-link MIME payload onto the Ink board
    await page.evaluate((id) => {
      const board = document.querySelector<HTMLElement>("#desktop-ink-board")!;
      const rect = board.getBoundingClientRect();
      const dt = new DataTransfer();
      dt.setData("application/x-mathscape-study-link", id);
      board.dispatchEvent(
        new DragEvent("dragover", {
          bubbles: true,
          cancelable: true,
          dataTransfer: dt,
          clientX: rect.left + rect.width * 0.55,
          clientY: rect.top + rect.height * 0.45,
        }),
      );
      board.dispatchEvent(
        new DragEvent("drop", {
          bubbles: true,
          cancelable: true,
          dataTransfer: dt,
          clientX: rect.left + rect.width * 0.55,
          clientY: rect.top + rect.height * 0.45,
        }),
      );
    }, linkId);

    const sticker = page.locator(`#desktop-ink-board .ink-study-sticker[data-sticker-link-id="${linkId}"]`);
    await expect(sticker).toBeVisible();

    // Desktop Focus Canvas toggle hides sidebar & footer, expands board, and restores cleanly
    const beforeBoard = (await page.locator("#desktop-ink-board").boundingBox())!;
    await page.locator("#ink-focus-toggle").click();
    await expect(page.locator(".ink-desktop-shell")).toHaveClass(/is-focus-canvas/);
    await expect(page.locator("#ink-session-panel")).toBeHidden();
    await expect(page.locator(".ink-desktop-footer")).toBeHidden();
    await expect.poll(async () => (await page.locator("#desktop-ink-board").boundingBox())!.width).toBeGreaterThan(
      beforeBoard.width + 100,
    );

    await page.locator("#ink-focus-toggle").click();
    await expect(page.locator(".ink-desktop-shell")).not.toHaveClass(/is-focus-canvas/);
    await expect(page.locator("#ink-session-panel")).toBeVisible();
    await expect(page.locator(".ink-desktop-footer")).toBeVisible();
  });

  test("tablet mirror (电脑只读) still allows pinning, folding, and unpinning 4B stickers from Desktop", async ({
    page,
  }) => {
    const { linkId } = await openInkWithSeededExcerpt(page);

    // Pair with tablet so desktop enters `平板镜像` (`readOnly = true`)
    await page.getByRole("button", { name: "平板书写", exact: true }).click();
    await page.getByRole("button", { name: "生成配对二维码", exact: true }).click();
    await expect(page.locator("#ink-mode-badge")).toHaveText("平板镜像");
    await expect(page.locator("#desktop-ink-pen")).toBeDisabled();
    await page.locator('#ink-lan-panel [data-action="close"]').click();
    await expect(page.locator("#ink-lan-panel")).toBeHidden();

    // Open「本稿参考」drawer in tablet mirror mode:「贴到画布」and drag-to-canvas remain available!
    await page.locator("#ink-study-assets-toggle").click();
    const drawerCard = page.locator("#ink-study-assets-drawer .study-asset-card", {
      hasText: "正交投影贴纸参考",
    });
    await expect(drawerCard).toHaveAttribute("draggable", "true");
    await drawerCard.getByRole("button", { name: "贴到画布" }).click();

    const sticker = page.locator(`#desktop-ink-board .ink-study-sticker[data-sticker-link-id="${linkId}"]`);
    await expect(sticker).toBeVisible();

    const handle = page.locator(`#desktop-ink-board .ink-sticker-handle[data-sticker-handle-link-id="${linkId}"]`);
    await handle.getByRole("button", { name: "折叠" }).click();
    await expect(sticker).toHaveClass(/is-collapsed/);
    await handle.locator(".ink-sticker-btn.is-unpin").click();
    await expect(sticker).toHaveCount(0);
  });
});
