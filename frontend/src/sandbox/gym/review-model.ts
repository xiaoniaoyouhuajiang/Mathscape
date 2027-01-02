/**
 * Pure state for the five-step review player.
 *
 * A stage is a list of whitelisted `RenderOp`s. What is on screen at position `n` is a fold over
 * the first `n + 1` ops, so stepping back is exact and the text version can never drift from the
 * picture. Nothing here evaluates an expression: values only ever come from `verified_text`.
 */
import { hasMessage, t, type MessageKey } from "../../i18n";
import { choiceLabel, fieldLabel, scopeLabel } from "./domains";
import type { GymPlayView, ItemId, RenderOp, VisibleBlock } from "./types";

export interface ReviewNote {
  readonly target: string;
  readonly label: string;
  readonly value: string;
}

export interface ReviewComparison {
  readonly left: ItemId;
  readonly right: ItemId;
  readonly rows: readonly { readonly label: string; readonly left: string; readonly right: string }[];
}

export interface ReviewSceneState {
  readonly highlights: readonly string[];
  readonly substitutions: ReadonlyMap<string, string>;
  readonly notes: readonly ReviewNote[];
  readonly comparisons: readonly ReviewComparison[];
}

interface VerifiedFact {
  readonly label: string;
  readonly value: string;
  readonly itemId: ItemId | null;
}

const isText = (value: unknown): value is string => typeof value === "string" && value.length > 0;
const isTextList = (value: unknown): value is readonly string[] => Array.isArray(value) && value.every(isText);

/** Hosts are typed, payloads are not: anything outside the closed op set is dropped here. */
export function isRenderOp(value: unknown): value is RenderOp {
  if (value === null || typeof value !== "object") return false;
  const op = value as Record<string, unknown>;
  switch (op.op) {
    case "highlight":
      return isText(op.target_id);
    case "substitute":
      return isText(op.target_id) && isText(op.fact_id) && isText(op.format_key);
    case "compare":
      return isText(op.left_item_id) && isText(op.right_item_id) && isTextList(op.fact_ids);
    case "advance":
      return Number.isInteger(op.stage_index) && isText(op.label_key);
    case "annotate":
      return isText(op.target_id) && isText(op.text_key);
    default:
      return false;
  }
}

/** Hosts may only name keys from these families; any other key is treated as unknown. */
const KEY_FAMILIES = {
  label: /^gym\.review\.stage[1-5]$/,
  text: /^gym\.(?:fact|role)\.\w+$/,
  format: /^gym\.format\.\w+$/,
} as const;

function allowedKey(family: keyof typeof KEY_FAMILIES, key: string): MessageKey | null {
  return KEY_FAMILIES[family].test(key) && hasMessage(key) ? key : null;
}

const CHANGED_FIELDS = "gym.fact.changed_fields";
const suffix = (key: string): string => key.slice(key.lastIndexOf(".") + 1);

export class ReviewScript {
  readonly stages: readonly { readonly block: VisibleBlock; readonly ops: readonly RenderOp[] }[];
  private readonly titles: ReadonlyMap<ItemId, string>;
  private readonly facts = new Map<string, VerifiedFact>();
  private changedFields: string | null = null;

  constructor(private readonly view: GymPlayView) {
    this.titles = new Map(view.items.map((item) => [item.item_id, item.prompt_title]));
    this.stages = view.revealed_blocks
      .filter((block) => block.kind === "review_stage")
      .sort((a, b) => (a.level ?? 0) - (b.level ?? 0))
      .map((block) => ({ block, ops: block.ops.filter(isRenderOp) }));
    for (const { ops } of this.stages) {
      for (const op of ops) {
        if (op.op !== "annotate" || !op.fact_id || !op.verified_text) continue;
        if (op.text_key === CHANGED_FIELDS) this.changedFields = op.verified_text;
        this.facts.set(op.fact_id, {
          label: factLabel(op.text_key),
          value: this.factValue(op.text_key, op.verified_text),
          itemId: this.ownerOf(op.target_id),
        });
      }
    }
  }

  /** Screen state after the first `position + 1` ops of a stage. */
  stateAt(stage: number, position: number): ReviewSceneState {
    const highlights = new Set<string>();
    const substitutions = new Map<string, string>();
    const notes: ReviewNote[] = [];
    const comparisons: ReviewComparison[] = [];
    for (const op of this.stages[stage]?.ops.slice(0, position + 1) ?? []) {
      if (op.op === "highlight") highlights.add(op.target_id);
      else if (op.op === "substitute") {
        const value = this.substituted(op);
        if (value !== null) substitutions.set(op.target_id, value);
      } else if (op.op === "annotate" && op.verified_text) {
        notes.push({
          target: op.target_id,
          label: factLabel(op.text_key),
          value: this.factValue(op.text_key, op.verified_text),
        });
      } else if (op.op === "compare") comparisons.push(this.comparison(op));
    }
    return { highlights: [...highlights], substitutions, notes, comparisons };
  }

  /** One sentence per op: the live announcement and the text version both use it. */
  describe(op: RenderOp): string {
    switch (op.op) {
      case "advance": {
        const key = allowedKey("label", op.label_key);
        return key ? t(key) : t("gym.review.stageN", { stage: op.stage_index });
      }
      case "highlight":
        return t("gym.op.highlight", { target: this.targetLabel(op.target_id) });
      case "substitute": {
        const value = this.substituted(op);
        return value === null
          ? t("gym.op.missing")
          : t("gym.op.substitute", { target: this.targetLabel(op.target_id), value });
      }
      case "annotate":
        return op.verified_text
          ? t("gym.op.annotate", {
              target: this.targetLabel(op.target_id),
              label: factLabel(op.text_key),
              value: this.factValue(op.text_key, op.verified_text),
            })
          : t("gym.op.missing");
      case "compare": {
        const { left, right, rows } = this.comparison(op);
        const values = (side: "left" | "right") => rows.map((row) => row[side]).join(t("gym.listSeparator"));
        return rows.length === 0
          ? t("gym.op.missing")
          : t("gym.op.compare", {
              left: this.itemTitle(left),
              leftValue: values("left"),
              right: this.itemTitle(right),
              rightValue: values("right"),
            });
      }
    }
  }

  /** Host prose with internal item ids and verdict codes replaced by what the learner sees elsewhere. */
  prose(block: VisibleBlock): string {
    let text = block.text ?? "";
    for (const [id, title] of this.titles) text = replaceToken(text, id, title);
    for (const op of block.ops.filter(isRenderOp)) {
      if (op.op === "annotate" && op.text_key === "gym.fact.verdict" && op.verified_text) {
        text = replaceToken(text, op.verified_text, choiceLabel(op.verified_text));
      }
    }
    // Steps 1 and 3 name raw fields such as `c`, which is also a variable in the problem.
    if (this.changedFields && (block.level === 1 || block.level === 3)) {
      text = replaceToken(text, this.changedFields, displayFactValue(this.view, CHANGED_FIELDS, this.changedFields));
    }
    return text;
  }

  itemTitle(id: ItemId): string {
    return this.titles.get(id) ?? id;
  }

  targetLabel(target: string): string {
    const owner = this.ownerOf(target);
    if (owner === null) return t("gym.target.group");
    const title = this.itemTitle(owner);
    const [scope, field, row] = target.slice(owner.length + 1).split(".");
    if (scope === "result") return t("gym.target.part", { item: title, part: t("gym.target.result") });
    if (scope !== "public" || !field) return title;
    const label = fieldLabel(this.view.domain_task, field);
    const part = row === undefined ? label : t("gym.target.row", { field: label, row: Number(row) + 1 });
    return t("gym.target.part", { item: title, part });
  }

  private ownerOf(target: string): ItemId | null {
    for (const id of this.titles.keys()) {
      if (target === id || target.startsWith(`${id}.`)) return id;
    }
    return null;
  }

  private factValue(textKey: string, value: string): string {
    return displayFactValue(this.view, textKey, value);
  }

  private substituted(op: Extract<RenderOp, { op: "substitute" }>): string | null {
    const fact = this.facts.get(op.fact_id);
    if (!fact) return null;
    const key = allowedKey("format", op.format_key);
    return key ? t(key, { value: fact.value }) : fact.value;
  }

  private comparison(op: Extract<RenderOp, { op: "compare" }>): ReviewComparison {
    const known = op.fact_ids.flatMap((id) => this.facts.get(id) ?? []);
    const labels = [...new Set(known.map((fact) => fact.label))];
    const pick = (label: string, item: ItemId) =>
      known.find((fact) => fact.label === label && fact.itemId === item)?.value ?? t("gym.figure.unknown");
    return {
      left: op.left_item_id,
      right: op.right_item_id,
      rows: labels.map((label) => ({
        label,
        left: pick(label, op.left_item_id),
        right: pick(label, op.right_item_id),
      })),
    };
  }
}

/** Shared with single-item feedback, which lists the same facts. */
export function factLabel(textKey: string): string {
  return t(allowedKey("text", textKey) ?? "gym.fact.other");
}

export function displayFactValue(view: GymPlayView, textKey: string, value: string): string {
  const name = suffix(textKey);
  if (name === "verdict") return choiceLabel(value);
  if (name === "scope") return scopeLabel(value);
  if (name === "changed_fields") {
    return value
      .split("、")
      .map((field) => fieldLabel(view.domain_task, field))
      .join(t("gym.listSeparator"));
  }
  return value;
}

function replaceToken(text: string, token: string, replacement: string): string {
  const escaped = token.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return text.replace(new RegExp(`(?<![A-Za-z0-9_])${escaped}(?![A-Za-z0-9_])`, "g"), () => replacement);
}
