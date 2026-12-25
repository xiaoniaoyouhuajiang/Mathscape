/**
 * KaTeX verification receipt card for `sage.probe` tool results inside Xiao-Pi's
 * dialogue stream (Proposal 1 Slice 1, SP-D3).
 *
 * Security & epistemic guarantees:
 * - Never executes arbitrary JS or injects unescaped HTML from receipt fields;
 *   every text string is written via `textContent`.
 * - KaTeX runs with `throwOnError: false` and `trust: false`.
 * - Explicitly surfaces `backend_kind` (`sagemath` vs `sympy_fallback`),
 *   `exactness` (`exact_symbolic` vs `numeric_float`), and the permanent
 *   "computational probe · not a formal proof" epistemic label.
 */
import katex from "katex";
import { t, type MessageKey } from "../i18n";

export const SAGE_RECEIPT_SCHEMA = "sage_probe_receipt v0";

export type SageBackendKind = "sagemath" | "sympy_fallback";
export type SageExactness = "exact_symbolic" | "numeric_float";
export type SageProbePurpose =
  | "verify_identity"
  | "find_counterexample"
  | "check_cross_domain_bridge"
  | "compute_scene_data";
export type SageProbeStatus =
  | "ok"
  | "assertion_failed"
  | "runtime_error"
  | "timeout"
  | "lint_rejected";

export interface SageProfileSummary {
  id: string;
  backend_kind: SageBackendKind;
  version: string;
  fingerprint: string;
}

export interface SageAssertion {
  name: string;
  passed: boolean;
  latex?: string | null;
  detail?: string | null;
}

export interface SageDiagnostic {
  code: string;
  severity: "error" | "warning";
  message: string;
  line?: number | null;
}

export interface SageStructuredOutputs {
  latex_blocks: Record<string, string>;
  numeric_tables: Record<string, unknown>;
  scene_payload?: unknown;
}

export interface SageProbeReceipt {
  schema_version: typeof SAGE_RECEIPT_SCHEMA;
  receipt_id: string;
  profile: SageProfileSummary;
  purpose: SageProbePurpose;
  target_refs?: string[];
  status: SageProbeStatus;
  epistemic_grade: string;
  exactness: SageExactness;
  assertions: SageAssertion[];
  structured_outputs: SageStructuredOutputs;
  diagnostics: SageDiagnostic[];
  stdout_excerpt: string;
  error_message?: string | null;
  elapsed_ms: number;
  code_sha256: string;
  created_at: string;
}

export function isSageProbeTool(tool: string): boolean {
  return (
    tool === "sage.probe" ||
    tool === "mathscape_sage_probe" ||
    tool.endsWith(".sage.probe") ||
    tool.endsWith("/sage.probe") ||
    tool.endsWith("__sage_probe") ||
    tool.endsWith("__sage.probe")
  );
}

export function isSageDocsTool(tool: string): boolean {
  return (
    tool === "sage.docs" ||
    tool === "mathscape_sage_docs" ||
    tool.endsWith(".sage.docs") ||
    tool.endsWith("/sage.docs") ||
    tool.endsWith("__sage_docs") ||
    tool.endsWith("__sage.docs")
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

function isReceiptObject(value: unknown): value is SageProbeReceipt {
  const rec = asRecord(value);
  if (!rec) return false;
  if (rec.schema_version !== SAGE_RECEIPT_SCHEMA) return false;
  if (typeof rec.receipt_id !== "string" || !rec.receipt_id) return false;
  if (typeof rec.status !== "string" || typeof rec.exactness !== "string") return false;
  const profile = asRecord(rec.profile);
  if (!profile || typeof profile.backend_kind !== "string") return false;
  return true;
}

function unwrapReceipt(value: unknown, depth = 0): SageProbeReceipt | null {
  if (depth > 4 || value === null || value === undefined) return null;
  if (typeof value === "string") {
    const parsed = tryJson(value);
    return parsed ? unwrapReceipt(parsed, depth + 1) : null;
  }
  if (isReceiptObject(value)) return normalizeReceipt(value);
  const rec = asRecord(value);
  if (!rec) return null;

  if (rec.receipt !== undefined) {
    const found = unwrapReceipt(rec.receipt, depth + 1);
    if (found) return found;
  }
  if (rec.structuredContent !== undefined) {
    const found = unwrapReceipt(rec.structuredContent, depth + 1);
    if (found) return found;
  }
  if (rec.result !== undefined) {
    const found = unwrapReceipt(rec.result, depth + 1);
    if (found) return found;
  }
  if (Array.isArray(rec.content)) {
    for (const block of rec.content) {
      const b = asRecord(block);
      if (b && b.type === "text" && typeof b.text === "string") {
        const found = unwrapReceipt(b.text, depth + 1);
        if (found) return found;
      }
    }
  }
  return null;
}

function normalizeReceipt(raw: SageProbeReceipt): SageProbeReceipt {
  const so = asRecord(raw.structured_outputs);
  const latexBlocksRaw = asRecord(so?.latex_blocks);
  const latex_blocks: Record<string, string> = {};
  if (latexBlocksRaw) {
    for (const [k, v] of Object.entries(latexBlocksRaw)) {
      if (typeof v === "string") latex_blocks[k] = v;
    }
  }
  const tablesRaw = asRecord(so?.numeric_tables) ?? {};
  return {
    ...raw,
    assertions: Array.isArray(raw.assertions) ? raw.assertions : [],
    diagnostics: Array.isArray(raw.diagnostics) ? raw.diagnostics : [],
    structured_outputs: {
      latex_blocks,
      numeric_tables: tablesRaw,
      scene_payload: so?.scene_payload,
    },
    stdout_excerpt: typeof raw.stdout_excerpt === "string" ? raw.stdout_excerpt : "",
    elapsed_ms: typeof raw.elapsed_ms === "number" && Number.isFinite(raw.elapsed_ms) ? raw.elapsed_ms : 0,
  };
}

/**
 * Extracts a `SageProbeReceipt v0` from any MCP `tool_result` text or wrapped
 * Codex/OpenCode payload string. Returns `null` for non-receipt outputs.
 */
export function parseSageProbeReceipt(rawOutput: string | undefined): SageProbeReceipt | null {
  if (!rawOutput) return null;
  return unwrapReceipt(rawOutput);
}

/** Extracts submitted pure-Python `code` from a `sage.probe` step's `rawInput`. */
export function extractSageProbeCode(rawInput: string | undefined): string | null {
  if (!rawInput) return null;
  const parsed = asRecord(tryJson(rawInput));
  if (parsed && typeof parsed.code === "string" && parsed.code.trim()) {
    return parsed.code;
  }
  return null;
}

/** Extracts `purpose` from a `sage.probe` tool call's arguments or summary. */
export function extractSageProbePurpose(
  payload: Record<string, unknown>,
  argsSummary: string,
): SageProbePurpose | null {
  const valid = new Set<string>([
    "verify_identity",
    "find_counterexample",
    "check_cross_domain_bridge",
    "compute_scene_data",
  ]);
  const raw = asRecord(payload.raw);
  const rawArgs = raw?.arguments;
  const argObj =
    typeof rawArgs === "string" ? asRecord(tryJson(rawArgs)) : asRecord(rawArgs);
  if (argObj && typeof argObj.purpose === "string" && valid.has(argObj.purpose)) {
    return argObj.purpose as SageProbePurpose;
  }
  const match = /(?:^|\s)purpose=([a-z_]+)/.exec(argsSummary);
  if (match && valid.has(match[1])) {
    return match[1] as SageProbePurpose;
  }
  return null;
}

export function sagePurposeLabel(purpose: SageProbePurpose): string {
  const map: Record<SageProbePurpose, MessageKey> = {
    verify_identity: "sandbox.sage.purpose.verify_identity",
    find_counterexample: "sandbox.sage.purpose.find_counterexample",
    check_cross_domain_bridge: "sandbox.sage.purpose.check_cross_domain_bridge",
    compute_scene_data: "sandbox.sage.purpose.compute_scene_data",
  };
  return t(map[purpose]);
}

function statusLabel(status: SageProbeStatus): string {
  const map: Record<SageProbeStatus, MessageKey> = {
    ok: "sandbox.sage.status.ok",
    assertion_failed: "sandbox.sage.status.assertion_failed",
    runtime_error: "sandbox.sage.status.runtime_error",
    timeout: "sandbox.sage.status.timeout",
    lint_rejected: "sandbox.sage.status.lint_rejected",
  };
  return t(map[status] ?? "sandbox.sage.status.runtime_error");
}

function statusTone(status: SageProbeStatus): "ok" | "warn" | "error" {
  if (status === "ok") return "ok";
  if (status === "assertion_failed" || status === "timeout") return "warn";
  return "error";
}

function backendLabel(kind: SageBackendKind): string {
  return kind === "sympy_fallback"
    ? t("sandbox.sage.backend.sympy_fallback")
    : t("sandbox.sage.backend.sagemath");
}

function exactnessLabel(exactness: SageExactness): string {
  return exactness === "numeric_float"
    ? t("sandbox.sage.exactness.numeric_float")
    : t("sandbox.sage.exactness.exact_symbolic");
}

function shortReceiptId(receiptId: string): string {
  const prefix = "mathscape:sage-receipt/";
  const hex = receiptId.startsWith(prefix) ? receiptId.slice(prefix.length) : receiptId;
  return hex.slice(0, 8);
}

function renderKatexHtml(expr: string, displayMode: boolean): string {
  return katex.renderToString(expr, {
    displayMode,
    throwOnError: false,
    trust: false,
    strict: "ignore",
  });
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = "",
  text = "",
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text) node.textContent = text;
  return node;
}

function renderSubDrawer(heading: string, content: string, monospace = true): HTMLDetailsElement {
  const drawer = el("details", "sandbox-sage-subdrawer");
  const summary = el("summary", "sandbox-sage-subdrawer-head", heading);
  const pre = el("pre", monospace ? "sandbox-sage-code" : "sandbox-sage-pre", content);
  drawer.append(summary, pre);
  return drawer;
}

export interface RenderSageCardOptions {
  code?: string | null;
  /** When true, wraps the card in a collapsible `<details>` badge (default collapsed per SP-D3). */
  collapsible?: boolean;
  defaultOpen?: boolean;
}

/**
 * Renders a KaTeX computational probe receipt card for Xiao-Pi's dialogue stream.
 */
const persistedSageOpen = new Map<string, boolean>();

export function resetSageCardStates(): void {
  persistedSageOpen.clear();
}

export function renderSageReceiptCard(
  receipt: SageProbeReceipt,
  options: RenderSageCardOptions = {},
): HTMLElement {
  const tone = statusTone(receipt.status);
  const passedCount = receipt.assertions.filter((a) => a.passed).length;
  const totalCount = receipt.assertions.length;
  const elapsedLabel = `${Math.round(receipt.elapsed_ms)}ms`;

  const body = el("div", "sandbox-sage-body");

  // Epistemic & provenance strip
  const metaRow = el("div", "sandbox-sage-meta");
  const statusChip = el("span", `sandbox-sage-chip tone-${tone}`, statusLabel(receipt.status));
  const backendChip = el(
    "span",
    `sandbox-sage-chip ${receipt.profile.backend_kind === "sympy_fallback" ? "tone-warn" : "tone-neutral"}`,
    backendLabel(receipt.profile.backend_kind),
  );
  backendChip.title = receipt.profile.version;
  const exactChip = el(
    "span",
    `sandbox-sage-chip ${receipt.exactness === "numeric_float" ? "tone-warn" : "tone-accent"}`,
    exactnessLabel(receipt.exactness),
  );
  const disclaimerChip = el(
    "span",
    "sandbox-sage-chip tone-epistemic",
    t("sandbox.sage.epistemicDisclaimer"),
  );
  const receiptChip = el(
    "span",
    "sandbox-sage-receipt-id",
    `${t("sandbox.sage.receiptLabel", { id: shortReceiptId(receipt.receipt_id) })} · ${elapsedLabel}`,
  );
  receiptChip.title = `${receipt.receipt_id}\n${receipt.profile.fingerprint}`;
  metaRow.append(statusChip, backendChip, exactChip, disclaimerChip, receiptChip);
  body.append(metaRow);

  // Error banner (runtime_error / lint_rejected / timeout)
  if (receipt.error_message) {
    const errBox = el("div", "sandbox-sage-error");
    errBox.append(
      el("div", "sandbox-sage-section-title", t("sandbox.sage.errorHeading")),
      el("pre", "sandbox-sage-pre", receipt.error_message),
    );
    body.append(errBox);
  }

  // Assertions with KaTeX rendering
  if (receipt.assertions.length > 0) {
    const sec = el("div", "sandbox-sage-section");
    sec.append(
      el(
        "div",
        "sandbox-sage-section-title",
        `${t("sandbox.sage.assertionsHeading")} (${t("sandbox.sage.assertionsCount", {
          passed: String(passedCount),
          total: String(totalCount),
        })})`,
      ),
    );
    const list = el("ul", "sandbox-sage-assertions");
    for (const assertion of receipt.assertions) {
      const row = el("li", `sandbox-sage-assertion ${assertion.passed ? "is-pass" : "is-fail"}`);
      const head = el("div", "sandbox-sage-assertion-head");
      head.append(
        el("span", "sandbox-sage-assertion-mark", assertion.passed ? "✓" : "✗"),
        el("span", "sandbox-sage-assertion-name", assertion.name),
      );
      row.append(head);
      if (assertion.latex) {
        const formula = el("div", "sandbox-sage-assertion-math");
        formula.innerHTML = renderKatexHtml(assertion.latex, false);
        row.append(formula);
      }
      if (assertion.detail) {
        row.append(el("div", "sandbox-sage-assertion-detail", assertion.detail));
      }
      list.append(row);
    }
    sec.append(list);
    body.append(sec);
  }

  // Exact LaTeX blocks (matrices, symbolic formulas)
  const latexEntries = Object.entries(receipt.structured_outputs.latex_blocks);
  if (latexEntries.length > 0) {
    const sec = el("div", "sandbox-sage-section");
    sec.append(el("div", "sandbox-sage-section-title", t("sandbox.sage.latexHeading")));
    const grid = el("div", "sandbox-sage-latex-grid");
    for (const [name, tex] of latexEntries) {
      const card = el("div", "sandbox-sage-latex-block");
      card.append(el("div", "sandbox-sage-latex-name", name));
      const math = el("div", "sandbox-sage-latex-math");
      math.innerHTML = renderKatexHtml(tex, true);
      card.append(math);
      grid.append(card);
    }
    sec.append(grid);
    body.append(sec);
  }

  // Diagnostics (e.g. float downgrade, preparser warnings, SymPy fallback notice)
  if (receipt.diagnostics.length > 0) {
    const sec = el("div", "sandbox-sage-section");
    sec.append(el("div", "sandbox-sage-section-title", t("sandbox.sage.diagnosticsHeading")));
    const list = el("ul", "sandbox-sage-diagnostics");
    for (const diag of receipt.diagnostics) {
      const item = el(
        "li",
        `sandbox-sage-diag severity-${diag.severity === "error" ? "error" : "warning"}`,
      );
      const code = el(
        "code",
        "sandbox-sage-diag-code",
        diag.line ? `${diag.code} (L${diag.line})` : diag.code,
      );
      const msg = el("span", "sandbox-sage-diag-msg", diag.message);
      item.append(code, msg);
      list.append(item);
    }
    sec.append(list);
    body.append(sec);
  }

  // Secondary collapsible drawers: structured tables, submitted pure-Python code, stdout
  const tableEntries = Object.entries(receipt.structured_outputs.numeric_tables);
  if (tableEntries.length > 0) {
    body.append(
      renderSubDrawer(
        t("sandbox.sage.tablesHeading"),
        JSON.stringify(receipt.structured_outputs.numeric_tables, null, 2),
      ),
    );
  }
  if (options.code) {
    body.append(renderSubDrawer(t("sandbox.sage.codeHeading"), options.code));
  }
  if (receipt.stdout_excerpt.trim()) {
    body.append(renderSubDrawer(t("sandbox.sage.stdoutHeading"), receipt.stdout_excerpt));
  }

  if (!options.collapsible) {
    const wrapper = el("div", `sandbox-sage-card is-inline tone-${tone}`);
    wrapper.dataset.receiptId = receipt.receipt_id;
    wrapper.append(body);
    return wrapper;
  }

  const details = el("details", `sandbox-sage-card is-collapsible tone-${tone}`);
  details.dataset.receiptId = receipt.receipt_id;
  const savedOpen = persistedSageOpen.get(receipt.receipt_id);
  if (savedOpen ?? options.defaultOpen) details.open = true;
  details.addEventListener?.("toggle", () => {
    persistedSageOpen.set(receipt.receipt_id, details.open);
  });

  const summary = el("summary", "sandbox-sage-summary");
  const icon = el("span", "sandbox-sage-sigil", "Σ");
  const statusMark = el(
    "span",
    `sandbox-sage-summary-status tone-${tone}`,
    receipt.status === "ok" ? "✓" : receipt.status === "assertion_failed" ? "✗" : "⚠",
  );
  const parts: string[] = [
    backendLabel(receipt.profile.backend_kind),
    exactnessLabel(receipt.exactness),
  ];
  if (totalCount > 0) {
    parts.push(
      t("sandbox.sage.assertionsCount", {
        passed: String(passedCount),
        total: String(totalCount),
      }),
    );
  } else {
    parts.push(statusLabel(receipt.status));
  }
  parts.push(elapsedLabel);
  const label = el("span", "sandbox-sage-summary-label", parts.join(" · "));
  const purposeBadge = el("span", "sandbox-sage-summary-purpose", sagePurposeLabel(receipt.purpose));

  summary.append(icon, statusMark, label, purposeBadge);
  details.append(summary, body);
  return details;
}
