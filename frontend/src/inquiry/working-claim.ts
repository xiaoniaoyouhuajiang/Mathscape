/**
 * C1 Participatory Working Claims (`docs/proposals/participatory-subgraph-v0.1.md` §4):
 * - Tier 1: Single-focus 1-line collapsible bar beside the focused inquiry capsule.
 * - Tier 2: Inquiry detail section ("梳理草稿") for overnight resume / archiving / quick drafting.
 */
import "./working-claim.css";
import { t, type MessageKey } from "../i18n";
import { errorMessage, safeInvoke } from "../core/ipc";
import type { InquiryView } from "./api";
import { questionText } from "./model";

export type WorkingClaimStatus =
  | "sketching"
  | "probing"
  | "agreed_gap"
  | "converged"
  | "archived"
  | "promoted";

export interface WorkingClaimInkRef {
  snapshot_id: string;
  page_index?: number | null;
  label?: string | null;
}

export interface WorkingClaimEvent {
  at: string;
  actor: string;
  action: string;
  summary: string;
}

export interface WorkingClaim {
  claim_id: string;
  inquiry_id: string;
  status: WorkingClaimStatus;
  is_active: boolean;
  user_claim: string;
  agent_mirror: string | null;
  active_probe: string | null;
  probe_evidence_ref: string | null;
  gap_note: string | null;
  ink_ref: WorkingClaimInkRef | null;
  history: WorkingClaimEvent[];
  promoted_change_set_id: string | null;
  promoted_object_ids?: string[];
  revision: number;
  created_at: string;
  updated_at: string;
}

export type UserWorkingClaimAction =
  | { kind: "create"; inquiry_id: string; user_claim: string; ink_ref?: WorkingClaimInkRef | null }
  | { kind: "correct_mirror"; claim_id: string; user_claim: string; note?: string | null }
  | { kind: "mark_gap"; claim_id: string; gap_note: string }
  | { kind: "park"; claim_id: string }
  | { kind: "resume"; claim_id: string };

const STATUS_KEYS: Record<WorkingClaimStatus, MessageKey> = {
  sketching: "claim.status.sketching",
  probing: "claim.status.probing",
  agreed_gap: "claim.status.agreedGap",
  converged: "claim.status.converged",
  archived: "claim.status.archived",
  promoted: "claim.status.promoted",
};

export function claimStatusLabel(status: WorkingClaimStatus): string {
  return t(STATUS_KEYS[status]);
}

export async function listWorkingClaims(
  inquiryId: string,
  investigationId: string | null,
): Promise<WorkingClaim[]> {
  return safeInvoke<WorkingClaim[]>("list_working_claims", {
    inquiryId,
    investigationId,
  });
}

export async function applyWorkingClaimAction(
  action: UserWorkingClaimAction,
  investigationId: string | null,
): Promise<WorkingClaim> {
  return safeInvoke<WorkingClaim>("apply_working_claim_action", {
    action,
    investigationId,
  });
}

export function buildPromoteClaimPrompt(claim: WorkingClaim, inquiryLabel: string): string {
  const parts = [
    t("claim.promote.promptLead", { inquiry: inquiryLabel }),
    t("claim.promote.promptClaim", { claim: claim.user_claim }),
  ];
  if (claim.agent_mirror) {
    parts.push(t("claim.promote.promptMirror", { mirror: claim.agent_mirror }));
  }
  if (claim.gap_note) {
    parts.push(t("claim.promote.promptGap", { gap: claim.gap_note }));
  }
  if (claim.ink_ref) {
    parts.push(t("claim.promote.promptInk", { snapshot: claim.ink_ref.snapshot_id }));
  }
  parts.push(t("claim.promote.promptTail", { id: claim.claim_id }));
  return parts.join("\n");
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = "",
  text = "",
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text) node.textContent = text;
  return node;
}

function btn(label: string, className: string, onClick: () => void): HTMLButtonElement {
  const button = el("button", className, label);
  button.type = "button";
  button.addEventListener("click", onClick);
  return button;
}

const SHORT_SUMMARY_CHARS = 54;
function shortClaimText(claim: WorkingClaim): string {
  const text = claim.user_claim.trim() || claim.agent_mirror?.trim() || "";
  return text.length > SHORT_SUMMARY_CHARS ? `${text.slice(0, SHORT_SUMMARY_CHARS)}…` : text;
}

export interface WorkingClaimPanelHooks {
  onChanged: () => void;
  onPromote: (prompt: string, inquiryId: string) => void;
  onFocusInquiry: (inquiryId: string) => void;
  onLocateMapObject?: (objectId: string) => void;
  toast: (message: string, kind: "success" | "error") => void;
}

export class WorkingClaimPanel {
  private readonly cache = new Map<string, WorkingClaim[]>();
  private readonly inFlight = new Set<string>();
  private expandedClaimId: string | null = null;
  private editingMirrorId: string | null = null;
  private mirrorDraft = "";
  private markingGapId: string | null = null;
  private gapDraft = "";
  private addingForInquiry: string | null = null;
  private newClaimDraft = "";
  private busy = false;

  constructor(
    private readonly investigationId: string,
    private readonly hooks: WorkingClaimPanelHooks,
  ) {}

  /** Refreshes cached claims for one inquiry; invokes `onChanged` when complete. */
  async load(inquiryId: string): Promise<void> {
    if (this.inFlight.has(inquiryId)) return;
    this.inFlight.add(inquiryId);
    try {
      const claims = await listWorkingClaims(inquiryId, this.investigationId);
      this.cache.set(inquiryId, claims);
      this.hooks.onChanged();
    } catch {
      // Quietly ignore background load errors (e.g. inquiry removed during refresh).
    } finally {
      this.inFlight.delete(inquiryId);
    }
  }

  /** Ensures cached claims exist for `inquiryId`, triggering an async load on cache miss. */
  private ensureLoaded(inquiryId: string): WorkingClaim[] {
    if (!this.cache.has(inquiryId)) {
      void this.load(inquiryId);
      return [];
    }
    return this.cache.get(inquiryId) ?? [];
  }

  activeClaim(inquiryId: string): WorkingClaim | null {
    const list = this.ensureLoaded(inquiryId);
    return list.find(claim => claim.is_active) ?? null;
  }

  hasOpenInput(): boolean {
    return (
      this.editingMirrorId !== null
      || this.markingGapId !== null
      || this.addingForInquiry !== null
    );
  }

  private async runAction(
    inquiryId: string,
    action: UserWorkingClaimAction,
    successToast?: string,
  ): Promise<WorkingClaim | null> {
    if (this.busy) return null;
    this.busy = true;
    try {
      const updated = await applyWorkingClaimAction(action, this.investigationId);
      const claims = await listWorkingClaims(inquiryId, this.investigationId);
      this.cache.set(inquiryId, claims);
      if (successToast) this.hooks.toast(successToast, "success");
      this.hooks.onChanged();
      return updated;
    } catch (error) {
      this.hooks.toast(errorMessage(error), "error");
      return null;
    } finally {
      this.busy = false;
    }
  }

  /** Tier 1: Single-focus collapsible bar mounted beneath the focused inquiry capsule. */
  focusBar(inquiry: InquiryView | null): HTMLElement | null {
    if (!inquiry) return null;
    const claim = this.activeClaim(inquiry.inquiry_id);
    if (!claim) return null;

    const expanded = this.expandedClaimId === claim.claim_id;
    const bar = el("div", `working-claim-bar status-${claim.status}${expanded ? " is-expanded" : ""}`);
    bar.dataset.claimId = claim.claim_id;
    bar.dataset.claimStatus = claim.status;

    const head = el("div", "working-claim-bar-head");
    const toggle = btn("", "working-claim-bar-toggle", () => {
      this.expandedClaimId = expanded ? null : claim.claim_id;
      if (!this.expandedClaimId) {
        this.editingMirrorId = null;
        this.markingGapId = null;
      }
      this.hooks.onChanged();
    });
    toggle.setAttribute("aria-expanded", String(expanded));
    toggle.title = expanded ? t("claim.bar.collapseTitle") : t("claim.bar.expandTitle");

    toggle.append(el("span", `working-claim-status-pill status-${claim.status}`, claimStatusLabel(claim.status)));
    if (claim.ink_ref) {
      const chip = el("span", "working-claim-ink-chip", claim.ink_ref.label?.trim() || t("claim.inkChip"));
      chip.title = claim.ink_ref.snapshot_id;
      toggle.append(chip);
    }
    toggle.append(el("span", "working-claim-summary", shortClaimText(claim)));

    head.append(toggle);
    if (claim.status === "converged") {
      const promote = btn(
        t("claim.action.promote"),
        "sandbox-btn sandbox-btn-quiet working-claim-promote-btn",
        () => this.hooks.onPromote(buildPromoteClaimPrompt(claim, questionText(inquiry)), inquiry.inquiry_id),
      );
      head.append(promote);
    } else {
      const expandBtn = btn(
        expanded ? t("claim.action.collapse") : t("claim.action.expand"),
        "sandbox-btn sandbox-btn-quiet working-claim-expand-btn",
        () => {
          this.expandedClaimId = expanded ? null : claim.claim_id;
          this.hooks.onChanged();
        },
      );
      head.append(expandBtn);
    }
    bar.append(head);

    if (!expanded) return bar;

    const body = el("div", "working-claim-bar-body");

    // 1. User's current claim
    const userBlock = el("div", "working-claim-block");
    userBlock.append(
      el("span", "working-claim-block-label", t("claim.block.userClaim")),
      el("p", "working-claim-block-text", claim.user_claim),
    );
    body.append(userBlock);

    // 2. 小π's 1-sentence mirror + inline "看错了" correction
    const mirrorBlock = el("div", "working-claim-block");
    const mirrorHead = el("div", "working-claim-block-head");
    mirrorHead.append(el("span", "working-claim-block-label", t("claim.block.agentMirror")));
    const editingMirror = this.editingMirrorId === claim.claim_id;
    mirrorHead.append(
      btn(
        editingMirror ? t("claim.action.cancel") : t("claim.action.correctMirror"),
        "sandbox-btn sandbox-btn-quiet working-claim-correct-btn",
        () => {
          if (editingMirror) {
            this.editingMirrorId = null;
          } else {
            this.editingMirrorId = claim.claim_id;
            this.markingGapId = null;
            this.mirrorDraft = claim.user_claim;
          }
          this.hooks.onChanged();
        },
      ),
    );
    mirrorBlock.append(mirrorHead);
    mirrorBlock.append(
      el(
        "p",
        "working-claim-block-text",
        claim.agent_mirror ?? t("claim.block.awaitingMirror"),
      ),
    );
    if (editingMirror) {
      const form = el("div", "working-claim-inline-form");
      const input = el("textarea", "sandbox-input working-claim-mirror-input");
      input.rows = 2;
      input.value = this.mirrorDraft;
      input.placeholder = t("claim.correct.placeholder");
      input.addEventListener("input", () => { this.mirrorDraft = input.value; });
      const row = el("div", "working-claim-actions");
      row.append(
        btn(t("claim.correct.save"), "sandbox-btn sandbox-btn-primary working-claim-correct-save", () => {
          const text = this.mirrorDraft.trim();
          if (!text) return;
          void this.runAction(
            inquiry.inquiry_id,
            { kind: "correct_mirror", claim_id: claim.claim_id, user_claim: text },
            t("claim.toast.corrected"),
          ).then(res => {
            if (res) {
              this.editingMirrorId = null;
              this.mirrorDraft = "";
            }
          });
        }),
      );
      form.append(input, row);
      mirrorBlock.append(form);
    }
    body.append(mirrorBlock);

    // 3. Single surgical probe &/or explicit `?` gap note
    if (claim.active_probe) {
      const probeBox = el("div", "working-claim-block working-claim-probe-box");
      probeBox.append(
        el("span", "working-claim-block-label", t("claim.block.activeProbe")),
        el("p", "working-claim-block-text", claim.active_probe),
      );
      if (claim.probe_evidence_ref) {
        probeBox.append(
          el("span", "working-claim-evidence-ref", t("claim.block.evidenceRef", { ref: claim.probe_evidence_ref })),
        );
      }
      body.append(probeBox);
    }

    if (claim.gap_note) {
      const gapBox = el("div", "working-claim-block working-claim-gap-box");
      gapBox.append(
        el("span", "working-claim-block-label", t("claim.block.gapNote")),
        el("p", "working-claim-block-text", claim.gap_note),
      );
      body.append(gapBox);
    }

    // Inline `?` mark-gap form
    const markingGap = this.markingGapId === claim.claim_id;
    if (markingGap) {
      const form = el("div", "working-claim-inline-form");
      const input = el("input", "sandbox-input working-claim-gap-input");
      input.type = "text";
      input.value = this.gapDraft;
      input.placeholder = t("claim.gap.placeholder");
      input.addEventListener("input", () => { this.gapDraft = input.value; });
      const row = el("div", "working-claim-actions");
      row.append(
        btn(t("claim.gap.save"), "sandbox-btn sandbox-btn-primary working-claim-gap-save", () => {
          const text = this.gapDraft.trim();
          if (!text) return;
          void this.runAction(
            inquiry.inquiry_id,
            { kind: "mark_gap", claim_id: claim.claim_id, gap_note: text },
            t("claim.toast.markedGap"),
          ).then(res => {
            if (res) {
              this.markingGapId = null;
              this.gapDraft = "";
            }
          });
        }),
        btn(t("claim.action.cancel"), "sandbox-btn sandbox-btn-quiet", () => {
          this.markingGapId = null;
          this.hooks.onChanged();
        }),
      );
      form.append(input, row);
      body.append(form);
    }

    // 4. Footer actions
    const actions = el("div", "working-claim-actions");
    if (claim.status !== "converged") {
      actions.append(
        btn(t("claim.action.markGap"), "sandbox-btn sandbox-btn-quiet working-claim-gap-btn", () => {
          this.markingGapId = markingGap ? null : claim.claim_id;
          this.editingMirrorId = null;
          this.gapDraft = claim.gap_note ?? "";
          this.hooks.onChanged();
        }),
      );
    }
    if (claim.status === "converged" || claim.status === "agreed_gap") {
      actions.append(
        btn(
          t("claim.action.promote"),
          "sandbox-btn sandbox-btn-quiet working-claim-promote-btn",
          () => this.hooks.onPromote(buildPromoteClaimPrompt(claim, questionText(inquiry)), inquiry.inquiry_id),
        ),
      );
    }
    actions.append(
      el("span", "working-claim-actions-spacer"),
      btn(t("claim.action.park"), "sandbox-btn sandbox-btn-quiet working-claim-park-btn", () => {
        void this.runAction(
          inquiry.inquiry_id,
          { kind: "park", claim_id: claim.claim_id },
          t("claim.toast.parked"),
        ).then(() => {
          if (this.expandedClaimId === claim.claim_id) this.expandedClaimId = null;
        });
      }),
      btn(t("claim.action.collapse"), "sandbox-btn sandbox-btn-quiet", () => {
        this.expandedClaimId = null;
        this.editingMirrorId = null;
        this.markingGapId = null;
        this.hooks.onChanged();
      }),
    );
    body.append(actions);
    bar.append(body);
    return bar;
  }

  /** Tier 2: Inquiry detail section ("梳理草稿") for overnight resumption and quick manual drafting. */
  section(inquiry: InquiryView): HTMLElement {
    const inquiryId = inquiry.inquiry_id;
    const claims = this.ensureLoaded(inquiryId);
    const section = el("div", "working-claim-section");
    section.dataset.inquiryId = inquiryId;

    const head = el("div", "working-claim-section-head");
    head.append(el("div", "inquiry-inline-heading", t("claim.section.heading", { count: claims.length })));
    const adding = this.addingForInquiry === inquiryId;
    head.append(
      btn(
        adding ? t("claim.action.cancel") : t("claim.section.add"),
        "sandbox-btn sandbox-btn-quiet working-claim-add-btn",
        () => {
          this.addingForInquiry = adding ? null : inquiryId;
          this.newClaimDraft = "";
          this.hooks.onChanged();
        },
      ),
    );
    section.append(head);

    if (adding) {
      const form = el("div", "working-claim-inline-form");
      const input = el("textarea", "sandbox-input working-claim-new-input");
      input.rows = 2;
      input.value = this.newClaimDraft;
      input.placeholder = t("claim.section.addPlaceholder");
      input.addEventListener("input", () => { this.newClaimDraft = input.value; });
      const row = el("div", "working-claim-actions");
      row.append(
        btn(t("claim.section.addSave"), "sandbox-btn sandbox-btn-primary working-claim-new-save", () => {
          const text = this.newClaimDraft.trim();
          if (!text) return;
          void this.runAction(
            inquiryId,
            { kind: "create", inquiry_id: inquiryId, user_claim: text },
            t("claim.toast.created"),
          ).then(created => {
            if (created) {
              this.addingForInquiry = null;
              this.newClaimDraft = "";
              this.expandedClaimId = created.claim_id;
              this.hooks.onFocusInquiry(inquiryId);
            }
          });
        }),
      );
      form.append(input, row);
      section.append(form);
    }

    if (claims.length === 0) {
      section.append(el("p", "inquiry-inline-hint", t("claim.section.empty")));
      return section;
    }

    const list = el("ul", "working-claim-list");
    for (const claim of claims) {
      const item = el("li", `working-claim-item${claim.is_active ? " is-active" : ""}`);
      item.dataset.claimId = claim.claim_id;

      const top = el("div", "working-claim-item-top");
      const meta = el("div", "working-claim-item-meta");
      meta.append(el("span", `working-claim-status-pill status-${claim.status}`, claimStatusLabel(claim.status)));
      if (claim.is_active) {
        meta.append(el("span", "working-claim-ink-chip", t("claim.section.activeBadge")));
      }
      if (claim.ink_ref) {
        meta.append(el("span", "working-claim-ink-chip", claim.ink_ref.label?.trim() || t("claim.inkChip")));
      }
      top.append(meta);

      const controls = el("div", "working-claim-actions");
      if (!claim.is_active && claim.status !== "promoted") {
        controls.append(
          btn(t("claim.action.resume"), "sandbox-btn sandbox-btn-quiet working-claim-resume-btn", () => {
            void this.runAction(
              inquiryId,
              { kind: "resume", claim_id: claim.claim_id },
              t("claim.toast.resumed"),
            ).then(resumed => {
              if (resumed) {
                this.expandedClaimId = resumed.claim_id;
                this.hooks.onFocusInquiry(inquiryId);
              }
            });
          }),
        );
      } else if (claim.is_active) {
        controls.append(
          btn(t("claim.action.park"), "sandbox-btn sandbox-btn-quiet working-claim-park-btn", () => {
            void this.runAction(
              inquiryId,
              { kind: "park", claim_id: claim.claim_id },
              t("claim.toast.parked"),
            );
          }),
        );
      }
      top.append(controls);

      item.append(top, el("p", "working-claim-item-text", claim.user_claim));
      if (claim.active_probe) {
        item.append(el("p", "working-claim-item-sub", `${t("claim.block.activeProbe")}：${claim.active_probe}`));
      } else if (claim.gap_note) {
        item.append(el("p", "working-claim-item-sub", `${t("claim.block.gapNote")}：${claim.gap_note}`));
      }
      const promotedIds = claim.promoted_object_ids ?? [];
      if (claim.status === "promoted" && promotedIds.length > 0) {
        const promotedRow = el("div", "working-claim-promoted-links");
        promotedRow.append(
          el("span", "working-claim-item-sub", t("claim.section.promotedObjects", { count: promotedIds.length })),
        );
        if (this.hooks.onLocateMapObject) {
          promotedIds.slice(0, 6).forEach((objectId, idx) => {
            const loc = btn(
              t("claim.section.locateObject", { index: idx + 1 }),
              "sandbox-btn sandbox-btn-quiet working-claim-locate-btn",
              () => this.hooks.onLocateMapObject?.(objectId),
            );
            loc.title = objectId;
            promotedRow.append(loc);
          });
        }
        item.append(promotedRow);
      }
      list.append(item);
    }
    section.append(list);
    return section;
  }
}
