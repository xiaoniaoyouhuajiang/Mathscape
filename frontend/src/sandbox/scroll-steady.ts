/**
 * Keeps the reader's visible paragraph/equation anchored at the exact same
 * viewport pixel while messages above it change height (KaTeX layout, tool
 * step expand/collapse, Sage/Scene/Sketch decks, or live streaming growth).
 *
 * Adapted from Kettu's `scroll-steady.ts`: Chromium/WebKit native
 * `overflow-anchor` misses dynamic height changes from KaTeX & collapsible
 * regions, so we turn it off while the reader is scrolled away from the bottom
 * and maintain a subpixel-accurate anchor stack (`MAX_DEPTH = 16`).
 */

export interface ScrollSteady {
  /** Reconcile viewport offset after a DOM commit or resize. */
  settle(): void;
  /** Call at the start of the viewport's `scroll` listener. */
  scrolled(): void;
  /** Re-pick anchor marks after an intentional programmatic jump/thread switch. */
  remark(): void;
  /** Temporarily pause corrections during programmatic smooth scroll or restore. */
  pause(): void;
  /** Resume corrections immediately. */
  resume(): void;
  /** Observe a mounted message row so height changes inside it trigger `settle`. */
  observeItem(element: Element): void;
  /** Stop observing a removed message row. */
  unobserveItem(element: Element): void;
  dispose(): void;
}

export interface ScrollSteadyOptions {
  viewport: HTMLElement;
  /** Returns true when the reader owns the scroll position (away from bottom). */
  holds: () => boolean;
  /** Optional callback reporting pixel shift applied by a correction. */
  onShift?: (by: number) => void;
}

interface Mark {
  element: Element;
  edge: "top" | "bottom";
  place: number;
}

const MAX_DEPTH = 16;
const MARK_REACH = 0.4;
const EPSILON_PX = 0.5;
const READER_EVENTS = ["wheel", "touchmove", "pointerdown", "keydown", "scrollend"] as const;

/** Binary-searches the first child whose bottom edge falls below `y`. */
function firstBelow(items: readonly Element[], y: number): Element | undefined {
  let from = 0;
  let to = items.length;
  while (from < to) {
    const mid = (from + to) >> 1;
    if (items[mid].getBoundingClientRect().bottom > y) to = mid;
    else from = mid + 1;
  }
  return items[from];
}

/** First non-sticky/non-absolute child ending below `y`. */
function childBelow(parent: Element, y: number): Element | undefined {
  for (const child of parent.children) {
    const box = child.getBoundingClientRect();
    if (box.height <= 0 || box.bottom <= y) continue;
    const { position } = getComputedStyle(child);
    if (position === "sticky" || position === "fixed" || position === "absolute") continue;
    return child;
  }
  return undefined;
}

export function attachScrollSteady({
  viewport,
  holds,
  onShift,
}: ScrollSteadyOptions): ScrollSteady {
  let marks: Mark[] = [];
  let base = viewport.scrollTop;
  let owed = 0;
  let holding = false;
  let paused = false;

  const placeOf = ({ element, edge }: Pick<Mark, "element" | "edge">): number =>
    element.getBoundingClientRect()[edge] -
    viewport.getBoundingClientRect().top +
    viewport.scrollTop;

  const markOf = (element: Element): Mark => {
    const view = viewport.getBoundingClientRect();
    const box = element.getBoundingClientRect();
    const edge = box.top < view.top && box.bottom <= view.bottom ? "bottom" : "top";
    return { element, edge, place: placeOf({ element, edge }) };
  };

  const pick = (): void => {
    marks = [];
    owed = 0;
    const view = viewport.getBoundingClientRect();
    if (view.height <= 0) return;
    const items = Array.from(viewport.children).filter((child) =>
      child.hasAttribute("data-message-key"),
    );
    let at = firstBelow(items, view.top + 1);
    for (let depth = 0; at && depth < MAX_DEPTH; depth++) {
      marks.unshift(markOf(at));
      at = childBelow(at, view.top + 1);
    }
  };

  const markShown = (): Mark | undefined =>
    marks.find(({ element }) => element.isConnected && element.getClientRects().length > 0);

  const remark = (): void => {
    base = viewport.scrollTop;
    const mark = markShown();
    const view = viewport.getBoundingClientRect();
    const box = mark?.element.getBoundingClientRect();
    if (!box || box.bottom <= view.top || box.top > view.top + view.height * MARK_REACH) {
      pick();
      return;
    }
    marks = marks
      .filter(({ element }) => element.isConnected)
      .map(({ element }) => markOf(element));
  };

  const hold = (): boolean => {
    const next = !paused && holds();
    if (next !== holding) {
      holding = next;
      viewport.style.overflowAnchor = next ? "none" : "";
      remark();
      return false;
    }
    return holding;
  };

  const correct = (by: number): void => {
    const from = viewport.scrollTop;
    viewport.scrollTop = from + by + owed;
    const moved = viewport.scrollTop - from;
    if (moved !== 0) onShift?.(moved);
    const left = by + owed - moved;
    remark();
    owed = Math.abs(left) < 1 ? left : 0;
  };

  const settle = (): void => {
    if (!hold()) return;
    const mark = markShown();
    if (!mark || Math.abs(viewport.scrollTop - base) > EPSILON_PX) {
      remark();
      return;
    }
    const by = placeOf(mark) - mark.place;
    if (Math.abs(by) > EPSILON_PX) correct(by);
  };

  const scrolled = (): void => {
    if (!hold()) return;
    const moved = viewport.scrollTop - base;
    const mark = markShown();
    const by = mark ? placeOf(mark) - mark.place : 0;
    if (
      Math.abs(by) > EPSILON_PX &&
      Math.abs(moved - by) > 1 &&
      Math.abs(moved) < viewport.clientHeight
    ) {
      correct(by);
    } else {
      remark();
    }
  };

  const resume = (): void => {
    if (!paused) return;
    paused = false;
    hold();
  };

  const pause = (): void => {
    paused = true;
    hold();
  };

  for (const name of READER_EVENTS) {
    viewport.addEventListener(name, resume, { passive: true });
  }

  const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(settle);
  observer?.observe(viewport);

  return {
    settle,
    scrolled,
    remark,
    pause,
    resume,
    observeItem(element: Element) {
      observer?.observe(element);
    },
    unobserveItem(element: Element) {
      observer?.unobserve(element);
    },
    dispose() {
      observer?.disconnect();
      for (const name of READER_EVENTS) {
        viewport.removeEventListener(name, resume);
      }
      viewport.style.overflowAnchor = "";
    },
  };
}
