/** 语义层 Desktop 命令的类型化包装：对象详情、材料研读概览（学习视图）、本地学习进度侧车与 mathlib 核对。 */
import { safeInvoke } from "../core/ipc";
import { t } from "../i18n";
import type { ObjectOwnership } from "../map-edit/types";

export interface StagedSemanticMeta {
  change_set_id: string;
  change_set_version: number;
  change_sets: string[];
  replaces_revision: string | null;
  accepted_payload: Record<string, unknown> | null;
}

export interface SemanticObjectDetail {
  object_id: string;
  kind: "SemanticEntity" | "Alignment" | "Debt" | "DialectScope" | string;
  lifecycle: string;
  revision: string;
  payload: Record<string, unknown>;
  titles: Record<string, string>;
  debts: Array<Record<string, unknown> & { object_id: string }>;
  effective_assumptions?: Array<Record<string, unknown>> | null;
  reuse_sites?: string[] | null;
  staged?: StagedSemanticMeta | null;
  ownership?: ObjectOwnership | null;
}

export type StudyStatus = "unread" | "studying" | "mastered";

export interface StudyMarkUpdate {
  object_id: string;
  status: StudyStatus;
  note?: string | null;
}

export interface StudyMark {
  object_id: string;
  status: StudyStatus;
  updated_at: string;
  note?: string | null;
}

export interface LearningUnit {
  unit_id: string;
  unit_title: string;
  alignment_id: string;
  entity_id: string;
  entity_label: string;
  relation: string;
  label: string;
  seen_in: string[];
  only_differs_by: string[];
}

export interface StudyOutlineTarget {
  alignment_id: string;
  entity_id: string;
  entity_label: string;
  relation: string;
  only_differs_by: string[];
  seen_in: string[];
  mastered_in?: string[];
  staged?: boolean;
}

export interface StudyOutlineUnit {
  unit_id: string;
  unit_title: string;
  unit_kind: string;
  parent_unit?: string | null;
  study_status: StudyStatus | string;
  study_note?: string | null;
  category: "mastered_elsewhere" | "seen_elsewhere" | "fresh" | "unaligned" | string;
  staged?: boolean;
  targets: StudyOutlineTarget[];
}

export interface StudyConventionItem {
  scope_id: string;
  scope_label: string;
  key: string;
  text: string;
  is_baseline_match: boolean;
  diff_note?: string | null;
}

export interface LearningMaterial {
  artifact_id: string;
  aliased_artifact_ids?: string[];
  units: LearningUnit[];
  new_conventions: Array<{ scope_id: string; scope_label: string; text: string }>;
  conventions_detail?: StudyConventionItem[];
  outline_units?: StudyOutlineUnit[];
  open_debts: Array<{ debt_id: string; obligation: string; status: string }>;
}

export interface LearningView {
  materials: LearningMaterial[];
  includes_staged?: boolean;
}

export interface BaselineRecheckReport {
  status: "committed" | "unchanged" | "nothing_to_check" | "unavailable" | string;
  profile_id: string | null;
  mathlib_version: string | null;
  checked: number;
  confirmed: string[];
  not_found: string[];
  commit_id: string | null;
  reason: string | null;
}

export interface MarkdownOutlineResult {
  artifact_id: string;
  created_units: number;
  skipped_existing: number;
  total_units: number;
  snapshot: import("../artifact/types").DesktopSnapshot;
}

export const getSemanticObject = (objectId: string, includeStaged = true) =>
  safeInvoke<SemanticObjectDetail>("get_semantic_object", { objectId, includeStaged });

export const getLearningView = (includeStaged = false) =>
  safeInvoke<LearningView>("semantic_learning_view", { includeStaged });

export const scaffoldMarkdownOutline = (artifactId: string) =>
  safeInvoke<MarkdownOutlineResult>("scaffold_markdown_outline", { artifactId });

export const setStudyMarks = (updates: StudyMarkUpdate[]) =>
  safeInvoke<StudyMark[]>("set_study_marks", { updates });

export const recheckMathlibBaselines = () =>
  safeInvoke<BaselineRecheckReport>("recheck_mathlib_baselines");

/** 一句话说明核对结果。 */
export function recheckSummary(report: BaselineRecheckReport): string {
  switch (report.status) {
    case "unavailable":
      return t("semantic.recheck.unavailable", {
        reason: report.reason ?? t("semantic.recheck.noProfile"),
      });
    case "nothing_to_check":
      return t("semantic.recheck.nothing");
    default: {
      const listSep = t("review.sep.list");
      const where = t("semantic.recheck.where", {
        profile: report.profile_id ?? "?",
        version: report.mathlib_version ?? "?",
      });
      const found = report.confirmed.length
        ? t("semantic.recheck.found", { names: report.confirmed.join(listSep) })
        : "";
      const missing = report.not_found.length
        ? t("semantic.recheck.missing", { names: report.not_found.join(listSep) })
        : "";
      const result = [found, missing].filter(Boolean).join(t("review.sep.semi")) || t("semantic.recheck.noNames");
      const writeNote = report.status === "unchanged"
        ? t("semantic.recheck.unchanged")
        : t("semantic.recheck.written");
      return t("semantic.recheck.done", {
        where,
        checked: report.checked,
        result,
        writeNote,
      });
    }
  }
}
