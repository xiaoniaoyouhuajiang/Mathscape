/**
 * Discard confirmation shared by the batch dialog and the review workspace:
 * lists who a discard touches before anything happens. Default (unchecked)
 * turns the dependents 「阻塞」; checking 「连带丢弃」 discards them too.
 */
import { t } from "../i18n";
import { titleOf, type PendingChangeSet } from "./proposal-model";

export interface DiscardChoice { cascade: boolean }

export interface ItemRejectChoice {
  reason: string | null;
  cascadeExternal: boolean;
}

export interface ItemRejectPreview {
  version: number;
  roots: { ref: string; title: string }[];
  cascaded: { ref: string; title: string }[];
  remainingCount: number;
  externalDependents: PendingChangeSet[];
}

export function renderDiscardConfirm(
  preview: { roots: PendingChangeSet[]; dependents: PendingChangeSet[] },
  done: (choice: DiscardChoice | null) => void,
): HTMLElement {
  const names = (items: PendingChangeSet[]) => items.map(item => `${titleOf(item)} v${item.version}`).join("、");
  const box = document.createElement("div");
  box.className = "proposal-discard-confirm";
  box.setAttribute("role", "alertdialog");
  const lead = document.createElement("p");
  lead.textContent = `将丢弃：${names(preview.roots)}。丢弃只改提案状态，不写正式地图。`;
  box.append(lead);
  const cascade = document.createElement("input");
  cascade.type = "checkbox";
  if (preview.dependents.length) {
    const dependents = document.createElement("p");
    dependents.className = "proposal-discard-dependents";
    dependents.textContent = `依赖它们的提案（${preview.dependents.length} 个，含间接依赖）：${names(preview.dependents)}`;
    const label = document.createElement("label");
    label.className = "proposal-discard-cascade";
    label.append(cascade, document.createTextNode(" 连带丢弃这些依赖提案（不勾选则它们转为「阻塞」，等待 Agent 重新提交）"));
    box.append(dependents, label);
  } else {
    const none = document.createElement("p");
    none.className = "proposal-discard-dependents";
    none.textContent = "没有其他提案依赖它们。";
    box.append(none);
  }
  const actions = document.createElement("div");
  actions.className = "proposal-discard-actions";
  const cancel = document.createElement("button");
  cancel.type = "button";
  cancel.textContent = "取消";
  cancel.onclick = () => done(null);
  const confirm = document.createElement("button");
  confirm.type = "button";
  confirm.className = "review-danger";
  confirm.textContent = "确认丢弃";
  confirm.onclick = () => done({ cascade: cascade.checked });
  actions.append(cancel, confirm);
  box.append(actions);
  return box;
}

/**
 * Inline confirmation for item-level rejection (D17): previews selected atoms,
 * transitive intra-version dependents rejected together, split remainder count,
 * affected downstream proposals, and an optional rejection reason.
 */
export function renderItemRejectConfirm(
  preview: ItemRejectPreview,
  done: (choice: ItemRejectChoice | null) => void,
): HTMLElement {
  const box = document.createElement("div");
  box.className = "proposal-discard-confirm proposal-item-reject-confirm";
  box.setAttribute("role", "alertdialog");

  const lead = document.createElement("p");
  lead.textContent = t("review.items.rejectLead", {
    count: preview.roots.length,
    items: preview.roots.map(item => item.title).join("、"),
  });
  box.append(lead);

  if (preview.cascaded.length > 0) {
    const cascadeNote = document.createElement("p");
    cascadeNote.className = "proposal-discard-dependents proposal-reject-cascaded";
    cascadeNote.textContent = t("review.items.rejectCascaded", {
      count: preview.cascaded.length,
      items: preview.cascaded.map(item => item.title).join("、"),
    });
    box.append(cascadeNote);
  }

  const splitNote = document.createElement("p");
  splitNote.className = "proposal-discard-dependents";
  splitNote.textContent = preview.remainingCount > 0
    ? t("review.items.rejectWillSplit", { remaining: preview.remainingCount, nextVersion: preview.version + 1 })
    : t("review.items.rejectWillDiscardAll");
  box.append(splitNote);

  const cascadeExternal = document.createElement("input");
  cascadeExternal.type = "checkbox";
  if (preview.externalDependents.length > 0) {
    const ext = document.createElement("p");
    ext.className = "proposal-discard-dependents";
    ext.textContent = t("review.items.rejectExternal", {
      count: preview.externalDependents.length,
      proposals: preview.externalDependents.map(item => `${titleOf(item)} v${item.version}`).join("、"),
    });
    const label = document.createElement("label");
    label.className = "proposal-discard-cascade";
    label.append(cascadeExternal, document.createTextNode(` ${t("review.items.rejectCascadeExternal")}`));
    box.append(ext, label);
  }

  const reasonWrap = document.createElement("div");
  reasonWrap.className = "proposal-reject-reason";
  const reasonLabel = document.createElement("span");
  reasonLabel.className = "proposal-reject-reason-label";
  reasonLabel.textContent = t("review.items.rejectReasonLabel");
  const chips = document.createElement("div");
  chips.className = "proposal-reject-reason-chips";
  const input = document.createElement("input");
  input.type = "text";
  input.className = "proposal-reject-reason-input";
  input.placeholder = t("review.items.rejectReasonPlaceholder");
  input.setAttribute("aria-label", t("review.items.rejectReasonLabel"));

  const presets = [
    t("review.items.rejectReasonScope"),
    t("review.items.rejectReasonKind"),
    t("review.items.rejectReasonNotNow"),
  ];
  for (const preset of presets) {
    const chip = document.createElement("button");
    chip.type = "button";
    chip.className = "proposal-reject-reason-chip";
    chip.textContent = preset;
    chip.onclick = () => {
      input.value = input.value.trim() ? `${input.value.trim()}；${preset}` : preset;
      input.focus();
    };
    chips.append(chip);
  }
  reasonWrap.append(reasonLabel, chips, input);
  box.append(reasonWrap);

  const actions = document.createElement("div");
  actions.className = "proposal-discard-actions";
  const cancel = document.createElement("button");
  cancel.type = "button";
  cancel.textContent = t("review.items.rejectCancel");
  cancel.onclick = () => done(null);
  const totalCount = preview.roots.length + preview.cascaded.length;
  const confirm = document.createElement("button");
  confirm.type = "button";
  confirm.className = "review-danger";
  confirm.textContent = t("review.items.rejectConfirm", { count: totalCount });
  confirm.onclick = () => done({
    reason: input.value.trim() || null,
    cascadeExternal: cascadeExternal.checked,
  });
  actions.append(cancel, confirm);
  box.append(actions);
  return box;
}
