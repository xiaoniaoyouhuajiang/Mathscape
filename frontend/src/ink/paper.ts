import type { InkDocument, PaperLayout } from "./model";

export interface InkPaper { dark: boolean; adapt: boolean; layout?: PaperLayout }

export function fromLayout({ color, ruling, spacing, intensity, grain, adapt }: PaperLayout): InkPaper {
  const [r, g, b] = [1,3,5].map(i => parseInt(color.slice(i, i+2),16));
  return { dark: r*299 + g*587 + b*114 < 145000, adapt,
    layout: { color, ruling, spacing, intensity, grain, adapt } };
}

export function layoutOf(paper: InkPaper): PaperLayout {
  return paper.layout ?? {color: paperColor(paper), ruling: "lines", spacing: 40, intensity: 14, grain: false, adapt: paper.adapt};
}
export const lightPaper: InkPaper = { dark: false, adapt: false };
const preferenceKey = "mathscape:ink-new-paper";

// A first paste into unconfigured white paper may contain near-white ink.
// Explicit choices always take priority, including opting out of adaptation.
export function paperOf(doc: InkDocument, hasPaste = false): InkPaper {
  for (let i = doc.operations.length - 1; i >= 0; i--) {
    const op = doc.operations[i];
    if (op.kind === "paste") hasPaste = true;
    if (op.kind === "layout") return fromLayout(op);
    if (op.kind === "paper") return { dark: op.dark, adapt: op.adapt };
  }
  return hasPaste ? { dark: false, adapt: true } : lightPaper;
}

export function rememberPaper(paper: InkPaper): void {
  try { localStorage.setItem(preferenceKey, JSON.stringify(paper)); } catch { /* optional */ }
}
export function preferredPaper(): InkPaper {
  try {
    const value = JSON.parse(localStorage.getItem(preferenceKey) ?? "null");
    const l = value?.layout;
    if (l && typeof l.color === "string" && /^#[0-9a-f]{6}$/i.test(l.color) &&
        ["blank", "lines", "grid", "dots"].includes(l.ruling) && typeof l.grain === "boolean" &&
        Number.isInteger(l.spacing) && l.spacing >= 16 && l.spacing <= 96 &&
        Number.isInteger(l.intensity) && l.intensity >= 0 && l.intensity <= 100 && typeof l.adapt === "boolean") return fromLayout(l);
    if (typeof value?.dark === "boolean" && typeof value.adapt === "boolean") return { dark: value.dark, adapt: value.adapt };
  } catch { /* optional */ }
  return lightPaper;
}

export function paperColor(paper: InkPaper): string { return paper.layout?.color ?? (paper.dark ? "#1d2026" : "#ffffff"); }

// Keep in sync with mathscape-ink-raster. Never mutate brush or history.
export function displayColor(color: string, { dark, adapt }: InkPaper): string {
  if (!adapt) return color;
  const rgb = [1, 3, 5].map(i => parseInt(color.slice(i, i + 2), 16));
  const light = 299 * rgb[0] + 587 * rgb[1] + 114 * rgb[2];
  if (dark ? light >= 125000 : light <= 170000) return color;
  return "#" + rgb.map(v => (dark ? 140 + Math.floor(v * 45 / 100) : Math.floor(v * 52 / 100)).toString(16).padStart(2, "0")).join("");
}
