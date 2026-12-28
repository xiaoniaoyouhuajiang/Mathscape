import { shortStableId } from "../core/stable-id";
import { t, type MessageKey } from "../i18n";
import type { ReviewStatus, WorkflowStatus } from "./types";

const lookup = (table: Record<string, MessageKey>) => (value: string): string => {
  const key = table[value];
  return key ? t(key) : value;
};

export const discoveryRunStatusLabel: (status: ReviewStatus | string) => string = lookup({
  processing: "discovery.status.processing",
  reviewable: "discovery.status.reviewable",
  accepted: "discovery.status.accepted",
  withdrawn: "discovery.status.withdrawn",
  registered: "discovery.status.registered",
  discarded: "discovery.status.discarded",
  diagnostic: "discovery.status.diagnostic",
  terminal: "discovery.status.terminal",
});

export const discoveryWorkflowStatusLabel: (status: WorkflowStatus | string) => string = lookup({
  running: "discovery.workflow.running",
  awaiting_patch_review: "discovery.workflow.awaiting_patch_review",
  completed: "discovery.workflow.completed",
  partial: "discovery.workflow.partial",
  needs_attention: "discovery.workflow.needs_attention",
  failed: "discovery.workflow.failed",
  cancelled: "discovery.workflow.cancelled",
});

export const discoveryStageLabel: (stage: string) => string = lookup({
  "unit-discovery": "discovery.stage.unitDiscovery",
  "source-facts": "discovery.stage.sourceFacts",
  "discovery-repair": "discovery.stage.repair",
  "markdown-patch": "discovery.stage.markdownPatch",
  unit_discovery: "discovery.stage.unitDiscovery",
  source_facts: "discovery.stage.sourceFacts",
  discovery_repair: "discovery.stage.repair",
  markdown_patch: "discovery.stage.markdownPatch",
});

export function shortRunId(runId: string): string {
  return shortStableId(runId);
}
