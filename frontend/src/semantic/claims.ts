/**
 * Claim-by-claim review model: splits a semantic object into the claims a
 * reader can check against the source one by one (assumptions, statement,
 * guards, branch conclusions, exclusions, conventions…), each with the spans
 * it cites itself. A learner need not understand the mathematics yet, only
 * whether a claim and its quoted source say the same thing. Pure; no DOM.
 */
import { t } from "../i18n";
import type { ProposalAnchor } from "../review/proposal-model";

type Json = Record<string, unknown>;
const str = (value: unknown): string | null => (typeof value === "string" ? value : null);
const obj = (value: unknown): Json | null =>
  value !== null && typeof value === "object" && !Array.isArray(value) ? (value as Json) : null;
const arr = (value: unknown): Json[] =>
  Array.isArray(value) ? value.filter((v): v is Json => v !== null && typeof v === "object") : [];

export interface SemanticClaim {
  /** Where the claim sits in the object, e.g. "Branch · rational · Conclusion". */
  label: string;
  /** Full claim text (markdown + TeX), never truncated. */
  text: string;
  /** Spans the claim cites (without `$new:`). */
  evidenceRefs: string[];
  /** Backend anchors found for `evidenceRefs`, in the same order. */
  anchors: ProposalAnchor[];
}

function spanRefs(...sources: unknown[]): string[] {
  for (const source of sources) {
    const rec = obj(source);
    const raw = Array.isArray(rec?.evidence_spans)
      ? (rec.evidence_spans as unknown[])
      : Array.isArray(rec?.source_spans)
        ? (rec.source_spans as unknown[])
        : [];
    const refs = raw
      .map(str)
      .filter((ref): ref is string => !!ref)
      .map(ref => ref.replace(/^\$new:/, ""));
    if (refs.length > 0) return [...new Set(refs)];
  }
  return [];
}

/** Every checkable claim of a semantic object (effective payload after an edit). */
export function semanticClaims(kind: string, body: Json, anchors: ProposalAnchor[] = []): SemanticClaim[] {
  const byRef = new Map<string, ProposalAnchor>();
  for (const anchor of anchors) {
    byRef.set(anchor.span_ref, anchor);
    if (anchor.span_id && !byRef.has(anchor.span_id)) byRef.set(anchor.span_id, anchor);
  }
  const claims: SemanticClaim[] = [];
  const push = (label: string, text: string | null, ...evidenceSources: unknown[]) => {
    if (!text || !text.trim()) return;
    const evidenceRefs = spanRefs(...evidenceSources);
    claims.push({ label, text, evidenceRefs, anchors: evidenceRefs.flatMap(ref => byRef.get(ref) ?? []) });
  };
  const structured = (label: string, value: unknown, ...fallback: unknown[]) =>
    push(label, str(obj(value)?.text), value, ...fallback);
  const assumptions = (prefix: string, list: unknown, ...fallback: unknown[]) => {
    for (const item of arr(list)) structured(`${prefix}${t("semantic.claim.assumption")}`, item, ...fallback);
  };

  if (kind === "semantic_entity") {
    for (const [section, isSchema] of [[obj(body.declaration), false], [obj(body.problem_schema), true]] as const) {
      if (!section) continue;
      assumptions("", section.assumptions);
      structured(t("semantic.claim.statement"), section.statement);
      structured(t("semantic.claim.definiens"), section.definiens);
      structured(t("semantic.claim.task"), section.task);
      for (const guard of arr(section.guards)) {
        structured(t("semantic.claim.guard", { name: str(guard.label) ?? str(guard.guard_id) ?? "?" }), guard.predicate, guard);
      }
      for (const branch of arr(section.branches)) {
        const name = t("semantic.claim.branch", { name: str(branch.label) ?? str(branch.branch_id) ?? "?" });
        assumptions(`${name} · `, branch.assumptions, branch);
        structured(`${name} · ${t("semantic.claim.conclusion")}`, branch.conclusion, branch);
        if (isSchema) structured(`${name} · ${t("semantic.claim.task")}`, branch.task, branch);
      }
      for (const exclusion of arr(section.exclusions)) {
        const reason = str(exclusion.reason);
        const text = str(obj(exclusion.case)?.text);
        push(
          `${t("semantic.claim.exclusion")}${str(exclusion.kind) ? ` · ${str(exclusion.kind)}` : ""}`,
          text && reason ? `${text}\n\n${t("semantic.claim.reason", { reason })}` : text,
          exclusion.case,
          exclusion,
        );
      }
    }
    const mathObj = obj(body.mathematical_object);
    if (mathObj) {
      structured(t("semantic.e1.canonicalType"), mathObj.canonical_type);
      for (const prop of arr(mathObj.defining_properties)) structured(t("semantic.e1.property"), prop);
      for (const exclusion of arr(mathObj.exclusions)) {
        const reason = str(exclusion.reason);
        const text = str(obj(exclusion.case)?.text);
        push(
          `${t("semantic.claim.exclusion")}${str(exclusion.kind) ? ` · ${str(exclusion.kind)}` : ""}`,
          text && reason ? `${text}\n\n${t("semantic.claim.reason", { reason })}` : text,
          exclusion.case,
          exclusion,
        );
      }
    }
    const proof = obj(body.proof);
    if (proof) {
      assumptions("", proof.required_assumptions);
      for (const step of arr(proof.outline_steps)) {
        structured(t("semantic.e1.step", { name: str(step.label) ?? str(step.step_id) ?? "?" }), step.summary, step);
      }
    }
    const method = obj(body.method_pattern);
    if (method) {
      for (const guard of arr(method.applicability_guards)) {
        structured(t("semantic.claim.guard", { name: str(guard.label) ?? str(guard.guard_id) ?? "?" }), guard.predicate, guard);
      }
      structured(t("semantic.e1.inputContract"), method.input_contract);
      structured(t("semantic.e1.outputContract"), method.output_contract);
      for (const step of arr(method.skeleton_steps)) {
        structured(t("semantic.e1.step", { name: str(step.label) ?? str(step.step_id) ?? "?" }), step.summary, step);
      }
      for (const cue of arr(method.trigger_cues)) structured(t("semantic.e1.cue"), cue);
      for (const exclusion of arr(method.exclusions)) {
        const reason = str(exclusion.reason);
        const text = str(obj(exclusion.case)?.text);
        push(
          `${t("semantic.claim.exclusion")}${str(exclusion.kind) ? ` · ${str(exclusion.kind)}` : ""}`,
          text && reason ? `${text}\n\n${t("semantic.claim.reason", { reason })}` : text,
          exclusion.case,
          exclusion,
        );
      }
    }
  } else if (kind === "debt") {
    push(t("semantic.claim.obligation"), str(body.obligation), body);
  } else if (kind === "dialect_scope") {
    for (const convention of arr(body.conventions)) {
      push(t("semantic.claim.convention", { key: str(convention.key) ?? "?" }), str(convention.text), convention);
    }
    for (const symbol of arr(body.local_symbols)) {
      const meaning = str(symbol.meaning);
      push(t("semantic.claim.symbol", { symbol: str(symbol.symbol) ?? "?" }), meaning ? `${str(symbol.symbol) ?? ""}: ${meaning}` : null, symbol);
    }
  } else if (kind === "proof_context") {
    for (const asm of arr(body.introduced_assumptions)) {
      structured(t("semantic.e2.claimAssumption", { id: str(asm.assumption_id) ?? "?" }), asm.surface_statement, asm);
    }
  } else if (kind === "proof_transition") {
    const tk = str(body.transition_kind) ?? "other";
    const op = str(body.operator_label);
    const note = str(body.plain_note);
    push(t("semantic.e2.claimStep", { kind: tk }), op && note ? `${op}\n\n${note}` : op, body);
  } else if (kind === "expression_candidate") {
    const latex = str(body.surface_latex)?.trim();
    push(t("semantic.e2.claimExpression"), latex ? `$${latex}$` : null, body);
  } else if (kind === "evidence") {
    const ek = str(body.evidence_kind) ?? "evidence";
    const summary = str(body.summary);
    const ws = obj(body.witness_summary);
    const parts: string[] = [];
    if (summary) parts.push(summary);
    if (ws) {
      const exp = str(ws.expected_if_valid);
      const act = str(ws.actual);
      if (exp) parts.push(`${t("semantic.e3.expectedIfValid")}: ${exp}`);
      if (act) parts.push(`${t("semantic.e3.actual")}: ${act}`);
    }
    if (parts.length > 0) {
      push(t("semantic.e3.claimEvidence", { kind: ek }), parts.join("\n\n"), body);
    }
  } else if (kind === "theory_adapter") {
    for (const entry of arr(body.symbol_map)) {
      const sym = str(entry.source_symbol) ?? "?";
      const sid = str(entry.source_symbol_id);
      structured(
        t("semantic.e3.claimAdapterSymbol", { symbol: sid ? `${sym} (#${sid})` : sym }),
        entry.target_expr,
        entry,
      );
    }
    for (const lost of arr(body.lost_information)) {
      const short = str(lost.short) ?? "";
      const claim = str(lost.claim);
      if (claim) push(t("semantic.e3.claimAdapterLoss", { short }), claim, body);
    }
  } else if (kind === "operational_profile") {
    const cost = str(body.cost_notes) ?? str(body.description);
    if (cost) push(t("semantic.e3.claimProfile"), cost, body);
  } else if (kind === "inference") {
    const lvl = str(body.level) ?? "tactic_level";
    const textParts = [str(body.operator_label), str(body.plain_note)].filter(Boolean);
    if (textParts.length > 0) {
      push(t("semantic.e4.claimInference", { level: lvl }), textParts.join("\n\n"), body);
    }
  } else if (kind === "transport") {
    structured(t("semantic.e4.claimTransportForward"), body.forward_map, body);
    if (body.reverse_map) structured(t("semantic.e4.claimTransportReverse"), body.reverse_map, body);
    for (const g of arr(body.preconditions)) {
      const gid = str(g.label) ?? str(g.guard_id) ?? "?";
      structured(t("semantic.e4.claimTransportGuard", { id: gid }), g.predicate, g);
    }
    for (const lost of arr(body.lost_information)) {
      const short = str(lost.short) ?? "";
      const claim = str(lost.claim);
      if (claim) push(t("semantic.e4.claimTransportLoss", { short }), claim, body);
    }
  } else if (kind === "macro") {
    structured(t("semantic.e4.claimMacroContract"), body.contract, body);
  }
  return claims;
}
