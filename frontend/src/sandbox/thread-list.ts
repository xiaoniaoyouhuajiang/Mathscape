import { t, getLocale } from "../i18n/core";
import { attention, stateText, threadMatches, type ThreadSummary } from "./thread-summary";
import "./thread-list.css";

function button(cls: string, label = "") {
  const b = document.createElement("button");
  b.type = "button";
  b.className = cls;
  b.textContent = label;
  return b;
}

function span(cls: string, text = "") {
  const node = document.createElement("span");
  node.className = cls;
  node.textContent = text;
  return node;
}

function dateLabel(timestamp: string): string {
  const date = new Date(timestamp);
  if (!Number.isFinite(date.getTime())) return "";
  const now = new Date();
  const format: Intl.DateTimeFormatOptions = date.toDateString() === now.toDateString()
    ? { hour:"2-digit", minute:"2-digit", hour12:false }
    : { year:date.getFullYear() === now.getFullYear() ? undefined : "numeric", month:"short", day:"numeric" };
  return new Intl.DateTimeFormat(getLocale(), format).format(date);
}

function signalLabel(row: ThreadSummary) {
  return t("sandbox.threads.target", { label:row.label, state:stateText(row) });
}

export class ThreadList {
  readonly trigger = button("pi-thread-trigger");
  readonly signal = button("pi-thread-signal");
  readonly caption = span("pi-thread-eyebrow");
  private readonly panel = document.createElement("section");
  private readonly search = document.createElement("input");
  private readonly list = document.createElement("div");
  private readonly pin = button("pi-thread-pin", t("sandbox.threads.pin"));
  private readonly current = span("pi-thread-current");
  private readonly mark = span("pi-thread-mark");
  private readonly badge = span("pi-thread-badge");
  private readonly status = span("pi-thread-state");
  private readonly items = new Map<string, HTMLButtonElement>();
  private rows: ThreadSummary[] = [];
  private viewing = "";
  private pinned = false;

  constructor(
    private readonly dock: HTMLElement,
    private readonly handle: HTMLButtonElement,
    private readonly view: (id: string, jump: boolean) => void,
    private readonly onVisibility: () => void,
  ) {
    const label = t("sandbox.threads.list");
    this.trigger.setAttribute("aria-label", label);
    this.trigger.setAttribute("aria-expanded","false");
    const icon = span("pi-thread-icon");
    icon.setAttribute("aria-hidden","true");
    this.trigger.append(icon, this.current, this.mark);
    this.trigger.onclick = () => this.panel.hidden ? this.open() : this.close();
    this.signal.hidden = true;
    this.signal.append(span("pi-thread-mark"),this.status);
    this.signal.setAttribute("aria-live","polite");
    this.signal.onclick = () => {
      const row = this.target;
      if (row) this.pick(row.id, true);
    };
    this.badge.hidden = true;
    this.badge.setAttribute("aria-hidden","true");
    handle.append(this.badge);

    this.panel.hidden = true;
    this.panel.className = "pi-threads";
    this.panel.setAttribute("aria-label",label);
    const head = document.createElement("div");
    head.className = "pi-thread-head";
    const close = button("pi-thread-close");
    close.setAttribute("aria-label",t("sandbox.threads.close"));
    close.onclick = () => this.close();
    this.pin.onclick = () => this.setPinned(!this.pinned);
    head.append(span("pi-thread-heading",label),this.pin,close);
    this.search.type = "search";
    this.search.className = "pi-thread-search";
    this.search.placeholder = t("sandbox.threads.filter");
    this.search.setAttribute("aria-label",this.search.placeholder);
    this.search.oninput = () => this.render();
    this.list.className = "pi-thread-list";
    this.panel.append(head,this.search,this.list);
    this.panel.addEventListener("keydown",event => {
      if (event.isComposing || event.keyCode === 229) return;
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        this.close();
        return;
      }
      const buttons = Array.from(this.list.querySelectorAll("button"));
      if (event.key === "Enter" && event.target === this.search) {
        event.preventDefault();
        buttons[0]?.click();
      } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        const i = buttons.indexOf(document.activeElement as HTMLButtonElement);
        event.preventDefault();
        if (event.key === "ArrowUp" && i === 0) this.search.focus();
        else buttons[i < 0 ? 0 : Math.min(i+(event.key === "ArrowDown" ? 1 : -1),buttons.length-1)]?.focus();
      }
    });
    dock.append(this.panel);
    new ResizeObserver(() => this.resize()).observe(dock);
  }

  get overlayOpen(): boolean { return !this.panel.hidden && !this.pinned; }
  get target(): ThreadSummary | undefined { return attention(this.rows); }
  get viewed(): ThreadSummary | undefined { return this.rows.find(row => row.id === this.viewing); }

  private resize(): void {
    const wide = this.dock.clientWidth >= 680;
    this.pin.hidden = !wide;
    if (!wide && this.pinned && !this.dock.hidden) this.close(false);
  }

  private setPinned(pinned: boolean): void {
    this.pinned = pinned;
    this.dock.classList.toggle("pi-threads-pinned",pinned);
    this.pin.textContent = t(pinned ? "sandbox.threads.unpin" : "sandbox.threads.pin");
    this.pin.setAttribute("aria-pressed", String(pinned));
    for (const child of this.dock.children) {
      if (child instanceof HTMLElement && child !== this.panel) child.inert = this.overlayOpen;
    }
    this.onVisibility();
  }

  private open(): void {
    this.resize();
    this.panel.hidden = false;
    this.trigger.setAttribute("aria-expanded","true");
    this.search.value = "";
    this.render();
    this.search.focus();
    this.setPinned(false);
    this.items.get(this.viewing)?.scrollIntoView({block:"nearest"});
  }

  close(focus = true): void {
    if (this.panel.hidden) return;
    this.panel.hidden = true;
    this.list.replaceChildren();
    this.items.clear();
    this.search.value = "";
    this.trigger.setAttribute("aria-expanded","false");
    this.setPinned(false);
    if (focus) this.trigger.focus();
  }

  private pick(id: string, jump: boolean): void {
    if (!this.pinned) this.close();
    const row = this.rows.find(item => item.id === id);
    this.view(id, jump || !!row?.unread || !!row?.waiting);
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
    this.trigger.title = current ? [...new Set([current.label, current.title, stateText(current)])].filter(Boolean).join(" · ") : "";
    this.trigger.setAttribute("aria-description", this.trigger.title);
    this.caption.textContent = current?.label ?? t("sandbox.threads.list");
    this.mark.hidden = !current || current.state === "idle";
    const target = this.target;
    const status = target ? signalLabel(target) : "";
    this.signal.hidden = !target;
    if (this.status.textContent !== status) this.status.textContent = status;
    this.signal.title = target ? target.title + " · " + status : "";
    this.signal.dataset.state = this.handle.dataset.state = target?.state ?? "idle";
    this.handle.classList.toggle("is-busy", rows.some(r => r.state === "running" || r.state === "ink" || r.state === "processing"));
    const pending = rows.reduce((n,r) => n+r.waiting,0);
    this.badge.hidden = !target;
    this.badge.textContent = pending ? (pending > 9 ? "9+" : String(pending)) : target?.state === "failed" ? "!" : "";
    const handleLabel = this.handle.getAttribute("aria-label") ?? "";
    this.handle.title = status ? handleLabel + " · " + status : handleLabel;
    this.handle.setAttribute("aria-description", status);
    if (!this.panel.hidden) this.render();
    else this.items.clear();
  }

  private render(): void {
    const matches = this.rows.filter(row => threadMatches(row,this.search.value));
    const ids = new Set(matches.map(row => row.id));
    for (const [id,el] of this.items) {
      if (!ids.has(id)) { el.remove(); this.items.delete(id); }
    }
    if (!matches.length) {
      this.list.replaceChildren(span("pi-thread-none",t("sandbox.threads.none")));
      return;
    }
    this.list.querySelector(".pi-thread-none")?.remove();
    matches.forEach((row,i) => {
      let item = this.items.get(row.id);
      if (!item) {
        item = button("pi-thread-item");
        item.dataset.threadId = row.id;
        item.onclick = () => this.pick(row.id, false);
        this.items.set(row.id,item);
      }
      const state = stateText(row);
      const active = row.active ? t("sandbox.threads.active") : "";
      item.dataset.state = row.state;
      item.dataset.active = String(row.active);
      item.setAttribute("aria-current",String(row.id === this.viewing));
      item.title = [row.label,row.title,active,state].filter(Boolean).join(" · ");
      const meta = span("pi-thread-meta");
      if (row.title !== row.label) meta.append(span("pi-thread-id",row.label));
      if (active) meta.append(span("pi-thread-active",active));
      if (state) meta.append(span("pi-thread-state",state));
      meta.append(span("pi-thread-date",dateLabel(row.timestamp)));
      item.replaceChildren(span("pi-thread-mark"),span("pi-thread-name",row.title),meta);
      if (row.preview && row.preview !== row.title) item.append(span("pi-thread-preview",row.preview));
      if (this.list.children[i] !== item) this.list.insertBefore(item,this.list.children[i] ?? null);
    });
  }
}
