import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { join } from "node:path";

export const root = fileURLToPath(new URL("../../", import.meta.url));

function localInstance() {
  try {
    return readFileSync(join(root, ".mathscape-dev", "instance"), "utf8").trim();
  } catch (error) {
    if (error.code === "ENOENT") return "0";
    throw error;
  }
}

// One checkout per slot. Keep the original defaults for an unconfigured checkout.
const raw = process.env.MATHSCAPE_DEV_INSTANCE ?? localInstance();
if (!/^(0|[1-9][0-9]?)$/.test(raw) || Number(raw) > 64) {
  throw new Error("MATHSCAPE_DEV_INSTANCE must be an integer from 0 through 64");
}
export const instance = Number(raw);
export const port = base => base + 1000 * instance;
export const reuseExistingServer = instance === 0;
