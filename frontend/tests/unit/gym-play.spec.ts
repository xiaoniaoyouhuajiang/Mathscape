import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_LOCALE, hasMessage, setLocale } from "../../src/i18n";
import { zhCN } from "../../src/i18n/zh-CN";
import { assertReaderSafePayload, findSpoilerKeyPath } from "../../src/sandbox/gym/contract";
import { GymPlayController, type PlayMemory } from "../../src/sandbox/gym/controller";
import { figureRows, linearForm, visibleTarget } from "../../src/sandbox/gym/figures";
import {
  GYM_PERSISTENT_PLAY_ENABLED,
  GymHostError,
  createTauriGymPlayHost,
  guardGymPlayHost,
  toGymHostError,
  type GymPlayHost,
} from "../../src/sandbox/gym/ipc";
import { MockGymPlayHost } from "../../src/sandbox/gym/mock-host";
import { loadPreviewPacks, type PreviewPack } from "../../src/sandbox/gym/mock-packs";
import { normalizeRationalInput } from "../../src/sandbox/gym/rational";
import { ReviewScript, isRenderOp } from "../../src/sandbox/gym/review-model";
import { evaluateReveal, unlockSpecsFromWire, validateUnlockGraph } from "../../src/sandbox/gym/unlock";
import { DOMAIN_TASKS, type GymPlayView, type GymRevealRequest, type VisibleBlock } from "../../src/sandbox/gym/types";

let packs: PreviewPack[];
let host: MockGymPlayHost;
let sequence = 0;
const rid = () => `req-${(sequence += 1)}`;

beforeEach(async () => {
  packs = await loadPreviewPacks();
  host = new MockGymPlayHost(packs);
});
afterEach(() => setLocale(DEFAULT_LOCALE));

const open = (handle: string) => host.openPlay({ packet_handle: handle, request_id: rid() });
const fresh = (view: GymPlayView) => host.playGet({ play_id: view.play_id });
async function submit(view: GymPlayView, item_id: string, prediction: string) {
  const { rev } = await fresh(view);
  return host.submitAnswer({ play_id: view.play_id, item_id, prediction, expected_rev: rev, request_id: rid() });
}
async function reveal(view: GymPlayView, request: Partial<GymRevealRequest> & Pick<GymRevealRequest, "kind">) {
  const { rev } = await fresh(view);
  return host.reveal({ play_id: view.play_id, expected_rev: rev, request_id: rid(), confirm_early: false, ...request });
}

describe("gym contract guard with a real play view", () => {
  it("lets the frozen progress flag through and still rejects an answer value", () => {
    expect(findSpoilerKeyPath({ state: { answer: "unanswered" } })).toBeNull();
    expect(findSpoilerKeyPath({ state: { answer: "submitted" } })).toBeNull();
    expect(findSpoilerKeyPath({ state: { answer: "recoverable" } })).toBe("$.state.answer");
    expect(findSpoilerKeyPath({ answer: { value: "submitted" } })).toBe("$.answer");
  });
});

describe("gym preview host", () => {
  it("lists nine neutral packs that cover all six domains, page by page", async () => {
    const all = await host.listPlayable({});
    expect(all.packs).toHaveLength(9);
    expect(new Set(all.packs.map((pack) => pack.domain_task))).toEqual(new Set(DOMAIN_TASKS));
    expect(all.packs.every((pack) => !pack.prior_exposed)).toBe(true);
    const first = await host.listPlayable({ limit: 4 });
    expect(first.packs).toHaveLength(4);
    const second = await host.listPlayable({ limit: 40, cursor: first.next_cursor });
    expect([...first.packs, ...second.packs]).toEqual(all.packs);
    expect(second.next_cursor).toBeUndefined();
    await expect(host.listPlayable({ limit: 41 })).rejects.toMatchObject({ code: "invalid_request" });
  });

  it("never puts Teacher text into a view before it is unlocked", async () => {
    for (const pack of packs) {
      const view = await open(pack.handle);
      const text = JSON.stringify(view);
      expect(() => assertReaderSafePayload(view)).not.toThrow();
      expect(view.revealed_blocks).toEqual([]);
      const { review } = pack.teacher;
      for (const hints of Object.values(review.item_hints)) {
        for (const hint of hints) expect(text).not.toContain(JSON.stringify(hint).slice(1, -1));
      }
      for (const stage of review.stages) expect(text).not.toContain(JSON.stringify(stage.text).slice(1, -1));
      for (const key of ["generator_ref", "certificate", "fact_id", "seed", "packet_id", pack.reader.packet_id]) {
        expect(text).not.toContain(key);
      }
    }
  });

  it("opens only the answered problem's feedback and names no sibling in it", async () => {
    const view = await open("preview-1");
    expect(await reveal(view, { kind: "single_item_feedback", item_id: "item_1" })).toMatchObject({
      outcome: "locked",
      missing_submitted: ["item_1"],
    });
    const response = await submit(view, "item_1", "recoverable");
    expect(response).toMatchObject({
      rev: 1,
      verification: "verified_independent",
      independent_judge: { prediction_verdict: "correct" },
    });
    const feedback = await reveal(view, { kind: "single_item_feedback", item_id: "item_1" });
    expect(feedback.outcome).toBe("revealed");
    expect(JSON.stringify(feedback.outcome === "revealed" && feedback.block)).not.toContain("item_2");
    // Not available early even with a confirmation.
    expect(await reveal(view, { kind: "single_item_feedback", item_id: "item_2", confirm_early: true })).toMatchObject({
      outcome: "locked",
    });
    expect((await fresh(view)).prior_exposure).toEqual([]);
  });

  it("defers the verdict when feedback would give a sibling away", async () => {
    const [pack] = structuredClone(packs) as PreviewPack[];
    const deps = pack.reader.unlock_dependencies.map((dep) =>
      dep.kind === "single_item_feedback" ? { ...dep, affected_item_ids: ["item_1", "item_2"] } : dep,
    );
    host = new MockGymPlayHost([{ ...pack, reader: { ...pack.reader, unlock_dependencies: deps } }]);
    const view = await open(pack.handle);
    const first = await submit(view, "item_1", "recoverable");
    expect(first.verification).toBe("deferred_until_group_ready");
    expect(first.independent_judge).toBeUndefined();
    expect((await fresh(view)).items[0].state.verification).toBe("pending");
    await submit(view, "item_2", "recoverable");
    expect((await fresh(view)).items.map((item) => item.state.verification)).toEqual(["verified", "verified"]);
  });

  it("unlocks hints one by one and asks before the exposing one", async () => {
    const view = await open("preview-1");
    expect(await reveal(view, { kind: "hint", item_id: "item_1", level: 2 })).toMatchObject({
      outcome: "locked",
      missing_blocks: ["item_hint:item_1:2"],
    });
    for (let level = 0; level < 4; level += 1) {
      expect((await reveal(view, { kind: "hint", item_id: "item_1", level })).outcome).toBe("revealed");
    }
    let current = await fresh(view);
    expect(current.prior_exposure).toEqual([]);
    expect(current.items[0].state.hint_max).toBe(3);
    expect(await reveal(view, { kind: "hint", item_id: "item_1", level: 4 })).toMatchObject({
      outcome: "needs_confirmation",
      rev: current.rev,
      affected_item_ids: ["item_1"],
      unsubmitted_items: ["item_1"],
    });
    expect((await fresh(view)).prior_exposure).toEqual([]);
    await reveal(view, { kind: "hint", item_id: "item_1", level: 4, confirm_early: true });
    current = await fresh(view);
    expect(current.prior_exposure).toEqual([{ item_id: "item_1", kind: "early_reveal" }]);
    // Seeing it is not answering it.
    expect(current.items[0].state.answer).toBe("unanswered");
  });

  it("opens the review without marks once every problem is answered", async () => {
    const view = await open("preview-9");
    for (const id of ["item_1", "item_2", "item_3"]) await submit(view, id, "ambiguous");
    for (let level = 1; level <= 5; level += 1) {
      expect((await reveal(view, { kind: "review_stage", level })).outcome).toBe("revealed");
    }
    const done = await fresh(view);
    expect(done.prior_exposure).toEqual([]);
    expect(done.items.every((item) => item.state.review_max === 5)).toBe(true);
  });

  it("names unanswered problems before an early review, and keeps the marks across finish and redo", async () => {
    const view = await open("preview-9");
    await submit(view, "item_2", "ambiguous");
    expect(await reveal(view, { kind: "review_stage", level: 1 })).toMatchObject({
      outcome: "needs_confirmation",
      affected_item_ids: ["item_1", "item_2", "item_3"],
      unsubmitted_items: ["item_1", "item_3"],
    });
    await reveal(view, { kind: "review_stage", level: 1, confirm_early: true });
    await submit(view, "item_1", "recoverable");
    const { rev } = await fresh(view);
    await host.closePlay({ play_id: view.play_id, expected_rev: rev, request_id: rid() });
    await expect(submit(view, "item_3", "recoverable")).rejects.toMatchObject({ code: "conflict" });

    const again = await open("preview-9");
    expect(again.play_id).not.toBe(view.play_id);
    expect(again.revealed_blocks).toEqual([]);
    expect(again.prior_exposure).toEqual([
      { item_id: "item_1", kind: "early_reveal" },
      { item_id: "item_3", kind: "early_reveal" },
      { item_id: "item_2", kind: "unknown" },
    ]);
    expect((await host.listPlayable({})).packs.at(-1)?.prior_exposed).toBe(true);
  });

  it("marks the same problem in another pack", async () => {
    const view = await open("preview-7");
    await reveal(view, { kind: "review_stage", level: 1, confirm_early: true });
    const other = await open("preview-8");
    expect(other.prior_exposure).toEqual([{ item_id: "item_1", kind: "cross_pack_propagated" }]);
  });

  it("counts successful changes in rev, rejects stale ones and replays a repeated request", async () => {
    const view = await open("preview-2");
    const request = { play_id: view.play_id, item_id: "item_1", prediction: "32", expected_rev: 0, request_id: rid() };
    const first = await host.submitAnswer(request);
    expect(await host.submitAnswer(request)).toEqual(first);
    expect((await fresh(view)).rev).toBe(1);
    await expect(host.submitAnswer({ ...request, prediction: "33" })).rejects.toMatchObject({ code: "conflict" });
    await expect(host.submitAnswer({ ...request, request_id: rid() })).rejects.toMatchObject({
      code: "stale_view",
      retryable: true,
    });
    await expect(submit(view, "item_2", "2/4")).rejects.toMatchObject({ code: "invalid_request" });
    await expect(submit(view, "item_2", "  ")).rejects.toMatchObject({ code: "invalid_request" });
    expect((await submit(view, "item_2", "1020")).independent_judge?.prediction_verdict).toBe("correct");
  });

  it("saves a free-form judgement without claiming a verdict", async () => {
    const view = await open("preview-1");
    const response = await submit(view, "item_1", "depends on b");
    expect(response.verification).toBe("saved_offline_unverified");
    expect(response.independent_judge).toBeUndefined();
  });
});

describe("gym unlock graph", () => {
  const spec = { kind: "hint", requires_submitted: [], reveals: ["a"], requires_blocks: [], marks_exposed: false } as const;
  it("fails closed on broken graphs", () => {
    expect(() => validateUnlockGraph(["a"], [])).toThrow();
    expect(() => validateUnlockGraph(["a"], [{ ...spec, block_id: "x", reveals: [] }])).toThrow();
    expect(() => validateUnlockGraph(["a"], [{ ...spec, block_id: "x", reveals: ["b"] }])).toThrow();
    expect(() => validateUnlockGraph(["a"], [{ ...spec, block_id: "x", requires_blocks: ["y"] }])).toThrow();
    expect(() =>
      validateUnlockGraph(["a"], [
        { ...spec, block_id: "x", requires_blocks: ["y"] },
        { ...spec, block_id: "y", requires_blocks: ["x"] },
      ]),
    ).toThrow(/cycle/);
  });

  it("asks before a plain hint that also touches an unanswered sibling", () => {
    const block = { ...spec, block_id: "x", reveals: ["a", "b"] };
    expect(evaluateReveal(block, new Set(["a"]), new Set(), false)).toEqual({
      decision: "needs_early_confirmation",
      unsubmitted_items: ["b"],
    });
    expect(evaluateReveal(block, new Set(["a", "b"]), new Set(), false).decision).toBe("allowed");
  });

  it("derives 0-based hints and 1-based stages from the wire ids", () => {
    const specs = unlockSpecsFromWire(packs[0].reader.unlock_dependencies);
    expect(specs.find((entry) => entry.block_id === "item_hint:item_1:5")).toMatchObject({
      level: 4,
      requires_blocks: ["item_hint:item_1:4"],
      marks_exposed: true,
    });
    expect(specs.find((entry) => entry.block_id === "stage_1")).toMatchObject({ level: 1, requires_blocks: [] });
  });
});

describe("gym host boundary", () => {
  it("blocks a spoiler from any host and hides raw errors", async () => {
    const leaky = {
      preview: false,
      playGet: async () => ({ certificate: {} }),
      listPlayable: async () => Promise.reject(new Error("/Users/x/store.sqlite is locked")),
      openPlay: async () => Promise.reject({ code: "forbidden", retryable: false }),
    } as unknown as GymPlayHost;
    const guarded = guardGymPlayHost(leaky);
    await expect(guarded.playGet({ play_id: "p" })).rejects.toMatchObject({ code: "internal", retryable: false });
    await expect(guarded.listPlayable({})).rejects.toMatchObject({ code: "internal", message: "internal" });
    await expect(guarded.openPlay({ packet_handle: "p", request_id: "r" })).rejects.toMatchObject({ code: "forbidden" });
    expect(toGymHostError({ code: "made_up" }).code).toBe("internal");
  });

  it("keeps the persistent host off and maps it to the six commands", async () => {
    expect(GYM_PERSISTENT_PLAY_ENABLED).toBe(false);
    const call = vi.fn(async () => ({}));
    const tauri = createTauriGymPlayHost(call);
    await tauri.listPlayable({});
    await tauri.openPlay({ packet_handle: "h", request_id: "r" });
    await tauri.playGet({ play_id: "p" });
    await tauri.submitAnswer({ play_id: "p", item_id: "i", expected_rev: 0, request_id: "r" });
    await tauri.reveal({ play_id: "p", expected_rev: 0, request_id: "r", kind: "hint", confirm_early: false });
    await tauri.closePlay({ play_id: "p", expected_rev: 0, request_id: "r" });
    expect(call.mock.calls.map((args) => (args as unknown[])[0])).toEqual([
      "gym_list_playable",
      "gym_open_play",
      "gym_play_get",
      "gym_submit_answer",
      "gym_reveal",
      "gym_close_play",
    ]);
  });
});

describe("gym play controller", () => {
  const start = async (memory?: PlayMemory, target = host as GymPlayHost) => {
    const controller = new GymPlayController(target, memory, rid);
    await controller.start({ packetHandle: "preview-1" });
    return controller;
  };

  it("sends one request for a double click and follows rev", async () => {
    const spy = vi.spyOn(host, "submitAnswer");
    const controller = await start();
    const results = await Promise.all([
      controller.submit("item_1", "recoverable"),
      controller.submit("item_1", "recoverable"),
    ]);
    expect(results).toEqual([true, false]);
    expect(spy).toHaveBeenCalledTimes(1);
    expect(controller.state.view?.rev).toBe(1);
    await controller.submit("item_2", "ambiguous");
    expect(controller.state.view?.rev).toBe(2);
    expect(controller.state.outcomes.item_2.judge?.prediction_verdict).toBe("correct");
  });

  it("confirms an early look in two steps and can back out of it", async () => {
    const spy = vi.spyOn(host, "reveal");
    const controller = await start();
    await controller.reveal({ kind: "review_stage", level: 1 });
    expect(controller.state.confirm).toMatchObject({ affected: ["item_1", "item_2"], unsubmitted: ["item_1", "item_2"] });
    controller.cancelEarly();
    expect(controller.state.confirm).toBeNull();
    expect(controller.state.view?.prior_exposure).toEqual([]);
    await controller.reveal({ kind: "review_stage", level: 1 });
    await controller.confirmEarly();
    expect(spy.mock.calls.map(([request]) => request.confirm_early)).toEqual([false, false, true]);
    expect(controller.state.opened).toBe("stage_1");
    expect(controller.state.view?.prior_exposure).toHaveLength(2);
  });

  it("reloads on a stale view and does not repeat the action by itself", async () => {
    const controller = await start();
    const { play_id } = controller.state.view!;
    await controller.reveal({ kind: "review_stage", level: 1 });
    await host.submitAnswer({ play_id, item_id: "item_2", prediction: "ambiguous", expected_rev: 0, request_id: rid() });
    await controller.confirmEarly();
    expect(controller.state.notice).toEqual({ kind: "stale" });
    expect(controller.state.confirm).toBeNull();
    expect(controller.state.view?.rev).toBe(1);
    expect(controller.state.view?.revealed_blocks).toEqual([]);
    await controller.reveal({ kind: "review_stage", level: 1 });
    expect(controller.state.confirm?.unsubmitted).toEqual(["item_1"]);
  });

  it("retries a lost response with the same request id, so it is saved once", async () => {
    const ids: string[] = [];
    const original = host.submitAnswer.bind(host);
    vi.spyOn(host, "submitAnswer").mockImplementation(async (request) => {
      ids.push(request.request_id);
      const response = await original(request);
      if (ids.length === 1) throw new Error("connection dropped");
      return response;
    });
    const controller = await start();
    expect(await controller.submit("item_1", "recoverable")).toBe(false);
    expect(controller.state.notice).toEqual({ kind: "error", code: "internal" });
    expect(await controller.submit("item_1", "recoverable")).toBe(true);
    expect(ids[0]).toBe(ids[1]);
    expect(controller.state.view?.rev).toBe(1);
  });

  it("drops responses that arrive after dispose or after another pack was opened", async () => {
    let release!: () => void;
    const gate = new Promise<void>((done) => (release = done));
    const original = host.openPlay.bind(host);
    vi.spyOn(host, "openPlay").mockImplementation(async (request) => {
      if (request.packet_handle === "preview-3") await gate;
      return original(request);
    });
    const memory: PlayMemory = new Map();
    const controller = await start(memory);
    const seen: string[] = [];
    controller.subscribe((state) => seen.push(state.view?.packet_handle ?? state.phase));
    const late = controller.openPack("preview-3");
    await controller.openPack("preview-4");
    release();
    await late;
    expect(controller.state.view?.packet_handle).toBe("preview-4");
    expect(seen).not.toContain("preview-3");

    const pending = controller.submit("item_1", "contractive");
    controller.dispose();
    const before = seen.length;
    const state = controller.state;
    await pending;
    expect(seen).toHaveLength(before);
    expect(controller.state).toBe(state);
  });

  it("resumes an open play after the overlay closes, and starts anew once finished", async () => {
    const memory: PlayMemory = new Map();
    const first = await start(memory);
    await first.submit("item_1", "recoverable");
    const id = first.state.view!.play_id;
    first.dispose();
    const second = await start(memory);
    expect(second.state.view).toMatchObject({ play_id: id, rev: 1 });
    await second.finish();
    expect(second.state.view?.closed_ms).toBeTypeOf("number");
    expect(await second.submit("item_2", "ambiguous")).toBe(false);
    await second.redo();
    expect(second.state.view?.play_id).not.toBe(id);
  });

  it("falls back to the list when a play id is unknown", async () => {
    const controller = new GymPlayController(host, new Map(), rid);
    await controller.start({ playId: "gone" });
    expect(controller.state.phase).toBe("list");
    expect(controller.state.packs).toHaveLength(9);
  });

  it("keeps a closed error when the host refuses", async () => {
    vi.spyOn(host, "openPlay").mockRejectedValue(new GymHostError("forbidden"));
    const controller = await start();
    expect(controller.state).toMatchObject({ phase: "list", notice: { kind: "error", code: "forbidden" } });
  });
});

describe("gym review script", () => {
  async function reviewed(handle: string): Promise<GymPlayView> {
    const view = await open(handle);
    for (let level = 1; level <= 5; level += 1) await reveal(view, { kind: "review_stage", level, confirm_early: true });
    return fresh(view);
  }

  it("replays all nine packs with known keys, existing facts and five stages", async () => {
    for (const pack of packs) {
      const view = await reviewed(pack.handle);
      const script = new ReviewScript(view);
      expect(script.stages.map((stage) => stage.block.level)).toEqual([1, 2, 3, 4, 5]);
      script.stages.forEach((stage, index) => {
        expect(stage.ops).toHaveLength(stage.block.ops.length);
        expect(stage.ops.length).toBeGreaterThan(1);
        for (const op of stage.ops) {
          const line = script.describe(op);
          expect(line).not.toBe(zhCN["gym.op.missing"]);
          expect(line).not.toMatch(/item_\d|gym\.|public\./);
          if (op.op === "annotate") expect(hasMessage(op.text_key), op.text_key).toBe(true);
        }
        expect(script.prose(stage.block)).not.toMatch(/item_\d/);
        if (stage.block.level === 1 || stage.block.level === 3) {
          // No raw field name such as "c" or "edges" after "only changed".
          expect(script.prose(stage.block)).not.toMatch(/动了 [A-Za-z]/);
        }
        expect(script.stateAt(index, stage.ops.length - 1)).toEqual(script.stateAt(index, 999));
      });
      const contrast = script.stateAt(2, 999);
      expect(contrast.comparisons).toHaveLength(pack.reader.items.length - 1);
      for (const { rows } of contrast.comparisons) {
        expect(rows).toHaveLength(1);
        expect(rows[0].left).not.toBe(rows[0].right);
      }
    }
  });

  it("highlights exactly the rows that differ", async () => {
    const script = new ReviewScript(await reviewed("preview-5"));
    expect(script.stateAt(2, 999).highlights).toEqual(["item_1.public.edges.2", "item_2.public.edges.2"]);
    const figure = figureRows((await open("preview-5")).items[0]);
    expect(figure.some((row) => row.target === "item_1.public.edges.2")).toBe(true);
  });

  it("points every highlight and substitution at something the figure shows", async () => {
    for (const pack of packs) {
      const view = await reviewed(pack.handle);
      const onScreen = new Set(
        view.items.flatMap((item) => [
          item.item_id,
          ...figureRows(item).flatMap((row) => [row.target, ...row.cells.map((cell) => cell.target)]),
        ]),
      );
      const script = new ReviewScript(view);
      for (let index = 0; index < 5; index += 1) {
        const state = script.stateAt(index, 999);
        for (const target of [...state.highlights, ...state.substitutions.keys()]) expect(onScreen, target).toContain(target);
      }
    }
    expect(visibleTarget("a.public.c.2", new Set(["a", "a.public.c"]))).toBe("a.public.c");
  });

  it("steps back to exactly the earlier picture", async () => {
    const script = new ReviewScript(await reviewed("preview-1"));
    const before = script.stateAt(1, 3);
    const later = script.stateAt(1, 6);
    expect(later.notes.length).toBeGreaterThan(before.notes.length);
    expect(script.stateAt(1, 3)).toEqual(before);
    expect(script.stateAt(1, 999).substitutions.get("item_1.result")).toBe("11");
  });

  it("drops unknown ops, foreign i18n keys and values without a verified fact", async () => {
    for (const op of [
      { op: "html", html: "<img>" },
      { op: "eval", code: "1+1" },
      { op: "highlight" },
      { op: "compare", left_item_id: "a", right_item_id: "b", fact_ids: [1] },
      null,
      "highlight",
    ]) {
      expect(isRenderOp(op)).toBe(false);
    }
    const block = {
      block_id: "stage_1",
      kind: "review_stage",
      level: 1,
      affected_item_ids: ["item_1"],
      ops: [
        { op: "html", html: "<script>" },
        { op: "advance", stage_index: 1, label_key: "error.unknown" },
        { op: "substitute", target_id: "item_1.result", fact_id: "nope", format_key: "gym.format.value" },
        { op: "annotate", target_id: "item_1", fact_id: "f", text_key: "settings.title", verified_text: "<b>1</b>" },
      ],
    } as unknown as VisibleBlock;
    const script = new ReviewScript({ ...(await open("preview-1")), revealed_blocks: [block] });
    expect(script.stages[0].ops).toHaveLength(3);
    expect(script.describe(script.stages[0].ops[0])).toBe(zhCN["gym.review.stageN"].replace("{stage}", "1"));
    const state = script.stateAt(0, 99);
    expect(state.substitutions.size).toBe(0);
    expect(state.notes).toEqual([{ target: "item_1", label: zhCN["gym.fact.other"], value: "<b>1</b>" }]);
  });
});

describe("gym learner wording and figures", () => {
  it("keeps stage-4 terms out of every label a learner can see before stage 4", () => {
    const wire = readFileSync(resolve(__dirname, "../../../crates/mathscape-gym/src/wire.rs"), "utf8");
    const list = /FORBIDDEN_BEFORE_STAGE_4_TOKENS: &\[&str\] = &\[([\s\S]*?)\];/.exec(wire)![1];
    const tokens = [...list.matchAll(/"([^"]+)"/g)].map((match) => match[1]);
    expect(tokens.length).toBeGreaterThan(20);
    for (const [key, text] of Object.entries(zhCN)) {
      if (!key.startsWith("gym.")) continue;
      for (const token of tokens) expect(text.includes(token), `${key}: ${token}`).toBe(false);
    }
  });

  it("renders every public problem without an answer in it", async () => {
    for (const pack of packs) {
      for (const item of (await open(pack.handle)).items) {
        const rows = figureRows(item);
        expect(rows.length).toBeGreaterThan(1);
        const cells = rows.flatMap((row) => row.cells);
        expect(cells.every((cell) => cell.text !== "" && !cell.text.includes("undefined"))).toBe(true);
        const unknown = cells.filter((cell) => cell.target === `${item.item_id}.result`);
        expect(unknown.every((cell) => cell.text === "?")).toBe(true);
      }
    }
    expect(linearForm(["1", "-1", "0", "3/2", "-2"])).toBe("a − b + (3/2)d − 2e");
    expect(linearForm(["0", "-1"])).toBe("−b");
    expect(linearForm(["0"])).toBe("0");
  });

  it("normalizes learner numbers without losing precision", () => {
    expect(normalizeRationalInput(" 2/4 ")).toBe("1/2");
    expect(normalizeRationalInput("−7 / 3")).toBe("-7/3");
    expect(normalizeRationalInput("１０２０")).toBe("1020");
    expect(normalizeRationalInput("-0")).toBe("0");
    expect(normalizeRationalInput("6/3")).toBe("2");
    expect(normalizeRationalInput("99999999999999999999/2")).toBe("99999999999999999999/2");
    for (const bad of ["", "1.5", "1/0", "x", "1/2/3", "1/-2", "1e3"]) expect(normalizeRationalInput(bad)).toBeNull();
  });
});
