/**
 * Phase2 「未审批」 overlay for the map.
 *
 * The backend projects the investigation (scope=investigation): staged
 * objects are already in `landscape_graph`, staged edits replace the accepted
 * version, and `investigation.staged` / `investigation.conflicts` carry the
 * marks by domain object id. The frontend only styles what it is given; it
 * never assembles staged nodes itself.
 */
import type { Core } from "cytoscape";
import type { InvestigationSnapshot, StagedMark } from "../artifact/types";

export const STAGED_CLASS = "is-staged";
export const STAGED_CONFLICT_CLASS = "is-staged-conflict";

/** Domain ids the element stands for (node: domainId, edge/junction: relationId or domainId). */
function domainIds(data: Record<string, unknown>): string[] {
  return [data.domainId, data.relationId].filter((value): value is string => typeof value === "string");
}

/** Change sets whose staged edits of `domainId` conflict (the map shows the accepted version). */
export function stagedConflict(investigation: InvestigationSnapshot | null | undefined, domainId: string | null | undefined): string[] | null {
  if (!investigation || !domainId) return null;
  return investigation.conflicts.find(conflict => conflict.object_id === domainId)?.change_sets ?? null;
}

export function stagedMark(investigation: InvestigationSnapshot | null | undefined, domainId: string | null | undefined): StagedMark | null {
  if (!investigation || !domainId) return null;
  return investigation.staged[domainId] ?? null;
}

export function applyStagedOverlay(core: Core, investigation: InvestigationSnapshot | null | undefined): void {
  const staged = investigation?.staged ?? {};
  const conflicts = new Set((investigation?.conflicts ?? []).map(conflict => conflict.object_id));
  core.batch(() => {
    core.elements().forEach(element => {
      const ids = domainIds(element.data() as Record<string, unknown>);
      const mark = ids.map(id => staged[id]).find(Boolean);
      const conflict = ids.some(id => conflicts.has(id));
      element.toggleClass(STAGED_CLASS, !!mark);
      element.toggleClass(STAGED_CONFLICT_CLASS, conflict);
      if (element.isNode()) {
        // Store status metadata separately from `label` so node titles stay
        // clean and never trigger label-reflow jitter when overlays toggle.
        if (element.data("elementKind") === "junction") {
          element.removeData("stagedStatus");
        } else if (mark) {
          element.data("stagedStatus", "staged");
        } else if (conflict) {
          element.data("stagedStatus", "conflict");
        } else {
          element.removeData("stagedStatus");
        }
      }
    });
  });
}
