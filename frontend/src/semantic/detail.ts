/**
 * Inspector 里的语义对象详情：共享对象、对齐线、一笔账、约定卡。
 *
 * 同时支持已接受对象与沙箱暂存（`〔未审批〕`）语义对象：
 * - 暂存对象完整展示 KaTeX 公式、参数对照与修改前后差异，不再隐藏为空壳；
 * - 用户专用的对象级按钮（审阅对齐线、结账）走普通地图编辑命令（plan → commit），
 *   仅对已接受对象开放，与「接受提案」严格分开。
 */
import { textElement } from "../core/dom";
import { eventBus } from "../core/events";
import { t } from "../i18n";
import {
  acknowledgeObjectReviewWarning,
  commitMapChange,
  generateRequestId,
  getEditContext,
  planMapChange,
} from "../map-edit/api";
import type { ObjectOwnership, UserChangeOperation } from "../map-edit/types";
import { markdownRenderer } from "../reader/markdown";
import type { SemanticObjectDetail } from "./api";
import { feedbackButton } from "./feedback";
import {
  agentReviewBadgeDisplay,
  alignmentPlainLabel,
  alignmentStatusLabel,
  baselineStatusLabel,
  debtStatusLabel,
  E3_PROPOSAL_KINDS,
  e3PlainLabel,
  E4_PROPOSAL_KINDS,
  e4PlainLabel,
  entityPlainLabel,
  failureModeLabel,
  formatAlignmentSource,
  lostDirectionLabel,
  ownershipBadgeDisplay,
  PROOF_LOCAL_PROPOSAL_KINDS,
  proofLocalPlainLabel,
  relationLabel,
  representationBindingPlainLabel,
  semanticObjectNoun,
} from "./labels";
import {
  computePayloadRevisionDiff,
  formatTermIndexEntry,
  renderE3CardBody,
  renderE4CardBody,
  renderFieldDiffTable,
  renderLocalSymbolsCard,
  renderMathNode,
  renderProofLocalCardBody,
  renderRepresentationCoreCardBody,
  renderSemanticEntityCardBody,
  renderSymbolMapTable,
} from "./semantic-diff";

type Json = Record<string, unknown>;
const str = (value: unknown): string | null => (typeof value === "string" ? value : null);
const arr = (value: unknown): Json[] =>
  Array.isArray(value) ? value.filter((v): v is Json => v !== null && typeof v === "object") : [];

const sharedMd = markdownRenderer();

export interface SemanticDetailDeps {
  showToast: (message: string, kind: "success" | "error") => void;
  /** 地图已改变（用户审阅 / 结账 / 核对之后）。 */
  refresh: () => Promise<void>;
  /** 「重新核对 mathlib 名称」。 */
  recheck: () => Promise<void>;
  /** 选中另一个地图对象。 */
  focusObject?: (objectId: string) => void;
}

function row(term: string, value: string | HTMLElement): HTMLElement {
  const item = document.createElement("div");
  item.className = "semantic-row";
  item.append(textElement("span", "semantic-term", term));
  if (typeof value === "string") item.append(textElement("span", "semantic-value", value));
  else item.append(value);
  return item;
}

function title(detail: SemanticObjectDetail, id: string | null): string {
  if (!id) return "—";
  return detail.titles[id] ?? (id.length > 36 ? `${id.slice(0, 28)}…` : id);
}

/** 约定卡：每条约定一行，支持 KaTeX 渲染，显示原文说法、是否明说。 */
export function conventionsCard(conventions: Json[], heading: string): HTMLElement {
  const card = textElement("section", "semantic-card semantic-dialect-card", "");
  card.append(textElement("h4", "", heading));
  if (conventions.length === 0) card.append(textElement("p", "semantic-muted", t("semantic.detail.noConventions")));
  for (const convention of conventions) {
    const line = document.createElement("div");
    line.className = "semantic-convention";
    line.append(renderMathNode(sharedMd, str(convention.text) ?? "—", "semantic-markdown"));
    const tags: string[] = [];
    if (convention.explicitness === "explicit") tags.push(t("semantic.detail.explicit"));
    else if (convention.explicitness === "inherited") tags.push(t("semantic.detail.inherited"));
    else if (convention.explicitness) tags.push(t("semantic.detail.inferred"));
    if (convention.basis === "mathlib") tags.push(t("semantic.detail.byMathlib"));
    if (tags.length) line.append(textElement("small", "semantic-tag", tags.join(" · ")));
    card.append(line);
  }
  return card;
}

/** 一笔账的徽章：暗金虚线；已还清时金色实线。 */
export function debtBadge(debt: Json): HTMLElement {
  const status = str(debt.status) ?? "open";
  const badge = textElement("article", `semantic-debt-badge status-${status}`, "");
  const titleEl = renderMathNode(sharedMd, str(debt.obligation) ?? t("semantic.kind.debt"), "semantic-debt-title semantic-markdown");
  badge.append(
    titleEl,
    textElement("span", "semantic-debt-status", debtStatusLabel(status)),
  );
  const meta = [
    str(debt.quantifier),
    debt.failure_mode ? t("semantic.detail.failureIfUnpaid", { mode: failureModeLabel(str(debt.failure_mode)) }) : null,
  ].filter(Boolean) as string[];
  if (meta.length) badge.append(textElement("small", "semantic-debt-meta", meta.join(" · ")));
  return badge;
}

async function runUserOperation(
  objectId: string,
  build: (revision: string) => UserChangeOperation,
  reason: string,
  deps: SemanticDetailDeps,
): Promise<void> {
  try {
    const context = await getEditContext(objectId);
    const request = {
      request_id: generateRequestId(),
      base_commit: context.base_commit,
      reason,
      operations: [build(context.current_revision)],
    };
    const plan = await planMapChange(request);
    if (plan.status !== "ready") {
      deps.showToast(plan.diagnostics.map((item) => item.message).join(t("review.sep.semi")) || t("semantic.detail.cannotWrite"), "error");
      return;
    }
    await commitMapChange(request, plan.plan_fingerprint);
    deps.showToast(t("semantic.detail.writtenToast"), "success");
    await deps.refresh();
  } catch (error) {
    deps.showToast(error instanceof Error ? error.message : String(error), "error");
  }
}

function actionButton(label: string, handler: () => void, className = "parse-button"): HTMLButtonElement {
  const button = textElement("button", className, label);
  button.type = "button";
  button.onclick = handler;
  return button;
}

/** 地图对象的归属标记（由你确认 / 由你修改 / 批量接受）；不提升可信度。 */
export function renderOwnershipBadge(ownership: ObjectOwnership): HTMLElement {
  const view = ownershipBadgeDisplay(ownership);
  const badge = textElement("span", `ownership-badge is-${view.variant}`, view.label);
  badge.dataset.ownershipMode = ownership.decisionMode;
  badge.title = view.title;
  return badge;
}

/**
 * 渲染已接受地图对象的完整归属与 C2 状态区：
 * - 三态分离：双方已收敛（静默消标） / 用户亲改·待小π复核 / 含小π反例警告；
 * - 若由共识草稿编译而来，展示可折叠的「源自共识草稿」溯源与回跳原问题入口。
 */
export function renderOwnershipSection(
  objectId: string,
  ownership: ObjectOwnership,
  showToast?: (message: string, kind: "success" | "error") => void,
): HTMLElement {
  const wrap = textElement("div", "ownership-section", "");
  const rowEl = textElement("div", "ownership-badge-row", "");
  rowEl.append(renderOwnershipBadge(ownership));

  let reviewState = ownership.agentReview ?? null;
  let reviewBadgeEl: HTMLElement | null = null;
  const syncReviewBadge = () => {
    reviewBadgeEl?.remove();
    reviewBadgeEl = null;
    const reviewBadge = agentReviewBadgeDisplay(reviewState);
    if (reviewBadge) {
      reviewBadgeEl = textElement("span", `ownership-badge is-${reviewBadge.variant}`, reviewBadge.label);
      reviewBadgeEl.dataset.agentReviewStatus = reviewState?.status ?? "";
      reviewBadgeEl.title = reviewBadge.title;
      rowEl.append(reviewBadgeEl);
    }
  };
  syncReviewBadge();

  if (ownership.originDraft) {
    const chip = textElement("span", "ownership-badge is-origin-draft", t("ownership.originDraftChip"));
    chip.title = ownership.originDraft.userClaim;
    rowEl.append(chip);
  }
  wrap.append(rowEl);

  const insertPrompt = (text: string) => {
    let accepted = false;
    eventBus.emit("insert-agent-feedback", { text, accept: () => { accepted = true; } });
    if (accepted) {
      eventBus.emit("reopen-sandbox-dialogue", { tab: "dialogue" });
      showToast?.(t("ownership.review.feedbackInserted"), "success");
    } else {
      showToast?.(t("ownership.review.feedbackNoChat"), "error");
    }
  };

  if (reviewState?.status === "pending_agent_review") {
    const fields = (reviewState.amendedFields ?? []).join(", ");
    const card = textElement("div", "ownership-review-card is-pending", "");
    card.append(textElement("p", "ownership-review-text", t("ownership.review.pendingNote", { fields: fields || "…" })));
    const actions = textElement("div", "ownership-review-actions", "");
    actions.append(
      actionButton(t("ownership.review.askNow"), () => {
        insertPrompt(
          `${t("ownership.review.askNowPrompt", {
            id: objectId,
            rev: reviewState?.objectRevision ?? "",
            fields: fields || "…",
          })}\n`,
        );
      }, "parse-button ownership-review-btn"),
    );
    card.append(actions);
    wrap.append(card);
  } else if (reviewState?.status === "counterexample_warning") {
    const card = textElement("div", "ownership-review-card is-counterexample", "");
    card.append(
      textElement("strong", "ownership-review-heading", t("ownership.review.counterexampleHeading")),
      textElement("p", "ownership-review-text", reviewState.counterexampleSummary ?? ""),
    );
    if (reviewState.evidenceRef) {
      card.append(
        textElement(
          "p",
          "ownership-review-meta",
          t("ownership.review.counterexampleEvidence", { ref: reviewState.evidenceRef }),
        ),
      );
    }
    const actions = textElement("div", "ownership-review-actions", "");
    if (reviewState.userAcknowledged) {
      actions.append(textElement("span", "ownership-review-acked", t("ownership.review.keepWarningAcked")));
    } else {
      const keepBtn = actionButton(t("ownership.review.keepWarningBtn"), () => {
        keepBtn.disabled = true;
        void acknowledgeObjectReviewWarning(objectId)
          .then((updated) => {
            reviewState = updated;
            syncReviewBadge();
            keepBtn.replaceWith(textElement("span", "ownership-review-acked", t("ownership.review.keepWarningAcked")));
          })
          .catch((error) => {
            keepBtn.disabled = false;
            showToast?.(error instanceof Error ? error.message : String(error), "error");
          });
      }, "parse-button ownership-review-btn");
      actions.append(keepBtn);
    }
    actions.append(
      actionButton(t("ownership.review.discussBtn"), () => {
        insertPrompt(
          `${t("ownership.review.discussPrompt", {
            id: objectId,
            summary: reviewState?.counterexampleSummary ?? "",
          })}\n`,
        );
      }, "parse-button ownership-review-btn"),
    );
    card.append(actions);
    wrap.append(card);
  }

  if (ownership.originDraft) {
    const draft = ownership.originDraft;
    const details = document.createElement("details");
    details.className = "ownership-origin-draft";
    details.append(textElement("summary", "", t("ownership.originDraftChip")));
    const body = textElement("div", "ownership-origin-draft-body", "");
    body.append(textElement("p", "ownership-origin-draft-line", t("review.colonPair", { label: t("review.originDraft.userClaim"), value: draft.userClaim })));
    if (draft.agentMirror) {
      body.append(textElement("p", "ownership-origin-draft-line", t("review.colonPair", { label: t("review.originDraft.agentMirror"), value: draft.agentMirror })));
    }
    if (draft.gapNote) {
      body.append(textElement("p", "ownership-origin-draft-line", t("review.colonPair", { label: t("review.originDraft.gapNote"), value: draft.gapNote })));
    }
    if (draft.inkSnapshotId) {
      body.append(
        textElement(
          "p",
          "ownership-origin-draft-meta",
          t("review.originDraft.ink", { label: draft.inkLabel?.trim() || draft.inkSnapshotId }),
        ),
      );
    }
    const backBtn = actionButton(t("ownership.originDraftBack"), () => {
      eventBus.emit("reopen-sandbox-dialogue", { tab: "inquiries", inquiryId: draft.inquiryId });
    }, "parse-button ownership-review-btn");
    body.append(backBtn);
    details.append(body);
    wrap.append(details);
  }

  return wrap;
}

/** 渲染一个语义对象。返回的元素直接放进 Inspector。 */
export function renderSemanticDetail(detail: SemanticObjectDetail, deps: SemanticDetailDeps): HTMLElement {
  const root = textElement("section", `semantic-detail kind-${detail.kind}`, "");
  root.setAttribute("aria-label", semanticObjectNoun(detail.kind));
  const p = detail.payload;
  const retired = detail.lifecycle !== "active";
  const isStaged = Boolean(detail.staged);
  if (!isStaged && detail.ownership) {
    root.append(renderOwnershipSection(detail.object_id, detail.ownership, deps.showToast));
  }
  const resolveTitle = (id: string | null) => title(detail, id);
  const feedback = (name: string, extra: string | null = null) =>
    feedbackButton(
      { noun: semanticObjectNoun(detail.kind), name, detail: extra, id: detail.object_id },
      (inserted) =>
        deps.showToast(
          inserted ? t("semantic.detail.feedbackInserted") : t("semantic.detail.feedbackNoChat"),
          inserted ? "success" : "error",
        ),
    );

  // 若该对象是暂存 edit（替换已接受版本），直接在顶部可展开展示前后字段差异
  if (detail.staged?.accepted_payload) {
    const diffs = computePayloadRevisionDiff(detail.kind, detail.staged.accepted_payload, p, resolveTitle);
    const diffDetails = document.createElement("details");
    diffDetails.className = "semantic-staged-diff";
    diffDetails.open = true;
    diffDetails.append(
      textElement("summary", "", t("semantic.detail.stagedDiffSummary", { count: diffs.length })),
      renderFieldDiffTable(diffs, sharedMd, t("semantic.detail.stagedDiffCaption")),
    );
    root.append(diffDetails);
  }

  if (detail.kind === "SemanticEntity") {
    const name = entityPlainLabel(p);
    root.append(renderSemanticEntityCardBody(sharedMd, p, resolveTitle));
    const baseline = p.mathlib_baseline as Json | null | undefined;
    const checked = baseline?.checked as Json | undefined;
    if (checked) {
      const checkInfo = textElement("section", "semantic-card semantic-baseline-check", "");
      checkInfo.append(
        row(t("semantic.common.checkedAt"), `profile ${str(checked.profile_id) ?? "?"} · mathlib ${str(checked.mathlib_version) ?? "?"}`),
      );
      if (str(checked.location)) checkInfo.append(row(t("semantic.common.sourceLoc"), str(checked.location)!));
      root.append(checkInfo);
    }
    if (!isStaged) {
      const recheckWrap = textElement("div", "semantic-actions", "");
      const recheck = actionButton(t("semantic.common.recheckBtn"), () => {
        recheck.disabled = true;
        void deps.recheck().finally(() => {
          recheck.disabled = false;
        });
      });
      recheckWrap.append(
        recheck,
        textElement("p", "semantic-muted", baseline && str(baseline.decl)
          ? t("semantic.detail.recheckStatusLong", { status: baselineStatusLabel(str(baseline.status) ?? "unchecked") })
          : t("semantic.detail.recheckAllLong")),
      );
      root.append(recheckWrap);
    } else {
      root.append(textElement("p", "semantic-muted", t("semantic.detail.stagedEntityHint")));
    }
    root.append(feedback(name));
  }

  if (detail.kind === "Alignment") {
    const plain = alignmentPlainLabel(p);
    root.append(
      row(t("semantic.common.plainLabel"), plain),
      row(t("semantic.detail.relation"), relationLabel(str(p.relation))),
      row(t("semantic.detail.source"), formatAlignmentSource(p.source, resolveTitle)),
      row(t("semantic.kind.shared_entity"), resolveTitle(str(p.target))),
      row(t("semantic.detail.status"), alignmentStatusLabel(str(p.status))),
    );
    if (str(p.plain_note)) {
      root.append(row(t("semantic.detail.extraNote"), renderMathNode(sharedMd, str(p.plain_note)!, "semantic-value semantic-markdown")));
    }
    const targetBranches = Array.isArray(p.target_branches)
      ? p.target_branches.map(str).filter((v): v is string => !!v)
      : [];
    if (targetBranches.length > 0) {
      root.append(row(t("semantic.s2.targetBranches"), targetBranches.join(", ")));
    }
    const targetGuards = Array.isArray(p.target_guards)
      ? p.target_guards.map(str).filter((v): v is string => !!v)
      : [];
    if (targetGuards.length > 0) {
      root.append(row(t("semantic.e3.targetGuards"), targetGuards.join(", ")));
    }
    if (str(p.theory_adapter)) {
      root.append(row(t("semantic.e3.theoryAdapter"), resolveTitle(str(p.theory_adapter))));
    }
    const alignEvRefs = Array.isArray(p.evidence_refs)
      ? p.evidence_refs.map(str).filter((v): v is string => !!v)
      : [];
    if (alignEvRefs.length > 0) {
      root.append(row(t("semantic.e2.evidenceRefs"), alignEvRefs.map(resolveTitle).join(" / ")));
    }
    const params = arr(p.parameter_map);
    if (params.length) {
      const table = textElement("table", "semantic-table", "");
      table.append(Object.assign(document.createElement("caption"), { textContent: t("semantic.detail.paramMapCaption") }));
      for (const entry of params) {
        const tr = document.createElement("tr");
        const srcText = `${str(entry.source) ?? ""}${str(entry.source_range) ? t("review.amend.reasonParen", { reason: str(entry.source_range)! }) : ""}`;
        const dstText = `${str(entry.target) ?? ""}${str(entry.target_range) ? t("review.amend.reasonParen", { reason: str(entry.target_range)! }) : ""}`;
        tr.append(
          renderMathNode(sharedMd, srcText, "semantic-td-cell"),
          textElement("td", "", "↔"),
          renderMathNode(sharedMd, dstText, "semantic-td-cell"),
          renderMathNode(sharedMd, str(entry.map) ?? "", "semantic-td-cell"),
        );
        table.append(tr);
      }
      root.append(table);
    }
    const terms = arr(p.term_index_map);
    if (terms.length) {
      const termTexts = terms.map(formatTermIndexEntry).join(t("review.sep.semi"));
      root.append(row(t("semantic.detail.termIndexRow"), renderMathNode(sharedMd, termTexts, "semantic-value semantic-markdown")));
    }
    const lost = arr(p.lost_information);
    if (lost.length) {
      root.append(textElement("h4", "", t("semantic.detail.lostHeading")));
      const ul = textElement("ul", "semantic-list", "");
      for (const item of lost) {
        const li = document.createElement("li");
        const head = `${str(item.short) ?? ""}${item.direction ? t("review.amend.reasonParen", { reason: lostDirectionLabel(str(item.direction)) }) : ""}`;
        li.append(textElement("strong", "", head));
        if (str(item.claim)) li.append(renderMathNode(sharedMd, str(item.claim)!, "semantic-markdown"));
        if (str(item.see_also)) li.append(textElement("small", "semantic-muted", t("semantic.detail.seeAlso", { target: resolveTitle(str(item.see_also)) })));
        ul.append(li);
      }
      root.append(ul);
    }
    const assumptions = arr(p.required_assumptions);
    if (assumptions.length) {
      root.append(textElement("h4", "", t("semantic.detail.requiredAssumptions")));
      const ul = textElement("ul", "semantic-list", "");
      for (const item of assumptions) {
        const li = document.createElement("li");
        li.append(renderMathNode(sharedMd, str(item.text) ?? "", "semantic-markdown"));
        if (str(item.debt)) li.append(textElement("small", "semantic-muted", t("semantic.detail.linkedDebt", { target: resolveTitle(str(item.debt)) })));
        ul.append(li);
      }
      root.append(ul);
    }
    if (!retired && !isStaged) {
      const actions = textElement("div", "semantic-actions", "");
      actions.append(textElement("span", "semantic-muted", t("semantic.detail.alignReviewPrompt")));
      const review = (status: string, label: string) =>
        actionButton(label, () =>
          void runUserOperation(
            detail.object_id,
            (revision) => ({
              operation: "set_alignment_review",
              object_id: detail.object_id,
              expected_revision: revision,
              status,
              note: null,
            }),
            t("semantic.detail.alignReviewReason", { label }),
            deps,
          ),
        );
      actions.append(
        review("semantically_reviewed", t("semantic.common.reviewedBtn")),
        review("accepted", t("semantic.common.acceptedBtn")),
        review("rejected", t("semantic.common.rejectedBtn")),
      );
      root.append(actions);
    } else if (isStaged) {
      root.append(textElement("p", "semantic-muted", t("semantic.detail.stagedAlignHint")));
    }
    root.append(feedback(str(p.map_label) ?? plain, plain));
  }

  if (detail.kind === "Debt") {
    root.append(debtBadge(p));
    root.append(row(t("semantic.detail.attachedTo"), resolveTitle(str(p.attached_to))));
    if (str(p.failure_note)) {
      root.append(row(t("semantic.detail.riskNote"), renderMathNode(sharedMd, str(p.failure_note)!, "semantic-value semantic-markdown")));
    }
    if (str(p.payoff_hint)) {
      root.append(row(t("semantic.detail.howToPay"), renderMathNode(sharedMd, str(p.payoff_hint)!, "semantic-value semantic-markdown")));
    }
    const paidBy = arr(p.paid_by).map((ref) => resolveTitle(str(ref.ref)));
    if (paidBy.length) root.append(row(t("semantic.detail.paidBy"), paidBy.join(t("review.sep.list"))));
    const status = str(p.status);
    if (!retired && status !== "obsolete" && !isStaged) {
      const actions = textElement("div", "semantic-actions", "");
      const settle = (settlement: "paid" | "waived" | "open", label: string, note: string | null = null) =>
        void runUserOperation(
          detail.object_id,
          (revision) => ({
            operation: "set_debt_settlement",
            object_id: detail.object_id,
            expected_revision: revision,
            settlement,
            note,
          }),
          t("semantic.detail.settleReason", { label }),
          deps,
        );
      if (status === "claimed_paid") {
        const confirmLabel = t("semantic.detail.confirmPaid");
        actions.append(actionButton(confirmLabel, () => settle("paid", confirmLabel)));
      }
      if (status === "open" || status === "claimed_paid") {
        actions.append(
          actionButton(t("semantic.detail.waiveBtn"), () => {
            const note = window.prompt(t("semantic.detail.waivePrompt"));
            if (note && note.trim()) settle("waived", t("semantic.detail.waiveLabel"), note.trim());
          }),
        );
      }
      if (status !== "open") {
        const reopenLabel = t("semantic.detail.reopenDebt");
        actions.append(actionButton(reopenLabel, () => settle("open", reopenLabel)));
      }
      root.append(actions);
    } else if (isStaged) {
      root.append(textElement("p", "semantic-muted", t("semantic.detail.stagedDebtHint")));
    }
    root.append(feedback(str(p.obligation) ?? t("semantic.kind.debt")));
  }

  if (detail.kind === "DialectScope") {
    root.append(row(t("semantic.detail.appliesTo"), t("semantic.detail.appliesToValue", { target: resolveTitle(str(p.anchor_unit)) })));
    root.append(conventionsCard(arr(p.conventions), str(p.label) ?? t("semantic.kind.dialect_scope")));
    const localSymbols = arr(p.local_symbols);
    if (localSymbols.length > 0) {
      root.append(renderLocalSymbolsCard(sharedMd, localSymbols));
    }
    root.append(feedback(str(p.label) ?? t("semantic.kind.dialect_scope")));
  }

  if (detail.kind === "RepresentationCore") {
    const name = entityPlainLabel(p);
    root.append(renderRepresentationCoreCardBody(sharedMd, p, resolveTitle));
    const baseline = p.mathlib_baseline as Json | null | undefined;
    const checked = baseline?.checked as Json | undefined;
    if (checked) {
      const checkInfo = textElement("section", "semantic-card semantic-baseline-check", "");
      checkInfo.append(
        row(t("semantic.common.checkedAt"), `profile ${str(checked.profile_id) ?? "?"} · mathlib ${str(checked.mathlib_version) ?? "?"}`),
      );
      if (str(checked.location)) checkInfo.append(row(t("semantic.common.sourceLoc"), str(checked.location)!));
      root.append(checkInfo);
    }
    if (!isStaged) {
      const recheckWrap = textElement("div", "semantic-actions", "");
      const recheck = actionButton(t("semantic.common.recheckBtn"), () => {
        recheck.disabled = true;
        void deps.recheck().finally(() => {
          recheck.disabled = false;
        });
      });
      recheckWrap.append(
        recheck,
        textElement(
          "p",
          "semantic-muted",
          baseline && str(baseline.decl)
            ? t("semantic.common.recheckStatusHint", { status: baselineStatusLabel(str(baseline.status) ?? "unchecked") })
            : t("semantic.common.recheckAllHint"),
        ),
      );
      root.append(recheckWrap);
    } else {
      root.append(textElement("p", "semantic-muted", t("semantic.s3.stagedCoreHint")));
    }
    root.append(feedback(name));
  }

  if (detail.kind === "RepresentationBinding") {
    const plain = representationBindingPlainLabel(p);
    root.append(
      row(t("semantic.common.plainLabel"), plain),
      row(t("semantic.s3.dialectScope"), resolveTitle(str(p.dialect_scope))),
      row(t("semantic.s3.representationCore"), resolveTitle(str(p.representation))),
      row(t("semantic.common.baselineStatus"), alignmentStatusLabel(str(p.status))),
    );
    if (str(p.plain_note)) {
      root.append(row(t("semantic.s3.noteCol"), renderMathNode(sharedMd, str(p.plain_note)!, "semantic-value semantic-markdown")));
    }
    if (str(p.theory_adapter)) {
      root.append(row(t("semantic.e3.theoryAdapter"), resolveTitle(str(p.theory_adapter))));
    }
    if (str(p.operational_profile)) {
      root.append(row(t("semantic.e3.operationalProfile"), resolveTitle(str(p.operational_profile))));
    }
    const rbEvRefs = Array.isArray(p.evidence_refs)
      ? p.evidence_refs.map(str).filter((v): v is string => !!v)
      : [];
    if (rbEvRefs.length > 0) {
      root.append(row(t("semantic.e2.evidenceRefs"), rbEvRefs.map(resolveTitle).join(" / ")));
    }
    const symbolMap = arr(p.symbol_map);
    if (symbolMap.length > 0) {
      root.append(renderSymbolMapTable(sharedMd, symbolMap));
    }
    const adaptations = arr(p.index_and_domain_adaptations);
    if (adaptations.length > 0) {
      root.append(textElement("h4", "", t("semantic.s3.adaptationsHeading")));
      const ul = textElement("ul", "semantic-list", "");
      for (const ad of adaptations) {
        if (!str(ad.text)) continue;
        const li = document.createElement("li");
        li.append(renderMathNode(sharedMd, str(ad.text)!, "semantic-markdown"));
        ul.append(li);
      }
      root.append(ul);
    }
    const lost = arr(p.lost_information);
    if (lost.length > 0) {
      const ul = textElement("ul", "semantic-list", "");
      for (const entry of lost) {
        const li = document.createElement("li");
        const head = `${str(entry.short) ?? ""}${entry.direction ? ` (${lostDirectionLabel(str(entry.direction))})` : ""}`;
        li.append(textElement("strong", "", head));
        if (str(entry.claim)) li.append(renderMathNode(sharedMd, str(entry.claim)!, "semantic-markdown"));
        ul.append(li);
      }
      root.append(ul);
    }
    if (!retired && !isStaged) {
      const actions = textElement("div", "semantic-actions", "");
      actions.append(textElement("span", "semantic-muted", t("semantic.common.reviewPrompt")));
      const review = (status: string, label: string) =>
        actionButton(label, () =>
          void runUserOperation(
            detail.object_id,
            (revision) => ({
              operation: "set_representation_binding_review",
              object_id: detail.object_id,
              expected_revision: revision,
              status,
              note: null,
            }),
            t("semantic.s3.reviewBindingReason", { label }),
            deps,
          ),
        );
      actions.append(
        review("semantically_reviewed", t("semantic.common.reviewedBtn")),
        review("accepted", t("semantic.common.acceptedBtn")),
        review("rejected", t("semantic.common.rejectedBtn")),
      );
      root.append(actions);
    } else if (isStaged) {
      root.append(textElement("p", "semantic-muted", t("semantic.s3.stagedBindingHint")));
    }
    root.append(feedback(str(p.map_label) ?? plain, plain));
  }

  if (
    detail.kind === "ProofContext" ||
    detail.kind === "ProofState" ||
    detail.kind === "ProofTransition" ||
    detail.kind === "ExpressionCandidate"
  ) {
    const label = proofLocalPlainLabel(detail.kind, p);
    const snake =
      detail.kind === "ProofContext"
        ? "proof_context"
        : detail.kind === "ProofState"
          ? "proof_state"
          : detail.kind === "ProofTransition"
            ? "proof_transition"
            : "expression_candidate";
    root.append(renderProofLocalCardBody(sharedMd, snake, p, resolveTitle, detail.effective_assumptions ?? undefined));
    if (PROOF_LOCAL_PROPOSAL_KINDS.has(snake)) {
      root.append(feedback(label));
    }
  }

  if (
    detail.kind === "Evidence" ||
    detail.kind === "OperationalProfile" ||
    detail.kind === "TheoryAdapter"
  ) {
    const label = e3PlainLabel(detail.kind, p);
    const snake =
      detail.kind === "Evidence"
        ? "evidence"
        : detail.kind === "OperationalProfile"
          ? "operational_profile"
          : "theory_adapter";
    root.append(renderE3CardBody(sharedMd, snake, p, resolveTitle));
    if (E3_PROPOSAL_KINDS.has(snake)) {
      root.append(feedback(label));
    }
  }

  if (
    detail.kind === "Inference" ||
    detail.kind === "Transport" ||
    detail.kind === "Macro"
  ) {
    const label = e4PlainLabel(detail.kind, p);
    const snake =
      detail.kind === "Inference"
        ? "inference"
        : detail.kind === "Transport"
          ? "transport"
          : "macro";
    root.append(renderE4CardBody(sharedMd, snake, p, resolveTitle, detail.reuse_sites ?? undefined));
    if (E4_PROPOSAL_KINDS.has(snake)) {
      root.append(feedback(label));
    }
  }

  if (detail.debts.length) {
    root.append(textElement("h4", "", t("semantic.detail.attachedDebtsHeading", { count: detail.debts.length })));
    for (const debt of detail.debts) {
      const badge = debtBadge(debt);
      if (deps.focusObject) {
        badge.tabIndex = 0;
        badge.onclick = () => deps.focusObject?.(debt.object_id);
      }
      root.append(badge);
    }
  }
  root.append(
    textElement("p", "semantic-muted semantic-trust-note", t("semantic.detail.trustDisclaimer")),
  );
  return root;
}
