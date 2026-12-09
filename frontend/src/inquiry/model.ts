/** Pure presentation helpers for inquiries (no DOM). */
import { t, type MessageKey } from "../i18n";
import type { InquiryMode, InquiryStatus, ServesView } from "./api";

export const modeLabel = (mode: InquiryMode | null | undefined): string =>
  mode ? t(`inquiry.mode.${mode}` as MessageKey) : "";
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
