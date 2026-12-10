/**
 * 「我的问题」 map lens: marks the objects a user's receipts cover.
 *
 * Synthesized purely in Cytoscape (never projected or persisted); the lens
 * scope itself rides on the controller's custom focus scope.
 */
import type { Core } from "cytoscape";

export const INQUIRY_RECEIPT_CLASS = "has-inquiry-receipt";

export function applyInquiryReceiptMarks(core: Core, domainIds: ReadonlySet<string>): number {
  let marked = 0;
  core.batch(() => {
    core.elements().forEach(element => {
      const ids = [element.data("domainId"), element.data("relationId")].filter((id): id is string => typeof id === "string");
      const on = ids.some(id => domainIds.has(id));
      element.toggleClass(INQUIRY_RECEIPT_CLASS, on);
      if (on) marked += 1;
    });
  });
  return marked;
}
