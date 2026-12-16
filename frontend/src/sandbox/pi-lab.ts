/**
 * PC-side Xiao-Pi Math Lab overlay (`小π数学实验台`, Proposal 1 Slice 2a).
 *
 * Hosts expanded interactive Math Scenes (Slice 2a `matrix_stepper`; ready for
 * Slice 2b `vector_space_3d` and `composite` split-pane views) without crowding
 * Xiao-Pi's compact dialogue column or disturbing the main landscape map.
 */
import { t } from "../i18n";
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

export function closePiLab(): void {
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

function mountPiLabOverlay(
  title: string,
  dialogClass: string,
  content: HTMLElement,
): void {
  closePiLab();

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

  topbar.append(brand, closeBtn);

  const body = document.createElement("div");
  body.className = "pi-lab-body";
  body.append(content);

  dialog.append(topbar, body);
  overlay.append(dialog);

  overlay.addEventListener("click", (event) => {
    if (event.target === overlay) closePiLab();
  });

  keyListener = (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      closePiLab();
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
