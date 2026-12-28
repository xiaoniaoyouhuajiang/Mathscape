/**
 * Modal dialog for directly amending one staged proposal item in Review (R4 / Slice 5).
 *
 * Offers two synchronized modes:
 * 1. Common-field form: intuitive inputs for frequently adjusted fields, tagging
 *    identity fields (editable only on unaccepted `create` items) vs whitelist fields.
 * 2. Advanced JSON editor: full payload / changes / relation editing for any E1–E4
 *    object kind, validated through the exact same `propose_changes` validator.
 */
import { getLocale, hasMessage, t } from "../i18n";
import { failureModeLabel } from "../semantic/labels";
import { fieldLabel } from "../semantic/semantic-diff";
import { completenessLabel, relationLabel, unitKindLabel } from "./labels";
import {
  diagnosticLabel,
  type AmendItemPreview,
  type PendingChangeSet,
  type ProposalDecision,
  type ProposalWorkspaceController,
} from "./proposal-model";

type Json = Record<string, unknown>;

export interface QuickFieldSpec {
  /** Dot-separated path inside `payload` (create), `changes` (edit), or relation item. */
  path: string;
  label: string;
  isIdentity: boolean;
  multiline?: boolean;
  /** For `edit` items, wraps plain values in `{ action: "set", value }` / `{ action: "clear" }`. */
  fieldChange?: boolean;
  options?: string[];
  value: string;
}

const ALIGNMENT_RELATIONS = [
  "expresses", "specializes", "generalizes", "instance_of", "representation_of",
  "logically_equivalent", "definitionally_equivalent", "exact_realization",
  "notation_for", "overlaps_with", "incompatible_with",
];
const SOURCE_UNIT_KINDS = [
  "section", "definition", "statement", "proof", "proof_step", "problem",
  "hint", "solution", "example", "remark", "method", "notation", "narrative",
];
const COMPLETENESS_OPTIONS = [
  "complete", "left_truncated", "right_truncated", "internally_missing", "uncertain",
];
const FAILURE_MODES = ["theorem", "statement", "route", "step", "branch", "transport"];
const MACRO_SCOPES = ["local_proof", "document", "theory", "library", "global"];
const INFERENCE_LEVELS = ["tactic_level", "kernel_level", "macro_level"];
const TRANSPORT_TIERS = ["goal_reduction", "embedding", "equivalence", "theory_morphism", "heuristic_analogy"];
const EXTENSION_KINDS = ["definitional", "propositional", "witness", "interface", "bridge", "schema"];
const SOURCE_RELATIONS = [
  "states", "proves", "has_part", "poses", "hints",
  "solves", "explains", "applies_method", "cites",
];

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

function getAt(root: Json, path: string): unknown {
  let cur: unknown = root;
  for (const seg of path.split(".")) {
    if (!cur || typeof cur !== "object") return undefined;
    cur = (cur as Json)[seg];
  }
  return cur;
}

function setAt(root: Json, path: string, value: unknown): void {
  const segs = path.split(".");
  let cur: Json = root;
  for (let i = 0; i < segs.length - 1; i++) {
    const key = segs[i];
    const next = cur[key];
    if (!next || typeof next !== "object" || Array.isArray(next)) {
      cur[key] = {};
    }
    cur = cur[key] as Json;
  }
  const last = segs[segs.length - 1];
  if (value === undefined) delete cur[last];
  else cur[last] = value;
}

function unwrapText(raw: unknown): { value: string; wasFieldChange: boolean } {
  if (raw && typeof raw === "object" && !Array.isArray(raw)) {
    const obj = raw as Json;
    if (obj.action === "set") {
      return { value: typeof obj.value === "string" ? obj.value : "", wasFieldChange: true };
    }
    if (obj.action === "clear") {
      return { value: "", wasFieldChange: true };
    }
  }
  return { value: typeof raw === "string" ? raw : "", wasFieldChange: false };
}

const ENUM_LABELS_EN: Record<string, string> = {
  expresses: "Expresses",
  specializes: "Specializes",
  generalizes: "Generalizes",
  instance_of: "Instance of",
  representation_of: "Representation of",
  logically_equivalent: "Logically equivalent",
  definitionally_equivalent: "Definitionally equivalent",
  exact_realization: "Exact realization",
  notation_for: "Notation for",
  overlaps_with: "Overlaps with",
  incompatible_with: "Incompatible with",
};

/** Translates raw schema enum values into plain-language option labels. */
export function amendOptionLabel(path: string, value: string): string {
  const optKey = `review.amend.opt.${value}`;
  if (hasMessage(optKey)) return t(optKey);
  if (getLocale() === "en") {
    return ENUM_LABELS_EN[value] ?? value.replace(/_/g, " ");
  }
  if (path === "relation") {
    const mapped = relationLabel(value);
    if (mapped && mapped !== value) return mapped;
  }
  if (path === "kind") {
    const mapped = unitKindLabel(value);
    if (mapped && mapped !== value) return mapped;
  }
  if (path === "completeness") {
    const mapped = completenessLabel(value);
    if (mapped && mapped !== value) return mapped;
  }
  if (path === "failure_mode") {
    const mapped = failureModeLabel(value);
    if (mapped && mapped !== "—") return mapped;
  }
  return value;
}

/** Extracts intuitive quick-form fields for one staged proposal item. */
export function extractEditableFields(
  slot: "object" | "relation",
  rawItem: Json,
): QuickFieldSpec[] {
  const kind = String(rawItem.kind ?? (slot === "relation" ? "source_relation" : ""));
  const op = String(rawItem.op ?? "create");
  const isEdit = op === "edit";
  const container: Json = isEdit
    ? ((rawItem.changes as Json | null | undefined) ?? {})
    : slot === "relation"
      ? rawItem
      : ((rawItem.payload as Json | null | undefined) ?? {});

  const specs: QuickFieldSpec[] = [];
  const push = (
    path: string,
    label: string,
    isIdentity: boolean,
    opts?: { multiline?: boolean; fieldChange?: boolean; options?: string[]; onlyIfPresent?: boolean },
  ) => {
    if (isEdit && isIdentity) return;
    const raw = getAt(container, path);
    if (opts?.onlyIfPresent && raw === undefined) return;
    const unwrapped = unwrapText(raw);
    specs.push({
      path,
      label: fieldLabel(opts?.onlyIfPresent ? path : label),
      isIdentity,
      multiline: opts?.multiline,
      fieldChange: isEdit && (opts?.fieldChange ?? unwrapped.wasFieldChange),
      options: opts?.options,
      value: unwrapped.value,
    });
  };

  if (slot === "relation" || kind === "source_relation") {
    push("relation", "relation", false, { options: SOURCE_RELATIONS });
    push("source", "source", false);
    push("target", "target", false);
    return specs;
  }

  switch (kind) {
    case "source_unit":
      push("display_title", "display_title", false, { fieldChange: true });
      push("kind", "kind", true, { options: SOURCE_UNIT_KINDS });
      push("completeness", "completeness", false, { options: COMPLETENESS_OPTIONS });
      break;
    case "semantic_entity":
      push("plain_label", "plain_label", false, { fieldChange: true });
      push("description", "description", false, { multiline: true, fieldChange: true });
      if (!isEdit) {
        if (getAt(container, "declaration")) {
          push("declaration.statement.text", "declaration.statement", true, { multiline: true });
          push("declaration.definiens.text", "declaration.definiens", true, { multiline: true, onlyIfPresent: true });
        }
        if (getAt(container, "problem_schema")) {
          push("problem_schema.task.text", "problem_schema.task", true, { multiline: true });
        }
        if (getAt(container, "mathematical_object")) {
          push("mathematical_object.canonical_type.text", "mathematical_object.canonical_type", true, { multiline: true });
        }
      }
      break;
    case "alignment":
      push("relation", "relation", false, { options: ALIGNMENT_RELATIONS });
      push("map_label", "map_label", false, { fieldChange: true });
      push("plain_note", "plain_note", false, { multiline: true, fieldChange: true });
      break;
    case "debt":
      push("obligation", "obligation", false, { multiline: true });
      push("quantifier", "quantifier", true);
      push("failure_mode", "failure_mode", true, { options: FAILURE_MODES });
      push("failure_note", "failure_note", false, { multiline: true, fieldChange: true });
      push("payoff_hint", "payoff_hint", false, { multiline: true, fieldChange: true });
      break;
    case "dialect_scope":
      push("label", "label", false);
      break;
    case "representation_core":
      push("plain_label", "plain_label", false, { fieldChange: true });
      push("description", "description", false, { multiline: true, fieldChange: true });
      if (!isEdit) push("carrier.text", "carrier", true, { multiline: true });
      break;
    case "representation_binding":
      push("map_label", "map_label", false, { fieldChange: true });
      push("plain_note", "plain_note", false, { multiline: true, fieldChange: true });
      break;
    case "proof_context":
      if (!isEdit) push("branch_label", "branch_label", true);
      break;
    case "proof_state":
      if (!isEdit) push("state_kind", "state_kind", true, { options: ["open", "closed"] });
      break;
    case "proof_transition":
      push("operator_label", "operator_label", false);
      push("plain_note", "plain_note", false, { multiline: true, fieldChange: true });
      break;
    case "expression_candidate":
      if (!isEdit) push("surface_latex", "surface_latex", true, { multiline: true });
      push("candidate_status", "candidate_status", false, { options: ["parsed", "disambiguated", "rejected"] });
      push("plain_note", "plain_note", false, { multiline: true, fieldChange: true });
      break;
    case "evidence":
      push("summary", "summary", false, { multiline: true, fieldChange: true });
      break;
    case "operational_profile":
      push("label", "label", false);
      push("cost_notes", "cost_notes", false, { multiline: true, fieldChange: true });
      push("description", "description", false, { multiline: true, fieldChange: true });
      break;
    case "theory_adapter":
      push("label", "label", false);
      push("plain_note", "plain_note", false, { multiline: true, fieldChange: true });
      break;
    case "inference":
      push("level", "level", false, { options: INFERENCE_LEVELS });
      push("operator_label", "operator_label", false);
      push("plain_note", "plain_note", false, { multiline: true, fieldChange: true });
      break;
    case "transport":
      push("label", "label", false);
      if (!isEdit) {
        push("transport_tier", "transport_tier", true, { options: TRANSPORT_TIERS });
        push("forward_map.text", "forward_map", false, { multiline: true });
        if (getAt(container, "reverse_map")) {
          push("reverse_map.text", "reverse_map", false, { multiline: true });
        }
      }
      push("plain_note", "plain_note", false, { multiline: true, fieldChange: true });
      break;
    case "macro":
      push("label", "label", false);
      if (!isEdit) {
        push("extension_kind", "extension_kind", true, { options: EXTENSION_KINDS });
        push("contract.text", "contract", true, { multiline: true });
      }
      push("scope", "scope", false, { options: MACRO_SCOPES });
      push("trust_boundary_note", "trust_boundary_note", false, { multiline: true, fieldChange: true });
      break;
  }
  return specs;
}

/** Applies edited form values back onto a cloned copy of `rawItem`, preserving untouched fields. */
export function applyFormValuesToItem(
  slot: "object" | "relation",
  rawItem: Json,
  specs: readonly QuickFieldSpec[],
  values: ReadonlyMap<string, string>,
): Json {
  const next = structuredClone(rawItem) as Json;
  const op = String(next.op ?? "create");
  const isEdit = op === "edit";
  let target: Json;
  if (isEdit) {
    if (!next.changes || typeof next.changes !== "object") next.changes = {};
    target = next.changes as Json;
  } else if (slot === "relation") {
    target = next;
  } else {
    if (!next.payload || typeof next.payload !== "object") next.payload = {};
    target = next.payload as Json;
  }

  for (const spec of specs) {
    const nextVal = values.get(spec.path);
    if (nextVal === undefined || nextVal === spec.value) continue;
    const trimmed = nextVal.trim();
    if (spec.fieldChange) {
      setAt(target, spec.path, trimmed === "" ? { action: "clear" } : { action: "set", value: nextVal });
    } else if (!isEdit && trimmed === "" && !spec.path.endsWith(".text") && !spec.options) {
      setAt(target, spec.path, null);
    } else {
      setAt(target, spec.path, nextVal);
    }
  }
  return next;
}

function editableSectionOf(slot: "object" | "relation", raw: Json): { key: "payload" | "changes" | "relation"; value: Json } {
  if (raw.op === "edit") return { key: "changes", value: ((raw.changes as Json | null) ?? {}) };
  if (slot === "relation") {
    const out: Json = {};
    for (const k of ["relation", "source", "target", "evidence_spans"]) {
      if (raw[k] !== undefined) out[k] = raw[k];
    }
    return { key: "relation", value: out };
  }
  return { key: "payload", value: ((raw.payload as Json | null) ?? {}) };
}

function mergeSectionIntoItem(slot: "object" | "relation", raw: Json, parsed: Json): Json {
  const next = structuredClone(raw) as Json;
  if (next.op === "edit") {
    next.changes = parsed;
  } else if (slot === "relation") {
    for (const k of ["relation", "source", "target", "evidence_spans"]) {
      if (parsed[k] !== undefined) next[k] = parsed[k];
    }
  } else {
    next.payload = parsed;
  }
  return next;
}

function formatJsonCompact(value: unknown): string {
  if (value === null || value === undefined) return "—";
  if (typeof value === "string") return value;
  try {
    const text = JSON.stringify(value);
    return text.length > 140 ? `${text.slice(0, 140)}…` : text;
  } catch {
    return String(value);
  }
}

export interface OpenAmendDialogArgs {
  item: PendingChangeSet;
  slot: "object" | "relation";
  localRef: string;
  title: string;
  rawItem: Json;
  controller: ProposalWorkspaceController;
  onSaved: (decision: ProposalDecision) => void;
}

/** Opens the modal editor for one staged proposal item. */
export function openAmendItemDialog(args: OpenAmendDialogArgs): void {
  const { item, slot, localRef, title, controller, onSaved } = args;
  let working = structuredClone(args.rawItem) as Json;
  let specs = extractEditableFields(slot, working);
  let mode: "form" | "json" = specs.length > 0 ? "form" : "json";
  let formValues = new Map<string, string>(specs.map(s => [s.path, s.value]));
  let jsonText = JSON.stringify(editableSectionOf(slot, working).value, null, 2);
  let busy = false;

  const overlay = el("div", "review-amend-overlay");
  const dialog = el("section", "review-amend-dialog");
  dialog.setAttribute("role", "dialog");
  dialog.setAttribute("aria-modal", "true");
  dialog.setAttribute("aria-label", t("review.amend.dialogTitle", { title }));

  const header = el("header", "review-amend-header");
  header.append(el("h3", "", t("review.amend.dialogTitle", { title })));
  const tabs = el("div", "review-amend-tabs");
  const formTabBtn = el("button", "review-amend-tab", t("review.amend.tabForm"));
  const jsonTabBtn = el("button", "review-amend-tab", t("review.amend.tabJson"));
  formTabBtn.type = "button";
  jsonTabBtn.type = "button";
  tabs.append(formTabBtn, jsonTabBtn);
  header.append(tabs);

  const body = el("div", "review-amend-body");
  const reasonWrap = el("label", "review-amend-reason");
  reasonWrap.append(el("span", "review-amend-field-label", t("review.amend.reasonLabel")));
  const reasonInput = el("input", "review-amend-input");
  reasonInput.type = "text";
  reasonInput.placeholder = t("review.amend.reasonPlaceholder");
  reasonWrap.append(reasonInput);

  const previewHost = el("div", "review-amend-preview");
  const feedback = el("p", "review-action-feedback review-amend-feedback");

  const footer = el("footer", "review-amend-footer");
  const cancelBtn = el("button", "", t("review.amend.cancelBtn"));
  const previewBtn = el("button", "", t("review.amend.previewBtn"));
  const saveBtn = el("button", "review-accept", t("review.amend.saveBtn"));
  cancelBtn.type = previewBtn.type = saveBtn.type = "button";
  footer.append(cancelBtn, previewBtn, saveBtn);

  dialog.append(header, body, reasonWrap, previewHost, feedback, footer);
  overlay.append(dialog);

  const close = () => {
    if (busy) return;
    document.removeEventListener("keydown", onKeydown, true);
    overlay.remove();
  };
  const onKeydown = (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      close();
    }
  };
  document.addEventListener("keydown", onKeydown, true);
  cancelBtn.onclick = close;
  overlay.addEventListener("click", event => { if (event.target === overlay) close(); });

  const buildCandidate = (): { ok: true; candidate: Json } | { ok: false; error: string } => {
    if (mode === "form") {
      return { ok: true, candidate: applyFormValuesToItem(slot, working, specs, formValues) };
    }
    try {
      const parsed = JSON.parse(jsonText);
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
        return { ok: false, error: t("review.amend.jsonInvalid", { error: "JSON object required" }) };
      }
      return { ok: true, candidate: mergeSectionIntoItem(slot, working, parsed as Json) };
    } catch (error) {
      return { ok: false, error: t("review.amend.jsonInvalid", { error: error instanceof Error ? error.message : String(error) }) };
    }
  };

  const renderBody = () => {
    formTabBtn.classList.toggle("is-active", mode === "form");
    jsonTabBtn.classList.toggle("is-active", mode === "json");
    body.replaceChildren();
    if (mode === "form") {
      if (specs.length === 0) {
        body.append(el("p", "review-note", t("review.amend.noFormFields")));
        return;
      }
      for (const spec of specs) {
        const row = el("label", "review-amend-field");
        const head = el("span", "review-amend-field-head");
        const labelEl = el("span", "review-amend-field-label", spec.label);
        labelEl.title = spec.path;
        head.append(
          labelEl,
          el(
            "span",
            `review-amend-pill ${spec.isIdentity ? "is-identity" : "is-whitelist"}`,
            t(spec.isIdentity ? "review.amend.identityPill" : "review.amend.whitelistPill"),
          ),
        );
        row.append(head);
        const current = formValues.get(spec.path) ?? "";
        if (spec.options) {
          const select = document.createElement("select");
          select.className = "review-amend-input";
          for (const opt of spec.options) {
            const option = document.createElement("option");
            option.value = opt;
            option.textContent = amendOptionLabel(spec.path, opt);
            option.selected = opt === current;
            select.append(option);
          }
          if (current && !spec.options.includes(current)) {
            const extra = document.createElement("option");
            extra.value = current;
            extra.textContent = amendOptionLabel(spec.path, current);
            extra.selected = true;
            select.prepend(extra);
          }
          select.onchange = () => { formValues.set(spec.path, select.value); };
          row.append(select);
        } else if (spec.multiline) {
          const area = document.createElement("textarea");
          area.className = "review-amend-textarea";
          area.rows = 3;
          area.value = current;
          area.oninput = () => { formValues.set(spec.path, area.value); };
          row.append(area);
        } else {
          const input = document.createElement("input");
          input.type = "text";
          input.className = "review-amend-input";
          input.value = current;
          input.oninput = () => { formValues.set(spec.path, input.value); };
          row.append(input);
        }
        body.append(row);
      }
    } else {
      const section = editableSectionOf(slot, working);
      const sectionLabel = section.key === "payload"
        ? t("review.amend.sectionPayload")
        : section.key === "changes"
          ? t("review.amend.sectionChanges")
          : t("review.amend.sectionRelation");
      body.append(el("p", "review-note", t("review.amend.jsonHint", { section: sectionLabel })));
      const area = document.createElement("textarea");
      area.className = "review-amend-json";
      area.rows = 14;
      area.spellcheck = false;
      area.value = jsonText;
      area.oninput = () => { jsonText = area.value; };
      body.append(area);
    }
  };

  formTabBtn.onclick = () => {
    if (mode === "form") return;
    const built = buildCandidate();
    if (!built.ok) { feedback.textContent = built.error; return; }
    working = built.candidate;
    specs = extractEditableFields(slot, working);
    formValues = new Map(specs.map(s => [s.path, s.value]));
    mode = "form";
    feedback.textContent = "";
    renderBody();
  };

  jsonTabBtn.onclick = () => {
    if (mode === "json") return;
    working = applyFormValuesToItem(slot, working, specs, formValues);
    jsonText = JSON.stringify(editableSectionOf(slot, working).value, null, 2);
    mode = "json";
    feedback.textContent = "";
    renderBody();
  };

  const renderPreview = (preview: AmendItemPreview) => {
    previewHost.replaceChildren();
    const ok = preview.status === "staged";
    previewHost.append(el(
      "p",
      ok ? "review-amend-status is-ok" : "review-amend-status is-blocked",
      ok ? t("review.amend.previewOk", { count: preview.diffs.length }) : t("review.amend.previewBlocked"),
    ));
    if (preview.identityChanged) {
      previewHost.append(el("p", "review-warning", t("review.amend.identityWarn")));
    }
    if (preview.substantiveChanged) {
      previewHost.append(el("p", "review-note", t("review.amend.substantiveNote")));
    }
    if (preview.retargetedDependents.length > 0) {
      previewHost.append(el("p", "review-note", t("review.amend.retargetInfo", { count: preview.retargetedDependents.length })));
    }
    if (preview.blockedDependents.length > 0) {
      previewHost.append(el("p", "review-warning", t("review.amend.blockedInfo", { count: preview.blockedDependents.length })));
    }
    if (preview.diffs.length > 0) {
      const list = el("ul", "review-amend-diffs");
      for (const diff of preview.diffs) {
        const tag = diff.isIdentity ? ` [${t("review.amend.identityPill")}]` : "";
        const li = el("li", "", `${fieldLabel(diff.field)}${tag}: ${formatJsonCompact(diff.before)} → ${formatJsonCompact(diff.after)}`);
        li.title = diff.field;
        list.append(li);
      }
      previewHost.append(list);
    }
    const relevantDiags = preview.diagnostics.filter(d => d.code !== "head_integrity" && (d.level === "error" || d.level === "warn"));
    if (relevantDiags.length > 0) {
      const list = el("ul", "review-amend-diags");
      for (const diag of relevantDiags) {
        list.append(el(
          "li",
          diag.level === "error" ? "is-error" : "is-warn",
          t("review.colonPair", { label: diagnosticLabel(diag.code), value: diag.message }),
        ));
      }
      previewHost.append(list);
    }
  };

  const setBusy = (nextBusy: boolean) => {
    busy = nextBusy;
    cancelBtn.disabled = previewBtn.disabled = saveBtn.disabled = nextBusy;
  };

  previewBtn.onclick = async () => {
    if (!controller.previewAmendItem) return;
    const built = buildCandidate();
    if (!built.ok) { feedback.textContent = built.error; return; }
    setBusy(true);
    feedback.textContent = t("review.amend.previewing");
    try {
      const preview = await controller.previewAmendItem(item, localRef, built.candidate);
      feedback.textContent = "";
      renderPreview(preview);
    } catch (error) {
      feedback.textContent = error instanceof Error ? error.message : String(error);
    } finally {
      setBusy(false);
    }
  };

  saveBtn.onclick = async () => {
    if (!controller.amendItem) return;
    const built = buildCandidate();
    if (!built.ok) { feedback.textContent = built.error; return; }
    setBusy(true);
    feedback.textContent = t("review.amend.saving");
    try {
      const reason = reasonInput.value.trim() || null;
      const decision = await controller.amendItem(item, localRef, built.candidate, reason);
      setBusy(false);
      close();
      onSaved(decision);
    } catch (error) {
      setBusy(false);
      feedback.textContent = t("review.amend.failed", { reason: error instanceof Error ? error.message : String(error) });
    }
  };

  renderBody();
  document.body.append(overlay);
  dialog.querySelector<HTMLElement>("input, textarea, select")?.focus();
}
