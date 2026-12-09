/**
 * Desktop Tauri IPC client for ephemeral "问小π这一步" (Side-Ask).
 *
 * Kept strictly separate from `scene-card.ts` so non-Tauri targets (InkPad)
 * never pull `@tauri-apps/api`.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { t } from "../i18n";
import type {
  MathSceneSideAskController,
  SideAskHandlers,
  SideAskRequestPayload,
} from "./scene-context";

export const SIDE_ASK_EVENT = "sandbox://side-ask";

interface SideAskStartedResponse {
  askId: string;
  backend: string;
}

type SideAskUpdateEvent =
  | {
      kind: "tool_step";
      sandbox_session_id: string;
      ask_id: string;
      tool: string;
      status: string;
    }
  | {
      kind: "finished";
      sandbox_session_id: string;
      ask_id: string;
      outcome: "completed" | "cancelled" | "failed";
      answer?: string;
      error?: string;
    };

const activeHandlers = new Map<string, SideAskHandlers>();
const bufferedEvents = new Map<string, SideAskUpdateEvent[]>();
let listenerPromise: Promise<UnlistenFn> | null = null;

function dispatchUpdate(update: SideAskUpdateEvent): void {
  const handlers = activeHandlers.get(update.ask_id);
  if (!handlers) {
    // Buffer in case the backend finished before `invoke("sandbox_side_ask")` returned.
    const list = bufferedEvents.get(update.ask_id) ?? [];
    if (list.length < 32) {
      list.push(update);
      bufferedEvents.set(update.ask_id, list);
    }
    return;
  }
  if (update.kind === "tool_step") {
    handlers.onToolStep?.(update.tool, update.status);
  } else {
    activeHandlers.delete(update.ask_id);
    handlers.onFinished({
      outcome: update.outcome,
      answer: update.answer,
      error: update.error,
    });
  }
}

function ensureSideAskListener(): Promise<UnlistenFn> {
  if (!listenerPromise) {
    listenerPromise = listen<SideAskUpdateEvent>(SIDE_ASK_EVENT, (event) => {
      dispatchUpdate(event.payload);
    }).catch((err) => {
      listenerPromise = null;
      throw err;
    });
  }
  return listenerPromise;
}

/**
 * Creates a `MathSceneSideAskController` bound to the active sandbox session.
 */
export function createSandboxSideAskController(
  getSessionId: () => string | null,
): MathSceneSideAskController {
  return {
    async start(request: SideAskRequestPayload, handlers: SideAskHandlers) {
      const sandboxSessionId = getSessionId();
      if (!sandboxSessionId) {
        throw new Error(t("sandbox.scene.sideAsk.noSession"));
      }
      await ensureSideAskListener();
      const started = await invoke<SideAskStartedResponse>("sandbox_side_ask", {
        sandboxSessionId,
        request,
      });
      activeHandlers.set(started.askId, handlers);
      const early = bufferedEvents.get(started.askId);
      if (early) {
        bufferedEvents.delete(started.askId);
        for (const item of early) dispatchUpdate(item);
      }
      return { askId: started.askId, backend: started.backend };
    },
    async cancel(askId: string) {
      return invoke<boolean>("sandbox_cancel_side_ask", { askId });
    },
  };
}
