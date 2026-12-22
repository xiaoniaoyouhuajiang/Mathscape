import { t } from "../i18n/core";
import type { SelectionShape } from "./lasso";

/** Shared toolbar for the tablet and desktop. Keep L as the freehand shortcut. */
export class SelectionTools {
  shape: SelectionShape = "lasso";
  private readonly rect = document.createElement("button");
  private readonly band = document.createElement("button");

  constructor(private readonly free: HTMLButtonElement, select: (shape: SelectionShape) => void) {
    this.rect.type = this.band.type = "button";
    this.rect.dataset.action = "select-rect";
    this.band.dataset.action = "select-band";
    this.rect.onclick = () => select("rect");
    this.band.onclick = () => select("band");
    free.after(this.rect, this.band);
    this.refreshCopy();
  }

  refreshCopy(): void {
    this.rect.textContent = t("ink.pi.rect");
    this.band.title = t("ink.pi.bandHint");
    this.markStart(false);
  }

  markStart(active: boolean): void {
    this.band.textContent = t(active ? "ink.pi.bandEnd" : "ink.pi.band");
  }

  activate(enabled: boolean, shape: SelectionShape): void {
    this.shape = shape;
    for (const [button, mode] of [[this.free, "lasso"], [this.rect, "rect"], [this.band, "band"]] as const) {
      const active = enabled && shape === mode;
      button.classList.toggle("is-active", active);
      button.setAttribute("aria-pressed", String(active));
    }
  }
}
