import { PageIndex, boxOf } from "./spatial";
import { paintPaper, type WorldRect } from "./paper-render";
import type { ExportOptions } from "./paper-picker";
import { isInfinite } from "./model";
import { PastePlacement, type InkClipboard } from "./clipboard";
import { paperOf, displayColor, paperColor, lightPaper, type InkPaper } from "./paper";
import { getStroke } from "perfect-freehand";
import { inkId, MAX_INK_POINTS, projectInk, type InkBrush, type InkDocument, type InkPage, type InkPoint, type InkProjection, type InkStroke, type InkTransform } from "./model";
import { cornerDirections, cornerScale } from "./transform-math";
import { t } from "../i18n/core";
import { lassoSelects, selectionBox, type SelectionShape } from "./lasso";

export type ClipArea = "selection" | "page" | "viewport";
export type InkTool = "pen" | "erase" | "partial_erase" | "select";
export interface InkCanvasOptions {
  document: () => InkDocument;
  page: () => InkPage;
  segmentId: () => string;
  clipboard?: InkClipboard;
  writable?: () => boolean;
  onPaste?: (strokes: InkStroke[]) => void;
  brush: () => InkBrush;
  tool: () => InkTool;
  fingerWriting: () => boolean;
  readOnly?: boolean;
  refitOnResize?: boolean;
  /** Hand tool (button or held Space): primary drag pans the view and never edits strokes. */
  pan?: () => boolean;
  externalPreview?: () => InkStroke | undefined;
  onPreview?: (stroke: InkStroke | undefined) => void;
  onStroke: (stroke: InkStroke) => void;
  onErase: (ids: string[]) => void;
  onPartialErase: (sourceStrokeId: string, fragments: InkStroke[]) => void;
  onTransform: (strokeIds: string[], matrix: InkTransform) => void;
  selectionShape?: () => SelectionShape;
  onCollect?: () => boolean;
  onBandStart?: (active: boolean) => void;
  onSelection: (strokeIds: string[]) => void;
  fitButton?: HTMLElement;
  onViewportChange?: () => void;
  onGestureChange?: (active: boolean) => void;
  onSelectionDragMove?: (clientX: number, clientY: number) => boolean;
  onSelectionDragDrop?: (strokeIds: string[], clientX: number, clientY: number) => boolean;
  onSelectionDragCancel?: () => void;
  /** Optional Batch 4B underlay compositor drawn between paper and strokes during PNG export. */
  drawUnderlay?: (ctx: CanvasRenderingContext2D, box: WorldRect, paper: InkPaper) => void;
  onMessage: (message: string) => void;
  onMetrics: (metrics: CanvasMetrics) => void;
}
export interface CanvasMetrics {
  pointerEvents: number;
  coalescedSamples: number;
  cancelled: number;
  lastPointer: string;
  frameMs: number;
  activePoints: number;
  candidateStrokes?: number;
  previewStrokes?: number;
  /** M4: strokes the lasso in progress would select on release. */
  lassoPreview?: number;
}

const paths = new WeakMap<InkStroke, Path2D>();
export function drawInkStroke(ctx: CanvasRenderingContext2D, stroke: InkStroke, complete = true, paper = lightPaper): void {
  const cached = complete ? paths.get(stroke) : undefined;
  if (cached) {
    ctx.fillStyle = displayColor(stroke.brush.color, paper);
    ctx.fill(cached);
    return;
  }
  const outline = getStroke(stroke.points.map(p => [p.x, p.y, p.pressure ?? 0.5]), {
    size: stroke.brush.width,
    thinning: stroke.brush.thinning,
    smoothing: stroke.brush.smoothing,
    streamline: stroke.brush.streamline,
    simulatePressure: false,
    last: complete,
  });
  if (!outline.length) return;
  const path = new Path2D();
  path.moveTo(outline[0][0], outline[0][1]);
  for (let i = 1; i < outline.length; i++) path.lineTo(outline[i][0], outline[i][1]);
  path.closePath();
  ctx.fillStyle = displayColor(stroke.brush.color, paper);
  ctx.fill(path);
  if (complete) paths.set(stroke, path);
}

type Point = { x: number; y: number };
type Bounds = { minX: number; minY: number; maxX: number; maxY: number };
type TransformHandle = "move" | "nw" | "ne" | "sw" | "se" | "rotate";
type TransformState = { mode: "drag" | "scale" | "rotate"; handle: TransformHandle; start: Point; bounds: Bounds; matrix: InkTransform };
type InteractionTarget = "canvas" | TransformHandle;
/** M4 pre-selection halo colour (selection teal, translucent). */
export const LASSO_HALO = "rgba(44, 137, 118, 0.42)";
const identity: InkTransform = { a: 1, b: 0, c: 0, d: 1, e: 0, f: 0 };
const distance = (a: Point, b: Point) => Math.hypot(a.x - b.x, a.y - b.y);
const sameMatrix = (a: InkTransform, b: InkTransform) => a.a === b.a && a.b === b.b && a.c === b.c && a.d === b.d && a.e === b.e && a.f === b.f;
const apply = (m: InkTransform, p: Point): Point => ({ x: m.a * p.x + m.c * p.y + m.e, y: m.b * p.x + m.d * p.y + m.f });
const pointSegmentDistance = (p: Point, a: Point, b: Point) => {
  const dx = b.x - a.x, dy = b.y - a.y;
  const t = Math.max(0, Math.min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / (dx * dx + dy * dy || 1)));
  return Math.hypot(p.x - a.x - t * dx, p.y - a.y - t * dy);
};
function boundsFor(strokes: InkStroke[]): Bounds | undefined {
  let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
  for (const stroke of strokes) for (const { x, y } of stroke.points) {
    minX = Math.min(minX, x); minY = Math.min(minY, y);
    maxX = Math.max(maxX, x); maxY = Math.max(maxY, y);
  }
  return Number.isFinite(minX) ? { minX, minY, maxX, maxY } : undefined;
}
function strokeBounds(stroke: InkStroke): Bounds | undefined {
  const bounds = boundsFor([stroke]);
  if (!bounds) return undefined;
  const pad = stroke.brush.width / 2;
  return { minX: bounds.minX - pad, minY: bounds.minY - pad, maxX: bounds.maxX + pad, maxY: bounds.maxY + pad };
}
function transformedStroke(stroke: InkStroke, matrix: InkTransform): InkStroke {
  return { ...stroke, points: stroke.points.map(point => ({ ...point, ...apply(matrix, point) })) };
}
function transformedBounds(strokes: InkStroke[], matrix: InkTransform): Bounds | undefined {
  return boundsFor(strokes.map(stroke => transformedStroke(stroke, matrix)));
}
export class InkCanvas {
  private scale = 1;
  private offset = { x: 0, y: 0 };
  private width = 1;
  private height = 1;
  private dpr = 1;
  private paste?: PastePlacement;
  private hold?: { timer: number; id: number; origin: Point };
  private active: InkStroke | undefined;
  private activePointer: number | undefined;
  private erasePath: Point[] = [];
  private eraserPoint: Point | undefined;
  private wholeErase = new Set<string>();
  private selected = new Set<string>();
  private bandStart?: { page: string; y: number };
  private lasso: Point[] = [];
  /** M4: ids the current lasso would select (live pre-selection highlight). */
  private lassoPreview = new Set<string>();
  private lassoDirty = false;
  private readonly halos = new WeakMap<InkStroke, { scale: number; halo: InkStroke }>();
  private transform: TransformState | undefined;
  private dragOverDropTarget = false;
  private lastDragClient: Point | undefined;
  private partialPreview = new Map<string, InkStroke[]>();
  private touches = new Map<number, Point>();
  private navigation: { id: number; x: number; y: number } | undefined;
  /** True until the user pans/zooms after a fit; a fitted view refits on resize. */
  private fitted = false;
  private sized = false;
  private hoverTarget: InteractionTarget = "canvas";
  private activeTarget: InteractionTarget = "canvas";
  private frame = 0;
  private committedPoints = 0;
  private cachedDocument: InkDocument | undefined;
  private cachedOperationCount = -1;
  private cachedPageId = "";
  private cachedProjection: InkProjection | undefined;
  private spatialIndex: PageIndex | undefined;
  private metrics: CanvasMetrics = { pointerEvents: 0, coalescedSamples: 0, cancelled: 0, lastPointer: "—", frameMs: 0, activePoints: 0, candidateStrokes: 0, previewStrokes: 0, lassoPreview: 0 };
  private readonly paperCanvas = document.createElement("canvas");
  private readonly settledCanvas = document.createElement("canvas");
  private readonly previewCanvas = document.createElement("canvas");
  private readonly input = document.createElement("canvas");
  private readonly observer: ResizeObserver;
  private readonly blur = () => {
    this.stopHold();
    if (this.active) this.finish("interrupted");
    else this.cancelTransientInteraction();
  };
  private readonly visibility = () => { if (document.hidden) this.blur(); };

  constructor(private readonly host: HTMLElement, private readonly options: InkCanvasOptions) {
    this.paperCanvas.className = "ink-canvas ink-paper";
    this.settledCanvas.className = "ink-canvas ink-settled";
    this.previewCanvas.className = "ink-canvas ink-preview";
    this.input.className = "ink-canvas ink-input";
    this.input.setAttribute("aria-label", "手写画板");
    this.input.dataset.cursor = "crosshair";
    host.append(this.paperCanvas, this.settledCanvas, this.previewCanvas, this.input);
    this.input.addEventListener("pointerdown", e => this.down(e));
    this.input.addEventListener("pointermove", e => this.move(e));
    this.input.addEventListener("pointerup", e => this.up(e, "completed"));
    this.input.addEventListener("pointercancel", e => this.up(e, "cancelled"));
    this.input.addEventListener("lostpointercapture", e => {
      if (this.activePointer === e.pointerId) {
        if (this.active) this.finish("interrupted");
        else this.cancelTransientInteraction();
      }
      this.paste?.up(e.pointerId);
      this.stopHold(e.pointerId);
      this.touches.delete(e.pointerId);
      if (this.navigation?.id === e.pointerId) { this.navigation = undefined; this.setCursor(this.hoverTarget); }
    });
    this.input.addEventListener("contextmenu", e => {
      e.preventDefault();
      this.startPaste(this.world(this.local(e.clientX, e.clientY)));
    });
    this.input.addEventListener("wheel", e => {
      e.preventDefault();
      if (this.activePointer !== undefined) return;
      // Ctrl/Cmd+wheel (and trackpad pinch, which reports ctrlKey) zooms; a plain
      // wheel or two-finger trackpad scroll pans, matching the PDF reader.
      const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? this.height : 1;
      if (e.ctrlKey || e.metaKey) { this.zoom(Math.exp(-Math.max(-100, Math.min(100, e.deltaY * unit)) * 0.004), this.local(e.clientX, e.clientY)); return; }
      const dx = e.shiftKey && !e.deltaX ? e.deltaY : e.deltaX, dy = e.shiftKey && !e.deltaX ? 0 : e.deltaY;
      this.panBy(-dx * unit, -dy * unit);
    }, { passive: false });
    window.addEventListener("blur", this.blur);
    window.addEventListener("pagehide", this.persistView);
    document.addEventListener("visibilitychange", this.visibility);
    this.observer = new ResizeObserver(() => this.resized());
    this.observer.observe(host);
  }

  /**
   * Host size changed. A hidden host (0×0) keeps the last viewport. The first
   * real size fits the page; after that a still-fitted view refits, otherwise
   * the world point at the centre of the view stays at the centre (the old
   * code kept the pixel offset, so a shrinking host pushed the paper aside).
   */
  private resized(): void {
    const width = this.host.clientWidth, height = this.host.clientHeight;
    if (width <= 0 || height <= 0) return;
    const changed = this.width !== width || this.height !== height;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    if (!changed && dpr === this.dpr && this.sized) return;
    if (this.sized && changed && this.options.refitOnResize) this.resetTransientInteraction();
    const center = this.world({ x: this.width / 2, y: this.height / 2 });
    this.width = width;
    this.height = height;
    this.dpr = dpr;
    for (const canvas of [this.paperCanvas, this.settledCanvas, this.previewCanvas, this.input]) {
      canvas.width = Math.round(this.width * this.dpr);
      canvas.height = Math.round(this.height * this.dpr);
    }
    if (!this.sized || (!this.infinite && (this.options.refitOnResize || (this.fitted && this.activePointer === undefined)))) { this.sized = true; this.fit(); return; }
    // Never shift the mapping under a stroke in progress.
    if (this.activePointer !== undefined) { this.refresh(); return; }
    this.offset = { x: this.width / 2 - center.x * this.scale, y: this.height / 2 - center.y * this.scale };
    this.refresh();
  }
  /** Current view: scale and pixel offset of page coordinates inside the host. */
  viewport(): { scale: number; offsetX: number; offsetY: number; width: number; height: number; fitted: boolean } {
    return { scale: this.scale, offsetX: this.offset.x, offsetY: this.offset.y, width: this.width, height: this.height, fitted: this.fitted };
  }
  /** Converts viewport client coordinates into stable page world coordinates. */
  screenToWorld(clientX: number, clientY: number): { x: number; y: number } {
    return this.world(this.local(clientX, clientY));
  }
  /** Current projected paper configuration (dark/adapt/layout). */
  currentPaper(): InkPaper {
    return this.paper;
  }
  /** Pan the view only; never touches strokes or emits operations. */
  panBy(dx: number, dy: number): void {
    if (!dx && !dy) return;
    this.offset = { x: this.offset.x + dx, y: this.offset.y + dy };
    this.fitted = false;
    this.refresh();
  }
  /** Re-evaluate the cursor after a hand-tool change (e.g. Space pressed). */
  refreshCursor(): void { this.setCursor(this.hoverTarget); }
  private local(x: number, y: number): Point {
    const rect = this.input.getBoundingClientRect();
    return { x: x - rect.left, y: y - rect.top };
  }
  private world(point: Point): Point { return { x: (point.x - this.offset.x) / this.scale, y: (point.y - this.offset.y) / this.scale }; }
  projection(): InkProjection {
    const documentState = this.options.document();
    const page = this.options.page();
    // The writer appends to a single history. A pen-up only adds one stroke.
    // Rebuild for edits, history replay, document replacement or page switches.
    if (this.infinite && this.cachedProjection && this.cachedDocument === documentState &&
        this.cachedPageId === page.id && this.cachedOperationCount + 1 === documentState.operations.length) {
      const op = documentState.operations.at(-1);
      if (op?.kind === "stroke") {
        const projection = this.cachedProjection;
        projection.visible.push(op.stroke);
        projection.strokes.push(op.stroke);
        projection.pointCount += op.stroke.points.length;
        projection.undo.push(op.command_id);
        projection.redo.length = 0;
        if (op.stroke.page_id === page.id) this.spatialIndex?.append(op.stroke);
        this.cachedOperationCount++;
        return projection;
      }
    }
    if (!this.cachedProjection || this.cachedDocument !== documentState || this.cachedOperationCount !== documentState.operations.length || this.cachedPageId !== page.id) {
      this.cachedDocument = documentState;
      this.cachedOperationCount = documentState.operations.length;
      this.cachedPageId = page.id;
      this.cachedProjection = projectInk(documentState);
      this.paper = paperOf(documentState);
      this.infinite = isInfinite(documentState, page.id);
      this.host.dataset.infinite = String(this.infinite);
      const fit = this.options.fitButton;
      if (fit) {
        fit.dataset.sheetLabel ??= fit.textContent ?? "";
        fit.dataset.sheetTitle ??= fit.title;
        fit.textContent = this.infinite ? t("ink.layout.home") : fit.dataset.sheetLabel;
        fit.title = this.infinite ? t("ink.layout.home") : fit.dataset.sheetTitle;
      }
      this.spatialIndex = undefined;
    }
    return this.cachedProjection;
  }
  private visible(): InkStroke[] { return this.projection().visible.filter(stroke => stroke.page_id === this.options.page().id); }
  private selectedStrokes(): InkStroke[] {
    if (!this.selected.size) return [];
    const byId = this.index().byId;
    return [...this.selected].map(id => byId.get(id)).filter((stroke): stroke is InkStroke => Boolean(stroke));
  }
  setSelection(ids: string[]): void {
    if (ids.length) {
      const visible = this.index().byId;
      this.selected = new Set(ids.filter(id => visible.has(id)));
    } else this.selected.clear();
    this.options.onSelection([...this.selected]);
    this.schedule();
  }
  /** Number of selected strokes still visible on the current page. */
  selectionCount(): number { return this.selectedStrokes().length; }
  /** Ids of the current page selection, in selection order. */
  selectedIds(): string[] { return this.selectedStrokes().map(stroke => stroke.id); }
  /** Visible selected strokes in natural page order (for clip capture & thumbnails). */
  selectedStrokesSnapshot(): InkStroke[] {
    if (!this.selected.size) return [];
    return this.index().strokes.filter(stroke => this.selected.has(stroke.id));
  }
  /** Snapshot references only. Leave the editing selection and history intact. */
  clipStrokes(area: ClipArea): InkStroke[] {
    if (area === "selection") return this.selectedStrokesSnapshot();
    if (area === "page" && this.infinite) return [];
    if (area === "page") return this.visible();
    const viewport = selectionBox(this.world({ x: 0, y: 0 }), this.world({ x: this.width, y: this.height }));
    return this.viewportStrokes().filter(stroke => lassoSelects(stroke.points, viewport));
  }

  /** Bounding box of the current selection in host CSS pixels (including 10px frame padding). */
  selectionHostRect(): { left: number; top: number; right: number; bottom: number; width: number; height: number } | undefined {
    if (this.options.tool() !== "select" || !this.selected.size || this.transform || this.lasso.length) return undefined;
    const bounds = boundsFor(this.selectedStrokes());
    if (!bounds) return undefined;
    const pad = 10;
    const left = bounds.minX * this.scale + this.offset.x - pad;
    const top = bounds.minY * this.scale + this.offset.y - pad;
    const right = bounds.maxX * this.scale + this.offset.x + pad;
    const bottom = bounds.maxY * this.scale + this.offset.y + pad;
    if (this.infinite && (right < 0 || left > this.width || bottom < 0 || top > this.height)) return undefined;
    return { left, top, right, bottom, width: right - left, height: bottom - top };
  }
  private setActivePointer(id: number | undefined): void {
    const wasActive = this.activePointer !== undefined;
    const isActive = id !== undefined;
    this.activePointer = id;
    if (wasActive !== isActive) this.options.onGestureChange?.(isActive);
  }
  /**
   * N3.0: erase every selected stroke with one multi-stroke `erase` command,
   * so a single undo restores them. Returns false when nothing was erased.
   */
  deleteSelection(): boolean {
    if (this.options.readOnly || this.activePointer !== undefined) return false;
    const ids = this.selectedStrokes().map(stroke => stroke.id);
    if (!ids.length) return false;
    this.selected.clear();
    this.options.onSelection([]);
    this.options.onErase(ids);
    this.refresh();
    return true;
  }
  /** Clear only transient gesture state; the selected ids remain available when re-entering lasso mode. */
  private clearBand(): void {
    if (!this.bandStart) return;
    this.bandStart = undefined;
    this.options.onBandStart?.(false);
    this.schedule();
  }

  canCopy(): boolean {
    return this.options.tool() === "select" && !this.options.pan?.() && !this.gestureActive();
  }

  canPaste(): boolean {
    return !this.options.readOnly && !!this.options.onPaste && !!this.options.writable?.();
  }

  startPaste(center = this.world({ x: this.width / 2, y: this.height / 2 })): boolean {
    const strokes = this.options.clipboard?.contents;
    if (!strokes?.length || !this.canPaste() || this.gestureActive() || this.paste) return false;
    const bounds = boundsFor(strokes);
    if (!bounds) return false;
    this.stopHold();
    this.clearBand();
    try {
      this.paste = new PastePlacement(strokes, this.options.page(), bounds, center,
        () => this.confirmPaste(), () => this.cancelPaste(), this.infinite);
      this.setSelection([]);
      this.host.append(this.paste.bar);
      this.schedule();
    } catch (error) { this.options.onMessage(String(error)); }
    return true;
  }

  cancelPaste(): boolean {
    if (!this.paste) return false;
    this.paste.bar.remove();
    this.paste = undefined;
    this.schedule();
    return true;
  }

  private confirmPaste(): void {
    const placement = this.paste;
    this.cancelPaste();
    if (!placement || !this.canPaste() || placement.page.id !== this.options.page().id) return;
    try {
      const strokes = placement.materialize(this.options.document(), this.options.segmentId, this.projection().pointCount);
      this.options.onPaste?.(strokes);
      this.setSelection(strokes.map(s => s.id));
    } catch (error) { this.options.onMessage(String(error)); }
  }

  private stopHold(id?: number): void {
    if (!this.hold || (id !== undefined && id !== this.hold.id)) return;
    window.clearTimeout(this.hold.timer);
    this.hold = undefined;
  }

  resetTransientInteraction(): void {
    this.stopHold();
    this.cancelPaste();
    this.clearBand();
    if (this.active) this.finish("interrupted");
    else this.cancelTransientInteraction();
  }
  fit(): void {
    if (this.activePointer !== undefined) return;
    this.projection();
    if (this.infinite) this.frameBounds(boundsFor(this.visible()));
    else this.fitSheet(this.options.page());
    this.refresh();
  }
  private fitSheet(page: InkPage): void {
    this.scale = Math.max(0.05, Math.min((this.width - 32) / page.width, (this.height - 32) / page.height));
    this.offset = { x: (this.width - page.width * this.scale) / 2, y: (this.height - page.height * this.scale) / 2 };
    // Before the first real size the fit is provisional; resized() will fit again.
    this.fitted = true;
  }
  zoom(factor: number, center = { x: this.width / 2, y: this.height / 2 }): void {
    if (this.activePointer !== undefined) return;
    const world = this.world(center), next = Math.max(this.infinite ? 0.0001 : 0.05, Math.min(8, this.scale * factor));
    this.offset = { x: center.x - world.x * next, y: center.y - world.y * next };
    this.scale = next;
    this.fitted = false;
    this.refresh();
  }
  private setup(canvas: HTMLCanvasElement, clear: boolean): CanvasRenderingContext2D {
    const ctx = canvas.getContext("2d")!;
    if (clear) { ctx.setTransform(1, 0, 0, 1, 0, 0); ctx.clearRect(0, 0, canvas.width, canvas.height); }
    ctx.setTransform(this.dpr * this.scale, 0, 0, this.dpr * this.scale, this.offset.x * this.dpr, this.offset.y * this.dpr);
    return ctx;
  }
  private pageClip(ctx: CanvasRenderingContext2D, page: InkPage): void {
    ctx.save();
    if (this.infinite) return;
    ctx.beginPath();
    ctx.rect(0, 0, page.width, page.height);
    ctx.clip();
  }
  private paper = lightPaper;
  private infinite = false;
  private viewKey = "";
  private saveTimer?: number;
  private pendingView?: {key: string; value: string};
  private lastView = "";
  private persistView = () => {
    window.clearTimeout(this.saveTimer);
    if (!this.pendingView) return;
    const {key, value} = this.pendingView;
    this.pendingView = undefined;
    try { localStorage.setItem(key, value); } catch { /* optional device preference */ }
  };

  private worldView(): WorldRect {
    return { ...this.world({x:0,y:0}), width:this.width/this.scale, height:this.height/this.scale };
  }

  private viewportStrokes(): InkStroke[] {
    if (!this.infinite) return this.visible();
    const v = this.worldView();
    return this.index().query({ minX:v.x-80, minY:v.y-80, maxX:v.x+v.width+80, maxY:v.y+v.height+80 });
  }

  private frameBounds(bounds?: Bounds): void {
    const page = this.options.page();
    const b = bounds ?? {minX:0,minY:0,maxX:page.width,maxY:page.height};
    const w = Math.max(1, b.maxX - b.minX), h = Math.max(1, b.maxY - b.minY);
    this.scale = Math.max(0.0001, Math.min(1.5, (this.width-64)/w, (this.height-64)/h));
    this.offset = {x:(this.width - (b.minX+b.maxX)*this.scale)/2, y:(this.height - (b.minY+b.maxY)*this.scale)/2};
    this.fitted = false;
  }

  focusSelection(): void {
    if (!this.infinite || !this.sized || !this.selected.size) return;
    const bounds = this.boundsForSelection();
    if (bounds) { this.frameBounds(bounds); this.refresh(); }
  }

  private syncView(): void {
    if (!this.sized) return;
    const doc = this.options.document(), page = this.options.page();
    const key = this.infinite ? "mathscape:ink-view:" + JSON.stringify([doc.document_id,page.id]) : "";
    if (key !== this.viewKey) {
      this.persistView();
      this.viewKey = key;
      this.lastView = "";
      if (!key) {
        this.fitSheet(page);
        return;
      }
      this.frameBounds(boundsFor(this.selected.size ? this.selectedStrokes() : this.visible()));
      if (!this.options.readOnly) {
        try {
          const saved = JSON.parse(localStorage.getItem(key) ?? "null");
          if (saved && [saved.x,saved.y,saved.scale].every(Number.isFinite) &&
              Math.abs(saved.x) <= 1e6 && Math.abs(saved.y) <= 1e6 && saved.scale >= 0.0001 && saved.scale <= 8) {
            this.scale = saved.scale;
            this.offset = { x:this.width/2 - saved.x*this.scale, y:this.height/2 - saved.y*this.scale };
          }
        } catch { /* Ignore invalid or unavailable storage. */ }
      }
    }
    if (!key) return;
    const center = this.world({x:this.width/2,y:this.height/2});
    const x = Math.max(-1e6, Math.min(1e6,center.x)), y = Math.max(-1e6, Math.min(1e6,center.y));
    if (x !== center.x || y !== center.y) this.offset = {x:this.width/2-x*this.scale,y:this.height/2-y*this.scale};
    if (this.options.readOnly) return;
    const value = JSON.stringify({x,y,scale:this.scale});
    if (value === this.lastView) return;
    this.lastView = value;
    this.pendingView = {key,value};
    window.clearTimeout(this.saveTimer);
    this.saveTimer = window.setTimeout(this.persistView, 180);
  }

  refresh(): void {
    this.projection();
    this.syncView();
    if (this.paste && (!this.canPaste() || this.paste.page.id !== this.options.page().id)) this.cancelPaste();
    const page = this.options.page();
    const visible = this.viewportStrokes();
    const paperCtx = this.setup(this.paperCanvas, true);
    const area = this.infinite ? this.worldView() : { x:0, y:0, width:page.width, height:page.height };
    paintPaper(paperCtx, this.paper, area, this.scale);
    paperCtx.restore();

    const settled = this.setup(this.settledCanvas, true);
    this.pageClip(settled, page);
    const selected = this.transform && !this.dragOverDropTarget ? this.selected : new Set<string>();
    for (const stroke of visible) {
      if (this.wholeErase.has(stroke.id) || this.partialPreview.has(stroke.id) || selected.has(stroke.id)) continue;
      drawInkStroke(settled, stroke, true, this.paper);
    }
    settled.restore();

    this.drawPreviewLayer(page, visible);
    this.committedPoints = this.projection().pointCount;
    this.options.onViewportChange?.();
    this.schedule();
  }
  private drawPreviewLayer(page: InkPage, visible: InkStroke[]): void {
    const preview = this.setup(this.previewCanvas, true);
    this.pageClip(preview, page);
    for (const stroke of visible) {
      if (this.wholeErase.has(stroke.id)) continue;
      const fragments = this.partialPreview.get(stroke.id);
      if (fragments) {
        for (const fragment of fragments) drawInkStroke(preview, fragment, true, this.paper);
        continue;
      }
      if (this.transform && this.selected.has(stroke.id)) {
        if (this.dragOverDropTarget) {
          preview.save();
          preview.globalAlpha = 0.35;
          drawInkStroke(preview, transformedStroke(stroke, this.transform.matrix), true, this.paper);
          preview.restore();
        } else {
          drawInkStroke(preview, transformedStroke(stroke, this.transform.matrix), true, this.paper);
        }
      }
    }
    preview.restore();
  }
  private refreshPreviewOnly(): void {
    this.drawPreviewLayer(this.options.page(), this.viewportStrokes());
    this.schedule();
  }
  private schedule(): void {
    if (this.frame) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      const started = performance.now();
      if (this.lassoDirty) this.updateLassoPreview();
      const ctx = this.setup(this.input, true), page = this.options.page();
      this.pageClip(ctx, page);
      if (this.active) drawInkStroke(ctx, this.active, false, this.paper);
      const external = this.options.externalPreview?.();
      if (external && external.page_id === page.id) drawInkStroke(ctx, external, false, this.paper);
      if (this.paste) {
        const paper = paperOf(this.options.document(), true);
        this.paste.draw(ctx, this.scale, stroke => drawInkStroke(ctx, stroke, true, paper));
      }
      else this.drawOverlay(ctx);
      ctx.restore();
      this.metrics.activePoints = this.active?.points.length ?? 0;
      this.metrics.previewStrokes = this.partialPreview.size + (this.transform ? this.selected.size : 0);
      this.metrics.lassoPreview = this.lassoPreview.size;
      this.metrics.frameMs = performance.now() - started;
      this.options.onMetrics({ ...this.metrics });
      this.options.onPreview?.(this.active);
    });
  }
  private drawOverlay(ctx: CanvasRenderingContext2D): void {
    if (this.options.tool() === "select") {
      if (this.options.readOnly && this.selected.size) {
        ctx.save();
        ctx.shadowColor = "#2c8976";
        ctx.shadowBlur = 8;
        for (const stroke of this.selectedStrokes()) drawInkStroke(ctx, stroke, true, this.paper);
        ctx.restore();
      }
      if (this.bandStart && this.bandStart.page === this.options.page().id) {
        ctx.save();
        ctx.strokeStyle = "#2c8976";
        ctx.lineWidth = 2 / this.scale;
        ctx.beginPath();
        const v = this.worldView();
        ctx.moveTo(this.infinite ? v.x : 0, this.bandStart.y);
        ctx.lineTo(this.infinite ? v.x + v.width : this.options.page().width, this.bandStart.y);
        ctx.stroke();
        ctx.restore();
      }
      if (this.lasso.length > 1 && this.lassoPreview.size) this.drawLassoPreview(ctx);
      if (this.lasso.length > 1) {
        ctx.strokeStyle = "#2c8976";
        ctx.lineWidth = 2 / this.scale;
        ctx.setLineDash([8 / this.scale, 5 / this.scale]);
        ctx.beginPath();
        ctx.moveTo(this.lasso[0].x, this.lasso[0].y);
        for (const point of this.lasso.slice(1)) ctx.lineTo(point.x, point.y);
        ctx.stroke();
        ctx.setLineDash([]);
      }
      const bounds = this.transform && !this.dragOverDropTarget
        ? transformedBounds(this.selectedStrokes(), this.transform.matrix)
        : boundsFor(this.selectedStrokes());
      if (bounds) this.drawSelectionOverlay(ctx, bounds);
    }
    if ((this.options.tool() === "erase" || this.options.tool() === "partial_erase") && this.eraserPoint) {
      const radius = this.options.brush().width / 2 + 10 / this.scale;
      ctx.fillStyle = this.options.tool() === "partial_erase" ? "#d8873e22" : "#d8873e1d";
      ctx.strokeStyle = this.options.tool() === "partial_erase" ? "#bb6d28" : "#9a5c3f";
      ctx.lineWidth = 1.5 / this.scale;
      ctx.beginPath(); ctx.arc(this.eraserPoint.x, this.eraserPoint.y, radius, 0, Math.PI * 2); ctx.fill(); ctx.stroke();
    }
  }
  /** M4: halo around every stroke the lasso would select if released now. */
  private drawLassoPreview(ctx: CanvasRenderingContext2D): void {
    for (const stroke of this.viewportStrokes()) {
      if (!this.lassoPreview.has(stroke.id)) continue;
      let cached = this.halos.get(stroke);
      if (!cached || cached.scale !== this.scale) {
        cached = { scale: this.scale, halo: { ...stroke, brush: { ...stroke.brush, color: LASSO_HALO, width: stroke.brush.width + 10 / this.scale } } };
        this.halos.set(stroke, cached);
      }
      drawInkStroke(ctx, cached.halo);
      drawInkStroke(ctx, stroke, true, this.paper);
    }
  }
  private drawSelectionOverlay(ctx: CanvasRenderingContext2D, bounds: Bounds): void {
    const pad = 10 / this.scale;
    const corners: Array<[TransformHandle, Point]> = [["nw", { x: bounds.minX - pad, y: bounds.minY - pad }], ["ne", { x: bounds.maxX + pad, y: bounds.minY - pad }], ["sw", { x: bounds.minX - pad, y: bounds.maxY + pad }], ["se", { x: bounds.maxX + pad, y: bounds.maxY + pad }]];
    ctx.strokeStyle = "#2c8976";
    ctx.lineWidth = 2 / this.scale;
    ctx.strokeRect(bounds.minX - pad, bounds.minY - pad, bounds.maxX - bounds.minX + pad * 2, bounds.maxY - bounds.minY + pad * 2);
    if (this.options.readOnly) return;
    ctx.fillStyle = "#fff";
    for (const [handle, point] of corners) {
      const active = this.activeTarget === handle || this.hoverTarget === handle;
      ctx.fillStyle = active ? "#cde9de" : "#fff";
      ctx.fillRect(point.x - 7 / this.scale, point.y - 7 / this.scale, 14 / this.scale, 14 / this.scale);
      ctx.strokeRect(point.x - 7 / this.scale, point.y - 7 / this.scale, 14 / this.scale, 14 / this.scale);
    }
    const center = { x: (bounds.minX + bounds.maxX) / 2, y: bounds.minY - 55 / this.scale };
    ctx.beginPath(); ctx.moveTo((bounds.minX + bounds.maxX) / 2, bounds.minY - pad); ctx.lineTo((bounds.minX + bounds.maxX) / 2, bounds.minY - 45 / this.scale); ctx.stroke();
    ctx.fillStyle = this.activeTarget === "rotate" || this.hoverTarget === "rotate" ? "#cde9de" : "#fff";
    ctx.beginPath(); ctx.arc(center.x, center.y, 8 / this.scale, 0, Math.PI * 2); ctx.fill(); ctx.stroke();
  }
  private cursorFor(target: InteractionTarget): string {
    if (this.navigation) return "grabbing";
    if (this.options.pan?.()) return "grab";
    if (this.options.tool() === "partial_erase" || this.options.tool() === "erase") return "crosshair";
    if (target === "move") return this.activePointer === undefined ? "grab" : "grabbing";
    if (target === "rotate") return "crosshair";
    if (target === "nw" || target === "se") return "nwse-resize";
    if (target === "ne" || target === "sw") return "nesw-resize";
    return this.options.tool() === "select" ? "cell" : "crosshair";
  }
  private setCursor(target: InteractionTarget): void {
    this.hoverTarget = target;
    this.input.dataset.cursor = this.cursorFor(target);
    this.input.style.cursor = this.cursorFor(target);
    this.schedule();
  }
  private boundsForSelection(): Bounds | undefined { return boundsFor(this.selectedStrokes()); }
  private handleAt(point: Point, bounds: Bounds, pad: number): TransformHandle | undefined {
    const corners: Array<[TransformHandle, Point]> = [["nw", { x: bounds.minX - pad, y: bounds.minY - pad }], ["ne", { x: bounds.maxX + pad, y: bounds.minY - pad }], ["sw", { x: bounds.minX - pad, y: bounds.maxY + pad }], ["se", { x: bounds.maxX + pad, y: bounds.maxY + pad }], ["rotate", { x: (bounds.minX + bounds.maxX) / 2, y: bounds.minY - 55 / this.scale }]];
    for (const [handle, position] of corners) if (distance(point, position) <= 18 / this.scale) return handle;
    if (point.x >= bounds.minX - pad && point.x <= bounds.maxX + pad && point.y >= bounds.minY - pad && point.y <= bounds.maxY + pad) return "move";
    return undefined;
  }
  private targetAt(point: Point): InteractionTarget {
    if (this.options.readOnly) return "canvas";
    const bounds = this.boundsForSelection();
    if (!bounds) return "canvas";
    return this.handleAt(point, bounds, 12 / this.scale) ?? "canvas";
  }
  private down(e: PointerEvent): void {
    e.preventDefault();
    if (this.activePointer !== undefined) return;
    const position = this.local(e.clientX, e.clientY), world = this.world(position);
    this.stopHold();
    if (this.paste) {
      if (e.button === 0) {
        this.input.setPointerCapture(e.pointerId);
        this.paste.down(e.pointerId, world);
      }
      return;
    }
    if (e.pointerType === "touch" && !this.options.fingerWriting()) {
      this.touches.set(e.pointerId, position);
      const page = this.options.page();
      if (this.touches.size === 1 && this.canPaste() && this.options.clipboard?.contents.length &&
          (this.infinite || (world.x >= 0 && world.y >= 0 && world.x <= page.width && world.y <= page.height)) &&
          !this.viewportStrokes().some(s => {
            const b = strokeBounds(s);
            return b && world.x >= b.minX && world.x <= b.maxX && world.y >= b.minY && world.y <= b.maxY;
          })) {
        this.hold = { id: e.pointerId, origin: position, timer: window.setTimeout(() => {
          this.touches.delete(e.pointerId);
          this.startPaste(world);
        }, 500) };
      }
      return;
    }
    if (e.pointerType === "mouse" && e.button !== 0) { if (e.button === 1) this.beginNavigation(e, position); return; }
    // Hand tool: works anywhere (also outside the page) and in read-only views.
    if (this.options.pan?.()) { this.beginNavigation(e, position); return; }
    if (this.options.readOnly && this.options.tool() !== "select") return;
    const page = this.options.page();
    if (!this.infinite && (world.x < 0 || world.y < 0 || world.x > page.width || world.y > page.height)) return;
    if (Math.max(Math.abs(world.x), Math.abs(world.y)) > 1e6) { this.options.onMessage(t("ink.layout.worldLimit")); return; }
    if (!this.options.readOnly && this.options.document().operations.length >= 19_990) { this.options.onMessage("操作接近实验上限，请先导出并新建画板。"); return; }
    this.input.setPointerCapture(e.pointerId);
    this.setActivePointer(e.pointerId);
    this.metrics.lastPointer = e.pointerType || "unknown";
    this.touches.clear();
    const tool = this.options.tool();
    if (tool === "select") { this.beginSelect(world); return; }
    if (tool === "erase" || tool === "partial_erase") {
      this.erasePath = [world];
      this.eraserPoint = world;
      this.wholeErase.clear();
      this.partialPreview.clear();
      if (tool === "erase") this.erase(world);
      else this.updatePartialPreview();
      this.setCursor("canvas");
      return;
    }
    if (this.projection().pointCount >= MAX_INK_POINTS) { this.setActivePointer(undefined); this.options.onMessage("样本达到实验上限，请导出并新建画板。"); return; }
    const pointerType = ["pen", "mouse", "touch"].includes(e.pointerType) ? e.pointerType as "pen" | "mouse" | "touch" : "unknown";
    let segmentId: string;
    try { segmentId = this.options.segmentId(); }
    catch (error) { this.setActivePointer(undefined); this.options.onMessage(error instanceof Error ? error.message : String(error)); return; }
    this.active = { id: inkId(), page_id: page.id, capture_segment_id: segmentId, pointer_type: pointerType, status: "completed", brush: { ...this.options.brush() }, points: [] };
    this.samples(e);
    this.schedule();
  }
  private beginNavigation(e: PointerEvent, position: Point): void {
    this.navigation = { id: e.pointerId, ...position };
    try { this.input.setPointerCapture(e.pointerId); } catch { /* synthetic pointers */ }
    this.setCursor(this.hoverTarget);
  }
  private endNavigation(pointerId: number): void {
    if (this.navigation?.id !== pointerId) return;
    this.navigation = undefined;
    try { this.input.releasePointerCapture(pointerId); } catch { /* already released */ }
    this.setCursor(this.hoverTarget);
  }
  private beginSelect(point: Point): void {
    const bounds = this.boundsForSelection();
    const target = !this.options.readOnly && bounds ? this.handleAt(point, bounds, 12 / this.scale) : undefined;
    this.activeTarget = target ?? "canvas";
    this.setCursor(this.activeTarget);
    if (target) {
      this.transform = { mode: target === "rotate" ? "rotate" : target === "move" ? "drag" : "scale", handle: target, start: point, bounds: bounds!, matrix: { ...identity } };
      this.refresh();
      return;
    }
    if (this.bandStart?.page !== this.options.page().id) this.clearBand();
    this.lasso = [point];
    if (this.bandStart) this.updateBox(point);
    this.selected.clear();
    this.options.onSelection([]);
  }
  private updateBox(point: Point): void {
    const start = this.lasso[0];
    const band = this.options.selectionShape?.() === "band";
    const v = this.worldView();
    this.lasso = band
      ? selectionBox({ x: this.infinite ? v.x : -1, y: this.bandStart?.y ?? start.y }, { x: this.infinite ? v.x + v.width : this.options.page().width + 1, y: point.y })
      : selectionBox(start, point);
    this.lassoDirty = true;
  }

  private move(e: PointerEvent): void {
    const position = this.local(e.clientX, e.clientY);
    if (this.paste) { this.paste.move(e.pointerId, this.world(position)); this.schedule(); return; }
    if (this.hold && Math.hypot(position.x - this.hold.origin.x, position.y - this.hold.origin.y) > 7) this.stopHold(e.pointerId);
    if (e.pointerId === this.activePointer) {
      e.preventDefault();
      const world = this.world(position), tool = this.options.tool();
      if (this.active) this.samples(e);
      else if (tool === "erase" || tool === "partial_erase") {
        this.erasePath.push(world);
        this.eraserPoint = world;
        if (tool === "erase") this.erase(world); else this.updatePartialPreview();
      } else if (tool === "select") {
        if (this.transform) {
          this.lastDragClient = { x: e.clientX, y: e.clientY };
          if (this.transform.mode === "drag" && this.options.onSelectionDragMove) {
            const over = this.options.onSelectionDragMove(e.clientX, e.clientY);
            if (over !== this.dragOverDropTarget) {
              this.dragOverDropTarget = over;
              this.refresh();
            }
          }
          this.updateTransform(world);
        } else if ((this.options.selectionShape?.() ?? "lasso") !== "lasso") {
          this.updateBox(world);
        } else {
          const last = this.lasso.at(-1);
          if (!last || distance(last, world) >= 1.5 / this.scale) { this.lasso.push(world); this.lassoDirty = true; }
        }
      }
      this.schedule();
      return;
    }
    if (this.navigation?.id === e.pointerId) {
      const dx = position.x - this.navigation.x, dy = position.y - this.navigation.y;
      this.navigation = { id: e.pointerId, ...position };
      this.panBy(dx, dy);
      return;
    }
    if (this.activePointer !== undefined || !this.touches.has(e.pointerId)) {
      if (this.activePointer === undefined) {
        const world = this.world(position), tool = this.options.tool();
        if (tool === "select") this.setCursor(this.targetAt(world));
        else if (tool === "erase" || tool === "partial_erase") { this.eraserPoint = world; this.setCursor("canvas"); }
      }
      return;
    }
    const before = [...this.touches.values()];
    this.touches.set(e.pointerId, position);
    const after = [...this.touches.values()];
    if (before.length === 1) {
      this.offset.x += after[0].x - before[0].x;
      this.offset.y += after[0].y - before[0].y;
    } else {
      const center = (list: Point[]) => ({ x: (list[0].x + list[1].x) / 2, y: (list[0].y + list[1].y) / 2 });
      const length = (list: Point[]) => Math.hypot(list[1].x - list[0].x, list[1].y - list[0].y);
      const previous = center(before), next = center(after), world = this.world(previous);
      this.scale = Math.max(this.infinite ? 0.0001 : 0.05, Math.min(8, this.scale * length(after) / Math.max(1, length(before))));
      this.offset = { x: next.x - world.x * this.scale, y: next.y - world.y * this.scale };
    }
    this.fitted = false;
    this.refresh();
  }
  private updateTransform(point: Point): void {
    const state = this.transform!;
    const bounds = state.bounds;
    if (state.mode === "drag") state.matrix = { ...identity, e: point.x - state.start.x, f: point.y - state.start.y };
    else if (state.mode === "rotate") {
      const center = { x: (bounds.minX + bounds.maxX) / 2, y: (bounds.minY + bounds.maxY) / 2 };
      const startAngle = Math.atan2(state.start.y - center.y, state.start.x - center.x), nextAngle = Math.atan2(point.y - center.y, point.x - center.x);
      const cos = Math.cos(nextAngle - startAngle), sin = Math.sin(nextAngle - startAngle);
      state.matrix = { a: cos, b: sin, c: -sin, d: cos, e: center.x - cos * center.x + sin * center.y, f: center.y - sin * center.x - cos * center.y };
    } else {
      // H1: the grabbed edge follows the pointer delta; the opposite edge stays put.
      const handle = state.handle as "nw" | "ne" | "sw" | "se", direction = cornerDirections(handle);
      const anchor = { x: direction.x < 0 ? bounds.maxX : bounds.minX, y: direction.y < 0 ? bounds.maxY : bounds.minY };
      const edge = { x: direction.x < 0 ? bounds.minX : bounds.maxX, y: direction.y < 0 ? bounds.minY : bounds.maxY };
      const sx = cornerScale(point.x, state.start.x, edge.x, anchor.x, direction.x);
      const sy = cornerScale(point.y, state.start.y, edge.y, anchor.y, direction.y);
      state.matrix = { a: sx, b: 0, c: 0, d: sy, e: anchor.x - sx * anchor.x, f: anchor.y - sy * anchor.y };
    }
    this.refreshPreviewOnly();
  }
  private samples(e: PointerEvent): void {
    if (!this.active) return;
    this.metrics.pointerEvents++;
    let events: PointerEvent[] = [];
    try { events = e.getCoalescedEvents?.() ?? []; } catch { /* unavailable on LAN HTTP */ }
    if (events.length) this.metrics.coalescedSamples += events.length; else events = [e];
    for (const sample of events) {
      if (!this.active) break;
      if (this.active.points.length >= 100_000 || this.active.points.length + this.committedPoints >= MAX_INK_POINTS) { this.finish("interrupted"); this.options.onMessage("采样达到实验上限；已保留当前笔迹，请导出。"); break; }
      const point = this.world(this.local(sample.clientX, sample.clientY)), pen = this.active.pointer_type === "pen";
      if (Math.max(Math.abs(point.x), Math.abs(point.y)) > 1e6) continue;
      const next: InkPoint = { ...point, t_us: Math.max(0, Math.round(sample.timeStamp * 1000)), pressure: pen && Number.isFinite(sample.pressure) ? sample.pressure : null, tilt_x_deg: pen && Number.isFinite(sample.tiltX) ? sample.tiltX : null, tilt_y_deg: pen && Number.isFinite(sample.tiltY) ? sample.tiltY : null, buttons: sample.buttons };
      const previous = this.active.points.at(-1);
      if (previous && next.t_us < previous.t_us) { this.finish("interrupted"); this.options.onMessage("采样时间倒退，当前笔迹已标记为中断。"); break; }
      if (!previous || Object.keys(next).some(key => next[key as keyof InkPoint] !== previous[key as keyof InkPoint])) this.active.points.push(next);
    }
  }
  private index(): PageIndex {
    this.projection();
    return this.spatialIndex ??= new PageIndex(this.visible());
  }

  private candidates(path: Point[], radius: number): InkStroke[] {
    const strokes = path.length ? this.index().query(boxOf(path, radius)) : [];
    this.metrics.candidateStrokes = strokes.length;
    return strokes;
  }
  private distanceToErasePath(point: Point): number {
    let best = Number.POSITIVE_INFINITY;
    for (let i = 0; i < this.erasePath.length; i++) best = Math.min(best, pointSegmentDistance(point, this.erasePath[i], this.erasePath[i + 1] ?? this.erasePath[i]));
    return best;
  }
  private erase(point: Point): void {
    const radius = this.options.brush().width / 2 + 10 / this.scale;
    for (const stroke of this.candidates([point], radius)) if (stroke.points.some((sample, index) => pointSegmentDistance(point, sample, stroke.points[index + 1] ?? sample) <= radius)) this.wholeErase.add(stroke.id);
    this.refresh();
  }
  private fragmentsFor(stroke: InkStroke, preview = false): InkStroke[] {
    const radius = stroke.brush.width / 2 + 10 / this.scale, kept = stroke.points.map(point => this.distanceToErasePath(point) > radius), fragments: InkStroke[] = [];
    let points: InkPoint[] = [];
    const flush = () => { if (points.length) { fragments.push({ ...stroke, id: preview ? `${stroke.id}:preview:${fragments.length}` : inkId(), points }); points = []; } };
    stroke.points.forEach((point, index) => { if (kept[index]) points.push(point); else flush(); });
    flush();
    return fragments;
  }
  private updatePartialPreview(): void {
    const previousIds = [...this.partialPreview.keys()].sort().join(",");
    const next = new Map<string, InkStroke[]>(), candidates = this.candidates(this.erasePath, this.options.brush().width / 2 + 10 / this.scale);
    for (const stroke of candidates) {
      const fragments = this.fragmentsFor(stroke, true);
      if (fragments.length !== 1 || fragments[0].points.length !== stroke.points.length) next.set(stroke.id, fragments);
    }
    this.partialPreview = next;
    const nextIds = [...next.keys()].sort().join(",");
    if (previousIds !== nextIds) this.refresh(); else this.refreshPreviewOnly();
  }
  private finishPartial(): void {
    const candidates = this.candidates(this.erasePath, this.options.brush().width / 2 + 10 / this.scale);
    for (const stroke of candidates) {
      const fragments = this.fragmentsFor(stroke);
      if (fragments.length !== 1 || fragments[0].points.length !== stroke.points.length) this.options.onPartialErase(stroke.id, fragments);
    }
  }
  /** M4: strokes with most of their samples inside the lasso, in page order. */
  private lassoHits(): string[] {
    if (this.lasso.length < 3) return [];
    return this.candidates(this.lasso, 0).filter(stroke => lassoSelects(stroke.points, this.lasso)).map(stroke => stroke.id);
  }
  private updateLassoPreview(): void {
    this.lassoDirty = false;
    this.lassoPreview = new Set(this.lassoHits());
  }
  private selectLasso(): void {
    if (this.lasso.length && this.options.selectionShape?.() === "band") {
      const start = this.lasso[0].y;
      if (!this.bandStart && Math.abs(start - this.lasso[2].y) * this.scale < 6) {
        this.bandStart = { page: this.options.page().id, y: start };
        this.options.onBandStart?.(true);
        this.options.onMessage(t("ink.pi.bandNext"));
        return;
      }
      this.clearBand();
      this.options.onMessage(t("ink.pi.bandReady"));
    }
    if (this.lasso.length < 3) return;
    const ids = this.lassoHits();
    this.selected = new Set(ids);
    this.options.onSelection(ids);
    if (ids.length && this.options.onCollect?.()) this.setSelection([]);
  }
  /** True while a pointer is drawing, erasing, lassoing or transforming. */
  gestureActive(): boolean { return this.activePointer !== undefined; }
  /**
   * M1 Esc: abandon a lasso, transform or eraser drag in progress without
   * creating an operation. A pen stroke in progress is left alone.
   */
  cancelGesture(): boolean {
    if (this.bandStart && this.activePointer === undefined) {
      this.clearBand();
      return true;
    }
    if (this.activePointer === undefined || this.active) return false;
    this.cancelTransientInteraction();
    return true;
  }
  private completeGesture(status: InkStroke["status"]): void {
    if (status !== "completed") { this.cancelTransientInteraction(); return; }
    const tool = this.options.tool();
    if (tool === "select") {
      if (this.transform) {
        const ids = [...this.selected];
        if (
          this.transform.mode === "drag" &&
          this.lastDragClient &&
          this.options.onSelectionDragDrop?.(ids, this.lastDragClient.x, this.lastDragClient.y)
        ) {
          // Dropped on Xiao-Pi's magnetic corner target: keep original strokes untouched in place.
          this.dragOverDropTarget = false;
        } else if (!this.options.readOnly && !sameMatrix(this.transform.matrix, identity)) {
          const matrix = this.transform.matrix;
          const moved = transformedBounds(this.selectedStrokes(), matrix);
          if (Object.values(matrix).some(v => !Number.isFinite(v) || Math.abs(v) > 1e6) ||
              (moved && Object.values(moved).some(v => !Number.isFinite(v) || Math.abs(v) > 1e6))) {
            this.options.onMessage(t("ink.layout.worldLimit"));
          } else this.options.onTransform(ids, matrix);
        }
      } else this.selectLasso();
    } else if (tool === "erase" && this.wholeErase.size) this.options.onErase([...this.wholeErase]);
    else if (tool === "partial_erase") this.finishPartial();
    this.clearTransient();
  }
  private up(e: PointerEvent, status: InkStroke["status"]): void {
    this.stopHold(e.pointerId);
    if (this.paste) { this.paste.up(e.pointerId); this.touches.delete(e.pointerId); return; }
    if (e.pointerId === this.activePointer) {
      if (status === "completed" && this.transform?.mode === "drag") {
        this.lastDragClient = { x: e.clientX, y: e.clientY };
      }
      if (status === "completed" && this.lasso.length && (this.options.selectionShape?.() ?? "lasso") !== "lasso") {
        this.updateBox(this.world(this.local(e.clientX, e.clientY)));
      }
      if (status === "completed" && this.active) this.samples(e);
      const stroke = this.active;
      if (stroke) {
        this.active = undefined;
        this.completeGesture(status);
        if (stroke.points.length) { stroke.status = status; if (status === "cancelled") this.metrics.cancelled++; this.options.onStroke(stroke); this.refresh(); }
        else this.refresh();
      } else this.completeGesture(status);
    }
    this.touches.delete(e.pointerId);
    this.endNavigation(e.pointerId);
  }
  private clearTransient(): void {
    if (this.activePointer !== undefined) {
      try { this.input.releasePointerCapture(this.activePointer); } catch { /* synthetic test pointers */ }
    }
    if (this.dragOverDropTarget) {
      this.dragOverDropTarget = false;
      this.options.onSelectionDragCancel?.();
    }
    this.lastDragClient = undefined;
    this.setActivePointer(undefined);
    this.erasePath = [];
    this.eraserPoint = undefined;
    this.wholeErase.clear();
    this.partialPreview.clear();
    this.transform = undefined;
    this.lasso = [];
    this.lassoPreview.clear();
    this.lassoDirty = false;
    this.activeTarget = "canvas";
    this.setCursor("canvas");
    this.refresh();
  }
  private cancelTransientInteraction(): void {
    this.clearBand();
    this.active = undefined;
    this.clearTransient();
  }
  finish(status: InkStroke["status"] = "interrupted"): void {
    const stroke = this.active;
    const erased = [...this.wholeErase];
    this.active = undefined;
    this.clearTransient();
    if (stroke?.points.length) { stroke.status = status; if (status === "cancelled") this.metrics.cancelled++; this.options.onStroke(stroke); }
    else if (erased.length) this.options.onErase(erased);
    this.refresh();
  }
  png(options?: ExportOptions): HTMLCanvasElement {
    this.finish();
    const page = this.options.page();
    const area = options?.area ?? (this.infinite ? "viewport" : "page");
    const strokes = area === "selection" ? this.selectedStrokesSnapshot() :
      area === "viewport" ? this.viewportStrokes() : this.visible();
    let box = area === "page" && !this.infinite ? {x:0,y:0,width:page.width,height:page.height} : this.worldView();
    if (area === "selection") {
      const b = boundsFor(strokes);
      if (!b) throw new Error(t("ink.layout.changed"));
      const pad = strokes.reduce((m,s) => Math.max(m,s.brush.width), 16);
      box = { x:b.minX-pad, y:b.minY-pad, width:b.maxX-b.minX+2*pad, height:b.maxY-b.minY+2*pad };
    }
    const canvas = document.createElement("canvas");
    const scale = Math.min(area === "page" ? 1 : 2, 3200 / Math.max(box.width, box.height));
    canvas.width = Math.max(1, Math.ceil(box.width * scale));
    canvas.height = Math.max(1, Math.ceil(box.height * scale));
    const ctx = canvas.getContext("2d")!;
    ctx.scale(scale,scale); ctx.translate(-box.x,-box.y);
    const paper = options?.clean ? {dark:false,adapt:true} : this.paper;
    if (options?.clean || !paper.layout) {
      ctx.fillStyle = paperColor(paper); ctx.fillRect(box.x,box.y,box.width,box.height);
    } else paintPaper(ctx, paper, box, scale);
    this.pageClip(ctx,page);
    if (this.options.drawUnderlay) {
      ctx.save();
      this.options.drawUnderlay(ctx, box, paper);
      ctx.restore();
    }
    for (const stroke of strokes) drawInkStroke(ctx, stroke, true, paper);
    ctx.restore();
    return canvas;
  }
  dispose(): void {
    this.clearBand();
    this.stopHold();
    this.cancelPaste();
    this.observer.disconnect();
    window.removeEventListener("blur", this.blur);
    window.removeEventListener("pagehide", this.persistView);
    this.persistView();
    document.removeEventListener("visibilitychange", this.visibility);
    cancelAnimationFrame(this.frame);
    this.paperCanvas.remove();
    this.settledCanvas.remove();
    this.previewCanvas.remove();
    this.input.remove();
  }
}
