import { LOCALE_CHANGED, t } from "../i18n/core";
import { fragmentToTexMarkdown } from "../reader/markdown-copy";

const intents = ["source", "route", "try", "experiment"] as const;
let nextId = 0;

function containingElement(node: Node): Element | null {
  return node instanceof Element ? node : node.parentElement;
}

/** Only the body of one assistant answer can supply context. Never quote a tool card or composer. */
function selectedAnswer(log: HTMLElement): string {
  const selection = log.ownerDocument.getSelection();
  if (!selection || selection.isCollapsed || selection.rangeCount !== 1) return "";
  const range = selection.getRangeAt(0).cloneRange();
  const body = containingElement(range.commonAncestorContainer)?.closest(".sandbox-line.role-agent > .sandbox-line-text");
  if (!body || !log.contains(body)) return "";

  // A drag can end in the visual half of KaTeX or in a chip label. Include the
  // whole atom so a formula survives as TeX and a citation keeps its real id.
  const atom = (node: Node) => {
    const el = containingElement(node);
    return el?.closest(".katex-display") ?? el?.closest(".katex, [data-cite-id]");
  };
  const start = atom(range.startContainer);
  const end = atom(range.endContainer);
  if (start) range.setStartBefore(start);
  if (end) range.setEndAfter(end);
  const fragment = range.cloneContents();
  for (const chip of fragment.querySelectorAll<HTMLElement>("[data-cite-id]")) {
    chip.replaceWith(chip.dataset.citeId!);
  }
  return fragmentToTexMarkdown(fragment);
}

export function starterDraft(current: string, excerpt: string, prompt: string): string {
  const quote = excerpt ? excerpt.replace(/^/gm, "> ") + "\n\n" : "";
  const gap = current && !current.endsWith("\n") ? "\n\n" : "";
  return current + gap + quote + prompt;
}

/** A local drafting aid. There is intentionally no send, tool or persistence callback. */
export class QuestionStarters {
  readonly element = document.createElement("div");
  private readonly toggle = document.createElement("button");
  private readonly panel = document.createElement("div");
  private readonly sizeObserver = new ResizeObserver(() => this.fitPanel());

  private fitPanel(): void {
    this.panel.style.setProperty("--log-height", `${this.log.clientHeight}px`);
  }

  constructor(private readonly log: HTMLElement, private readonly insert: (excerpt: string, prompt: string) => void) {
    this.element.className = "sandbox-starters";
    this.toggle.type = "button";
    this.toggle.className = "sandbox-btn sandbox-btn-quiet";
    this.panel.className = "sandbox-starters-panel";
    this.panel.id = `sandbox-starters-${++nextId}`;
    this.panel.hidden = true;
    this.panel.setAttribute("role", "group");
    this.toggle.setAttribute("aria-controls", this.panel.id);
    this.toggle.setAttribute("aria-expanded", "false");
    // Preserve the answer selection until click, before focus moves to a prompt.
    this.toggle.addEventListener("mousedown", event => event.preventDefault());
    this.toggle.onclick = () => this.panel.hidden ? this.open() : this.close();
    this.element.append(this.toggle, this.panel);
    this.element.addEventListener("keydown", event => {
      if (event.key !== "Escape" || this.panel.hidden) return;
      event.preventDefault();
      event.stopPropagation();
      this.close();
      this.toggle.focus();
    });
    this.refreshCopy();
    window.addEventListener(LOCALE_CHANGED, () => this.refreshCopy());
  }

  private refreshCopy(): void {
    this.close();
    this.toggle.textContent = t("sandbox.starters.label");
    this.toggle.title = t("sandbox.starters.hint");
    this.panel.setAttribute("aria-label", t("sandbox.starters.label"));
  }

  setAvailable(available: boolean): void {
    if (!available) this.close();
    this.element.hidden = !available;
  }

  private readonly dismissOutside = (event: Event) => {
    if (event.target instanceof Node && !this.element.contains(event.target)) this.close();
  };

  close(): void {
    if (this.panel.hidden) return;
    this.panel.hidden = true;
    this.toggle.setAttribute("aria-expanded", "false");
    this.sizeObserver.disconnect();
    this.panel.replaceChildren();
    document.removeEventListener("pointerdown", this.dismissOutside, true);
    document.removeEventListener("focusin", this.dismissOutside, true);
  }

  private open(): void {
    const excerpt = selectedAnswer(this.log);
    const hint = document.createElement("p");
    hint.textContent = t("sandbox.starters.hint");
    this.panel.append(hint);
    if (excerpt) {
      const preview = document.createElement("blockquote");
      preview.textContent = excerpt;
      this.panel.append(preview);
    }
    for (const intent of intents) {
      const option = document.createElement("button");
      option.type = "button";
      const label = document.createElement("strong");
      label.textContent = t(`sandbox.starters.${intent}`);
      const prompt = t(`sandbox.starters.${intent}Prompt`);
      option.append(label, document.createTextNode(prompt));
      option.onclick = () => {
        this.close();
        this.insert(excerpt, prompt);
      };
      this.panel.append(option);
    }
    this.fitPanel();
    this.sizeObserver.observe(this.log);
    this.panel.hidden = false;
    this.panel.scrollTop = 0;
    this.toggle.setAttribute("aria-expanded", "true");
    document.addEventListener("pointerdown", this.dismissOutside, true);
    document.addEventListener("focusin", this.dismissOutside, true);
    this.panel.querySelector("button")?.focus({ preventScroll: true });
  }
}
