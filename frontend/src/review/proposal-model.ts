/**
 * Pure model of the 「提案」 review source (Phase2 staged change sets).
 *
 * Everything here is derived from what the backend returns; the frontend
 * never builds an investigation id, never assembles map nodes and never
 * decides acceptability — it only groups, selects and explains.
 */
import type { ServesView } from "../inquiry/api";
import type { OriginDraftProvenance } from "../map-edit/types";
import type { AnchoredMarkdown } from "../reader/selection";
import { alignmentPlainLabel, entityPlainLabel, representationBindingPlainLabel, reviewItemLabel } from "../semantic/labels";
import { collectSemanticSpanRefs } from "../semantic/review-model";
import { effectiveProposalPayload, unwrapFieldChange } from "../semantic/semantic-diff";
import { t, type MessageKey } from "../i18n";
import { relationLabel } from "./labels";
import type { DiscoveryOutcome, SourceReviewAnchor, SourceReviewProjection, SourceReviewUnit } from "./types";

export interface ChangeSetSelection {
  change_set_id: string;
  version: number;
  proposal_fingerprint: string;
}

export interface ChangeSetRef {
  changeSetId: string;
  version: number;
  referencedIds?: string[];
}

export interface ProposalDebt {
  kind?: string;
  code?: string;
  message?: string;
  local_ref?: string | null;
  value?: unknown;
}

export interface ProposalDiagnostic {
  level?: string;
  code: string;
  message: string;
  local_ref?: string | null;
  /** Existing (head or staged) object the diagnostic is about. */
  target_id?: string | null;
}

/** One Markdown anchor of a proposal, resolved by the backend. */
export interface ProposalAnchor {
  /** Local ref (without `$new:`) of a span this version creates, or the stable id it references. */
  span_ref: string;
  span_id: string | null;
  /** `new`: created by this version · `head`: already in the map · `staged`: created by another staged version. */
  origin: "new" | "head" | "staged" | string;
  artifact: string;
  conversion: string | null;
  range: { start: number; end: number };
  block_ids: string[];
  page: { pdf_page_index: number; page_number: number } | null;
  granularity: string | null;
  excerpt: string;
  /** `excerpt` was read from the snapshot at `range` on the backend. */
  verified: boolean;
  /** Block ids and page come from the compiled operations. */
  compiled: boolean;
}

export interface HistoryVersion {
  version: number;
  state: string;
  createdAt: string;
  proposedBy?: string;
  diagnostics: ProposalDiagnostic[];
  proposal?: PendingChangeSet["proposal"];
  decision?: Record<string, unknown> | null;
}

/** One independently reviewable item inside a staged proposal version (Slice 4). */
export interface ReviewAtomView {
  localRef: string;
  objectId: string | null;
  slot: "object" | "relation" | string;
  kind: string;
  op: string;
  dependsOn: string[];
  attachedSpans: string[];
  warningCodes: string[];
  lowRisk: boolean;
  defaultSelected: boolean;
}

export interface ItemPlan {
  investigationId: string;
  changeSetId: string;
  version: number;
  proposalFingerprint: string;
  baseCommit: string | null;
  selectedRefs: string[];
  remainingRefs: string[];
  willSplit: boolean;
  missingUpstream: ChangeSetRef[];
  impact: ImpactPlan;
  planFingerprint: string;
}

export interface ItemAcceptReceipt {
  commitId: string;
  changeSetId: string;
  version: number;
  acceptedRefs: string[];
  splitVersion: number | null;
  receipt: unknown;
}

export interface ItemRejectReceipt {
  changeSetId: string;
  version: number;
  rejectedRefs: string[];
  splitVersion: number | null;
  discardedDependents: ChangeSetRef[];
  blockedDependents: ChangeSetRef[];
}

export interface AmendedFieldDiff {
  field: string;
  isIdentity: boolean;
  isSubstantive?: boolean;
  before: unknown;
  after: unknown;
}

export interface ItemAmendmentSummary {
  amendedBy: string;
  fromVersion: number;
  localRef: string;
  objectId: string;
  kind: string;
  op: string;
  identityChanged: boolean;
  substantiveChanged?: boolean;
  reason?: string | null;
  diffs: AmendedFieldDiff[];
  amendedAt: string;
}

export interface AmendItemPreview {
  status: "staged" | "blocked" | string;
  localRef: string;
  objectId: string;
  kind: string;
  op: string;
  identityChanged: boolean;
  substantiveChanged?: boolean;
  diffs: AmendedFieldDiff[];
  diagnostics: ProposalDiagnostic[];
  retargetedDependents: ChangeSetRef[];
  blockedDependents: ChangeSetRef[];
}

export interface AmendItemReceipt {
  changeSetId: string;
  version: number;
  proposalFingerprint: string;
  localRef: string;
  objectId: string;
  identityChanged: boolean;
  substantiveChanged?: boolean;
  diffs: AmendedFieldDiff[];
  diagnostics: ProposalDiagnostic[];
  retargetedDependents: ChangeSetRef[];
  blockedDependents: ChangeSetRef[];
}

export interface BaseObjectView {
  kind: string;
  payload: Record<string, unknown>;
}

export interface ProposedObject {
  local_ref: string;
  kind: string;
  op: string;
  payload?: Record<string, unknown> | null;
  target_id?: string | null;
  changes?: Record<string, unknown> | null;
}

export interface ProposedRelation {
  local_ref: string;
  kind: string;
  op: string;
  relation?: string | null;
  source?: string | null;
  target?: string | null;
  evidence_spans?: string[];
  target_id?: string | null;
  changes?: Record<string, unknown> | null;
}

export interface PendingChangeSet {
  changeSetId: string;
  version: number;
  state: "staged" | "blocked" | string;
  investigationId: string;
  roundId: string;
  proposedBy: string;
  createdAt: string;
  proposalFingerprint: string;
  baseCommit: string | null;
  proposal: {
    rationale?: string;
    target_object?: string | null;
    origin_draft_id?: string | null;
    proposed_objects?: ProposedObject[];
    proposed_relations?: ProposedRelation[];
  };
  result: {
    debts?: ProposalDebt[];
    diagnostics?: ProposalDiagnostic[];
    staged_ids?: Record<string, string> | null;
    amendment?: ItemAmendmentSummary | null;
    user_amendments?: Record<string, ItemAmendmentSummary> | null;
  };
  dependencies: ChangeSetRef[];
  /** Server-resolved Markdown anchors (never rebuilt from the raw payload). */
  anchors?: ProposalAnchor[];
  /** Older versions of the same change set, newest first. */
  history?: HistoryVersion[];
  /** Titles of existing (head or staged) objects the proposal names: diagnostic targets, relation endpoints, parents, edit targets. */
  targetTitles?: Record<string, string>;
  /** Short human-readable title of `proposal.target_object` (resolved on the backend). */
  targetObjectTitle?: string | null;
  /** Payloads of existing / cross-proposal objects referenced by this version. */
  baseObjects?: Record<string, BaseObjectView>;
  /** Outstanding debts attached to `retire` targets that will become `obsolete`. */
  retireCascades?: Record<string, string[]>;
  /** The user's inquiries this version serves, or an exploration (learner layer). */
  serves?: ServesView;
  /** Original participatory working claim (`origin_draft_id`) when compiled from C1/C2. */
  originDraft?: OriginDraftProvenance | null;
  /** Independently reviewable atoms derived by the backend (Slice 4). */
  atoms?: ReviewAtomView[];
}

export interface ChangeSetQueue {
  investigationId: string;
  baseCommit: string | null;
  items: PendingChangeSet[];
}

export interface ImpactItem {
  object_id: string;
  kind: string;
  action: string;
  display_title?: string | null;
}

export interface ImpactPlan {
  plan_fingerprint: string;
  status: "ready" | "blocked" | string;
  base_commit: string | null;
  direct_changes: ImpactItem[];
  affected_objects: ImpactItem[];
  diagnostics: { code: string; message: string; object_id?: string | null }[];
  /** Pre-existing problems of untouched head objects; informational, never blocking. */
  head_issues?: { code: string; message: string; object_id?: string | null }[];
}

export interface BatchPlan {
  investigationId: string;
  baseCommit: string | null;
  selections: ChangeSetSelection[];
  impact: ImpactPlan;
  perChangeSet: { changeSetId: string; version: number; directChanges: ImpactItem[] }[];
  batchPlanFingerprint: string;
}

export interface ImpactPreview {
  changeSetId: string;
  version: number;
  plannedWith: ChangeSetRef[];
  impact: ImpactPlan;
}

export const keyOf = (item: { changeSetId: string; version: number }): string => `${item.changeSetId}@${item.version}`;

/** Same tie-break as the backend batch order: `(change_set_id, version)`, never `createdAt`. */
export function compareKeys(a: { changeSetId: string; version: number }, b: { changeSetId: string; version: number }): number {
  return a.changeSetId < b.changeSetId ? -1 : a.changeSetId > b.changeSetId ? 1 : a.version - b.version;
}

export function selectionOf(item: PendingChangeSet): ChangeSetSelection {
  return { change_set_id: item.changeSetId, version: item.version, proposal_fingerprint: item.proposalFingerprint };
}

export function titleOf(item: PendingChangeSet): string {
  const target = item.targetObjectTitle?.trim();
  if (target) return target;
  return item.proposal.rationale?.trim() || item.changeSetId.replace(/^mathscape:change-set\//, "").slice(0, 12);
}

/** Pending dependency keys of `item` (only those also pending in `items`). */
function pendingDependencies(items: PendingChangeSet[], item: PendingChangeSet): string[] {
  const known = new Set(items.map(keyOf));
  return item.dependencies.map(keyOf).filter(key => known.has(key));
}

/** key → keys of pending versions that directly depend on it. */
export function dependentsIndex(items: PendingChangeSet[]): Map<string, string[]> {
  const index = new Map<string, string[]>();
  for (const item of items) {
    for (const dependency of pendingDependencies(items, item)) {
      index.set(dependency, [...(index.get(dependency) ?? []), keyOf(item)]);
    }
  }
  return index;
}

function closure(start: string[], next: (key: string) => string[]): Set<string> {
  const seen = new Set<string>();
  const stack = [...start];
  while (stack.length) {
    const key = stack.pop()!;
    if (seen.has(key)) continue;
    seen.add(key);
    stack.push(...next(key));
  }
  return seen;
}

/** Transitive pending dependents of `keys` (excluding `keys`). */
export function transitiveDependents(items: PendingChangeSet[], keys: string[]): Set<string> {
  const index = dependentsIndex(items);
  const result = closure(keys.flatMap(key => index.get(key) ?? []), key => index.get(key) ?? []);
  for (const key of keys) result.delete(key);
  return result;
}

/** Transitive pending dependencies of `keys` (excluding `keys`). */
export function transitiveDependencies(items: PendingChangeSet[], keys: string[]): Set<string> {
  const byKey = new Map(items.map(item => [keyOf(item), item]));
  const deps = (key: string) => {
    const item = byKey.get(key);
    return item ? pendingDependencies(items, item) : [];
  };
  const result = closure(keys.flatMap(deps), deps);
  for (const key of keys) result.delete(key);
  return result;
}

const SEMANTIC_ATOM_KINDS = new Set([
  "semantic_entity",
  "alignment",
  "debt",
  "dialect_scope",
  "representation_core",
  "representation_binding",
  "proof_context",
  "proof_state",
  "proof_transition",
  "expression_candidate",
  "evidence",
  "operational_profile",
  "theory_adapter",
  "inference",
  "transport",
  "macro",
]);

const SEMANTIC_NODE_PROPOSAL_KINDS = new Set([
  "semantic_entity",
  "representation_core",
  "dialect_scope",
  "debt",
  "proof_context",
  "proof_state",
  "proof_transition",
  "expression_candidate",
  "evidence",
  "operational_profile",
  "theory_adapter",
  "inference",
  "transport",
  "macro",
]);

const SOURCE_REF_KEYS = new Set([
  "parent",
  "source",
  "target",
  "source_span",
  "source_spans",
  "evidence_spans",
  "candidate_targets",
]);

function collectDollarNewStrings(value: unknown, out: Set<string>): void {
  if (typeof value === "string") {
    if (value.startsWith("$new:") && value.length > 5) {
      const rest = value.slice(5);
      const hash = rest.indexOf("#");
      const local = hash >= 0 ? rest.slice(0, hash) : rest;
      if (local.length > 0) out.add(local);
    }
    return;
  }
  if (Array.isArray(value)) {
    for (const item of value) collectDollarNewStrings(item, out);
    return;
  }
  if (value && typeof value === "object") {
    for (const [key, child] of Object.entries(value as Record<string, unknown>)) {
      if (key === "local_ref") continue;
      collectDollarNewStrings(child, out);
    }
  }
}

function collectBareSourceRefs(
  value: unknown,
  atomRefs: Set<string>,
  spanRefs: Set<string>,
  out: Set<string>,
): void {
  const record = (text: string) => {
    if (text.startsWith("$new:") && text.length > 5) out.add(text.slice(5));
    else if (!text.startsWith("mathscape:") && (atomRefs.has(text) || spanRefs.has(text))) out.add(text);
  };
  if (Array.isArray(value)) {
    for (const item of value) collectBareSourceRefs(item, atomRefs, spanRefs, out);
    return;
  }
  if (!value || typeof value !== "object") return;
  for (const [key, child] of Object.entries(value as Record<string, unknown>)) {
    if (SOURCE_REF_KEYS.has(key)) {
      if (typeof child === "string") record(child);
      else if (Array.isArray(child)) {
        for (const item of child) if (typeof item === "string") record(item);
      } else if (child && typeof child === "object" && "value" in child) {
        const inner = (child as { value?: unknown }).value;
        if (typeof inner === "string") record(inner);
        else if (Array.isArray(inner)) {
          for (const item of inner) if (typeof item === "string") record(item);
        }
      }
    } else if (key !== "local_ref") {
      collectBareSourceRefs(child, atomRefs, spanRefs, out);
    }
  }
}

/**
 * Returns the backend-derived review atoms of a proposal, falling back to a
 * deterministic client derivation mirroring `review_atoms.rs` when `item.atoms`
 * is absent (e.g. legacy fixtures).
 */
export function reviewAtomsOf(item: PendingChangeSet): ReviewAtomView[] {
  if (Array.isArray(item.atoms)) return item.atoms;
  const objects = item.proposal.proposed_objects ?? [];
  const relations = item.proposal.proposed_relations ?? [];
  const stagedIds = item.result.staged_ids ?? {};
  const spanRefs = new Set<string>();
  const atomRefs = new Set<string>();
  for (const obj of objects) {
    if (obj.kind === "source_span") spanRefs.add(obj.local_ref);
    else atomRefs.add(obj.local_ref);
  }
  for (const rel of relations) atomRefs.add(rel.local_ref);

  const diagByRef = new Map<string, Set<string>>();
  const proposalWideWarns = new Set<string>();
  for (const diag of item.result.diagnostics ?? []) {
    if (diag.level !== "warn" && diag.level !== "error") continue;
    if (diag.code === "head_integrity") continue;
    if (diag.local_ref) {
      let set = diagByRef.get(diag.local_ref);
      if (!set) { set = new Set(); diagByRef.set(diag.local_ref, set); }
      set.add(diag.code);
    } else if (!diag.target_id) {
      proposalWideWarns.add(diag.code);
    }
  }

  const build = (
    raw: ProposedObject | ProposedRelation,
    slot: "object" | "relation",
    kind: string,
    op: string,
    targetId: string | null | undefined,
  ): ReviewAtomView => {
    const refs = new Set<string>();
    collectDollarNewStrings(raw, refs);
    if (!SEMANTIC_ATOM_KINDS.has(kind)) collectBareSourceRefs(raw, atomRefs, spanRefs, refs);
    refs.delete(raw.local_ref);
    const dependsOn = [...refs].filter(ref => atomRefs.has(ref)).sort();
    const attachedSpans = [...refs].filter(ref => spanRefs.has(ref)).sort();
    const warnings = new Set<string>(proposalWideWarns);
    for (const code of diagByRef.get(raw.local_ref) ?? []) warnings.add(code);
    for (const span of attachedSpans) for (const code of diagByRef.get(span) ?? []) warnings.add(code);
    const warningCodes = [...warnings].sort();
    const lowRisk = (kind === "source_unit" || kind === "source_relation") && op !== "retire" && warningCodes.length === 0;
    return {
      localRef: raw.local_ref,
      objectId: targetId ?? stagedIds[raw.local_ref] ?? null,
      slot,
      kind,
      op,
      dependsOn,
      attachedSpans,
      warningCodes,
      lowRisk,
      defaultSelected: lowRisk,
    };
  };

  const atoms: ReviewAtomView[] = [];
  for (const obj of objects) {
    if (obj.kind === "source_span") continue;
    atoms.push(build(obj, "object", obj.kind, obj.op || "create", obj.target_id));
  }
  for (const rel of relations) {
    atoms.push(build(rel, "relation", rel.kind || "source_relation", rel.op || "create", rel.target_id));
  }

  let changed = true;
  while (changed) {
    changed = false;
    const selected = new Set(atoms.filter(atom => atom.defaultSelected).map(atom => atom.localRef));
    for (const atom of atoms) {
      if (atom.defaultSelected && atom.dependsOn.some(dep => !selected.has(dep))) {
        atom.defaultSelected = false;
        changed = true;
      }
    }
  }
  return atoms;
}

/** D19: default-checked atoms inside one proposal (warning-free source-layer items only). */
export function defaultAtomSelection(atoms: ReviewAtomView[]): Set<string> {
  return new Set(atoms.filter(atom => atom.defaultSelected).map(atom => atom.localRef));
}

/** Selecting an atom pulls in its transitive intra-version dependencies. */
export function selectAtom(atoms: ReviewAtomView[], selected: Set<string>, localRef: string): Set<string> {
  const byRef = new Map(atoms.map(atom => [atom.localRef, atom]));
  if (!byRef.has(localRef)) return new Set(selected);
  const next = new Set(selected);
  const stack = [localRef];
  while (stack.length) {
    const current = stack.pop()!;
    if (next.has(current)) continue;
    next.add(current);
    for (const dep of byRef.get(current)?.dependsOn ?? []) {
      if (byRef.has(dep) && !next.has(dep)) stack.push(dep);
    }
  }
  return next;
}

/** Unchecking an atom cascades to every transitive intra-version dependent. */
export function deselectAtom(atoms: ReviewAtomView[], selected: Set<string>, localRef: string): Set<string> {
  const dependents = new Map<string, string[]>();
  for (const atom of atoms) {
    for (const dep of atom.dependsOn) {
      dependents.set(dep, [...(dependents.get(dep) ?? []), atom.localRef]);
    }
  }
  const next = new Set(selected);
  const stack = [localRef];
  while (stack.length) {
    const current = stack.pop()!;
    if (!next.has(current)) continue;
    next.delete(current);
    for (const child of dependents.get(current) ?? []) stack.push(child);
  }
  return next;
}

/**
 * D17: rejecting `roots` also rejects every transitive intra-version dependent
 * so no dangling `$new:` reference survives in the split version.
 */
export function rejectAtomClosure(
  atoms: ReviewAtomView[],
  roots: string[],
): { roots: string[]; cascaded: string[]; all: string[] } {
  const known = new Set(atoms.map(atom => atom.localRef));
  const dependents = new Map<string, string[]>();
  for (const atom of atoms) {
    for (const dep of atom.dependsOn) {
      dependents.set(dep, [...(dependents.get(dep) ?? []), atom.localRef]);
    }
  }
  const rootSet = new Set(roots.filter(ref => known.has(ref)));
  const visited = new Set<string>(rootSet);
  const stack = [...rootSet];
  while (stack.length) {
    const current = stack.pop()!;
    for (const child of dependents.get(current) ?? []) {
      if (!visited.has(child)) {
        visited.add(child);
        stack.push(child);
      }
    }
  }
  const order = atoms.map(atom => atom.localRef);
  return {
    roots: order.filter(ref => rootSet.has(ref)),
    cascaded: order.filter(ref => visited.has(ref) && !rootSet.has(ref)),
    all: order.filter(ref => visited.has(ref)),
  };
}

/** D19: true iff the whole proposal is staged, low-risk, and free of proposal-wide warnings. */
export function isLowRiskChangeSet(item: PendingChangeSet): boolean {
  if (item.state !== "staged") return false;
  const hasProposalWarn = (item.result.diagnostics ?? []).some(
    diag => (diag.level === "warn" || diag.level === "error") && diag.code !== "head_integrity" && !diag.local_ref && !diag.target_id,
  );
  if (hasProposalWarn) return false;
  return reviewAtomsOf(item).every(atom => atom.defaultSelected);
}

/**
 * D19: the batch dialog starts with only low-risk staged change sets selected,
 * closed so no selected version depends on an unchecked upstream version.
 */
export function defaultSelection(items: PendingChangeSet[]): Set<string> {
  const selected = new Set(items.filter(isLowRiskChangeSet).map(keyOf));
  let changed = true;
  while (changed) {
    changed = false;
    for (const item of items) {
      const key = keyOf(item);
      if (!selected.has(key)) continue;
      if (pendingDependencies(items, item).some(dep => !selected.has(dep))) {
        selected.delete(key);
        changed = true;
      }
    }
  }
  return selected;
}

/** Unchecking cascades to every transitive dependent. */
export function deselect(items: PendingChangeSet[], selected: Set<string>, key: string): Set<string> {
  const next = new Set(selected);
  next.delete(key);
  for (const dependent of transitiveDependents(items, [key])) next.delete(dependent);
  return next;
}

/**
 * Checking a version also checks its pending dependencies. Returns `null`
 * when a dependency is not staged (it cannot be accepted now).
 */
export function select(items: PendingChangeSet[], selected: Set<string>, key: string): Set<string> | null {
  const byKey = new Map(items.map(item => [keyOf(item), item]));
  const required = [key, ...transitiveDependencies(items, [key])];
  if (required.some(candidate => byKey.get(candidate)?.state !== "staged")) return null;
  return new Set([...selected, ...required]);
}

/** Connected components of the pending dependency graph, dependencies first. */
export function dependencyGroups(items: PendingChangeSet[]): PendingChangeSet[][] {
  const byKey = new Map(items.map(item => [keyOf(item), item]));
  const neighbours = new Map<string, Set<string>>();
  for (const item of items) {
    const key = keyOf(item);
    if (!neighbours.has(key)) neighbours.set(key, new Set());
    for (const dependency of pendingDependencies(items, item)) {
      neighbours.get(key)!.add(dependency);
      if (!neighbours.has(dependency)) neighbours.set(dependency, new Set());
      neighbours.get(dependency)!.add(key);
    }
  }
  const order = [...items].sort(compareKeys);
  const assigned = new Set<string>();
  const groups: PendingChangeSet[][] = [];
  for (const item of order) {
    const key = keyOf(item);
    if (assigned.has(key)) continue;
    const members = closure([key], member => [...(neighbours.get(member) ?? [])]);
    members.forEach(member => assigned.add(member));
    groups.push(topological(order.filter(candidate => members.has(keyOf(candidate))), byKey, items));
  }
  return groups;
}

function topological(members: PendingChangeSet[], byKey: Map<string, PendingChangeSet>, items: PendingChangeSet[]): PendingChangeSet[] {
  const result: PendingChangeSet[] = [];
  const placed = new Set<string>();
  const visit = (item: PendingChangeSet, path: Set<string>) => {
    const key = keyOf(item);
    if (placed.has(key) || path.has(key)) return;
    path.add(key);
    for (const dependency of pendingDependencies(items, item)) {
      const target = byKey.get(dependency);
      if (target) visit(target, path);
    }
    placed.add(key);
    result.push(item);
  };
  members.forEach(item => visit(item, new Set()));
  return result;
}

/** What a discard of `roots` would do, mirroring the backend rule. */
export function discardImpact(items: PendingChangeSet[], roots: string[], cascade: boolean): { discarded: Set<string>; blocked: Set<string> } {
  const dependents = transitiveDependents(items, roots);
  return cascade
    ? { discarded: new Set([...roots, ...dependents]), blocked: new Set() }
    : { discarded: new Set(roots), blocked: dependents };
}

/** Who a discard of `roots` touches, for the confirmation preview. */
export function discardPreview(items: PendingChangeSet[], roots: string[]): { roots: PendingChangeSet[]; dependents: PendingChangeSet[] } {
  const dependents = transitiveDependents(items, roots);
  const rootSet = new Set(roots);
  const sorted = [...items].sort(compareKeys);
  return {
    roots: sorted.filter(item => rootSet.has(keyOf(item))),
    dependents: sorted.filter(item => dependents.has(keyOf(item))),
  };
}

export function selectionRefs(items: PendingChangeSet[], selected: Set<string>): ChangeSetSelection[] {
  return items.filter(item => selected.has(keyOf(item))).map(selectionOf);
}

export function proposalDebts(item: PendingChangeSet): ProposalDebt[] {
  return item.result.debts ?? [];
}

/** Structured display of one Debt entry: body text, a kind tag and an optional id. */
export interface DebtView {
  origin: string;
  tag: string | null;
  body: string;
  id: string | null;
}

const DEBT_TEXT_KEYS = ["summary", "message", "description", "text", "reason", "note"];

function scalarText(value: unknown): string | null {
  if (typeof value === "string") return value.trim() || null;
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  return null;
}

/** Plain text of an arbitrary Agent value, never raw JSON. */
function plainText(value: unknown): string {
  const scalar = scalarText(value);
  if (scalar !== null) return scalar;
  if (Array.isArray(value)) return value.map(plainText).filter(Boolean).join(t("review.sep.semi"));
  if (value && typeof value === "object") {
    return Object.entries(value as Record<string, unknown>)
      .map(([key, entry]) => { const text = plainText(entry); return text ? t("review.colonPair", { label: key, value: text }) : ""; })
      .filter(Boolean).join(t("review.sep.semi"));
  }
  return "";
}

export function debtView(debt: ProposalDebt & { debt_id?: string }): DebtView {
  const origin = debt.kind === "agent_declared"
    ? t("review.debtOrigin.agent")
    : debt.kind === "unresolved"
      ? t("review.debtOrigin.unresolved")
      : t("review.debtOrigin.check");
  if (debt.kind === "agent_declared" || debt.kind === "unresolved") {
    const value = debt.value;
    if (value && typeof value === "object" && !Array.isArray(value)) {
      const record = value as Record<string, unknown>;
      const bodyKey = DEBT_TEXT_KEYS.find(key => scalarText(record[key]) !== null);
      const rest = Object.fromEntries(Object.entries(record).filter(([key]) => key !== bodyKey && key !== "kind" && key !== "id"));
      const body = [bodyKey ? scalarText(record[bodyKey])! : "", plainText(rest)].filter(Boolean).join(t("review.sep.semi"));
      return { origin, tag: scalarText(record.kind), body: body || t("review.debt.noNote"), id: scalarText(record.id) };
    }
    return { origin, tag: null, body: plainText(value) || t("review.debt.noNote"), id: null };
  }
  return { origin, tag: debt.code ? diagnosticLabel(debt.code) : null, body: debt.message ?? "", id: debt.debt_id ?? null };
}

export function debtLabel(debt: ProposalDebt): string {
  const view = debtView(debt);
  return [view.origin, view.tag, view.body].filter(Boolean).join(" · ");
}

const DIAGNOSTIC_LABEL_KEYS: Record<string, MessageKey> = {
  quote_mismatch: "review.diag.quote_mismatch",
  page_mapping_unavailable: "review.diag.page_mapping_unavailable",
  block_locator_unavailable: "review.diag.block_locator_unavailable",
  span_inactive: "review.diag.span_inactive",
  dangling_staged_ref: "review.diag.dangling_staged_ref",
  dependency_blocked: "review.diag.dependency_blocked",
  dependency_superseded: "review.diag.dependency_superseded",
  dependency_discarded: "review.diag.dependency_discarded",
  dependency_not_accepted: "review.diag.dependency_not_accepted",
  change_set_dependency_cycle: "review.diag.change_set_dependency_cycle",
  span_already_exists: "review.diag.span_already_exists",
  span_too_long: "review.diag.span_too_long",
  head_integrity: "review.diag.head_integrity",
  invalid_locator: "review.diag.invalid_locator",
  page_markers_absent: "review.diag.page_markers_absent",
  // SemanticLayer (docs/semantic-write-contract.md S5)
  same_as_forbidden: "review.diag.same_as_forbidden",
  invalid_relation: "review.diag.invalid_relation",
  forbidden_alignment_status: "review.diag.forbidden_alignment_status",
  forbidden_debt_status: "review.diag.forbidden_debt_status",
  forbidden_baseline_status: "review.diag.forbidden_baseline_status",
  forbidden_trust_claim: "review.diag.forbidden_trust_claim",
  identity_field_edit: "review.diag.identity_field_edit",
  invalid_reference_kind: "review.diag.invalid_reference_kind",
  missing_required_field: "review.diag.missing_required_field",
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
};

export function diagnosticLabel(code: string | undefined): string {
  if (code === "overrides_user_amendment") return t("review.overrides_user_amendment");
  if (code === "unknown_working_claim") return t("review.originDraft.unknown");
  if (code === "origin_draft_archived") return t("review.originDraft.archived");
  if (code === "origin_draft_already_promoted") return t("review.originDraft.alreadyPromoted");
  if (code === "origin_draft_not_converged") return t("review.originDraft.notConverged");
  if (code === "origin_draft_inquiry_mismatch") return t("review.originDraft.inquiryMismatch");
  if (code === "dependency_identity_amended") return t("review.dependency_identity_amended");
  const key = code ? DIAGNOSTIC_LABEL_KEYS[code] : undefined;
  return (key && t(key)) || reviewItemLabel(code) || code || "";
}

/** One snapshot's slice of a proposal in the SourceReviewProjection shape. */
export type ProposalReviewProjection = Pick<SourceReviewProjection, "units" | "structure_relations" | "relations" | "diagnostics"> & {
  version: "mathscape-proposal-review-projection-1";
  change_set_id: string;
  change_set_version: number;
  /** Markdown snapshot the anchors point into (and the conversion the backend reads it through); `null` when nothing anchors into Markdown. */
  source: { artifact_id: string | null; conversion_id: string | null };
  /** Server anchors of this group, by `span_ref`. */
  anchors: ProposalAnchor[];
};

const newRef = (value: unknown): string | null => typeof value === "string" ? value.replace(/^\$new:/, "") : null;

export interface SourceRelationShape {
  source: string;
  target: string;
  relation: string;
}

/**
 * Ends and name of a `source_relation` item. `shape` is what a create or edit
 * leaves on the map, or the relation a retire removes; `before` is what an
 * edit replaces, when the ends or the name change. An edit or retire reads
 * the existing relation from `baseObjects`; its item only carries the id.
 */
export function sourceRelationShape(
  relation: ProposedRelation,
  baseObjects?: Record<string, BaseObjectView>,
): { shape: SourceRelationShape; before: SourceRelationShape | null; evidenceRefs: string[] } {
  const refs = (value: unknown) => (Array.isArray(value) ? value : []).map(newRef).filter((ref): ref is string => ref !== null);
  if (relation.op === "create") {
    return {
      shape: { source: newRef(relation.source) ?? "", target: newRef(relation.target) ?? "", relation: relation.relation ?? "" },
      before: null,
      evidenceRefs: refs(relation.evidence_spans),
    };
  }
  const stored = relation.target_id ? baseObjects?.[relation.target_id] : undefined;
  const base = stored?.kind === "source_relation" ? stored.payload : {};
  const existing: SourceRelationShape = {
    source: newRef(base.source) ?? "",
    target: newRef(base.target) ?? "",
    relation: typeof base.relation === "string" ? base.relation : "unknown_relation",
  };
  if (relation.op !== "edit") return { shape: existing, before: null, evidenceRefs: refs(base.evidence_spans) };
  const changes = relation.changes ?? {};
  const shape: SourceRelationShape = {
    source: newRef(changes.source) ?? existing.source,
    target: newRef(changes.target) ?? existing.target,
    relation: typeof changes.relation === "string" ? changes.relation : existing.relation,
  };
  const changed = shape.source !== existing.source || shape.target !== existing.target || shape.relation !== existing.relation;
  return {
    shape,
    before: changed ? existing : null,
    evidenceRefs: refs(Array.isArray(changes.evidence_spans) ? changes.evidence_spans : base.evidence_spans),
  };
}

/** Span refs of a unit: `source_spans` of a create payload, or the set value of an edit. */
function spanRefs(fields: Record<string, unknown>): string[] {
  const raw = fields.source_spans;
  const list = Array.isArray(raw) ? raw : (raw && typeof raw === "object" && Array.isArray((raw as { value?: unknown }).value) ? (raw as { value: unknown[] }).value : []);
  return list.map(newRef).filter((ref): ref is string => ref !== null);
}

function reviewAnchorOf(anchor: ProposalAnchor, purpose: string): SourceReviewAnchor {
  return { purpose, range: { start: anchor.range.start, end: anchor.range.end }, block_ids: anchor.block_ids, excerpt: anchor.excerpt };
}

function semanticNodeTitle(object: ProposedObject, fields: Record<string, unknown>, targetTitles?: Record<string, string>): string {
  if (object.op !== "create" && object.target_id && targetTitles?.[object.target_id]) {
    return targetTitles[object.target_id];
  }
  if (object.kind === "semantic_entity" || object.kind === "representation_core") return entityPlainLabel(fields);
  if (object.kind === "dialect_scope") return typeof fields.label === "string" ? fields.label : object.local_ref;
  if (object.kind === "debt") return typeof fields.obligation === "string" ? fields.obligation : object.local_ref;
  if (object.kind === "proof_context") return typeof fields.branch_label === "string" && fields.branch_label.trim() ? fields.branch_label : object.local_ref;
  if (object.kind === "proof_state") return typeof fields.label === "string" && fields.label.trim() ? fields.label : object.local_ref;
  if (object.kind === "proof_transition") return typeof fields.operator_label === "string" && fields.operator_label.trim() ? fields.operator_label : object.local_ref;
  if (object.kind === "expression_candidate") return typeof fields.surface_latex === "string" && fields.surface_latex.trim() ? fields.surface_latex : object.local_ref;
  if (object.kind === "evidence") return typeof fields.summary === "string" && fields.summary.trim() ? fields.summary : object.local_ref;
  if (object.kind === "operational_profile" || object.kind === "theory_adapter" || object.kind === "transport" || object.kind === "macro") {
    return typeof fields.label === "string" && fields.label.trim() ? fields.label : object.local_ref;
  }
  if (object.kind === "inference") {
    return typeof fields.operator_label === "string" && fields.operator_label.trim() ? fields.operator_label : object.local_ref;
  }
  return object.local_ref;
}

function semanticNodeKind(object: ProposedObject, fields: Record<string, unknown>): string {
  if (object.kind === "semantic_entity") {
    return typeof fields.semantic_kind === "string" ? fields.semantic_kind : "concept";
  }
  return object.kind;
}

interface SemanticEdgeSpec {
  ref: string;
  source: string;
  target: string;
  relation: string;
  op: string;
  label?: string;
  evidenceRefs: string[];
}

function extractSemanticEdges(objects: ProposedObject[], baseObjects?: Record<string, BaseObjectView>): SemanticEdgeSpec[] {
  const alignmentTargets = new Map<string, string>();
  for (const object of objects) {
    if ((object.kind === "alignment" || object.kind === "representation_binding") && object.op !== "retire") {
      const base = object.target_id ? baseObjects?.[object.target_id]?.payload : null;
      const fields = effectiveProposalPayload(object, base);
      const target = newRef(object.kind === "representation_binding" ? fields.representation : fields.target);
      if (target) alignmentTargets.set(object.local_ref, target);
    }
  }
  const out: SemanticEdgeSpec[] = [];
  for (const object of objects) {
    if (object.op === "retire") continue;
    const base = object.target_id ? baseObjects?.[object.target_id]?.payload : null;
    const fields = effectiveProposalPayload(object, base);
    if (object.kind === "alignment") {
      const rawSource =
        fields.source && typeof fields.source === "object"
          ? (fields.source as Record<string, unknown>).dialect_scope
          : fields.source;
      const source = newRef(rawSource) ?? object.target_id ?? "";
      const target = newRef(fields.target) ?? "";
      if (source && target) {
        out.push({
          ref: object.local_ref,
          source,
          target,
          relation: typeof fields.relation === "string" ? fields.relation : "expresses",
          op: object.op,
          label: alignmentPlainLabel(fields),
          evidenceRefs: collectSemanticSpanRefs(fields),
        });
      }
    } else if (object.kind === "representation_binding") {
      const source = newRef(fields.dialect_scope) ?? object.target_id ?? "";
      const target = newRef(fields.representation) ?? "";
      if (source && target) {
        out.push({
          ref: object.local_ref,
          source,
          target,
          relation: "binds_representation",
          op: object.op,
          label: representationBindingPlainLabel(fields),
          evidenceRefs: collectSemanticSpanRefs(fields),
        });
      }
    } else if (object.kind === "representation_core") {
      const home = newRef(fields.home_theory);
      const selfRef = object.op === "create" ? object.local_ref : (object.target_id ?? object.local_ref);
      if (home && selfRef) {
        out.push({ ref: `${object.local_ref}:in_theory`, source: selfRef, target: home, relation: "in_theory", op: object.op, evidenceRefs: [] });
      }
      const repObj = newRef(fields.represented_object);
      if (repObj && selfRef && repObj !== selfRef) {
        out.push({ ref: `${object.local_ref}:of_concept`, source: selfRef, target: repObj, relation: "of_concept", op: object.op, evidenceRefs: [] });
      }
      if (selfRef && Array.isArray(fields.uses_entities)) {
        fields.uses_entities.forEach((raw, idx) => {
          const dep = newRef(raw);
          if (dep && dep !== selfRef && dep !== repObj) {
            out.push({ ref: `${object.local_ref}:uses:${idx}`, source: selfRef, target: dep, relation: "uses_entity", op: object.op, evidenceRefs: [] });
          }
        });
      }
    } else if (object.kind === "semantic_entity") {
      const home = newRef(fields.home_theory);
      const selfRef = object.op === "create" ? object.local_ref : (object.target_id ?? object.local_ref);
      if (home && selfRef) {
        out.push({ ref: `${object.local_ref}:in_theory`, source: selfRef, target: home, relation: "in_theory", op: object.op, evidenceRefs: [] });
      }
      const decl = fields.declaration && typeof fields.declaration === "object" ? (fields.declaration as Record<string, unknown>) : null;
      if (decl && selfRef) {
        const concept = newRef(decl.concept);
        if (concept) {
          out.push({ ref: `${object.local_ref}:of_concept`, source: selfRef, target: concept, relation: "of_concept", op: object.op, evidenceRefs: [] });
        }
        if (Array.isArray(decl.uses_entities)) {
          decl.uses_entities.forEach((raw, idx) => {
            const dep = newRef(raw);
            if (dep && dep !== selfRef) {
              out.push({ ref: `${object.local_ref}:uses:${idx}`, source: selfRef, target: dep, relation: "uses_entity", op: object.op, evidenceRefs: [] });
            }
          });
        }
      }
      const schema = fields.problem_schema && typeof fields.problem_schema === "object" ? (fields.problem_schema as Record<string, unknown>) : null;
      if (schema && selfRef && Array.isArray(schema.uses_entities)) {
        schema.uses_entities.forEach((raw, idx) => {
          const dep = newRef(raw);
          if (dep && dep !== selfRef) {
            out.push({ ref: `${object.local_ref}:schema_uses:${idx}`, source: selfRef, target: dep, relation: "uses_entity", op: object.op, evidenceRefs: [] });
          }
        });
      }
      const mathObj = fields.mathematical_object && typeof fields.mathematical_object === "object" ? (fields.mathematical_object as Record<string, unknown>) : null;
      if (mathObj && selfRef) {
        const concept = newRef(mathObj.concept);
        if (concept && concept !== selfRef) {
          out.push({ ref: `${object.local_ref}:obj_of_concept`, source: selfRef, target: concept, relation: "of_concept", op: object.op, evidenceRefs: [] });
        }
        const defDecl = newRef(mathObj.defining_declaration);
        if (defDecl && defDecl !== selfRef) {
          out.push({ ref: `${object.local_ref}:defined_by`, source: selfRef, target: defDecl, relation: "defined_by", op: object.op, evidenceRefs: [] });
        }
        if (Array.isArray(mathObj.uses_entities)) {
          mathObj.uses_entities.forEach((raw, idx) => {
            const dep = newRef(raw);
            if (dep && dep !== selfRef) {
              out.push({ ref: `${object.local_ref}:obj_uses:${idx}`, source: selfRef, target: dep, relation: "uses_entity", op: object.op, evidenceRefs: [] });
            }
          });
        }
      }
      const proof = fields.proof && typeof fields.proof === "object" ? (fields.proof as Record<string, unknown>) : null;
      if (proof && selfRef) {
        const targetDecl = newRef(proof.target_declaration);
        if (targetDecl && targetDecl !== selfRef) {
          out.push({ ref: `${object.local_ref}:proves_declaration`, source: selfRef, target: targetDecl, relation: "proves_declaration", op: object.op, evidenceRefs: [] });
        }
        if (Array.isArray(proof.method_patterns_used)) {
          proof.method_patterns_used.forEach((raw, idx) => {
            const dep = newRef(raw);
            if (dep && dep !== selfRef) {
              out.push({ ref: `${object.local_ref}:uses_method:${idx}`, source: selfRef, target: dep, relation: "uses_method", op: object.op, evidenceRefs: [] });
            }
          });
        }
        if (Array.isArray(proof.uses_entities)) {
          proof.uses_entities.forEach((raw, idx) => {
            const dep = newRef(raw);
            if (dep && dep !== selfRef) {
              out.push({ ref: `${object.local_ref}:proof_uses:${idx}`, source: selfRef, target: dep, relation: "uses_entity", op: object.op, evidenceRefs: [] });
            }
          });
        }
      }
      const method = fields.method_pattern && typeof fields.method_pattern === "object" ? (fields.method_pattern as Record<string, unknown>) : null;
      if (method && selfRef) {
        if (Array.isArray(method.instance_refs)) {
          method.instance_refs.forEach((raw, idx) => {
            const dep = newRef(raw);
            if (dep && dep !== selfRef) {
              out.push({ ref: `${object.local_ref}:instantiated_by:${idx}`, source: selfRef, target: dep, relation: "instantiated_by", op: object.op, evidenceRefs: [] });
            }
          });
        }
        if (Array.isArray(method.uses_representations)) {
          method.uses_representations.forEach((raw, idx) => {
            const dep = newRef(raw);
            if (dep && dep !== selfRef) {
              out.push({ ref: `${object.local_ref}:uses_representation:${idx}`, source: selfRef, target: dep, relation: "uses_representation", op: object.op, evidenceRefs: [] });
            }
          });
        }
        if (Array.isArray(method.uses_entities)) {
          method.uses_entities.forEach((raw, idx) => {
            const dep = newRef(raw);
            if (dep && dep !== selfRef) {
              out.push({ ref: `${object.local_ref}:method_uses:${idx}`, source: selfRef, target: dep, relation: "uses_entity", op: object.op, evidenceRefs: [] });
            }
          });
        }
      }
    } else if (object.kind === "dialect_scope") {
      const anchor = newRef(fields.anchor_unit);
      const selfRef = object.op === "create" ? object.local_ref : (object.target_id ?? object.local_ref);
      if (anchor && selfRef) {
        out.push({
          ref: `${object.local_ref}:scope_of`,
          source: selfRef,
          target: anchor,
          relation: "scope_of",
          op: object.op,
          evidenceRefs: collectSemanticSpanRefs(fields),
        });
      }
    } else if (object.kind === "debt") {
      const attached = newRef(fields.attached_to);
      const selfRef = object.op === "create" ? object.local_ref : (object.target_id ?? object.local_ref);
      if (attached && selfRef) {
        const holder = alignmentTargets.get(attached) ?? attached;
        out.push({
          ref: `${object.local_ref}:debt_on`,
          source: selfRef,
          target: holder,
          relation: "debt_on",
          op: object.op,
          evidenceRefs: collectSemanticSpanRefs(fields),
        });
      }
      if (selfRef && Array.isArray(fields.paid_by)) {
        fields.paid_by.forEach((entry, idx) => {
          if (entry && typeof entry === "object") {
            const payer = newRef((entry as Record<string, unknown>).ref);
            if (payer) {
              out.push({ ref: `${object.local_ref}:paid_by:${idx}`, source: selfRef, target: payer, relation: "paid_by", op: object.op, evidenceRefs: [] });
            }
          }
        });
      }
    }
  }
  return out;
}

/**
 * Projects a proposal into the review projection shape, one entry per
 * Markdown snapshot. Anchors (snapshot, conversion, range, block ids, page,
 * excerpt) come from the backend (`PendingChangeSet.anchors`); the payload
 * only contributes titles, kinds and structure.
 */
export function proposalReviewProjection(item: PendingChangeSet): ProposalReviewProjection[] {
  const objects = item.proposal.proposed_objects ?? [];
  const relations = item.proposal.proposed_relations ?? [];
  const anchors = new Map<string, ProposalAnchor>();
  for (const anchor of item.anchors ?? []) {
    anchors.set(anchor.span_ref, anchor);
    if (anchor.span_id && !anchors.has(anchor.span_id)) anchors.set(anchor.span_id, anchor);
  }
  const groups = new Map<string | null, ProposalReviewProjection>();
  const groupFor = (anchor: ProposalAnchor | null) => {
    const artifact = anchor?.artifact ?? null;
    let group = groups.get(artifact);
    if (!group) {
      group = {
        version: "mathscape-proposal-review-projection-1",
        change_set_id: item.changeSetId,
        change_set_version: item.version,
        source: { artifact_id: artifact, conversion_id: anchor?.conversion ?? null },
        units: [], structure_relations: [], relations: [], diagnostics: [], anchors: [],
      };
      groups.set(artifact, group);
    }
    if (anchor && !group.anchors.includes(anchor)) group.anchors.push(anchor);
    return group;
  };
  const unitGroup = new Map<string, string | null>();
  const objectArtifact = new Map<string, string>();
  for (const object of objects) {
    if (object.kind !== "source_unit") continue;
    const fields = (object.op === "edit" ? object.changes : object.payload) ?? {};
    const unitAnchors = spanRefs(fields).flatMap(ref => anchors.get(ref) ?? []);
    const first = unitAnchors[0] ?? null;
    const title = object.op === "edit"
      ? ((unwrapFieldChange<string>(fields.display_title).value) ?? item.targetTitles?.[object.target_id ?? ""] ?? object.target_id ?? object.local_ref)
      : (typeof fields.display_title === "string" ? fields.display_title : object.local_ref);
    const parentField = object.op === "edit" ? unwrapFieldChange<string>(fields.parent).value : fields.parent;
    // Anchors in other snapshots cannot be shown against this group's document.
    const local = unitAnchors.filter(anchor => anchor.artifact === first?.artifact);
    const unit: SourceReviewUnit = {
      unit_ref: object.local_ref,
      unit_kind: typeof fields.kind === "string" ? fields.kind : "statement",
      display_title: title,
      source_title: null,
      source_labels: [],
      parent: newRef(parentField),
      completeness: typeof fields.completeness === "string" ? fields.completeness : "complete",
      fact_status: "processed",
      acceptance: object.op === "edit" ? "edit" : "create",
      anchors: local.map(anchor => reviewAnchorOf(anchor, "unit")),
      source_excerpt: local.map(anchor => anchor.excerpt).join("\n"),
    };
    unitGroup.set(object.local_ref, first?.artifact ?? null);
    if (first?.artifact) objectArtifact.set(object.local_ref, first.artifact);
    const group = groupFor(first);
    local.forEach(anchor => groupFor(anchor));
    group.units.push(unit);
    if (unit.parent) group.structure_relations.push({ relation_ref: `${object.local_ref}:parent`, parent: unit.parent, child: unit.unit_ref });
  }

  // Semantic objects that cite spans in a snapshot also surface in that snapshot's
  // unit/graph list so snapshots 3..N (which only hold referenced head spans) can
  // inspect their anchored Markdown excerpts and local graph directly.
  const semanticNodeHomes = new Map<string, Set<string | null>>();
  const recordSemanticHome = (ref: string, artifact: string | null) => {
    let set = semanticNodeHomes.get(ref);
    if (!set) { set = new Set(); semanticNodeHomes.set(ref, set); }
    set.add(artifact);
  };
  for (const object of objects) {
    if (!SEMANTIC_ATOM_KINDS.has(object.kind)) continue;
    const fields = (object.op === "edit" ? object.changes : object.payload) ?? {};
    const semAnchors = collectSemanticSpanRefs(fields).flatMap(ref => anchors.get(ref) ?? []);
    if (semAnchors[0]?.artifact) objectArtifact.set(object.local_ref, semAnchors[0].artifact);
    else if (object.kind === "alignment") {
      const src = newRef(fields.source);
      const srcArt = src ? unitGroup.get(src) ?? objectArtifact.get(src) : undefined;
      if (srcArt) objectArtifact.set(object.local_ref, srcArt);
    } else if (object.kind === "representation_binding") {
      const src = newRef(fields.dialect_scope);
      const srcArt = src ? unitGroup.get(src) ?? objectArtifact.get(src) : undefined;
      if (srcArt) objectArtifact.set(object.local_ref, srcArt);
    } else if (object.kind === "dialect_scope") {
      const anc = newRef(fields.anchor_unit);
      const ancArt = anc ? unitGroup.get(anc) ?? objectArtifact.get(anc) : undefined;
      if (ancArt) objectArtifact.set(object.local_ref, ancArt);
    }
    if (object.kind === "alignment" || object.kind === "representation_binding" || semAnchors.length === 0) continue;
    const byArtifact = new Map<string, ProposalAnchor[]>();
    for (const anchor of semAnchors) {
      const list = byArtifact.get(anchor.artifact) ?? [];
      if (!list.includes(anchor)) list.push(anchor);
      byArtifact.set(anchor.artifact, list);
    }
    const title = semanticNodeTitle(object, fields, item.targetTitles);
    const kind = semanticNodeKind(object, fields);
    for (const [artifact, local] of byArtifact) {
      const group = groupFor(local[0]);
      local.forEach(anchor => groupFor(anchor));
      recordSemanticHome(object.local_ref, artifact);
      if (!unitGroup.has(object.local_ref)) unitGroup.set(object.local_ref, artifact);
      group.units.push({
        unit_ref: object.local_ref,
        unit_kind: kind,
        display_title: title,
        source_title: null,
        source_labels: [],
        parent: null,
        completeness: "complete",
        fact_status: "processed",
        acceptance: object.op === "edit" ? "edit" : "create",
        anchors: local.map(anchor => reviewAnchorOf(anchor, "semantic_evidence")),
        source_excerpt: local.map(anchor => anchor.excerpt).join("\n"),
      });
    }
  }

  const sampleFor = (artifact: string | null) => artifact === null ? null : (item.anchors ?? []).find(anchor => anchor.artifact === artifact) ?? null;
  const unitTitles = new Map<string, string>();
  for (const group of groups.values()) for (const unit of group.units) unitTitles.set(unit.unit_ref, unit.display_title ?? unit.unit_ref);
  const endTitle = (ref: string) => unitTitles.get(ref) ?? item.targetTitles?.[ref] ?? ref;
  for (const relation of relations) {
    const { shape, before, evidenceRefs } = sourceRelationShape(relation, item.baseObjects);
    const { source, target } = shape;
    const evidence = evidenceRefs.flatMap(ref => anchors.get(ref) ?? []);
    // Home: the source unit's snapshot, else the target unit's, else the evidence's.
    const artifact = unitGroup.has(source) ? unitGroup.get(source)! : unitGroup.has(target) ? unitGroup.get(target)! : evidence[0]?.artifact ?? null;
    // An edit or retire of an existing relation has no snapshot of its own:
    // list it with the first real snapshot rather than a phantom empty one.
    const first = artifact === null && relation.op !== "create" ? groups.values().next().value : undefined;
    const homes = [first ?? groupFor(sampleFor(artifact))];
    const change = relation.op === "edit" || relation.op === "retire" ? relation.op : undefined;
    const bases = change === "retire"
      ? [t("review.relation.retired")]
      : change === "edit"
        ? [before
          ? t("review.relation.editedFrom", { source: endTitle(before.source), relation: relationLabel(before.relation), target: endTitle(before.target) })
          : t("review.relation.evidenceEdited")]
        : [];
    // A cross-snapshot relation is also listed in the target unit's snapshot.
    if (unitGroup.has(source) && unitGroup.has(target) && unitGroup.get(target) !== artifact) homes.push(groupFor(sampleFor(unitGroup.get(target)!)));
    for (const group of homes) {
      group.relations.push({
        relation_ref: relation.local_ref,
        source, target,
        relation: shape.relation,
        evidence: evidence.filter(anchor => anchor.artifact === group.source.artifact_id).map(anchor => reviewAnchorOf(anchor, "relation_evidence")),
        bases, origins: [],
        ...(change ? { change } : {}),
      });
    }
  }
  const semanticObjectsByRef = new Map(
    objects
      .filter(o => SEMANTIC_NODE_PROPOSAL_KINDS.has(o.kind))
      .map(o => [o.op === "create" ? o.local_ref : (o.target_id ?? o.local_ref), o]),
  );
  const ensureSemanticNodeInGroup = (group: ProposalReviewProjection, ref: string) => {
    if (group.units.some(u => u.unit_ref === ref)) return;
    const obj = semanticObjectsByRef.get(ref);
    if (!obj) return;
    const fields = (obj.op === "edit" ? obj.changes : obj.payload) ?? {};
    recordSemanticHome(ref, group.source.artifact_id);
    if (!unitGroup.has(ref)) unitGroup.set(ref, group.source.artifact_id);
    group.units.push({
      unit_ref: ref,
      unit_kind: semanticNodeKind(obj, fields),
      display_title: semanticNodeTitle(obj, fields, item.targetTitles),
      source_title: null,
      source_labels: [],
      parent: null,
      completeness: "complete",
      fact_status: "processed",
      acceptance: obj.op === "edit" ? "edit" : "create",
      anchors: [],
      source_excerpt: typeof fields.description === "string" ? fields.description : "",
    });
  };
  const semanticEdges = extractSemanticEdges(objects, item.baseObjects);
  for (const edge of semanticEdges) {
    for (const anchor of edge.evidenceRefs.flatMap(ref => anchors.get(ref) ?? [])) {
      recordSemanticHome(edge.source, anchor.artifact);
      recordSemanticHome(edge.target, anchor.artifact);
    }
    if (unitGroup.has(edge.source)) recordSemanticHome(edge.target, unitGroup.get(edge.source)!);
    if (unitGroup.has(edge.target)) recordSemanticHome(edge.source, unitGroup.get(edge.target)!);
  }
  for (const edge of semanticEdges) {
    const evidence = edge.evidenceRefs.flatMap(ref => anchors.get(ref) ?? []);
    const homeArtifacts = new Set<string | null>();
    for (const anchor of evidence) homeArtifacts.add(anchor.artifact);
    if (unitGroup.has(edge.source)) homeArtifacts.add(unitGroup.get(edge.source)!);
    if (unitGroup.has(edge.target)) homeArtifacts.add(unitGroup.get(edge.target)!);
    for (const art of semanticNodeHomes.get(edge.source) ?? []) homeArtifacts.add(art);
    for (const art of semanticNodeHomes.get(edge.target) ?? []) homeArtifacts.add(art);
    if (homeArtifacts.size === 0 && (item.anchors ?? []).length === 0) homeArtifacts.add(null);
    for (const artifact of homeArtifacts) {
      const group = groups.get(artifact) ?? (artifact !== null ? groupFor(sampleFor(artifact)) : groupFor(null));
      ensureSemanticNodeInGroup(group, edge.source);
      ensureSemanticNodeInGroup(group, edge.target);
      if (!group.relations.some(r => r.relation_ref === edge.ref)) {
        group.relations.push({
          relation_ref: edge.ref,
          source: edge.source,
          target: edge.target,
          relation: edge.relation,
          evidence: evidence.filter(anchor => anchor.artifact === group.source.artifact_id).map(anchor => reviewAnchorOf(anchor, "relation_evidence")),
          bases: edge.label ? [edge.label] : [],
          origins: [],
        });
      }
    }
  }
  // Anchors no unit or relation claimed still belong to their snapshot.
  for (const anchor of item.anchors ?? []) groupFor(anchor);
  for (const diagnostic of item.result.diagnostics ?? []) {
    if (!diagnostic.local_ref) continue;
    const artifact = unitGroup.get(diagnostic.local_ref)
      ?? objectArtifact.get(diagnostic.local_ref)
      ?? anchors.get(diagnostic.local_ref)?.artifact
      ?? null;
    // Never fabricate a phantom `artifact = null` snapshot group when the
    // proposal already has real Markdown snapshots: attach unanchored semantic
    // diagnostics to the first real snapshot group instead.
    const group = groups.get(artifact) ?? (groups.size > 0 ? groups.values().next().value! : groupFor(null));
    group.diagnostics.push({
      diagnostic_ref: `${diagnostic.code}:${diagnostic.local_ref}`,
      severity: diagnostic.level ?? "error", stage: "proposal", code: diagnostic.code, path: diagnostic.local_ref,
      message: diagnostic.message, checked: true, related_units: [diagnostic.local_ref],
    });
  }
  if (groups.size === 0) groupFor(null);
  return [...groups.values()];
}

/** One end of a relation in the change-set-wide overview. */
export interface OverviewEndpoint {
  ref: string;
  title: string;
  /** `new`: a unit of this proposal · `existing`: a map object or another proposal's staged object. */
  origin: "new" | "existing";
  /** Snapshot group (index into `proposalReviewProjection`) of a new unit; `null` otherwise. */
  group: number | null;
}

export interface OverviewRelation {
  ref: string;
  relation: string;
  op: string;
  /** Optional plain-language edge label (e.g. an alignment's template label). */
  label?: string;
  source: OverviewEndpoint;
  target: OverviewEndpoint;
  /** What an edit replaces, when it changes the ends or the relation name. */
  before?: { relation: string; source: OverviewEndpoint; target: OverviewEndpoint };
  /** Both ends are new units in different snapshot groups. */
  crossSnapshot: boolean;
}

export interface OverviewGroup {
  index: number;
  artifact: string | null;
  /** Units (and anchored semantic entries) shown in this snapshot. */
  units: number;
  /** Relations listed in this snapshot (cross-snapshot ones appear in both). */
  relations: number;
  crossRelations: number;
  /** Distinct server anchors pointing into this snapshot. */
  anchors: number;
  /** 1-based PDF page span of the anchors in this snapshot, when known. */
  pages: { from: number; to: number } | null;
}

/** Change-set-wide numbers and every relation, independent of the shown snapshot. */
export interface ProposalOverview {
  units: number;
  /** Semantic nodes (`semantic_entity`, `dialect_scope`, `debt`) in the proposal. */
  semanticNodes: number;
  spans: number;
  relations: number;
  debts: number;
  groups: OverviewGroup[];
  /** Every unit / semantic node of the proposal with its primary snapshot group. */
  unitList: { ref: string; title: string; group: number }[];
  relationList: OverviewRelation[];
  /** Group shown first: the one with the most units + relations. */
  defaultGroup: number;
  /** Display title of a ref (new unit local ref or existing object id). */
  title(ref: string): string;
  /** Group of a new unit, `null` for existing objects. */
  groupOf(ref: string): number | null;
}

const shortRef = (value: string): string => value.length > 28 ? `${value.slice(0, 16)}…${value.slice(-8)}` : value;

export function proposalOverview(item: PendingChangeSet, groups: ProposalReviewProjection[] = proposalReviewProjection(item)): ProposalOverview {
  const objects = item.proposal.proposed_objects ?? [];
  const relations = item.proposal.proposed_relations ?? [];
  const unitGroup = new Map<string, number>();
  const titles = new Map<string, string>();
  groups.forEach((group, index) => group.units.forEach(unit => {
    if (!unitGroup.has(unit.unit_ref)) unitGroup.set(unit.unit_ref, index);
    titles.set(unit.unit_ref, unit.display_title ?? unit.unit_ref);
  }));
  for (const object of objects) {
    if (!SEMANTIC_NODE_PROPOSAL_KINDS.has(object.kind)) continue;
    const fields = (object.op === "edit" ? object.changes : object.payload) ?? {};
    const key = object.op === "create" ? object.local_ref : (object.target_id ?? object.local_ref);
    if (!titles.has(key)) titles.set(key, semanticNodeTitle(object, fields, item.targetTitles));
    if (!unitGroup.has(key)) unitGroup.set(key, 0);
  }
  const title = (ref: string) => titles.get(ref) ?? item.targetTitles?.[ref] ?? shortRef(ref);
  const groupOf = (ref: string) => unitGroup.get(ref) ?? null;
  const endpoint = (ref: string): OverviewEndpoint => ({ ref, title: title(ref), origin: unitGroup.has(ref) ? "new" : "existing", group: groupOf(ref) });
  const relationList: OverviewRelation[] = [
    ...relations.map(relation => {
      const { shape, before } = sourceRelationShape(relation, item.baseObjects);
      const source = endpoint(shape.source), target = endpoint(shape.target);
      return {
        ref: relation.local_ref, relation: shape.relation, op: relation.op, source, target,
        ...(before ? { before: { relation: before.relation, source: endpoint(before.source), target: endpoint(before.target) } } : {}),
        crossSnapshot: source.group !== null && target.group !== null && source.group !== target.group,
      };
    }),
    ...extractSemanticEdges(objects, item.baseObjects).map(edge => {
      const source = endpoint(edge.source), target = endpoint(edge.target);
      return {
        ref: edge.ref, relation: edge.relation, op: edge.op, ...(edge.label ? { label: edge.label } : {}), source, target,
        crossSnapshot: source.group !== null && target.group !== null && source.group !== target.group,
      };
    }),
  ];
  const overviewGroups = groups.map((group, index) => {
    const refs = new Set(group.units.map(unit => unit.unit_ref));
    const pageNums = group.anchors.map(a => a.page?.page_number).filter((p): p is number => typeof p === "number");
    const pages = pageNums.length ? { from: Math.min(...pageNums), to: Math.max(...pageNums) } : null;
    return {
      index, artifact: group.source.artifact_id, units: group.units.length, relations: group.relations.length,
      crossRelations: group.relations.filter(relation => !refs.has(relation.source) || !refs.has(relation.target))
        .filter(relation => unitGroup.has(relation.source) && unitGroup.has(relation.target)).length,
      anchors: group.anchors.length,
      pages,
    };
  });
  let defaultGroup = 0;
  overviewGroups.forEach(group => {
    const best = overviewGroups[defaultGroup];
    if (group.units + group.relations > best.units + best.relations) defaultGroup = group.index;
  });
  const semanticNodes = objects.filter(object => SEMANTIC_NODE_PROPOSAL_KINDS.has(object.kind)).length;
  return {
    units: objects.filter(object => object.kind === "source_unit").length,
    semanticNodes,
    spans: objects.filter(object => object.kind === "source_span").length,
    relations: relationList.length,
    debts: proposalDebts(item).length,
    groups: overviewGroups, relationList, defaultGroup, title, groupOf,
    unitList: [...unitGroup].map(([ref, group]) => ({ ref, title: title(ref), group })),
  };
}

/** Diagnostics without a `local_ref`, grouped by the existing object they name. */
export interface TargetDiagnosticGroup {
  /** `null`: about the proposal as a whole. */
  targetId: string | null;
  title: string | null;
  diagnostics: ProposalDiagnostic[];
}

export function targetDiagnosticGroups(item: PendingChangeSet): TargetDiagnosticGroup[] {
  const groups = new Map<string | null, TargetDiagnosticGroup>();
  for (const diagnostic of item.result.diagnostics ?? []) {
    if (diagnostic.local_ref) continue;
    const targetId = diagnostic.target_id ?? null;
    let group = groups.get(targetId);
    if (!group) {
      group = { targetId, title: targetId ? item.targetTitles?.[targetId] ?? null : null, diagnostics: [] };
      groups.set(targetId, group);
    }
    group.diagnostics.push(diagnostic);
  }
  // Object groups first (by id), the proposal-level group last.
  return [...groups.values()].sort((a, b) => a.targetId === null ? 1 : b.targetId === null ? -1 : a.targetId < b.targetId ? -1 : 1);
}

/** One-line impact summary for the impact column. */
export function impactSummary(plan: ImpactPlan | null | undefined): string {
  if (!plan) return "—";
  if (plan.status !== "ready") {
    const reasons = plan.diagnostics.map(item => diagnosticLabel(item.code) || item.message).join(t("review.sep.semi")) || t("review.impact.unacceptable");
    return t("review.impact.blocked", { reasons });
  }
  const created = plan.direct_changes.filter(item => item.action === "create").length;
  const edited = plan.direct_changes.length - created;
  const parts = [
    created ? t("review.impact.created", { count: created }) : "",
    edited ? t("review.impact.edited", { count: edited }) : "",
    plan.affected_objects.length ? t("review.impact.affected", { count: plan.affected_objects.length }) : "",
  ].filter(Boolean);
  return parts.join(" · ") || t("review.impact.noChange");
}

/**
 * One snapshot group of a proposal in the discovery workspace's data shape,
 * opened read-only (`ReviewRunMeta.proposal`): no unit selection, no
 * Markdown patch, no registration. `contentHash` is the hash of the loaded
 * snapshot the anchors were checked against; the span ids are bound to the
 * immutable snapshot artifact, so this is the same document.
 */
export function proposalDiscoveryOutcome(item: PendingChangeSet, group: ProposalReviewProjection, contentHash: string): DiscoveryOutcome {
  const runId = `proposal:${keyOf(item)}:${group.source.artifact_id ?? "existing"}`;
  const source = group.source.artifact_id
    ? { artifact_id: group.source.artifact_id, conversion_id: group.source.conversion_id, content_hash: contentHash, input_fingerprint: item.proposalFingerprint }
    : null;
  const status = item.state === "staged" ? "completed" : "needs_attention";
  const anchorView = (anchor: SourceReviewAnchor) => ({ start: anchor.range.start, end: anchor.range.end, block_ids: anchor.block_ids, excerpt: anchor.excerpt, purpose: anchor.purpose });
  return {
    outcome: status,
    view: {
      version: "mathscape-desktop-discovery-view-1",
      status,
      complete: true,
      source,
      units: group.units.map(unit => ({
        unit_ref: unit.unit_ref, unit_kind: unit.unit_kind, title: unit.display_title ?? unit.unit_ref, display_title: unit.display_title,
        parent: unit.parent, completeness: unit.completeness, fact_status: "processed", source_excerpt: unit.source_excerpt,
        anchors: unit.anchors.map(anchorView), source_labels: [], source_title: null,
      })),
      references: [],
      relations: group.relations.map(relation => ({
        source: relation.source, target: relation.target, relation: relation.relation,
        evidence: relation.evidence.map(anchorView), bases: relation.bases, origins: [],
        ...(relation.change ? { change: relation.change } : {}),
      })),
      issues: [],
      pending_tasks: [],
      diagnostics: [],
      attempts: [],
    },
    review: source && {
      version: "mathscape-source-review-projection-1",
      run_id: runId,
      result_fingerprint: item.proposalFingerprint,
      status,
      complete: true,
      source,
      units: group.units.map(unit => ({ ...unit, acceptance: item.state === "staged" ? unit.acceptance : "blocked" })),
      references: [],
      structure_relations: group.structure_relations,
      relations: group.relations,
      diagnostics: group.diagnostics,
      pending_tasks: [],
      acceptance: { state: item.state, selected_units: [], required_units: [], missing_targets: [], blockers: [], allowed_scopes: [] },
    },
    run: {
      run_id: runId, profile_id: "propose_changes", provider: item.proposedBy, requested_model: "",
      admission: "review_before_publish", request_timeout_seconds: null, connect_timeout_seconds: null,
      attempts: 0, input_tokens: null, output_tokens: null, total_tokens: null, elapsed_ms: 0,
    },
  };
}

/** Result of a proposal or item-level decision taken in the review workspace. */
export interface ProposalDecision {
  message: string;
  /** Pending versions left in the investigation after the decision. */
  remaining: number;
  /** Preferred next proposal key to focus (e.g., newly split `cs@v+1`). */
  nextKey?: string;
}

/**
 * What the review workspace needs to act on a proposal. The backend still
 * owns every rule; this only routes the user's decision to it.
 */
export interface ProposalWorkspaceController {
  readonly investigationId: string;
  /** Opens another pending version (or another snapshot of the same one); no index ⇒ the overview's default group. */
  open(key: string, groupIndex?: number, focusTarget?: string): Promise<void>;
  preview(item: PendingChangeSet): Promise<ImpactPreview>;
  planItems(item: PendingChangeSet, selectedRefs: string[]): Promise<ItemPlan>;
  /** Accepts one version through the batch accept (plan → accept, one commit). */
  accept(item: PendingChangeSet): Promise<ProposalDecision>;
  /** Accepts a subset (or all) of review atoms, splitting remainder into v+1 (D16). */
  acceptItems(item: PendingChangeSet, selectedRefs: string[]): Promise<ProposalDecision>;
  discard(item: PendingChangeSet, cascade: boolean): Promise<ProposalDecision>;
  /** Rejects a subset (or all) of review atoms, cascading intra-version dependents (D17). */
  rejectItems(item: PendingChangeSet, rejectedRefs: string[], reason: string | null, cascadeExternal: boolean): Promise<ProposalDecision>;
  /** Dry-run validates a user's direct edit to one staged item via the shared propose validator (R4). */
  previewAmendItem?(item: PendingChangeSet, localRef: string, editedItem: Record<string, unknown>): Promise<AmendItemPreview>;
  /** Validates and persists a user-authored v+1 amendment for one staged item (R4). */
  amendItem?(item: PendingChangeSet, localRef: string, editedItem: Record<string, unknown>, reason: string | null): Promise<ProposalDecision>;
}

/** `ReviewRunMeta.proposal`: the version, its queue and the snapshot read for it. */
export interface ProposalWorkspaceMeta {
  changeSetId: string;
  version: number;
  state: string;
  proposedBy: string;
  snapshot: string | null;
  item: PendingChangeSet;
  /** The whole pending queue, for navigation, dependencies and discard previews. */
  items: PendingChangeSet[];
  groupIndex: number;
  groupCount: number;
  /** Change-set-wide totals and every relation (not just the shown snapshot). */
  overview: ProposalOverview;
  /** The snapshot from `get_change_set_snapshot`, or `null` with `documentError`. */
  document: AnchoredMarkdown | null;
  documentError: string | null;
  /** Server anchors of the shown group (verified flag, page). */
  anchors: ProposalAnchor[];
  /** Optional target key (`semantic:local_ref`, `unit:ref`, …) to focus after switching snapshots. */
  focusTarget?: string | null;
  controller: ProposalWorkspaceController;
}

const STATE_LABEL_KEYS: Record<string, MessageKey> = {
  staged: "review.state.staged",
  blocked: "review.state.blocked",
  superseded: "review.state.superseded",
  discarded: "review.state.discarded",
  accepted: "review.state.accepted",
};

/** Display label of a version state. */
export function stateLabel(state: string): string {
  const key = STATE_LABEL_KEYS[state];
  return key ? t(key) : state;
}

/** Human-readable author tag distinguishing user amendments, system splits, and Agent proposals (R4). */
export function formatProposedBy(proposedBy: string | null | undefined): string {
  if (!proposedBy) return t("review.author.agent");
  if (proposedBy === "user:amend") return t("review.author.userAmend");
  if (proposedBy === "system:split") return t("review.author.systemSplit");
  return proposedBy;
}

/** Returns the user amendment record for `atom` if the user directly amended it in this change set. */
export function userAmendmentForAtom(
  item: PendingChangeSet,
  atom: Pick<ReviewAtomView, "localRef" | "objectId">,
): ItemAmendmentSummary | null {
  const map = item.result.user_amendments;
  if (!map) return null;
  if (atom.objectId && map[atom.objectId]) return map[atom.objectId];
  return Object.values(map).find(entry => entry.localRef === atom.localRef) ?? null;
}

/** Locates the raw item entry in `proposed_objects` or `proposed_relations` for editing. */
export function rawItemForAtom(
  item: PendingChangeSet,
  localRef: string,
): { slot: "object" | "relation"; raw: Record<string, unknown> } | null {
  const obj = (item.proposal.proposed_objects ?? []).find(o => o.local_ref === localRef);
  if (obj) return { slot: "object", raw: structuredClone(obj) as unknown as Record<string, unknown> };
  const rel = (item.proposal.proposed_relations ?? []).find(r => r.local_ref === localRef);
  if (rel) return { slot: "relation", raw: structuredClone(rel) as unknown as Record<string, unknown> };
  return null;
}

const EDITORIAL_ONLY_FIELDS = new Set([
  "plain_label",
  "plain_note",
  "description",
  "aliases",
  "preferred_labels",
  "map_label",
  "label",
  "display_title",
  "home_theory",
  "cost_notes",
  "value_notes",
  "payoff_hint",
  "failure_note",
  "trigger_cues",
]);

function isSubstantiveFieldFallback(kind: string, field: string): boolean {
  let normalized = field;
  if (kind === "semantic_entity") {
    const dot = field.indexOf(".");
    if (dot > 0) {
      const prefix = field.slice(0, dot);
      if (["declaration", "problem_schema", "mathematical_object", "proof", "method_pattern"].includes(prefix)) {
        normalized = field.slice(dot + 1);
      }
    }
  }
  return !EDITORIAL_ONLY_FIELDS.has(normalized);
}

/** Returns `true` when `summary` contains at least one substantive mathematical field edit (C2 / V7). */
export function hasSubstantiveAmendment(summary: ItemAmendmentSummary): boolean {
  if (typeof summary.substantiveChanged === "boolean") return summary.substantiveChanged;
  return summary.diffs.some(diff =>
    typeof diff.isSubstantive === "boolean"
      ? diff.isSubstantive
      : isSubstantiveFieldFallback(summary.kind, diff.field),
  );
}

/** Collects substantive user amendments among the currently selected review atoms. */
export function substantiveAmendmentsForSelection(
  item: PendingChangeSet,
  selectedRefs: ReadonlySet<string>,
  atoms: readonly ReviewAtomView[],
): ItemAmendmentSummary[] {
  const seen = new Set<string>();
  const out: ItemAmendmentSummary[] = [];
  for (const atom of atoms) {
    if (selectedRefs.size > 0 && !selectedRefs.has(atom.localRef)) continue;
    const summary = userAmendmentForAtom(item, atom);
    if (!summary || !hasSubstantiveAmendment(summary)) continue;
    if (seen.has(summary.objectId)) continue;
    seen.add(summary.objectId);
    out.push(summary);
  }
  return out;
}

function compactDiffValue(value: unknown): string {
  if (value === null || value === undefined) return "—";
  if (typeof value === "string") return value.length > 80 ? `${value.slice(0, 80)}…` : value;
  try {
    const raw = JSON.stringify(value);
    return raw.length > 80 ? `${raw.slice(0, 80)}…` : raw;
  } catch {
    return String(value);
  }
}

/** Builds a non-auto-sent composer quote for「先让小π看一眼」before accepting substantive R4 edits (C2 / V7). */
export function buildAskPiReviewQuote(
  item: PendingChangeSet,
  amendments: readonly ItemAmendmentSummary[],
): string {
  const title = titleOf(item);
  const lines = [
    t("review.amend.askPiLead", { title, version: item.version }),
  ];
  for (const summary of amendments) {
    const subDiffs = summary.diffs.filter(diff =>
      typeof diff.isSubstantive === "boolean"
        ? diff.isSubstantive
        : isSubstantiveFieldFallback(summary.kind, diff.field),
    );
    const changes = (subDiffs.length ? subDiffs : summary.diffs)
      .slice(0, 4)
      .map(d => `${d.field}: ${compactDiffValue(d.before)} -> ${compactDiffValue(d.after)}`)
      .join("; ");
    const reasonPart = summary.reason ? t("review.amend.reasonParen", { reason: summary.reason }) : "";
    lines.push(`> [${summary.kind} ${summary.localRef}] ${changes}${reasonPart}`);
  }
  lines.push(t("review.amend.askPiTail"));
  return `${lines.join("\n")}\n`;
}

/**
 * Minimum available canvas-panel width (px) at which proposal review opens in
 * Map-Linked Drawer mode by default (P1-2), guaranteeing enough room for both
 * the live Math Map (~340px+) and the side-by-side review drawer (~520px+).
 */
export const MAP_LINKED_MIN_CANVAS_WIDTH = 860;

export function defaultProposalMapLinked(canvasWidth: number): boolean {
  return canvasWidth >= MAP_LINKED_MIN_CANVAS_WIDTH;
}

export interface ProposalContributionSummary {
  hasOriginDraft: boolean;
  userAmendedCount: number;
  agentAuthoredCount: number;
  totalCount: number;
  needsOwnCheckNudge: boolean;
}

/** Honest authorship breakdown of a proposal version for the review overview contribution bar (P1-3). */
export function proposalContributionSummary(
  item: PendingChangeSet,
  atoms: readonly ReviewAtomView[],
): ProposalContributionSummary {
  const hasOriginDraft = Boolean(item.originDraft);
  const effectiveAtoms = atoms.length > 0 ? atoms : reviewAtomsOf(item);
  const totalCount = effectiveAtoms.length;
  let userAmendedCount = 0;
  for (const atom of effectiveAtoms) {
    if (userAmendmentForAtom(item, atom) !== null) userAmendedCount += 1;
  }
  const agentAuthoredCount = Math.max(0, totalCount - userAmendedCount);
  const needsOwnCheckNudge = item.state === "staged" && !hasOriginDraft && userAmendedCount === 0 && totalCount > 0;
  return {
    hasOriginDraft,
    userAmendedCount,
    agentAuthoredCount,
    totalCount,
    needsOwnCheckNudge,
  };
}
