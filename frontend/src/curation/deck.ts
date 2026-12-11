/**
 * Curation cards above the composer (docs/proposals/inquiry-curation-v0.1.md):
 * an agent request waits for the user (scope editable, approve / decline),
 * a running round shows its latest tool steps (stop), a finished round shows
 * its shelf: the items Desktop put under `<workspace>/shelf/` for the agent,
 * each one registrable as source material or removable. Finished cards stay
 * until dismissed; 「取材记录」 lists every request and reopens any of them.
 */
import { textElement } from "../core/dom";
import { errorMessage } from "../core/ipc";
import { eventBus } from "../core/events";
import { t, type MessageKey } from "../i18n";
import { renderBubbleHtml } from "../sandbox/bubble";
import {
  cancelCuration, curationBoard, decideCuration, pickCurationDirectory, registerShelfItem, removeShelfItem,
  shelveCurationItems, shortLocator,
  type CurationBoard, type CurationItem, type CurationRequest, type CurationScope,
} from "./api";
import "./deck.css";

type Toast = (message: string, kind: "success" | "error") => void;

export interface CurationTabSummary {
  total: number;
  visible: number;
  running: number;
  pending: number;
}

export interface CurationDeckCallbacks {
  onAskPi?: (request: CurationRequest, shelvedCount: number) => void;
  onAskPrompt?: (prompt: string, inquiryId: string | null) => void;
  onCreateInquiry?: (question: string, parentInquiryId: string | null) => Promise<void>;
  onShelfChanged?: () => void;
  onOpenTab?: () => void;
  onSummaryChange?: (summary: CurationTabSummary) => void;
}

const DISMISSED_KEY = "mathscape:curation-dismissed:";
const MAX_STEPS = 4;

/** Formats elapsed running duration compactly (e.g. `18s`, `1m 05s`). */
export function formatElapsed(seconds: number): string {
  const safe = Math.max(0, Math.floor(seconds));
  if (safe < 60) return `${safe}s`;
  const mins = Math.floor(safe / 60);
  const secs = safe % 60;
  return `${mins}m ${String(secs).padStart(2, "0")}s`;
}

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, className = "", text = "") => textElement(tag, className, text);

function button(label: string, className: string, onClick: () => void): HTMLButtonElement {
  const node = el("button", className, label);
  node.type = "button";
  node.onclick = onClick;
  return node;
}

/** Which cards the deck shows: open requests, and finished ones not dismissed. */
export function visibleRequests(board: CurationBoard | null, dismissed: ReadonlySet<string>): CurationBoard["requests"] {
  if (!board) return [];
  return board.requests.filter(({ request }) =>
    ["pending", "approved", "running"].includes(request.state)
      || (request.state !== "declined" && !dismissed.has(request.request_id)));
}

/** Items still shown on a card (removed ones are only counted). */
export const shelfItems = (items: CurationItem[]) => items.filter(item => item.state !== "removed");

/** Requests the cards do not show: dismissed, declined or otherwise hidden. */
export function historyRequests(board: CurationBoard | null, dismissed: ReadonlySet<string>): CurationBoard["requests"] {
  if (!board) return [];
  const visible = new Set(visibleRequests(board, dismissed).map(entry => entry.request.request_id));
  return board.requests.filter(entry => !visible.has(entry.request.request_id)).reverse();
}

export class CurationDeck {
  /** Full-height workbench view mounted inside the 「取材」 tab. */
  readonly element = el("section", "curation-deck");
  /** Lightweight single-line status strip + pending approvals mounted above the dialogue composer. */
  readonly bannerElement = el("div", "curation-banner-slot");
  private sessionId: string | null = null;
  private board: CurationBoard | null = null;
  private readonly steps = new Map<string, string[]>();
  /** `done/total` of a running shelving, by request. */
  private readonly shelving = new Map<string, string>();
  /** Items with a register / remove / retry in flight. */
  private readonly working = new Set<string>();
  private readonly drafts = new Map<string, CurationScope>();
  private readonly startedAt = new Map<string, number>();
  private readonly addedFollowUps = new Set<string>();
  private tickTimer: number | null = null;
  private showHistory = false;
  private dismissed = new Set<string>();
  private busy = false;
  private refreshing: Promise<void> | null = null;

  constructor(
    private readonly toast: Toast,
    private readonly callbacks: CurationDeckCallbacks = {},
  ) {
    this.element.setAttribute("aria-label", t("sandbox.tabs.curation"));
    this.bannerElement.hidden = true;
  }

  setSession(sessionId: string | null): void {
    if (sessionId === this.sessionId) return;
    this.sessionId = sessionId;
    this.board = null;
    this.steps.clear();
    this.shelving.clear();
    this.working.clear();
    this.drafts.clear();
    this.startedAt.clear();
    this.addedFollowUps.clear();
    this.stopTimer();
    this.dismissed = new Set(JSON.parse(sessionId ? localStorage.getItem(DISMISSED_KEY + sessionId) ?? "[]" : "[]") as string[]);
    this.render();
    if (sessionId) void this.refresh();
  }

  /** A `curation` dialogue update: a tool step, or "re-read the board". */
  onUpdate(update: { request_id: string; tool?: string; status?: string; detail?: string }): void {
    if (update.tool === "shelve") {
      const [done, total] = (update.status ?? "0/0").split("/").map(Number);
      if (total > 0 && done < total) this.shelving.set(update.request_id, update.status ?? "");
      else this.shelving.delete(update.request_id);
      if (done === total) {
        void this.refresh();
        this.callbacks.onShelfChanged?.();
      } else {
        this.render();
      }
      return;
    }
    if (update.tool) {
      if (!this.startedAt.has(update.request_id)) this.startedAt.set(update.request_id, Date.now());
      const steps = this.steps.get(update.request_id) ?? [];
      const detail = update.detail?.trim();
      const head = detail ? `${update.tool} (${detail})` : update.tool;
      const label = update.status ? `${head} · ${update.status}` : head;
      if (update.status === "running") steps.push(label);
      else steps.splice(Math.max(0, steps.length - 1), 1, label);
      this.steps.set(update.request_id, steps.slice(-MAX_STEPS));
      this.render();
      return;
    }
    void this.refresh();
    this.callbacks.onShelfChanged?.();
  }

  private stopTimer(): void {
    if (this.tickTimer !== null) {
      window.clearInterval(this.tickTimer);
      this.tickTimer = null;
    }
  }

  private syncTimer(visible: CurationBoard["requests"]): void {
    const activeIds = new Set<string>();
    for (const { request } of visible) {
      if (request.state === "running" || request.state === "approved") {
        activeIds.add(request.request_id);
        if (!this.startedAt.has(request.request_id)) {
          const parsed = Date.parse(request.created_at);
          this.startedAt.set(request.request_id, Number.isFinite(parsed) ? parsed : Date.now());
        }
      } else {
        this.startedAt.delete(request.request_id);
      }
    }
    if (activeIds.size === 0) {
      this.stopTimer();
      return;
    }
    if (this.tickTimer === null) {
      this.tickTimer = window.setInterval(() => {
        for (const root of [this.element, this.bannerElement]) {
          for (const node of root.querySelectorAll<HTMLElement>(".curation-elapsed[data-request-id]")) {
            const id = node.dataset.requestId;
            const started = id ? this.startedAt.get(id) : undefined;
            if (started !== undefined) {
              node.textContent = t("curation.elapsed", { elapsed: formatElapsed((Date.now() - started) / 1000) });
            }
          }
        }
      }, 1000);
    }
  }

  async refresh(): Promise<void> {
    const sessionId = this.sessionId;
    if (!sessionId) return;
    if (this.refreshing) return this.refreshing;
    this.refreshing = (async () => {
      try {
        const board = await curationBoard(sessionId);
        if (sessionId !== this.sessionId) return;
        this.board = board;
        this.render();
      } catch {
        /* the board is optional chrome; the dialogue keeps working */
      } finally {
        this.refreshing = null;
      }
    })();
    return this.refreshing;
  }

  private async run(work: () => Promise<unknown>): Promise<boolean> {
    if (this.busy) return false;
    this.busy = true;
    try {
      await work();
      return true;
    } catch (error) {
      this.toast(errorMessage(error), "error");
      return false;
    } finally {
      this.busy = false;
      await this.refresh();
    }
  }

  private dismiss(requestId: string): void {
    this.dismissed.add(requestId);
    if (this.sessionId) localStorage.setItem(DISMISSED_KEY + this.sessionId, JSON.stringify([...this.dismissed].slice(-200)));
    this.render();
  }

  private reopen(requestId: string): void {
    this.dismissed.delete(requestId);
    if (this.sessionId) localStorage.setItem(DISMISSED_KEY + this.sessionId, JSON.stringify([...this.dismissed]));
    this.showHistory = false;
    this.render();
  }

  private render(): void {
    const visible = visibleRequests(this.board, this.dismissed);
    const history = historyRequests(this.board, this.dismissed);
    this.syncTimer(visible);
    const summary: CurationTabSummary = {
      total: this.board?.requests.length ?? 0,
      visible: visible.length,
      running: visible.filter(({ request }) => request.state === "running" || request.state === "approved").length,
      pending: visible.filter(({ request }) => request.state === "pending").length,
    };
    this.callbacks.onSummaryChange?.(summary);

    // 1. Full 「取材」 tab view (always renders either cards/history or an explicit empty hint).
    const tabChildren: HTMLElement[] = visible.map(({ request, items }) => this.card(request, items));
    if (history.length) tabChildren.push(this.history(history));
    if (tabChildren.length === 0) {
      tabChildren.push(el("p", "curation-empty-hint", t("curation.empty")));
    }
    this.element.replaceChildren(...tabChildren);

    // 2. Compact dialogue banner: pending approvals stay inline so the user never misses them;
    //    other open/finished rounds compress into a single-line status & handoff strip.
    const pendingEntries = visible.filter(({ request }) => request.state === "pending");
    const nonPending = visible.filter(({ request }) => request.state !== "pending");
    const bannerChildren: HTMLElement[] = pendingEntries.map(({ request, items }) => this.card(request, items));
    const latest = nonPending[nonPending.length - 1];
    if (latest) {
      bannerChildren.push(this.compactBanner(latest.request, latest.items));
    }
    this.bannerElement.hidden = bannerChildren.length === 0;
    this.bannerElement.replaceChildren(...bannerChildren);
  }

  /** Single-line compact curation strip mounted above the dialogue composer. */
  private compactBanner(request: CurationRequest, items: CurationItem[]): HTMLElement {
    const bar = el("div", `curation-banner state-${request.state}`);
    bar.dataset.requestId = request.request_id;
    const dot = el("span", `curation-banner-dot state-${request.state}`);
    dot.setAttribute("aria-hidden", "true");
    const info = el("div", "curation-banner-info");
    const actions = el("div", "curation-banner-actions");

    if (request.state === "running" || request.state === "approved") {
      const started = this.startedAt.get(request.request_id) ?? Date.now();
      const elapsed = el("span", "curation-elapsed", t("curation.elapsed", { elapsed: formatElapsed((Date.now() - started) / 1000) }));
      elapsed.dataset.requestId = request.request_id;
      const steps = this.steps.get(request.request_id) ?? [];
      const latestStep = steps[steps.length - 1];
      info.append(
        el("span", "curation-banner-label", t("curation.banner.running")),
        elapsed,
      );
      if (latestStep) info.append(el("span", "curation-banner-detail", latestStep));
      if (this.callbacks.onOpenTab) {
        actions.append(button(t("curation.banner.viewDetails"), "curation-link curation-banner-open", () => this.callbacks.onOpenTab?.()));
      }
      actions.append(button(t("curation.cancel"), "curation-link", () =>
        void this.run(() => cancelCuration(request.request_id))));
    } else if (request.state === "completed") {
      const progress = this.shelving.get(request.request_id);
      const shelvedCount = shelfItems(items).filter(item => item.state === "shelved").length;
      if (progress) {
        info.append(el("span", "curation-banner-label", t("curation.banner.shelving", { progress })));
      } else {
        info.append(el(
          "span",
          "curation-banner-label",
          shelvedCount > 0 ? t("curation.banner.completed", { count: shelvedCount }) : t("curation.banner.completedEmpty"),
        ));
      }
      if (request.index_shelf_path) {
        const indexPath = request.index_shelf_path;
        actions.append(button(t("curation.shelf.openIndex"), "sandbox-btn sandbox-btn-quiet curation-banner-index", () =>
          this.openShelfPreview(indexPath, "INDEX.md")));
      }
      if (shelvedCount > 0 && this.callbacks.onAskPi) {
        actions.append(button(t("curation.handoff.askPi"), "sandbox-btn sandbox-btn-primary curation-banner-ask", () =>
          this.callbacks.onAskPi?.(request, shelvedCount)));
      }
      if (this.callbacks.onOpenTab) {
        actions.append(button(t("curation.banner.viewList"), "curation-link curation-banner-open", () => this.callbacks.onOpenTab?.()));
      }
      const dismissBtn = button("×", "curation-link curation-banner-dismiss", () => this.dismiss(request.request_id));
      dismissBtn.setAttribute("aria-label", t("curation.dismiss"));
      dismissBtn.title = t("curation.dismiss");
      actions.append(dismissBtn);
    } else {
      info.append(el(
        "span",
        "curation-banner-label",
        request.state === "failed" ? t("curation.banner.failed") : t("curation.banner.cancelled"),
      ));
      if (request.error) info.append(el("span", "curation-banner-detail", request.error));
      if (this.callbacks.onOpenTab) {
        actions.append(button(t("curation.banner.viewDetails"), "curation-link curation-banner-open", () => this.callbacks.onOpenTab?.()));
      }
      const dismissBtn = button("×", "curation-link curation-banner-dismiss", () => this.dismiss(request.request_id));
      dismissBtn.setAttribute("aria-label", t("curation.dismiss"));
      dismissBtn.title = t("curation.dismiss");
      actions.append(dismissBtn);
    }

    bar.append(dot, info, actions);
    return bar;
  }

  private history(entries: CurationBoard["requests"]): HTMLElement {
    const box = el("div", "curation-history");
    const toggle = button(t("curation.history.heading", { count: entries.length }), "inquiry-inline-disclosure", () => {
      this.showHistory = !this.showHistory;
      this.render();
    });
    toggle.setAttribute("aria-expanded", String(this.showHistory));
    box.append(toggle);
    if (!this.showHistory) return box;
    const list = el("ul", "curation-history-list");
    for (const { request, items } of entries) {
      const row = el("li", "curation-history-row");
      row.dataset.requestId = request.request_id;
      row.append(
        el("span", `curation-state state-${request.state}`, t(`curation.state.${request.state}` as MessageKey)),
        el("span", "curation-history-reason", request.reason),
        el("span", "curation-item-where", t("curation.shelf.heading", { count: items.filter(item => item.state === "shelved").length })),
      );
      if (request.state !== "declined") row.append(button(t("curation.history.reopen"), "curation-link", () => this.reopen(request.request_id)));
      list.append(row);
    }
    box.append(list);
    return box;
  }

  private card(request: CurationRequest, items: CurationItem[]): HTMLElement {
    const card = el("article", `curation-card state-${request.state}`);
    card.dataset.requestId = request.request_id;
    const head = el("div", "curation-head");
    head.append(
      el("span", "curation-title", t(request.origin === "agent" ? "curation.heading.agent" : "curation.heading.user")),
      el("span", `curation-state state-${request.state}`, t(`curation.state.${request.state}` as MessageKey)),
    );
    if (request.state === "running" || request.state === "approved") {
      const started = this.startedAt.get(request.request_id) ?? Date.now();
      const elapsed = el("span", "curation-elapsed", t("curation.elapsed", { elapsed: formatElapsed((Date.now() - started) / 1000) }));
      elapsed.dataset.requestId = request.request_id;
      head.append(elapsed);
    }
    if (["completed", "failed", "cancelled"].includes(request.state)) {
      head.append(button(t("curation.dismiss"), "curation-link", () => this.dismiss(request.request_id)));
    }
    card.append(head, el("p", "curation-reason", request.reason));
    if (request.state === "pending") card.append(this.scopeEditor(request));
    else card.append(this.scopeSummary(request));

    if (request.state === "running" || request.state === "approved") {
      const steps = this.steps.get(request.request_id) ?? [];
      if (steps.length) card.append(el("p", "curation-steps", t("curation.steps", { steps: steps.join(" → ") })));
      const actions = el("div", "curation-actions");
      actions.append(button(t("curation.cancel"), "sandbox-btn sandbox-btn-quiet", () =>
        void this.run(() => cancelCuration(request.request_id))));
      card.append(actions);
    }
    if (request.state === "failed" && request.error) card.append(el("p", "curation-error", request.error));
    if (request.state === "completed") {
      const dossier = request.dossier;
      if (dossier?.premise_note?.trim()) {
        const premise = el("div", "curation-premise");
        premise.append(el("span", "curation-premise-label", t("curation.dossier.premiseLabel")));
        const body = el("div", "markdown-body");
        body.innerHTML = renderBubbleHtml(dossier.premise_note);
        premise.append(body);
        card.append(premise);
      }
      if (request.summary) {
        const summary = el("div", "curation-summary sandbox-line-text markdown-body");
        summary.innerHTML = renderBubbleHtml(request.summary);
        card.append(summary);
      }
      const shelvedCount = shelfItems(items).filter(item => item.state === "shelved").length;
      if (request.index_shelf_path || (shelvedCount > 0 && this.callbacks.onAskPi)) {
        const bar = el("div", "curation-handoff-bar");
        if (request.index_shelf_path) {
          const indexPath = request.index_shelf_path;
          bar.append(button(t("curation.shelf.openIndex"), "sandbox-btn sandbox-btn-quiet curation-open-index", () => {
            this.openShelfPreview(indexPath, "INDEX.md");
          }));
        }
        if (shelvedCount > 0 && this.callbacks.onAskPi) {
          bar.append(button(t("curation.handoff.askPi"), "sandbox-btn sandbox-btn-primary curation-ask-pi", () => {
            this.callbacks.onAskPi?.(request, shelvedCount);
          }));
        }
        card.append(bar);
      }
      card.append(this.itemList(request, items));
      if (dossier?.gaps?.length) {
        const block = el("div", "curation-dossier-block");
        block.append(el("div", "curation-label", t("curation.dossier.gapsHeading")));
        const list = el("ul", "curation-dossier-list");
        for (const gap of dossier.gaps) list.append(el("li", "curation-dossier-gap", gap));
        block.append(list);
        card.append(block);
      }
      if (dossier?.follow_up_questions?.length) {
        const block = el("div", "curation-dossier-block");
        block.append(el("div", "curation-label", t("curation.dossier.followUpsHeading")));
        const list = el("ul", "curation-dossier-list");
        for (const followUp of dossier.follow_up_questions) {
          const row = el("li", "curation-followup-row");
          row.append(el("span", "curation-followup-q", followUp.question));
          if (followUp.reason) row.append(el("p", "curation-followup-why", followUp.reason));
          const actions = el("div", "curation-followup-actions");
          if (this.callbacks.onAskPrompt) {
            actions.append(button(t("curation.dossier.askFollowUp"), "sandbox-btn sandbox-btn-quiet curation-followup-ask", () => {
              this.callbacks.onAskPrompt?.(followUp.question, request.inquiry_id ?? null);
            }));
          }
          if (this.callbacks.onCreateInquiry) {
            const key = `${request.request_id}\u0000${followUp.question}`;
            const alreadyAdded = this.addedFollowUps.has(key);
            const addBtn = button(t("curation.dossier.addAsInquiry"), "curation-link curation-followup-add", () => {
              if (this.addedFollowUps.has(key)) return;
              this.addedFollowUps.add(key);
              this.render();
              void this.callbacks.onCreateInquiry?.(followUp.question, request.inquiry_id ?? null).catch((err) => {
                this.addedFollowUps.delete(key);
                this.toast(errorMessage(err), "error");
                this.render();
              });
            });
            addBtn.disabled = alreadyAdded;
            actions.append(addBtn);
          }
          row.append(actions);
          list.append(row);
        }
        block.append(list);
        card.append(block);
      }
    }
    return card;
  }

  private draftOf(request: CurationRequest): CurationScope {
    let draft = this.drafts.get(request.request_id);
    if (!draft) {
      draft = {
        inquiry_id: request.inquiry_id ?? null,
        roots: [...request.roots],
        urls: [...request.urls],
        queries: [...request.queries],
        network: request.network,
        reason: request.reason,
      };
      this.drafts.set(request.request_id, draft);
    }
    return draft;
  }

  private scopeEditor(request: CurationRequest): HTMLElement {
    const draft = this.draftOf(request);
    const policy = this.board?.policy;
    const box = el("div", "curation-scope");
    const roots = el("ul", "curation-roots");
    roots.setAttribute("aria-label", t("curation.scope.roots"));
    for (const root of draft.roots) {
      const row = el("li", "curation-root");
      row.append(el("code", "", root));
      const remove = button("×", "curation-root-remove", () => {
        draft.roots = draft.roots.filter(item => item !== root);
        this.render();
      });
      remove.setAttribute("aria-label", t("curation.scope.removeRoot"));
      remove.title = t("curation.scope.removeRoot");
      row.append(remove);
      roots.append(row);
    }
    const add = button(t("curation.scope.addRoot"), "curation-link", () => void (async () => {
      try {
        const picked = await pickCurationDirectory();
        if (picked && !draft.roots.includes(picked)) draft.roots.push(picked);
        this.render();
      } catch (error) {
        this.toast(errorMessage(error), "error");
      }
    })());
    box.append(this.labelled(t("curation.scope.roots"), roots, add));
    if (draft.urls.length) box.append(this.labelled(t("curation.scope.urls"), this.list(draft.urls)));
    if (draft.queries.length) box.append(this.labelled(t("curation.scope.queries"), this.list(draft.queries)));
    const network = el("label", "curation-network");
    const check = el("input");
    check.type = "checkbox";
    check.checked = draft.network && policy?.network !== "off";
    check.disabled = policy?.network === "off";
    check.onchange = () => { draft.network = check.checked; };
    network.append(check, el("span", "", policy?.network === "off" ? t("curation.scope.networkOff") : t("curation.scope.network")));
    box.append(network);
    if (policy && policy.grantScope !== "round") {
      box.append(el("p", "inquiry-inline-hint", t("curation.grantHint", { scope: t(`curation.grantScope.${policy.grantScope}` as MessageKey) })));
    }
    const actions = el("div", "curation-actions");
    actions.append(
      button(t("curation.decline"), "sandbox-btn sandbox-btn-quiet", () =>
        void this.run(() => decideCuration(this.sessionId!, request.request_id, false, null))),
      button(t("curation.approve"), "sandbox-btn sandbox-btn-primary curation-approve", () =>
        void this.run(() => decideCuration(this.sessionId!, request.request_id, true, draft))),
    );
    box.append(actions);
    return box;
  }

  private scopeSummary(request: CurationRequest): HTMLElement {
    const box = el("div", "curation-scope is-summary");
    box.append(this.labelled(t("curation.scope.roots"), request.roots.length ? this.list(request.roots) : el("span", "", t("curation.scope.none"))));
    if (request.urls.length) box.append(this.labelled(t("curation.scope.urls"), this.list(request.urls)));
    if (request.queries.length) box.append(this.labelled(t("curation.scope.queries"), this.list(request.queries)));
    if (request.network) box.append(el("span", "curation-chip", t("curation.scope.network")));
    return box;
  }

  private list(values: string[]): HTMLElement {
    const list = el("ul", "curation-values");
    for (const value of values) list.append(el("li", "", value));
    return list;
  }

  private labelled(label: string, ...controls: HTMLElement[]): HTMLElement {
    const row = el("div", "curation-row");
    row.append(el("span", "curation-label", label), ...controls);
    return row;
  }

  private itemList(request: CurationRequest, items: CurationItem[]): HTMLElement {
    const box = el("div", "curation-items");
    if (items.length === 0) {
      box.append(el("p", "inquiry-inline-hint", t("curation.items.empty")));
      return box;
    }
    const shown = shelfItems(items);
    const shelved = shown.filter(item => item.state === "shelved").length;
    box.append(el("div", "curation-label", t("curation.shelf.heading", { count: shelved })));
    const progress = this.shelving.get(request.request_id);
    if (progress) box.append(el("p", "curation-steps", t("curation.shelf.progress", { progress })));
    else if (shelved) box.append(el("p", "inquiry-inline-hint", t("curation.shelf.hint")));
    const list = el("ul", "curation-item-list");
    for (const item of shown) list.append(this.itemRow(item));
    box.append(list);
    const removed = items.length - shown.length;
    if (removed) box.append(el("p", "curation-item-where", t("curation.shelf.removedCount", { count: removed })));
    return box;
  }

  private itemRow(item: CurationItem): HTMLElement {
    const row = el("li", `curation-item state-${item.state}${item.artifact_id ? " is-registered" : ""}`);
    row.dataset.itemId = item.item_id;
    const { name, where } = shortLocator(item);
    const displayName = item.title || name;
    const top = el("div", "curation-item-top");
    const lead = el("div", "curation-item-lead");
    lead.append(el("span", `curation-media media-${item.media}`, t(`curation.media.${item.media}` as MessageKey)));
    if (item.state === "shelved" && item.shelf_path) {
      const shelfPath = item.shelf_path;
      lead.append(button(displayName, "curation-item-name-btn", () => this.openShelfPreview(shelfPath, displayName)));
    } else {
      lead.append(el("span", "curation-item-name", displayName));
    }
    const busy = this.working.has(item.item_id);
    const actions = el("div", "curation-item-actions");
    if (item.state === "proposed") {
      actions.append(el("span", "curation-item-where", t("curation.shelf.pending")));
    } else if (item.state === "failed") {
      actions.append(
        button(t("curation.shelf.retry"), "sandbox-btn sandbox-btn-quiet curation-retry", () =>
          void this.itemAction(item, () => shelveCurationItems(this.sessionId!, item.request_id, [item.item_id]))),
        button(t("curation.shelf.remove"), "curation-link", () =>
          void this.itemAction(item, () => removeShelfItem(this.sessionId!, item.item_id))),
      );
    } else if (item.state === "shelved") {
      if (item.shelf_path) {
        const shelfPath = item.shelf_path;
        actions.append(button(t("curation.shelf.preview"), "sandbox-btn sandbox-btn-quiet curation-preview", () =>
          this.openShelfPreview(shelfPath, displayName)));
      }
      if (item.artifact_id) {
        actions.append(el("span", "curation-chip is-done", t("curation.shelf.registered")));
      } else {
        const register = button(busy ? t("curation.shelf.registering") : t("curation.shelf.register"),
          "sandbox-btn sandbox-btn-quiet curation-register", () => void this.itemAction(item, async () => {
            const reg = await registerShelfItem(this.sessionId!, item.item_id);
            eventBus.emit("source-map-changed", { reason: "curation", preserveReader: true });
            const msg = reg.fallbackNote
              ? t("curation.shelf.registeredWithFallback", { name: displayName, note: reg.fallbackNote })
              : t("curation.shelf.registeredToast", { name: displayName });
            this.toast(msg, "success");
          }));
        actions.append(register);
      }
      actions.append(button(t("curation.shelf.remove"), "curation-link curation-remove", () =>
        void this.itemAction(item, () => removeShelfItem(this.sessionId!, item.item_id))));
    }
    for (const control of actions.querySelectorAll("button")) control.disabled = busy;
    top.append(lead, actions);
    row.append(top);

    const sub = el("div", "curation-item-sub");
    if (item.reason) sub.append(el("span", "curation-item-reason", item.reason));
    if (item.focus) sub.append(el("span", "curation-item-focus", t("curation.items.focus", { focus: item.focus })));
    if (item.shelf_path) {
      const pathEl = el("code", "curation-item-where", item.shelf_path);
      pathEl.title = item.shelf_path;
      sub.append(pathEl);
    } else if (where) {
      sub.append(el("span", "curation-item-where", where));
    }
    if (sub.childElementCount > 0) row.append(sub);
    if (item.state === "failed") {
      row.append(el("p", "curation-error", t("curation.shelf.failed", { error: item.error ?? "" })));
    }
    return row;
  }

  private openShelfPreview(shelfPath: string, title?: string): void {
    eventBus.emit("open-shelf-file", {
      sandboxSessionId: this.sessionId,
      shelfPath,
      title,
      onRegistered: () => {
        void this.refresh();
        this.callbacks.onShelfChanged?.();
      },
    });
  }

  /** One item action at a time per item; the card shows it as busy. */
  private async itemAction(item: CurationItem, work: () => Promise<unknown>): Promise<void> {
    if (this.working.has(item.item_id)) return;
    this.working.add(item.item_id);
    this.render();
    try {
      await work();
    } catch (error) {
      this.toast(errorMessage(error), "error");
    } finally {
      this.working.delete(item.item_id);
      await this.refresh();
      this.callbacks.onShelfChanged?.();
    }
  }
}
