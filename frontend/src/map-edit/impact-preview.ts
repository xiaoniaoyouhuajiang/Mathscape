/**
 * ImpactPlan preview component — shows the user what will happen before they
 * confirm a map change.
 */
import type { ImpactPlan, ImpactItem, ImpactDiagnostic } from "./types";
import { t, type MessageKey } from "../i18n";

const ACTION_LABEL_KEYS: Record<string, MessageKey> = {
  create: "mapEdit.action.create",
  revise: "mapEdit.action.revise",
  retire: "mapEdit.action.retire",
  preserve: "mapEdit.action.preserve",
  detach: "mapEdit.action.detach",
  orphan: "mapEdit.action.orphan",
  recheck_evidence: "mapEdit.action.recheck_evidence",
  block: "mapEdit.action.block",
};

const KIND_LABEL_KEYS: Record<string, MessageKey> = {
  SourceSemanticUnit: "graph.node.semanticUnit",
  SourceUnitRelation: "graph.node.sourceRelation",
  SourceSpan: "graph.node.sourceSpan",
  SourceArtifact: "graph.node.artifact",
};

const STATUS_LABEL_KEYS: Record<string, MessageKey> = {
  ready: "mapEdit.status.ready",
  blocked: "mapEdit.status.blocked",
  conflicted: "mapEdit.status.conflicted",
};

function labelFrom(map: Record<string, MessageKey>, key: string): string {
  const messageKey = map[key];
  return messageKey ? t(messageKey) : key;
}

/**
 * Render the ImpactPlan preview into the given host element.
 * Returns cleanup function (currently no-op).
 */
export function renderImpactPreview(
  host: HTMLElement,
  plan: ImpactPlan,
  onConfirm: () => void,
  onCancel: () => void,
): void {
  host.replaceChildren();

  const heading = document.createElement("span");
  heading.className = "eyebrow";
  heading.textContent = t("mapEdit.preview.heading");
  host.append(heading);

  // Status badge
  const statusBadge = document.createElement("div");
  statusBadge.className = `impact-status impact-status--${plan.status}`;
  statusBadge.textContent = labelFrom(STATUS_LABEL_KEYS, plan.status);
  host.append(statusBadge);

  // Direct changes
  if (plan.direct_changes.length > 0) {
    host.append(renderItemSection(t("mapEdit.preview.direct"), plan.direct_changes));
  }

  // Affected objects
  if (plan.affected_objects.length > 0) {
    host.append(renderItemSection(t("mapEdit.preview.affected"), plan.affected_objects));
  }

  // Diagnostics
  if (plan.diagnostics.length > 0) {
    const section = document.createElement("div");
    section.className = "impact-diagnostics";
    const title = document.createElement("span");
    title.className = "field-label";
    title.textContent = t("mapEdit.preview.diagnostics");
    section.append(title);
    for (const diag of plan.diagnostics) {
      section.append(renderDiagnostic(diag));
    }
    host.append(section);
  }

  // Summary counts
  const total = plan.direct_changes.length + plan.affected_objects.length;
  const retireCount = [...plan.direct_changes, ...plan.affected_objects].filter(
    (i) => i.action === "retire",
  ).length;
  const summary = document.createElement("p");
  summary.className = "form-note impact-summary";
  summary.textContent = t("mapEdit.preview.summary", {
    total,
    retired: retireCount > 0 ? t("mapEdit.preview.summaryRetired", { count: retireCount }) : "",
  });
  host.append(summary);

  // Action buttons
  const actions = document.createElement("div");
  actions.className = "edit-actions";

  const confirmButton = document.createElement("button");
  confirmButton.type = "button";
  confirmButton.className = "parse-button";
  confirmButton.textContent = t("mapEdit.preview.confirm");
  confirmButton.disabled = plan.status !== "ready";
  confirmButton.onclick = onConfirm;

  const cancelButton = document.createElement("button");
  cancelButton.type = "button";
  cancelButton.className = "retire-button cancel-button";
  cancelButton.textContent = t("mapEdit.preview.back");
  cancelButton.onclick = onCancel;

  actions.append(confirmButton, cancelButton);
  host.append(actions);
}

// ---------------------------------------------------------------------------
// Internal renderers
// ---------------------------------------------------------------------------

function renderItemSection(title: string, items: ImpactItem[]): HTMLElement {
  const section = document.createElement("div");
  section.className = "impact-section";
  const heading = document.createElement("span");
  heading.className = "field-label";
  heading.textContent = t("mapEdit.preview.sectionCount", { title, count: items.length });
  section.append(heading);

  const list = document.createElement("ul");
  list.className = "impact-list";
  for (const item of items) {
    list.append(renderItem(item));
  }
  section.append(list);
  return section;
}

function renderItem(item: ImpactItem): HTMLElement {
  const li = document.createElement("li");
  li.className = `impact-item impact-item--${item.action}`;

  const actionBadge = document.createElement("span");
  actionBadge.className = `impact-action impact-action--${item.action}`;
  actionBadge.textContent = labelFrom(ACTION_LABEL_KEYS, item.action);

  const kindLabel = document.createElement("span");
  kindLabel.className = "impact-kind";
  kindLabel.textContent = labelFrom(KIND_LABEL_KEYS, item.kind);

  const idLabel = document.createElement("code");
  idLabel.className = "impact-id";
  // Show a short suffix to help identification
  const idParts = item.object_id.split("/");
  idLabel.textContent = item.display_title ?? idParts.at(-1) ?? item.object_id;
  idLabel.title = item.object_id;

  li.append(actionBadge, kindLabel, idLabel);
  const reason = document.createElement("p");
  reason.textContent = item.reason;
  li.append(reason);
  if (item.related_objects?.length || item.protected_by_decisions?.length) {
    const details = document.createElement("details");
    const summary = document.createElement("summary"); summary.textContent = t("mapEdit.preview.depsSummary");
    details.append(summary);
    for (const ref of item.related_objects ?? []) {
      const line = document.createElement("p"); line.textContent = `${ref.display_title ?? ref.object_id} · ${ref.reference_kind}`; details.append(line);
    }
    for (const id of item.protected_by_decisions ?? []) {
      const line = document.createElement("p"); line.textContent = t("mapEdit.preview.activeReg", { id }); details.append(line);
    }
    li.append(details);
  }
  return li;
}

function renderDiagnostic(diag: ImpactDiagnostic): HTMLElement {
  const div = document.createElement("div");
  div.className = "impact-diagnostic";
  const code = document.createElement("code");
  code.className = "diagnostic-code";
  code.textContent = diag.code;
  const msg = document.createElement("span");
  msg.textContent = diag.message;
  div.append(code, msg);
  return div;
}
