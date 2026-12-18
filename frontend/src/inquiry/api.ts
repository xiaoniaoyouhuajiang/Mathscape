/**
 * Typed wrappers of the Desktop inquiry commands (learner layer,
 * docs/proposals/inquiry-anchored-learning-map-v0.1.md §2). Inquiries are the
 * user's own questions; agents only read them and cite them in `serves`.
 */
import { safeInvoke } from "../core/ipc";
import type { CurationDossier, CurationItem } from "../curation/api";
import type { StoredMathScene } from "../sandbox/scene-card";
import type { SageProbeReceipt } from "../sandbox/sage-card";
import type { StoredMathSketch } from "../sandbox/sketch-card";

export type InquiryMode = "mastery" | "unblock" | "perspective";
export type InquiryStatus = "open" | "narrowed" | "answered" | "dormant" | "dropped";
export const INQUIRY_MODES: InquiryMode[] = ["mastery", "unblock", "perspective"];
/** Lifecycle statuses set directly; `answered` only through `resolveInquiry` (D22 retires daily `narrowed`). */
export const SETTABLE_STATUSES: InquiryStatus[] = ["open", "dormant", "dropped"];

export type InquiryAnchor =
  | { kind: "map_object"; object_id: string }
  | { kind: "ink_note"; document_id: string };

export type ReceiptForm =
  | "explain_back" | "essay" | "note"
  | "worked_example" | "exercise"
  | "ink"
  | "sage" | "lean";
export type SelfAssessment = "understood" | "partly" | "not_yet";
export const SELF_ASSESSMENTS: SelfAssessment[] = ["understood", "partly", "not_yet"];

export type ReceiptSource =
  | { kind: "typed" }
  | { kind: "message"; thread_id: string; ts: string }
  | { kind: "ink_snapshot"; snapshot_id: string; document_id: string; document_title?: string; label?: string | null };

export interface MachineCheck {
  tool: string;
  args_summary: string;
  /** The tool call's status, not a verdict on understanding. */
  status: string;
}

export interface ListenerFeedback {
  text: string;
  round_id: string;
  thread_id?: string | null;
  outcome: string;
  machine_checks: MachineCheck[];
  at: string;
}

/** An accepted map object a receipt covers, pinned to the revision the user confirmed. */
export interface CoveredObject {
  object_id: string;
  revision_id: string;
}

export interface InquiryReceipt {
  receipt_id: string;
  inquiry_id: string;
  form: ReceiptForm;
  body: string;
  source: ReceiptSource;
  /** Legacy whole-proposal covers of older receipts; can only be removed. */
  covers: string[];
  covered_objects?: CoveredObject[];
  referenced_shelf_paths?: string[];
  self_assessment?: SelfAssessment | null;
  listener_feedback: ListenerFeedback[];
  withdrawn_at?: string | null;
  created_by: string;
  created_at: string;
  updated_at: string;
}

export interface NewReceipt {
  inquiry_id: string;
  form: ReceiptForm;
  body?: string;
  source: ReceiptSource;
  covered_objects?: string[];
  referenced_shelf_paths?: string[];
  self_assessment?: SelfAssessment | null;
}

export interface ReceiptUpdate {
  receipt_id: string;
  self_assessment?: SelfAssessment | null;
  /** Removal only. */
  covers?: string[];
  /** Kept ids keep their pinned revision; new ids take the current one. */
  covered_objects?: string[];
  /** Covered ids to pin again at their current revision. */
  reconfirm_objects?: string[];
  referenced_shelf_paths?: string[];
}

export interface ReceiptInkChoice {
  snapshotId: string;
  documentId: string;
  documentTitle: string;
  label: string | null;
  createdAt: string;
}

export interface InquiryResolution {
  summary?: string | null;
  receipt_ids: string[];
  at: string;
}

export interface Inquiry {
  inquiry_id: string;
  text: string;
  refined_text?: string | null;
  mode: InquiryMode;
  status: InquiryStatus;
  parent_id?: string | null;
  anchors: InquiryAnchor[];
  mode_history: Array<{ mode: InquiryMode; at: string }>;
  status_history?: Array<{ status: InquiryStatus; at: string; summary?: string | null }>;
  resolution?: InquiryResolution | null;
  created_by: string;
  created_at: string;
  updated_at: string;
}

export interface LinkedChangeSet {
  changeSetId: string;
  investigationId: string;
  title: string;
  state: string | null;
  origin: "proposal" | "user";
  recordedAt: string;
  /** Map object ids the active version touches plus those earlier versions already wrote. */
  objects: string[];
  /** The subset already accepted into the map; only these can be covered. */
  acceptedObjects?: string[];
}

/** An accepted map object as the inquiry board names it. */
export interface MapObjectBrief {
  objectId: string;
  label: string;
  kind: string;
  currentRevision: string;
  /** Deprecated, superseded or rejected. */
  retired: boolean;
}

export interface InquiryMaterialsView {
  indexShelfPath?: string | null;
  dossier?: CurationDossier | null;
  items: CurationItem[];
}

export interface InquirySketchSummary {
  sketchId: string;
  title: string;
  summary: string;
  createdAt: string;
  sageReceiptRef?: string | null;
}

export interface InquiryMountedRoot {
  mount_id: string;
  inquiry_id: string;
  root_path: string;
  label?: string | null;
  status: "active" | "detached";
  created_at: string;
  detached_at?: string | null;
  exists: boolean;
  /** True when inherited read-only from the parent inquiry (D21). */
  inherited?: boolean;
}

export interface InquirySceneSummary {
  sceneId: string;
  kind: string;
  title: string;
  subtitle?: string | null;
  createdAt: string;
  sageReceiptRef?: string | null;
}

export interface InquirySageSummary {
  receiptId: string;
  purpose: string;
  status: string;
  exactness: string;
  backendKind: string;
  assertionCount: number;
  passedCount: number;
  createdAt: string;
}

export type InquiryView = Inquiry & {
  serving: LinkedChangeSet[];
  receipts: InquiryReceipt[];
  /** Accepted objects of this question and every object its receipts cover. */
  objects?: MapObjectBrief[];
  materials?: InquiryMaterialsView;
  mountedRoots?: InquiryMountedRoot[];
  sketches?: InquirySketchSummary[];
  scenes?: InquirySceneSummary[];
  sageProbes?: InquirySageSummary[];
};
export type ExplorationView = LinkedChangeSet & { note: string | null };

export interface InquiryBoard {
  inquiries: InquiryView[];
  explorations: ExplorationView[];
  inkSnapshots: ReceiptInkChoice[];
}

export interface ServedInquiry {
  inquiryId: string;
  text: string | null;
  refinedText: string | null;
  mode: InquiryMode | null;
  status: InquiryStatus | null;
  origin: "proposal" | "user" | string;
}

export interface ServesView {
  exploration: boolean;
  inquiries: ServedInquiry[];
}

export interface NewInquiry {
  text: string;
  refined_text?: string | null;
  mode: InquiryMode;
  parent_id?: string | null;
  anchors?: InquiryAnchor[];
}

export interface InquiryUpdate {
  inquiry_id: string;
  text?: string;
  refined_text?: string | null;
  mode?: InquiryMode;
  status?: InquiryStatus;
  parent_id?: string | null;
  anchors?: InquiryAnchor[];
}

export const listInquiries = (investigationId: string | null) =>
  safeInvoke<InquiryBoard>("list_inquiries", { investigationId });
export const createInquiry = (input: NewInquiry, investigationId: string | null) =>
  safeInvoke<Inquiry>("create_inquiry", { input, investigationId });
export const updateInquiry = (update: InquiryUpdate, investigationId: string | null) =>
  safeInvoke<Inquiry>("update_inquiry", { update, investigationId });
export const attachChangeSet = (changeSetId: string, inquiryId: string, investigationId: string | null) =>
  safeInvoke<unknown>("attach_change_set_to_inquiry", { changeSetId, inquiryId, investigationId });
export const detachChangeSet = (changeSetId: string, inquiryId: string, investigationId: string | null) =>
  safeInvoke<boolean>("detach_change_set_from_inquiry", { changeSetId, inquiryId, investigationId });
export const createReceipt = (input: NewReceipt, investigationId: string | null) =>
  safeInvoke<InquiryReceipt>("create_inquiry_receipt", { input, investigationId });
export const updateReceipt = (update: ReceiptUpdate, investigationId: string | null) =>
  safeInvoke<InquiryReceipt>("update_inquiry_receipt", { update, investigationId });
export const withdrawReceipt = (receiptId: string, investigationId: string | null) =>
  safeInvoke<InquiryReceipt>("withdraw_inquiry_receipt", { receiptId, investigationId });
export const resolveInquiry = (inquiryId: string, summary: string | null, investigationId: string | null) =>
  safeInvoke<Inquiry>("resolve_inquiry", { inquiryId, summary, investigationId });
export const readMathSketch = (sketchId: string, investigationId: string | null) =>
  safeInvoke<StoredMathSketch>("read_math_sketch", { sketchId, investigationId });
export const readMathScene = (sceneId: string, investigationId: string | null) =>
  safeInvoke<StoredMathScene>("read_math_scene", { sceneId, investigationId });
export const readSageReceipt = (receiptId: string, investigationId: string | null) =>
  safeInvoke<SageProbeReceipt>("read_sage_receipt", { receiptId, investigationId });
export const mountInquiryRoot = (
  inquiryId: string,
  rootPath: string,
  label: string | null,
  investigationId: string | null,
) => safeInvoke<InquiryMountedRoot>("mount_inquiry_root", { inquiryId, rootPath, label, investigationId });
export const detachInquiryRoot = (mountId: string, investigationId: string | null) =>
  safeInvoke<unknown>("detach_inquiry_root", { mountId, investigationId });
