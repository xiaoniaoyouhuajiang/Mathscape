/**
 * TypeScript port of `crates/mathscape-gym/src/unlock.rs` for the preview host and its tests.
 * The desktop host stays the authority; the UI never decides an unlock itself.
 */
import type {
  BlockId,
  ExposureKind,
  GymRevealKind,
  ItemId,
  UnlockDependency,
  UnlockDependencyKind,
} from "./types";

export interface UnlockBlockSpec {
  readonly block_id: BlockId;
  readonly kind: GymRevealKind;
  /** Hints are 0-based (H0..H4); review stages are 1-based. */
  readonly level?: number;
  readonly requires_submitted: readonly ItemId[];
  readonly reveals: readonly ItemId[];
  readonly requires_blocks: readonly BlockId[];
  readonly marks_exposed: boolean;
}

export interface ExposureEvent {
  readonly item_id: ItemId;
  readonly block_id?: BlockId;
  readonly kind: ExposureKind;
}

export type RevealDecision =
  | { readonly decision: "allowed"; readonly exposures: readonly ExposureEvent[] }
  | { readonly decision: "needs_early_confirmation"; readonly unsubmitted_items: readonly ItemId[] }
  | {
      readonly decision: "locked";
      readonly missing_submitted: readonly ItemId[];
      readonly missing_blocks: readonly BlockId[];
    };

const KIND: Record<UnlockDependencyKind, GymRevealKind> = {
  single_item_feedback: "single_item_feedback",
  progressive_hint: "hint",
  group_review_stage: "review_stage",
};

const HINT_ID = /^(.+):([1-5])$/;
const STAGE_ID = /^stage_([1-5])$/;

export function unlockSpecsFromWire(deps: readonly UnlockDependency[]): UnlockBlockSpec[] {
  const known = new Set(deps.map((dep) => dep.block_id));
  return deps.map((dep) => {
    let level: number | undefined;
    let previous: string | undefined;
    if (dep.kind === "progressive_hint") {
      const match = HINT_ID.exec(dep.block_id);
      if (match) {
        const oneBased = Number(match[2]);
        level = oneBased - 1;
        previous = `${match[1]}:${oneBased - 1}`;
      }
    } else if (dep.kind === "group_review_stage") {
      const match = STAGE_ID.exec(dep.block_id);
      if (match) {
        level = Number(match[1]);
        previous = `stage_${level - 1}`;
      }
    }
    return {
      block_id: dep.block_id,
      kind: KIND[dep.kind],
      level,
      requires_submitted: dep.requires_items,
      reveals: dep.affected_item_ids,
      requires_blocks: previous !== undefined && known.has(previous) ? [previous] : [],
      marks_exposed: dep.marks_exposed ?? false,
    };
  });
}

/** Fails closed: duplicate blocks, empty or foreign scopes, unknown prerequisites and cycles all throw. */
export function validateUnlockGraph(items: readonly ItemId[], blocks: readonly UnlockBlockSpec[]): void {
  if (items.length === 0 || blocks.length === 0) throw new Error("unlock graph is empty");
  const itemSet = new Set(items);
  const byId = new Map(blocks.map((block) => [block.block_id, block]));
  if (byId.size !== blocks.length) throw new Error("duplicate block_id");
  for (const block of blocks) {
    if (block.reveals.length === 0) throw new Error(`${block.block_id} has an empty reveals scope`);
    for (const item of [...block.reveals, ...block.requires_submitted]) {
      if (!itemSet.has(item)) throw new Error(`${block.block_id} references unknown item ${item}`);
    }
    for (const id of block.requires_blocks) {
      if (!byId.has(id)) throw new Error(`${block.block_id} depends on unknown block ${id}`);
    }
  }
  const done = new Set<BlockId>();
  const active = new Set<BlockId>();
  const visit = (id: BlockId): void => {
    if (done.has(id)) return;
    if (active.has(id)) throw new Error("cycle in unlock graph");
    active.add(id);
    for (const next of byId.get(id)!.requires_blocks) visit(next);
    active.delete(id);
    done.add(id);
  };
  for (const block of blocks) visit(block.block_id);
}

export function evaluateReveal(
  block: UnlockBlockSpec,
  submitted: ReadonlySet<ItemId>,
  revealed: ReadonlySet<BlockId>,
  confirmEarly: boolean,
): RevealDecision {
  if (revealed.has(block.block_id)) return { decision: "allowed", exposures: [] };

  const missingBlocks = block.requires_blocks.filter((id) => !revealed.has(id));
  if (missingBlocks.length > 0) {
    return { decision: "locked", missing_submitted: [], missing_blocks: missingBlocks };
  }

  const missingRequired = block.requires_submitted.filter((id) => !submitted.has(id));
  const unsubmittedRevealed = block.reveals.filter((id) => !submitted.has(id));
  const unsubmitted = [...new Set([...missingRequired, ...unsubmittedRevealed])];

  if (block.kind === "single_item_feedback") {
    // Product default #1: feedback has no early path, so it can never leak an unanswered sibling.
    return unsubmitted.length > 0
      ? { decision: "locked", missing_submitted: unsubmitted, missing_blocks: [] }
      : { decision: "allowed", exposures: [] };
  }

  const gated =
    block.kind === "review_stage"
      ? unsubmitted.length > 0
      : missingRequired.length > 0 ||
        (unsubmittedRevealed.length > 0 && (block.marks_exposed || block.reveals.length > 1));
  if (!gated) return { decision: "allowed", exposures: [] };
  if (!confirmEarly) return { decision: "needs_early_confirmation", unsubmitted_items: unsubmitted };

  const exposed = block.kind === "review_stage" ? unsubmittedRevealed : unsubmitted;
  return {
    decision: "allowed",
    exposures: exposed.map((item_id) => ({ item_id, block_id: block.block_id, kind: "early_reveal" })),
  };
}
