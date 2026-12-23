import { lightPaper, paperOf, paperColor, type InkPaper } from "./paper";
import { t, type MessageKey } from "../i18n/core";
import { drawInkStroke } from "./canvas";
import { paintPaper } from "./paper-render";
import { inkId, projectInk, type InkDocument, type InkStroke } from "./model";
import { normalizeInkColor } from "./palette";

export type PiAlignmentPosture =
  | "feynman_align"
  | "audit_gaps"
  | "stuck_diagnose"
  | "compare_routes";

export type PiThreadMode = "continue" | "new";
export type PiBadgeState = "idle" | "receiving" | "busy" | "ready";
export type PiSourceDevice = "ipad_inkpad" | "desktop";

export interface InkClipBbox {
  x: number;
  y: number;
  width: number;
  height: number;
}

/**
 * A staged visual excerpt captured from a lasso selection on either iPad InkPad
 * or Desktop Ink Workspace. Capturing a clip never mutates the underlying
 * InkDocument operations.
 */
export interface InkClip {
  clip_id: string;
  document_id: string;
  document_title: string;
  page_id: string;
  page_index: number;
  stroke_ids: string[];
  captured_head_seq: number;
  bbox: InkClipBbox;
  colors: string[];
  thumbnail_data_url?: string;
  label: string;
  checked: boolean;
  created_at: string;
  last_sent_at?: string;
  sent_count?: number;
}

/**
 * Frontend submission payload produced when the user clicks "Send to π".
 * Slice 1b wires this draft into WSS (`submit_pi_turn`) and backend
 * `PiDialogueService`.
 */
export interface PiSubmissionDraft {
  posture: PiAlignmentPosture;
  thread_mode: PiThreadMode;
  source_device: PiSourceDevice;
  clips: InkClip[];
  user_note: string;
  submitted_at: string;
  save_as_receipt?: boolean;
}

/** Wire body shared by WSS `submit_pi_turn` and Tauri `submit_pi_ink_turn`. */
export interface PiTurnPayload {
  request_id: string;
  captured_head_seq: number;
  posture: PiAlignmentPosture;
  thread_mode: PiThreadMode;
  clips: { captured_head_seq?: number; page_id: string; stroke_ids: string[]; label?: string }[];
  note: string;
  save_as_receipt?: boolean;
}

/** Server states of one submission; `unknown` = the PC never accepted it. */
export type PiTurnState = "running" | "completed" | "failed" | "cancelled" | "interrupted" | "unknown";
export interface PiTurnStatus { request_id: string; state: PiTurnState; seq: number; message?: string | null }

/**
 * Turns a dock draft into the wire body. Only ids and the capture head are
 * sent; the PC renders the crop from its own saved history. Throws a
 * user-facing message when the draft cannot be sent as one submission.
 */
export function piTurnPayload(draft: PiSubmissionDraft, documentId: string | undefined, requestId: string): PiTurnPayload {
  if (!draft.clips.length) throw new Error(t("ink.pi.submitNeedClip"));
  if (!documentId || draft.clips.some(clip => clip.document_id !== documentId)) throw new Error(t("ink.pi.submitOtherDoc"));
  const head = Math.max(...draft.clips.map(clip => clip.captured_head_seq));
  if (draft.save_as_receipt && draft.clips.some(clip => clip.captured_head_seq !== head)) {
    throw new Error(t("ink.pi.mixedHeads"));
  }
  return {
    request_id: requestId,
    captured_head_seq: head,
    posture: draft.posture,
    thread_mode: draft.thread_mode,
    clips: draft.clips.map(clip => {
      const label = normalizeClipLabel(clip.label);
      return {
        page_id: clip.page_id,
        stroke_ids: [...clip.stroke_ids],
        ...(label ? { label } : {}),
        ...(clip.captured_head_seq !== head ? { captured_head_seq: clip.captured_head_seq } : {}),
      };
    }),
    note: draft.user_note,
    ...(draft.save_as_receipt ? { save_as_receipt: true } : {}),
  };
}

/** Dock feedback line for a server state. */
export function piTurnStateMessage(status: PiTurnStatus): string {
  switch (status.state) {
    case "running": return t("ink.pi.submitRunning");
    case "completed": return t("ink.pi.submitDone");
    case "cancelled": return t("ink.pi.submitCancelled");
    case "interrupted": return t("ink.pi.submitInterrupted");
    case "unknown": return t("ink.pi.submitUnknown");
    default: return status.message || t("ink.pi.submitFailed");
  }
}

export interface PiPostureSpec {
  readonly id: PiAlignmentPosture;
  readonly labelKey: MessageKey;
  readonly descKey: MessageKey;
}

export const PI_POSTURES: readonly PiPostureSpec[] = [
  { id: "feynman_align", labelKey: "ink.pi.posture.feynman_align", descKey: "ink.pi.posture.feynman_align.desc" },
  { id: "audit_gaps", labelKey: "ink.pi.posture.audit_gaps", descKey: "ink.pi.posture.audit_gaps.desc" },
  { id: "stuck_diagnose", labelKey: "ink.pi.posture.stuck_diagnose", descKey: "ink.pi.posture.stuck_diagnose.desc" },
  { id: "compare_routes", labelKey: "ink.pi.posture.compare_routes", descKey: "ink.pi.posture.compare_routes.desc" },
];

export const PAD_CLIPS_KEY = "mathscape:ink-pad-clips";
export const DESKTOP_CLIPS_KEY = "mathscape:ink-desktop-clips";
export const MAX_INK_CLIPS = 12;
export const MAX_CLIP_LABEL_LEN = 60;

export function isPiPosture(value: unknown): value is PiAlignmentPosture {
  return typeof value === "string" && PI_POSTURES.some(p => p.id === value);
}

export function isPiThreadMode(value: unknown): value is PiThreadMode {
  return value === "continue" || value === "new";
}

export function postureLabel(posture: PiAlignmentPosture): string {
  const spec = PI_POSTURES.find(item => item.id === posture) ?? PI_POSTURES[0];
  return t(spec.labelKey);
}

export function threadModeLabel(mode: PiThreadMode): string {
  return t(mode === "new" ? "ink.pi.thread.new" : "ink.pi.thread.continue");
}

export function normalizeClipLabel(raw: string): string {
  const cleaned = raw.replace(/[\x00-\x1f\x7f]/g, " ").trim();
  return [...cleaned].slice(0, MAX_CLIP_LABEL_LEN).join("");
}

export function computeStrokeBbox(strokes: readonly InkStroke[]): InkClipBbox | undefined {
  let minX = Number.POSITIVE_INFINITY;
  let minY = Number.POSITIVE_INFINITY;
  let maxX = Number.NEGATIVE_INFINITY;
  let maxY = Number.NEGATIVE_INFINITY;
  let found = false;
  for (const stroke of strokes) {
    if (!stroke.points.length) continue;
    const pad = Math.max(2, stroke.brush.width / 2);
    for (const point of stroke.points) {
      found = true;
      if (point.x - pad < minX) minX = point.x - pad;
      if (point.y - pad < minY) minY = point.y - pad;
      if (point.x + pad > maxX) maxX = point.x + pad;
      if (point.y + pad > maxY) maxY = point.y + pad;
    }
  }
  if (!found) return undefined;
  return {
    x: minX,
    y: minY,
    width: Math.max(1, maxX - minX),
    height: Math.max(1, maxY - minY),
  };
}

export function extractStrokeColors(strokes: readonly InkStroke[]): string[] {
  const seen = new Set<string>();
  const colors: string[] = [];
  for (const stroke of strokes) {
    const normalized = normalizeInkColor(stroke.brush.color);
    if (normalized && !seen.has(normalized)) {
      seen.add(normalized);
      colors.push(normalized);
    }
  }
  return colors;
}

/**
 * Renders a crisp cropped PNG preview of the selected strokes on warm paper.
 * Gracefully returns `undefined` in headless/Node environments without a 2D canvas.
 */
export function renderInkClipThumbnail(
  strokes: readonly InkStroke[],
  bbox: InkClipBbox,
  maxWidth = 184,
  maxHeight = 96,
  paper = lightPaper,
): string | undefined {
  if (typeof document === "undefined" || !strokes.length) return undefined;
  try {
    const canvas = document.createElement("canvas");
    const dpr = 2;
    const cssWidth = Math.max(64, maxWidth);
    const cssHeight = Math.max(40, maxHeight);
    canvas.width = Math.round(cssWidth * dpr);
    canvas.height = Math.round(cssHeight * dpr);
    const ctx = canvas.getContext("2d");
    if (!ctx) return undefined;

    ctx.scale(dpr, dpr);
    ctx.fillStyle = paperColor(paper);
    ctx.fillRect(0, 0, cssWidth, cssHeight);

    const pad = 8;
    const availW = Math.max(8, cssWidth - pad * 2);
    const availH = Math.max(8, cssHeight - pad * 2);
    const scale = Math.min(availW / bbox.width, availH / bbox.height, 2.2);
    const drawnW = bbox.width * scale;
    const drawnH = bbox.height * scale;
    const tx = (cssWidth - drawnW) / 2 - bbox.x * scale;
    const ty = (cssHeight - drawnH) / 2 - bbox.y * scale;

    ctx.save();
    ctx.translate(tx, ty);
    ctx.scale(scale, scale);
    if (paper.layout) paintPaper(ctx, paper, {
      x:-tx/scale, y:-ty/scale, width:cssWidth/scale, height:cssHeight/scale,
    }, scale);
    for (const stroke of strokes) {
      drawInkStroke(ctx, stroke, true, paper);
    }
    ctx.restore();
    return canvas.toDataURL("image/png");
  } catch {
    return undefined;
  }
}

export interface BuildInkClipParams {
  paper?: InkPaper;
  documentId: string;
  documentTitle: string;
  pageId: string;
  pageIndex: number;
  capturedHeadSeq: number;
  strokes: readonly InkStroke[];
  label?: string;
  defaultIndex?: number;
  thumbnailDataUrl?: string;
}

export function buildInkClip(params: BuildInkClipParams): InkClip | undefined {
  const bbox = computeStrokeBbox(params.strokes);
  if (!bbox) return undefined;
  const label = normalizeClipLabel(params.label ?? "") || t("ink.pi.clipDefaultLabel", { index: params.defaultIndex ?? 1 });
  const thumbnail = params.thumbnailDataUrl !== undefined
    ? params.thumbnailDataUrl
    : renderInkClipThumbnail(params.strokes, bbox, undefined, undefined, params.paper);
  return {
    clip_id: inkId(),
    document_id: params.documentId,
    document_title: params.documentTitle,
    page_id: params.pageId,
    page_index: Math.max(1, Math.trunc(params.pageIndex)),
    stroke_ids: params.strokes.map(stroke => stroke.id),
    captured_head_seq: Math.max(0, Math.trunc(params.capturedHeadSeq)),
    bbox,
    colors: extractStrokeColors(params.strokes),
    ...(thumbnail ? { thumbnail_data_url: thumbnail } : {}),
    label,
    checked: true,
    created_at: new Date().toISOString(),
  };
}

function dedupeSignature(clip: Pick<InkClip, "document_id" | "page_id" | "captured_head_seq" | "stroke_ids">): string {
  return `${clip.document_id}|${clip.page_id}|${clip.captured_head_seq}|${[...clip.stroke_ids].sort().join(",")}`;
}

function parseStoredClip(raw: unknown): InkClip | undefined {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return undefined;
  const item = raw as Record<string, unknown>;
  if (
    typeof item.clip_id !== "string" || !item.clip_id ||
    typeof item.document_id !== "string" || !item.document_id ||
    typeof item.page_id !== "string" || !item.page_id ||
    !Array.isArray(item.stroke_ids) || !item.stroke_ids.length ||
    item.stroke_ids.some(id => typeof id !== "string" || !id) ||
    typeof item.captured_head_seq !== "number" || !Number.isFinite(item.captured_head_seq) ||
    !item.bbox || typeof item.bbox !== "object"
  ) {
    return undefined;
  }
  const bbox = item.bbox as Record<string, unknown>;
  if (
    typeof bbox.x !== "number" || typeof bbox.y !== "number" ||
    typeof bbox.width !== "number" || typeof bbox.height !== "number" ||
    !Number.isFinite(bbox.x) || !Number.isFinite(bbox.y) ||
    !Number.isFinite(bbox.width) || !Number.isFinite(bbox.height)
  ) {
    return undefined;
  }
  const colors = Array.isArray(item.colors)
    ? item.colors.map(normalizeInkColor).filter((c): c is string => Boolean(c))
    : [];
  const label = typeof item.label === "string" ? normalizeClipLabel(item.label) : "";
  const thumbnail = typeof item.thumbnail_data_url === "string" && item.thumbnail_data_url.startsWith("data:image/")
    ? item.thumbnail_data_url
    : undefined;
  const lastSentAt = typeof item.last_sent_at === "string" && item.last_sent_at.trim()
    ? item.last_sent_at
    : undefined;
  const sentCount = typeof item.sent_count === "number" && Number.isFinite(item.sent_count) && item.sent_count >= 1
    ? Math.trunc(item.sent_count)
    : lastSentAt ? 1 : undefined;
  return {
    clip_id: item.clip_id,
    document_id: item.document_id,
    document_title: typeof item.document_title === "string" ? item.document_title : "",
    page_id: item.page_id,
    page_index: typeof item.page_index === "number" && Number.isFinite(item.page_index) ? Math.max(1, Math.trunc(item.page_index)) : 1,
    stroke_ids: [...(item.stroke_ids as string[])],
    captured_head_seq: Math.max(0, Math.trunc(item.captured_head_seq)),
    bbox: { x: bbox.x, y: bbox.y, width: Math.max(1, bbox.width), height: Math.max(1, bbox.height) },
    colors,
    ...(thumbnail ? { thumbnail_data_url: thumbnail } : {}),
    label: label || t("ink.pi.clipDefaultLabel", { index: 1 }),
    checked: typeof item.checked === "boolean" ? item.checked : true,
    created_at: typeof item.created_at === "string" ? item.created_at : new Date().toISOString(),
    ...(lastSentAt ? { last_sent_at: lastSentAt } : {}),
    ...(sentCount ? { sent_count: sentCount } : {}),
  };
}

type SharedClip = Pick<InkClip, "clip_id" | "page_id" | "stroke_ids" | "label" | "captured_head_seq" | "created_at" | "sent_count" | "last_sent_at">;
type ClipEdit =
  | { kind: "add"; clip: SharedClip }
  | { kind: "rename"; clip_id: string; label: string }
  | { kind: "remove"; ids: string[] }
  | { kind: "sent"; ids: string[]; at: string };
interface PendingEdit { request_id: string; edit: ClipEdit }
export interface ClipTraySnapshot { revision: number; clips: SharedClip[] }
export interface ClipSyncRequest { request_id: string; known?: number; edit?: ClipEdit }
export type ClipExchange = (request: ClipSyncRequest) => Promise<ClipTraySnapshot | null>;

function addReference(clip: InkClip): ClipEdit {
  const { clip_id, page_id, stroke_ids, label, captured_head_seq, created_at } = clip;
  return { kind: "add", clip: { clip_id, page_id, stroke_ids, label, captured_head_seq, created_at } };
}

function fromHistory(doc: InkDocument, ref: SharedClip, existing?: InkClip): InkClip | undefined {
  let preview = existing;
  if (!preview?.thumbnail_data_url || dedupeSignature(preview) !== dedupeSignature({ ...ref, document_id: doc.document_id })) {
    const prefix = { ...doc, operations: doc.operations.slice(0, ref.captured_head_seq) };
    const ids = new Set(ref.stroke_ids);
    const strokes = projectInk(prefix).visible.filter(s => s.page_id === ref.page_id && ids.has(s.id));
    if (strokes.length !== ids.size) return undefined;
    preview = buildInkClip({
      documentId: doc.document_id, documentTitle: doc.title,
      pageId: ref.page_id, pageIndex: doc.pages.findIndex(page => page.id === ref.page_id) + 1,
      paper: paperOf(prefix), capturedHeadSeq: ref.captured_head_seq, strokes, label: ref.label,
    });
  }
  if (!preview) return undefined;
  return { ...preview, ...ref, checked: existing?.checked ?? !ref.last_sent_at };
}

export class InkClipTrayStore {
  private scope = "";
  private pending: PendingEdit[] = [];
  private revision?: number;
  private syncing = false;
  private wake?: () => void;
  private composing?: () => boolean;
  private volatile = false;

  /** Acknowledgements and optimistic edits are persisted together per document. */
  bind(doc: InkDocument, workspace: string, wake: () => void, composing?: () => boolean): void {
    const scope = JSON.stringify([workspace, doc.document_id]);
    this.wake = wake;
    this.composing = composing;
    if (scope === this.scope) return;
    this.scope = scope;
    this.revision = undefined;
    this.pending = [];
    this.clips = [];
    this.serial = 0;
    this.load(doc);
    this.notify();
  }

  private enqueue(edit: ClipEdit, requestId = inkId()): void {
    if (this.scope) this.pending.push({ request_id: requestId, edit });
  }

  syncStatus(): string {
    if (!this.pending.length) return "";
    return t(this.volatile ? "ink.pi.clipVolatile" : "ink.pi.clipPending");
  }

  async sync(doc: InkDocument, saved: number, exchange: ClipExchange, revision?: number): Promise<void> {
    if (this.syncing || !this.scope) return;
    if (!this.pending.length && revision !== undefined && revision === this.revision) return;
    const scope = this.scope;
    const queue = this.pending;
    this.syncing = true;
    try {
      // Publish in order. Only apply the final snapshot, so a late reply can
      // never undo an edit made while a previous request was in flight.
      do {
        const next = this.pending[0];
        if (next?.edit.kind === "add" && next.edit.clip.captured_head_seq > saved) return;
        const reply = await exchange(next ?? { request_id: inkId(), known: this.revision });
        if (scope !== this.scope || queue !== this.pending || !reply) return;
        if (next && this.pending[0] === next) this.pending.shift();
        if (this.pending.length) {
          this.persist();
          continue;
        }
        // A mirror response may contain only the first batch of ink operations.
        if (reply.clips.some(ref => ref.captured_head_seq > doc.operations.length)) {
          this.revision = undefined;
          this.persist();
          return;
        }
        const composing = this.composing?.();
        const restored = reply.clips.map(ref => {
          const existing = this.clips.find(c => c.clip_id === ref.clip_id);
          const clip = fromHistory(doc, ref, existing);
          if (clip && !existing && composing) clip.checked = false;
          return clip;
        });
        if (restored.some(clip => !clip)) throw new Error(t("ink.pi.clipSyncError"));
        this.clips = restored.filter((clip): clip is InkClip => !!clip);
        this.serial = Math.max(this.serial, this.clips.length);
        this.revision = reply.revision;
        this.persist();
        this.notify();
      } while (this.pending.length);
    } finally {
      this.syncing = false;
    }
  }

  private get key(): string { return this.scope ? this.storageKey + ":" + this.scope : this.storageKey; }

  private clips: InkClip[] = [];
  private serial = 0;
  private readonly listeners = new Set<() => void>();

  constructor(
    private readonly storageKey: string,
    private readonly storage: Pick<Storage, "getItem" | "setItem"> | undefined = safeLocalStorage(),
  ) {
    this.load();
  }

  all(): InkClip[] {
    return this.clips.map(clip => ({ ...clip, stroke_ids: [...clip.stroke_ids], colors: [...clip.colors], bbox: { ...clip.bbox } }));
  }

  checked(): InkClip[] {
    return this.all().filter(clip => clip.checked);
  }

  count(): number {
    return this.clips.length;
  }

  checkedCount(): number {
    return this.clips.reduce((acc, clip) => acc + (clip.checked ? 1 : 0), 0);
  }

  sentCount(): number {
    return this.clips.reduce((acc, clip) => acc + (clip.last_sent_at ? 1 : 0), 0);
  }

  nextIndex(): number {
    return Math.max(this.serial, this.clips.length) + 1;
  }

  add(clip: InkClip): { clip: InkClip; duplicate: boolean } {
    const signature = dedupeSignature(clip);
    const existing = this.clips.find(item => dedupeSignature(item) === signature);
    if (existing) {
      existing.bbox = { ...clip.bbox };
      existing.colors = [...clip.colors];
      existing.document_title = clip.document_title;
      existing.page_index = clip.page_index;
      if (clip.thumbnail_data_url) existing.thumbnail_data_url = clip.thumbnail_data_url;
      existing.checked = true;
      this.persist();
      this.notify();
      return { clip: { ...existing }, duplicate: true };
    }
    this.serial = Math.max(this.serial, this.clips.length) + 1;
    const stored: InkClip = {
      ...clip,
      stroke_ids: [...clip.stroke_ids],
      colors: [...clip.colors],
      bbox: { ...clip.bbox },
    };
    this.clips.push(stored);
    this.enqueue(addReference(stored));
    while (this.clips.length > MAX_INK_CLIPS) {
      // Evict oldest already-sent & unchecked clips first so active unsent drafts stay safe.
      const evictIndex = this.pickEvictionIndex();
      this.clips.splice(evictIndex, 1);
    }
    this.persist();
    this.notify();
    return { clip: { ...stored }, duplicate: false };
  }

  /**
   * Marks submitted clips as sent and automatically unchecks them so they
   * remain available as reusable bookmarks without being resent accidentally.
   */
  markSent(clipIds: readonly string[], sentAt = new Date().toISOString(), requestId?: string): number {
    if (!clipIds.length) return 0;
    const ids = new Set(clipIds);
    let updated = 0;
    for (const clip of this.clips) {
      if (!ids.has(clip.clip_id)) continue;
      clip.last_sent_at = sentAt;
      clip.sent_count = (clip.sent_count ?? 0) + 1;
      clip.checked = false;
      updated++;
    }
    if (!updated) return 0;
    this.enqueue({ kind: "sent", ids: [...ids], at: sentAt }, requestId);
    this.persist();
    this.notify();
    return updated;
  }

  /** Removes only clips that have already been sent, preserving unsent drafts. */
  clearSent(): number {
    const ids = this.clips.filter(clip => clip.last_sent_at).map(clip => clip.clip_id);
    const before = this.clips.length;
    this.clips = this.clips.filter(clip => !clip.last_sent_at);
    const removed = before - this.clips.length;
    if (!removed) return 0;
    this.enqueue({ kind: "remove", ids });
    this.persist();
    this.notify();
    return removed;
  }

  remove(clipId: string): boolean {
    const index = this.clips.findIndex(item => item.clip_id === clipId);
    if (index < 0) return false;
    this.clips.splice(index, 1);
    this.enqueue({ kind: "remove", ids: [clipId] });
    this.persist();
    this.notify();
    return true;
  }

  rename(clipId: string, label: string): boolean {
    const target = this.clips.find(item => item.clip_id === clipId);
    if (!target) return false;
    const next = normalizeClipLabel(label);
    if (!next || next === target.label) return false;
    target.label = next;
    this.enqueue({ kind: "rename", clip_id: clipId, label: next });
    this.persist();
    this.notify();
    return true;
  }

  setChecked(clipId: string, checked: boolean): boolean {
    const target = this.clips.find(item => item.clip_id === clipId);
    if (!target || target.checked === checked) return false;
    target.checked = checked;
    this.persist();
    this.notify();
    return true;
  }

  clear(): void {
    if (!this.clips.length) return;
    this.enqueue({ kind: "remove", ids: this.clips.map(clip => clip.clip_id) });
    this.clips = [];
    this.persist();
    this.notify();
  }

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  }

  private pickEvictionIndex(): number {
    // Only consider clips earlier than the newly pushed tail clip.
    const limit = Math.max(1, this.clips.length - 1);
    const predicates: Array<(clip: InkClip) => boolean> = [
      clip => Boolean(clip.last_sent_at) && !clip.checked,
      clip => Boolean(clip.last_sent_at),
      clip => !clip.checked,
    ];
    for (const match of predicates) {
      for (let i = 0; i < limit; i++) {
        if (match(this.clips[i])) return i;
      }
    }
    return 0;
  }

  private notify(): void {
    for (const listener of this.listeners) listener();
    if (this.pending.length) this.wake?.();
  }

  private load(doc?: InkDocument): void {
    if (!this.storage) return;
    try {
      const raw = this.storage.getItem(this.key);
      if (!raw) {
        if (doc) {
          const legacy = new InkClipTrayStore(this.storageKey, this.storage);
          // Never publish a legacy entry from another copy of the manuscript
          // unless its page and strokes resolve in this exact history.
          for (const clip of legacy.all()) {
            if (clip.document_id !== doc.document_id || clip.captured_head_seq > doc.operations.length ||
                clip.stroke_ids.length > 5000 || !fromHistory(doc, clip)) continue;
            this.clips.push(clip);
            this.pending.push({ request_id: "import-" + clip.clip_id, edit: addReference(clip) });
            if (clip.last_sent_at) this.pending.push({
              request_id: "import-sent-" + clip.clip_id,
              edit: { kind: "sent", ids: [clip.clip_id], at: clip.last_sent_at },
            });
          }
          this.serial = this.clips.length;
          this.persist();
        }
        return;
      }
      const value = JSON.parse(raw);
      const parsed = this.scope ? value.clips : value;
      if (this.scope && Array.isArray(value.pending)) this.pending = value.pending;
      if (!Array.isArray(parsed)) return;
      this.clips = parsed
        .map(parseStoredClip)
        .filter((clip): clip is InkClip => Boolean(clip))
        .slice(-MAX_INK_CLIPS);
      this.serial = this.clips.length;
    } catch {
      this.clips = [];
    }
  }

  private persist(): void {
    this.volatile = !this.storage;
    if (!this.storage) return;
    const encode = (clips: unknown[]) => JSON.stringify(this.scope ? { clips, pending: this.pending } : clips);
    try {
      this.storage.setItem(this.key, encode(this.clips));
    } catch {
      // Fallback when thumbnails exceed localStorage quota: persist clip metadata without previews.
      try {
        const compact = this.clips.map(({ thumbnail_data_url: _omit, ...rest }) => rest);
        this.storage.setItem(this.key, encode(compact));
      } catch {
        this.volatile = true;
      }
    }
  }
}

function safeLocalStorage(): Pick<Storage, "getItem" | "setItem"> | undefined {
  try {
    return globalThis.localStorage;
  } catch {
    return undefined;
  }
}
