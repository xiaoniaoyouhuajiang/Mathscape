import { eventBus } from "../core/events";
import { errorMessage, safeInvoke } from "../core/ipc";
import { t } from "../i18n";
import type { InkLinkTargetRef } from "../ink/links";
import type { ReaderFocus, ReaderStudyContext } from "../reader/reader";
import { renderBubbleHtml, renderInlineHtml } from "../sandbox/bubble";
import type { InquiryView } from "./api";
import { questionText } from "./model";
import {
  changeStep, newRoute, newStep, validPin,
  routeProgress, routeStatus, toggleStepCompleted,
  type ReadingPin, type RouteOffer, type SuggestedStep, type StudyReading, type StudyRoute, type StudyStep,
} from "./study-route";
import "./route-panel.css";

type Toast = (message: string, kind: "success" | "error") => void;

export interface ResolvedInkMarkdownTarget {
  artifact_id: string;
  content_hash: string;
  first_block: string;
  last_block: string;
}

export interface ResolvedStudyReading {
  artifact_id: string;
  title: string;
  prefer_canonical: boolean;
  upgraded_to_canonical: boolean;
  focus_start?: number;
  focus_end?: number;
  focus_artifact_id?: string;
  block_ids?: string[];
  pdf_page_index?: number;
  pdf_last_page_index?: number;
  source_object_id?: string;
  ink_markdown_target?: ResolvedInkMarkdownTarget;
  excerpt?: string;
}

interface ReadingOpenMeta {
  stepIndex: number;
  stepTotal: number;
  routeGoal?: string;
  inquiryId?: string | null;
  stepNote?: string;
  toast?: Toast;
}

function node<K extends keyof HTMLElementTagNameMap>(tag: K, text = "", style = "") {
  const el = document.createElement(tag);
  el.className = style;
  el.textContent = text;
  return el;
}

function button(title: string, click: () => void, disabled = false, className = "") {
  const el = node("button", title, className);
  el.type = "button";
  el.disabled = disabled;
  el.onclick = click;
  return el;
}

function field(title: string, value: string, onChange: (value: string) => void, multiline = false, placeholder = "") {
  const box = node("label", title);
  const input = multiline ? node("textarea") : node("input");
  input.value = value;
  if (placeholder) input.placeholder = placeholder;
  input.oninput = () => onChange(input.value);
  box.append(input);
  return box;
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
  if (pin.kind === "markdown") return t("route.mdBlock");
  return pin.first === pin.last ? t("route.pdfPage", { page: pin.first })
    : t("route.pdfRange", { first: pin.first, last: pin.last });
}

function shortPromptAction(action: string): string {
  const compact = action.replace(/\s+/g, " ").trim();
  return compact.length > 64 ? `${compact.slice(0, 64)}…` : compact;
}

function askPiAboutStep(stepNumber: number, action: string, inquiryId?: string | null, toast?: Toast): void {
  const text = t("route.askPiTemplate", { number: stepNumber, action: shortPromptAction(action) });
  let accepted = false;
  eventBus.emit("insert-agent-feedback", { text, accept: () => { accepted = true; } });
  eventBus.emit("reopen-sandbox-dialogue", { tab: "dialogue", inquiryId: inquiryId ?? null });
  if (accepted) toast?.(t("route.askPiInserted"), "success");
}

/**
 * Resolves a verified reading pin via backend and opens it directly inside
 * Mathscape's main `ArtifactReader` (canonical Markdown block with full context,
 * or full PDF viewer), with an in-flow collapsible study banner and 1-click ink handoff.
 */
async function openReadingInMainReader(
  reading: StudyReading,
  investigationId: string,
  step: SuggestedStep,
  meta: ReadingOpenMeta,
): Promise<void> {
  if (!validPin(reading.pin)) return;
  const pin = structuredClone(reading.pin);
  try {
    const resolved = await safeInvoke<ResolvedStudyReading>("resolve_study_reading", {
      investigationId,
      pin,
    });
    const inkTarget: InkLinkTargetRef | null = resolved.source_object_id
      ? { kind: "source_object", object_id: resolved.source_object_id }
      : resolved.ink_markdown_target
        ? { kind: "markdown", ...resolved.ink_markdown_target }
        : null;
    const focus: ReaderFocus | undefined =
      resolved.focus_start !== undefined && resolved.focus_end !== undefined
        ? {
          start: resolved.focus_start,
          end: resolved.focus_end,
          blockIds: resolved.block_ids && resolved.block_ids.length > 0 ? resolved.block_ids : undefined,
          artifactId: resolved.focus_artifact_id ?? resolved.artifact_id,
          pdfPageIndex: resolved.pdf_page_index,
          label: reading.label,
        }
        : undefined;
    const studyContext: ReaderStudyContext = {
      stepNumber: meta.stepIndex + 1,
      stepTotal: meta.stepTotal,
      routeGoal: meta.routeGoal,
      readingLabel: reading.label,
      stepAction: step.action,
      stepCriterion: step.criterion,
      stepNote: meta.stepNote,
      inkTarget,
      inkExcerpt: resolved.excerpt,
      inquiryId: meta.inquiryId ?? null,
    };
    eventBus.emit("collapse-sandbox-dialogue");
    eventBus.emit("open-source", {
      artifactId: resolved.artifact_id,
      title: resolved.title,
      focus,
      pdfPageIndex: resolved.pdf_page_index,
      preferCanonical: resolved.prefer_canonical,
      studyContext,
    });
  } catch {
    meta.toast?.(t("route.unavailable"), "error");
  }
}

function readingRow(
  reading: StudyReading,
  investigationId: string,
  step: SuggestedStep,
  meta: ReadingOpenMeta,
) {
  const box = node("div", "", "route-material");
  if (!reading.pin) {
    box.classList.add("is-gap");
    box.append(
      node("strong", t("route.gap")),
      rich(reading.label, true),
      node("small", reading.gap_reason || t("route.gapHint")),
    );
  } else {
    const open = button(
      t("route.read"),
      () => void openReadingInMainReader(reading, investigationId, step, meta),
      !validPin(reading.pin),
      "route-read-btn",
    );
    const caption = node("div", "", "route-material-caption");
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
  // Omit legacy time estimates (`minutes`) from visual chrome to keep focus on understanding.
  const meta = [
    state,
    linked && t("route.count", { count: linked }),
    gaps && t("route.need", { count: gaps }),
  ];
  summary.append(
    node("span", t("route.step", { number: index + 1 }), "route-index"),
    label,
    node("small", meta.filter(Boolean).join(" · ")),
  );
  return summary;
}

function stepPreviewContent(
  step: SuggestedStep & { completed?: boolean },
  investigationId: string,
  meta: ReadingOpenMeta,
) {
  const body = node("div", "", "route-content");
  if (step.criterion) {
    const crit = node("div", "", "route-criterion-hint");
    crit.append(node("strong", `${t("route.criteria")}：`), rich(step.criterion, true));
    body.append(crit);
  }
  if (meta.stepNote) {
    const note = node("blockquote", "", "route-step-note");
    note.append(node("strong", `${t("route.note.label")}：`), rich(meta.stepNote, true));
    body.append(note);
  }
  for (const r of step.readings) body.append(readingRow(r, investigationId, step, meta));
  return body;
}

/** Native grouped details for keyboard navigation, with a fallback for older WebKit. */
function accordion<T extends SuggestedStep>(
  steps: T[],
  current: number,
  render: (step: T, i: number) => HTMLElement,
  marker: (step: T, i: number) => string | undefined,
  onSelect?: (step: T) => void,
) {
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

export type AdoptOfferMode = "auto" | "replace" | "new";
export type AdoptOfferResult = "saved" | "duplicate" | "has_active" | "error";

function normalizeOfferText(value: string): string {
  return value.replace(/\s+/g, " ").trim();
}

/** True when a saved route matches an offered route's goal and ordered step actions. */
export function sameRouteOffer(route: Pick<StudyRoute, "goal" | "steps">, offer: RouteOffer): boolean {
  if (normalizeOfferText(route.goal) !== normalizeOfferText(offer.goal)) return false;
  if (route.steps.length !== offer.steps.length) return false;
  return route.steps.every((step, idx) =>
    normalizeOfferText(step.action) === normalizeOfferText(offer.steps[idx].action));
}

export interface OfferCardHooks {
  onPreview: (index: number) => void;
  focusedInquiryId?: () => string | null;
  onAdopt?: (offer: RouteOffer, inquiryId: string, mode: AdoptOfferMode) => Promise<AdoptOfferResult>;
  toast?: Toast;
}

export function offerCard(offer: RouteOffer, investigationId: string, hooks: OfferCardHooks) {
  const card = node("section", "", "study-route route-offer");
  let selected = 0;
  const heading = node("div", "", "route-actions route-offer-head");
  const buttons = node("div", "", "route-actions");
  const choiceSlot = node("div", "", "route-adopt-choice-slot");
  const focusedId = hooks.focusedInquiryId?.() ?? null;
  if (focusedId && hooks.onAdopt) {
    const adopt = button(t("route.adoptNow"), () => {
      adopt.disabled = true;
      void hooks.onAdopt!(offer, focusedId, "auto").then(result => {
        if (result === "saved" || result === "duplicate") {
          adopt.textContent = t("route.adopted");
          choiceSlot.replaceChildren();
        } else if (result === "has_active") {
          const box = node("div", "", "route-inline-panel route-adopt-choice");
          box.append(node("small", t("route.adoptConflictHint")));
          const row = node("div", "", "route-actions");
          const runChoice = (mode: "replace" | "new") => {
            row.querySelectorAll("button").forEach(b => { b.disabled = true; });
            void hooks.onAdopt!(offer, focusedId, mode).then(res => {
              if (res === "saved" || res === "duplicate") {
                adopt.textContent = t("route.adopted");
                choiceSlot.replaceChildren();
              } else {
                adopt.disabled = false;
                choiceSlot.replaceChildren();
              }
            });
          };
          row.append(
            button(t("route.adoptReplace"), () => runChoice("replace"), false, "route-primary-btn"),
            button(t("route.adoptKeepBoth"), () => runChoice("new")),
            button(t("route.cancel"), () => {
              choiceSlot.replaceChildren();
              adopt.disabled = false;
            }),
          );
          box.append(row);
          choiceSlot.replaceChildren(box);
        } else {
          adopt.disabled = false;
        }
      });
    }, false, "route-primary-btn");
    buttons.append(adopt);
  }
  buttons.append(button(t("route.preview"), () => hooks.onPreview(selected)));
  heading.append(node("strong", t("route.offer")), buttons);
  card.append(
    heading,
    choiceSlot,
    rich(offer.goal),
    accordion(
      offer.steps,
      0,
      (step, i) => stepPreviewContent(step, investigationId, {
        stepIndex: i,
        stepTotal: offer.steps.length,
        routeGoal: offer.goal,
        inquiryId: focusedId,
        toast: hooks.toast,
      }),
      (_, i) => (i === 0 ? t("route.firstAction") : undefined),
      step => { selected = offer.steps.indexOf(step); },
    ),
  );
  return card;
}

function readingFields(reading: StudyReading, remove: () => void, changed: () => void) {
  const row = node("div", "", "route-reading");
  const select = node("select");
  select.setAttribute("aria-label", t("route.pin"));
  for (const [key, title] of [
    ["gap", t("route.gap")],
    ["source", t("route.source")],
    ["markdown", t("route.markdown")],
    ["pdf", t("route.pdf")],
  ]) select.add(new Option(title, key));
  select.value = reading.pin?.kind ?? "gap";
  const pins = node("div");
  function render() {
    const pin = reading.pin;
    pins.replaceChildren();
    if (!pin) {
      pins.append(field(t("route.why"), reading.gap_reason ?? "", v => { reading.gap_reason = v.trim() || undefined; }));
      return;
    }
    if (pin.kind === "source") {
      pins.append(
        field(t("route.object"), pin.object_id, v => { pin.object_id = v; }),
        field(t("route.rev"), pin.revision, v => { pin.revision = v; }),
        field(t("route.spanRev"), pin.span_revision ?? "", v => { pin.span_revision = v || undefined; }),
      );
    } else {
      const digest = node("small", pin.content_hash);
      pins.append(field(t("route.snapshot"), pin.artifact_id, v => {
        pin.artifact_id = v.trim();
        pin.content_hash = pin.artifact_id.replace(/^mathscape:artifact\/sha256\//, "sha256:");
        digest.textContent = pin.content_hash;
      }), digest);
      const range = node("div", "", "route-range");
      if (pin.kind === "markdown") {
        range.append(
          field(t("route.start"), String(pin.start), v => { pin.start = v.trim() ? Number(v) : NaN; }),
          field(t("route.end"), String(pin.end), v => { pin.end = Number(v); }),
        );
      } else {
        range.append(
          field(t("route.first"), String(pin.first), v => { pin.first = Number(v); }),
          field(t("route.last"), String(pin.last), v => { pin.last = Number(v); }),
        );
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
  row.append(
    field(t("route.label"), reading.label, v => { reading.label = v; }),
    select,
    pins,
    button(t("route.removeReading"), remove),
  );
  row.addEventListener("input", changed);
  return row;
}

/**
 * Guide-first learner route manager per inquiry dock.
 *
 * Saved routes open directly as calm, actionable study guides (zero form walls):
 * notes, step tweaks, and new steps expand inline strictly on demand.
 */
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
  /** Inline note composer open for `${routeId}:${stepId}`. */
  private editingNoteKey: string | null = null;
  private noteDraft = "";
  /** Inline single-step tweak open for `${routeId}:${stepId}`. */
  private tweakingStepKey: string | null = null;
  private tweakDraft: StudyStep | null = null;
  /** Inline quick-add step open for `routeId`. */
  private addingStepRouteId: string | null = null;
  private addStepText = "";
  /** Two-click inline confirmation before deleting `routeId`. */
  private pendingDeleteRouteId: string | null = null;

  constructor(
    private investigationId: string,
    private redraw: (id?: string) => void,
    private toast?: Toast,
  ) {}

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

  /**
   * One-click adoption of a suggested route into a focused inquiry:
   * - Deduplicates identical goal + step actions (opens existing route instead of stacking);
   * - Prompts to replace or keep both when another active incomplete route already exists.
   */
  async adoptOffer(
    offer: RouteOffer,
    inquiryId: string,
    mode: AdoptOfferMode = "auto",
  ): Promise<AdoptOfferResult> {
    if (!inquiryId) return "error";
    try {
      const existing = await safeInvoke<StudyRoute[]>("list_study_routes", {
        investigationId: this.investigationId,
        inquiryId,
      });
      const dup = existing.find(route => sameRouteOffer(route, offer));
      if (dup) {
        this.expanded.add(dup.id);
        this.lastStep.set(dup.id, dup.resume_step_id ?? dup.steps[0]?.id ?? "");
        this.toast?.(t("route.adoptDuplicate"), "success");
        this.redraw(inquiryId);
        return "duplicate";
      }
      const active = [...existing].reverse().find(route => routeStatus(route) !== "completed");
      if (active && mode === "auto") {
        return "has_active";
      }
      if (active && mode === "replace") {
        const fresh = newRoute(inquiryId, offer);
        const replaced: StudyRoute = {
          ...fresh,
          id: active.id,
          revision: active.revision,
          resume_step_id: fresh.steps[0]?.id ?? null,
        };
        await safeInvoke<void>("save_study_route", {
          investigationId: this.investigationId,
          route: replaced,
          requestId: crypto.randomUUID(),
        });
        this.expanded.add(replaced.id);
        this.lastStep.set(replaced.id, replaced.steps[0]?.id ?? "");
        this.toast?.(t("route.replacedToast"), "success");
        this.redraw(inquiryId);
        return "saved";
      }
      const route = newRoute(inquiryId, offer);
      if (route.steps.length > 0) route.resume_step_id = route.steps[0].id;
      await safeInvoke<void>("save_study_route", {
        investigationId: this.investigationId,
        route,
        requestId: crypto.randomUUID(),
      });
      this.expanded.add(route.id);
      this.lastStep.set(route.id, route.steps[0]?.id ?? "");
      this.toast?.(t("route.adoptToast"), "success");
      this.redraw(inquiryId);
      return "saved";
    } catch (error) {
      this.toast?.(errorMessage(error), "error");
      return "error";
    }
  }

  private async deleteSavedRoute(route: StudyRoute): Promise<void> {
    try {
      await safeInvoke<boolean>("delete_study_route", {
        investigationId: this.investigationId,
        routeId: route.id,
        inquiryId: route.inquiry_id,
      });
      this.expanded.delete(route.id);
      this.lastStep.delete(route.id);
      this.pendingDeleteRouteId = null;
      this.toast?.(t("route.deletedToast"), "success");
      this.redraw(route.inquiry_id);
    } catch (error) {
      this.toast?.(errorMessage(error), "error");
    }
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
    box.append(field(t("route.action"), step.action, v => { step.action = v; }, true));
    // Only show legacy criterion input if already populated; never show minutes form clutter.
    if (step.criterion) {
      box.append(field(t("route.criteria"), step.criterion, v => { step.criterion = v.trim() || undefined; }));
    }
    box.append(field(t("route.note.label"), step.last_attempt, v => { step.last_attempt = v; }, true, t("route.note.placeholder")));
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
    actions.append(
      resume,
      button(step.completed ? t("route.reopen") : t("route.complete"), () => {
        toggleStepCompleted(route, step.id);
        this.paint();
      }, step.skipped),
      button(t("route.up"), () => change("up"), !index),
      button(t("route.down"), () => change("down"), index === route.steps.length - 1),
      button(step.skipped ? t("route.restore") : t("route.skip"), () => change("skip")),
      button(t("route.remove"), () => change("remove"), route.steps.length === 1),
    );
    box.append(actions);
    const updateTitle = () => {
      const title = box.parentElement?.querySelector(":scope > summary");
      if (title) title.replaceChildren(...stepTitle(step, index, this.marker(route, step)).childNodes);
    };
    box.addEventListener("input", updateTitle);
    const metaBase: ReadingOpenMeta = {
      stepIndex: index,
      stepTotal: route.steps.length,
      routeGoal: route.goal,
      inquiryId: route.inquiry_id || null,
      stepNote: step.last_attempt,
      toast: this.toast,
    };
    for (const [i, reading] of step.readings.entries()) {
      const preview = node("div");
      const update = () => { preview.replaceChildren(readingRow(reading, this.investigationId, step, metaBase)); updateTitle(); };
      update();
      const details = node("details", "", "route-link-fields");
      details.open = !reading.label;
      details.append(
        node("summary", t("route.technical")),
        readingFields(reading, () => { step.readings.splice(i, 1); this.paint(); }, update),
      );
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

  private draftSteps(route: StudyRoute, editing: boolean, id: string, select: (step: StudyStep) => void) {
    const current = Math.max(0, route.steps.findIndex(s => s.id === id));
    return accordion(
      route.steps,
      current,
      (step, i) => (editing
        ? this.editStep(route, step, i)
        : stepPreviewContent(step, this.investigationId, {
          stepIndex: i,
          stepTotal: route.steps.length,
          routeGoal: route.goal,
          inquiryId: route.inquiry_id || null,
          stepNote: step.last_attempt,
          toast: this.toast,
        })),
      step => this.marker(route, step),
      select,
    );
  }

  private savedSteps(route: StudyRoute, id: string, select: (step: StudyStep) => void) {
    const current = Math.max(0, route.steps.findIndex(s => s.id === id));
    return accordion(
      route.steps,
      current,
      (step, i) => this.savedStepGuide(route, step, i),
      step => this.marker(route, step),
      select,
    );
  }

  /** Clean, guide-first step card for saved routes; inputs appear strictly on demand. */
  private savedStepGuide(route: StudyRoute, step: StudyStep, index: number): HTMLElement {
    const key = `${route.id}:${step.id}`;
    const body = node("div", "", "route-content route-guide-body");
    const meta: ReadingOpenMeta = {
      stepIndex: index,
      stepTotal: route.steps.length,
      routeGoal: route.goal,
      inquiryId: route.inquiry_id,
      stepNote: step.last_attempt,
      toast: this.toast,
    };

    if (step.criterion) {
      const crit = node("div", "", "route-criterion-hint");
      crit.append(node("strong", `${t("route.criteria")}：`), rich(step.criterion, true));
      body.append(crit);
    }

    if (step.readings.length > 0) {
      const materials = node("div", "", "route-materials-list");
      for (const r of step.readings) materials.append(readingRow(r, this.investigationId, step, meta));
      body.append(materials);
    }

    const noteOpen = this.editingNoteKey === key;
    if (!noteOpen && step.last_attempt.trim()) {
      const noteBox = node("blockquote", "", "route-step-note");
      noteBox.append(node("strong", `${t("route.note.label")}：`), rich(step.last_attempt, true));
      body.append(noteBox);
    }

    if (noteOpen) {
      const form = node("div", "", "route-inline-panel");
      const area = node("textarea");
      area.rows = 3;
      area.value = this.noteDraft;
      area.placeholder = t("route.note.placeholder");
      area.setAttribute("aria-label", t("route.note.label"));
      area.oninput = () => { this.noteDraft = area.value; };
      const row = node("div", "", "route-actions");
      row.append(
        button(t("route.note.save"), () => {
          const text = this.noteDraft.trim();
          void this.mutateSavedRoute(route, step.id, next => {
            const target = next.steps.find(s => s.id === step.id);
            if (target) target.last_attempt = text;
          }, t("route.note.saved")).then(ok => {
            if (ok) this.editingNoteKey = null;
          });
        }, false, "route-primary-btn"),
        button(t("route.cancel"), () => {
          this.editingNoteKey = null;
          this.redraw(route.inquiry_id);
        }),
      );
      form.append(area, row);
      body.append(form);
    }

    const tweakOpen = this.tweakingStepKey === key && this.tweakDraft !== null;
    if (tweakOpen && this.tweakDraft) {
      const draftStep = this.tweakDraft;
      const form = node("div", "", "route-inline-panel route-tweak-panel");
      form.append(field(t("route.action"), draftStep.action, v => { draftStep.action = v; }, true));
      if (draftStep.criterion) {
        form.append(field(t("route.criteria"), draftStep.criterion, v => { draftStep.criterion = v.trim() || undefined; }));
      }
      for (const [i, r] of draftStep.readings.entries()) {
        const details = node("details", "", "route-link-fields");
        details.open = !r.label;
        details.append(
          node("summary", r.label || t("route.technical")),
          readingFields(r, () => {
            draftStep.readings.splice(i, 1);
            this.redraw(route.inquiry_id);
          }, () => {}),
        );
        form.append(details);
      }
      const row = node("div", "", "route-actions");
      row.append(
        button(t("route.addReading"), () => {
          draftStep.readings.push({ label: "", pin: null });
          this.redraw(route.inquiry_id);
        }, draftStep.readings.length >= 64),
        button(t("route.step.saveTweak"), () => {
          if (!draftStep.action.trim() || draftStep.readings.some(r => !r.label.trim() || (r.pin && !validPin(r.pin)))) {
            this.toast?.(t("route.invalid"), "error");
            return;
          }
          void this.mutateSavedRoute(route, step.id, next => {
            const idx = next.steps.findIndex(s => s.id === step.id);
            if (idx >= 0) next.steps[idx] = structuredClone(draftStep);
          }, t("route.step.saved")).then(ok => {
            if (ok) {
              this.tweakingStepKey = null;
              this.tweakDraft = null;
            }
          });
        }, false, "route-primary-btn"),
        button(t("route.cancel"), () => {
          this.tweakingStepKey = null;
          this.tweakDraft = null;
          this.redraw(route.inquiry_id);
        }),
      );
      form.append(row);
      body.append(form);
    }

    // Single calm action bar
    const bar = node("div", "", "route-step-bar");
    bar.append(
      button(
        step.completed ? t("route.reopen") : t("route.complete"),
        () => void this.mutateSavedRoute(route, step.id, next => { toggleStepCompleted(next, step.id); }),
        step.skipped,
        step.completed ? "" : "route-complete-btn",
      ),
      button(
        step.last_attempt.trim() ? t("route.note.edit") : t("route.note.add"),
        () => {
          if (noteOpen) {
            this.editingNoteKey = null;
          } else {
            this.editingNoteKey = key;
            this.tweakingStepKey = null;
            this.tweakDraft = null;
            this.noteDraft = step.last_attempt;
          }
          this.redraw(route.inquiry_id);
        },
      ),
      button(
        t("route.askPi"),
        () => askPiAboutStep(index + 1, step.action, route.inquiry_id, this.toast),
      ),
    );

    const menu = node("details", "", "route-step-menu");
    const menuToggle = node("summary", "⋯", "route-step-menu-toggle");
    menuToggle.title = t("route.step.more");
    menuToggle.setAttribute("aria-label", t("route.step.more"));
    const menuItems = node("div", "", "route-step-menu-list");
    menuItems.append(
      button(t("route.step.tweak"), () => {
        menu.open = false;
        this.tweakingStepKey = key;
        this.editingNoteKey = null;
        this.tweakDraft = structuredClone(step);
        this.redraw(route.inquiry_id);
      }),
      button(t("route.next"), () => {
        menu.open = false;
        void this.mutateSavedRoute(route, step.id, next => { next.resume_step_id = step.id; }, t("route.step.saved"));
      }, step.skipped || step.completed || route.resume_step_id === step.id),
      button(t("route.up"), () => {
        menu.open = false;
        void this.mutateSavedRoute(route, step.id, next => changeStep(next, step.id, "up"), t("route.step.saved"));
      }, index === 0),
      button(t("route.down"), () => {
        menu.open = false;
        void this.mutateSavedRoute(route, step.id, next => changeStep(next, step.id, "down"), t("route.step.saved"));
      }, index === route.steps.length - 1),
      button(step.skipped ? t("route.restore") : t("route.skip"), () => {
        menu.open = false;
        void this.mutateSavedRoute(route, step.id, next => changeStep(next, step.id, "skip"), t("route.step.saved"));
      }),
      button(t("route.remove"), () => {
        menu.open = false;
        void this.mutateSavedRoute(route, step.id, next => changeStep(next, step.id, "remove"), t("route.step.saved"));
      }, route.steps.length === 1),
    );
    menu.append(menuToggle, menuItems);
    bar.append(menu);
    body.append(bar);
    return body;
  }

  private async mutateSavedRoute(
    route: StudyRoute,
    stepId: string,
    mutate: (copy: StudyRoute) => void,
    successToast?: string,
  ): Promise<boolean> {
    const next = structuredClone(route);
    mutate(next);
    try {
      await safeInvoke<void>("save_study_route", {
        investigationId: this.investigationId,
        route: next,
        requestId: crypto.randomUUID(),
      });
      this.expanded.add(route.id);
      if (next.steps.some(s => s.id === stepId)) {
        this.lastStep.set(route.id, stepId);
      } else if (next.resume_step_id) {
        this.lastStep.set(route.id, next.resume_step_id);
      }
      if (successToast) this.toast?.(successToast, "success");
      this.redraw(route.inquiry_id);
      return true;
    } catch (error) {
      this.begin(route, false, stepId);
      this.message = errorMessage(error);
      this.conflict = this.message.includes("study_route_conflict");
      if (this.conflict) this.message = t("route.conflict");
      this.paint();
      return false;
    }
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
    actions.append(
      status,
      button(this.conflict ? t("route.copy") : t("route.save"), () => void this.save(), false, "route-primary-btn"),
      button(this.editing ? t("route.back") : t("route.edit"), () => { this.editing = !this.editing; this.paint(); }),
      button(t("route.cancel"), () => this.finish()),
    );
    form.append(
      node("strong", this.editing ? t("route.edit") : t("route.summary")),
      actions,
      this.editing ? field(t("route.goal"), route.goal, v => { route.goal = v; }, true) : rich(route.goal),
      owner,
      this.draftSteps(route, this.editing, this.selected, step => { if (this.draft === route) this.selected = step.id; }),
    );
    if (this.editing) {
      form.append(button(t("route.add"), () => {
        const step = newStep();
        route.steps.push(step);
        this.selected = step.id;
        this.paint();
        this.editor.querySelector<HTMLTextAreaElement>(".route-step[open] textarea")?.focus();
      }, route.steps.length >= 64));
    }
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

  private async save() {
    let route = this.draft;
    if (this.busy || !route) return;
    const invalid = route.steps.find(s => !s.action.trim()
      || (s.minutes !== undefined && (!Number.isInteger(s.minutes) || s.minutes < 1 || s.minutes > 1440))
      || s.readings.some(r => !r.label.trim() || (r.pin && !validPin(r.pin))));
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
      await safeInvoke<void>("save_study_route", {
        investigationId: this.investigationId,
        route,
        requestId: this.pending.requestId,
      });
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
          const open = button(t("route.open"), () => {
            this.expanded.add(route.id);
            this.lastStep.set(route.id, route.resume_step_id ?? route.steps[0].id);
            this.redraw(question.inquiry_id);
          });
          card.append(heading, meta, open);
          list.append(card);
        }
      }).catch(error => { list.textContent = errorMessage(error); });
    };
    return area;
  }

  section(question: InquiryView) {
    const area = node("section", "", "study-route route-list");
    const inquiryId = question.inquiry_id;
    const header = node("div", "", "route-section-head");
    header.append(
      node("strong", t("route.title")),
      button(t("route.new"), () => this.begin(newRoute(inquiryId, {
        goal: questionText(question), steps: [{ action: "", readings: [] }],
      }))),
    );
    const list = node("div");
    area.append(header, list);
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
          if (next?.last_attempt) summary.append(node("small", `${t("route.note.label")} · ${next.last_attempt}`));

          const current = () => this.lastStep.get(route.id) ?? route.resume_step_id ?? route.steps[0].id;
          const toolbar = node("div", "", "route-saved-toolbar");
          const confirmingDelete = this.pendingDeleteRouteId === route.id;
          toolbar.append(
            button(`+ ${t("route.add")}`, () => {
              this.addingStepRouteId = this.addingStepRouteId === route.id ? null : route.id;
              this.addStepText = "";
              this.pendingDeleteRouteId = null;
              this.expanded.add(route.id);
              this.redraw(inquiryId);
            }, route.steps.length >= 64),
            button(t("route.edit"), () => {
              this.pendingDeleteRouteId = null;
              this.begin(route, false, current());
            }),
            button(
              confirmingDelete ? t("route.deleteConfirm") : t("route.delete"),
              () => {
                if (!confirmingDelete) {
                  this.pendingDeleteRouteId = route.id;
                  this.redraw(inquiryId);
                  return;
                }
                void this.deleteSavedRoute(route);
              },
              false,
              confirmingDelete ? "route-danger-btn" : "route-delete-btn",
            ),
          );
          if (confirmingDelete) {
            toolbar.append(button(t("route.cancel"), () => {
              this.pendingDeleteRouteId = null;
              this.redraw(inquiryId);
            }));
          }

          card.append(
            summary,
            toolbar,
            this.savedSteps(route, current(), step => { this.lastStep.set(route.id, step.id); }),
          );

          if (this.addingStepRouteId === route.id) {
            const addBox = node("div", "", "route-inline-panel route-add-step-panel");
            const input = node("textarea");
            input.rows = 2;
            input.value = this.addStepText;
            input.placeholder = t("route.step.addPlaceholder");
            input.setAttribute("aria-label", t("route.add"));
            input.oninput = () => { this.addStepText = input.value; };
            const row = node("div", "", "route-actions");
            row.append(
              button(t("route.add"), () => {
                const action = this.addStepText.trim();
                if (!action) return;
                const created = newStep({ action, readings: [] });
                void this.mutateSavedRoute(route, created.id, nextRoute => {
                  nextRoute.steps.push(created);
                  if (!nextRoute.resume_step_id) nextRoute.resume_step_id = created.id;
                }, t("route.step.added")).then(ok => {
                  if (ok) {
                    this.addingStepRouteId = null;
                    this.addStepText = "";
                  }
                });
              }, false, "route-primary-btn"),
              button(t("route.cancel"), () => {
                this.addingStepRouteId = null;
                this.addStepText = "";
                this.redraw(inquiryId);
              }),
            );
            addBox.append(input, row);
            card.append(addBox);
          }

          list.append(card);
        }
      }).catch(error => { list.textContent = errorMessage(error); });
    return area;
  }
}
