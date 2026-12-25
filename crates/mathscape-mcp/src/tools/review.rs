//! `review.record_verdict`: asynchronous agent review verdict tool for map
//! objects substantively amended by the user in R4 (C2 / V7:
//! `docs/proposals/participatory-subgraph-v0.1.md` §4.5).
//!
//! Strictly review metadata: writes only to `map_object_review_states`, NEVER
//! mutates `map_objects` payloads, NEVER overwrites user edits (D18), and NEVER
//! raises `Trust`.

use mathscape_agent::{ToolError, ToolErrorCode};
use mathscape_store_sqlite::{
    AgentReviewVerdict, MAX_COUNTEREXAMPLE_CHARS, MAX_REVIEW_EVIDENCE_REF_CHARS,
    MAX_REVIEW_NOTE_CHARS, RecordAgentVerdictInput, SqliteStoreError,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::REVIEW_RECORD_VERDICT;
use crate::McpWorkspace;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewRecordVerdictArgs {
    object_id: String,
    expected_revision: String,
    verdict: String,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    counterexample_summary: Option<String>,
    #[serde(default)]
    evidence_ref: Option<String>,
    #[serde(default)]
    suggested_change_set_id: Option<String>,
}

pub(super) fn definition() -> Value {
    json!({
        "name": REVIEW_RECORD_VERDICT,
        "description": "Record the agent's asynchronous mathematical review verdict for an accepted map object currently in `pending_agent_review` (or updating an active `counterexample_warning`) after a substantive user amendment in R4 (C2 / V7). Strictly metadata: writes only to `map_object_review_states`, NEVER mutates `map_objects` payloads, NEVER silently overwrites user edits (D18), and NEVER raises `Trust`. Use `verdict = \"confirmed\"` when the user's substantive amendment is mathematically sound (including an alternative valid route) to silently clear the pending badge; use `verdict = \"counterexample_warning\"` with a concrete, checkable `counterexample_summary` (and optional `evidence_ref` / optional corrective `suggested_change_set_id`) when a mathematical flaw or missing guard is found. Requires a bound round token and matching `expected_revision`.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "object_id": {
                    "type": "string",
                    "minLength": 1,
                    "description": "Stable ID of the accepted map object listed in `[mathscape.review_delta].pending_agent_reviews`."
                },
                "expected_revision": {
                    "type": "string",
                    "minLength": 1,
                    "description": "Current head `sha256:...` revision of `object_id` (optimistic concurrency guard)."
                },
                "verdict": {
                    "type": "string",
                    "enum": ["confirmed", "counterexample_warning"],
                    "description": "`confirmed` silently clears the pending badge; `counterexample_warning` attaches a visible counterexample warning while letting the learner keep the object on the map."
                },
                "note": {
                    "type": "string",
                    "maxLength": MAX_REVIEW_NOTE_CHARS,
                    "description": "Optional concise plain-language review note explaining why the amendment holds or where the gap lies."
                },
                "counterexample_summary": {
                    "type": "string",
                    "maxLength": MAX_COUNTEREXAMPLE_CHARS,
                    "description": "Concrete, checkable counterexample or broken-guard witness (required when `verdict` is `counterexample_warning`)."
                },
                "evidence_ref": {
                    "type": "string",
                    "maxLength": MAX_REVIEW_EVIDENCE_REF_CHARS,
                    "description": "Optional verifiable evidence reference backing the counterexample (e.g. `mathscape:sage-receipt/...`, `mathscape:lean-receipt/...`, `mathscape:evidence/...`, or source locator)."
                },
                "suggested_change_set_id": {
                    "type": "string",
                    "maxLength": 200,
                    "description": "Optional `change_set_id` of a non-destructive corrective proposal staged for the learner to consider."
                }
            },
            "required": ["object_id", "expected_revision", "verdict"],
            "additionalProperties": false
        }
    })
}

pub(super) fn annotations() -> Value {
    json!({
        "readOnlyHint": false,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false
    })
}

pub(super) fn call(workspace: &McpWorkspace, arguments: Value) -> Result<Value, ToolError> {
    let args: ReviewRecordVerdictArgs = super::parse_args(arguments)?;
    let _round = super::propose::required_round_for(workspace, REVIEW_RECORD_VERDICT)?;

    let verdict = AgentReviewVerdict::parse(&args.verdict).map_err(|_| {
        ToolError::new(
            ToolErrorCode::InvalidArg,
            format!("invalid review verdict: {:?}", args.verdict),
        )
    })?;

    let mut store = workspace.store()?;
    let review = store
        .record_agent_review_verdict(&RecordAgentVerdictInput {
            object_id: args.object_id,
            expected_revision: args.expected_revision,
            verdict,
            note: args.note,
            counterexample_summary: args.counterexample_summary,
            evidence_ref: args.evidence_ref,
            suggested_change_set_id: args.suggested_change_set_id,
            updated_by: "agent".into(),
        })
        .map_err(|error| match error {
            SqliteStoreError::InquiryInvariant(msg) => {
                ToolError::new(ToolErrorCode::InvalidArg, msg)
            }
            other => ToolError::new(ToolErrorCode::Internal, format!("sqlite failure: {other}")),
        })?;

    Ok(json!({
        "status": "ok",
        "review": review,
        "note": "review_metadata_only_map_unchanged"
    }))
}
