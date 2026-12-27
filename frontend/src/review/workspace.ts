import { invoke } from "@tauri-apps/api/core";
import { markdownRenderer } from "../reader/markdown";
import { markdownDocument, type AnchoredMarkdown } from "../reader/selection";
import { getSourceBacklink, type SourceBacklinkView } from "../reader/backlink";
import { checkAnchor, rawAnchorPreview, renderAnchorFragment, reviewAnchor, type ReviewAnchor } from "./anchor-fragment";
import {
  acceptanceLabel, anchorPurposeLabel, completenessLabel, factStatusLabel, issueKindLabel,
  referenceStatusLabel, relationLabel, unitKindLabel, workflowStatusLabel,
} from "./labels";
import { ReviewGraph, type ReviewGraphExternal } from "./review-graph";
import type { DiscoveryAcceptanceOutcome, DiscoveryOutcome, DiscoveryRun, ReviewRunMeta, SourceReviewProjection } from "./types";
import { eventBus } from "../core/events";
import { t } from "../i18n";
import { shortStableId } from "../core/stable-id";
import "./review.css";
import { openSourceRegistrationReview } from "../discovery/registration-workspace";
import type { IncidenceGraph } from "../graph/projection";
import { texToPlain, truncatePlain } from "../graph/tex-plain";
import {
  buildAskPiReviewQuote, debtView, defaultAtomSelection, defaultProposalMapLinked, dependencyGroups, dependentsIndex, deselectAtom, diagnosticLabel, discardPreview,
  formatProposedBy, impactSummary, keyOf, proposalContributionSummary, proposalDebts, rawItemForAtom, rejectAtomClosure, reviewAtomsOf, selectAtom,
  stateLabel, substantiveAmendmentsForSelection, targetDiagnosticGroups, titleOf, userAmendmentForAtom, type ImpactPreview, type ItemPlan,
  type OverviewRelation, type PendingChangeSet, type ProposalWorkspaceMeta, type ReviewAtomView,
} from "./proposal-model";
import { openAmendItemDialog } from "./amend-dialog";
import { computeProposalMapScope, findProposalTargetForDomainObject } from "./map-review-sync";
import { renderDiscardConfirm, renderItemRejectConfirm } from "./proposal-discard";
import { feedbackButton, type FeedbackTarget } from "../semantic/feedback";
import { proposalLevelReviewItems, refTitle, reviewItemCode, reviewItemText, semanticReviewCards, type SemanticReviewCard } from "../semantic/review-model";
import { SEMANTIC_REVIEW_CODES } from "../semantic/labels";
import { servesLines } from "../inquiry/model";
import { computeSupersedesDiff, renderSemanticComparisonPanel } from "../semantic/semantic-diff";

export const OPEN_REVIEW_EVENT = "mathscape:open-review";
export type { OpenReviewDetail } from "../core/events";

export function openReviewWorkspace(outcome: DiscoveryOutcome, meta?: ReviewRunMeta): void {
  eventBus.emit("open-review", { outcome, meta });
}

/** Opens the review workspace on 「当前没有待审核的提案」 for `investigationId`. */
export function openEmptyProposalReview(investigationId: string): void {
  eventBus.emit("open-review-empty", { investigationId });
}

/** Larger results start as a layered list; a graph of that size is unreadable. */
const GRAPH_UNIT_LIMIT = 40;

interface WUnit {
  ref: string; kind: string; title: string; parent: string | null; completeness: string;
  factStatus: string; acceptance: string | null; anchors: ReviewAnchor[]; excerpt: string;
  facts: { kind: string; text: string; anchor: ReviewAnchor }[];
}
interface WReference { id: string; owner: string; text: string; status: string; candidates: string[]; reason: string; anchor: ReviewAnchor }
interface WRelation { id: string; source: string; target: string; relation: string; bases: string[]; evidence: ReviewAnchor[]; change?: "edit" | "retire" }
/** Graph edge label of a relation a proposal edits or retires. */
const changedRelationLabel = (change: string | undefined, label: string): string =>
  change === "retire" ? t("review.relation.retireEdge", { label }) : change === "edit" ? t("review.relation.editEdge", { label }) : label;
interface WIssue { id: string; owner: string | null; kind: string; stages: string; observation: string; occurrences: number; evidence: ReviewAnchor[] }
interface WDiagnostic { id: string; severity: string; code: string; path: string; message: string; related: string[] }
interface Model {
  units: WUnit[]; unitByRef: Map<string, WUnit>; references: WReference[]; relations: WRelation[];
  structure: { parent: string; child: string }[]; issues: WIssue[]; diagnostics: WDiagnostic[];
  pending: { task_ref: string; owner: string | null; reason: string | null }[];
}

type TargetKind = "unit" | "fact" | "reference" | "relation" | "issue" | "diagnostic" | "semantic";
interface Target {
  kind: TargetKind; id: string; label: string; anchors: ReviewAnchor[];
  units: string[]; relation: string | null; note?: string;
}
type Tab = "overview" | "units" | "references" | "relations" | "diagnostics" | "graph";

interface Draft { fingerprint: string; selected: string[]; target: string | null; tab: Tab }

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className = "", text = ""): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  node.className = className;
  node.textContent = text;
  return node;
}

function button(text: string, onclick: () => void, className = ""): HTMLButtonElement {
  const node = el("button", className, text);
  node.type = "button";
  node.onclick = onclick;
  return node;
}

function shortId(value: string): string {
  return shortStableId(value, { max: 30, head: 14, tail: 10 });
}

function buildModel(outcome: DiscoveryOutcome): Model {
  const view = outcome.view;
  const review = outcome.review;
  const titles = new Map(view.units.map(unit => [unit.unit_ref, unit.title]));
  let units: WUnit[];
  let references: WReference[];
  let relations: WRelation[];
  let structure: Model["structure"];
  let diagnostics: WDiagnostic[];
  let pending: Model["pending"];
  if (review) {
    units = review.units.map(unit => ({
      ref: unit.unit_ref, kind: unit.unit_kind, title: titles.get(unit.unit_ref) ?? unit.display_title ?? unit.unit_ref,
      parent: unit.parent, completeness: unit.completeness, factStatus: unit.fact_status, acceptance: unit.acceptance,
      anchors: unit.anchors.map(anchor => reviewAnchor(anchor)), excerpt: unit.source_excerpt,
      facts: [
        ...(unit.source_title ? [{ kind: "原文标题", text: unit.source_title.text, anchor: reviewAnchor(unit.source_title.anchor) }] : []),
        ...unit.source_labels.map(label => ({ kind: "标签", text: label.text, anchor: reviewAnchor(label.anchor) })),
      ],
    }));
    references = review.references.map(reference => ({
      id: reference.reference_ref, owner: reference.owner, text: reference.text, status: reference.status,
      candidates: reference.candidates, reason: reference.reason, anchor: reviewAnchor(reference.anchor),
    }));
    relations = review.relations.map(relation => ({
      id: relation.relation_ref, source: relation.source, target: relation.target, relation: relation.relation,
      bases: relation.bases, evidence: relation.evidence.map(anchor => reviewAnchor(anchor)),
      ...(relation.change ? { change: relation.change } : {}),
    }));
    structure = review.structure_relations.map(({ parent, child }) => ({ parent, child }));
    diagnostics = review.diagnostics.map(item => ({
      id: item.diagnostic_ref, severity: item.severity, code: item.code, path: item.path, message: item.message, related: item.related_units,
    }));
    pending = review.pending_tasks;
  } else {
    units = view.units.map(unit => ({
      ref: unit.unit_ref, kind: unit.unit_kind, title: unit.title, parent: unit.parent, completeness: unit.completeness,
      factStatus: unit.fact_status, acceptance: null, anchors: unit.anchors.map(anchor => reviewAnchor(anchor, "unit")),
      excerpt: unit.source_excerpt,
      facts: [
        ...(unit.source_title ? [{ kind: "原文标题", text: unit.source_title.text, anchor: reviewAnchor(unit.source_title.anchor, "source_title") }] : []),
        ...unit.source_labels.map(label => ({ kind: "标签", text: label.text, anchor: reviewAnchor(label.anchor, "source_label") })),
      ],
    }));
    references = view.references.map((reference, index) => ({
      id: `reference-${index}`, owner: reference.owner, text: reference.text, status: reference.status,
      candidates: reference.candidates, reason: reference.reason, anchor: reviewAnchor(reference.anchor, "reference"),
    }));
    relations = view.relations.map((relation, index) => ({
      id: `relation-${index}`, source: relation.source, target: relation.target, relation: relation.relation,
      bases: relation.bases, evidence: relation.evidence.map(anchor => reviewAnchor(anchor, "relation_evidence")),
      ...(relation.change ? { change: relation.change } : {}),
    }));
    structure = view.units.filter(unit => unit.parent).map(unit => ({ parent: unit.parent!, child: unit.unit_ref }));
    diagnostics = view.diagnostics.map((item, index) => ({
      id: `diagnostic-${index}`, severity: item.code.startsWith("warning_") ? "warning" : "error",
      code: item.code, path: item.path, message: item.message, related: [],
    }));
    pending = view.pending_tasks.map(task => ({ ...task, reason: null }));
  }
  const issues = view.issues.map(issue => ({
    id: issue.issue_ref, owner: issue.owner, kind: issue.kind,
    stages: (issue.stages ?? [issue.stage]).map(stage => stage === "unit_discovery" ? "单元识别" : "来源事实").join("、"),
    observation: issue.observation, occurrences: issue.occurrences ?? 1,
    evidence: issue.evidence.map(anchor => reviewAnchor(anchor, "diagnostic_evidence")),
  }));
  return { units, unitByRef: new Map(units.map(unit => [unit.ref, unit])), references, relations, structure, issues, diagnostics, pending };
}

/**
 * Review workspace for one discovery run: result lists on the left, the
 * exact Markdown context of the current anchor on the right. It overlays
 * the map and reader, and survives both being refreshed.
 */
export class DiscoveryReviewWorkspace {
  private outcome: DiscoveryOutcome | null = null;
  private meta: ReviewRunMeta = {};
  private model: Model | null = null;
  private doc: AnchoredMarkdown | null = null;
  private bytes = new Uint8Array();
  private stale: string | null = null;
  private generation = 0;
  private tab: Tab = "overview";
  private locked: Target | null = null;
  private lockedAnchor = 0;
  private hovering = false;
  private listScrollTopByKey = new Map<string, number>();
  private renderedListScrollKey: string | null = null;
  private restoringScroll = false;
  private rawMode = false;
  private selected = new Set<string>();
  private eligible = new Set<string>();
  private accepted = false;
  private accepting = false;
  private graph: ReviewGraph | null = null;
  private graphMode = false;
  private evidenceMode = false;
  private readonly md = markdownRenderer();
  private proposalKey: string | null = null;
  private proposalAtoms: ReviewAtomView[] = [];
  private proposalSelected = new Set<string>();
  private proposalPreview: ImpactPreview | string | null = null;
  private proposalItemPlan: ItemPlan | string | null = null;
  private proposalPlanGeneration = 0;
  private proposalBusy = false;
  private mapLinked = false;
  private mapScopeIncludeChain = true;
  private mapScopeApplied = false;

  private header = el("header", "review-header");
  private tabs = el("nav", "review-tabs");
  private list = el("div", "review-list");
  private footer = el("footer", "review-footer");
  private preview = el("section", "review-preview");
  private returnChip = el("div", "review-return-chip");

  constructor(
    private host: HTMLElement,
    private readonly deps?: { getGraph?: () => IncidenceGraph | undefined },
  ) {
    host.classList.add("review-workspace");
    host.setAttribute("aria-label", "内容发现审核工作区");
    host.hidden = true;
    const left = el("section", "review-results");
    left.append(this.tabs, this.list, this.footer);
    this.preview.setAttribute("aria-label", "来源预览");
    const body = el("div", "review-body");
    body.append(left, this.preview);
    host.append(this.header, body);
    this.list.addEventListener("scroll", () => {
      if (!this.restoringScroll && this.renderedListScrollKey) {
        this.listScrollTopByKey.set(this.renderedListScrollKey, this.list.scrollTop);
      }
    }, { passive: true });
    this.returnChip.hidden = true;
    this.returnChip.append(
      button("返回审核工作区", () => this.resume(), "review-return-open"),
      button("×", () => this.close(), "review-return-close"),
    );
    this.returnChip.querySelector(".review-return-close")!.setAttribute("aria-label", "关闭审核工作区");
    (host.parentElement ?? document.body).append(this.returnChip);
    eventBus.on("reader-opened", () => {
      if (!this.isOpen()) return;
      // The empty proposal state has nothing to return to.
      if (this.outcome === null) this.close(); else this.suspend();
    });
    eventBus.on("discovery-runs-changed",()=>void this.refreshRegistrationState());
  }
  private async refreshRegistrationState():Promise<void> {
    const runId=this.outcome?.run.run_id;
    if(!runId||this.meta.proposal)return;
    const generation=this.generation;
    try {
      const summaries=await invoke<import("../discovery/types").DiscoveryRunSummaryView[]>("list_discovery_runs",{request:{artifact_id:null}});
      const summary=summaries.find(s=>s.run_id===runId);
      if(generation!==this.generation)return;
      if(summary&&summary.registrations?.length===0&&summary.review_status!==this.meta.review_status) {
        if(summary.review_status==="discarded") {
          this.meta.review_status="discarded";this.renderHeader();this.renderFooter();this.syncCheckboxes();
        }
        const envelope=await invoke<import("../discovery/types").DiscoveryReviewEnvelopeView>("get_discovery_review",{runId});
        if(generation!==this.generation)return;
        await this.open(envelope.outcome,{...this.meta,review_status:envelope.review_status,disposition:envelope.disposition,registrations:envelope.registrations});return;
      }
      const registrations=await invoke<import("../discovery/registration-types").RegistrationSummary[]>("list_discovery_registrations",{runId});
      if(generation!==this.generation||registrations.length===0)return;
      this.meta.registrations=registrations;
      this.meta.review_status=registrations.every(r=>r.state==="withdrawn")?"withdrawn":"registered";
      this.accepted=true;
      if(this.outcome?.review){this.outcome.review.acceptance.state=this.meta.review_status==="withdrawn"?"blocked":"registered";}
      if(this.model)this.model.units.forEach(u=>{u.acceptance=this.meta.review_status==="withdrawn"?"blocked":u.acceptance;});
      this.renderHeader();this.renderFooter();this.syncCheckboxes();
    }catch { /* The ledger can retry; do not discard an open review/draft on read failure. */ }
  }

  isOpen(): boolean { return !this.host.hidden; }

  isMapLinkedOpen(): boolean {
    return this.isOpen() && this.mapLinked && Boolean(this.meta.proposal);
  }

  reapplyMapScope(): void {
    if (!this.isMapLinkedOpen()) return;
    this.syncMapScope();
  }

  focusDomainObject(domainId: string): boolean {
    const proposal = this.meta.proposal;
    if (!proposal || !this.isOpen()) return false;
    const found = findProposalTargetForDomainObject(proposal.items, domainId, proposal.changeSetId);
    if (!found) return false;
    if (found.changeSetKey !== keyOf(proposal.item)) {
      void proposal.controller.open(found.changeSetKey, undefined, found.focusTarget ?? undefined);
      return true;
    }
    if (found.focusTarget) {
      const target = this.findTarget(found.focusTarget);
      if (target) {
        this.lock(target);
        const cardEl = this.list.querySelector<HTMLElement>(`[data-target="${found.focusTarget}"]`);
        cardEl?.scrollIntoView({ block: "nearest", behavior: "smooth" });
        return true;
      }
    }
    return false;
  }

  private toggleMapLinked(force?: boolean): void {
    this.mapLinked = force !== undefined ? force : !this.mapLinked;
    this.host.classList.toggle("is-map-linked", this.mapLinked);
    this.renderHeader();
    this.graph?.resize();
    this.syncMapScope();
  }

  private syncMapScope(focusDomainId?: string | null): void {
    const proposal = this.meta.proposal;
    if (!this.isOpen() || !this.mapLinked || !proposal) {
      if (this.mapScopeApplied) {
        this.mapScopeApplied = false;
        eventBus.emit("review-map-scope", { active: false, nodeIds: [], relationIds: [] });
      }
      return;
    }
    const graph = this.deps?.getGraph?.();
    if (!graph) return;
    const scope = computeProposalMapScope(graph, proposal.items, proposal.item, this.mapScopeIncludeChain);
    this.mapScopeApplied = true;
    eventBus.emit("review-map-scope", {
      active: true,
      nodeIds: scope.nodeIds,
      relationIds: scope.relationIds,
      focusDomainId: focusDomainId ?? null,
      description: scope.description,
    });
  }

  async open(outcome: DiscoveryOutcome, meta: ReviewRunMeta = {}): Promise<void> {
    const wasOpen = this.isOpen();
    const generation = ++this.generation;
    this.graph?.destroy(); this.graph = null;
    this.outcome = outcome;
    this.meta = meta;
    if (!meta.proposal) {
      this.mapLinked = false;
    } else if (meta.mapLinked !== undefined) {
      this.mapLinked = meta.mapLinked;
    } else if (!wasOpen) {
      const availableWidth = this.host.parentElement?.clientWidth
        || (typeof window !== "undefined" ? window.innerWidth : 0);
      this.mapLinked = defaultProposalMapLinked(availableWidth);
    }
    this.host.classList.toggle("is-map-linked", this.mapLinked);
    this.model = buildModel(outcome);
    this.doc = null; this.bytes = new Uint8Array(); this.stale = null;
    this.locked = null; this.lockedAnchor = 0; this.rawMode = false;
    this.graphMode = this.model.units.length < GRAPH_UNIT_LIMIT; this.evidenceMode = false;
    const review = outcome.review;
    // A proposal is read-only here: no unit selection, nothing to accept.
    this.accepted = !meta.proposal && (review?.acceptance.state === "registered"
      || meta.review_status === "registered" || meta.review_status === "withdrawn");
    this.eligible = meta.proposal ? new Set() : new Set(review?.units.filter(unit => unit.acceptance !== "blocked").map(unit => unit.unit_ref) ?? []);
    this.selected = new Set(meta.proposal ? [] : review?.acceptance.selected_units ?? []);
    if (this.selected.size === 0) this.eligible.forEach(ref => this.selected.add(ref));
    this.tab = "overview";
    const draft = this.readDraft();
    if (draft && !this.accepted) {
      this.selected = new Set(draft.selected.filter(ref => this.eligible.has(ref)));
      this.tab = draft.tab;
    }
    this.proposalPreview = null;
    this.proposalItemPlan = null;
    this.proposalBusy = false;
    if (meta.proposal) {
      const nextKey = `${keyOf(meta.proposal.item)}:${meta.proposal.item.proposalFingerprint}`;
      const atoms = reviewAtomsOf(meta.proposal.item);
      if (nextKey !== this.proposalKey) {
        this.proposalKey = nextKey;
        this.proposalAtoms = atoms;
        this.proposalSelected = meta.proposal.item.state === "staged"
          ? defaultAtomSelection(atoms)
          : new Set();
      } else {
        this.proposalAtoms = atoms;
      }
    } else {
      this.proposalKey = null;
      this.proposalAtoms = [];
      this.proposalSelected = new Set();
    }
    this.host.hidden = false;
    this.returnChip.hidden = true;
    this.renderHeader();
    this.renderTabs();
    this.renderList();
    this.renderFooter();
    this.preview.replaceChildren(el("p", "review-preview-empty", "正在读取来源 Markdown…"));
    const source = outcome.view.source;
    const proposal = meta.proposal;
    if (proposal) {
      // The snapshot was read by the backend for this investigation (a live
      // sandbox copy when the proposal was made there) — never re-read here.
      if (proposal.document) {
        this.doc = proposal.document;
        this.bytes = new TextEncoder().encode(proposal.document.source);
      } else {
        this.stale = proposal.documentError ?? "无法读取提案引用的 Markdown 快照。";
      }
      void this.loadProposalPreview(proposal, generation);
    } else if (source === null) {
      this.stale = "发现结果没有记录来源快照。";
    } else {
      try {
        const doc = await markdownDocument(source.artifact_id, source.conversion_id);
        if (generation !== this.generation) return;
        if (doc.snapshot.content_hash !== source.content_hash) {
          this.stale = `当前 Markdown 内容哈希 ${shortId(doc.snapshot.content_hash)} 与运行时 ${shortId(source.content_hash)} 不一致；锚点已失效，不做近似定位。`;
        } else {
          this.doc = doc;
          this.bytes = new TextEncoder().encode(doc.source);
        }
      } catch (error) {
        if (generation !== this.generation) return;
        this.stale = `无法读取运行时的 Markdown 快照：${String(error)}`;
      }
    }
    this.renderHeader();
    this.renderFooter();
    const restored = (proposal?.focusTarget ? this.findTarget(proposal.focusTarget) : null)
      ?? (draft?.target ? this.findTarget(draft.target) : null);
    const first = this.model.units.find(unit => unit.anchors.length > 0);
    const firstRel = !first ? this.model.relations.find(rel => rel.evidence.length > 0) : undefined;
    const firstSemantic = (!first && !firstRel && proposal)
      ? semanticReviewCards(proposal.item)[0]
      : undefined;
    this.lock(
      restored ?? (first
        ? this.unitTarget(first)
        : firstRel
          ? this.relationTarget(firstRel)
          : firstSemantic && proposal
            ? this.semanticCardTarget(proposal, firstSemantic).target
            : null),
      false,
    );
    this.syncMapScope();
  }

  /**
   * Manual proposal review with an empty queue: an explicit empty state
   * instead of doing nothing (accepted / discarded proposals are not listed).
   */
  openEmptyProposals(investigationId: string): void {
    this.close();
    this.host.hidden = false;
    const title = el("div", "review-title");
    title.append(el("span", "eyebrow", "REVIEW"), el("h2", "", "提案审核"));
    const actions = el("div", "review-header-actions");
    actions.append(button("关闭", () => this.close()));
    this.header.replaceChildren(title, actions, el("p", "review-meta", `调查 ${shortId(investigationId)}`));
    this.tabs.replaceChildren();
    this.list.replaceChildren(el("p", "review-empty", "当前没有待审核的提案。"));
    this.preview.replaceChildren(el("p", "review-preview-empty",
      "已接受或已丢弃的提案不再列在这里；agent 提交新的提案（或修订旧提案）后，再点「审核变更」。"));
    this.footer.replaceChildren(el("p", "review-action-feedback", "没有待审核提案。"), button("关闭", () => this.close()));
  }

  suspend(): void {
    if (this.outcome === null) return;
    this.host.hidden = true;
    this.returnChip.hidden = false;
    const label = this.returnChip.querySelector<HTMLElement>(".review-return-open");
    if (label) label.textContent = `返回审核工作区 · ${this.meta.title ?? "内容发现"}`;
    if (this.mapScopeApplied) {
      this.mapScopeApplied = false;
      eventBus.emit("review-map-scope", { active: false, nodeIds: [], relationIds: [] });
    }
  }

  resume(): void {
    if (this.outcome === null) return;
    this.host.hidden = false;
    this.returnChip.hidden = true;
    this.graph?.resize();
    this.syncMapScope();
  }

  close(): void {
    this.generation++;
    this.graph?.destroy(); this.graph = null;
    this.outcome = null; this.model = null; this.doc = null;
    this.mapLinked = false;
    this.host.classList.remove("is-map-linked");
    this.host.hidden = true;
    this.returnChip.hidden = true;
    if (this.mapScopeApplied) {
      this.mapScopeApplied = false;
      eventBus.emit("review-map-scope", { active: false, nodeIds: [], relationIds: [] });
    }
  }

  // ---------------------------------------------------------------- state

  private draftKey(): string | null {
    return this.outcome?.review && !this.meta.proposal ? `mathscape:review-draft:${this.outcome.review.run_id}` : null;
  }

  private readDraft(): Draft | null {
    const key = this.draftKey();
    if (!key) return null;
    try {
      const draft = JSON.parse(localStorage.getItem(key) ?? "null") as Draft | null;
      return draft?.fingerprint === this.outcome!.review!.result_fingerprint ? draft : null;
    } catch { return null; }
  }

  /** A presentation draft only; the backend re-validates any acceptance. */
  private saveDraft(): void {
    // A read-only historical/discarded view has no eligible selection. Do not
    // replace the user's actual pre-discard review draft with that empty set.
    if(this.accepted||this.meta.review_status==="discarded"||this.meta.review_status==="withdrawn")return;
    const key = this.draftKey();
    if (!key) return;
    const draft: Draft = {
      fingerprint: this.outcome!.review!.result_fingerprint,
      selected: [...this.selected].sort(),
      target: this.locked ? `${this.locked.kind}:${this.locked.id}` : null,
      tab: this.tab,
    };
    try { localStorage.setItem(key, JSON.stringify(draft)); } catch { /* Storage may be unavailable. */ }
  }

  private title(ref: string): string {
    return this.model?.unitByRef.get(ref)?.title ?? this.meta.proposal?.overview.title(ref) ?? ref;
  }

  /** Proposal view: where a relation end lives relative to the shown snapshot. */
  private relationEndTag(ref: string): string | null {
    const proposal = this.meta.proposal;
    if (!proposal || this.model?.unitByRef.has(ref)) return null;
    const group = proposal.overview.groupOf(ref);
    return group === null ? "已有对象" : `跨快照 · 快照 ${group + 1}/${proposal.groupCount}`;
  }

  /** Relation ends not among the shown units, drawn as dashed external nodes. */
  private externalEnds(): ReviewGraphExternal[] {
    const proposal = this.meta.proposal;
    if (!proposal) return [];
    const model = this.model!;
    const ends = new Map<string, ReviewGraphExternal>();
    for (const relation of model.relations) {
      for (const ref of [relation.source, relation.target]) {
        if (!ref || model.unitByRef.has(ref) || ends.has(ref)) continue;
        const group = proposal.overview.groupOf(ref);
        ends.set(ref, group === null
          ? { ref, label: `${this.title(ref)}（已有）`, kind: "existing" }
          : { ref, label: `${this.title(ref)}（快照 ${group + 1}）`, kind: "cross" });
      }
    }
    return [...ends.values()];
  }

  private unitTarget(unit: WUnit): Target {
    return { kind: "unit", id: unit.ref, label: unit.title, anchors: unit.anchors, units: [unit.ref], relation: null };
  }

  private referenceTarget(reference: WReference): Target {
    return {
      kind: "reference", id: reference.id, label: `引用「${reference.text}」`, anchors: [reference.anchor],
      units: [reference.owner, ...reference.candidates], relation: null,
    };
  }

  private relationTarget(relation: WRelation): Target {
    return {
      kind: "relation", id: relation.id,
      label: `${this.title(relation.source)} —${relationLabel(relation.relation)}→ ${this.title(relation.target)}`,
      anchors: relation.evidence, units: [relation.source, relation.target], relation: relation.id,
      note: relation.evidence.length === 0 ? "该关系没有原文证据范围。" : undefined,
    };
  }

  private issueTarget(issue: WIssue): Target {
    const owner = issue.owner ? this.model!.unitByRef.get(issue.owner) : undefined;
    if (issue.evidence.length > 0 || !owner?.anchors[0]) {
      return {
        kind: "issue", id: issue.id, label: `${issueKindLabel(issue.kind)}：${issue.observation}`,
        anchors: issue.evidence, units: issue.owner ? [issue.owner] : [], relation: null,
        note: issue.evidence.length === 0 ? "该问题没有原文范围，也没有可回退的单元。" : undefined,
      };
    }
    return {
      kind: "issue", id: issue.id, label: `${issueKindLabel(issue.kind)}：${issue.observation}`,
      anchors: [owner.anchors[0]], units: [owner.ref], relation: null,
      note: `问题未提供独立原文范围；显示所属单元「${owner.title}」的第一个锚点。`,
    };
  }

  private diagnosticTarget(diagnostic: WDiagnostic): Target {
    const unit = diagnostic.related.map(ref => this.model!.unitByRef.get(ref)).find(candidate => candidate?.anchors[0]);
    return {
      kind: "diagnostic", id: diagnostic.id, label: `${diagnostic.code}：${diagnostic.message}`,
      anchors: unit ? [unit.anchors[0]] : [], units: diagnostic.related, relation: null,
      note: unit
        ? `诊断未提供独立原文范围；显示相关单元「${unit.title}」的第一个锚点。`
        : "诊断未提供独立原文范围，也没有相关单元可回退。",
    };
  }

  private semanticCardTarget(proposal: ProposalWorkspaceMeta, card: SemanticReviewCard): { target: Target; jumpGroup: number | null } {
    const allAnchors = new Map<string, import("./proposal-model").ProposalAnchor>();
    for (const anchor of proposal.item.anchors ?? []) {
      allAnchors.set(anchor.span_ref, anchor);
      if (anchor.span_id && !allAnchors.has(anchor.span_id)) allAnchors.set(anchor.span_id, anchor);
    }
    const resolved = card.evidenceRefs.flatMap(ref => allAnchors.get(ref) ?? []);
    const local = resolved.filter(anchor => anchor.artifact === proposal.snapshot);
    let jumpGroup: number | null = null;
    if (local.length === 0 && resolved.length > 0) {
      const targetGroup = proposal.overview.groups.find(g => g.artifact === resolved[0].artifact);
      if (targetGroup && targetGroup.index !== proposal.groupIndex) jumpGroup = targetGroup.index;
    }
    const anchors = local.map(anchor => reviewAnchor({
      purpose: "semantic_evidence",
      range: { start: anchor.range.start, end: anchor.range.end },
      block_ids: anchor.block_ids,
      excerpt: anchor.excerpt,
    }));
    const note = card.evidenceRefs.length === 0
      ? "该语义对象没有直接引用原文片段（如理论或概念节点）；请点击连向它的对齐线或精确说法查看原文。"
      : jumpGroup !== null
        ? `该对象的原文证据位于快照 ${jumpGroup + 1}/${proposal.groupCount}；点击此卡片可自动切过去查看原文。`
        : undefined;
    return {
      target: {
        kind: "semantic",
        id: card.localRef,
        label: `${card.noun} · ${card.title}`,
        anchors,
        units: [card.localRef],
        relation: card.kind === "alignment" ? card.localRef : null,
        note,
      },
      jumpGroup,
    };
  }

  private findTarget(key: string): Target | null {
    const model = this.model!;
    const [kind, ...rest] = key.split(":");
    const id = rest.join(":");
    if (kind === "unit") { const unit = model.unitByRef.get(id); return unit ? this.unitTarget(unit) : null; }
    if (kind === "reference") { const item = model.references.find(r => r.id === id); return item ? this.referenceTarget(item) : null; }
    if (kind === "relation") { const item = model.relations.find(r => r.id === id); return item ? this.relationTarget(item) : null; }
    if (kind === "issue") { const item = model.issues.find(r => r.id === id); return item ? this.issueTarget(item) : null; }
    if (kind === "diagnostic") { const item = model.diagnostics.find(r => r.id === id); return item ? this.diagnosticTarget(item) : null; }
    if (kind === "semantic" && this.meta.proposal) {
      const card = semanticReviewCards(this.meta.proposal.item).find(c => c.localRef === id);
      return card ? this.semanticCardTarget(this.meta.proposal, card).target : null;
    }
    return null;
  }

  private lock(target: Target | null, save = true): void {
    this.locked = target;
    this.lockedAnchor = 0;
    this.hovering = false;
    this.syncCurrent();
    this.renderPreview(target, 0);
    if (save) this.saveDraft();
    if (this.mapLinked && this.meta.proposal && target) {
      const stagedIds = this.meta.proposal.item.result.staged_ids ?? {};
      const proposed = (this.meta.proposal.item.proposal.proposed_objects ?? []).find((o) => o.local_ref === target.id);
      const focusDomainId = stagedIds[target.id] ?? proposed?.target_id ?? null;
      this.syncMapScope(focusDomainId);
    }
  }

  private hover(target: Target): void {
    // Keep the right-hand preview calm while moving the pointer across cards;
    // clicking (or Enter/Space) locks the preview to the chosen item.
    this.hovering = true;
    this.syncCurrent(target);
  }

  private unhover(): void {
    if (!this.hovering) return;
    this.hovering = false;
    this.syncCurrent();
  }

  private syncCurrent(target = this.locked): void {
    const key = target ? `${target.kind}:${target.id}` : "";
    this.list.querySelectorAll<HTMLElement>("[data-target]").forEach(item => {
      item.classList.toggle("is-current", item.dataset.target === key);
    });
    this.graph?.setCurrent(target?.units ?? [], target?.relation ?? null);
  }

  private bindTarget(item: HTMLElement, target: () => Target): void {
    const resolved = target();
    item.dataset.target = `${resolved.kind}:${resolved.id}`;
    item.tabIndex = 0;
    item.addEventListener("click", event => {
      if ((event.target as HTMLElement).closest("input, button:not(.review-item-main)")) return;
      this.lock(target());
    });
    item.addEventListener("keydown", event => {
      if (event.target === item && (event.key === "Enter" || event.key === " ")) { event.preventDefault(); this.lock(target()); }
    });
    item.addEventListener("mouseenter", () => this.hover(target()));
    item.addEventListener("mouseleave", () => this.unhover());
  }

  // --------------------------------------------------------------- header

  private renderHeader(): void {
    const outcome = this.outcome!;
    const source = outcome.view.source;
    const title = el("div", "review-title");
    const proposal = this.meta.proposal;
    title.append(el("span", "eyebrow", "REVIEW"), el("h2", "", `${proposal ? "提案审核" : "内容发现审核"} · ${this.meta.title ?? source?.artifact_id ?? "未知材料"}`));
    const facts = proposal ? [
      `提案 ${shortId(proposal.changeSetId)} v${proposal.version}`,
      proposal.state === "staged" ? "未审批" : "阻塞",
      `提出者 ${formatProposedBy(proposal.proposedBy)}`,
      ...(proposal.snapshot ? [`快照 ${shortId(proposal.snapshot)}`] : []),
    ] : [
      `流水线：${workflowStatusLabel(outcome.outcome)}`,
      ...(this.meta.review_status ? [`审核：${acceptanceLabel(this.meta.review_status)}`] : []),
      `运行 ${shortId(outcome.run.run_id)}`,
      ...(outcome.review ? [`结果指纹 ${shortId(outcome.review.result_fingerprint)}`] : []),
      ...(this.meta.updated_at ? [`更新于 ${this.meta.updated_at}`] : []),
    ];
    const meta = el("p", "review-meta", facts.join(" · "));
    const state = el("span", `review-state ${this.stale ? "is-stale" : "is-live"}`, this.stale ? "锚点失效" : "锚点有效");
    if (this.stale) state.title = this.stale;
    const actions = el("div", "review-header-actions");
    if (proposal) {
      const mapBtn = button(
        this.mapLinked ? "全屏精读模式" : "地图联动分屏",
        () => this.toggleMapLinked(),
        `review-map-link-toggle${this.mapLinked ? " is-active" : ""}`,
      );
      mapBtn.title = this.mapLinked
        ? "切换回全屏双栏精读审核"
        : "缩小为右侧抽屉，在左侧主地图上同步高亮提案涉及的节点、连线与 1 跳上下文";
      actions.append(mapBtn);
      if (this.mapLinked) {
        const group = dependencyGroups(proposal.items).find((g) => g.some((c) => keyOf(c) === keyOf(proposal.item)));
        if (group && group.length > 1) {
          actions.append(
            button(
              this.mapScopeIncludeChain ? `高亮：依赖组 (${group.length})` : "高亮：仅本提案",
              () => {
                this.mapScopeIncludeChain = !this.mapScopeIncludeChain;
                this.syncMapScope();
                this.renderHeader();
              },
            ),
          );
        }
      }
    }
    const back = button("返回选区", () => this.openSelection());
    back.disabled = this.stale !== null || !source?.requested_range || this.doc === null;
    const open = button("打开原文", () => this.openSource(this.currentAnchor()));
    open.disabled = source === null;
    actions.append(back, open, button("返回地图", () => this.suspend()), button("关闭", () => this.close()));
    this.header.replaceChildren(title, state, actions, meta);
  }

  private currentAnchor(): ReviewAnchor | undefined {
    return this.locked?.anchors[this.lockedAnchor];
  }

  private openSource(anchor?: ReviewAnchor): void {
    const source = this.outcome?.view.source;
    if (!source) return;
    this.suspend();
    eventBus.emit("open-source", {
      artifactId: source.artifact_id,
      conversionId: source.conversion_id,
      title: this.meta.title ?? "来源 Markdown",
      focus: anchor && this.stale === null ? { start: anchor.start, end: anchor.end, blockIds: anchor.block_ids } : undefined,
    });
  }

  private openSelection(): void {
    const range = this.outcome?.view.source?.requested_range;
    if (!range || !this.doc) return;
    const blockIds = this.doc.blocks
      .filter(block => block.range.start < range.end && block.range.end > range.start)
      .map(block => block.id);
    this.openSource({ start: range.start, end: range.end, block_ids: blockIds, excerpt: "", purpose: "selection" });
  }

  // ----------------------------------------------------------------- tabs

  private renderTabs(): void {
    const model = this.model!;
    const tabs: [Tab, string][] = [
      ["overview", "总览"],
      ["units", `${this.snapshotScope()}单元 ${model.units.length}`],
      ...(this.meta.proposal ? [] as [Tab, string][] : [["references", `引用 ${model.references.length}`] as [Tab, string]]),
      ["relations", `${this.snapshotScope()}关系 ${model.relations.length}`],
      ["diagnostics", `诊断 ${model.issues.length + model.diagnostics.length}`],
      ["graph", "局部结构图"],
    ];
    this.tabs.setAttribute("role", "tablist");
    this.tabs.replaceChildren(...tabs.map(([tab, label]) => {
      const item = button(label, () => { this.tab = tab; this.renderTabs(); this.renderList(); this.saveDraft(); }, "review-tab");
      item.setAttribute("role", "tab");
      item.setAttribute("aria-selected", String(tab === this.tab));
      return item;
    }));
  }

  /** Tab prefix when a proposal spans several snapshots: the tabs count only the shown one. */
  private snapshotScope(): string {
    return (this.meta.proposal?.groupCount ?? 1) > 1 ? "本快照" : "";
  }

  private currentListScrollKey(): string {
    const proposal = this.meta.proposal;
    const scope = proposal
      ? `proposal:${proposal.changeSetId}@${proposal.version}`
      : `run:${this.outcome?.run.run_id ?? "none"}`;
    return `${scope}:${this.tab}`;
  }

  private renderList(): void {
    if (this.renderedListScrollKey && this.list.children.length > 0) {
      this.listScrollTopByKey.set(this.renderedListScrollKey, this.list.scrollTop);
    }
    const nextScrollKey = this.currentListScrollKey();
    const savedScroll = this.listScrollTopByKey.get(nextScrollKey) ?? 0;
    this.renderedListScrollKey = nextScrollKey;
    this.graph?.destroy(); this.graph = null;
    this.restoringScroll = true;
    this.list.replaceChildren();
    ({
      overview: () => this.renderOverview(),
      units: () => this.renderUnits(),
      references: () => this.renderReferences(),
      relations: () => this.renderRelations(),
      diagnostics: () => this.renderDiagnostics(),
      graph: () => this.renderGraph(),
    })[this.tab]();
    this.list.scrollTop = savedScroll;
    this.restoringScroll = false;
    this.syncCurrent(this.hovering ? undefined : this.locked);
  }

  private renderOverview(): void {
    const outcome = this.outcome!;
    const model = this.model!;
    if (this.meta.proposal) {
      this.renderProposalOverview(this.meta.proposal);
      return;
    }
    const unresolved = model.references.filter(reference => reference.status === "unresolved").length;
    const summary = el("div", "review-summary");
    const stat = (value: number, label: string) => {
      const box = el("div", "review-stat");
      box.append(el("strong", "", String(value)), el("span", "", label));
      return box;
    };
    summary.append(
      stat(model.units.length, "单元"), stat(model.references.length, "引用"), stat(unresolved, "未解析引用"),
      stat(model.relations.length, "关系"), stat(model.issues.length + model.diagnostics.length, "问题与诊断"),
      stat(model.pending.length, "待完成任务"),
    );
    this.list.append(
      summary,
      el("p", "review-note", `两阶段内容发现${workflowStatusLabel(outcome.outcome)}。${this.meta.review_status==="discarded"?"结果已放弃，仅供查看；可从发现记录点击恢复审核。":this.meta.review_status==="withdrawn"?"该登记已撤回；这是原始发现结果，不代表活动地图。":this.accepted?"已保存登记；部分对象可能已撤回或后续修改，请以登记回执为准。":"结果尚未登记。"}审核图中的对象都是候选，不是当前正式地图对象。`),
    );
    if (model.pending.length > 0) {
      this.list.append(el("p", "review-warning review-pending", `尚有 ${model.pending.length} 个事实任务未完成：${model.pending.map(task => task.owner ? this.title(task.owner) : task.task_ref).join("、")}`));
    }
    const blockers = outcome.review?.acceptance.blockers ?? [];
    if (blockers.length > 0) {
      this.list.append(el("p", "review-warning", `以下单元需修订，未被默认选中：${blockers.map(ref => this.title(ref)).join("、")}`));
    }
    if (this.stale) this.list.append(el("p", "review-warning", this.stale));
    if (model.issues.some(issue => issue.kind === "suspected_conversion_error") && outcome.outcome !== "awaiting_patch_review") {
      this.list.append(this.patchSidecar());
    }
    this.list.append(this.runSummary(outcome.run));
    const details = el("details", "review-json");
    details.append(el("summary", "", "查看完整展示数据"), el("pre", "", JSON.stringify(outcome.view, null, 2)));
    this.list.append(details);
  }

  private patchSidecar(): HTMLElement {
    const outcome = this.outcome!;
    const box = el("div", "review-patch-sidecar");
    const status = el("span", "review-note", "仅处理转换异常，不会自动改写原文。");
    const run = button("生成 Markdown 修订建议", async () => {
      run.disabled = true;
      status.textContent = "正在生成修订建议…";
      try {
        const review = await invoke<{ status: string; message: string | null; patch_set: unknown; patch_set_id: string | null }>(
          "run_markdown_patch", { request: { run_id: outcome.run.run_id, profile_id: null } },
        );
        status.textContent = review.message ?? review.status;
        const source = outcome.view.source;
        if (review.patch_set && review.patch_set_id && source) {
          this.suspend();
          eventBus.emit("open-source", {
            artifactId: source.artifact_id,
            conversionId: source.conversion_id,
            title: this.meta.title ?? "Markdown 修订审核",
            patchRunId: outcome.run.run_id,
            patchMode: "manual",
          });
        }
      } catch (error) {
        status.textContent = `修订建议失败：${String(error)}`;
      } finally {
        run.disabled = false;
      }
    });
    box.append(el("h4", "", "Markdown 转换校准"), run, status);
    return box;
  }

  private runSummary(run: DiscoveryRun): HTMLElement {
    const usage = run.total_tokens === null || run.total_tokens === undefined ? "token 数未知" : `${run.total_tokens} tokens`;
    const admission = run.admission === "automatic_candidate" ? "自动候选策略（尚未登记）" : "等待人工审核";
    const timeout = run.request_timeout_seconds === null ? "原运行期限未记录" : `总期限 ${run.request_timeout_seconds} 秒`;
    return el("p", "review-run", `${run.profile_id} · ${run.requested_model} · ${run.attempts} 次调用 · ${usage} · ${run.elapsed_ms} ms · ${timeout} · ${admission}`);
  }

  private renderMath(text: string, className: string): HTMLElement {
    const node = el("div", `${className} markdown-body`);
    node.innerHTML = this.md.render(text);
    node.querySelectorAll("a").forEach(link => link.removeAttribute("href"));
    return node;
  }

  private depth(unit: WUnit): number {
    let value = 0;
    let parent = unit.parent;
    const seen = new Set<string>();
    while (parent && !seen.has(parent)) {
      seen.add(parent); value += 1; parent = this.model!.unitByRef.get(parent)?.parent ?? null;
    }
    return value;
  }

  private renderUnits(): void {
    const selectable = this.outcome!.review !== null && !this.meta.proposal;
    const proposalSelectable = Boolean(this.meta.proposal && this.meta.proposal.item.state === "staged");
    const atomByRef = new Map(this.proposalAtoms.map(atom => [atom.localRef, atom]));
    for (const unit of this.model!.units) {
      const item = el("article", `review-item review-unit state-${unit.acceptance ?? "none"}`);
      item.style.setProperty("--review-depth", String(this.depth(unit)));
      const heading = el("div", "review-item-heading");
      if (selectable) {
        const checkbox = document.createElement("input");
        checkbox.type = "checkbox";
        checkbox.className = "review-unit-checkbox";
        checkbox.dataset.unit = unit.ref;
        checkbox.setAttribute("aria-label", `选择来源单元 ${unit.title}`);
        checkbox.onchange = () => this.toggleUnit(unit.ref, checkbox.checked);
        heading.append(checkbox);
      } else if (proposalSelectable) {
        const atom = atomByRef.get(unit.ref);
        if (atom) heading.append(this.makeProposalAtomCheckbox(atom, unit.title));
      }
      heading.append(el("strong", "", unit.title));
      if (this.meta.proposal) {
        const atom = atomByRef.get(unit.ref);
        if (atom) {
          const amendedTag = this.makeProposalUserAmendedTag(this.meta.proposal.item, atom);
          if (amendedTag) heading.append(amendedTag);
          const amendBtn = this.makeProposalAmendButton(this.meta.proposal, atom, unit.title);
          if (amendBtn) heading.append(amendBtn);
        }
      }
      const meta = [
        unitKindLabel(unit.kind), completenessLabel(unit.completeness), factStatusLabel(unit.factStatus),
        ...(unit.acceptance ? [acceptanceLabel(unit.acceptance)] : []),
        ...(unit.parent ? [`隶属 ${this.title(unit.parent)}`] : []),
      ].join(" · ");
      item.append(heading, el("span", "review-item-meta", meta), this.renderMath(unit.excerpt, "review-excerpt"));
      if (unit.facts.length > 0) {
        const facts = el("div", "review-facts");
        unit.facts.forEach((fact, index) => {
          const chip = button(`${fact.kind}：${fact.text}`, () => this.lock({
            kind: "fact", id: `${unit.ref}#${index}`, label: `${fact.kind}「${fact.text}」`, anchors: [fact.anchor], units: [unit.ref], relation: null,
          }), "review-fact");
          facts.append(chip);
        });
        item.append(facts);
      }
      this.bindTarget(item, () => this.unitTarget(unit));
      this.list.append(item);
    }
    this.syncCheckboxes();
  }

  private renderReferences(): void {
    if (this.model!.references.length === 0) { this.list.append(el("p", "review-empty", "本次运行没有来源引用。")); return; }
    for (const reference of this.model!.references) {
      const item = el("article", `review-item review-reference reference-${reference.status}`);
      const candidates = reference.candidates.length > 0 ? ` · 候选 ${reference.candidates.map(ref => this.title(ref)).join("、")}` : "";
      item.append(
        el("strong", "", `${reference.text} · ${referenceStatusLabel(reference.status)}`),
        el("span", "review-item-meta", `${this.title(reference.owner)}${candidates} · ${reference.reason}`),
      );
      this.bindTarget(item, () => this.referenceTarget(reference));
      this.list.append(item);
    }
  }

  private renderRelations(): void {
    if (this.model!.relations.length === 0 && this.model!.structure.length === 0) {
      this.list.append(el("p", "review-empty", "本次运行没有来源关系。"));
      return;
    }
    const proposalSelectable = Boolean(this.meta.proposal && this.meta.proposal.item.state === "staged");
    const atomByRef = new Map(this.proposalAtoms.map(atom => [atom.localRef, atom]));
    for (const relation of this.model!.relations) {
      const item = el("article", `review-item review-relation${relation.change === "retire" ? " is-retired" : ""}`);
      const tags = [...new Set([this.relationEndTag(relation.source), this.relationEndTag(relation.target)].filter((tag): tag is string => tag !== null))];
      item.classList.toggle("is-cross", tags.some(tag => tag.startsWith("跨快照")));
      const label = `${this.title(relation.source)} —${relationLabel(relation.relation)}→ ${this.title(relation.target)}`;
      const atom = proposalSelectable ? atomByRef.get(relation.id) : undefined;
      const anyAtom = this.meta.proposal ? atomByRef.get(relation.id) : undefined;
      if (atom || anyAtom) {
        const heading = el("div", "review-item-heading");
        if (atom) heading.append(this.makeProposalAtomCheckbox(atom, label));
        heading.append(el("strong", "", label));
        if (this.meta.proposal && anyAtom) {
          const amendedTag = this.makeProposalUserAmendedTag(this.meta.proposal.item, anyAtom);
          if (amendedTag) heading.append(amendedTag);
          const amendBtn = this.makeProposalAmendButton(this.meta.proposal, anyAtom, label);
          if (amendBtn) heading.append(amendBtn);
        }
        item.append(heading);
      } else {
        item.append(el("strong", "", label));
      }
      item.append(
        el("span", "review-item-meta", `${relation.evidence.length} 处证据${relation.bases.length > 0 ? ` · ${relation.bases.join("；")}` : ""}`),
        ...tags.map(tag => el("span", `review-relation-tag${tag.startsWith("跨快照") ? " is-cross-tag" : ""}`, tag)),
      );
      this.bindTarget(item, () => this.relationTarget(relation));
      this.list.append(item);
    }
    if (this.model!.structure.length > 0) {
      this.list.append(el("h4", "review-subheading", "结构关系"));
      const list = el("ul", "review-structure");
      this.model!.structure.forEach(edge => list.append(el("li", "", `${this.title(edge.parent)} ⊃ ${this.title(edge.child)}`)));
      this.list.append(list);
    }
  }

  private renderDiagnostics(): void {
    const model = this.model!;
    if (model.issues.length === 0 && model.diagnostics.length === 0) {
      this.list.append(el("p", "review-empty", "没有来源问题或确定性诊断。"));
      return;
    }
    if (model.issues.length > 0) {
      this.list.append(el("h4", "review-subheading", "来源问题"));
      for (const issue of model.issues) {
        const item = el("article", "review-item review-issue");
        const repeated = issue.occurrences > 1 ? `（聚合 ${issue.occurrences} 条）` : "";
        item.append(
          el("strong", "", `${issue.stages} · ${issueKindLabel(issue.kind)}${repeated}`),
          el("span", "review-item-meta", `${issue.owner ? `${this.title(issue.owner)} · ` : ""}${issue.observation}`),
        );
        if (issue.evidence.length === 0) item.append(el("span", "review-fallback", "无独立原文范围"));
        this.bindTarget(item, () => this.issueTarget(issue));
        this.list.append(item);
      }
    }
    if (model.diagnostics.length > 0) {
      this.list.append(el("h4", "review-subheading", "确定性诊断"));
      for (const diagnostic of model.diagnostics) {
        const item = el("article", `review-item review-diagnostic severity-${diagnostic.severity}`);
        item.append(
          el("strong", "", `${diagnostic.severity === "error" ? "验证错误" : diagnostic.severity === "warning" ? "非阻塞警告" : "提示"} · ${diagnostic.code}`),
          el("span", "review-item-meta", `${diagnostic.path} · ${diagnostic.message}`),
          el("span", "review-fallback", "诊断未提供独立原文范围"),
        );
        this.bindTarget(item, () => this.diagnosticTarget(diagnostic));
        this.list.append(item);
      }
    }
  }

  private renderGraph(): void {
    const model = this.model!;
    const controls = el("div", "review-graph-controls");
    const toggle = button(this.graphMode ? "切换为分层列表" : "切换为图模式", () => { this.graphMode = !this.graphMode; this.renderList(); });
    controls.append(toggle);
    this.list.append(controls);
    if (!this.graphMode) {
      if (model.units.length >= GRAPH_UNIT_LIMIT) {
        this.list.append(el("p", "review-note", `本次结果有 ${model.units.length} 个单元，默认以分层列表显示。`));
      }
      const tree = el("div", "review-layered");
      for (const unit of model.units) {
        const row = el("div", `review-layered-row state-${this.graphState(unit)}`, unit.title);
        row.style.setProperty("--review-depth", String(this.depth(unit)));
        this.bindTarget(row, () => this.unitTarget(unit));
        tree.append(row);
      }
      this.list.append(tree);
      return;
    }
    const evidenceLabel = el("label", "review-evidence-toggle");
    const evidence = document.createElement("input");
    evidence.type = "checkbox";
    evidence.checked = this.evidenceMode;
    evidenceLabel.append(evidence, document.createTextNode(" 证据模式（显示原文范围标记）"));
    controls.append(evidenceLabel);
    const legend = el("div", "review-graph-legend");
    [["selectable", "可接受"], ["blocked", "阻塞"], ["pending", "待完成事实"], ["registered", "已登记"]]
      .forEach(([state, label]) => legend.append(el("span", `review-legend-item state-${state}`, label)));
    legend.append(el("span", "review-legend-item is-selected", "已选中入图"), el("span", "review-legend-item is-current", "当前回链"));
    const container = el("div", "review-graph");
    this.list.append(legend, container);
    const evidenceItems = () => model.units.flatMap(unit => unit.anchors.map((_, index) => ({
      id: `${unit.ref}#${index}`, unit: unit.ref, label: `${unit.title} · 原文 ${index + 1}`,
    })));
    this.graph = new ReviewGraph(
      container,
      model.units.map(unit => ({ ref: unit.ref, label: unit.title, state: this.graphState(unit) })),
      model.structure,
      model.relations.map(relation => ({ id: relation.id, source: relation.source, target: relation.target, label: changedRelationLabel(relation.change, relationLabel(relation.relation)) })),
      {
        unit: (ref, hover) => {
          const unit = model.unitByRef.get(ref);
          if (unit) (hover ? this.hover(this.unitTarget(unit)) : this.lock(this.unitTarget(unit)));
        },
        relation: (id, hover) => {
          const relation = model.relations.find(candidate => candidate.id === id);
          if (relation) (hover ? this.hover(this.relationTarget(relation)) : this.lock(this.relationTarget(relation)));
        },
        evidence: id => {
          const [ref, index] = id.split("#");
          const unit = model.unitByRef.get(ref);
          if (!unit) return;
          this.lock(this.unitTarget(unit));
          this.showAnchor(Number(index));
        },
        leave: () => this.unhover(),
      },
      this.externalEnds(),
    );
    this.graph.setSelected(this.selected);
    if (this.evidenceMode) this.graph.setEvidence(evidenceItems());
    evidence.onchange = () => {
      this.evidenceMode = evidence.checked;
      this.graph?.setEvidence(this.evidenceMode ? evidenceItems() : []);
    };
  }

  private graphState(unit: WUnit): "selectable" | "blocked" | "pending" | "registered" {
    if (unit.acceptance === "blocked") return "blocked";
    if (unit.acceptance === "registered" || unit.acceptance === "accepted") return "registered";
    if (unit.factStatus !== "processed") return "pending";
    return "selectable";
  }

  // -------------------------------------------------------------- preview

  private showAnchor(index: number): void {
    if (!this.locked || index < 0 || index >= this.locked.anchors.length) return;
    this.lockedAnchor = index;
    this.renderPreview(this.locked, index);
  }

  private renderPreview(target: Target | null, index: number, transient = false): void {
    this.preview.classList.toggle("is-transient", transient);
    if (target === null) {
      this.preview.replaceChildren(el("p", "review-preview-empty", "点击左侧的单元、引用、关系或诊断以查看原文。"));
      return;
    }
    const anchor = target.anchors[index];
    const heading = el("div", "review-preview-heading");
    heading.append(
      el("span", "review-preview-purpose", anchor ? anchorPurposeLabel(anchor.purpose) : "无原文范围"),
      el("strong", "review-preview-label", target.label),
    );
    const controls = el("div", "review-preview-controls");
    if (target.anchors.length > 1 && !transient) {
      target.anchors.forEach((_, i) => {
        const item = button(`证据 ${i + 1}`, () => this.showAnchor(i), "review-anchor-tab");
        item.setAttribute("aria-pressed", String(i === index));
        controls.append(item);
      });
    }
    const mode = button(this.rawMode ? "查看渲染" : "查看原文", () => { this.rawMode = !this.rawMode; this.renderPreview(this.locked, this.lockedAnchor); });
    mode.disabled = anchor === undefined || this.doc === null;
    const open = button("在阅读器中打开", () => this.openSource(anchor));
    open.disabled = anchor === undefined || this.doc === null;
    controls.append(mode, open);
    const pdf = button("PDF 原页", () => void this.openPdfBacklink(anchor), "review-pdf-backlink");
    pdf.disabled = anchor === undefined || this.doc === null || this.stale !== null;
    controls.append(pdf);
    const children: HTMLElement[] = [heading, controls];
    const semanticPanel = (target.kind === "semantic" && this.meta.proposal)
      ? renderSemanticComparisonPanel(this.md, this.meta.proposal.item, target.id)
      : null;
    if (semanticPanel) children.push(semanticPanel);
    if (target.note && !semanticPanel) children.push(el("p", "review-fallback-note", target.note));
    const server = anchor && this.meta.proposal?.anchors.find(entry => entry.range.start === anchor.start && entry.range.end === anchor.end);
    if (server) {
      const origin = server.origin === "head" ? "已有证据" : server.origin === "staged" ? "其他提案中的证据" : "本提案新建证据";
      const page = server.page ? `PDF 第 ${server.page.page_number} 页` : "无唯一 PDF 页映射";
      const blocks = server.compiled ? `${server.block_ids.length} 个原文块` : "未编译（阻塞提案），块与页未确定";
      children.push(el("p", "review-item-meta", `${origin} · ${page} · ${blocks}${server.granularity ? ` · ${server.granularity}` : ""}`));
    }
    if (this.stale) {
      if (!semanticPanel || anchor !== undefined) {
        children.push(el("p", "review-stale", this.stale));
      }
      // A proposal anchor still shows the backend's excerpt, rendered with
      // KaTeX, clearly marked as not checked against the snapshot.
      if (this.meta.proposal && anchor?.excerpt) children.push(this.unverifiedQuote(anchor.excerpt));
    } else if (anchor === undefined) {
      if (!semanticPanel) children.push(el("p", "review-preview-empty", "该条目没有可定位的原文范围。"));
    } else if (this.doc === null) {
      children.push(el("p", "review-preview-empty", "正在读取来源 Markdown…"));
    } else {
      const check = checkAnchor(this.doc, this.bytes, anchor);
      if (!check.ok) {
        children.push(el("p", "review-stale", `锚点失效：${check.reason}不做近似定位。`));
      } else if (this.rawMode) {
        children.push(rawAnchorPreview(anchor, check));
      } else {
        const raw = el("details", "review-raw-details");
        raw.append(el("summary", "", `查看原文 · UTF-8 [${anchor.start}, ${anchor.end})`), rawAnchorPreview(anchor, check));
        children.push(renderAnchorFragment(this.doc, this.bytes, anchor, check.blocks), raw);
      }
    }
    this.preview.replaceChildren(...children);
  }

  private async openPdfBacklink(anchor?: ReviewAnchor): Promise<void> {
    const source = this.outcome?.view.source;
    if (!source || !anchor || this.stale !== null) return;
    try {
      const backlink = await getSourceBacklink({
        artifact_id: source.artifact_id,
        conversion_id: source.conversion_id,
        start: anchor.start,
        end: anchor.end,
        block_ids: anchor.block_ids,
      });
      if (backlink.kind === "markdown_only" || !backlink.pdf_artifact_id || !backlink.pdf_page_indices?.length) {
        this.preview.append(el("p", "review-fallback-note", backlink.reason ?? "当前锚点没有 PDF 页映射。"));
        return;
      }
      const pages = backlink.pdf_page_indices;
      if (backlink.kind === "candidate_pdf_pages" && pages.length > 1) {
        const note = el("p", "review-fallback-note", backlink.reason ?? "该锚点对应多个候选 PDF 页面，请选择。");
        const choices = el("div", "review-preview-controls");
        pages.forEach((page) => {
          choices.append(button("打开 PDF 第 " + (page + 1) + " 页", () => this.openPdfPage(backlink.pdf_artifact_id!, page)));
        });
        this.preview.append(note, choices);
        return;
      }
      if (backlink.kind === "candidate_pdf_pages") {
        this.preview.append(el("p", "review-fallback-note", backlink.reason ?? "当前页码是候选定位。"));
      }
      this.openPdfPage(backlink.pdf_artifact_id, pages[0]);
    } catch (error) {
      this.preview.append(el("p", "review-stale", "PDF 回链失败：" + String(error)));
    }
  }

  private openPdfPage(artifactId: string, pageIndex: number): void {
    this.suspend();
    eventBus.emit("open-source", {
      artifactId,
      title: this.meta.title ?? "来源 PDF",
      pdfPageIndex: pageIndex,
    });
  }

  // ------------------------------------------------------------ acceptance

  private toggleUnit(ref: string, checked: boolean): void {
    const review = this.outcome!.review!;
    if (checked) {
      this.selected.add(ref);
      closeSelection(this.selected, review, this.eligible);
    } else {
      this.selected.delete(ref);
      removeDependents(this.selected, review, ref);
    }
    this.syncCheckboxes();
    this.renderFooter();
    this.saveDraft();
  }

  private syncCheckboxes(): void {
    this.list.querySelectorAll<HTMLInputElement>(".review-unit-checkbox").forEach(checkbox => {
      const ref = checkbox.dataset.unit!;
      checkbox.checked = this.selected.has(ref);
      checkbox.disabled = this.accepting || this.accepted || this.meta.review_status==="discarded" || !this.eligible.has(ref) || this.stale !== null;
    });
    this.graph?.setSelected(this.selected);
  }

  private missingDependencies(review: SourceReviewProjection): string[] {
    const units = new Map(review.units.map(unit => [unit.unit_ref, unit]));
    const missing = new Set<string>();
    for (const ref of this.selected) {
      const parent = units.get(ref)?.parent;
      if (parent && !this.selected.has(parent)) missing.add(parent);
    }
    for (const relation of review.relations) {
      if (this.selected.has(relation.source) && !this.selected.has(relation.target)) missing.add(relation.target);
    }
    return [...missing];
  }

  private renderFooter(): void {
    const review = this.outcome?.review;
    if (this.meta.proposal) {
      this.renderProposalFooter(this.meta.proposal);
      return;
    }
    if (!review) {
      this.footer.replaceChildren(el("p", "review-note", "该运行没有可接受的来源审核投影。"));
      return;
    }
    const missing = this.missingDependencies(review);
    const blocked = this.accepting || this.accepted || this.meta.review_status==="discarded" || this.stale !== null;
    const state = el("p", "review-selection-state", this.meta.review_status==="discarded"?"结果已放弃，不能接受。请先从发现记录恢复审核。":this.accepted
      ? this.meta.review_status==="withdrawn"?"登记已撤回；当前查看的是原始发现结果。重新采纳请启动新的发现。":"已保存登记；活动状态与历史请从登记回执查看。"
      : missing.length > 0
        ? `已选择 ${this.selected.size} 个单元；仍缺少依赖：${missing.map(ref => this.title(ref)).join("、")}`
        : `已选择 ${this.selected.size} 个单元；父级与来源关系端点闭合。`);
    const selectAll = button("选择全部可接受单元", () => {
      this.selected = new Set(this.eligible);
      closeSelection(this.selected, review, this.eligible);
      this.syncCheckboxes(); this.renderFooter(); this.saveDraft();
    });
    selectAll.disabled = blocked || this.eligible.size === 0;
    const clear = button("清空选择", () => { this.selected.clear(); this.syncCheckboxes(); this.renderFooter(); this.saveDraft(); });
    clear.disabled = blocked || this.selected.size === 0;
    const accept = button("接受选中内容", () => void this.accept(review), "review-accept");
    accept.disabled = blocked || this.selected.size === 0 || missing.length > 0;
    const actions = el("div", "review-footer-actions");
    actions.append(selectAll, clear, accept);
    const previous = this.footer.querySelector(".review-action-feedback")?.textContent ?? "";
    const feedback = el("p", "review-action-feedback", previous);
    feedback.setAttribute("role", "status");
    this.footer.replaceChildren(state, actions, feedback);
  }

  private async accept(review: SourceReviewProjection): Promise<void> {
    const generation = this.generation;
    this.accepting = true;
    this.renderFooter();
    this.footer.querySelector(".review-action-feedback")!.textContent = "后端正在重新绑定原文并验证接受范围…";
    this.syncCheckboxes();
    let message: string;
    try {
      const outcome = await invoke<DiscoveryAcceptanceOutcome>("accept_discovery_result", {
        request: {
          run_id: review.run_id,
          expected_result_fingerprint: review.result_fingerprint,
          selection: { kind: "explicit_units", unit_refs: [...this.selected].sort() },
        },
      });
      if (generation !== this.generation) return;
      if(outcome.state==="registration_review_required"&&outcome.registration_plan) {
        openSourceRegistrationReview(outcome.registration_plan,()=>{
          if(generation!==this.generation)return;
          this.accepted=true;this.meta.review_status="registered";
          review.acceptance.state="registered";this.renderHeader();this.renderFooter();this.syncCheckboxes();
        });
        this.accepting=false;this.renderFooter();this.syncCheckboxes();
        this.footer.querySelector(".review-action-feedback")!.textContent="已接受发现结果；需要审查重新激活或内容替换，尚未登记。关闭后可从发现记录继续。";
        eventBus.emit("discovery-runs-changed");return;
      }
      if(outcome.state==="withdrawn") {
        this.accepted=true;this.meta.review_status="withdrawn";this.accepting=false;this.renderHeader();this.renderFooter();this.syncCheckboxes();
        this.footer.querySelector(".review-action-feedback")!.textContent="这是已撤回登记的历史回执；如需重新采纳，请启动新的发现。";return;
      }
      this.accepted = true;
      review.acceptance.state = "registered";
      review.acceptance.selected_units = outcome.selected_units;
      const registered = new Set(outcome.selected_units);
      review.units.forEach(unit => { if (registered.has(unit.unit_ref)) unit.acceptance = "registered"; });
      this.model!.units.forEach(unit => { if (registered.has(unit.ref)) unit.acceptance = "registered"; });
      this.meta.review_status = "registered";
      try { localStorage.removeItem(this.draftKey()!); } catch { /* Storage may be unavailable. */ }
      message = `${outcome.already_registered ? "已存在相同来源提交" : "审核并注册完成"}：${outcome.unit_count} 个单元、${outcome.span_count} 个来源范围、${outcome.relation_count} 条关系已原子写入来源图；新建 ${outcome.created_object_count}、复用 ${outcome.reused_object_count}${outcome.partial ? "；这是部分发现结果" : ""}。`;
      eventBus.emit("source-map-changed");
      eventBus.emit("discovery-runs-changed");
    } catch (error) {
      if (generation !== this.generation) return;
      message = "接受失败：" + String(error);
    }
    this.accepting = false;
    this.renderHeader();
    this.renderFooter();
    this.footer.querySelector(".review-action-feedback")!.textContent = message;
    if (this.tab === "units" || this.tab === "graph") this.renderList(); else this.syncCheckboxes();
  }

  // ------------------------------------------------------------- proposal

  private unverifiedQuote(text: string): HTMLElement {
    const box = el("div", "review-unverified");
    box.append(el("span", "review-fallback", "未与快照核对"), this.renderMath(text, "review-excerpt review-unverified-text"));
    return box;
  }

  private orderedSelectedAtoms(): string[] {
    return this.proposalAtoms
      .filter(atom => this.proposalSelected.has(atom.localRef))
      .map(atom => atom.localRef);
  }

  private atomTitle(proposal: ProposalWorkspaceMeta, localRef: string): string {
    const fromOverview = proposal.overview.title(localRef);
    if (fromOverview && fromOverview !== localRef) return texToPlain(fromOverview).replace(/[{}]/g, "");
    const rel = proposal.overview.relationList.find(candidate => candidate.ref === localRef);
    if (rel) return `${rel.source.title} —${rel.label ?? relationLabel(rel.relation)}→ ${rel.target.title}`;
    return refTitle(proposal.item, `$new:${localRef}`);
  }

  private makeProposalAtomCheckbox(atom: ReviewAtomView, title: string): HTMLInputElement {
    const checkbox = document.createElement("input");
    checkbox.type = "checkbox";
    checkbox.className = "review-atom-checkbox";
    checkbox.dataset.atomRef = atom.localRef;
    checkbox.checked = this.proposalSelected.has(atom.localRef);
    checkbox.disabled = this.proposalBusy || this.meta.proposal?.item.state !== "staged";
    checkbox.setAttribute("aria-label", t("review.items.checkboxAria", { title }));
    checkbox.onclick = event => event.stopPropagation();
    checkbox.onchange = () => this.toggleProposalAtom(atom.localRef, checkbox.checked);
    return checkbox;
  }

  private makeProposalUserAmendedTag(item: PendingChangeSet, atom: ReviewAtomView): HTMLElement | null {
    const summary = userAmendmentForAtom(item, atom);
    if (!summary) return null;
    const tag = el("span", "review-user-amended-tag", t("review.amend.userAmendedTag"));
    const fields = summary.diffs.map(d => d.field).join(", ");
    if (fields) tag.title = `${t("review.amend.historyTag", { count: summary.diffs.length })}: ${fields}`;
    return tag;
  }

  private makeProposalAmendButton(
    proposal: ProposalWorkspaceMeta,
    atom: ReviewAtomView,
    title: string,
  ): HTMLButtonElement | null {
    if (
      proposal.item.state !== "staged"
      || atom.op === "retire"
      || atom.kind === "source_span"
      || !proposal.controller.amendItem
    ) {
      return null;
    }
    const btn = el("button", "review-atom-amend", t("review.amend.button"));
    btn.type = "button";
    btn.title = t("review.amend.buttonTitle");
    btn.disabled = this.proposalBusy;
    btn.onclick = event => {
      event.stopPropagation();
      if (this.proposalBusy) return;
      const found = rawItemForAtom(proposal.item, atom.localRef);
      if (!found) return;
      const generation = this.generation;
      openAmendItemDialog({
        item: proposal.item,
        slot: found.slot,
        localRef: atom.localRef,
        title,
        rawItem: found.raw,
        controller: proposal.controller,
        onSaved: decision => {
          if (generation !== this.generation) return;
          void proposal.controller.open(decision.nextKey ?? keyOf(proposal.item)).then(() => {
            const fb = this.footer.querySelector(".review-action-feedback");
            if (fb) fb.textContent = decision.message;
          });
        },
      });
    };
    return btn;
  }

  private toggleProposalAtom(localRef: string, checked: boolean): void {
    const proposal = this.meta.proposal;
    if (!proposal || this.proposalBusy || proposal.item.state !== "staged") return;
    this.proposalSelected = checked
      ? selectAtom(this.proposalAtoms, this.proposalSelected, localRef)
      : deselectAtom(this.proposalAtoms, this.proposalSelected, localRef);
    this.syncProposalAtomCheckboxes();
    this.footer.querySelector(".proposal-discard-confirm")?.remove();
    this.renderFooter();
    void this.loadProposalPreview(proposal, this.generation);
  }

  private setProposalAtomSelection(next: Set<string>): void {
    const proposal = this.meta.proposal;
    if (!proposal || this.proposalBusy || proposal.item.state !== "staged") return;
    this.proposalSelected = next;
    this.syncProposalAtomCheckboxes();
    this.footer.querySelector(".proposal-discard-confirm")?.remove();
    this.renderFooter();
    void this.loadProposalPreview(proposal, this.generation);
  }

  private syncProposalAtomCheckboxes(): void {
    const disabled = this.proposalBusy || this.meta.proposal?.item.state !== "staged";
    this.list.querySelectorAll<HTMLInputElement>(".review-atom-checkbox").forEach(checkbox => {
      const ref = checkbox.dataset.atomRef!;
      checkbox.checked = this.proposalSelected.has(ref);
      checkbox.disabled = disabled;
    });
    this.list.querySelectorAll<HTMLButtonElement>(".review-atom-amend").forEach(btn => {
      btn.disabled = disabled;
    });
    const counter = this.list.querySelector<HTMLElement>(".review-atom-count");
    if (counter) {
      counter.textContent = t("review.items.toolbarLabel", {
        selected: this.proposalSelected.size,
        total: this.proposalAtoms.length,
      });
    }
  }

  private async loadProposalPreview(proposal: ProposalWorkspaceMeta, generation: number): Promise<void> {
    if (proposal.item.state !== "staged") {
      this.proposalPreview = "阻塞，不能接受";
      this.proposalItemPlan = null;
      this.renderFooter();
      return;
    }
    const planGen = ++this.proposalPlanGeneration;
    const total = this.proposalAtoms.length;
    const selectedCount = this.proposalSelected.size;
    if (total > 0 && selectedCount === 0) {
      this.proposalItemPlan = null;
      this.renderFooter();
      return;
    }
    if (total > 0 && selectedCount < total) {
      this.proposalItemPlan = null;
      this.renderFooter();
      try {
        const plan = await proposal.controller.planItems(proposal.item, this.orderedSelectedAtoms());
        if (generation !== this.generation || planGen !== this.proposalPlanGeneration) return;
        this.proposalItemPlan = plan;
      } catch (error) {
        if (generation !== this.generation || planGen !== this.proposalPlanGeneration) return;
        this.proposalItemPlan = String(error);
      }
      this.renderFooter();
      return;
    }
    try {
      const preview = await proposal.controller.preview(proposal.item);
      if (generation !== this.generation || planGen !== this.proposalPlanGeneration) return;
      this.proposalPreview = preview;
      this.proposalItemPlan = null;
    } catch (error) {
      if (generation !== this.generation || planGen !== this.proposalPlanGeneration) return;
      this.proposalPreview = String(error);
    }
    this.renderFooter();
  }

  private proposalTitle(items: PendingChangeSet[], key: string): string {
    const item = items.find(candidate => keyOf(candidate) === key);
    return item ? `${titleOf(item)} v${item.version}` : key.replace(/^mathscape:change-set\//, "").slice(-14);
  }

  private renderReviewGuideBanner(): HTMLElement {
    const storageKey = "mathscape.reviewGuideDismissed";
    let dismissed = false;
    try { dismissed = localStorage.getItem(storageKey) === "1"; } catch { /* Storage may be unavailable. */ }
    const details = el("details", "review-guide-banner");
    if (!dismissed) details.open = true;
    details.append(el("summary", "", t("review.guide.summary")));
    const body = el("div", "review-guide-body");
    body.append(el("p", "", t("review.guide.why")));
    const list = el("ul", "review-guide-list");
    list.append(
      el("li", "", t("review.guide.accept")),
      el("li", "", t("review.guide.uncheck")),
      el("li", "", t("review.guide.rejectOrAmend")),
    );
    body.append(list);
    if (!dismissed) {
      const dismissBtn = button(t("review.guide.dismiss"), () => {
        try { localStorage.setItem(storageKey, "1"); } catch { /* Storage may be unavailable. */ }
        details.open = false;
        dismissBtn.remove();
      }, "review-guide-dismiss");
      body.append(dismissBtn);
    }
    details.append(body);
    return details;
  }

  private renderProposalContributionBar(item: PendingChangeSet): HTMLElement | null {
    const contrib = proposalContributionSummary(item, this.proposalAtoms);
    if (contrib.totalCount === 0 && !contrib.hasOriginDraft) return null;
    const bar = el("div", "review-contrib-bar");
    const pills = el("div", "review-contrib-pills");
    if (contrib.hasOriginDraft) {
      pills.append(el("span", "review-contrib-pill is-draft", t("review.p1.contribFromDraft")));
    }
    if (contrib.userAmendedCount > 0) {
      pills.append(el("span", "review-contrib-pill is-user", t("review.p1.contribUserAmended", { count: contrib.userAmendedCount })));
    }
    if (contrib.agentAuthoredCount > 0) {
      pills.append(el("span", "review-contrib-pill is-agent", t("review.p1.contribAgentDrafted", { count: contrib.agentAuthoredCount })));
    }
    bar.append(pills);
    if (contrib.needsOwnCheckNudge) {
      bar.append(el("p", "review-contrib-nudge", t("review.p1.contribNudge")));
    }
    return bar;
  }

  private renderProposalOverview(proposal: ProposalWorkspaceMeta): void {
    const { item, items, overview } = proposal;
    const debts = proposalDebts(item);

    // ── Layer 1: Decision layer (always open at top) ───────────────────────
    if (item.state === "staged") {
      this.list.append(this.renderReviewGuideBanner());
    }
    const serves = servesLines(item.serves);
    if (serves.length > 0) {
      const box = el("div", "review-proposal-serves");
      for (const line of serves) box.append(el("p", `is-${line.kind}`, line.text));
      this.list.append(box);
    }
    if (item.originDraft) {
      const draft = item.originDraft;
      const card = el("div", "review-origin-draft-card");
      card.dataset.claimId = draft.claimId;
      card.append(el("div", "review-origin-draft-heading", t("review.originDraft.heading")));
      card.append(el("p", "review-origin-draft-line", `${t("review.originDraft.userClaim")}：${draft.userClaim}`));
      if (draft.agentMirror) {
        card.append(el("p", "review-origin-draft-line", `${t("review.originDraft.agentMirror")}：${draft.agentMirror}`));
      }
      if (draft.gapNote) {
        card.append(el("p", "review-origin-draft-line", `${t("review.originDraft.gapNote")}：${draft.gapNote}`));
      }
      if (draft.inkSnapshotId) {
        card.append(
          el(
            "p",
            "review-origin-draft-meta",
            t("review.originDraft.ink", { label: draft.inkLabel?.trim() || draft.inkSnapshotId }),
          ),
        );
      }
      this.list.append(card);
    }
    const contribBar = this.renderProposalContributionBar(item);
    if (contribBar) this.list.append(contribBar);

    if (item.proposal.rationale) {
      this.list.append(el("p", "review-proposal-rationale", texToPlain(item.proposal.rationale).replace(/[{}]/g, "")));
    }
    if (this.stale) this.list.append(el("p", "review-warning", this.stale));
    const overrideCount = (item.result.diagnostics ?? []).filter(d => d.code === "overrides_user_amendment").length;
    if (overrideCount > 0) {
      this.list.append(el("p", "review-override-banner", t("review.amend.overrideBanner", { count: overrideCount })));
    }
    const unverified = proposal.anchors.filter(anchor => !anchor.verified).length;
    if (unverified) this.list.append(el("p", "review-warning", `${unverified} 处锚点的引文未能在后端与快照核对，按 Agent 引文显示。`));

    if (item.state === "staged" && this.proposalAtoms.length > 0) {
      const toolbar = el("div", "review-atom-toolbar");
      toolbar.append(el("span", "review-atom-count", t("review.items.toolbarLabel", {
        selected: this.proposalSelected.size,
        total: this.proposalAtoms.length,
      })));
      const controls = el("div", "review-atom-toolbar-actions");
      controls.append(
        button(t("review.items.selectLowRisk"), () => this.setProposalAtomSelection(defaultAtomSelection(this.proposalAtoms))),
        button(t("review.items.selectAll"), () => this.setProposalAtomSelection(new Set(this.proposalAtoms.map(atom => atom.localRef)))),
        button(t("review.items.clear"), () => this.setProposalAtomSelection(new Set())),
      );
      toolbar.append(controls);
      this.list.append(toolbar);
      if (this.proposalAtoms.some(atom => !atom.defaultSelected)) {
        this.list.append(el("p", "review-note review-atom-d19-hint", t("review.items.d19Hint")));
      }
    }

    if (proposal.groupCount > 1) {
      const shown = overview.groups[proposal.groupIndex];
      if (shown) {
        const pageHint = shown.pages
          ? `（PDF 第 ${shown.pages.from === shown.pages.to ? shown.pages.from : `${shown.pages.from}–${shown.pages.to}`} 页）`
          : "";
        this.list.append(el("p", "review-snapshot-scope",
          `快照 ${proposal.groupIndex + 1}/${proposal.groupCount}${pageHint} · 本快照 ${shown.units} 单元 / ${shown.relations} 关系${shown.crossRelations ? `（其中 ${shown.crossRelations} 条跨快照）` : ""}`));
      }
      const switcher = el("div", "review-graph-controls review-snapshot-switcher");
      for (const group of overview.groups) {
        const pageTag = group.pages
          ? `（第 ${group.pages.from === group.pages.to ? group.pages.from : `${group.pages.from}–${group.pages.to}`} 页）`
          : "";
        const choice = button(`快照 ${group.index + 1}/${proposal.groupCount}${pageTag}`, () => void proposal.controller.open(keyOf(item), group.index));
        choice.append(el("small", "review-snapshot-counts", ` · ${group.units} 单元 / ${group.relations} 关系`));
        choice.title = `本快照 ${group.units} 单元 / ${group.relations} 关系 · ${group.anchors} 处证据${group.crossRelations ? `，${group.crossRelations} 条跨快照` : ""}${group.artifact ? ` · ${group.artifact}` : ""}`;
        choice.setAttribute("aria-pressed", String(group.index === proposal.groupIndex));
        switcher.append(choice);
      }
      this.list.append(el("h4", "review-subheading", `本提案涉及 ${proposal.groupCount} 个快照`), switcher);
    }

    this.renderProposalSourceUnits(proposal);
    this.renderProposalRelations(proposal);
    this.renderProposalSemantic(proposal);

    // ── Layer 2: Totals, open checks, queue & history (progressive) ────────
    const dependents = dependentsIndex(items).get(keyOf(item)) ?? [];
    const hasDeps = item.dependencies.length > 0 || dependents.length > 0;
    const hasHistory = items.some(candidate => (candidate.history?.length ?? 0) > 0);
    const contextMetaParts: string[] = [t("review.p1.layerContextItems", { count: items.length })];
    if (debts.length > 0) contextMetaParts.push(t("review.p1.layerContextDebts", { count: debts.length }));
    if (proposal.groupCount > 1) contextMetaParts.push(t("review.p1.layerContextSnapshots", { count: proposal.groupCount }));
    if (hasDeps) contextMetaParts.push(t("review.p1.layerContextDeps"));
    if (hasHistory) contextMetaParts.push(t("review.p1.layerContextHistory"));

    const contextLayer = el("details", "review-layer review-layer-context");
    if (items.length > 1 || debts.length > 0 || hasHistory || hasDeps || proposal.groupCount > 1) {
      contextLayer.open = true;
    }
    contextLayer.append(el("summary", "", t("review.p1.layerContext", { meta: contextMetaParts.join(" · ") })));
    const contextBody = el("div", "review-layer-body");

    const summary = el("div", "review-summary");
    const stat = (value: number, label: string) => {
      const box = el("div", "review-stat");
      box.append(el("strong", "", String(value)), el("span", "", label));
      return box;
    };
    summary.classList.add("review-proposal-totals");
    summary.append(
      stat(overview.units, "单元"),
      ...(overview.semanticNodes > 0 ? [stat(overview.semanticNodes, "语义对象")] : []),
      stat(overview.relations, "关系"),
      (() => {
        const box = stat(debts.length, t("review.plain.debtLabel"));
        box.title = t("review.plain.debtHint");
        return box;
      })(),
    );
    contextBody.append(summary, el("p", "review-note review-proposal-scope",
      `以上为整份提案（v${item.version}）的总数${overview.spans ? `，另含 ${overview.spans} 处原文证据` : ""}${proposal.groupCount > 1 ? `，分布在 ${proposal.groupCount} 个快照` : ""}。`));
    if (proposal.groupCount <= 1) {
      const shown = overview.groups[proposal.groupIndex];
      if (shown) {
        contextBody.append(el("p", "review-snapshot-scope",
          `本快照 ${shown.units} 单元 / ${shown.relations} 关系${shown.crossRelations ? `（其中 ${shown.crossRelations} 条跨快照）` : ""}`));
      }
    }
    contextBody.append(el("p", "review-note",
      item.state === "staged" && this.proposalAtoms.length > 0
        ? t("review.items.noteFineGrained")
        : t("review.plain.disclaimer")));

    // Queue: every pending version; the current one is marked.
    contextBody.append(el("h4", "review-subheading", `待审核提案 ${items.length}`));
    for (const candidate of items) {
      const key = keyOf(candidate);
      const row = el("article", `review-item review-proposal state-${candidate.state}`);
      row.classList.toggle("is-current", key === keyOf(item));
      row.tabIndex = 0;
      const cleanCandidateTitle = texToPlain(titleOf(candidate)).replace(/[{}]/g, "");
      row.append(
        el("strong", "", `${cleanCandidateTitle} v${candidate.version}`),
        el("span", "review-item-meta", `${stateLabel(candidate.state)} · ${formatProposedBy(candidate.proposedBy)} · round ${candidate.roundId}`),
      );
      if (candidate.targetObjectTitle && candidate.proposal.rationale && candidate.proposal.rationale.trim() !== candidate.targetObjectTitle.trim()) {
        row.append(el("span", "review-item-meta", truncatePlain(texToPlain(candidate.proposal.rationale).replace(/[{}]/g, ""), 76)));
      }
      row.onclick = () => { if (key !== keyOf(item)) void proposal.controller.open(key); };
      contextBody.append(row);
      // Older versions of the same change set stay folded.
      if (candidate.history?.length) {
        const history = el("details", "review-proposal-history");
        history.append(el("summary", "", `历史版本 ${candidate.history.length} 个（已折叠）`));
        const list = el("ul", "review-structure");
        for (const old of candidate.history) {
          const codes = old.diagnostics.map(diagnostic => diagnosticLabel(diagnostic.code)).filter(Boolean);
          const splitTo = old.decision && old.decision.partial === true && typeof old.decision.split_to_version === "number"
            ? old.decision.split_to_version
            : null;
          const splitTag = splitTo !== null
            ? ` · ${old.state === "accepted" ? t("review.items.historyPartialAccept", { version: splitTo }) : t("review.items.historyPartialReject", { version: splitTo })}`
            : "";
          const authorTag = old.proposedBy === "user:amend" || old.proposedBy === "system:split"
            ? ` · ${formatProposedBy(old.proposedBy)}`
            : "";
          const li = el("li", "", `v${old.version} · ${stateLabel(old.state)}${authorTag}${splitTag} · ${old.createdAt}${codes.length ? ` · ${[...new Set(codes)].join("、")}` : ""}`);
          const revDiff = computeSupersedesDiff(old.version, old.proposal, candidate, (r) => refTitle(candidate, r));
          if (revDiff && (revDiff.added.length || revDiff.removed.length || revDiff.modified.length)) {
            const sub = el("ul", "review-history-diff");
            if (revDiff.added.length) sub.append(el("li", "", `相对 v${old.version} 新增：${revDiff.added.join("、")}`));
            if (revDiff.removed.length) sub.append(el("li", "", `相对 v${old.version} 移除：${revDiff.removed.join("、")}`));
            for (const mod of revDiff.modified) {
              sub.append(el("li", "", `修订「${mod.title}」：${mod.summaries.join("；")}`));
            }
            li.append(sub);
          }
          list.append(li);
        }
        history.append(list);
        contextBody.append(history);
      }
    }

    // Dependencies both ways.
    if (hasDeps) {
      contextBody.append(el("h4", "review-subheading", "依赖"));
      const list = el("ul", "review-structure");
      for (const dependency of item.dependencies) {
        const pending = items.some(candidate => keyOf(candidate) === keyOf(dependency));
        list.append(el("li", "", `依赖 ${this.proposalTitle(items, keyOf(dependency))}${pending ? "" : "（已处理）"}${dependency.referencedIds?.length ? ` · 引用 ${dependency.referencedIds.length} 个对象` : ""}`));
      }
      for (const dependent of dependents) list.append(el("li", "", `被 ${this.proposalTitle(items, dependent)} 依赖`));
      contextBody.append(list);
    }

    // Structured open checks (Debt): body, kind tag, id in small grey text.
    if (debts.length) {
      const heading = el("h4", "review-subheading", `${t("review.plain.debtLabel")} ${debts.length}`);
      heading.title = t("review.plain.debtHint");
      contextBody.append(heading);
      for (const debt of debts) {
        const view = debtView(debt);
        const card = el("article", "review-item review-debt");
        const debtHeading = el("div", "review-item-heading");
        debtHeading.append(el("span", "review-debt-origin", view.origin));
        if (view.tag) debtHeading.append(el("span", "review-debt-tag", view.tag));
        card.append(debtHeading, el("p", "review-debt-body", view.body));
        if (view.id) card.append(el("small", "review-debt-id", view.id));
        contextBody.append(card);
      }
    }
    contextLayer.append(contextBody);
    this.list.append(contextLayer);

    // ── Layer 3: Workspace diagnostics & engineering details ───────────────
    const groups = targetDiagnosticGroups(item);
    const objectGroups = groups.filter(group => group.targetId !== null);
    const general = groups.find(group => group.targetId === null);
    const diagCount = objectGroups.reduce((acc, g) => acc + g.diagnostics.length, 0) + (general?.diagnostics.length ?? 0);
    if (diagCount > 0) {
      const hasBlockingError =
        objectGroups.some(g => g.diagnostics.some(d => d.level === "error")) ||
        Boolean(general?.diagnostics.some(d => d.level === "error" || !d.level));
      const diagLayer = el("details", "review-layer review-layer-diagnostics");
      if (hasBlockingError) diagLayer.open = true;
      diagLayer.append(el("summary", "", t("review.p1.layerDiagnostics", { count: diagCount })));
      const diagBody = el("div", "review-layer-body");
      if (objectGroups.length) {
        diagBody.append(el("h4", "review-subheading", "工作区已有对象的问题"));
        for (const group of objectGroups) {
          const card = el("article", "review-item review-diagnostic severity-warning");
          card.append(el("strong", "", group.title ?? shortId(group.targetId!)), el("small", "review-debt-id", group.targetId!));
          for (const diagnostic of group.diagnostics) card.append(el("span", "review-item-meta", `${diagnosticLabel(diagnostic.code)}：${diagnostic.message}`));
          diagBody.append(card);
        }
      }
      if (general) {
        diagBody.append(el("h4", "review-subheading", "提案级诊断"));
        for (const diagnostic of general.diagnostics) {
          const card = el("article", `review-item review-diagnostic severity-${diagnostic.level === "warn" ? "warning" : diagnostic.level ?? "error"}`);
          card.append(el("strong", "", diagnosticLabel(diagnostic.code)), el("span", "review-item-meta", diagnostic.message));
          diagBody.append(card);
        }
      }
      diagLayer.append(diagBody);
      this.list.append(diagLayer);
    }
  }

  /**
   * 语义层：共享对象、对齐线、一笔账、约定卡的白话卡片和审核项。每项都有
   * 「反馈给 agent」：只把引用插入对话输入框，不发送、不改提案状态。
   */
  private renderProposalSemantic(proposal: ProposalWorkspaceMeta): void {
    const { item } = proposal;
    const cards = semanticReviewCards(item);
    const general = proposalLevelReviewItems(item);
    if (cards.length === 0 && general.length === 0) return;
    const proposalRef = { title: titleOf(item), version: item.version };
    const feedback = (target: Omit<FeedbackTarget, "proposal">) => feedbackButton({ ...target, proposal: proposalRef }, (inserted) => {
      this.list.querySelector(".semantic-feedback-result")?.remove();
      this.list.prepend(el("p", "review-note semantic-feedback-result", inserted
        ? "已把引用插入对话输入框（未发送）。补一句你的意见后再发送。"
        : "没有打开可输入的沙箱对话；请先打开沙箱对话再反馈。"));
    });
    this.list.append(el("h4", "review-subheading", `语义层 ${cards.length}（共享对象 / 对齐线 / 账 / 约定卡）`));
    this.list.append(el("p", "review-note", "点击任意带证据的卡片可在右侧查看原文（跨快照时自动跳转）。状态只写到候选为止；审阅对齐线、确认还清是接受之后在地图上的对象级操作，和“接受本提案”分开。"));
    const atomByRef = new Map(this.proposalAtoms.map(atom => [atom.localRef, atom]));
    const proposalSelectable = item.state === "staged";
    for (const card of cards) {
      const article = el("article", `review-item semantic-review-card kind-${card.kind}`);
      const { target, jumpGroup } = this.semanticCardTarget(proposal, card);
      const heading = el("div", "review-item-heading");
      const atom = proposalSelectable ? atomByRef.get(card.localRef) : undefined;
      const anyAtom = atomByRef.get(card.localRef);
      if (atom) heading.append(this.makeProposalAtomCheckbox(atom, card.title));
      heading.append(el("span", "review-debt-tag", card.noun), el("strong", "", texToPlain(card.title).replace(/[{}]/g, "")));
      if (atom) {
        const amendBtn = this.makeProposalAmendButton(proposal, atom, card.title);
        if (amendBtn) heading.append(amendBtn);
      }
      article.append(heading);
      const tagRow = el("div", "review-item-tags");
      if (anyAtom) {
        const amendedTag = this.makeProposalUserAmendedTag(item, anyAtom);
        if (amendedTag) tagRow.append(amendedTag);
      }
      if (atom && !atom.lowRisk) tagRow.append(el("span", "review-atom-risk-tag is-manual", t("review.items.manualReviewBadge")));
      if (atom && atom.dependsOn.length > 0) {
        tagRow.append(el("span", "review-relation-tag", t("review.items.dependsBadge", {
          deps: atom.dependsOn.map(dep => this.atomTitle(proposal, dep)).join("、"),
        })));
      }
      if (card.op !== "create") tagRow.append(el("span", "review-relation-tag", card.op === "edit" ? "修改" : card.op === "retire" ? "退役" : card.op));
      if (card.evidenceRefs.length > 0) {
        tagRow.append(el("span", `review-relation-tag${jumpGroup !== null ? " is-cross-tag" : ""}`,
          jumpGroup !== null ? `${card.evidenceRefs.length} 处证据 · 到快照 ${jumpGroup + 1}` : `${target.anchors.length} 处证据`));
      }
      if (tagRow.children.length > 0) article.append(tagRow);
      for (const line of card.lines) article.append(el("span", "review-item-meta", texToPlain(line).replace(/[{}]/g, "")));
      for (const diagnostic of card.diagnostics) {
        const review = SEMANTIC_REVIEW_CODES.has(diagnostic.code);
        const row = el("div", `semantic-review-item severity-${diagnostic.level === "warn" ? "warning" : diagnostic.level ?? "error"}`);
        row.append(el("span", "", `${review ? "审核项" : "问题"}：${review ? reviewItemText(diagnostic) : `${diagnosticLabel(diagnostic.code)}：${diagnostic.message}`}`));
        row.append(feedback({ noun: "审核项", name: `${card.noun} ${card.localRef}`, detail: card.title, id: card.stagedId, code: reviewItemCode(diagnostic) }));
        article.append(row);
      }
      article.append(feedback({ noun: card.noun, name: card.localRef, detail: card.title, id: card.stagedId }));
      article.dataset.target = `${target.kind}:${target.id}`;
      article.tabIndex = 0;
      const activate = () => {
        if (jumpGroup !== null) {
          void proposal.controller.open(keyOf(item), jumpGroup, `semantic:${card.localRef}`);
        } else {
          this.lock(this.semanticCardTarget(proposal, card).target);
        }
      };
      article.addEventListener("click", event => {
        if ((event.target as HTMLElement).closest("input, button:not(.review-item-main)")) return;
        activate();
      });
      article.addEventListener("keydown", event => {
        if (event.target === article && (event.key === "Enter" || event.key === " ")) { event.preventDefault(); activate(); }
      });
      article.addEventListener("mouseenter", () => this.hover(this.semanticCardTarget(proposal, card).target));
      article.addEventListener("mouseleave", () => this.unhover());
      this.list.append(article);
    }
    for (const diagnostic of general) {
      const row = el("article", "review-item semantic-review-item severity-info");
      row.append(el("strong", "", `审核项：${reviewItemText(diagnostic)}`),
        feedback({ noun: "审核项", name: "整份提案", detail: null, id: null, code: reviewItemCode(diagnostic) }));
      this.list.append(row);
    }
  }

  /** Source-unit atoms of the whole change set, selectable right from Overview. */
  private renderProposalSourceUnits(proposal: ProposalWorkspaceMeta): void {
    const { item, overview } = proposal;
    const unitAtoms = this.proposalAtoms.filter(atom => atom.kind === "source_unit");
    if (unitAtoms.length === 0) return;
    const objectsByRef = new Map((item.proposal.proposed_objects ?? []).map(obj => [obj.local_ref, obj]));
    const selectable = item.state === "staged";
    this.list.append(el("h4", "review-subheading", t("review.items.sourceUnitsHeading", { count: unitAtoms.length })));
    for (const atom of unitAtoms) {
      const raw = objectsByRef.get(atom.localRef);
      const fields = (atom.op === "edit" ? raw?.changes : raw?.payload) ?? {};
      const title = this.atomTitle(proposal, atom.localRef);
      const card = el("article", `review-item review-proposal-unit${atom.lowRisk ? "" : " is-manual-review"}`);
      const heading = el("div", "review-item-heading");
      if (selectable) heading.append(this.makeProposalAtomCheckbox(atom, title));
      heading.append(el("strong", "", title));
      const amendBtn = this.makeProposalAmendButton(proposal, atom, title);
      if (amendBtn) heading.append(amendBtn);
      card.append(heading);
      const tagRow = el("div", "review-item-tags");
      const amendedTag = this.makeProposalUserAmendedTag(item, atom);
      if (amendedTag) tagRow.append(amendedTag);
      const kind = typeof fields.kind === "string" ? unitKindLabel(fields.kind) : null;
      if (kind) tagRow.append(el("span", "review-relation-tag", kind));
      if (atom.op !== "create") tagRow.append(el("span", "review-relation-tag", atom.op === "edit" ? "修改" : atom.op));
      tagRow.append(el("span", `review-atom-risk-tag ${atom.lowRisk ? "is-low" : "is-manual"}`,
        atom.lowRisk ? t("review.items.lowRiskBadge") : t("review.items.manualReviewBadge")));
      const group = overview.groupOf(atom.localRef);
      if (group !== null && proposal.groupCount > 1 && group !== proposal.groupIndex) {
        tagRow.append(button(`到快照 ${group + 1}`, () => void proposal.controller.open(keyOf(item), group, `unit:${atom.localRef}`), "review-relation-jump"));
      }
      card.append(tagRow);
      if (atom.dependsOn.length > 0) {
        card.append(el("span", "review-item-meta", t("review.items.dependsBadge", {
          deps: atom.dependsOn.map(dep => this.atomTitle(proposal, dep)).join("、"),
        })));
      }
      const localUnit = this.model?.unitByRef.get(atom.localRef);
      if (localUnit) {
        this.bindTarget(card, () => this.unitTarget(localUnit));
      } else if (group !== null && group !== proposal.groupIndex) {
        card.tabIndex = 0;
        card.addEventListener("click", event => {
          if ((event.target as HTMLElement).closest("input, button")) return;
          void proposal.controller.open(keyOf(item), group, `unit:${atom.localRef}`);
        });
      }
      this.list.append(card);
    }
  }

  /** Every relation of the change set, across snapshots, with a small graph. */
  private renderProposalRelations(proposal: ProposalWorkspaceMeta): void {
    const { item, overview } = proposal;
    const atomByRef = new Map(this.proposalAtoms.map(atom => [atom.localRef, atom]));
    const selectable = item.state === "staged";
    this.list.append(el("h4", "review-subheading", `节点关系 ${overview.relations}（整份提案）`));
    if (overview.relationList.length === 0) {
      this.list.append(el("p", "review-empty", "本提案没有来源关系。"));
      return;
    }
    const list = el("ul", "review-proposal-relations");
    const where = (relation: OverviewRelation) => {
      const tags: string[] = [];
      if (relation.crossSnapshot) tags.push(`跨快照 · 快照 ${relation.source.group! + 1} → ${relation.target.group! + 1}`);
      else if (relation.source.group !== null && proposal.groupCount > 1) tags.push(`快照 ${relation.source.group + 1}`);
      if (relation.source.origin === "existing" || relation.target.origin === "existing") tags.push("连接已有对象");
      if (relation.op !== "create") tags.push(relation.op === "edit" ? "修改" : relation.op === "retire" ? "退役" : relation.op);
      return tags;
    };
    for (const relation of overview.relationList) {
      const row = el("li", `review-proposal-relation${relation.crossSnapshot ? " is-cross" : ""}${relation.op === "retire" ? " is-retired" : ""}`);
      const end = (endpoint: OverviewRelation["source"]) => el("span", `review-relation-end origin-${endpoint.origin}`, endpoint.title || "（未命名）");
      const line = el("span", "review-relation-line");
      const relLabel = relation.label ?? relationLabel(relation.relation);
      const relTitle = `${relation.source.title} —${relLabel}→ ${relation.target.title}`;
      const atom = selectable ? atomByRef.get(relation.ref) : undefined;
      const anyAtom = atomByRef.get(relation.ref);
      if (atom && atom.slot === "relation") {
        row.append(this.makeProposalAtomCheckbox(atom, relTitle));
      }
      line.append(end(relation.source), el("span", "review-relation-kind", ` —${relLabel}→ `), end(relation.target));
      row.append(line, ...where(relation).map(tag => el("span", `review-relation-tag${tag.startsWith("跨快照") ? " is-cross-tag" : ""}`, tag)));
      if (anyAtom && anyAtom.slot === "relation") {
        const amendedTag = this.makeProposalUserAmendedTag(item, anyAtom);
        if (amendedTag) row.append(amendedTag);
      }
      if (atom && atom.slot === "relation") {
        const amendBtn = this.makeProposalAmendButton(proposal, atom, relTitle);
        if (amendBtn) row.append(amendBtn);
      }
      if (relation.before) {
        const before = el("span", "review-relation-before");
        before.append(t("review.relation.before"), end(relation.before.source), el("span", "review-relation-kind", ` —${relationLabel(relation.before.relation)}→ `), end(relation.before.target));
        row.append(before);
      }
      const group = relation.source.group ?? relation.target.group;
      if (group !== null && group !== proposal.groupIndex) {
        row.append(button(`到快照 ${group + 1}`, () => void proposal.controller.open(keyOf(item), group), "review-relation-jump"));
      }
      list.append(row);
    }
    this.list.append(list);
    if (overview.unitList.length >= GRAPH_UNIT_LIMIT) {
      this.list.append(el("p", "review-note", `本提案有 ${overview.unitList.length} 个单元，关系图从略；切到各快照的「局部结构图」查看。`));
      return;
    }
    const legend = el("div", "review-graph-legend");
    legend.append(el("span", "review-legend-item", "本提案单元"), el("span", "review-legend-item is-external", "已有对象"),
      el("span", "review-legend-item is-cross", "跨快照关系（虚线）"));
    const container = el("div", "review-graph review-proposal-graph");
    this.list.append(legend, container);
    const state = item.state === "staged" ? "selectable" as const : "blocked" as const;
    const existing = new Map<string, ReviewGraphExternal>();
    for (const relation of overview.relationList) {
      for (const endpoint of [relation.source, relation.target]) {
        if (endpoint.origin === "existing" && endpoint.ref && !existing.has(endpoint.ref)) {
          existing.set(endpoint.ref, { ref: endpoint.ref, label: `${endpoint.title}（已有）`, kind: "existing" });
        }
      }
    }
    this.graph = new ReviewGraph(
      container,
      overview.unitList.map(unit => ({ ref: unit.ref, label: proposal.groupCount > 1 ? `${unit.title}（快照 ${unit.group + 1}）` : unit.title, state })),
      [],
      overview.relationList.map(relation => ({ id: relation.ref, source: relation.source.ref, target: relation.target.ref, label: changedRelationLabel(relation.op, relation.label ?? relationLabel(relation.relation)), cross: relation.crossSnapshot })),
      {
        unit: (ref, hover) => {
          const group = overview.groupOf(ref);
          if (!hover && group !== null && group !== proposal.groupIndex) void proposal.controller.open(keyOf(item), group);
        },
        relation: () => {},
        evidence: () => {},
        leave: () => {},
      },
      [...existing.values()],
    );
  }

  private renderProposalFooter(proposal: ProposalWorkspaceMeta): void {
    const item = proposal.item;
    const total = this.proposalAtoms.length;
    const selectedCount = this.proposalSelected.size;
    const isWhole = total === 0 || selectedCount === total;
    const isPartial = total > 0 && selectedCount > 0 && selectedCount < total;

    let statusText: string;
    let statusTitle = "";
    let acceptReady = item.state === "staged";

    if (item.state !== "staged") {
      const preview = this.proposalPreview;
      statusText = `${stateLabel(item.state)} · ${typeof preview === "string" ? preview : "阻塞，不能接受"}`;
      acceptReady = false;
    } else if (total > 0 && selectedCount === 0) {
      statusText = t("review.items.selectNonePrompt");
      acceptReady = false;
    } else if (isPartial) {
      const plan = this.proposalItemPlan;
      if (plan === null) {
        statusText = `${stateLabel(item.state)} · ${t("review.items.splitPreviewHint", { remaining: total - selectedCount, nextVersion: item.version + 1 })} · 影响预览计算中…`;
      } else if (typeof plan === "string") {
        statusText = `${stateLabel(item.state)} · ${plan}`;
        acceptReady = false;
      } else if (plan.missingUpstream.length > 0) {
        const deps = plan.missingUpstream
          .map(dep => this.proposalTitle(proposal.items, keyOf(dep)))
          .join("、");
        statusText = t("review.items.missingUpstream", { deps });
        acceptReady = false;
      } else {
        const splitHint = t("review.items.splitPreviewHint", {
          remaining: total - selectedCount,
          nextVersion: item.version + 1,
        });
        statusText = `${stateLabel(item.state)} · 影响：${impactSummary(plan.impact)} · ${splitHint}`;
        acceptReady = plan.impact.status === "ready";
      }
    } else {
      const preview = this.proposalPreview;
      const impact = preview === null ? "影响预览计算中…" : typeof preview === "string" ? preview : `影响：${impactSummary(preview.impact)}`;
      statusText = `${stateLabel(item.state)} · ${impact}`;
      if (preview && typeof preview !== "string" && preview.plannedWith.length) {
        statusTitle = `与 ${preview.plannedWith.length} 个上游提案一起规划`;
      }
      if (typeof preview !== "string" && preview !== null && preview.impact.status !== "ready") acceptReady = false;
    }

    const state = el("p", "review-selection-state", statusText);
    if (statusTitle) state.title = statusTitle;

    const acceptLabel = isWhole
      ? t("review.items.acceptWhole")
      : isPartial
        ? t("review.items.acceptPartial", { selected: selectedCount, total })
        : t("review.items.acceptNone", { total });
    const accept = button(
      acceptLabel,
      () => void (isPartial ? this.decideProposalItems(proposal, "accept") : this.decideProposal(proposal, "accept")),
      "review-accept",
    );
    accept.disabled = this.proposalBusy || !acceptReady;

    const actions = el("div", "review-footer-actions");
    actions.append(accept);
    const substantiveAmends = item.state === "staged"
      ? substantiveAmendmentsForSelection(item, this.proposalSelected, this.proposalAtoms)
      : [];
    if (substantiveAmends.length > 0) {
      const askPi = button(
        t("review.amend.askPiBtn"),
        () => {
          const text = buildAskPiReviewQuote(item, substantiveAmends);
          let inserted = false;
          eventBus.emit("insert-agent-feedback", { text, accept: () => { inserted = true; } });
          if (inserted) {
            eventBus.emit("reopen-sandbox-dialogue", { tab: "dialogue" });
          }
          const fb = this.footer.querySelector(".review-action-feedback");
          if (fb) {
            fb.textContent = inserted
              ? t("review.amend.askPiInserted")
              : t("review.amend.askPiNoChat");
          }
        },
        "review-ask-pi-review-btn",
      );
      askPi.title = t("review.amend.askPiTitle");
      askPi.disabled = this.proposalBusy;
      actions.append(askPi);
    }
    if (isPartial && item.state === "staged") {
      const rejectSelected = button(
        t("review.items.rejectSelected", { count: selectedCount }),
        () => this.confirmProposalItemReject(proposal),
        "review-danger",
      );
      rejectSelected.disabled = this.proposalBusy;
      const discardWhole = button(
        t("review.items.discardWhole"),
        () => this.confirmProposalDiscard(proposal),
      );
      discardWhole.disabled = this.proposalBusy;
      actions.append(rejectSelected, discardWhole);
    } else {
      const discard = button(t("review.items.discardProposal"), () => this.confirmProposalDiscard(proposal), "review-danger");
      discard.disabled = this.proposalBusy;
      actions.append(discard);
    }
    const previous = this.footer.querySelector(".review-action-feedback")?.textContent ?? "";
    const feedback = el("p", "review-action-feedback", previous);
    feedback.setAttribute("role", "status");
    const existingConfirm = this.footer.querySelector(".proposal-discard-confirm");
    this.footer.replaceChildren(state, actions, feedback);
    if (existingConfirm) this.footer.append(existingConfirm);
  }

  private confirmProposalItemReject(proposal: ProposalWorkspaceMeta): void {
    if (this.proposalBusy || this.proposalSelected.size === 0) return;
    const item = proposal.item;
    const closure = rejectAtomClosure(this.proposalAtoms, this.orderedSelectedAtoms());
    const rejectedSet = new Set(closure.all);
    const survivingSpans = new Set<string>();
    for (const atom of this.proposalAtoms) {
      if (!rejectedSet.has(atom.localRef)) {
        for (const span of atom.attachedSpans) survivingSpans.add(span);
      }
    }
    const stagedIds = item.result.staged_ids ?? {};
    const rejectedObjectIds = new Set<string>();
    for (const atom of this.proposalAtoms) {
      if (!rejectedSet.has(atom.localRef)) continue;
      if (atom.objectId) rejectedObjectIds.add(atom.objectId);
      for (const span of atom.attachedSpans) {
        if (!survivingSpans.has(span) && stagedIds[span]) rejectedObjectIds.add(stagedIds[span]);
      }
    }
    const itemKey = keyOf(item);
    const externalDependents = proposal.items.filter(other => {
      if (keyOf(other) === itemKey) return false;
      return other.dependencies.some(dep => {
        if (keyOf(dep) !== itemKey) return false;
        if (!dep.referencedIds || dep.referencedIds.length === 0) return true;
        return dep.referencedIds.some(id => rejectedObjectIds.has(id));
      });
    });

    const confirm = renderItemRejectConfirm({
      version: item.version,
      roots: closure.roots.map(ref => ({ ref, title: this.atomTitle(proposal, ref) })),
      cascaded: closure.cascaded.map(ref => ({ ref, title: this.atomTitle(proposal, ref) })),
      remainingCount: this.proposalAtoms.length - closure.all.length,
      externalDependents,
    }, choice => {
      confirm.remove();
      if (choice) void this.decideProposalItems(proposal, "reject", choice.reason, choice.cascadeExternal);
    });
    this.footer.querySelector(".proposal-discard-confirm")?.remove();
    this.footer.append(confirm);
  }

  private confirmProposalDiscard(proposal: ProposalWorkspaceMeta): void {
    if (this.proposalBusy) return;
    const preview = discardPreview(proposal.items, [keyOf(proposal.item)]);
    const confirm = renderDiscardConfirm(preview, choice => {
      confirm.remove();
      if (choice) void this.decideProposal(proposal, "discard", choice.cascade);
    });
    this.footer.querySelector(".proposal-discard-confirm")?.remove();
    this.footer.append(confirm);
  }

  private async decideProposalItems(
    proposal: ProposalWorkspaceMeta,
    decision: "accept" | "reject",
    reason: string | null = null,
    cascadeExternal = false,
  ): Promise<void> {
    if (this.proposalBusy || this.proposalSelected.size === 0) return;
    const generation = this.generation;
    this.proposalBusy = true;
    this.syncProposalAtomCheckboxes();
    this.renderFooter();
    const feedback = () => this.footer.querySelector(".review-action-feedback");
    feedback()!.textContent = decision === "accept"
      ? t("review.items.acceptingItems")
      : t("review.items.rejectingItems");
    try {
      const refs = this.orderedSelectedAtoms();
      const outcome = decision === "accept"
        ? await proposal.controller.acceptItems(proposal.item, refs)
        : await proposal.controller.rejectItems(proposal.item, refs, reason, cascadeExternal);
      if (generation !== this.generation) return;
      this.proposalBusy = false;
      if (outcome.remaining === 0) {
        this.graph?.destroy(); this.graph = null;
        this.list.replaceChildren(el("p", "review-empty", `${outcome.message}。当前调查没有待审核提案了。`));
        this.preview.replaceChildren(el("p", "review-preview-empty", "没有待审核提案。"));
        this.footer.replaceChildren(el("p", "review-action-feedback", outcome.message), button("关闭", () => this.close()));
        return;
      }
      await proposal.controller.open(outcome.nextKey ?? keyOf(proposal.item));
      const next = feedback();
      if (next) next.textContent = outcome.message;
    } catch (error) {
      if (generation !== this.generation) return;
      this.proposalBusy = false;
      this.syncProposalAtomCheckboxes();
      this.renderFooter();
      feedback()!.textContent = decision === "accept"
        ? `接受失败：${String(error)}`
        : t("review.items.rejectFailed", { reason: String(error) });
    }
  }

  private async decideProposal(proposal: ProposalWorkspaceMeta, decision: "accept" | "discard", cascade = false): Promise<void> {
    if (this.proposalBusy) return;
    const generation = this.generation;
    this.proposalBusy = true;
    this.syncProposalAtomCheckboxes();
    this.renderFooter();
    const feedback = () => this.footer.querySelector(".review-action-feedback");
    feedback()!.textContent = decision === "accept" ? "正在按当前地图重新规划并提交…" : "正在丢弃…";
    try {
      const outcome = decision === "accept"
        ? await proposal.controller.accept(proposal.item)
        : await proposal.controller.discard(proposal.item, cascade);
      if (generation !== this.generation) return;
      this.proposalBusy = false;
      if (outcome.remaining === 0) {
        // Nothing left to review: keep the workspace open on the outcome.
        this.graph?.destroy(); this.graph = null;
        this.list.replaceChildren(el("p", "review-empty", `${outcome.message}。当前调查没有待审核提案了。`));
        this.preview.replaceChildren(el("p", "review-preview-empty", "没有待审核提案。"));
        this.footer.replaceChildren(el("p", "review-action-feedback", outcome.message), button("关闭", () => this.close()));
        return;
      }
      await proposal.controller.open(outcome.nextKey ?? keyOf(proposal.item));
      const next = feedback();
      if (next) next.textContent = outcome.message;
    } catch (error) {
      if (generation !== this.generation) return;
      this.proposalBusy = false;
      this.syncProposalAtomCheckboxes();
      this.renderFooter();
      feedback()!.textContent = `${decision === "accept" ? "接受" : "丢弃"}失败：${String(error)}`;
    }
  }

}

function closeSelection(selected: Set<string>, review: SourceReviewProjection, eligible: Set<string>): void {
  const units = new Map(review.units.map(unit => [unit.unit_ref, unit]));
  let changed = true;
  while (changed) {
    changed = false;
    for (const ref of [...selected]) {
      const parent = units.get(ref)?.parent;
      if (parent && eligible.has(parent) && !selected.has(parent)) { selected.add(parent); changed = true; }
    }
    for (const relation of review.relations) {
      if (selected.has(relation.source) && eligible.has(relation.target) && !selected.has(relation.target)) {
        selected.add(relation.target); changed = true;
      }
    }
  }
}

function removeDependents(selected: Set<string>, review: SourceReviewProjection, removed: string): void {
  const removedSet = new Set([removed]);
  let changed = true;
  while (changed) {
    changed = false;
    for (const unit of review.units) {
      if (selected.has(unit.unit_ref) && unit.parent && removedSet.has(unit.parent)) {
        selected.delete(unit.unit_ref); removedSet.add(unit.unit_ref); changed = true;
      }
    }
    for (const relation of review.relations) {
      if (selected.has(relation.source) && removedSet.has(relation.target)) {
        selected.delete(relation.source); removedSet.add(relation.source); changed = true;
      }
    }
  }
}

/** Mounts the single workspace instance and routes open requests to it. */
export function mountReviewWorkspace(
  host: HTMLElement,
  deps?: { getGraph?: () => IncidenceGraph | undefined },
): DiscoveryReviewWorkspace {
  const workspace = new DiscoveryReviewWorkspace(host, deps);
  eventBus.on("open-review", (detail) => {
    void workspace.open(detail.outcome, detail.meta);
  });
  eventBus.on("open-review-empty", (detail) => workspace.openEmptyProposals(detail.investigationId));
  return workspace;
}
