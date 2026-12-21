//! `claim.upsert`: lightweight learner-side working claim tool (C1:
//! `docs/proposals/participatory-subgraph-v0.1.md` §4).
//!
//! Creates or updates one active working claim bound to an `inquiry_id` so
//! hand-drawn/natural-language mental models stay visible and resume cleanly
//! across turns and overnight sessions. Strictly draft-only: never mutates
//! `map_objects` or `proposed_change_sets`.

use mathscape_agent::{ToolError, ToolErrorCode};
use mathscape_store_sqlite::{
    MAX_EVIDENCE_REF_CHARS, MAX_GAP_CHARS, MAX_MIRROR_CHARS, MAX_PROBE_CHARS, MAX_USER_CLAIM_CHARS,
    SqliteStoreError, UpsertWorkingClaimInput, WorkingClaimInkRef, WorkingClaimStatus,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::CLAIM_UPSERT;
use crate::McpWorkspace;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClaimUpsertArgs {
    inquiry_id: String,
    #[serde(default)]
    claim_id: Option<String>,
    status: String,
    #[serde(default)]
    user_claim: Option<String>,
    #[serde(default)]
    agent_mirror: Option<String>,
    #[serde(default)]
    active_probe: Option<String>,
    #[serde(default)]
    probe_evidence_ref: Option<String>,
    #[serde(default)]
    gap_note: Option<String>,
    #[serde(default)]
    ink_ref: Option<WorkingClaimInkRef>,
    #[serde(default)]
    summary: Option<String>,
}

pub(super) fn definition() -> Value {
    json!({
        "name": CLAIM_UPSERT,
        "description": "Create or update the single active participatory working claim (`WorkingClaim`) under a focused `inquiry_id` (C1: ink-first sketch -> mirror -> single surgical probe -> double convergence). Draft-only: writes strictly to `working_claims`, NEVER touches the formal map or stages a `propose_changes` change set. Use ONLY when a focused inquiry is in bridging / boundary-fix / local-proof / pattern-extraction dialogue and the learner has shared a claim or sketch (never in pure source anchoring, receipt listening, or curation rounds). Keep `agent_mirror` and `active_probe` in plain math language with zero EMIR jargon, at most 1 critical probe per turn. Agent may set status to `sketching | probing | agreed_gap | converged` (never `archived` or `promoted`). Requires a bound round token.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "inquiry_id": {
                    "type": "string",
                    "minLength": 1,
                    "description": "Focused inquiry_id from `[mathscape.inquiry_focus]`."
                },
                "claim_id": {
                    "type": "string",
                    "minLength": 1,
                    "description": "Existing working claim id from `[mathscape.working_claim]` to update in place; omit to open a new active claim."
                },
                "status": {
                    "type": "string",
                    "enum": ["sketching", "probing", "agreed_gap", "converged"],
                    "description": "Current convergence stage: `sketching` (initial/re-reading), `probing` (1 surgical probe/counterexample awaiting learner revision), `agreed_gap` (explicit `?` gap kept as future Debt), or `converged` (mathematically sound or agreed Debt + learner confirmed understanding)."
                },
                "user_claim": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": MAX_USER_CLAIM_CHARS,
                    "description": "Concise plain-language summary of the learner's own claim/sketch (required when creating a new claim; optional on update)."
                },
                "agent_mirror": {
                    "type": "string",
                    "maxLength": MAX_MIRROR_CHARS,
                    "description": "One-sentence plain-language mirror paraphrase of what 小π read from the learner's sketch or message (zero EMIR jargon)."
                },
                "active_probe": {
                    "type": "string",
                    "maxLength": MAX_PROBE_CHARS,
                    "description": "The single most critical surgical probe or concrete counterexample for this round (required when status is `probing`; automatically cleared on `converged`)."
                },
                "probe_evidence_ref": {
                    "type": "string",
                    "maxLength": MAX_EVIDENCE_REF_CHARS,
                    "description": "Optional verifiable reference backing the probe (e.g. `mathscape:sage-receipt/...`, `mathscape:scene/...`, `mathscape:sketch/...`, or source locator)."
                },
                "gap_note": {
                    "type": "string",
                    "maxLength": MAX_GAP_CHARS,
                    "description": "Explicit note of what remains unproved (`?` / future Debt; required when status is `agreed_gap`)."
                },
                "ink_ref": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "snapshot_id": { "type": "string", "minLength": 1 },
                        "page_index": { "type": "integer", "minimum": 0 },
                        "label": { "type": "string", "maxLength": 200 }
                    },
                    "required": ["snapshot_id"],
                    "description": "Optional reference to the learner's handwritten ink snapshot anchoring this working claim."
                },
                "summary": {
                    "type": "string",
                    "maxLength": 300,
                    "description": "Optional short note recorded in the working claim's revision history."
                }
            },
            "required": ["inquiry_id", "status"],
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
    let args: ClaimUpsertArgs = super::parse_args(arguments)?;
    let _round = super::propose::required_round_for(workspace, CLAIM_UPSERT)?;

    let status = WorkingClaimStatus::parse(&args.status).map_err(|_| {
        ToolError::new(
            ToolErrorCode::InvalidArg,
            format!("invalid working claim status: {:?}", args.status),
        )
    })?;
    if !status.agent_writable() {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            format!(
                "agent cannot set working claim status to {:?}; only user actions archive or promote a claim",
                status.as_str()
            ),
        ));
    }

    let mut store = workspace.store()?;
    let claim = store
        .upsert_working_claim(&UpsertWorkingClaimInput {
            claim_id: args.claim_id,
            inquiry_id: args.inquiry_id,
            status,
            user_claim: args.user_claim,
            agent_mirror: args.agent_mirror.map(Some),
            active_probe: args.active_probe.map(Some),
            probe_evidence_ref: args.probe_evidence_ref.map(Some),
            gap_note: args.gap_note.map(Some),
            ink_ref: args.ink_ref.map(Some),
            actor: "agent".into(),
            action: format!("agent_{}", status.as_str()),
            summary: args.summary,
            make_active: true,
        })
        .map_err(|error| match error {
            SqliteStoreError::InquiryInvariant(msg) => {
                ToolError::new(ToolErrorCode::InvalidArg, msg)
            }
            other => ToolError::new(ToolErrorCode::Internal, format!("sqlite failure: {other}")),
        })?;

    Ok(json!({
        "status": "ok",
        "claim": claim,
        "note": "draft_only_not_on_map"
    }))
}
