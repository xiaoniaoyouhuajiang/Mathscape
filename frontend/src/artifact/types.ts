import type { IncidenceGraph } from "../graph/projection";

export interface DesktopSnapshot {
  workspace_id: string;
  workspace_root: string;
  artifact_count: number;
  conversion_count: number;
  marker: MarkerRuntimeStatus;
  lean: LeanRuntimeStatus;
  pdf_artifacts: PdfArtifactSummary[];
  /** Materials with a provenance record, oldest first. */
  materials?: MaterialSummary[];
  landscape_graph: IncidenceGraph;
  /** Phase2 scope=investigation projection marks (sandbox windows only). */
  investigation?: InvestigationSnapshot | null;
  /** Materials the user took off the map (「移出地图」). */
  hidden_materials?: string[];
}

/** Marks a staged (「未审批」) object of the investigation projection. */
export interface StagedMark {
  staged: true;
  change_set_id: string;
  change_set_version: number;
  change_sets: string[];
  /** Accepted revision a staged edit replaces (`null` for creations). */
  replaces_revision: string | null;
}

export interface InvestigationSnapshot {
  investigation_id: string;
  /** Keyed by domain object id. */
  staged: Record<string, StagedMark>;
  /** Accepted objects with competing staged edits (shown as accepted). */
  conflicts: { object_id: string; change_sets: string[] }[];
}

export interface MarkerRuntimeStatus {
  configured: boolean;
  ready: boolean;
  executable: string | null;
  version: string | null;
  problem: string | null;
}

export type LeanProfileRootSource =
  | "environment"
  | "workspace"
  | "workspace_parent"
  | "current_directory"
  | "platform_data";

export type LeanProfileState = "ready" | "incomplete" | "unverified" | "mismatch";
export type LeanFingerprintStatus = "verified" | "unverified" | "incomplete";

/** Lean profiles visible to the workspace: an environment / external library. */
export interface LeanRuntimeStatus {
  root: string | null;
  source: LeanProfileRootSource | null;
  root_exists: boolean;
  profiles: LeanProfileSummary[];
  problem: string | null;
}

export interface LeanProfileSummary {
  id: string;
  state: LeanProfileState | null;
  lean_toolchain: string | null;
  mathlib_reference: string | null;
  detected_mathlib_revision: string | null;
  fingerprint_status: LeanFingerprintStatus | null;
  fingerprint_digest: string | null;
  problem: string | null;
}

export interface PdfArtifactSummary {
  artifact_id: string;
  filename: string;
  page_count: number | null;
}

export type PdfImportOutcome = "inserted" | "deduplicated";

/** How a managed material entered the workspace. */
export type MaterialOrigin = "user_import" | "web_extract" | "agent_generated";

export interface MaterialSummary {
  artifact_id: string;
  filename: string | null;
  media_type: string;
  origin: MaterialOrigin;
  recorded_at: string;
  /** The page a web extract was saved from, after redirects. */
  source_url?: string;
}

export interface MarkdownImportItem {
  artifact_id: string;
  content_hash: string;
  byte_size: number;
  filename: string;
  outcome: PdfImportOutcome;
  origin: MaterialOrigin;
}

export interface MarkdownImportBatch {
  imported: MarkdownImportItem[];
  failed: { filename: string; reason: string }[];
  snapshot: DesktopSnapshot;
}

export interface PdfImportResult {
  artifact_id: string;
  content_hash: string;
  byte_size: number;
  filename: string;
  page_count: number;
  document_title: string | null;
  content_kind: "text_based" | "scanned" | "image_based" | "mixed";
  classification_confidence: number;
  sampled_ocr_page_count: number;
  outcome: PdfImportOutcome;
  snapshot: DesktopSnapshot;
}

export type MarkerProfileChoice = "fast_native_v1" | "math_ocr_v1";

export interface ParseRequest {
  artifact_id: string;
  first_page: number;
  last_page: number;
  profile: MarkerProfileChoice;
}

export interface ParsedArtifactOutput {
  artifact_id: string;
  role: string;
  relative_path: string;
  byte_size: number;
}

export interface PdfParseResult {
  conversion_id: string;
  input_artifact_id: string;
  first_page: number;
  last_page: number;
  profile: MarkerProfileChoice;
  marker_version: string;
  elapsed_ms: number;
  outputs: ParsedArtifactOutput[];
  cleanup_warning: string | null;
  snapshot: DesktopSnapshot;
}

export interface WebSnapshotDetail {
  requested_url: string;
  final_url: string;
  fetched_at: string;
  title: string | null;
  author: string | null;
  extractor: string;
  raw_html: { artifact_id: string; byte_size: number } | null;
  resources: { path: string; artifact_id: string; source_url: string }[];
  skipped_resources: { reference: string; reason: string }[];
}

export interface WebImportItem {
  artifact_id: string;
  title: string;
  outcome: "inserted" | "deduplicated";
  origin: MaterialOrigin;
  detail: WebSnapshotDetail;
}

export interface WebImportResult {
  imported: WebImportItem;
  snapshot: DesktopSnapshot;
}
