//! Incremental `mathscape.review_delta` context notes for sandbox dialogue turns
//! (docs/proposals/inquiry-anchored-learning-map-v0.1.md §6.3 & D18 / R4).
//!
//! Tracks a per-thread watermark inside the session's `state_dir` (alongside
//! `sandbox_continuity`'s workspace digest, requiring zero SQLite migrations)
//! so every next turn after the user accepts, rejects, or directly amends
//! staged items injects a concise, structured delta once — never spamming
//! ordinary turns when nothing new was decided.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use mathscape_agent::ContextNote;
use mathscape_orchestrator::review_atoms::USER_AMEND_ACTOR;
use mathscape_store_sqlite::SqliteArtifactStore;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub(crate) const REVIEW_DELTA_KEY: &str = "mathscape.review_delta";
const MAX_DECISIONS: usize = 16;
const MAX_PENDING_AMENDMENTS: usize = 12;
const MAX_PENDING_REVIEWS: usize = 12;
const MAX_VALUE_CHARS: usize = 240;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ReviewDeltaCursor {
    pub last_decision_rowid: i64,
    #[serde(default)]
    pub delivered_amendments: BTreeSet<String>,
    /// Delivered `pending_agent_review` items keyed by `"{object_id}@{object_revision}"` (C2 / V7).
    #[serde(default)]
    pub delivered_pending_reviews: BTreeSet<String>,
}

fn sanitize_thread_id(thread_id: &str) -> String {
    thread_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn cursor_path(state_dir: &Path, thread_id: &str) -> PathBuf {
    state_dir.join(format!(
        "review-delta-{}.json",
        sanitize_thread_id(thread_id)
    ))
}

fn baseline_path(session_dir: &Path, thread_id: &str) -> PathBuf {
    session_dir
        .join("review-delta-baselines")
        .join(format!("{}.json", sanitize_thread_id(thread_id)))
}

fn read_cursor_file(path: &Path) -> Option<ReviewDeltaCursor> {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
}

fn write_cursor_file(path: &Path, cursor: &ReviewDeltaCursor) {
    if let Some(parent) = path.parent()
        && let Err(error) = fs::create_dir_all(parent)
    {
        eprintln!("mathscape: failed to create review_delta dir: {error}");
        return;
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(cursor)
        && let Err(error) = fs::write(path, bytes)
    {
        eprintln!(
            "mathscape: failed to save review_delta cursor {}: {error}",
            path.display()
        );
    }
}

pub(crate) fn load_cursor(
    state_dir: &Path,
    session_dir: Option<&Path>,
    thread_id: &str,
) -> ReviewDeltaCursor {
    if let Some(cursor) = read_cursor_file(&cursor_path(state_dir, thread_id)) {
        return cursor;
    }
    if let Some(sdir) = session_dir
        && let Some(baseline) = read_cursor_file(&baseline_path(sdir, thread_id))
    {
        return baseline;
    }
    ReviewDeltaCursor::default()
}

pub(crate) fn save_cursor(state_dir: &Path, thread_id: &str, cursor: &ReviewDeltaCursor) {
    write_cursor_file(&cursor_path(state_dir, thread_id), cursor);
}

/// Records the starting decision watermark for a freshly opened dialogue thread
/// (`「新对话」` / `PiInkTurn { new_thread: true }`).
///
/// Historical archived decisions up to the thread's creation point are skipped
/// (they are already reflected in the accepted map head), while:
/// - any still-pending (`staged` / `blocked`) `user:amend` items remain visible
///   (`delivered_amendments` starts empty), and
/// - any new review decisions made *after* opening this thread will be delivered.
///
/// Stored at session scope (`session_dir/review-delta-baselines/<thread>.json`)
/// so it applies regardless of which backend (Codex / OpenCode) runs Turn 1.
pub(crate) fn record_new_thread_baseline(
    store: &SqliteArtifactStore,
    investigation_id: &str,
    session_dir: &Path,
    thread_id: &str,
) {
    let last_decision_rowid = store
        .latest_change_set_decision_rowid(investigation_id)
        .unwrap_or(0);
    let baseline = ReviewDeltaCursor {
        last_decision_rowid,
        delivered_amendments: BTreeSet::new(),
        delivered_pending_reviews: BTreeSet::new(),
    };
    write_cursor_file(&baseline_path(session_dir, thread_id), &baseline);
}

fn truncate_value(value: &Value) -> Value {
    match value {
        Value::String(text) => {
            if text.chars().count() <= MAX_VALUE_CHARS {
                value.clone()
            } else {
                let prefix: String = text.chars().take(MAX_VALUE_CHARS).collect();
                Value::String(format!("{prefix}…"))
            }
        }
        other => {
            let rendered = serde_json::to_string(other).unwrap_or_default();
            if rendered.chars().count() <= MAX_VALUE_CHARS {
                other.clone()
            } else {
                let prefix: String = rendered.chars().take(MAX_VALUE_CHARS).collect();
                Value::String(format!("{prefix}…"))
            }
        }
    }
}

fn compact_diffs(diffs: &Value) -> Vec<Value> {
    diffs
        .as_array()
        .into_iter()
        .flatten()
        .map(|diff| {
            json!({
                "field": diff.get("field").cloned().unwrap_or(Value::Null),
                "is_identity": diff.get("isIdentity").or_else(|| diff.get("is_identity")).cloned().unwrap_or(json!(false)),
                "is_substantive": diff.get("isSubstantive").or_else(|| diff.get("is_substantive")).cloned().unwrap_or(json!(true)),
                "before": truncate_value(diff.get("before").unwrap_or(&Value::Null)),
                "after": truncate_value(diff.get("after").unwrap_or(&Value::Null)),
            })
        })
        .collect()
}

/// Builds the next paginated `mathscape.review_delta` context note if the user
/// has any undelivered review decisions or direct staged-item amendments since
/// the last committed watermark for `(state_dir, thread_id)`.
///
/// Pagination is strictly chronological (oldest unseen first) and `next_cursor`
/// advances **only** through the records actually included in this note, so
/// exceeding `MAX_DECISIONS` or `MAX_PENDING_AMENDMENTS` never drops older
/// records — subsequent turns automatically receive the remaining pages.
///
/// Does not write the updated cursor; callers persist `next_cursor` only after
/// the turn actually succeeds so failed startup / failed turns never lose deltas.
#[cfg(test)]
pub(crate) fn build_note(
    store: &SqliteArtifactStore,
    investigation_id: &str,
    state_dir: &Path,
    thread_id: &str,
) -> Option<(ContextNote, ReviewDeltaCursor)> {
    build_note_with_baseline(store, investigation_id, state_dir, None, thread_id)
}

/// Same as [`build_note`], also consulting any session-scoped new-thread
/// baseline recorded by [`record_new_thread_baseline`] before Turn 1.
pub(crate) fn build_note_with_baseline(
    store: &SqliteArtifactStore,
    investigation_id: &str,
    state_dir: &Path,
    session_dir: Option<&Path>,
    thread_id: &str,
) -> Option<(ContextNote, ReviewDeltaCursor)> {
    let mut cursor = load_cursor(state_dir, session_dir, thread_id);

    let decisions = store
        .change_set_decisions_since(investigation_id, cursor.last_decision_rowid)
        .ok()?;
    let versions = store.list_change_set_versions(investigation_id).ok()?;

    let emitted_decisions = &decisions[..decisions.len().min(MAX_DECISIONS)];
    let remaining_decisions = decisions.len().saturating_sub(emitted_decisions.len());
    let next_last_decision_rowid = emitted_decisions
        .last()
        .map(|(rowid, _)| *rowid)
        .unwrap_or(cursor.last_decision_rowid);

    let mut decision_items = Vec::<Value>::with_capacity(emitted_decisions.len());
    for (_, dec) in emitted_decisions {
        let receipt = dec.receipt.as_ref();
        let decision_mode = receipt
            .and_then(|r| r.get("decision_mode"))
            .and_then(Value::as_str)
            .unwrap_or(match dec.kind.as_str() {
                "accepted" if dec.batch_id.is_some() => "batch_accepted",
                "accepted" => "accepted_as_proposed",
                "discarded" => "rejected",
                other => other,
            });
        let mut entry = json!({
            "change_set_id": dec.change_set_id,
            "version": dec.version,
            "kind": dec.kind,
            "decision_mode": decision_mode,
            "decided_at": dec.decided_at,
        });
        if let Some(reason) = &dec.reason {
            entry["reason"] = json!(reason);
        }
        if let Some(r) = receipt {
            if r.get("partial").and_then(Value::as_bool) == Some(true) {
                entry["partial"] = json!(true);
            }
            for key in [
                "origin_draft_id",
                "accepted_refs",
                "accepted_object_ids",
                "rejected_refs",
                "rejected_object_ids",
                "split_to_version",
            ] {
                if let Some(v) = r.get(key)
                    && !v.is_null()
                {
                    entry[key] = v.clone();
                }
            }
            if let Some(amends) = r.get("user_amendments").and_then(Value::as_object) {
                let list: Vec<Value> = amends
                    .values()
                    .map(|a| {
                        let mut item = json!({
                            "local_ref": a.get("localRef").or_else(|| a.get("local_ref")).cloned().unwrap_or(Value::Null),
                            "object_id": a.get("objectId").or_else(|| a.get("object_id")).cloned().unwrap_or(Value::Null),
                            "kind": a.get("kind").cloned().unwrap_or(Value::Null),
                            "identity_changed": a.get("identityChanged").or_else(|| a.get("identity_changed")).cloned().unwrap_or(json!(false)),
                            "substantive_changed": a.get("substantiveChanged").or_else(|| a.get("substantive_changed")).cloned().unwrap_or(json!(false)),
                            "diffs": compact_diffs(a.get("diffs").unwrap_or(&Value::Null)),
                        });
                        if let Some(reason) = a.get("reason").filter(|v| !v.is_null()) {
                            item["reason"] = reason.clone();
                        }
                        item
                    })
                    .collect();
                if !list.is_empty() {
                    entry["amendments"] = Value::Array(list);
                }
            }
        }
        decision_items.push(entry);
    }

    let mut closed_amendment_keys = Vec::<String>::new();
    let mut active_pending = Vec::<(String, String, i64, String, Value)>::new();
    for item in &versions {
        let rec = &item.record;
        if rec.proposed_by != USER_AMEND_ACTOR {
            continue;
        }
        let key = format!("{}@{}", rec.change_set_id, rec.version);
        if cursor.delivered_amendments.contains(&key) {
            continue;
        }
        // Only emit as a standalone pending amendment when still staged/blocked;
        // closed versions are already covered by their decision rows above.
        if !matches!(rec.state.as_str(), "staged" | "blocked") {
            closed_amendment_keys.push(key);
            continue;
        }
        let Some(amend) = rec.result.get("amendment") else {
            closed_amendment_keys.push(key);
            continue;
        };
        let mut entry = json!({
            "change_set_id": rec.change_set_id,
            "version": rec.version,
            "state": rec.state,
            "local_ref": amend.get("localRef").or_else(|| amend.get("local_ref")).cloned().unwrap_or(Value::Null),
            "object_id": amend.get("objectId").or_else(|| amend.get("object_id")).cloned().unwrap_or(Value::Null),
            "kind": amend.get("kind").cloned().unwrap_or(Value::Null),
            "identity_changed": amend.get("identityChanged").or_else(|| amend.get("identity_changed")).cloned().unwrap_or(json!(false)),
            "substantive_changed": amend.get("substantiveChanged").or_else(|| amend.get("substantive_changed")).cloned().unwrap_or(json!(false)),
            "diffs": compact_diffs(amend.get("diffs").unwrap_or(&Value::Null)),
            "amended_at": rec.created_at,
        });
        if let Some(reason) = amend.get("reason").filter(|v| !v.is_null()) {
            entry["reason"] = reason.clone();
        }
        active_pending.push((
            rec.created_at.clone(),
            rec.change_set_id.clone(),
            rec.version,
            key,
            entry,
        ));
    }

    active_pending.sort_by(|a, b| (&a.0, &a.1, a.2).cmp(&(&b.0, &b.1, b.2)));
    let remaining_amendments = active_pending.len().saturating_sub(MAX_PENDING_AMENDMENTS);
    let mut pending_amendments =
        Vec::<Value>::with_capacity(active_pending.len().min(MAX_PENDING_AMENDMENTS));
    let mut emitted_amendment_keys = Vec::<String>::with_capacity(pending_amendments.capacity());
    for (_, _, _, key, entry) in active_pending.into_iter().take(MAX_PENDING_AMENDMENTS) {
        emitted_amendment_keys.push(key);
        pending_amendments.push(entry);
    }

    let pending_reviews_raw = store.list_pending_agent_reviews().unwrap_or_default();
    let mut unseen_reviews = Vec::<(String, Value)>::new();
    for rec in pending_reviews_raw {
        let key = format!("{}@{}", rec.object_id, rec.object_revision);
        if cursor.delivered_pending_reviews.contains(&key) {
            continue;
        }
        unseen_reviews.push((
            key,
            json!({
                "object_id": rec.object_id,
                "expected_revision": rec.object_revision,
                "change_set_id": rec.change_set_id,
                "version": rec.change_set_version,
                "amended_fields": rec.amended_fields,
                "amended_at": rec.created_at,
            }),
        ));
    }
    let remaining_reviews = unseen_reviews.len().saturating_sub(MAX_PENDING_REVIEWS);
    let mut pending_agent_reviews =
        Vec::<Value>::with_capacity(unseen_reviews.len().min(MAX_PENDING_REVIEWS));
    let mut emitted_review_keys = Vec::<String>::with_capacity(pending_agent_reviews.capacity());
    for (key, entry) in unseen_reviews.into_iter().take(MAX_PENDING_REVIEWS) {
        emitted_review_keys.push(key);
        pending_agent_reviews.push(entry);
    }

    if decision_items.is_empty()
        && pending_amendments.is_empty()
        && pending_agent_reviews.is_empty()
    {
        return None;
    }

    cursor.last_decision_rowid = next_last_decision_rowid;
    for key in closed_amendment_keys
        .into_iter()
        .chain(emitted_amendment_keys)
    {
        cursor.delivered_amendments.insert(key);
    }
    for key in emitted_review_keys {
        cursor.delivered_pending_reviews.insert(key);
    }

    let mut payload = json!({
        "decisions": decision_items,
        "pending_amendments": pending_amendments,
    });
    if !pending_agent_reviews.is_empty() {
        payload["pending_agent_reviews"] = Value::Array(pending_agent_reviews);
    }
    if remaining_decisions > 0 || remaining_amendments > 0 || remaining_reviews > 0 {
        payload["pagination"] = json!({
            "has_more": true,
            "remaining_decisions": remaining_decisions,
            "remaining_pending_amendments": remaining_amendments,
            "remaining_pending_agent_reviews": remaining_reviews,
        });
    }

    let intro = "以下是自上一轮以来用户在审核页做出的逐项决定、直接修改及待异步复核对象（`mathscape.review_delta`）。\
用户直接修改的内容具有权威性，不要把用户已拒绝的条目原样重提，也不要静默覆盖或改回用户修改过的字段；\
如确需推翻用户修改，必须先通过 `user.ask` 说明理由并征询确认（按 D18，服务端亦会对覆盖用户修改发出 `warn: overrides_user_amendment`）。\
若 `pending_agent_reviews` 非空，表示用户已直接修改了实质数学字段并接受入图（当前在地图上标为「待小π复核」）：\
请异步核对这些改动的数学成立性（必要时借助原文或 `sage.probe`），然后调用 `review.record_verdict`——\
若成立（含另一条合法路线）则记录 `verdict: \"confirmed\"` 静默消标；\
若检出漏洞或反例，遵守 D18 切勿静默覆写，先记录 `verdict: \"counterexample_warning\"` 并附上可复查的 `counterexample_summary`（及可选 `evidence_ref` / 可选修正提案），再向用户说明。\
若 `pagination.has_more` 为 `true`，剩余更晚的记录会在后续轮次按顺序继续送达：";
    let note = ContextNote {
        key: REVIEW_DELTA_KEY.to_owned(),
        text: format!(
            "{intro}\n{}",
            serde_json::to_string_pretty(&payload).unwrap_or_default()
        ),
    };
    Some((note, cursor))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mathscape_store_sqlite::{ChangeSetSelectionRef, ProposedChangeRecord};

    fn parse_note_payload(note: &ContextNote) -> Value {
        let idx = note.text.find('{').expect("json payload in review_delta");
        serde_json::from_str(&note.text[idx..]).expect("valid json payload")
    }

    #[test]
    fn paginates_decisions_and_pending_amendments_without_dropping_any_records() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("mathscape.sqlite3");
        let state_dir = dir.path().join("state");
        let mut store = SqliteArtifactStore::prepare(&db).unwrap();
        let inv = "sandbox:r4-paginate";

        // Seed 20 discarded decisions (> MAX_DECISIONS = 16).
        for i in 1..=20 {
            let cs_id = format!("mathscape:change-set/dec-{i:02}");
            let fp = format!("fp-dec-{i:02}");
            let ts = format!("2026-12-20T00:00:{i:02}Z");
            store
                .insert_proposed_change(
                    &ProposedChangeRecord {
                        change_set_id: cs_id.clone(),
                        version: 1,
                        investigation_id: inv.into(),
                        round_id: "r1".into(),
                        generation: "g1".into(),
                        request_id: format!("req-dec-{i:02}"),
                        request_fingerprint: format!("rfp-dec-{i:02}"),
                        proposal: json!({"rationale": format!("dec {i:02}")}),
                        result: json!({"status": "staged", "proposal_fingerprint": fp}),
                        state: "staged".into(),
                        base_commit: None,
                        created_at: ts.clone(),
                        proposed_by: "agent:codex".into(),
                    },
                    None,
                    &[],
                )
                .unwrap();
            store
                .discard_change_sets(
                    inv,
                    &[ChangeSetSelectionRef {
                        change_set_id: cs_id,
                        version: 1,
                        proposal_fingerprint: fp,
                    }],
                    false,
                    "mathscape-desktop-user",
                    Some(&format!("reason-{i:02}")),
                    &ts,
                )
                .unwrap();
        }

        // Seed 15 staged user:amend versions (> MAX_PENDING_AMENDMENTS = 12).
        for i in 1..=15 {
            let cs_id = format!("mathscape:change-set/am-{i:02}");
            let ts_v1 = format!("2026-12-20T00:00:{:02}Z", 20 + i);
            let ts = format!("2026-12-20T00:01:{i:02}Z");
            store
                .insert_proposed_change(
                    &ProposedChangeRecord {
                        change_set_id: cs_id.clone(),
                        version: 1,
                        investigation_id: inv.into(),
                        round_id: "r1".into(),
                        generation: "g1".into(),
                        request_id: format!("req-am-v1-{i:02}"),
                        request_fingerprint: format!("rfp-am-v1-{i:02}"),
                        proposal: json!({"rationale": format!("am {i:02}")}),
                        result: json!({
                            "status": "staged",
                            "proposal_fingerprint": format!("fp-am-v1-{i:02}"),
                        }),
                        state: "staged".into(),
                        base_commit: None,
                        created_at: ts_v1,
                        proposed_by: "agent:codex".into(),
                    },
                    None,
                    &[],
                )
                .unwrap();
            store
                .insert_proposed_change(
                    &ProposedChangeRecord {
                        change_set_id: cs_id.clone(),
                        version: 2,
                        investigation_id: inv.into(),
                        round_id: "r1".into(),
                        generation: "g1".into(),
                        request_id: format!("req-am-{i:02}"),
                        request_fingerprint: format!("rfp-am-{i:02}"),
                        proposal: json!({"rationale": format!("am {i:02}")}),
                        result: json!({
                            "status": "staged",
                            "proposal_fingerprint": format!("fp-am-{i:02}"),
                            "amendment": {
                                "amendedBy": USER_AMEND_ACTOR,
                                "fromVersion": 1,
                                "localRef": format!("u{i:02}"),
                                "objectId": format!("mathscape:source-unit/am-{i:02}"),
                                "kind": "source_unit",
                                "op": "create",
                                "identityChanged": false,
                                "reason": format!("edit-{i:02}"),
                                "diffs": [{"field": "display_title", "isIdentity": false, "before": "old", "after": format!("new-{i:02}")}],
                                "amendedAt": ts,
                            }
                        }),
                        state: "staged".into(),
                        base_commit: None,
                        created_at: ts,
                        proposed_by: USER_AMEND_ACTOR.into(),
                    },
                    Some(1),
                    &[],
                )
                .unwrap();
        }

        // Page 1: delivers first 16 decisions (01..=16) and first 12 pending amendments (01..=12).
        let (note1, cursor1) =
            build_note(&store, inv, &state_dir, "d1").expect("page 1 must exist");
        let p1 = parse_note_payload(&note1);
        let d1: Vec<&str> = p1["decisions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["change_set_id"].as_str().unwrap())
            .collect();
        let a1: Vec<&str> = p1["pending_amendments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["change_set_id"].as_str().unwrap())
            .collect();
        assert_eq!(d1.len(), MAX_DECISIONS);
        assert_eq!(d1.first().copied(), Some("mathscape:change-set/dec-01"));
        assert_eq!(d1.last().copied(), Some("mathscape:change-set/dec-16"));
        assert_eq!(a1.len(), MAX_PENDING_AMENDMENTS);
        assert_eq!(a1.first().copied(), Some("mathscape:change-set/am-01"));
        assert_eq!(a1.last().copied(), Some("mathscape:change-set/am-12"));
        assert_eq!(p1["pagination"]["has_more"], json!(true));
        assert_eq!(p1["pagination"]["remaining_decisions"], json!(4));
        assert_eq!(p1["pagination"]["remaining_pending_amendments"], json!(3));
        assert!(
            cursor1
                .delivered_amendments
                .contains("mathscape:change-set/am-12@2")
        );
        assert!(
            !cursor1
                .delivered_amendments
                .contains("mathscape:change-set/am-13@2")
        );
        save_cursor(&state_dir, "d1", &cursor1);

        // Page 2: delivers remaining 4 decisions (17..=20) and 3 pending amendments (13..=15).
        let (note2, cursor2) =
            build_note(&store, inv, &state_dir, "d1").expect("page 2 must exist");
        let p2 = parse_note_payload(&note2);
        let d2: Vec<&str> = p2["decisions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["change_set_id"].as_str().unwrap())
            .collect();
        let a2: Vec<&str> = p2["pending_amendments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["change_set_id"].as_str().unwrap())
            .collect();
        assert_eq!(
            d2,
            vec![
                "mathscape:change-set/dec-17",
                "mathscape:change-set/dec-18",
                "mathscape:change-set/dec-19",
                "mathscape:change-set/dec-20",
            ]
        );
        assert_eq!(
            a2,
            vec![
                "mathscape:change-set/am-13",
                "mathscape:change-set/am-14",
                "mathscape:change-set/am-15",
            ]
        );
        assert!(p2.get("pagination").is_none());
        save_cursor(&state_dir, "d1", &cursor2);

        // Page 3: completely caught up, zero spam.
        assert!(build_note(&store, inv, &state_dir, "d1").is_none());
    }

    #[test]
    fn new_thread_baseline_skips_archived_decisions_but_keeps_live_amendments_and_future_decisions()
    {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("mathscape.sqlite3");
        let session_dir = dir.path().join("session");
        let codex_state = session_dir.join("harness/codex");
        let opencode_state = session_dir.join("harness/opencode");
        let mut store = SqliteArtifactStore::prepare(&db).unwrap();
        let inv = "sandbox:r4-new-thread-baseline";

        // 1. Seed an archived decision made before the new thread opens.
        store
            .insert_proposed_change(
                &ProposedChangeRecord {
                    change_set_id: "mathscape:change-set/old-dec".into(),
                    version: 1,
                    investigation_id: inv.into(),
                    round_id: "r1".into(),
                    generation: "g1".into(),
                    request_id: "req-old-dec".into(),
                    request_fingerprint: "rfp-old-dec".into(),
                    proposal: json!({"rationale": "old"}),
                    result: json!({"status": "staged", "proposal_fingerprint": "fp-old-dec"}),
                    state: "staged".into(),
                    base_commit: None,
                    created_at: "2026-12-20T00:00:01Z".into(),
                    proposed_by: "agent:codex".into(),
                },
                None,
                &[],
            )
            .unwrap();
        store
            .discard_change_sets(
                inv,
                &[ChangeSetSelectionRef {
                    change_set_id: "mathscape:change-set/old-dec".into(),
                    version: 1,
                    proposal_fingerprint: "fp-old-dec".into(),
                }],
                false,
                "mathscape-desktop-user",
                Some("两周前的旧决定"),
                "2026-12-20T00:00:02Z",
            )
            .unwrap();

        // 2. Seed a still-pending staged user:amend item.
        store
            .insert_proposed_change(
                &ProposedChangeRecord {
                    change_set_id: "mathscape:change-set/live-am".into(),
                    version: 1,
                    investigation_id: inv.into(),
                    round_id: "r1".into(),
                    generation: "g1".into(),
                    request_id: "req-live-v1".into(),
                    request_fingerprint: "rfp-live-v1".into(),
                    proposal: json!({"rationale": "live"}),
                    result: json!({"status": "staged", "proposal_fingerprint": "fp-live-v1"}),
                    state: "staged".into(),
                    base_commit: None,
                    created_at: "2026-12-20T00:00:03Z".into(),
                    proposed_by: "agent:codex".into(),
                },
                None,
                &[],
            )
            .unwrap();
        store
            .insert_proposed_change(
                &ProposedChangeRecord {
                    change_set_id: "mathscape:change-set/live-am".into(),
                    version: 2,
                    investigation_id: inv.into(),
                    round_id: "r1".into(),
                    generation: "g1".into(),
                    request_id: "req-live-v2".into(),
                    request_fingerprint: "rfp-live-v2".into(),
                    proposal: json!({"rationale": "live"}),
                    result: json!({
                        "status": "staged",
                        "proposal_fingerprint": "fp-live-v2",
                        "amendment": {
                            "amendedBy": USER_AMEND_ACTOR,
                            "fromVersion": 1,
                            "localRef": "u1",
                            "objectId": "mathscape:source-unit/live-1",
                            "kind": "source_unit",
                            "op": "create",
                            "identityChanged": false,
                            "reason": "当前仍在待审的修改",
                            "diffs": [{"field": "display_title", "isIdentity": false, "before": "old", "after": "live-new"}],
                            "amendedAt": "2026-12-20T00:00:04Z",
                        }
                    }),
                    state: "staged".into(),
                    base_commit: None,
                    created_at: "2026-12-20T00:00:04Z".into(),
                    proposed_by: USER_AMEND_ACTOR.into(),
                },
                Some(1),
                &[],
            )
            .unwrap();

        // 3. Open fresh thread d2 and record its creation-time baseline.
        record_new_thread_baseline(&store, inv, &session_dir, "d2");

        // Even on a different backend (opencode), d2 skips the archived old decision
        // yet still surfaces the live pending user amendment!
        let (note1, cursor1) =
            build_note_with_baseline(&store, inv, &opencode_state, Some(&session_dir), "d2")
                .expect("live pending amendment must still be delivered");
        let p1 = parse_note_payload(&note1);
        assert_eq!(p1["decisions"].as_array().unwrap().len(), 0);
        assert_eq!(p1["pending_amendments"].as_array().unwrap().len(), 1);
        assert_eq!(
            p1["pending_amendments"][0]["reason"],
            json!("当前仍在待审的修改")
        );
        save_cursor(&opencode_state, "d2", &cursor1);
        assert!(
            build_note_with_baseline(&store, inv, &opencode_state, Some(&session_dir), "d2")
                .is_none()
        );

        // 4. A new decision made AFTER d2 opened IS delivered on d2's next turn.
        store
            .discard_change_sets(
                inv,
                &[ChangeSetSelectionRef {
                    change_set_id: "mathscape:change-set/live-am".into(),
                    version: 2,
                    proposal_fingerprint: "fp-live-v2".into(),
                }],
                false,
                "mathscape-desktop-user",
                Some("新对话后做出的决定"),
                "2026-12-20T00:00:05Z",
            )
            .unwrap();
        let (note2, cursor2) =
            build_note_with_baseline(&store, inv, &opencode_state, Some(&session_dir), "d2")
                .expect("future decision after d2 opened must be delivered");
        let p2 = parse_note_payload(&note2);
        assert_eq!(p2["decisions"].as_array().unwrap().len(), 1);
        assert_eq!(p2["decisions"][0]["reason"], json!("新对话后做出的决定"));
        save_cursor(&opencode_state, "d2", &cursor2);
        assert!(
            build_note_with_baseline(&store, inv, &opencode_state, Some(&session_dir), "d2")
                .is_none()
        );

        // Meanwhile d1 (no baseline file) still sees every unseen decision.
        let (d1_note, _) =
            build_note_with_baseline(&store, inv, &codex_state, Some(&session_dir), "d1")
                .expect("existing thread d1 still sees unseen decisions");
        let d1_p = parse_note_payload(&d1_note);
        assert_eq!(d1_p["decisions"].as_array().unwrap().len(), 2);
    }
}
