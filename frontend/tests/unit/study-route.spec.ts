import { describe, expect, it } from "vitest";
import { changeStep, newRoute, routeOffer, validPin } from "../../src/inquiry/study-route";

const gap = { label: "exercise", pin: null };
const offer = { goal: "Projection", steps: ["derive", "compute", "explain"].map(action => ({ action, readings: [gap, gap] })) };
const block = (data: unknown) => "Before\n\n```mathscape-route-v1\n" + JSON.stringify(data) + "\n```";

describe("learner route", () => {
  it("requires an explicit final offer; rejects injected ownership, guesses and trailing instructions", () => {
    expect(routeOffer(block(offer))).toEqual({ prose: "Before", offer });
    expect(routeOffer(block(offer).replaceAll("\n", "\r\n"))?.offer).toEqual(offer);
    for (const text of ["1. Compute\n2. Explain", JSON.stringify(offer), block(offer) + "\nmore", block({ ...offer, inquiry_id: "q" }),
      block({ ...offer, steps: [{ ...offer.steps[0], skipped: true }] }), block({ ...offer, steps: [] }), block({ goal: "x", steps: [{ action: "a", readings: [] }] })]) {
      expect(routeOffer(text)).toBeNull();
    }
  });
  it("keeps the attempt with the step; restoring or deleting never guesses a resume point", () => {
    const path = newRoute("q", offer);
    const step = path.steps[1];
    step.last_attempt = "sign";
    path.resume_step_id = step.id;
    changeStep(path, step.id, "down");
    expect(path.steps[2]).toBe(step);
    expect(path.resume_step_id).toBe(step.id);
    changeStep(path, step.id, "skip");
    changeStep(path, step.id, "skip");
    expect(path.resume_step_id).toBeNull();
    expect(step.last_attempt).toBe("sign");
    path.resume_step_id = step.id;
    changeStep(path, step.id, "remove");
    expect(path.resume_step_id).toBeNull();
    expect(offer.steps).toHaveLength(3);
  });
  it("uses nonempty half-open byte ranges and inclusive one-based pages", () => {
    const base = { artifact_id: "mathscape:artifact/sha256/" + "a".repeat(64), content_hash: "sha256:" + "a".repeat(64) };
    expect(validPin({ ...base, kind: "markdown", start: 0, end: 3 })).toBe(true);
    expect(validPin({ ...base, kind: "markdown", start: 3, end: 3 })).toBe(false);
    expect(validPin({ ...base, kind: "pdf", first: 0, last: 1 })).toBe(false);
    expect(validPin({ ...base, kind: "pdf", first: 1, last: 1 })).toBe(true);
  });
});

it("keeps optional completion criteria, estimates and explicit gap reasons out of legacy offers", () => {
  const current = { goal: "Projection", steps: [{ action: "Draw", criterion: "Two perpendicular components", minutes: 8,
    readings: [{ label: "Exercise", pin: null, gap_reason: "Unregistered" }] }] };
  expect(routeOffer(block(current))?.offer).toEqual(current);
  expect(routeOffer(block(offer))?.offer).toEqual(offer);
  current.steps[0].minutes = -2;
  expect(routeOffer(block(current))).toBeNull();
});
