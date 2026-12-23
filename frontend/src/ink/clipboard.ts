import { t } from "../i18n/core";
import { inkId, MAX_INK_BYTES, MAX_INK_OPERATIONS, MAX_INK_POINTS, type InkDocument, type InkPage, type InkStroke } from "./model";
import type { InkCanvas } from "./canvas";

type Point = { x: number; y: number };

// Intentionally in memory. The Pi tray, OS clipboard and peer never receive a
// copy. Each placement creates new, editable strokes in the destination.
export class InkClipboard {
  private strokes: InkStroke[] = [];
  private scope?: string;
  readonly button = document.createElement("button");

  constructor(private board: () => InkCanvas | undefined) {
    this.button.type = "button";
    this.button.dataset.action = "paste";
    this.button.textContent = t("ink.edit.paste");
    this.button.hidden = true;
    this.button.onclick = () => this.board()?.startPaste();
  }

  bind(scope: string): void {
    if (scope !== this.scope) this.strokes = [];
    this.scope = scope;
    this.refresh();
  }

  refresh(): void {
    this.button.hidden = !this.strokes.length;
    this.button.disabled = !this.board()?.canPaste();
  }

  get contents(): InkStroke[] { return this.strokes; }

  copy(cut: boolean): boolean {
    const board = this.board();
    if (!board?.canCopy() || (cut && !board.canPaste())) return false;
    const strokes = board.selectedStrokesSnapshot();
    if (!strokes.length) return false;
    const copy = structuredClone(strokes);
    if (cut && !board.deleteSelection()) return false;
    this.strokes = copy;
    this.refresh();
    return true;
  }

  shortcut(e: KeyboardEvent): boolean {
    if (e.isComposing || e.defaultPrevented || e.altKey || e.shiftKey) return false;
    const board = this.board();
    if (!board) return false;
    if (e.key === "Escape") return board.cancelPaste();
    if (!e.ctrlKey && !e.metaKey) return false;
    const key = e.code?.startsWith("Key") ? e.code.slice(3).toLowerCase() : e.key.toLowerCase();
    if (key === "v") return board.startPaste();
    if (key !== "x" && key !== "c") return false;
    return this.copy(key === "x");
  }
}

export class PastePlacement {
  readonly bar = document.createElement("div");
  private dx = 0;
  private dy = 0;
  private drag?: { id: number; offset: Point };
  constructor(
    readonly strokes: InkStroke[],
    readonly page: InkPage,
    private bounds: { minX: number; minY: number; maxX: number; maxY: number },
    center: Point, confirm: () => void, cancel: () => void, private infinite = false,
  ) {
    const { minX, minY, maxX, maxY } = bounds;
    if (maxX - minX > (infinite ? 2e6 : page.width) || maxY - minY > (infinite ? 2e6 : page.height)) throw new Error(t("ink.edit.large"));
    this.position(center.x - (minX + maxX) / 2, center.y - (minY + maxY) / 2);
    this.bar.className = "ink-paste-bar";
    const hint = document.createElement("span");
    hint.textContent = t("ink.edit.drag");
    this.bar.append(hint);
    for (const [action, label, click] of [["place", t("ink.edit.place"), confirm], ["cancel-paste", t("ink.edit.cancel"), cancel]] as const) {
      const button = document.createElement("button");
      button.type = "button";
      button.dataset.action = action;
      button.textContent = label;
      button.onclick = click;
      this.bar.append(button);
    }
  }

  private position(x: number, y: number): void {
    this.dx = Math.max((this.infinite ? -1e6 : 0) - this.bounds.minX, Math.min((this.infinite ? 1e6 : this.page.width) - this.bounds.maxX, x));
    this.dy = Math.max((this.infinite ? -1e6 : 0) - this.bounds.minY, Math.min((this.infinite ? 1e6 : this.page.height) - this.bounds.maxY, y));
  }

  down(id: number, p: Point): void {
    if (!this.drag) this.drag = { id, offset: { x: p.x - this.dx, y: p.y - this.dy } };
  }
  move(id: number, p: Point): void {
    if (this.drag?.id === id) this.position(p.x - this.drag.offset.x, p.y - this.drag.offset.y);
  }
  up(id: number): void { if (this.drag?.id === id) this.drag = undefined; }

  draw(ctx: CanvasRenderingContext2D, scale: number, paint: (s: InkStroke) => void): void {
    ctx.save();
    ctx.translate(this.dx, this.dy);
    ctx.globalAlpha = 0.82;
    for (const stroke of this.strokes) paint(stroke);
    const { minX, minY, maxX, maxY } = this.bounds;
    const pad = 8 / scale;
    ctx.strokeStyle = "#29a398";
    ctx.lineWidth = 2 / scale;
    ctx.setLineDash([pad, pad / 2]);
    ctx.strokeRect(minX - pad, minY - pad, maxX - minX + 2 * pad, maxY - minY + 2 * pad);
    ctx.restore();
  }

  materialize(doc: InkDocument, segment: () => string, points: number): InkStroke[] {
    const count = this.strokes.reduce((sum, s) => sum + s.points.length, points);
    if (count > MAX_INK_POINTS || this.strokes.length > MAX_INK_OPERATIONS || doc.operations.length >= MAX_INK_OPERATIONS)
      throw new Error(t("ink.edit.large"));
    const strokes = this.strokes.map(s => ({
      ...s, id: inkId(), page_id: this.page.id, brush: { ...s.brush },
      points: s.points.map(p => ({ ...p, x: p.x + this.dx, y: p.y + this.dy })),
    }));
    const bytes = (v: unknown) => new TextEncoder().encode(JSON.stringify(v)).byteLength;
    const size = bytes(strokes) + 1024 + strokes.length * 36;
    if (size > 16 * 1024 * 1024 || size + bytes(doc) > MAX_INK_BYTES) throw new Error(t("ink.edit.large"));
    const target = segment();
    for (const stroke of strokes) stroke.capture_segment_id = target;
    return strokes;
  }
}
