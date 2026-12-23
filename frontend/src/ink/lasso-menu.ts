import { t } from "../i18n/core";
import { presets, INK_PRESET_COLORS, normalizeInkColor } from "./palette";

export interface LassoAnchorRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
}

export interface InkLassoMenuOptions {
  host: HTMLElement;
  getAnchorRect: () => LassoAnchorRect | undefined;
  getSelectionCount: () => number;
  isReadOnly: () => boolean;
  isVisible: () => boolean;
  getCurrentColor: () => string;
  getSendPostureLabel?: () => string;
  onStageToPi: () => void;
  onSendToPi: () => void;
  onRecolor: (color: string) => void;
  onDelete: () => void;
  onCopy: (cut: boolean) => void;
  isDark: () => boolean;
}

/**
 * Floating lasso micro-menu anchored above (or flipped below) the current
 * selection box on both iPad InkPad and Desktop Ink Workspace.
 *
 * Actions:
 * - `[ 📌 收进小π ]` — stages selected strokes into Xiao-Pi's clip tray
 * - `[ ⚡ 交给小π ]` — stages & opens Xiao-Pi's tray ready for posture/submit
 * - `[ 改色 ]` — opens inline 6-color preset swatch popover (hidden in readOnly)
 * - `[ 删除 ]` — deletes selected strokes with one undoable erase (hidden in readOnly)
 */
export class InkLassoMenu {
  readonly element: HTMLDivElement;
  private readonly stageBtn: HTMLButtonElement;
  private readonly sendBtn: HTMLButtonElement;
  private readonly recolorBtn: HTMLButtonElement;
  private readonly recolorDot: HTMLSpanElement;
  private readonly recolorLabel: HTMLSpanElement;
  private readonly copyBtn = document.createElement("button");
  private readonly cutBtn = document.createElement("button");
  private readonly currentBtn = document.createElement("button");
  private readonly custom = document.createElement("input");
  private readonly deleteBtn: HTMLButtonElement;
  private readonly sepEl: HTMLSpanElement;
  private readonly swatchBar: HTMLDivElement;
  private readonly swatchButtons: HTMLButtonElement[] = [];
  private swatchesOpen = false;
  private readonly onDocPointerDown = (event: PointerEvent) => {
    if (!this.swatchesOpen) return;
    if (event.target instanceof Node && this.element.contains(event.target)) return;
    this.setSwatchesOpen(false);
  };

  constructor(private readonly options: InkLassoMenuOptions) {
    this.element = document.createElement("div");
    this.element.className = "ink-lasso-menu";
    this.element.setAttribute("role", "toolbar");
    this.element.hidden = true;

    // Prevent clicks/taps inside the floating menu from reaching the canvas.
    this.element.addEventListener("pointerdown", event => event.stopPropagation());
    this.element.addEventListener("mousedown", event => event.stopPropagation());

    const row = document.createElement("div");
    row.className = "ink-lasso-menu-row";

    this.stageBtn = document.createElement("button");
    this.stageBtn.type = "button";
    this.stageBtn.className = "ink-lasso-btn ink-lasso-btn--stage";
    this.stageBtn.dataset.action = "stage-clip";
    this.stageBtn.addEventListener("click", () => {
      this.setSwatchesOpen(false);
      this.options.onStageToPi();
    });

    this.sendBtn = document.createElement("button");
    this.sendBtn.type = "button";
    this.sendBtn.className = "ink-lasso-btn ink-lasso-btn--send";
    this.sendBtn.dataset.action = "send-to-pi";
    this.sendBtn.addEventListener("click", () => {
      this.setSwatchesOpen(false);
      this.options.onSendToPi();
    });

    this.sepEl = document.createElement("span");
    this.sepEl.className = "ink-lasso-sep";
    this.sepEl.setAttribute("aria-hidden", "true");

    this.recolorBtn = document.createElement("button");
    this.recolorBtn.type = "button";
    this.recolorBtn.className = "ink-lasso-btn ink-lasso-btn--recolor";
    this.recolorBtn.dataset.action = "recolor";
    this.recolorBtn.setAttribute("aria-expanded", "false");
    this.recolorDot = document.createElement("span");
    this.recolorDot.className = "ink-lasso-color-dot";
    this.recolorDot.setAttribute("aria-hidden", "true");
    this.recolorLabel = document.createElement("span");
    this.recolorBtn.append(this.recolorDot, this.recolorLabel);
    this.recolorBtn.addEventListener("click", () => {
      this.setSwatchesOpen(!this.swatchesOpen);
      this.update();
    });

    this.deleteBtn = document.createElement("button");
    this.deleteBtn.type = "button";
    this.deleteBtn.className = "ink-lasso-btn ink-lasso-btn--danger";
    this.deleteBtn.dataset.action = "delete";
    this.deleteBtn.addEventListener("click", () => {
      this.setSwatchesOpen(false);
      this.options.onDelete();
    });

    for (const [btn, action] of [[this.copyBtn, "copy"], [this.cutBtn, "cut"]] as const) {
      btn.type = "button";
      btn.className = "ink-lasso-btn";
      btn.dataset.action = action;
      btn.onclick = () => { this.setSwatchesOpen(false); options.onCopy(action === "cut"); };
    }
    row.append(this.stageBtn, this.sendBtn, this.sepEl, this.copyBtn, this.cutBtn, this.recolorBtn, this.deleteBtn);

    this.swatchBar = document.createElement("div");
    this.swatchBar.className = "ink-lasso-swatches";
    this.swatchBar.setAttribute("role", "group");
    this.swatchBar.hidden = true;

    for (const preset of INK_PRESET_COLORS) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "ink-lasso-swatch";
      btn.style.setProperty("--swatch", preset.color);
      btn.dataset.recolorSwatch = preset.color;
      btn.setAttribute("aria-label", preset.name);
      btn.title = preset.name;
      btn.addEventListener("click", () => {
        this.setSwatchesOpen(false);
        this.options.onRecolor(btn.dataset.recolorSwatch!);
      });
      this.swatchBar.append(btn);
      this.swatchButtons.push(btn);
    }

    this.currentBtn.type = "button";
    this.currentBtn.className = "ink-lasso-btn";
    this.currentBtn.dataset.action = "current-color";
    this.currentBtn.onclick = () => {
      this.setSwatchesOpen(false);
      options.onRecolor(options.getCurrentColor());
    };
    this.custom.type = "color";
    this.custom.onchange = () => {
      this.setSwatchesOpen(false);
      options.onRecolor(this.custom.value);
    };
    this.swatchBar.append(this.custom, this.currentBtn);
    this.element.append(row, this.swatchBar);
    this.refreshCopy();
    options.host.append(this.element);
    document.addEventListener("pointerdown", this.onDocPointerDown);
  }

  refreshCopy(): void {
    this.element.setAttribute("aria-label", t("ink.lasso.menuAria"));
    this.stageBtn.textContent = t("ink.lasso.stage");
    this.stageBtn.title = t("ink.lasso.stageTitle");
    this.sendBtn.textContent = t("ink.lasso.send");
    this.updateSendTitle();
    this.recolorLabel.textContent = t("ink.lasso.recolor");
    this.recolorBtn.title = t("ink.lasso.recolorTitle");
    this.swatchBar.setAttribute("aria-label", t("ink.lasso.recolorPaletteAria"));
    this.copyBtn.textContent = t("ink.edit.copy");
    this.cutBtn.textContent = t("ink.edit.cut");
    this.currentBtn.textContent = t("ink.edit.current");
    this.custom.setAttribute("aria-label", t("ink.edit.custom"));
    this.deleteBtn.textContent = t("ink.lasso.delete");
    this.deleteBtn.title = t("ink.lasso.deleteTitle");
  }

  private updateSendTitle(): void {
    const posture = this.options.getSendPostureLabel?.() ?? t("ink.pi.posture.feynman_align");
    this.sendBtn.title = t("ink.lasso.sendTitle", { posture });
  }

  hide(): void {
    this.setSwatchesOpen(false);
    this.element.hidden = true;
  }

  update(): void {
    if (!this.options.isVisible() || this.options.getSelectionCount() <= 0) {
      this.hide();
      return;
    }
    const anchor = this.options.getAnchorRect();
    if (!anchor) {
      this.hide();
      return;
    }

    this.updateSendTitle();

    const readOnly = this.options.isReadOnly();
    this.sepEl.hidden = readOnly;
    this.recolorBtn.hidden = readOnly;
    this.cutBtn.hidden = readOnly;
    this.deleteBtn.hidden = readOnly;
    if (readOnly) this.setSwatchesOpen(false);

    const currentColor = normalizeInkColor(this.options.getCurrentColor()) ?? INK_PRESET_COLORS[0].color;
    this.recolorDot.style.background = currentColor;
    if (!this.swatchesOpen) this.custom.value = currentColor;
    const colors = presets(this.options.isDark());
    for (const [i, btn] of this.swatchButtons.entries()) {
      const preset = colors[i];
      if (btn.dataset.recolorSwatch !== preset.color) {
        btn.dataset.recolorSwatch = preset.color;
        btn.style.setProperty("--swatch", preset.color);
        btn.setAttribute("aria-label", preset.name);
        btn.title = preset.name;
      }
      btn.setAttribute("aria-pressed", String(btn.dataset.recolorSwatch === currentColor));
    }

    this.element.hidden = false;

    const hostW = this.options.host.clientWidth;
    const hostH = this.options.host.clientHeight;
    if (hostW <= 0 || hostH <= 0) return;

    const menuW = this.element.offsetWidth || 280;
    const menuH = this.element.offsetHeight || 42;
    const margin = 8;

    // Editable selection shows a rotate handle 55px above bounds.minY (~45px above anchor.top).
    const topClearance = readOnly ? 12 : 54;
    const preferredTop = anchor.top - menuH - topClearance;
    const belowTop = anchor.bottom + 14;

    let top: number;
    let placement: "above" | "below";
    if (preferredTop >= margin) {
      top = preferredTop;
      placement = "above";
    } else if (belowTop + menuH <= hostH - margin) {
      top = belowTop;
      placement = "below";
    } else {
      top = Math.max(margin, Math.min(hostH - menuH - margin, preferredTop >= 0 ? preferredTop : belowTop));
      placement = top < anchor.top ? "above" : "below";
    }

    const centerX = (anchor.left + anchor.right) / 2;
    const left = Math.max(margin, Math.min(Math.max(margin, hostW - menuW - margin), centerX - menuW / 2));

    this.element.dataset.placement = placement;
    this.element.style.left = `${Math.round(left)}px`;
    this.element.style.top = `${Math.round(top)}px`;
  }

  dispose(): void {
    document.removeEventListener("pointerdown", this.onDocPointerDown);
    this.element.remove();
  }

  private setSwatchesOpen(open: boolean): void {
    this.swatchesOpen = open;
    this.swatchBar.hidden = !open;
    this.recolorBtn.setAttribute("aria-expanded", String(open));
  }
}
