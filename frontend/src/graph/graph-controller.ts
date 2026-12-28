import { LOCALE_CHANGED, t } from "../i18n";
import { THEME_CHANGED } from "../shell/theme-manager";
import type { Core, EdgeSingular, NodeSingular } from "cytoscape";
import type { DesktopSnapshot } from "../artifact/types";
import {
  hideContextMenu,
  isContextMenuOpen,
  showContextMenu,
  type ContextMenuItem,
} from "./context-menu";
import { applyInquiryReceiptMarks } from "./inquiry-overlay";
import { applyStagedOverlay } from "./staged-overlay";
import {
  applyFocusScope,
  applySelectionSpotlight,
  FOCUS_ROOT_CLASS,
  mountCytoscapeGraph,
  OUT_OF_FOCUS_CLASS,
  SELECTED_PRIMARY_CLASS,
  syncCytoscapeGraph,
  type RenderMode,
} from "./cytoscape";
import { LABEL_HOVER, refreshLabels, syncNodeLabel, type LabelSet } from "./label-hover";
import { focusSubgraph, type FocusDepth, type FocusLens, type FocusResult } from "./focus";
import { applyInkOverlay, clearInkOverlay, INK_NOTE_NODE_CLASS, type InkOverlayResult } from "./ink-overlay";
import { applyErrataReviewOverlay, clearErrataReviewOverlay } from "./errata-overlay";
import {
  collapseRedundantConversions,
  isAuxiliaryArtifactNode,
  resolveIncrementalPositions,
  type MapPoint,
} from "./layout";
import { GraphChoreographer } from "./choreographer";
import { bindMapLabelDensity } from "./label-density";
import {
  buildOrganicPosture,
  buildStudyOverviewPosture,
  buildStudySpinePosture,
  type MapPostureSpec,
  type StudySignalMode,
} from "./study-posture";
import type { LearningView } from "../semantic/api";
import type { InkLinkOverlay } from "../ink/links";
import type { IncidenceGraph, IncidenceNode } from "./projection";
import { activityGraph } from "./lifecycle";
import {
  EDGE_TYPES,
  NODE_TYPES,
  NODE_TYPE_ORDER,
  type EdgeTypeKey,
  type EdgeTypeVisual,
  type NodeTypeKey,
  type NodeTypeVisual,
} from "./taxonomy";

export type PresetName = "overview" | "material" | "source";

export const PRESET_NODE_KINDS: Record<PresetName, ReadonlySet<string>> = {
  overview: new Set(["SourceArtifact", "SourceSemanticUnit", "SourceSpan", "SemanticEntity"]),
  material: new Set(["SourceArtifact"]),
  source: new Set(["SourceArtifact", "SourceSemanticUnit", "SemanticEntity"]),
};

/** 「共享对象」开关同时控制语义层的约定卡、一笔账和它们的连线。 */
export const SEMANTIC_NODE_KINDS: ReadonlySet<string> = new Set([
  "SemanticEntity",
  "RepresentationCore",
  "DialectScope",
  "Debt",
  "Evidence",
  "OperationalProfile",
  "TheoryAdapter",
  "Transport",
  "Macro",
]);
export const SEMANTIC_RELATION_KINDS: ReadonlySet<string> = new Set([
  "Alignment",
  "RepresentationBinding",
  "SemanticEntity",
  "RepresentationCore",
  "Debt",
  "DialectScope",
  "Evidence",
  "OperationalProfile",
  "TheoryAdapter",
  "Transport",
  "Macro",
]);

/** E-D2: proof-local nodes and edges stay collapsed off the main canvas by default. */
export const PROOF_LOCAL_NODE_KINDS: ReadonlySet<string> = new Set([
  "ProofContext",
  "ProofState",
  "ProofTransition",
  "ExpressionCandidate",
  "Inference",
]);
export const PROOF_LOCAL_EDGE_KINDS: ReadonlySet<string> = new Set([
  "has_proof_root",
  "has_proof_step",
  "has_terminal_state",
  "has_inference",
  "child_of_context",
  "in_dialect_scope",
  "in_context",
  "has_goal",
  "from_state",
  "to_state",
  "located_at",
  "uses_expression",
  "has_premise",
  "concludes",
  "in_representation",
  "invokes_macro",
  "witnessed_by",
  "uses_transport",
]);

/** 语义层上线前保存的过滤设置：没有 SemanticEntity 时补上，保持原预设。 */
function migrateSavedFilter(saved: Set<string>): Set<string> {
  const legacy: string[][] = [
    ["SourceArtifact", "SourceSemanticUnit", "SourceSpan"],
    ["SourceArtifact", "SourceSemanticUnit"],
  ];
  const isLegacy = legacy.some((kinds) => kinds.length === saved.size && kinds.every((kind) => saved.has(kind)));
  if (isLegacy) saved.add("SemanticEntity");
  return saved;
}

export interface GraphControllerElements {
  graphContainer: HTMLElement;
  graphLegend: HTMLElement;
  focusBar: HTMLElement;
  focusRootLabel: HTMLElement;
  focusSummary: HTMLElement;
  nodeFilterGroup: HTMLElement;
  renderModeToggle: HTMLInputElement;
  emptyState: HTMLElement;
  emptyStateTitle: HTMLElement;
  emptyStateMessage: HTMLElement;
}

export interface GraphControllerDelegate {
  onSelectNode: (nodeId: string | null) => void;
  onRequestCreateUnit: (parentId: string) => void;
  onRequestCreateRelation: (sourceId: string, targetId: string) => void;
  onBeforeRenderGraph?: () => void;
  onGraphRendered?: () => void;
  onStudyPostureChanged?: (active: boolean, initialMaterialId?: string | null) => void;
  showToast: (message: string, kind: "success" | "error") => void;
  getSnapshot: () => DesktopSnapshot | undefined;
  /** N2: a synthesized "我的手稿" node was clicked. */
  onOpenInkNote?: (documentId: string) => void;
  /** 「移出地图」 for a material node (its id plus folded aliases). */
  onHideMaterial?: (artifactIds: string[], label: string) => void;
  /** Puts every material taken off the map back. */
  onRestoreMaterials?: () => void;
}

export class GraphController {
  private graphCore: Core | null = null;
  private displayedGraph?: IncidenceGraph;
  private renderMode: RenderMode = "semantic";
  private focusRootId: string | null = null;
  private focusDepth: FocusDepth = 2;
  private focusLens: FocusLens = "heuristic";
  private pendingRelationSourceId: string | null = null;
  /** Last applied focus-mode scope, so a map scene can put it back. */
  private focusScope: ReadonlySet<string> | null = null;
  private focusRelationScope: ReadonlySet<string> | null = null;
  /** Temporary scope override from Map-Linked Review Drawer, kept separate so closing review restores Focus Mode. */
  private readonly rootFocusListeners: Array<() => void> = [];
  private customFocusScope: {
    nodeIds: ReadonlySet<string>;
    relationIds: ReadonlySet<string> | null;
  } | null = null;
  /** Currently single-clicked projection element id for 1-hop Selection Spotlight. */
  private selectedElementId: string | null = null;

  private visibleNodeKinds = new Set<string>(PRESET_NODE_KINDS.source);
  private activePreset: PresetName | "custom" = "source";
  private showRetired = false;
  private inkOverlay: InkLinkOverlay | undefined;
  private showInkNotes = false;
  private inkOverlayResult: InkOverlayResult = { drawn: 0, hidden: 0 };
  private errataReviewOverlay: Record<string, number> = {};
  /** Objects covered by the user's receipts while the inquiry lens is on. */
  private inquiryReceiptMarks: ReadonlySet<string> = new Set();
  private retiredToggleInput: HTMLInputElement | undefined;
  private retiredToggleText: HTMLElement | undefined;
  private inkToggleInput: HTMLInputElement | undefined;
  private inkToggleLabel: HTMLElement | undefined;
  private relayoutButton: HTMLButtonElement | undefined;
  private viewportToolbar: HTMLElement | null = null;
  private focusStagedButton: HTMLButtonElement | null = null;
  /** Order-invariant base positions computed by deterministic `cose` on the full active landscape. */
  private basePositions = new Map<string, MapPoint>();
  /** User-dragged node positions preserved across filter toggles until "整理布局". */
  private userPinnedPositions = new Map<string, MapPoint>();
  private lastWorkspaceId: string | null = null;

  private readonly choreographer = new GraphChoreographer();
  private studyActive = false;
  private studyLearningView: LearningView | null = null;
  private studyMaterialId: string | null = null;
  private studySignal: StudySignalMode = "all";
  private preStudyState: { kinds: Set<string>; preset: PresetName | "custom" } | null = null;

  constructor(
    private readonly elements: GraphControllerElements,
    private readonly delegate: GraphControllerDelegate,
  ) {
    window.addEventListener(THEME_CHANGED, () => {
      if (this.graphCore) this.renderLegend(this.graphCore);
    });
    window.addEventListener(LOCALE_CHANGED, () => this.refreshLocaleCopy());
    this.initFilterSettings();
    this.bindDOMControls();
  }

  private refreshLocaleCopy(): void {
    if (this.retiredToggleInput) {
      this.retiredToggleInput.setAttribute("aria-label", t("graph.ctrl.showRetiredAria"));
    }
    if (this.retiredToggleText) {
      this.retiredToggleText.textContent = t("graph.ctrl.showRetiredLabel");
    }
    if (this.inkToggleInput) {
      this.inkToggleInput.setAttribute("aria-label", t("graph.ctrl.inkNotesAria"));
    }
    if (this.relayoutButton) {
      this.relayoutButton.textContent = t("graph.ctrl.relayout");
      this.relayoutButton.title = t("graph.ctrl.relayoutTitle");
    }
    this.renderInkToggle();
    if (this.graphCore) this.renderLegend(this.graphCore);
    this.updateViewportToolbar();
  }

  getGraphCore(): Core | null {
    return this.graphCore;
  }

  getDisplayedGraph(): IncidenceGraph | undefined {
    return this.displayedGraph;
  }

  getFocusRootId(): string | null {
    return this.focusRootId;
  }

  setPendingRelationSourceId(id: string | null): void {
    this.pendingRelationSourceId = id;
  }

  /** Re-apply the focus-mode dim and selection spotlight (after a sandbox map scene or ink refresh). */
  reapplyFocusScope(): void {
    this.applyEffectiveFocusAndSelection();
  }

  private applyEffectiveFocusAndSelection(): void {
    if (!this.graphCore) return;
    const snapshot = this.delegate.getSnapshot();
    const rootModel =
      this.focusRootId !== null
        ? snapshot?.landscape_graph.nodes.find((n) => n.id === this.focusRootId)
        : undefined;
    const effectiveNodes = this.customFocusScope ? this.customFocusScope.nodeIds : this.focusScope;
    const effectiveRels = this.customFocusScope ? this.customFocusScope.relationIds : this.focusRelationScope;
    applyFocusScope(
      this.graphCore,
      effectiveNodes,
      effectiveRels,
      this.customFocusScope ? null : this.focusRootId,
      this.customFocusScope ? null : (rootModel?.domain_id ?? null),
    );
    applySelectionSpotlight(this.graphCore, this.selectedElementId, this.displayedGraph);
  }

  private fitInFocusElements(): void {
    const core = this.graphCore;
    if (!core || core.width() <= 0 || core.height() <= 0) return;
    const active = core.elements().not(`.${OUT_OF_FOCUS_CLASS}`);
    if (active.empty()) return;
    core.fit(active, 56);
    if (core.zoom() > 1.35) {
      core.zoom({ level: 1.35, renderedPosition: { x: core.width() / 2, y: core.height() / 2 } });
    }
  }

  /** Step zoom around viewport center (P1-4 micro-toolbar). */
  zoomBy(factor: number): void {
    const core = this.graphCore;
    if (!core || core.width() <= 0 || core.height() <= 0) return;
    const next = Math.min(core.maxZoom(), Math.max(core.minZoom(), core.zoom() * factor));
    core.zoom({
      level: next,
      renderedPosition: { x: core.width() / 2, y: core.height() / 2 },
    });
  }

  /** Fit visible (or focused) map elements into the viewport (P1-4 micro-toolbar). */
  resetViewportView(): void {
    const core = this.graphCore;
    if (!core || core.width() <= 0 || core.height() <= 0) return;
    if (this.focusScope || this.customFocusScope) {
      this.fitInFocusElements();
      return;
    }
    const visible = core.elements(":visible");
    if (visible.empty()) return;
    core.fit(visible, 56);
    if (core.zoom() > 1.35) {
      core.zoom({ level: 1.35, renderedPosition: { x: core.width() / 2, y: core.height() / 2 } });
    }
  }

  /** Center and fit pending staged/conflicting proposal nodes on the live map (P1-4). */
  focusStagedNodes(): boolean {
    const core = this.graphCore;
    if (!core || core.width() <= 0 || core.height() <= 0) return false;
    const staged = core.nodes(".is-staged, .is-staged-conflict").filter(":visible");
    if (staged.empty()) return false;
    core.fit(staged.union(staged.edgesWith(staged)), 68);
    if (core.zoom() > 1.35) {
      core.zoom({ level: 1.35, renderedPosition: { x: core.width() / 2, y: core.height() / 2 } });
    }
    return true;
  }

  private mountViewportToolbar(): void {
    const host = this.elements.graphContainer.parentElement;
    if (!host || this.viewportToolbar) return;
    const bar = document.createElement("div");
    bar.className = "map-viewport-toolbar";
    bar.setAttribute("role", "toolbar");
    bar.setAttribute("aria-label", t("map.toolbar.aria"));
    bar.hidden = true;

    const makeBtn = (
      action: string,
      label: string,
      title: string,
      onClick: () => void,
      extraClass = "",
    ): HTMLButtonElement => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = `map-viewport-btn${extraClass ? ` ${extraClass}` : ""}`;
      btn.dataset.action = action;
      btn.textContent = label;
      btn.title = title;
      btn.setAttribute("aria-label", title);
      btn.onclick = onClick;
      return btn;
    };

    const zoomOut = makeBtn("zoom-out", "−", t("map.toolbar.zoomOut"), () => this.zoomBy(1 / 1.25));
    const zoomIn = makeBtn("zoom-in", "+", t("map.toolbar.zoomIn"), () => this.zoomBy(1.25));
    const reset = makeBtn("reset-view", t("map.toolbar.resetView"), t("map.toolbar.resetViewTitle"), () => this.resetViewportView());
    const staged = makeBtn(
      "focus-staged",
      "",
      t("map.toolbar.focusStagedTitle"),
      () => { this.focusStagedNodes(); },
      "is-staged-jump",
    );
    staged.hidden = true;
    this.focusStagedButton = staged;

    bar.append(zoomOut, zoomIn, reset, staged);
    host.append(bar);
    this.viewportToolbar = bar;
  }

  private updateViewportToolbar(): void {
    if (!this.viewportToolbar) return;
    const core = this.graphCore;
    if (!core || core.nodes(":visible").empty()) {
      this.viewportToolbar.hidden = true;
      return;
    }
    this.viewportToolbar.hidden = false;
    this.viewportToolbar.setAttribute("aria-label", t("map.toolbar.aria"));
    const resetBtn = this.viewportToolbar.querySelector<HTMLButtonElement>('[data-action="reset-view"]');
    if (resetBtn) {
      resetBtn.textContent = t("map.toolbar.resetView");
      resetBtn.title = t("map.toolbar.resetViewTitle");
      resetBtn.setAttribute("aria-label", t("map.toolbar.resetViewTitle"));
    }
    if (this.focusStagedButton) {
      const stagedCount = core.nodes(".is-staged, .is-staged-conflict").filter(":visible").length;
      this.focusStagedButton.hidden = stagedCount === 0;
      if (stagedCount > 0) {
        this.focusStagedButton.textContent = t("map.toolbar.focusStaged", { count: stagedCount });
        this.focusStagedButton.title = t("map.toolbar.focusStagedTitle");
        this.focusStagedButton.setAttribute("aria-label", t("map.toolbar.focusStagedTitle"));
      }
    }
  }

  resize(): void {
    this.graphCore?.resize();
  }

  defaultFocusDepthFor(node: IncidenceNode | undefined): FocusDepth {
    if (node?.domain_kind === "SourceArtifact") return "all";
    return 2;
  }

  isStudyPostureActive(): boolean {
    return this.studyActive;
  }

  finishTransitions(): void {
    this.choreographer.finishNow();
  }

  toggleStudyPosture(materialId?: string | null): void {
    if (this.studyActive && materialId === undefined) {
      this.exitStudyPosture();
    } else {
      this.enterStudyPosture(materialId);
    }
  }

  enterStudyPosture(materialId?: string | null): void {
    if (!this.studyActive) {
      this.preStudyState = {
        kinds: new Set(this.visibleNodeKinds),
        preset: this.activePreset,
      };
      this.focusRootId = null;
      this.focusScope = null;
      this.focusRelationScope = null;
      this.visibleNodeKinds = new Set(["SourceArtifact", "SourceSemanticUnit", "SemanticEntity"]);
    }
    this.studyActive = true;
    if (materialId !== undefined) {
      this.studyMaterialId = materialId;
      this.studySignal = "all";
    }
    this.syncCheckboxesToFilter();
    this.delegate.onStudyPostureChanged?.(true, this.studyMaterialId);
    this.renderCurrentGraph();
  }

  exitStudyPosture(): void {
    if (!this.studyActive) return;
    this.studyActive = false;
    this.studyMaterialId = null;
    this.studySignal = "all";
    if (this.preStudyState) {
      this.visibleNodeKinds = new Set(this.preStudyState.kinds);
      this.activePreset = this.preStudyState.preset;
      this.preStudyState = null;
    }
    this.syncCheckboxesToFilter();
    this.delegate.onStudyPostureChanged?.(false, null);
    this.renderCurrentGraph();
  }

  applyStudyData(
    view: LearningView,
    materialId: string | null,
    signal: StudySignalMode,
  ): void {
    this.studyLearningView = view;
    this.studyMaterialId = materialId;
    this.studySignal = signal;
    if (this.studyActive) {
      this.renderCurrentGraph(this.delegate.getSnapshot(), { preserveReader: true });
    }
  }

  /** Runs before a root-node focus starts, so other focus modes can step aside. */
  onRootFocusEnter(listener: () => void): void {
    this.rootFocusListeners.push(listener);
  }

  setFocus(id: string, depth?: FocusDepth, lens?: FocusLens): void {
    for (const listener of this.rootFocusListeners) listener();
    if (this.studyActive) {
      this.studyActive = false;
      this.studyMaterialId = null;
      this.studySignal = "all";
      this.preStudyState = null;
      this.delegate.onStudyPostureChanged?.(false, null);
    }
    const node = this.delegate.getSnapshot()?.landscape_graph.nodes.find((n) => n.id === id);
    this.focusRootId = id;
    this.selectedElementId = null;
    this.focusDepth = depth ?? this.defaultFocusDepthFor(node);
    if (lens !== undefined) {
      this.focusLens = lens;
    } else if (
      node &&
      (SEMANTIC_NODE_KINDS.has(node.domain_kind ?? "") || node.domain_kind === "Alignment") &&
      this.focusLens === "structural"
    ) {
      // Semantic nodes have no intra-book derivation tree; switch back to heuristic.
      this.focusLens = "heuristic";
    }
    if (
      node &&
      (SEMANTIC_NODE_KINDS.has(node.domain_kind ?? "") ||
        node.domain_kind === "Alignment" ||
        this.focusLens === "semantic_only") &&
      !this.visibleNodeKinds.has("SemanticEntity")
    ) {
      this.visibleNodeKinds.add("SemanticEntity");
      this.activePreset = "custom";
      this.syncCheckboxesToFilter();
      this.persistFilter();
    }
    this.renderCurrentGraph();
    this.fitInFocusElements();
  }

  /** Apply an arbitrary multi-node focus scope (e.g. from the Map-Linked Review Drawer). */
  setCustomFocusScope(nodeIds: ReadonlySet<string> | null, relationIds?: ReadonlySet<string> | null): void {
    this.customFocusScope =
      nodeIds === null ? null : { nodeIds, relationIds: relationIds ?? null };
    this.applyEffectiveFocusAndSelection();
  }

  /** 「我的问题」 lens: receipt-covered objects get a mark (empty set clears). */
  setInquiryReceiptMarks(domainIds: ReadonlySet<string>): void {
    this.inquiryReceiptMarks = domainIds;
    if (this.graphCore) applyInquiryReceiptMarks(this.graphCore, domainIds);
  }

  /** Fits the view to the elements in the current focus scope. */
  fitFocus(): void {
    this.fitInFocusElements();
  }

  /** Whether a root-node focus (the focus bar) is active. */
  hasRootFocus(): boolean {
    return this.focusRootId !== null;
  }

  centerDomainObject(domainId: string): void {
    const core = this.graphCore;
    const snapshot = this.delegate.getSnapshot();
    if (!core || !snapshot) return;
    const node = snapshot.landscape_graph.nodes.find((n) => n.domain_id === domainId);
    if (!node) return;
    this.selectedElementId = node.id;
    this.applyEffectiveFocusAndSelection();
    const elem =
      node.element_kind === "relation"
        ? core.edges().filter((e) => e.data("relationId") === (node.domain_id ?? node.id))
        : core.getElementById(node.id);
    if (!elem || elem.empty()) return;
    core.elements().unselect();
    elem.select();
    core.center(elem);
  }

  exitFocus(): void {
    this.focusRootId = null;
    this.focusScope = null;
    this.focusRelationScope = null;
    this.renderCurrentGraph();
  }

  /** N3d search: select and center a node. "hidden" means the current
   * type filter hides it (focus mode is left so a hidden-by-focus node shows). */
  revealNode(nodeId: string): "shown" | "hidden" | "missing" {
    const snapshot = this.delegate.getSnapshot();
    if (!snapshot?.landscape_graph.nodes.some((node) => node.id === nodeId)) return "missing";
    let element = this.graphCore?.getElementById(nodeId);
    if ((!element || element.empty() || element.hasClass(OUT_OF_FOCUS_CLASS)) && this.focusRootId !== null) {
      this.exitFocus();
      element = this.graphCore?.getElementById(nodeId);
    }
    const core = this.graphCore;
    if (!core || !element || element.empty()) return "hidden";
    core.resize();
    core.elements().unselect();
    element.select();
    this.selectedElementId = nodeId;
    this.applyEffectiveFocusAndSelection();
    core.center(element);
    return "shown";
  }

  canFocus(node: IncidenceNode): boolean {
    if (node.element_kind === "relation") {
      return node.domain_kind === "Alignment" || node.domain_kind === "RepresentationBinding";
    }
    return (
      node.element_kind === "entity" &&
      (node.domain_kind === "SourceArtifact" ||
        node.domain_kind === "SourceSemanticUnit" ||
        node.domain_kind === "SemanticEntity" ||
        node.domain_kind === "RepresentationCore" ||
        node.domain_kind === "DialectScope" ||
        node.domain_kind === "Debt" ||
        node.domain_kind === "Evidence" ||
        node.domain_kind === "OperationalProfile" ||
        node.domain_kind === "TheoryAdapter" ||
        node.domain_kind === "Transport" ||
        node.domain_kind === "Macro")
    );
  }

  private initFilterSettings(): void {
    try {
      const savedFilter = localStorage.getItem("mathscape:graph-filter");
      if (savedFilter !== null) {
        const parsed = JSON.parse(savedFilter) as string[];
        if (Array.isArray(parsed) && parsed.every((k: unknown) => typeof k === "string")) {
          this.visibleNodeKinds = migrateSavedFilter(new Set(parsed));
          const matchingPreset = (Object.keys(PRESET_NODE_KINDS) as PresetName[]).find((preset) =>
            this.setsEqual(PRESET_NODE_KINDS[preset], this.visibleNodeKinds),
          );
          this.activePreset = matchingPreset ?? "custom";
        }
      }
    } catch {
      /* Optional presentation preference. */
    }

    try {
      const savedMode = localStorage.getItem("mathscape:render-mode");
      if (savedMode === "semantic" || savedMode === "hyperedge") {
        this.renderMode = savedMode;
      }
      this.elements.renderModeToggle.checked = this.renderMode === "semantic";
    } catch {
      /* Optional presentation preference. */
    }
  }

  private bindDOMControls(): void {
    const retiredLabel = document.createElement("label");
    retiredLabel.className = "graph-evidence-toggle";
    const retired = document.createElement("input");
    retired.type = "checkbox";
    retired.setAttribute("aria-label", t("graph.ctrl.showRetiredAria"));
    retired.onchange = () => { this.showRetired = retired.checked; this.renderCurrentGraph(); };
    const retiredText = document.createElement("span");
    retiredText.textContent = t("graph.ctrl.showRetiredLabel");
    retiredLabel.append(retired, retiredText);
    this.retiredToggleInput = retired;
    this.retiredToggleText = retiredText;
    this.elements.renderModeToggle.parentElement?.after(retiredLabel);
    try { this.showInkNotes = localStorage.getItem("mathscape:show-ink-notes") === "1"; } catch { /* Optional preference. */ }
    const inkLabel = document.createElement("label"); inkLabel.className = "graph-evidence-toggle";
    const ink = document.createElement("input"); ink.type = "checkbox"; ink.checked = this.showInkNotes;
    ink.setAttribute("aria-label", t("graph.ctrl.inkNotesAria"));
    ink.onchange = () => {
      this.showInkNotes = ink.checked;
      try { localStorage.setItem("mathscape:show-ink-notes", ink.checked ? "1" : "0"); } catch { /* Optional preference. */ }
      this.refreshInkOverlay();
    };
    const inkText = document.createElement("span");
    inkLabel.append(ink, inkText);
    this.inkToggleInput = ink;
    this.inkToggleLabel = inkText;
    this.renderInkToggle();
    retiredLabel.after(inkLabel);

    const relayoutBtn = document.createElement("button");
    relayoutBtn.type = "button";
    relayoutBtn.className = "graph-relayout-button";
    relayoutBtn.textContent = t("graph.ctrl.relayout");
    relayoutBtn.title = t("graph.ctrl.relayoutTitle");
    relayoutBtn.onclick = () => this.relayout();
    this.relayoutButton = relayoutBtn;
    inkLabel.after(relayoutBtn);
    this.mountViewportToolbar();
    document.querySelectorAll<HTMLButtonElement>(".preset-button[data-preset]").forEach((button) => {
      button.onclick = () => {
        const rawPreset = button.dataset.preset;
        if (rawPreset === "study") {
          this.toggleStudyPosture();
          return;
        }
        const preset = rawPreset as PresetName;
        if (preset in PRESET_NODE_KINDS) {
          if (this.studyActive) {
            this.studyActive = false;
            this.studyMaterialId = null;
            this.studySignal = "all";
            this.preStudyState = null;
            this.delegate.onStudyPostureChanged?.(false, null);
          }
          this.activePreset = preset;
          this.visibleNodeKinds = new Set(PRESET_NODE_KINDS[preset]);
          this.syncCheckboxesToFilter();
          this.persistFilter();
          this.renderCurrentGraph();
        }
      };
    });

    this.elements.nodeFilterGroup.addEventListener("change", () => {
      if (this.studyActive) {
        this.studyActive = false;
        this.studyMaterialId = null;
        this.studySignal = "all";
        this.preStudyState = null;
        this.delegate.onStudyPostureChanged?.(false, null);
      }
      this.syncFilterFromCheckboxes();
      this.persistFilter();
      this.renderCurrentGraph();
    });

    this.elements.renderModeToggle.onchange = () => {
      this.renderMode = this.elements.renderModeToggle.checked ? "semantic" : "hyperedge";
      try {
        localStorage.setItem("mathscape:render-mode", this.renderMode);
      } catch {
        /* Optional presentation preference. */
      }
      this.renderCurrentGraph();
    };

    document.querySelectorAll<HTMLButtonElement>(".depth-button").forEach((button) => {
      button.onclick = () => {
        this.focusDepth =
          button.dataset.depth === "all" ? "all" : (Number(button.dataset.depth) as 1 | 2);
        this.renderCurrentGraph();
      };
    });

    document.querySelectorAll<HTMLButtonElement>(".lens-button").forEach((button) => {
      button.onclick = () => {
        const lens = button.dataset.lens as FocusLens | undefined;
        if (lens === "heuristic" || lens === "structural" || lens === "semantic_only") {
          this.focusLens = lens;
          if (lens === "semantic_only" && !this.visibleNodeKinds.has("SemanticEntity")) {
            this.visibleNodeKinds.add("SemanticEntity");
            this.activePreset = "custom";
            this.syncCheckboxesToFilter();
            this.persistFilter();
          }
          this.renderCurrentGraph();
        }
      };
    });

    const exitFocusBtn = document.querySelector<HTMLButtonElement>("#exit-focus");
    if (exitFocusBtn) {
      exitFocusBtn.onclick = () => this.exitFocus();
    }

    document.addEventListener("keydown", (event) => {
      if (event.key !== "Escape") return;
      if (isContextMenuOpen()) {
        hideContextMenu();
      } else if (this.focusRootId !== null) {
        this.exitFocus();
      } else if (this.studyActive) {
        this.exitStudyPosture();
      }
    });

    this.syncCheckboxesToFilter();
  }

  private syncCheckboxesToFilter(): void {
    this.elements.nodeFilterGroup
      .querySelectorAll<HTMLInputElement>("input[data-node-kind]")
      .forEach((cb) => {
        cb.checked = this.visibleNodeKinds.has(cb.dataset.nodeKind!);
      });
    this.syncPresetHighlight();
  }

  private syncFilterFromCheckboxes(): void {
    this.visibleNodeKinds = new Set<string>();
    this.elements.nodeFilterGroup
      .querySelectorAll<HTMLInputElement>("input[data-node-kind]")
      .forEach((cb) => {
        if (cb.checked) this.visibleNodeKinds.add(cb.dataset.nodeKind!);
      });
    const matchingPreset = (Object.keys(PRESET_NODE_KINDS) as PresetName[]).find((preset) =>
      this.setsEqual(PRESET_NODE_KINDS[preset], this.visibleNodeKinds),
    );
    this.activePreset = matchingPreset ?? "custom";
    this.syncPresetHighlight();
  }

  private syncPresetHighlight(): void {
    document.querySelectorAll<HTMLButtonElement>(".preset-button[data-preset]").forEach((button) => {
      const raw = button.dataset.preset;
      let active: boolean;
      if (raw === "study") {
        active = this.studyActive;
      } else {
        const preset = raw as PresetName;
        const presetKinds = PRESET_NODE_KINDS[preset];
        active =
          !this.studyActive &&
          presetKinds !== undefined &&
          this.setsEqual(presetKinds, this.visibleNodeKinds);
      }
      button.classList.toggle("is-active", active);
      button.setAttribute("aria-pressed", String(active));
    });
  }

  private setsEqual<T>(a: ReadonlySet<T>, b: ReadonlySet<T>): boolean {
    if (a.size !== b.size) return false;
    for (const item of a) if (!b.has(item)) return false;
    return true;
  }

  private persistFilter(): void {
    try {
      localStorage.setItem("mathscape:graph-filter", JSON.stringify([...this.visibleNodeKinds]));
    } catch {
      /* Optional presentation preference. */
    }
  }

  /** N2: counts and note nodes from `get_ink_link_overlay` (§14.7). */
  setInkOverlay(overlay: InkLinkOverlay | undefined): void {
    this.inkOverlay = overlay;
    this.refreshInkOverlay();
  }

  /** Block-level Markdown errata: non-blocking unreviewed cue on affected units. */
  setErrataReviewOverlay(unreviewedByUnitId: Record<string, number>): void {
    this.errataReviewOverlay = unreviewedByUnitId;
    this.refreshInkOverlay();
  }

  private refreshInkOverlay(): void {
    if (this.graphCore === null) { this.renderInkToggle(); return; }
    clearErrataReviewOverlay(this.graphCore);
    this.inkOverlayResult = applyInkOverlay(this.graphCore, this.inkOverlay, this.showInkNotes);
    applyErrataReviewOverlay(this.graphCore, this.errataReviewOverlay);
    this.applyEffectiveFocusAndSelection();
    this.renderInkToggle();
    this.renderLegend(this.graphCore);
  }

  private renderInkToggle(): void {
    if (!this.inkToggleLabel) return;
    const hidden = this.showInkNotes && this.inkOverlayResult.hidden
      ? t("graph.ctrl.inkNotesHidden", { count: this.inkOverlayResult.hidden })
      : "";
    this.inkToggleLabel.textContent = t("graph.ctrl.inkNotesLabel", { hidden });
  }

  /** Recompute a clean organic `cose` layout on the full map, clearing manual drag offsets. */
  relayout(): void {
    this.userPinnedPositions.clear();
    this.basePositions.clear();
    this.renderCurrentGraph(this.delegate.getSnapshot(), { forceRelayout: true, fit: true });
  }

  renderCurrentGraph(
    snapshot = this.delegate.getSnapshot(),
    options?: { forceRelayout?: boolean; fit?: boolean; preserveReader?: boolean },
  ): void {
    if (snapshot === undefined) return;
    if (!options?.preserveReader) {
      this.delegate.onBeforeRenderGraph?.();
    }
    hideContextMenu();
    this.choreographer.finishNow();
    const priorPositions = this.choreographer.snapshotPositions(this.graphCore);
    const priorElementIds = this.graphCore
      ? new Set(this.graphCore.elements().map((e) => e.id()))
      : new Set<string>();

    if (this.lastWorkspaceId !== null && this.lastWorkspaceId !== snapshot.workspace_id) {
      this.basePositions.clear();
      this.userPinnedPositions.clear();
    }
    this.lastWorkspaceId = snapshot.workspace_id;

    const landscape = activityGraph(snapshot.landscape_graph, this.showRetired);
    const rect = this.elements.graphContainer.getBoundingClientRect();
    const viewport = { width: rect.width, height: rect.height };
    this.basePositions = resolveIncrementalPositions(
      landscape,
      options?.forceRelayout ? new Map() : this.basePositions,
      this.userPinnedPositions,
      viewport,
    );

    if (
      this.focusRootId !== null &&
      !landscape.nodes.some((n) => n.id === this.focusRootId)
    ) {
      this.focusRootId = null;
    }

    const focus =
      this.studyActive || this.focusRootId === null
        ? null
        : focusSubgraph(landscape, this.focusRootId, {
            depth: this.focusDepth,
            lens: this.focusLens,
            isEntityVisible: (node) => this.isEntityVisible(node),
          });

    const filtered = this.filterGraph(landscape);
    this.displayedGraph = focus === null ? filtered : this.mergeGraphs(filtered, focus.graph);

    let posture: MapPostureSpec;
    if (this.studyActive) {
      const selectedMaterial =
        this.studyMaterialId && this.studyLearningView
          ? this.studyLearningView.materials.find((m) => m.artifact_id === this.studyMaterialId) ??
            null
          : null;
      posture = selectedMaterial
        ? buildStudySpinePosture(
            this.displayedGraph,
            this.basePositions,
            selectedMaterial,
            this.studySignal,
          )
        : buildStudyOverviewPosture(
            this.displayedGraph,
            this.basePositions,
            this.studyLearningView,
          );
    } else {
      const focusScope =
        focus === null ? null : new Set(focus.graph.nodes.map((node) => node.id));
      const focusRelationScope =
        focus === null ? null : new Set(focus.graph.edges.map((edge) => edge.relation_id));
      posture = buildOrganicPosture(
        this.displayedGraph,
        this.basePositions,
        focusScope,
        focusRelationScope,
      );
    }

    this.syncPresetHighlight();
    this.renderFocusBar(focus, landscape);

    const entityCount = (focus === null ? filtered : focus.graph).nodes.filter(
      (n) => n.element_kind === "entity",
    ).length;
    const hasAnyData = snapshot.landscape_graph.nodes.some((n) => n.element_kind !== "group");

    if (focus !== null) {
      this.elements.emptyStateTitle.textContent = t("graph.empty.focusTitle");
      this.elements.emptyStateMessage.textContent = t("graph.empty.focusMsg");
    } else {
      this.elements.emptyStateTitle.textContent = hasAnyData
        ? t("graph.empty.filteredTitle")
        : t("shell.empty.title");
      this.elements.emptyStateMessage.textContent = hasAnyData
        ? t("graph.empty.filteredMsg")
        : t("shell.empty.message");
    }

    const isFullLabelNode = (node: NodeSingular) =>
      node.hasClass(SELECTED_PRIMARY_CLASS) ||
      node.hasClass(FOCUS_ROOT_CLASS) ||
      node.hasClass("spine-unit-node") ||
      node.hasClass("orbit-semantic-node") ||
      node.hasClass("spine-header-node");

    if (this.graphCore !== null) {
      clearErrataReviewOverlay(this.graphCore);
      clearInkOverlay(this.graphCore);
    }
    if (this.graphCore === null) {
      this.graphCore = mountCytoscapeGraph(
        this.elements.graphContainer,
        this.displayedGraph,
        this.renderMode,
        {
          positions: posture.positions,
          labelHover: {
            isFull: isFullLabelNode,
          },
        },
      );
      this.bindGraphInteractions(this.graphCore);
      bindMapLabelDensity(this.graphCore, () => !this.studyActive);
    } else {
      syncCytoscapeGraph(this.graphCore, this.displayedGraph, this.renderMode, {
        positions: posture.positions,
        fit: options?.fit,
        updateExistingPositions: options?.forceRelayout,
      });
    }

    if (
      this.selectedElementId !== null &&
      !this.displayedGraph.nodes.some((n) => n.id === this.selectedElementId)
    ) {
      this.selectedElementId = null;
    }

    this.focusScope = posture.inScopeNodeIds;
    this.focusRelationScope = posture.inScopeRelationIds;
    applyStagedOverlay(this.graphCore, this.delegate.getSnapshot()?.investigation);
    applyInquiryReceiptMarks(this.graphCore, this.inquiryReceiptMarks);
    this.inkOverlayResult = applyInkOverlay(this.graphCore, this.inkOverlay, this.showInkNotes);
    applyErrataReviewOverlay(this.graphCore, this.errataReviewOverlay);
    this.applyEffectiveFocusAndSelection();
    this.choreographer.applyPosture(
      this.graphCore,
      posture,
      priorPositions,
      priorElementIds,
      { forceSnap: options?.forceRelayout },
    );

    // Sync full/compact labels across posture transitions (Study Spine shows full chapter/theorem titles)
    let changedLabels = this.graphCore.collection();
    this.graphCore.nodes().forEach((node) => {
      if (node.data("elementKind") === "junction" || node.hasClass(INK_NOTE_NODE_CLASS)) return;
      if (syncNodeLabel(node, node.hasClass(LABEL_HOVER) || isFullLabelNode(node))) {
        changedLabels = changedLabels.union(node);
      }
    });
    if (changedLabels.nonempty()) {
      refreshLabels(this.graphCore, changedLabels as unknown as LabelSet);
    }

    this.renderInkToggle();
    this.renderLegend(this.graphCore);
    this.updateViewportToolbar();
    this.elements.emptyState.classList.toggle(
      "is-hidden",
      entityCount > (focus === null ? 0 : 1),
    );
    this.delegate.onGraphRendered?.();
  }

  private mergeGraphs(base: IncidenceGraph, overlay: IncidenceGraph): IncidenceGraph {
    const nodes = new Map(base.nodes.map((node) => [node.id, node]));
    for (const node of overlay.nodes) nodes.set(node.id, node);
    const edges = new Map(base.edges.map((edge) => [edge.id, edge]));
    for (const edge of overlay.edges) edges.set(edge.id, edge);
    return { ...base, nodes: [...nodes.values()], edges: [...edges.values()] };
  }

  private filterGraph(graph: IncidenceGraph): IncidenceGraph {
    graph = activityGraph(graph, this.showRetired);
    const knownRelationKinds = new Set([
      "ConversionRun",
      "SourceUnitRelation",
      "Evidence",
      ...SEMANTIC_RELATION_KINDS,
      ...PROOF_LOCAL_NODE_KINDS,
    ]);
    const showProofLocal = [...PROOF_LOCAL_NODE_KINDS].some((kind) => this.visibleNodeKinds.has(kind));
    const allowUnknownKinds = this.activePreset === "overview";
    const showSpans = this.visibleNodeKinds.has("SourceSpan");
    const showArtifacts = this.visibleNodeKinds.has("SourceArtifact");
    const showUnits = this.visibleNodeKinds.has("SourceSemanticUnit");
    const relationKinds = new Set<string>();
    if (showArtifacts) relationKinds.add("ConversionRun");
    if (showUnits || showSpans) relationKinds.add("SourceUnitRelation");
    if (showSpans && showArtifacts) relationKinds.add("Evidence");
    if (this.visibleNodeKinds.has("SemanticEntity")) SEMANTIC_RELATION_KINDS.forEach((kind) => relationKinds.add(kind));
    if (showProofLocal) PROOF_LOCAL_NODE_KINDS.forEach((kind) => relationKinds.add(kind));

    let nodes = graph.nodes.filter((node) => {
      if (node.element_kind === "group") return true;
      if (node.element_kind === "relation") {
        if (node.domain_kind === null) return false;
        if (!showProofLocal && node.relation_kind !== null && PROOF_LOCAL_EDGE_KINDS.has(node.relation_kind)) {
          return false;
        }
        return (
          (allowUnknownKinds && !knownRelationKinds.has(node.domain_kind)) ||
          relationKinds.has(node.domain_kind)
        );
      }
      return this.isEntityVisible(node);
    });

    const nodeIds = new Set(nodes.map((n) => n.id));
    let edges = graph.edges.filter((e) => nodeIds.has(e.source) && nodeIds.has(e.target));

    if (this.activePreset !== "overview" && showArtifacts) {
      const collapsed = collapseRedundantConversions(nodes, edges);
      nodes = collapsed.nodes;
      edges = collapsed.edges;
    }

    return { ...graph, nodes, edges };
  }

  private isEntityVisible(node: IncidenceNode): boolean {
    if (node.domain_kind === null) return false;
    if (isAuxiliaryArtifactNode(node) && this.activePreset !== "overview") {
      return false;
    }
    const knownNodeKinds = new Set([
      "SourceArtifact",
      "SourceSemanticUnit",
      "SourceSpan",
      ...SEMANTIC_NODE_KINDS,
      ...PROOF_LOCAL_NODE_KINDS,
    ]);
    if (SEMANTIC_NODE_KINDS.has(node.domain_kind)) return this.visibleNodeKinds.has("SemanticEntity");
    return (
      (this.activePreset === "overview" && !knownNodeKinds.has(node.domain_kind)) ||
      this.visibleNodeKinds.has(node.domain_kind)
    );
  }

  private bindGraphInteractions(core: Core): void {
    core.on("tap", "node", (event) => {
      const tapped = event.target as NodeSingular;
      if (tapped.hasClass(INK_NOTE_NODE_CLASS)) {
        this.delegate.onOpenInkNote?.(String(tapped.data("documentId")));
        return;
      }
      const id = tapped.id();
      if (this.pendingRelationSourceId !== null) {
        const target = this.displayedGraph?.nodes.find((node) => node.id === id);
        if (
          target?.domain_kind === "SourceSemanticUnit" &&
          target.id !== this.pendingRelationSourceId
        ) {
          const sourceId = this.pendingRelationSourceId;
          this.pendingRelationSourceId = null;
          this.delegate.onRequestCreateRelation(sourceId, target.domain_id!);
        } else {
          this.delegate.showToast(t("graph.toast.pickOtherUnit"), "error");
        }
        return;
      }
      core.elements().unselect();
      tapped.select();
      this.selectedElementId = id;
      this.applyEffectiveFocusAndSelection();
      this.delegate.onSelectNode(id);
    });

    core.on("tap", "edge", (event) => {
      const edge = event.target as EdgeSingular;
      const relationId = edge.data("relationId");
      if (typeof relationId !== "string") return;
      const relation = this.displayedGraph?.nodes.find(
        (node) => node.element_kind === "relation" && node.domain_id === relationId,
      );
      if (relation !== undefined) {
        core.elements().unselect();
        edge.select();
        this.selectedElementId = relation.id;
        this.applyEffectiveFocusAndSelection();
        this.delegate.onSelectNode(relation.id);
      }
    });

    core.on("tap", (event) => {
      if (event.target !== core) return;
      if (this.selectedElementId !== null) {
        core.elements().unselect();
        this.selectedElementId = null;
        this.applyEffectiveFocusAndSelection();
        this.delegate.onSelectNode(null);
      }
    });

    core.on("cxttap", "edge", (event) => {
      const relationId = (event.target as EdgeSingular).data("relationId");
      if (typeof relationId !== "string") return;
      const relation = this.displayedGraph?.nodes.find(
        (node) => node.element_kind === "relation" && node.domain_id === relationId,
      );
      if (relation === undefined) return;
      this.delegate.onSelectNode(relation.id);
      const position = event.renderedPosition ?? { x: 0, y: 0 };
      const bounds = this.elements.graphContainer.getBoundingClientRect();
      showContextMenu(
        bounds.left + position.x,
        bounds.top + position.y,
        this.nodeMenuItems(relation.id),
      );
    });

    core.on("cxttap", "node", (event) => {
      const node = event.target as NodeSingular;
      if (node.hasClass(INK_NOTE_NODE_CLASS)) return;
      this.delegate.onSelectNode(node.id());
      const position = event.renderedPosition ?? { x: 0, y: 0 };
      const bounds = this.elements.graphContainer.getBoundingClientRect();
      showContextMenu(
        bounds.left + position.x,
        bounds.top + position.y,
        this.nodeMenuItems(node.id()),
      );
    });

    core.on("dragfreeon", "node", (event) => {
      if (this.studyActive) return;
      const node = event.target as NodeSingular;
      if (node.hasClass(INK_NOTE_NODE_CLASS) || node.data("elementKind") === "junction") return;
      const pos = node.position();
      const point = { x: Math.round(pos.x), y: Math.round(pos.y) };
      this.userPinnedPositions.set(node.id(), point);
      this.basePositions.set(node.id(), point);
    });

    core.on("cxttap", (event) => {
      if (event.target !== core) return;
      const items: ContextMenuItem[] = [
        { label: t("graph.ctx.relayoutAll"), onSelect: () => this.relayout() },
      ];
      if (this.focusRootId !== null) {
        items.push({ label: t("graph.ctx.backToFullMap"), onSelect: () => this.exitFocus() });
      }
      const hidden = this.delegate.getSnapshot()?.hidden_materials?.length ?? 0;
      if (hidden > 0 && this.delegate.onRestoreMaterials) {
        items.push({
          label: t("map.restoreMaterials", { count: hidden }),
          onSelect: () => this.delegate.onRestoreMaterials?.(),
        });
      }
      showContextMenu(event.originalEvent.clientX, event.originalEvent.clientY, items);
    });
  }

  private nodeMenuItems(id: string): ContextMenuItem[] {
    const node = this.displayedGraph?.nodes.find((candidate) => candidate.id === id);
    const items: ContextMenuItem[] = [];
    if (node?.domain_kind === "SourceArtifact" && node.domain_id !== null) {
      const targetMatId = node.domain_id;
      const matMatch = this.studyLearningView?.materials.find(
        (m) => m.artifact_id === targetMatId || (m.aliased_artifact_ids ?? []).includes(targetMatId),
      );
      items.push({
        label: t("graph.ctx.openStudyLens"),
        onSelect: () => this.enterStudyPosture(matMatch?.artifact_id ?? targetMatId),
      });
      if (this.delegate.onHideMaterial) {
        const ids = [targetMatId, ...(node.aliased_artifact_ids ?? [])];
        items.push({
          label: t("map.hideMaterial"),
          onSelect: () => this.delegate.onHideMaterial?.(ids, node.label),
        });
      }
    }
    if (node?.domain_kind === "SourceSemanticUnit" && node.domain_id !== null) {
      items.push({
        label: t("graph.ctx.newChildUnit"),
        onSelect: () => this.delegate.onRequestCreateUnit(node.domain_id!),
      });
      items.push({
        label: t("graph.ctx.newRelationFrom"),
        onSelect: () => {
          this.pendingRelationSourceId = node.id;
          this.delegate.showToast(t("graph.toast.clickTargetUnit"), "success");
        },
      });
    }
    if (node !== undefined && this.canFocus(node)) {
      const defaultDepth = this.defaultFocusDepthFor(node);
      items.push(
        {
          label: t("graph.ctx.focusHere"),
          disabled: this.focusRootId === id && this.focusDepth === defaultDepth,
          onSelect: () => this.setFocus(id, defaultDepth),
        },
        {
          label: t("graph.ctx.expandOneHop"),
          disabled: this.focusRootId === id && this.focusDepth === 1,
          onSelect: () => this.setFocus(id, 1),
        },
      );
      if (defaultDepth !== "all") {
        items.push({
          label: t("graph.ctx.expandAll"),
          disabled: this.focusRootId === id && this.focusDepth === "all",
          onSelect: () => this.setFocus(id, "all"),
        });
      }
    }
    items.push({
      label: t("graph.ctx.backToFullMap"),
      disabled: this.focusRootId === null,
      onSelect: () => this.exitFocus(),
    });
    return items;
  }

  private renderFocusBar(focus: FocusResult | null, graph: IncidenceGraph): void {
    const { focusBar, focusRootLabel, focusSummary } = this.elements;
    focusBar.hidden = focus === null;
    if (focus === null) return;
    focusRootLabel.textContent =
      graph.nodes.find((node) => node.id === this.focusRootId)?.label ?? "—";
    const contracted =
      focus.contractedCount > 0 ? t("graph.focus.contracted", { count: focus.contractedCount }) : "";
    focusSummary.textContent = t("graph.focus.summary", { count: focus.reachedCount, contracted });
    document.querySelectorAll<HTMLButtonElement>(".depth-button").forEach((button) => {
      const active = button.dataset.depth === String(this.focusDepth);
      button.classList.toggle("is-active", active);
      button.setAttribute("aria-pressed", String(active));
    });
    document.querySelectorAll<HTMLButtonElement>(".lens-button").forEach((button) => {
      const active = button.dataset.lens === this.focusLens;
      button.classList.toggle("is-active", active);
      button.setAttribute("aria-pressed", String(active));
    });
  }

  private renderLegend(core: Core): void {
    const nodeKeys = new Set<NodeTypeKey>();
    core.nodes().forEach((node) => {
      const key = node.data("nodeType") as NodeTypeKey | undefined;
      if (key !== undefined && key in NODE_TYPES) nodeKeys.add(key);
    });
    const edgeKeys = new Set<EdgeTypeKey>();
    core.edges().forEach((edge) => {
      if (edge.hasClass("ink-note-edge")) return;
      if (edge.hasClass("contracted-edge")) edgeKeys.add("contracted");
      else if (edge.hasClass("alignment-edge")) edgeKeys.add("alignment");
      else if (edge.hasClass("debt-edge")) edgeKeys.add("debt");
      else if (edge.hasClass("evidence-edge")) edgeKeys.add("evidence");
      else if (edge.hasClass("semantic-edge")) edgeKeys.add("relation");
      else edgeKeys.add("incidence");
    });

    const items: HTMLElement[] = [];
    for (const key of NODE_TYPE_ORDER) {
      if (nodeKeys.has(key)) {
        items.push(this.legendItem(this.nodeSwatch(NODE_TYPES[key]), NODE_TYPES[key].label));
      }
    }
    for (const key of ["relation", "alignment", "debt", "evidence", "contracted", "incidence"] as EdgeTypeKey[]) {
      if (edgeKeys.has(key)) {
        items.push(this.legendItem(this.edgeSwatch(EDGE_TYPES[key]), EDGE_TYPES[key].label));
      }
    }
    if (core.nodes(".is-staged").nonempty()) {
      items.push(this.legendItem(this.nodeSwatch({ ...NODE_TYPES.shared_entity, background: "var(--ms-candidate)", border: "var(--ms-candidate)", borderStyle: "dashed" }), t("graph.legend.staged")));
    }
    if (core.nodes(`.${INK_NOTE_NODE_CLASS}`).nonempty()) {
      items.push(this.legendItem(this.nodeSwatch({ shape: "round-rectangle", background: "var(--ms-candidate)", border: "var(--ms-candidate)", borderStyle: "solid" } as NodeTypeVisual), t("graph.legend.inkNotes")));
    }
    this.elements.graphLegend.replaceChildren(...items);
  }

  private legendItem(swatch: HTMLElement, label: string): HTMLElement {
    const item = document.createElement("span");
    item.className = "legend-item";
    item.append(swatch, document.createTextNode(label));
    return item;
  }

  private nodeSwatch(visual: NodeTypeVisual): HTMLElement {
    const shape =
      visual.shape === "ellipse" ? "is-round" : visual.shape === "diamond" ? "is-diamond" : "is-rect";
    const swatch = document.createElement("span");
    swatch.className = `legend-dot ${shape} is-${visual.shape}${visual.borderStyle === "dashed" ? " is-dashed" : ""}`;
    swatch.style.backgroundColor = visual.background;
    swatch.style.borderColor = visual.border;
    return swatch;
  }

  private edgeSwatch(visual: EdgeTypeVisual): HTMLElement {
    const swatch = document.createElement("span");
    swatch.className = `legend-line${visual.dashed ? " is-dashed" : ""}`;
    swatch.style.color = visual.color;
    return swatch;
  }
}
