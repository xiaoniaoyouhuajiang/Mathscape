import type { InkStroke } from "./model";
export interface Bounds { minX: number; minY: number; maxX: number; maxY: number }
const size = 320;

export function boxOf(points: readonly {x: number; y: number}[], pad = 0): Bounds {
  let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
  for (const {x, y} of points) {
    minX = Math.min(minX, x); minY = Math.min(minY, y);
    maxX = Math.max(maxX, x); maxY = Math.max(maxY, y);
  }
  return {minX:minX-pad, minY:minY-pad, maxX:maxX+pad, maxY:maxY+pad};
}

function visit(box: Bounds, cap: number, fn: (key: string) => void): boolean {
  const x0 = Math.floor(box.minX/size), y0 = Math.floor(box.minY/size);
  const nx = Math.floor(box.maxX/size) - x0 + 1, ny = Math.floor(box.maxY/size) - y0 + 1;
  if (!(nx > 0 && ny > 0 && nx * ny <= cap)) return false;
  for (let i = 0; i < nx; i++) for (let j = 0; j < ny; j++) fn((x0+i) + ":" + (y0+j));
  return true;
}

/** Cells hold creation-order indices. Very large transforms and overview queries
 * fall back to bounded scans instead of allocating every intermediate cell. */
export class PageIndex {
  private cells = new Map<string, number[]>();
  private wide: number[] = [];
  private boxes: Bounds[] = [];
  readonly byId = new Map<string, InkStroke>();
  readonly strokes: InkStroke[] = [];
  constructor(strokes: InkStroke[]) { for (const stroke of strokes) this.append(stroke); }

  append(stroke: InkStroke): void {
    const i = this.strokes.length;
    this.strokes.push(stroke);
    this.byId.set(stroke.id, stroke);
    const box = boxOf(stroke.points, stroke.brush.width);
    this.boxes.push(box);
    if (!visit(box, 64, key => {
      const cell = this.cells.get(key);
      if (cell) cell.push(i); else this.cells.set(key, [i]);
    })) this.wide.push(i);
  }

  query(box: Bounds): InkStroke[] {
    const hits = new Set(this.wide);
    const indexed = visit(box, 4096, key => {
      for (const i of this.cells.get(key) ?? []) hits.add(i);
    });
    const intersects = (i: number) => {
      const b = this.boxes[i];
      return b.minX <= box.maxX && b.maxX >= box.minX && b.minY <= box.maxY && b.maxY >= box.minY;
    };
    if (!indexed || hits.size > this.strokes.length / 2) return this.strokes.filter((_, i) => intersects(i));
    return [...hits].filter(intersects).sort((a,b) => a-b).map(i => this.strokes[i]);
  }
}
