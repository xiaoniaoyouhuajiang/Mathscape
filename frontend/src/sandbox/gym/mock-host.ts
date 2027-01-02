/**
 * In-memory `GymPlayHost` for 2A development, unit tests and Playwright. Not a store:
 * everything is gone when the window reloads.
 *
 * It keeps the same contract the desktop host will: Reader and Teacher data stay apart, locked
 * content is never part of a response, exposures are appended before content is returned, and
 * `rev` counts successful changes only.
 */
import { t } from "../../i18n";
import { assertReaderSafePayload, canonicalJsonStringify, isValidExactRationalString } from "./contract";
import { domainSlug } from "./domains";
import { GymHostError, type GymPlayHost } from "./ipc";
import type { PreviewPack, TeacherFact } from "./mock-packs";
import {
  evaluateReveal,
  unlockSpecsFromWire,
  validateUnlockGraph,
  type ExposureEvent,
  type RevealDecision,
  type UnlockBlockSpec,
} from "./unlock";
import type {
  AnswerSpecView,
  GymClosePlayRequest,
  GymClosePlayResponse,
  GymListPlayableRequest,
  GymListPlayableResponse,
  GymOpenPlayRequest,
  GymPlayGetRequest,
  GymPlayView,
  GymRevealRequest,
  GymRevealResponse,
  GymSubmitAnswerRequest,
  GymSubmitAnswerResponse,
  ItemId,
  ItemVerificationState,
  LearnerJudgeProjection,
  PacketHandle,
  PlayControl,
  PlayControlState,
  PlayId,
  PriorExposureSummary,
  ReaderItem,
  RenderOp,
  SubmitInkRef,
  VisibleBlock,
} from "./types";

interface LoadedPack extends PreviewPack {
  readonly title: string;
  readonly itemIds: readonly ItemId[];
  readonly specs: readonly UnlockBlockSpec[];
  /** Canonical public problem per item: the key exposures propagate along across packs. */
  readonly problemKeys: ReadonlyMap<ItemId, string>;
}

interface Submission {
  readonly prediction?: string;
  readonly ink_ref?: SubmitInkRef;
}

interface Play {
  readonly id: PlayId;
  readonly pack: LoadedPack;
  rev: number;
  closedMs?: number;
  /** Every submission is kept; a revision never replaces the first attempt. */
  readonly submissions: Map<ItemId, Submission[]>;
  readonly revealed: string[];
}

interface ExposureRecord extends ExposureEvent {
  readonly packet_handle: PacketHandle;
}

/** Facts that carry internal codes with no meaning for a learner. */
const HIDDEN_FACTS = new Set(["skin", "goal"]);
const factName = (fact: TeacherFact): string => fact.fact_id.slice(fact.fact_id.indexOf(".") + 1);

export class MockGymPlayHost implements GymPlayHost {
  readonly preview = true;
  private readonly packs: readonly LoadedPack[];
  private readonly plays = new Map<PlayId, Play>();
  private readonly exposures: ExposureRecord[] = [];
  private readonly receipts = new Map<string, { digest: string; response: unknown }>();

  constructor(packs: readonly PreviewPack[]) {
    const perDomain = new Map<string, number>();
    this.packs = packs.map((pack) => {
      assertReaderSafePayload(pack.reader);
      const slug = domainSlug(pack.reader.domain_task);
      const index = (perDomain.get(slug) ?? 0) + 1;
      perDomain.set(slug, index);
      const itemIds = pack.reader.items.map((item) => item.item_id);
      const specs = unlockSpecsFromWire(pack.reader.unlock_dependencies);
      validateUnlockGraph(itemIds, specs);
      return {
        ...pack,
        title: t("gym.pack.title", { domain: t(`gym.domain.${slug}`), index }),
        itemIds,
        specs,
        problemKeys: new Map(
          pack.reader.items.map((item) => [item.item_id, canonicalJsonStringify(item.public)]),
        ),
      };
    });
  }

  async listPlayable(request: GymListPlayableRequest): Promise<GymListPlayableResponse> {
    const limit = request.limit ?? 40;
    const start = request.cursor === undefined ? 0 : Number(request.cursor);
    if (!Number.isInteger(limit) || limit < 1 || limit > 40 || !Number.isInteger(start) || start < 0) {
      throw new GymHostError("invalid_request");
    }
    const end = start + limit;
    return this.safe({
      packs: this.packs.slice(start, end).map((pack) => ({
        packet_handle: pack.handle,
        title: pack.title,
        domain_task: pack.reader.domain_task,
        origin: pack.reader.origin,
        experimental: pack.reader.experimental,
        item_count: pack.itemIds.length,
        prior_exposed: this.exposures.some((entry) => entry.packet_handle === pack.handle),
        offline_playable: true,
      })),
      ...(end < this.packs.length ? { next_cursor: String(end) } : {}),
    });
  }

  async openPlay(request: GymOpenPlayRequest): Promise<GymPlayView> {
    const pack = this.packs.find((entry) => entry.handle === request.packet_handle);
    if (!pack) throw new GymHostError("not_found", false, request.request_id);
    const playId = this.once("open", request, () => {
      this.markSeenInEarlierPlays(pack);
      const play: Play = {
        id: `play-${this.plays.size + 1}`,
        pack,
        rev: 0,
        submissions: new Map(),
        revealed: [],
      };
      this.plays.set(play.id, play);
      return play.id;
    });
    return this.view(this.play(playId));
  }

  async playGet(request: GymPlayGetRequest): Promise<GymPlayView> {
    return this.view(this.play(request.play_id));
  }

  async submitAnswer(request: GymSubmitAnswerRequest): Promise<GymSubmitAnswerResponse> {
    const play = this.play(request.play_id);
    return this.safe(
      this.once("submit", request, () => {
        this.requireWritable(play, request.expected_rev, request.request_id);
        const item = play.pack.reader.items.find((entry) => entry.item_id === request.item_id);
        if (!item) throw new GymHostError("not_found", false, request.request_id);
        const prediction = request.prediction?.trim() || undefined;
        const ink_ref = request.ink_ref?.stroke_ids.length ? request.ink_ref : undefined;
        const badNumber =
          prediction !== undefined &&
          answerSpec(item).accepts_rational_value &&
          !isValidExactRationalString(prediction);
        if ((!prediction && !ink_ref) || badNumber) {
          throw new GymHostError("invalid_request", false, request.request_id);
        }
        const history = play.submissions.get(item.item_id) ?? [];
        history.push({ prediction, ink_ref });
        play.submissions.set(item.item_id, history);
        play.rev += 1;

        const independent = this.feedbackAllowed(play, item.item_id);
        const judge = independent ? this.judge(play, item) : undefined;
        return {
          play_id: play.id,
          item_id: item.item_id,
          rev: play.rev,
          saved: true,
          verification: !independent
            ? ("deferred_until_group_ready" as const)
            : judge
              ? ("verified_independent" as const)
              : ("saved_offline_unverified" as const),
          ...(judge ? { independent_judge: judge } : {}),
          controls: this.controls(play),
        };
      }),
    );
  }

  async reveal(request: GymRevealRequest): Promise<GymRevealResponse> {
    const play = this.play(request.play_id);
    const spec = play.pack.specs.find(
      (entry) =>
        entry.kind === request.kind &&
        entry.level === request.level &&
        (entry.kind === "review_stage" || ownerOf(entry) === request.item_id),
    );
    if (!spec) throw new GymHostError("not_found", false, request.request_id);
    return this.safe(
      this.once("reveal", request, (): GymRevealResponse => {
        this.requireWritable(play, request.expected_rev, request.request_id);
        const decision = this.decide(play, spec, request.confirm_early);
        if (decision.decision === "locked") {
          return {
            outcome: "locked",
            rev: play.rev,
            block_id: spec.block_id,
            missing_submitted: decision.missing_submitted,
            missing_blocks: decision.missing_blocks,
          };
        }
        if (decision.decision === "needs_early_confirmation") {
          return {
            outcome: "needs_confirmation",
            rev: play.rev,
            block_id: spec.block_id,
            affected_item_ids: spec.reveals,
            unsubmitted_items: decision.unsubmitted_items,
          };
        }
        if (!play.revealed.includes(spec.block_id)) {
          // Exposure first, content second.
          for (const event of decision.exposures) this.expose(play.pack, event);
          if (exposesAnswer(spec)) this.propagate(play.pack, spec);
          play.revealed.push(spec.block_id);
          play.rev += 1;
        }
        return {
          outcome: "revealed",
          rev: play.rev,
          block: this.block(play, spec),
          controls: this.controls(play),
        };
      }),
    );
  }

  async closePlay(request: GymClosePlayRequest): Promise<GymClosePlayResponse> {
    const play = this.play(request.play_id);
    return this.safe(
      this.once("close", request, () => {
        this.requireWritable(play, request.expected_rev, request.request_id);
        play.closedMs = Date.now();
        play.rev += 1;
        return { play_id: play.id, closed_ms: play.closedMs, rev: play.rev };
      }),
    );
  }

  /** Same key and payload returns the first response; same key with another payload is a conflict. */
  private once<T>(operation: string, request: { request_id: string }, run: () => T): T {
    const digest = canonicalJsonStringify({ operation, request });
    const known = this.receipts.get(request.request_id);
    if (known) {
      if (known.digest !== digest) throw new GymHostError("conflict", false, request.request_id);
      return known.response as T;
    }
    const response = run();
    this.receipts.set(request.request_id, { digest, response: structuredClone(response) });
    return response;
  }

  private play(id: PlayId): Play {
    const play = this.plays.get(id);
    if (!play) throw new GymHostError("not_found");
    return play;
  }

  private requireWritable(play: Play, expectedRev: number, requestId: string): void {
    if (play.closedMs !== undefined) throw new GymHostError("conflict", false, requestId);
    if (play.rev !== expectedRev) throw new GymHostError("stale_view", true, requestId);
  }

  private decide(play: Play, spec: UnlockBlockSpec, confirmEarly: boolean): RevealDecision {
    return evaluateReveal(spec, new Set(play.submissions.keys()), new Set(play.revealed), confirmEarly);
  }

  private feedbackAllowed(play: Play, itemId: ItemId): boolean {
    const spec = play.pack.specs.find(
      (entry) => entry.kind === "single_item_feedback" && ownerOf(entry) === itemId,
    );
    return spec !== undefined && this.decide(play, spec, false).decision === "allowed";
  }

  private expose(pack: LoadedPack, event: ExposureEvent): void {
    this.exposures.push({ ...event, packet_handle: pack.handle });
  }

  /** The same problem in another pack is no longer a blind attempt. */
  private propagate(from: LoadedPack, spec: UnlockBlockSpec): void {
    for (const itemId of spec.reveals) {
      const key = from.problemKeys.get(itemId);
      for (const pack of this.packs) {
        if (pack === from) continue;
        for (const [other, otherKey] of pack.problemKeys) {
          if (otherKey === key && !this.exposed(pack, other)) {
            this.expose(pack, { item_id: other, kind: "cross_pack_propagated" });
          }
        }
      }
    }
  }

  /**
   * A redo after content was unlocked normally is not a blind attempt either. The contract has
   * no kind for that case, so it is recorded as `unknown`, which never counts as unseen.
   */
  private markSeenInEarlierPlays(pack: LoadedPack): void {
    for (const play of this.plays.values()) {
      if (play.pack !== pack) continue;
      for (const spec of pack.specs) {
        if (!play.revealed.includes(spec.block_id) || !exposesAnswer(spec)) continue;
        for (const itemId of spec.reveals) {
          if (!this.exposed(pack, itemId)) this.expose(pack, { item_id: itemId, kind: "unknown" });
        }
      }
    }
  }

  private exposed(pack: LoadedPack, itemId: ItemId): boolean {
    return this.exposures.some((entry) => entry.packet_handle === pack.handle && entry.item_id === itemId);
  }

  /** Compares against the pre-checked conclusion. Undefined when that needs a live check. */
  private judge(play: Play, item: ReaderItem): LearnerJudgeProjection | undefined {
    const prediction = play.submissions.get(item.item_id)?.at(-1)?.prediction;
    const truth = play.pack.teacher.items.find((entry) => entry.item_id === item.item_id);
    if (prediction === undefined || !truth) return undefined;
    const spec = answerSpec(item);
    if (!spec.accepts_rational_value && !spec.choices.includes(prediction)) return undefined;
    const expected = spec.accepts_rational_value ? truth.conclusion.value : truth.conclusion.kind;
    return {
      status: "verified",
      prediction_verdict: prediction === expected ? "correct" : "incorrect",
      witness_verdict: "not_provided",
      scope: truth.scope,
      reason_code: null,
    };
  }

  private controls(play: Play): PlayControl[] {
    return play.pack.specs.map((spec) => {
      const decision = this.decide(play, spec, false).decision;
      const state: PlayControlState = play.revealed.includes(spec.block_id)
        ? "revealed"
        : decision === "allowed"
          ? "available"
          : decision === "locked"
            ? "locked"
            : "requires_early_confirm";
      return {
        block_id: spec.block_id,
        kind: spec.kind,
        ...(spec.kind === "review_stage" ? {} : { item_id: ownerOf(spec) }),
        ...(spec.level === undefined ? {} : { level: spec.level }),
        state,
        affected_item_ids: spec.reveals,
      };
    });
  }

  private view(play: Play): GymPlayView {
    const { pack } = play;
    const revealedSpecs = pack.specs.filter((spec) => play.revealed.includes(spec.block_id));
    const highest = (kind: string, itemId: ItemId): number | null => {
      const levels = revealedSpecs
        .filter((spec) => spec.kind === kind && spec.reveals.includes(itemId))
        .map((spec) => spec.level ?? 0);
      return levels.length > 0 ? Math.max(...levels) : null;
    };
    const verification = (item: ReaderItem): ItemVerificationState => {
      if (!play.submissions.has(item.item_id)) return "ungraded";
      if (!this.feedbackAllowed(play, item.item_id)) return "pending";
      return this.judge(play, item) ? "verified" : "ungraded";
    };
    const exposure = new Map<string, PriorExposureSummary>();
    for (const { packet_handle, item_id, kind } of this.exposures) {
      if (packet_handle === pack.handle) exposure.set(`${item_id}:${kind}`, { item_id, kind });
    }
    return this.safe({
      play_id: play.id,
      packet_handle: pack.handle,
      rev: play.rev,
      domain_task: pack.reader.domain_task,
      title: pack.title,
      experimental: pack.reader.experimental,
      items: pack.reader.items.map((item) => {
        const latest = play.submissions.get(item.item_id)?.at(-1);
        return {
          item_id: item.item_id,
          prompt_title: item.prompt_title,
          statement: item.statement,
          public: item.public,
          answer_spec: answerSpec(item),
          hint_count: item.hint_count,
          state: {
            answer: latest ? ("submitted" as const) : ("unanswered" as const),
            hint_max: highest("hint", item.item_id),
            review_max: highest("review_stage", item.item_id) ?? 0,
            verification: verification(item),
          },
          ...(latest?.prediction === undefined ? {} : { latest_prediction: latest.prediction }),
          ...(latest?.ink_ref === undefined ? {} : { latest_ink_ref: latest.ink_ref }),
        };
      }),
      revealed_blocks: revealedSpecs.map((spec) => this.block(play, spec)),
      controls: this.controls(play),
      prior_exposure: [...exposure.values()],
      ...(play.closedMs === undefined ? {} : { closed_ms: play.closedMs }),
    });
  }

  /** Only called for a block that is already recorded as revealed. */
  private block(play: Play, spec: UnlockBlockSpec): VisibleBlock {
    const { review } = play.pack.teacher;
    const base = {
      block_id: spec.block_id,
      kind: spec.kind,
      ...(spec.level === undefined ? {} : { level: spec.level }),
      affected_item_ids: spec.reveals,
    };
    if (spec.kind === "hint") {
      return { ...base, text: review.item_hints[ownerOf(spec)][spec.level ?? 0], ops: [] };
    }
    if (spec.kind === "single_item_feedback") {
      const own = review.facts.filter((fact) => fact.item_id === ownerOf(spec) && !HIDDEN_FACTS.has(factName(fact)));
      return { ...base, ops: own.map(annotateFact) };
    }
    const stage = review.stages.find((entry) => entry.stage_index === spec.level)!;
    return { ...base, title: stage.title, text: stage.text, ops: stageOps(play.pack, stage.stage_index) };
  }

  private safe<T>(payload: T): T {
    assertReaderSafePayload(payload);
    return structuredClone(payload);
  }
}

/** The item a hint or feedback block belongs to, from its `item_hint:<id>:<n>` / `item_feedback:<id>` id. */
function ownerOf(spec: UnlockBlockSpec): ItemId {
  return spec.block_id.split(":")[1] ?? spec.reveals[0];
}

function exposesAnswer(spec: UnlockBlockSpec): boolean {
  return spec.kind !== "hint" || spec.marks_exposed;
}

function answerSpec(item: ReaderItem): AnswerSpecView {
  const kind = String(item.answer_format.kind);
  const values = item.answer_format.values;
  return {
    kind,
    choices: Array.isArray(values) ? values.map(String) : [],
    accepts_rational_value: kind === "exact_rational",
    // Picking a handwriting selection needs the ink store; it arrives with feat/gym-2a-play.
    accepts_ink_submission: false,
  };
}

function annotateFact(fact: TeacherFact): RenderOp {
  return {
    op: "annotate",
    target_id: fact.item_id ?? "group",
    fact_id: fact.fact_id,
    text_key: `gym.fact.${factName(fact)}`,
    verified_text: fact.value,
  };
}

/** Public fields that differ between the items, narrowed to rows when the shapes line up. */
function changedTargets(pack: LoadedPack, fields: readonly string[]): Map<ItemId, string[]> {
  const problems = pack.reader.items.map((item) => ({
    id: item.item_id,
    data: item.public as unknown as Readonly<Record<string, unknown>>,
  }));
  const same = (values: readonly unknown[]) =>
    new Set(values.map((value) => canonicalJsonStringify(value ?? null))).size === 1;
  const suffixes = fields.flatMap((field) => {
    const values = problems.map((problem) => problem.data[field]);
    // `c` is one expression on screen, so its coefficients are not rows.
    const rows = field !== "c" && values.every(Array.isArray) ? (values as unknown[][]) : null;
    if (!rows || rows.some((row) => row.length !== rows[0].length)) return [`public.${field}`];
    return rows[0].flatMap((_, index) =>
      same(rows.map((row) => row[index])) ? [] : [`public.${field}.${index}`],
    );
  });
  return new Map(problems.map(({ id }) => [id, suffixes.map((suffix) => `${id}.${suffix}`)]));
}

/**
 * Projects one stored stage onto the closed op set. Every fact a `substitute` or `compare`
 * refers to is published first by an `annotate` with its verified text, in this stage or an earlier one.
 */
function stageOps(pack: LoadedPack, index: number): RenderOp[] {
  const { facts, stages } = pack.teacher.review;
  const named = (name: string) => facts.filter((fact) => factName(fact) === name);
  const changedFields = (stages[0].data.changed_fields ?? []) as readonly string[];
  const changed = changedTargets(pack, changedFields);
  const ops: RenderOp[] = [{ op: "advance", stage_index: index, label_key: `gym.review.stage${index}` }];

  if (index === 1) {
    ops.push(...named("changed_fields").map(annotateFact));
    for (const targets of changed.values()) {
      for (const target_id of targets) ops.push({ op: "highlight", target_id });
    }
  } else if (index === 2) {
    const skipped = new Set([...HIDDEN_FACTS, "verdict", "scope", "changed_fields"]);
    for (const itemId of pack.itemIds) {
      ops.push({ op: "highlight", target_id: itemId });
      for (const fact of facts) {
        if (fact.item_id !== itemId || skipped.has(factName(fact))) continue;
        ops.push(annotateFact(fact));
        if (factName(fact) === "value") {
          ops.push({
            op: "substitute",
            target_id: `${itemId}.result`,
            fact_id: fact.fact_id,
            format_key: "gym.format.value",
          });
        }
      }
    }
  } else if (index === 3) {
    for (const targets of changed.values()) {
      for (const target_id of targets) ops.push({ op: "highlight", target_id });
    }
    const verdicts = named("verdict");
    ops.push(...verdicts.map(annotateFact));
    for (let i = 1; i < verdicts.length; i += 1) {
      const pair = [verdicts[i - 1], verdicts[i]];
      // Domains that compute a number share one verdict; the values are what differ there.
      const values = named("value").filter((fact) => pair.some((entry) => entry.item_id === fact.item_id));
      const useValues = pair[0].value === pair[1].value && values.length === 2;
      ops.push({
        op: "compare",
        left_item_id: pair[0].item_id!,
        right_item_id: pair[1].item_id!,
        fact_ids: (useValues ? values : pair).map((fact) => fact.fact_id),
      });
    }
  } else if (index === 4) {
    const roles = (stages[3].data.roles ?? {}) as Readonly<Record<string, string>>;
    for (const role of ["R", "D", "T", "X"]) {
      if (!roles[role]) continue;
      ops.push({ op: "annotate", target_id: "group", text_key: `gym.role.${role}`, verified_text: roles[role] });
    }
  } else {
    ops.push(...named("scope").map(annotateFact));
  }
  return ops;
}
