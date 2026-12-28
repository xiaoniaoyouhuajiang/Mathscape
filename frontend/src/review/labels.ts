import { t, type MessageKey } from "../i18n";
import type { WorkflowStatus } from "./types";

const lookupKey = (table: Record<string, MessageKey>) => (value: string): string => {
  const key = table[value];
  return key ? t(key) : value;
};

export const workflowStatusLabel: (value: WorkflowStatus | string) => string = lookupKey({
  running: "review.workflow.running",
  awaiting_patch_review: "review.workflow.awaiting_patch_review",
  completed: "review.workflow.completed",
  partial: "review.workflow.partial",
  needs_attention: "review.workflow.needs_attention",
  failed: "review.workflow.failed",
  cancelled: "review.workflow.cancelled",
});

export const unitKindLabel = lookupKey({
  section: "review.unitKind.section",
  definition: "review.unitKind.definition",
  statement: "review.unitKind.statement",
  proof: "review.unitKind.proof",
  problem: "review.unitKind.problem",
  hint: "review.unitKind.hint",
  solution: "review.unitKind.solution",
  example: "review.unitKind.example",
  remark: "review.unitKind.remark",
  method: "review.unitKind.method",
  notation: "review.unitKind.notation",
  narrative: "review.unitKind.narrative",
  concept: "review.unitKind.concept",
  declaration: "review.unitKind.declaration",
  theory: "review.unitKind.theory",
  problem_schema: "review.unitKind.problem_schema",
  mathematical_object: "semantic.kind.mathematical_object",
  method_pattern: "semantic.kind.method_pattern",
  alignment: "review.unitKind.alignment",
  debt: "review.unitKind.debt",
  dialect_scope: "review.unitKind.dialect_scope",
  representation_core: "semantic.kind.representation_core",
  representation_binding: "semantic.kind.representation_binding",
  proof_context: "semantic.kind.proof_context",
  proof_state: "semantic.kind.proof_state",
  proof_transition: "semantic.kind.proof_transition",
  expression_candidate: "semantic.kind.expression_candidate",
  evidence: "semantic.kind.evidence",
  operational_profile: "semantic.kind.operational_profile",
  theory_adapter: "semantic.kind.theory_adapter",
  inference: "semantic.kind.inference",
  transport: "semantic.kind.transport",
  macro: "semantic.kind.macro",
});

export const completenessLabel = lookupKey({
  complete: "review.completeness.complete",
  left_truncated: "review.completeness.left_truncated",
  right_truncated: "review.completeness.right_truncated",
  internally_missing: "review.completeness.internally_missing",
  uncertain: "review.completeness.uncertain",
});

export const factStatusLabel = lookupKey({
  processed: "review.factStatus.processed",
  pending: "review.factStatus.pending",
  requires_unit_revision: "review.factStatus.requires_unit_revision",
});

export const referenceStatusLabel = lookupKey({
  unresolved: "review.refStatus.unresolved",
  candidate: "review.refStatus.candidate",
  resolved_local: "review.refStatus.resolved_local",
  ambiguous: "review.refStatus.ambiguous",
});

const knownRelationLabel = lookupKey({
  proves: "review.rel.proves",
  solves: "review.rel.solves",
  hints: "review.rel.hints",
  explains: "review.rel.explains",
  cites: "review.rel.cites",
  applies_method: "review.rel.applies_method",
  expresses: "review.rel.expresses",
  specializes: "review.rel.specializes",
  generalizes: "review.rel.generalizes",
  instance_of: "review.rel.instance_of",
  representation_of: "review.rel.representation_of",
  logically_equivalent: "review.rel.logically_equivalent",
  definitionally_equivalent: "review.rel.definitionally_equivalent",
  exact_realization: "review.rel.exact_realization",
  notation_for: "review.rel.notation_for",
  overlaps_with: "review.rel.overlaps_with",
  incompatible_with: "review.rel.incompatible_with",
  binds_representation: "semantic.relation.binds_representation",
  defined_by: "semantic.relation.defined_by",
  proves_declaration: "semantic.relation.proves_declaration",
  uses_method: "semantic.relation.uses_method",
  instantiated_by: "semantic.relation.instantiated_by",
  uses_representation: "semantic.relation.uses_representation",
  has_proof_root: "semantic.relation.has_proof_root",
  has_proof_step: "semantic.relation.has_proof_step",
  has_terminal_state: "semantic.relation.has_terminal_state",
  child_of_context: "semantic.relation.child_of_context",
  in_dialect_scope: "semantic.relation.in_dialect_scope",
  in_context: "semantic.relation.in_context",
  has_goal: "semantic.relation.has_goal",
  from_state: "semantic.relation.from_state",
  to_state: "semantic.relation.to_state",
  located_at: "semantic.relation.located_at",
  uses_expression: "semantic.relation.uses_expression",
  child_of_scope: "semantic.relation.child_of_scope",
  evidences: "semantic.relation.evidences",
  supported_by: "semantic.relation.supported_by",
  backed_by_span: "semantic.relation.backed_by_span",
  profile_of: "semantic.relation.profile_of",
  adapts_from: "semantic.relation.adapts_from",
  adapts_to: "semantic.relation.adapts_to",
  concludes: "semantic.relation.concludes",
  has_premise: "semantic.relation.has_premise",
  in_representation: "semantic.relation.in_representation",
  expands_to: "semantic.relation.expands_to",
  invokes_macro: "semantic.relation.invokes_macro",
  witnessed_by: "semantic.relation.witnessed_by",
  has_inference: "semantic.relation.has_inference",
  transports_from: "semantic.relation.transports_from",
  transports_to: "semantic.relation.transports_to",
  uses_transport: "semantic.relation.uses_transport",
  implements_method: "semantic.relation.implements_method",
  implemented_by_macro: "semantic.relation.implemented_by_macro",
  defined_by_declaration: "semantic.relation.defined_by_declaration",
  in_theory: "review.rel.in_theory",
  debt_on: "review.rel.debt_on",
  scope_of: "review.rel.scope_of",
  uses_entity: "review.rel.uses_entity",
});

/** `unknown_relation`: a proposal edits or retires a relation the review cannot read. */
export const relationLabel = (value: string): string =>
  value === "unknown_relation" ? t("review.relation.unknown") : knownRelationLabel(value);

export const issueKindLabel = lookupKey({
  left_truncated: "review.issue.left_truncated",
  right_truncated: "review.issue.right_truncated",
  internally_missing: "review.issue.internally_missing",
  uncertain_boundary: "review.issue.uncertain_boundary",
  uncertain_parent: "review.issue.uncertain_parent",
  ambiguous_reference: "review.issue.ambiguous_reference",
  suspected_conversion_error: "review.issue.suspected_conversion_error",
  missing_context: "review.issue.missing_context",
  uncertain_classification: "review.issue.uncertain_classification",
});

export const acceptanceLabel = lookupKey({
  not_selected: "review.acceptance.not_selected",
  selectable: "review.acceptance.selectable",
  blocked: "review.acceptance.blocked",
  accepted: "review.acceptance.accepted",
  registered: "review.acceptance.registered",
  discarded: "review.acceptance.discarded",
  withdrawn: "review.acceptance.withdrawn",
  restored: "review.acceptance.restored",
  reviewable: "review.acceptance.reviewable",
});

export const anchorPurposeLabel = lookupKey({
  unit: "review.purpose.unit",
  source_title: "review.purpose.source_title",
  source_label: "review.purpose.source_label",
  reference: "review.purpose.reference",
  relation_evidence: "review.purpose.relation_evidence",
  diagnostic_evidence: "review.purpose.diagnostic_evidence",
  selection: "review.purpose.selection",
  semantic_evidence: "review.purpose.semantic_evidence",
});
