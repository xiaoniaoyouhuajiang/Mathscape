/** Learner-facing names for closed contract codes. Unknown codes fall back to the raw code, never to a guess. */
import { hasMessage, t, type MessageKey } from "../../i18n";
import type { DomainTask, ReaderItemView } from "./types";

export type DomainSlug =
  | "linear_observation"
  | "affine_orbit"
  | "time_observation"
  | "matrix_orbit"
  | "duality_farkas"
  | "inequality_tightness";

export function domainSlug(task: DomainTask): DomainSlug {
  return task.slice(0, task.indexOf("/")) as DomainSlug;
}

function lookup(prefix: string, code: string): string {
  const key = `${prefix}.${code}`;
  return hasMessage(key) ? t(key) : code;
}

export const choiceLabel = (code: string): string => lookup("gym.choice", code);
export const scopeLabel = (code: string): string => lookup("gym.scope", code);

/** The first decision the learner is asked for; neutral about which way it goes. */
export function promptKey(item: ReaderItemView): MessageKey {
  const problem = item.public;
  if (problem.task === "duality_farkas/v1") return `gym.prompt.${problem.skin}`;
  if (problem.task === "matrix_orbit/v1") {
    return problem.goal === "basis" ? "gym.prompt.matrix_basis" : problem.goal === "energy" ? "gym.prompt.matrix_energy" : "gym.prompt.matrix_other";
  }
  return `gym.prompt.${domainSlug(problem.task) as "linear_observation" | "affine_orbit" | "time_observation" | "inequality_tightness"}`;
}

export function fieldLabel(task: DomainTask, field: string): string {
  return lookup(`gym.field.${domainSlug(task)}`, field);
}
