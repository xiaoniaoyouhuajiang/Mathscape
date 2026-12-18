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
            if let Some(local) = text.strip_prefix("$new:")
                && !local.is_empty()
            {
                out.insert(local.to_owned());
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
            if let Some(local) = text.strip_prefix("$new:")
                && let Some(stable) = map.get(local)
            {
                *text = stable.clone();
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
            out.insert(text.clone());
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
}
