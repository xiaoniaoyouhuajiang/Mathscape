import { errorMessage, safeInvoke } from "../core/ipc";
import { t } from "../i18n";
import type { InquiryView } from "./api";
import { questionText } from "./model";
import {
  changeStep, newRoute, newStep, validPin,
  type ReadingPin, type RouteOffer, type StudyReading, type StudyRoute, type StudyStep,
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

export function offerCard(offer: RouteOffer, open: () => void) {
  const card = node("section", "", "study-route route-offer");
  card.append(node("strong", `${t("route.offer")} · ${offer.goal}`));
  const list = node("ol");
  for (const step of offer.steps) {
    const item = node("li", step.action);
    for (const r of step.readings) {
      const label = node("small", r.pin ? r.label : `${t("route.gap")} · ${r.label}`);
      if (r.pin) label.title = pinText(r.pin);
      item.append(label);
    }
    list.append(item);
  }
  card.append(list, button(t("route.preview"), open));
  return card;
}

function readingFields(reading: StudyReading, remove: () => void) {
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
    if (!pin) return;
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
    render();
  };
  render();
  row.append(field(t("route.label"), reading.label, v => reading.label = v), select, pins,
    button(t("route.removeReading"), remove));
  return row;
}

function readingRow(reading: StudyReading, investigationId: string) {
  if (!reading.pin) return node("small", `${t("route.gap")} · ${reading.label}`);
  const pin = reading.pin;
  const row = node("details", "", "route-reading");
  row.append(node("summary", `${reading.label} · ${t("route.read")}`), node("small", pinText(pin)));
  const body = node("div");
  row.append(body);
  let generation = 0;
  row.ontoggle = async () => {
    const current = ++generation;
    body.replaceChildren();
    if (!row.open) return;
    body.textContent = t("route.pending");
    try {
      const buffer = await safeInvoke<ArrayBuffer>("open_study_reading", { investigationId, pin });
      if (current !== generation || !row.isConnected) return;
      const view = new DataView(buffer);
      if (view.getUint8(0) === 0) body.textContent = new TextDecoder().decode(new Uint8Array(buffer, 1));
      else if (view.getUint8(0) === 1) {
        const { showPages } = await import("./route-pages");
        await showPages(body, new Uint8Array(buffer, 9), view.getUint32(1, true), view.getUint32(5, true),
          () => current === generation && row.isConnected);
      } else throw new Error();
    } catch {
      if (current === generation) body.textContent = t("route.unavailable");
    }
  };
  return row;
}

/** One in-memory editor per dock. Its ownership never follows focus. */
export class RoutePanel {
  private draft: StudyRoute | null = null;
  private pending: { requestId: string; payload: string } | null = null;
  private selectable = false;
  private busy = false;
  private conflict = false;
  private message = "";
  private editor = node("section", "", "study-route route-editor");
  private owners = node("select");
  private questions: InquiryView[] = [];
  private expanded = new Set<string>();

  constructor(private investigationId: string, private redraw: (id?: string) => void) {}

  begin(route: StudyRoute, selectable = false) {
    if (this.draft) {
      this.editor.scrollIntoView({ block: "nearest" });
      this.message = t("route.busy");
      this.paint();
      return;
    }
    this.draft = structuredClone(route);
    this.selectable = selectable;
    this.paint();
    this.redraw();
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
    this.updateOwners();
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
    const box = node("fieldset", "", "route-step");
    box.append(node("legend", t("route.step", { number: index + 1 })),
      field(t("route.action"), step.action, v => step.action = v, true),
      field(t("route.attempt"), step.last_attempt, v => step.last_attempt = v, true));
    const actions = node("div", "", "route-actions");
    const resume = button(t("route.next"), () => {
      route.resume_step_id = step.id;
      this.message = "";
      this.paint();
    }, step.skipped);
    resume.setAttribute("aria-pressed", String(route.resume_step_id === step.id));
    const change = (action: Parameters<typeof changeStep>[2]) => {
      const hadResume = !!route.resume_step_id;
      changeStep(route, step.id, action);
      if (hadResume && !route.resume_step_id) this.message = t("route.reselect");
      this.paint();
    };
    actions.append(resume, button(t("route.up"), () => change("up"), !index),
      button(t("route.down"), () => change("down"), index === route.steps.length - 1),
      button(step.skipped ? t("route.restore") : t("route.skip"), () => change("skip")),
      button(t("route.remove"), () => change("remove"), route.steps.length === 1));
    box.append(actions);
    for (const [i, reading] of step.readings.entries()) {
      const details = node("details");
      const summary = node("summary", reading.label || t("route.label"));
      details.open = !reading.label;
      details.append(summary, readingFields(reading, () => { step.readings.splice(i, 1); this.paint(); }));
      details.oninput = () => summary.textContent = reading.label || t("route.label");
      box.append(details);
    }
    box.append(button(t("route.addReading"), () => {
      step.readings.push({ label: "", pin: null });
      this.paint();
    }, step.readings.length >= 64));
    return box;
  }

  private paint() {
    const route = this.draft;
    if (!route) return;
    const form = node("fieldset");
    form.disabled = this.busy;
    this.updateOwners();
    this.owners.onchange = () => route.inquiry_id = this.owners.value;
    const owner = node("label", t("route.owner"));
    owner.append(this.owners);
    form.append(node("strong", t("route.title")), owner, field(t("route.goal"), route.goal, v => route.goal = v, true));
    route.steps.forEach((step, index) => form.append(this.editStep(route, step, index)));
    form.append(button(t("route.add"), () => { route.steps.push(newStep()); this.paint(); }, route.steps.length >= 64));
    const actions = node("div", "", "route-actions route-save");
    const status = node("div", this.conflict ? t("route.conflict") : this.message);
    status.setAttribute("role", "status");
    actions.append(status, button(this.conflict ? t("route.copy") : t("route.save"), () => void this.save()),
      button(t("route.cancel"), () => this.finish()));
    form.append(actions);
    this.editor.replaceChildren(form);
  }

  private finish(saved?: StudyRoute) {
    this.draft = this.pending = null;
    this.busy = this.conflict = false;
    this.message = "";
    if (saved) this.expanded.add(saved.id);
    this.redraw(saved?.inquiry_id);
  }

  private async save() {
    let route = this.draft;
    if (this.busy || !route) return;
    if (!this.questions.some(q => q.inquiry_id === route?.inquiry_id) || !route.goal.trim()
        || route.steps.some(s => !s.action.trim() || s.readings.some(r => !r.label.trim() || (r.pin && !validPin(r.pin))))) {
      this.message = t("route.invalid");
      this.paint();
      return;
    }
    if (this.conflict) {
      const copy = structuredClone(route);
      copy.id = crypto.randomUUID();
      copy.revision = 0;
      for (const step of copy.steps) {
        const id = crypto.randomUUID();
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
      this.paint();
    }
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
          const summary = node("summary", route.goal);
          summary.append(node("small", next ? `${t("route.next")} · ${next.action}` : t("route.pick")));
          if (next?.last_attempt) summary.append(node("small", `${t("route.attempt")} · ${next.last_attempt}`));
          card.append(summary, button(t("route.edit"), () => this.begin(route)));
          const steps = node("ol");
          for (const step of route.steps) {
            const item = node("li", step.action);
            if (step === next) item.setAttribute("aria-current", "step");
            if (step.skipped) item.append(node("small", t("route.skipped")));
            if (step.last_attempt) item.append(node("small", `${t("route.attempt")} · ${step.last_attempt}`));
            for (const reading of step.readings) item.append(readingRow(reading, this.investigationId));
            steps.append(item);
          }
          card.append(steps);
          list.append(card);
        }
      }).catch(error => list.textContent = errorMessage(error));
    return area;
  }
}
