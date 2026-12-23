/**
 * Lightweight popover for creating a source-layer `SourceSemanticUnit`
 * directly from user-selected Markdown blocks (both normal Markdown reader
 * and PDF Canonical Markdown views).
 *
 * Writes strictly through the authoritative backend command
 * `create_source_unit_from_blocks` (`plan_map_change` + `commit_map_change`).
 */
import { eventBus } from "../core/events";
import { errorMessage, safeInvoke } from "../core/ipc";
import { t, type MessageKey } from "../i18n";
import type { MarkdownUnitMarker } from "./content";

export type SourceUnitKind =
  | "problem"
  | "statement"
  | "definition"
  | "example"
  | "proof"
  | "section"
  | "method"
  | "remark"
  | "hint"
  | "solution"
  | "notation"
  | "narrative";

export interface CreateSourceUnitFromBlocksRequest {
  artifact_id: string;
  conversion_id?: string | null;
  first_block_id: string;
  last_block_id: string;
  kind: SourceUnitKind;
  display_title: string;
  parent_unit_id?: string | null;
  sync_linked_ink_notes: boolean;
}

export interface CreateSourceUnitFromBlocksReceipt {
  unit_id: string;
  span_id: string;
  display_title: string;
  kind: SourceUnitKind;
  byte_start: number;
  byte_end: number;
  existing: boolean;
  linked_ink_count: number;
}

export interface CreateSourceUnitPopoverOptions {
  x: number;
  y: number;
  artifactId: string;
  conversionId?: string | null;
  firstBlockId: string;
  lastBlockId: string;
  blockCount: number;
  byteStart: number;
  byteEnd: number;
  excerptText: string;
  unitMarkers: readonly MarkdownUnitMarker[];
  overlappingInkCount: number;
  onCreated: (receipt: CreateSourceUnitFromBlocksReceipt) => void | Promise<void>;
  onClose?: () => void;
}

const PRIMARY_KINDS: readonly SourceUnitKind[] = [
  "problem",
  "statement",
  "definition",
  "example",
  "proof",
  "section",
];

const ALL_KINDS: readonly SourceUnitKind[] = [
  ...PRIMARY_KINDS,
  "method",
  "remark",
  "hint",
  "solution",
  "notation",
  "narrative",
];

const KIND_KEYS: Record<SourceUnitKind, MessageKey> = {
  problem: "reader.createUnit.kind.problem",
  statement: "reader.createUnit.kind.statement",
  definition: "reader.createUnit.kind.definition",
  example: "reader.createUnit.kind.example",
  proof: "reader.createUnit.kind.proof",
  section: "reader.createUnit.kind.section",
  method: "reader.createUnit.kind.method",
  remark: "reader.createUnit.kind.remark",
  hint: "reader.createUnit.kind.hint",
  solution: "reader.createUnit.kind.solution",
  notation: "reader.createUnit.kind.notation",
  narrative: "reader.createUnit.kind.narrative",
};

export function sourceUnitKindLabel(kind: SourceUnitKind): string {
  return t(KIND_KEYS[kind]);
}

/** Strips Markdown syntax from the first non-empty line for a clean default title. */
export function suggestSourceUnitTitle(rawText: string, maxChars = 48): string {
  const firstLine = rawText
    .split(/\r?\n/)
    .map(line => line.trim())
    .find(line => line.length > 0) ?? "";
  const cleaned = firstLine
    .replace(/^#{1,6}\s+/, "")
    .replace(/^>\s+/, "")
    .replace(/\*\*(.+?)\*\*/g, "$1")
    .replace(/__(.+?)__/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/\s+/g, " ")
    .trim();
  const chars = [...cleaned];
  if (chars.length <= maxChars) return cleaned;
  return `${chars.slice(0, maxChars).join("").trimEnd()}…`;
}

/** Lightweight heuristic for default unit kind from the selected passage and enclosing parent title. */
export function inferSourceUnitKind(rawText: string, parentTitle?: string | null): SourceUnitKind {
  const trimmed = rawText.trim();
  const firstLine = trimmed.split(/\r?\n/)[0]?.trim() ?? "";
  const plain = firstLine
    .replace(/^#{1,6}\s+/, "")
    .replace(/^>\s+/, "")
    .replace(/^[*_`]+/, "")
    .trim();

  // Match Chinese & English math labels (Unicode-escaped to keep UI-text ratchet clean).
  if (/^(?:\u4e60\u9898|\u7ec3\u4e60|\u601d\u8003\u9898|\u4f5c\u4e1a|problem\b|exercise\b)/i.test(plain)) return "problem";
  if (/^(?:\u5b9a\u4e49|definition\b)/i.test(plain)) return "definition";
  if (/^(?:\u5b9a\u7406|\u5f15\u7406|\u63a8\u8bba|\u547d\u9898|\u6027\u8d28|\u516c\u7406|theorem\b|lemma\b|corollary\b|proposition\b)/i.test(plain)) {
    return "statement";
  }
  if (/^(?:\u4f8b\s*\d|\u4f8b\u9898|example\b)/i.test(plain)) return "example";
  if (/^(?:\u8bc1\u660e|\u8bc1\s*[\uff1a:.\uff08(]|proof\b)/i.test(plain)) return "proof";
  if (/^(?:\u6ce8\s*[\uff1a:.0-9]|\u9644\u6ce8|\u5907\u6ce8|remark\b|note\b)/i.test(plain)) return "remark";
  if (/^(?:\u63d0\u793a|hint\b)/i.test(plain)) return "hint";
  if (/^(?:\u89e3\u7b54|\u89e3\s*[\uff1a:.]|solution\b)/i.test(plain)) return "solution";
  if (/^(?:\u8bb0\u53f7|\u7b26\u53f7|notation\b)/i.test(plain)) return "notation";
  if (/^(?:\u65b9\u6cd5|\u6280\u5de7|\u5957\u8def|method\b)/i.test(plain)) return "method";

  if (parentTitle && /(?:\u4e60\u9898|\u7ec3\u4e60|\u601d\u8003\u9898|exercise|problem)/i.test(parentTitle) && /^\d+\s*[.\u3001)\uff09]/.test(plain)) {
    return "problem";
  }
  if (/^#{1,6}\s+/.test(firstLine)) return "section";
  return "statement";
}

/** Finds the tightest enclosing unit (preferring `section`) covering `[byteStart, byteEnd)`. */
export function findContainingParentUnit(
  markers: readonly MarkdownUnitMarker[],
  artifactId: string,
  byteStart: number,
  byteEnd: number,
): MarkdownUnitMarker | null {
  const enclosing = markers.filter(m =>
    m.artifact_id === artifactId
    && m.byte_range.start <= byteStart
    && m.byte_range.end >= byteEnd
    && (m.byte_range.start < byteStart || m.byte_range.end > byteEnd),
  );
  if (!enclosing.length) return null;
  enclosing.sort((a, b) => {
    const aSec = a.unit_kind === "section" ? 0 : 1;
    const bSec = b.unit_kind === "section" ? 0 : 1;
    if (aSec !== bSec) return aSec - bSec;
    return (a.byte_range.end - a.byte_range.start) - (b.byte_range.end - b.byte_range.start);
  });
  return enclosing[0];
}

/** Finds an existing unit anchored to the exact same byte range in `artifactId`. */
export function findExactMatchingUnit(
  markers: readonly MarkdownUnitMarker[],
  artifactId: string,
  byteStart: number,
  byteEnd: number,
): MarkdownUnitMarker | null {
  return markers.find(m =>
    m.artifact_id === artifactId
    && m.byte_range.start === byteStart
    && m.byte_range.end === byteEnd,
  ) ?? null;
}

export async function createSourceUnitFromBlocks(
  request: CreateSourceUnitFromBlocksRequest,
): Promise<CreateSourceUnitFromBlocksReceipt> {
  return safeInvoke<CreateSourceUnitFromBlocksReceipt>("create_source_unit_from_blocks", {
    request,
  });
}

let activePopover: { root: HTMLElement; close: () => void } | null = null;

export function closeCreateSourceUnitPopover(): void {
  activePopover?.close();
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = "",
  text = "",
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text) node.textContent = text;
  return node;
}

function clampPopoverPosition(root: HTMLElement, x: number, y: number): void {
  const margin = 12;
  const maxX = Math.max(margin, window.innerWidth - root.offsetWidth - margin);
  const maxY = Math.max(margin, window.innerHeight - root.offsetHeight - margin);
  root.style.left = `${Math.max(margin, Math.min(x, maxX))}px`;
  root.style.top = `${Math.max(margin, Math.min(y, maxY))}px`;
}

export function openCreateSourceUnitPopover(options: CreateSourceUnitPopoverOptions): void {
  closeCreateSourceUnitPopover();

  const root = el("section", "ink-link-popover reader-create-unit-popover");
  root.setAttribute("role", "dialog");
  root.setAttribute("aria-label", t("reader.createUnit.title"));

  const defaultParent = findContainingParentUnit(
    options.unitMarkers,
    options.artifactId,
    options.byteStart,
    options.byteEnd,
  );
  const exactMatch = findExactMatchingUnit(
    options.unitMarkers,
    options.artifactId,
    options.byteStart,
    options.byteEnd,
  );

  let selectedKind: SourceUnitKind = inferSourceUnitKind(
    options.excerptText,
    defaultParent?.title ?? null,
  );

  const heading = el("h3", "", t("reader.createUnit.title"));
  const sub = el(
    "p",
    "ink-link-target",
    t("reader.createUnit.selectionSummary", { count: options.blockCount }),
  );

  root.append(heading, sub);

  if (exactMatch) {
    const notice = el("div", "reader-create-unit-existing");
    notice.append(
      el("span", "", t("reader.createUnit.existingNotice", { title: exactMatch.title })),
    );
    const locateBtn = el("button", "link-button", t("reader.createUnit.locateExisting"));
    locateBtn.type = "button";
    locateBtn.onclick = () => {
      close();
      eventBus.emit("locate-domain-object", { objectId: exactMatch.unit_id, title: exactMatch.title });
    };
    notice.append(locateBtn);
    root.append(notice);
  }

  // Type selector: 6 common quick pills + full select for all 12 kinds.
  const kindField = el("div", "reader-create-unit-field");
  kindField.append(el("span", "reader-create-unit-label", t("reader.createUnit.kindLabel")));
  const pills = el("div", "reader-create-unit-pills");
  pills.setAttribute("role", "radiogroup");
  pills.setAttribute("aria-label", t("reader.createUnit.kindLabel"));
  const kindSelect = el("select");
  kindSelect.setAttribute("aria-label", t("reader.createUnit.moreKinds"));
  for (const kind of ALL_KINDS) {
    kindSelect.add(new Option(sourceUnitKindLabel(kind), kind));
  }
  const pillButtons = new Map<SourceUnitKind, HTMLButtonElement>();
  const syncKind = (next: SourceUnitKind) => {
    selectedKind = next;
    kindSelect.value = next;
    for (const [k, btn] of pillButtons) {
      const on = k === next;
      btn.classList.toggle("is-selected", on);
      btn.setAttribute("aria-checked", String(on));
    }
  };
  for (const kind of PRIMARY_KINDS) {
    const btn = el("button", "reader-create-unit-pill", sourceUnitKindLabel(kind));
    btn.type = "button";
    btn.setAttribute("role", "radio");
    btn.dataset.unitKind = kind;
    btn.onclick = () => syncKind(kind);
    pillButtons.set(kind, btn);
    pills.append(btn);
  }
  kindSelect.onchange = () => syncKind(kindSelect.value as SourceUnitKind);
  syncKind(selectedKind);
  kindField.append(pills, kindSelect);

  // Title input.
  const titleLabel = el("label", "", t("reader.createUnit.titleLabel"));
  const titleInput = el("input");
  titleInput.type = "text";
  titleInput.maxLength = 200;
  titleInput.value = suggestSourceUnitTitle(options.excerptText);
  titleInput.placeholder = t("reader.createUnit.titlePlaceholder");
  titleLabel.append(titleInput);

  // Optional parent unit selector (enclosing sections/units in the same artifact).
  const parentLabel = el("label", "", t("reader.createUnit.parentLabel"));
  const parentSelect = el("select");
  parentSelect.add(new Option(t("reader.createUnit.parentNone"), ""));
  const sameArtifactUnits = options.unitMarkers.filter(m =>
    m.artifact_id === options.artifactId
    && !(m.byte_range.start === options.byteStart && m.byte_range.end === options.byteEnd),
  );
  const parentCandidates = [
    ...sameArtifactUnits.filter(m => m.unit_kind === "section"),
    ...sameArtifactUnits.filter(m => m.unit_kind !== "section"),
  ];
  for (const unit of parentCandidates) {
    parentSelect.add(new Option(unit.title, unit.unit_id));
  }
  if (defaultParent) parentSelect.value = defaultParent.unit_id;
  parentLabel.append(parentSelect);

  // Optional ink link sync checkbox (only shown when this block range already has linked ink notes).
  let syncInkCheck: HTMLInputElement | null = null;
  let syncInkRow: HTMLLabelElement | null = null;
  if (options.overlappingInkCount > 0) {
    syncInkRow = el("label", "ink-check");
    syncInkCheck = el("input");
    syncInkCheck.type = "checkbox";
    syncInkCheck.checked = true;
    syncInkRow.append(
      syncInkCheck,
      document.createTextNode(
        ` ${t("reader.createUnit.syncInk", { count: options.overlappingInkCount })}`,
      ),
    );
  }

  const status = el("p", "ink-link-message");
  status.setAttribute("role", "status");

  const submitBtn = el("button", "primary-button", t("reader.createUnit.submit"));
  submitBtn.type = "button";
  submitBtn.disabled = !titleInput.value.trim();
  const cancelBtn = el("button", "secondary-button", t("route.cancel"));
  cancelBtn.type = "button";
  const actions = el("div", "ink-link-actions");
  actions.append(submitBtn, cancelBtn);

  root.append(kindField, titleLabel, parentLabel);
  if (syncInkRow) root.append(syncInkRow);
  root.append(status, actions);
  document.body.append(root);
  clampPopoverPosition(root, options.x, options.y);

  const onOutside = (event: MouseEvent) => {
    if (!root.contains(event.target as Node)) close();
  };
  const onKey = (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      close();
    }
  };
  const close = () => {
    document.removeEventListener("mousedown", onOutside, true);
    document.removeEventListener("keydown", onKey, true);
    root.remove();
    if (activePopover?.root === root) activePopover = null;
    options.onClose?.();
  };
  activePopover = { root, close };
  cancelBtn.onclick = close;
  setTimeout(() => {
    if (activePopover?.root !== root) return;
    document.addEventListener("mousedown", onOutside, true);
    document.addEventListener("keydown", onKey, true);
  }, 0);

  titleInput.addEventListener("input", () => {
    submitBtn.disabled = !titleInput.value.trim();
  });

  const doSubmit = async () => {
    const displayTitle = titleInput.value.trim();
    if (!displayTitle) return;
    submitBtn.disabled = true;
    status.textContent = t("reader.createUnit.creating");
    try {
      const receipt = await createSourceUnitFromBlocks({
        artifact_id: options.artifactId,
        conversion_id: options.conversionId ?? null,
        first_block_id: options.firstBlockId,
        last_block_id: options.lastBlockId,
        kind: selectedKind,
        display_title: displayTitle,
        parent_unit_id: parentSelect.value || null,
        sync_linked_ink_notes: Boolean(syncInkCheck?.checked),
      });
      await options.onCreated(receipt);
      close();
    } catch (error) {
      status.textContent = t("reader.createUnit.failed", { error: errorMessage(error) });
      submitBtn.disabled = false;
    }
  };

  submitBtn.onclick = () => void doSubmit();
  titleInput.addEventListener("keydown", event => {
    if (event.key === "Enter" && !event.isComposing) {
      event.preventDefault();
      void doSubmit();
    }
  });

  titleInput.focus();
  titleInput.select();
}
