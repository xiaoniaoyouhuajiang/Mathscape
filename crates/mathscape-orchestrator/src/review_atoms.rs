//! Fine-grained review atoms and deterministic content-preserving splitting
//! for Phase2 staged proposals (docs/proposals/inquiry-anchored-learning-map-v0.1.md §6.3, D16–D19).
//!
//! Pure domain logic: no SQLite, no filesystem, no network.
//!
//! * Every non-`source_span` entry in `proposed_objects` and `proposed_relations`
//!   is a [`ReviewAtom`] keyed by its `local_ref`.
//! * `source_span` entries are never standalone checkboxes; they ride along
//!   automatically with whichever atoms reference them (`attached_spans`).
//! * **D16 (partial accept / split)**: remaining unaccepted atoms become a new
//!   version `v + 1` of the same `change_set_id` (`proposed_by = "system:split"`),
//!   preserving `local_ref` and stable IDs while rewriting `$new:<accepted_ref>`
//!   references to their newly accepted stable IDs.
//! * **D17 (item reject)**: rejecting an atom computes its transitive intra-version
//!   dependent closure so no dangling `$new:` references survive into `v + 1`.
//! * **D19 (default low-risk selection)**: only warning-free `source_unit` /
//!   `source_relation` (non-`retire`) atoms whose transitive dependencies are also
//!   default-selected start checked; semantic / representation items and any atom
//!   carrying a `warn` / `error` diagnostic start unchecked.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use mathscape_domain::UserChangeOperation;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

/// Author marker recorded on versions created by deterministic system splits (D16).
pub const SYSTEM_SPLIT_ACTOR: &str = "system:split";

/// Author marker recorded on versions created by direct user amendments in review (R4 / Slice 5).
pub const USER_AMEND_ACTOR: &str = "user:amend";

/// Semantic / representation proposal item kinds (always require explicit review per D19).
const SEMANTIC_KINDS: [&str; 16] = [
    "semantic_entity",
    "alignment",
    "debt",
    "dialect_scope",
    "representation_core",
    "representation_binding",
    "proof_context",
    "proof_state",
    "proof_transition",
    "expression_candidate",
    "evidence",
    "operational_profile",
    "theory_adapter",
    "inference",
    "transport",
    "macro",
];

/// Keys whose string values (or arrays of strings) can carry bare local refs in
/// source-layer payloads (`source_unit` / `source_relation`).
const SOURCE_REF_KEYS: [&str; 7] = [
    "parent",
    "source",
    "target",
    "source_span",
    "source_spans",
    "evidence_spans",
    "candidate_targets",
];

/// One independently reviewable item inside a staged proposal version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewAtom {
    pub local_ref: String,
    pub object_id: Option<String>,
    /// `"object"` (`proposed_objects`) or `"relation"` (`proposed_relations`).
    pub slot: String,
    pub kind: String,
    pub op: String,
    /// Direct intra-version dependencies on other review atoms (`local_ref`s).
    pub depends_on: Vec<String>,
    /// Local `source_span` `local_ref`s referenced by this atom.
    pub attached_spans: Vec<String>,
    /// Non-`head_integrity` `warn` / `error` diagnostic codes targeting this atom
    /// (or its attached spans, or the proposal as a whole).
    pub warning_codes: Vec<String>,
    /// Mechanical source-layer item (`source_unit` / `source_relation`, non-`retire`)
    /// with zero warnings.
    pub low_risk: bool,
    /// D19 default selection: `low_risk` and closed under `depends_on`.
    pub default_selected: bool,
}

/// Deterministic `v + 1` version produced by partial accept or partial reject.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitVersionSpec {
    pub change_set_id: String,
    pub version: i64,
    pub request_id: String,
    pub request_fingerprint: String,
    pub proposal_fingerprint: String,
    pub proposal: Value,
    pub result: Value,
    /// Atom `local_ref`s remaining in `v + 1`.
    pub remaining_refs: Vec<String>,
    /// All stable IDs staged in `v + 1` (remaining atoms plus remaining spans).
    pub remaining_object_ids: BTreeSet<String>,
    /// Cross-change-set dependencies still referenced by `v + 1`:
    /// `(depends_on_change_set_id, depends_on_version, referenced_ids)`.
    pub retained_dependencies: Vec<(String, i64, Vec<String>)>,
}

/// Output of splitting a staged version for partial (or full) item acceptance.
#[derive(Clone, Debug)]
pub struct PartialAcceptPlan {
    /// Accepted atom `local_ref`s (closed over intra-version `depends_on`), in proposal order.
    pub accepted_refs: Vec<String>,
    /// Local `source_span` `local_ref`s riding along with `accepted_refs`.
    pub accepted_spans: Vec<String>,
    /// All stable IDs touched/created by `accepted_refs ∪ accepted_spans`.
    pub accepted_object_ids: BTreeSet<String>,
    /// Compiled `UserChangeOperation`s for `accepted_refs ∪ accepted_spans`, in order.
    pub operations: Vec<UserChangeOperation>,
    /// External `mathscape:...` object IDs referenced by `accepted_refs` (for
    /// determining which cross-change-set upstream dependencies are actually needed).
    pub referenced_external_ids: BTreeSet<String>,
    /// `None` when all atoms were selected (full accept); `Some` when unaccepted
    /// atoms are split into `v + 1`.
    pub remainder: Option<SplitVersionSpec>,
}

/// Output of splitting a staged version for item-level rejection (D17).
#[derive(Clone, Debug)]
pub struct PartialRejectPlan {
    /// Rejected atom `local_ref`s (closed over transitive intra-version dependents).
    pub rejected_refs: Vec<String>,
    /// Stable IDs staged in `v` that will NOT exist in `v + 1` (rejected atoms
    /// plus any `source_span`s that lost all consumers).
    pub rejected_object_ids: BTreeSet<String>,
    /// `None` when all atoms are rejected (full discard); `Some` when surviving
    /// atoms are split into `v + 1`.
    pub remainder: Option<SplitVersionSpec>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReviewAtomError {
    #[error("empty_selection: 至少选择一个条目")]
    EmptySelection,
    #[error("unknown_atom: 条目 {0} 不在本提案中")]
    UnknownAtom(String),
    #[error("missing_compiled_operations: 提案缺少可执行的编译操作")]
    MissingCompiledOperations,
    #[error("invalid_split: {0}")]
    InvalidSplit(String),
    #[error("invalid_amendment: {0}")]
    InvalidAmendment(String),
    #[error("no_changes: 未检测到任何字段改动")]
    NoChanges,
}

/// One field-level before/after delta produced when a user directly amends a staged item (R4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AmendedFieldDiff {
    /// Dot-separated field path relative to `payload` (for `create`), `changes` (for `edit`),
    /// or the relation entry (for `source_relation` `create`).
    pub field: String,
    /// `true` when this field is NOT in the S4.3 / source-layer edit whitelist (i.e. an
    /// identity field on an unaccepted `create` item, which turns downstream dependents `blocked`).
    pub is_identity: bool,
    /// `true` when this field affects mathematical substance rather than purely editorial
    /// display wording (`plain_label`, `plain_note`, `description`, `aliases`, etc.) — C2 / V7.
    #[serde(default)]
    pub is_substantive: bool,
    pub before: Value,
    pub after: Value,
}

/// Result of classifying a user's direct edit to one staged item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AmendmentClassification {
    pub local_ref: String,
    pub slot: String,
    pub kind: String,
    pub op: String,
    pub identity_changed: bool,
    /// `true` when at least one modified field carries mathematical substance (C2 / V7).
    pub substantive_changed: bool,
    pub diffs: Vec<AmendedFieldDiff>,
}

/// Auditable amendment metadata stored in `result["amendment"]` and accumulated in
/// `result["user_amendments"][object_id]`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemAmendmentSummary {
    pub amended_by: String,
    pub from_version: i64,
    pub local_ref: String,
    pub object_id: String,
    pub kind: String,
    pub op: String,
    pub identity_changed: bool,
    /// `true` when any surviving net diff modifies a substantive mathematical field (C2 / V7).
    #[serde(default)]
    pub substantive_changed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub diffs: Vec<AmendedFieldDiff>,
    pub amended_at: String,
}

/// Derives all [`ReviewAtom`]s of a proposal version deterministically.
pub fn derive_review_atoms(proposal: &Value, result: &Value) -> Vec<ReviewAtom> {
    let staged_ids = staged_ids_map(result);
    let objects = proposal
        .get("proposed_objects")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let relations = proposal
        .get("proposed_relations")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut span_refs = BTreeSet::<String>::new();
    let mut atom_refs = BTreeSet::<String>::new();
    for obj in objects {
        let Some(local_ref) = obj.get("local_ref").and_then(Value::as_str) else {
            continue;
        };
        let kind = obj.get("kind").and_then(Value::as_str).unwrap_or("");
        if kind == "source_span" {
            span_refs.insert(local_ref.to_owned());
        } else {
            atom_refs.insert(local_ref.to_owned());
        }
    }
    for rel in relations {
        if let Some(local_ref) = rel.get("local_ref").and_then(Value::as_str) {
            atom_refs.insert(local_ref.to_owned());
        }
    }

    let (diag_by_ref, proposal_wide_warns) = collect_warning_codes(result);

    let mut atoms = Vec::new();
    for obj in objects {
        let Some(local_ref) = obj.get("local_ref").and_then(Value::as_str) else {
            continue;
        };
        let kind = obj.get("kind").and_then(Value::as_str).unwrap_or("");
        if kind == "source_span" {
            continue;
        }
        let op = obj.get("op").and_then(Value::as_str).unwrap_or("create");
        let object_id = obj
            .get("target_id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| staged_ids.get(local_ref).cloned());

        let mut refs = BTreeSet::new();
        collect_item_local_refs(obj, is_semantic(kind), &atom_refs, &span_refs, &mut refs);
        refs.remove(local_ref);

        let depends_on: Vec<String> = refs
            .iter()
            .filter(|r| atom_refs.contains(r.as_str()))
            .cloned()
            .collect();
        let attached_spans: Vec<String> = refs
            .iter()
            .filter(|r| span_refs.contains(r.as_str()))
            .cloned()
            .collect();

        let warning_codes = atom_warning_codes(
            local_ref,
            &attached_spans,
            &diag_by_ref,
            &proposal_wide_warns,
        );
        let low_risk = is_low_risk(kind, op, &warning_codes);
        atoms.push(ReviewAtom {
            local_ref: local_ref.to_owned(),
            object_id,
            slot: "object".into(),
            kind: kind.to_owned(),
            op: op.to_owned(),
            depends_on,
            attached_spans,
            warning_codes,
            low_risk,
            default_selected: low_risk,
        });
    }

    for rel in relations {
        let Some(local_ref) = rel.get("local_ref").and_then(Value::as_str) else {
            continue;
        };
        let kind = rel
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("source_relation");
        let op = rel.get("op").and_then(Value::as_str).unwrap_or("create");
        let object_id = rel
            .get("target_id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| staged_ids.get(local_ref).cloned());

        let mut refs = BTreeSet::new();
        collect_item_local_refs(rel, false, &atom_refs, &span_refs, &mut refs);
        refs.remove(local_ref);

        let depends_on: Vec<String> = refs
            .iter()
            .filter(|r| atom_refs.contains(r.as_str()))
            .cloned()
            .collect();
        let attached_spans: Vec<String> = refs
            .iter()
            .filter(|r| span_refs.contains(r.as_str()))
            .cloned()
            .collect();

        let warning_codes = atom_warning_codes(
            local_ref,
            &attached_spans,
            &diag_by_ref,
            &proposal_wide_warns,
        );
        let low_risk = is_low_risk(kind, op, &warning_codes);
        atoms.push(ReviewAtom {
            local_ref: local_ref.to_owned(),
            object_id,
            slot: "relation".into(),
            kind: kind.to_owned(),
            op: op.to_owned(),
            depends_on,
            attached_spans,
            warning_codes,
            low_risk,
            default_selected: low_risk,
        });
    }

    // D19 fixed-point: an atom is default-selected only if all its transitive
    // intra-version dependencies are also default-selected.
    loop {
        let selected: BTreeSet<String> = atoms
            .iter()
            .filter(|atom| atom.default_selected)
            .map(|atom| atom.local_ref.clone())
            .collect();
        let mut changed = false;
        for atom in &mut atoms {
            if atom.default_selected
                && atom
                    .depends_on
                    .iter()
                    .any(|dep| !selected.contains(dep.as_str()))
            {
                atom.default_selected = false;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    atoms
}

/// Closes `requested` upward over intra-version `depends_on` (preserving proposal order).
pub fn select_closure(
    atoms: &[ReviewAtom],
    requested: &[String],
) -> Result<Vec<String>, ReviewAtomError> {
    if requested.is_empty() {
        return Err(ReviewAtomError::EmptySelection);
    }
    let by_ref: BTreeMap<&str, &ReviewAtom> = atoms
        .iter()
        .map(|atom| (atom.local_ref.as_str(), atom))
        .collect();
    let mut visited = BTreeSet::<String>::new();
    let mut queue = VecDeque::<String>::new();
    for local_ref in requested {
        if !by_ref.contains_key(local_ref.as_str()) {
            return Err(ReviewAtomError::UnknownAtom(local_ref.clone()));
        }
        if visited.insert(local_ref.clone()) {
            queue.push_back(local_ref.clone());
        }
    }
    while let Some(current) = queue.pop_front() {
        if let Some(atom) = by_ref.get(current.as_str()) {
            for dep in &atom.depends_on {
                if by_ref.contains_key(dep.as_str()) && visited.insert(dep.clone()) {
                    queue.push_back(dep.clone());
                }
            }
        }
    }
    Ok(atoms
        .iter()
        .filter(|atom| visited.contains(&atom.local_ref))
        .map(|atom| atom.local_ref.clone())
        .collect())
}

/// Closes `requested` downward over transitive intra-version dependents (D17),
/// returning rejected `local_ref`s in proposal order.
pub fn reject_closure(
    atoms: &[ReviewAtom],
    requested: &[String],
) -> Result<Vec<String>, ReviewAtomError> {
    if requested.is_empty() {
        return Err(ReviewAtomError::EmptySelection);
    }
    let known: BTreeSet<&str> = atoms.iter().map(|atom| atom.local_ref.as_str()).collect();
    let mut dependents = BTreeMap::<&str, Vec<&str>>::new();
    for atom in atoms {
        for dep in &atom.depends_on {
            dependents
                .entry(dep.as_str())
                .or_default()
                .push(atom.local_ref.as_str());
        }
    }
    let mut visited = BTreeSet::<String>::new();
    let mut queue = VecDeque::<String>::new();
    for local_ref in requested {
        if !known.contains(local_ref.as_str()) {
            return Err(ReviewAtomError::UnknownAtom(local_ref.clone()));
        }
        if visited.insert(local_ref.clone()) {
            queue.push_back(local_ref.clone());
        }
    }
    while let Some(current) = queue.pop_front() {
        if let Some(children) = dependents.get(current.as_str()) {
            for child in children {
                if visited.insert((*child).to_owned()) {
                    queue.push_back((*child).to_owned());
                }
            }
        }
    }
    Ok(atoms
        .iter()
        .filter(|atom| visited.contains(&atom.local_ref))
        .map(|atom| atom.local_ref.clone())
        .collect())
}

/// Computes the accepted operations and optional `v + 1` split remainder (D16)
/// for accepting `selected_refs` of `(change_set_id, version)`.
///
/// `existing_dependencies` are `(depends_on_change_set_id, depends_on_version, referenced_ids)`
/// currently recorded on `(change_set_id, version)`.
#[allow(clippy::too_many_arguments)]
pub fn plan_partial_accept(
    change_set_id: &str,
    version: i64,
    proposal: &Value,
    result: &Value,
    compiled_operations: &[UserChangeOperation],
    existing_dependencies: &[(String, i64, Vec<String>)],
    selected_refs: &[String],
) -> Result<PartialAcceptPlan, ReviewAtomError> {
    let atoms = derive_review_atoms(proposal, result);
    let accepted_refs = select_closure(&atoms, selected_refs)?;
    let accepted_set: BTreeSet<String> = accepted_refs.iter().cloned().collect();
    let staged_ids = staged_ids_map(result);

    // Collect attached spans of accepted atoms, preserving proposal order.
    let mut accepted_span_set = BTreeSet::<String>::new();
    for atom in &atoms {
        if accepted_set.contains(&atom.local_ref) {
            for span in &atom.attached_spans {
                accepted_span_set.insert(span.clone());
            }
        }
    }
    let accepted_spans: Vec<String> = proposal_span_order(proposal)
        .into_iter()
        .filter(|s| accepted_span_set.contains(s))
        .collect();

    let mut accept_keep = accepted_set.clone();
    accept_keep.extend(accepted_span_set.iter().cloned());

    let operations =
        extract_subset_operations(proposal, &staged_ids, compiled_operations, &accept_keep)?;

    let accepted_object_ids = collect_object_ids_for_refs(proposal, &staged_ids, &accept_keep);
    let all_created_in_version = collect_created_object_ids(proposal, &staged_ids);
    let referenced_external_ids =
        collect_external_refs_for_subset(proposal, &accept_keep, &all_created_in_version);

    let remaining_atoms: Vec<&ReviewAtom> = atoms
        .iter()
        .filter(|atom| !accepted_set.contains(&atom.local_ref))
        .collect();

    let remainder = if remaining_atoms.is_empty() {
        None
    } else {
        // Rewrite map: any `$new:<ref>` pointing to an accepted atom OR an
        // accepted span becomes its newly committed stable ID.
        let mut rewrite_map = BTreeMap::<String, String>::new();
        for local_ref in &accept_keep {
            if let Some(id) = item_object_id(proposal, &staged_ids, local_ref) {
                rewrite_map.insert(local_ref.clone(), id);
            }
        }

        let remaining_atom_set: BTreeSet<String> = remaining_atoms
            .iter()
            .map(|atom| atom.local_ref.clone())
            .collect();
        let mut remaining_span_set = BTreeSet::<String>::new();
        for atom in &remaining_atoms {
            for span in &atom.attached_spans {
                // Spans already accepted in this commit are now in head, so
                // their `$new:` refs are rewritten to stable IDs and the
                // `source_span` create item does not need to stay in `v + 1`.
                if !accepted_span_set.contains(span) {
                    remaining_span_set.insert(span.clone());
                }
            }
        }
        let mut rem_keep = remaining_atom_set.clone();
        rem_keep.extend(remaining_span_set.iter().cloned());

        let rem_ops =
            extract_subset_operations(proposal, &staged_ids, compiled_operations, &rem_keep)?;

        Some(build_split_version(
            change_set_id,
            version,
            proposal,
            result,
            &staged_ids,
            existing_dependencies,
            &remaining_atoms
                .iter()
                .map(|a| a.local_ref.clone())
                .collect::<Vec<_>>(),
            &rem_keep,
            &rem_ops,
            Some(&rewrite_map),
            "partial_accept",
            &accepted_refs,
        )?)
    };

    Ok(PartialAcceptPlan {
        accepted_refs,
        accepted_spans,
        accepted_object_ids,
        operations,
        referenced_external_ids,
        remainder,
    })
}

/// Computes the rejected closure (D17) and optional `v + 1` split remainder
/// for rejecting `requested_refs` of `(change_set_id, version)`.
pub fn plan_partial_reject(
    change_set_id: &str,
    version: i64,
    proposal: &Value,
    result: &Value,
    compiled_operations: &[UserChangeOperation],
    existing_dependencies: &[(String, i64, Vec<String>)],
    requested_refs: &[String],
) -> Result<PartialRejectPlan, ReviewAtomError> {
    let atoms = derive_review_atoms(proposal, result);
    let rejected_refs = reject_closure(&atoms, requested_refs)?;
    let rejected_set: BTreeSet<String> = rejected_refs.iter().cloned().collect();
    let staged_ids = staged_ids_map(result);

    let remaining_atoms: Vec<&ReviewAtom> = atoms
        .iter()
        .filter(|atom| !rejected_set.contains(&atom.local_ref))
        .collect();

    if remaining_atoms.is_empty() {
        let all_ids: BTreeSet<String> = staged_ids.values().cloned().collect();
        return Ok(PartialRejectPlan {
            rejected_refs,
            rejected_object_ids: all_ids,
            remainder: None,
        });
    }

    let remaining_atom_set: BTreeSet<String> = remaining_atoms
        .iter()
        .map(|atom| atom.local_ref.clone())
        .collect();
    let mut remaining_span_set = BTreeSet::<String>::new();
    for atom in &remaining_atoms {
        for span in &atom.attached_spans {
            remaining_span_set.insert(span.clone());
        }
    }
    let mut rem_keep = remaining_atom_set.clone();
    rem_keep.extend(remaining_span_set.iter().cloned());

    let rem_ops = extract_subset_operations(proposal, &staged_ids, compiled_operations, &rem_keep)?;

    let remainder = build_split_version(
        change_set_id,
        version,
        proposal,
        result,
        &staged_ids,
        existing_dependencies,
        &remaining_atoms
            .iter()
            .map(|a| a.local_ref.clone())
            .collect::<Vec<_>>(),
        &rem_keep,
        &rem_ops,
        None,
        "partial_reject",
        &rejected_refs,
    )?;

    let all_staged_ids: BTreeSet<String> = staged_ids.values().cloned().collect();
    let rejected_object_ids: BTreeSet<String> = all_staged_ids
        .difference(&remainder.remaining_object_ids)
        .cloned()
        .collect();

    Ok(PartialRejectPlan {
        rejected_refs,
        rejected_object_ids,
        remainder: Some(remainder),
    })
}

/// Canonical JSON serialization matching `propose.rs` for deterministic fingerprints.
pub fn canonical_json(value: &Value) -> String {
    match value {
        Value::Object(object) => {
            let mut entries = object.iter().collect::<Vec<_>>();
            entries.sort_by_key(|(key, _)| *key);
            let mut output = String::from("{");
            for (index, (key, value)) in entries.into_iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                output.push_str(&serde_json::to_string(key).unwrap());
                output.push(':');
                output.push_str(&canonical_json(value));
            }
            output.push('}');
            output
        }
        Value::Array(values) => format!(
            "[{}]",
            values
                .iter()
                .map(canonical_json)
                .collect::<Vec<_>>()
                .join(",")
        ),
        _ => serde_json::to_string(value).unwrap(),
    }
}

/// Computes `proposal_fingerprint` (ignoring `request_id` and `supersedes`),
/// identical to `propose_changes`.
pub fn compute_proposal_fingerprint(proposal: &Value) -> String {
    let mut value = proposal.clone();
    if let Some(object) = value.as_object_mut() {
        object.remove("request_id");
        object.remove("supersedes");
    }
    format!("sha256:{}", sha256_hex(canonical_json(&value).as_bytes()))
}

/// Computes `request_fingerprint` over the complete proposal JSON.
pub fn compute_request_fingerprint(proposal: &Value) -> String {
    format!("sha256:{}", sha256_hex(canonical_json(proposal).as_bytes()))
}

#[allow(clippy::too_many_arguments)]
fn build_split_version(
    change_set_id: &str,
    old_version: i64,
    proposal: &Value,
    result: &Value,
    staged_ids: &BTreeMap<String, String>,
    existing_dependencies: &[(String, i64, Vec<String>)],
    remaining_refs: &[String],
    rem_keep: &BTreeSet<String>,
    rem_ops: &[UserChangeOperation],
    rewrite_map: Option<&BTreeMap<String, String>>,
    split_kind: &str,
    decided_refs: &[String],
) -> Result<SplitVersionSpec, ReviewAtomError> {
    let new_version = old_version + 1;
    let old_fp = result
        .get("proposal_fingerprint")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();

    let mut new_proposal = proposal.clone();
    let Some(root) = new_proposal.as_object_mut() else {
        return Err(ReviewAtomError::InvalidSplit(
            "proposal_json is not a JSON object".into(),
        ));
    };

    // Filter and optionally rewrite `proposed_objects`.
    if let Some(objects) = root.get("proposed_objects").and_then(Value::as_array) {
        let mut kept = Vec::new();
        for obj in objects {
            let Some(local_ref) = obj.get("local_ref").and_then(Value::as_str) else {
                continue;
            };
            if !rem_keep.contains(local_ref) {
                continue;
            }
            let mut cloned = obj.clone();
            if let Some(map) = rewrite_map {
                let semantic =
                    is_semantic(cloned.get("kind").and_then(Value::as_str).unwrap_or(""));
                rewrite_item_refs(&mut cloned, semantic, map);
            }
            kept.push(cloned);
        }
        root.insert("proposed_objects".into(), Value::Array(kept));
    }

    // Filter and optionally rewrite `proposed_relations`.
    if let Some(relations) = root.get("proposed_relations").and_then(Value::as_array) {
        let mut kept = Vec::new();
        for rel in relations {
            let Some(local_ref) = rel.get("local_ref").and_then(Value::as_str) else {
                continue;
            };
            if !rem_keep.contains(local_ref) {
                continue;
            }
            let mut cloned = rel.clone();
            if let Some(map) = rewrite_map {
                rewrite_item_refs(&mut cloned, false, map);
            }
            kept.push(cloned);
        }
        root.insert("proposed_relations".into(), Value::Array(kept));
    }

    // Keep `target_object` valid: if it pointed to an accepted local_ref, rewrite
    // to its accepted stable ID; if it pointed to a rejected local_ref, clear it
    // so the UI picks the primary remaining object.
    if let Some(target) = root
        .get("target_object")
        .and_then(Value::as_str)
        .map(str::to_owned)
    {
        let stripped = target.strip_prefix("$new:").unwrap_or(&target);
        if !rem_keep.contains(stripped) {
            if let Some(rewritten) = rewrite_map.and_then(|map| map.get(stripped)) {
                root.insert("target_object".into(), Value::String(rewritten.clone()));
            } else if target.starts_with("$new:") || staged_ids.contains_key(stripped) {
                root.insert("target_object".into(), Value::Null);
            }
        }
    }

    root.insert(
        "supersedes".into(),
        json!({
            "change_set_id": change_set_id,
            "version": old_version,
            "proposal_fingerprint": old_fp,
        }),
    );

    let proposal_fingerprint = compute_proposal_fingerprint(&new_proposal);
    let cs_short = &sha256_hex(change_set_id.as_bytes())[..16];
    let fp_short = proposal_fingerprint
        .strip_prefix("sha256:")
        .unwrap_or(&proposal_fingerprint);
    let fp_short = &fp_short[..fp_short.len().min(16)];
    let request_id = format!("system:split:{cs_short}:v{new_version}:{fp_short}");
    if let Some(root) = new_proposal.as_object_mut() {
        root.insert("request_id".into(), Value::String(request_id.clone()));
    }
    let request_fingerprint = compute_request_fingerprint(&new_proposal);

    // Filter `staged_ids` to remaining items (preserving exact stable IDs).
    let mut new_staged_ids = Map::new();
    let mut remaining_object_ids = BTreeSet::new();
    for local_ref in rem_keep {
        if let Some(id) = staged_ids.get(local_ref) {
            new_staged_ids.insert(local_ref.clone(), Value::String(id.clone()));
            remaining_object_ids.insert(id.clone());
        }
    }

    // Filter diagnostics & debts to remaining local_refs + proposal-level entries.
    let new_diagnostics: Vec<Value> = result
        .get("diagnostics")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter(|diag| match diag.get("local_ref").and_then(Value::as_str) {
                    Some(local_ref) => rem_keep.contains(local_ref),
                    None => true,
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();

    let new_debts: Vec<Value> = result
        .get("debts")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter(|debt| match debt.get("local_ref").and_then(Value::as_str) {
                    Some(local_ref) => rem_keep.contains(local_ref),
                    None => true,
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();

    // Filter cross-change-set dependencies to IDs still referenced by `v + 1`.
    let mut rem_external_ids = BTreeSet::new();
    collect_mathscape_ids(&new_proposal, &mut rem_external_ids);
    let mut retained_dependencies = Vec::new();
    for (dep_cs, dep_ver, ref_ids) in existing_dependencies {
        let kept_ids: Vec<String> = ref_ids
            .iter()
            .filter(|id| rem_external_ids.contains(id.as_str()))
            .cloned()
            .collect();
        if !kept_ids.is_empty() {
            retained_dependencies.push((dep_cs.clone(), *dep_ver, kept_ids));
        }
    }

    let compiled_operations_json = serde_json::to_value(rem_ops)
        .map_err(|error| ReviewAtomError::InvalidSplit(error.to_string()))?;

    let mut new_result = result.clone();
    if let Some(obj) = new_result.as_object_mut() {
        obj.insert("status".into(), json!("staged"));
        obj.insert("version".into(), json!(new_version));
        obj.insert(
            "proposal_fingerprint".into(),
            Value::String(proposal_fingerprint.clone()),
        );
        obj.insert("staged_ids".into(), Value::Object(new_staged_ids));
        obj.insert("compiled_operations".into(), compiled_operations_json);
        obj.insert("diagnostics".into(), Value::Array(new_diagnostics));
        obj.insert("debts".into(), Value::Array(new_debts));
        obj.insert(
            "supersedes".into(),
            json!({
                "change_set_id": change_set_id,
                "version": old_version,
            }),
        );
        obj.insert(
            "dependencies".into(),
            Value::Array(
                retained_dependencies
                    .iter()
                    .map(|(cs, ver, ids)| {
                        json!({
                            "change_set_id": cs,
                            "version": ver,
                            "referenced_ids": ids,
                        })
                    })
                    .collect(),
            ),
        );
        obj.insert(
            "split_from".into(),
            json!({
                "version": old_version,
                "kind": split_kind,
                "decided_refs": decided_refs,
            }),
        );
        obj.remove("decision");
        obj.remove("amendment");
        if let Some(existing_amendments) = result.get("user_amendments").and_then(Value::as_object)
        {
            let filtered: Map<String, Value> = existing_amendments
                .iter()
                .filter(|(oid, _)| remaining_object_ids.contains(oid.as_str()))
                .map(|(oid, val)| (oid.clone(), val.clone()))
                .collect();
            if filtered.is_empty() {
                obj.remove("user_amendments");
            } else {
                obj.insert("user_amendments".into(), Value::Object(filtered));
            }
        }
    }

    Ok(SplitVersionSpec {
        change_set_id: change_set_id.to_owned(),
        version: new_version,
        request_id,
        request_fingerprint,
        proposal_fingerprint,
        proposal: new_proposal,
        result: new_result,
        remaining_refs: remaining_refs.to_vec(),
        remaining_object_ids,
        retained_dependencies,
    })
}

fn is_semantic(kind: &str) -> bool {
    SEMANTIC_KINDS.contains(&kind)
}

/// S4.3 / source-layer editable field whitelist per proposal item `kind`.
/// Any field outside this whitelist is treated as an identity field.
pub fn editable_whitelist_for_kind(kind: &str) -> &'static [&'static str] {
    match kind {
        "source_unit" => &[
            "display_title",
            "parent",
            "completeness",
            "local_references",
        ],
        "source_relation" => &["relation", "source", "target", "evidence_spans"],
        "semantic_entity" => &[
            "preferred_labels",
            "aliases",
            "plain_label",
            "home_theory",
            "conventions",
            "mathlib_baseline",
            "description",
            "uses_entities",
            "exclusions",
            "outline_steps",
            "transition_refs",
            "terminal_state_refs",
            "method_patterns_used",
            "formal_evidence_refs",
            "inference_refs",
            "skeleton_steps",
            "instance_refs",
            "trigger_cues",
            "uses_representations",
            "macro_refs",
        ],
        "alignment" => &[
            "relation",
            "source_context",
            "target_context",
            "target_branches",
            "target_guards",
            "theory_adapter",
            "parameter_map",
            "term_index_map",
            "required_assumptions",
            "lost_information",
            "evidence_spans",
            "evidence_refs",
            "status",
            "map_label",
            "plain_note",
        ],
        "debt" => &[
            "status",
            "paid_by",
            "obligation",
            "failure_note",
            "payoff_hint",
        ],
        "dialect_scope" => &["label", "conventions", "local_symbols"],
        "representation_core" => &[
            "home_theory",
            "preferred_labels",
            "aliases",
            "plain_label",
            "represented_object",
            "operations",
            "invariants_and_domain",
            "conventions",
            "mathlib_baseline",
            "uses_entities",
            "default_profile",
            "description",
        ],
        "representation_binding" => &[
            "symbol_map",
            "theory_adapter",
            "operational_profile",
            "index_and_domain_adaptations",
            "lost_information",
            "evidence_spans",
            "evidence_refs",
            "status",
            "map_label",
            "plain_note",
        ],
        "proof_transition" => &[
            "operator_label",
            "used_assumptions",
            "instantiations",
            "used_entities",
            "discharges_assumptions",
            "source_unit",
            "evidence_refs",
            "transport_ref",
            "plain_note",
        ],
        "expression_candidate" => &[
            "candidate_status",
            "parsed_ast_artifact",
            "source_spans",
            "symbol_refs",
            "plain_note",
        ],
        "evidence" => &["summary", "supports", "caveats"],
        "operational_profile" => &[
            "label",
            "audience_kind",
            "preferred_operators",
            "cost_notes",
            "task_context",
            "description",
        ],
        "theory_adapter" => &[
            "label",
            "symbol_map",
            "assumption_map",
            "required_guards",
            "inverse_guards",
            "preserved_properties",
            "lost_information",
            "exceptions",
            "evidence_refs",
            "plain_note",
        ],
        "inference" => &[
            "level",
            "operator_label",
            "macro_ref",
            "witness_transition",
            "expands_to",
            "evidence_refs",
            "plain_note",
        ],
        "transport" => &[
            "label",
            "forward_map",
            "reverse_map",
            "source_schema",
            "target_schema",
            "preconditions",
            "preserved_invariants",
            "lost_information",
            "exclusions",
            "rebuild_evidence_refs",
            "reverse_evidence_refs",
            "witness_transitions",
            "plain_note",
        ],
        "macro" => &[
            "label",
            "declaration",
            "method_pattern",
            "expansion_refs",
            "trust_boundary_note",
            "trigger_cues",
            "scope",
            "value_notes",
            "evidence_refs",
        ],
        // `proof_context` and `proof_state` are immutable after creation (empty edit whitelist).
        _ => &[],
    }
}

/// Maps a field path recorded on a `create` payload (such as `"declaration.exclusions"`
/// or `"proof.outline_steps"`) to the flat field name used in `edit.changes` (`"exclusions"`,
/// `"outline_steps"`), so D18 override checks match across `create` and `edit`.
pub fn normalize_edit_field_name<'a>(kind: &str, field: &'a str) -> &'a str {
    if kind == "semantic_entity"
        && let Some((prefix, rest)) = field.split_once('.')
        && matches!(
            prefix,
            "declaration" | "problem_schema" | "mathematical_object" | "proof" | "method_pattern"
        )
    {
        return rest;
    }
    field
}

/// Purely surface/editorial display fields whose direct edit in R4 does NOT
/// require asynchronous agent mathematical re-verification (C2 / V7:
/// `docs/proposals/participatory-subgraph-v0.1.md` §4.5).
///
/// Everything outside this conservative list — mathematical statements, guards,
/// preconditions, exclusions, relations, symbol/assumption maps, transport maps,
/// proof steps, debts, conventions, kinds, and evidence summaries — is classified
/// as substantive.
pub fn is_editorial_only_field(kind: &str, field: &str) -> bool {
    mathscape_domain::is_editorial_only_amendment_field(kind, field)
}

/// Returns `true` when editing `field` on an object of `kind` modifies
/// mathematical substance and should trigger async agent review upon acceptance (C2 / V7).
pub fn is_substantive_amendment_field(kind: &str, field: &str) -> bool {
    !is_editorial_only_field(kind, field)
}

/// Returns `true` when any diff in `diffs` touches a substantive mathematical field.
pub fn has_substantive_amendment(kind: &str, diffs: &[AmendedFieldDiff]) -> bool {
    diffs
        .iter()
        .any(|d| d.is_substantive || is_substantive_amendment_field(kind, &d.field))
}

/// Extracts substantive amended field names from a serialized `ItemAmendmentSummary` JSON
/// entry (backwards-compatible with pre-C2 records lacking `isSubstantive`).
pub fn extract_substantive_fields_from_amendment_value(amendment: &Value) -> Vec<String> {
    let kind = amendment.get("kind").and_then(Value::as_str).unwrap_or("");
    let Some(diffs) = amendment.get("diffs").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut fields = Vec::new();
    for diff in diffs {
        let Some(field) = diff.get("field").and_then(Value::as_str) else {
            continue;
        };
        let flagged = diff
            .get("isSubstantive")
            .or_else(|| diff.get("is_substantive"))
            .and_then(Value::as_bool);
        let substantive = flagged.unwrap_or_else(|| is_substantive_amendment_field(kind, field));
        if substantive && !fields.iter().any(|existing| existing == field) {
            fields.push(field.to_owned());
        }
    }
    fields
}

fn is_field_whitelisted(kind: &str, field: &str, is_edit: bool) -> bool {
    let whitelist = editable_whitelist_for_kind(kind);
    if is_edit {
        return whitelist.contains(&field);
    }
    if kind == "semantic_entity" {
        if let Some((prefix, rest)) = field.split_once('.') {
            return match prefix {
                "declaration" | "problem_schema" | "mathematical_object" => {
                    matches!(rest, "uses_entities" | "exclusions")
                }
                "proof" => matches!(
                    rest,
                    "outline_steps"
                        | "transition_refs"
                        | "terminal_state_refs"
                        | "uses_entities"
                        | "method_patterns_used"
                        | "formal_evidence_refs"
                        | "inference_refs"
                ),
                "method_pattern" => matches!(
                    rest,
                    "skeleton_steps"
                        | "instance_refs"
                        | "trigger_cues"
                        | "uses_representations"
                        | "exclusions"
                        | "macro_refs"
                        | "uses_entities"
                ),
                _ => false,
            };
        }
        return matches!(
            field,
            "preferred_labels"
                | "aliases"
                | "plain_label"
                | "home_theory"
                | "conventions"
                | "mathlib_baseline"
                | "description"
        );
    }
    whitelist.contains(&field)
}

fn json_eq_semantic(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Array(la), Value::Array(lb)) if la.is_empty() && lb.is_empty() => true,
        _ => canonical_json(a) == canonical_json(b),
    }
}

fn diff_json_object(
    kind: &str,
    prefix: &str,
    old_map: &Map<String, Value>,
    new_map: &Map<String, Value>,
    descend_nested_bodies: bool,
    is_edit: bool,
    out: &mut Vec<AmendedFieldDiff>,
) {
    let mut keys = BTreeSet::<&str>::new();
    for k in old_map.keys() {
        keys.insert(k.as_str());
    }
    for k in new_map.keys() {
        keys.insert(k.as_str());
    }
    for key in keys {
        let old_val = old_map.get(key).unwrap_or(&Value::Null);
        let new_val = new_map.get(key).unwrap_or(&Value::Null);
        // Treat omitted optional null/empty-array fields identically when both absent/null.
        if json_eq_semantic(old_val, new_val) {
            continue;
        }
        let field_path = if prefix.is_empty() {
            key.to_owned()
        } else {
            format!("{prefix}.{key}")
        };
        if descend_nested_bodies
            && kind == "semantic_entity"
            && prefix.is_empty()
            && matches!(
                key,
                "declaration"
                    | "problem_schema"
                    | "mathematical_object"
                    | "proof"
                    | "method_pattern"
            )
            && let (Some(om), Some(nm)) = (old_val.as_object(), new_val.as_object())
        {
            diff_json_object(kind, key, om, nm, false, is_edit, out);
            continue;
        }
        out.push(AmendedFieldDiff {
            is_identity: !is_field_whitelisted(kind, &field_path, is_edit),
            is_substantive: is_substantive_amendment_field(kind, &field_path),
            field: field_path,
            before: old_val.clone(),
            after: new_val.clone(),
        });
    }
}

/// Validates and classifies a user's direct edit to a single staged proposal item (R4).
///
/// * Enforces immutable envelope fields (`local_ref`, `kind`, `op`, and for `edit`: `target_id`,
///   `expected_revision`).
/// * Refuses amending `retire` items or `source_span` items.
/// * On `op == "edit"`, rejects any field outside the S4.3 / source-layer whitelist
///   (identity-field changes are strictly limited to unaccepted `create` items).
/// * On `op == "create"`, computes field-level diffs and sets `identity_changed` whenever
///   any modified field lies outside the edit whitelist.
pub fn classify_item_amendment(
    slot: &str,
    old_item: &Value,
    new_item: &Value,
) -> Result<AmendmentClassification, ReviewAtomError> {
    if !matches!(slot, "object" | "relation") {
        return Err(ReviewAtomError::InvalidAmendment(format!(
            "未知槽位：{slot}"
        )));
    }
    let old_obj = old_item
        .as_object()
        .ok_or_else(|| ReviewAtomError::InvalidAmendment("原条目不是 JSON 对象".into()))?;
    let new_obj = new_item
        .as_object()
        .ok_or_else(|| ReviewAtomError::InvalidAmendment("修改后的条目不是 JSON 对象".into()))?;

    let local_ref = old_obj
        .get("local_ref")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let new_ref = new_obj
        .get("local_ref")
        .and_then(Value::as_str)
        .unwrap_or("");
    if local_ref.is_empty() || new_ref != local_ref {
        return Err(ReviewAtomError::InvalidAmendment(
            "不能修改条目的 local_ref".into(),
        ));
    }

    let kind = old_obj
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or(if slot == "relation" {
            "source_relation"
        } else {
            ""
        })
        .to_owned();
    let new_kind = new_obj
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or(if slot == "relation" {
            "source_relation"
        } else {
            ""
        });
    if kind.is_empty() || new_kind != kind {
        return Err(ReviewAtomError::InvalidAmendment(
            "不能修改条目的 kind".into(),
        ));
    }
    if kind == "source_span" {
        return Err(ReviewAtomError::InvalidAmendment(
            "原文片段（source_span）不可单独修改".into(),
        ));
    }

    let op = old_obj
        .get("op")
        .and_then(Value::as_str)
        .unwrap_or("create")
        .to_owned();
    let new_op = new_obj
        .get("op")
        .and_then(Value::as_str)
        .unwrap_or("create");
    if new_op != op {
        return Err(ReviewAtomError::InvalidAmendment(
            "不能修改条目的操作类型 op".into(),
        ));
    }
    if op == "retire" {
        return Err(ReviewAtomError::InvalidAmendment(
            "退役（retire）条目不支持修改；如不同意退役请直接拒绝该条目".into(),
        ));
    }
    if !matches!(op.as_str(), "create" | "edit") {
        return Err(ReviewAtomError::InvalidAmendment(format!(
            "不支持修改操作类型：{op}"
        )));
    }

    let mut diffs = Vec::new();
    if op == "edit" {
        if old_obj.get("target_id") != new_obj.get("target_id")
            || old_obj.get("expected_revision") != new_obj.get("expected_revision")
        {
            return Err(ReviewAtomError::InvalidAmendment(
                "不能修改 edit 条目的 target_id 或 expected_revision".into(),
            ));
        }
        let empty = Map::new();
        let old_changes = old_obj
            .get("changes")
            .and_then(Value::as_object)
            .unwrap_or(&empty);
        let new_changes = new_obj
            .get("changes")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                ReviewAtomError::InvalidAmendment("edit 条目的 changes 必须是 JSON 对象".into())
            })?;
        diff_json_object(&kind, "", old_changes, new_changes, false, true, &mut diffs);
        let illegal_identity: Vec<&str> = diffs
            .iter()
            .filter(|d| d.is_identity)
            .map(|d| d.field.as_str())
            .collect();
        if !illegal_identity.is_empty() {
            return Err(ReviewAtomError::InvalidAmendment(format!(
                "已入图对象的 edit 条目不能修改身份字段：{}（身份变更仅限尚未接受的 create 条目）",
                illegal_identity.join("、")
            )));
        }
    } else if slot == "relation" {
        let mut old_rel = Map::new();
        let mut new_rel = Map::new();
        for key in ["relation", "source", "target", "evidence_spans"] {
            if let Some(v) = old_obj.get(key) {
                old_rel.insert(key.into(), v.clone());
            }
            if let Some(v) = new_obj.get(key) {
                new_rel.insert(key.into(), v.clone());
            }
        }
        diff_json_object(&kind, "", &old_rel, &new_rel, false, false, &mut diffs);
    } else {
        let empty = Map::new();
        let old_payload = old_obj
            .get("payload")
            .and_then(Value::as_object)
            .unwrap_or(&empty);
        let new_payload = new_obj
            .get("payload")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                ReviewAtomError::InvalidAmendment("create 条目的 payload 必须是 JSON 对象".into())
            })?;
        diff_json_object(&kind, "", old_payload, new_payload, true, false, &mut diffs);
    }

    if diffs.is_empty() {
        return Err(ReviewAtomError::NoChanges);
    }

    let identity_changed = diffs.iter().any(|d| d.is_identity);
    let substantive_changed = has_substantive_amendment(&kind, &diffs);
    Ok(AmendmentClassification {
        local_ref,
        slot: slot.to_owned(),
        kind,
        op,
        identity_changed,
        substantive_changed,
        diffs,
    })
}

/// Replaces one item inside `proposal` with `edited_item`, attaching `supersedes` and
/// a deterministic `user:amend:...` `request_id` ready for the shared `propose_changes`
/// validator. Returns `(next_proposal, classification)`.
pub fn apply_item_amendment_to_proposal(
    change_set_id: &str,
    old_version: i64,
    old_proposal: &Value,
    old_fingerprint: &str,
    local_ref: &str,
    edited_item: &Value,
) -> Result<(Value, AmendmentClassification), ReviewAtomError> {
    let mut next = old_proposal.clone();
    let root = next
        .as_object_mut()
        .ok_or_else(|| ReviewAtomError::InvalidAmendment("proposal_json 不是 JSON 对象".into()))?;

    let mut found: Option<(&'static str, usize, Value)> = None;
    if let Some(objects) = root.get("proposed_objects").and_then(Value::as_array)
        && let Some((idx, item)) = objects
            .iter()
            .enumerate()
            .find(|(_, o)| o.get("local_ref").and_then(Value::as_str) == Some(local_ref))
    {
        found = Some(("object", idx, item.clone()));
    }
    if found.is_none()
        && let Some(relations) = root.get("proposed_relations").and_then(Value::as_array)
        && let Some((idx, item)) = relations
            .iter()
            .enumerate()
            .find(|(_, r)| r.get("local_ref").and_then(Value::as_str) == Some(local_ref))
    {
        found = Some(("relation", idx, item.clone()));
    }
    let Some((slot, idx, old_item)) = found else {
        return Err(ReviewAtomError::UnknownAtom(local_ref.to_owned()));
    };

    let classification = classify_item_amendment(slot, &old_item, edited_item)?;
    let array_key = if slot == "object" {
        "proposed_objects"
    } else {
        "proposed_relations"
    };
    if let Some(items) = root.get_mut(array_key).and_then(Value::as_array_mut) {
        items[idx] = edited_item.clone();
    }

    root.insert(
        "supersedes".into(),
        json!({
            "change_set_id": change_set_id,
            "version": old_version,
            "proposal_fingerprint": old_fingerprint,
        }),
    );

    let proposal_fingerprint = compute_proposal_fingerprint(&next);
    let cs_short = &sha256_hex(change_set_id.as_bytes())[..16];
    let fp_short = proposal_fingerprint
        .strip_prefix("sha256:")
        .unwrap_or(&proposal_fingerprint);
    let fp_short = &fp_short[..fp_short.len().min(16)];
    let new_version = old_version + 1;
    let request_id = format!("user:amend:{cs_short}:v{new_version}:{fp_short}");
    if let Some(root) = next.as_object_mut() {
        root.insert("request_id".into(), Value::String(request_id));
    }

    Ok((next, classification))
}

/// Merges a new user amendment into the accumulated `user_amendments` map carried forward
/// across `user:amend` and `system:split` versions. When the same field of the same object
/// is amended multiple times, preserves the original `before` value from the Agent proposal.
pub fn merge_user_amendments(
    previous_result: &Value,
    amendment: &ItemAmendmentSummary,
) -> Map<String, Value> {
    let mut map = previous_result
        .get("user_amendments")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    let merged = if let Some(prev_val) = map.get(&amendment.object_id)
        && let Ok(mut prev) = serde_json::from_value::<ItemAmendmentSummary>(prev_val.clone())
    {
        prev.from_version = amendment.from_version;
        prev.amended_by = amendment.amended_by.clone();
        prev.amended_at = amendment.amended_at.clone();
        prev.identity_changed |= amendment.identity_changed;
        if amendment.reason.is_some() {
            prev.reason = amendment.reason.clone();
        }
        for diff in &amendment.diffs {
            if let Some(existing) = prev.diffs.iter_mut().find(|d| d.field == diff.field) {
                existing.after = diff.after.clone();
                existing.is_identity |= diff.is_identity;
                existing.is_substantive = existing.is_substantive
                    || is_substantive_amendment_field(&prev.kind, &existing.field);
            } else {
                prev.diffs.push(diff.clone());
            }
        }
        // Drop fields whose net value returned to the original Agent proposal,
        // and recompute aggregate flags from surviving diffs.
        prev.diffs
            .retain(|d| !json_eq_semantic(&d.before, &d.after));
        prev.identity_changed = prev.diffs.iter().any(|d| d.is_identity);
        prev.substantive_changed = has_substantive_amendment(&prev.kind, &prev.diffs);
        prev
    } else {
        let mut cloned = amendment.clone();
        cloned.substantive_changed = has_substantive_amendment(&cloned.kind, &cloned.diffs);
        cloned
    };

    if merged.diffs.is_empty() {
        map.remove(&amendment.object_id);
    } else if let Ok(val) = serde_json::to_value(&merged) {
        map.insert(amendment.object_id.clone(), val);
    }
    map
}

fn is_low_risk(kind: &str, op: &str, warning_codes: &[String]) -> bool {
    matches!(kind, "source_unit" | "source_relation") && op != "retire" && warning_codes.is_empty()
}

fn staged_ids_map(result: &Value) -> BTreeMap<String, String> {
    result
        .get("staged_ids")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                .collect()
        })
        .unwrap_or_default()
}

fn collect_warning_codes(result: &Value) -> (BTreeMap<String, BTreeSet<String>>, BTreeSet<String>) {
    let mut by_ref = BTreeMap::<String, BTreeSet<String>>::new();
    let mut proposal_wide = BTreeSet::<String>::new();
    let Some(diagnostics) = result.get("diagnostics").and_then(Value::as_array) else {
        return (by_ref, proposal_wide);
    };
    for diag in diagnostics {
        let level = diag.get("level").and_then(Value::as_str).unwrap_or("");
        if !matches!(level, "warn" | "error") {
            continue;
        }
        let code = diag
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or("warning");
        if code == "head_integrity" {
            // Unrelated issues on already-accepted workspace objects never
            // flag atoms in this proposal.
            continue;
        }
        if let Some(local_ref) = diag.get("local_ref").and_then(Value::as_str)
            && !local_ref.is_empty()
        {
            by_ref
                .entry(local_ref.to_owned())
                .or_default()
                .insert(code.to_owned());
        } else if diag
            .get("target_id")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        {
            proposal_wide.insert(code.to_owned());
        }
    }
    (by_ref, proposal_wide)
}

fn atom_warning_codes(
    local_ref: &str,
    attached_spans: &[String],
    by_ref: &BTreeMap<String, BTreeSet<String>>,
    proposal_wide: &BTreeSet<String>,
) -> Vec<String> {
    let mut codes = proposal_wide.clone();
    if let Some(own) = by_ref.get(local_ref) {
        codes.extend(own.iter().cloned());
    }
    for span in attached_spans {
        if let Some(span_codes) = by_ref.get(span) {
            codes.extend(span_codes.iter().cloned());
        }
    }
    codes.into_iter().collect()
}

fn collect_item_local_refs(
    item: &Value,
    semantic: bool,
    atom_refs: &BTreeSet<String>,
    span_refs: &BTreeSet<String>,
    out: &mut BTreeSet<String>,
) {
    // 1. Always collect `$new:<ref>` strings anywhere inside the item (covers all
    //    semantic fields, nested branches, parameter maps, evidence, and source fields).
    collect_dollar_new_refs(item, out);

    // 2. For source_unit / source_relation legacy compatibility, also check bare
    //    local_refs in known reference keys (`parent`, `source`, `target`,
    //    `source_spans`, `evidence_spans`).
    if !semantic {
        collect_bare_source_refs(item, atom_refs, span_refs, out);
    }
}

fn collect_dollar_new_refs(value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::String(text) => {
            if let Some(rest) = text.strip_prefix("$new:") {
                let local = rest.split_once('#').map_or(rest, |(l, _)| l);
                if !local.is_empty() {
                    out.insert(local.to_owned());
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_dollar_new_refs(item, out);
            }
        }
        Value::Object(map) => {
            for (key, child) in map {
                if key == "local_ref" {
                    continue;
                }
                collect_dollar_new_refs(child, out);
            }
        }
        _ => {}
    }
}

fn collect_bare_source_refs(
    value: &Value,
    atom_refs: &BTreeSet<String>,
    span_refs: &BTreeSet<String>,
    out: &mut BTreeSet<String>,
) {
    let record_bare = |text: &str, out: &mut BTreeSet<String>| {
        if let Some(local) = text.strip_prefix("$new:") {
            if !local.is_empty() {
                out.insert(local.to_owned());
            }
        } else if !text.starts_with("mathscape:")
            && (atom_refs.contains(text) || span_refs.contains(text))
        {
            out.insert(text.to_owned());
        }
    };
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                if SOURCE_REF_KEYS.contains(&key.as_str()) {
                    match child {
                        Value::String(text) => record_bare(text, out),
                        Value::Array(items) => {
                            for text in items.iter().filter_map(Value::as_str) {
                                record_bare(text, out);
                            }
                        }
                        Value::Object(wrapped) => {
                            // `changes.parent = { action: "set", value: "..." }` or
                            // `changes.source_spans = { action: "set", value: [...] }`
                            if let Some(inner) = wrapped.get("value") {
                                match inner {
                                    Value::String(text) => record_bare(text, out),
                                    Value::Array(items) => {
                                        for text in items.iter().filter_map(Value::as_str) {
                                            record_bare(text, out);
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                } else if key != "local_ref" {
                    collect_bare_source_refs(child, atom_refs, span_refs, out);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_bare_source_refs(item, atom_refs, span_refs, out);
            }
        }
        _ => {}
    }
}

fn rewrite_item_refs(item: &mut Value, semantic: bool, map: &BTreeMap<String, String>) {
    rewrite_dollar_new_refs(item, map);
    if !semantic {
        rewrite_bare_source_refs(item, map);
    }
}

fn rewrite_dollar_new_refs(value: &mut Value, map: &BTreeMap<String, String>) {
    match value {
        Value::String(text) => {
            if let Some(rest) = text.strip_prefix("$new:") {
                let (local, frag) = match rest.split_once('#') {
                    Some((l, f)) => (l, Some(f)),
                    None => (rest, None),
                };
                if let Some(stable) = map.get(local) {
                    *text = match frag {
                        Some(f) => format!("{stable}#{f}"),
                        None => stable.clone(),
                    };
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                rewrite_dollar_new_refs(item, map);
            }
        }
        Value::Object(obj) => {
            for (key, child) in obj.iter_mut() {
                if key == "local_ref" {
                    continue;
                }
                rewrite_dollar_new_refs(child, map);
            }
        }
        _ => {}
    }
}

fn rewrite_bare_source_refs(value: &mut Value, map: &BTreeMap<String, String>) {
    let rewrite_str = |text: &mut String| {
        if !text.starts_with("$new:")
            && !text.starts_with("mathscape:")
            && let Some(stable) = map.get(text.as_str())
        {
            *text = stable.clone();
        }
    };
    match value {
        Value::Object(obj) => {
            for (key, child) in obj.iter_mut() {
                if SOURCE_REF_KEYS.contains(&key.as_str()) {
                    match child {
                        Value::String(text) => rewrite_str(text),
                        Value::Array(items) => {
                            for item in items {
                                if let Value::String(text) = item {
                                    rewrite_str(text);
                                }
                            }
                        }
                        Value::Object(wrapped) => {
                            if let Some(inner) = wrapped.get_mut("value") {
                                match inner {
                                    Value::String(text) => rewrite_str(text),
                                    Value::Array(items) => {
                                        for item in items {
                                            if let Value::String(text) = item {
                                                rewrite_str(text);
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                } else if key != "local_ref" {
                    rewrite_bare_source_refs(child, map);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                rewrite_bare_source_refs(item, map);
            }
        }
        _ => {}
    }
}

fn proposal_span_order(proposal: &Value) -> Vec<String> {
    proposal
        .get("proposed_objects")
        .and_then(Value::as_array)
        .map(|objects| {
            objects
                .iter()
                .filter(|obj| obj.get("kind").and_then(Value::as_str) == Some("source_span"))
                .filter_map(|obj| {
                    obj.get("local_ref")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn item_object_id(
    proposal: &Value,
    staged_ids: &BTreeMap<String, String>,
    local_ref: &str,
) -> Option<String> {
    if let Some(id) = staged_ids.get(local_ref) {
        return Some(id.clone());
    }
    let find_target = |arr_key: &str| -> Option<String> {
        proposal
            .get(arr_key)?
            .as_array()?
            .iter()
            .find(|item| item.get("local_ref").and_then(Value::as_str) == Some(local_ref))?
            .get("target_id")?
            .as_str()
            .map(str::to_owned)
    };
    find_target("proposed_objects").or_else(|| find_target("proposed_relations"))
}

fn collect_object_ids_for_refs(
    proposal: &Value,
    staged_ids: &BTreeMap<String, String>,
    refs: &BTreeSet<String>,
) -> BTreeSet<String> {
    refs.iter()
        .filter_map(|local_ref| item_object_id(proposal, staged_ids, local_ref))
        .collect()
}

fn collect_created_object_ids(
    proposal: &Value,
    staged_ids: &BTreeMap<String, String>,
) -> BTreeSet<String> {
    let mut created = BTreeSet::new();
    for arr_key in ["proposed_objects", "proposed_relations"] {
        if let Some(items) = proposal.get(arr_key).and_then(Value::as_array) {
            for item in items {
                let op = item.get("op").and_then(Value::as_str).unwrap_or("create");
                if op == "create"
                    && let Some(local_ref) = item.get("local_ref").and_then(Value::as_str)
                    && let Some(id) = staged_ids.get(local_ref)
                {
                    created.insert(id.clone());
                }
            }
        }
    }
    created
}

fn collect_external_refs_for_subset(
    proposal: &Value,
    keep_refs: &BTreeSet<String>,
    created_in_version: &BTreeSet<String>,
) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for arr_key in ["proposed_objects", "proposed_relations"] {
        if let Some(items) = proposal.get(arr_key).and_then(Value::as_array) {
            for item in items {
                let Some(local_ref) = item.get("local_ref").and_then(Value::as_str) else {
                    continue;
                };
                if keep_refs.contains(local_ref) {
                    collect_mathscape_ids(item, &mut ids);
                }
            }
        }
    }
    ids.retain(|id| !created_in_version.contains(id));
    ids
}

fn collect_mathscape_ids(value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::String(text)
            if text.starts_with("mathscape:")
                && !text.starts_with("mathscape:artifact/")
                && !text.starts_with("mathscape:change-set/") =>
        {
            let base = text.split_once('#').map_or(text.as_str(), |(id, _)| id);
            out.insert(base.to_owned());
        }
        Value::Array(items) => {
            for item in items {
                collect_mathscape_ids(item, out);
            }
        }
        Value::Object(map) => {
            for child in map.values() {
                collect_mathscape_ids(child, out);
            }
        }
        _ => {}
    }
}

fn extract_subset_operations(
    proposal: &Value,
    staged_ids: &BTreeMap<String, String>,
    compiled_operations: &[UserChangeOperation],
    keep_refs: &BTreeSet<String>,
) -> Result<Vec<UserChangeOperation>, ReviewAtomError> {
    if compiled_operations.is_empty() {
        return Err(ReviewAtomError::MissingCompiledOperations);
    }

    let mut ordered_items: Vec<(String, Option<String>)> = Vec::new();
    for arr_key in ["proposed_objects", "proposed_relations"] {
        if let Some(items) = proposal.get(arr_key).and_then(Value::as_array) {
            for item in items {
                if let Some(local_ref) = item.get("local_ref").and_then(Value::as_str) {
                    let object_id = item
                        .get("target_id")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .or_else(|| staged_ids.get(local_ref).cloned());
                    ordered_items.push((local_ref.to_owned(), object_id));
                }
            }
        }
    }

    let positional_match = ordered_items.len() == compiled_operations.len()
        && ordered_items
            .iter()
            .zip(compiled_operations.iter())
            .all(|((_, expected_id), op)| expected_id.as_deref() == Some(op.object_id()));

    let mut seen_spans = BTreeSet::<String>::new();
    let mut selected = Vec::new();
    if positional_match {
        for ((local_ref, _), op) in ordered_items.iter().zip(compiled_operations.iter()) {
            if !keep_refs.contains(local_ref) {
                continue;
            }
            if let UserChangeOperation::CreateSourceSpan { object_id, .. } = op
                && !seen_spans.insert(object_id.clone())
            {
                continue;
            }
            selected.push(op.clone());
        }
    } else {
        let keep_ids = collect_object_ids_for_refs(proposal, staged_ids, keep_refs);
        for op in compiled_operations {
            if !keep_ids.contains(op.object_id()) {
                continue;
            }
            if let UserChangeOperation::CreateSourceSpan { object_id, .. } = op
                && !seen_spans.insert(object_id.clone())
            {
                continue;
            }
            selected.push(op.clone());
        }
    }

    if selected.is_empty() {
        return Err(ReviewAtomError::MissingCompiledOperations);
    }
    Ok(selected)
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mathscape_domain::{
        AlignmentDraft, AlignmentRelation, AlignmentReviewStatus, ByteRange, DiscoveryRelationKind,
        DiscoveryUnitKind, LayoutKind, MarkdownLocator, SemanticEntityDraft, SemanticKind,
        SourceContext, SourceRelationDraft, SourceSpanDraft, SourceUnitDraft, SpanGranularity,
        StableId, UncontextualizedBinding, UnitCompleteness,
    };

    fn span_op(id: &str) -> UserChangeOperation {
        let artifact =
            StableId::parse(format!("mathscape:artifact/sha256/{}", "a".repeat(64))).unwrap();
        UserChangeOperation::CreateSourceSpan {
            object_id: id.into(),
            draft: SourceSpanDraft {
                granularity: SpanGranularity::Inline,
                layout: LayoutKind::Other,
                page: None,
                bounding_boxes: vec![],
                marker_block_ids: vec![],
                markdown: Some(MarkdownLocator::new(
                    artifact,
                    ByteRange::new(0, 10).unwrap(),
                    None,
                )),
                exact_text_artifact: None,
                normalized_text_hash: None,
            },
        }
    }

    fn unit_op(id: &str, title: &str, parent: Option<&str>, spans: &[&str]) -> UserChangeOperation {
        UserChangeOperation::CreateSourceUnit {
            object_id: id.into(),
            draft: SourceUnitDraft {
                kind: DiscoveryUnitKind::Statement,
                display_title: Some(title.into()),
                parent: parent.map(str::to_owned),
                source_spans: spans.iter().map(|s| (*s).to_owned()).collect(),
                completeness: UnitCompleteness::Complete,
                local_references: vec![],
            },
        }
    }

    fn rel_op(id: &str, source: &str, target: &str) -> UserChangeOperation {
        UserChangeOperation::CreateSourceRelation {
            object_id: id.into(),
            draft: SourceRelationDraft {
                relation: DiscoveryRelationKind::Proves,
                source: source.into(),
                target: target.into(),
                evidence_spans: vec![],
            },
        }
    }

    fn entity_op(id: &str, title: &str) -> UserChangeOperation {
        UserChangeOperation::CreateSemanticEntity {
            object_id: id.into(),
            draft: SemanticEntityDraft {
                semantic_kind: SemanticKind::Concept,
                home_theory: None,
                preferred_labels: vec![],
                aliases: vec![],
                plain_label: Some(title.into()),
                conventions: vec![],
                declaration: None,
                problem_schema: None,
                mathematical_object: None,
                proof: None,
                method_pattern: None,
                mathlib_baseline: None,
                description: None,
            },
        }
    }

    fn alignment_op(id: &str, source: &str, target: &str, spans: &[&str]) -> UserChangeOperation {
        UserChangeOperation::CreateAlignment {
            object_id: id.into(),
            draft: AlignmentDraft {
                source: mathscape_domain::AlignmentSource::Object(source.into()),
                target: target.into(),
                relation: AlignmentRelation::Expresses,
                source_context: SourceContext::Uncontextualized {
                    binding: UncontextualizedBinding::Uncontextualized,
                    reason: "test".into(),
                },
                target_context: None,
                target_branches: vec![],
                target_guards: vec![],
                theory_adapter: None,
                parameter_map: vec![],
                term_index_map: vec![],
                required_assumptions: vec![],
                lost_information: vec![],
                evidence_spans: spans.iter().map(|s| (*s).to_owned()).collect(),
                evidence_refs: vec![],
                status: AlignmentReviewStatus::PartiallyAligned,
                map_label: None,
                plain_note: None,
            },
        }
    }

    fn mixed_fixture() -> (Value, Value, Vec<UserChangeOperation>) {
        let s1 = "mathscape:source-span/1111111111111111";
        let s2 = "mathscape:source-span/2222222222222222";
        let u1 = "mathscape:source-unit/u111111111111111";
        let u2 = "mathscape:source-unit/u222222222222222";
        let e1 = "mathscape:semantic-entity/e111111111111111";
        let a1 = "mathscape:alignment/a111111111111111";
        let r1 = "mathscape:source-relation/r111111111111111";

        let proposal = json!({
            "request_id": "req-1",
            "rationale": "登记引理 1 及其语义对齐",
            "target_object": "$new:u1",
            "serves": ["inq-1"],
            "existing_refs": [],
            "proposed_objects": [
                { "local_ref": "s1", "kind": "source_span", "op": "create", "payload": { "artifact_id": "mathscape:artifact/sha256/aaaa", "md_byte_range": { "start": 0, "end": 10 }, "granularity": "inline", "quote": "Lemma 1" } },
                { "local_ref": "s2", "kind": "source_span", "op": "create", "payload": { "artifact_id": "mathscape:artifact/sha256/aaaa", "md_byte_range": { "start": 10, "end": 20 }, "granularity": "inline", "quote": "Proof" } },
                { "local_ref": "u1", "kind": "source_unit", "op": "create", "payload": { "kind": "statement", "display_title": "引理 1", "parent": null, "source_spans": ["$new:s1"] } },
                { "local_ref": "u2", "kind": "source_unit", "op": "create", "payload": { "kind": "proof", "display_title": "引理 1 证明", "parent": "$new:u1", "source_spans": ["$new:s2"] } },
                { "local_ref": "e1", "kind": "semantic_entity", "op": "create", "payload": { "semantic_kind": "concept", "plain_label": "正交投影" } },
                { "local_ref": "a1", "kind": "alignment", "op": "create", "payload": { "source": "$new:u1", "target": "$new:e1", "relation": "expresses", "evidence_spans": ["$new:s1"] } }
            ],
            "proposed_relations": [
                { "local_ref": "r1", "kind": "source_relation", "op": "create", "relation": "proves", "source": "$new:u2", "target": "$new:u1", "evidence_spans": [] }
            ],
            "unresolved": []
        });
        let ops = vec![
            span_op(s1),
            span_op(s2),
            unit_op(u1, "引理 1", None, &[s1]),
            unit_op(u2, "引理 1 证明", Some(u1), &[s2]),
            entity_op(e1, "正交投影"),
            alignment_op(a1, u1, e1, &[s1]),
            rel_op(r1, u2, u1),
        ];
        let result = json!({
            "status": "staged",
            "change_set_id": "mathscape:change-set/demo",
            "version": 1,
            "proposal_fingerprint": compute_proposal_fingerprint(&proposal),
            "staged_ids": {
                "s1": s1, "s2": s2, "u1": u1, "u2": u2, "e1": e1, "a1": a1, "r1": r1
            },
            "compiled_operations": ops,
            "diagnostics": [
                { "level": "warn", "code": "head_integrity", "message": "unrelated", "local_ref": null, "target_id": "mathscape:source-unit/old" },
                { "level": "warn", "code": "mathlib_baseline_unchecked", "message": "unchecked", "local_ref": "e1", "target_id": null }
            ],
            "debts": [
                { "kind": "agent_declared", "local_ref": "a1", "value": { "note": "check domain" } }
            ],
            "dependencies": []
        });
        (proposal, result, ops)
    }

    #[test]
    fn derives_atoms_dependencies_spans_and_d19_defaults() {
        let (proposal, result, _) = mixed_fixture();
        let atoms = derive_review_atoms(&proposal, &result);
        let refs: Vec<&str> = atoms.iter().map(|a| a.local_ref.as_str()).collect();
        // source_spans s1 and s2 are NOT standalone review atoms.
        assert_eq!(refs, vec!["u1", "u2", "e1", "a1", "r1"]);

        let by_ref: BTreeMap<&str, &ReviewAtom> =
            atoms.iter().map(|a| (a.local_ref.as_str(), a)).collect();
        assert_eq!(by_ref["u1"].attached_spans, vec!["s1"]);
        assert!(by_ref["u1"].depends_on.is_empty());
        assert!(by_ref["u1"].low_risk);
        assert!(by_ref["u1"].default_selected);

        assert_eq!(by_ref["u2"].depends_on, vec!["u1"]);
        assert_eq!(by_ref["u2"].attached_spans, vec!["s2"]);
        assert!(by_ref["u2"].default_selected);

        assert_eq!(by_ref["r1"].depends_on, vec!["u1", "u2"]);
        assert!(by_ref["r1"].default_selected);

        // Semantic layer starts unchecked per D19, and head_integrity does not taint source atoms.
        assert!(!by_ref["e1"].low_risk);
        assert!(!by_ref["e1"].default_selected);
        assert_eq!(
            by_ref["e1"].warning_codes,
            vec!["mathlib_baseline_unchecked"]
        );
        assert_eq!(by_ref["a1"].depends_on, vec!["e1", "u1"]);
        assert_eq!(by_ref["a1"].attached_spans, vec!["s1"]);
        assert!(!by_ref["a1"].default_selected);
    }

    #[test]
    fn span_warning_propagates_to_atom_and_its_dependents_d19() {
        let (proposal, mut result, _) = mixed_fixture();
        result["diagnostics"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "level": "warn", "code": "span_granularity_ignored", "message": "x", "local_ref": "s1" }));
        let atoms = derive_review_atoms(&proposal, &result);
        let by_ref: BTreeMap<&str, &ReviewAtom> =
            atoms.iter().map(|a| (a.local_ref.as_str(), a)).collect();
        // u1 carries s1's warning, so u1, u2 (depends on u1), and r1 (depends on u1,u2) all start unchecked.
        assert!(!by_ref["u1"].low_risk);
        assert!(!by_ref["u1"].default_selected);
        assert!(by_ref["u2"].low_risk);
        assert!(!by_ref["u2"].default_selected);
        assert!(!by_ref["r1"].default_selected);
    }

    #[test]
    fn partial_accept_splits_remainder_and_rewrites_accepted_refs_d16() {
        let (proposal, result, ops) = mixed_fixture();
        // User accepts u2 only -> select_closure pulls in u1 automatically; s1 and s2 ride along.
        let plan = plan_partial_accept(
            "mathscape:change-set/demo",
            1,
            &proposal,
            &result,
            &ops,
            &[],
            &["u2".into()],
        )
        .unwrap();

        assert_eq!(plan.accepted_refs, vec!["u1", "u2"]);
        assert_eq!(plan.accepted_spans, vec!["s1", "s2"]);
        assert_eq!(plan.operations.len(), 4); // s1, s2, u1, u2

        let rem = plan.remainder.expect("remainder should split to v2");
        assert_eq!(rem.version, 2);
        assert_eq!(rem.remaining_refs, vec!["e1", "a1", "r1"]);
        assert!(rem.request_id.starts_with("system:split:"));

        // s1 and s2 were accepted into head, so they are NOT duplicated in v2.
        let rem_objects = rem.proposal["proposed_objects"].as_array().unwrap();
        let rem_obj_refs: Vec<&str> = rem_objects
            .iter()
            .map(|o| o["local_ref"].as_str().unwrap())
            .collect();
        assert_eq!(rem_obj_refs, vec!["e1", "a1"]);

        // a1's `$new:u1` and `$new:s1` were rewritten to accepted stable IDs, while `$new:e1` stays `$new:e1`.
        let a1 = &rem_objects[1];
        assert_eq!(
            a1["payload"]["source"].as_str().unwrap(),
            "mathscape:source-unit/u111111111111111"
        );
        assert_eq!(a1["payload"]["target"].as_str().unwrap(), "$new:e1");
        assert_eq!(
            a1["payload"]["evidence_spans"][0].as_str().unwrap(),
            "mathscape:source-span/1111111111111111"
        );

        // r1's `$new:u2` and `$new:u1` were rewritten to accepted stable IDs.
        let r1 = &rem.proposal["proposed_relations"][0];
        assert_eq!(
            r1["source"].as_str().unwrap(),
            "mathscape:source-unit/u222222222222222"
        );
        assert_eq!(
            r1["target"].as_str().unwrap(),
            "mathscape:source-unit/u111111111111111"
        );

        // target_object `$new:u1` was rewritten to accepted stable ID.
        assert_eq!(
            rem.proposal["target_object"].as_str().unwrap(),
            "mathscape:source-unit/u111111111111111"
        );

        // Remainder compiles cleanly to 3 operations (e1, a1, r1) and keeps same stable IDs.
        let rem_ops: Vec<UserChangeOperation> =
            serde_json::from_value(rem.result["compiled_operations"].clone()).unwrap();
        assert_eq!(rem_ops.len(), 3);
        assert_eq!(
            rem.result["staged_ids"]["e1"].as_str().unwrap(),
            "mathscape:semantic-entity/e111111111111111"
        );
        assert!(rem.result["staged_ids"].get("u1").is_none());
        assert_eq!(rem.result["split_from"]["kind"], "partial_accept");
    }

    #[test]
    fn partial_reject_cascades_intra_version_dependents_d17() {
        let (proposal, result, ops) = mixed_fixture();
        // Rejecting u1 cascades to u2 (parent u1), a1 (source u1), and r1 (target u1, source u2).
        // Only e1 survives into v2, and unused spans s1 & s2 are dropped!
        let plan = plan_partial_reject(
            "mathscape:change-set/demo",
            1,
            &proposal,
            &result,
            &ops,
            &[],
            &["u1".into()],
        )
        .unwrap();

        assert_eq!(plan.rejected_refs, vec!["u1", "u2", "a1", "r1"]);
        let rem = plan.remainder.expect("e1 should survive in v2");
        assert_eq!(rem.version, 2);
        assert_eq!(rem.remaining_refs, vec!["e1"]);
        // Unused spans s1 & s2 were dropped and appear in rejected_object_ids.
        assert!(
            plan.rejected_object_ids
                .contains("mathscape:source-span/1111111111111111")
        );
        assert!(
            plan.rejected_object_ids
                .contains("mathscape:source-unit/u111111111111111")
        );
        assert!(
            !plan
                .rejected_object_ids
                .contains("mathscape:semantic-entity/e111111111111111")
        );
        // target_object pointed to rejected u1 -> cleared to null.
        assert!(rem.proposal["target_object"].is_null());
        // Debt on rejected a1 was filtered out of v2.
        assert!(rem.result["debts"].as_array().unwrap().is_empty());
        assert_eq!(rem.result["split_from"]["kind"], "partial_reject");
    }

    #[test]
    fn full_accept_and_full_reject_produce_no_remainder() {
        let (proposal, result, ops) = mixed_fixture();
        let accept = plan_partial_accept(
            "mathscape:change-set/demo",
            1,
            &proposal,
            &result,
            &ops,
            &[],
            &["a1".into(), "r1".into()],
        )
        .unwrap();
        assert_eq!(accept.accepted_refs, vec!["u1", "u2", "e1", "a1", "r1"]);
        assert!(accept.remainder.is_none());

        let reject = plan_partial_reject(
            "mathscape:change-set/demo",
            1,
            &proposal,
            &result,
            &ops,
            &[],
            &["u1".into(), "e1".into()],
        )
        .unwrap();
        assert_eq!(reject.rejected_refs, vec!["u1", "u2", "e1", "a1", "r1"]);
        assert!(reject.remainder.is_none());
    }

    #[test]
    fn classify_item_amendment_distinguishes_whitelist_and_identity_fields() {
        // 1. SemanticEntity create: plain_label + declaration.exclusions are whitelist;
        //    declaration.statement is identity.
        let old_decl = json!({
            "local_ref": "e.1",
            "kind": "semantic_entity",
            "op": "create",
            "payload": {
                "semantic_kind": "declaration",
                "plain_label": "几何级数",
                "declaration": {
                    "declaration_kind": "theorem",
                    "statement": { "text": "$\\sum x^n = 1/(1-x)$" },
                    "exclusions": []
                }
            }
        });
        let mut wl_decl = old_decl.clone();
        wl_decl["payload"]["plain_label"] = json!("收敛几何级数");
        wl_decl["payload"]["declaration"]["exclusions"] =
            json!([{ "case": { "text": "$x=1$" }, "kind": "diverges", "reason": "发散" }]);
        let wl = classify_item_amendment("object", &old_decl, &wl_decl).unwrap();
        assert!(!wl.identity_changed);
        assert_eq!(wl.diffs.len(), 2);
        assert!(wl.diffs.iter().all(|d| !d.is_identity));

        let mut id_decl = old_decl.clone();
        id_decl["payload"]["declaration"]["statement"] =
            json!({ "text": "$\\sum_{n\\ge 0} x^n = 1/(1-x)$ for $|x|<1$" });
        let id = classify_item_amendment("object", &old_decl, &id_decl).unwrap();
        assert!(id.identity_changed);
        assert_eq!(id.diffs[0].field, "declaration.statement");
        assert!(id.diffs[0].is_identity);

        // 2. RepresentationCore create: carrier is identity (tightened in E4), plain_label is whitelist.
        let old_rep = json!({
            "local_ref": "r.1",
            "kind": "representation_core",
            "op": "create",
            "payload": { "carrier": { "text": "$\\mathbb{Q}[[x]]$" }, "plain_label": "形式幂级数" }
        });
        let mut id_rep = old_rep.clone();
        id_rep["payload"]["carrier"] = json!({ "text": "$\\mathbb{C}[[x]]$" });
        assert!(
            classify_item_amendment("object", &old_rep, &id_rep)
                .unwrap()
                .identity_changed
        );

        // 3. ProofContext create: all payload fields are identity (empty edit whitelist).
        let old_ctx = json!({
            "local_ref": "c.1",
            "kind": "proof_context",
            "op": "create",
            "payload": { "dialect_scope": "ds.1", "branch_label": "a=0" }
        });
        let mut id_ctx = old_ctx.clone();
        id_ctx["payload"]["branch_label"] = json!("a=0, b=0");
        assert!(
            classify_item_amendment("object", &old_ctx, &id_ctx)
                .unwrap()
                .identity_changed
        );

        // 4. op == "edit" rejects identity fields; op == "retire" is never amendable.
        let old_edit = json!({
            "local_ref": "e.edit",
            "kind": "representation_core",
            "op": "edit",
            "target_id": "mathscape:representation-core/111",
            "expected_revision": "r1",
            "changes": { "plain_label": { "action": "set", "value": "旧名" } }
        });
        let mut bad_edit = old_edit.clone();
        bad_edit["changes"]["carrier"] = json!({ "text": "$\\mathbb{R}$" });
        assert!(matches!(
            classify_item_amendment("object", &old_edit, &bad_edit),
            Err(ReviewAtomError::InvalidAmendment(_))
        ));
        let old_proof_edit = json!({
            "local_ref": "p.edit",
            "kind": "semantic_entity",
            "op": "edit",
            "target_id": "mathscape:semantic-entity/222",
            "expected_revision": "r1",
            "changes": { "outline_steps": [] }
        });
        let mut ok_proof_edit = old_proof_edit.clone();
        ok_proof_edit["changes"]["outline_steps"] = json!([{ "text": "归纳步骤" }]);
        let proof_cls = classify_item_amendment("object", &old_proof_edit, &ok_proof_edit).unwrap();
        assert!(!proof_cls.identity_changed);
        assert_eq!(proof_cls.diffs[0].field, "outline_steps");
        let retire = json!({
            "local_ref": "r.ret",
            "kind": "alignment",
            "op": "retire",
            "target_id": "mathscape:alignment/111",
            "expected_revision": "r1"
        });
        assert!(matches!(
            classify_item_amendment("object", &retire, &retire),
            Err(ReviewAtomError::InvalidAmendment(_))
        ));
    }

    #[test]
    fn user_amendments_merge_and_survive_system_split() {
        let (proposal, mut result, ops) = mixed_fixture();
        let a1_id = result["staged_ids"]["a1"].as_str().unwrap().to_owned();
        let first = ItemAmendmentSummary {
            amended_by: "mathscape-desktop-user".into(),
            from_version: 1,
            local_ref: "a1".into(),
            object_id: a1_id.clone(),
            kind: "alignment".into(),
            op: "create".into(),
            identity_changed: false,
            substantive_changed: true,
            reason: Some("改关系".into()),
            diffs: vec![AmendedFieldDiff {
                field: "relation".into(),
                is_identity: false,
                is_substantive: true,
                before: json!("expresses"),
                after: json!("specializes"),
            }],
            amended_at: "t1".into(),
        };
        result["user_amendments"] = Value::Object(merge_user_amendments(&result, &first));
        let second = ItemAmendmentSummary {
            from_version: 2,
            diffs: vec![AmendedFieldDiff {
                field: "relation".into(),
                is_identity: false,
                is_substantive: true,
                before: json!("specializes"),
                after: json!("analogous_to"),
            }],
            ..first
        };
        result["user_amendments"] = Value::Object(merge_user_amendments(&result, &second));
        // Accumulated diff preserves original Agent `before` ("expresses") -> latest `after` ("analogous_to").
        assert_eq!(
            result["user_amendments"][&a1_id]["diffs"][0]["before"],
            "expresses"
        );
        assert_eq!(
            result["user_amendments"][&a1_id]["diffs"][0]["after"],
            "analogous_to"
        );

        // Accepting only u1 leaves a1 in v2 (`system:split`) AND preserves its user_amendments entry.
        let plan = plan_partial_accept(
            "mathscape:change-set/demo",
            2,
            &proposal,
            &result,
            &ops,
            &[],
            &["u1".into()],
        )
        .unwrap();
        let rem = plan.remainder.unwrap();
        assert!(rem.result["user_amendments"].get(&a1_id).is_some());
    }

    #[test]
    fn e5_fragment_refs_track_dependencies_rewrite_on_split_and_classify_e1_subclasses() {
        // 1. Fragment refs (`$new:ds1#sym/x`) are tracked as intra-version dependencies on `ds1`
        //    and rewritten to `<stable_id>#sym/x` when `ds1` is partially accepted.
        let ds_id = "mathscape:dialect-scope/1111111111111111111111111111111111111111111111111111111111111111";
        let ex_id = "mathscape:expression-candidate/2222222222222222222222222222222222222222222222222222222222222222";
        let ext_scope_id = "mathscape:dialect-scope/3333333333333333333333333333333333333333333333333333333333333333";
        let proposal = json!({
            "request_id": "req-frag",
            "rationale": "fragment ref split",
            "proposed_objects": [
                {
                    "local_ref": "ds1",
                    "kind": "dialect_scope",
                    "op": "create",
                    "payload": { "label": "scope", "anchor_unit": "mathscape:source-unit/u0", "applies_to": "anchor_subtree", "conventions": [], "local_symbols": [] }
                },
                {
                    "local_ref": "ex1",
                    "kind": "expression_candidate",
                    "op": "create",
                    "payload": {
                        "surface_latex": "x + y",
                        "dialect_scope": "$new:ds1",
                        "symbol_refs": ["$new:ds1#sym/x", format!("{ext_scope_id}#sym/y")],
                        "candidate_status": "disambiguated"
                    }
                }
            ]
        });
        let result = json!({
            "status": "staged",
            "staged_ids": { "ds1": ds_id, "ex1": ex_id },
            "diagnostics": []
        });
        let atoms = derive_review_atoms(&proposal, &result);
        let ex_atom = atoms.iter().find(|a| a.local_ref == "ex1").unwrap();
        assert_eq!(ex_atom.depends_on, vec!["ds1"]);

        let ops = vec![
            UserChangeOperation::RetireObject {
                object_id: ds_id.into(),
                expected_revision: "rev-ds".into(),
            },
            UserChangeOperation::RetireObject {
                object_id: ex_id.into(),
                expected_revision: "rev-ex".into(),
            },
        ];
        let plan = plan_partial_accept(
            "mathscape:change-set/frag",
            1,
            &proposal,
            &result,
            &ops,
            &[(
                "mathscape:change-set/ext".into(),
                1,
                vec![ext_scope_id.into()],
            )],
            &["ds1".into()],
        )
        .unwrap();
        let rem = plan.remainder.expect("ex1 must split to v2");
        let sym_refs = rem.proposal["proposed_objects"][0]["payload"]["symbol_refs"]
            .as_array()
            .unwrap();
        assert_eq!(sym_refs[0], json!(format!("{ds_id}#sym/x")));
        assert_eq!(rem.retained_dependencies.len(), 1);
        assert_eq!(rem.retained_dependencies[0].2, vec![ext_scope_id]);

        // 2. E1 mathematical_object / proof / method_pattern nested whitelist fields normalize & classify accurately.
        let old_mo = json!({
            "local_ref": "mo.1",
            "kind": "semantic_entity",
            "op": "create",
            "payload": {
                "semantic_kind": "mathematical_object",
                "mathematical_object": {
                    "canonical_type": { "text": "$\\mathbb{N}\\to\\mathbb{Q}$" },
                    "uses_entities": [],
                    "exclusions": []
                }
            }
        });
        let mut new_mo = old_mo.clone();
        new_mo["payload"]["mathematical_object"]["uses_entities"] =
            json!(["mathscape:semantic-entity/aaaa"]);
        let mo_cls = classify_item_amendment("object", &old_mo, &new_mo).unwrap();
        assert!(!mo_cls.identity_changed);
        assert_eq!(
            normalize_edit_field_name("semantic_entity", &mo_cls.diffs[0].field),
            "uses_entities"
        );
    }

    #[test]
    fn c2_substantive_vs_editorial_classification_reversion_and_origin_draft_preservation() {
        // 1. Editorial-only edit (`plain_label`, `plain_note`, `description`, `aliases`) -> not substantive.
        let old_align = json!({
            "local_ref": "a1",
            "kind": "alignment",
            "op": "create",
            "payload": {
                "relation": "expresses",
                "plain_note": "初稿备注",
                "map_label": "旧标签"
            }
        });
        let mut editorial_align = old_align.clone();
        editorial_align["payload"]["plain_note"] = json!("润色后的备注");
        editorial_align["payload"]["map_label"] = json!("新标签");
        let cls_editorial =
            classify_item_amendment("object", &old_align, &editorial_align).unwrap();
        assert!(!cls_editorial.identity_changed);
        assert!(!cls_editorial.substantive_changed);
        assert!(cls_editorial.diffs.iter().all(|d| !d.is_substantive));

        // 2. Substantive edit (`relation`, `preconditions`, `declaration.exclusions`, etc.) -> substantive.
        let mut substantive_align = editorial_align.clone();
        substantive_align["payload"]["relation"] = json!("logically_equivalent");
        let cls_sub = classify_item_amendment("object", &old_align, &substantive_align).unwrap();
        assert!(cls_sub.substantive_changed);
        assert!(
            cls_sub
                .diffs
                .iter()
                .any(|d| d.field == "relation" && d.is_substantive)
        );

        // 3. Reverting the substantive field while keeping editorial edits clears `substantive_changed`.
        let obj_id = "mathscape:alignment/test-revert";
        let s1 = ItemAmendmentSummary {
            amended_by: USER_AMEND_ACTOR.into(),
            from_version: 1,
            local_ref: "a1".into(),
            object_id: obj_id.into(),
            kind: "alignment".into(),
            op: "create".into(),
            identity_changed: false,
            substantive_changed: true,
            reason: None,
            diffs: cls_sub.diffs.clone(),
            amended_at: "t1".into(),
        };
        let mut res = json!({});
        res["user_amendments"] = Value::Object(merge_user_amendments(&res, &s1));
        assert_eq!(
            res["user_amendments"][obj_id]["substantiveChanged"],
            json!(true)
        );
        let revert = ItemAmendmentSummary {
            from_version: 2,
            diffs: vec![AmendedFieldDiff {
                field: "relation".into(),
                is_identity: false,
                is_substantive: true,
                before: json!("logically_equivalent"),
                after: json!("expresses"),
            }],
            ..s1
        };
        res["user_amendments"] = Value::Object(merge_user_amendments(&res, &revert));
        assert_eq!(
            res["user_amendments"][obj_id]["substantiveChanged"],
            json!(false)
        );
        assert!(
            extract_substantive_fields_from_amendment_value(&res["user_amendments"][obj_id])
                .is_empty()
        );

        // 4. `origin_draft_id` survives both `user:amend` and `system:split`.
        let (mut proposal, result, ops) = mixed_fixture();
        proposal["origin_draft_id"] = json!("mathscape:working-claim/c2draft001");
        let mut edited_a1 = proposal["proposed_objects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["local_ref"] == "a1")
            .unwrap()
            .clone();
        edited_a1["payload"]["plain_note"] = json!("用户改注");
        let (amended_prop, _) = apply_item_amendment_to_proposal(
            "mathscape:change-set/demo",
            1,
            &proposal,
            "sha256:fp1",
            "a1",
            &edited_a1,
        )
        .unwrap();
        assert_eq!(
            amended_prop["origin_draft_id"],
            json!("mathscape:working-claim/c2draft001")
        );
        let plan = plan_partial_accept(
            "mathscape:change-set/demo",
            1,
            &proposal,
            &result,
            &ops,
            &[],
            &["u1".into()],
        )
        .unwrap();
        let rem = plan.remainder.unwrap();
        assert_eq!(
            rem.proposal["origin_draft_id"],
            json!("mathscape:working-claim/c2draft001")
        );
    }
}
