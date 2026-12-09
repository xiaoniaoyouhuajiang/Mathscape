/**
 * Typed wrappers of the Desktop inquiry commands (learner layer,
 * docs/proposals/inquiry-anchored-learning-map-v0.1.md §2). Inquiries are the
 * user's own questions; agents only read them and cite them in `serves`.
 */
import { safeInvoke } from "../core/ipc";

export type InquiryMode = "mastery" | "unblock" | "perspective";
export type InquiryStatus = "open" | "narrowed" | "answered" | "dormant" | "dropped";
export const INQUIRY_MODES: InquiryMode[] = ["mastery", "unblock", "perspective"];
/** Statuses the user can set now; `answered` needs a receipt (slice 3). */
export const SETTABLE_STATUSES: InquiryStatus[] = ["open", "narrowed", "dormant", "dropped"];

export type InquiryAnchor =
  | { kind: "map_object"; object_id: string }
  | { kind: "ink_note"; document_id: string };

export interface Inquiry {
  inquiry_id: string;
  text: string;
  refined_text?: string | null;
  mode: InquiryMode;
  status: InquiryStatus;
  parent_id?: string | null;
  anchors: InquiryAnchor[];
  mode_history: Array<{ mode: InquiryMode; at: string }>;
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
}

export type InquiryView = Inquiry & { serving: LinkedChangeSet[] };
export type ExplorationView = LinkedChangeSet & { note: string | null };

export interface InquiryBoard {
  inquiries: InquiryView[];
  explorations: ExplorationView[];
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
