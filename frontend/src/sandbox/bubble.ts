/**
 * Markdown + KaTeX bubbles for the sandbox dialogue (A-PR3 + PI-2).
 *
 * Reuses the reader's `markdownRenderer()` (html:false, `$…$` / `$$…$$` /
 * `\(…\)` / `\[…\]` math through KaTeX, throwOnError:false) and hooks cite
 * chips into text and code tokens. Links never navigate the webview: they
 * render as plain text with the URL on hover. Raw HTML in a message stays
 * escaped text.
 *
 * PI-2 wraps rendered KaTeX formulas with `data-tex` metadata, horizontal
 * scroll isolation for wide display equations, and a subtle hover copy trigger
 * on display formulas.
 */
import type MarkdownIt from "markdown-it";
import katex from "katex";
import { t } from "../i18n/core";
import { markdownRenderer, removePatchMarkers } from "../reader/markdown";
import { escapeHtml, withCiteChips, type CiteResolver } from "./cite";

const COPY_TEX_ICON =
  '<svg viewBox="0 0 18 18" width="13" height="13" fill="none" aria-hidden="true" class="pi-svg-icon">' +
  '<path d="M6.75 6.75h6.5a1 1 0 0 1 1 1v6.5a1 1 0 0 1-1 1h-6.5a1 1 0 0 1-1-1v-6.5a1 1 0 0 1 1-1Z" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"/>' +
  '<path d="M4.75 11.25h-.5a1 1 0 0 1-1-1v-6a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v.5" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"/>' +
  "</svg>";

let renderer: MarkdownIt | null = null;

function bubbleRenderer(): MarkdownIt {
  if (renderer) return renderer;
  const md = withCiteChips(markdownRenderer());
  md.renderer.rules.link_open = (tokens, idx) =>
    `<span class="sandbox-link" title="${escapeHtml(tokens[idx].attrGet("href") ?? "")}">`;
  md.renderer.rules.link_close = () => "</span>";
  md.renderer.rules.mathscape_math = (tokens, index) => {
    const token = tokens[index];
    const display = Boolean(token.meta?.display);
    const content = removePatchMarkers(token.content);
    const html = katex.renderToString(content, {
      displayMode: display,
      throwOnError: false,
      trust: false,
      maxExpand: 1000,
      maxSize: 20,
    });
    const escapedTex = escapeHtml(content.trim());
    if (display) {
      const aria = escapeHtml(t("sandbox.formula.copyAria"));
      const title = escapeHtml(t("sandbox.formula.copyTitle"));
      return (
        `<span class="pi-math-block" data-tex="${escapedTex}" data-math-block="1">` +
        `<span class="pi-math-scroll">${html}</span>` +
        `<button type="button" class="pi-math-copy-btn" data-copy-tex="1" aria-label="${aria}" title="${title}">${COPY_TEX_ICON}</button>` +
        `</span>`
      );
    }
    return `<span class="pi-math-inline" data-tex="${escapedTex}">${html}</span>`;
  };
  renderer = md;
  return md;
}

/** Message text → safe HTML for `.sandbox-line-text.markdown-body`. */
export function renderBubbleHtml(text: string, resolve?: CiteResolver): string {
  return bubbleRenderer().render(text, { resolve });
}

/** One line of text (no paragraphs) → safe HTML with inline `$…$` math. */
export function renderInlineHtml(text: string): string {
  return bubbleRenderer().renderInline(text);
}
