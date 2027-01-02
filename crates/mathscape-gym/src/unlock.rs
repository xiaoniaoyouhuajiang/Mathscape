//! Pure deterministic unlock & exposure engine (`proposal.md` §02, Product Default #1).
//!
//! Enforces:
//! - Orthogonal per-item state (`answer`, `hint_max`, `review_max`, `verification`).
//! - Append-only exposures (never cleared by re-answer, refresh, or model switch).
//! - Single-item feedback ONLY unlocks when `reveals ⊆ submitted_items`.
//! - Group review / early reveals require explicit user confirmation showing every
//!   `affected_item_ids`, then atomically emit `ExposureEvent`s BEFORE returning content.
//! - Missing or cyclic unlock graphs fail closed (full-group lock / error).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    error::GymContractError,
    types::{BlockId, FactId, ItemId},
    wire::{UnlockDependency, UnlockDependencyKind},
};

/// Orthogonal submission state for one item in a play session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AnswerState {
    #[default]
    Unanswered,
    Submitted,
}

/// Orthogonal verification state for one item's latest submission.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ItemVerificationState {
    #[default]
    Ungraded,
    Pending,
    Verified,
    Unknown,
}

/// Orthogonal learner progress state for one item (`proposal.md` §02).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ItemPlayState {
    pub answer: AnswerState,
    /// Highest revealed hint index (`0..=4`), or `None` if no hints revealed.
    pub hint_max: Option<u8>,
    /// Highest revealed review stage (`0..=5`).
    pub review_max: u8,
    pub verification: ItemVerificationState,
}

/// Append-only exposure classification (`proposal.md` §02).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExposureKind {
    EarlyReveal,
    PriorResearch,
    CrossPackPropagated,
    Unknown,
}

/// Atomic append-only exposure record that MUST be persisted before delivering revealed content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExposureEvent {
    pub item_id: ItemId,
    pub block_id: Option<BlockId>,
    pub kind: ExposureKind,
}

/// Canonical unlockable teaching block specification in a packet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnlockBlockSpec {
    pub block_id: BlockId,
    pub kind: UnlockDependencyKind,
    /// Optional 0-based hint level (`0..=4`) or 1-based stage level (`1..=5`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    /// Items that normally must be submitted before unlocking without early exposure.
    pub requires_submitted: Vec<ItemId>,
    /// All items whose solution/structure information this block discloses.
    pub reveals: Vec<ItemId>,
    /// Prerequisite block IDs within the same packet that must already be revealed.
    #[serde(default)]
    pub requires_blocks: Vec<BlockId>,
    /// Fact IDs referenced by this block (validated against the packet's verified facts).
    #[serde(default)]
    pub fact_refs: Vec<FactId>,
    /// True if revealing this block marks `reveals` items as exposed when unanswered.
    #[serde(default)]
    pub marks_exposed: bool,
}

impl UnlockBlockSpec {
    /// Lift a `gym/1` wire `UnlockDependency` into a host `UnlockBlockSpec`, automatically
    /// inferring monotone prerequisite chains for progressive hints (`H0 -> H1 -> ... -> H4`)
    /// and 5-stage group reviews (`stage_1 -> stage_2 -> ... -> stage_5`).
    pub fn from_wire_dependencies(
        deps: &[UnlockDependency],
    ) -> Result<Vec<Self>, GymContractError> {
        let mut specs = Vec::with_capacity(deps.len());
        let mut known_ids: BTreeSet<String> = BTreeSet::new();
        for dep in deps {
            known_ids.insert(dep.block_id.clone());
        }

        for dep in deps {
            let block_id = BlockId::parse(dep.block_id.clone())?;
            let mut requires_submitted = Vec::with_capacity(dep.requires_items.len());
            for item in &dep.requires_items {
                requires_submitted.push(ItemId::parse(item.clone())?);
            }
            let mut reveals = Vec::with_capacity(dep.affected_item_ids.len());
            for item in &dep.affected_item_ids {
                reveals.push(ItemId::parse(item.clone())?);
            }

            let mut level = None;
            let mut requires_blocks = Vec::new();
            match dep.kind {
                UnlockDependencyKind::ProgressiveHint => {
                    // Format emitted by Task A: `item_hint:<item_id>:<1..=5>` -> 0-based level 0..=4.
                    if let Some((prefix, lvl_str)) = dep.block_id.rsplit_once(':')
                        && let Ok(one_based) = lvl_str.parse::<u8>()
                        && (1..=5).contains(&one_based)
                    {
                        level = Some(one_based - 1);
                        if one_based > 1 {
                            let prev = format!("{prefix}:{}", one_based - 1);
                            if known_ids.contains(&prev) {
                                requires_blocks.push(BlockId::parse(prev)?);
                            }
                        }
                    }
                }
                UnlockDependencyKind::GroupReviewStage => {
                    // Format emitted by Task A: `stage_<1..=5>`.
                    if let Some(num_str) = dep.block_id.strip_prefix("stage_")
                        && let Ok(stage_num) = num_str.parse::<u8>()
                        && (1..=5).contains(&stage_num)
                    {
                        level = Some(stage_num);
                        if stage_num > 1 {
                            let prev = format!("stage_{}", stage_num - 1);
                            if known_ids.contains(&prev) {
                                requires_blocks.push(BlockId::parse(prev)?);
                            }
                        }
                    }
                }
                UnlockDependencyKind::SingleItemFeedback => {}
            }

            specs.push(Self {
                block_id,
                kind: dep.kind,
                level,
                requires_submitted,
                reveals,
                requires_blocks,
                fact_refs: Vec::new(),
                marks_exposed: dep.marks_exposed.unwrap_or(false),
            });
        }

        Ok(specs)
    }
}

/// Outcome of evaluating a reveal request under Product Default #1.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum RevealDecision {
    /// Block may be delivered immediately; persist `exposures_to_record` in the SAME write
    /// transaction before returning content to the UI.
    Allowed {
        block_id: BlockId,
        affected_item_ids: Vec<ItemId>,
        exposures_to_record: Vec<ExposureEvent>,
    },
    /// Early reveal requires explicit second confirmation displaying `affected_item_ids`.
    NeedsEarlyConfirmation {
        block_id: BlockId,
        affected_item_ids: Vec<ItemId>,
        unsubmitted_items: Vec<ItemId>,
    },
    /// Block is locked (prerequisite block missing, or single-item feedback would leak an unsubmitted item).
    Locked {
        block_id: BlockId,
        missing_submitted: Vec<ItemId>,
        missing_blocks: Vec<BlockId>,
    },
}

/// Validate that all block IDs are unique, all item/block references stay within the packet,
/// `reveals` is non-empty for every block, and `requires_blocks` forms an acyclic DAG.
pub fn validate_unlock_graph(
    pack_items: &[ItemId],
    blocks: &[UnlockBlockSpec],
) -> Result<(), GymContractError> {
    if pack_items.is_empty() {
        return Err(GymContractError::UnlockGraphInvalid(
            "packet has no items".to_owned(),
        ));
    }
    if blocks.is_empty() {
        return Err(GymContractError::UnlockGraphInvalid(
            "unlock graph has no blocks".to_owned(),
        ));
    }

    let item_set: BTreeSet<&ItemId> = pack_items.iter().collect();
    let mut block_map: BTreeMap<&BlockId, &UnlockBlockSpec> = BTreeMap::new();
    for block in blocks {
        if block_map.insert(&block.block_id, block).is_some() {
            return Err(GymContractError::UnlockGraphInvalid(format!(
                "duplicate block_id: {}",
                block.block_id
            )));
        }
        if block.reveals.is_empty() {
            return Err(GymContractError::UnlockGraphInvalid(format!(
                "block {} has empty reveals scope (must fail closed)",
                block.block_id
            )));
        }
        for item in &block.requires_submitted {
            if !item_set.contains(item) {
                return Err(GymContractError::UnlockGraphInvalid(format!(
                    "block {} requires unknown item {item}",
                    block.block_id
                )));
            }
        }
        for item in &block.reveals {
            if !item_set.contains(item) {
                return Err(GymContractError::UnlockGraphInvalid(format!(
                    "block {} reveals unknown item {item}",
                    block.block_id
                )));
            }
        }
    }

    // Validate block dependencies exist and form a DAG (Kahn's algorithm).
    let mut indegree: BTreeMap<&BlockId, usize> =
        block_map.keys().map(|id| (*id, 0usize)).collect();
    let mut outgoing: BTreeMap<&BlockId, Vec<&BlockId>> = BTreeMap::new();

    for block in blocks {
        for req in &block.requires_blocks {
            if !block_map.contains_key(req) {
                return Err(GymContractError::UnlockGraphInvalid(format!(
                    "block {} depends on unknown block {req}",
                    block.block_id
                )));
            }
            if req == &block.block_id {
                return Err(GymContractError::UnlockGraphInvalid(format!(
                    "block {} depends on itself",
                    block.block_id
                )));
            }
            *indegree.get_mut(&block.block_id).expect("present") += 1;
            outgoing.entry(req).or_default().push(&block.block_id);
        }
    }

    let mut queue: VecDeque<&BlockId> = indegree
        .iter()
        .filter_map(|(id, deg)| (*deg == 0).then_some(*id))
        .collect();
    let mut visited = 0usize;
    while let Some(cur) = queue.pop_front() {
        visited += 1;
        if let Some(children) = outgoing.get(cur) {
            for child in children {
                let deg = indegree.get_mut(child).expect("present");
                *deg -= 1;
                if *deg == 0 {
                    queue.push_back(child);
                }
            }
        }
    }

    if visited != block_map.len() {
        return Err(GymContractError::UnlockGraphInvalid(
            "cycle detected in unlock block dependency graph".to_owned(),
        ));
    }

    Ok(())
}

/// Evaluate whether `target_block_id` can be revealed given current item states and
/// already-revealed blocks.
///
/// Rules (`proposal.md` §02 & Product Default #1):
/// 1. Every `requires_blocks` prerequisite must already be revealed (otherwise `Locked`).
/// 2. For `SingleItemFeedback`: `reveals` MUST be a subset of submitted items; if any revealed
///    item (including any sibling) is still unanswered, returns `Locked` (never leaks sibling!).
/// 3. For `GroupReviewStage` or `ProgressiveHint` with `marks_exposed` / unsubmitted `requires_submitted`
///    or sibling `reveals`:
///    - If every item in `requires_submitted ∪ reveals` is submitted, unlocks cleanly with zero new exposures.
///    - If `kind == ProgressiveHint` and `!marks_exposed` and `requires_submitted` is satisfied and all
///      `reveals` are either the requested item or submitted, unlocks cleanly with zero exposures.
///    - Otherwise requires explicit `confirm_early == true`:
///      - `confirm_early == false` -> `NeedsEarlyConfirmation` with exact `affected_item_ids` & `unsubmitted_items`.
///      - `confirm_early == true` -> `Allowed` with atomic `ExposureEvent { kind: EarlyReveal }` for every
///        item in `reveals` that is not yet submitted (or every item in `reveals` when `marks_exposed`).
pub fn evaluate_reveal(
    pack_items: &[ItemId],
    blocks: &[UnlockBlockSpec],
    item_states: &BTreeMap<ItemId, ItemPlayState>,
    revealed_blocks: &BTreeSet<BlockId>,
    target_block_id: &BlockId,
    confirm_early: bool,
) -> Result<RevealDecision, GymContractError> {
    validate_unlock_graph(pack_items, blocks)?;

    let Some(block) = blocks.iter().find(|b| &b.block_id == target_block_id) else {
        return Err(GymContractError::UnlockGraphInvalid(format!(
            "unknown target block_id: {target_block_id}"
        )));
    };

    // Already revealed blocks are idempotently readable without extra exposure.
    if revealed_blocks.contains(target_block_id) {
        return Ok(RevealDecision::Allowed {
            block_id: block.block_id.clone(),
            affected_item_ids: block.reveals.clone(),
            exposures_to_record: Vec::new(),
        });
    }

    // Check prerequisite blocks first (always hard-locked if missing).
    let missing_blocks: Vec<BlockId> = block
        .requires_blocks
        .iter()
        .filter(|req| !revealed_blocks.contains(*req))
        .cloned()
        .collect();
    if !missing_blocks.is_empty() {
        return Ok(RevealDecision::Locked {
            block_id: block.block_id.clone(),
            missing_submitted: Vec::new(),
            missing_blocks,
        });
    }

    let is_submitted = |id: &ItemId| -> bool {
        item_states
            .get(id)
            .is_some_and(|st| st.answer == AnswerState::Submitted)
    };

    let missing_required_items: Vec<ItemId> = block
        .requires_submitted
        .iter()
        .filter(|id| !is_submitted(id))
        .cloned()
        .collect();

    let unsubmitted_revealed: Vec<ItemId> = block
        .reveals
        .iter()
        .filter(|id| !is_submitted(id))
        .cloned()
        .collect();

    match block.kind {
        UnlockDependencyKind::SingleItemFeedback => {
            // Product Default #1: single-item feedback NEVER leaks an unsubmitted item (self or sibling).
            let mut missing: Vec<ItemId> = Vec::new();
            for id in missing_required_items
                .into_iter()
                .chain(unsubmitted_revealed)
            {
                if !missing.contains(&id) {
                    missing.push(id);
                }
            }
            if !missing.is_empty() {
                return Ok(RevealDecision::Locked {
                    block_id: block.block_id.clone(),
                    missing_submitted: missing,
                    missing_blocks: Vec::new(),
                });
            }
            Ok(RevealDecision::Allowed {
                block_id: block.block_id.clone(),
                affected_item_ids: block.reveals.clone(),
                exposures_to_record: Vec::new(),
            })
        }
        UnlockDependencyKind::ProgressiveHint => {
            // Non-exposing hints (H0..H3) that do not require unsubmitted items unlock immediately.
            // Exposing hints (e.g., H4 / `marks_exposed: true`) or hints touching unsubmitted siblings
            // require explicit early confirmation if any revealed item is still unanswered.
            let needs_exposure_gate = !missing_required_items.is_empty()
                || (block.marks_exposed && !unsubmitted_revealed.is_empty())
                || (block.reveals.len() > 1 && !unsubmitted_revealed.is_empty());

            if !needs_exposure_gate {
                return Ok(RevealDecision::Allowed {
                    block_id: block.block_id.clone(),
                    affected_item_ids: block.reveals.clone(),
                    exposures_to_record: Vec::new(),
                });
            }

            let unsubmitted_union = union_items(&missing_required_items, &unsubmitted_revealed);
            if !confirm_early {
                return Ok(RevealDecision::NeedsEarlyConfirmation {
                    block_id: block.block_id.clone(),
                    affected_item_ids: block.reveals.clone(),
                    unsubmitted_items: unsubmitted_union,
                });
            }

            let exposures = unsubmitted_union
                .into_iter()
                .map(|item_id| ExposureEvent {
                    item_id,
                    block_id: Some(block.block_id.clone()),
                    kind: ExposureKind::EarlyReveal,
                })
                .collect();
            Ok(RevealDecision::Allowed {
                block_id: block.block_id.clone(),
                affected_item_ids: block.reveals.clone(),
                exposures_to_record: exposures,
            })
        }
        UnlockDependencyKind::GroupReviewStage => {
            let unsubmitted_union = union_items(&missing_required_items, &unsubmitted_revealed);
            if unsubmitted_union.is_empty() {
                return Ok(RevealDecision::Allowed {
                    block_id: block.block_id.clone(),
                    affected_item_ids: block.reveals.clone(),
                    exposures_to_record: Vec::new(),
                });
            }
            if !confirm_early {
                return Ok(RevealDecision::NeedsEarlyConfirmation {
                    block_id: block.block_id.clone(),
                    affected_item_ids: block.reveals.clone(),
                    unsubmitted_items: unsubmitted_union,
                });
            }
            let exposures = block
                .reveals
                .iter()
                .filter(|id| !is_submitted(id))
                .map(|item_id| ExposureEvent {
                    item_id: item_id.clone(),
                    block_id: Some(block.block_id.clone()),
                    kind: ExposureKind::EarlyReveal,
                })
                .collect();
            Ok(RevealDecision::Allowed {
                block_id: block.block_id.clone(),
                affected_item_ids: block.reveals.clone(),
                exposures_to_record: exposures,
            })
        }
    }
}

fn union_items(a: &[ItemId], b: &[ItemId]) -> Vec<ItemId> {
    let mut out = Vec::new();
    for id in a.iter().chain(b.iter()) {
        if !out.contains(id) {
            out.push(id.clone());
        }
    }
    out
}
