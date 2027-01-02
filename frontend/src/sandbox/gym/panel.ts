/**
 * Gym overlay content for `pi-lab.ts`. Each mode has its own controller and they never share a
 * DOM tree, so research output cannot sit next to a learner's problem.
 */
import { t, type MessageKey } from "../../i18n";
import type { PlayMemory } from "./controller";
import { el } from "./dom";
import "./gym.css";
import { resolveGymPlayHost } from "./ipc";
import { GymReader } from "./reader";
import type { PacketHandle, PlayId } from "./types";

export type GymMode = "play" | "research";

export interface GymPanelOptions {
  readonly mode: GymMode;
  readonly playId?: PlayId;
  readonly packetHandle?: PacketHandle;
}

export interface GymPanel {
  readonly element: HTMLElement;
  /** True when the key was used inside the panel and the overlay must stay open. */
  handleEscape(): boolean;
  dispose(): void;
}

const playMemory: PlayMemory = new Map();

/**
 * `isCurrent` compares the caller's mode epoch. The host loads asynchronously, so the overlay may
 * already be closed, or showing something else, when it arrives.
 */
export function createGymPanel(options: GymPanelOptions, isCurrent: () => boolean): GymPanel {
  const element = el("div", "gym-root");
  element.tabIndex = -1;
  element.dataset.gymMode = options.mode;
  // Map and reader shortcuts listen on document; keys typed here stay here.
  const contain = (event: KeyboardEvent) => event.stopPropagation();
  element.addEventListener("keydown", contain);

  let reader: GymReader | null = null;
  const show = (key: MessageKey) => element.replaceChildren(el("p", "gym-muted", t(key)));

  if (options.mode === "research") {
    show("gym.research.unavailable");
  } else {
    show("gym.loading");
    void resolveGymPlayHost().then(
      (host) => {
        if (!isCurrent()) return;
        if (!host) return show("gym.unavailable");
        reader = new GymReader(host, playMemory);
        element.replaceChildren(reader.element);
        void reader.start(options);
      },
      () => {
        if (isCurrent()) show("gym.unavailable");
      },
    );
  }

  return {
    element,
    handleEscape: () => reader?.handleEscape() ?? false,
    dispose: () => {
      element.removeEventListener("keydown", contain);
      reader?.dispose();
      reader = null;
    },
  };
}
