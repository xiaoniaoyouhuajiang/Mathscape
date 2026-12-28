/**
 * Controlled sandboxed interactive sketch explainer player (`sketch.propose` /
 * `sketch.get`, Proposal 1 §9).
 *
 * Security & epistemic guarantees:
 * - Renders inside `<iframe sandbox="allow-scripts" referrerpolicy="no-referrer">`
 *   with `srcdoc` and strict zero-network CSP (`default-src 'none'; script-src
 *   'unsafe-inline'; style-src 'unsafe-inline'; img-src data:;`).
 * - Never grants `allow-same-origin`, `allow-popups`, `allow-top-navigation`, or
 *   `allow-forms`; agent code cannot access host DOM, cookies, storage, or Tauri IPC.
 * - Host Sketch Kit injects live `--ms-*` theme variables (Obsidian/Parchment/Slate),
 *   compact editorial utility classes, `ResizeObserver` height sync, runtime error
 *   capture, and an allowlisted offline KaTeX MathML bridge (`data-tex` / `window.ms.tex`).
 * - Permanently displays an "illustration / non-proof" epistemic badge and caveats.
 * - Zero `@tauri-apps` imports so non-Tauri bundles (InkPad) remain strictly clean.
 */
import katex from "katex";
import { t } from "../i18n";

export const SKETCH_ARTIFACT_SCHEMA = "math_sketch_artifact v0";
export const SKETCH_ID_PREFIX = "mathscape:sketch/";

export const SKETCH_INLINE_MIN_HEIGHT = 180;
export const SKETCH_INLINE_MAX_HEIGHT = 680;
export const SKETCH_LAB_MIN_HEIGHT = 280;
export const SKETCH_LAB_MAX_HEIGHT = 820;

const MAX_TEX_BATCH = 80;
const MAX_TEX_CHARS = 512;

export interface SketchDiagnostic {
  code: string;
  severity: "error" | "warning" | "info";
  message: string;
  path?: string | null;
}

export interface SketchSageProvenance {
  receipt_id: string;
  backend_kind: "sagemath" | "sympy_fallback" | string;
  exactness: "exact_symbolic" | "numeric_float" | string;
  version: string;
  elapsed_ms: number;
}

export interface SketchSpec {
  title: string;
  summary: string;
  html: string;
  epistemic_status: "illustration";
  caveats: string[];
  illustrates?: string[];
  inquiry_id?: string | null;
  sage_receipt_ref?: string | null;
  libs?: string[];
}

export interface StoredMathSketch {
  schema_version: string;
  sketch_id: string;
  spec: SketchSpec;
  diagnostics?: SketchDiagnostic[];
  sage_receipt_provenance?: SketchSageProvenance | null;
  created_at: string;
}

export interface RenderSketchCardOptions {
  mode?: "inline" | "lab";
  defaultCollapsed?: boolean;
  onOpenLab?: (sketch: StoredMathSketch) => void;
  onRequestFix?: (sketch: StoredMathSketch, errorMessage: string) => void;
  onPinAsset?: (sketch: StoredMathSketch) => void;
}

const persistedCollapsed = new Map<string, boolean>();
const persistedHeight = new Map<string, number>();
const persistedStepIndex = new Map<string, number>();

export function resetSketchCardStates(): void {
  persistedCollapsed.clear();
  persistedHeight.clear();
  persistedStepIndex.clear();
  activeBridges.clear();
  globalBridgeWired = false;
}

export function isSketchProposeTool(tool: string): boolean {
  return (
    tool === "sketch.propose" ||
    tool === "mathscape_sketch_propose" ||
    tool.endsWith(".sketch.propose") ||
    tool.endsWith("/sketch.propose") ||
    tool.endsWith("__sketch_propose") ||
    tool.endsWith("__sketch.propose")
  );
}

export function isSketchGetTool(tool: string): boolean {
  return (
    tool === "sketch.get" ||
    tool === "mathscape_sketch_get" ||
    tool.endsWith(".sketch.get") ||
    tool.endsWith("/sketch.get") ||
    tool.endsWith("__sketch_get") ||
    tool.endsWith("__sketch.get")
  );
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function tryJson(text: string): unknown {
  const trimmed = text.trim();
  if (!trimmed.startsWith("{")) return null;
  try {
    return JSON.parse(trimmed);
  } catch {
    return null;
  }
}

export function extractSketchTitleFromInput(
  payload: Record<string, unknown>,
  argsSummary: string,
): string {
  const raw = asRecord(payload.raw);
  const rawArgs = raw?.arguments;
  const argObj =
    typeof rawArgs === "string" ? asRecord(tryJson(rawArgs)) : asRecord(rawArgs);
  if (argObj && typeof argObj.title === "string" && argObj.title.trim()) {
    return argObj.title.trim();
  }
  const match = /(?:^|\s)title=([^\n]+)/.exec(argsSummary);
  return match ? match[1].trim() : "";
}

function isStoredSketchObject(value: unknown): value is StoredMathSketch {
  const rec = asRecord(value);
  if (!rec) return false;
  if (rec.schema_version !== SKETCH_ARTIFACT_SCHEMA) return false;
  if (typeof rec.sketch_id !== "string" || !rec.sketch_id) return false;
  const spec = asRecord(rec.spec);
  if (!spec) return false;
  if (typeof spec.title !== "string" || typeof spec.html !== "string") return false;
  if (spec.epistemic_status !== "illustration") return false;
  return Array.isArray(spec.caveats);
}

function unwrapSketch(value: unknown, depth = 0): StoredMathSketch | null {
  if (depth > 4 || value === null || value === undefined) return null;
  if (typeof value === "string") {
    const parsed = tryJson(value);
    return parsed ? unwrapSketch(parsed, depth + 1) : null;
  }
  if (isStoredSketchObject(value)) return value;
  const rec = asRecord(value);
  if (!rec) return null;

  if (rec.sketch !== undefined) {
    const found = unwrapSketch(rec.sketch, depth + 1);
    if (found) return found;
  }
  if (rec.structuredContent !== undefined) {
    const found = unwrapSketch(rec.structuredContent, depth + 1);
    if (found) return found;
  }
  if (rec.result !== undefined) {
    const found = unwrapSketch(rec.result, depth + 1);
    if (found) return found;
  }
  if (Array.isArray(rec.content)) {
    for (const block of rec.content) {
      const b = asRecord(block);
      if (b && b.type === "text" && typeof b.text === "string") {
        const found = unwrapSketch(b.text, depth + 1);
        if (found) return found;
      }
    }
  }
  return null;
}

/**
 * Extracts a validated `StoredMathSketch` from any `sketch.propose` or `sketch.get`
 * MCP `tool_result` string. Returns `null` on rejected or non-sketch outputs.
 */
export function parseStoredMathSketch(rawOutput: string | undefined): StoredMathSketch | null {
  if (!rawOutput) return null;
  return unwrapSketch(rawOutput);
}

const THEME_TOKEN_NAMES = [
  "--ms-canvas",
  "--ms-background",
  "--ms-panel",
  "--ms-panel-raised",
  "--ms-panel-deep",
  "--ms-control",
  "--ms-control-hover",
  "--ms-border",
  "--ms-control-border",
  "--ms-text",
  "--ms-text-secondary",
  "--ms-text-muted",
  "--ms-accent",
  "--ms-star-gold",
  "--ms-focus",
  "--ms-action",
  "--ms-action-hover",
  "--ms-action-text",
  "--ms-selected",
  "--ms-success",
  "--ms-warning",
  "--ms-error",
  "--ms-candidate",
  "--ms-ink",
  "--ms-success-bg",
  "--ms-warning-bg",
  "--ms-error-bg",
  "--ms-current-bg",
  "--ms-accent-bg",
] as const;

const FALLBACK_OBSIDIAN: Record<string, string> = {
  "--ms-canvas": "#05070d",
  "--ms-background": "#06080e",
  "--ms-panel": "#0a0e17",
  "--ms-panel-raised": "#101624",
  "--ms-panel-deep": "#070a12",
  "--ms-control": "#131b2c",
  "--ms-control-hover": "#1b263d",
  "--ms-border": "#182030",
  "--ms-control-border": "#243047",
  "--ms-text": "#edf3ff",
  "--ms-text-secondary": "#b8c6de",
  "--ms-text-muted": "#8999b5",
  "--ms-accent": "#8ec0ff",
  "--ms-star-gold": "#eab665",
  "--ms-focus": "#8ec0ff",
  "--ms-action": "#1c3558",
  "--ms-action-hover": "#254673",
  "--ms-action-text": "#f0f6ff",
  "--ms-selected": "#172742",
  "--ms-success": "#7fc4a8",
  "--ms-warning": "#f2a089",
  "--ms-error": "#e89284",
  "--ms-candidate": "#baace5",
  "--ms-ink": "#baace5",
  "--ms-success-bg": "rgba(127, 196, 168, 0.12)",
  "--ms-warning-bg": "rgba(242, 160, 137, 0.12)",
  "--ms-error-bg": "rgba(232, 146, 132, 0.12)",
  "--ms-current-bg": "rgba(234, 182, 101, 0.12)",
  "--ms-accent-bg": "rgba(142, 192, 255, 0.12)",
};

const FALLBACK_PARCHMENT: Record<string, string> = {
  "--ms-canvas": "#f7f5ef",
  "--ms-background": "#f4f2eb",
  "--ms-panel": "#efece3",
  "--ms-panel-raised": "#f8f6f0",
  "--ms-panel-deep": "#e8e4d9",
  "--ms-control": "#e5e0d4",
  "--ms-control-hover": "#dad4c5",
  "--ms-border": "#dad5c8",
  "--ms-control-border": "#c2bcb0",
  "--ms-text": "#1a2433",
  "--ms-text-secondary": "#354356",
  "--ms-text-muted": "#556275",
  "--ms-accent": "#26538d",
  "--ms-star-gold": "#b5791f",
  "--ms-focus": "#26538d",
  "--ms-action": "#234b80",
  "--ms-action-hover": "#1b3c69",
  "--ms-action-text": "#f7f9fc",
  "--ms-selected": "#dde5f0",
  "--ms-success": "#266d53",
  "--ms-warning": "#a13e2b",
  "--ms-error": "#b83c2e",
  "--ms-candidate": "#7253a0",
  "--ms-ink": "#7253a0",
  "--ms-success-bg": "rgba(38, 109, 83, 0.10)",
  "--ms-warning-bg": "rgba(161, 62, 43, 0.10)",
  "--ms-error-bg": "rgba(184, 60, 46, 0.10)",
  "--ms-current-bg": "rgba(181, 121, 31, 0.10)",
  "--ms-accent-bg": "rgba(38, 83, 141, 0.10)",
};

function readHostThemeSnapshot(): {
  theme: string;
  colorScheme: "light" | "dark";
  vars: Record<string, string>;
} {
  const root = typeof document !== "undefined" ? document.documentElement : null;
  const theme = root?.getAttribute("data-theme") || "obsidian";
  const colorScheme: "light" | "dark" = theme === "parchment" ? "light" : "dark";
  const fallback = colorScheme === "light" ? FALLBACK_PARCHMENT : FALLBACK_OBSIDIAN;
  const computed =
    root && typeof window !== "undefined" && typeof window.getComputedStyle === "function"
      ? window.getComputedStyle(root)
      : null;
  const vars: Record<string, string> = {};
  for (const name of THEME_TOKEN_NAMES) {
    const val = computed?.getPropertyValue(name).trim() || "";
    vars[name] = val || fallback[name] || "";
  }
  return { theme, colorScheme, vars };
}

/**
 * Unwraps an HTML payload if the model emitted a full `<!DOCTYPE html><html>...</html>`
 * wrapper, preserving any `<style>` tags from `<head>` and the inner contents of `<body>`.
 */
export function normalizeSketchFragment(rawHtml: string): string {
  const trimmed = rawHtml.trim();
  const hasDocWrapper = /<\s*(?:!doctype|html|body)\b/i.test(trimmed);
  if (!hasDocWrapper) return trimmed;

  const headStyles: string[] = [];
  const headMatch = /<\s*head\b[^>]*>([\s\S]*?)<\s*\/\s*head\s*>/i.exec(trimmed);
  if (headMatch) {
    const styleRe = /<\s*style\b[^>]*>[\s\S]*?<\s*\/\s*style\s*>/gi;
    let m: RegExpExecArray | null;
    while ((m = styleRe.exec(headMatch[1])) !== null) {
      headStyles.push(m[0]);
    }
  }
  const bodyMatch = /<\s*body\b[^>]*>([\s\S]*?)<\s*\/\s*body\s*>/i.exec(trimmed);
  if (bodyMatch) {
    return `${headStyles.join("\n")}\n${bodyMatch[1].trim()}`.trim();
  }
  return trimmed
    .replace(/<!doctype[^>]*>/gi, "")
    .replace(/<\/?\s*(?:html|head|body)\b[^>]*>/gi, "")
    .trim();
}

const SKETCH_KIT_CSS = `
*, *::before, *::after { box-sizing: border-box; }
html, body {
  margin: 0;
  padding: 0;
  background: transparent;
  color: var(--ms-text);
  font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei", system-ui, sans-serif;
  font-size: 13px;
  line-height: 1.45;
  overflow-x: hidden;
  -webkit-font-smoothing: antialiased;
}
.ms-root {
  padding: 10px 12px 12px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.ms-grid-2 {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(210px, 1fr));
  gap: 10px;
  align-items: stretch;
}
.ms-grid-3 {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(165px, 1fr));
  gap: 8px;
  align-items: stretch;
}
.ms-card {
  border: 1px solid var(--ms-border);
  border-radius: 9px;
  background: var(--ms-panel-raised);
  padding: 9px 11px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
}
.ms-card-title {
  margin: 0;
  font-size: 12px;
  font-weight: 700;
  color: var(--ms-text);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
}
.ms-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 12px;
  padding: 7px 10px;
  border-radius: 8px;
  border: 1px solid var(--ms-border);
  background: var(--ms-panel-deep);
}
.ms-control {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  font-size: 12px;
  color: var(--ms-text-secondary);
}
.ms-slider {
  accent-color: var(--ms-accent);
  cursor: pointer;
  min-width: 110px;
}
.ms-btn {
  padding: 4px 10px;
  border-radius: 7px;
  border: 1px solid var(--ms-control-border);
  background: var(--ms-control);
  color: var(--ms-text);
  font: inherit;
  font-size: 12px;
  cursor: pointer;
  transition: border-color 120ms ease, background 120ms ease, color 120ms ease;
}
.ms-btn:hover {
  border-color: var(--ms-accent);
  background: var(--ms-control-hover);
}
.ms-btn.is-active {
  border-color: var(--ms-accent);
  background: var(--ms-selected);
  color: var(--ms-accent);
  font-weight: 600;
}
.ms-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 1px 7px;
  border-radius: 999px;
  border: 1px solid var(--ms-control-border);
  background: var(--ms-panel-deep);
  color: var(--ms-text-secondary);
  font-size: 11px;
  line-height: 18px;
}
.ms-readout {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 3px 8px;
  border-radius: 6px;
  border: 1px solid var(--ms-border);
  background: var(--ms-panel-deep);
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
  font-size: 12px;
  color: var(--ms-text);
}
.ms-legend {
  display: flex;
  flex-wrap: wrap;
  gap: 6px 12px;
  font-size: 11px;
  color: var(--ms-text-muted);
}
.ms-note {
  margin: 0;
  font-size: 11.5px;
  color: var(--ms-text-muted);
}
.ms-bar-row {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.ms-bar {
  flex: 1 1 56px;
  min-width: 56px;
  height: 8px;
  border-radius: 999px;
  background: var(--ms-control);
  overflow: hidden;
}
.ms-bar-fill {
  height: 100%;
  border-radius: 999px;
  background: var(--ms-accent);
  transition: width 320ms cubic-bezier(0.22, 1, 0.36, 1), background-color 180ms ease;
}
.ms-bar-fill.is-gold { background: var(--ms-star-gold); }
.ms-bar-fill.is-good { background: var(--ms-success); }
.ms-bar-fill.is-warn { background: var(--ms-warning); }
.ms-bar-fill.is-bad { background: var(--ms-error); }
.ms-code {
  margin: 0;
  padding: 6px;
  border: 1px solid var(--ms-border);
  border-radius: 8px;
  background: var(--ms-panel-deep);
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
  font-size: 11.5px;
  line-height: 1.5;
  overflow-x: auto;
}
.ms-code-line {
  display: block;
  padding: 2px 7px;
  border-radius: 5px;
  border-left: 2px solid transparent;
  color: var(--ms-text-secondary);
  white-space: pre;
  transition: background-color 150ms ease, border-color 150ms ease, color 150ms ease;
}
.ms-code-line.is-active {
  border-left-color: var(--ms-star-gold);
  background: var(--ms-current-bg);
  color: var(--ms-text);
  font-weight: 600;
}
.ms-timeline {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px 8px;
  padding: 7px 10px;
  border-radius: 8px;
  border: 1px solid var(--ms-border);
  background: var(--ms-panel-deep);
}
.ms-step-dots {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}
.ms-step-dot {
  width: 8px;
  height: 8px;
  padding: 0;
  border-radius: 999px;
  border: 1px solid var(--ms-control-border);
  background: var(--ms-control);
  cursor: pointer;
  transition: width 180ms ease, background-color 150ms ease, border-color 150ms ease;
}
.ms-step-dot.is-active {
  width: 20px;
  border-color: var(--ms-accent);
  background: var(--ms-accent);
}
.ms-step-caption {
  flex: 1 1 14rem;
  min-width: 0;
  font-size: 12px;
  color: var(--ms-text);
}
.ms-step-caption strong {
  color: var(--ms-accent);
  margin-right: 6px;
}
@keyframes ms-dash-flow {
  from { stroke-dashoffset: 24; }
  to { stroke-dashoffset: 0; }
}
@keyframes ms-node-pulse {
  0%, 100% { filter: drop-shadow(0 0 0 transparent); }
  50% { filter: drop-shadow(0 0 6px var(--ms-star-gold)); }
}
.ms-flow {
  stroke-dasharray: 6 6;
  animation: ms-dash-flow 0.9s linear infinite;
}
.ms-flow-slow {
  stroke-dasharray: 8 6;
  animation: ms-dash-flow 1.6s linear infinite;
}
.ms-pulse {
  animation: ms-node-pulse 1.5s ease-in-out infinite;
}
@media (prefers-reduced-motion: reduce) {
  .ms-flow, .ms-flow-slow, .ms-pulse { animation: none !important; }
  .ms-bar-fill, .ms-step-dot { transition: none !important; }
}
svg {
  max-width: 100%;
  height: auto;
  display: block;
}
svg text {
  font-family: inherit;
  fill: var(--ms-text);
}
math {
  font-size: 1.04em;
  color: inherit;
}
.katex-display, [data-tex-block] {
  display: block;
  text-align: center;
  overflow-x: auto;
  padding: 2px 0;
}
.ms-theme-switching *, .ms-theme-switching *::before, .ms-theme-switching *::after {
  transition: none !important;
}
`;

function buildSketchRuntimeScript(enableKatex: boolean, initialStepIndex = 0): string {
  // Runs strictly inside the zero-privilege opaque-origin iframe (`sandbox="allow-scripts"`).
  // Provides `window.ms.tex`, `window.ms.stepper`, auto-renders `[data-tex]`/`[data-tex-block]`,
  // syncs live theme tokens, reports clamped height via ResizeObserver, and forwards runtime errors to host.
  const playLabel = JSON.stringify(t("sandbox.sketch.play"));
  const pauseLabel = JSON.stringify(t("sandbox.sketch.pause"));
  const safeInitialStep = Number.isInteger(initialStepIndex) && initialStepIndex > 0 ? initialStepIndex : 0;
  return `(function(){
  var katexOn = ${enableKatex ? "true" : "false"};
  var INITIAL_STEP = ${safeInitialStep};
  var PLAY_LABEL = ${playLabel};
  var PAUSE_LABEL = ${pauseLabel};
  var seq = 1;
  var pending = Object.create(null);
  function post(msg){ try { window.parent.postMessage(msg, "*"); } catch(_) {} }
  function reportHeight(){
    var root = document.getElementById("ms-sketch-root") || document.body;
    if (!root) return;
    var rect = root.getBoundingClientRect();
    var h = Math.ceil(Math.max(rect.height, root.scrollHeight, document.documentElement.scrollHeight));
    if (Number.isFinite(h) && h > 0) post({ type: "ms:resize", height: h });
  }
  var rafId = 0;
  function scheduleResize(){
    if (rafId) return;
    rafId = requestAnimationFrame(function(){ rafId = 0; reportHeight(); });
  }
  window.addEventListener("error", function(ev){
    var msg = (ev && ev.message) ? String(ev.message) : "Runtime script error";
    var line = (ev && typeof ev.lineno === "number" && ev.lineno > 0) ? ev.lineno : undefined;
    post({ type: "ms:error", message: msg, line: line });
  });
  window.addEventListener("unhandledrejection", function(ev){
    var reason = ev && ev.reason;
    var msg = reason && reason.message ? String(reason.message) : String(reason || "Unhandled promise rejection");
    post({ type: "ms:error", message: msg });
  });
  window.addEventListener("message", function(ev){
    var data = ev && ev.data;
    if (!data || typeof data !== "object") return;
    if (data.type === "ms:theme" && data.vars && typeof data.vars === "object") {
      var docEl = document.documentElement;
      docEl.classList.add("ms-theme-switching");
      var style = docEl.style;
      if (data.colorScheme) style.colorScheme = data.colorScheme;
      if (data.theme) docEl.setAttribute("data-theme", data.theme);
      Object.keys(data.vars).forEach(function(k){
        if (k.indexOf("--ms-") === 0 && typeof data.vars[k] === "string") style.setProperty(k, data.vars[k]);
      });
      if (window.ms) window.ms.theme = data.theme || window.ms.theme;
      void docEl.offsetHeight;
      docEl.classList.remove("ms-theme-switching");
    } else if (data.type === "ms:tex-result" && typeof data.id === "number" && Array.isArray(data.results)) {
      var map = pending[data.id];
      delete pending[data.id];
      if (!map) return;
      data.results.forEach(function(item){
        var el = map[item.key];
        if (el && typeof item.html === "string") {
          el.innerHTML = item.html;
        }
      });
      scheduleResize();
    }
  });
  function requestTexBatch(pairs){
    if (!katexOn || !pairs.length) return;
    var id = seq++;
    var map = Object.create(null);
    var items = [];
    for (var i = 0; i < pairs.length && items.length < ${MAX_TEX_BATCH}; i++) {
      var p = pairs[i];
      if (!p || !p.el || typeof p.latex !== "string") continue;
      var trimmed = p.latex.trim();
      if (!trimmed) { p.el.textContent = ""; continue; }
      var key = "k" + i;
      map[key] = p.el;
      items.push({ key: key, latex: trimmed.slice(0, ${MAX_TEX_CHARS}), display: !!p.display });
    }
    if (!items.length) return;
    pending[id] = map;
    post({ type: "ms:tex", id: id, items: items });
  }
  function renderTex(scope){
    if (!katexOn) return;
    var container = scope || document;
    var nodes = container.querySelectorAll("[data-tex], [data-tex-block]");
    var pairs = [];
    nodes.forEach(function(el){
      var block = el.getAttribute("data-tex-block");
      if (block !== null) {
        pairs.push({ el: el, latex: block, display: true });
      } else {
        var inline = el.getAttribute("data-tex");
        if (inline !== null) pairs.push({ el: el, latex: inline, display: false });
      }
    });
    requestTexBatch(pairs);
  }
  function createStepper(opts){
    var cfg = opts || {};
    var rawSteps = Array.isArray(cfg.steps) ? cfg.steps : [];
    var steps = rawSteps.map(function(s, i){
      if (typeof s === "string") return { title: s, caption: "" };
      return {
        title: (s && s.title) ? String(s.title) : ("Step " + (i + 1)),
        caption: (s && s.caption) ? String(s.caption) : ""
      };
    });
    if (!steps.length) steps = [{ title: "1", caption: "" }];
    var idx = 0;
    var timer = 0;
    var interval = Math.max(400, Number(cfg.intervalMs) || 1800);
    var loop = cfg.loop !== false;
    var onStep = typeof cfg.onStep === "function" ? cfg.onStep : function(){};
    var mountEl = typeof cfg.mount === "string" ? document.querySelector(cfg.mount) : cfg.mount;
    var playBtn = null, prevBtn = null, nextBtn = null, counterEl = null, captionEl = null, dots = [];
    if (mountEl) {
      mountEl.classList.add("ms-timeline");
      mountEl.innerHTML = "";
      playBtn = document.createElement("button");
      playBtn.type = "button";
      playBtn.className = "ms-btn";
      prevBtn = document.createElement("button");
      prevBtn.type = "button";
      prevBtn.className = "ms-btn";
      prevBtn.textContent = "‹";
      nextBtn = document.createElement("button");
      nextBtn.type = "button";
      nextBtn.className = "ms-btn";
      nextBtn.textContent = "›";
      counterEl = document.createElement("span");
      counterEl.className = "ms-pill";
      var dotsWrap = document.createElement("span");
      dotsWrap.className = "ms-step-dots";
      steps.forEach(function(s, i){
        var dot = document.createElement("button");
        dot.type = "button";
        dot.className = "ms-step-dot";
        dot.title = s.title;
        dot.setAttribute("aria-label", s.title);
        dot.addEventListener("click", function(){ pause(); go(i); });
        dotsWrap.appendChild(dot);
        dots.push(dot);
      });
      captionEl = document.createElement("div");
      captionEl.className = "ms-step-caption";
      playBtn.addEventListener("click", function(){ toggle(); });
      prevBtn.addEventListener("click", function(){ pause(); prev(); });
      nextBtn.addEventListener("click", function(){ pause(); next(); });
      mountEl.append(playBtn, prevBtn, nextBtn, counterEl, dotsWrap, captionEl);
    }
    function syncUi(){
      var cur = steps[idx];
      if (playBtn) {
        playBtn.textContent = timer ? PAUSE_LABEL : PLAY_LABEL;
        playBtn.classList.toggle("is-active", !!timer);
      }
      if (counterEl) counterEl.textContent = (idx + 1) + " / " + steps.length;
      dots.forEach(function(d, i){ d.classList.toggle("is-active", i === idx); });
      if (captionEl) {
        captionEl.innerHTML = "";
        var strong = document.createElement("strong");
        strong.textContent = cur.title;
        captionEl.appendChild(strong);
        if (cur.caption) captionEl.appendChild(document.createTextNode(cur.caption));
      }
    }
    function go(nextIdx, silent){
      if (!steps.length) return;
      idx = ((nextIdx % steps.length) + steps.length) % steps.length;
      syncUi();
      try { onStep(idx, steps[idx]); } catch(err) {
        post({ type: "ms:error", message: err && err.message ? String(err.message) : String(err) });
      }
      if (!silent) post({ type: "ms:stepper", index: idx });
      scheduleResize();
    }
    function next(){
      if (!loop && idx >= steps.length - 1) { pause(); return; }
      go(idx + 1);
    }
    function prev(){ go(idx - 1); }
    function pause(){
      if (timer) { clearInterval(timer); timer = 0; }
      syncUi();
    }
    function play(){
      if (timer || steps.length <= 1) return;
      if (!loop && idx >= steps.length - 1) go(0);
      timer = setInterval(next, interval);
      syncUi();
    }
    function toggle(){ if (timer) pause(); else play(); }
    var startIdx = (typeof INITIAL_STEP === "number" && INITIAL_STEP >= 0 && INITIAL_STEP < steps.length) ? INITIAL_STEP : 0;
    go(startIdx, true);
    var reduceMotion = typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (cfg.autoPlay && !reduceMotion) play();
    return {
      go: go, next: next, prev: prev, play: play, pause: pause, toggle: toggle,
      index: function(){ return idx; },
      isPlaying: function(){ return !!timer; }
    };
  }
  window.ms = {
    theme: document.documentElement.getAttribute("data-theme") || "obsidian",
    tex: function(el, latex, displayMode){
      if (!el) return;
      if (!katexOn) { el.textContent = String(latex || ""); return; }
      requestTexBatch([{ el: el, latex: String(latex || ""), display: !!displayMode }]);
    },
    renderTex: renderTex,
    stepper: createStepper,
    resize: scheduleResize
  };
  function boot(){
    renderTex(document);
    var root = document.getElementById("ms-sketch-root") || document.body;
    if (typeof ResizeObserver === "function" && root) {
      new ResizeObserver(scheduleResize).observe(root);
    }
    scheduleResize();
    setTimeout(reportHeight, 80);
  }
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", boot, { once: true });
  } else {
    boot();
  }
  window.addEventListener("load", scheduleResize);
})();`;
}

/**
 * Builds the strict zero-network, theme-synced `srcdoc` document for a validated
 * `StoredMathSketch`. Exported for direct security & CSP unit testing.
 */
export function buildSketchSrcdoc(spec: SketchSpec, initialStepIndex = 0): string {
  const snapshot = readHostThemeSnapshot();
  const varLines = Object.entries(snapshot.vars)
    .map(([k, v]) => `  ${k}: ${v};`)
    .join("\n");
  const enableKatex = spec.libs ? spec.libs.includes("katex") : true;
  const fragment = normalizeSketchFragment(spec.html);

  return `<!DOCTYPE html>
<html lang="zh-CN" data-theme="${snapshot.theme}">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:;" />
<style>
:root {
  color-scheme: ${snapshot.colorScheme};
${varLines}
}
${SKETCH_KIT_CSS}
</style>
<script>
${buildSketchRuntimeScript(enableKatex, initialStepIndex)}
</script>
</head>
<body>
<div id="ms-sketch-root" class="ms-root">
${fragment}
</div>
</body>
</html>`;
}

// ---------------------------------------------------------------------------
// Single shared host bridge for all mounted sketch iframes (zero listener leak)
// ---------------------------------------------------------------------------

interface FrameBridge {
  iframe: HTMLIFrameElement;
  enableKatex: boolean;
  minHeight: number;
  maxHeight: number;
  onHeight: (height: number) => void;
  onStepChange?: (index: number) => void;
  onError: (message: string, line?: number) => void;
}

const activeBridges = new Set<FrameBridge>();
let globalBridgeWired = false;

function pruneDetachedBridges(): void {
  for (const bridge of [...activeBridges]) {
    if (!bridge.iframe.isConnected) {
      activeBridges.delete(bridge);
    }
  }
}

function broadcastThemeToBridges(): void {
  pruneDetachedBridges();
  if (activeBridges.size === 0) return;
  const snapshot = readHostThemeSnapshot();
  for (const bridge of activeBridges) {
    try {
      bridge.iframe.contentWindow?.postMessage(
        {
          type: "ms:theme",
          theme: snapshot.theme,
          colorScheme: snapshot.colorScheme,
          vars: snapshot.vars,
        },
        "*",
      );
    } catch {
      /* ignore detached frame */
    }
  }
}

function renderOfflineMathMl(latex: string, displayMode: boolean): string {
  try {
    return katex.renderToString(latex, {
      output: "mathml",
      displayMode,
      throwOnError: false,
      strict: "ignore",
      trust: false,
    });
  } catch {
    const span = document.createElement("span");
    span.textContent = latex;
    return span.outerHTML;
  }
}

function ensureGlobalBridge(): void {
  if (globalBridgeWired || typeof window === "undefined") return;
  globalBridgeWired = true;

  window.addEventListener("message", (event: MessageEvent) => {
    const data = asRecord(event.data);
    if (!data || typeof data.type !== "string") return;
    if (!data.type.startsWith("ms:")) return;

    pruneDetachedBridges();
    let matched: FrameBridge | null = null;
    for (const bridge of activeBridges) {
      if (bridge.iframe.contentWindow && event.source === bridge.iframe.contentWindow) {
        matched = bridge;
        break;
      }
    }
    if (!matched) return;

    if (data.type === "ms:resize") {
      const rawH = typeof data.height === "number" ? data.height : Number(data.height);
      if (!Number.isFinite(rawH)) return;
      const clamped = Math.max(
        matched.minHeight,
        Math.min(matched.maxHeight, Math.ceil(rawH)),
      );
      matched.onHeight(clamped);
    } else if (data.type === "ms:stepper") {
      const rawIdx = typeof data.index === "number" ? data.index : Number(data.index);
      if (Number.isInteger(rawIdx) && rawIdx >= 0) {
        matched.onStepChange?.(rawIdx);
      }
    } else if (data.type === "ms:error") {
      const rawMsg = typeof data.message === "string" ? data.message.trim() : "";
      const msg = rawMsg.slice(0, 280) || "Unknown runtime error";
      const line =
        typeof data.line === "number" && Number.isFinite(data.line) && data.line > 0
          ? Math.floor(data.line)
          : undefined;
      matched.onError(msg, line);
    } else if (data.type === "ms:tex" && matched.enableKatex) {
      const id = typeof data.id === "number" ? data.id : -1;
      const items = Array.isArray(data.items) ? data.items.slice(0, MAX_TEX_BATCH) : [];
      if (id < 0 || items.length === 0) return;
      const results: Array<{ key: string; html: string }> = [];
      for (const rawItem of items) {
        const item = asRecord(rawItem);
        if (!item || typeof item.key !== "string" || typeof item.latex !== "string") continue;
        const latex = item.latex.slice(0, MAX_TEX_CHARS);
        const display = item.display === true;
        results.push({
          key: item.key,
          html: renderOfflineMathMl(latex, display),
        });
      }
      try {
        matched.iframe.contentWindow?.postMessage(
          { type: "ms:tex-result", id, results },
          "*",
        );
      } catch {
        /* ignore detached frame */
      }
    }
  });

  if (typeof MutationObserver === "function" && typeof document !== "undefined") {
    const observer = new MutationObserver(() => broadcastThemeToBridges());
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme"],
    });
  }
}

// ---------------------------------------------------------------------------
// DOM helpers & Card rendering
// ---------------------------------------------------------------------------

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className?: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function shortId(id: string, prefix: string): string {
  const stripped = id.startsWith(prefix) ? id.slice(prefix.length) : id;
  return stripped.slice(0, 8);
}

function renderInlineMath(text: string): DocumentFragment {
  const frag = document.createDocumentFragment();
  const re = /\$([^$\n]+?)\$/g;
  let last = 0;
  let match: RegExpExecArray | null;
  while ((match = re.exec(text)) !== null) {
    if (match.index > last) {
      frag.append(document.createTextNode(text.slice(last, match.index)));
    }
    const span = document.createElement("span");
    try {
      span.innerHTML = katex.renderToString(match[1], {
        displayMode: false,
        throwOnError: false,
        strict: "ignore",
        trust: false,
      });
    } catch {
      span.textContent = match[0];
    }
    frag.append(span);
    last = match.index + match[0].length;
  }
  if (last < text.length) {
    frag.append(document.createTextNode(text.slice(last)));
  }
  return frag;
}

function sageProvenanceLine(prov: SketchSageProvenance): HTMLElement {
  const backend =
    prov.backend_kind === "sympy_fallback"
      ? t("sandbox.sage.backend.sympy_fallback")
      : t("sandbox.sage.backend.sagemath");
  const exactness =
    prov.exactness === "numeric_float"
      ? t("sandbox.sage.exactness.numeric_float")
      : t("sandbox.sage.exactness.exact_symbolic");
  const strip = el(
    "div",
    `sandbox-scene-provenance${prov.backend_kind === "sympy_fallback" || prov.exactness === "numeric_float" ? " is-warn" : ""}`,
    `Σ ${t("sandbox.scene.sageProvenance", {
      backend,
      exactness,
      id: shortId(prov.receipt_id, "mathscape:sage-receipt/"),
    })}`,
  );
  strip.title = `${prov.version} · ${prov.receipt_id} (${prov.elapsed_ms}ms)`;
  return strip;
}

export function renderSketchCard(
  sketch: StoredMathSketch,
  options: RenderSketchCardOptions = {},
): HTMLElement {
  ensureGlobalBridge();

  const mode = options.mode ?? "inline";
  const spec = sketch.spec;
  const minHeight = mode === "lab" ? SKETCH_LAB_MIN_HEIGHT : SKETCH_INLINE_MIN_HEIGHT;
  const maxHeight = mode === "lab" ? SKETCH_LAB_MAX_HEIGHT : SKETCH_INLINE_MAX_HEIGHT;
  const heightKey = `${mode}:${sketch.sketch_id}`;
  const enableKatex = spec.libs ? spec.libs.includes("katex") : true;

  let collapsed =
    mode === "lab"
      ? false
      : (persistedCollapsed.get(sketch.sketch_id) ?? options.defaultCollapsed ?? false);

  const root = el("section", `sandbox-sketch-card is-${mode}`);
  root.dataset.sketchId = sketch.sketch_id;
  root.tabIndex = 0;

  // 1. Header: title, summary, permanent epistemic badge, collapse & lab buttons
  const header = el("header", "sandbox-scene-head sandbox-sketch-head");
  const titleWrap = el("div", "sandbox-scene-title-wrap");
  const titleEl = el("h4", "sandbox-scene-title");
  titleEl.append(renderInlineMath(spec.title));
  titleWrap.append(titleEl);
  if (spec.summary) {
    const summaryEl = el("p", "sandbox-scene-subtitle");
    summaryEl.append(renderInlineMath(spec.summary));
    titleWrap.append(summaryEl);
  }

  const headActions = el("div", "sandbox-scene-head-actions");
  headActions.append(
    el(
      "span",
      "sandbox-scene-epistemic status-illustration sandbox-sketch-epistemic",
      t("sandbox.sketch.epistemicBadge"),
    ),
  );

  let collapseBtn: HTMLButtonElement | null = null;
  if (mode === "inline") {
    collapseBtn = el(
      "button",
      "sandbox-sketch-toggle-btn",
      collapsed ? t("sandbox.sketch.expand") : t("sandbox.sketch.collapse"),
    );
    collapseBtn.type = "button";
    collapseBtn.setAttribute("aria-expanded", String(!collapsed));
    headActions.append(collapseBtn);
  }

  if (mode === "inline" && options.onPinAsset) {
    const pinBtn = el("button", "sandbox-scene-lab-btn sandbox-asset-pin-btn", t("studyAssets.action.pinVisual"));
    pinBtn.type = "button";
    pinBtn.title = t("studyAssets.action.pinVisualTitle");
    pinBtn.onclick = () => options.onPinAsset?.(sketch);
    headActions.append(pinBtn);
  }

  if (mode === "inline" && options.onOpenLab) {
    const openLabBtn = el("button", "sandbox-scene-lab-btn", `⤢ ${t("sandbox.sketch.openLab")}`);
    openLabBtn.type = "button";
    openLabBtn.onclick = () => options.onOpenLab?.(sketch);
    headActions.append(openLabBtn);
  }

  header.append(titleWrap, headActions);
  root.append(header);

  if (sketch.sage_receipt_provenance) {
    root.append(sageProvenanceLine(sketch.sage_receipt_provenance));
  }

  // 2. Runtime error fallback banner (hidden unless iframe script throws)
  const errorBanner = el("div", "sandbox-sketch-error");
  errorBanner.hidden = true;
  const errorText = el("span", "sandbox-sketch-error-text");
  errorBanner.append(errorText);
  let lastErrorMessage = "";
  if (options.onRequestFix) {
    const fixBtn = el("button", "sandbox-sketch-fix-btn", t("sandbox.sketch.requestFix"));
    fixBtn.type = "button";
    fixBtn.onclick = () => options.onRequestFix?.(sketch, lastErrorMessage);
    errorBanner.append(fixBtn);
  }
  root.append(errorBanner);

  // 3. Isolated sandbox iframe viewport
  const stage = el("div", "sandbox-sketch-stage");
  stage.hidden = collapsed;

  const iframe = document.createElement("iframe");
  iframe.className = "sandbox-sketch-frame";
  // STRICT SECURITY BOUNDARY: allow-scripts ONLY (no allow-same-origin, no allow-popups,
  // no allow-top-navigation, no allow-forms).
  iframe.setAttribute("sandbox", "allow-scripts");
  iframe.setAttribute("referrerpolicy", "no-referrer");
  iframe.title = spec.title;
  const initialHeight =
    persistedHeight.get(heightKey) ?? (mode === "lab" ? 440 : 280);
  iframe.style.height = `${Math.max(minHeight, Math.min(maxHeight, initialHeight))}px`;
  const savedStep = persistedStepIndex.get(sketch.sketch_id) ?? 0;
  iframe.srcdoc = buildSketchSrcdoc(spec, savedStep);
  stage.append(iframe);
  root.append(stage);

  const bridge: FrameBridge = {
    iframe,
    enableKatex,
    minHeight,
    maxHeight,
    onHeight: (h) => {
      persistedHeight.set(heightKey, h);
      iframe.style.height = `${h}px`;
    },
    onStepChange: (index) => {
      persistedStepIndex.set(sketch.sketch_id, index);
    },
    onError: (message, line) => {
      lastErrorMessage = line ? `line ${line}: ${message}` : message;
      errorText.textContent = t("sandbox.sketch.runtimeError", {
        error: lastErrorMessage,
      });
      errorBanner.hidden = false;
    },
  };
  activeBridges.add(bridge);

  if (collapseBtn) {
    collapseBtn.onclick = () => {
      collapsed = !collapsed;
      persistedCollapsed.set(sketch.sketch_id, collapsed);
      stage.hidden = collapsed;
      collapseBtn!.textContent = collapsed
        ? t("sandbox.sketch.expand")
        : t("sandbox.sketch.collapse");
      collapseBtn!.setAttribute("aria-expanded", String(!collapsed));
    };
  }

  // 4. Footer: collapsible caveats + content-addressed sketch_id badge
  const footer = el("footer", "sandbox-scene-footer sandbox-sketch-footer");
  if (spec.caveats.length > 0) {
    const details = el("details", "sandbox-sketch-caveats");
    const summary = el(
      "summary",
      "sandbox-sketch-caveats-summary",
      t("sandbox.sketch.caveatsToggle", { count: spec.caveats.length }),
    );
    const list = el("ul", "sandbox-sketch-caveats-list");
    for (const caveat of spec.caveats) {
      const li = el("li");
      li.append(renderInlineMath(caveat));
      list.append(li);
    }
    details.append(summary, list);
    footer.append(details);
  }

  const idTag = el(
    "span",
    "sandbox-scene-id-tag",
    t("sandbox.sketch.sketchLabel", { id: shortId(sketch.sketch_id, SKETCH_ID_PREFIX) }),
  );
  idTag.title = sketch.sketch_id;
  footer.append(idTag);
  root.append(footer);

  return root;
}
