/**
 * PC-side Xiao-Pi Math Lab overlay (`小π数学实验台`, Proposal 1 Slice 2a).
 *
 * Hosts expanded interactive Math Scenes (Slice 2a `matrix_stepper`; ready for
 * Slice 2b `vector_space_3d` and `composite` split-pane views) without crowding
 * Xiao-Pi's compact dialogue column or disturbing the main landscape map.
 *
 * Also hosts the gym (`openPiLabGym`). There is one overlay at a time: opening anything closes and
 * disposes what was there, and `modeEpoch` lets late async work notice that it is no longer shown.
 */
import { t } from "../i18n";
import { gymAvailable } from "./gym/ipc";
import { createGymPanel, type GymPanelOptions } from "./gym/panel";
import { createPiMascotSvg } from "./pi-mascot";
import {
  renderMathScenePlayer,
  type MathSceneSideAskController,
  type StoredMathScene,
} from "./scene-card";
import {
  renderSageReceiptCard,
  type SageProbeReceipt,
} from "./sage-card";
import {
  renderSketchCard,
  type StoredMathSketch,
} from "./sketch-card";

let activeOverlay: HTMLElement | null = null;
let keyListener: ((event: KeyboardEvent) => void) | null = null;
let disposeContent: (() => void) | null = null;
let modeEpoch = 0;

export function closePiLab(): void {
  modeEpoch += 1;
  const dispose = disposeContent;
  disposeContent = null;
  dispose?.();
  if (keyListener) {
    window.removeEventListener("keydown", keyListener, true);
    keyListener = null;
  }
  if (activeOverlay) {
    activeOverlay.remove();
    activeOverlay = null;
  }
}

export interface OpenPiLabOptions {
  sideAsk?: MathSceneSideAskController;
}

export interface OpenPiLabSketchOptions {
  onRequestFix?: (sketch: StoredMathSketch, errorMessage: string) => void;
}

interface PiLabMountOptions {
  /** Runs once when the overlay closes, whatever closed it. */
  dispose?: () => void;
  /** Returns true when Escape was used inside the content. */
  handleEscape?: () => boolean;
  /** A stray click outside must not drop typed answers. Defaults to true. */
  closeOnBackdrop?: boolean;
  hideGymEntry?: boolean;
}

/** Null when this build cannot open the gym (packaged builds until `feat/gym-2a-play`). */
export function createPiLabGymButton(className: string): HTMLButtonElement | null {
  if (!gymAvailable()) return null;
  const entry = document.createElement("button");
  entry.type = "button";
  entry.className = `pi-lab-gym-entry ${className}`;
  entry.textContent = t("gym.entry.label");
  entry.title = t("gym.entry.title");
  entry.onclick = () => openPiLabGym({ mode: "play" });
  return entry;
}

function mountPiLabOverlay(
  title: string,
  dialogClass: string,
  content: HTMLElement,
  options: PiLabMountOptions = {},
): void {
  closePiLab();
  disposeContent = options.dispose ?? null;

  const overlay = document.createElement("div");
  overlay.className = "pi-lab-overlay";
  overlay.setAttribute("role", "dialog");
  overlay.setAttribute("aria-modal", "true");
  overlay.setAttribute("aria-label", title);

  const dialog = document.createElement("div");
  dialog.className = dialogClass;

  const topbar = document.createElement("div");
  topbar.className = "pi-lab-topbar";

  const brand = document.createElement("div");
  brand.className = "pi-lab-brand";
  const mascotWrap = document.createElement("span");
  mascotWrap.className = "pi-lab-mascot";
  mascotWrap.append(createPiMascotSvg());
  const brandTitle = document.createElement("strong");
  brandTitle.textContent = title;
  brand.append(mascotWrap, brandTitle);

  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "sandbox-dock-icon pi-lab-close";
  closeBtn.textContent = "×";
  closeBtn.title = t("sandbox.scene.closeLab");
  closeBtn.setAttribute("aria-label", t("sandbox.scene.closeLab"));
  closeBtn.onclick = () => closePiLab();

  const actions = document.createElement("div");
  actions.className = "pi-lab-actions";
  const gymEntry = options.hideGymEntry ? null : createPiLabGymButton("sandbox-btn sandbox-btn-quiet");
  if (gymEntry) actions.append(gymEntry);
  actions.append(closeBtn);
  topbar.append(brand, actions);

  const body = document.createElement("div");
  body.className = "pi-lab-body";
  body.append(content);

  dialog.append(topbar, body);
  overlay.append(dialog);

  overlay.addEventListener("click", (event) => {
    if (event.target === overlay && options.closeOnBackdrop !== false) closePiLab();
  });

  keyListener = (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      if (!options.handleEscape?.()) closePiLab();
    }
  };
  window.addEventListener("keydown", keyListener, true);

  document.body.append(overlay);
  activeOverlay = overlay;
  dialog.tabIndex = -1;
  content.focus();
  if (!overlay.contains(document.activeElement)) dialog.focus();
}

export function openPiLab(
  scene: StoredMathScene,
  initialStepIndex = 0,
  options: OpenPiLabOptions = {},
): void {
  const player = renderMathScenePlayer(scene, {
    mode: "lab",
    initialStepIndex,
    sideAsk: options.sideAsk,
  });
  mountPiLabOverlay(
    t("sandbox.scene.labTitle"),
    `pi-lab-dialog${scene.spec.kind === "composite" ? " is-composite" : ""}`,
    player,
  );
}

export function openPiLabSketch(
  sketch: StoredMathSketch,
  options: OpenPiLabSketchOptions = {},
): void {
  const card = renderSketchCard(sketch, {
    mode: "lab",
    onRequestFix: options.onRequestFix
      ? (target, err) => {
          closePiLab();
          options.onRequestFix?.(target, err);
        }
      : undefined,
  });
  mountPiLabOverlay(
    t("sandbox.sketch.labTitle"),
    "pi-lab-dialog is-sketch",
    card,
  );
}

export function openPiLabSage(receipt: SageProbeReceipt): void {
  const card = renderSageReceiptCard(receipt, {
    collapsible: false,
    defaultOpen: true,
  });
  mountPiLabOverlay(
    t("inquiry.experiments.sageLabTitle"),
    "pi-lab-dialog is-sage",
    card,
  );
}

export type OpenPiLabGymOptions = GymPanelOptions;

/**
 * Opens the gym. Learner plays get no side-ask and no dialogue hooks: everything they show comes
 * from the play host. Closing keeps the play on the host, so it can be resumed by `playId`.
 */
export function openPiLabGym(options: OpenPiLabGymOptions): void {
  closePiLab();
  const returnFocus = document.activeElement as HTMLElement | null;
  // `mountPiLabOverlay` closes once more, so the epoch is read after mounting.
  let epoch = -1;
  const panel = createGymPanel(options, () => epoch === modeEpoch);
  mountPiLabOverlay(t("gym.title"), "pi-lab-dialog is-gym", panel.element, {
    dispose: () => {
      panel.dispose();
      if (returnFocus?.isConnected) returnFocus.focus();
    },
    handleEscape: () => panel.handleEscape(),
    closeOnBackdrop: false,
    hideGymEntry: true,
  });
  epoch = modeEpoch;
}
