/**
 * Multi-excerpt proof annotation tray and floating selection pill (PI-3).
 *
 * Lets a reader highlight multiple spots across a long proof (each keeping
 * clean `$...$` / `$$...$$` LaTeX and canonical `@` cite IDs), attach a short
 * question to each spot, and merge them into one structured follow-up prompt.
 */
import { t } from "../i18n/core";
import { extractDialogueSelectionMarkdown } from "./formula-copy";
import { createPiIcon } from "./pi-icons";

export interface ProofAnnotation {
  id: string;
  excerpt: string;
  note: string;
  messageKey?: string;
}

const MAX_EXCERPT_CHARS = 600;
const MAX_ANNOTATIONS = 12;

function trimExcerpt(raw: string): string {
  const clean = raw.trim();
  if (clean.length <= MAX_EXCERPT_CHARS) return clean;
  return `${clean.slice(0, MAX_EXCERPT_CHARS - 1).trimEnd()}…`;
}

function previewExcerpt(raw: string, maxLen = 78): string {
  const single = raw.replace(/\s+/g, " ").trim();
  const chars = Array.from(single);
  return chars.length > maxLen ? `${chars.slice(0, maxLen).join("")}…` : single;
}

/**
 * Formats one or more annotated excerpts into a structured Markdown follow-up
 * prompt that keeps every formula (`$...$` / `$$...$$`) and cite ID intact.
 */
export function formatAnnotationsPrompt(items: readonly ProofAnnotation[]): string {
  const valid = items.filter((item) => item.excerpt.trim().length > 0);
  if (valid.length === 0) return "";
  if (valid.length === 1) {
    const only = valid[0];
    const quote = only.excerpt.trim().replace(/^/gm, "> ");
    const note = only.note.trim() || t("sandbox.annot.defaultNote");
    return `${quote}\n\n${note}`;
  }
  const header = t("sandbox.annot.batchHeader", { count: valid.length });
  const blocks = valid.map((item, idx) => {
    const quotedLines = item.excerpt
      .trim()
      .split("\n")
      .map((line) => (line ? `> ${line}` : ">"))
      .join("\n   ");
    const note = item.note.trim() || t("sandbox.annot.defaultNote");
    return `${idx + 1}. ${quotedLines}\n   ${t("sandbox.annot.questionPrefix")}${note}`;
  });
  return `${header}\n\n${blocks.join("\n\n")}`;
}

function elementOf(node: Node): Element | null {
  return node instanceof Element ? node : node.parentElement;
}

/** Extracts selected text/TeX/cite-IDs strictly from an assistant reply body. */
export function captureAssistantSelection(
  log: HTMLElement,
): { excerpt: string; messageKey?: string; rect: DOMRect } | null {
  const selection = log.ownerDocument.getSelection();
  if (!selection || selection.isCollapsed || selection.rangeCount !== 1) return null;
  const range = selection.getRangeAt(0);
  const common = elementOf(range.commonAncestorContainer);
  const body = common?.closest<HTMLElement>(".sandbox-line.role-agent > .sandbox-line-text");
  if (!body || !log.contains(body)) return null;
  const text = extractDialogueSelectionMarkdown(range) ?? selection.toString().trim();
  const excerpt = trimExcerpt(text);
  if (!excerpt) return null;
  const row = body.closest<HTMLElement>("[data-message-key]");
  const rect = range.getBoundingClientRect();
  return {
    excerpt,
    messageKey: row?.dataset.messageKey || undefined,
    rect,
  };
}

export interface ProofAnnotationsCallbacks {
  log: HTMLElement;
  dockBody: HTMLElement;
  isAvailable: () => boolean;
  onInsertDraft: (prompt: string) => boolean;
  onSendCombined: (prompt: string) => boolean;
  onJumpMessage: (messageKey: string) => void;
  onQuoteSingle: (excerpt: string) => void;
  onExcerptSelection?: (excerpt: string, messageKey?: string) => void;
  onToast: (message: string, tone?: "success" | "error") => void;
}

let annotSeq = 0;

export class ProofAnnotations {
  readonly tray: HTMLElement;
  readonly selectionPill: HTMLDivElement;
  private readonly byThread = new Map<string, ProofAnnotation[]>();
  private threadId = "";
  private pendingFocusId: string | null = null;
  private readonly headTitle: HTMLSpanElement;
  private readonly insertBtn: HTMLButtonElement;
  private readonly sendBtn: HTMLButtonElement;
  private readonly clearBtn: HTMLButtonElement;
  private readonly listEl: HTMLOListElement;
  private readonly onSelectionChange: () => void;
  private readonly onLogScroll: () => void;

  constructor(private readonly cb: ProofAnnotationsCallbacks) {
    this.tray = document.createElement("section");
    this.tray.className = "pi-annot-tray";
    this.tray.setAttribute("aria-label", t("sandbox.annot.trayAria"));
    this.tray.hidden = true;

    const head = document.createElement("div");
    head.className = "pi-annot-head";
    this.headTitle = document.createElement("span");
    this.headTitle.className = "pi-annot-title";

    const headActions = document.createElement("div");
    headActions.className = "pi-annot-actions";

    this.insertBtn = document.createElement("button");
    this.insertBtn.type = "button";
    this.insertBtn.className = "sandbox-btn sandbox-btn-quiet pi-annot-btn pi-annot-insert";
    this.insertBtn.textContent = t("sandbox.annot.toDraft");
    this.insertBtn.onclick = () => this.flush(false);

    this.sendBtn = document.createElement("button");
    this.sendBtn.type = "button";
    this.sendBtn.className = "sandbox-btn sandbox-btn-primary pi-annot-btn pi-annot-send";
    this.sendBtn.textContent = t("sandbox.annot.sendAll");
    this.sendBtn.onclick = () => this.flush(true);

    this.clearBtn = document.createElement("button");
    this.clearBtn.type = "button";
    this.clearBtn.className = "sandbox-btn sandbox-btn-quiet pi-annot-btn pi-annot-clear";
    this.clearBtn.textContent = t("sandbox.annot.clear");
    this.clearBtn.onclick = () => {
      this.byThread.delete(this.threadId);
      this.render();
    };

    headActions.append(this.insertBtn, this.sendBtn, this.clearBtn);
    head.append(this.headTitle, headActions);

    this.listEl = document.createElement("ol");
    this.listEl.className = "pi-annot-list";
    this.tray.append(head, this.listEl);

    // Floating compact selection pill inside `.sandbox-dock-body`
    this.selectionPill = document.createElement("div");
    this.selectionPill.className = "pi-sel-pill";
    this.selectionPill.setAttribute("role", "toolbar");
    this.selectionPill.setAttribute("aria-label", t("sandbox.annot.selectionBarAria"));
    this.selectionPill.hidden = true;

    const addBtn = document.createElement("button");
    addBtn.type = "button";
    addBtn.className = "pi-sel-pill-btn pi-sel-annotate";
    addBtn.append(createPiIcon("annotate"), document.createTextNode(t("sandbox.annot.addFromSelection")));
    // Keep browser selection intact until click captures it.
    addBtn.addEventListener("mousedown", (event) => event.preventDefault());
    addBtn.onclick = () => this.captureFromSelection();

    const quoteBtn = document.createElement("button");
    quoteBtn.type = "button";
    quoteBtn.className = "pi-sel-pill-btn pi-sel-quote";
    quoteBtn.append(createPiIcon("quote"), document.createTextNode(t("sandbox.msg.quote")));
    quoteBtn.addEventListener("mousedown", (event) => event.preventDefault());
    quoteBtn.onclick = () => {
      const captured = captureAssistantSelection(this.cb.log);
      this.hideSelectionPill();
      if (!captured) return;
      this.cb.log.ownerDocument.getSelection()?.removeAllRanges();
      this.cb.onQuoteSingle(captured.excerpt);
    };

    const excerptBtn = document.createElement("button");
    excerptBtn.type = "button";
    excerptBtn.className = "pi-sel-pill-btn pi-sel-excerpt";
    excerptBtn.append(createPiIcon("bookmark"), document.createTextNode(t("studyAssets.action.excerptFromSelection")));
    excerptBtn.addEventListener("mousedown", (event) => event.preventDefault());
    excerptBtn.onclick = () => {
      const captured = captureAssistantSelection(this.cb.log);
      this.hideSelectionPill();
      if (!captured) return;
      this.cb.log.ownerDocument.getSelection()?.removeAllRanges();
      this.cb.onExcerptSelection?.(captured.excerpt, captured.messageKey);
    };

    this.selectionPill.append(addBtn, quoteBtn, excerptBtn);

    this.onSelectionChange = () => this.syncSelectionPill();
    this.onLogScroll = () => this.hideSelectionPill();
    const doc = cb.log.ownerDocument;
    doc.addEventListener("selectionchange", this.onSelectionChange);
    cb.log.addEventListener("scroll", this.onLogScroll, { passive: true });
  }

  setThread(threadId: string): void {
    if (this.threadId === threadId) return;
    this.threadId = threadId;
    this.hideSelectionPill();
    this.render();
  }

  clearAll(): void {
    this.byThread.clear();
    this.hideSelectionPill();
    this.render();
  }

  items(): readonly ProofAnnotation[] {
    return this.byThread.get(this.threadId) ?? [];
  }

  add(excerpt: string, note = "", messageKey?: string): ProofAnnotation | null {
    const clean = trimExcerpt(excerpt);
    if (!clean || !this.threadId) return null;
    const list = this.byThread.get(this.threadId) ?? [];
    if (list.length >= MAX_ANNOTATIONS) {
      this.cb.onToast(t("sandbox.annot.limitReached", { max: MAX_ANNOTATIONS }), "error");
      return null;
    }
    const item: ProofAnnotation = {
      id: `ann-${++annotSeq}`,
      excerpt: clean,
      note,
      messageKey,
    };
    list.push(item);
    this.byThread.set(this.threadId, list);
    this.pendingFocusId = item.id;
    this.render();
    return item;
  }

  syncAvailability(): void {
    if (!this.cb.isAvailable()) {
      this.hideSelectionPill();
    }
    const list = this.items();
    const available = this.cb.isAvailable();
    this.tray.hidden = list.length === 0 || !available;
  }

  hideSelectionPill(): void {
    this.selectionPill.hidden = true;
  }

  dispose(): void {
    const doc = this.cb.log.ownerDocument;
    doc.removeEventListener("selectionchange", this.onSelectionChange);
    this.cb.log.removeEventListener("scroll", this.onLogScroll);
  }

  private captureFromSelection(): void {
    const captured = captureAssistantSelection(this.cb.log);
    this.hideSelectionPill();
    if (!captured) return;
    this.cb.log.ownerDocument.getSelection()?.removeAllRanges();
    this.add(captured.excerpt, "", captured.messageKey);
  }

  private syncSelectionPill(): void {
    if (!this.cb.isAvailable()) {
      this.hideSelectionPill();
      return;
    }
    const captured = captureAssistantSelection(this.cb.log);
    if (!captured || captured.rect.width + captured.rect.height <= 0) {
      this.hideSelectionPill();
      return;
    }
    const hostRect = this.cb.dockBody.getBoundingClientRect();
    if (hostRect.width <= 0 || hostRect.height <= 0) {
      this.hideSelectionPill();
      return;
    }
    this.selectionPill.hidden = false;
    const pillWidth = this.selectionPill.offsetWidth || 180;
    const pillHeight = this.selectionPill.offsetHeight || 28;
    const rawLeft = captured.rect.left - hostRect.left + captured.rect.width / 2 - pillWidth / 2;
    const left = Math.max(8, Math.min(rawLeft, hostRect.width - pillWidth - 8));
    const above = captured.rect.top - hostRect.top - pillHeight - 6;
    const top =
      above >= 6
        ? above
        : Math.min(captured.rect.bottom - hostRect.top + 6, hostRect.height - pillHeight - 6);
    this.selectionPill.style.left = `${Math.round(left)}px`;
    this.selectionPill.style.top = `${Math.round(Math.max(4, top))}px`;
  }

  private flush(sendImmediately: boolean): void {
    const list = this.items();
    if (list.length === 0) return;
    const prompt = formatAnnotationsPrompt(list);
    if (!prompt) return;
    const ok = sendImmediately ? this.cb.onSendCombined(prompt) : this.cb.onInsertDraft(prompt);
    if (ok) {
      this.byThread.delete(this.threadId);
      this.render();
    }
  }

  private render(): void {
    const list = this.items();
    const available = this.cb.isAvailable();
    this.tray.hidden = list.length === 0 || !available;
    this.headTitle.textContent = t("sandbox.annot.count", { count: list.length });
    this.listEl.replaceChildren(
      ...list.map((item, idx) => {
        const li = document.createElement("li");
        li.className = "pi-annot-item";
        li.dataset.annotId = item.id;

        const top = document.createElement("div");
        top.className = "pi-annot-item-top";

        const idxBadge = document.createElement("span");
        idxBadge.className = "pi-annot-index";
        idxBadge.textContent = `#${idx + 1}`;

        const quote = document.createElement("button");
        quote.type = "button";
        quote.className = "pi-annot-quote";
        quote.textContent = previewExcerpt(item.excerpt);
        quote.title = item.excerpt;
        if (item.messageKey) {
          quote.onclick = () => this.cb.onJumpMessage(item.messageKey!);
        } else {
          quote.disabled = true;
        }

        const remove = document.createElement("button");
        remove.type = "button";
        remove.className = "pi-annot-remove";
        remove.setAttribute("aria-label", t("sandbox.annot.remove"));
        remove.append(createPiIcon("close"));
        remove.onclick = () => {
          const next = this.items().filter((entry) => entry.id !== item.id);
          if (next.length === 0) this.byThread.delete(this.threadId);
          else this.byThread.set(this.threadId, [...next]);
          this.render();
        };

        top.append(idxBadge, quote, remove);

        const noteInput = document.createElement("input");
        noteInput.type = "text";
        noteInput.className = "pi-annot-note";
        noteInput.value = item.note;
        noteInput.placeholder = t("sandbox.annot.notePlaceholder");
        noteInput.setAttribute("aria-label", t("sandbox.annot.noteAria", { index: idx + 1 }));
        noteInput.addEventListener("input", () => {
          item.note = noteInput.value;
        });
        noteInput.addEventListener("keydown", (event) => {
          if (event.isComposing || event.keyCode === 229) return;
          if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
            event.preventDefault();
            this.flush(true);
          } else if (event.key === "Enter") {
            event.preventDefault();
            noteInput.blur();
          }
        });

        li.append(top, noteInput);
        return li;
      }),
    );

    if (this.pendingFocusId) {
      const targetId = this.pendingFocusId;
      this.pendingFocusId = null;
      const input = this.listEl.querySelector<HTMLInputElement>(
        `.pi-annot-item[data-annot-id="${targetId}"] .pi-annot-note`,
      );
      input?.focus({ preventScroll: true });
    }
  }
}
