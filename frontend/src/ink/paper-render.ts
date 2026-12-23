import { layoutOf, type InkPaper } from "./paper";

export interface WorldRect { x: number; y: number; width: number; height: number }

// A small deterministic tile keeps grain stationary in world space. No bitmap
// depends on the size of the note, including when exporting an entire selection.
let tile: HTMLCanvasElement | undefined;
function texture() {
  if (tile) return tile;
  const c = document.createElement("canvas");
  c.width = c.height = 256;
  const ctx = c.getContext("2d")!;
  let seed = 17071;
  const random = () => ((seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 4294967296);
  for (let i = 0; i < 26000; i++) {
    ctx.fillStyle = random() > 0.48 ? "#fff4dc13" : "#211b1114";
    ctx.fillRect(random()*256, random()*256, i % 13 ? 1.5 : 6, 1);
  }
  tile = c;
  return c;
}

export function paintPaper(ctx: CanvasRenderingContext2D, paper: InkPaper, box: WorldRect, scale: number): void {
  const { x, y, width, height } = box;
  const { color, grain, ruling, spacing, intensity } = layoutOf(paper);
  ctx.save();
  ctx.beginPath();
  ctx.rect(x, y, width, height);
  ctx.clip();
  ctx.fillStyle = color;
  ctx.fillRect(x, y, width, height);
  if (grain && scale >= 0.18) {
    const pattern = ctx.createPattern(texture(), "repeat");
    if (pattern) { ctx.fillStyle = pattern; ctx.fillRect(x, y, width, height); }
  }
  if (ruling !== "blank" && intensity) {
    // Decimate by powers of two at overview scales. Lines always share origin.
    const step = spacing * 2 ** Math.max(0, Math.ceil(Math.log2((ruling === "dots" ? 10 : 6) / (spacing * scale))));
    const left = Math.ceil(x / step) * step, top = Math.ceil(y / step) * step;
    ctx.strokeStyle = ctx.fillStyle = paper.dark ? "#c2d4e6" : "#45678c";
    ctx.lineWidth = 1 / scale;
    ctx.globalAlpha = Math.min(1, intensity / 100 * (ruling === "dots" ? 1.65 : 1));
    ctx.beginPath();
    for (let row = top; row < y + height; row += step) {
      if (ruling === "dots") {
        for (let col = left; col < x + width; col += step) {
          ctx.moveTo(col + 1.1 / scale, row);
          ctx.arc(col, row, 1.1 / scale, 0, Math.PI * 2);
        }
      } else { ctx.moveTo(x, row); ctx.lineTo(x + width, row); }
    }
    if (ruling === "grid") for (let col = left; col < x + width; col += step) {
      ctx.moveTo(col, y); ctx.lineTo(col, y + height);
    }
    if (ruling === "dots") ctx.fill(); else ctx.stroke();
  }
  ctx.restore();
}
