/**
 * Typed wrappers of the Desktop curation commands
 * (docs/proposals/inquiry-curation-v0.1.md). A request names what one
 * curation round may read; the round only proposes items; Desktop imports
 * the ones the user picks from their original bytes.
 */
import { safeInvoke } from "../core/ipc";

export type CurationState = "pending" | "approved" | "declined" | "running" | "completed" | "failed" | "cancelled";
export type CurationMedia = "markdown" | "pdf" | "text" | "web";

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

/** One line per entry, blanks dropped. */
export const lines = (text: string): string[] => text.split("\n").map(line => line.trim()).filter(Boolean);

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
