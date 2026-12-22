import type { InkDocument } from "./model";

export interface InkPaper { dark: boolean; adapt: boolean }
export const lightPaper: InkPaper = { dark: false, adapt: false };
const preferenceKey = "mathscape:ink-new-paper";

// A first paste into unconfigured white paper may contain near-white ink.
// Explicit choices always take priority, including opting out of adaptation.
export function paperOf(doc: InkDocument, hasPaste = false): InkPaper {
  for (let i = doc.operations.length - 1; i >= 0; i--) {
    const op = doc.operations[i];
    if (op.kind === "paste") hasPaste = true;
    if (op.kind === "paper") return { dark: op.dark, adapt: op.adapt };
  }
  return hasPaste ? { dark: false, adapt: true } : lightPaper;
}

export function rememberPaper({ dark, adapt }: InkPaper): void {
  try { localStorage.setItem(preferenceKey, JSON.stringify({ dark, adapt })); } catch { /* optional */ }
}
export function preferredPaper(): InkPaper {
  try {
    const value = JSON.parse(localStorage.getItem(preferenceKey) ?? "null");
    if (typeof value?.dark === "boolean" && typeof value.adapt === "boolean") return value;
  } catch { /* optional */ }
  return lightPaper;
}

export function paperColor(paper: InkPaper): string { return paper.dark ? "#1d2026" : "#ffffff"; }

// Keep in sync with mathscape-ink-raster. Never mutate brush or history.
export function displayColor(color: string, { dark, adapt }: InkPaper): string {
  if (!adapt) return color;
  const rgb = [1, 3, 5].map(i => parseInt(color.slice(i, i + 2), 16));
  const light = 299 * rgb[0] + 587 * rgb[1] + 114 * rgb[2];
  if (dark ? light >= 125000 : light <= 170000) return color;
  return "#" + rgb.map(v => (dark ? 140 + Math.floor(v * 45 / 100) : Math.floor(v * 52 / 100)).toString(16).padStart(2, "0")).join("");
}
