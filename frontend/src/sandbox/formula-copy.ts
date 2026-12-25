/**
 * Formula TeX copying and selection-preserving clipboard handling for the
 * Xiao-Pi dialogue log (PI-2).
 *
 * - Clicking a display formula's copy trigger (`.pi-math-copy-btn`) copies its
 *   `$$...$$` LaTeX source with brief check feedback.
 * - Native copy (`⌘/Ctrl+C`) over any selection inside `.sandbox-dock-log` that
 *   includes rendered KaTeX formulas or cite chips restores clean `$...$` /
 *   `$$...$$` LaTeX and canonical cite IDs into plain text.
 */
import { t } from "../i18n/core";
import { copyTextToClipboard, fragmentToTexMarkdown } from "../reader/markdown-copy";
import { createPiIcon } from "./pi-icons";

/** Formats raw TeX source as Markdown math (`$...$` inline or `$$...$$` block). */
export function formatFormulaTex(tex: string, block: boolean): string {
  const trimmed = tex.trim();
  if (!trimmed) return "";
  if (!block) return `$${trimmed}$`;
  return trimmed.includes("\n") ? `$$\n${trimmed}\n$$` : `$$${trimmed}$$`;
}

/** Extracts formatted TeX source from a `.pi-math-block` or `.pi-math-inline` element. */
export function formulaSourceFromElement(formula: Element): string {
  const tex = formula.getAttribute("data-tex") ?? "";
  return formatFormulaTex(tex, formula.hasAttribute("data-math-block"));
}

function elementOf(node: Node): Element | null {
  return node instanceof Element ? node : node.parentElement;
}

function atomOf(node: Node): Element | null {
  const el = elementOf(node);
  return el?.closest("[data-tex], .katex-display, .katex, [data-cite-id]") ?? null;
}

/**
 * Extracts selected text from a range inside `.sandbox-dock-log`, expanding
 * partial endpoints that land inside KaTeX/cite atoms so formulas copy as clean
 * `$...$` / `$$...$$` LaTeX and citations retain their canonical IDs.
 * Returns `null` when the selection contains no formulas or cite chips so the
 * browser's native copy runs untouched.
 */
export function extractDialogueSelectionMarkdown(range: Range): string | null {
  const expanded = range.cloneRange();
  const first = atomOf(expanded.startContainer);
  const last = atomOf(expanded.endContainer);
  if (first && first === last) {
    expanded.selectNode(first);
  } else {
    if (first) expanded.setStartBefore(first);
    if (last) expanded.setEndAfter(last);
  }
  const fragment = expanded.cloneContents();
  const hasMath = Boolean(fragment.querySelector("[data-tex], .katex, .katex-display"));
  const hasCite = Boolean(fragment.querySelector("[data-cite-id]"));
  if (!hasMath && !hasCite) return null;

  for (const btn of fragment.querySelectorAll(".pi-math-copy-btn")) btn.remove();
  for (const chip of fragment.querySelectorAll<HTMLElement>("[data-cite-id]")) {
    chip.replaceWith(chip.dataset.citeId ?? chip.textContent ?? "");
  }
  const text = fragmentToTexMarkdown(fragment);
  return text.length > 0 ? text : null;
}

/**
 * Wires display-formula copy buttons and TeX-preserving selection copy on the
 * dialogue log container. Returns a disposer.
 */
export function bindDialogueFormulaCopy(
  log: HTMLElement,
  onCopied?: (message: string) => void,
): () => void {
  const timers = new WeakMap<HTMLButtonElement, ReturnType<typeof setTimeout>>();

  const flashButton = (btn: HTMLButtonElement): void => {
    const prev = timers.get(btn);
    if (prev) clearTimeout(prev);
    btn.classList.add("is-copied");
    btn.replaceChildren(createPiIcon("check"));
    timers.set(
      btn,
      setTimeout(() => {
        btn.classList.remove("is-copied");
        btn.replaceChildren(createPiIcon("copy"));
        timers.delete(btn);
      }, 1500),
    );
  };

  const onClick = (event: MouseEvent): void => {
    const target = event.target instanceof Element ? event.target : null;
    const btn = target?.closest<HTMLButtonElement>(".pi-math-copy-btn[data-copy-tex]");
    if (!btn || !log.contains(btn)) return;
    event.preventDefault();
    event.stopPropagation();
    const formula = btn.closest("[data-tex]");
    if (!formula) return;
    const source = formulaSourceFromElement(formula);
    if (!source) return;
    void copyTextToClipboard(source).then((ok) => {
      if (!ok) return;
      flashButton(btn);
      onCopied?.(t("sandbox.formula.copied"));
    });
  };

  const onCopy = (event: ClipboardEvent): void => {
    if (event.defaultPrevented || !event.clipboardData) return;
    const target = event.target instanceof Element ? event.target : null;
    if (target?.closest("input, textarea, [contenteditable]")) return;
    const selection = log.ownerDocument.getSelection();
    if (!selection || selection.isCollapsed || selection.rangeCount !== 1) return;
    const range = selection.getRangeAt(0);
    const common = elementOf(range.commonAncestorContainer);
    if (!common || !log.contains(common)) return;
    const markdown = extractDialogueSelectionMarkdown(range);
    if (!markdown) return;
    event.clipboardData.setData("text/plain", markdown);
    event.preventDefault();
  };

  log.addEventListener("click", onClick);
  log.addEventListener("copy", onCopy);
  return () => {
    log.removeEventListener("click", onClick);
    log.removeEventListener("copy", onCopy);
  };
}
