import { t } from "../i18n/core";

export interface RecoveryState {
  code: string;
  document: boolean;
  pending: number;
  buffered: number;
  standby: boolean;
  host: string;
}

type Action = "export" | "retry" | "sync";
interface Advice {
  title: string;
  detail: string;
  action?: Action;
  networkHelp?: boolean;
}

/** A transport error alone says nothing about the desktop's certificate or address. */
export function recoveryAdvice(s: RecoveryState): Advice {
  const protect = (title: string, next: string): Advice => s.document && s.pending > 0
    ? { title, detail: t("ink.recovery.copy", { count: s.pending }), action: "export" }
    : { title, detail: next };
  if (s.buffered > 0) {
    return {
      title: t(s.code === "quota" ? "ink.recovery.full" : "ink.recovery.unsaved"),
      detail: t("ink.recovery.memory", { count: s.buffered }),
      action: "export",
    };
  }
  switch (s.code) {
    case "unreachable":
      return {
        title: t("ink.recovery.unreachable", { host: s.host }),
        detail: s.pending ? t("ink.recovery.offlineDraft", { count: s.pending }) : t("ink.recovery.retry"),
        action: s.pending && s.document ? "export" : "retry",
        networkHelp: true,
      };
    case "unpaired":
      return { title: t("ink.recovery.start"), detail: t("ink.recovery.open"), networkHelp: true };
    case "missing":
      return { title: t("ink.recovery.missing"), detail: t("ink.recovery.oldSite"), networkHelp: true };
    case "pairing":
      return { title: t("ink.recovery.pairing"), detail: t("ink.recovery.pairAgain"), networkHelp: true };
    case "insecure":
      return { title: t("ink.recovery.insecure"), detail: t("ink.recovery.trust") };
    case "storage_boot":
      return {
        title: t("ink.recovery.storage"),
        detail: t(s.document ? "ink.recovery.readonlyCache" : "ink.recovery.checkStorage"),
        action: s.document ? "export" : undefined,
      };
    case "quota":
    case "local_storage_failed":
      return {
        title: t(s.code === "quota" ? "ink.recovery.full" : "ink.recovery.storage"),
        detail: t("ink.recovery.storageRetry"),
        action: "sync",
      };
    case "device_busy":
      return { title: t("ink.recovery.busy"), detail: t("ink.recovery.closeOther"), action: "retry" };
    case "document_trashed":
      return protect(t("ink.recovery.trash"), t("ink.recovery.restore"));
    case "credential_expired":
    case "authentication_failed":
    case "writer_revoked":
      return protect(t(s.code === "credential_expired" ? "ink.recovery.expired"
        : s.code === "authentication_failed" ? "ink.recovery.auth" : "ink.recovery.revoked"),
        t(s.standby ? "ink.recovery.push" : "ink.recovery.pairAgain"));
    case "protocol_mismatch":
      return protect(t("ink.recovery.version"), t("ink.recovery.refresh"));
    case "sequence_conflict":
    case "idempotency_conflict":
    case "invalid_ack":
    case "operation_limit":
      return {
        title: t(s.code === "operation_limit" ? "ink.recovery.limit" : "ink.recovery.conflict"),
        detail: t(s.document ? "ink.recovery.keepBoth" : "ink.recovery.checkStorage"),
        action: s.document ? "export" : undefined,
      };
    default:
      return protect(t("ink.recovery.paused"), t("ink.recovery.checkStorage"));
  }
}

// Reuse the real controls so a recommended action always follows the same save path.
export class PadRecoveryPanel {
  private readonly panel = document.createElement("aside");
  private readonly title = document.createElement("strong");
  private readonly detail = document.createElement("span");
  private readonly after = document.createElement("p");
  private readonly help = document.createElement("details");
  private readonly summary = document.createElement("summary");
  private readonly instructions = document.createElement("p");
  private readonly placeholder = document.createComment("pad action");
  private button?: HTMLButtonElement;
  private previous = "";

  constructor(private readonly footer: HTMLElement) {
    this.panel.id = "pad-recovery";
    this.panel.hidden = true;
    const copy = document.createElement("div");
    const message = document.createElement("div");
    message.setAttribute("role", "status");
    message.append(this.title, this.detail);
    this.help.append(this.summary, this.instructions);
    this.after.className = "pad-recovery-after";
    copy.append(message, this.after, this.help);
    this.panel.append(copy);
    footer.prepend(this.panel);
  }

  render(state: RecoveryState | null): void {
    const advice = state && recoveryAdvice(state);
    const key = JSON.stringify([state?.code, state?.document, advice]);
    if (this.previous === key) return;
    this.previous = key;
    this.panel.hidden = !advice;
    this.footer.parentElement?.classList.toggle("is-pad-empty", !!state && !state.document);
    const next = advice?.action ? this.footer.querySelector<HTMLButtonElement>("#pad-" + advice.action) : null;
    if (this.button && this.button !== next) {
      this.placeholder.replaceWith(this.button);
      this.button = undefined;
    }
    if (!advice || !state) {
      this.help.open = false;
      delete this.panel.dataset.reason;
      return;
    }
    this.panel.dataset.reason = state.code;
    this.title.textContent = advice.title;
    this.detail.textContent = advice.detail;
    this.after.hidden = state.code !== "missing";
    this.after.textContent = t("ink.recovery.pairAfter");
    this.help.hidden = !advice.networkHelp;
    if (this.help.hidden) this.help.open = false;
    this.summary.textContent = t("ink.recovery.checkLink");
    this.instructions.textContent = t("ink.recovery.address", { host: state.host }) + " " + t("ink.recovery.trust");
    if (next && this.button !== next) {
      this.button = next;
      next.replaceWith(this.placeholder);
      this.panel.append(next);
    }
  }
}
