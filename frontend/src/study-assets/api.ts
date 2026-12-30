/**
 * Batch 4A study assets API, pure UTF-8 location helpers, and cross-surface
 * context providers (`dialogue_excerpt`, `sketch`, `math_scene` -> `ink_note`,
 * `map_object`, `inquiry`).
 */
import { eventBus } from "../core/events";
import { safeInvoke } from "../core/ipc";

export type StudyAssetKind = "dialogue_excerpt" | "sketch" | "math_scene";
export type StudyAssetHostKind = "ink_note" | "map_object" | "inquiry";
export type StudyAssetSourceStatus = "available" | "changed" | "missing";
export type StudyAssetInkAnchorStatus =
  | "none"
  | "page_only"
  | "selection_active"
  | "selection_erased"
  | "page_missing";

export interface StudyAssetDialogueSource {
  session_id: string;
  thread_id: string;
  round_id: string;
  speaker: string;
  content_hash?: string | null;
  byte_start?: number | null;
  byte_end?: number | null;
}

export interface StudyAssetWorldBbox {
  min_x: number;
  min_y: number;
  max_x: number;
  max_y: number;
}

export interface StudyAssetCanvasCard {
  x: number;
  y: number;
  width: number;
  height?: number | null;
  collapsed: boolean;
}

export const DEFAULT_CANVAS_CARD_WIDTH = 340;
export const MIN_CANVAS_CARD_WIDTH = 180;
export const MAX_CANVAS_CARD_WIDTH = 720;

export interface StudyAssetHostAnchor {
  page_id?: string | null;
  captured_head_seq?: number | null;
  stroke_ids?: string[];
  bbox?: StudyAssetWorldBbox | null;
  canvas_card?: StudyAssetCanvasCard | null;
  object_revision?: string | null;
}

export interface StudyAssetRecord {
  asset_id: string;
  kind: StudyAssetKind;
  title: string;
  summary: string;
  author_attribution: string;
  epistemic_role: string;
  markdown_copy?: string | null;
  external_ref_id?: string | null;
  dialogue_source?: StudyAssetDialogueSource | null;
  created_at: number;
  updated_at: number;
  deleted_at?: number | null;
}

export interface StudyAssetLinkRecord {
  link_id: string;
  asset_id: string;
  host_kind: StudyAssetHostKind;
  host_id: string;
  reader_note: string;
  host_anchor?: StudyAssetHostAnchor | null;
  created_at: number;
  updated_at: number;
  removed_at?: number | null;
}

export interface ResolvedStudyAssetLink {
  asset: StudyAssetRecord;
  link: StudyAssetLinkRecord;
  sourceStatus: StudyAssetSourceStatus;
  inkAnchorStatus: StudyAssetInkAnchorStatus;
  inkPageIndex?: number | null;
  otherActiveLinkCount: number;
}

export interface StudyAssetLibraryItem {
  assetId?: string | null;
  kind: StudyAssetKind;
  title: string;
  summary: string;
  authorAttribution: string;
  epistemicRole: string;
  markdownCopy?: string | null;
  externalRefId?: string | null;
  dialogueSource?: StudyAssetDialogueSource | null;
  sourceStatus: StudyAssetSourceStatus;
  promoted: boolean;
  activeLinkCount: number;
  createdAtLabel: string;
}

export interface StudyAssetAttachTarget {
  host_kind: StudyAssetHostKind;
  host_id: string;
  reader_note: string;
  host_anchor?: StudyAssetHostAnchor | null;
}

export interface CreateStudyAssetRequest {
  request_id: string;
  kind: StudyAssetKind;
  title: string;
  summary?: string;
  author_attribution?: string;
  markdown_copy?: string | null;
  external_ref_id?: string | null;
  dialogue_source?: StudyAssetDialogueSource | null;
  targets: StudyAssetAttachTarget[];
}

export interface AttachStudyAssetRequest {
  request_id: string;
  asset_id?: string | null;
  kind?: StudyAssetKind | null;
  external_ref_id?: string | null;
  target: StudyAssetAttachTarget;
}

export interface UpdateStudyAssetLinkRequest {
  link_id: string;
  reader_note: string;
  title?: string | null;
}

export interface SetStudyAssetCanvasCardRequest {
  link_id: string;
  page_id?: string | null;
  canvas_card: StudyAssetCanvasCard | null;
}

export interface StudyAssetMutationReceipt {
  request_id: string;
  asset: StudyAssetRecord;
  links: StudyAssetLinkRecord[];
  created_asset: boolean;
  replayed: boolean;
}

export interface StudyAssetUnlinkReceipt {
  request_id: string;
  link_id: string;
  asset_id: string;
  remaining_active_links: number;
  replayed: boolean;
}

export interface StudyAssetDeleteReceipt {
  request_id: string;
  asset_id: string;
  removed_links: number;
  replayed: boolean;
}

export interface ActiveInkAttachContext {
  documentId: string;
  title: string;
  pages: Array<{ id: string; index: number }>;
  currentPageId: string;
  headSeq: number;
  selectedStrokeIds: string[];
  selectionBbox: StudyAssetWorldBbox | null;
}

export interface MapNodeOption {
  objectId: string;
  label: string;
  kind: string;
  revision?: string | null;
}

export interface FocusedInquiryContext {
  inquiryId: string;
  label: string;
}

let activeInkContextProvider: (() => ActiveInkAttachContext | null) | null = null;
let mapNodesProvider: (() => MapNodeOption[]) | null = null;
let selectedMapNodeProvider: (() => MapNodeOption | null) | null = null;
let focusedInquiryProvider: (() => FocusedInquiryContext | null) | null = null;
let activeInvestigationProvider: (() => string | null) | null = null;

export function registerActiveInkContextProvider(
  provider: () => ActiveInkAttachContext | null,
): void {
  activeInkContextProvider = provider;
}

export function getActiveInkContext(): ActiveInkAttachContext | null {
  return activeInkContextProvider?.() ?? null;
}

export function registerMapNodesProvider(provider: () => MapNodeOption[]): void {
  mapNodesProvider = provider;
}

export function getMapNodeOptions(): MapNodeOption[] {
  return mapNodesProvider?.() ?? [];
}

export function registerSelectedMapNodeProvider(
  provider: () => MapNodeOption | null,
): void {
  selectedMapNodeProvider = provider;
}

export function getSelectedMapNode(): MapNodeOption | null {
  return selectedMapNodeProvider?.() ?? null;
}

export function registerFocusedInquiryProvider(
  provider: () => FocusedInquiryContext | null,
): void {
  focusedInquiryProvider = provider;
}

export function getFocusedInquiryContext(): FocusedInquiryContext | null {
  return focusedInquiryProvider?.() ?? null;
}

export function registerActiveInvestigationProvider(
  provider: () => string | null,
): void {
  activeInvestigationProvider = provider;
}

export function getActiveInvestigationId(): string | null {
  return activeInvestigationProvider?.() ?? null;
}

const utf8Encoder = new TextEncoder();

/**
 * Computes left-closed, right-open UTF-8 byte offsets of `excerpt` inside
 * `fullMarkdown`. Returns `null` when empty, absent, or ambiguous (appears more
 * than once) so we never save a guessed range.
 */
export function locateExcerptUtf8Range(
  fullMarkdown: string,
  excerpt: string,
): { byteStart: number; byteEnd: number } | null {
  const needle = excerpt.trim();
  if (!needle || !fullMarkdown) return null;
  const first = fullMarkdown.indexOf(needle);
  if (first === -1) return null;
  if (fullMarkdown.indexOf(needle, first + needle.length) !== -1) return null;
  const byteStart = utf8Encoder.encode(fullMarkdown.slice(0, first)).byteLength;
  const byteLen = utf8Encoder.encode(needle).byteLength;
  return { byteStart, byteEnd: byteStart + byteLen };
}

/** Suggests a clean short title from an excerpt without leaking Markdown noise. */
export function suggestAssetTitle(rawMarkdown: string, fallback: string): string {
  const lines = rawMarkdown
    .split(/\r?\n/)
    .map((line) =>
      line
        .replace(/^#+\s*/, "")
        .replace(/^>\s*/, "")
        .replace(/^[-*+]\s+/, "")
        .replace(/\*\*([^*]+)\*\*/g, "$1")
        .replace(/`([^`]+)`/g, "$1")
        .trim(),
    )
    .filter((line) => line.length > 0 && !/^\|?[-:\s|]+\|?$/.test(line));
  const candidate = lines[0] ?? fallback;
  const chars = Array.from(candidate);
  return chars.length > 42 ? `${chars.slice(0, 41).join("").trimEnd()}…` : candidate;
}

export function createStudyAssetRequestId(): string {
  const bytes = new Uint8Array(12);
  if (typeof crypto !== "undefined" && typeof crypto.getRandomValues === "function") {
    crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < bytes.length; i += 1) bytes[i] = Math.floor(Math.random() * 256);
  }
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
  return `study-asset-req-${hex}`;
}

export async function createOrAttachStudyAsset(
  request: CreateStudyAssetRequest,
  investigationId: string | null = getActiveInvestigationId(),
): Promise<StudyAssetMutationReceipt> {
  const receipt = await safeInvoke<StudyAssetMutationReceipt>("create_or_attach_study_asset", {
    request,
    investigationId,
  });
  eventBus.emit("study-assets-changed", { assetId: receipt.asset.asset_id });
  return receipt;
}

export async function attachStudyAsset(
  request: AttachStudyAssetRequest,
  investigationId: string | null = getActiveInvestigationId(),
): Promise<StudyAssetMutationReceipt> {
  const receipt = await safeInvoke<StudyAssetMutationReceipt>("attach_study_asset", {
    request,
    investigationId,
  });
  eventBus.emit("study-assets-changed", {
    hostKind: request.target.host_kind,
    hostId: request.target.host_id,
    assetId: receipt.asset.asset_id,
  });
  return receipt;
}

export async function updateStudyAssetLink(
  request: UpdateStudyAssetLinkRequest,
  investigationId: string | null = getActiveInvestigationId(),
): Promise<{ asset: StudyAssetRecord; link: StudyAssetLinkRecord }> {
  const updated = await safeInvoke<{ asset: StudyAssetRecord; link: StudyAssetLinkRecord }>(
    "update_study_asset_link",
    { request, investigationId },
  );
  eventBus.emit("study-assets-changed", {
    hostKind: updated.link.host_kind,
    hostId: updated.link.host_id,
    assetId: updated.asset.asset_id,
  });
  return updated;
}

export async function setStudyAssetCanvasCard(
  request: SetStudyAssetCanvasCardRequest,
  investigationId: string | null = getActiveInvestigationId(),
): Promise<{ asset: StudyAssetRecord; link: StudyAssetLinkRecord }> {
  const updated = await safeInvoke<{ asset: StudyAssetRecord; link: StudyAssetLinkRecord }>(
    "set_study_asset_canvas_card",
    { request, investigationId },
  );
  eventBus.emit("study-assets-changed", {
    hostKind: updated.link.host_kind,
    hostId: updated.link.host_id,
    assetId: updated.asset.asset_id,
  });
  return updated;
}

export async function unlinkStudyAsset(
  requestId: string,
  linkId: string,
  investigationId: string | null = getActiveInvestigationId(),
): Promise<StudyAssetUnlinkReceipt> {
  const receipt = await safeInvoke<StudyAssetUnlinkReceipt>("unlink_study_asset", {
    requestId,
    linkId,
    investigationId,
  });
  eventBus.emit("study-assets-changed", { assetId: receipt.asset_id });
  return receipt;
}

export async function deleteStudyAsset(
  requestId: string,
  assetId: string,
  investigationId: string | null = getActiveInvestigationId(),
): Promise<StudyAssetDeleteReceipt> {
  const receipt = await safeInvoke<StudyAssetDeleteReceipt>("delete_study_asset", {
    requestId,
    assetId,
    investigationId,
  });
  eventBus.emit("study-assets-changed", { assetId });
  return receipt;
}

export function listHostStudyAssets(
  hostKind: StudyAssetHostKind,
  hostId: string,
  investigationId: string | null = getActiveInvestigationId(),
): Promise<ResolvedStudyAssetLink[]> {
  return safeInvoke<ResolvedStudyAssetLink[]>("list_host_study_assets", {
    hostKind,
    hostId,
    investigationId,
  });
}

export function listStudyAssetLibrary(
  query: string | null = null,
  kindFilter: StudyAssetKind | null = null,
  investigationId: string | null = getActiveInvestigationId(),
): Promise<StudyAssetLibraryItem[]> {
  return safeInvoke<StudyAssetLibraryItem[]>("list_study_asset_library", {
    query,
    kindFilter,
    investigationId,
  });
}
