//! Curation (docs/proposals/inquiry-curation-v0.1.md).
//!
//! - `curation.request`: in an ordinary round, ask the user for a curation
//!   round (directories, URLs / search topics, network). Non-blocking like
//!   `user.ask`: the request waits for the user's approval in Desktop.
//! - `ingest.propose`: only inside a curation round (Desktop binds the
//!   process to the approved request); submits the curation list. Paths must
//!   sit inside the approved directories and URLs need approved network.
//!   Desktop imports the items the user picks from their original bytes.

use std::path::{Component, Path, PathBuf};

use chrono::Utc;
use mathscape_agent::{ToolError, ToolErrorCode};
use mathscape_store_sqlite::{
    CurationDossier, CurationItemKind, CurationMedia, CurationOrigin, CurationState,
    DossierFollowUp, DossierSection, NewCurationItem, NewCurationRequest, SqliteStoreError,
    clean_curation_url, curation_media_for_path,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{CURATION_REQUEST, INGEST_PROPOSE, diagnostic};
use crate::McpWorkspace;

const MAX_ITEMS_HARD: usize = 200;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestArgs {
    reason: String,
    #[serde(default)]
    inquiry_id: Option<String>,
    #[serde(default)]
    roots: Vec<String>,
    #[serde(default)]
    urls: Vec<String>,
    #[serde(default)]
    queries: Vec<String>,
    #[serde(default)]
    network: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemArgs {
    kind: CurationItemKind,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    url: Option<String>,
    reason: String,
    #[serde(default)]
    focus: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DossierSectionArgs {
    sub_question: String,
    #[serde(default)]
    item_indices: Vec<usize>,
    #[serde(default)]
    reading_note: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DossierFollowUpArgs {
    question: String,
    reason: String,
    #[serde(default)]
    suggested_scope: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DossierArgs {
    #[serde(default)]
    premise_note: Option<String>,
    #[serde(default)]
    sections: Vec<DossierSectionArgs>,
    #[serde(default)]
    gaps: Vec<String>,
    #[serde(default)]
    follow_up_questions: Vec<DossierFollowUpArgs>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposeArgs {
    items: Vec<ItemArgs>,
    #[serde(default)]
    dossier: Option<DossierArgs>,
}

pub(super) fn request_definition() -> Value {
    json!({
        "name": CURATION_REQUEST,
        "description": "Ask the user for a curation round when answering the user's question needs material that is not in the workspace yet (a local directory, web pages, a search). Name absolute directories to read (roots), URLs and/or search topics (queries; both need network: true), whether network access is needed, the reason in one or two sentences, and the inquiry_id it serves. Only the user approves the scope (or a still-valid grant does); you never get access by asking. Returns {status:\"ok\", request_id, state:\"pending\", next:\"end_turn\"}: end your turn and tell the user what you asked for. A second request while one is pending returns forbidden (awaiting_user). The curation round itself only proposes material; it never writes the map. Requires a bound round token.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "reason": { "type": "string", "minLength": 1, "maxLength": 2000 },
                "inquiry_id": { "type": "string" },
                "roots": { "type": "array", "items": { "type": "string" }, "maxItems": 12 },
                "urls": { "type": "array", "items": { "type": "string" }, "maxItems": 20 },
                "queries": { "type": "array", "items": { "type": "string" }, "maxItems": 10 },
                "network": { "type": "boolean" }
            },
            "required": ["reason"],
            "additionalProperties": false
        }
    })
}

pub(super) fn propose_definition() -> Value {
    json!({
        "name": INGEST_PROPOSE,
        "description": "Only in a curation round: submit the curation list and an optional structured dossier for the user's question. Each item is {kind:\"file\", path} (an absolute path inside an approved directory: Markdown, PDF, or code / plain text such as .py .rs .ts .json .toml .yaml .tex .txt .ipynb) or {kind:\"url\", url} (a public http(s) page or primary document, only when network was approved; prefer primary texts such as arXiv /html/ or /pdf/ and repository summaries over stub pages), with a reason and an optional focus. Optionally include dossier: {premise_note, sections: [{sub_question, item_indices, reading_note}], gaps, follow_up_questions: [{question, reason, suggested_scope}]} so Desktop renders a question-oriented INDEX.md reading map for the user and main dialogue. Calling again replaces the proposed list and dossier. Returns {status, request_id, items, dossier, diagnostics}.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "items": {
                    "type": "array",
                    "maxItems": MAX_ITEMS_HARD,
                    "items": {
                        "type": "object",
                        "properties": {
                            "kind": { "type": "string", "enum": ["file", "url"] },
                            "path": { "type": "string" },
                            "url": { "type": "string" },
                            "reason": { "type": "string", "minLength": 1, "maxLength": 2000 },
                            "focus": { "type": "string", "maxLength": 500 }
                        },
                        "required": ["kind", "reason"],
                        "additionalProperties": false
                    }
                },
                "dossier": {
                    "type": "object",
                    "properties": {
                        "premise_note": { "type": "string", "maxLength": 2000 },
                        "sections": {
                            "type": "array",
                            "maxItems": 16,
                            "items": {
                                "type": "object",
                                "properties": {
                                    "sub_question": { "type": "string", "minLength": 1, "maxLength": 500 },
                                    "item_indices": {
                                        "type": "array",
                                        "items": { "type": "integer", "minimum": 0 },
                                        "maxItems": 30
                                    },
                                    "reading_note": { "type": "string", "maxLength": 1000 }
                                },
                                "required": ["sub_question"],
                                "additionalProperties": false
                            }
                        },
                        "gaps": {
                            "type": "array",
                            "items": { "type": "string", "minLength": 1, "maxLength": 500 },
                            "maxItems": 20
                        },
                        "follow_up_questions": {
                            "type": "array",
                            "maxItems": 10,
                            "items": {
                                "type": "object",
                                "properties": {
                                    "question": { "type": "string", "minLength": 1, "maxLength": 500 },
                                    "reason": { "type": "string", "minLength": 1, "maxLength": 1000 },
                                    "suggested_scope": { "type": "string", "maxLength": 500 }
                                },
                                "required": ["question", "reason"],
                                "additionalProperties": false
                            }
                        }
                    },
                    "additionalProperties": false
                }
            },
            "required": ["items"],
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

fn store_error(error: SqliteStoreError) -> ToolError {
    match error {
        SqliteStoreError::CurationInvariant(message) => {
            ToolError::new(ToolErrorCode::InvalidArg, message)
        }
        other => ToolError::new(ToolErrorCode::Internal, format!("sqlite failure: {other}")),
    }
}

pub(super) fn request(workspace: &McpWorkspace, arguments: Value) -> Result<Value, ToolError> {
    let args: RequestArgs = super::parse_args(arguments)?;
    if workspace.curation_request().is_some() {
        return Err(ToolError::new(
            ToolErrorCode::Forbidden,
            "a curation round cannot request another curation round",
        ));
    }
    let round = super::propose::required_round_for(workspace, CURATION_REQUEST)?;
    let mut store = workspace.store()?;
    let investigation_id = super::propose::bind_investigation(workspace, &mut store, &round)?;
    if store
        .list_curation_requests(&investigation_id)
        .map_err(store_error)?
        .iter()
        .any(|request| request.state == CurationState::Pending)
    {
        return Err(ToolError::new(
            ToolErrorCode::Forbidden,
            "awaiting_user: a curation request is already waiting for the user",
        )
        .with_details(json!({ "reason": "awaiting_user" })));
    }
    let input = NewCurationRequest {
        inquiry_id: args.inquiry_id.filter(|id| !id.trim().is_empty()),
        roots: args.roots,
        urls: args.urls,
        queries: args.queries,
        network: args.network,
        reason: args.reason,
    };
    let digest = Sha256::digest(
        serde_json::to_vec(&json!([
            "mathscape-curation-1",
            investigation_id,
            round,
            input
        ]))
        .unwrap_or_default(),
    );
    let request_id = format!("mathscape:curation/{digest:x}");
    let created = match store
        .get_curation_request(&request_id)
        .map_err(store_error)?
    {
        Some(existing) => existing,
        None => store
            .create_curation_request(
                &request_id,
                &investigation_id,
                CurationOrigin::Agent,
                &input,
                "agent",
                &Utc::now().to_rfc3339(),
            )
            .map_err(store_error)?,
    };
    Ok(json!({
        "status": "ok",
        "request_id": created.request_id,
        "state": created.state,
        "next": "end_turn",
    }))
}

/// `path` without `..`, resolved through symlinks.
fn canonical(path: &str) -> Option<PathBuf> {
    let path = Path::new(path);
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return None;
    }
    std::fs::canonicalize(path).ok()
}

pub(super) fn propose(workspace: &McpWorkspace, arguments: Value) -> Result<Value, ToolError> {
    let args: ProposeArgs = super::parse_args(arguments)?;
    let request_id = workspace.curation_request().ok_or_else(|| {
        ToolError::new(
            ToolErrorCode::Forbidden,
            "ingest.propose is only available in a curation round",
        )
        .with_details(json!({ "reason": "not_a_curation_round" }))
    })?;
    let mut store = workspace.store()?;
    let request = store
        .get_curation_request(request_id)
        .map_err(store_error)?
        .ok_or_else(|| {
            ToolError::new(
                ToolErrorCode::Forbidden,
                format!("curation request {request_id} does not exist"),
            )
        })?;
    if workspace
        .investigation()
        .is_some_and(|investigation| investigation != request.investigation_id)
    {
        return Err(ToolError::new(
            ToolErrorCode::Forbidden,
            "the curation request belongs to another investigation",
        ));
    }
    if request.state != CurationState::Running {
        return Err(ToolError::new(
            ToolErrorCode::Forbidden,
            format!("curation request {request_id} is not running"),
        ));
    }
    let roots: Vec<PathBuf> = request
        .roots
        .iter()
        .filter_map(|root| canonical(root))
        .collect();
    let max_items = request.max_items.unwrap_or(30) as usize;
    let max_bytes = request.max_file_bytes.unwrap_or(8 * 1024 * 1024);
    let mut accepted: Vec<NewCurationItem> = vec![];
    let mut index_map = std::collections::HashMap::<usize, usize>::new();
    let mut diagnostics: Vec<Value> = vec![];
    let mut reject = |index: usize, code: &str, message: String| {
        let mut entry = diagnostic(code, message);
        entry["index"] = json!(index);
        diagnostics.push(entry);
    };
    for (index, item) in args.items.into_iter().enumerate() {
        if accepted.len() >= max_items {
            reject(
                index,
                "too_many_items",
                format!("the list holds at most {max_items} items"),
            );
            continue;
        }
        let checked = match item.kind {
            CurationItemKind::File => {
                let Some(raw) = item.path.as_deref() else {
                    reject(index, "missing_path", "a file item needs path".into());
                    continue;
                };
                let Some(path) = canonical(raw) else {
                    reject(
                        index,
                        "path_not_found",
                        format!("{raw} is not an existing absolute path without '..'"),
                    );
                    continue;
                };
                if !roots.iter().any(|root| path.starts_with(root)) {
                    reject(
                        index,
                        "outside_approved_roots",
                        format!("{raw} is outside the approved directories"),
                    );
                    continue;
                }
                let Ok(metadata) = std::fs::metadata(&path) else {
                    reject(index, "path_not_found", format!("{raw} cannot be read"));
                    continue;
                };
                if !metadata.is_file() {
                    reject(index, "not_a_file", format!("{raw} is not a file"));
                    continue;
                }
                if metadata.len() > max_bytes {
                    reject(
                        index,
                        "file_too_large",
                        format!("{raw} is larger than {max_bytes} bytes"),
                    );
                    continue;
                }
                let Some(media) = curation_media_for_path(&path) else {
                    reject(
                        index,
                        "unsupported_type",
                        format!("{raw}: only Markdown, PDF, code and plain text can be imported"),
                    );
                    continue;
                };
                (path.display().to_string(), media, Some(metadata.len()))
            }
            CurationItemKind::Url => {
                if !request.network {
                    reject(
                        index,
                        "network_not_approved",
                        "URL items need approved network access".into(),
                    );
                    continue;
                }
                let Some(raw) = item.url.as_deref() else {
                    reject(index, "missing_url", "a url item needs url".into());
                    continue;
                };
                match clean_curation_url(raw) {
                    Ok(url) => (url, CurationMedia::Web, None),
                    Err(error) => {
                        reject(index, "invalid_url", error.to_string());
                        continue;
                    }
                }
            }
        };
        if accepted.iter().any(|seen| seen.locator == checked.0) {
            reject(index, "duplicate", format!("{} is listed twice", checked.0));
            continue;
        }
        if item.reason.trim().is_empty() {
            reject(index, "missing_reason", "each item needs a reason".into());
            continue;
        }
        let ordinal = accepted.len();
        index_map.insert(index, ordinal);
        accepted.push(NewCurationItem {
            kind: item.kind,
            locator: checked.0,
            media: checked.1,
            byte_size: checked.2,
            reason: item.reason,
            focus: item.focus,
        });
    }
    let normalized_dossier = args
        .dossier
        .map(|raw| normalize_dossier(raw, &index_map, accepted.len(), &mut diagnostics))
        .filter(|d| !d.is_empty());
    let stored = store
        .replace_curation_items_with_dossier(
            request_id,
            &accepted,
            normalized_dossier.as_ref(),
            &Utc::now().to_rfc3339(),
        )
        .map_err(store_error)?;
    Ok(json!({
        "status": "ok",
        "request_id": request_id,
        "items": stored.iter().map(|item| json!({
            "item_id": item.item_id,
            "kind": item.kind,
            "locator": item.locator,
            "media": item.media,
            "state": item.state,
        })).collect::<Vec<_>>(),
        "dossier": normalized_dossier,
        "diagnostics": diagnostics,
    }))
}

fn trim_clipped(raw: &str, max_chars: usize) -> Option<String> {
    let trimmed = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(max_chars)
        .collect::<String>();
    let trimmed = trimmed.trim().to_owned();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn normalize_dossier(
    raw: DossierArgs,
    index_map: &std::collections::HashMap<usize, usize>,
    accepted_len: usize,
    diagnostics: &mut Vec<Value>,
) -> CurationDossier {
    let premise_note = raw
        .premise_note
        .as_deref()
        .and_then(|s| trim_clipped(s, 2000));
    let mut sections = Vec::new();
    for section in raw.sections.into_iter().take(16) {
        let Some(sub_question) = trim_clipped(&section.sub_question, 500) else {
            continue;
        };
        let mut mapped = Vec::new();
        for idx in section.item_indices.into_iter().take(30) {
            if let Some(&ordinal) = index_map.get(&idx) {
                if !mapped.contains(&ordinal) {
                    mapped.push(ordinal);
                }
            } else if idx < accepted_len {
                if !mapped.contains(&idx) {
                    mapped.push(idx);
                }
            } else {
                diagnostics.push(diagnostic(
                    "dossier_invalid_item_index",
                    format!(
                        "dossier section \"{sub_question}\" references out-of-range item index {idx}"
                    ),
                ));
            }
        }
        sections.push(DossierSection {
            sub_question,
            item_indices: mapped,
            reading_note: section
                .reading_note
                .as_deref()
                .and_then(|s| trim_clipped(s, 1000)),
        });
    }
    let gaps = raw
        .gaps
        .into_iter()
        .filter_map(|g| trim_clipped(&g, 500))
        .take(20)
        .collect();
    let follow_up_questions = raw
        .follow_up_questions
        .into_iter()
        .filter_map(|f| {
            let question = trim_clipped(&f.question, 500)?;
            let reason = trim_clipped(&f.reason, 1000)?;
            let suggested_scope = f
                .suggested_scope
                .as_deref()
                .and_then(|s| trim_clipped(s, 500));
            Some(DossierFollowUp {
                question,
                reason,
                suggested_scope,
            })
        })
        .take(10)
        .collect();
    CurationDossier {
        premise_note,
        sections,
        gaps,
        follow_up_questions,
    }
}
