/**
 * 审核页的语义层模型（契约 S9.2）：把提案里的共享对象、对齐线、一笔账、约定卡
 * 变成白话卡片，并挑出不阻塞的审核项。纯函数，便于单测；不显示 JSON。
 */
import { texToPlain, truncatePlain } from "../graph/tex-plain";
import { hasMessage, t } from "../i18n";
import type { PendingChangeSet, ProposalDiagnostic, ProposedObject } from "../review/proposal-model";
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
  representationBindingPlainLabel,
  reviewItemLabel,
  SEMANTIC_PROPOSAL_KINDS,
  SEMANTIC_REVIEW_CODES,
  semanticKindLabel,
  semanticObjectNoun,
} from "./labels";
import {
  computeSemanticEditDiff,
  declarationKindLabel,
  effectiveProposalPayload,
  formatTermIndexEntry,
} from "./semantic-diff";

type Json = Record<string, unknown>;
const str = (value: unknown): string | null => (typeof value === "string" ? value : null);
const arr = (value: unknown): Json[] =>
  Array.isArray(value) ? value.filter((v): v is Json => v !== null && typeof v === "object") : [];

const cleanPlain = (value: string, max = 80): string =>
  truncatePlain(texToPlain(value).replace(/[{}]/g, ""), max);

export interface SemanticReviewCard {
  localRef: string;
  kind: string;
  op: string;
  noun: string;
  title: string;
  /** 白话说明行（纯文字 / Unicode 数学符号，不含花括号）。 */
  lines: string[];
  /** 这张卡引用的全部原文片段（去掉 `$new:` 后的 `span_ref` 或稳定 id）。 */
  evidenceRefs: string[];
  /** 这张卡上的审核项（warn / info）与阻塞诊断。 */
  diagnostics: ProposalDiagnostic[];
  /** 已暂存的稳定 id（有的话）。 */
  stagedId: string | null;
}

export function collectSemanticSpanRefs(value: unknown, out: string[] = []): string[] {
  if (!value || typeof value !== "object") return out;
  if (Array.isArray(value)) {
    for (const item of value) collectSemanticSpanRefs(item, out);
    return out;
  }
  const map = value as Json;
  for (const [key, child] of Object.entries(map)) {
    if (key === "evidence_spans" && Array.isArray(child)) {
      for (const raw of child) {
        if (typeof raw !== "string") continue;
        const ref = raw.replace(/^\$new:/, "");
        if (ref && !out.includes(ref)) out.push(ref);
      }
    } else {
      collectSemanticSpanRefs(child, out);
    }
  }
  return out;
}

function basePayloadOf(item: PendingChangeSet, object: ProposedObject): Json | null {
  if (!object.target_id) return null;
  return item.baseObjects?.[object.target_id]?.payload ?? null;
}

function bodyOf(item: PendingChangeSet, object: ProposedObject): Json {
  return effectiveProposalPayload(object, basePayloadOf(item, object));
}

/** 提案里的一个引用 → 显示名：`$new:x` 用本提案里的对象，已有 id 用后端给的标题。 */
export function refTitle(item: PendingChangeSet, ref: string | null): string {
  if (!ref) return "—";
  const local = ref.replace(/^\$new:/, "");
  const object = (item.proposal.proposed_objects ?? []).find((candidate) => candidate.local_ref === local);
  if (object) {
    const body = bodyOf(item, object);
    if (object.kind === "semantic_entity" || object.kind === "representation_core") return cleanPlain(entityPlainLabel(body), 60);
    if (object.kind === "representation_binding") return cleanPlain(representationBindingPlainLabel(body), 60);
    if (PROOF_LOCAL_PROPOSAL_KINDS.has(object.kind)) return cleanPlain(proofLocalPlainLabel(object.kind, body), 60);
    if (E3_PROPOSAL_KINDS.has(object.kind)) return cleanPlain(e3PlainLabel(object.kind, body), 60);
    if (E4_PROPOSAL_KINDS.has(object.kind)) return cleanPlain(e4PlainLabel(object.kind, body), 60);
    const named = str(body.display_title) ?? str(body.label) ?? str(body.obligation);
    return named ? cleanPlain(named, 60) : local;
  }
  const resolved = item.targetTitles?.[ref];
  if (resolved) return cleanPlain(resolved, 60);
  return ref.length > 32 ? `${ref.slice(0, 24)}…` : ref;
}

function lineFor(item: PendingChangeSet, object: ProposedObject, body: Json): { title: string; lines: string[] } {
  const lines: string[] = [];
  if (object.op === "edit") {
    const diffs = computeSemanticEditDiff(object.kind, basePayloadOf(item, object), object.changes ?? null, (r) =>
      refTitle(item, r),
    );
    for (const diff of diffs) lines.push(diff.plainSummary);
  }
  switch (object.kind) {
    case "semantic_entity": {
      if (object.op === "create") {
        if (body.semantic_kind) lines.push(semanticKindLabel(str(body.semantic_kind)));
        if (body.home_theory) lines.push(t("semantic.reviewCard.homeTheory", { target: refTitle(item, str(body.home_theory)) }));
        const decl = body.declaration as Json | undefined;
        if (decl) {
          const stmt = (decl.statement ?? decl.definiens) as Json | undefined;
          if (stmt && str(stmt.text)) {
            lines.push(t("review.colonPair", {
              label: declarationKindLabel(str(decl.declaration_kind)),
              value: cleanPlain(str(stmt.text)!, 72),
            }));
          }
          const branches = arr(decl.branches);
          if (branches.length > 0) {
            lines.push(`${t("semantic.s2.branchCount", { count: branches.length })}: ${branches.map((b) => str(b.label) ?? str(b.branch_id) ?? "").filter(Boolean).join(" / ")}`);
          }
          const exclusions = arr(decl.exclusions);
          if (exclusions.length > 0) {
            lines.push(t("semantic.s2.exclusionCount", { count: exclusions.length }));
          }
        }
        const schema = body.problem_schema as Json | undefined;
        if (schema) {
          const task = schema.task as Json | undefined;
          if (task && str(task.text)) lines.push(t("semantic.reviewCard.task", { text: cleanPlain(str(task.text)!, 72) }));
          const branches = arr(schema.branches);
          if (branches.length > 0) lines.push(t("semantic.s2.branchCount", { count: branches.length }));
        }
        const mathObj = body.mathematical_object as Json | undefined;
        if (mathObj) {
          const ct = mathObj.canonical_type as Json | undefined;
          if (ct && str(ct.text)) lines.push(`${t("semantic.e1.canonicalType")}: ${cleanPlain(str(ct.text)!, 72)}`);
          if (str(mathObj.defining_declaration)) lines.push(`${t("semantic.e1.definingDeclaration")}: ${refTitle(item, str(mathObj.defining_declaration))}`);
        }
        const proof = body.proof as Json | undefined;
        if (proof) {
          if (str(proof.target_declaration)) lines.push(`${t("semantic.e1.targetDeclaration")}: ${refTitle(item, str(proof.target_declaration))}`);
          const steps = arr(proof.outline_steps);
          if (steps.length > 0) lines.push(t("semantic.e1.stepCount", { count: steps.length }));
          const transitions = Array.isArray(proof.transition_refs) ? proof.transition_refs.length : 0;
          if (transitions > 0) lines.push(t("semantic.e2.transitionCount", { count: transitions }));
        }
        const method = body.method_pattern as Json | undefined;
        if (method) {
          const inp = method.input_contract as Json | undefined;
          if (inp && str(inp.text)) lines.push(`${t("semantic.e1.inputContract")}: ${cleanPlain(str(inp.text)!, 72)}`);
          const instances = Array.isArray(method.instance_refs) ? method.instance_refs.length : 0;
          if (instances > 0) lines.push(t("semantic.e1.instanceCount", { count: instances }));
        }
        if (!decl && !schema && !mathObj && !proof && !method && str(body.description)) {
          lines.push(t("semantic.reviewCard.description", { text: cleanPlain(str(body.description)!, 72) }));
        }
        const aliases = Array.isArray(body.aliases) ? body.aliases.map(str).filter((v): v is string => !!v) : [];
        if (aliases.length) lines.push(t("semantic.reviewCard.aliases", { items: aliases.map((a) => cleanPlain(a, 24)).join(t("review.sep.list")) }));
        for (const convention of arr(body.conventions)) {
          if (str(convention.text)) lines.push(t("semantic.reviewCard.convention", { text: cleanPlain(str(convention.text)!, 72) }));
        }
        const baseline = body.mathlib_baseline as Json | null | undefined;
        if (baseline && str(baseline.decl)) {
          lines.push(t("semantic.common.mathlibFmt", { decl: str(baseline.decl)!, status: baselineStatusLabel(str(baseline.status)) }));
        } else if (baseline) {
          lines.push(t("semantic.reviewCard.mathlibNone"));
        }
      }
      const title =
        object.op === "create"
          ? cleanPlain(entityPlainLabel(body), 64)
          : refTitle(item, object.target_id ?? null);
      return { title, lines };
    }
    case "alignment": {
      const plain = cleanPlain(alignmentPlainLabel(body), 64);
      if (object.op === "create") {
        if (body.status) {
          lines.push(t("semantic.reviewCard.alignStatus", { status: alignmentStatusLabel(str(body.status)) }));
        }
        const targetBranches = Array.isArray(body.target_branches)
          ? body.target_branches.map(str).filter((v): v is string => !!v)
          : [];
        if (targetBranches.length > 0) {
          lines.push(`${t("semantic.s2.targetBranches")}: ${targetBranches.join(", ")}`);
        }
        for (const entry of arr(body.parameter_map)) {
          if (str(entry.map)) lines.push(t("semantic.reviewCard.paramMap", { text: cleanPlain(str(entry.map)!, 72) }));
        }
        for (const entry of arr(body.term_index_map)) {
          lines.push(cleanPlain(formatTermIndexEntry(entry), 80));
        }
        for (const lost of arr(body.lost_information)) {
          if (str(lost.short)) {
            const dir = lost.direction ? t("review.amend.reasonParen", { reason: lostDirectionLabel(str(lost.direction)) }) : "";
            lines.push(t("semantic.reviewCard.lost", { text: cleanPlain(str(lost.short)!, 60), dir }));
          }
        }
        for (const req of arr(body.required_assumptions)) {
          if (str(req.text)) lines.push(t("semantic.reviewCard.reqAssumption", { text: cleanPlain(str(req.text)!, 64) }));
        }
      }
      const title =
        object.op === "create"
          ? `${formatAlignmentSource(body.source, (r) => refTitle(item, r))} —${plain}→ ${refTitle(item, str(body.target))}`
          : refTitle(item, object.target_id ?? null);
      return { title, lines };
    }
    case "debt": {
      if (object.op === "create") {
        if (str(body.quantifier)) lines.push(t("semantic.reviewCard.quantifier", { text: cleanPlain(str(body.quantifier)!, 48) }));
        if (body.failure_mode) lines.push(t("semantic.detail.failureIfUnpaid", { mode: failureModeLabel(str(body.failure_mode)) }));
        if (body.status) lines.push(debtStatusLabel(str(body.status)));
        if (body.attached_to) lines.push(t("semantic.reviewCard.attachedTo", { target: refTitle(item, str(body.attached_to)) }));
      }
      const rawTitle = str(body.obligation) ?? refTitle(item, object.target_id ?? null);
      return { title: cleanPlain(rawTitle, 64), lines };
    }
    case "representation_core": {
      if (object.op === "create") {
        if (body.home_theory) lines.push(t("semantic.reviewCard.homeTheory", { target: refTitle(item, str(body.home_theory)) }));
        const carrier = body.carrier as Json | undefined;
        if (carrier && str(carrier.text)) {
          lines.push(`${t("semantic.s3.carrier")}: ${cleanPlain(str(carrier.text)!, 72)}`);
        }
        const ops = arr(body.operations);
        if (ops.length > 0) {
          lines.push(`${t("semantic.s3.operationsHeading")}: ${ops.map((op) => str(op.name) ?? "").filter(Boolean).join(", ")}`);
        }
        const baseline = body.mathlib_baseline as Json | null | undefined;
        if (baseline && str(baseline.decl)) {
          lines.push(t("semantic.common.mathlibFmt", { decl: str(baseline.decl)!, status: baselineStatusLabel(str(baseline.status)) }));
        } else if (baseline) {
          lines.push(t("semantic.common.baselineNone"));
        }
      }
      const title =
        object.op === "create"
          ? cleanPlain(entityPlainLabel(body), 64)
          : refTitle(item, object.target_id ?? null);
      return { title, lines };
    }
    case "representation_binding": {
      const plain = cleanPlain(representationBindingPlainLabel(body), 64);
      if (object.op === "create") {
        if (body.status) lines.push(alignmentStatusLabel(str(body.status)));
        for (const entry of arr(body.symbol_map)) {
          const dst = entry.target_expr as Json | undefined;
          if (str(entry.local_symbol) && dst && str(dst.text)) {
            lines.push(`${str(entry.local_symbol)} -> ${cleanPlain(str(dst.text)!, 56)}`);
          }
        }
      }
      const title =
        object.op === "create"
          ? `${refTitle(item, str(body.dialect_scope))} —${plain}→ ${refTitle(item, str(body.representation))}`
          : refTitle(item, object.target_id ?? null);
      return { title, lines };
    }
    case "proof_context": {
      if (object.op === "create") {
        lines.push(t("semantic.e2.immutableBadge"));
        const locals = arr(body.introduced_locals).length;
        const asms = arr(body.introduced_assumptions).length;
        if (locals > 0) lines.push(t("semantic.e2.localCount", { count: locals }));
        if (asms > 0) lines.push(t("semantic.e2.assumptionCount", { count: asms }));
        if (str(body.parent_context)) lines.push(`${t("semantic.e2.parentContext")}: ${refTitle(item, str(body.parent_context))}`);
      }
      const title = object.op === "create" ? cleanPlain(proofLocalPlainLabel(object.kind, body), 64) : refTitle(item, object.target_id ?? null);
      return { title, lines };
    }
    case "proof_state": {
      if (object.op === "create") {
        const sk = str(body.state_kind) === "closed" ? "semantic.e2.state.closed" : "semantic.e2.state.open";
        lines.push(`${t(sk)} · ${t("semantic.e2.unverifiedBadge")}`);
        const goals = Array.isArray(body.goals) ? body.goals.length : 0;
        if (goals > 0) lines.push(t("semantic.e2.goalCount", { count: goals }));
        if (str(body.context)) lines.push(`${t("semantic.e2.context")}: ${refTitle(item, str(body.context))}`);
      }
      const title = object.op === "create" ? cleanPlain(proofLocalPlainLabel(object.kind, body), 64) : refTitle(item, object.target_id ?? null);
      return { title, lines };
    }
    case "proof_transition": {
      if (object.op === "create") {
        const tk = str(body.transition_kind) ?? "other";
        lines.push(`${tk} · ${t("semantic.e2.unverifiedBadge")}`);
        const ins = Array.isArray(body.input_states) ? body.input_states.map(str).filter((v): v is string => !!v) : [];
        const outs = Array.isArray(body.output_states) ? body.output_states.map(str).filter((v): v is string => !!v) : [];
        if (ins.length > 0 || outs.length > 0) {
          lines.push(`${ins.map((r) => refTitle(item, r)).join(", ")} -> ${outs.map((r) => refTitle(item, r)).join(", ") || "∅"}`);
        }
      }
      const title = object.op === "create" ? cleanPlain(proofLocalPlainLabel(object.kind, body), 64) : refTitle(item, object.target_id ?? null);
      return { title, lines };
    }
    case "expression_candidate": {
      if (object.op === "create") {
        const status = str(body.candidate_status) ?? "parsed";
        lines.push(t(`semantic.e2.exprStatus.${status}` as Parameters<typeof t>[0]));
        if (str(body.proof_context)) lines.push(`${t("semantic.e2.context")}: ${refTitle(item, str(body.proof_context))}`);
      }
      const title = object.op === "create" ? cleanPlain(proofLocalPlainLabel(object.kind, body), 64) : refTitle(item, object.target_id ?? null);
      return { title, lines };
    }
    case "evidence": {
      if (object.op === "create") {
        const ek = str(body.evidence_kind) ?? "";
        const ekKey = `semantic.e3.evidenceKind.${ek}`;
        const tag = str(body.verification_tag);
        const tagKey = tag ? `semantic.e3.tag.${tag}` : "";
        const head = hasMessage(ekKey) ? t(ekKey) : ek;
        lines.push(tag && hasMessage(tagKey) ? `${head} · ${t(tagKey)}` : head);
        const supports = Array.isArray(body.supports) ? body.supports.map(str).filter((v): v is string => !!v) : [];
        if (supports.length > 0) lines.push(`${t("semantic.e3.supports")}: ${supports.map((r) => refTitle(item, r)).join(", ")}`);
        const broken = Array.isArray(body.broken_guards) ? body.broken_guards.map(str).filter((v): v is string => !!v) : [];
        if (broken.length > 0) lines.push(`${t("semantic.e3.brokenGuards")}: ${broken.join(", ")}`);
      }
      const title = object.op === "create" ? cleanPlain(e3PlainLabel(object.kind, body), 64) : refTitle(item, object.target_id ?? null);
      return { title, lines };
    }
    case "operational_profile": {
      if (object.op === "create") {
        const meta = [str(body.granularity), str(body.audience_kind)].filter(Boolean).join(" · ");
        if (meta) lines.push(meta);
        if (str(body.representation_core)) lines.push(`${t("semantic.s3.representationCore")}: ${refTitle(item, str(body.representation_core))}`);
      }
      const title = object.op === "create" ? cleanPlain(e3PlainLabel(object.kind, body), 64) : refTitle(item, object.target_id ?? null);
      return { title, lines };
    }
    case "theory_adapter": {
      if (object.op === "create") {
        const dir = str(body.directionality) ?? "";
        const dKey = `semantic.e3.directionality.${dir}`;
        if (dir) lines.push(hasMessage(dKey) ? t(dKey) : dir);
        if (str(body.source) && str(body.target_theory)) {
          lines.push(`${refTitle(item, str(body.source))} → ${refTitle(item, str(body.target_theory))}`);
        }
        const lost = arr(body.lost_information).length;
        if (lost > 0) lines.push(`${t("semantic.e3.claimAdapterLoss", { short: String(lost) })}`);
      }
      const title = object.op === "create" ? cleanPlain(e3PlainLabel(object.kind, body), 64) : refTitle(item, object.target_id ?? null);
      return { title, lines };
    }
    case "inference": {
      if (object.op === "create") {
        const lvl = str(body.level) ?? "tactic_level";
        const lKey = `semantic.e4.level.${lvl}`;
        const cert = str(body.certification_status) ?? "candidate";
        const cKey = `semantic.e4.cert.${cert}`;
        lines.push(`AND · ${hasMessage(lKey) ? t(lKey) : lvl} · ${hasMessage(cKey) ? t(cKey) : cert}`);
        const pre = Array.isArray(body.premises) ? body.premises.map(str).filter((v): v is string => !!v) : [];
        lines.push(`${pre.length ? pre.map((r) => refTitle(item, r)).join(" ∧ ") : "⊤"} → ${refTitle(item, str(body.conclusion))}`);
      }
      const title = object.op === "create" ? cleanPlain(e4PlainLabel(object.kind, body), 64) : refTitle(item, object.target_id ?? null);
      return { title, lines };
    }
    case "transport": {
      if (object.op === "create") {
        const tier = str(body.transport_tier) ?? "";
        const tKey = `semantic.e4.tier.${tier}`;
        const arrow = tier === "equivalence" ? "⇄" : "→";
        if (tier) lines.push(hasMessage(tKey) ? t(tKey) : tier);
        lines.push(`${refTitle(item, str(body.source_representation))} ${arrow} ${refTitle(item, str(body.target_representation))}`);
      }
      const title = object.op === "create" ? cleanPlain(e4PlainLabel(object.kind, body), 64) : refTitle(item, object.target_id ?? null);
      return { title, lines };
    }
    case "macro": {
      if (object.op === "create") {
        const ext = str(body.extension_kind) ?? "";
        const eKey = `semantic.e4.ext.${ext}`;
        const meta = [hasMessage(eKey) ? t(eKey) : ext, str(body.scope)].filter(Boolean).join(" · ");
        if (meta) lines.push(meta);
        const exp = arr(body.expansion_refs).length;
        if (exp > 0) lines.push(`${t("semantic.e4.expansionRefs")}: ${exp}`);
      }
      const title = object.op === "create" ? cleanPlain(e4PlainLabel(object.kind, body), 64) : refTitle(item, object.target_id ?? null);
      return { title, lines };
    }
    default: {
      if (object.op === "create") {
        for (const convention of arr(body.conventions)) {
          if (str(convention.text)) lines.push(cleanPlain(str(convention.text)!, 72));
        }
        const symbols = arr(body.local_symbols);
        if (symbols.length > 0) {
          lines.push(`${t("semantic.s3.localSymbolsHeading")}: ${symbols.map((s) => str(s.symbol) ?? "").filter(Boolean).join(", ")}`);
        }
        if (body.anchor_unit) lines.push(t("semantic.reviewCard.appliesTo", { target: refTitle(item, str(body.anchor_unit)) }));
      }
      const rawTitle = str(body.label) ?? refTitle(item, object.target_id ?? null);
      return { title: cleanPlain(rawTitle, 64), lines };
    }
  }
}

export function semanticReviewCards(item: PendingChangeSet): SemanticReviewCard[] {
  const diagnostics = item.result.diagnostics ?? [];
  return (item.proposal.proposed_objects ?? [])
    .filter((object) => SEMANTIC_PROPOSAL_KINDS.has(object.kind))
    .map((object) => {
      const body = bodyOf(item, object);
      let title: string;
      let lines: string[];
      if (object.op === "retire") {
        title = refTitle(item, object.target_id ?? null);
        const cascades: string[] = object.target_id ? (item.retireCascades?.[object.target_id] ?? []) : [];
        lines = [t("semantic.reviewCard.retireNote")];
        if (cascades.length > 0) {
          lines.push(t("semantic.reviewCard.retireCascades", {
            count: cascades.length,
            items: cascades.map((id: string) => refTitle(item, id)).join(t("review.sep.list")),
          }));
        }
      } else {
        ({ title, lines } = lineFor(item, object, body));
      }
      const evidenceSource =
        object.op === "create"
          ? object.payload
          : { ...(basePayloadOf(item, object) ?? {}), ...(object.changes ?? {}) };
      return {
        localRef: object.local_ref,
        kind: object.kind,
        op: object.op,
        noun: semanticObjectNoun(object.kind),
        title,
        lines,
        evidenceRefs: collectSemanticSpanRefs(evidenceSource),
        diagnostics: diagnostics.filter((diagnostic) => diagnostic.local_ref === object.local_ref),
        stagedId: item.result.staged_ids?.[object.local_ref] ?? object.target_id ?? null,
      };
    });
}

/** 不针对某个对象的语义审核项（例如一个提案涉及多个目标）。 */
export function proposalLevelReviewItems(item: PendingChangeSet): ProposalDiagnostic[] {
  return (item.result.diagnostics ?? []).filter(
    (diagnostic) => !diagnostic.local_ref && SEMANTIC_REVIEW_CODES.has(diagnostic.code),
  );
}

export function reviewItemText(diagnostic: ProposalDiagnostic): string {
  return reviewItemLabel(diagnostic.code) || diagnostic.message;
}

export function reviewItemCode(diagnostic: ProposalDiagnostic): string {
  return `${diagnostic.level ?? "error"}:${diagnostic.code}`;
}
