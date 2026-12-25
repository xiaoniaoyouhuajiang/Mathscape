import { t, getLocale } from "../i18n/core";
import { createPiIcon } from "./pi-icons";
import {
  attention,
  filterThreads,
  reorderThreadIds,
  stateText,
  type ThreadScope,
  type ThreadSummary,
} from "./thread-summary";
import "./thread-list.css";

export interface ThreadMutationPatch {
  title?: string;
  pinned?: boolean;
  archived?: boolean;
  trashed?: boolean;
}

export interface ThreadListCallbacks {
  onView: (id: string, jump: boolean) => void;
  onMutate: (id: string, patch: ThreadMutationPatch) => Promise<boolean>;
  onVisibility: () => void;
  onReorder?: (orderedVisibleIds: string[]) => void;
  canRequestPinWidth?: () => boolean;
  onRequestPinWidth?: () => boolean;
}

/** Minimum dock width to pin the 248px thread rail while preserving >= 492px for math prose. */
const PIN_MIN_DOCK_WIDTH = 740;

function button(cls: string, label = ""): HTMLButtonElement {
  const b = document.createElement("button");
  b.type = "button";
  b.className = cls;
  if (label) b.textContent = label;
  return b;
}

function span(cls: string, text = ""): HTMLSpanElement {
  const node = document.createElement("span");
  node.className = cls;
  if (text) node.textContent = text;
  return node;
}

function dateLabel(timestamp: string): string {
  const date = new Date(timestamp);
  if (!Number.isFinite(date.getTime())) return "";
  const now = new Date();
  const format: Intl.DateTimeFormatOptions =
    date.toDateString() === now.toDateString()
      ? { hour: "2-digit", minute: "2-digit", hour12: false }
      : {
          year: date.getFullYear() === now.getFullYear() ? undefined : "numeric",
          month: "short",
          day: "numeric",
        };
  return new Intl.DateTimeFormat(getLocale(), format).format(date);
}

function signalLabel(row: ThreadSummary): string {
  return t("sandbox.threads.target", { label: row.label, state: stateText(row) });
}

export class ThreadList {
  readonly trigger = button("pi-thread-trigger");
  readonly signal = button("pi-thread-signal");
  readonly caption = span("pi-thread-eyebrow");
  private readonly panel = document.createElement("section");
  private readonly searchWrap = document.createElement("div");
  private readonly search = document.createElement("input");
  private readonly scopes = document.createElement("div");
  private readonly scopeAllBtn = button("pi-thread-scope is-active");
  private readonly scopeArchivedBtn = button("pi-thread-scope");
  private readonly scopeTrashBtn = button("pi-thread-scope");
  private readonly undoBar = document.createElement("div");
  private readonly undoText = span("pi-thread-undo-text");
  private readonly undoBtn = button("pi-thread-undo-btn");
  private readonly list = document.createElement("div");
  private readonly pin = button("pi-thread-pin");
  private readonly current = span("pi-thread-current");
  private readonly mark = span("pi-thread-mark");
  private readonly badge = span("pi-thread-badge");
  private readonly status = span("pi-thread-state");
  private readonly rowsMap = new Map<string, HTMLElement>();
  private rows: ThreadSummary[] = [];
  private viewing = "";
  private pinned = false;
  private scope: ThreadScope = "all";
  private openMenuId: string | null = null;
  private renamingId: string | null = null;
  private lastTrashed: { id: string; title: string } | null = null;
  private suppressClickUntil = 0;
  private dragCleanup: (() => void) | null = null;

  constructor(
    private readonly dock: HTMLElement,
    private readonly handle: HTMLButtonElement,
    private readonly callbacks: ThreadListCallbacks,
  ) {
    const label = t("sandbox.threads.list");
    this.trigger.setAttribute("aria-label", label);
    this.trigger.setAttribute("aria-expanded", "false");
    this.trigger.append(
      createPiIcon("threads", "pi-svg-icon pi-thread-trigger-icon"),
      this.current,
      this.mark,
      createPiIcon("chevron-down", "pi-svg-icon pi-thread-trigger-chevron"),
    );
    this.trigger.onclick = () => (this.panel.hidden ? this.open() : this.close());

    this.signal.hidden = true;
    this.signal.append(span("pi-thread-mark"), this.status);
    this.signal.setAttribute("aria-live", "polite");
    this.signal.onclick = () => {
      const row = this.target;
      if (row) this.pick(row.id, true);
    };

    this.badge.hidden = true;
    this.badge.setAttribute("aria-hidden", "true");
    handle.append(this.badge);

    this.panel.hidden = true;
    this.panel.className = "pi-threads";
    this.panel.setAttribute("aria-label", label);

    const head = document.createElement("div");
    head.className = "pi-thread-head";
    const close = button("pi-thread-close");
    close.setAttribute("aria-label", t("sandbox.threads.close"));
    close.append(createPiIcon("close"));
    close.onclick = () => this.close();

    this.syncPinButton();
    this.pin.onclick = () => {
      if (this.pinned) {
        this.setPinned(false);
        return;
      }
      if (this.dock.clientWidth < PIN_MIN_DOCK_WIDTH) {
        const widened = this.callbacks.onRequestPinWidth?.() ?? false;
        if (!widened && this.dock.clientWidth < PIN_MIN_DOCK_WIDTH) {
          this.syncPinButton();
          return;
        }
      }
      this.setPinned(true);
    };
    head.append(span("pi-thread-heading", label), this.pin, close);

    this.searchWrap.className = "pi-thread-search-wrap";
    this.search.type = "search";
    this.search.className = "pi-thread-search";
    this.search.placeholder = t("sandbox.threads.filter");
    this.search.setAttribute("aria-label", this.search.placeholder);
    this.search.oninput = () => this.render();
    this.searchWrap.append(createPiIcon("search", "pi-svg-icon pi-thread-search-icon"), this.search);

    this.scopes.className = "pi-thread-scopes";
    this.scopes.setAttribute("role", "tablist");
    this.scopeAllBtn.dataset.scope = "all";
    this.scopeArchivedBtn.dataset.scope = "archived";
    this.scopeTrashBtn.dataset.scope = "trash";
    this.scopeAllBtn.onclick = () => this.setScope("all");
    this.scopeArchivedBtn.onclick = () => this.setScope("archived");
    this.scopeTrashBtn.onclick = () => this.setScope("trash");
    this.scopes.append(this.scopeAllBtn, this.scopeArchivedBtn, this.scopeTrashBtn);

    this.undoBar.className = "pi-thread-undo";
    this.undoBar.hidden = true;
    this.undoBtn.textContent = t("sandbox.threads.undo");
    this.undoBtn.onclick = () => void this.undoTrash();
    this.undoBar.append(this.undoText, this.undoBtn);

    this.list.className = "pi-thread-list";
    this.list.addEventListener("pointerdown", (event) => this.onListPointerDown(event));
    this.panel.append(head, this.searchWrap, this.scopes, this.undoBar, this.list);

    this.panel.addEventListener("keydown", (event) => {
      if (event.isComposing || event.keyCode === 229) return;
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        if (this.openMenuId) {
          const id = this.openMenuId;
          this.openMenuId = null;
          this.render();
          this.rowsMap.get(id)?.querySelector<HTMLButtonElement>(".pi-thread-more")?.focus();
          return;
        }
        if (this.renamingId) {
          const id = this.renamingId;
          this.renamingId = null;
          this.render();
          this.rowsMap.get(id)?.querySelector<HTMLButtonElement>(".pi-thread-item")?.focus();
          return;
        }
        this.close();
        return;
      }
      if (this.renamingId) return;
      const items = Array.from(this.list.querySelectorAll<HTMLButtonElement>(".pi-thread-item"));
      if (event.key === "Enter" && event.target === this.search) {
        event.preventDefault();
        items[0]?.click();
      } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        const i = items.indexOf(document.activeElement as HTMLButtonElement);
        event.preventDefault();
        if (event.key === "ArrowUp" && i === 0) {
          this.search.focus();
        } else {
          const nextIdx =
            i < 0
              ? 0
              : Math.max(0, Math.min(i + (event.key === "ArrowDown" ? 1 : -1), items.length - 1));
          items[nextIdx]?.focus();
        }
      }
    });

    document.addEventListener("pointerdown", (event) => {
      if (!this.openMenuId || this.panel.hidden) return;
      const target = event.target;
      if (
        target instanceof Element &&
        !target.closest(".pi-thread-menu") &&
        !target.closest(".pi-thread-more")
      ) {
        this.openMenuId = null;
        this.render();
      }
    });

    dock.append(this.panel);
    new ResizeObserver(() => this.resize()).observe(dock);
  }

  get overlayOpen(): boolean {
    return !this.panel.hidden && !this.pinned;
  }

  get target(): ThreadSummary | undefined {
    return attention(this.rows);
  }

  get viewed(): ThreadSummary | undefined {
    return this.rows.find((row) => row.id === this.viewing);
  }

  private resize(): void {
    const wide = this.dock.clientWidth >= PIN_MIN_DOCK_WIDTH;
    if (!wide && this.pinned && !this.dock.hidden) this.close(false);
    this.syncPinButton();
  }

  private syncPinButton(): void {
    const wide = this.dock.clientWidth >= PIN_MIN_DOCK_WIDTH;
    const canWiden = this.callbacks.canRequestPinWidth?.() ?? false;
    const canPin = this.pinned || wide || canWiden;
    const text = t(this.pinned ? "sandbox.threads.unpinRail" : "sandbox.threads.pinRail");
    const tip = this.pinned
      ? t("sandbox.threads.unpinRailTitle")
      : canPin
        ? t("sandbox.threads.pinRailTitle")
        : t("sandbox.threads.pinRailTooNarrow");
    this.pin.hidden = false;
    this.pin.disabled = !canPin;
    this.pin.replaceChildren(
      createPiIcon(this.pinned ? "unpin-rail" : "pin-rail"),
      span("pi-thread-pin-label", text),
    );
    this.pin.title = tip;
    this.pin.setAttribute("aria-label", text);
    this.pin.setAttribute("aria-pressed", String(this.pinned));
  }

  private setPinned(pinned: boolean): void {
    this.pinned = pinned;
    this.dock.classList.toggle("pi-threads-pinned", pinned);
    this.syncPinButton();
    for (const child of this.dock.children) {
      if (child instanceof HTMLElement && child !== this.panel) {
        child.inert = this.overlayOpen;
      }
    }
    this.callbacks.onVisibility();
  }

  private setScope(next: ThreadScope): void {
    if (this.scope === next) return;
    this.scope = next;
    this.openMenuId = null;
    this.renamingId = null;
    this.render();
  }

  private open(): void {
    this.resize();
    this.panel.hidden = false;
    this.trigger.setAttribute("aria-expanded", "true");
    this.search.value = "";
    this.scope = "all";
    this.openMenuId = null;
    this.renamingId = null;
    this.render();
    this.search.focus();
    this.setPinned(false);
    this.rowsMap.get(this.viewing)?.scrollIntoView({ block: "nearest" });
  }

  close(focus = true): void {
    this.dragCleanup?.();
    if (this.panel.hidden) return;
    this.panel.hidden = true;
    this.openMenuId = null;
    this.renamingId = null;
    this.list.replaceChildren();
    this.rowsMap.clear();
    this.search.value = "";
    this.trigger.setAttribute("aria-expanded", "false");
    this.setPinned(false);
    if (focus) this.trigger.focus();
  }

  private pick(id: string, jump: boolean): void {
    const row = this.rows.find((item) => item.id === id);
    if (row?.trashed) return;
    if (!this.pinned) this.close();
    this.callbacks.onView(id, jump || !!row?.waiting);
  }

  private async undoTrash(): Promise<void> {
    const target = this.lastTrashed;
    if (!target) return;
    const ok = await this.callbacks.onMutate(target.id, { trashed: false });
    if (ok) {
      this.lastTrashed = null;
      this.undoBar.hidden = true;
      if (this.scope === "trash" && !this.rows.some((r) => r.trashed)) {
        this.scope = "all";
      }
      this.render();
    }
  }

  update(rows: ThreadSummary[], viewing: string): void {
    this.rows = rows;
    this.viewing = viewing;
    const current = this.viewed;
    this.trigger.disabled = !current;
    this.trigger.dataset.threadId = viewing;
    this.trigger.dataset.state = current?.state ?? "idle";
    this.trigger.dataset.active = String(!!current?.active);
    this.current.textContent = current?.title ?? t("sandbox.threads.list");
    this.trigger.title = current
      ? [...new Set([current.label, current.title, stateText(current)])].filter(Boolean).join(" · ")
      : "";
    this.trigger.setAttribute("aria-description", this.trigger.title);
    this.caption.textContent = current?.label ?? t("sandbox.threads.list");
    this.mark.hidden = !current || current.state === "idle";

    const target = this.target;
    const status = target ? signalLabel(target) : "";
    this.signal.hidden = !target;
    if (this.status.textContent !== status) this.status.textContent = status;
    this.signal.title = target ? `${target.title} · ${status}` : "";
    this.signal.dataset.state = this.handle.dataset.state = target?.state ?? "idle";
    this.handle.classList.toggle(
      "is-busy",
      rows.some((r) => !r.trashed && (r.state === "running" || r.state === "ink" || r.state === "processing")),
    );
    const pending = rows.reduce((n, r) => n + (r.trashed ? 0 : r.waiting), 0);
    this.badge.hidden = !target;
    this.badge.textContent = pending
      ? pending > 9
        ? "9+"
        : String(pending)
      : target?.state === "failed"
        ? "!"
        : "";
    const handleLabel = this.handle.getAttribute("aria-label") ?? "";
    this.handle.title = status ? `${handleLabel} · ${status}` : handleLabel;
    this.handle.setAttribute("aria-description", status);

    if (this.lastTrashed && !rows.some((r) => r.id === this.lastTrashed?.id && r.trashed)) {
      this.lastTrashed = null;
      this.undoBar.hidden = true;
    }

    if (!this.panel.hidden) this.render();
    else this.rowsMap.clear();
  }

  private renderScopes(): void {
    const archivedCount = this.rows.filter((r) => !r.trashed && r.archived).length;
    const trashedCount = this.rows.filter((r) => r.trashed).length;
    if (this.scope === "archived" && archivedCount === 0) this.scope = "all";
    if (this.scope === "trash" && trashedCount === 0) this.scope = "all";

    this.scopeAllBtn.textContent = t("sandbox.threads.scopeAll");
    this.scopeArchivedBtn.textContent = t("sandbox.threads.scopeArchived", { n: archivedCount });
    this.scopeTrashBtn.textContent = t("sandbox.threads.scopeTrash", { n: trashedCount });
    this.scopeArchivedBtn.hidden = archivedCount === 0 && this.scope !== "archived";
    this.scopeTrashBtn.hidden = trashedCount === 0 && this.scope !== "trash";
    this.scopes.hidden = this.scopeArchivedBtn.hidden && this.scopeTrashBtn.hidden;

    for (const btn of [this.scopeAllBtn, this.scopeArchivedBtn, this.scopeTrashBtn]) {
      const active = btn.dataset.scope === this.scope;
      btn.classList.toggle("is-active", active);
      btn.setAttribute("aria-selected", String(active));
    }
  }

  private render(): void {
    this.renderScopes();

    if (this.renamingId) {
      const activeInput = this.list.querySelector<HTMLInputElement>(".pi-thread-rename-input");
      if (activeInput && document.activeElement === activeInput) return;
    }

    const matches = filterThreads(this.rows, this.scope, this.search.value);
    const canDragOrder =
      Boolean(this.callbacks.onReorder) &&
      this.scope !== "trash" &&
      this.search.value.trim().length === 0 &&
      !this.renamingId &&
      !this.openMenuId;
    const pinnedCount = matches.filter((r) => !r.trashed && r.pinned).length;
    const regularCount = matches.filter((r) => !r.trashed && !r.pinned).length;
    const ids = new Set(matches.map((row) => row.id));
    for (const [id, el] of this.rowsMap) {
      if (!ids.has(id)) {
        el.remove();
        this.rowsMap.delete(id);
      }
    }

    if (!matches.length) {
      const emptyKey =
        this.scope === "trash"
          ? "sandbox.threads.noneTrash"
          : this.scope === "archived"
            ? "sandbox.threads.noneArchived"
            : "sandbox.threads.none";
      this.list.replaceChildren(span("pi-thread-none", t(emptyKey)));
      return;
    }
    this.list.querySelector(".pi-thread-none")?.remove();

    matches.forEach((row, i) => {
      let wrap = this.rowsMap.get(row.id);
      if (!wrap) {
        wrap = document.createElement("div");
        wrap.className = "pi-thread-row";
        wrap.dataset.threadId = row.id;
        this.rowsMap.set(row.id, wrap);
      }
      wrap.dataset.state = row.state;
      wrap.dataset.active = String(row.active);
      wrap.classList.toggle("is-pinned", row.pinned);
      wrap.classList.toggle("is-archived", row.archived);
      wrap.classList.toggle("is-trashed", row.trashed);
      wrap.classList.toggle("has-menu", this.openMenuId === row.id);
      const rowDraggable =
        canDragOrder && !row.trashed && (row.pinned ? pinnedCount > 1 : regularCount > 1);
      wrap.classList.toggle("is-draggable", rowDraggable);

      if (this.renamingId === row.id) {
        wrap.replaceChildren(this.buildRenameForm(row));
      } else {
        wrap.replaceChildren(...this.buildRowNodes(row));
      }

      if (this.list.children[i] !== wrap) {
        this.list.insertBefore(wrap, this.list.children[i] ?? null);
      }
    });
  }

  private buildRenameForm(row: ThreadSummary): HTMLElement {
    const form = document.createElement("form");
    form.className = "pi-thread-rename";
    const input = document.createElement("input");
    input.type = "text";
    input.className = "pi-thread-rename-input";
    input.value = row.customTitle || row.title;
    input.placeholder = t("sandbox.threads.renamePlaceholder");
    input.setAttribute("aria-label", input.placeholder);
    const actions = document.createElement("div");
    actions.className = "pi-thread-rename-actions";
    const save = button("pi-thread-rename-save", t("sandbox.threads.renameSave"));
    save.type = "submit";
    const cancel = button("pi-thread-rename-cancel", t("sandbox.threads.renameCancel"));
    cancel.onclick = () => {
      this.renamingId = null;
      this.render();
    };
    actions.append(cancel, save);
    form.append(input, actions);
    form.onsubmit = (event) => {
      event.preventDefault();
      const nextTitle = input.value.trim();
      this.renamingId = null;
      void this.callbacks.onMutate(row.id, { title: nextTitle });
    };
    queueMicrotask(() => {
      input.focus();
      input.select();
    });
    return form;
  }

  private buildRowNodes(row: ThreadSummary): HTMLElement[] {
    const item = button("pi-thread-item");
    item.dataset.threadId = row.id;
    item.dataset.state = row.state;
    item.dataset.active = String(row.active);
    item.setAttribute("aria-current", String(row.id === this.viewing && !row.trashed));
    const state = stateText(row);
    const active = row.active && !row.trashed ? t("sandbox.threads.active") : "";
    item.title = [row.label, row.title, active, state].filter(Boolean).join(" · ");
    item.onclick = () => {
      if (Date.now() < this.suppressClickUntil) return;
      if (row.trashed) return;
      this.pick(row.id, false);
    };

    const slot = span("pi-thread-slot");
    if (row.state !== "idle") {
      slot.append(span("pi-thread-mark"));
    } else if (row.pinned) {
      slot.append(createPiIcon("pin", "pi-svg-icon pi-thread-pin-mark"));
    } else {
      slot.append(span("pi-thread-mark"));
    }

    const titleRow = span("pi-thread-title-row");
    titleRow.append(span("pi-thread-name", row.title));

    const meta = span("pi-thread-meta");
    if (row.title !== row.label) meta.append(span("pi-thread-id", row.label));
    if (active) meta.append(span("pi-thread-active", active));
    if (row.archived) meta.append(span("pi-thread-tag", t("sandbox.threads.archivedBadge")));
    if (state) meta.append(span("pi-thread-state", state));
    meta.append(span("pi-thread-date", dateLabel(row.trashed ? row.trashedAt || row.timestamp : row.timestamp)));

    item.append(slot, titleRow, meta);
    if (row.preview && row.preview !== row.title) {
      item.append(span("pi-thread-preview", row.preview));
    }

    if (row.trashed) {
      const restoreBtn = button("pi-thread-restore");
      restoreBtn.append(
        createPiIcon("restore"),
        span("", t("sandbox.threads.restoreThread")),
      );
      restoreBtn.onclick = (event) => {
        event.stopPropagation();
        void this.callbacks.onMutate(row.id, { trashed: false }).then((ok) => {
          if (ok && this.lastTrashed?.id === row.id) {
            this.lastTrashed = null;
            this.undoBar.hidden = true;
          }
        });
      };
      return [item, restoreBtn];
    }

    const more = button("pi-thread-more");
    more.setAttribute("aria-label", `${row.title} · ${t("sandbox.threads.moreActions")}`);
    more.setAttribute("aria-haspopup", "menu");
    more.setAttribute("aria-expanded", String(this.openMenuId === row.id));
    more.append(createPiIcon("more"));
    more.onclick = (event) => {
      event.stopPropagation();
      this.openMenuId = this.openMenuId === row.id ? null : row.id;
      this.render();
    };

    const out: HTMLElement[] = [item, more];
    if (this.openMenuId === row.id) {
      out.push(this.buildActionMenu(row));
    }
    return out;
  }

  private buildActionMenu(row: ThreadSummary): HTMLElement {
    const menu = document.createElement("div");
    menu.className = "pi-thread-menu";
    menu.setAttribute("role", "menu");
    const busyOrWaiting =
      row.waiting > 0 || row.state === "running" || row.state === "ink";

    const addAction = (
      icon: Parameters<typeof createPiIcon>[0],
      label: string,
      onClick: () => void,
      opts?: { danger?: boolean; disabled?: boolean },
    ) => {
      const btn = button(`pi-thread-menu-item${opts?.danger ? " is-danger" : ""}`);
      btn.setAttribute("role", "menuitem");
      if (opts?.disabled) btn.disabled = true;
      btn.append(createPiIcon(icon), span("", label));
      btn.onclick = (event) => {
        event.stopPropagation();
        this.openMenuId = null;
        onClick();
      };
      menu.append(btn);
    };

    addAction("edit", t("sandbox.threads.rename"), () => {
      this.renamingId = row.id;
      this.render();
    });

    addAction(
      "pin",
      t(row.pinned ? "sandbox.threads.unpinThread" : "sandbox.threads.pinThread"),
      () => {
        void this.callbacks.onMutate(row.id, { pinned: !row.pinned });
      },
    );

    addAction(
      row.archived ? "unarchive" : "archive",
      t(row.archived ? "sandbox.threads.unarchiveThread" : "sandbox.threads.archiveThread"),
      () => {
        void this.callbacks.onMutate(row.id, { archived: !row.archived });
      },
      { disabled: !row.archived && busyOrWaiting },
    );

    addAction(
      "trash",
      t("sandbox.threads.trashThread"),
      () => {
        const snapshotTitle = row.title;
        void this.callbacks.onMutate(row.id, { trashed: true }).then((ok) => {
          if (!ok) return;
          this.lastTrashed = { id: row.id, title: snapshotTitle };
          this.undoText.textContent = t("sandbox.threads.trashedUndo", { title: snapshotTitle });
          this.undoBar.hidden = false;
        });
      },
      { danger: true, disabled: busyOrWaiting },
    );

    return menu;
  }

  private onListPointerDown(event: PointerEvent): void {
    if (event.button !== 0 || !this.callbacks.onReorder) return;
    if (this.scope === "trash" || this.search.value.trim() || this.renamingId || this.openMenuId) {
      return;
    }
    const target = event.target instanceof Element ? event.target : null;
    if (!target || target.closest(".pi-thread-more, .pi-thread-menu, .pi-thread-restore, input, form")) {
      return;
    }
    const rowEl = target.closest<HTMLElement>(".pi-thread-row[data-thread-id]");
    const draggedId = rowEl?.dataset.threadId;
    if (!rowEl || !draggedId || !rowEl.classList.contains("is-draggable")) return;

    const matches = filterThreads(this.rows, this.scope, this.search.value);
    const visibleIds = matches.map((row) => row.id);
    const fromIdx = visibleIds.indexOf(draggedId);
    if (fromIdx < 0) return;
    const draggedPinned = matches[fromIdx].pinned;

    let groupFirst = fromIdx;
    while (groupFirst > 0 && matches[groupFirst - 1].pinned === draggedPinned) groupFirst--;
    let groupLast = fromIdx;
    while (groupLast < matches.length - 1 && matches[groupLast + 1].pinned === draggedPinned) {
      groupLast++;
    }
    if (groupFirst === groupLast) return;

    const pointerId = event.pointerId;
    const startY = event.clientY;
    let dragging = false;
    let dropSlot = fromIdx;
    let indicatorEl: HTMLElement | null = null;
    let indicatorCls: "is-drop-before" | "is-drop-after" | null = null;

    const clearIndicator = () => {
      if (indicatorEl && indicatorCls) indicatorEl.classList.remove(indicatorCls);
      indicatorEl = null;
      indicatorCls = null;
    };

    const updateIndicator = (slot: number) => {
      dropSlot = slot;
      clearIndicator();
      if (slot === fromIdx || slot === fromIdx + 1) return;
      if (slot <= groupLast) {
        const el = this.rowsMap.get(visibleIds[slot]) ?? null;
        if (el) {
          el.classList.add("is-drop-before");
          indicatorEl = el;
          indicatorCls = "is-drop-before";
        }
      } else {
        const el = this.rowsMap.get(visibleIds[groupLast]) ?? null;
        if (el) {
          el.classList.add("is-drop-after");
          indicatorEl = el;
          indicatorCls = "is-drop-after";
        }
      }
    };

    const computeSlot = (clientY: number): number => {
      for (let i = groupFirst; i <= groupLast; i++) {
        const el = this.rowsMap.get(visibleIds[i]);
        if (!el) continue;
        const rect = el.getBoundingClientRect();
        if (clientY < rect.top + rect.height / 2) return i;
      }
      return groupLast + 1;
    };

    const cleanup = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onCancel);
      window.removeEventListener("keydown", onKeydown, true);
      clearIndicator();
      rowEl.classList.remove("is-dragging");
      this.list.classList.remove("is-reordering");
      if (this.dragCleanup === cleanup) this.dragCleanup = null;
    };

    const onMove = (ev: PointerEvent) => {
      if (ev.pointerId !== pointerId) return;
      if (!dragging) {
        if (Math.abs(ev.clientY - startY) < 6) return;
        dragging = true;
        rowEl.classList.add("is-dragging");
        this.list.classList.add("is-reordering");
        window.getSelection()?.removeAllRanges();
      }
      const listRect = this.list.getBoundingClientRect();
      if (ev.clientY < listRect.top + 28) this.list.scrollTop -= 8;
      else if (ev.clientY > listRect.bottom - 28) this.list.scrollTop += 8;
      updateIndicator(computeSlot(ev.clientY));
    };

    const onUp = (ev: PointerEvent) => {
      if (ev.pointerId !== pointerId) return;
      const didDrag = dragging;
      const finalSlot = dropSlot;
      cleanup();
      if (!didDrag) return;
      this.suppressClickUntil = Date.now() + 260;
      const toIndex = finalSlot > fromIdx ? finalSlot - 1 : finalSlot;
      if (toIndex !== fromIdx) {
        this.callbacks.onReorder?.(reorderThreadIds(visibleIds, draggedId, toIndex));
      }
    };

    const onCancel = (ev: PointerEvent) => {
      if (ev.pointerId !== pointerId) return;
      if (dragging) this.suppressClickUntil = Date.now() + 260;
      cleanup();
    };

    const onKeydown = (ev: KeyboardEvent) => {
      if (ev.key !== "Escape") return;
      ev.preventDefault();
      ev.stopPropagation();
      if (dragging) this.suppressClickUntil = Date.now() + 260;
      cleanup();
    };

    this.dragCleanup?.();
    this.dragCleanup = cleanup;
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onCancel);
    window.addEventListener("keydown", onKeydown, true);
  }
}
