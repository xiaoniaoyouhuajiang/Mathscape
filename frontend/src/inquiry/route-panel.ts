import { errorMessage, safeInvoke } from "../core/ipc";
import { t } from "../i18n";
import { renderBubbleHtml, renderInlineHtml } from "../sandbox/bubble";
import type { InquiryView } from "./api";
import { questionText } from "./model";
import {
  changeStep, newRoute, newStep, validPin,
  routeProgress, routeStatus, toggleStepCompleted,
  type ReadingPin, type RouteOffer, type SuggestedStep, type StudyReading, type StudyRoute, type StudyStep,
} from "./study-route";
import "./route-panel.css";

function node<K extends keyof HTMLElementTagNameMap>(tag: K, text = "", style = "") {
  const el = document.createElement(tag);
  el.className = style;
  el.textContent = text;
  return el;
}
function button(title: string, click: () => void, disabled = false) {
  const el = node("button", title);
  el.type = "button";
  el.disabled = disabled;
  el.onclick = click;
  return el;
}
function field(title: string, value: string, onChange: (value: string) => void, multiline = false) {
  const box = node("label", title);
  const input = multiline ? node("textarea") : node("input");
  input.value = value;
  input.oninput = () => onChange(input.value);
  box.append(input);
  return box;
}
function pinText(pin: ReadingPin) {
  if (pin.kind === "source") return [pin.object_id, pin.revision, pin.span_revision].filter(Boolean).join(" · ");
  const range = pin.kind === "pdf" ? `PDF ${pin.first}–${pin.last}` : `Markdown [${pin.start}, ${pin.end})`;
  return `${range} · ${pin.artifact_id} · ${pin.content_hash}`;
}

function rich(value: string, inline = false) {
  // `markdown-body` is the reader's paper surface. Reusing it here makes
  // every inline route label inherit the paper padding, background and shadow.
  const el = node(inline ? "span" : "div", "", "route-prose");
  const template = document.createElement("template");
  template.innerHTML = inline ? renderInlineHtml(value) : renderBubbleHtml(value);
  // A route preview must not fetch external media or navigate away from a draft.
  for (const img of template.content.querySelectorAll("img")) img.replaceWith(img.alt);
  el.append(template.content);
  return el;
}

function location(pin: ReadingPin) {
  if (pin.kind === "source") return t("route.source");
  if (pin.kind === "markdown") return t("route.md");
  return pin.first === pin.last ? t("route.pdfPage", { page: pin.first })
    : t("route.pdfRange", { first: pin.first, last: pin.last });
}

function annotationFor(step: SuggestedStep, reading: StudyReading) {
  const context = [step.action, step.criterion ? `${t("route.criteria")} ${step.criterion}` : ""]
    .filter(Boolean).join("\n");
  return { label: reading.label, context };
}

/** One transient reader, independent of the draft DOM. Discard late reads on close. */
async function openReading(anchor: HTMLButtonElement, reading: StudyReading, investigationId: string,
    step: SuggestedStep) {
  if (!validPin(reading.pin)) return;
  const pin = structuredClone(reading.pin);
  const dialog = node("dialog", "", "study-route route-reader");
  dialog.setAttribute("aria-label", t("route.reader"));
  const header = node("header");
  const title = node("strong");
  title.append(rich(reading.label, true));
  const close = button(t("route.close"), () => dialog.close());
  header.append(title, close);
  const tech = node("details");
  tech.append(node("summary", t("route.technical")), node("small", pinText(pin)));
  const body = node("article", t("route.pending"));
  dialog.append(header, node("small", location(pin)), tech, body);
  document.body.append(dialog);
  const live = () => dialog.open && anchor.isConnected;
  const observer = new MutationObserver(() => {
    if (!anchor.isConnected || anchor.closest("[hidden], [inert]")) dialog.close();
  });
  observer.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["hidden", "inert"] });
  dialog.onclose = () => {
    observer.disconnect();
    dialog.remove();
    if (anchor.isConnected) anchor.focus({ preventScroll: true });
  };
  const route = anchor.closest(".study-route")?.getBoundingClientRect() ?? anchor.getBoundingClientRect();
  const left = route.left;
  const right = window.innerWidth - route.right;
  dialog.classList.toggle("reader-left", left > right);
  dialog.style.setProperty("--reader-available", `${Math.max(360, Math.max(left, right) - 32)}px`);
  dialog.addEventListener("keydown", event => { if (event.key === "Escape") event.stopPropagation(); });
  dialog.showModal();
  try {
    const buffer = await safeInvoke<ArrayBuffer>("open_study_reading", { investigationId, pin });
    if (!live()) return;
    const view = new DataView(buffer);
    if (view.getUint8(0) === 0) {
      body.replaceChildren(rich(new TextDecoder().decode(new Uint8Array(buffer, 1))));
    } else if (view.getUint8(0) === 1) {
      const { showPages } = await import("./route-pages");
      if (live()) await showPages(body, new Uint8Array(buffer, 9), view.getUint32(1, true),
        view.getUint32(5, true), live, annotationFor(step, reading));
    } else throw new Error();
  } catch {
    if (live()) body.textContent = t("route.unavailable");
  }
}

function readingRow(reading: StudyReading, investigationId: string, step: SuggestedStep) {
  const box = node("div", "", "route-material");
  if (!reading.pin) {
    box.classList.add("is-gap");
    box.append(node("strong", t("route.gap")), rich(reading.label, true),
      node("small", reading.gap_reason || t("route.gapHint")));
  } else {
    const open = button(t("route.read"), () => void openReading(open, reading, investigationId, step), !validPin(reading.pin));
    const caption = node("div");
    caption.append(rich(reading.label, true), node("small", location(reading.pin)));
    box.append(caption, open);
  }
  return box;
}

function stepTitle(step: SuggestedStep & { completed?: boolean }, index: number, marker?: string) {
  const summary = node("summary", "", "route-step-title");
  const label = node("span", "", "route-short");
  label.append(rich(step.action || t("route.action"), true));
  const gaps = step.readings.filter(r => !r.pin).length;
  const linked = step.readings.length - gaps;
  const state = step.completed ? t("route.completed") : marker;
  const meta = [state, step.minutes && t("route.time", { n: step.minutes }),
    linked && t("route.count", { count: linked }), gaps && t("route.need", { count: gaps })];
  summary.append(node("span", t("route.step", { number: index + 1 }), "route-index"), label,
    node("small", meta.filter(Boolean).join(" · ")));
  return summary;
}

function stepContent(step: SuggestedStep & { completed?: boolean }, investigationId: string, attempt?: string, onComplete?: () => void) {
  const body = node("div", "", "route-content");
  if (step.criterion) body.append(node("small", t("route.criteria")), rich(step.criterion));
  if (attempt) body.append(node("small", t("route.attempt")), rich(attempt));
  if (onComplete) {
    body.append(button(step.completed ? t("route.reopen") : t("route.complete"), onComplete));
  }
  for (const r of step.readings) body.append(readingRow(r, investigationId, step));
  return body;
}

/** Native grouped details for keyboard navigation, with a fallback for older WebKit. */
function accordion<T extends SuggestedStep>(steps: T[], current: number, render: (step: T, i: number) => HTMLElement,
    marker: (step: T, i: number) => string | undefined, onSelect?: (step: T) => void) {
  const list = node("div", "", "route-steps");
  const group = crypto.randomUUID();
  steps.forEach((step, i) => {
    const row = node("details", "", "route-step");
    row.setAttribute("name", group);
    const state = marker(step, i);
    if (state === t("route.next")) row.setAttribute("aria-current", "step");
    const title = stepTitle(step, i, state);
    row.append(title);
    const expand = () => {
      if (row.childElementCount === 1) row.append(render(step, i));
    };
    if (i === current) { expand(); row.open = true; }
    row.ontoggle = () => {
      if (!row.isConnected) return;
      if (!row.open) { row.querySelector(":scope > .route-content")?.remove(); return; }
      for (const other of list.querySelectorAll<HTMLDetailsElement>(":scope > details")) {
        if (other !== row) other.open = false;
      }
      expand();
      onSelect?.(step);
    };
    list.append(row);
  });
  return list;
}

export function offerCard(offer: RouteOffer, investigationId: string, open: (index: number) => void) {
  const card = node("section", "", "study-route route-offer");
  let selected = 0;
  const heading = node("div", "", "route-actions");
  heading.append(node("strong", t("route.offer")), button(t("route.preview"), () => open(selected)));
  card.append(heading, rich(offer.goal), accordion(offer.steps, 0, step => stepContent(step, investigationId),
    (_, i) => i === 0 ? t("route.firstAction") : undefined, step => selected = offer.steps.indexOf(step)));
  return card;
}

function readingFields(reading: StudyReading, remove: () => void, changed: () => void) {
  const row = node("div", "", "route-reading");
  const select = node("select");
  select.setAttribute("aria-label", t("route.pin"));
  for (const [key, title] of [["gap", t("route.gap")], ["source", t("route.source")],
    ["markdown", t("route.markdown")], ["pdf", t("route.pdf")]]) select.add(new Option(title, key));
  select.value = reading.pin?.kind ?? "gap";
  const pins = node("div");
  function render() {
    const pin = reading.pin;
    pins.replaceChildren();
    if (!pin) {
      pins.append(field(t("route.why"), reading.gap_reason ?? "", v => reading.gap_reason = v.trim() || undefined));
      return;
    }
    if (pin.kind === "source") {
      pins.append(field(t("route.object"), pin.object_id, v => pin.object_id = v),
        field(t("route.rev"), pin.revision, v => pin.revision = v),
        field(t("route.spanRev"), pin.span_revision ?? "", v => pin.span_revision = v || undefined));
    } else {
      const digest = node("small", pin.content_hash);
      pins.append(field(t("route.snapshot"), pin.artifact_id, v => {
        pin.artifact_id = v.trim();
        pin.content_hash = pin.artifact_id.replace(/^mathscape:artifact\/sha256\//, "sha256:");
        digest.textContent = pin.content_hash;
      }), digest);
      const range = node("div", "", "route-range");
      if (pin.kind === "markdown") {
        range.append(field(t("route.start"), String(pin.start), v => pin.start = v.trim() ? Number(v) : NaN),
          field(t("route.end"), String(pin.end), v => pin.end = Number(v)));
      } else {
        range.append(field(t("route.first"), String(pin.first), v => pin.first = Number(v)),
          field(t("route.last"), String(pin.last), v => pin.last = Number(v)));
      }
      pins.append(range);
    }
  }
  select.onchange = () => {
    const base = { artifact_id: "", content_hash: "" };
    switch (select.value) {
      case "source": reading.pin = { kind: "source", object_id: "", revision: "" }; break;
      case "markdown": reading.pin = { kind: "markdown", ...base, start: 0, end: 1 }; break;
      case "pdf": reading.pin = { kind: "pdf", ...base, first: 1, last: 1 }; break;
      default: reading.pin = null;
    }
    if (reading.pin) delete reading.gap_reason;
    render();
    changed();
  };
  render();
  row.append(field(t("route.label"), reading.label, v => reading.label = v), select, pins,
    button(t("route.removeReading"), remove));
  row.addEventListener("input", changed);
  return row;
}

/** One in-memory editor per dock. Its ownership never follows focus. */
export class RoutePanel {
  private draft: StudyRoute | null = null;
  private pending: { requestId: string; payload: string } | null = null;
  private selectable = false;
  private editing = false;
  private selected = "";
  private readonly lastStep = new Map<string, string>();
  private busy = false;
  private conflict = false;
  private message = "";
  private editor = node("section", "", "study-route route-editor");
  private owners = node("select");
  private questions: InquiryView[] = [];
  private expanded = new Set<string>();
  private overviewElement: HTMLDetailsElement | null = null;

  constructor(private investigationId: string, private redraw: (id?: string) => void) {}

  begin(route: StudyRoute, selectable = false, selected?: string) {
    if (this.draft) {
      this.editor.scrollIntoView({ block: "nearest" });
      this.message = t("route.busy");
      this.paint();
      return;
    }
    this.draft = structuredClone(route);
    this.selectable = selectable;
    this.editing = !selectable;
    this.selected = selected ?? route.resume_step_id ?? route.steps[0].id;
    this.paint();
    this.redraw(route.inquiry_id || undefined);
    this.editor.scrollIntoView({ block: "start" });
  }

  form(questions: InquiryView[]): HTMLElement | null {
    this.questions = questions;
    if (!this.draft) return null;
    this.updateOwners();
    return this.editor;
  }

  chooseNewOwner(id: string): boolean {
    if (!this.draft || !this.selectable || this.busy || this.draft.inquiry_id) return false;
    this.draft.inquiry_id = id;
    this.message = "";
    this.paint();
    this.editor.scrollIntoView({ block: "start" });
    return true;
  }

  private updateOwners() {
    if (!this.draft) return;
    this.owners.replaceChildren(new Option(this.questions.length ? t("route.choose") : t("route.none"), ""));
    for (const q of this.questions) this.owners.add(new Option(questionText(q), q.inquiry_id));
    this.owners.value = this.draft.inquiry_id;
    this.owners.disabled = !this.selectable;
  }

  private editStep(route: StudyRoute, step: StudyStep, index: number) {
    const box = node("div", "", "route-content");
    box.append(field(t("route.action"), step.action, v => step.action = v, true),
      field(t("route.criteria"), step.criterion ?? "", v => step.criterion = v.trim() || undefined),
      field(t("route.minutes"), step.minutes == null ? "" : String(step.minutes), v => step.minutes = v.trim() ? Number(v) : undefined),
      field(t("route.attempt"), step.last_attempt, v => step.last_attempt = v, true));
    const actions = node("div", "", "route-actions");
    const resume = button(t("route.next"), () => {
      route.resume_step_id = step.id;
      this.message = "";
      this.paint();
    }, step.skipped || step.completed);
    resume.setAttribute("aria-pressed", String(route.resume_step_id === step.id));
    const change = (action: Parameters<typeof changeStep>[2]) => {
      const hadResume = !!route.resume_step_id;
      changeStep(route, step.id, action);
      if (action === "remove") this.selected = route.steps[Math.min(index, route.steps.length - 1)].id;
      if (hadResume && !route.resume_step_id) this.message = t("route.reselect");
      this.paint();
    };
    actions.append(resume, button(step.completed ? t("route.reopen") : t("route.complete"), () => {
      toggleStepCompleted(route, step.id);
      this.paint();
    }, step.skipped), button(t("route.up"), () => change("up"), !index),
      button(t("route.down"), () => change("down"), index === route.steps.length - 1),
      button(step.skipped ? t("route.restore") : t("route.skip"), () => change("skip")),
      button(t("route.remove"), () => change("remove"), route.steps.length === 1));
    box.append(actions);
    const updateTitle = () => {
      const title = box.parentElement?.querySelector(":scope > summary");
      if (title) title.replaceChildren(...stepTitle(step, index, this.marker(route, step)).childNodes);
    };
    box.addEventListener("input", updateTitle);
    for (const [i, reading] of step.readings.entries()) {
      const preview = node("div");
      const update = () => { preview.replaceChildren(readingRow(reading, this.investigationId, step)); updateTitle(); };
      update();
      const details = node("details", "", "route-link-fields");
      details.open = !reading.label;
      details.append(node("summary", t("route.technical")), readingFields(reading,
        () => { step.readings.splice(i, 1); this.paint(); }, update));
      box.append(preview, details);
    }
    box.append(button(t("route.addReading"), () => {
      step.readings.push({ label: "", pin: null });
      this.paint();
    }, step.readings.length >= 64));
    return box;
  }

  private marker(route: StudyRoute, step: StudyStep) {
    if (step.completed) return t("route.completed");
    if (step.skipped) return t("route.skipped");
    if (route.resume_step_id === step.id) return t("route.next");
    return route.revision === 0 && !route.resume_step_id && route.steps.find(s => !s.skipped) === step
      ? t("route.firstAction") : undefined;
  }

  private steps(route: StudyRoute, editing: boolean, id: string, select: (step: StudyStep) => void) {
    const current = Math.max(0, route.steps.findIndex(s => s.id === id));
    return accordion(route.steps, current, (step, i) => editing ? this.editStep(route, step, i)
      : stepContent(step, this.investigationId, step.last_attempt, () => void this.toggleSavedStep(route, step)),
    step => this.marker(route, step), select);
  }

  private paint() {
    const route = this.draft;
    if (!route) return;
    const form = node("fieldset");
    form.disabled = this.busy;
    this.updateOwners();
    this.owners.onchange = () => {
      route.inquiry_id = this.owners.value;
      if (route.inquiry_id && this.message === t("route.invalid")) {
        this.message = "";
        this.paint();
      }
    };
    const owner = node("label", t("route.owner"));
    owner.append(this.owners);
    const actions = node("div", "", "route-actions route-save");
    const status = node("div", this.message || (this.conflict ? t("route.conflict") : ""));
    status.setAttribute("role", "status");
    actions.append(status, button(this.conflict ? t("route.copy") : t("route.save"), () => void this.save()),
      button(this.editing ? t("route.back") : t("route.edit"), () => { this.editing = !this.editing; this.paint(); }),
      button(t("route.cancel"), () => this.finish()));
    form.append(node("strong", this.editing ? t("route.edit") : t("route.summary")), actions,
      this.editing ? field(t("route.goal"), route.goal, v => route.goal = v, true) : rich(route.goal), owner,
      this.steps(route, this.editing, this.selected, step => { if (this.draft === route) this.selected = step.id; }));
    if (this.editing) form.append(button(t("route.add"), () => {
      const step = newStep();
      route.steps.push(step);
      this.selected = step.id;
      this.paint();
      this.editor.querySelector<HTMLTextAreaElement>(".route-step[open] textarea")?.focus();
    }, route.steps.length >= 64));
    this.editor.replaceChildren(form);
  }

  private finish(saved?: StudyRoute) {
    this.draft = this.pending = null;
    this.busy = this.conflict = false;
    this.message = "";
    if (saved) {
      this.expanded.add(saved.id);
      this.lastStep.set(saved.id, saved.resume_step_id ?? this.selected);
    }
    this.redraw(saved?.inquiry_id);
  }

  private routeStatusLabel(route: StudyRoute) {
    switch (routeStatus(route)) {
      case "completed": return t("route.status.completed");
      case "paused": return t("route.status.paused");
      default: return t("route.status.active");
    }
  }

  private routeMeta(route: StudyRoute) {
    const progress = routeProgress(route);
    const parts = [t("route.progress", { done: progress.done, total: progress.total }), this.routeStatusLabel(route)];
    if (progress.completed) parts.push(t("route.completedProgress", { count: progress.completed }));
    if (progress.skipped) parts.push(t("route.skippedProgress", { count: progress.skipped }));
    return parts.join(" · ");
  }

  private async toggleSavedStep(route: StudyRoute, step: StudyStep) {
    const next = structuredClone(route);
    toggleStepCompleted(next, step.id);
    try {
      await safeInvoke<void>("save_study_route", {
        investigationId: this.investigationId,
        route: next,
        requestId: crypto.randomUUID(),
      });
      this.redraw(route.inquiry_id);
    } catch (error) {
      this.begin(route, false, step.id);
      this.message = errorMessage(error);
      this.paint();
    }
  }

  private async save() {
    let route = this.draft;
    if (this.busy || !route) return;
    const invalid = route.steps.find(s => !s.action.trim() || (s.minutes !== undefined &&
      (!Number.isInteger(s.minutes) || s.minutes < 1 || s.minutes > 1440)) ||
      s.readings.some(r => !r.label.trim() || (r.pin && !validPin(r.pin))));
    if (!this.questions.some(q => q.inquiry_id === route?.inquiry_id) || !route.goal.trim() || invalid) {
      if (invalid) this.selected = invalid.id;
      this.message = t("route.invalid");
      if (invalid || !route.goal.trim()) this.editing = true;
      this.paint();
      return;
    }
    if (this.conflict) {
      const copy = structuredClone(route);
      copy.id = crypto.randomUUID();
      copy.revision = 0;
      for (const step of copy.steps) {
        const id = crypto.randomUUID();
        if (this.selected === step.id) this.selected = id;
        if (copy.resume_step_id === step.id) copy.resume_step_id = id;
        step.id = id;
      }
      this.conflict = false;
      route = this.draft = copy;
    }
    const payload = JSON.stringify(route);
    if (this.pending?.payload !== payload) this.pending = { requestId: crypto.randomUUID(), payload };
    this.busy = true;
    this.paint();
    try {
      await safeInvoke<void>("save_study_route", { investigationId: this.investigationId, route, requestId: this.pending.requestId });
      this.finish(route);
    } catch (error) {
      this.busy = false;
      this.message = errorMessage(error);
      this.conflict = this.message.includes("study_route_conflict");
      if (this.conflict) this.message = t("route.conflict");
      this.paint();
    }
  }

  overview(questions: InquiryView[]) {
    const area = node("details", "", "study-route route-overview");
    // A pending board refresh can land before the native toggle event fires.
    // Read the live state, scoped to this investigation, without eagerly fetching closed routes.
    area.open = this.overviewElement?.open ?? false;
    this.overviewElement = area;
    const summary = node("summary", t("route.overview"));
    const list = node("div", "", "route-overview-list");
    area.append(summary, list);
    let loaded = false;
    area.ontoggle = () => {
      if (!area.isConnected || !area.open || loaded) return;
      loaded = true;
      void Promise.all(questions.map(async question => ({
        question,
        routes: await safeInvoke<StudyRoute[]>("list_study_routes", {
          investigationId: this.investigationId,
          inquiryId: question.inquiry_id,
        }),
      }))).then(groups => {
        const entries = groups.flatMap(group => group.routes.map(route => ({ route, question: group.question })));
        summary.textContent = t("route.overviewCount", { count: entries.length });
        list.replaceChildren();
        if (!entries.length) {
          list.append(node("p", t("route.overviewEmpty")));
          return;
        }
        for (const { route, question } of entries) {
          const card = node("article", "", "route-overview-card");
          const heading = node("div", "", "route-overview-card-heading");
          heading.append(rich(route.goal, true), node("small", questionText(question)));
          const next = route.steps.find(step => step.id === route.resume_step_id);
          const meta = node("small", this.routeMeta(route));
          if (next) meta.append(` · ${t("route.next")} · `, rich(next.action, true));
          const open = button(t("route.open"), () => this.begin(route, false, route.resume_step_id ?? route.steps[0].id));
          card.append(heading, meta, open);
          list.append(card);
        }
      }).catch(error => list.textContent = errorMessage(error));
    };
    return area;
  }

  section(question: InquiryView) {
    const area = node("section", "", "study-route route-list");
    const inquiryId = question.inquiry_id;
    const list = node("div");
    area.append(node("strong", t("route.title")), button(t("route.new"), () => this.begin(newRoute(inquiryId, {
      goal: questionText(question), steps: [{ action: "", readings: [] }],
    }))), list);
    void safeInvoke<StudyRoute[]>("list_study_routes", { investigationId: this.investigationId, inquiryId })
      .then(routes => {
        for (const route of routes) {
          const card = node("details", "", "route-saved");
          card.open = this.expanded.has(route.id);
          card.ontoggle = () => {
            if (!card.isConnected) return;
            if (card.open) this.expanded.add(route.id); else this.expanded.delete(route.id);
          };
          const next = route.steps.find(s => s.id === route.resume_step_id);
          const summary = node("summary");
          summary.append(rich(route.goal, true));
          summary.append(node("small", this.routeMeta(route)));
          const resume = node("small", next ? `${t("route.next")} · ` : t("route.pick"));
          if (next) resume.append(rich(next.action, true));
          summary.append(resume);
          if (next?.last_attempt) summary.append(node("small", `${t("route.attempt")} · ${next.last_attempt}`));
          const current = () => this.lastStep.get(route.id) ?? route.resume_step_id ?? route.steps[0].id;
          card.append(summary, button(t("route.edit"), () => this.begin(route, false, current())),
            this.steps(route, false, current(), step => this.lastStep.set(route.id, step.id)));
          list.append(card);
        }
      }).catch(error => list.textContent = errorMessage(error));
    return area;
  }
}
