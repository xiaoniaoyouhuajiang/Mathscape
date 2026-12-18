/**
 * 「我的问题」 map lens (docs/proposals/inquiry-anchored-learning-map-v0.1.md
 * §2.3): the map keeps only what was built for one question in focus, plus
 * its 1-hop relation context, and marks what the user's receipts cover.
 *
 * View layer only: questions never become map objects. The lens rides on the
 * graph's custom focus scope; a bar on the map names the question and leaves
 * the lens.
 */
import { eventBus } from "../core/events";
import { textElement } from "../core/dom";
import type { GraphController } from "../graph/graph-controller";
import type { IncidenceGraph } from "../graph/projection";
import { t } from "../i18n";
import { computeDomainMapScope } from "../review/map-review-sync";
import "./inline.css";

interface LensDeps {
  graph: GraphController;
  getGraph: () => IncidenceGraph | undefined;
  /** Leaves ink / the reader so the map shows; false when the user stayed. */
  showMap: () => Promise<boolean>;
  host: HTMLElement;
  toast: (message: string, kind: "success" | "error") => void;
}

export class InquiryMapLens {
  private readonly bar = textElement("div", "focus-bar inquiry-lens-bar", "");
  private readonly label = textElement("strong", "", "");
  private readonly summary = textElement("span", "focus-summary", "");
  private active = false;

  constructor(private readonly deps: LensDeps) {
    this.bar.hidden = true;
    this.bar.setAttribute("role", "status");
    const exit = textElement("button", "focus-exit", t("inquiry.lens.exit"));
    exit.type = "button";
    exit.onclick = () => {
      this.clear();
      eventBus.emit("inquiry-map-lens-closed");
    };
    const name = textElement("span", "focus-label", t("inquiry.lens.bar"));
    name.append(this.label);
    this.bar.append(name, this.summary, exit);
    deps.host.append(this.bar);
    eventBus.on("inquiry-map-lens", detail => void this.apply(detail));
    // The lens and a node focus share the map's focus bar and scope; focusing
    // a node leaves the lens (applying the lens leaves a node focus below).
    deps.graph.onRootFocusEnter(() => {
      if (!this.active) return;
      this.clear();
      eventBus.emit("inquiry-map-lens-closed");
    });
  }

  private async apply(detail: { active: boolean; question?: string; domainIds: string[]; receiptDomainIds: string[]; changedReceiptDomainIds?: string[] }): Promise<void> {
    if (!detail.active) {
      this.clear();
      return;
    }
    if (!(await this.deps.showMap())) return;
    const graph = this.deps.getGraph();
    if (!graph) return;
    const scope = computeDomainMapScope(graph, new Set(detail.domainIds));
    if (scope.nodeIds.length === 0) {
      this.deps.toast(t("inquiry.lens.missing"), "error");
      this.clear();
      eventBus.emit("inquiry-map-lens-closed");
      return;
    }
    if (this.deps.graph.hasRootFocus()) this.deps.graph.exitFocus();
    const receipts = new Set(detail.receiptDomainIds);
    this.deps.graph.setCustomFocusScope(new Set(scope.nodeIds), new Set(scope.relationIds));
    this.deps.graph.setInquiryReceiptMarks(receipts);
    const shown = new Set(graph.nodes.filter(node => node.domain_id && detail.domainIds.includes(node.domain_id)).map(node => node.domain_id));
    this.label.textContent = detail.question ?? "";
    const covered = [...shown].filter(id => id && receipts.has(id)).length;
    const total = new Set(detail.domainIds).size;
    const changed = (detail.changedReceiptDomainIds ?? []).filter(id => receipts.has(id)).length;
    this.summary.textContent = (shown.size < total
      ? t("inquiry.lens.summaryPartial", { shown: shown.size, total, receipts: covered })
      : t("inquiry.lens.summary", { objects: shown.size, receipts: covered }))
      + (changed > 0 ? t("inquiry.lens.changed", { count: changed }) : "");
    this.bar.hidden = false;
    if (!this.active) this.deps.graph.fitFocus();
    this.active = true;
  }

  private clear(): void {
    if (!this.active) return;
    this.active = false;
    this.bar.hidden = true;
    this.deps.graph.setCustomFocusScope(null, null);
    this.deps.graph.setInquiryReceiptMarks(new Set());
  }
}
