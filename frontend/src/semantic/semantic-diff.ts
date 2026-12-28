/**
 * 语义层变更对比与并排精读渲染器（契约 S9.2）：
 * - 解包 `FieldChange { action, value }`，生成人类可读的 `edit` 字段前后差异；
 * - 计算同一 change_set 历史版本修订（`v1 → v2` supersedes）的对象与字段差异；
 * - 为审核工作区右侧提供「来源原文 + 约定语境 ↔ 共享对象精确说法」并排对比与完整映射表。
 */
import { textElement } from "../core/dom";
import { texToPlain } from "../graph/tex-plain";
import { hasMessage, t, type MessageKey } from "../i18n";
import type { markdownRenderer } from "../reader/markdown";
import type { PendingChangeSet, ProposalAnchor, ProposedObject } from "../review/proposal-model";

export type MarkdownRenderer = ReturnType<typeof markdownRenderer>;
import { semanticClaims } from "./claims";
import {
  alignmentPlainLabel,
  alignmentStatusLabel,
  baselineStatusLabel,
  debtStatusLabel,
  E3_PROPOSAL_KINDS,
  e3PlainLabel,
  E4_PROPOSAL_KINDS,
  e4PlainLabel,
  entityPlainLabel,
  failureModeLabel,
  formatAlignmentSource,
  lostDirectionLabel,
  PROOF_LOCAL_PROPOSAL_KINDS,
  proofLocalPlainLabel,
  relationLabel,
  representationBindingPlainLabel,
  semanticKindLabel,
  semanticObjectNoun,
} from "./labels";

type Json = Record<string, unknown>;
const str = (value: unknown): string | null => (typeof value === "string" ? value : null);
const arr = (value: unknown): Json[] =>
  Array.isArray(value) ? value.filter((v): v is Json => v !== null && typeof v === "object") : [];

function liveLabelMap(keys: Record<string, MessageKey>): Record<string, string> {
  const target: Record<string, string> = {};
  for (const [field, msgKey] of Object.entries(keys)) {
    Object.defineProperty(target, field, {
      enumerable: true,
      get: () => t(msgKey),
    });
  }
  return target;
}

export const DECLARATION_KIND_LABELS: Record<string, string> = liveLabelMap({
  definition: "semantic.declKind.definition",
  axiom: "semantic.declKind.axiom",
  theorem: "semantic.declKind.theorem",
  lemma: "semantic.declKind.lemma",
  proposition: "semantic.declKind.proposition",
  conjecture: "semantic.declKind.conjecture",
});

export const BINDER_ROLE_LABELS: Record<string, string> = liveLabelMap({
  universal: "semantic.binderRole.universal",
  index: "semantic.binderRole.index",
  parameter: "semantic.binderRole.parameter",
});

export function declarationKindLabel(kind: string | null | undefined): string {
  return (kind && DECLARATION_KIND_LABELS[kind]) || kind || t("semantic.declKind.fallback");
}

export interface UnwrappedField<T = unknown> {
  isFieldChange: boolean;
  action: "set" | "clear" | "unchanged";
  value: T | undefined;
}

/** 解包 `FieldChange<T>`（`{ action: "set", value }` / `{ action: "clear" }`）或普通字段值。 */
export function unwrapFieldChange<T = unknown>(raw: unknown): UnwrappedField<T> {
  if (raw === undefined) {
    return { isFieldChange: false, action: "unchanged", value: undefined };
  }
  if (raw !== null && typeof raw === "object" && !Array.isArray(raw)) {
    const obj = raw as Json;
    if (obj.action === "set" && ("value" in obj || Object.keys(obj).length <= 2)) {
      return { isFieldChange: true, action: "set", value: obj.value as T };
    }
    if (obj.action === "clear" && Object.keys(obj).length === 1) {
      return { isFieldChange: true, action: "clear", value: undefined };
    }
  }
  return { isFieldChange: false, action: "set", value: raw as T };
}

/** 将 `edit` 的 `changes` 合并到基准对象 `basePayload`，得到提案生效后的完整语义视图。 */
export function effectiveProposalPayload(
  object: ProposedObject,
  basePayload?: Json | null,
): Json {
  if (object.op === "create") return (object.payload as Json | null | undefined) ?? {};
  if (object.op === "retire") return basePayload ? { ...basePayload } : {};
  const merged: Json = basePayload ? { ...basePayload } : {};
  const changes = (object.changes as Json | null | undefined) ?? {};
  for (const [key, raw] of Object.entries(changes)) {
    const unwrapped = unwrapFieldChange(raw);
    if (unwrapped.action === "clear") {
      delete merged[key];
    } else if (unwrapped.action === "set") {
      merged[key] = unwrapped.value;
    }
  }
  return merged;
}

export interface SemanticFieldDiff {
  field: string;
  fieldLabel: string;
  before: string;
  after: string;
  /** 纯文字版（不含花括号，用于左侧列表摘要）。 */
  plainSummary: string;
}

const FIELD_LABEL_KEYS: Record<string, MessageKey> = {
  semantic_kind: "semantic.field.semantic_kind",
  home_theory: "semantic.common.homeTheory",
  preferred_labels: "semantic.field.preferred_labels",
  aliases: "semantic.field.aliases",
  plain_label: "semantic.field.plain_label",
  conventions: "semantic.field.conventions",
  mathlib_baseline: "semantic.field.mathlib_baseline",
  declaration: "semantic.field.declaration",
  problem_schema: "semantic.field.problem_schema",
  description: "semantic.field.description",
  source: "semantic.field.source",
  target: "semantic.field.target",
  relation: "semantic.field.relation",
  source_context: "semantic.field.source_context",
  target_context: "semantic.field.target_context",
  parameter_map: "semantic.field.parameter_map",
  term_index_map: "semantic.field.term_index_map",
  required_assumptions: "semantic.field.required_assumptions",
  lost_information: "semantic.field.lost_information",
  evidence_spans: "semantic.field.evidence_spans",
  status: "semantic.field.status",
  map_label: "semantic.field.map_label",
  plain_note: "semantic.field.plain_note",
  debt_kind: "semantic.field.debt_kind",
  attached_to: "semantic.field.attached_to",
  obligation: "semantic.field.obligation",
  quantifier: "semantic.field.quantifier",
  failure_mode: "semantic.field.failure_mode",
  failure_note: "semantic.field.failure_note",
  payoff_hint: "semantic.field.payoff_hint",
  paid_by: "semantic.field.paid_by",
  label: "semantic.field.label",
  anchor_unit: "semantic.field.anchor_unit",
  applies_to: "semantic.field.applies_to",
  display_title: "semantic.field.display_title",
  parent: "semantic.field.parent",
  target_branches: "semantic.s2.targetBranches",
  exclusions: "semantic.s2.exclusionsHeading",
  local_symbols: "semantic.s3.localSymbolsHeading",
  carrier: "semantic.s3.carrier",
  represented_object: "semantic.s3.representedObject",
  binders: "review.amend.field.binders",
  operations: "semantic.s3.operationsHeading",
  invariants_and_domain: "semantic.s3.invariantsHeading",
  dialect_scope: "semantic.s3.dialectScope",
  representation: "semantic.s3.representationCore",
  symbol_map: "semantic.s3.symbolMapHeading",
  index_and_domain_adaptations: "semantic.s3.adaptationsHeading",
  uses_entities: "review.amend.field.uses_entities",
  mathematical_object: "semantic.kind.mathematical_object",
  proof: "semantic.kind.proof",
  method_pattern: "semantic.kind.method_pattern",
  outline_steps: "semantic.e1.outlineSteps",
  method_patterns_used: "semantic.e1.methodPatternsUsed",
  skeleton_steps: "semantic.e1.skeletonSteps",
  instance_refs: "semantic.e1.instanceRefs",
  trigger_cues: "semantic.e1.triggerCues",
  uses_representations: "semantic.e1.usesRepresentations",
  root_state: "semantic.e2.rootState",
  transition_refs: "semantic.e2.transitionRefs",
  terminal_state_refs: "semantic.e2.terminalStateRefs",
  parent_context: "semantic.e2.parentContext",
  branch_label: "semantic.e2.branchLabel",
  introduced_locals: "semantic.e2.introducedLocals",
  introduced_assumptions: "semantic.e2.introducedAssumptions",
  discharged_assumptions: "semantic.e2.dischargedAssumptions",
  effective_context_hash: "semantic.e2.effectiveContextHash",
  context: "semantic.e2.context",
  state_kind: "semantic.e2.stateKind",
  goals: "semantic.e2.goals",
  representation_binding: "semantic.e2.representationBinding",
  source_unit: "semantic.e2.sourceUnit",
  transition_kind: "semantic.e2.transitionKind",
  input_states: "semantic.e2.inputStates",
  output_states: "semantic.e2.outputStates",
  operator_label: "semantic.e2.operatorLabel",
  used_assumptions: "semantic.e2.usedAssumptions",
  discharges_assumptions: "semantic.e2.dischargesAssumptions",
  instantiations: "semantic.e2.instantiations",
  evidence_refs: "semantic.e2.evidenceRefs",
  surface_latex: "semantic.e2.surfaceLatex",
  proof_context: "semantic.e2.context",
  candidate_status: "semantic.e2.candidateStatus",
  symbol_refs: "semantic.e2.symbolRefs",
  parsed_ast_artifact: "semantic.e2.parsedAstArtifact",
  source_spans: "semantic.e2.sourceSpans",
  formal_evidence_refs: "semantic.e3.formalEvidenceRefs",
  target_guards: "semantic.e3.targetGuards",
  broken_guards: "semantic.e3.brokenGuards",
  theory_adapter: "semantic.e3.theoryAdapter",
  operational_profile: "semantic.e3.operationalProfile",
  default_profile: "semantic.e3.defaultProfile",
  evidence_kind: "semantic.e3.evidenceKind",
  refutation_scope: "semantic.e3.refutationScope",
  witness_summary: "semantic.e3.witnessSummary",
  supports: "semantic.e3.supports",
  receipt_refs: "semantic.e3.receiptRefs",
  caveats: "semantic.e3.caveats",
  representation_core: "semantic.s3.representationCore",
  granularity: "semantic.e3.granularity",
  audience_kind: "semantic.e3.audienceKind",
  preferred_operators: "semantic.e3.preferredOperators",
  cost_notes: "semantic.e3.costNotes",
  task_context: "semantic.e3.taskContext",
  target_theory: "semantic.e3.targetTheory",
  directionality: "semantic.e3.directionality",
  required_guards: "semantic.e3.requiredGuards",
  inverse_guards: "semantic.e3.inverseGuards",
  assumption_map: "semantic.e3.assumptionMap",
  preserved_properties: "semantic.e3.preservedProperties",
  exceptions: "semantic.e3.exceptions",
  parent_scope: "semantic.e3.parentScope",
  local_references: "semantic.e3.localReferences",
  inference_refs: "semantic.e4.inferenceRefs",
  macro_refs: "semantic.e4.macroRefs",
  transport_ref: "semantic.e4.transportRef",
  aggregation: "semantic.e4.aggregation",
  level: "semantic.e4.level",
  premises: "semantic.e4.premises",
  conclusion: "semantic.e4.conclusion",
  macro_ref: "semantic.e4.macroRef",
  witness_transition: "semantic.e4.witnessTransition",
  expands_to: "semantic.e4.expandsTo",
  transport_tier: "semantic.e4.transportTier",
  source_representation: "semantic.e4.sourceRepresentation",
  target_representation: "semantic.e4.targetRepresentation",
  forward_map: "semantic.e4.forwardMap",
  reverse_map: "semantic.e4.reverseMap",
  source_schema: "semantic.e4.sourceSchema",
  target_schema: "semantic.e4.targetSchema",
  preconditions: "semantic.e4.preconditions",
  preserved_invariants: "semantic.e4.preservedInvariants",
  rebuild_evidence_refs: "semantic.e4.rebuildEvidenceRefs",
  reverse_evidence_refs: "semantic.e4.reverseEvidenceRefs",
  witness_transitions: "semantic.e4.witnessTransitions",
  extension_kind: "semantic.e4.extensionKind",
  scope: "semantic.e4.scope",
  contract: "semantic.e4.contract",
  expansion_refs: "semantic.e4.expansionRefs",
  trust_boundary_note: "semantic.e4.trustBoundaryNote",
  value_notes: "semantic.e4.valueNotes",
};

const knownFieldLabel = (key: string): string =>
  key in FIELD_LABEL_KEYS ? t(FIELD_LABEL_KEYS[key]) : key;

/** Returns a human-readable field label for a raw schema field or dotted path. */
export function fieldLabel(field: string): string {
  const base = field.replace(/\.text$/, "");
  const i18nKey = `review.amend.field.${base}`;
  if (hasMessage(i18nKey)) return t(i18nKey);
  if (field in FIELD_LABEL_KEYS) return t(FIELD_LABEL_KEYS[field]);
  if (base in FIELD_LABEL_KEYS) return t(FIELD_LABEL_KEYS[base]);
  const leaf = base.split(".").pop() ?? base;
  const leafKey = `review.amend.field.${leaf}`;
  if (hasMessage(leafKey)) return t(leafKey);
  if (leaf in FIELD_LABEL_KEYS) return t(FIELD_LABEL_KEYS[leaf]);
  return field;
}

function formatBinders(binders: Json[]): string {
  if (!binders.length) return "—";
  return binders
    .map((b) => {
      const role = BINDER_ROLE_LABELS[str(b.role) ?? ""] ?? str(b.role) ?? "";
      return `${str(b.name) ?? "?"} : ${str(b.type) ?? "?"}${role ? t("review.amend.reasonParen", { reason: role }) : ""}`;
    })
    .join(t("review.sep.semi"));
}

function formatDeclarationSummary(decl: Json): string {
  const parts: string[] = [];
  if (str(decl.declaration_kind)) parts.push(t("semantic.diff.declKind", { kind: declarationKindLabel(str(decl.declaration_kind)) }));
  const binders = arr(decl.binders);
  if (binders.length) parts.push(t("semantic.diff.vars", { vars: formatBinders(binders) }));
  const assumptions = arr(decl.assumptions).map((a) => str(a.text)).filter(Boolean);
  if (assumptions.length) parts.push(t("semantic.diff.assumptions", { items: assumptions.join(t("review.sep.semi")) }));
  const stmt = (decl.statement ?? decl.definiens) as Json | undefined;
  if (stmt && str(stmt.text)) parts.push(t("semantic.diff.coreFormula", { text: str(stmt.text)! }));
  const branches = arr(decl.branches);
  if (branches.length) parts.push(t("semantic.s2.branchCount", { count: branches.length }));
  const exclusions = arr(decl.exclusions);
  if (exclusions.length) parts.push(t("semantic.s2.exclusionCount", { count: exclusions.length }));
  return parts.join(" | ") || "-";
}

function formatProblemSchemaSummary(ps: Json): string {
  const parts: string[] = [];
  const params = arr(ps.parameters);
  if (params.length) parts.push(t("semantic.diff.params", { params: formatBinders(params) }));
  const task = ps.task as Json | undefined;
  if (task && str(task.text)) parts.push(t("semantic.reviewCard.task", { text: str(task.text)! }));
  const branches = arr(ps.branches);
  if (branches.length) parts.push(t("semantic.s2.branchCount", { count: branches.length }));
  const exclusions = arr(ps.exclusions);
  if (exclusions.length) parts.push(t("semantic.s2.exclusionCount", { count: exclusions.length }));
  return parts.join(" | ") || "-";
}

export function formatTermIndexEntry(entry: Json): string {
  const src = str(entry.source) ?? "?";
  const dst = str(entry.target) ?? "?";
  const shift = typeof entry.index_shift === "number" ? entry.index_shift : 0;
  const valid = str(entry.valid_for) ? t("semantic.diff.validFor", { range: str(entry.valid_for)! }) : "";
  const note = str(entry.note) ? ` · ${str(entry.note)}` : "";
  if (shift === 0) {
    return t("semantic.diff.termAlignZero", { src, dst, valid, note });
  }
  const signed = shift > 0 ? `+${shift}` : String(shift);
  return t("semantic.diff.termAlignShift", { src, dst, shift: signed, valid, note });
}

function formatFieldValue(
  key: string,
  value: unknown,
  resolveTitle: (ref: string | null) => string,
): string {
  if (value === undefined || value === null) return t("semantic.diff.empty");
  if (typeof value === "string") {
    if (key === "semantic_kind") return semanticKindLabel(value);
    if (key === "relation") return relationLabel(value);
    if (key === "failure_mode") return failureModeLabel(value);
    if (["home_theory", "source", "target", "target_context", "attached_to", "anchor_unit", "parent", "parent_scope", "represented_object", "dialect_scope", "representation", "representation_core", "default_profile", "theory_adapter", "operational_profile", "target_theory", "conclusion", "macro_ref", "witness_transition", "source_representation", "target_representation", "declaration", "method_pattern"].includes(key)) {
      return resolveTitle(value);
    }
    return value.trim() || t("semantic.diff.empty");
  }
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  if (Array.isArray(value)) {
    if (value.length === 0) return t("semantic.diff.none");
    if (key === "preferred_labels") {
      return arr(value).map((l) => `${str(l.label) ?? ""}${t("review.amend.reasonParen", { reason: str(l.lang) ?? "?" })}`).join(" / ");
    }
    if (key === "aliases") {
      return value.map(str).filter(Boolean).join(t("review.sep.list"));
    }
    if (key === "conventions") {
      return arr(value).map((c) => str(c.text) ?? "").filter(Boolean).join(t("review.sep.semi")) || t("semantic.diff.conventionCount", { count: value.length });
    }
    if (key === "parameter_map") {
      return arr(value).map((p) => str(p.map) ?? `${str(p.source) ?? "?"} ↔ ${str(p.target) ?? "?"}`).join(t("review.sep.semi"));
    }
    if (key === "term_index_map") {
      return arr(value).map(formatTermIndexEntry).join(t("review.sep.semi"));
    }
    if (key === "lost_information") {
      return arr(value).map((l) => `${str(l.short) ?? ""}${l.direction ? t("review.amend.reasonParen", { reason: lostDirectionLabel(str(l.direction)) }) : ""}`).join(t("review.sep.semi"));
    }
    if (key === "required_assumptions") {
      return arr(value).map((a) => str(a.text) ?? "").filter(Boolean).join(t("review.sep.semi"));
    }
    if (key === "evidence_spans") return t("semantic.diff.spanCount", { count: value.length });
    if (key === "paid_by") return arr(value).map((r) => resolveTitle(str(r.ref))).join(t("review.sep.list"));
    if (
      key === "uses_entities" ||
      key === "method_patterns_used" ||
      key === "instance_refs" ||
      key === "uses_representations" ||
      key === "transition_refs" ||
      key === "terminal_state_refs" ||
      key === "goals" ||
      key === "input_states" ||
      key === "output_states" ||
      key === "evidence_refs" ||
      key === "formal_evidence_refs" ||
      key === "inference_refs" ||
      key === "macro_refs" ||
      key === "premises" ||
      key === "expands_to" ||
      key === "rebuild_evidence_refs" ||
      key === "reverse_evidence_refs" ||
      key === "witness_transitions" ||
      key === "supports"
    ) {
      return value.map(str).filter(Boolean).map((id) => resolveTitle(id!)).join(" / ");
    }
    if (key === "used_assumptions" || key === "discharges_assumptions" || key === "discharged_assumptions") {
      return arr(value).map((r) => `${resolveTitle(str(r.proof_context))}#asm/${str(r.assumption_id) ?? "?"}`).join(" | ");
    }
    if (key === "instantiations") {
      return arr(value).map((i) => `${str(i.binder) ?? "?"} := ${str(i.value_expr) ?? "?"}`).join(" | ");
    }
    if (key === "outline_steps" || key === "skeleton_steps") {
      return arr(value).map((s) => `${str(s.label) ?? str(s.step_id) ?? "?"}: ${str((s.summary as Json | undefined)?.text) ?? ""}`).join(" | ");
    }
    if (key === "trigger_cues") {
      return arr(value).map((c) => str(c.text) ?? "").filter(Boolean).join(" | ");
    }
    if (key === "target_branches" || key === "target_guards" || key === "broken_guards" || key === "preferred_operators" || key === "preserved_properties" || key === "preserved_invariants") {
      return value.map(str).filter(Boolean).join(", ");
    }
    if (key === "caveats") return value.map(str).filter(Boolean).join(t("review.sep.semi"));
    if (key === "local_symbols") {
      return arr(value).map((s) => `${str(s.symbol) ?? "?"}: ${str(s.meaning) ?? ""}`).join(" | ");
    }
    if (key === "exclusions") {
      return arr(value).map((ex) => {
        const c = ex.case as Json | undefined;
        return `${str(c?.text) ?? ""} (${str(ex.reason) ?? ""})`;
      }).join(" | ");
    }
    if (key === "operations") {
      return arr(value).map((op) => {
        const sig = op.signature as Json | undefined;
        return `${str(op.name) ?? "?"}: ${str(sig?.text) ?? ""}`;
      }).join(" | ");
    }
    if (key === "invariants_and_domain" || key === "index_and_domain_adaptations") {
      return arr(value).map((item) => str(item.text) ?? "").filter(Boolean).join(" | ");
    }
    if (key === "symbol_map") {
      return arr(value).map((entry) => {
        const dst = entry.target_expr as Json | undefined;
        return `${str(entry.local_symbol) ?? str(entry.source_symbol) ?? "?"} -> ${str(dst?.text) ?? "?"}`;
      }).join(" | ");
    }
    return value.map((v) => formatFieldValue("", v, resolveTitle)).join(t("review.sep.list"));
  }
  if (typeof value === "object") {
    const obj = value as Json;
    if (key === "source" && typeof obj.dialect_scope === "string") {
      return formatAlignmentSource(obj, resolveTitle);
    }
    if (key === "carrier") return str(obj.text) ?? "—";
    if (key === "mathlib_baseline") {
      if (!str(obj.decl)) return str(obj.note) ?? t("semantic.diff.noBaselineName");
      return `${str(obj.decl)}${t("review.amend.reasonParen", { reason: baselineStatusLabel(str(obj.status)) })}${str(obj.note) ? ` · ${str(obj.note)}` : ""}`;
    }
    if (key === "declaration") return formatDeclarationSummary(obj);
    if (key === "problem_schema") return formatProblemSchemaSummary(obj);
    if (key === "mathematical_object") {
      const ct = (obj.canonical_type as Json | undefined)?.text;
      return str(ct) ?? "-";
    }
    if (key === "proof") {
      return [str(obj.proof_strategy_kind), str(obj.target_declaration) ? resolveTitle(str(obj.target_declaration)) : null].filter(Boolean).join(" | ") || "-";
    }
    if (key === "method_pattern") {
      const inp = str((obj.input_contract as Json | undefined)?.text);
      const count = Array.isArray(obj.instance_refs) ? t("semantic.e1.instanceCount", { count: obj.instance_refs.length }) : null;
      return [inp, count].filter(Boolean).join(" | ") || "-";
    }
    if (key === "source_context") {
      if (str(obj.dialect_scope)) return t("semantic.diff.scopeValue", { target: resolveTitle(str(obj.dialect_scope)) });
      return t("semantic.diff.unscopedValue", { reason: str(obj.reason) ?? t("semantic.diff.noReason") });
    }
  }
  return texToPlain(String(value));
}

/** 计算 `edit` 提案相对基准 payload 的逐字段差异。 */
export function computeSemanticEditDiff(
  kind: string,
  basePayload: Json | null | undefined,
  changes: Json | null | undefined,
  resolveTitle: (ref: string | null) => string,
): SemanticFieldDiff[] {
  if (!changes) return [];
  const diffs: SemanticFieldDiff[] = [];
  for (const [field, raw] of Object.entries(changes)) {
    const unwrapped = unwrapFieldChange(raw);
    if (unwrapped.action === "unchanged") continue;
    const label =
      field === "status"
        ? kind === "debt" || kind === "Debt"
          ? t("semantic.field.debt_status")
          : t("semantic.field.align_status")
        : knownFieldLabel(field);
    const formatStatus = (v: unknown): string => {
      if (field === "status" && typeof v === "string") {
        return kind === "debt" || kind === "Debt" ? debtStatusLabel(v) : alignmentStatusLabel(v);
      }
      return formatFieldValue(field, v, resolveTitle);
    };
    const before = basePayload ? formatStatus(basePayload[field]) : t("semantic.diff.origValue");
    const after = unwrapped.action === "clear" ? t("semantic.diff.clearedValue") : formatStatus(unwrapped.value);
    if (before === after) continue;
    const plainBefore = texToPlain(before).replace(/[{}]/g, "");
    const plainAfter = texToPlain(after).replace(/[{}]/g, "");
    diffs.push({
      field,
      fieldLabel: label,
      before,
      after,
      plainSummary: basePayload
        ? t("semantic.diff.changedLine", { label, before: plainBefore, after: plainAfter })
        : t("semantic.diff.setLine", { label, after: plainAfter }),
    });
  }
  return diffs;
}

/** 计算两个完整 payload 之间的字段差异（用于 Inspector 中暂存对象对比已接受旧版本）。 */
export function computePayloadRevisionDiff(
  kind: string,
  acceptedPayload: Json,
  stagedPayload: Json,
  resolveTitle: (ref: string | null) => string,
): SemanticFieldDiff[] {
  const keys = new Set([...Object.keys(acceptedPayload), ...Object.keys(stagedPayload)]);
  keys.delete("trust");
  keys.delete("reviewed");
  const syntheticChanges: Json = {};
  for (const key of keys) {
    if (JSON.stringify(acceptedPayload[key]) !== JSON.stringify(stagedPayload[key])) {
      syntheticChanges[key] =
        stagedPayload[key] === undefined ? { action: "clear" } : { action: "set", value: stagedPayload[key] };
    }
  }
  return computeSemanticEditDiff(kind, acceptedPayload, syntheticChanges, resolveTitle);
}

export interface SupersedesDiffSummary {
  fromVersion: number;
  toVersion: number;
  rationaleChanged: boolean;
  added: string[];
  removed: string[];
  modified: Array<{ localRef: string; title: string; summaries: string[] }>;
}

function objectDisplayName(obj: ProposedObject, resolveTitle: (ref: string | null) => string): string {
  const body = effectiveProposalPayload(obj);
  if (obj.kind === "semantic_entity" || obj.kind === "representation_core") return entityPlainLabel(body);
  if (obj.kind === "alignment") return alignmentPlainLabel(body);
  if (obj.kind === "representation_binding") return representationBindingPlainLabel(body);
  if (PROOF_LOCAL_PROPOSAL_KINDS.has(obj.kind)) return proofLocalPlainLabel(obj.kind, body);
  if (E3_PROPOSAL_KINDS.has(obj.kind)) return e3PlainLabel(obj.kind, body);
  if (E4_PROPOSAL_KINDS.has(obj.kind)) return e4PlainLabel(obj.kind, body);
  return str(body.display_title) ?? str(body.label) ?? str(body.obligation) ?? resolveTitle(obj.target_id ?? null) ?? obj.local_ref;
}

/** 计算同一 `change_set` 旧版本提案与当前版本提案之间的修订差异（`v(k-1) → v(k)`）。 */
export function computeSupersedesDiff(
  oldVersion: number,
  oldProposal: PendingChangeSet["proposal"] | undefined,
  current: PendingChangeSet,
  resolveTitle: (ref: string | null) => string,
): SupersedesDiffSummary | null {
  if (!oldProposal) return null;
  const oldObjs = new Map((oldProposal.proposed_objects ?? []).map((o) => [o.local_ref, o]));
  const curObjs = new Map((current.proposal.proposed_objects ?? []).map((o) => [o.local_ref, o]));
  const added: string[] = [];
  const removed: string[] = [];
  const modified: Array<{ localRef: string; title: string; summaries: string[] }> = [];

  for (const [ref, obj] of curObjs) {
    if (obj.kind === "source_span") continue;
    const prev = oldObjs.get(ref);
    if (!prev) {
      added.push(t("semantic.diff.quotedItem", {
        noun: semanticObjectNoun(obj.kind),
        name: texToPlain(objectDisplayName(obj, resolveTitle)).replace(/[{}]/g, ""),
      }));
      continue;
    }
    const prevBody = effectiveProposalPayload(prev);
    const curBody = effectiveProposalPayload(obj);
    if (prev.op !== obj.op) {
      modified.push({
        localRef: ref,
        title: texToPlain(objectDisplayName(obj, resolveTitle)).replace(/[{}]/g, ""),
        summaries: [t("semantic.diff.opChanged", { from: prev.op, to: obj.op })],
      });
      continue;
    }
    const diffs = computePayloadRevisionDiff(obj.kind, prevBody, curBody, resolveTitle);
    if (diffs.length > 0) {
      modified.push({
        localRef: ref,
        title: texToPlain(objectDisplayName(obj, resolveTitle)).replace(/[{}]/g, ""),
        summaries: diffs.map((d) => d.plainSummary),
      });
    }
  }
  for (const [ref, prev] of oldObjs) {
    if (prev.kind === "source_span" || curObjs.has(ref)) continue;
    removed.push(t("semantic.diff.quotedItem", {
      noun: semanticObjectNoun(prev.kind),
      name: texToPlain(objectDisplayName(prev, resolveTitle)).replace(/[{}]/g, ""),
    }));
  }
  const rationaleChanged = (oldProposal.rationale ?? "").trim() !== (current.proposal.rationale ?? "").trim();
  return {
    fromVersion: oldVersion,
    toVersion: current.version,
    rationaleChanged,
    added,
    removed,
    modified,
  };
}

// ------------------------------------------------ DOM Renderers (KaTeX)

export function renderMathNode(md: MarkdownRenderer, text: string, className = "semantic-math-block"): HTMLElement {
  const box = document.createElement("div");
  box.className = className;
  box.innerHTML = md.render(text);
  return box;
}

function kvRow(label: string, content: string | HTMLElement): HTMLElement {
  const row = textElement("div", "semantic-row", "");
  row.append(textElement("span", "semantic-term", label));
  if (typeof content === "string") row.append(textElement("span", "semantic-value", content));
  else row.append(content);
  return row;
}

/** 渲染字段级前后对比表（用于 `edit` 提案或 Inspector 暂存对比）。 */
export function renderFieldDiffTable(diffs: SemanticFieldDiff[], md: MarkdownRenderer, caption: string): HTMLElement {
  const section = textElement("section", "semantic-diff-section", "");
  section.append(textElement("h4", "semantic-diff-heading", caption));
  if (diffs.length === 0) {
    section.append(textElement("p", "semantic-muted", t("semantic.diff.noChanges")));
    return section;
  }
  const table = textElement("table", "semantic-table semantic-diff-table", "");
  const thead = document.createElement("thead");
  const headRow = document.createElement("tr");
  headRow.append(
    textElement("th", "", t("semantic.diff.colField")),
    textElement("th", "", t("semantic.diff.colBefore")),
    textElement("th", "", t("semantic.diff.colAfter")),
  );
  thead.append(headRow);
  const tbody = document.createElement("tbody");
  for (const diff of diffs) {
    const tr = document.createElement("tr");
    const tdBefore = document.createElement("td");
    tdBefore.className = "semantic-diff-before";
    tdBefore.append(renderMathNode(md, diff.before, "semantic-diff-cell"));
    const tdAfter = document.createElement("td");
    tdAfter.className = "semantic-diff-after";
    tdAfter.append(renderMathNode(md, diff.after, "semantic-diff-cell"));
    tr.append(textElement("td", "semantic-diff-field", diff.fieldLabel), tdBefore, tdAfter);
    tbody.append(tr);
  }
  table.append(thead, tbody);
  section.append(table);
  return section;
}

function partitionStatusLabel(status: string | null): string {
  const key = `semantic.s2.partition.${status ?? "unspecified"}`;
  return hasMessage(key) ? t(key) : (status ?? "—");
}

function exclusionKindLabel(kind: string | null): string {
  const key = `semantic.s2.exclusion.${kind ?? ""}`;
  return hasMessage(key) ? t(key) : (kind ?? "—");
}

function symbolRoleLabel(role: string | null): string {
  const key = `semantic.s3.symbolRole.${role ?? ""}`;
  return hasMessage(key) ? t(key) : (role ?? "—");
}

function renderSegmentedBodySections(
  md: MarkdownRenderer,
  body: Json,
  conclusionKey: "conclusion" | "task",
  container: HTMLElement,
): void {
  const guards = arr(body.guards);
  const guardLabelById = new Map<string, string>();
  for (const g of guards) {
    const gid = str(g.guard_id);
    const pred = g.predicate as Json | undefined;
    if (gid) guardLabelById.set(gid, str(g.label) ?? str(pred?.text) ?? gid);
  }
  const partition = body.guard_partition as Json | undefined;
  if (partition && str(partition.status)) {
    const partText = `${partitionStatusLabel(str(partition.status))}${str(partition.note) ? ` · ${str(partition.note)}` : ""}`;
    container.append(kvRow(t("semantic.s2.guardPartition"), renderMathNode(md, partText, "semantic-value semantic-markdown")));
  }
  if (guards.length > 0) {
    const ul = textElement("ul", "semantic-list semantic-guards-list", "");
    for (const g of guards) {
      const li = document.createElement("li");
      const head = str(g.label) ?? str(g.guard_id) ?? "guard";
      li.append(textElement("strong", "", `${head}: `));
      const pred = g.predicate as Json | undefined;
      if (pred && str(pred.text)) {
        li.append(renderMathNode(md, str(pred.text)!, "semantic-markdown"));
      }
      ul.append(li);
    }
    container.append(kvRow(t("semantic.s2.guardsHeading"), ul));
  }
  const branches = arr(body.branches);
  if (branches.length > 0) {
    const branchList = textElement("div", "semantic-branches-list", "");
    for (const b of branches) {
      const box = textElement("div", `semantic-branch-item${b.is_degenerate ? " is-degenerate" : ""}`, "");
      const header = textElement("div", "semantic-branch-header", "");
      header.append(
        textElement("strong", "", str(b.label) ?? str(b.branch_id) ?? "branch"),
        textElement(
          "small",
          "semantic-tag",
          b.is_degenerate ? t("semantic.s2.degenerateBadge") : t("semantic.s2.regularBadge"),
        ),
      );
      const guardIds = Array.isArray(b.guards) ? b.guards.map(str).filter((v): v is string => !!v) : [];
      if (guardIds.length > 0) {
        const gNames = guardIds.map((id) => guardLabelById.get(id) ?? id).join(", ");
        header.append(textElement("small", "semantic-muted", t("semantic.s2.branchGuards", { guards: gNames })));
      }
      box.append(header);
      const concl = b[conclusionKey] as Json | undefined;
      if (concl && str(concl.text)) {
        box.append(renderMathNode(md, str(concl.text)!, "semantic-statement-box semantic-markdown"));
      }
      branchList.append(box);
    }
    container.append(kvRow(t("semantic.s2.branchesHeading"), branchList));
  }
  const exclusions = arr(body.exclusions);
  if (exclusions.length > 0) {
    const ul = textElement("ul", "semantic-list semantic-exclusions-list", "");
    for (const ex of exclusions) {
      const li = document.createElement("li");
      li.append(textElement("small", "semantic-tag", exclusionKindLabel(str(ex.kind))));
      const caseObj = ex.case as Json | undefined;
      if (caseObj && str(caseObj.text)) {
        li.append(renderMathNode(md, str(caseObj.text)!, "semantic-markdown"));
      }
      if (str(ex.reason)) {
        li.append(renderMathNode(md, str(ex.reason)!, "semantic-muted semantic-markdown"));
      }
      ul.append(li);
    }
    container.append(kvRow(t("semantic.s2.exclusionsHeading"), ul));
  }
}

export function renderLocalSymbolsCard(md: MarkdownRenderer, symbols: Json[]): HTMLElement {
  const card = textElement("section", "semantic-card semantic-local-symbols-card", "");
  card.append(textElement("h4", "", t("semantic.s3.localSymbolsHeading")));
  const table = textElement("table", "semantic-table", "");
  for (const sym of symbols) {
    const tr = document.createElement("tr");
    const symCell = renderMathNode(md, `$${str(sym.symbol) ?? "?"}$`, "semantic-td-cell");
    if (str(sym.symbol_id)) {
      symCell.append(document.createTextNode(" "), textElement("small", "semantic-muted", `#${str(sym.symbol_id)}`));
    }
    const roleCell = textElement("td", "", symbolRoleLabel(str(sym.role)));
    const meaningCell = document.createElement("td");
    meaningCell.append(renderMathNode(md, str(sym.meaning) ?? "—", "semantic-markdown"));
    const dom = sym.domain as Json | undefined;
    if (dom && str(dom.text)) {
      meaningCell.append(renderMathNode(md, str(dom.text)!, "semantic-muted semantic-markdown"));
    }
    tr.append(symCell, roleCell, meaningCell);
    table.append(tr);
  }
  card.append(table);
  return card;
}

export function renderProofLocalCardBody(
  md: MarkdownRenderer,
  kind: string,
  p: Json,
  resolveTitle: (ref: string | null) => string,
  effectiveAssumptions?: Json[],
): HTMLElement {
  const wrap = textElement("div", "semantic-entity-body", "");
  const badges = textElement("div", "semantic-badges", "");
  if (kind === "proof_context" || kind === "proof_state") {
    badges.append(textElement("small", "semantic-tag", t("semantic.e2.immutableBadge")));
  }
  if (kind === "proof_state" || kind === "proof_transition") {
    badges.append(textElement("small", "semantic-tag", t("semantic.e2.unverifiedBadge")));
  }
  if (badges.childElementCount > 0) wrap.append(badges);

  if (kind === "proof_context") {
    if (str(p.parent_context)) wrap.append(kvRow(t("semantic.e2.parentContext"), resolveTitle(str(p.parent_context))));
    if (str(p.dialect_scope)) wrap.append(kvRow(t("semantic.s3.dialectScope"), resolveTitle(str(p.dialect_scope))));
    if (str(p.representation_binding)) wrap.append(kvRow(t("semantic.e2.representationBinding"), resolveTitle(str(p.representation_binding))));
    const locals = arr(p.introduced_locals);
    if (locals.length) {
      wrap.append(kvRow(t("semantic.e2.introducedLocals"), renderMathNode(md, formatBinders(locals), "semantic-value semantic-markdown")));
    }
    const renderAssumptions = (heading: string, list: Json[]) => {
      if (!list.length) return;
      const ul = textElement("ul", "semantic-list", "");
      for (const asm of list) {
        const li = document.createElement("li");
        const aid = str(asm.assumption_id) ?? "?";
        const expl = str(asm.explicitness);
        li.append(textElement("strong", "", expl && expl !== "explicit" ? `${aid} (${expl}): ` : `${aid}: `));
        const stmt = asm.surface_statement as Json | undefined;
        if (stmt && str(stmt.text)) li.append(renderMathNode(md, str(stmt.text)!, "semantic-markdown"));
        if (str(asm.expression)) li.append(textElement("small", "semantic-muted", ` → ${resolveTitle(str(asm.expression))}`));
        ul.append(li);
      }
      wrap.append(kvRow(heading, ul));
    };
    renderAssumptions(t("semantic.e2.introducedAssumptions"), arr(p.introduced_assumptions));
    const discharged = arr(p.discharged_assumptions);
    if (discharged.length) {
      wrap.append(kvRow(t("semantic.e2.dischargedAssumptions"), discharged.map((r) => `${resolveTitle(str(r.proof_context))}#asm/${str(r.assumption_id) ?? "?"}`).join(" / ")));
    }
    if (effectiveAssumptions && effectiveAssumptions.length) {
      renderAssumptions(t("semantic.e2.effectiveAssumptions"), effectiveAssumptions);
    }
    if (str(p.effective_context_hash)) {
      const h = str(p.effective_context_hash)!;
      wrap.append(kvRow(t("semantic.e2.effectiveContextHash"), h.length > 24 ? `${h.slice(0, 20)}…` : h));
    }
  } else if (kind === "proof_state") {
    const sk = str(p.state_kind) === "closed" ? "semantic.e2.state.closed" : "semantic.e2.state.open";
    wrap.append(kvRow(t("semantic.e2.stateKind"), t(sk)));
    if (str(p.context)) wrap.append(kvRow(t("semantic.e2.context"), resolveTitle(str(p.context))));
    const goals = Array.isArray(p.goals) ? p.goals.map(str).filter((v): v is string => !!v) : [];
    wrap.append(kvRow(t("semantic.e2.goals"), goals.length ? goals.map((id) => resolveTitle(id)).join(" / ") : "∅"));
    if (str(p.representation_binding)) wrap.append(kvRow(t("semantic.e2.representationBinding"), resolveTitle(str(p.representation_binding))));
    if (str(p.source_unit)) wrap.append(kvRow(t("semantic.e2.sourceUnit"), resolveTitle(str(p.source_unit))));
  } else if (kind === "proof_transition") {
    const tk = str(p.transition_kind) ?? "other";
    const tkey = `semantic.e2.transition.${tk}`;
    wrap.append(kvRow(t("semantic.e2.transitionKind"), hasMessage(tkey) ? t(tkey) : tk));
    if (str(p.operator_label)) wrap.append(kvRow(t("semantic.e2.operatorLabel"), str(p.operator_label)!));
    const ins = Array.isArray(p.input_states) ? p.input_states.map(str).filter((v): v is string => !!v) : [];
    const outs = Array.isArray(p.output_states) ? p.output_states.map(str).filter((v): v is string => !!v) : [];
    wrap.append(kvRow(t("semantic.e2.inputStates"), ins.map((id) => resolveTitle(id)).join(" / ") || "∅"));
    wrap.append(kvRow(t("semantic.e2.outputStates"), outs.map((id) => resolveTitle(id)).join(" / ") || "∅"));
    const used = arr(p.used_assumptions);
    if (used.length) wrap.append(kvRow(t("semantic.e2.usedAssumptions"), used.map((r) => `${resolveTitle(str(r.proof_context))}#asm/${str(r.assumption_id) ?? "?"}`).join(" / ")));
    const insts = arr(p.instantiations);
    if (insts.length) {
      wrap.append(kvRow(t("semantic.e2.instantiations"), insts.map((i) => `${str(i.binder) ?? "?"} := ${str(i.value_expr) ?? "?"}${str(i.note) ? ` (${str(i.note)})` : ""}`).join(" | ")));
    }
    const dis = arr(p.discharges_assumptions);
    if (dis.length) wrap.append(kvRow(t("semantic.e2.dischargesAssumptions"), dis.map((r) => `${resolveTitle(str(r.proof_context))}#asm/${str(r.assumption_id) ?? "?"}`).join(" / ")));
    const uses = Array.isArray(p.used_entities) ? p.used_entities.map(str).filter((v): v is string => !!v) : [];
    if (uses.length) wrap.append(kvRow(knownFieldLabel("uses_entities"), uses.map((id) => resolveTitle(id)).join(" / ")));
    if (str(p.source_unit)) wrap.append(kvRow(t("semantic.e2.sourceUnit"), resolveTitle(str(p.source_unit))));
    const tref = p.transport_ref as Json | undefined;
    if (tref && str(tref.transport)) {
      const dir = str(tref.direction) === "reverse" ? "reverse" : "forward";
      const rev = str(tref.reverse_transport) ? ` (rev: ${resolveTitle(str(tref.reverse_transport))})` : "";
      wrap.append(kvRow(t("semantic.e4.transportRef"), `${resolveTitle(str(tref.transport))} [${dir}]${rev}`));
    }
  } else if (kind === "expression_candidate") {
    const status = str(p.candidate_status) ?? "parsed";
    const skey = `semantic.e2.exprStatus.${status}`;
    wrap.append(kvRow(t("semantic.e2.candidateStatus"), hasMessage(skey) ? t(skey) : status));
    if (str(p.surface_latex)) {
      wrap.append(kvRow(t("semantic.e2.surfaceLatex"), renderMathNode(md, `$${str(p.surface_latex)!}$`, "semantic-statement-box semantic-markdown")));
    }
    if (str(p.dialect_scope)) wrap.append(kvRow(t("semantic.s3.dialectScope"), resolveTitle(str(p.dialect_scope))));
    if (str(p.proof_context)) wrap.append(kvRow(t("semantic.e2.context"), resolveTitle(str(p.proof_context))));
    const syms = Array.isArray(p.symbol_refs) ? p.symbol_refs.map(str).filter((v): v is string => !!v) : [];
    if (syms.length) wrap.append(kvRow(t("semantic.e2.symbolRefs"), syms.join(", ")));
  }
  if (str(p.plain_note)) {
    wrap.append(kvRow(t("semantic.s3.noteCol"), renderMathNode(md, str(p.plain_note)!, "semantic-value semantic-markdown")));
  }
  return wrap;
}

export function renderE3CardBody(
  md: MarkdownRenderer,
  kind: string,
  p: Json,
  resolveTitle: (ref: string | null) => string,
): HTMLElement {
  const wrap = textElement("div", "semantic-entity-body", "");
  const badges = textElement("div", "semantic-badges", "");
  const strList = (v: unknown): string[] =>
    Array.isArray(v) ? v.map(str).filter((x): x is string => !!x) : [];

  if (kind === "evidence") {
    const ek = str(p.evidence_kind) ?? "";
    const ekKey = `semantic.e3.evidenceKind.${ek}`;
    badges.append(textElement("small", "semantic-tag", hasMessage(ekKey) ? t(ekKey) : ek || t("semantic.kind.evidence")));
    const tag = str(p.verification_tag);
    if (tag) {
      const tagKey = `semantic.e3.tag.${tag}`;
      badges.append(textElement("small", "semantic-tag", hasMessage(tagKey) ? t(tagKey) : tag));
    }
    wrap.append(badges);
    if (str(p.summary)) {
      wrap.append(kvRow(t("semantic.e3.summary"), renderMathNode(md, str(p.summary)!, "semantic-value semantic-markdown")));
    }
    const supports = strList(p.supports);
    if (supports.length) wrap.append(kvRow(t("semantic.e3.supports"), supports.map(resolveTitle).join(" / ")));
    if (str(p.refutation_scope)) {
      const rs = str(p.refutation_scope)!;
      const rsKey = `semantic.e3.refutationScope.${rs}`;
      wrap.append(kvRow(t("semantic.e3.refutationScope"), hasMessage(rsKey) ? t(rsKey) : rs));
    }
    const broken = strList(p.broken_guards);
    if (broken.length) wrap.append(kvRow(t("semantic.e3.brokenGuards"), broken.join(", ")));
    const ws = p.witness_summary as Json | undefined;
    if (ws && typeof ws === "object") {
      const box = textElement("div", "semantic-context-box", "");
      const asgn = ws.assignment && typeof ws.assignment === "object" ? (ws.assignment as Json) : {};
      const pairs = Object.entries(asgn).map(([k, v]) => `${k} = ${String(v)}`);
      if (pairs.length) box.append(kvRow(t("semantic.e3.assignment"), pairs.join(", ")));
      if (str(ws.expected_if_valid)) box.append(kvRow(t("semantic.e3.expectedIfValid"), str(ws.expected_if_valid)!));
      if (str(ws.actual)) box.append(kvRow(t("semantic.e3.actual"), str(ws.actual)!));
      wrap.append(kvRow(t("semantic.e3.witnessSummary"), box));
    }
    const receipts = arr(p.receipt_refs);
    if (receipts.length) {
      wrap.append(
        kvRow(
          t("semantic.e3.receiptRefs"),
          receipts.map((r) => `${str(r.kind) ?? "?"}: ${str(r.id) ?? "?"}${str(r.profile_id) ? ` (${str(r.profile_id)})` : ""}`).join(" / "),
        ),
      );
    }
    const caveats = strList(p.caveats);
    if (caveats.length) wrap.append(kvRow(t("semantic.e3.caveats"), caveats.join(t("review.sep.semi"))));
    return wrap;
  }

  if (kind === "operational_profile") {
    if (str(p.granularity)) badges.append(textElement("small", "semantic-tag", str(p.granularity)!));
    if (str(p.audience_kind)) badges.append(textElement("small", "semantic-tag", str(p.audience_kind)!));
    if (badges.childElementCount > 0) wrap.append(badges);
    if (str(p.representation_core)) wrap.append(kvRow(t("semantic.s3.representationCore"), resolveTitle(str(p.representation_core))));
    if (str(p.description)) wrap.append(kvRow(knownFieldLabel("description"), renderMathNode(md, str(p.description)!, "semantic-value semantic-markdown")));
    const ops = strList(p.preferred_operators);
    if (ops.length) wrap.append(kvRow(t("semantic.e3.preferredOperators"), ops.join(", ")));
    if (str(p.cost_notes)) wrap.append(kvRow(t("semantic.e3.costNotes"), renderMathNode(md, str(p.cost_notes)!, "semantic-value semantic-markdown")));
    if (str(p.task_context)) wrap.append(kvRow(t("semantic.e3.taskContext"), str(p.task_context)!));
    return wrap;
  }

  if (kind === "theory_adapter") {
    const dir = str(p.directionality) ?? "";
    const dKey = `semantic.e3.directionality.${dir}`;
    if (dir) badges.append(textElement("small", "semantic-tag", hasMessage(dKey) ? t(dKey) : dir));
    if (badges.childElementCount > 0) wrap.append(badges);
    if (str(p.source)) wrap.append(kvRow(t("semantic.e3.source"), resolveTitle(str(p.source))));
    if (str(p.target_theory)) wrap.append(kvRow(t("semantic.e3.targetTheory"), resolveTitle(str(p.target_theory))));
    const syms = arr(p.symbol_map).map((e) => ({
      local_symbol: e.source_symbol,
      symbol_id: e.source_symbol_id,
      target_expr: e.target_expr,
      note: e.note,
    }));
    if (syms.length) wrap.append(renderSymbolMapTable(md, syms));
    const asms = arr(p.assumption_map);
    if (asms.length) {
      const ul = textElement("ul", "semantic-list", "");
      for (const a of asms) {
        const sc = str(a.strength_change) ? ` [${str(a.strength_change)}]` : "";
        ul.append(textElement("li", "", `${str(a.source_assumption) ?? "?"} → ${str(a.target_assumption) ?? "?"}${sc}${str(a.note) ? ` · ${str(a.note)}` : ""}`));
      }
      wrap.append(kvRow(t("semantic.e3.assumptionMap"), ul));
    }
    const renderGuards = (label: string, guards: Json[]) => {
      if (!guards.length) return;
      const ul = textElement("ul", "semantic-list", "");
      for (const g of guards) {
        const pred = g.predicate as Json | undefined;
        ul.append(textElement("li", "", `${str(g.label) ?? str(g.guard_id) ?? "?"}${str(g.guard_id) ? ` (#${str(g.guard_id)})` : ""}${str(pred?.text) ? `: ${str(pred?.text)}` : ""}`));
      }
      wrap.append(kvRow(label, ul));
    };
    renderGuards(t("semantic.e3.requiredGuards"), arr(p.required_guards));
    renderGuards(t("semantic.e3.inverseGuards"), arr(p.inverse_guards));
    const preserved = strList(p.preserved_properties);
    if (preserved.length) wrap.append(kvRow(t("semantic.e3.preservedProperties"), preserved.join(", ")));
    const lost = arr(p.lost_information);
    if (lost.length) {
      const ul = textElement("ul", "semantic-list", "");
      for (const l of lost) {
        const li = document.createElement("li");
        li.append(textElement("strong", "", `${str(l.short) ?? ""}${l.direction ? ` · ${lostDirectionLabel(str(l.direction))}` : ""}`));
        if (str(l.claim)) li.append(renderMathNode(md, str(l.claim)!, "semantic-markdown"));
        ul.append(li);
      }
      wrap.append(kvRow(knownFieldLabel("lost_information"), ul));
    }
    const excs = arr(p.exceptions);
    if (excs.length) {
      const ul = textElement("ul", "semantic-list", "");
      for (const ex of excs) {
        const c = ex.case as Json | undefined;
        ul.append(textElement("li", "", `${str(c?.text) ?? "?"} — ${str(ex.reason) ?? ""}`));
      }
      wrap.append(kvRow(t("semantic.e3.exceptions"), ul));
    }
    const evRefs = strList(p.evidence_refs);
    if (evRefs.length) wrap.append(kvRow(t("semantic.e2.evidenceRefs"), evRefs.map(resolveTitle).join(" / ")));
    if (str(p.plain_note)) {
      wrap.append(kvRow(t("semantic.s3.noteCol"), renderMathNode(md, str(p.plain_note)!, "semantic-value semantic-markdown")));
    }
  }
  return wrap;
}

export function renderE4CardBody(
  md: MarkdownRenderer,
  kind: string,
  p: Json,
  resolveTitle: (ref: string | null) => string,
  reuseSites?: string[],
): HTMLElement {
  const wrap = textElement("div", "semantic-entity-body", "");
  const badges = textElement("div", "semantic-badges", "");
  const strList = (v: unknown): string[] =>
    Array.isArray(v) ? v.map(str).filter((x): x is string => !!x) : [];

  if (kind === "inference") {
    badges.append(textElement("small", "semantic-tag", "AND"));
    const lvl = str(p.level) ?? "tactic_level";
    const lvlKey = `semantic.e4.level.${lvl}`;
    badges.append(textElement("small", "semantic-tag", hasMessage(lvlKey) ? t(lvlKey) : lvl));
    const cert = str(p.certification_status) ?? "candidate";
    const certKey = `semantic.e4.cert.${cert}`;
    badges.append(textElement("small", "semantic-tag", hasMessage(certKey) ? t(certKey) : cert));
    wrap.append(badges);
    wrap.append(textElement("p", "semantic-muted", t("semantic.e4.directionHint")));
    if (str(p.representation)) wrap.append(kvRow(t("semantic.s3.representationCore"), resolveTitle(str(p.representation))));
    const premises = strList(p.premises);
    wrap.append(kvRow(t("semantic.e4.premises"), premises.length ? premises.map(resolveTitle).join(" ∧ ") : "⊤ (∅)"));
    if (str(p.conclusion)) wrap.append(kvRow(t("semantic.e4.conclusion"), resolveTitle(str(p.conclusion))));
    if (str(p.operator_label)) wrap.append(kvRow(t("semantic.e2.operatorLabel"), str(p.operator_label)!));
    if (str(p.macro_ref)) wrap.append(kvRow(t("semantic.e4.macroRef"), resolveTitle(str(p.macro_ref))));
    if (str(p.witness_transition)) wrap.append(kvRow(t("semantic.e4.witnessTransition"), resolveTitle(str(p.witness_transition))));
    const expands = strList(p.expands_to);
    if (expands.length) wrap.append(kvRow(t("semantic.e4.expandsTo"), expands.map(resolveTitle).join(" / ")));
    const evs = strList(p.evidence_refs);
    if (evs.length) wrap.append(kvRow(t("semantic.e2.evidenceRefs"), evs.map(resolveTitle).join(" / ")));
    if (str(p.plain_note)) wrap.append(kvRow(t("semantic.s3.noteCol"), renderMathNode(md, str(p.plain_note)!, "semantic-value semantic-markdown")));
    return wrap;
  }

  if (kind === "transport") {
    const tier = str(p.transport_tier) ?? "";
    const tierKey = `semantic.e4.tier.${tier}`;
    if (tier) badges.append(textElement("small", "semantic-tag", hasMessage(tierKey) ? t(tierKey) : tier));
    const ver = str(p.verification_status) ?? "unverified_candidate";
    const verKey = `semantic.e4.ver.${ver}`;
    badges.append(textElement("small", "semantic-tag", hasMessage(verKey) ? t(verKey) : ver));
    wrap.append(badges);
    const arrow = tier === "equivalence" ? "⇄" : tier === "heuristic_analogy" ? "⇢" : "→";
    if (str(p.source_representation) || str(p.target_representation)) {
      wrap.append(kvRow(t("semantic.s3.representationCore"), `${resolveTitle(str(p.source_representation))} ${arrow} ${resolveTitle(str(p.target_representation))}`));
    }
    const fwd = p.forward_map as Json | undefined;
    if (fwd && str(fwd.text)) wrap.append(kvRow(t("semantic.e4.forwardMap"), renderMathNode(md, str(fwd.text)!, "semantic-statement-box semantic-markdown")));
    const rev = p.reverse_map as Json | undefined;
    if (rev && str(rev.text)) wrap.append(kvRow(t("semantic.e4.reverseMap"), renderMathNode(md, str(rev.text)!, "semantic-statement-box semantic-markdown")));
    const guards = arr(p.preconditions);
    if (guards.length) {
      const ul = textElement("ul", "semantic-list", "");
      for (const g of guards) {
        const pred = g.predicate as Json | undefined;
        ul.append(textElement("li", "", `${str(g.label) ?? str(g.guard_id) ?? "?"}${str(g.guard_id) ? ` (#${str(g.guard_id)})` : ""}${str(pred?.text) ? `: ${str(pred?.text)}` : ""}`));
      }
      wrap.append(kvRow(t("semantic.e4.preconditions"), ul));
    }
    const invs = strList(p.preserved_invariants);
    if (invs.length) wrap.append(kvRow(t("semantic.e4.preservedInvariants"), invs.join(", ")));
    const lost = arr(p.lost_information);
    if (lost.length) {
      const ul = textElement("ul", "semantic-list", "");
      for (const l of lost) {
        const li = document.createElement("li");
        li.append(textElement("strong", "", `${str(l.short) ?? ""}${l.direction ? ` · ${lostDirectionLabel(str(l.direction))}` : ""}`));
        if (str(l.claim)) li.append(renderMathNode(md, str(l.claim)!, "semantic-markdown"));
        ul.append(li);
      }
      wrap.append(kvRow(knownFieldLabel("lost_information"), ul));
    }
    const excs = arr(p.exclusions);
    if (excs.length) {
      const ul = textElement("ul", "semantic-list", "");
      for (const ex of excs) {
        const c = ex.case as Json | undefined;
        const evs = strList(ex.evidence_refs);
        const suffix = evs.length ? ` [${evs.map(resolveTitle).join(", ")}]` : "";
        ul.append(textElement("li", "", `${str(c?.text) ?? "?"} — ${str(ex.reason) ?? ""}${suffix}`));
      }
      wrap.append(kvRow(t("semantic.s2.exclusionsHeading"), ul));
    }
    const rbEv = strList(p.rebuild_evidence_refs);
    if (rbEv.length) wrap.append(kvRow(t("semantic.e4.rebuildEvidenceRefs"), rbEv.map(resolveTitle).join(" / ")));
    const rvEv = strList(p.reverse_evidence_refs);
    if (rvEv.length) wrap.append(kvRow(t("semantic.e4.reverseEvidenceRefs"), rvEv.map(resolveTitle).join(" / ")));
    const wits = strList(p.witness_transitions);
    if (wits.length) wrap.append(kvRow(t("semantic.e4.witnessTransitions"), wits.map(resolveTitle).join(" / ")));
    if (str(p.plain_note)) wrap.append(kvRow(t("semantic.s3.noteCol"), renderMathNode(md, str(p.plain_note)!, "semantic-value semantic-markdown")));
    return wrap;
  }

  if (kind === "macro") {
    const ext = str(p.extension_kind) ?? "";
    const extKey = `semantic.e4.ext.${ext}`;
    if (ext) badges.append(textElement("small", "semantic-tag", hasMessage(extKey) ? t(extKey) : ext));
    if (str(p.scope)) badges.append(textElement("small", "semantic-tag", str(p.scope)!));
    const val = str(p.validity) ?? "unverified";
    const valKey = `semantic.e4.validity.${val}`;
    badges.append(textElement("small", "semantic-tag", hasMessage(valKey) ? t(valKey) : val));
    wrap.append(badges);
    const contract = p.contract as Json | undefined;
    if (contract && str(contract.text)) wrap.append(kvRow(t("semantic.e4.contract"), renderMathNode(md, str(contract.text)!, "semantic-statement-box semantic-markdown")));
    if (str(p.declaration)) wrap.append(kvRow(t("semantic.e4.declaration"), resolveTitle(str(p.declaration))));
    if (str(p.method_pattern)) wrap.append(kvRow(t("semantic.e4.methodPattern"), resolveTitle(str(p.method_pattern))));
    const exp = arr(p.expansion_refs);
    if (exp.length) {
      wrap.append(kvRow(t("semantic.e4.expansionRefs"), exp.map((e) => `${str(e.kind) ?? "?"}: ${resolveTitle(str(e.id))}`).join(" / ")));
    }
    if (str(p.trust_boundary_note)) wrap.append(kvRow(t("semantic.e4.trustBoundaryNote"), str(p.trust_boundary_note)!));
    const cues = arr(p.trigger_cues).map((c) => str(c.text)).filter((v): v is string => !!v);
    if (cues.length) wrap.append(kvRow(t("semantic.e1.triggerCues"), cues.join(" | ")));
    const vn = p.value_notes as Json | undefined;
    if (vn && typeof vn === "object") {
      const parts = [
        str(vn.compression_note) ? `${t("semantic.e4.compressionNote")}: ${str(vn.compression_note)}` : null,
        str(vn.transfer_note) ? `${t("semantic.e4.transferNote")}: ${str(vn.transfer_note)}` : null,
        str(vn.pedagogical_note) ? `${t("semantic.e4.pedagogicalNote")}: ${str(vn.pedagogical_note)}` : null,
      ].filter(Boolean);
      if (parts.length) wrap.append(kvRow(t("semantic.e4.valueNotes"), parts.join(" · ")));
    }
    const evs = strList(p.evidence_refs);
    if (evs.length) wrap.append(kvRow(t("semantic.e2.evidenceRefs"), evs.map(resolveTitle).join(" / ")));
    if (reuseSites && reuseSites.length) {
      wrap.append(kvRow(t("semantic.e4.reuseSites"), reuseSites.map(resolveTitle).join(" / ")));
    }
  }
  return wrap;
}

export function renderRepresentationCoreCardBody(
  md: MarkdownRenderer,
  p: Json,
  resolveTitle: (ref: string | null) => string,
): HTMLElement {
  const wrap = textElement("div", "semantic-entity-body", "");
  wrap.append(kvRow(knownFieldLabel("semantic_kind"), t("semantic.kind.representation_core")));
  const labels = arr(p.preferred_labels).map((l) => `${str(l.label) ?? ""} (${str(l.lang) ?? "?"})`);
  if (labels.length) wrap.append(kvRow(knownFieldLabel("preferred_labels"), labels.join(" / ")));
  const aliases = Array.isArray(p.aliases) ? p.aliases.map(str).filter((v): v is string => !!v) : [];
  if (aliases.length) wrap.append(kvRow(knownFieldLabel("aliases"), aliases.join(", ")));
  if (str(p.home_theory)) wrap.append(kvRow(knownFieldLabel("home_theory"), resolveTitle(str(p.home_theory))));
  if (str(p.represented_object)) wrap.append(kvRow(t("semantic.s3.representedObject"), resolveTitle(str(p.represented_object))));
  if (str(p.default_profile)) wrap.append(kvRow(t("semantic.e3.defaultProfile"), resolveTitle(str(p.default_profile))));
  if (str(p.description)) {
    wrap.append(kvRow(knownFieldLabel("description"), renderMathNode(md, str(p.description)!, "semantic-value semantic-markdown")));
  }
  const carrier = p.carrier as Json | undefined;
  if (carrier && str(carrier.text)) {
    const cNode = renderMathNode(md, str(carrier.text)!, "semantic-statement-box semantic-markdown");
    if (str(carrier.note)) cNode.append(textElement("small", "semantic-muted", str(carrier.note)!));
    wrap.append(kvRow(t("semantic.s3.carrier"), cNode));
  }
  const binders = arr(p.binders);
  if (binders.length) {
    wrap.append(kvRow(t("semantic.common.binders"), renderMathNode(md, formatBinders(binders), "semantic-value semantic-markdown")));
  }
  const ops = arr(p.operations);
  if (ops.length > 0) {
    const opsBox = textElement("section", "semantic-card", "");
    opsBox.append(textElement("h4", "", t("semantic.s3.operationsHeading")));
    const ul = textElement("ul", "semantic-list", "");
    for (const op of ops) {
      const li = document.createElement("li");
      li.append(textElement("strong", "", `${str(op.name) ?? "op"}: `));
      const sig = op.signature as Json | undefined;
      if (sig && str(sig.text)) li.append(renderMathNode(md, str(sig.text)!, "semantic-markdown"));
      if (str(op.note)) li.append(textElement("small", "semantic-muted", str(op.note)!));
      ul.append(li);
    }
    opsBox.append(ul);
    wrap.append(opsBox);
  }
  const invariants = arr(p.invariants_and_domain);
  if (invariants.length > 0) {
    const invBox = textElement("section", "semantic-card", "");
    invBox.append(textElement("h4", "", t("semantic.s3.invariantsHeading")));
    const ul = textElement("ul", "semantic-list", "");
    for (const inv of invariants) {
      if (!str(inv.text)) continue;
      const li = document.createElement("li");
      li.append(renderMathNode(md, str(inv.text)!, "semantic-markdown"));
      ul.append(li);
    }
    invBox.append(ul);
    wrap.append(invBox);
  }
  const baseline = p.mathlib_baseline as Json | null | undefined;
  if (baseline) {
    const bCard = textElement("section", "semantic-card semantic-baseline", "");
    bCard.append(textElement("h4", "", knownFieldLabel("mathlib_baseline")));
    if (!str(baseline.decl)) {
      bCard.append(textElement("p", "semantic-muted", str(baseline.note) ?? t("semantic.common.baselineNone")));
    } else {
      bCard.append(
        kvRow(t("semantic.common.baselineDecl"), str(baseline.decl)!),
        kvRow(t("semantic.common.baselineStatus"), baselineStatusLabel(str(baseline.status) ?? "unchecked")),
      );
      if (str(baseline.module)) bCard.append(kvRow(t("semantic.common.baselineModule"), str(baseline.module)!));
      if (str(baseline.note)) bCard.append(kvRow(t("semantic.common.baselineNote"), renderMathNode(md, str(baseline.note)!, "semantic-value semantic-markdown")));
    }
    wrap.append(bCard);
  }
  return wrap;
}

export function renderSymbolMapTable(md: MarkdownRenderer, entries: Json[]): HTMLElement {
  const table = textElement("table", "semantic-table", "");
  table.append(Object.assign(document.createElement("caption"), { textContent: t("semantic.s3.symbolMapHeading") }));
  const thead = document.createElement("thead");
  const hr = document.createElement("tr");
  hr.append(
    textElement("th", "", t("semantic.s3.localSymbolCol")),
    textElement("th", "", ""),
    textElement("th", "", t("semantic.s3.targetExprCol")),
    textElement("th", "", t("semantic.s3.noteCol")),
  );
  thead.append(hr);
  const tbody = document.createElement("tbody");
  for (const entry of entries) {
    const tr = document.createElement("tr");
    const dst = entry.target_expr as Json | undefined;
    const symCell = renderMathNode(md, `$${str(entry.local_symbol) ?? str(entry.source_symbol) ?? "?"}$`, "semantic-td-cell");
    const sid = str(entry.symbol_id) ?? str(entry.source_symbol_id);
    if (sid) symCell.append(document.createTextNode(" "), textElement("small", "semantic-muted", `#${sid}`));
    tr.append(
      symCell,
      textElement("td", "", "↦"),
      renderMathNode(md, str(dst?.text) ?? "—", "semantic-td-cell"),
      renderMathNode(md, str(entry.note) ?? "—", "semantic-td-cell"),
    );
    tbody.append(tr);
  }
  table.append(thead, tbody);
  return table;
}
export function renderSemanticEntityCardBody(
  md: MarkdownRenderer,
  p: Json,
  resolveTitle: (ref: string | null) => string,
): HTMLElement {
  const wrap = textElement("div", "semantic-entity-body", "");
  const kind = str(p.semantic_kind);
  wrap.append(kvRow(knownFieldLabel("semantic_kind"), semanticKindLabel(kind)));
  const labels = arr(p.preferred_labels).map((l) => `${str(l.label) ?? ""}${t("review.amend.reasonParen", { reason: str(l.lang) ?? "?" })}`);
  if (labels.length) wrap.append(kvRow(knownFieldLabel("preferred_labels"), labels.join(" / ")));
  const aliases = Array.isArray(p.aliases) ? p.aliases.map(str).filter((v): v is string => !!v) : [];
  if (aliases.length) wrap.append(kvRow(knownFieldLabel("aliases"), aliases.join(t("review.sep.list"))));
  if (str(p.home_theory)) wrap.append(kvRow(t("semantic.common.homeTheory"), resolveTitle(str(p.home_theory))));
  if (str(p.description)) {
    wrap.append(kvRow(knownFieldLabel("description"), renderMathNode(md, str(p.description)!, "semantic-value semantic-markdown")));
  }

  const decl = p.declaration as Json | null | undefined;
  if (decl) {
    const declBox = textElement("section", "semantic-card semantic-declaration-card", "");
    declBox.append(
      textElement("h4", "", t("semantic.panel.declHeading", { kind: declarationKindLabel(str(decl.declaration_kind)) })),
    );
    const binders = arr(decl.binders);
    if (binders.length) {
      declBox.append(kvRow(t("semantic.common.binders"), renderMathNode(md, formatBinders(binders), "semantic-value semantic-markdown")));
    }
    const assumptions = arr(decl.assumptions);
    if (assumptions.length) {
      const ul = textElement("ul", "semantic-list", "");
      for (const a of assumptions) {
        if (!str(a.text)) continue;
        const li = document.createElement("li");
        li.append(renderMathNode(md, str(a.text)!, "semantic-markdown"));
        if (str(a.note)) li.append(textElement("small", "semantic-muted", t("semantic.panel.notePrefix", { note: str(a.note)! })));
        ul.append(li);
      }
      declBox.append(kvRow(t("semantic.panel.assumptions"), ul));
    }
    const stmt = decl.statement as Json | undefined;
    if (stmt && str(stmt.text)) {
      declBox.append(kvRow(t("semantic.panel.statement"), renderMathNode(md, str(stmt.text)!, "semantic-statement-box semantic-markdown")));
    }
    const defn = decl.definiens as Json | undefined;
    if (defn && str(defn.text)) {
      declBox.append(kvRow(t("semantic.panel.definiens"), renderMathNode(md, str(defn.text)!, "semantic-statement-box semantic-markdown")));
    }
    renderSegmentedBodySections(md, decl, "conclusion", declBox);
    if (str(decl.concept)) {
      declBox.append(kvRow(t("semantic.panel.definedConcept"), resolveTitle(str(decl.concept))));
    }
    const uses = Array.isArray(decl.uses_entities) ? decl.uses_entities.map(str).filter((v): v is string => !!v) : [];
    if (uses.length) {
      declBox.append(kvRow(t("semantic.panel.depEntities"), uses.map((id) => resolveTitle(id)).join(t("review.sep.list"))));
    }
    wrap.append(declBox);
  }

  const schema = p.problem_schema as Json | null | undefined;
  if (schema) {
    const schemaBox = textElement("section", "semantic-card semantic-declaration-card", "");
    schemaBox.append(textElement("h4", "", t("semantic.panel.schemaHeading")));
    const params = arr(schema.parameters);
    if (params.length) {
      schemaBox.append(kvRow(t("semantic.panel.schemaParams"), renderMathNode(md, formatBinders(params), "semantic-value semantic-markdown")));
    }
    const assumptions = arr(schema.assumptions);
    if (assumptions.length) {
      const ul = textElement("ul", "semantic-list", "");
      for (const a of assumptions) {
        if (str(a.text)) {
          const li = document.createElement("li");
          li.append(renderMathNode(md, str(a.text)!, "semantic-markdown"));
          ul.append(li);
        }
      }
      schemaBox.append(kvRow(t("semantic.panel.schemaAssumptions"), ul));
    }
    const task = schema.task as Json | undefined;
    if (task && str(task.text)) {
      schemaBox.append(kvRow(t("semantic.panel.schemaTask"), renderMathNode(md, str(task.text)!, "semantic-statement-box semantic-markdown")));
    }
    renderSegmentedBodySections(md, schema, "task", schemaBox);
    const uses = Array.isArray(schema.uses_entities) ? schema.uses_entities.map(str).filter((v): v is string => !!v) : [];
    if (uses.length) {
      schemaBox.append(kvRow(t("semantic.panel.schemaEntities"), uses.map((id) => resolveTitle(id)).join(t("review.sep.list"))));
    }
    wrap.append(schemaBox);
  }

  const mathObj = p.mathematical_object as Json | null | undefined;
  if (mathObj) {
    const objBox = textElement("section", "semantic-card semantic-declaration-card", "");
    objBox.append(textElement("h4", "", t("semantic.e1.objectHeading")));
    const params = arr(mathObj.parameters);
    if (params.length) {
      objBox.append(kvRow(t("semantic.common.binders"), renderMathNode(md, formatBinders(params), "semantic-value semantic-markdown")));
    }
    const ct = mathObj.canonical_type as Json | undefined;
    if (ct && str(ct.text)) {
      objBox.append(kvRow(t("semantic.e1.canonicalType"), renderMathNode(md, str(ct.text)!, "semantic-statement-box semantic-markdown")));
    }
    if (str(mathObj.concept)) {
      objBox.append(kvRow(semanticKindLabel("concept"), resolveTitle(str(mathObj.concept))));
    }
    if (str(mathObj.defining_declaration)) {
      objBox.append(kvRow(t("semantic.e1.definingDeclaration"), resolveTitle(str(mathObj.defining_declaration))));
    }
    const props = arr(mathObj.defining_properties);
    if (props.length) {
      const ul = textElement("ul", "semantic-list", "");
      for (const prop of props) {
        if (!str(prop.text)) continue;
        const li = document.createElement("li");
        li.append(renderMathNode(md, str(prop.text)!, "semantic-markdown"));
        ul.append(li);
      }
      objBox.append(kvRow(t("semantic.e1.definingProperties"), ul));
    }
    renderSegmentedBodySections(md, mathObj, "conclusion", objBox);
    const uses = Array.isArray(mathObj.uses_entities) ? mathObj.uses_entities.map(str).filter((v): v is string => !!v) : [];
    if (uses.length) objBox.append(kvRow(knownFieldLabel("uses_entities"), uses.map((id) => resolveTitle(id)).join(" / ")));
    wrap.append(objBox);
  }

  const proof = p.proof as Json | null | undefined;
  if (proof) {
    const proofBox = textElement("section", "semantic-card semantic-declaration-card", "");
    const header = textElement("h4", "", t("semantic.e1.proofHeading"));
    const comp = str(p.structural_completeness) ?? "outline_only";
    const ckey = `semantic.e2.completeness.${comp}`;
    header.append(document.createTextNode(" "), textElement("small", "semantic-tag", hasMessage(ckey) ? t(ckey) : comp));
    proofBox.append(header);
    if (str(proof.target_declaration)) {
      proofBox.append(kvRow(t("semantic.e1.targetDeclaration"), resolveTitle(str(proof.target_declaration))));
    }
    const strategy = str(proof.proof_strategy_kind);
    if (strategy) {
      const skey = `semantic.e1.strategy.${strategy}`;
      proofBox.append(kvRow(t("semantic.e1.strategyKind"), hasMessage(skey) ? t(skey) : strategy));
    }
    const reqs = arr(proof.required_assumptions);
    if (reqs.length) {
      const ul = textElement("ul", "semantic-list", "");
      for (const req of reqs) {
        if (!str(req.text)) continue;
        const li = document.createElement("li");
        li.append(renderMathNode(md, str(req.text)!, "semantic-markdown"));
        ul.append(li);
      }
      proofBox.append(kvRow(knownFieldLabel("required_assumptions"), ul));
    }
    const steps = arr(proof.outline_steps);
    if (steps.length) {
      const ol = textElement("ol", "semantic-list", "");
      for (const step of steps) {
        const li = document.createElement("li");
        const label = str(step.label) ?? str(step.step_id) ?? "?";
        li.append(textElement("strong", "", `${label}: `));
        const summary = step.summary as Json | undefined;
        if (summary && str(summary.text)) li.append(renderMathNode(md, str(summary.text)!, "semantic-markdown"));
        ol.append(li);
      }
      proofBox.append(kvRow(t("semantic.e1.outlineSteps"), ol));
    }
    const methods = Array.isArray(proof.method_patterns_used) ? proof.method_patterns_used.map(str).filter((v): v is string => !!v) : [];
    if (methods.length) proofBox.append(kvRow(t("semantic.e1.methodPatternsUsed"), methods.map((id) => resolveTitle(id)).join(" / ")));
    if (str(proof.root_state)) {
      proofBox.append(kvRow(t("semantic.e2.rootState"), resolveTitle(str(proof.root_state))));
    }
    const transitions = Array.isArray(proof.transition_refs) ? proof.transition_refs.map(str).filter((v): v is string => !!v) : [];
    if (transitions.length) {
      proofBox.append(kvRow(t("semantic.e2.transitionRefs"), transitions.map((id) => resolveTitle(id)).join(" -> ")));
    }
    const terminals = Array.isArray(proof.terminal_state_refs) ? proof.terminal_state_refs.map(str).filter((v): v is string => !!v) : [];
    if (terminals.length) {
      proofBox.append(kvRow(t("semantic.e2.terminalStateRefs"), terminals.map((id) => resolveTitle(id)).join(" / ")));
    }
    const formalEv = Array.isArray(proof.formal_evidence_refs) ? proof.formal_evidence_refs.map(str).filter((v): v is string => !!v) : [];
    if (formalEv.length) {
      proofBox.append(kvRow(t("semantic.e3.formalEvidenceRefs"), formalEv.map((id) => resolveTitle(id)).join(" / ")));
    }
    const proofInfs = Array.isArray(proof.inference_refs) ? proof.inference_refs.map(str).filter((v): v is string => !!v) : [];
    if (proofInfs.length) {
      proofBox.append(kvRow(t("semantic.e4.inferenceRefs"), proofInfs.map((id) => resolveTitle(id)).join(" / ")));
    }
    const uses = Array.isArray(proof.uses_entities) ? proof.uses_entities.map(str).filter((v): v is string => !!v) : [];
    if (uses.length) proofBox.append(kvRow(knownFieldLabel("uses_entities"), uses.map((id) => resolveTitle(id)).join(" / ")));
    wrap.append(proofBox);
  }

  const method = p.method_pattern as Json | null | undefined;
  if (method) {
    const methodBox = textElement("section", "semantic-card semantic-declaration-card", "");
    const header = textElement("h4", "", t("semantic.e1.methodHeading"));
    const promo = str(p.promotion_status) ?? "candidate_single_instance";
    const pkey = `semantic.e1.promotion.${promo}`;
    header.append(document.createTextNode(" "), textElement("small", "semantic-tag", hasMessage(pkey) ? t(pkey) : promo));
    methodBox.append(header);
    const params = arr(method.parameters);
    if (params.length) {
      methodBox.append(kvRow(t("semantic.common.binders"), renderMathNode(md, formatBinders(params), "semantic-value semantic-markdown")));
    }
    const inp = method.input_contract as Json | undefined;
    if (inp && str(inp.text)) {
      methodBox.append(kvRow(t("semantic.e1.inputContract"), renderMathNode(md, str(inp.text)!, "semantic-statement-box semantic-markdown")));
    }
    const outp = method.output_contract as Json | undefined;
    if (outp && str(outp.text)) {
      methodBox.append(kvRow(t("semantic.e1.outputContract"), renderMathNode(md, str(outp.text)!, "semantic-statement-box semantic-markdown")));
    }
    renderSegmentedBodySections(md, { guards: method.applicability_guards, exclusions: method.exclusions }, "conclusion", methodBox);
    const steps = arr(method.skeleton_steps);
    if (steps.length) {
      const ol = textElement("ol", "semantic-list", "");
      for (const step of steps) {
        const li = document.createElement("li");
        const label = str(step.label) ?? str(step.step_id) ?? "?";
        li.append(textElement("strong", "", `${label}: `));
        const summary = step.summary as Json | undefined;
        if (summary && str(summary.text)) li.append(renderMathNode(md, str(summary.text)!, "semantic-markdown"));
        ol.append(li);
      }
      methodBox.append(kvRow(t("semantic.e1.skeletonSteps"), ol));
    }
    const cues = arr(method.trigger_cues);
    if (cues.length) {
      const ul = textElement("ul", "semantic-list", "");
      for (const cue of cues) {
        if (!str(cue.text)) continue;
        const li = document.createElement("li");
        li.append(renderMathNode(md, str(cue.text)!, "semantic-markdown"));
        ul.append(li);
      }
      methodBox.append(kvRow(t("semantic.e1.triggerCues"), ul));
    }
    const instances = Array.isArray(method.instance_refs) ? method.instance_refs.map(str).filter((v): v is string => !!v) : [];
    if (instances.length) methodBox.append(kvRow(t("semantic.e1.instanceRefs"), instances.map((id) => resolveTitle(id)).join(" / ")));
    const reps = Array.isArray(method.uses_representations) ? method.uses_representations.map(str).filter((v): v is string => !!v) : [];
    if (reps.length) methodBox.append(kvRow(t("semantic.e1.usesRepresentations"), reps.map((id) => resolveTitle(id)).join(" / ")));
    const macros = Array.isArray(method.macro_refs) ? method.macro_refs.map(str).filter((v): v is string => !!v) : [];
    if (macros.length) methodBox.append(kvRow(t("semantic.e4.macroRefs"), macros.map((id) => resolveTitle(id)).join(" / ")));
    const uses = Array.isArray(method.uses_entities) ? method.uses_entities.map(str).filter((v): v is string => !!v) : [];
    if (uses.length) methodBox.append(kvRow(knownFieldLabel("uses_entities"), uses.map((id) => resolveTitle(id)).join(" / ")));
    wrap.append(methodBox);
  }

  const conventions = arr(p.conventions);
  if (conventions.length) {
    const convBox = textElement("section", "semantic-card semantic-dialect-card", "");
    convBox.append(textElement("h4", "", t("semantic.panel.sharedConventions")));
    for (const conv of conventions) {
      const row = document.createElement("div");
      row.className = "semantic-convention";
      row.append(renderMathNode(md, str(conv.text) ?? "—", "semantic-markdown"));
      const tags: string[] = [];
      if (conv.explicitness === "explicit") tags.push(t("semantic.detail.explicitShort"));
      else if (conv.explicitness === "inherited") tags.push(t("semantic.detail.inheritedShort"));
      else if (conv.explicitness) tags.push(t("semantic.detail.inferred"));
      if (conv.basis === "mathlib") tags.push(t("semantic.detail.byMathlib"));
      if (tags.length) row.append(textElement("small", "semantic-tag", tags.join(" · ")));
      convBox.append(row);
    }
    wrap.append(convBox);
  }

  const baseline = p.mathlib_baseline as Json | null | undefined;
  if (baseline) {
    const bCard = textElement("section", "semantic-card semantic-baseline", "");
    bCard.append(textElement("h4", "", knownFieldLabel("mathlib_baseline")));
    if (!str(baseline.decl)) {
      bCard.append(textElement("p", "semantic-muted", str(baseline.note) ?? t("semantic.common.baselineNone")));
    } else {
      bCard.append(
        kvRow(t("semantic.common.baselineDecl"), str(baseline.decl)!),
        kvRow(t("semantic.common.baselineStatus"), baselineStatusLabel(str(baseline.status) ?? "unchecked")),
      );
      if (str(baseline.module)) bCard.append(kvRow(t("semantic.common.baselineModule"), str(baseline.module)!));
      if (str(baseline.relation_hint)) bCard.append(kvRow(t("semantic.panel.relationHint"), relationLabel(str(baseline.relation_hint))));
      if (str(baseline.note)) bCard.append(kvRow(t("semantic.common.baselineNote"), renderMathNode(md, str(baseline.note)!, "semantic-value semantic-markdown")));
    }
    wrap.append(bCard);
  }
  return wrap;
}

function lookupObjectInProposalOrBase(
  item: PendingChangeSet,
  rawRef: string | null,
): { kind: string; payload: Json } | null {
  if (!rawRef) return null;
  const local = rawRef.replace(/^\$new:/, "");
  const proposed = (item.proposal.proposed_objects ?? []).find((o) => o.local_ref === local);
  if (proposed) {
    const base = proposed.target_id ? item.baseObjects?.[proposed.target_id]?.payload ?? null : null;
    return { kind: proposed.kind, payload: effectiveProposalPayload(proposed, base) };
  }
  const baseObj = item.baseObjects?.[rawRef];
  if (baseObj) return { kind: baseObj.kind, payload: baseObj.payload };
  return null;
}

function resolveAnyRefTitle(item: PendingChangeSet, rawRef: string | null): string {
  if (!rawRef) return "—";
  const local = rawRef.replace(/^\$new:/, "");
  const proposed = (item.proposal.proposed_objects ?? []).find((o) => o.local_ref === local);
  if (proposed) {
    const base = proposed.target_id ? item.baseObjects?.[proposed.target_id]?.payload ?? null : null;
    const p = effectiveProposalPayload(proposed, base);
    if (proposed.kind === "semantic_entity" || proposed.kind === "representation_core") return entityPlainLabel(p);
    if (proposed.kind === "alignment") return alignmentPlainLabel(p);
    if (proposed.kind === "representation_binding") return representationBindingPlainLabel(p);
    if (PROOF_LOCAL_PROPOSAL_KINDS.has(proposed.kind)) return proofLocalPlainLabel(proposed.kind, p);
    if (E3_PROPOSAL_KINDS.has(proposed.kind)) return e3PlainLabel(proposed.kind, p);
    if (E4_PROPOSAL_KINDS.has(proposed.kind)) return e4PlainLabel(proposed.kind, p);
    return str(p.display_title) ?? str(p.label) ?? str(p.obligation) ?? item.targetTitles?.[proposed.target_id ?? ""] ?? local;
  }
  return item.targetTitles?.[rawRef] ?? (rawRef.length > 32 ? `${rawRef.slice(0, 24)}…` : rawRef);
}

/**
 * Claim-by-claim comparison: each claim (assumption, statement, guard, branch
 * conclusion, exclusion, convention) next to the source it cites itself.
 */
function renderClaimEvidence(md: MarkdownRenderer, item: PendingChangeSet, kind: string, payload: Json): HTMLElement | null {
  const claims = semanticClaims(kind, payload, item.anchors ?? []);
  if (claims.length === 0) return null;
  const section = textElement("section", "semantic-card semantic-claim-evidence", "");
  section.append(
    textElement("h4", "", t("semantic.claim.heading", { count: claims.length })),
    textElement("p", "semantic-muted", t("semantic.claim.hint")),
  );
  for (const claim of claims) {
    const row = textElement("div", "semantic-claim-row", "");
    const left = textElement("div", "semantic-claim-text", "");
    left.append(textElement("small", "semantic-pane-eyebrow", claim.label), renderMathNode(md, claim.text, "semantic-markdown"));
    const right = textElement("div", "semantic-claim-source", "");
    if (claim.anchors.length > 0) {
      for (const anchor of claim.anchors) {
        const quote = textElement("blockquote", "semantic-source-quote", "");
        const meta = [t(anchor.verified ? "semantic.claim.verified" : "semantic.claim.unverified"), anchor.page ? t("semantic.claim.page", { page: anchor.page.page_number }) : null]
          .filter(Boolean)
          .join(" · ");
        quote.append(textElement("small", "semantic-quote-meta", meta), renderMathNode(md, anchor.excerpt, "semantic-markdown"));
        right.append(quote);
      }
    } else {
      right.append(textElement("p", "semantic-muted", t(claim.evidenceRefs.length > 0 ? "semantic.claim.anchorMissing" : "semantic.claim.noEvidence")));
    }
    row.append(left, right);
    section.append(row);
  }
  return section;
}

/**
 * 为审核工作区右侧 `.review-preview` 渲染一个语义卡片的完整精读对比面板：
 * - `Alignment`：左栏「来源原文摘录 + 约定语境」↔ 右栏「共享数学对象完整陈述」+ 下方四张对齐映射表；
 * - `SemanticEntity` / `Debt` / `DialectScope`：完整数学排版卡片；
 * - `edit` / `retire`：附带修改前后逐字段对比或退役级联失效账目清单。
 */
export function renderSemanticComparisonPanel(
  md: MarkdownRenderer,
  item: PendingChangeSet,
  localRef: string,
): HTMLElement | null {
  const object = (item.proposal.proposed_objects ?? []).find((o) => o.local_ref === localRef);
  if (!object) return null;
  const resolveTitle = (ref: string | null) => resolveAnyRefTitle(item, ref);
  const basePayload = object.target_id ? item.baseObjects?.[object.target_id]?.payload ?? null : null;
  const p = effectiveProposalPayload(object, basePayload);
  const panel = textElement("section", `semantic-comparison-panel kind-${object.kind} op-${object.op}`, "");

  // 1. 退役预览横幅与级联失效账目
  if (object.op === "retire") {
    const retireBox = textElement("section", "semantic-card semantic-retire-banner", "");
    retireBox.append(
      textElement("h4", "", t("semantic.panel.retireHeading", {
        noun: semanticObjectNoun(object.kind),
        title: resolveTitle(object.target_id ?? null),
      })),
      textElement("p", "semantic-muted", t("semantic.panel.retireDesc")),
    );
    const cascades = (object.target_id && item.retireCascades?.[object.target_id]) ?? [];
    if (cascades.length > 0) {
      retireBox.append(textElement("p", "semantic-warning-line", t("semantic.panel.retireCascades", { count: cascades.length })));
      const ul = textElement("ul", "semantic-list", "");
      for (const debtId of cascades) {
        ul.append(textElement("li", "", resolveTitle(debtId)));
      }
      retireBox.append(ul);
    }
    panel.append(retireBox);
  }

  // 2. 修改（edit）字段级前后对比表
  if (object.op === "edit") {
    const diffs = computeSemanticEditDiff(object.kind, basePayload, object.changes ?? null, resolveTitle);
    panel.append(renderFieldDiffTable(diffs, md, t("semantic.panel.editDiffCaption", { title: resolveTitle(object.target_id ?? null) })));
  }

  // 3. 按语义对象类型展示核心内容
  if (object.kind === "alignment") {
    const plain = alignmentPlainLabel(p);
    const banner = textElement("div", "semantic-alignment-banner", "");
    banner.append(
      textElement("span", "semantic-relation-pill", relationLabel(str(p.relation))),
      textElement("strong", "", plain),
      textElement("span", "semantic-status-pill", alignmentStatusLabel(str(p.status))),
    );
    if (str(p.plain_note)) {
      banner.append(renderMathNode(md, str(p.plain_note)!, "semantic-plain-note semantic-markdown"));
    }
    const targetBranches = Array.isArray(p.target_branches)
      ? p.target_branches.map(str).filter((v): v is string => !!v)
      : [];
    if (targetBranches.length > 0) {
      banner.append(
        textElement("small", "semantic-tag", `${t("semantic.s2.targetBranches")}: ${targetBranches.join(", ")}`),
      );
    }
    const targetGuards = Array.isArray(p.target_guards)
      ? p.target_guards.map(str).filter((v): v is string => !!v)
      : [];
    if (targetGuards.length > 0) {
      banner.append(
        textElement("small", "semantic-tag", `${t("semantic.e3.targetGuards")}: ${targetGuards.join(", ")}`),
      );
    }
    if (str(p.theory_adapter)) {
      banner.append(
        textElement("small", "semantic-tag", `${t("semantic.e3.theoryAdapter")}: ${resolveTitle(str(p.theory_adapter))}`),
      );
    }
    const alignEvRefs = Array.isArray(p.evidence_refs)
      ? p.evidence_refs.map(str).filter((v): v is string => !!v)
      : [];
    if (alignEvRefs.length > 0) {
      banner.append(
        textElement("small", "semantic-tag", `${t("semantic.e2.evidenceRefs")}: ${alignEvRefs.map(resolveTitle).join(", ")}`),
      );
    }
    panel.append(banner);

    // 左右并排：来源原文与约定卡 ↔ 共享数学对象
    const grid = textElement("div", "semantic-side-by-side", "");
    const leftCol = textElement("section", "semantic-pane semantic-pane-source", "");
    const sourceRef = str(p.source);
    leftCol.append(
      textElement("div", "semantic-pane-eyebrow", t("semantic.panel.sourceEyebrow")),
      textElement("h4", "semantic-pane-title", formatAlignmentSource(p.source, resolveTitle)),
    );

    // 来源语境（DialectScope）
    const srcCtx = p.source_context as Json | undefined;
    if (srcCtx) {
      if (str(srcCtx.dialect_scope)) {
        const scopeRef = str(srcCtx.dialect_scope)!;
        const scopeObj = lookupObjectInProposalOrBase(item, scopeRef);
        const scopeBox = textElement("div", "semantic-context-box", "");
        scopeBox.append(textElement("strong", "", t("semantic.panel.sectionScope", { title: resolveTitle(scopeRef) })));
        if (scopeObj) {
          for (const conv of arr(scopeObj.payload.conventions)) {
            if (str(conv.text)) {
              scopeBox.append(renderMathNode(md, `• ${str(conv.text)}`, "semantic-convention-inline semantic-markdown"));
            }
          }
        }
        leftCol.append(scopeBox);
      } else if (str(srcCtx.home_theory)) {
        leftCol.append(
          textElement("p", "semantic-context-box", t("semantic.reviewCard.homeTheory", { target: resolveTitle(str(srcCtx.home_theory)) })),
        );
      } else {
        leftCol.append(
          textElement("p", "semantic-context-unscoped", t("semantic.panel.unscopedReason", { reason: str(srcCtx.reason) ?? t("semantic.panel.unnoted") })),
        );
      }
    }

    // 来源原文引文（直接读取后端核对过的 anchors，支持多书切换零重载预览）
    const anchorMap = new Map<string, ProposalAnchor>();
    for (const a of item.anchors ?? []) {
      anchorMap.set(a.span_ref, a);
      if (a.span_id) anchorMap.set(a.span_id, a);
    }
    const spanRefs = Array.isArray(p.evidence_spans)
      ? p.evidence_spans.map((s) => (typeof s === "string" ? s.replace(/^\$new:/, "") : null)).filter((s): s is string => !!s)
      : [];
    const sourceObj = lookupObjectInProposalOrBase(item, sourceRef);
    if (spanRefs.length === 0 && sourceObj && Array.isArray(sourceObj.payload.source_spans)) {
      for (const s of sourceObj.payload.source_spans) {
        if (typeof s === "string") spanRefs.push(s.replace(/^\$new:/, ""));
      }
    }
    const matchedAnchors = spanRefs.map((ref) => anchorMap.get(ref)).filter((a): a is ProposalAnchor => !!a);
    if (matchedAnchors.length > 0) {
      for (const anc of matchedAnchors) {
        const quoteCard = textElement("blockquote", "semantic-source-quote", "");
        const metaParts = [
          anc.verified ? t("semantic.panel.quoteVerified") : t("semantic.panel.quoteFromProposal"),
          anc.page ? t("review.ws.pdfPageLabel", { page: anc.page.page_number }) : null,
        ].filter(Boolean);
        quoteCard.append(
          textElement("small", "semantic-quote-meta", metaParts.join(" · ")),
          renderMathNode(md, anc.excerpt, "semantic-markdown"),
        );
        leftCol.append(quoteCard);
      }
    } else if (sourceObj && str(sourceObj.payload.summary)) {
      leftCol.append(renderMathNode(md, str(sourceObj.payload.summary)!, "semantic-source-quote semantic-markdown"));
    } else {
      leftCol.append(textElement("p", "semantic-muted", t("semantic.panel.anchorBelowHint")));
    }

    // 右栏：共享数学对象完整卡片
    const rightCol = textElement("section", "semantic-pane semantic-pane-target", "");
    const targetRef = str(p.target);
    rightCol.append(
      textElement("div", "semantic-pane-eyebrow", t("semantic.panel.targetEyebrow")),
      textElement("h4", "semantic-pane-title", resolveTitle(targetRef)),
    );
    const targetObj = lookupObjectInProposalOrBase(item, targetRef);
    if (targetObj && targetObj.kind === "semantic_entity") {
      rightCol.append(renderSemanticEntityCardBody(md, targetObj.payload, resolveTitle));
    } else {
      rightCol.append(textElement("p", "semantic-muted", t("semantic.panel.targetDeferred")));
    }

    grid.append(leftCol, rightCol);
    panel.append(grid);

    // 四张对齐映射明细表：parameter_map / term_index_map / lost_information / required_assumptions
    const mappings = textElement("div", "semantic-alignment-mappings", "");

    const params = arr(p.parameter_map);
    if (params.length > 0) {
      const table = textElement("table", "semantic-table", "");
      table.append(Object.assign(document.createElement("caption"), { textContent: t("semantic.panel.paramTableCaption") }));
      const thead = document.createElement("thead");
      const hr = document.createElement("tr");
      hr.append(
        textElement("th", "", t("semantic.panel.colSourceParam")),
        textElement("th", "", ""),
        textElement("th", "", t("semantic.panel.colTargetParam")),
        textElement("th", "", t("semantic.panel.colMapping")),
      );
      thead.append(hr);
      const tbody = document.createElement("tbody");
      for (const entry of params) {
        const tr = document.createElement("tr");
        const srcText = `${str(entry.source) ?? ""}${str(entry.source_range) ? t("review.amend.reasonParen", { reason: str(entry.source_range)! }) : ""}`;
        const dstText = `${str(entry.target) ?? ""}${str(entry.target_range) ? t("review.amend.reasonParen", { reason: str(entry.target_range)! }) : ""}`;
        const mapTd = document.createElement("td");
        mapTd.append(renderMathNode(md, str(entry.map) ?? "—", "semantic-markdown"));
        if (str(entry.note)) mapTd.append(textElement("small", "semantic-muted", str(entry.note)!));
        tr.append(
          renderMathNode(md, srcText, "semantic-td-cell"),
          textElement("td", "", "↔"),
          renderMathNode(md, dstText, "semantic-td-cell"),
          mapTd,
        );
        tbody.append(tr);
      }
      table.append(thead, tbody);
      mappings.append(table);
    }

    const terms = arr(p.term_index_map);
    if (terms.length > 0) {
      const sec = textElement("section", "semantic-card", "");
      sec.append(textElement("h4", "", t("semantic.panel.termTableHeading")));
      const ul = textElement("ul", "semantic-list", "");
      for (const entry of terms) {
        const li = document.createElement("li");
        li.append(renderMathNode(md, formatTermIndexEntry(entry), "semantic-markdown"));
        ul.append(li);
      }
      sec.append(ul);
      mappings.append(sec);
    }

    const lost = arr(p.lost_information);
    if (lost.length > 0) {
      const sec = textElement("section", "semantic-card semantic-lost-card", "");
      sec.append(textElement("h4", "", knownFieldLabel("lost_information")));
      const ul = textElement("ul", "semantic-list", "");
      for (const entry of lost) {
        const li = document.createElement("li");
        const head = `${str(entry.short) ?? ""}${entry.direction ? ` · ${lostDirectionLabel(str(entry.direction))}` : ""}`;
        li.append(textElement("strong", "", head));
        if (str(entry.claim)) li.append(renderMathNode(md, str(entry.claim)!, "semantic-markdown"));
        if (str(entry.see_also)) li.append(textElement("small", "semantic-muted", t("semantic.detail.seeAlso", { target: resolveTitle(str(entry.see_also)) })));
        ul.append(li);
      }
      sec.append(ul);
      mappings.append(sec);
    }

    const reqs = arr(p.required_assumptions);
    if (reqs.length > 0) {
      const sec = textElement("section", "semantic-card", "");
      sec.append(textElement("h4", "", t("semantic.panel.reqAssumptionsDebts")));
      const ul = textElement("ul", "semantic-list", "");
      for (const entry of reqs) {
        const li = document.createElement("li");
        li.append(renderMathNode(md, str(entry.text) ?? "—", "semantic-markdown"));
        if (str(entry.debt)) {
          const debtObj = lookupObjectInProposalOrBase(item, str(entry.debt));
          const status = debtObj ? debtStatusLabel(str(debtObj.payload.status)) : t("semantic.panel.linkedDebtTag");
          li.append(textElement("small", "semantic-tag", t("semantic.panel.debtChip", { title: resolveTitle(str(entry.debt)), status })));
        }
        ul.append(li);
      }
      sec.append(ul);
      mappings.append(sec);
    }

    if (mappings.childElementCount > 0) panel.append(mappings);
    return panel;
  }

  if (object.kind === "semantic_entity") {
    const card = textElement("section", "semantic-card", "");
    card.append(
      textElement("h4", "", `${semanticObjectNoun(object.kind)} · ${entityPlainLabel(p)}`),
      renderSemanticEntityCardBody(md, p, resolveTitle),
    );
    panel.append(card);
    const claims = object.op === "retire" ? null : renderClaimEvidence(md, item, object.kind, p);
    if (claims) panel.append(claims);
    return panel;
  }

  if (object.kind === "debt") {
    const card = textElement("section", "semantic-card", "");
    card.append(textElement("h4", "", t("semantic.panel.debtCardHeading", { status: debtStatusLabel(str(p.status) ?? "open") })));
    if (str(p.obligation)) card.append(kvRow(knownFieldLabel("obligation"), renderMathNode(md, str(p.obligation)!, "semantic-value semantic-markdown")));
    if (str(p.quantifier)) card.append(kvRow(knownFieldLabel("quantifier"), renderMathNode(md, str(p.quantifier)!, "semantic-value semantic-markdown")));
    if (str(p.failure_mode)) card.append(kvRow(t("semantic.panel.failureModeRow"), failureModeLabel(str(p.failure_mode))));
    if (str(p.failure_note)) card.append(kvRow(t("semantic.detail.riskNote"), renderMathNode(md, str(p.failure_note)!, "semantic-value semantic-markdown")));
    if (str(p.payoff_hint)) card.append(kvRow(knownFieldLabel("payoff_hint"), renderMathNode(md, str(p.payoff_hint)!, "semantic-value semantic-markdown")));
    if (str(p.attached_to)) card.append(kvRow(t("semantic.detail.attachedTo"), resolveTitle(str(p.attached_to))));
    const paidBy = arr(p.paid_by);
    if (paidBy.length > 0) {
      card.append(kvRow(knownFieldLabel("paid_by"), paidBy.map((r) => `${resolveTitle(str(r.ref))}${str(r.note) ? t("review.amend.reasonParen", { reason: str(r.note)! }) : ""}`).join(t("review.sep.semi"))));
    }
    panel.append(card);
    const claims = object.op === "retire" ? null : renderClaimEvidence(md, item, object.kind, p);
    if (claims) panel.append(claims);
    return panel;
  }

  if (object.kind === "dialect_scope") {
    const card = textElement("section", "semantic-card semantic-dialect-card", "");
    card.append(
      textElement("h4", "", t("semantic.panel.scopeCardHeading", { label: str(p.label) ?? localRef })),
      kvRow(t("semantic.panel.scopeRange"), t("semantic.panel.scopeRangeValue", { target: resolveTitle(str(p.anchor_unit)) })),
    );
    for (const conv of arr(p.conventions)) {
      const row = document.createElement("div");
      row.className = "semantic-convention";
      row.append(renderMathNode(md, str(conv.text) ?? "—", "semantic-markdown"));
      const tags: string[] = [];
      if (conv.explicitness === "explicit") tags.push(t("semantic.detail.explicit"));
      else if (conv.explicitness === "inherited") tags.push(t("semantic.detail.inherited"));
      else if (conv.explicitness) tags.push(t("semantic.detail.inferred"));
      if (tags.length) row.append(textElement("small", "semantic-tag", tags.join(" · ")));
      card.append(row);
    }
    const symbols = arr(p.local_symbols);
    if (symbols.length > 0) {
      card.append(renderLocalSymbolsCard(md, symbols));
    }
    panel.append(card);
    const claims = object.op === "retire" ? null : renderClaimEvidence(md, item, object.kind, p);
    if (claims) panel.append(claims);
    return panel;
  }

  if (object.kind === "representation_core") {
    const card = textElement("section", "semantic-card", "");
    card.append(
      textElement("h4", "", `${semanticObjectNoun(object.kind)} · ${entityPlainLabel(p)}`),
      renderRepresentationCoreCardBody(md, p, resolveTitle),
    );
    panel.append(card);
    return panel;
  }

  if (PROOF_LOCAL_PROPOSAL_KINDS.has(object.kind)) {
    const card = textElement("section", "semantic-card", "");
    card.append(
      textElement("h4", "", `${semanticObjectNoun(object.kind)} · ${proofLocalPlainLabel(object.kind, p)}`),
      renderProofLocalCardBody(md, object.kind, p, resolveTitle),
    );
    panel.append(card);
    const claims = object.op === "retire" ? null : renderClaimEvidence(md, item, object.kind, p);
    if (claims) panel.append(claims);
    return panel;
  }

  if (E3_PROPOSAL_KINDS.has(object.kind)) {
    const card = textElement("section", "semantic-card", "");
    card.append(
      textElement("h4", "", `${semanticObjectNoun(object.kind)} · ${e3PlainLabel(object.kind, p)}`),
      renderE3CardBody(md, object.kind, p, resolveTitle),
    );
    panel.append(card);
    const claims = object.op === "retire" ? null : renderClaimEvidence(md, item, object.kind, p);
    if (claims) panel.append(claims);
    return panel;
  }

  if (E4_PROPOSAL_KINDS.has(object.kind)) {
    const card = textElement("section", "semantic-card", "");
    card.append(
      textElement("h4", "", `${semanticObjectNoun(object.kind)} · ${e4PlainLabel(object.kind, p)}`),
      renderE4CardBody(md, object.kind, p, resolveTitle),
    );
    panel.append(card);
    const claims = object.op === "retire" ? null : renderClaimEvidence(md, item, object.kind, p);
    if (claims) panel.append(claims);
    return panel;
  }

  if (object.kind === "representation_binding") {
    const plain = representationBindingPlainLabel(p);
    const banner = textElement("div", "semantic-alignment-banner", "");
    banner.append(
      textElement("span", "semantic-relation-pill", t("semantic.relation.binds_representation")),
      textElement("strong", "", plain),
      textElement("span", "semantic-status-pill", alignmentStatusLabel(str(p.status))),
    );
    if (str(p.plain_note)) {
      banner.append(renderMathNode(md, str(p.plain_note)!, "semantic-plain-note semantic-markdown"));
    }
    if (str(p.theory_adapter)) {
      banner.append(textElement("small", "semantic-tag", `${t("semantic.e3.theoryAdapter")}: ${resolveTitle(str(p.theory_adapter))}`));
    }
    if (str(p.operational_profile)) {
      banner.append(textElement("small", "semantic-tag", `${t("semantic.e3.operationalProfile")}: ${resolveTitle(str(p.operational_profile))}`));
    }
    const rbEvRefs = Array.isArray(p.evidence_refs) ? p.evidence_refs.map(str).filter((v): v is string => !!v) : [];
    if (rbEvRefs.length > 0) {
      banner.append(textElement("small", "semantic-tag", `${t("semantic.e2.evidenceRefs")}: ${rbEvRefs.map(resolveTitle).join(", ")}`));
    }
    panel.append(banner);

    const grid = textElement("div", "semantic-side-by-side", "");
    const leftCol = textElement("section", "semantic-pane semantic-pane-source", "");
    const scopeRef = str(p.dialect_scope);
    leftCol.append(
      textElement("div", "semantic-pane-eyebrow", t("semantic.s3.dialectScope")),
      textElement("h4", "semantic-pane-title", resolveTitle(scopeRef)),
    );
    const scopeObj = lookupObjectInProposalOrBase(item, scopeRef);
    if (scopeObj) {
      for (const conv of arr(scopeObj.payload.conventions)) {
        if (str(conv.text)) {
          leftCol.append(renderMathNode(md, `• ${str(conv.text)}`, "semantic-convention-inline semantic-markdown"));
        }
      }
      const symbols = arr(scopeObj.payload.local_symbols);
      if (symbols.length > 0) {
        leftCol.append(renderLocalSymbolsCard(md, symbols));
      }
    }

    const rightCol = textElement("section", "semantic-pane semantic-pane-target", "");
    const repRef = str(p.representation);
    rightCol.append(
      textElement("div", "semantic-pane-eyebrow", t("semantic.s3.representationCore")),
      textElement("h4", "semantic-pane-title", resolveTitle(repRef)),
    );
    const repObj = lookupObjectInProposalOrBase(item, repRef);
    if (repObj) {
      rightCol.append(renderRepresentationCoreCardBody(md, repObj.payload, resolveTitle));
    }
    grid.append(leftCol, rightCol);
    panel.append(grid);

    const mappings = textElement("div", "semantic-alignment-mappings", "");
    const symbolMap = arr(p.symbol_map);
    if (symbolMap.length > 0) {
      mappings.append(renderSymbolMapTable(md, symbolMap));
    }
    const adaptations = arr(p.index_and_domain_adaptations);
    if (adaptations.length > 0) {
      const sec = textElement("section", "semantic-card", "");
      sec.append(textElement("h4", "", t("semantic.s3.adaptationsHeading")));
      const ul = textElement("ul", "semantic-list", "");
      for (const ad of adaptations) {
        if (!str(ad.text)) continue;
        const li = document.createElement("li");
        li.append(renderMathNode(md, str(ad.text)!, "semantic-markdown"));
        ul.append(li);
      }
      sec.append(ul);
      mappings.append(sec);
    }
    const lost = arr(p.lost_information);
    if (lost.length > 0) {
      const sec = textElement("section", "semantic-card semantic-lost-card", "");
      sec.append(textElement("h4", "", knownFieldLabel("lost_information")));
      const ul = textElement("ul", "semantic-list", "");
      for (const entry of lost) {
        const li = document.createElement("li");
        const head = `${str(entry.short) ?? ""}${entry.direction ? ` · ${lostDirectionLabel(str(entry.direction))}` : ""}`;
        li.append(textElement("strong", "", head));
        if (str(entry.claim)) li.append(renderMathNode(md, str(entry.claim)!, "semantic-markdown"));
        ul.append(li);
      }
      sec.append(ul);
      mappings.append(sec);
    }
    if (mappings.childElementCount > 0) panel.append(mappings);
    return panel;
  }

  return panel;
}
