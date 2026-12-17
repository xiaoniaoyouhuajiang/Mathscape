import { expect, type Page } from "@playwright/test";
import { readFile, rename, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";

const output = fileURLToPath(new URL("../../../.test-runs/ink-lan-browser/", import.meta.url));
let serial = Date.now();

// Only one worker owns this filesystem channel. Never send fixture controls over LAN.
export async function control(action: string, extra: Record<string, unknown> = {}) {
  const id = serial = Math.max(serial + 1, Date.now());
  await writeFile(output + "control.tmp", JSON.stringify({ ...extra, id, action }));
  await rename(output + "control.tmp", output + "control.json");
  const read = async () => JSON.parse(await readFile(output + "ready.json", "utf8"));
  await expect.poll(async () => (await read()).action_id).toBe(id);
  return read();
}

async function centre(page: Page) {
  const canvas = page.locator("#pad-board .ink-input");
  await expect(canvas).toBeVisible();
  const box = (await canvas.boundingBox())!;
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

export async function writeLine(page: Page, dy = 0) {
  const { x, y } = await centre(page);
  await page.mouse.move(x - 60, y + dy);
  await page.mouse.down();
  await page.mouse.move(x + 60, y + dy, { steps: 10 });
  await page.mouse.up();
}

export async function lassoAll(page: Page) {
  const { x, y } = await centre(page);
  await page.mouse.move(x - 110, y - 90);
  await page.mouse.down();
  for (const [dx, dy] of [[110, -90], [110, 90], [-110, 90], [-110, -85]]) {
    await page.mouse.move(x + dx, y + dy, { steps: 6 });
  }
  await page.mouse.up();
}
