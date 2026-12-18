/** Pure presentation helpers for inquiries (no DOM). */
import { t, type MessageKey } from "../i18n";
import type {
  CoveredObject, InquiryMode, InquiryReceipt, InquiryStatus, InquiryView, MapObjectBrief, ReceiptForm, SelfAssessment, ServesView,
} from "./api";

export const modeLabel = (mode: InquiryMode | null | undefined): string =>
  mode ? t(`inquiry.mode.${mode}` as MessageKey) : "";
/** What one main mode means, for the selected mode only. */
export const modeHint = (mode: InquiryMode): string =>
  `${t(`inquiry.mode.hint.${mode}` as MessageKey)}${t("inquiry.mode.hintTail")}`;
export const statusLabel = (status: InquiryStatus | null | undefined): string =>
  status ? t(`inquiry.status.${status}` as MessageKey) : "";

/** The question shown for an inquiry: the agreed refinement, else the user's words. */
export const questionText = (inquiry: { text?: string | null; refined_text?: string | null; refinedText?: string | null }): string =>
  (inquiry.refined_text ?? inquiry.refinedText ?? inquiry.text ?? "").trim();

/** Review-page header lines: which of the user's questions a proposal answers. */
export function servesLines(serves: ServesView | null | undefined): Array<{ kind: "serves" | "exploration" | "missing"; text: string }> {
  if (!serves) return [];
  const lines: Array<{ kind: "serves" | "exploration" | "missing"; text: string }> = [];
  for (const inquiry of serves.inquiries) {
    if (inquiry.text === null) {
      lines.push({ kind: "missing", text: t("inquiry.serves.missing", { id: inquiry.inquiryId }) });
      continue;
    }
    const mode = inquiry.mode ? ` · ${modeLabel(inquiry.mode)}` : "";
    const origin = inquiry.origin === "user" ? ` · ${t("inquiry.serves.attachedByYou")}` : "";
    lines.push({ kind: "serves", text: t("inquiry.serves.answers", { question: questionText(inquiry) }) + mode + origin });
  }
  if (serves.exploration && lines.every(line => line.kind !== "serves")) {
    lines.push({ kind: "exploration", text: t("inquiry.serves.exploration") });
  }
  return lines;
}

/** Receipt forms grouped as Desktop offers them. */
export type ReceiptGroup = "explanation" | "example" | "ink" | "code";
export const RECEIPT_GROUPS: ReceiptGroup[] = ["explanation", "example", "ink", "code"];
export const GROUP_FORMS: Record<ReceiptGroup, ReceiptForm[]> = {
  explanation: ["explain_back", "essay", "note"],
  example: ["worked_example", "exercise"],
  ink: ["ink"],
  code: ["sage", "lean"],
};

export const groupOf = (form: ReceiptForm): ReceiptGroup =>
  RECEIPT_GROUPS.find(group => GROUP_FORMS[group].includes(form)) ?? "explanation";
export const isCodeForm = (form: ReceiptForm): boolean => groupOf(form) === "code";

export const groupLabel = (group: ReceiptGroup): string => t(`inquiry.receipt.group.${group}` as MessageKey);
export const formLabel = (form: ReceiptForm): string => t(`inquiry.receipt.form.${form}` as MessageKey);
export const assessmentLabel = (value: SelfAssessment | null | undefined): string =>
  value ? t(`inquiry.receipt.assessment.${value}` as MessageKey) : t("inquiry.receipt.assessment.none");
/** What the main mode asks of a receipt by default (a hint, not a gate). */
export const modeRequirement = (mode: InquiryMode): string => t(`inquiry.receipt.requirement.${mode}` as MessageKey);

/** The user's live receipts they self-assessed as understood. */
export const understoodReceipts = (view: Pick<InquiryView, "receipts">): InquiryReceipt[] =>
  view.receipts.filter(receipt => !receipt.withdrawn_at && receipt.self_assessment === "understood");

/** Direct sub-inquiries of `parentId` in creation order (roadmap reading order). */
export const childrenOf = <T extends Pick<InquiryView, "inquiry_id" | "parent_id">>(
  inquiries: readonly T[],
  parentId: string,
): T[] => inquiries.filter(item => item.parent_id === parentId);

/** Parent inquiry of `view`, or `null` when top-level / missing. */
export const parentOf = <T extends Pick<InquiryView, "inquiry_id" | "parent_id">>(
  inquiries: readonly T[],
  view: Pick<InquiryView, "parent_id">,
): T | null => (view.parent_id ? inquiries.find(item => item.inquiry_id === view.parent_id) ?? null : null);

/** Completion progress across direct sub-inquiries of `parentId`. */
export function subInquiryProgress(
  inquiries: readonly Pick<InquiryView, "inquiry_id" | "parent_id" | "status">[],
  parentId: string,
): { total: number; answered: number } {
  const children = childrenOf(inquiries, parentId);
  return {
    total: children.length,
    answered: children.filter(child => child.status === "answered").length,
  };
}

/**
 * Marking answered needs either one of the user's own live `understood`
 * receipts on this question, or (for an umbrella parent) at least one answered
 * direct sub-inquiry backed by its own live `understood` receipt (D22).
 */
export const canResolve = (
  view: Pick<InquiryView, "receipts" | "status"> & { inquiry_id?: string },
  allInquiries: readonly Pick<InquiryView, "inquiry_id" | "parent_id" | "status" | "receipts">[] = [],
): boolean => {
  if (view.status === "answered") return false;
  if (understoodReceipts(view).length > 0) return true;
  if (!view.inquiry_id) return false;
  return childrenOf(allInquiries, view.inquiry_id).some(
    child => child.status === "answered" && understoodReceipts(child).length > 0,
  );
};

/** One line for a receipt in lists and toasts. */
export function receiptSummary(receipt: Pick<InquiryReceipt, "form" | "body" | "source">, chars = 60): string {
  if (receipt.source.kind === "ink_snapshot") {
    const name = [receipt.source.document_title, receipt.source.label].filter(part => part && part.trim()).join(" · ");
    return name || receipt.source.snapshot_id;
  }
  const flat = receipt.body.replace(/\s+/g, " ").trim();
  return flat.length > chars ? `${flat.slice(0, chars)}…` : flat;
}

/** Fenced code for a code receipt, so the bubble renderer shows it as code. */
export function receiptMarkdown(receipt: Pick<InquiryReceipt, "form" | "body">): string {
  if (!isCodeForm(receipt.form)) return receipt.body;
  const fence = receipt.body.includes("```") ? "~~~~" : "```";
  return `${fence}${receipt.form === "lean" ? "lean" : "python"}\n${receipt.body}\n${fence}`;
}

/**
 * Views included in a map lens: for a parent with sub-inquiries, aggregates
 * the parent together with all direct sub-inquiries; for a leaf/sub-inquiry,
 * focuses strictly on that inquiry (D21).
 */
export function lensScopeViews<T extends Pick<InquiryView, "inquiry_id" | "parent_id">>(
  view: T,
  allInquiries: readonly T[] = [],
): T[] {
  const children = childrenOf(allInquiries, view.inquiry_id);
  return children.length > 0 ? [view, ...children] : [view];
}

/** Map objects the lens shows for a question (or parent + all sub-inquiries). */
export function lensObjects(
  view: Pick<InquiryView, "serving" | "anchors"> & { inquiry_id?: string; parent_id?: string | null },
  allInquiries: readonly Pick<InquiryView, "inquiry_id" | "parent_id" | "serving" | "anchors">[] = [],
): string[] {
  const scope = view.inquiry_id && allInquiries.length > 0
    ? lensScopeViews({ ...view, inquiry_id: view.inquiry_id, parent_id: view.parent_id ?? null }, allInquiries)
    : [view];
  const ids = new Set<string>();
  for (const item of scope) {
    for (const changeSet of item.serving) for (const id of changeSet.objects ?? []) ids.add(id);
    for (const anchor of item.anchors) if (anchor.kind === "map_object") ids.add(anchor.object_id);
  }
  return [...ids];
}

/**
 * Map objects the user's live receipts explicitly cover (parent aggregates
 * children). Legacy whole-proposal covers are not spread over objects: nobody
 * recorded which of them the user explained (expansion flow v0.2, V1).
 */
export function receiptCoveredObjects(
  view: Pick<InquiryView, "receipts"> & { inquiry_id?: string; parent_id?: string | null },
  allInquiries: readonly Pick<InquiryView, "inquiry_id" | "parent_id" | "receipts">[] = [],
): string[] {
  const scope = view.inquiry_id && allInquiries.length > 0
    ? lensScopeViews({ ...view, inquiry_id: view.inquiry_id, parent_id: view.parent_id ?? null }, allInquiries)
    : [view];
  const ids = new Set<string>();
  for (const item of scope) {
    for (const receipt of item.receipts) {
      if (receipt.withdrawn_at) continue;
      for (const object of receipt.covered_objects ?? []) ids.add(object.object_id);
    }
  }
  return [...ids];
}

/** Accepted, live objects of one question that a receipt may cover (no source spans). */
export function coverableObjects(
  view: Pick<InquiryView, "serving" | "anchors" | "objects">,
): MapObjectBrief[] {
  const accepted = new Set<string>();
  for (const changeSet of view.serving) for (const id of changeSet.acceptedObjects ?? []) accepted.add(id);
  for (const anchor of view.anchors) if (anchor.kind === "map_object") accepted.add(anchor.object_id);
  return (view.objects ?? []).filter(object => accepted.has(object.objectId) && !object.retired && object.kind !== "SourceSpan");
}

export type CoverState = "current" | "changed" | "retired" | "missing";

/** Whether a covered object still is the revision the user confirmed. */
export function coverState(covered: CoveredObject, objects: readonly MapObjectBrief[] = []): CoverState {
  const brief = objects.find(object => object.objectId === covered.object_id);
  if (!brief) return "missing";
  if (brief.retired) return "retired";
  return brief.currentRevision === covered.revision_id ? "current" : "changed";
}

/** Capsule display parts: optional short parent breadcrumb + current question text. */
export function focusCapsuleParts(
  view: Pick<InquiryView, "parent_id" | "text" | "refined_text">,
  allInquiries: readonly Pick<InquiryView, "inquiry_id" | "parent_id" | "text" | "refined_text">[] = [],
  parentChars = 16,
): { parentLabel: string | null; label: string } {
  const parent = parentOf(allInquiries, view);
  const rawParent = parent ? questionText(parent) : "";
  const parentLabel = rawParent
    ? (rawParent.length > parentChars ? `${rawParent.slice(0, parentChars)}…` : rawParent)
    : null;
  return { parentLabel, label: questionText(view) };
}
