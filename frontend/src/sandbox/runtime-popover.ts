import { t } from "../i18n/core";
import { createPiIcon } from "./pi-icons";

export interface RuntimePopoverElements {
  backendRow: HTMLElement;
  backendSelect: HTMLSelectElement;
  modelRow: HTMLElement;
  modelSelect: HTMLSelectElement;
  effortRow: HTMLElement;
  effortSelect: HTMLSelectElement;
  modelHint: HTMLElement;
}

/**
 * Compact Kettu-style model & reasoning capsule placed in the composer toolbar.
 * Moves the bulky 3-row `<select>` stack out of the permanent top header so the
 * dialogue viewport stays calm and spacious, while keeping the native `<select>`
 * controls one click away inside a keyboard-accessible popover.
 */
export class RuntimePopover {
  readonly root = document.createElement("div");
  readonly trigger = document.createElement("button");
  readonly popover = document.createElement("div");
  private readonly label = document.createElement("span");
  private openState = false;

  constructor(private readonly controls: RuntimePopoverElements) {
    this.root.className = "pi-runtime";

    this.trigger.type = "button";
    this.trigger.className = "pi-runtime-trigger";
    this.trigger.setAttribute("aria-label", t("sandbox.runtime.buttonAria"));
    this.trigger.setAttribute("aria-haspopup", "dialog");
    this.trigger.setAttribute("aria-expanded", "false");
    this.label.className = "pi-runtime-label";
    this.label.textContent = t("sandbox.runtime.detectingShort");
    this.trigger.append(
      createPiIcon("sliders", "pi-svg-icon pi-runtime-icon"),
      this.label,
      createPiIcon("chevron-down", "pi-svg-icon pi-runtime-chevron"),
    );
    this.trigger.onclick = () => (this.openState ? this.close() : this.open());

    this.popover.className = "pi-runtime-popover";
    this.popover.hidden = true;
    this.popover.setAttribute("role", "dialog");
    this.popover.setAttribute("aria-label", t("sandbox.runtime.heading"));

    const head = document.createElement("div");
    head.className = "pi-runtime-head";
    const title = document.createElement("span");
    title.className = "pi-runtime-heading";
    title.textContent = t("sandbox.runtime.heading");
    const closeBtn = document.createElement("button");
    closeBtn.type = "button";
    closeBtn.className = "pi-runtime-close";
    closeBtn.setAttribute("aria-label", t("sandbox.scene.sideAsk.close"));
    closeBtn.append(createPiIcon("close"));
    closeBtn.onclick = () => this.close(true);
    head.append(title, closeBtn);

    const fields = document.createElement("div");
    fields.className = "pi-runtime-fields";
    fields.append(
      controls.backendRow,
      controls.modelRow,
      controls.effortRow,
      controls.modelHint,
    );
    this.popover.append(head, fields);
    this.root.append(this.trigger, this.popover);

    this.popover.addEventListener("keydown", (event) => {
      if (event.isComposing || event.keyCode === 229) return;
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        this.close(true);
      }
    });

    document.addEventListener("pointerdown", (event) => {
      if (!this.openState) return;
      const target = event.target;
      if (target instanceof Node && !this.root.contains(target)) {
        this.close(false);
      }
    });
  }

  get isOpen(): boolean {
    return this.openState;
  }

  open(): void {
    if (this.openState) return;
    this.openState = true;
    this.popover.hidden = false;
    this.trigger.setAttribute("aria-expanded", "true");
    this.root.classList.add("is-open");
  }

  close(restoreFocus = false): void {
    if (!this.openState) return;
    this.openState = false;
    this.popover.hidden = true;
    this.trigger.setAttribute("aria-expanded", "false");
    this.root.classList.remove("is-open");
    if (restoreFocus) this.trigger.focus();
  }

  /** Refresh the compact capsule summary from the current `<select>` values. */
  syncSummary(unavailable = false): void {
    const { backendSelect, modelRow, modelSelect, effortRow, effortSelect } = this.controls;
    if (unavailable) {
      this.label.textContent = t("sandbox.runtime.unavailableShort");
      this.trigger.title = this.label.textContent;
      return;
    }
    const backendOpt = backendSelect.selectedOptions[0]?.textContent?.trim() ?? "";
    const backendShort = backendOpt.replace(/（.*）|\(.*\)/g, "").trim();
    const modelOpt = !modelRow.hidden ? modelSelect.selectedOptions[0]?.textContent?.trim() ?? "" : "";
    const modelShort = shortenModelLabel(modelOpt || modelSelect.value);
    const effortOpt =
      !effortRow.hidden && effortSelect.value
        ? effortSelect.value
        : "";
    const parts = [modelShort || backendShort, modelShort && backendShort ? "" : "", effortOpt]
      .filter(Boolean);
    const summary =
      parts.length > 0
        ? (modelShort && backendShort && backendSelect.value !== "codex"
            ? [backendShort, ...parts].join(" · ")
            : parts.join(" · "))
        : backendShort || t("sandbox.runtime.detectingShort");
    this.label.textContent = summary;
    const fullParts = [backendShort, modelOpt, !effortRow.hidden ? effortSelect.selectedOptions[0]?.textContent?.trim() ?? "" : ""]
      .filter(Boolean);
    this.trigger.title = fullParts.join(" · ") || summary;
  }
}

function shortenModelLabel(raw: string): string {
  if (!raw) return "";
  // Trim verbose vendor suffix after ` · ` or parenthetical slug when display name exists.
  const first = raw.split(" · ")[0]?.trim() ?? raw;
  return first.length > 26 ? first.slice(0, 25) + "…" : first;
}
