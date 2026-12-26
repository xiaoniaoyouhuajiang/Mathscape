use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use mathscape_domain::{
    ActorRef, ByteRange, CommitReceipt, DiscoveryUnitKind, EntityKind, ImpactPlan,
    ImpactPlanStatus, LayoutKind, LifecycleStatus, MarkdownLocator, SourceSpanDraft,
    SourceUnitDraft, SpanGranularity, StableId, Timestamp, UnitCompleteness, UserChangeOperation,
    UserChangeRequest,
};
use mathscape_orchestrator::PAGE_MARKER_STRUCTURAL_KIND;
use mathscape_orchestrator::map_edit::{get_edit_context, plan_map_change as plan_discovery};
use mathscape_store_sqlite::{InkLinkTarget, SqliteArtifactStore};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tauri::State;

use crate::ink_link::{InkLinkTargetRequest, LinkInkNoteRequest};
use crate::{DesktopService, DesktopState};

const ACTOR: &str = "mathscape-desktop";

fn now() -> Result<Timestamp, String> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Timestamp::parse(format!(
        "unix:{}.{}",
        duration.as_secs(),
        duration.subsec_nanos()
    ))
    .map_err(|error| error.to_string())
}

fn actor() -> Result<ActorRef, String> {
    ActorRef::parse(ACTOR).map_err(|error| error.to_string())
}

fn store(service: &DesktopService) -> Result<SqliteArtifactStore, String> {
    SqliteArtifactStore::open(&service.workspace_root().join("mathscape.sqlite3"))
        .map_err(|error| error.to_string())
}

/// UI 不能提交服务端专用操作（mathlib 核对结果只由
/// `recheck_mathlib_baselines` 写入）。
fn reject_server_only(request: &UserChangeRequest) -> Result<(), String> {
    match request.operations.iter().find(|op| op.is_server_only()) {
        Some(op) => Err(format!(
            "server_only_operation：{} 的 mathlib 核对结果只能由“重新核对 mathlib 名称”写入",
            op.object_id()
        )),
        None => Ok(()),
    }
}

pub fn plan(service: &DesktopService, request: UserChangeRequest) -> Result<ImpactPlan, String> {
    reject_server_only(&request)?;
    let store = store(service)?;
    let snapshot = store
        .map_edit_snapshot()
        .map_err(|error| error.to_string())?;
    let actor = actor()?;
    Ok(plan_discovery(&snapshot, &request, &actor).impact)
}

pub fn commit(
    service: &DesktopService,
    request: UserChangeRequest,
    plan_fingerprint: String,
) -> Result<CommitReceipt, String> {
    reject_server_only(&request)?;
    let mut store = store(service)?;
    let actor = actor()?;
    let planner_actor = actor.clone();
    let expected = plan_fingerprint;
    let request_for_plan = request.clone();
    store
        .commit_map_change(&request, &expected, &actor, now()?, move |snapshot| {
            let planned = plan_discovery(snapshot, &request_for_plan, &planner_actor);
            (planned.impact, planned.patch)
        })
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn get_map_object_edit_context(
    object_id: String,
    state: State<'_, DesktopState>,
) -> Result<mathscape_domain::EditContext, String> {
    let service = state.service();
    tauri::async_runtime::spawn_blocking(move || {
        let store = store(&service)?;
        let snapshot = store
            .map_edit_snapshot()
            .map_err(|error| error.to_string())?;
        let mut ctx = get_edit_context(&snapshot, &object_id)?;
        ctx.ownership = store.map_object_ownership(&object_id).ok().flatten();
        Ok(ctx)
    })
    .await
    .map_err(|error| format!("edit context worker failed: {error}"))?
}

/// Learner explicitly acknowledges an agent `counterexample_warning` on an
/// accepted map object and keeps it on the map with the warning visible (C2 / V7).
#[tauri::command]
pub async fn acknowledge_object_review_warning(
    object_id: String,
    state: State<'_, DesktopState>,
) -> Result<mathscape_domain::AgentReviewState, String> {
    let service = state.service();
    tauri::async_runtime::spawn_blocking(move || {
        let mut sqlite = store(&service)?;
        let rec = sqlite
            .acknowledge_object_review_warning(&object_id, ACTOR)
            .map_err(|error| error.to_string())?;
        Ok(rec.to_domain())
    })
    .await
    .map_err(|error| format!("acknowledge review warning worker failed: {error}"))?
}

#[tauri::command]
pub async fn plan_map_change(
    request: UserChangeRequest,
    state: State<'_, DesktopState>,
) -> Result<ImpactPlan, String> {
    let service = state.service();
    tauri::async_runtime::spawn_blocking(move || plan(&service, request))
        .await
        .map_err(|error| format!("impact planner failed: {error}"))?
}

#[tauri::command]
pub async fn commit_map_change(
    request: UserChangeRequest,
    plan_fingerprint: String,
    state: State<'_, DesktopState>,
) -> Result<CommitReceipt, String> {
    let service = state.service();
    tauri::async_runtime::spawn_blocking(move || commit(&service, request, plan_fingerprint))
        .await
        .map_err(|error| format!("map commit worker failed: {error}"))?
}

#[tauri::command]
pub async fn recheck_mathlib_baselines(
    state: State<'_, DesktopState>,
) -> Result<mathscape_mcp::mathlib_baseline::BaselineRecheckReport, String> {
    let service = state.service();
    tauri::async_runtime::spawn_blocking(move || {
        mathscape_mcp::mathlib_baseline::recheck_mathlib_baselines(service.workspace_root(), now()?)
    })
    .await
    .map_err(|error| format!("mathlib baseline worker failed: {error}"))?
}

const MAX_MANUAL_UNIT_TITLE_CHARS: usize = 200;

#[derive(Clone, Debug, Deserialize)]
pub struct CreateSourceUnitFromBlocksRequest {
    pub artifact_id: String,
    #[serde(default)]
    pub conversion_id: Option<String>,
    pub first_block_id: String,
    pub last_block_id: String,
    pub kind: DiscoveryUnitKind,
    pub display_title: String,
    #[serde(default)]
    pub parent_unit_id: Option<String>,
    /// When true, also links active ink notes attached to overlapping Markdown
    /// blocks in this range onto the newly created `SourceSemanticUnit`.
    #[serde(default)]
    pub sync_linked_ink_notes: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct CreateSourceUnitFromBlocksReceipt {
    pub unit_id: String,
    pub span_id: String,
    pub display_title: String,
    pub kind: DiscoveryUnitKind,
    pub byte_start: u64,
    pub byte_end: u64,
    pub existing: bool,
    pub linked_ink_count: usize,
}

fn short_hash(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update([0u8]);
    }
    let digest = hasher.finalize();
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn unit_kind_slug(kind: DiscoveryUnitKind) -> &'static str {
    match kind {
        DiscoveryUnitKind::Section => "section",
        DiscoveryUnitKind::Definition => "definition",
        DiscoveryUnitKind::Statement => "statement",
        DiscoveryUnitKind::Proof => "proof",
        DiscoveryUnitKind::Problem => "problem",
        DiscoveryUnitKind::Hint => "hint",
        DiscoveryUnitKind::Solution => "solution",
        DiscoveryUnitKind::Example => "example",
        DiscoveryUnitKind::Remark => "remark",
        DiscoveryUnitKind::Method => "method",
        DiscoveryUnitKind::Notation => "notation",
        DiscoveryUnitKind::Narrative => "narrative",
    }
}

fn is_inactive(lifecycle: LifecycleStatus) -> bool {
    matches!(
        lifecycle,
        LifecycleStatus::Superseded | LifecycleStatus::Rejected | LifecycleStatus::Deprecated
    )
}

fn sync_overlapping_ink_notes_to_unit(
    service: &DesktopService,
    artifact_id: &str,
    unit_id: &str,
    selected_block_ids: &HashSet<&str>,
    byte_start: u64,
    byte_end: u64,
) -> usize {
    let Ok(md_links) = service.ink_markdown_links(artifact_id.to_owned()) else {
        return 0;
    };
    let mut seen_docs: HashSet<String> = HashSet::new();
    let mut linked = 0usize;
    for entry in md_links.links {
        if entry.link.state != "active" {
            continue;
        }
        let overlaps = match &entry.link.target {
            InkLinkTarget::Markdown(md) => {
                md.block_ids
                    .iter()
                    .any(|id| selected_block_ids.contains(id.as_str()))
                    || (md.start < byte_end && md.end > byte_start)
            }
            _ => false,
        };
        if !overlaps || !seen_docs.insert(entry.note.document_id.clone()) {
            continue;
        }
        let req_id = format!(
            "manual-unit-ink-{}",
            short_hash(&[unit_id, &entry.note.document_id])
        );
        let req = LinkInkNoteRequest {
            request_id: req_id,
            document_id: entry.note.document_id,
            target: InkLinkTargetRequest::SourceObject {
                object_id: unit_id.to_owned(),
            },
            role: entry.link.role,
            primary: false,
            replaces_link_id: None,
        };
        if service.link_ink_note(req).is_ok() {
            linked += 1;
        }
    }
    linked
}

/// Authoritatively creates a source-layer `SourceSpan` + `SourceSemanticUnit`
/// anchored to a user-selected Markdown block range through `plan` + `commit`.
pub fn create_source_unit_from_blocks_sync(
    service: &DesktopService,
    request: CreateSourceUnitFromBlocksRequest,
) -> Result<CreateSourceUnitFromBlocksReceipt, String> {
    let title = request.display_title.trim();
    if title.is_empty() {
        return Err("请填写内容单元标题。".to_owned());
    }
    if title.chars().count() > MAX_MANUAL_UNIT_TITLE_CHARS {
        return Err(format!(
            "内容单元标题过长（最多 {MAX_MANUAL_UNIT_TITLE_CHARS} 字）。"
        ));
    }

    let stable_artifact =
        StableId::parse(&request.artifact_id).map_err(|e| format!("无效的材料标识：{e}"))?;
    let doc = match request.conversion_id.as_deref() {
        Some(conv) if !conv.trim().is_empty() => {
            service.markdown_document(&request.artifact_id, Some(conv))?
        }
        _ => service.markdown_for_link(&request.artifact_id)?,
    };

    let find = |id: &str| doc.blocks.iter().position(|b| b.id == id);
    let (Some(first_idx), Some(last_idx)) =
        (find(&request.first_block_id), find(&request.last_block_id))
    else {
        return Err("所选 Markdown 段落已不存在，请重新选择。".to_owned());
    };
    if first_idx > last_idx {
        return Err("所选段落顺序无效，请重新选择。".to_owned());
    }

    let content_blocks: Vec<_> = doc.blocks[first_idx..=last_idx]
        .iter()
        .filter(|b| b.kind != PAGE_MARKER_STRUCTURAL_KIND)
        .collect();
    if content_blocks.is_empty() {
        return Err("分页标记本身不能建为内容单元，请选择正文段落。".to_owned());
    }
    let byte_start = content_blocks[0].range.start;
    let byte_end = content_blocks[content_blocks.len() - 1].range.end;
    if byte_end <= byte_start {
        return Err("所选段落范围为空，无法建立内容单元。".to_owned());
    }
    let block_ids: Vec<String> = content_blocks.iter().map(|b| b.id.clone()).collect();
    let layout = if content_blocks.len() == 1 {
        match content_blocks[0].kind.as_str() {
            "heading" => LayoutKind::Heading,
            "paragraph" => LayoutKind::Paragraph,
            "list_item" => LayoutKind::ListItem,
            "table" => LayoutKind::Table,
            "math" | "equation" => LayoutKind::Equation,
            _ => LayoutKind::Other,
        }
    } else {
        LayoutKind::Other
    };

    let sqlite = store(service)?;
    let source_snapshot = sqlite.source_map_snapshot().map_err(|e| e.to_string())?;
    let map_snapshot = sqlite.map_edit_snapshot().map_err(|e| e.to_string())?;
    drop(sqlite);

    let mut active_ids: HashSet<&str> = HashSet::new();
    let mut active_unit_ids: HashSet<&str> = HashSet::new();
    let mut spans_by_id: HashMap<&str, (&str, u64, u64)> = HashMap::new();
    for obj in &source_snapshot.objects {
        if is_inactive(obj.lifecycle) {
            continue;
        }
        active_ids.insert(obj.stable_id.as_str());
        if obj.kind == EntityKind::SourceSemanticUnit {
            active_unit_ids.insert(obj.stable_id.as_str());
        } else if obj.kind == EntityKind::SourceSpan {
            let body = obj.payload.get("payload").unwrap_or(&obj.payload);
            if let (Some(art), Some(s), Some(e)) = (
                body.pointer("/markdown/artifact").and_then(Value::as_str),
                body.pointer("/markdown/byte_range/start")
                    .and_then(Value::as_u64),
                body.pointer("/markdown/byte_range/end")
                    .and_then(Value::as_u64),
            ) {
                spans_by_id.insert(obj.stable_id.as_str(), (art, s, e));
            }
        }
    }

    let parent_unit_id = request
        .parent_unit_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if let Some(ref pid) = parent_unit_id
        && !active_unit_ids.contains(pid.as_str())
    {
        return Err(format!("所属上级内容单元不存在或已退役：{pid}"));
    }

    let kind_slug = unit_kind_slug(request.kind);
    // Deduplicate: if an active SourceSemanticUnit with the same (artifact, byte_range, kind)
    // already exists, return it idempotently instead of creating a duplicate node.
    for obj in &source_snapshot.objects {
        if obj.kind != EntityKind::SourceSemanticUnit || is_inactive(obj.lifecycle) {
            continue;
        }
        let body = obj.payload.get("payload").unwrap_or(&obj.payload);
        let obj_kind = body
            .get("kind")
            .or_else(|| body.get("unit_kind"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if obj_kind != kind_slug {
            continue;
        }
        let Some(span_ids) = body.get("source_spans").and_then(Value::as_array) else {
            continue;
        };
        if let Some(matched_span) = span_ids.iter().filter_map(Value::as_str).find(|sid| {
            spans_by_id.get(sid).is_some_and(|&(art, s, e)| {
                art == request.artifact_id && s == byte_start && e == byte_end
            })
        }) {
            let existing_title = body
                .get("display_title")
                .or_else(|| body.get("title"))
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(title)
                .to_owned();
            let block_set: HashSet<&str> = block_ids.iter().map(String::as_str).collect();
            let linked_ink_count = if request.sync_linked_ink_notes {
                sync_overlapping_ink_notes_to_unit(
                    service,
                    &request.artifact_id,
                    obj.stable_id.as_str(),
                    &block_set,
                    byte_start,
                    byte_end,
                )
            } else {
                0
            };
            return Ok(CreateSourceUnitFromBlocksReceipt {
                unit_id: obj.stable_id.to_string(),
                span_id: matched_span.to_owned(),
                display_title: existing_title,
                kind: request.kind,
                byte_start,
                byte_end,
                existing: true,
                linked_ink_count,
            });
        }
    }

    let start_str = byte_start.to_string();
    let end_str = byte_end.to_string();
    let span_hash = short_hash(&["user-span", &request.artifact_id, &start_str, &end_str]);
    let unit_hash = short_hash(&[
        "user-unit",
        &request.artifact_id,
        &start_str,
        &end_str,
        kind_slug,
    ]);
    let span_id = format!("mathscape:source-span/manual-{span_hash}");
    let unit_id = format!("mathscape:source-unit/manual-{unit_hash}");

    let mut operations = Vec::new();
    if !active_ids.contains(span_id.as_str()) {
        let byte_range = ByteRange::new(byte_start, byte_end).map_err(|e| e.to_string())?;
        operations.push(UserChangeOperation::CreateSourceSpan {
            object_id: span_id.clone(),
            draft: SourceSpanDraft {
                granularity: SpanGranularity::Block,
                layout,
                page: None,
                bounding_boxes: Vec::new(),
                marker_block_ids: block_ids.clone(),
                markdown: Some(MarkdownLocator::new(stable_artifact, byte_range, None)),
                exact_text_artifact: None,
                normalized_text_hash: None,
            },
        });
    }
    operations.push(UserChangeOperation::CreateSourceUnit {
        object_id: unit_id.clone(),
        draft: SourceUnitDraft {
            kind: request.kind,
            display_title: Some(title.to_owned()),
            parent: parent_unit_id,
            source_spans: vec![span_id.clone()],
            completeness: UnitCompleteness::Complete,
            local_references: Vec::new(),
        },
    });

    let base_ref = map_snapshot.base_commit.as_deref().unwrap_or("root");
    let req_hash = short_hash(&["manual-unit-req", &unit_id, base_ref]);
    let user_request = UserChangeRequest {
        request_id: format!("mathscape:change-request/manual-unit-{req_hash}"),
        base_commit: map_snapshot.base_commit,
        reason: format!("手动建立内容单元：{title}"),
        operations,
    };
    let impact = plan(service, user_request.clone())?;
    if impact.status != ImpactPlanStatus::Ready {
        let detail = impact
            .diagnostics
            .iter()
            .map(|d| d.message.as_str())
            .collect::<Vec<_>>()
            .join("；");
        return Err(if detail.is_empty() {
            format!("无法建立内容单元（规划状态：{:?}）", impact.status)
        } else {
            format!("无法建立内容单元：{detail}")
        });
    }
    commit(service, user_request, impact.plan_fingerprint)?;

    let block_set: HashSet<&str> = block_ids.iter().map(String::as_str).collect();
    let linked_ink_count = if request.sync_linked_ink_notes {
        sync_overlapping_ink_notes_to_unit(
            service,
            &request.artifact_id,
            &unit_id,
            &block_set,
            byte_start,
            byte_end,
        )
    } else {
        0
    };

    Ok(CreateSourceUnitFromBlocksReceipt {
        unit_id,
        span_id,
        display_title: title.to_owned(),
        kind: request.kind,
        byte_start,
        byte_end,
        existing: false,
        linked_ink_count,
    })
}

#[tauri::command]
pub async fn create_source_unit_from_blocks(
    request: CreateSourceUnitFromBlocksRequest,
    state: State<'_, DesktopState>,
) -> Result<CreateSourceUnitFromBlocksReceipt, String> {
    let service = state.service();
    tauri::async_runtime::spawn_blocking(move || {
        create_source_unit_from_blocks_sync(&service, request)
    })
    .await
    .map_err(|error| format!("create source unit worker failed: {error}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ink_link::{CreateInkNoteFromContextRequest, InkMarkdownTargetRequest};
    use mathscape_domain::InkLabDocument;
    use mathscape_store_sqlite::InkLinkRole;
    use serde_json::json;
    use std::path::PathBuf;
    use std::sync::Arc;

    fn temp_workspace(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mathscape-manual-unit-{label}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn creates_deduplicates_sets_parent_and_syncs_linked_ink_notes() {
        let root = temp_workspace("roundtrip");
        let service = DesktopService::open_with_credential_store(
            &root,
            Arc::new(mathscape_llm::MemoryCredentialResolver::default()),
        )
        .unwrap();

        let md_path = root.join("ch10.md");
        std::fs::write(
            &md_path,
            "# 第十章 正交投影\n\n### 习题 10.3 第 4 题\n\n求向量 $(1,-3,0)$ 在子空间上的正交投影。\n",
        )
        .unwrap();
        let imported = service.import_markdown_files(&[md_path]).unwrap();
        let artifact_id = imported.imported()[0].artifact_id().to_owned();
        let doc = service.markdown_for_link(&artifact_id).unwrap();
        assert!(doc.blocks.len() >= 3, "blocks: {:?}", doc.blocks);

        // Attach an existing ink note directly to the problem block range first.
        let problem_first = doc.blocks[1].id.clone();
        let problem_last = doc.blocks[2].id.clone();
        let ink_doc: InkLabDocument = serde_json::from_value(json!({
            "version": "mathscape-ink-lab-1",
            "document_id": "ink-manual-unit-test",
            "title": "第 4 题尝试",
            "created_at": "2026-12-23T00:00:00.000Z",
            "exported_at": "2026-12-23T00:00:00.000Z",
            "pages": [{"id": "page-1", "width": 1200.0, "height": 1600.0}],
            "capture_segments": [{
                "id": "seg-1",
                "started_at": "2026-12-23T00:00:00.000Z",
                "user_agent": "test",
                "secure_context": true,
                "coalesced_events": false,
                "pointer_raw_update": false,
                "device_pixel_ratio": 1.0,
                "time_origin_ms": 0.0,
                "pressure_capability": "unknown",
                "tilt_capability": "unknown"
            }],
            "operations": []
        }))
        .unwrap();
        service
            .create_ink_note_from_context(CreateInkNoteFromContextRequest {
                request_id: "req-ink-create-1".into(),
                document: ink_doc,
                session_id: "sess-1".into(),
                writer_id: "desktop".into(),
                device: json!({}),
                target: InkLinkTargetRequest::Markdown(InkMarkdownTargetRequest {
                    artifact_id: artifact_id.clone(),
                    content_hash: doc.snapshot.content_hash.to_string(),
                    first_block: problem_first.clone(),
                    last_block: problem_last.clone(),
                }),
                role: InkLinkRole::Attempt,
                title: Some("第 4 题尝试".into()),
            })
            .unwrap();

        // Check parent section created by import outline (or create one if none).
        let existing_markers = service
            .markdown_unit_markers(std::slice::from_ref(&artifact_id))
            .unwrap();
        let section_id = existing_markers
            .iter()
            .find(|m| m.unit_kind == "section")
            .map(|m| m.unit_id.clone());

        // 1. Create a Problem unit from blocks 1..=2 with ink note sync enabled.
        let receipt = create_source_unit_from_blocks_sync(
            &service,
            CreateSourceUnitFromBlocksRequest {
                artifact_id: artifact_id.clone(),
                conversion_id: None,
                first_block_id: problem_first.clone(),
                last_block_id: problem_last.clone(),
                kind: DiscoveryUnitKind::Problem,
                display_title: "习题 10.3 第 4 题".into(),
                parent_unit_id: section_id.clone(),
                sync_linked_ink_notes: true,
            },
        )
        .unwrap();
        assert!(!receipt.existing);
        assert_eq!(receipt.kind, DiscoveryUnitKind::Problem);
        assert_eq!(receipt.linked_ink_count, 1);

        // Verify marker shows up in markdown_unit_markers and ink note is linked to the new unit.
        let markers = service
            .markdown_unit_markers(std::slice::from_ref(&artifact_id))
            .unwrap();
        assert!(
            markers
                .iter()
                .any(|m| m.unit_id == receipt.unit_id && m.unit_kind == "problem")
        );
        let unit_links = service
            .list_ink_links_to_target("source_object".into(), receipt.unit_id.clone())
            .unwrap();
        assert_eq!(unit_links.len(), 1);
        assert_eq!(unit_links[0].note.document_id, "ink-manual-unit-test");

        // 2. Submitting the exact same span + kind again is idempotent.
        let dup = create_source_unit_from_blocks_sync(
            &service,
            CreateSourceUnitFromBlocksRequest {
                artifact_id: artifact_id.clone(),
                conversion_id: None,
                first_block_id: problem_first.clone(),
                last_block_id: problem_last.clone(),
                kind: DiscoveryUnitKind::Problem,
                display_title: "习题 10.3 第 4 题".into(),
                parent_unit_id: section_id,
                sync_linked_ink_notes: false,
            },
        )
        .unwrap();
        assert!(dup.existing);
        assert_eq!(dup.unit_id, receipt.unit_id);

        // 3. Rejects unknown parent unit id cleanly.
        let bad_parent = create_source_unit_from_blocks_sync(
            &service,
            CreateSourceUnitFromBlocksRequest {
                artifact_id,
                conversion_id: None,
                first_block_id: problem_first,
                last_block_id: problem_last,
                kind: DiscoveryUnitKind::Statement,
                display_title: "非法父节点测试".into(),
                parent_unit_id: Some("mathscape:source-unit/does-not-exist".into()),
                sync_linked_ink_notes: false,
            },
        );
        assert!(bad_parent.is_err());

        let _ = std::fs::remove_dir_all(&root);
    }
}
