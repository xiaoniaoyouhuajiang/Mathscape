/**
 * Commit status components — loading, success, and error states shown in the
 * Inspector panel during and after a map change commit.
 */
import type { CommitReceipt } from "./types";
import { t } from "../i18n";

/**
 * Render a "committing…" loading state that blocks the Inspector.
 */
export function renderCommitting(host: HTMLElement): void {
  host.replaceChildren();
  const wrapper = document.createElement("div");
  wrapper.className = "commit-status commit-status--loading";
  const spinner = document.createElement("div");
  spinner.className = "commit-spinner";
  const text = document.createElement("p");
  text.textContent = t("mapEdit.commit.loading");
  wrapper.append(spinner, text);
  host.append(wrapper);
}

/**
 * Render a success receipt after a commit completes.
 */
export function renderCommitSuccess(
  host: HTMLElement,
  receipt: CommitReceipt,
  onDismiss: () => void,
): void {
  host.replaceChildren();
  const wrapper = document.createElement("div");
  wrapper.className = "commit-status commit-status--success";

  const heading = document.createElement("span");
  heading.className = "eyebrow";
  heading.textContent = t("mapEdit.commit.successHeading");
  wrapper.append(heading);

  const badge = document.createElement("div");
  badge.className = "impact-status impact-status--ready";
  badge.textContent = t("mapEdit.commit.successBadge");
  wrapper.append(badge);

  // Summary
  const created = receipt.objects.filter((o) => o.action === "create").length;
  const revised = receipt.objects.filter((o) => o.action === "revise").length;
  const retired = receipt.objects.filter((o) => o.action === "retire").length;
  const parts: string[] = [];
  if (created > 0) parts.push(t("mapEdit.commit.created", { count: created }));
  if (revised > 0) parts.push(t("mapEdit.commit.revised", { count: revised }));
  if (retired > 0) parts.push(t("mapEdit.commit.retired", { count: retired }));
  const summary = document.createElement("p");
  summary.className = "form-note";
  summary.textContent = parts.length > 0 ? parts.join(t("mapEdit.commit.sep")) : t("mapEdit.commit.noChanges");
  wrapper.append(summary);

  // Commit ID
  const idRow = document.createElement("code");
  idRow.className = "identifier-value";
  idRow.textContent = receipt.commit_id;
  idRow.title = receipt.commit_id;
  wrapper.append(idRow);

  const dismiss = document.createElement("button");
  dismiss.type = "button";
  dismiss.className = "parse-button";
  dismiss.textContent = t("mapEdit.commit.done");
  dismiss.onclick = onDismiss;
  wrapper.append(dismiss);

  host.append(wrapper);
}

/**
 * Render an error state with retry/cancel options.
 */
export function renderCommitError(
  host: HTMLElement,
  error: string,
  onRetry: () => void,
  onCancel: () => void,
): void {
  host.replaceChildren();
  const wrapper = document.createElement("div");
  wrapper.className = "commit-status commit-status--error";

  const heading = document.createElement("span");
  heading.className = "eyebrow";
  heading.textContent = t("mapEdit.commit.failHeading");

  const badge = document.createElement("div");
  badge.className = "impact-status impact-status--conflicted";
  badge.textContent = t("mapEdit.commit.failBadge");

  const msg = document.createElement("p");
  msg.className = "detail-error";
  msg.textContent = error;

  const actions = document.createElement("div");
  actions.className = "edit-actions";
  const retryButton = document.createElement("button");
  retryButton.type = "button";
  retryButton.className = "parse-button";
  retryButton.textContent = t("mapEdit.commit.retry");
  retryButton.onclick = onRetry;
  const cancelButton = document.createElement("button");
  cancelButton.type = "button";
  cancelButton.className = "retire-button cancel-button";
  cancelButton.textContent = t("mapEdit.cancel");
  cancelButton.onclick = onCancel;
  actions.append(retryButton, cancelButton);

  wrapper.append(heading, badge, msg, actions);
  host.append(wrapper);
}
