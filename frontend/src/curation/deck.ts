/**
 * Curation cards above the composer (docs/proposals/inquiry-curation-v0.1.md):
 * an agent request waits for the user (scope editable, approve / decline),
 * a running round shows its latest tool steps (stop), a finished round shows
 * its list for the user to pick and import. Finished cards stay until
 * dismissed.
 */
import { textElement } from "../core/dom";
import { errorMessage } from "../core/ipc";
import { eventBus } from "../core/events";
import { t, type MessageKey } from "../i18n";
import { renderBubbleHtml } from "../sandbox/bubble";
import {
  cancelCuration, curationBoard, decideCuration, importCurationItems, pickCurationDirectory, shortLocator,
  type CurationBoard, type CurationItem, type CurationRequest, type CurationScope,
} from "./api";
import "./deck.css";

type Toast = (message: string, kind: "success" | "error") => void;

const DISMISSED_KEY = "mathscape:curation-dismissed:";
const MAX_STEPS = 4;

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

/** Items the user may still import. */
export const importable = (items: CurationItem[]) => items.filter(item => item.state !== "imported");

export class CurationDeck {
  readonly element = el("div", "curation-deck");
  private sessionId: string | null = null;
  private board: CurationBoard | null = null;
  private readonly steps = new Map<string, string[]>();
  private readonly picks = new Map<string, Set<string>>();
  /** Items already shown once: new items start picked, the user's choice then stays. */
  private readonly seenItems = new Set<string>();
  private readonly drafts = new Map<string, CurationScope>();
  private dismissed = new Set<string>();
  private busy = false;
  private refreshing: Promise<void> | null = null;

  constructor(private readonly toast: Toast) {
    this.element.hidden = true;
  }

  setSession(sessionId: string | null): void {
    if (sessionId === this.sessionId) return;
    this.sessionId = sessionId;
    this.board = null;
    this.steps.clear();
    this.picks.clear();
    this.seenItems.clear();
    this.drafts.clear();
    this.dismissed = new Set(JSON.parse(sessionId ? localStorage.getItem(DISMISSED_KEY + sessionId) ?? "[]" : "[]") as string[]);
    this.render();
    if (sessionId) void this.refresh();
  }

  /** A `curation` dialogue update: a tool step, or "re-read the board". */
  onUpdate(update: { request_id: string; tool?: string; status?: string }): void {
    if (update.tool) {
      const steps = this.steps.get(update.request_id) ?? [];
      const label = `${update.tool} · ${update.status ?? ""}`;
      if (update.status === "running") steps.push(label);
      else steps.splice(Math.max(0, steps.length - 1), 1, label);
      this.steps.set(update.request_id, steps.slice(-MAX_STEPS));
      this.render();
      return;
    }
    void this.refresh();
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
        for (const { request, items } of board.requests) {
          const picks = this.picks.get(request.request_id) ?? new Set<string>();
          this.picks.set(request.request_id, picks);
          for (const item of importable(items)) {
            if (!this.seenItems.has(item.item_id)) picks.add(item.item_id);
          }
          for (const item of items) this.seenItems.add(item.item_id);
        }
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

  private render(): void {
    const visible = visibleRequests(this.board, this.dismissed);
    this.element.hidden = visible.length === 0;
    this.element.replaceChildren(...visible.map(({ request, items }) => this.card(request, items)));
  }

  private card(request: CurationRequest, items: CurationItem[]): HTMLElement {
    const card = el("article", `curation-card state-${request.state}`);
    card.dataset.requestId = request.request_id;
    const head = el("div", "curation-head");
    head.append(
      el("span", "curation-title", t(request.origin === "agent" ? "curation.heading.agent" : "curation.heading.user")),
      el("span", `curation-state state-${request.state}`, t(`curation.state.${request.state}` as MessageKey)),
    );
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
      if (request.summary) {
        const summary = el("div", "curation-summary sandbox-line-text markdown-body");
        summary.innerHTML = renderBubbleHtml(request.summary);
        card.append(summary);
      }
      card.append(this.itemList(request, items));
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
    box.append(el("div", "curation-label", t("curation.items.heading", { count: items.length })));
    const picks = this.picks.get(request.request_id) ?? new Set<string>();
    this.picks.set(request.request_id, picks);
    const list = el("ul", "curation-item-list");
    for (const item of items) {
      const row = el("li", `curation-item state-${item.state}`);
      row.dataset.itemId = item.item_id;
      const { name, where } = shortLocator(item);
      const label = el("label", "curation-item-main");
      if (item.state !== "imported") {
        const check = el("input");
        check.type = "checkbox";
        check.checked = picks.has(item.item_id);
        check.onchange = () => {
          if (check.checked) picks.add(item.item_id);
          else picks.delete(item.item_id);
          this.render();
        };
        label.append(check);
      }
      const text = el("span", "curation-item-text");
      text.append(
        el("span", `curation-media media-${item.media}`, t(`curation.media.${item.media}` as MessageKey)),
        el("span", "curation-item-name", name),
      );
      if (where) text.append(el("span", "curation-item-where", where));
      label.append(text);
      row.append(label, el("p", "curation-item-reason", item.reason));
      if (item.focus) row.append(el("p", "curation-item-focus", t("curation.items.focus", { focus: item.focus })));
      if (item.state === "imported") row.append(el("span", "curation-chip is-done", t("curation.items.imported")));
      if (item.state === "failed" && item.error) row.append(el("p", "curation-error", t("curation.items.failed", { error: item.error })));
      list.append(row);
    }
    box.append(list);
    const chosen = importable(items).filter(item => picks.has(item.item_id));
    if (importable(items).length) {
      const actions = el("div", "curation-actions");
      const run = button(t("curation.items.import", { count: chosen.length }), "sandbox-btn sandbox-btn-primary curation-import", () =>
        void this.importChosen(request, chosen.map(item => item.item_id)));
      run.disabled = chosen.length === 0;
      actions.append(run);
      box.append(actions);
    }
    return box;
  }

  private async importChosen(request: CurationRequest, itemIds: string[]): Promise<void> {
    const sessionId = this.sessionId;
    if (!sessionId || itemIds.length === 0) return;
    let outcomes: Awaited<ReturnType<typeof importCurationItems>> = [];
    const ok = await this.run(async () => {
      outcomes = await importCurationItems(sessionId, request.request_id, itemIds);
    });
    if (!ok) return;
    const imported = outcomes.filter(outcome => outcome.artifactId).length;
    const failed = outcomes.length - imported;
    if (imported) {
      eventBus.emit("source-map-changed", { reason: "curation", preserveReader: true });
      this.toast(t("curation.importDone", { count: imported }), "success");
    }
    if (failed) this.toast(t("curation.importSomeFailed", { failed }), "error");
  }
}
