export const GRAPH_PROJECTION_SCHEMA_VERSION =
  "mathscape.graph-projection.v1" as const;

export type ViewLayer =
  | "source"
  | "local_semantic"
  | "global_semantic"
  | "alignment"
  | "rdtx"
  | "formalization";

export type ProjectionLens =
  | "source"
  | "local_semantic"
  | "global_semantic"
  | "alignment"
  | "rdtx"
  | "formalization"
  | "provenance"
  | "landscape";

export type IncidenceNodeKind = "entity" | "relation" | "group";

/**
 * Stable relation discriminant emitted by the projection layer. The Rust enum
 * is `#[non_exhaustive]`, so consumers must treat any value outside this union
 * the same way they treat `unknown`.
 */
export type RelationKind =
  | "conversion"
  | "located_in"
  | "contains_span"
  | "states"
  | "proves"
  | "has_part"
  | "poses"
  | "hints"
  | "solves"
  | "explains"
  | "applies_method"
  | "cites"
  | "aligns"
  | "binds_representation"
  | "in_theory"
  | "debt_on"
  | "scope_of"
  | "uses_entity"
  | "of_concept"
  | "defined_by"
  | "proves_declaration"
  | "uses_method"
  | "instantiated_by"
  | "uses_representation"
  | "has_proof_root"
  | "has_proof_step"
  | "has_terminal_state"
  | "child_of_context"
  | "in_dialect_scope"
  | "in_context"
  | "has_goal"
  | "from_state"
  | "to_state"
  | "located_at"
  | "uses_expression"
  | "child_of_scope"
  | "evidences"
  | "supported_by"
  | "backed_by_span"
  | "profile_of"
  | "adapts_from"
  | "adapts_to"
  | "concludes"
  | "has_premise"
  | "in_representation"
  | "expands_to"
  | "invokes_macro"
  | "witnessed_by"
  | "has_inference"
  | "transports_from"
  | "transports_to"
  | "uses_transport"
  | "implements_method"
  | "implemented_by_macro"
  | "defined_by_declaration"
  | "paid_by"
  | "unknown";

export type HopClass =
  | "plumbing"
  | "context_attach"
  | "hierarchy"
  | "source_reasoning"
  | "semantic_bridge"
  | "container_hub"
  | "proof_local"
  | "forbidden";

export function relationHopClass(kind: RelationKind | null): HopClass {
  switch (kind) {
    case "conversion":
    case "located_in":
    case "contains_span":
    case "backed_by_span":
      return "plumbing";
    case "debt_on":
    case "scope_of":
    case "child_of_scope":
    case "evidences":
    case "supported_by":
      return "context_attach";
    case "has_part":
      return "hierarchy";
    case "states":
    case "proves":
    case "poses":
    case "hints":
    case "solves":
    case "explains":
    case "applies_method":
    case "cites":
      return "source_reasoning";
    case "aligns":
    case "binds_representation":
    case "uses_entity":
    case "of_concept":
    case "defined_by":
    case "proves_declaration":
    case "uses_method":
    case "instantiated_by":
    case "uses_representation":
    case "profile_of":
    case "adapts_from":
    case "adapts_to":
    case "expands_to":
    case "transports_from":
    case "transports_to":
    case "implements_method":
    case "implemented_by_macro":
    case "defined_by_declaration":
    case "paid_by":
      return "semantic_bridge";
    case "in_theory":
      return "container_hub";
    case "has_proof_root":
    case "has_proof_step":
    case "has_terminal_state":
    case "child_of_context":
    case "in_dialect_scope":
    case "in_context":
    case "has_goal":
    case "from_state":
    case "to_state":
    case "located_at":
    case "uses_expression":
    case "concludes":
    case "has_premise":
    case "in_representation":
    case "invokes_macro":
    case "witnessed_by":
    case "has_inference":
    case "uses_transport":
      return "proof_local";
    default:
      return "forbidden";
  }
}

export type IncidenceDirection =
  | "into_relation"
  | "out_of_relation"
  | "undirected";

export interface IncidenceNode {
  /** Projection-local RenderElementId, distinct from domain_id. */
  id: string;
  element_kind: IncidenceNodeKind;
  domain_id: string | null;
  domain_kind: string | null;
  /** Non-null only on relation nodes. */
  relation_kind: RelationKind | null;
  layer: ViewLayer;
  label: string;
  summary: string | null;
  lifecycle: string | null;
  parent: string | null;
  boundary: boolean;
  /** Physical artifact to open when `domain_id` is logical (folded canonical
   * markdown → head snapshot). Omitted when `domain_id` itself opens. */
  openable_artifact_id?: string | null;
  /** Every physical snapshot folded into this node (folded canonical
   * markdown: head and non-head segments). Locate / cite / chip resolve any
   * of them onto this node. Omitted when empty. */
  aliased_artifact_ids?: string[];
}

export interface IncidenceEdge {
  id: string;
  source: string;
  target: string;
  /** Owner's domain StableId; find the relation vertex through source/target.
   * Synthetic focus relations may instead use a projection-local owner id. */
  relation_id: string;
  role: string;
  ordinal: number | null;
  direction: IncidenceDirection;
  directed: boolean;
}

export interface IncidenceGraph {
  schema_version: typeof GRAPH_PROJECTION_SCHEMA_VERSION;
  lens: ProjectionLens;
  nodes: IncidenceNode[];
  edges: IncidenceEdge[];
}
