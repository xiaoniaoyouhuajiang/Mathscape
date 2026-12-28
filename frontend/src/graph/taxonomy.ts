import { LOCALES, t, type MessageKey } from "../i18n";
import { FOCUS_CONTRACTION_KIND } from "./focus";
import type { IncidenceNode } from "./projection";

/** Matches backend-generated Theory summary/label prefixes across all supported locales. */
export function isTheorySummaryOrLabel(summary?: string | null, label?: string | null): boolean {
  const zhTheory = LOCALES["zh-CN"]["graph.node.sharedTheory"];
  const enTheory = LOCALES.en["graph.node.sharedTheory"];
  if (summary && (summary.startsWith(zhTheory) || summary.startsWith(enTheory))) return true;
  if (label && (label.startsWith(`${zhTheory}：`) || label.startsWith(`${enTheory}:`))) return true;
  return false;
}

/**
 * Single source of truth for user-visible type names and visual encoding.
 *
 * Cytoscape styles, the canvas legend and the Inspector all read from here so
 * that one concept never appears under two different Chinese names.
 */
export type NodeTypeKey =
  | "pdf"
  | "markdown"
  | "parse_metadata"
  | "ink_snapshot"
  | "parse_image"
  | "attachment"
  | "artifact"
  | "semantic_unit"
  | "source_span"
  | "conversion_run"
  | "source_relation"
  | "evidence_relation"
  | "focus_contraction"
  | "shared_entity"
  | "shared_theory"
  | "representation_core"
  | "dialect_scope"
  | "debt"
  | "proof_context"
  | "proof_state"
  | "proof_transition"
  | "expression_candidate"
  | "evidence"
  | "operational_profile"
  | "theory_adapter"
  | "inference"
  | "transport"
  | "macro"
  | "alignment_relation"
  | "representation_binding"
  | "semantic_link"
  | "unknown_entity"
  | "unknown_relation";

export type NodeShape =
  | "round-rectangle"
  | "cut-rectangle"
  | "hexagon"
  | "barrel"
  | "rectangle"
  | "ellipse"
  | "diamond"
  | "star"
  | "round-octagon"
  | "tag";

export type BorderStyle = "solid" | "dashed";

export interface NodeTypeVisual {
  label: string;
  shape: NodeShape;
  width: number;
  height: number;
  background: string;
  border: string;
  borderStyle: BorderStyle;
  backgroundOpacity: number;
  fontSize: number;
}

const NODE_LABEL_KEYS: Record<NodeTypeKey, MessageKey> = {
  pdf: "graph.node.pdf",
  markdown: "graph.node.markdown",
  parse_metadata: "graph.node.parseMetadata",
  ink_snapshot: "graph.node.inkSnapshot",
  parse_image: "graph.node.parseImage",
  attachment: "graph.node.attachment",
  artifact: "graph.node.artifact",
  semantic_unit: "graph.node.semanticUnit",
  source_span: "graph.node.sourceSpan",
  conversion_run: "graph.node.conversionRun",
  source_relation: "graph.node.sourceRelation",
  evidence_relation: "graph.node.evidenceRelation",
  focus_contraction: "graph.node.focusContraction",
  shared_entity: "graph.node.sharedEntity",
  shared_theory: "graph.node.sharedTheory",
  representation_core: "semantic.kind.representation_core",
  dialect_scope: "graph.node.dialectScope",
  debt: "graph.node.debt",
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
  alignment_relation: "graph.node.alignmentRelation",
  representation_binding: "semantic.kind.representation_binding",
  semantic_link: "graph.node.semanticLink",
  unknown_entity: "graph.node.unknownEntity",
  unknown_relation: "graph.node.unknownRelation",
};

function nodeSpec(key: NodeTypeKey, rest: Omit<NodeTypeVisual, "label">): NodeTypeVisual {
  return {
    get label() {
      return t(NODE_LABEL_KEYS[key]);
    },
    ...rest,
  };
}

/** Declaration order doubles as legend order. */
export const NODE_TYPES: Record<NodeTypeKey, NodeTypeVisual> = {
  pdf: nodeSpec("pdf", {
    shape: "round-rectangle",
    width: 22,
    height: 15,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "solid",
    backgroundOpacity: 0.25,
    fontSize: 11,
  }),
  markdown: nodeSpec("markdown", {
    shape: "cut-rectangle",
    width: 20,
    height: 13,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "solid",
    backgroundOpacity: 0.25,
    fontSize: 11,
  }),
  parse_metadata: nodeSpec("parse_metadata", {
    shape: "hexagon",
    width: 21,
    height: 16,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "solid",
    backgroundOpacity: 0.25,
    fontSize: 9,
  }),
  ink_snapshot: nodeSpec("ink_snapshot", {
    shape: "round-rectangle", width: 30, height: 20,
    background: "var(--ms-candidate)", border: "var(--ms-candidate)", borderStyle: "solid", backgroundOpacity: 0.25, fontSize: 10,
  }),
  parse_image: nodeSpec("parse_image", {
    shape: "barrel",
    width: 22,
    height: 17,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "solid",
    backgroundOpacity: 0.25,
    fontSize: 9,
  }),
  attachment: nodeSpec("attachment", {
    shape: "rectangle",
    width: 21,
    height: 16,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "solid",
    backgroundOpacity: 0.25,
    fontSize: 9,
  }),
  artifact: nodeSpec("artifact", {
    shape: "round-rectangle",
    width: 29,
    height: 18,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "solid",
    backgroundOpacity: 0.25,
    fontSize: 11,
  }),
  semantic_unit: nodeSpec("semantic_unit", {
    shape: "ellipse",
    width: 13,
    height: 13,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "solid",
    backgroundOpacity: 0.25,
    fontSize: 11,
  }),
  source_span: nodeSpec("source_span", {
    shape: "round-rectangle",
    width: 12,
    height: 8,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "dashed",
    backgroundOpacity: 0.25,
    fontSize: 9,
  }),
  conversion_run: nodeSpec("conversion_run", {
    shape: "diamond",
    width: 22,
    height: 22,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "solid",
    backgroundOpacity: 0.25,
    fontSize: 10,
  }),
  source_relation: nodeSpec("source_relation", {
    shape: "diamond",
    width: 21,
    height: 21,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "solid",
    backgroundOpacity: 0.25,
    fontSize: 10,
  }),
  evidence_relation: nodeSpec("evidence_relation", {
    shape: "diamond",
    width: 18,
    height: 18,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "dashed",
    backgroundOpacity: 0.25,
    fontSize: 9,
  }),
  focus_contraction: nodeSpec("focus_contraction", {
    shape: "diamond",
    width: 17,
    height: 17,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "dashed",
    backgroundOpacity: 0.25,
    fontSize: 9,
  }),
  // 语义层（docs/semantic-write-contract.md S9）：白话名字只在这里定义。
  shared_entity: nodeSpec("shared_entity", {
    shape: "star",
    width: 16,
    height: 16,
    background: "var(--ms-map-node-core)",
    border: "var(--ms-star-gold)",
    borderStyle: "solid",
    backgroundOpacity: 0.95,
    fontSize: 11,
  }),
  shared_theory: nodeSpec("shared_theory", {
    shape: "round-octagon",
    width: 18,
    height: 16,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "solid",
    backgroundOpacity: 0.25,
    fontSize: 11,
  }),
  representation_core: nodeSpec("representation_core", {
    shape: "hexagon",
    width: 19,
    height: 17,
    background: "var(--ms-map-node-core)",
    border: "var(--ms-star-gold)",
    borderStyle: "solid",
    backgroundOpacity: 0.85,
    fontSize: 11,
  }),
  dialect_scope: nodeSpec("dialect_scope", {
    shape: "rectangle",
    width: 26,
    height: 17,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "solid",
    backgroundOpacity: 0.25,
    fontSize: 10,
  }),
  debt: nodeSpec("debt", {
    shape: "tag",
    width: 20,
    height: 14,
    background: "var(--ms-warning)",
    border: "var(--ms-warning)",
    borderStyle: "dashed",
    backgroundOpacity: 0.08,
    fontSize: 9,
  }),
  proof_context: nodeSpec("proof_context", {
    shape: "tag",
    width: 22,
    height: 15,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "dashed",
    backgroundOpacity: 0.14,
    fontSize: 9,
  }),
  proof_state: nodeSpec("proof_state", {
    shape: "round-rectangle",
    width: 20,
    height: 14,
    background: "var(--ms-candidate)",
    border: "var(--ms-candidate)",
    borderStyle: "dashed",
    backgroundOpacity: 0.16,
    fontSize: 9,
  }),
  proof_transition: nodeSpec("proof_transition", {
    shape: "diamond",
    width: 18,
    height: 18,
    background: "var(--ms-candidate)",
    border: "var(--ms-candidate)",
    borderStyle: "solid",
    backgroundOpacity: 0.2,
    fontSize: 9,
  }),
  expression_candidate: nodeSpec("expression_candidate", {
    shape: "round-octagon",
    width: 20,
    height: 14,
    background: "var(--ms-text-muted)",
    border: "var(--ms-text-muted)",
    borderStyle: "dashed",
    backgroundOpacity: 0.14,
    fontSize: 9,
  }),
  evidence: nodeSpec("evidence", {
    shape: "round-rectangle",
    width: 22,
    height: 16,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "solid",
    backgroundOpacity: 0.16,
    fontSize: 9,
  }),
  operational_profile: nodeSpec("operational_profile", {
    shape: "tag",
    width: 22,
    height: 16,
    background: "var(--ms-text-muted)",
    border: "var(--ms-text-muted)",
    borderStyle: "solid",
    backgroundOpacity: 0.15,
    fontSize: 9,
  }),
  theory_adapter: nodeSpec("theory_adapter", {
    shape: "hexagon",
    width: 24,
    height: 20,
    background: "var(--ms-candidate)",
    border: "var(--ms-candidate)",
    borderStyle: "solid",
    backgroundOpacity: 0.18,
    fontSize: 9,
  }),
  inference: nodeSpec("inference", {
    shape: "diamond",
    width: 22,
    height: 22,
    background: "var(--ms-candidate)",
    border: "var(--ms-candidate)",
    borderStyle: "solid",
    backgroundOpacity: 0.16,
    fontSize: 9,
  }),
  transport: nodeSpec("transport", {
    shape: "round-octagon",
    width: 24,
    height: 20,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "solid",
    backgroundOpacity: 0.18,
    fontSize: 9,
  }),
  macro: nodeSpec("macro", {
    shape: "barrel",
    width: 24,
    height: 18,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "dashed",
    backgroundOpacity: 0.16,
    fontSize: 9,
  }),
  alignment_relation: nodeSpec("alignment_relation", {
    shape: "diamond",
    width: 18,
    height: 18,
    background: "var(--ms-star-gold)",
    border: "var(--ms-star-gold)",
    borderStyle: "solid",
    backgroundOpacity: 0.25,
    fontSize: 10,
  }),
  representation_binding: nodeSpec("representation_binding", {
    shape: "diamond",
    width: 18,
    height: 18,
    background: "var(--ms-star-gold)",
    border: "var(--ms-star-gold)",
    borderStyle: "solid",
    backgroundOpacity: 0.25,
    fontSize: 10,
  }),
  semantic_link: nodeSpec("semantic_link", {
    shape: "diamond",
    width: 14,
    height: 14,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "dashed",
    backgroundOpacity: 0.25,
    fontSize: 9,
  }),
  unknown_entity: nodeSpec("unknown_entity", {
    shape: "ellipse",
    width: 21,
    height: 21,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "solid",
    backgroundOpacity: 0.25,
    fontSize: 11,
  }),
  unknown_relation: nodeSpec("unknown_relation", {
    shape: "diamond",
    width: 20,
    height: 20,
    background: "var(--ms-accent)",
    border: "var(--ms-accent)",
    borderStyle: "solid",
    backgroundOpacity: 0.25,
    fontSize: 10,
  }),
};

export const NODE_TYPE_ORDER = Object.keys(NODE_TYPES) as NodeTypeKey[];

/** Original (pre-constellation) glyph sizes; taxonomy and hit shapes are shared. */
export const CLASSIC_NODE_SIZES: Partial<Record<NodeTypeKey, { width: number; height: number }>> = {
  pdf: { width: 31, height: 20 }, markdown: { width: 30, height: 18 },
  semantic_unit: { width: 22, height: 22 }, source_span: { width: 20, height: 14 },
  shared_entity: { width: 26, height: 26 }, shared_theory: { width: 30, height: 26 },
};

export type EdgeTypeKey =
  | "relation"
  | "alignment"
  | "debt"
  | "evidence"
  | "contracted"
  | "incidence";

export interface EdgeTypeVisual {
  label: string;
  color: string;
  dashed: boolean;
}

function edgeSpec(labelKey: MessageKey, color: string, dashed: boolean): EdgeTypeVisual {
  return {
    get label() {
      return t(labelKey);
    },
    color,
    dashed,
  };
}

export const EDGE_TYPES: Record<EdgeTypeKey, EdgeTypeVisual> = {
  relation: edgeSpec("graph.edge.relation", "var(--ms-map-edge-secondary)", false),
  alignment: edgeSpec("graph.edge.alignment", "var(--ms-map-edge-primary)", false),
  debt: edgeSpec("graph.edge.debt", "var(--ms-warning)", true),
  evidence: edgeSpec("graph.edge.evidence", "var(--ms-text-muted)", true),
  contracted: edgeSpec("graph.edge.contracted", "var(--ms-map-edge-secondary)", true),
  incidence: edgeSpec("graph.edge.incidence", "var(--ms-map-edge-secondary)", false),
};

/** Localized names for raw `domain_kind` values, used when no finer type applies. */
const DOMAIN_KIND_LABEL_KEYS: Record<string, MessageKey> = {
  SourceArtifact: "graph.node.artifact",
  ConversionRun: "graph.node.conversionRun",
  SourceSpan: "graph.node.sourceSpan",
  SourceSemanticUnit: "graph.node.semanticUnit",
  SourceUnitRelation: "graph.node.sourceRelation",
  Evidence: "semantic.kind.evidence",
  FocusContraction: "graph.node.focusContraction",
  SemanticEntity: "graph.node.sharedEntity",
  RepresentationCore: "semantic.kind.representation_core",
  Alignment: "graph.node.alignmentRelation",
  RepresentationBinding: "semantic.kind.representation_binding",
  Debt: "graph.node.debt",
  DialectScope: "graph.node.dialectScope",
  ProofContext: "semantic.kind.proof_context",
  ProofState: "semantic.kind.proof_state",
  ProofTransition: "semantic.kind.proof_transition",
  ExpressionCandidate: "semantic.kind.expression_candidate",
  OperationalProfile: "semantic.kind.operational_profile",
  TheoryAdapter: "semantic.kind.theory_adapter",
  Inference: "semantic.kind.inference",
  Transport: "semantic.kind.transport",
  Macro: "semantic.kind.macro",
  InkNote: "graph.node.inkNote",
};

export function domainKindLabel(kind: string | null): string {
  if (kind === null) return "—";
  const key = DOMAIN_KIND_LABEL_KEYS[kind];
  return key ? t(key) : kind;
}

export function nodeTypeKey(node: IncidenceNode): NodeTypeKey {
  if (node.element_kind === "relation") {
    switch (node.domain_kind) {
      case "ConversionRun":
        return "conversion_run";
      case "SourceUnitRelation":
        return "source_relation";
      case "Evidence":
        return "evidence_relation";
      case FOCUS_CONTRACTION_KIND:
        return "focus_contraction";
      case "Alignment":
        return "alignment_relation";
      case "RepresentationBinding":
        return "representation_binding";
      case "SemanticEntity":
      case "RepresentationCore":
      case "Debt":
      case "DialectScope":
      case "ProofContext":
      case "ProofState":
      case "ProofTransition":
      case "ExpressionCandidate":
      case "OperationalProfile":
      case "TheoryAdapter":
      case "Inference":
      case "Transport":
      case "Macro":
        return "semantic_link";
      default:
        return "unknown_relation";
    }
  }
  switch (node.domain_kind) {
    case "SourceSemanticUnit":
      return "semantic_unit";
    case "SourceSpan":
      return "source_span";
    case "SourceArtifact":
      return artifactTypeKey(node.summary);
    case "SemanticEntity":
      return isTheorySummaryOrLabel(node.summary, node.label) ? "shared_theory" : "shared_entity";
    case "RepresentationCore":
      return "representation_core";
    case "DialectScope":
      return "dialect_scope";
    case "Debt":
      return "debt";
    case "ProofContext":
      return "proof_context";
    case "ProofState":
      return "proof_state";
    case "ProofTransition":
      return "proof_transition";
    case "ExpressionCandidate":
      return "expression_candidate";
    case "Evidence":
      return "evidence";
    case "OperationalProfile":
      return "operational_profile";
    case "TheoryAdapter":
      return "theory_adapter";
    case "Inference":
      return "inference";
    case "Transport":
      return "transport";
    case "Macro":
      return "macro";
    default:
      return "unknown_entity";
  }
}

export function nodeTypeLabel(node: IncidenceNode): string {
  return NODE_TYPES[nodeTypeKey(node)].label;
}

/**
 * PDF and its parsed Markdown share `domain_kind = "SourceArtifact"`, so the
 * media type has to come from the summary that `project_artifact_catalog`
 * writes as `"{media_type} · {bytes} bytes · {status}"`. If the projection ever
 * exposes the media type as its own field, read that field instead.
 */
function artifactTypeKey(summary: string | null): NodeTypeKey {
  const mediaType = summary === null ? "" : summary.split(" · ", 1)[0];
  if (!mediaType.includes("/")) return "artifact";
  if (mediaType === "application/pdf") return "pdf";
  if (mediaType === "text/markdown") return "markdown";
  if (mediaType === "application/json") return "parse_metadata";
  if (mediaType === "application/vnd.mathscape.ink-snapshot+json") return "ink_snapshot";
  if (mediaType.startsWith("image/")) return "parse_image";
  return "attachment";
}
