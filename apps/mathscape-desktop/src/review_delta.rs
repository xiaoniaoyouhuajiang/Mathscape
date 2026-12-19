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
const MAX_VALUE_CHARS: usize = 240;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ReviewDeltaCursor {
    pub last_decision_rowid: i64,
    #[serde(default)]
    pub delivered_amendments: BTreeSet<String>,
}

fn cursor_path(state_dir: &Path, thread_id: &str) -> PathBuf {
    let safe: String = thread_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    state_dir.join(format!("review-delta-{safe}.json"))
}

pub(crate) fn load_cursor(state_dir: &Path, thread_id: &str) -> ReviewDeltaCursor {
    let path = cursor_path(state_dir, thread_id);
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub(crate) fn save_cursor(state_dir: &Path, thread_id: &str, cursor: &ReviewDeltaCursor) {
    let path = cursor_path(state_dir, thread_id);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(cursor) {
        let _ = fs::write(path, bytes);
    }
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
                "before": truncate_value(diff.get("before").unwrap_or(&Value::Null)),
                "after": truncate_value(diff.get("after").unwrap_or(&Value::Null)),
            })
        })
        .collect()
}

/// Builds an incremental `mathscape.review_delta` context note if the user has
/// made any review decisions or direct staged-item amendments since the last
/// delivered watermark for `(state_dir, thread_id)`.
///
/// Does not write the updated cursor; callers persist `next_cursor` once the
/// turn is committed to launch so failed turn validation never drops a delta.
pub(crate) fn build_note(
    store: &SqliteArtifactStore,
    investigation_id: &str,
    state_dir: &Path,
    thread_id: &str,
) -> Option<(ContextNote, ReviewDeltaCursor)> {
    let mut cursor = load_cursor(state_dir, thread_id);

    let decisions = store
        .change_set_decisions_since(investigation_id, cursor.last_decision_rowid)
        .ok()?;
    let versions = store.list_change_set_versions(investigation_id).ok()?;

    let mut new_max_rowid = cursor.last_decision_rowid;
    let mut decision_items = Vec::<Value>::new();
    for (rowid, dec) in &decisions {
        if *rowid > new_max_rowid {
            new_max_rowid = *rowid;
        }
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

    let mut pending_amendments = Vec::<Value>::new();
    let mut newly_delivered_keys = Vec::<String>::new();
    for item in &versions {
        let rec = &item.record;
        if rec.proposed_by != USER_AMEND_ACTOR {
            continue;
        }
        let key = format!("{}@{}", rec.change_set_id, rec.version);
        if cursor.delivered_amendments.contains(&key) {
            continue;
        }
        newly_delivered_keys.push(key);
        // Only emit as a standalone pending amendment when not already superseded/accepted
        // (accepted amendments are already summarized on their decision row above; still
        // record the key in `delivered_amendments` so it won't re-emit later).
        if !matches!(rec.state.as_str(), "staged" | "blocked") {
            continue;
        }
        let Some(amend) = rec.result.get("amendment") else {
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
            "diffs": compact_diffs(amend.get("diffs").unwrap_or(&Value::Null)),
            "amended_at": rec.created_at,
        });
        if let Some(reason) = amend.get("reason").filter(|v| !v.is_null()) {
            entry["reason"] = reason.clone();
        }
        pending_amendments.push(entry);
    }

    if decision_items.is_empty() && pending_amendments.is_empty() {
        return None;
    }

    let truncated_decisions = decision_items.len().saturating_sub(MAX_DECISIONS);
    if truncated_decisions > 0 {
        decision_items.drain(0..truncated_decisions);
    }
    let truncated_amendments = pending_amendments
        .len()
        .saturating_sub(MAX_PENDING_AMENDMENTS);
    if truncated_amendments > 0 {
        pending_amendments.drain(0..truncated_amendments);
    }

    cursor.last_decision_rowid = new_max_rowid;
    for key in newly_delivered_keys {
        cursor.delivered_amendments.insert(key);
    }

    let mut payload = json!({
        "decisions": decision_items,
        "pending_amendments": pending_amendments,
    });
    if truncated_decisions > 0 || truncated_amendments > 0 {
        payload["truncated"] = json!({
            "omitted_older_decisions": truncated_decisions,
            "omitted_older_amendments": truncated_amendments,
        });
    }

    let intro = "以下是自上一轮以来用户在审核页做出的逐项决定与直接修改（`mathscape.review_delta`）。\
用户直接修改的内容具有权威性，不要把用户已拒绝的条目原样重提，也不要静默覆盖或改回用户修改过的字段；\
如确需推翻用户修改，必须先通过 `user.ask` 说明理由并征询确认（按 D18，服务端亦会对覆盖用户修改发出 `warn: overrides_user_amendment`）：";
    let note = ContextNote {
        key: REVIEW_DELTA_KEY.to_owned(),
        text: format!(
            "{intro}\n{}",
            serde_json::to_string_pretty(&payload).unwrap_or_default()
        ),
    };
    Some((note, cursor))
}
