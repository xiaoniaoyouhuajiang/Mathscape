/**
 * Long-conversation turn micro-outline, in-thread prose & LaTeX formula search,
 * and one-click return-to-reading-anchor navigation (PI-3).
 *
 * Pure indexing helpers (`buildTurnOutline`, `searchDialogueTurns`) operate on
 * raw `DialogueRow` text so LaTeX formulas (e.g. `u^T w`, `\orth`, `\|x-p\|`)
 * and canonical cite IDs remain searchable even after KaTeX rendering.
 */
import { t } from "../i18n/core";
import { createPiIcon } from "./pi-icons";
import type { ScrollSteady } from "./scroll-steady";
import type { DialogueRow } from "./steps";

export interface OutlineTurn {
  /** 1-based display index of this user-prompted turn. */
  index: number;
  /** Target `data-message-key` in `<ol class="sandbox-dock-log">`. */
  messageKey: string;
  /** Agent answer `data-message-key` when available (prefer jumping to answer or question). */
  answerKey?: string;
  title: string;
  hasFormula: boolean;
  hasCards: boolean;
  running: boolean;
}

export interface SearchHit {
  messageKey: string;
  role: "user" | "agent" | "system";
  turnIndex: number;
  /** Matched snippet with exact `[matchStart, matchEnd)` inside `snippet`. */
  snippet: string;
  matchStart: number;
  matchEnd: number;
  /** True when the match falls inside a `$...$`, `$$...$$`, `\(...\)`, or `\[...\]` math span. */
  inFormula: boolean;
}

export interface ReadingBookmark {
  messageKey?: string;
  offsetPx: number;
  scrollTop: number;
}

const MATH_PATTERN = /\$\$[\s\S]+?\$\$|\\\[[\s\S]+?\\\]|\\\([\s\S]+?\\\)|(?<!\\)\$(?!\$)[^\n$]+?(?<!\\)\$/g;

function cleanLine(raw: string, maxChars = 54): string {
  const plain = raw
    .replace(/^〔[^〕\n]+〕\s*/u, "")
    .replace(/\s+/g, " ")
    .trim();
  const chars = Array.from(plain);
  return chars.length > maxChars ? `${chars.slice(0, maxChars).join("")}…` : plain;
}

/** Computes stable row keys matching `DialogueMessageList`'s `buildRowKeys`. */
export function navigatorRowKeys(rows: readonly DialogueRow[]): string[] {
  const seen = new Map<string, number>();
  return rows.map((row) => {
    let base: string;
    if (row.kind === "live") {
      base = `turn:${row.roundId}`;
    } else if (row.entry.role !== "user" && row.entry.round_id) {
      base = `turn:${row.entry.round_id}`;
    } else {
      base = `line:${row.entry.role}:${row.entry.ts}`;
    }
    const count = seen.get(base) ?? 0;
    seen.set(base, count + 1);
    return count === 0 ? base : `${base}#${count}`;
  });
}

function hasFormulaSyntax(text: string): boolean {
  MATH_PATTERN.lastIndex = 0;
  return MATH_PATTERN.test(text);
}

function isOffsetInMath(text: string, offset: number): boolean {
  MATH_PATTERN.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = MATH_PATTERN.exec(text)) !== null) {
    if (offset >= match.index && offset < match.index + match[0].length) return true;
  }
  return false;
}

/** Builds a compact numbered turn outline from the viewed thread's `DialogueRow[]`. */
export function buildTurnOutline(rows: readonly DialogueRow[]): OutlineTurn[] {
  const keys = navigatorRowKeys(rows);
  const turns: OutlineTurn[] = [];
  let current: OutlineTurn | null = null;

  rows.forEach((row, i) => {
    const key = keys[i];
    if (row.kind === "line" && row.entry.role === "user") {
      const text = row.entry.text.trim();
      const title =
        cleanLine(text) ||
        (text.startsWith("〔") ? t("sandbox.threads.fromInk") : t("sandbox.nav.untitledTurn"));
      current = {
        index: turns.length + 1,
        messageKey: key,
        title,
        hasFormula: hasFormulaSyntax(text),
        hasCards: false,
        running: false,
      };
      turns.push(current);
      return;
    }

    const answerText = row.kind === "line" ? row.entry.text : "";
    const stepTools = row.process?.steps.map((s) => s.toolName ?? "") ?? [];
    const hasCards = stepTools.some(
      (tool) =>
        tool.includes("sage") || tool.includes("scene") || tool.includes("sketch"),
    );

    if (!current) {
      current = {
        index: turns.length + 1,
        messageKey: key,
        answerKey: key,
        title: cleanLine(answerText) || t("sandbox.nav.untitledTurn"),
        hasFormula: hasFormulaSyntax(answerText),
        hasCards,
        running: row.kind === "live",
      };
      turns.push(current);
      return;
    }

    current.answerKey = key;
    if (hasFormulaSyntax(answerText)) current.hasFormula = true;
    if (hasCards) current.hasCards = true;
    if (row.kind === "live") current.running = true;
  });

  return turns;
}

/**
 * Searches raw Markdown prose & LaTeX formulas across the viewed thread.
 * NFKC + case-insensitive, returning exact highlighted snippets.
 */
export function searchDialogueTurns(
  rows: readonly DialogueRow[],
  query: string,
  maxHits = 80,
): SearchHit[] {
  const needle = query.normalize("NFKC").trim().toLowerCase();
  if (!needle) return [];
  const keys = navigatorRowKeys(rows);
  const hits: SearchHit[] = [];
  let turnIndex = 0;

  for (let i = 0; i < rows.length && hits.length < maxHits; i += 1) {
    const row = rows[i];
    if (row.kind === "line" && row.entry.role === "user") {
      turnIndex += 1;
    } else if (turnIndex === 0) {
      turnIndex = 1;
    }
    if (row.kind !== "line") continue;
    const raw = row.entry.text;
    if (!raw) continue;
    const lower = raw.normalize("NFKC").toLowerCase();
    // Keep one crisp hit per matching occurrence (capped per message to avoid noise).
    let from = 0;
    let perRow = 0;
    while (from < lower.length && hits.length < maxHits && perRow < 4) {
      const idx = lower.indexOf(needle, from);
      if (idx < 0) break;
      const inFormula = isOffsetInMath(raw, idx);
      const start = Math.max(0, idx - 26);
      const end = Math.min(raw.length, idx + needle.length + 34);
      const prefix = start > 0 ? "…" : "";
      const suffix = end < raw.length ? "…" : "";
      const slice = raw.slice(start, end).replace(/\s+/g, " ");
      const sliceLower = slice.normalize("NFKC").toLowerCase();
      const rel = Math.max(0, sliceLower.indexOf(needle));
      hits.push({
        messageKey: keys[i],
        role: row.entry.role,
        turnIndex,
        snippet: `${prefix}${slice}${suffix}`,
        matchStart: prefix.length + rel,
        matchEnd: prefix.length + rel + needle.length,
        inFormula,
      });
      from = idx + Math.max(1, needle.length);
      perRow += 1;
    }
  }

  return hits;
}

export interface ThreadNavigatorCallbacks {
  log: HTMLElement;
  scrollSteady: ScrollSteady;
}

export class ThreadNavigator {
  readonly trigger: HTMLButtonElement;
  readonly panel: HTMLElement;
  readonly returnPill: HTMLButtonElement;

  private readonly searchInput: HTMLInputElement;
  private readonly countEl: HTMLSpanElement;
  private readonly prevBtn: HTMLButtonElement;
  private readonly nextBtn: HTMLButtonElement;
  private readonly listEl: HTMLDivElement;

  private rows: DialogueRow[] = [];
  private outline: OutlineTurn[] = [];
  private hits: SearchHit[] = [];
  private activeHit = 0;
  private bookmark: ReadingBookmark | null = null;
  private openState = false;

  constructor(private readonly cb: ThreadNavigatorCallbacks) {
    this.trigger = document.createElement("button");
    this.trigger.type = "button";
    this.trigger.className = "sandbox-btn sandbox-btn-quiet pi-nav-trigger";
    this.trigger.title = t("sandbox.nav.openTitle");
    this.trigger.setAttribute("aria-label", t("sandbox.nav.openAria"));
    this.trigger.setAttribute("aria-expanded", "false");
    this.trigger.append(createPiIcon("outline"));
    this.trigger.onclick = () => this.toggle();

    this.panel = document.createElement("section");
    this.panel.className = "pi-nav-panel";
    this.panel.setAttribute("aria-label", t("sandbox.nav.panelAria"));
    this.panel.hidden = true;

    const bar = document.createElement("div");
    bar.className = "pi-nav-bar";

    const searchWrap = document.createElement("div");
    searchWrap.className = "pi-nav-search-wrap";
    this.searchInput = document.createElement("input");
    this.searchInput.type = "search";
    this.searchInput.className = "pi-nav-search";
    this.searchInput.placeholder = t("sandbox.nav.searchPlaceholder");
    this.searchInput.setAttribute("aria-label", t("sandbox.nav.searchPlaceholder"));
    this.searchInput.oninput = () => {
      this.activeHit = 0;
      this.recompute();
      this.renderList();
    };
    this.searchInput.addEventListener("keydown", (event) => {
      if (event.isComposing || event.keyCode === 229) return;
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        this.close(true);
      } else if (event.key === "Enter") {
        event.preventDefault();
        if (this.hits.length > 0) {
          this.stepHit(event.shiftKey ? -1 : 1, true);
        }
      }
    });
    searchWrap.append(createPiIcon("search", "pi-svg-icon pi-nav-search-icon"), this.searchInput);

    this.countEl = document.createElement("span");
    this.countEl.className = "pi-nav-count";

    this.prevBtn = document.createElement("button");
    this.prevBtn.type = "button";
    this.prevBtn.className = "pi-nav-icon-btn pi-nav-prev";
    this.prevBtn.title = t("sandbox.nav.prevHit");
    this.prevBtn.setAttribute("aria-label", t("sandbox.nav.prevHit"));
    this.prevBtn.append(createPiIcon("arrow-up"));
    this.prevBtn.onclick = () => this.stepHit(-1, true);

    this.nextBtn = document.createElement("button");
    this.nextBtn.type = "button";
    this.nextBtn.className = "pi-nav-icon-btn pi-nav-next";
    this.nextBtn.title = t("sandbox.nav.nextHit");
    this.nextBtn.setAttribute("aria-label", t("sandbox.nav.nextHit"));
    this.nextBtn.append(createPiIcon("arrow-down"));
    this.nextBtn.onclick = () => this.stepHit(1, true);

    const closeBtn = document.createElement("button");
    closeBtn.type = "button";
    closeBtn.className = "pi-nav-icon-btn pi-nav-close";
    closeBtn.title = t("sandbox.nav.close");
    closeBtn.setAttribute("aria-label", t("sandbox.nav.close"));
    closeBtn.append(createPiIcon("close"));
    closeBtn.onclick = () => this.close(true);

    bar.append(searchWrap, this.countEl, this.prevBtn, this.nextBtn, closeBtn);

    this.listEl = document.createElement("div");
    this.listEl.className = "pi-nav-list";
    this.panel.append(bar, this.listEl);

    this.returnPill = document.createElement("button");
    this.returnPill.type = "button";
    this.returnPill.className = "pi-nav-return";
    this.returnPill.hidden = true;
    this.returnPill.append(
      createPiIcon("return-anchor"),
      document.createTextNode(t("sandbox.nav.returnAnchor")),
    );
    this.returnPill.onclick = () => this.returnToBookmark();
  }

  get isOpen(): boolean {
    return this.openState;
  }

  setRows(rows: readonly DialogueRow[]): void {
    this.rows = [...rows];
    if (this.openState) {
      this.recompute();
      this.renderList();
    }
  }

  resetForThreadSwitch(): void {
    this.bookmark = null;
    this.returnPill.hidden = true;
    this.activeHit = 0;
    if (this.openState) {
      this.recompute();
      this.renderList();
    }
  }

  open(focusSearch = true): void {
    this.openState = true;
    this.panel.hidden = false;
    this.trigger.setAttribute("aria-expanded", "true");
    this.trigger.classList.add("is-active");
    this.recompute();
    this.renderList();
    if (focusSearch) {
      this.searchInput.focus();
      this.searchInput.select();
    }
  }

  close(restoreTriggerFocus = false): void {
    if (!this.openState) return;
    this.openState = false;
    this.panel.hidden = true;
    this.trigger.setAttribute("aria-expanded", "false");
    this.trigger.classList.remove("is-active");
    if (restoreTriggerFocus) this.trigger.focus();
  }

  toggle(): void {
    if (this.openState) this.close(false);
    else this.open(true);
  }

  /** Public jump helper (also reused by proof annotations to jump to quoted source). */
  jumpToMessage(messageKey: string, formulaQuery?: string): void {
    const escaped =
      typeof CSS !== "undefined" && CSS.escape
        ? CSS.escape(messageKey)
        : messageKey.replace(/"/g, '\\"');
    const row = this.cb.log.querySelector<HTMLElement>(`[data-message-key="${escaped}"]`);
    if (!row) return;

    this.captureBookmarkIfNeeded();

    let focusTarget: HTMLElement = row;
    if (formulaQuery) {
      const needle = formulaQuery.normalize("NFKC").trim().toLowerCase();
      const blocks = Array.from(row.querySelectorAll<HTMLElement>("[data-tex]"));
      const matchedMath = blocks.find((el) =>
        (el.getAttribute("data-tex") ?? "").normalize("NFKC").toLowerCase().includes(needle),
      );
      if (matchedMath) focusTarget = matchedMath;
    }

    this.cb.scrollSteady.pause();
    const viewRect = this.cb.log.getBoundingClientRect();
    const targetRect = focusTarget.getBoundingClientRect();
    const desiredTop = this.cb.log.scrollTop + (targetRect.top - viewRect.top) - 24;
    this.cb.log.scrollTop = Math.max(0, desiredTop);
    this.cb.scrollSteady.remark();
    this.cb.scrollSteady.resume();

    row.classList.remove("is-jump-highlight");
    void row.offsetWidth;
    row.classList.add("is-jump-highlight");
    window.setTimeout(() => row.classList.remove("is-jump-highlight"), 1900);
  }

  returnToBookmark(): void {
    const saved = this.bookmark;
    if (!saved) return;
    this.bookmark = null;
    this.returnPill.hidden = true;

    this.cb.scrollSteady.pause();
    let restored = false;
    if (saved.messageKey) {
      const escaped =
        typeof CSS !== "undefined" && CSS.escape
          ? CSS.escape(saved.messageKey)
          : saved.messageKey.replace(/"/g, '\\"');
      const row = this.cb.log.querySelector<HTMLElement>(`[data-message-key="${escaped}"]`);
      if (row) {
        const viewTop = this.cb.log.getBoundingClientRect().top;
        const rowTop = row.getBoundingClientRect().top;
        this.cb.log.scrollTop = Math.max(0, this.cb.log.scrollTop + (rowTop - viewTop) + saved.offsetPx);
        restored = true;
      }
    }
    if (!restored) {
      this.cb.log.scrollTop = saved.scrollTop;
    }
    this.cb.scrollSteady.remark();
    this.cb.scrollSteady.resume();
  }

  private captureBookmarkIfNeeded(): void {
    if (this.bookmark) return;
    const viewport = this.cb.log;
    const viewTop = viewport.getBoundingClientRect().top;
    const items = Array.from(viewport.children).filter(
      (child): child is HTMLElement =>
        child instanceof HTMLElement && child.hasAttribute("data-message-key"),
    );
    let anchor: HTMLElement | undefined;
    for (const item of items) {
      if (item.getBoundingClientRect().bottom > viewTop + 2) {
        anchor = item;
        break;
      }
    }
    this.bookmark = {
      messageKey: anchor?.dataset.messageKey,
      offsetPx: anchor ? Math.round(viewTop - anchor.getBoundingClientRect().top) : 0,
      scrollTop: viewport.scrollTop,
    };
    this.returnPill.hidden = false;
  }

  private recompute(): void {
    this.outline = buildTurnOutline(this.rows);
    const q = this.searchInput.value.trim();
    this.hits = q ? searchDialogueTurns(this.rows, q) : [];
    if (this.activeHit >= this.hits.length) this.activeHit = 0;
  }

  private stepHit(delta: number, jump: boolean): void {
    if (this.hits.length === 0) return;
    this.activeHit = (this.activeHit + delta + this.hits.length) % this.hits.length;
    this.renderList();
    if (jump) {
      const hit = this.hits[this.activeHit];
      this.jumpToMessage(hit.messageKey, hit.inFormula ? this.searchInput.value : undefined);
    }
  }

  private renderList(): void {
    const query = this.searchInput.value.trim();
    const searching = query.length > 0;
    this.prevBtn.hidden = !searching;
    this.nextBtn.hidden = !searching;
    this.prevBtn.disabled = this.hits.length === 0;
    this.nextBtn.disabled = this.hits.length === 0;

    if (searching) {
      this.countEl.textContent =
        this.hits.length > 0
          ? `${this.activeHit + 1} / ${this.hits.length}`
          : t("sandbox.nav.noHits");
      if (this.hits.length === 0) {
        const empty = document.createElement("div");
        empty.className = "pi-nav-empty";
        empty.textContent = t("sandbox.nav.noMatches");
        this.listEl.replaceChildren(empty);
        return;
      }
      this.listEl.replaceChildren(
        ...this.hits.map((hit, idx) => {
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = `pi-nav-item pi-nav-hit${idx === this.activeHit ? " is-active" : ""}`;
          btn.dataset.messageKey = hit.messageKey;

          const badge = document.createElement("span");
          badge.className = "pi-nav-badge";
          badge.textContent = `#${hit.turnIndex}`;

          const text = document.createElement("span");
          text.className = "pi-nav-text";
          const before = hit.snippet.slice(0, hit.matchStart);
          const matched = hit.snippet.slice(hit.matchStart, hit.matchEnd);
          const after = hit.snippet.slice(hit.matchEnd);
          if (before) text.append(document.createTextNode(before));
          if (matched) {
            const mark = document.createElement("mark");
            mark.className = "pi-nav-mark";
            mark.textContent = matched;
            text.append(mark);
          }
          if (after) text.append(document.createTextNode(after));

          btn.append(badge, text);
          if (hit.inFormula) {
            const tag = document.createElement("span");
            tag.className = "pi-nav-tag is-formula";
            tag.textContent = t("sandbox.nav.formulaTag");
            btn.append(tag);
          }
          btn.onclick = () => {
            this.activeHit = idx;
            this.renderList();
            this.jumpToMessage(hit.messageKey, hit.inFormula ? query : undefined);
          };
          return btn;
        }),
      );
      return;
    }

    this.countEl.textContent = t("sandbox.nav.turnCount", { count: this.outline.length });
    if (this.outline.length === 0) {
      const empty = document.createElement("div");
      empty.className = "pi-nav-empty";
      empty.textContent = t("sandbox.nav.emptyOutline");
      this.listEl.replaceChildren(empty);
      return;
    }

    this.listEl.replaceChildren(
      ...this.outline.map((turn) => {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "pi-nav-item pi-nav-turn";
        btn.dataset.messageKey = turn.messageKey;

        const badge = document.createElement("span");
        badge.className = "pi-nav-badge";
        badge.textContent = `#${turn.index}`;

        const title = document.createElement("span");
        title.className = "pi-nav-text";
        title.textContent = turn.title;
        title.title = turn.title;

        btn.append(badge, title);
        if (turn.hasFormula) {
          const tag = document.createElement("span");
          tag.className = "pi-nav-tag is-formula";
          tag.textContent = t("sandbox.nav.formulaTag");
          btn.append(tag);
        }
        if (turn.hasCards) {
          const tag = document.createElement("span");
          tag.className = "pi-nav-tag";
          tag.textContent = t("sandbox.nav.cardTag");
          btn.append(tag);
        }
        btn.onclick = () => this.jumpToMessage(turn.messageKey);
        return btn;
      }),
    );
  }
}
