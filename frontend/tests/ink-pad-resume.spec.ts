import { test, expect, type Page } from "@playwright/test";
import { control, lassoAll, writeLine } from "./support/ink-pad";
import { drained, exportedInk, fingerprints, installProbe, localInk, record, serverInk } from "./support/ink-resume";

const connected = "电脑已连接";
const pending = (page: Page, n: number) => expect(page.locator("#pad-local-status")).toContainText("本机已保存 · 待同步 " + n + " ");

test.beforeEach(async ({ page }) => {
  await installProbe(page);
  const fresh = await control("fresh");
  await page.goto(fresh.url);
  await expect(page.locator("#pad-connection")).toContainText(connected);
  await page.locator("#pad-page").selectOption("page-b");
  await expect.poll(() => page.evaluate(() => !!navigator.serviceWorker.controller)).toBe(true);
});

test.afterEach(async () => { await control("resume"); });

async function offlineStroke(page: Page) {
  await control("pause");
  await page.context().setOffline(true);
  await expect(page.locator("#pad-connection")).not.toContainText(connected);
  await writeLine(page, 30);
  await pending(page, 1);
  const before = await localInk(page);
  expect(before.pending).toHaveLength(1);
  return before;
}

for (const mode of ["short disconnect", "offline reload + late restart"] as const) {
  test("lost durable ACK, " + mode, async ({ page, context }, info) => {
    await writeLine(page, -60);
    await writeLine(page, -20);
    await pending(page, 0);
    await expect(page.locator("#pad-desktop-status")).toContainText("head 2");
    await page.evaluate(() => { window.resumeProbe.dropAck = 3; });
    // At this viewport dy=60 yields y=996.8106995884773, which lossy JSON parsing turns into ...772.
    await writeLine(page, 60);
    await expect.poll(() => page.evaluate(() => window.resumeProbe.dropped)).toBe(1);
    await expect(page.locator("#pad-desktop-status")).toContainText("head 2");
    const committed = await serverInk();
    expect(committed).toHaveLength(3);

    await control("pause");
    await context.setOffline(true);
    await expect(page.locator("#pad-connection")).not.toContainText(connected);
    await writeLine(page, 20);
    await pending(page, 2);
    const before = await localInk(page);
    const ops = before.operations;
    expect(ops.slice(0, 3)).toEqual(committed);
    expect(ops.map(op => op.seq)).toEqual([1, 2, 3, 4]);
    expect(ops.every(op => op.kind === "stroke" && op.stroke.page_id === "page-b")).toBe(true);
    expect(new Set(ops.map(op => op.command_id)).size).toBe(4);
    expect(before.pending.map(item => item.command)).toEqual(ops.slice(2).map(op => op.command_id));

    const reload = mode.startsWith("offline");
    const returnAt = Date.now();
    if (reload) {
      await page.reload();
      await pending(page, 2);
      expect(await localInk(page)).toEqual(before);
      // Check the pen is available even while the service is still down.
      await expect(page.locator("#pad-pen")).toBeEnabled();
    } else {
      await page.evaluate(() => { window.resumeProbe.marks = {}; });
    }
    await expect(page.locator("#pad-page")).toHaveValue("page-b");
    await control(reload ? "restart" : "resume");
    const serviceAt = Date.now();
    await context.setOffline(false);
    await drained(page, ops);
    await expect(page.locator("#pad-page")).toHaveValue("page-b");
    const { marks, pairings, contexts } = await page.evaluate(() => window.resumeProbe);
    expect(pairings).toBe(reload ? 0 : 1);
    expect(contexts).toBeGreaterThanOrEqual(reload ? 1 : 2);
    expect(marks.drained).toBeDefined();
    await record(info, {
      clock: "wall", operationIds: fingerprints(ops), headBefore: 2, desktopBefore: 3,
      pendingBefore: before.pending.map(item => item.seq), headAfter: 4, pendingAfter: 0,
      returnMs: 0, pageMs: reload ? marks.page! - returnAt : 0,
      penEnabledMs: reload ? marks.pen! - returnAt : 0, serviceAvailableMs: serviceAt - returnAt,
      authenticatedMs: marks.connected! - returnAt, drainedMs: marks.drained! - returnAt,
      serviceToAuthMs: marks.connected! - serviceAt, repairs: 0,
    });
  });
}

async function freshTransportOnVirtualClock(page: Page) {
  await page.clock.install();
  // Install the virtual clock before the replacement transport schedules its timers.
  const initial = await page.evaluate(() => window.resumeProbe.contexts);
  await page.locator("#pad-retry").click();
  await expect.poll(() => page.evaluate(() => window.resumeProbe.contexts)).toBeGreaterThan(initial);
  await expect(page.locator("#pad-connection")).toContainText(connected);
}

// Advance virtual time in small steps so real socket attempts can settle in between.
async function stepUntilConnected(page: Page, limitMs: number) {
  let waited = 0;
  while (!(await page.locator("#pad-connection").innerText()).includes(connected) && waited < limitMs) {
    await page.clock.runFor(250);
    waited += 250;
    await page.waitForTimeout(40);
  }
  return waited;
}

test("foreground after 30 min with an OPEN but silent socket", async ({ page }, info) => {
  await writeLine(page);
  await pending(page, 0);
  await freshTransportOnVirtualClock(page);
  const start = await page.evaluate(() => {
    window.resumeProbe.silence = true;
    return window.resumeProbe.contexts;
  });
  await page.clock.fastForward(30 * 60_000);
  await page.evaluate(() => {
    document.dispatchEvent(new Event("visibilitychange"));
    window.dispatchEvent(new Event("online"));
  });
  let replacedMs = 0;
  while ((await page.evaluate(() => window.resumeProbe.contexts)) === start && replacedMs < 8_000) {
    await page.clock.runFor(250);
    replacedMs += 250;
    await page.waitForTimeout(40);
  }
  await expect(page.locator("#pad-connection")).toContainText(connected);
  const afterWake = await page.evaluate(() => window.resumeProbe);
  expect(afterWake.silentPings).toBeGreaterThan(0);
  expect(afterWake.contexts - start).toBe(1);
  expect(replacedMs).toBeLessThanOrEqual(3_500);
  await writeLine(page, 40);
  await expect.poll(async () => (await localInk(page)).operations.length).toBe(2);
  const before = await localInk(page);
  await page.clock.runFor(1_000);
  await drained(page, before.operations);
  const after = await page.evaluate(() => window.resumeProbe);
  expect(after.contexts - start).toBe(1);
  await record(info, {
    clock: "virtual", elapsedMinutes: 30, silentPings: afterWake.silentPings,
    wakeToReplacedMs: replacedMs, newSessions: after.contexts - start, pendingFinal: 0,
  });
});

test("a visible page notices the desktop coming back within 5 s without any event", async ({ page }, info) => {
  await freshTransportOnVirtualClock(page);
  await control("pause");
  await expect(page.locator("#pad-connection")).not.toContainText(connected);
  // A long outage pushes the retry backoff to its cap before the service returns.
  for (let i = 0; i < 24; i++) {
    await page.clock.runFor(2_500);
    await page.waitForTimeout(40);
  }
  await writeLine(page, 40);
  await pending(page, 1);
  const before = await localInk(page);
  // Return right after a failed attempt, so the measured wait is a full capped backoff.
  const sockets = await page.evaluate(() => window.resumeProbe.sockets);
  while ((await page.evaluate(() => window.resumeProbe.sockets)) === sockets) {
    await page.clock.runFor(250);
    await page.waitForTimeout(40);
  }
  await expect(page.locator("#pad-connection")).not.toContainText("正在连接");
  await control("resume");
  const serviceToConnectedMs = await stepUntilConnected(page, 8_000);
  expect(serviceToConnectedMs).toBeLessThanOrEqual(5_000);
  await page.clock.runFor(1_000);
  await drained(page, before.operations);
  await record(info, { clock: "virtual", outageMs: 60_000, serviceToConnectedMs, events: 0, pendingFinal: 0 });
});

test("large offline queue drain time after the desktop returns", async ({ page, context }, info) => {
  await control("pause");
  await context.setOffline(true);
  await expect(page.locator("#pad-connection")).not.toContainText(connected);
  for (let i = 0; i < 40; i++) await writeLine(page, -160 + i * 8);
  await pending(page, 40);
  const before = await localInk(page);
  await control("resume");
  const returnAt = Date.now();
  await context.setOffline(false);
  await drained(page, before.operations);
  const drainedMs = Date.now() - returnAt;
  await record(info, { clock: "wall", queued: 40, points: before.operations.reduce((n, op) => n + (op.kind === "stroke" ? op.stroke.points.length : 0), 0), drainedMs, pendingFinal: 0 });
});

test("overnight simulated offline queue with repeated wake events", async ({ page, context }, info) => {
  const saved = await offlineStroke(page);
  await page.clock.install();
  await page.clock.fastForward(8 * 60 * 60_000);
  expect(await localInk(page)).toEqual(saved);
  await control("resume");
  await context.setOffline(false);
  await page.evaluate(() => {
    for (let i = 0; i < 4; i++) window.dispatchEvent(new Event("online"));
  });
  await drained(page, saved.operations);
  await expect(page.locator("#pad-page")).toHaveValue("page-b");
  const { contexts, pairings } = await page.evaluate(() => window.resumeProbe);
  expect(pairings).toBe(1);
  expect(contexts).toBe(2);
  await record(info, { clock: "virtual", elapsedHours: 8, wakeEvents: 4, newSessions: contexts - 1, pendingFinal: 0 });
});

for (const reason of ["expire_device", "revoke", "transfer", "trash"] as const) {
  test("offline draft survives " + reason, async ({ page, browser, context }, info) => {
    const saved = await offlineStroke(page);
    const server = await control("resume");
    let successor = server.document.document.operations;
    if (reason === "transfer") {
      const offer = await control("transfer");
      const peer = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1100, height: 820 } });
      try {
        const other = await peer.newPage();
        await other.goto(offer.transfer_url);
        await expect(other.locator("#pad-connection")).toContainText(connected);
        await writeLine(other, -40);
        await expect(other.locator("#pad-desktop-status")).toContainText("head 1");
        successor = await serverInk();
        expect(successor[0].command_id).not.toBe(saved.operations[0].command_id);
      } finally {
        await peer.close();
      }
    } else {
      await control(reason);
      if (reason === "revoke") await control("resume");
    }
    await context.setOffline(false);
    await expect(page.locator("#pad-pen")).toBeDisabled({ timeout: 15_000 });
    await pending(page, 1);
    const reasonCode = { expire_device: "credential_expired", revoke: "writer_revoked",
      transfer: "writer_revoked", trash: "document_trashed" }[reason];
    const banner = page.locator("#pad-recovery");
    await expect(banner).toHaveAttribute("data-reason", reasonCode);
    await expect(banner.locator("button")).toHaveCount(1);
    await expect(banner.locator("#pad-export")).toBeVisible();
    await expect(banner).toContainText("导入恢复草稿");
    expect(await localInk(page)).toEqual(saved);
    expect(await exportedInk(page)).toEqual(saved.operations);
    expect(await serverInk()).toEqual(successor);
    // A stale lease must not become editable during an offline reload.
    await expect(page.locator("#pad-drafts option:checked")).toContainText("需导出恢复");
    await context.setOffline(true);
    await page.reload();
    await expect(banner).toHaveAttribute("data-reason", reasonCode);
    await expect(page.locator("#pad-pen")).toBeDisabled();
    expect(await localInk(page)).toEqual(saved);
    expect(await exportedInk(page)).toEqual(saved.operations);
    await record(info, { oldQueue: 1, oldWritesAccepted: 0, exported: 1, serverCount: successor.length });
  });
}

test("address change leaves the original queue on its own origin", async ({ page, context }, info) => {
  const saved = await offlineStroke(page);
  const moved = await control("move_port");
  try {
    await context.setOffline(false);
    const second = await context.newPage();
    await second.goto(moved.alternate_base + "/pad/#doc=" + moved.document_id);
    await expect(second.locator("#pad-status")).toContainText("没有这份手稿的书写授权");
    await expect(second.locator("#pad-pen")).toBeDisabled();
    await expect(second.locator("#pad-recovery")).toHaveAttribute("data-reason", "missing");
    await expect(second.locator("#pad-recovery")).toContainText("旧地址");
    await second.close();
    const banner = page.locator("#pad-recovery");
    await expect(banner).toHaveAttribute("data-reason", "unreachable", { timeout: 10_000 });
    await expect(banner.locator("#pad-export")).toBeVisible();
    await banner.locator("summary").click();
    await expect(banner).toContainText(new URL(page.url()).host);
    await expect(banner).toContainText("若浏览器提示证书");
    await expect(banner).not.toContainText("#pair=");
    expect(await localInk(page)).toEqual(saved);
    expect(await exportedInk(page)).toEqual(saved.operations);
    expect(await serverInk()).toHaveLength(0);
  } finally {
    await control("restart");
  }
  await page.locator("#pad-retry").click();
  await drained(page, saved.operations);
  await expect(page.locator("#pad-recovery")).toBeHidden();
  await record(info, { newOriginAuthorized: false, recoveredAtOriginalOrigin: 1, manualRetries: 1 });
});

test("second tab cannot write through the first tab's active lease", async ({ page, context }, info) => {
  const second = await context.newPage();
  await second.goto((await control("status")).base + "/pad/");
  await expect(second.locator("#pad-connection")).not.toContainText(connected);
  await expect(second.locator("#pad-pen")).toBeDisabled();
  await expect(second.locator("#pad-connection")).toContainText(/占用|标签|其他|另一/);
  await expect(second.locator("#pad-recovery #pad-retry")).toBeVisible();
  await expect(second.locator("#pad-recovery")).toHaveAttribute("data-reason", "device_busy");
  await second.close();
  await writeLine(page);
  await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  expect(await serverInk()).toHaveLength(1);
  await record(info, { writers: 1, secondTabBlocked: true });
});

test("Pi submission interrupted before delivery queries status once, no second submit", async ({ page }, info) => {
  await writeLine(page);
  await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  await page.getByRole("button", { name: "套索选择", exact: true }).click();
  await lassoAll(page);
  await page.evaluate(() => { window.resumeProbe.cutPi = true; });
  await page.locator("#pad-board .ink-lasso-menu").getByRole("button", { name: "直发小π", exact: true }).click();
  await expect.poll(() => page.evaluate(() => window.resumeProbe.piQueries)).toBe(1);
  await expect.poll(() => page.evaluate(() => Object.keys(localStorage).filter(key => key.startsWith("mathscape:ink-pad-pi-pending")))).toHaveLength(0);
  const probe = await page.evaluate(() => window.resumeProbe);
  expect(probe.piSubmits).toBe(1);
  expect(await serverInk()).toHaveLength(1);
  await record(info, { attempts: probe.piSubmits, statusQueries: probe.piQueries, modelCalls: 0 });
});

test("H2 quota failure keeps the memory-only stroke exportable until a successful retry", async ({ page }) => {
  await page.evaluate(() => {
    const original = IDBDatabase.prototype.transaction;
    IDBDatabase.prototype.transaction = function (...args: Parameters<typeof original>) {
      if (args[1] === "readwrite" && Array.isArray(args[0]) && args[0].includes("operations")) {
        IDBDatabase.prototype.transaction = original;
        throw new DOMException("simulated quota", "QuotaExceededError");
      }
      return original.apply(this, args);
    };
  });
  await writeLine(page, 60);
  const banner = page.locator("#pad-recovery");
  await expect(banner).toHaveAttribute("data-reason", "quota");
  await expect(banner).toContainText("请勿关闭或刷新");
  await expect(banner.locator("#pad-export")).toBeVisible();
  await expect(page.locator("#pad-pen")).toBeDisabled();
  expect(await localInk(page)).toEqual({ operations: [], pending: [] });
  expect(await serverInk()).toHaveLength(0);
  const copy = await exportedInk(page);
  expect(copy).toHaveLength(1);
  await expect(banner).toBeVisible();
  await page.locator("#pad-sync").click();
  await drained(page, copy);
  await expect(banner).toBeHidden();
  await expect(page.locator("#pad-pen")).toBeEnabled();
});

test("H2 a failed local ACK transaction retries the original request exactly once", async ({ page }) => {
  await page.evaluate(() => {
    const original = IDBDatabase.prototype.transaction;
    IDBDatabase.prototype.transaction = function (...args: Parameters<typeof original>) {
      const tx = original.apply(this, args);
      if (args[1] === "readwrite" && tx.objectStoreNames.contains("operations")
          && tx.objectStoreNames.contains("drafts") && !tx.objectStoreNames.contains("history")) {
        IDBDatabase.prototype.transaction = original;
        queueMicrotask(() => tx.abort());
      }
      return tx;
    };
  });
  await writeLine(page);
  await expect(page.locator("#pad-recovery #pad-sync")).toBeVisible();
  const saved = await localInk(page);
  expect(saved.pending).toHaveLength(1);
  expect(await serverInk()).toEqual(saved.operations);
  await page.locator("#pad-sync").click();
  await drained(page, saved.operations);
  await expect(page.locator("#pad-recovery")).toBeHidden();
});

test("H2 read-only startup still offers the cached draft when the write probe fails", async ({ page }) => {
  const saved = await offlineStroke(page);
  await page.addInitScript(() => {
    const original = IDBDatabase.prototype.transaction;
    IDBDatabase.prototype.transaction = function (...args: Parameters<typeof original>) {
      if (this.name === "mathscape-inkpad-p3" && args[1] === "readwrite") {
        throw new DOMException("simulated quota", "QuotaExceededError");
      }
      return original.apply(this, args);
    };
  });
  await page.reload();
  await expect(page.locator("#pad-recovery")).toHaveAttribute("data-reason", "storage_boot");
  await expect(page.locator("#pad-pen")).toBeDisabled();
  await expect(page.locator("#pad-recovery #pad-export")).toBeVisible();
  expect(await exportedInk(page)).toEqual(saved.operations);
  expect(await localInk(page)).toEqual(saved);
});

test("H2 cleared site data cannot be mistaken for a new empty copy", async ({ page, context }) => {
  await writeLine(page);
  await pending(page, 0);
  const fixture = await control("status");
  const saved = await serverInk();
  const session = await context.newCDPSession(page);
  await page.goto("about:blank");
  // Only the throwaway browser context and the fixture origin are affected.
  await session.send("Storage.clearDataForOrigin", {
    origin: fixture.base, storageTypes: "indexeddb,cache_storage,service_workers,local_storage",
  });
  await page.goto(fixture.base + "/pad/#doc=" + fixture.document_id);
  await expect(page.locator("#pad-recovery")).toHaveAttribute("data-reason", "missing");
  await expect(page.locator("#pad-recovery")).toContainText("电脑已确认");
  await expect(page.locator("#pad-pen")).toBeDisabled();
  await expect(page.locator("#pad-export")).toBeDisabled();
  expect(await serverInk()).toEqual(saved);
});

// Only change the test client's next view of the desktop, never the database.
async function injectDesktopHistory(page: Page, change: "rounded" | "rollback") {
  await page.evaluate(mode => {
    const Native = WebSocket;
    window.WebSocket = class extends Native {
      constructor(url: string | URL, protocols?: string | string[]) {
        super(url, protocols);
        this.addEventListener("message", event => {
          const frame = JSON.parse(event.data);
          if (frame.type !== "session_context") return;
          if (mode === "rounded") {
            // Emulate a one-ULP change at the Y coordinate in this fixture.
            frame.document.operations[0].stroke.points[0].y -= 2 ** -43;
          } else {
            frame.document.operations = [];
            frame.head_seq = 0;
          }
          Object.defineProperty(event, "data", { value: JSON.stringify(frame) });
        }, true);
      }
    };
  }, change);
}

test("H2 a rounded legacy coordinate blocks replay without overwriting either history", async ({ page, context }) => {
  await page.evaluate(() => { window.resumeProbe.dropAck = 1; });
  await writeLine(page, 60);
  await expect.poll(() => page.evaluate(() => window.resumeProbe.dropped)).toBe(1);
  const committed = await serverInk();
  await control("pause");
  await context.setOffline(true);
  await writeLine(page, -40);
  await pending(page, 2);
  const saved = await localInk(page);
  await injectDesktopHistory(page, "rounded");
  await control("resume");
  await context.setOffline(false);
  await expect(page.locator("#pad-recovery")).toHaveAttribute("data-reason", "sequence_conflict");
  await expect(page.locator("#pad-pen")).toBeDisabled();
  await expect(page.locator("#pad-recovery #pad-export")).toBeVisible();
  expect(await exportedInk(page)).toEqual(saved.operations);
  expect(await localInk(page)).toEqual(saved);
  expect(await serverInk()).toEqual(committed);
});

test("H2 pairing again keeps the revoked queue separate from the new writer", async ({ page, context }) => {
  const oldKey = await page.locator("#pad-drafts").inputValue();
  const saved = await offlineStroke(page);
  await control("resume");
  await control("reclaim");
  await context.setOffline(false);
  await expect(page.locator("#pad-recovery #pad-export")).toBeVisible();
  await expect(page.locator("#pad-connection")).toContainText("已在线待命");
  page.once("dialog", dialog => dialog.accept());
  const push = await control("push_current");
  expect(push.push.pushed).toBe(true);
  await expect(page.locator("#pad-connection")).toContainText(connected);
  await expect(page.locator("#pad-recovery")).toBeHidden();
  await expect(page.locator("#pad-drafts option:checked")).toContainText("最近手稿");
  const freshKey = await page.locator("#pad-drafts").inputValue();
  expect(freshKey).not.toBe(oldKey);
  await writeLine(page, -60);
  await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  const active = await serverInk();
  expect(active).toHaveLength(1);
  expect(active[0].command_id).not.toBe(saved.operations[0].command_id);
  expect((await localInk(page)).pending).toEqual(saved.pending);
  await expect(page.locator("#pad-clean-stale")).toBeHidden();
  await page.locator("#pad-drafts").selectOption(oldKey);
  await expect(page.locator("#pad-recovery #pad-export")).toBeVisible();
  await expect(page.locator("#pad-pen")).toBeDisabled();
  expect(await exportedInk(page)).toEqual(saved.operations);
  await page.locator("#pad-drafts").selectOption(freshKey);
  await expect(page.locator("#pad-connection")).toContainText(connected);
  await expect(page.locator("#pad-recovery")).toBeHidden();
  expect(await serverInk()).toEqual(active);
  expect((await localInk(page)).pending).toEqual(saved.pending);
});

test("H2 storage denial on a secure origin does not direct users to change trust", async ({ page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(window, "indexedDB", { value: undefined });
  });
  await page.reload();
  await expect(page.locator("#pad-recovery")).toHaveAttribute("data-reason", "storage_boot");
  await expect(page.locator("#pad-recovery")).toContainText("不要清除本站数据");
  await expect(page.locator("#pad-status")).not.toContainText("证书");
  await expect(page.locator("#pad-pen")).toBeDisabled();
  expect(await serverInk()).toHaveLength(0);
});

test("H2 a desktop rollback cannot replace an already acknowledged local history", async ({ page }) => {
  await writeLine(page);
  await expect(page.locator("#pad-desktop-status")).toContainText("head 1");
  const before = await localInk(page);
  expect(before.pending).toHaveLength(0);
  await injectDesktopHistory(page, "rollback");
  await page.locator("#pad-retry").click();
  await expect(page.locator("#pad-recovery")).toHaveAttribute("data-reason", "sequence_conflict");
  await expect(page.locator("#pad-pen")).toBeDisabled();
  expect(await exportedInk(page)).toEqual(before.operations);
  expect(await localInk(page)).toEqual(before);
  expect(await serverInk()).toEqual(before.operations);
});
