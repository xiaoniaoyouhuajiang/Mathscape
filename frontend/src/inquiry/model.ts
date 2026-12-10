/** Pure presentation helpers for inquiries (no DOM). */
import { t, type MessageKey } from "../i18n";
import type {
  InquiryMode, InquiryReceipt, InquiryStatus, InquiryView, ReceiptForm, SelfAssessment, ServesView,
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

/** Marking answered needs one of the user's own receipts self-assessed `understood`. */
export const canResolve = (view: Pick<InquiryView, "receipts" | "status">): boolean =>
  view.status !== "answered" && understoodReceipts(view).length > 0;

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

/** Map objects the lens shows for a question: what its proposals touch plus its map anchors. */
export function lensObjects(view: Pick<InquiryView, "serving" | "anchors">): string[] {
  const ids = new Set<string>();
  for (const changeSet of view.serving) for (const id of changeSet.objects ?? []) ids.add(id);
  for (const anchor of view.anchors) if (anchor.kind === "map_object") ids.add(anchor.object_id);
  return [...ids];
}

/** Map objects of the proposals the user's live receipts cover. */
export function receiptCoveredObjects(view: Pick<InquiryView, "serving" | "receipts">): string[] {
  const covered = new Set(view.receipts.filter(receipt => !receipt.withdrawn_at).flatMap(receipt => receipt.covers));
  const ids = new Set<string>();
  for (const changeSet of view.serving) {
    if (covered.has(changeSet.changeSetId)) for (const id of changeSet.objects ?? []) ids.add(id);
  }
  return [...ids];
}
