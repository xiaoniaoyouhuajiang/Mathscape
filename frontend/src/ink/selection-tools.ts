import { t } from "../i18n/core";
import type { SelectionShape } from "./lasso";

/** Shared toolbar for the tablet and desktop. Keep L as the freehand shortcut. */
export class SelectionTools {
  shape: SelectionShape = "lasso";
  private readonly collect = document.createElement("button");
  private readonly rect = document.createElement("button");
  private readonly band = document.createElement("button");
  private enabled = false;
  private awaitingEnd = false;
  get collecting(): boolean { return this.collect.getAttribute("aria-pressed") === "true"; }

  stopCollecting(): void {
    this.collect.setAttribute("aria-pressed", "false");
    this.collect.classList.remove("is-active");
  }

  constructor(private readonly free: HTMLButtonElement, select: (shape: SelectionShape) => void) {
    this.rect.type = this.band.type = "button";
    this.rect.dataset.action = "select-rect";
    this.band.dataset.action = "select-band";
    this.rect.onclick = () => select("rect");
    this.band.onclick = () => select("band");
    this.collect.type = "button";
    this.collect.dataset.action = "collect";
    this.stopCollecting();
    this.collect.onclick = () => {
      if (this.collecting) return this.stopCollecting();
      select(this.enabled ? this.shape : "rect");
      this.collect.setAttribute("aria-pressed", "true");
      this.collect.classList.add("is-active");
    };
    free.after(this.rect, this.band, this.collect);
    this.refreshCopy();
  }

  refreshCopy(): void {
    this.collect.textContent = t("ink.pi.continuous");
    this.collect.title = t("ink.pi.continuousHint");
    this.rect.textContent = t("ink.pi.rect");
    this.band.title = t("ink.pi.bandHint");
    this.markStart(this.awaitingEnd);
  }

  markStart(active: boolean): void {
    this.awaitingEnd = active;
    this.band.textContent = t(active ? "ink.pi.bandEnd" : "ink.pi.band");
  }

  activate(enabled: boolean, shape: SelectionShape): void {
    this.enabled = enabled;
    if (!enabled) this.stopCollecting();
    this.shape = shape;
    for (const [button, mode] of [[this.free, "lasso"], [this.rect, "rect"], [this.band, "band"]] as const) {
      const active = enabled && shape === mode;
      button.classList.toggle("is-active", active);
      button.setAttribute("aria-pressed", String(active));
    }
  }
}
