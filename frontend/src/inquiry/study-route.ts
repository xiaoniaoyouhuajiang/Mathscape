/** Only a final, explicit v1 block in an agent message can offer a draft.
 * The agent supplies no identities, ownership, progress or write operations. */
export type ReadingPin =
  | { kind: "source"; object_id: string; revision: string; span_revision?: string }
  | { kind: "markdown"; artifact_id: string; content_hash: string; start: number; end: number }
  | { kind: "pdf"; artifact_id: string; content_hash: string; first: number; last: number };
export interface StudyReading { label: string; pin: ReadingPin | null; gap_reason?: string }
export interface SuggestedStep { action: string; readings: StudyReading[]; criterion?: string; minutes?: number }
export interface RouteOffer { goal: string; steps: SuggestedStep[] }
export interface StudyStep extends SuggestedStep {
  id: string;
  last_attempt: string;
  skipped: boolean;
  completed: boolean;
}
export interface StudyRoute {
  id: string;
  inquiry_id: string;
  revision: number;
  goal: string;
  steps: StudyStep[];
  resume_step_id: string | null;
}

export type RouteStatus = "active" | "paused" | "completed";

export function routeProgress(route: StudyRoute) {
  const completed = route.steps.filter(step => step.completed).length;
  const skipped = route.steps.filter(step => step.skipped).length;
  return { completed, skipped, done: completed + skipped, total: route.steps.length };
}

export function routeStatus(route: StudyRoute): RouteStatus {
  const progress = routeProgress(route);
  if (progress.completed === progress.total) return "completed";
  return route.resume_step_id ? "active" : "paused";
}

function fields(value: unknown, keys: string[]): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value)
    && Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
}
const text = (x: unknown): x is string => typeof x === "string" && !!x.trim() && x.length <= 8192;
const token = (x: unknown): x is string => text(x) && !/[\x00-\x1f\x7f]/.test(x) && new TextEncoder().encode(x).length <= 512;
const integer = (x: unknown): x is number => typeof x === "number" && Number.isSafeInteger(x);
const hash = (x: unknown): x is string => typeof x === "string" && /^sha256:[a-f0-9]{64}$/.test(x);
function physical(id: unknown, digest: unknown) {
  return hash(digest) && id === `mathscape:artifact/sha256/${digest.slice(7)}`;
}
export function validPin(pin: unknown): pin is ReadingPin {
  const source = ["kind", "object_id", "revision"];
  if (fields(pin, source) || fields(pin, [...source, "span_revision"])) {
    return pin.kind === "source" && token(pin.object_id) && pin.object_id.startsWith("mathscape:")
      && hash(pin.revision) && (pin.span_revision === undefined || hash(pin.span_revision));
  }
  const keys = ["kind", "artifact_id", "content_hash"];
  if (fields(pin, [...keys, "first", "last"])) {
    return pin.kind === "pdf" && physical(pin.artifact_id, pin.content_hash)
      && integer(pin.first) && integer(pin.last) && pin.first > 0 && pin.first <= pin.last && pin.last <= 0xffffffff;
  }
  return fields(pin, [...keys, "start", "end"]) && pin.kind === "markdown" && physical(pin.artifact_id, pin.content_hash)
    && integer(pin.start) && integer(pin.end) && pin.start >= 0 && pin.start < pin.end;
}
function shape(x: unknown, required: string[], optional: string[]): x is Record<string, unknown> {
  if (!x || typeof x !== "object" || Array.isArray(x)) return false;
  return fields(x, [...required, ...optional.filter(key => Object.hasOwn(x, key))]);
}
function reading(x: unknown): x is StudyReading {
  return shape(x, ["label", "pin"], ["gap_reason"]) && text(x.label)
    && (x.pin === null ? x.gap_reason === undefined || text(x.gap_reason) : validPin(x.pin) && x.gap_reason === undefined);
}
function step(x: unknown): x is SuggestedStep {
  return shape(x, ["action", "readings"], ["criterion", "minutes"]) && text(x.action) && Array.isArray(x.readings)
    && (x.criterion === undefined || text(x.criterion))
    && (x.minutes === undefined || (integer(x.minutes) && x.minutes > 0 && x.minutes <= 1440))
    && x.readings.length > 0 && x.readings.length <= 64 && x.readings.every(reading);
}
export function routeOffer(message: string): { prose: string; offer: RouteOffer } | null {
  const match = /(?:^|\n)```mathscape-route-v1\r?\n([^`]+)\r?\n```\s*$/.exec(message);
  if (!match || match[1].length > 65536) return null;
  try {
    const data: unknown = JSON.parse(match[1]);
    if (!fields(data, ["goal", "steps"]) || !text(data.goal) || !Array.isArray(data.steps)
        || data.steps.length < 1 || data.steps.length > 8 || !data.steps.every(step)) return null;
    return { prose: message.slice(0, match.index).trimEnd(), offer: { goal: data.goal, steps: data.steps } };
  } catch { return null; }
}
export function newStep(step: SuggestedStep = { action: "", readings: [] }): StudyStep {
  return { ...structuredClone(step), id: crypto.randomUUID(), last_attempt: "", skipped: false, completed: false };
}
export function newRoute(inquiryId: string, offer: RouteOffer): StudyRoute {
  return { id: crypto.randomUUID(), revision: 0, inquiry_id: inquiryId, goal: offer.goal,
    steps: offer.steps.map(newStep), resume_step_id: null };
}
export function changeStep(route: StudyRoute, id: string, action: "skip" | "remove" | "up" | "down"): void {
  const index = route.steps.findIndex(step => step.id === id);
  if (index < 0) return;
  const current = route.steps[index];
  if (action === "up" || action === "down") {
    const to = index + (action === "up" ? -1 : 1);
    if (route.steps[to]) [route.steps[index], route.steps[to]] = [route.steps[to], current];
    return;
  }
  if (action === "remove") route.steps.splice(index, 1);
  else {
    current.skipped = !current.skipped;
    if (current.skipped) current.completed = false;
  }
  if (route.resume_step_id === id) route.resume_step_id = null;
}

export function toggleStepCompleted(route: StudyRoute, id: string): void {
  const step = route.steps.find(item => item.id === id);
  if (!step || step.skipped) return;
  step.completed = !step.completed;
  if (step.completed && route.resume_step_id === id) {
    route.resume_step_id = route.steps.find(item => !item.skipped && !item.completed)?.id ?? null;
  } else if (!step.completed && !route.resume_step_id) {
    route.resume_step_id = id;
  }
}
