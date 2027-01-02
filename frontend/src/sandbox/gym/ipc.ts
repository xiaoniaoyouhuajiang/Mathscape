/**
 * Host boundary for learner plays (`gym_*` commands, proposal.md §02).
 *
 * The UI only ever talks to a `GymPlayHost`. 2A ships with the in-memory preview host;
 * `feat/gym-2a-play` turns on `GYM_PERSISTENT_PLAY_ENABLED` once the desktop commands and
 * the store exist. Nothing else in the UI has to change.
 */
import { invoke } from "@tauri-apps/api/core";
import { assertReaderSafePayload } from "./contract";
import type {
  GymClosePlayRequest,
  GymClosePlayResponse,
  GymCommandError,
  GymErrorCode,
  GymListPlayableRequest,
  GymListPlayableResponse,
  GymOpenPlayRequest,
  GymPlayGetRequest,
  GymPlayView,
  GymRevealRequest,
  GymRevealResponse,
  GymSubmitAnswerRequest,
  GymSubmitAnswerResponse,
} from "./types";

/** Off until the Tauri commands land; the desktop backend does not register them yet. */
export const GYM_PERSISTENT_PLAY_ENABLED: boolean = false;

export interface GymPlayHost {
  /** True for the in-memory stand-in: nothing survives a window reload. */
  readonly preview: boolean;
  /** `gym_list_playable` */
  listPlayable(request: GymListPlayableRequest): Promise<GymListPlayableResponse>;
  /** `gym_open_play` */
  openPlay(request: GymOpenPlayRequest): Promise<GymPlayView>;
  /** `gym_play_get` */
  playGet(request: GymPlayGetRequest): Promise<GymPlayView>;
  /** `gym_submit_answer` */
  submitAnswer(request: GymSubmitAnswerRequest): Promise<GymSubmitAnswerResponse>;
  /** `gym_reveal` */
  reveal(request: GymRevealRequest): Promise<GymRevealResponse>;
  /** `gym_close_play` */
  closePlay(request: GymClosePlayRequest): Promise<GymClosePlayResponse>;
}

const ERROR_CODES: ReadonlySet<string> = new Set<GymErrorCode>([
  "stale_view",
  "forbidden",
  "not_found",
  "invalid_request",
  "conflict",
  "needs_confirmation",
  "locked",
  "runtime_unavailable",
  "capability_missing",
  "budget_exceeded",
  "clip_conflict",
  "isolation_unavailable",
  "internal",
]);

/** Carries only the closed error DTO, never a raw backend message. */
export class GymHostError extends Error implements GymCommandError {
  constructor(
    readonly code: GymErrorCode,
    readonly retryable = false,
    readonly request_id?: string,
  ) {
    super(code);
    this.name = "GymHostError";
  }
}

/** Anything that is not a closed `GymCommandError` becomes a retryable `internal`: the response was lost. */
export function toGymHostError(error: unknown): GymHostError {
  if (error instanceof GymHostError) return error;
  if (error !== null && typeof error === "object" && "code" in error) {
    const { code, retryable, request_id } = error as Partial<GymCommandError>;
    if (typeof code === "string" && ERROR_CODES.has(code)) {
      return new GymHostError(code, retryable === true, request_id);
    }
  }
  return new GymHostError("internal", true);
}

/** Scans every response before it can reach learner UI, whichever host produced it. */
export function guardGymPlayHost(host: GymPlayHost): GymPlayHost {
  const guarded = async <T>(work: Promise<T>): Promise<T> => {
    let payload: T;
    try {
      payload = await work;
    } catch (error) {
      throw toGymHostError(error);
    }
    try {
      assertReaderSafePayload(payload);
    } catch {
      throw new GymHostError("internal", false);
    }
    return payload;
  };
  return {
    preview: host.preview,
    listPlayable: (request) => guarded(host.listPlayable(request)),
    openPlay: (request) => guarded(host.openPlay(request)),
    playGet: (request) => guarded(host.playGet(request)),
    submitAnswer: (request) => guarded(host.submitAnswer(request)),
    reveal: (request) => guarded(host.reveal(request)),
    closePlay: (request) => guarded(host.closePlay(request)),
  };
}

export function createTauriGymPlayHost(
  call: (command: string, args: { request: unknown }) => Promise<unknown> = (command, args) =>
    invoke(command, args),
): GymPlayHost {
  const send = <T>(command: string, request: unknown) => call(command, { request }) as Promise<T>;
  return {
    preview: false,
    listPlayable: (request) => send("gym_list_playable", request),
    openPlay: (request) => send("gym_open_play", request),
    playGet: (request) => send("gym_play_get", request),
    submitAnswer: (request) => send("gym_submit_answer", request),
    reveal: (request) => send("gym_reveal", request),
    closePlay: (request) => send("gym_close_play", request),
  };
}

/** Whether this build can open the gym at all. Packaged builds stay closed until the store lands. */
export function gymAvailable(): boolean {
  return GYM_PERSISTENT_PLAY_ENABLED || import.meta.env.DEV;
}

let resolved: Promise<GymPlayHost | null> | null = null;

/**
 * One host per window, so a play outlives the overlay. The preview host and its fixtures
 * (which include Teacher data) sit behind `import.meta.env.DEV` and never enter a packaged bundle.
 */
export function resolveGymPlayHost(): Promise<GymPlayHost | null> {
  resolved ??= (async () => {
    if (GYM_PERSISTENT_PLAY_ENABLED) return guardGymPlayHost(createTauriGymPlayHost());
    if (import.meta.env.DEV) {
      const [{ MockGymPlayHost }, { loadPreviewPacks }] = await Promise.all([
        import("./mock-host"),
        import("./mock-packs"),
      ]);
      return guardGymPlayHost(new MockGymPlayHost(await loadPreviewPacks()));
    }
    return null;
  })().catch((error) => {
    resolved = null;
    throw error;
  });
  return resolved;
}
