/**
 * Smooth ~30fps streaming Markdown + KaTeX renderer with settled-block freezing
 * and unclosed TeX protection (PI-2).
 *
 * Adapted from Kettu's `smooth-stream.ts` + `chunks.ts` design principles for
 * Mathscape's vanilla-DOM + MarkdownIt + KaTeX pipeline:
 * 1. `alignStreamCut` + `computeSmoothStep`: paces bursty token chunks at ~31fps
 *    without splitting UTF-16 surrogate pairs, Markdown/TeX delimiter runs, or
 *    ASCII words / LaTeX command names; bypasses pacing immediately under
 *    `prefers-reduced-motion: reduce` or hidden document.
 * 2. `splitMarkdownBlocks` + `partitionStreamingBlocks`: freezes settled
 *    paragraphs/equations into immutable `.pi-md-chunk` nodes so earlier KaTeX
 *    formulas never re-render and reader selections stay intact while the tail
 *    streams.
 * 3. `protectUnclosedMath`: peels any trailing unclosed `$`, `$$`, `\[`, or
 *    `\(` formula (respecting code fences, inline code spans, escapes, and
 *    currency `$` boundaries) into a raw `.pi-math-pending` node so streaming
 *    proofs never flash KaTeX red errors or broken emphasis.
 */
import { renderBubbleHtml } from "./bubble";
import type { CiteResolver } from "./cite";

/** Minimum pacing beat (~31fps) between incremental Markdown parses. */
export const STREAM_STEP_MS = 32;
/** Target catch-up time constant while streaming (~115ms visual smoothing). */
const TARGET_LAG_MS = 115;
/** Fast tail drain time constant once streaming stops. */
const FINISH_LAG_MS = 55;
/** Number of trailing top-level blocks kept live while earlier ones freeze. */
const LIVE_TAIL_BLOCKS = 2;

const ASCII_WORD_CHAR = /^[A-Za-z0-9_]$/;
const DELIMITER_RUN_CHAR = /^[`*_~$\\]$/;
const FENCE_OPEN = /^ {0,3}(`{3,}|~{3,})(.*)$/;
const REF_DEF_LINE = /^ {0,3}\[[^\]]+\]:/;

/**
 * Aligns a proposed stream cut to a visually safe boundary so we never split:
 * 1. UTF-16 surrogate pairs (emoji / mathematical alphanumeric symbols);
 * 2. Repeated Markdown or TeX delimiters (`$$`, `` ``` ``, `**`, `\[`, `\(`);
 * 3. ASCII words or LaTeX command names (`\frac`, `\operatorname`, `matrix`).
 */
export function alignStreamCut(text: string, from: number, proposed: number): number {
  const len = text.length;
  if (proposed >= len) return len;
  let cut = Math.max(from + 1, proposed);

  const prevCode = text.charCodeAt(cut - 1);
  if (prevCode >= 0xd800 && prevCode <= 0xdbff && cut < len) {
    cut++;
  }
  if (cut >= len) return len;

  if (DELIMITER_RUN_CHAR.test(text[cut - 1]) && DELIMITER_RUN_CHAR.test(text[cut])) {
    let forward = cut;
    const limit = Math.min(len, cut + 4);
    while (forward < limit && DELIMITER_RUN_CHAR.test(text[forward])) forward++;
    return forward;
  }

  if (ASCII_WORD_CHAR.test(text[cut - 1]) && ASCII_WORD_CHAR.test(text[cut])) {
    const forwardLimit = Math.min(len, cut + 14);
    let forward = cut;
    while (forward < forwardLimit && ASCII_WORD_CHAR.test(text[forward])) forward++;
    if (forward < len && !ASCII_WORD_CHAR.test(text[forward])) {
      return forward;
    }
    const backLimit = Math.max(from + 1, cut - 14);
    let back = cut - 1;
    while (back > backLimit && ASCII_WORD_CHAR.test(text[back - 1])) back--;
    if (back > from && text[back - 1] === "\\") back--;
    if (back > from && !ASCII_WORD_CHAR.test(text[back - 1])) {
      return back;
    }
  }

  return cut;
}

/** Computes the next displayed character length for one ~32ms pacing tick. */
export function computeSmoothStep(
  text: string,
  displayedLen: number,
  dtMs: number,
  streaming: boolean,
): number {
  const total = text.length;
  if (displayedLen >= total) return total;
  const backlog = total - displayedLen;
  const clampedDt = Math.min(80, Math.max(12, dtMs));

  if (!streaming) {
    if (backlog <= 6) return total;
    const step = Math.max(10, Math.ceil(backlog * Math.min(1, clampedDt / FINISH_LAG_MS)));
    return alignStreamCut(text, displayedLen, Math.min(total, displayedLen + step));
  }

  if (backlog <= 3) return total;
  const ratio = Math.min(1, clampedDt / TARGET_LAG_MS);
  const rawStep = Math.max(2, Math.ceil(backlog * ratio));
  return alignStreamCut(text, displayedLen, Math.min(total, displayedLen + rawStep));
}

function isEscaped(src: string, index: number): boolean {
  let slashes = 0;
  for (let p = index - 1; p >= 0 && src.charCodeAt(p) === 92; p--) slashes++;
  return slashes % 2 === 1;
}

function matchClosingFence(line: string, fenceChar: "`" | "~", fenceLen: number): boolean {
  const trimmed = line.replace(/^ {0,3}/, "").trimEnd();
  if (trimmed.length < fenceLen) return false;
  for (let i = 0; i < trimmed.length; i++) {
    if (trimmed[i] !== fenceChar) return false;
  }
  return true;
}

export interface ProtectedMathTail {
  /** Closed Markdown prefix safe to parse with MarkdownIt + KaTeX. */
  safe: string;
  /** Trailing unclosed TeX source to render verbatim until closed. */
  pendingTex: string;
  /** True when `pendingTex` began with a display delimiter (`$$` or `\[`). */
  pendingDisplay: boolean;
}

/**
 * Detects an unclosed trailing math delimiter (`$$`, `\[`, `\(`, or single `$`)
 * outside code fences and inline code spans, peeling it into `pendingTex` so
 * partial formulas never trigger KaTeX errors or broken Markdown italics while
 * streaming.
 */
export function protectUnclosedMath(markdown: string): ProtectedMathTail {
  const len = markdown.length;
  let i = 0;
  let atLineStart = true;
  let fenceChar: "`" | "~" | null = null;
  let fenceLen = 0;

  while (i < len) {
    if (atLineStart) {
      let lineEnd = markdown.indexOf("\n", i);
      if (lineEnd < 0) lineEnd = len;
      const rawLine =
        lineEnd > i && markdown.charCodeAt(lineEnd - 1) === 13
          ? markdown.slice(i, lineEnd - 1)
          : markdown.slice(i, lineEnd);
      if (fenceChar !== null) {
        if (matchClosingFence(rawLine, fenceChar, fenceLen)) {
          fenceChar = null;
          fenceLen = 0;
        }
        i = lineEnd < len ? lineEnd + 1 : len;
        atLineStart = true;
        continue;
      }
      const open = FENCE_OPEN.exec(rawLine);
      if (open) {
        const marker = open[1];
        const info = open[2];
        if (marker[0] === "~" || !info.includes("`")) {
          fenceChar = marker[0] as "`" | "~";
          fenceLen = marker.length;
          i = lineEnd < len ? lineEnd + 1 : len;
          atLineStart = true;
          continue;
        }
      }
      atLineStart = false;
    }

    const ch = markdown[i];
    if (ch === "\n") {
      i++;
      atLineStart = true;
      continue;
    }

    // Inline code span: skip only when closed before EOF (CommonMark rule).
    if (ch === "`") {
      let ticks = 1;
      while (i + ticks < len && markdown[i + ticks] === "`") ticks++;
      const needle = "`".repeat(ticks);
      let search = i + ticks;
      let closedAt = -1;
      while (search < len) {
        const found = markdown.indexOf(needle, search);
        if (found < 0) break;
        const beforeOk = found === i + ticks || markdown[found - 1] !== "`";
        const afterOk = found + ticks >= len || markdown[found + ticks] !== "`";
        if (beforeOk && afterOk) {
          closedAt = found + ticks;
          break;
        }
        search = found + 1;
      }
      if (closedAt >= 0) {
        i = closedAt;
        continue;
      }
      i += ticks;
      continue;
    }

    // Escaped backslash sequence (`\\`, `\$`, `\[`, `\(`).
    if (ch === "\\" && !isEscaped(markdown, i)) {
      const next = markdown[i + 1];
      if (next === "[" || next === "(") {
        const close = next === "[" ? "\\]" : "\\)";
        const isDisplay = next === "[";
        let end = i + 2;
        let found = -1;
        while (end < len) {
          const hit = markdown.indexOf(close, end);
          if (hit < 0) break;
          if (!isEscaped(markdown, hit)) {
            found = hit + 2;
            break;
          }
          end = hit + 2;
        }
        if (found >= 0) {
          i = found;
          continue;
        }
        return {
          safe: markdown.slice(0, i),
          pendingTex: markdown.slice(i),
          pendingDisplay: isDisplay,
        };
      }
      i += next !== undefined ? 2 : 1;
      continue;
    }

    // Display `$$` or inline `$` math.
    if (ch === "$" && !isEscaped(markdown, i)) {
      if (markdown[i + 1] === "$") {
        let end = i + 2;
        let found = -1;
        while (end < len) {
          const hit = markdown.indexOf("$$", end);
          if (hit < 0) break;
          if (!isEscaped(markdown, hit)) {
            found = hit + 2;
            break;
          }
          end = hit + 2;
        }
        if (found >= 0) {
          i = found;
          continue;
        }
        return {
          safe: markdown.slice(0, i),
          pendingTex: markdown.slice(i),
          pendingDisplay: true,
        };
      }

      // Single `$` matches reader/markdown.ts rule: cannot open before whitespace.
      const next = markdown[i + 1];
      if (next !== undefined && !/\s/.test(next)) {
        const paraBreak = markdown.indexOf("\n\n", i + 1);
        const limit = paraBreak >= 0 ? paraBreak : len;
        let end = i + 1;
        let found = -1;
        while (end < limit) {
          const hit = markdown.indexOf("$", end);
          if (hit < 0 || hit >= limit) break;
          if (
            !isEscaped(markdown, hit) &&
            markdown[hit + 1] !== "$" &&
            !/\s/.test(markdown[hit - 1]) &&
            !/\d/.test(markdown[hit + 1] ?? "")
          ) {
            found = hit + 1;
            break;
          }
          end = hit + 1;
        }
        if (found >= 0) {
          i = found;
          continue;
        }
        // Only protect an unclosed single `$` inside the trailing paragraph so a
        // stray currency amount like `$5` in an earlier paragraph never traps later text.
        if (paraBreak < 0) {
          return {
            safe: markdown.slice(0, i),
            pendingTex: markdown.slice(i),
            pendingDisplay: false,
          };
        }
      }
    }

    i++;
  }

  return { safe: markdown, pendingTex: "", pendingDisplay: false };
}

/**
 * Splits top-level Markdown into contiguous slices whose concatenation equals
 * `markdown`. Splits only on blank lines outside code fences and multiline
 * display math (`$$...$$`, `\[...\]`). Falls back to a single block when
 * reference link / footnote definitions appear outside fences.
 */
export function splitMarkdownBlocks(markdown: string): string[] {
  if (!markdown) return [];
  const blocks: string[] = [];
  let fenceChar: "`" | "~" | null = null;
  let fenceLen = 0;
  let mathBlock: "$$" | "\\[" | null = null;
  let blockStart = 0;
  let sawContent = false;
  let pos = 0;
  const len = markdown.length;

  while (pos < len) {
    let end = markdown.indexOf("\n", pos);
    const nextPos = end < 0 ? len : end + 1;
    if (end < 0) end = len;
    const rawLine =
      end > pos && markdown.charCodeAt(end - 1) === 13
        ? markdown.slice(pos, end - 1)
        : markdown.slice(pos, end);
    const trimmed = rawLine.trim();

    if (fenceChar !== null) {
      sawContent = true;
      if (matchClosingFence(rawLine, fenceChar, fenceLen)) {
        fenceChar = null;
        fenceLen = 0;
      }
    } else if (mathBlock !== null) {
      sawContent = true;
      const close = mathBlock === "$$" ? "$$" : "\\]";
      if (trimmed.endsWith(close) && !isEscaped(trimmed, trimmed.length - close.length)) {
        mathBlock = null;
      }
    } else {
      if (REF_DEF_LINE.test(rawLine)) {
        return [markdown];
      }
      const openFence = FENCE_OPEN.exec(rawLine);
      if (openFence && (openFence[1][0] === "~" || !openFence[2].includes("`"))) {
        fenceChar = openFence[1][0] as "`" | "~";
        fenceLen = openFence[1].length;
        sawContent = true;
      } else if (trimmed.startsWith("$$")) {
        sawContent = true;
        const rest = trimmed.slice(2);
        if (!rest.includes("$$")) mathBlock = "$$";
      } else if (trimmed.startsWith("\\[")) {
        sawContent = true;
        const rest = trimmed.slice(2);
        if (!rest.includes("\\]")) mathBlock = "\\[";
      } else if (trimmed.length === 0) {
        if (sawContent) {
          // Consume consecutive blank lines onto the end of this settled block.
          let look = nextPos;
          while (look < len) {
            let nl = markdown.indexOf("\n", look);
            const after = nl < 0 ? len : nl + 1;
            if (nl < 0) nl = len;
            const probe = markdown.slice(look, nl).trim();
            if (probe.length > 0) break;
            look = after;
          }
          blocks.push(markdown.slice(blockStart, look));
          blockStart = look;
          sawContent = false;
          pos = look;
          continue;
        }
      } else {
        sawContent = true;
      }
    }

    pos = nextPos;
  }

  if (blockStart < len) {
    blocks.push(markdown.slice(blockStart));
  }
  return blocks;
}

export interface PartitionedMarkdown {
  settled: string[];
  live: string;
}

/**
 * Splits streaming Markdown into frozen settled blocks and the live active tail
 * (last `LIVE_TAIL_BLOCKS` blocks so headings/lists/math finishing near the end
 * stay re-parseable while earlier blocks remain completely untouched).
 */
export function partitionStreamingBlocks(
  markdown: string,
  streaming: boolean,
): PartitionedMarkdown {
  const blocks = splitMarkdownBlocks(markdown);
  if (blocks.length === 0) return { settled: [], live: "" };
  if (!streaming) {
    return { settled: blocks, live: "" };
  }
  if (blocks.length <= LIVE_TAIL_BLOCKS) {
    return { settled: [], live: markdown };
  }
  const splitAt = blocks.length - LIVE_TAIL_BLOCKS;
  return {
    settled: blocks.slice(0, splitAt),
    live: blocks.slice(splitAt).join(""),
  };
}

function prefersReducedMotion(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

function isDocumentHidden(): boolean {
  return typeof document !== "undefined" && document.hidden;
}

/**
 * Incremental DOM controller for one `.sandbox-line-text.markdown-body` block.
 *
 * Settled top-level chunks are rendered once and reused across streaming frames
 * AND across the live -> final transition (so reader selections and KaTeX
 * trees in earlier paragraphs survive untouched).
 */
export class StreamMarkdownView {
  readonly element: HTMLDivElement;
  private readonly settledNodes: HTMLDivElement[] = [];
  private readonly settledSources: string[] = [];
  private tailNode: HTMLDivElement | null = null;
  private lastTailKey = "";
  private routeCard: HTMLElement | null = null;
  private targetText = "";
  private displayedLen = 0;
  private streaming = false;
  private resolve: CiteResolver | undefined;
  private raf = 0;
  private lastStepAt = 0;
  private finalized = false;
  private finalizedText = "";
  private finalizedCiteRevision = -1;
  private finalizedHasRoute = false;
  private onLayoutChange?: () => void;

  constructor(onLayoutChange?: () => void) {
    this.element = document.createElement("div");
    this.element.className = "sandbox-line-text markdown-body";
    this.onLayoutChange = onLayoutChange;
  }

  /**
   * Updates live streamed text. Starts ~30fps smooth pacing when new characters
   * arrive (or snaps immediately when reduced motion / hidden tab is active).
   */
  updateStreaming(text: string, resolve: CiteResolver | undefined, reset = false): void {
    this.finalized = false;
    this.streaming = true;
    this.resolve = resolve;
    this.element.classList.add("is-streaming");
    if (this.routeCard) {
      this.routeCard.remove();
      this.routeCard = null;
    }

    const isPureAppend = !reset && text.startsWith(this.targetText);
    this.targetText = text;
    if (!isPureAppend) {
      this.displayedLen = Math.min(this.displayedLen, text.length);
      if (reset) this.displayedLen = 0;
    }

    const bypass = prefersReducedMotion() || isDocumentHidden();
    if (bypass) {
      this.stopRaf();
      this.displayedLen = text.length;
      this.commitDisplayed(text, true);
      return;
    }

    if (this.displayedLen >= text.length) {
      this.commitDisplayed(text, true);
      return;
    }

    // Always paint immediately on first arrival so the first characters appear without a blank frame.
    if (this.displayedLen === 0) {
      this.displayedLen = computeSmoothStep(text, 0, STREAM_STEP_MS, true);
      this.commitDisplayed(text.slice(0, this.displayedLen), true);
    }
    this.ensureRaf();
  }

  /**
   * Reconciles cleanly to canonical finalized text (e.g. from `transcript.jsonl`),
   * preserving any already-mounted settled chunks whose source matches.
   */
  setFinal(
    prose: string,
    resolve: CiteResolver | undefined,
    citeRevision = 0,
    routeCard?: HTMLElement | null,
  ): void {
    this.stopRaf();
    this.streaming = false;
    this.targetText = prose;
    this.displayedLen = prose.length;
    this.resolve = resolve;
    this.element.classList.remove("is-streaming");

    const nextCard = routeCard ?? null;
    if (
      this.finalized &&
      this.finalizedText === prose &&
      this.finalizedCiteRevision === citeRevision &&
      this.finalizedHasRoute === Boolean(nextCard) &&
      this.routeCard === nextCard
    ) {
      return;
    }

    const citesChanged =
      this.finalizedCiteRevision >= 0 && this.finalizedCiteRevision !== citeRevision;
    if (citesChanged) {
      this.clearChunks();
    }

    this.commitDisplayed(prose, false);
    if (this.routeCard && this.routeCard !== nextCard) {
      this.routeCard.remove();
      this.routeCard = null;
    }
    if (nextCard && nextCard !== this.routeCard) {
      this.routeCard = nextCard;
      this.element.append(nextCard);
    }
    this.finalized = true;
    this.finalizedText = prose;
    this.finalizedCiteRevision = citeRevision;
    this.finalizedHasRoute = Boolean(nextCard);
  }

  dispose(): void {
    this.stopRaf();
  }

  private ensureRaf(): void {
    if (this.raf !== 0) return;
    this.lastStepAt = typeof performance !== "undefined" ? performance.now() : Date.now();
    const tick = (frameNow: number): void => {
      this.raf = 0;
      if (!this.streaming) return;
      if (prefersReducedMotion() || isDocumentHidden()) {
        this.displayedLen = this.targetText.length;
        this.commitDisplayed(this.targetText, true);
        return;
      }
      const elapsed = frameNow - this.lastStepAt;
      if (elapsed < STREAM_STEP_MS && this.displayedLen < this.targetText.length) {
        this.raf = requestAnimationFrame(tick);
        return;
      }
      this.lastStepAt = frameNow;
      const nextLen = computeSmoothStep(this.targetText, this.displayedLen, elapsed, true);
      if (nextLen !== this.displayedLen) {
        this.displayedLen = nextLen;
        this.commitDisplayed(this.targetText.slice(0, nextLen), true);
      }
      if (this.displayedLen < this.targetText.length) {
        this.raf = requestAnimationFrame(tick);
      }
    };
    this.raf = requestAnimationFrame(tick);
  }

  private stopRaf(): void {
    if (this.raf !== 0) {
      cancelAnimationFrame(this.raf);
      this.raf = 0;
    }
  }

  private clearChunks(): void {
    for (const node of this.settledNodes) node.remove();
    this.settledNodes.length = 0;
    this.settledSources.length = 0;
    this.tailNode?.remove();
    this.tailNode = null;
    this.lastTailKey = "";
  }

  private commitDisplayed(text: string, streaming: boolean): void {
    const { settled, live } = partitionStreamingBlocks(text, streaming);

    // Preserve matching prefix of settled chunks without touching their DOM.
    let shared = 0;
    while (
      shared < settled.length &&
      shared < this.settledSources.length &&
      this.settledSources[shared] === settled[shared]
    ) {
      shared++;
    }
    while (this.settledNodes.length > shared) {
      this.settledNodes.pop()?.remove();
      this.settledSources.pop();
    }

    const insertBeforeNode = this.tailNode ?? this.routeCard;
    for (let i = shared; i < settled.length; i++) {
      const chunk = document.createElement("div");
      chunk.className = "pi-md-chunk";
      chunk.dataset.chunkSettled = "1";
      chunk.innerHTML = renderBubbleHtml(settled[i], this.resolve);
      this.element.insertBefore(chunk, insertBeforeNode);
      this.settledNodes.push(chunk);
      this.settledSources.push(settled[i]);
    }

    // Update the `data-chunk-last` attribute so the streaming caret attaches cleanly.
    for (let i = 0; i < this.settledNodes.length; i++) {
      const isLast = !live && i === this.settledNodes.length - 1;
      if (isLast) this.settledNodes[i].dataset.chunkLast = "1";
      else delete this.settledNodes[i].dataset.chunkLast;
    }

    if (!live) {
      if (this.tailNode) {
        this.tailNode.remove();
        this.tailNode = null;
        this.lastTailKey = "";
      }
      this.onLayoutChange?.();
      return;
    }

    const protectedTail = protectUnclosedMath(live);
    const tailKey = `${streaming ? "1" : "0"}\u0000${protectedTail.safe}\u0000${protectedTail.pendingDisplay ? "D" : "I"}\u0000${protectedTail.pendingTex}`;
    if (!this.tailNode) {
      this.tailNode = document.createElement("div");
      this.tailNode.className = "pi-md-chunk pi-md-tail";
      this.tailNode.dataset.chunkLast = "1";
      this.element.insertBefore(this.tailNode, this.routeCard);
    }
    if (tailKey !== this.lastTailKey) {
      this.lastTailKey = tailKey;
      this.tailNode.innerHTML = protectedTail.safe
        ? renderBubbleHtml(protectedTail.safe, this.resolve)
        : "";
      if (protectedTail.pendingTex) {
        const pending = document.createElement(protectedTail.pendingDisplay ? "div" : "span");
        pending.className = protectedTail.pendingDisplay
          ? "pi-math-pending pi-math-pending-block"
          : "pi-math-pending";
        pending.textContent = protectedTail.pendingTex;
        if (!protectedTail.pendingDisplay) {
          const lastBlock = this.tailNode.lastElementChild;
          if (lastBlock && /^(P|LI|BLOCKQUOTE|H[1-6])$/.test(lastBlock.tagName)) {
            lastBlock.append(pending);
          } else {
            const p = document.createElement("p");
            p.append(pending);
            this.tailNode.append(p);
          }
        } else {
          this.tailNode.append(pending);
        }
      }
    }
    this.onLayoutChange?.();
  }
}
