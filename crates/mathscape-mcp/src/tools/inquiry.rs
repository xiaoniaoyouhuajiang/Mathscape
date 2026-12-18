//! `inquiry.list`: the user's own learning questions (learner layer,
//! docs/proposals/inquiry-anchored-learning-map-v0.1.md §2). Read-only: the
//! Agent cites an `inquiry_id` in `propose_changes.serves`, but only the user
//! creates, rewrites or closes inquiries. The user's demonstration receipts
//! (their own explanations, examples, notes, code, handwriting) and their
//! self-assessment are listed too, so expansion can build on what the user
//! already showed; the Agent never writes or judges them.

use std::collections::BTreeMap;

use mathscape_agent::ToolError;
use mathscape_store_sqlite::InquiryStatus;
use serde::Deserialize;
use serde_json::{Value, json};

use super::INQUIRY_LIST;
use crate::McpWorkspace;

const RECEIPT_EXCERPT_CHARS: usize = 600;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    #[serde(default)]
    include_inactive: bool,
}

pub(super) fn definition() -> Value {
    json!({
        "name": INQUIRY_LIST,
        "description": "List the user's own learning questions (inquiries) in this workspace: the user's words, an agreed refined question, the main mode (mastery = learn a topic with exercises; unblock = get past one stuck step; perspective = explain something through another theory), status, parent question, anchors, and the change sets that serve each one. Read-only. Cite an inquiry_id in propose_changes.serves; when no inquiry fits, write serves \"exploration\" (it is kept as an exploration record the user can attach later). Never invent, rewrite or close inquiries. Each inquiry also lists the user's demonstration receipts (form, frozen body excerpt, self_assessment understood / partly / not_yet set only by the user, covered change sets, how many listener rounds) and, when answered, the user's resolution. Receipts are the user's own: never write, rewrite or grade them, and never declare an inquiry understood; build on them (skip what the user showed, revisit what they marked partly / not_yet). By default only open / narrowed inquiries are listed; include_inactive adds dormant, answered and dropped ones.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "include_inactive": { "type": "boolean" }
            },
            "additionalProperties": false
        }
    })
}

pub(super) fn call(workspace: &McpWorkspace, arguments: Value) -> Result<Value, ToolError> {
    let args: ListArgs = super::parse_args(arguments)?;
    let store = workspace.store()?;
    let internal = |error: mathscape_store_sqlite::SqliteStoreError| {
        ToolError::new(mathscape_agent::ToolErrorCode::Internal, error.to_string())
    };
    let inquiries = store.list_inquiries().map_err(internal)?;
    let mut receipts: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for receipt in store
        .list_inquiry_receipts()
        .map_err(internal)?
        .into_iter()
        .filter(|receipt| receipt.withdrawn_at.is_none())
    {
        let excerpt: String = receipt.body.chars().take(RECEIPT_EXCERPT_CHARS).collect();
        receipts
            .entry(receipt.inquiry_id.clone())
            .or_default()
            .push(json!({
                "receipt_id": receipt.receipt_id,
                "form": receipt.form,
                "body_excerpt": excerpt,
                "body_truncated": receipt.body.chars().count() > RECEIPT_EXCERPT_CHARS,
                "source": receipt.source,
                "self_assessment": receipt.self_assessment,
                "covers_change_sets": receipt.covers,
                "covers_objects": receipt.covered_objects,
                "listener_rounds": receipt.listener_feedback.len(),
                "created_at": receipt.created_at,
            }));
    }
    let links = store.list_inquiry_links().map_err(internal)?;
    let mut serving: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut explorations = 0usize;
    for link in &links {
        match link.inquiry_id.as_deref() {
            Some(id) => {
                let list = serving.entry(id).or_default();
                if !list.contains(&link.change_set_id.as_str()) {
                    list.push(&link.change_set_id);
                }
            }
            None => {
                let attached = links.iter().any(|other| {
                    other.change_set_id == link.change_set_id && other.inquiry_id.is_some()
                });
                if !attached {
                    explorations += 1;
                }
            }
        }
    }
    let listed: Vec<Value> = inquiries
        .iter()
        .filter(|inquiry| {
            args.include_inactive
                || matches!(inquiry.status, InquiryStatus::Open | InquiryStatus::Narrowed)
        })
        .map(|inquiry| {
            json!({
                "inquiry_id": inquiry.inquiry_id,
                "text": inquiry.text,
                "refined_text": inquiry.refined_text,
                "mode": inquiry.mode,
                "status": inquiry.status,
                "parent_id": inquiry.parent_id,
                "anchors": inquiry.anchors,
                "serving_change_sets": serving.get(inquiry.inquiry_id.as_str()).cloned().unwrap_or_default(),
                "receipts": receipts.get(&inquiry.inquiry_id).cloned().unwrap_or_default(),
                "resolution": inquiry.resolution,
                "updated_at": inquiry.updated_at,
            })
        })
        .collect();
    Ok(json!({
        "status": "ok",
        "total": listed.len(),
        "inquiries": listed,
        "unattached_explorations": explorations,
    }))
}
