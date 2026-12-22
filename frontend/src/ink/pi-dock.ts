import { getLocale, t } from "../i18n/core";
import { createPiMascotSvg } from "../sandbox/pi-mascot";
import {
  PI_POSTURES,
  isPiPosture,
  isPiThreadMode,
  postureLabel,
  threadModeLabel,
  type InkClip,
  type InkClipTrayStore,
  type PiAlignmentPosture,
  type PiBadgeState,
  type PiSourceDevice,
  type PiSubmissionDraft,
  type PiThreadMode,
} from "./clips";
import type { ClipArea } from "./canvas";
import { SpeechDictationController } from "./speech";

export type PiDockCorner = "bottom-right" | "bottom-left" | "top-right" | "top-left";

export interface InkPiDockOptions {
  host: HTMLElement;
  store: InkClipTrayStore;
  sourceDevice: PiSourceDevice;
  idPrefix: string;
  storageKeyPrefix: string;
  pinnedTheme?: "obsidian" | "parchment" | "slate";
  currentDocumentId: () => string | undefined;
  onStageArea?: (area: ClipArea) => void;
  onLocateClip?: (clip: InkClip) => void;
  /** Resolve `"busy"` to keep the badge busy until a later `setState`; throw a user-facing Error to reject. */
  onSubmit?: (draft: PiSubmissionDraft) => void | "busy" | Promise<void | "busy">;
  onStatus?: (message: string) => void;
}

const VALID_CORNERS: readonly PiDockCorner[] = ["bottom-right", "bottom-left", "top-right", "top-left"];
const DRAG_THRESHOLD_PX = 6;
const DROP_ZONE_PADDING_PX = 32;

function isCorner(value: unknown): value is PiDockCorner {
  return typeof value === "string" && VALID_CORNERS.includes(value as PiDockCorner);
}

function readStorage(key: string): string | null {
  try { return localStorage.getItem(key); } catch { return null; }
}

function writeStorage(key: string, value: string): void {
  try { localStorage.setItem(key, value); } catch { /* optional preference */ }
}

/**
 * Cross-device Xiao-Pi corner mascot badge, magnetic drop target, and
 * expandable InkClipTray + Posture/Continuity quick-submit popover.
 */
export class InkPiDock {
  readonly dockEl: HTMLDivElement;
  readonly badgeBtn: HTMLButtonElement;
  readonly trayEl: HTMLElement;

  private readonly countEl: HTMLSpanElement;
  private readonly dropPillEl: HTMLSpanElement;
  private readonly trayTitleEl: HTMLElement;
  private readonly trayCountEl: HTMLSpanElement;
  private readonly clearSentBtn: HTMLButtonElement;
  private readonly clearBtn: HTMLButtonElement;
  private readonly closeBtn: HTMLButtonElement;
  private readonly listEl: HTMLDivElement;
  private readonly postureGroupEl: HTMLDivElement;
  private readonly postureButtons = new Map<PiAlignmentPosture, HTMLButtonElement>();
  private readonly postureDescEl: HTMLParagraphElement;
  private readonly threadGroupEl: HTMLDivElement;
  private readonly threadContinueBtn: HTMLButtonElement;
  private readonly threadNewBtn: HTMLButtonElement;
  private readonly saveReceiptBtn: HTMLButtonElement;
  private readonly noteInput: HTMLInputElement;
  private readonly micBtn: HTMLButtonElement;
  private readonly submitBtn: HTMLButtonElement;
  private readonly keyboard = document.createElement("button");
  private readonly captureBar = document.createElement("div");
  private readonly clipStatus = document.createElement("small");
  private readonly feedbackEl: HTMLParagraphElement;
  private readonly speech: SpeechDictationController;
  private speechPrefix = "";

  private corner: PiDockCorner;
  private posture: PiAlignmentPosture;
  private threadMode: PiThreadMode;
  private saveAsReceipt = false;
  private baseState: Exclude<PiBadgeState, "receiving"> = "idle";
  private receiving = false;
  private open = false;
  private submitting = false;
  private receivePulseTimer: number | undefined;
  private suppressNextClick = false;
  private dragState: {
    pointerId: number;
    startClientX: number;
    startClientY: number;
    startLeft: number;
    startTop: number;
    badgeWidth: number;
    badgeHeight: number;
    moved: boolean;
  } | undefined;
  private readonly unsubscribeStore: () => void;
  private readonly onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "Escape" && this.open) {
      event.preventDefault();
      this.setOpen(false);
    }
  };

  constructor(private readonly options: InkPiDockOptions) {
    const savedCorner = readStorage(`${options.storageKeyPrefix}:corner`);
    this.corner = isCorner(savedCorner) ? savedCorner : "bottom-right";

    const savedPosture = readStorage(`${options.storageKeyPrefix}:posture`);
    this.posture = isPiPosture(savedPosture) ? savedPosture : "feynman_align";

    const savedThread = readStorage(`${options.storageKeyPrefix}:thread-mode`);
    this.threadMode = isPiThreadMode(savedThread) ? savedThread : "continue";

    // --- Corner Badge Dock ---
    this.dockEl = document.createElement("div");
    this.dockEl.className = "ink-pi-dock";
    this.dockEl.dataset.corner = this.corner;
    this.dockEl.dataset.state = "idle";

    this.dropPillEl = document.createElement("span");
    this.dropPillEl.className = "ink-pi-drop-pill";
    this.dropPillEl.hidden = true;

    this.badgeBtn = document.createElement("button");
    this.badgeBtn.type = "button";
    this.badgeBtn.id = `${options.idPrefix}-badge`;
    this.badgeBtn.className = "ink-pi-badge";
    this.badgeBtn.setAttribute("aria-expanded", "false");
    this.badgeBtn.setAttribute("aria-controls", `${options.idPrefix}-tray`);
    this.badgeBtn.append(createPiMascotSvg(options.pinnedTheme));

    this.countEl = document.createElement("span");
    this.countEl.className = "ink-pi-count";
    this.countEl.hidden = true;
    this.badgeBtn.append(this.countEl);

    this.dockEl.append(this.dropPillEl, this.badgeBtn);

    // Stop pointer/wheel propagation from dock to canvas.
    this.dockEl.addEventListener("pointerdown", event => event.stopPropagation());
    this.dockEl.addEventListener("mousedown", event => event.stopPropagation());
    this.dockEl.addEventListener("wheel", event => event.stopPropagation());

    this.badgeBtn.addEventListener("pointerdown", event => this.onBadgePointerDown(event));
    this.badgeBtn.addEventListener("pointermove", event => this.onBadgePointerMove(event));
    this.badgeBtn.addEventListener("pointerup", event => this.onBadgePointerUp(event));
    this.badgeBtn.addEventListener("pointercancel", event => this.onBadgePointerUp(event));
    this.badgeBtn.addEventListener("click", () => {
      if (this.suppressNextClick) {
        this.suppressNextClick = false;
        return;
      }
      this.setOpen(!this.open);
    });

    // --- Expandable Clip Tray Popover ---
    this.trayEl = document.createElement("section");
    this.trayEl.id = `${options.idPrefix}-tray`;
    this.trayEl.className = "ink-pi-tray";
    this.trayEl.setAttribute("role", "dialog");
    this.trayEl.dataset.corner = this.corner;
    this.trayEl.hidden = true;

    this.trayEl.addEventListener("pointerdown", event => event.stopPropagation());
    this.trayEl.addEventListener("mousedown", event => event.stopPropagation());
    this.trayEl.addEventListener("wheel", event => event.stopPropagation());

    const header = document.createElement("header");
    header.className = "ink-pi-tray-header";

    const titleWrap = document.createElement("div");
    titleWrap.className = "ink-pi-tray-title-wrap";
    const miniMascot = createPiMascotSvg(options.pinnedTheme);
    miniMascot.setAttribute("width", "26");
    miniMascot.setAttribute("height", "26");
    this.trayTitleEl = document.createElement("strong");
    this.trayTitleEl.className = "ink-pi-tray-title";
    this.trayCountEl = document.createElement("span");
    this.trayCountEl.className = "ink-pi-tray-count";
    this.clipStatus.setAttribute("role", "status");
    this.clipStatus.hidden = true;
    titleWrap.append(miniMascot, this.trayTitleEl, this.trayCountEl);

    const headerActions = document.createElement("div");
    headerActions.className = "ink-pi-tray-header-actions";
    this.clearSentBtn = document.createElement("button");
    this.clearSentBtn.type = "button";
    this.clearSentBtn.className = "ink-pi-ghost-btn";
    this.clearSentBtn.dataset.action = "clear-sent-clips";
    this.clearSentBtn.hidden = true;
    this.clearSentBtn.addEventListener("click", () => {
      this.options.store.clearSent();
    });

    this.clearBtn = document.createElement("button");
    this.clearBtn.type = "button";
    this.clearBtn.className = "ink-pi-ghost-btn";
    this.clearBtn.dataset.action = "clear-clips";
    this.clearBtn.addEventListener("click", () => {
      this.options.store.clear();
      this.setFeedback("");
    });

    this.closeBtn = document.createElement("button");
    this.closeBtn.type = "button";
    this.closeBtn.className = "ink-pi-ghost-btn";
    this.closeBtn.dataset.action = "close-tray";
    this.closeBtn.addEventListener("click", () => this.setOpen(false));

    headerActions.append(this.clearSentBtn, this.clearBtn, this.closeBtn);
    header.append(titleWrap, headerActions);

    this.listEl = document.createElement("div");
    this.listEl.className = "ink-pi-clip-list";

    const composer = document.createElement("div");
    composer.className = "ink-pi-composer";

    this.postureGroupEl = document.createElement("div");
    this.postureGroupEl.className = "ink-pi-postures";
    this.postureGroupEl.setAttribute("role", "group");
    for (const spec of PI_POSTURES) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "ink-pi-posture-chip";
      btn.dataset.posture = spec.id;
      btn.addEventListener("click", () => this.setPosture(spec.id));
      this.postureButtons.set(spec.id, btn);
      this.postureGroupEl.append(btn);
    }

    this.postureDescEl = document.createElement("p");
    this.postureDescEl.className = "ink-pi-posture-desc";

    const controlsRow = document.createElement("div");
    controlsRow.className = "ink-pi-thread-row";

    this.threadGroupEl = document.createElement("div");
    this.threadGroupEl.className = "ink-pi-thread-toggle";
    this.threadGroupEl.setAttribute("role", "group");

    this.threadContinueBtn = document.createElement("button");
    this.threadContinueBtn.type = "button";
    this.threadContinueBtn.className = "ink-pi-thread-btn";
    this.threadContinueBtn.dataset.threadMode = "continue";
    this.threadContinueBtn.addEventListener("click", () => this.setThreadMode("continue"));

    this.threadNewBtn = document.createElement("button");
    this.threadNewBtn.type = "button";
    this.threadNewBtn.className = "ink-pi-thread-btn";
    this.threadNewBtn.dataset.threadMode = "new";
    this.threadNewBtn.addEventListener("click", () => this.setThreadMode("new"));

    this.threadGroupEl.append(this.threadContinueBtn, this.threadNewBtn);

    this.saveReceiptBtn = document.createElement("button");
    this.saveReceiptBtn.type = "button";
    this.saveReceiptBtn.className = "ink-pi-receipt-toggle";
    this.saveReceiptBtn.dataset.action = "toggle-save-receipt";
    this.saveReceiptBtn.setAttribute("aria-pressed", "false");
    this.saveReceiptBtn.addEventListener("click", () => this.setSaveAsReceipt(!this.saveAsReceipt));

    controlsRow.append(this.threadGroupEl, this.saveReceiptBtn);

    const submitRow = document.createElement("div");
    submitRow.className = "ink-pi-submit-row";

    this.noteInput = document.createElement("input");
    this.noteInput.type = "text";
    this.noteInput.className = "ink-pi-note-input";
    this.noteInput.autocomplete = "off";
    this.noteInput.addEventListener("keydown", event => {
      if (event.key === "Enter" && !event.isComposing) {
        event.preventDefault();
        void this.submit();
      }
    });

    this.micBtn = document.createElement("button");
    this.micBtn.type = "button";
    this.micBtn.className = "ink-pi-mic-btn";
    this.micBtn.dataset.action = "voice-dictate";
    this.micBtn.setAttribute("aria-pressed", "false");
    this.micBtn.innerHTML =
      '<svg class="ink-pi-mic-icon" viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' +
      '<rect x="9" y="3" width="6" height="11" rx="3" />' +
      '<path d="M5 11a7 7 0 0 0 14 0" />' +
      '<line x1="12" y1="18" x2="12" y2="21" />' +
      '<line x1="9" y1="21" x2="15" y2="21" />' +
      "</svg>";

    this.speech = new SpeechDictationController({
      getLang: () => (getLocale() === "en" ? "en-US" : "zh-CN"),
      onStarting: starting => {
        this.micBtn.disabled = starting;
        this.micBtn.setAttribute("aria-busy", String(starting));
        if (starting) {
          this.setFeedback("");
          this.micBtn.setAttribute("aria-label", t("ink.pi.micStarting"));
        } else if (!this.speech.isListening()) {
          this.micBtn.setAttribute("aria-label", t("ink.pi.micStartAria"));
        }
      },
      onStateChange: listening => {
        this.micBtn.classList.toggle("is-listening", listening);
        this.micBtn.setAttribute("aria-pressed", String(listening));
        this.micBtn.setAttribute("aria-label", t(listening ? "ink.pi.micStopAria" : "ink.pi.micStartAria"));
        if (listening) {
          this.setFeedback(t("ink.pi.micListening"));
        } else if (this.feedbackEl.textContent === t("ink.pi.micListening")) {
          this.setFeedback("");
        }
      },
      onTranscript: (text, isFinal) => {
        const prefix = this.speechPrefix;
        const needsSpace = Boolean(prefix) && /[A-Za-z0-9]$/.test(prefix) && /^[A-Za-z0-9]/.test(text);
        this.noteInput.value = prefix ? `${prefix}${needsSpace ? " " : ""}${text}` : text;
        if (isFinal) {
          this.noteInput.focus();
          this.noteInput.setSelectionRange(this.noteInput.value.length, this.noteInput.value.length);
        }
      },
      onError: (kind, code) => {
        const reason = code === "aborted" ? t("ink.pi.micStopped")
          : code === "service-not-allowed" ? t("ink.pi.micService")
          : kind === "denied"
          ? t("ink.pi.micDenied")
          : kind === "no_speech"
            ? t("ink.pi.micNoSpeech")
            : t("ink.pi.micUnavailable");
        const msg = reason + " (" + code + ")";
        this.setFeedback(msg);
        this.keyboard.hidden = false;
        this.options.onStatus?.(msg);
      },
    });
    this.micBtn.hidden = !this.speech.isSupported();
    this.micBtn.addEventListener("click", () => {
      if (!this.speech.isListening()) {
        this.speechPrefix = this.noteInput.value.trim();
      }
      this.speech.toggle();
    });

    this.submitBtn = document.createElement("button");
    this.submitBtn.type = "button";
    this.submitBtn.className = "ink-pi-submit-btn";
    this.submitBtn.dataset.action = "submit-pi";
    this.submitBtn.addEventListener("click", () => void this.submit());

    submitRow.append(this.noteInput, this.micBtn, this.submitBtn);

    this.feedbackEl = document.createElement("p");
    this.feedbackEl.className = "ink-pi-feedback";
    this.feedbackEl.setAttribute("role", "status");
    this.feedbackEl.hidden = true;

    const feedbackRow = document.createElement("div");
    feedbackRow.className = "ink-pi-feedback-row";
    this.keyboard.type = "button";
    this.keyboard.hidden = true;
    this.keyboard.onclick = () => this.noteInput.focus();
    feedbackRow.append(this.feedbackEl, this.keyboard);
    composer.append(this.postureGroupEl, this.postureDescEl, controlsRow, submitRow, feedbackRow);
    this.captureBar.className = "ink-pi-capture";
    this.trayEl.append(header, this.captureBar, this.listEl, composer);

    options.host.append(this.dockEl, this.trayEl);
    this.unsubscribeStore = options.store.subscribe(() => this.render());
    window.addEventListener("keydown", this.onKeyDown);

    this.refreshCopy();
    this.render();
  }

  /**
   * Checks whether viewport coordinates `(clientX, clientY)` fall within
   * Xiao-Pi's magnetic corner drop zone (or the open clip tray).
   */
  hitTestDropZone(clientX: number, clientY: number): boolean {
    const badgeRect = this.badgeBtn.getBoundingClientRect();
    if (badgeRect.width > 0 && badgeRect.height > 0) {
      if (
        clientX >= badgeRect.left - DROP_ZONE_PADDING_PX &&
        clientX <= badgeRect.right + DROP_ZONE_PADDING_PX &&
        clientY >= badgeRect.top - DROP_ZONE_PADDING_PX &&
        clientY <= badgeRect.bottom + DROP_ZONE_PADDING_PX
      ) {
        return true;
      }
    }
    if (this.open) {
      const trayRect = this.trayEl.getBoundingClientRect();
      if (
        trayRect.width > 0 &&
        trayRect.height > 0 &&
        clientX >= trayRect.left &&
        clientX <= trayRect.right &&
        clientY >= trayRect.top &&
        clientY <= trayRect.bottom
      ) {
        return true;
      }
    }
    return false;
  }

  setReceiving(active: boolean): void {
    if (this.receiving === active) return;
    this.receiving = active;
    this.dropPillEl.hidden = !active;
    this.syncVisualState();
  }

  setState(state: Exclude<PiBadgeState, "receiving">): void {
    this.baseState = state;
    this.syncVisualState();
  }

  pulseReceived(): void {
    this.dockEl.classList.remove("is-just-received");
    void this.dockEl.offsetWidth;
    this.dockEl.classList.add("is-just-received");
    if (this.receivePulseTimer !== undefined) window.clearTimeout(this.receivePulseTimer);
    this.receivePulseTimer = window.setTimeout(() => {
      this.dockEl.classList.remove("is-just-received");
      this.receivePulseTimer = undefined;
    }, 450);
  }

  setOpen(open: boolean): void {
    this.open = open;
    this.trayEl.hidden = !open;
    this.badgeBtn.setAttribute("aria-expanded", String(open));
    this.dockEl.classList.toggle("is-open", open);
    if (!open) this.speech.abort();
    if (open) {
      this.micBtn.hidden = !this.speech.isSupported();
      if (this.micBtn.hidden) this.keyboard.hidden = false;
      this.render();
    }
  }

  isOpen(): boolean {
    return this.open;
  }

  getCorner(): PiDockCorner {
    return this.corner;
  }

  getPosture(): PiAlignmentPosture {
    return this.posture;
  }

  getThreadMode(): PiThreadMode {
    return this.threadMode;
  }

  isSaveAsReceipt(): boolean {
    return this.saveAsReceipt;
  }

  composing(): boolean {
    return this.submitting || !!this.noteInput.value.trim() || this.speech.isListening();
  }

  setClipStatus(message: string): void {
    this.clipStatus.hidden = !message;
    this.clipStatus.textContent = message;
  }

  setFeedback(message: string): void {
    this.keyboard.hidden = true;
    this.feedbackEl.textContent = message;
    this.feedbackEl.hidden = !message;
  }

  refreshCopy(): void {
    this.badgeBtn.title = t("ink.pi.badgeTitle");
    this.dropPillEl.textContent = t("ink.pi.dropHint");
    this.trayEl.setAttribute("aria-label", t("ink.pi.trayAria"));
    this.trayTitleEl.textContent = t("ink.pi.trayTitle");
    this.clearSentBtn.textContent = t("ink.pi.trayClearSent");
    this.clearSentBtn.title = t("ink.pi.trayClearSentTitle");
    this.clearBtn.textContent = t("ink.pi.trayClear");
    this.closeBtn.textContent = t("ink.pi.trayClose");
    this.postureGroupEl.setAttribute("aria-label", t("ink.pi.postureGroupAria"));
    for (const spec of PI_POSTURES) {
      const btn = this.postureButtons.get(spec.id);
      if (!btn) continue;
      btn.textContent = t(spec.labelKey);
      btn.title = t(spec.descKey);
    }
    this.threadGroupEl.setAttribute("aria-label", t("ink.pi.threadGroupAria"));
    this.threadContinueBtn.textContent = t("ink.pi.thread.continue");
    this.threadNewBtn.textContent = t("ink.pi.thread.new");
    this.saveReceiptBtn.textContent = t("ink.pi.saveAsReceipt");
    this.saveReceiptBtn.title = t("ink.pi.saveAsReceiptTitle");
    this.saveReceiptBtn.setAttribute("aria-label", t("ink.pi.saveAsReceipt"));
    this.noteInput.placeholder = t("ink.pi.notePlaceholder");
    this.noteInput.setAttribute("aria-label", t("ink.pi.noteAria"));
    this.captureBar.replaceChildren();
    if (this.options.onStageArea) {
      for (const [area, key] of [["selection", "stageSelection"], ["viewport", "stageViewport"], ["page", "stagePage"]] as const) {
        const add = document.createElement("button");
        add.type = "button";
        add.className = "ink-pi-ghost-btn";
        add.textContent = t(`ink.pi.${key}`);
        add.dataset.action = "stage-" + area;
        add.onclick = () => this.options.onStageArea?.(area);
        this.captureBar.append(add);
      }
    }
    this.captureBar.append(this.clipStatus);
    this.keyboard.textContent = t("ink.pi.keyboard");
    this.micBtn.title = t("ink.pi.micTitle");
    this.micBtn.setAttribute("aria-label", t(this.speech.isListening() ? "ink.pi.micStopAria" : "ink.pi.micStartAria"));
    this.render();
  }

  render(): void {
    const clips = this.options.store.all();
    const total = clips.length;
    const checkedCount = clips.filter(clip => clip.checked).length;
    const sentCount = clips.filter(clip => Boolean(clip.last_sent_at)).length;

    this.badgeBtn.setAttribute("aria-label", t("ink.pi.badgeAria", { count: total }));
    this.countEl.textContent = String(total);
    this.countEl.hidden = total === 0;
    this.countEl.classList.toggle("is-all-sent", total > 0 && checkedCount === 0);
    this.trayCountEl.textContent = t("ink.pi.trayCount", { count: total });
    this.clearSentBtn.hidden = sentCount === 0;
    this.clearBtn.disabled = total === 0;

    // Posture chips
    for (const spec of PI_POSTURES) {
      const btn = this.postureButtons.get(spec.id);
      if (!btn) continue;
      const active = spec.id === this.posture;
      btn.classList.toggle("is-active", active);
      btn.setAttribute("aria-pressed", String(active));
      if (active) this.postureDescEl.textContent = t(spec.descKey);
    }

    // Thread mode toggle & receipt option
    this.threadContinueBtn.classList.toggle("is-active", this.threadMode === "continue");
    this.threadContinueBtn.setAttribute("aria-pressed", String(this.threadMode === "continue"));
    this.threadNewBtn.classList.toggle("is-active", this.threadMode === "new");
    this.threadNewBtn.setAttribute("aria-pressed", String(this.threadMode === "new"));
    this.saveReceiptBtn.classList.toggle("is-active", this.saveAsReceipt);
    this.saveReceiptBtn.setAttribute("aria-pressed", String(this.saveAsReceipt));

    // Submit CTA label
    this.submitBtn.textContent = checkedCount > 0
      ? t("ink.pi.submitWithCount", { count: checkedCount })
      : t("ink.pi.submit");

    // Clip list
    // Keep a live label editor through incoming tablet/desktop updates.
    const editing = this.listEl.querySelector<HTMLInputElement>(".ink-clip-label-input:focus");
    if (editing) {
      editing.onblur = () => queueMicrotask(() => this.render());
      return;
    }
    this.listEl.replaceChildren();
    if (!clips.length) {
      const empty = document.createElement("p");
      empty.className = "ink-pi-empty";
      empty.textContent = t("ink.pi.trayEmpty");
      this.listEl.append(empty);
      return;
    }

    const activeDocId = this.options.currentDocumentId();
    for (const clip of clips) {
      this.listEl.append(this.buildClipCard(clip, activeDocId));
    }
  }

  dispose(): void {
    this.speech.dispose();
    this.unsubscribeStore();
    window.removeEventListener("keydown", this.onKeyDown);
    if (this.receivePulseTimer !== undefined) window.clearTimeout(this.receivePulseTimer);
    this.dockEl.remove();
    this.trayEl.remove();
  }

  private buildClipCard(clip: InkClip, activeDocId: string | undefined): HTMLElement {
    const card = document.createElement("article");
    card.className = "ink-clip-card";
    card.dataset.clipId = clip.clip_id;
    card.classList.toggle("is-unchecked", !clip.checked);
    card.classList.toggle("is-sent", Boolean(clip.last_sent_at));

    const check = document.createElement("input");
    check.type = "checkbox";
    check.className = "ink-clip-check";
    check.checked = clip.checked;
    check.setAttribute("aria-label", t("ink.pi.clipIncludeAria"));
    check.addEventListener("change", () => {
      this.options.store.setChecked(clip.clip_id, check.checked);
    });

    const thumbBtn = document.createElement("button");
    thumbBtn.type = "button";
    thumbBtn.className = "ink-clip-thumb-btn";
    thumbBtn.title = t("ink.pi.clipLocateTitle");
    thumbBtn.addEventListener("click", () => this.options.onLocateClip?.(clip));
    if (clip.thumbnail_data_url) {
      const img = document.createElement("img");
      img.className = "ink-clip-thumb";
      img.src = clip.thumbnail_data_url;
      img.alt = clip.label;
      thumbBtn.append(img);
    } else {
      const placeholder = document.createElement("span");
      placeholder.className = "ink-clip-thumb-fallback";
      placeholder.textContent = t("ink.pi.clipStrokes", { count: clip.stroke_ids.length });
      thumbBtn.append(placeholder);
    }

    const metaCol = document.createElement("div");
    metaCol.className = "ink-clip-meta-col";

    const labelInput = document.createElement("input");
    labelInput.type = "text";
    labelInput.className = "ink-clip-label-input";
    labelInput.value = clip.label;
    labelInput.maxLength = 60;
    labelInput.placeholder = t("ink.pi.clipLabelPlaceholder");
    labelInput.setAttribute("aria-label", t("ink.pi.clipLabelAria"));
    let originalLabel = clip.label;
    labelInput.addEventListener("focus", () => { originalLabel = labelInput.value; });
    labelInput.addEventListener("keydown", event => {
      if (event.key === "Enter") {
        event.preventDefault();
        labelInput.blur();
      } else if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        labelInput.value = originalLabel;
        labelInput.blur();
      }
    });
    labelInput.addEventListener("blur", () => {
      const trimmed = labelInput.value.trim();
      if (!trimmed) {
        labelInput.value = originalLabel;
        return;
      }
      if (trimmed !== clip.label) {
        this.options.store.rename(clip.clip_id, trimmed);
      }
    });

    const metaRow = document.createElement("div");
    metaRow.className = "ink-clip-meta-row";
    const info = document.createElement("span");
    info.className = "ink-clip-meta-text";
    info.textContent = `${t("ink.pi.clipPage", { page: clip.page_index })} · ${t("ink.pi.clipStrokes", { count: clip.stroke_ids.length })}`;
    metaRow.append(info);

    if (clip.last_sent_at) {
      const sentTag = document.createElement("span");
      sentTag.className = "ink-clip-sent-badge";
      sentTag.textContent = (clip.sent_count ?? 1) > 1
        ? t("ink.pi.clipSentCountBadge", { count: clip.sent_count ?? 1 })
        : t("ink.pi.clipSentBadge");
      metaRow.append(sentTag);
    }

    if (activeDocId && clip.document_id !== activeDocId) {
      const otherTag = document.createElement("span");
      otherTag.className = "ink-clip-other-doc";
      otherTag.textContent = clip.document_title || t("ink.pi.clipOtherDoc");
      otherTag.title = clip.document_title || t("ink.pi.clipOtherDoc");
      metaRow.append(otherTag);
    }

    if (clip.colors.length) {
      const dots = document.createElement("span");
      dots.className = "ink-clip-colors";
      for (const color of clip.colors.slice(0, 5)) {
        const dot = document.createElement("span");
        dot.className = "ink-clip-color-dot";
        dot.style.background = color;
        dots.append(dot);
      }
      metaRow.append(dots);
    }

    metaCol.append(labelInput, metaRow);

    const removeBtn = document.createElement("button");
    removeBtn.type = "button";
    removeBtn.className = "ink-clip-remove";
    removeBtn.textContent = "×";
    removeBtn.setAttribute("aria-label", t("ink.pi.clipRemoveAria"));
    removeBtn.title = t("ink.pi.clipRemoveAria");
    removeBtn.addEventListener("click", () => {
      this.options.store.remove(clip.clip_id);
    });

    card.append(check, thumbBtn, metaCol, removeBtn);
    return card;
  }

  private setPosture(posture: PiAlignmentPosture): void {
    this.posture = posture;
    writeStorage(`${this.options.storageKeyPrefix}:posture`, posture);
    this.render();
  }

  private setThreadMode(mode: PiThreadMode): void {
    this.threadMode = mode;
    writeStorage(`${this.options.storageKeyPrefix}:thread-mode`, mode);
    this.render();
  }

  private setSaveAsReceipt(enabled: boolean): void {
    this.saveAsReceipt = enabled;
    this.render();
  }

  private syncVisualState(): void {
    const effective: PiBadgeState = this.receiving ? "receiving" : this.baseState;
    this.dockEl.dataset.state = effective;
    this.dockEl.classList.toggle("is-receiving", this.receiving);
    this.dockEl.classList.toggle("is-busy", !this.receiving && this.baseState === "busy");
    this.dockEl.classList.toggle("is-ready", !this.receiving && this.baseState === "ready");
  }

  /**
   * Direct-send shortcut triggered from the lasso micro-menu's `[ 直发小π ]`:
   * sends ONLY this single captured clip immediately with the current default
   * posture and `continue` thread mode, never dragging along unrelated staged
   * clips. If the submission is rejected, opens the tray so the saved clip and
   * reason are immediately visible.
   */
  async submitDirect(clip: InkClip): Promise<boolean> {
    this.speech.abort();
    const draft: PiSubmissionDraft = {
      posture: this.posture,
      thread_mode: "continue",
      source_device: this.options.sourceDevice,
      clips: [clip],
      user_note: "",
      submitted_at: new Date().toISOString(),
    };
    return this.dispatchDraft(draft, { clearNoteOnSuccess: false, openTrayOnError: true });
  }

  private async submit(): Promise<void> {
    this.speech.abort();
    const clips = this.options.store.checked();
    const note = this.noteInput.value.trim();
    if (!clips.length && !note) {
      const msg = t("ink.pi.statusEmptySubmit");
      this.setFeedback(msg);
      this.options.onStatus?.(msg);
      return;
    }

    const draft: PiSubmissionDraft = {
      posture: this.posture,
      thread_mode: this.threadMode,
      source_device: this.options.sourceDevice,
      clips,
      user_note: note,
      submitted_at: new Date().toISOString(),
      ...(this.saveAsReceipt ? { save_as_receipt: true } : {}),
    };
    await this.dispatchDraft(draft, { clearNoteOnSuccess: true, openTrayOnError: false });
  }

  private async dispatchDraft(
    draft: PiSubmissionDraft,
    behavior: { clearNoteOnSuccess: boolean; openTrayOnError: boolean },
  ): Promise<boolean> {
    if (this.options.onSubmit) {
      if (this.submitting) return false;
      this.submitting = true;
      const wasBusy = this.baseState === "busy";
      this.setState("busy");
      this.submitBtn.disabled = true;
      try {
        const result = await this.options.onSubmit(draft);
        if (behavior.clearNoteOnSuccess && this.noteInput.value.trim() === draft.user_note) this.noteInput.value = "";
        if (result !== "busy") this.setState("ready");
        return true;
      } catch (error) {
        // Rejected: the draft (clips and note) stays for another try; an
        // earlier round that is still running keeps the badge busy.
        this.setState(wasBusy ? "busy" : "idle");
        const msg = error instanceof Error ? error.message : String(error);
        this.setFeedback(msg);
        this.options.onStatus?.(msg);
        if (behavior.openTrayOnError) this.setOpen(true);
        return false;
      } finally {
        this.submitting = false;
        this.submitBtn.disabled = false;
      }
    }

    // Slice 1a decoupled seam: emit a well-typed event for Slice 1b WSS / Tauri IPC handlers.
    window.dispatchEvent(new CustomEvent<PiSubmissionDraft>("mathscape:pi-ink-submit", { detail: draft }));
    this.setState("ready");
    const msg = t("ink.pi.statusReadySlice1b", {
      clips: draft.clips.length,
      posture: postureLabel(draft.posture),
      thread: threadModeLabel(draft.thread_mode),
    });
    this.setFeedback(msg);
    this.options.onStatus?.(msg);
    return true;
  }

  private onBadgePointerDown(event: PointerEvent): void {
    if (event.button !== 0 && event.pointerType === "mouse") return;
    const hostRect = this.options.host.getBoundingClientRect();
    const dockRect = this.dockEl.getBoundingClientRect();
    this.dragState = {
      pointerId: event.pointerId,
      startClientX: event.clientX,
      startClientY: event.clientY,
      startLeft: dockRect.left - hostRect.left,
      startTop: dockRect.top - hostRect.top,
      badgeWidth: dockRect.width || 56,
      badgeHeight: dockRect.height || 56,
      moved: false,
    };
    try { this.badgeBtn.setPointerCapture(event.pointerId); } catch { /* synthetic pointers */ }
  }

  private onBadgePointerMove(event: PointerEvent): void {
    if (!this.dragState || event.pointerId !== this.dragState.pointerId) return;
    const dx = event.clientX - this.dragState.startClientX;
    const dy = event.clientY - this.dragState.startClientY;
    if (!this.dragState.moved) {
      if (Math.hypot(dx, dy) < DRAG_THRESHOLD_PX) return;
      this.dragState.moved = true;
      this.dockEl.classList.add("is-dragging");
    }
    const hostW = this.options.host.clientWidth;
    const hostH = this.options.host.clientHeight;
    const pad = 10;
    const left = Math.max(pad, Math.min(Math.max(pad, hostW - this.dragState.badgeWidth - pad), this.dragState.startLeft + dx));
    const top = Math.max(pad, Math.min(Math.max(pad, hostH - this.dragState.badgeHeight - pad), this.dragState.startTop + dy));
    this.dockEl.style.left = `${Math.round(left)}px`;
    this.dockEl.style.top = `${Math.round(top)}px`;
    this.dockEl.style.right = "auto";
    this.dockEl.style.bottom = "auto";
  }

  private onBadgePointerUp(event: PointerEvent): void {
    if (!this.dragState || event.pointerId !== this.dragState.pointerId) return;
    const state = this.dragState;
    this.dragState = undefined;
    try { this.badgeBtn.releasePointerCapture(event.pointerId); } catch { /* already released */ }
    if (!state.moved) return;

    const hostW = this.options.host.clientWidth || 1;
    const hostH = this.options.host.clientHeight || 1;
    const currentLeft = Number.parseFloat(this.dockEl.style.left) || state.startLeft;
    const currentTop = Number.parseFloat(this.dockEl.style.top) || state.startTop;
    const centerX = currentLeft + state.badgeWidth / 2;
    const centerY = currentTop + state.badgeHeight / 2;

    const vertical = centerY < hostH / 2 ? "top" : "bottom";
    const horizontal = centerX < hostW / 2 ? "left" : "right";
    const nextCorner = `${vertical}-${horizontal}` as PiDockCorner;

    this.dockEl.classList.remove("is-dragging");
    this.dockEl.style.left = "";
    this.dockEl.style.top = "";
    this.dockEl.style.right = "";
    this.dockEl.style.bottom = "";
    this.corner = nextCorner;
    this.dockEl.dataset.corner = nextCorner;
    this.trayEl.dataset.corner = nextCorner;
    writeStorage(`${this.options.storageKeyPrefix}:corner`, nextCorner);
    this.suppressNextClick = true;
  }
}
