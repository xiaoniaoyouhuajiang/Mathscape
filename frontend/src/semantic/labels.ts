/**
 * 语义层的白话名字（docs/semantic-write-contract.md S9）。与
 * `crates/mathscape-query/src/semantic_graph.rs` 保持同一套说法。
 * 禁用词：平移、错开、滑动。
 */

import { getLocale, hasMessage, t, type MessageKey } from "../i18n";

const lookupKey = (table: Record<string, MessageKey>, fallback: MessageKey | null) =>
  (value: string | null | undefined): string => {
    const key = value ? table[value] : undefined;
    if (key) return t(key);
    return fallback ? t(fallback) : "";
  };

export const semanticKindLabel = (value: string | null | undefined): string => {
  if (value === "representation_core") return t("semantic.kind.representation_core");
  if (value === "mathematical_object") return t("semantic.kind.mathematical_object");
  if (value === "proof") return t("semantic.kind.proof");
  if (value === "method_pattern") return t("semantic.kind.method_pattern");
  return lookupKey({
    concept: "semantic.kind.concept",
    declaration: "semantic.kind.declaration",
    theory: "semantic.kind.theory",
    problem_schema: "semantic.kind.problem_schema",
  }, "semantic.kind.shared_entity")(value);
};

export const relationLabel = lookupKey({
  expresses: "semantic.rel.expresses",
  specializes: "semantic.rel.specializes",
  generalizes: "semantic.rel.generalizes",
  instance_of: "semantic.rel.instance_of",
  representation_of: "semantic.rel.representation_of",
  logically_equivalent: "semantic.rel.logically_equivalent",
  definitionally_equivalent: "semantic.rel.definitionally_equivalent",
  exact_realization: "semantic.rel.exact_realization",
  notation_for: "semantic.rel.notation_for",
  overlaps_with: "semantic.rel.overlaps_with",
  incompatible_with: "semantic.rel.incompatible_with",
}, "semantic.rel.fallback");

export const alignmentStatusLabel = lookupKey({
  unmatched: "semantic.alignStatus.unmatched",
  retrieved_candidate: "semantic.alignStatus.retrieved_candidate",
  context_checked: "semantic.alignStatus.context_checked",
  partially_aligned: "semantic.alignStatus.partially_aligned",
  ambiguous: "semantic.alignStatus.ambiguous",
  disputed: "semantic.alignStatus.disputed",
  incompatible: "semantic.alignStatus.incompatible",
  formally_related: "semantic.alignStatus.formally_related",
  semantically_reviewed: "semantic.alignStatus.semantically_reviewed",
  accepted: "semantic.alignStatus.accepted",
  rejected: "semantic.alignStatus.rejected",
  superseded: "semantic.alignStatus.superseded",
}, "semantic.alignStatus.unknown");

export const debtStatusLabel = lookupKey({
  open: "semantic.debtStatus.open",
  claimed_paid: "semantic.debtStatus.claimed_paid",
  paid: "semantic.debtStatus.paid",
  waived: "semantic.debtStatus.waived",
  obsolete: "semantic.debtStatus.obsolete",
}, "semantic.debtStatus.unknown");

const LEGACY_FAILURE_MODE_KEYS: Record<string, MessageKey> = {
  theorem: "semantic.failureMode.theorem",
  statement: "semantic.failureMode.statement",
  route: "semantic.failureMode.route",
};

export const failureModeLabel = (value: string | null | undefined): string => {
  if (value === "step") return t("semantic.e4.failureMode.step");
  if (value === "branch") return t("semantic.e4.failureMode.branch");
  if (value === "transport") return t("semantic.e4.failureMode.transport");
  const key = value ? LEGACY_FAILURE_MODE_KEYS[value] : undefined;
  return key ? t(key) : "—";
};

export const baselineStatusLabel = lookupKey({
  unchecked: "semantic.baselineStatus.unchecked",
  confirmed: "semantic.baselineStatus.confirmed",
  not_found: "semantic.baselineStatus.not_found",
}, "semantic.baselineStatus.unknown");

export const lostDirectionLabel = lookupKey({
  source_has_target_lacks: "semantic.lostDir.source_has_target_lacks",
  target_has_source_lacks: "semantic.lostDir.target_has_source_lacks",
  both: "semantic.lostDir.both",
}, null);

/** 审核项（不阻塞的 warn / info 诊断）的白话说明。 */
const legacyReviewItemLabel = lookupKey({
  relation_detail_missing: "review.diag.relation_detail_missing",
  overlap_scope_missing: "review.diag.overlap_scope_missing",
  certificate_debt_suggested: "review.diag.certificate_debt_suggested",
  dialect_scope_mismatch: "review.diag.dialect_scope_mismatch",
  uncontextualized: "review.diag.uncontextualized",
  duplicate_alignment: "review.diag.duplicate_alignment",
  inferred_convention: "review.diag.inferred_convention",
  mathlib_baseline_unchecked: "review.diag.mathlib_baseline_unchecked",
  multi_target_change_set: "review.diag.multi_target_change_set",
  theory_aliases_missing: "review.diag.theory_aliases_missing",
  theory_name_too_specific: "review.diag.theory_name_too_specific",
}, null);

export function reviewItemLabel(code: string | null | undefined): string {
  const key = `review.${code ?? ""}`;
  return hasMessage(key) ? t(key) : legacyReviewItemLabel(code);
}

export const SEMANTIC_REVIEW_CODES = new Set([
  "relation_detail_missing", "overlap_scope_missing", "certificate_debt_suggested", "dialect_scope_mismatch",
  "uncontextualized", "duplicate_alignment", "inferred_convention", "mathlib_baseline_unchecked",
  "multi_target_change_set", "theory_aliases_missing", "theory_name_too_specific",
  "label_lang_missing", "possible_duplicate_name", "duplicate_mathlib_decl",
  "branch_coverage_unspecified", "duplicate_representation_binding",
  "book_local_numbering", "branch_conclusion_without_formula", "target_expr_not_math",
  "single_instance_method_pattern", "duplicate_proof_context", "inferred_assumption",
  "proof_transition_cycle", "unverified_witness", "non_proof_evidence", "numeric_float_receipt",
  "overrides_user_amendment",
]);

export const SEMANTIC_PROPOSAL_KINDS = new Set([
  "semantic_entity", "alignment", "debt", "dialect_scope", "representation_core", "representation_binding",
  "proof_context", "proof_state", "proof_transition", "expression_candidate",
  "evidence", "operational_profile", "theory_adapter",
  "inference", "transport", "macro",
]);
export const SEMANTIC_DOMAIN_KINDS = new Set([
  "SemanticEntity", "Alignment", "Debt", "DialectScope", "RepresentationCore", "RepresentationBinding",
  "ProofContext", "ProofState", "ProofTransition", "ExpressionCandidate",
  "Evidence", "OperationalProfile", "TheoryAdapter",
  "Inference", "Transport", "Macro",
]);

export const PROOF_LOCAL_PROPOSAL_KINDS = new Set([
  "proof_context", "proof_state", "proof_transition", "expression_candidate",
]);
export const E3_PROPOSAL_KINDS = new Set([
  "evidence", "operational_profile", "theory_adapter",
]);
export const E4_PROPOSAL_KINDS = new Set([
  "inference", "transport", "macro",
]);

export const semanticObjectNoun = (value: string | null | undefined): string => {
  if (value === "representation_core" || value === "RepresentationCore") return t("semantic.kind.representation_core");
  if (value === "representation_binding" || value === "RepresentationBinding") return t("semantic.kind.representation_binding");
  if (value === "proof_context" || value === "ProofContext") return t("semantic.kind.proof_context");
  if (value === "proof_state" || value === "ProofState") return t("semantic.kind.proof_state");
  if (value === "proof_transition" || value === "ProofTransition") return t("semantic.kind.proof_transition");
  if (value === "expression_candidate" || value === "ExpressionCandidate") return t("semantic.kind.expression_candidate");
  if (value === "evidence" || value === "Evidence") return t("semantic.kind.evidence");
  if (value === "operational_profile" || value === "OperationalProfile") return t("semantic.kind.operational_profile");
  if (value === "theory_adapter" || value === "TheoryAdapter") return t("semantic.kind.theory_adapter");
  if (value === "inference" || value === "Inference") return t("semantic.kind.inference");
  if (value === "transport" || value === "Transport") return t("semantic.kind.transport");
  if (value === "macro" || value === "Macro") return t("semantic.kind.macro");
  return lookupKey({
    semantic_entity: "semantic.kind.shared_entity",
    alignment: "semantic.kind.alignment",
    debt: "semantic.kind.debt",
    dialect_scope: "semantic.kind.dialect_scope",
    SemanticEntity: "semantic.kind.shared_entity",
    Alignment: "semantic.kind.alignment",
    Debt: "semantic.kind.debt",
    DialectScope: "semantic.kind.dialect_scope",
  }, "semantic.kind.semantic_object")(value);
};

type Json = Record<string, unknown>;
const str = (value: unknown): string | null => typeof value === "string" ? value : null;
const arr = (value: unknown): Json[] => Array.isArray(value) ? value.filter((v): v is Json => v !== null && typeof v === "object") : [];

/** 对齐线白话标签（S9.1 模板）；`map_label` 只作备选。 */
export function alignmentPlainLabel(payload: Json): string {
  const relation = str(payload.relation) ?? "";
  const parameterNote = (role: string | null): string | null => {
    for (const entry of arr(payload.parameter_map)) {
      if (role !== null && entry.role !== role) continue;
      const map = (str(entry.map) ?? "").trim();
      const source = str(entry.source) ?? "", target = str(entry.target) ?? "";
      const compact = map.replace(/\s+/g, "");
      const identity = source === target && (compact === "" || ["=", "↦", "→"].some(arrow => compact === `${source}${arrow}${target}`));
      if (!identity && map) return map;
    }
    return null;
  };
  const withNote = (base: string, note: string | null) =>
    note ? t("review.colonPair", { label: base, value: note }) : base;
  const lost = str(arr(payload.lost_information)[0]?.short);
  switch (relation) {
    case "expresses": return withNote(t("semantic.plainAlign.expresses"), parameterNote(null));
    case "specializes": return withNote(t("semantic.plainAlign.specializes"), parameterNote("statement_parameter"));
    case "generalizes": return withNote(t("semantic.plainAlign.generalizes"), parameterNote("statement_parameter"));
    case "overlaps_with": return withNote(t("semantic.plainAlign.overlaps_with"), lost);
    default: return str(payload.map_label) ?? relationLabel(relation);
  }
}

export function representationBindingPlainLabel(payload: Json): string {
  const custom = str(payload.map_label)?.trim();
  if (custom) return custom;
  const lost = str(arr(payload.lost_information)[0]?.short)?.trim();
  if (lost) return t("semantic.binding.plainWithDiff", { diff: lost });
  return t("semantic.binding.plainDefault");
}

type DisplayLang = "zh" | "en";

const displayLangOf = (tag: unknown): DisplayLang | null => {
  const primary = typeof tag === "string" ? tag.split(/[-_]/)[0].toLowerCase() : "";
  return primary === "zh" || primary === "en" ? primary : null;
};

/** Operator and function names that read as notation, not English words (same list as the backend). */
const NOTATION_WORDS = new Set([
  "arccos", "arcsin", "arctan", "arg", "aut", "cos", "cosh", "cot", "coth", "csc", "deg",
  "det", "dim", "exp", "gal", "gcd", "hom", "inf", "ker", "lcm", "lim", "liminf", "limsup",
  "log", "max", "min", "mod", "ord", "rank", "sec", "sgn", "sin", "sinh", "span", "spec",
  "sup", "tan", "tanh", "var",
]);

/** A Latin word of 3+ letters that is neither a TeX command (`\lim`) nor an operator name. */
const hasEnglishWord = (text: string): boolean =>
  (text.replace(/\\[A-Za-z]*/g, " ").match(/[A-Za-z]+/g) ?? [])
    .some(word => word.length >= 3 && !NOTATION_WORDS.has(word.toLowerCase()));

/** `plain_label` has no language tag: Han reads as Chinese, an English word without Han as English, notation such as `ℤ/nℤ`, `gcd(a, b)` or `\lim a_n` fits both. */
function plainLabelFits(text: string, lang: DisplayLang): boolean {
  const han = /\p{Script=Han}/u.test(text);
  return lang === "zh" ? han || !hasEnglishWord(text) : !han;
}

/**
 * 共享对象按界面语言取的名称：同语言的 `plain_label`，否则该语言的 `preferred_labels`，
 * 否则任何已有名称。与后端 `semantic_display_label` 规则一致。
 */
export function semanticDisplayLabel(payload: Json, lang: DisplayLang | null = displayLangOf(getLocale())): string | null {
  const want = lang ?? "zh";
  const nonEmpty = (value: unknown) => str(value)?.trim() || null;
  const plain = nonEmpty(payload.plain_label);
  if (plain && plainLabelFits(plain, want)) return plain;
  const labels = arr(payload.preferred_labels);
  const named = (pick: (tag: DisplayLang | null) => boolean) =>
    nonEmpty(labels.find(label => pick(displayLangOf(label.lang)) && nonEmpty(label.label))?.label);
  return named(tag => tag === want) ?? plain ?? named(tag => tag !== null) ?? named(() => true);
}

/** 共享对象的显示名。 */
export function entityPlainLabel(payload: Json): string {
  return semanticDisplayLabel(payload) ?? t("semantic.entity_fallback");
}

export function proofLocalPlainLabel(kind: string, payload: Json): string {
  if (kind === "proof_context" || kind === "ProofContext") {
    return str(payload.branch_label)?.trim() || t("semantic.kind.proof_context");
  }
  if (kind === "proof_state" || kind === "ProofState") {
    const label = str(payload.label)?.trim();
    if (label) return label;
    if (str(payload.state_kind) === "closed") return `${t("semantic.kind.proof_state")} · ${t("semantic.e2.state.closed")}`;
    const count = Array.isArray(payload.goals) ? payload.goals.length : 0;
    return `${t("semantic.kind.proof_state")} · ${t("semantic.e2.goalCount", { count })}`;
  }
  if (kind === "proof_transition" || kind === "ProofTransition") {
    return str(payload.operator_label)?.trim() || t("semantic.kind.proof_transition");
  }
  if (kind === "expression_candidate" || kind === "ExpressionCandidate") {
    return str(payload.surface_latex)?.trim() || t("semantic.kind.expression_candidate");
  }
  return semanticObjectNoun(kind);
}

export function e3PlainLabel(kind: string, payload: Json): string {
  if (kind === "evidence" || kind === "Evidence") {
    const summary = str(payload.summary)?.trim();
    if (summary) return summary;
    const ek = str(payload.evidence_kind) ?? "";
    const key = `semantic.e3.evidenceKind.${ek}`;
    return hasMessage(key) ? `${t("semantic.kind.evidence")} · ${t(key)}` : t("semantic.kind.evidence");
  }
  if (kind === "operational_profile" || kind === "OperationalProfile") {
    return str(payload.label)?.trim() || t("semantic.kind.operational_profile");
  }
  if (kind === "theory_adapter" || kind === "TheoryAdapter") {
    return str(payload.label)?.trim() || t("semantic.kind.theory_adapter");
  }
  return semanticObjectNoun(kind);
}

export function e4PlainLabel(kind: string, payload: Json): string {
  if (kind === "inference" || kind === "Inference") {
    const op = str(payload.operator_label)?.trim();
    return op ? `AND · ${op}` : t("semantic.kind.inference");
  }
  if (kind === "transport" || kind === "Transport") {
    return str(payload.label)?.trim() || t("semantic.kind.transport");
  }
  if (kind === "macro" || kind === "Macro") {
    return str(payload.label)?.trim() || t("semantic.kind.macro");
  }
  return semanticObjectNoun(kind);
}

export function formatAlignmentSource(
  source: unknown,
  resolveTitle: (ref: string | null) => string,
): string {
  if (typeof source === "string") return resolveTitle(source);
  if (source && typeof source === "object") {
    const rec = source as Record<string, unknown>;
    const ds = typeof rec.dialect_scope === "string" ? rec.dialect_scope : null;
    const sid = typeof rec.symbol_id === "string" ? rec.symbol_id : "?";
    return ds ? `${resolveTitle(ds)}#sym/${sid}` : `#sym/${sid}`;
  }
  return resolveTitle(null);
}

/** Pure presentation model for accepted map object ownership badges (R4 / C2). */
export function ownershipBadgeDisplay(ownership: {
  decisionMode: string;
  version: number;
  decidedAt: string;
  amendedFields?: string[];
  agentReview?: { status: string; agentNote?: string | null } | null;
}): { variant: "confirmed" | "amended" | "batch"; label: string; title: string } {
  const fields = ownership.amendedFields ?? [];
  let variant: "confirmed" | "amended" | "batch";
  let label: string;
  if (ownership.decisionMode === "accepted_with_amendment") {
    variant = "amended";
    label = fields.length > 0
      ? t("ownership.amendedFields", { fields: fields.slice(0, 3).join(", ") + (fields.length > 3 ? "…" : "") })
      : t("ownership.amended");
  } else if (ownership.decisionMode === "batch_accepted") {
    variant = "batch";
    label = t("ownership.batch");
  } else {
    variant = "confirmed";
    label = t("ownership.confirmed");
  }
  const baseTitle = t("ownership.tooltip", { version: ownership.version, at: ownership.decidedAt });
  const title = ownership.agentReview?.status === "agent_confirmed"
    ? `${baseTitle} · ${t("ownership.review.confirmedTooltip")}`
    : baseTitle;
  return { variant, label, title };
}

/**
 * Pure presentation model for the asynchronous agent review pill beside `ownership` (C2 / V7).
 * Returns `null` when confirmed (`agent_confirmed` clears silently per §4.5).
 */
export function agentReviewBadgeDisplay(review?: {
  status: string;
  amendedFields?: string[];
  counterexampleSummary?: string | null;
  userAcknowledged?: boolean;
} | null): { variant: "pending-review" | "counterexample"; label: string; title: string } | null {
  if (!review) return null;
  if (review.status === "pending_agent_review") {
    const fields = (review.amendedFields ?? []).join(", ");
    return {
      variant: "pending-review",
      label: t("ownership.review.pendingBadge"),
      title: fields
        ? t("ownership.review.pendingTooltipFields", { fields })
        : t("ownership.review.pendingTooltip"),
    };
  }
  if (review.status === "counterexample_warning") {
    return {
      variant: "counterexample",
      label: review.userAcknowledged
        ? t("ownership.review.counterexampleAckedBadge")
        : t("ownership.review.counterexampleBadge"),
      title: review.counterexampleSummary?.trim() || t("ownership.review.counterexampleTooltip"),
    };
  }
  return null;
}
