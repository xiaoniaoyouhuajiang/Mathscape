import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { join } from "node:path";

const root = fileURLToPath(new URL("../../", import.meta.url));
function info(slot) {
  const env = { ...process.env, MATHSCAPE_DEV_INSTANCE: slot };
  delete env.MATHSCAPE_WORKSPACE_ROOT;
  return spawnSync(process.execPath, [join(root, "frontend/scripts/tauri-dev.mjs"), "info"], {
    env, encoding: "utf8",
  });
}

test("unconfigured defaults keep the desktop app identifier and data directory", () => {
  const base = JSON.parse(info("0").stdout);
  assert.equal(base.workspace, null);
  assert.equal(base.tauri, null);
  assert.equal(base.dev, 1420);
});

test("each worktree uses a local workspace and a disjoint range of ports", () => {
  const used = new Set();
  for (const slot of [1, 2, 64]) {
    const data = JSON.parse(info(String(slot)).stdout);
    assert.equal(data.workspace, join(root, ".mathscape-dev/workspace"));
    assert.equal(data.tauri.identifier, "com.mathscape.desktop.dev" + slot);
    assert.equal(data.tauri.build.devUrl, "http://localhost:" + data.dev);
    for (const key of ["dev", "reader", "inkLab", "inkPad", "inkTest", "padTest"]) {
      assert.ok(data[key] <= 65535 && !used.has(data[key]));
      used.add(data[key]);
    }
  }
});

test("bad slots fail closed instead of starting on another worktree's port", () => {
  for (const slot of ["", "-1", "2.5", "65", "x"]) assert.notEqual(info(slot).status, 0);
});
