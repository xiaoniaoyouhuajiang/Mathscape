/**
 * Learner play state machine. No DOM: the reader subscribes and renders `state`.
 *
 * - Every mutation carries the current `rev`; one runs at a time, so a double click is one request.
 * - A late response is dropped once its epoch is over (overlay closed, or another pack opened).
 * - After a lost response the same action retries with the same `request_id`.
 * - Nothing here writes to the dialogue transcript, steps, events or storage.
 */
import { canonicalJsonStringify } from "./contract";
import { toGymHostError, type GymHostError, type GymPlayHost } from "./ipc";
import type {
  BlockId,
  GymErrorCode,
  GymPlayView,
  GymRevealKind,
  ItemId,
  LearnerJudgeProjection,
  PacketHandle,
  PlayablePackSummary,
  PlayId,
  SubmitVerificationStatus,
} from "./types";

export interface RevealTarget {
  readonly kind: GymRevealKind;
  readonly itemId?: ItemId;
  readonly level?: number;
}

export interface EarlyConfirm extends RevealTarget {
  readonly affected: readonly ItemId[];
  readonly unsubmitted: readonly ItemId[];
}

export type GymNotice =
  | { readonly kind: "error"; readonly code: GymErrorCode }
  | { readonly kind: "stale" }
  | { readonly kind: "locked"; readonly items: readonly ItemId[]; readonly blocks: readonly BlockId[] };

export interface SubmitOutcome {
  readonly status: SubmitVerificationStatus;
  readonly judge?: LearnerJudgeProjection;
}

export interface GymPlayState {
  readonly phase: "loading" | "list" | "play";
  readonly packs: readonly PlayablePackSummary[];
  readonly nextCursor?: string;
  readonly view: GymPlayView | null;
  readonly busy: boolean;
  readonly confirm: EarlyConfirm | null;
  readonly notice: GymNotice | null;
  readonly outcomes: Readonly<Record<ItemId, SubmitOutcome>>;
  /** Last block this window opened; the reader moves focus there once. */
  readonly opened: BlockId | null;
}

/** Plays this window can resume, so closing the overlay is not the same as finishing. */
export type PlayMemory = Map<PacketHandle, PlayId>;

const INITIAL: GymPlayState = {
  phase: "loading",
  packs: [],
  view: null,
  busy: false,
  confirm: null,
  notice: null,
  outcomes: {},
  opened: null,
};

export class GymPlayController {
  state: GymPlayState = INITIAL;
  private epoch = 0;
  private disposed = false;
  private listener: ((state: GymPlayState) => void) | null = null;
  private readonly tickets = new Map<string, { request_id: string; expected_rev: number }>();

  constructor(
    private readonly host: GymPlayHost,
    private readonly memory: PlayMemory = new Map(),
    private readonly newRequestId: () => string = () => `req-${crypto.randomUUID()}`,
  ) {}

  subscribe(listener: (state: GymPlayState) => void): void {
    this.listener = listener;
    listener(this.state);
  }

  dispose(): void {
    this.disposed = true;
    this.epoch += 1;
    this.listener = null;
  }

  canResume(handle: PacketHandle): boolean {
    return this.memory.has(handle);
  }

  async start(target: { playId?: PlayId; packetHandle?: PacketHandle } = {}): Promise<void> {
    if (target.playId && (await this.resume(target.playId))) return;
    if (this.disposed) return;
    if (target.packetHandle) await this.openPack(target.packetHandle);
    else await this.showList();
  }

  async showList(): Promise<void> {
    const epoch = this.enter();
    await this.fetchList(epoch, undefined, []);
  }

  async loadMore(): Promise<void> {
    const { phase, busy, nextCursor, packs } = this.state;
    if (phase !== "list" || busy || nextCursor === undefined) return;
    this.patch({ busy: true });
    await this.fetchList(this.epoch, nextCursor, packs);
  }

  /** Resumes this window's open play of the pack, or starts one. */
  async openPack(handle: PacketHandle): Promise<void> {
    const known = this.memory.get(handle);
    if (known !== undefined) {
      if (await this.resume(known)) return;
      this.memory.delete(handle);
      if (this.disposed) return;
    }
    await this.openFresh(handle);
  }

  /** A redo is a new play; the host carries the exposure marks over. */
  async redo(): Promise<void> {
    const { view } = this.state;
    if (view && !this.state.busy) await this.openFresh(view.packet_handle);
  }

  async submit(itemId: ItemId, prediction: string): Promise<boolean> {
    return this.mutate({ operation: "submit", itemId, prediction }, async (view, ticket, live) => {
      const response = await this.host.submitAnswer({
        play_id: view.play_id,
        item_id: itemId,
        prediction,
        ...ticket,
      });
      if (!live()) return;
      this.patch({
        view: {
          ...view,
          rev: response.rev,
          controls: response.controls,
          items: view.items.map((item) =>
            item.item_id === itemId
              ? { ...item, latest_prediction: prediction, state: { ...item.state, answer: "submitted" } }
              : item,
          ),
        },
        outcomes: {
          ...this.state.outcomes,
          [itemId]: { status: response.verification, judge: response.independent_judge },
        },
      });
      await this.refresh(live);
    });
  }

  /** The first request never confirms: the host decides whether a second confirmation is due. */
  async reveal(target: RevealTarget): Promise<boolean> {
    return this.sendReveal(target, false);
  }

  async confirmEarly(): Promise<boolean> {
    const { confirm } = this.state;
    return confirm ? this.sendReveal(confirm, true) : false;
  }

  cancelEarly(): void {
    if (this.state.confirm && !this.state.busy) this.patch({ confirm: null });
  }

  async finish(): Promise<boolean> {
    return this.mutate({ operation: "close" }, async (view, ticket, live) => {
      const response = await this.host.closePlay({ play_id: view.play_id, ...ticket });
      if (this.memory.get(view.packet_handle) === view.play_id) this.memory.delete(view.packet_handle);
      if (!live()) return;
      this.patch({ view: { ...view, rev: response.rev, closed_ms: response.closed_ms } });
      await this.refresh(live);
    });
  }

  private async sendReveal(target: RevealTarget, confirmEarly: boolean): Promise<boolean> {
    const { kind, itemId, level } = target;
    return this.mutate({ operation: "reveal", kind, itemId, level, confirmEarly }, async (view, ticket, live) => {
      const response = await this.host.reveal({
        play_id: view.play_id,
        kind,
        ...(itemId === undefined ? {} : { item_id: itemId }),
        ...(level === undefined ? {} : { level }),
        confirm_early: confirmEarly,
        ...ticket,
      });
      if (!live()) return;
      if (response.outcome === "needs_confirmation") {
        this.patch({
          confirm: {
            kind,
            itemId,
            level,
            affected: response.affected_item_ids,
            unsubmitted: response.unsubmitted_items,
          },
        });
        return;
      }
      if (response.outcome === "locked") {
        this.patch({
          confirm: null,
          notice: { kind: "locked", items: response.missing_submitted, blocks: response.missing_blocks },
        });
        return;
      }
      this.patch({
        confirm: null,
        opened: response.block.block_id,
        view: {
          ...view,
          rev: response.rev,
          controls: response.controls,
          revealed_blocks: [
            ...view.revealed_blocks.filter((block) => block.block_id !== response.block.block_id),
            response.block,
          ],
        },
      });
      await this.refresh(live);
    });
  }

  /** Returns true when the host accepted the request (also when it answered "confirm first"). */
  private async mutate(
    action: Readonly<Record<string, unknown>>,
    run: (
      view: GymPlayView,
      ticket: { request_id: string; expected_rev: number },
      live: () => boolean,
    ) => Promise<void>,
  ): Promise<boolean> {
    const { view, busy } = this.state;
    if (this.disposed || busy || !view || view.closed_ms !== undefined) return false;
    const live = this.liveCheck(this.epoch);
    const signature = canonicalJsonStringify({ play: view.play_id, ...action });
    const ticket = this.tickets.get(signature) ?? { request_id: this.newRequestId(), expected_rev: view.rev };
    this.tickets.set(signature, ticket);
    this.patch({ busy: true, notice: null, opened: null });
    try {
      await run(view, ticket, live);
      this.tickets.delete(signature);
      return true;
    } catch (raw) {
      const error = toGymHostError(raw);
      // Only a lost response may be replayed; anything the host answered ends this ticket.
      if (!error.retryable || error.code === "stale_view") this.tickets.delete(signature);
      if (live()) await this.handleFailure(error, live);
      return false;
    } finally {
      if (live()) this.patch({ busy: false });
    }
  }

  private async handleFailure(error: GymHostError, live: () => boolean): Promise<void> {
    if (error.code !== "stale_view") {
      this.patch({ notice: { kind: "error", code: error.code } });
      return;
    }
    // The affected scope may have changed, so an open confirmation is void as well.
    this.patch({ confirm: null });
    await this.refresh(live);
    if (live()) this.patch({ notice: { kind: "stale" } });
  }

  /** The host snapshot is authoritative. When it cannot be read, the merged response stays on screen. */
  private async refresh(live: () => boolean): Promise<void> {
    const view = this.state.view;
    if (!view) return;
    try {
      const next = await this.host.playGet({ play_id: view.play_id });
      if (live()) this.patch({ view: next });
    } catch (error) {
      if (live()) this.patch({ notice: { kind: "error", code: toGymHostError(error).code } });
    }
  }

  private async resume(playId: PlayId): Promise<boolean> {
    const live = this.liveCheck(this.enter());
    try {
      const view = await this.host.playGet({ play_id: playId });
      if (live()) this.showPlay(view);
      return true;
    } catch (raw) {
      const error = toGymHostError(raw);
      if (error.code === "not_found" || !live()) return !live();
      await this.fetchList(this.epoch, undefined, []);
      if (live()) this.patch({ notice: { kind: "error", code: error.code } });
      return true;
    }
  }

  private async openFresh(handle: PacketHandle): Promise<void> {
    const epoch = this.enter();
    const live = this.liveCheck(epoch);
    try {
      const view = await this.host.openPlay({ packet_handle: handle, request_id: this.newRequestId() });
      // Remembered even when the overlay is gone: the host already has this play.
      this.memory.set(handle, view.play_id);
      if (live()) this.showPlay(view);
    } catch (raw) {
      if (!live()) return;
      const { code } = toGymHostError(raw);
      await this.fetchList(epoch, undefined, []);
      if (live()) this.patch({ notice: { kind: "error", code } });
    }
  }

  private showPlay(view: GymPlayView): void {
    if (view.closed_ms === undefined) this.memory.set(view.packet_handle, view.play_id);
    this.patch({ phase: "play", view });
  }

  private async fetchList(
    epoch: number,
    cursor: string | undefined,
    before: readonly PlayablePackSummary[],
  ): Promise<void> {
    const live = this.liveCheck(epoch);
    try {
      const page = await this.host.listPlayable({ limit: 40, ...(cursor === undefined ? {} : { cursor }) });
      if (live()) {
        this.patch({ phase: "list", packs: [...before, ...page.packs], nextCursor: page.next_cursor, busy: false });
      }
    } catch (error) {
      if (live()) {
        this.patch({ phase: "list", busy: false, notice: { kind: "error", code: toGymHostError(error).code } });
      }
    }
  }

  /** Starts a new epoch: whatever was in flight can no longer touch the state. */
  private enter(): number {
    this.epoch += 1;
    this.tickets.clear();
    this.state = INITIAL;
    this.patch({});
    return this.epoch;
  }

  private liveCheck(epoch: number): () => boolean {
    return () => !this.disposed && this.epoch === epoch;
  }

  private patch(next: Partial<GymPlayState>): void {
    if (this.disposed) return;
    this.state = { ...this.state, ...next };
    this.listener?.(this.state);
  }
}
