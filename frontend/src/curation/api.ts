/**
 * Typed wrappers of the Desktop curation commands
 * (docs/proposals/inquiry-curation-v0.1.md). A request names what one
 * curation round may read; the round only proposes items; Desktop imports
 * the ones the user picks from their original bytes.
 */
import { safeInvoke } from "../core/ipc";

export type CurationState = "pending" | "approved" | "declined" | "running" | "completed" | "failed" | "cancelled";
export type CurationMedia = "markdown" | "pdf" | "text" | "web";

export interface DossierSection {
  sub_question: string;
  item_indices: number[];
  reading_note?: string | null;
}

export interface DossierFollowUp {
  question: string;
  reason: string;
  suggested_scope?: string | null;
}

export interface CurationDossier {
  premise_note?: string | null;
  sections?: DossierSection[];
  gaps?: string[];
  follow_up_questions?: DossierFollowUp[];
}

export interface CurationRequest {
  request_id: string;
  investigation_id: string;
  inquiry_id?: string | null;
  origin: "user" | "agent";
  roots: string[];
  urls: string[];
  queries: string[];
  network: boolean;
  reason: string;
  state: CurationState;
  max_items?: number | null;
  max_file_bytes?: number | null;
  summary?: string | null;
  error?: string | null;
  dossier?: CurationDossier | null;
  index_shelf_path?: string | null;
  created_at: string;
}

export interface CurationItem {
  item_id: string;
  request_id: string;
  ordinal: number;
  kind: "file" | "url";
  locator: string;
  media: CurationMedia;
  byte_size?: number | null;
  reason: string;
  focus?: string | null;
  state: "proposed" | "shelved" | "failed" | "removed";
  /** Workspace-relative file on the shelf (`shelf/...`). */
  shelf_path?: string | null;
  content_type?: string | null;
  title?: string | null;
  /** Source material the user registered it as. */
  artifact_id?: string | null;
  error?: string | null;
}

export interface CurationPolicy {
  network: "off" | "allowed";
  grantScope: "round" | "session" | "inquiry";
  maxItems: number;
  maxFileBytes: number;
}

export interface CurationBoard {
  requests: Array<{ request: CurationRequest; items: CurationItem[] }>;
  policy: CurationPolicy;
}

export interface CurationScope {
  inquiry_id?: string | null;
  roots: string[];
  urls: string[];
  queries: string[];
  network: boolean;
  reason: string;
}

export interface ShelfRegistration {
  itemId: string;
  artifactId: string;
  fallbackNote?: string | null;
}

export interface ShelfFilePreview {
  shelfPath: string;
  filename: string;
  kind: "markdown" | "text" | "pdf";
  language?: string | null;
  text?: string | null;
  pdfBase64?: string | null;
  byteSize: number;
  truncated: boolean;
  itemId?: string | null;
  locator?: string | null;
  title?: string | null;
  reason?: string | null;
  focus?: string | null;
  artifactId?: string | null;
}

export const curationBoard = (sandboxSessionId: string) =>
  safeInvoke<CurationBoard>("sandbox_curation_board", { sandboxSessionId });
export const createCuration = (sandboxSessionId: string, input: CurationScope) =>
  safeInvoke<CurationRequest>("sandbox_create_curation", { sandboxSessionId, input });
export const decideCuration = (sandboxSessionId: string, requestId: string, approve: boolean, scope: CurationScope | null) =>
  safeInvoke<CurationRequest>("sandbox_decide_curation", { sandboxSessionId, requestId, approve, scope });
export const cancelCuration = (requestId: string) => safeInvoke<boolean>("sandbox_cancel_curation", { requestId });
export const shelveCurationItems = (sandboxSessionId: string, requestId: string, itemIds: string[]) =>
  safeInvoke<void>("sandbox_shelve_curation_items", { sandboxSessionId, requestId, itemIds });
export const registerShelfItem = (sandboxSessionId: string, itemId: string) =>
  safeInvoke<ShelfRegistration>("sandbox_register_shelf_item", { sandboxSessionId, itemId });
export const removeShelfItem = (sandboxSessionId: string, itemId: string) =>
  safeInvoke<void>("sandbox_remove_shelf_item", { sandboxSessionId, itemId });
export const pickCurationDirectory = () => safeInvoke<string | null>("pick_curation_directory");
export const readShelfFile = (sandboxSessionId: string | null, shelfPath: string) =>
  safeInvoke<ShelfFilePreview>("read_shelf_file", { sandboxSessionId, shelfPath });

export interface MountedRootEntry {
  relPath: string;
  name: string;
  isDir: boolean;
  byteSize?: number | null;
  media?: CurationMedia | null;
  supported: boolean;
  frozenShelfPath?: string | null;
}

export interface MountedDirListing {
  mountId: string;
  rootPath: string;
  relDir: string;
  entries: MountedRootEntry[];
  truncated: boolean;
}

export interface MountedFilePreview {
  mountId: string;
  inquiryId: string;
  rootPath: string;
  relPath: string;
  absPath: string;
  filename: string;
  kind: "markdown" | "text" | "pdf";
  language?: string | null;
  text?: string | null;
  pdfBase64?: string | null;
  byteSize: number;
  truncated: boolean;
  frozenShelfPath?: string | null;
  frozenItemId?: string | null;
  artifactId?: string | null;
}

export interface FreezeFileInput {
  mountId: string;
  relPath: string;
  reason?: string | null;
}

export interface FrozenFileOutcome {
  mountId: string;
  relPath: string;
  itemId: string;
  shelfPath: string;
  sha256: string;
  byteSize: number;
  reused: boolean;
}

export interface FreezeMountedOutcome {
  inquiryId: string;
  frozen: FrozenFileOutcome[];
  indexShelfPath?: string | null;
}

export const listMountedRootEntries = (
  mountId: string,
  relDir: string | null,
  investigationId: string | null,
  targetInquiryId?: string | null,
) => safeInvoke<MountedDirListing>("list_mounted_root_entries", {
  mountId,
  relDir,
  investigationId,
  targetInquiryId: targetInquiryId ?? null,
});

export const readMountedFile = (
  mountId: string,
  relPath: string,
  investigationId: string | null,
  targetInquiryId?: string | null,
) => safeInvoke<MountedFilePreview>("read_mounted_file", {
  mountId,
  relPath,
  investigationId,
  targetInquiryId: targetInquiryId ?? null,
});

export const freezeMountedFiles = (
  inquiryId: string,
  files: FreezeFileInput[],
  investigationId: string | null,
) => safeInvoke<FreezeMountedOutcome>("freeze_mounted_files", { inquiryId, files, investigationId });

/** One line per entry, blanks dropped. */
export const lines = (text: string): string[] => text.split("\n").map(line => line.trim()).filter(Boolean);

const URL_PATTERN = /https?:\/\/[^\s<>"'`\u3000-\u303f\uff00-\uffef\u4e00-\u9fff]+/gi;
const TRAILING_PUNCTUATION = /[.,;:!?)\]}>]+$/;

/** Extracts deduplicated `http(s)://` URLs from free-form question text. */
export function extractUrlsFromText(text: string): string[] {
  const seen = new Set<string>();
  const urls: string[] = [];
  for (const match of text.matchAll(URL_PATTERN)) {
    const cleaned = match[0].replace(TRAILING_PUNCTUATION, "");
    if (!cleaned || seen.has(cleaned)) continue;
    try {
      const parsed = new URL(cleaned);
      if (parsed.protocol !== "http:" && parsed.protocol !== "https:") continue;
      seen.add(cleaned);
      urls.push(cleaned);
    } catch {
      /* ignore malformed candidate */
    }
  }
  return urls;
}

/** The last path segment, for compact item rows. */
export function shortLocator(item: Pick<CurationItem, "kind" | "locator">): { name: string; where: string } {
  if (item.kind === "url") {
    try {
      const url = new URL(item.locator);
      return { name: url.hostname + url.pathname.replace(/\/$/, ""), where: "" };
    } catch {
      return { name: item.locator, where: "" };
    }
  }
  const parts = item.locator.split("/");
  const name = parts.pop() || item.locator;
  return { name, where: parts.join("/") };
}
