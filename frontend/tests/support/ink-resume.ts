import { expect, type Page, type TestInfo } from "@playwright/test";
import { createHash } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";
import type { InkOperation } from "../../src/ink/model";
import type { InkOutboxItem } from "../../src/ink/outbox";
import { control } from "./ink-pad";

interface ResumeProbe {
  dropAck: number;
  dropped: number;
  silence: boolean;
  silentPings: number;
  contexts: number;
  pairings: number;
  piSubmits: number;
  piQueries: number;
  cutPi: boolean;
  sockets: number;
  marks: Partial<Record<"page" | "pen" | "connected" | "drained", number>>;
}

declare global {
  interface Window { resumeProbe: ResumeProbe }
}

// Only installed on synthetic Playwright pages. Do not log frames, URLs or credentials.
export async function installProbe(page: Page) {
  await page.addInitScript(() => {
    const probe: ResumeProbe = window.resumeProbe = {
      dropAck: 0, dropped: 0, silence: false, silentPings: 0, contexts: 0,
      pairings: 0, piSubmits: 0, piQueries: 0, cutPi: false, sockets: 0, marks: {},
    };
    const fetch = window.fetch;
    window.fetch = (...args) => {
      if (args[0] === "/api/pair") probe.pairings++;
      return fetch(...args);
    };
    // Black-hole only the original socket. A replacement must still authenticate for real.
    let dead: WebSocket | undefined;
    window.WebSocket = class extends WebSocket {
      constructor(url: string | URL, protocols?: string | string[]) {
        super(url, protocols);
        if (new URL(this.url).pathname !== "/api/ws") return;
        probe.sockets++;
        this.addEventListener("message", event => {
          const reply = JSON.parse(event.data);
          if (this === dead) return event.stopImmediatePropagation();
          if (reply.type === "session_context") probe.contexts++;
          if (reply.type === "operation_ack" && reply.receipt.seq === probe.dropAck) {
            probe.dropAck = 0;
            probe.dropped++;
            event.stopImmediatePropagation();
          }
        }, true);
      }
      override send(data: Parameters<WebSocket["send"]>[0]) {
        if (typeof data !== "string" || new URL(this.url).pathname !== "/api/ws") return super.send(data);
        const frame = JSON.parse(data);
        if (probe.silence && !dead) dead = this;
        if (dead === this) {
          if (frame.type === "ping") probe.silentPings++;
          return;
        }
        if (frame.type === "submit_pi_turn") {
          probe.piSubmits++;
          if (probe.cutPi) {
            this.close();
            return;
          }
        }
        if (frame.type === "pi_turn_status") probe.piQueries++;
        super.send(data);
      }
    };

    // Wall-clock timestamps for the real reload test. Connectivity requires a new context.
    new MutationObserver(() => {
      const now = Date.now();
      if (document.querySelector<HTMLSelectElement>("#pad-page")?.value !== "page-b") return;
      const marks = probe.marks;
      marks.page ??= now;
      if (document.querySelector("#pad-pen:enabled") && document.querySelector("#pad-board .ink-input")) {
        marks.pen ??= now;
      }
      if (probe.contexts && document.querySelector("#pad-connection")?.textContent?.includes("电脑已连接")) {
        marks.connected ??= now;
        if (document.querySelector("#pad-desktop-status")?.textContent?.endsWith("head 4") &&
            document.querySelector("#pad-local-status")?.textContent?.includes("待同步 0 ")) {
          marks.drained ??= now;
        }
      }
    }).observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: ["disabled"] });
  });
}

// Read both stores in the same transaction. Never return the saved credential.
export async function localInk(page: Page) {
  return page.evaluate(async () => {
    const db = await new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open("mathscape-inkpad-p3");
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
    try {
      const tx = db.transaction(["history", "operations"], "readonly");
      const all = <T>(store: string) => new Promise<T[]>((resolve, reject) => {
        const query = tx.objectStore(store).getAll();
        query.onsuccess = () => resolve(query.result);
        query.onerror = () => reject(query.error);
      });
      const [history, pending] = await Promise.all([
        all<{operation: InkOperation}>("history"), all<InkOutboxItem>("operations"),
      ]);
      return {
        operations: history.map(row => row.operation),
        pending: pending.sort((a,b) => a.operation.seq - b.operation.seq).map(row => ({
          seq: row.operation.seq, request: row.request_id, command: row.operation.command_id,
          epoch: row.writer_epoch, document: row.document_id,
        })),
      };
    } finally {
      db.close();
    }
  });
}

export async function serverInk(): Promise<InkOperation[]> {
  return (await control("status")).document.document.operations;
}

export async function exportedInk(page: Page): Promise<InkOperation[]> {
  const file = page.waitForEvent("download");
  await page.locator("#pad-export").click();
  return JSON.parse(await readFile((await (await file).path())!, "utf8")).operations;
}

export async function drained(page: Page, expected: InkOperation[]) {
  await expect(page.locator("#pad-connection")).toContainText("电脑已连接", { timeout: 20_000 });
  await expect(page.locator("#pad-desktop-status")).toHaveText("电脑已保存至 head " + expected.length);
  await expect(page.locator("#pad-local-status")).toContainText("待同步 0 ");
  expect(await localInk(page)).toEqual({ operations: expected, pending: [] });
  expect(await serverInk()).toEqual(expected);
}

export function fingerprints(ops: InkOperation[]) {
  return ops.map(op => createHash("sha256").update(op.command_id).digest("hex").slice(0, 12));
}

export async function record(info: TestInfo, data: Record<string, unknown>) {
  const json = JSON.stringify({ scenario: info.title, ...data });
  const file = info.outputPath("resume.json");
  await writeFile(file, json + "\n");
  await info.attach("resume", { path: file, contentType: "application/json" });
  console.log("H0", json);
}
