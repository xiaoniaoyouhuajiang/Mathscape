import { spawnSync } from "node:child_process";
import { join } from "node:path";
import { instance, port, root } from "./dev-instance.mjs";

const [mode, ...args] = process.argv.slice(2);
const env = { ...process.env };
const cli = join(root, "frontend/node_modules/@tauri-apps/cli/tauri.js");
let config;
if (instance || mode === "local_1" || mode === "local_2") {
  env.MATHSCAPE_WORKSPACE_ROOT = join(root, ".mathscape-dev", mode === "local_2" ? "workspace2" : "workspace");
}
if (instance) {
  env.MATHSCAPE_DEV_INK_PORT = String(port(1443));
  config = {
    identifier: `com.mathscape.desktop.dev${instance}`,
    build: { devUrl: `http://localhost:${port(1420)}` },
  };
}
if (mode === "info") {
  console.log(JSON.stringify({
    instance,
    workspace: env.MATHSCAPE_WORKSPACE_ROOT ?? null,
    dev: port(1420),
    reader: port(1431),
    inkLab: port(1440),
    inkPad: port(1443),
    inkTest: port(1451),
    padTest: port(1453),
    tauri: config ?? null,
  }, null, 2));
  process.exit(0);
}
const options = config ? ["--config", JSON.stringify(config)] : [];
const child = spawnSync(process.execPath, [cli, "dev", ...options, ...args], {
  cwd: join(root, "apps/mathscape-desktop"), env, stdio: "inherit",
});
if (child.error) throw child.error;
process.exitCode = child.status ?? 1;
