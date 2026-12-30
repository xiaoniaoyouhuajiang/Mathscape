//! Batch 4A Desktop commands & live status resolution for learner study assets
//! (`dialogue_excerpt`, `sketch`, `math_scene`) and multi-host attachments
//! (`ink_note`, `map_object`, `inquiry`).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use mathscape_agent::ContextNote;
use mathscape_sandbox::{SandboxHome, TranscriptRole};
use mathscape_scene::{MathSceneStore, MathSketchStore};
use mathscape_store_sqlite::{
    AttachExistingStudyAssetRequest, CreateStudyAssetRequest, EPISTEMIC_ROLE_PI_SCAFFOLD,
    InkLifecycle, SetStudyAssetCanvasCardRequest, SqliteArtifactStore, StudyAssetAttachTarget,
    StudyAssetCanvasCard, StudyAssetDeleteReceipt, StudyAssetDialogueSource, StudyAssetHostAnchor,
    StudyAssetHostKind, StudyAssetKind, StudyAssetLinkRecord, StudyAssetMutationReceipt,
    StudyAssetRecord, StudyAssetUnlinkReceipt, StudyAssetWithLink, UpdateStudyAssetLinkRequest,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tauri::State;

use crate::DesktopState;
use crate::change_sets::{blocking, workspace_for};
use crate::sandbox::SandboxState;

const MAX_CONTEXT_ASSETS_PER_DOC: usize = 6;
const MAX_CONTEXT_DOCS: usize = 4;
const MAX_CONTEXT_EXCERPT_CHARS: usize = 420;
const MAX_CONTEXT_NOTE_CHARS: usize = 240;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudyAssetSourceStatus {
    Available,
    Changed,
    Missing,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudyAssetInkAnchorStatus {
    None,
    PageOnly,
    SelectionActive,
    SelectionErased,
    PageMissing,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedStudyAssetLink {
    pub asset: StudyAssetRecord,
    pub link: StudyAssetLinkRecord,
    pub source_status: StudyAssetSourceStatus,
    pub ink_anchor_status: StudyAssetInkAnchorStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ink_page_index: Option<usize>,
    pub other_active_link_count: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyAssetLibraryItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_id: Option<String>,
    pub kind: StudyAssetKind,
    pub title: String,
    pub summary: String,
    pub author_attribution: String,
    pub epistemic_role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown_copy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_ref_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialogue_source: Option<StudyAssetDialogueSource>,
    pub source_status: StudyAssetSourceStatus,
    pub promoted: bool,
    pub active_link_count: u64,
    pub created_at_label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttachStudyAssetCommandRequest {
    pub request_id: String,
    #[serde(default)]
    pub asset_id: Option<String>,
    #[serde(default)]
    pub kind: Option<StudyAssetKind>,
    #[serde(default)]
    pub external_ref_id: Option<String>,
    pub target: StudyAssetAttachTarget,
}

/// Lightweight Batch 4B pinned canvas reference card pushed to paired InkPad tablets over LAN.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PadStudyCard {
    pub link_id: String,
    pub asset_id: String,
    pub kind: StudyAssetKind,
    pub title: String,
    pub summary: String,
    pub author_attribution: String,
    pub epistemic_role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown_copy: Option<String>,
    pub reader_note: String,
    pub page_id: String,
    pub canvas_card: StudyAssetCanvasCard,
}

pub(crate) fn estimate_canvas_card_height(
    card: &StudyAssetCanvasCard,
    markdown_copy: Option<&str>,
    reader_note: &str,
) -> f64 {
    if let Some(h) = card.height
        && h.is_finite()
        && h > 0.0
    {
        return h;
    }
    if card.collapsed {
        return 42.0;
    }
    let text_len = markdown_copy.map_or(0, |s| s.chars().count()) + reader_note.chars().count();
    let chars_per_line = ((card.width - 28.0) / 13.0).max(12.0);
    let est_lines = (text_len as f64 / chars_per_line).ceil().clamp(2.0, 14.0);
    (68.0 + est_lines * 22.0).clamp(110.0, 420.0)
}

/// Returns Batch 4B underlay boxes for `mathscape-ink-raster` on one Ink page.
pub(crate) fn pinned_underlays_for_page(
    store: &SqliteArtifactStore,
    document_id: &str,
    page_id: &str,
) -> Vec<mathscape_ink_raster::UnderlayCard> {
    let Ok(items) = store.list_study_assets_for_host(StudyAssetHostKind::InkNote, document_id)
    else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|StudyAssetWithLink { asset, link }| {
            let anchor = link.host_anchor.as_ref()?;
            if anchor.page_id.as_deref() != Some(page_id) {
                return None;
            }
            let card = anchor.canvas_card.as_ref()?;
            let height = estimate_canvas_card_height(
                card,
                asset.markdown_copy.as_deref(),
                &link.reader_note,
            );
            Some(mathscape_ink_raster::UnderlayCard {
                x: card.x,
                y: card.y,
                width: card.width,
                height,
                collapsed: card.collapsed,
            })
        })
        .collect()
}

/// Returns lightweight pinned canvas cards for one Ink document (sent to authorized InkPad tablets).
pub(crate) fn pad_study_cards_for_document(
    store: &SqliteArtifactStore,
    document_id: &str,
) -> Vec<PadStudyCard> {
    let Ok(items) = store.list_study_assets_for_host(StudyAssetHostKind::InkNote, document_id)
    else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|StudyAssetWithLink { asset, link }| {
            let anchor = link.host_anchor.as_ref()?;
            let page_id = anchor.page_id.as_ref()?.clone();
            let canvas_card = anchor.canvas_card.clone()?;
            Some(PadStudyCard {
                link_id: link.link_id,
                asset_id: asset.asset_id,
                kind: asset.kind,
                title: asset.title,
                summary: asset.summary,
                author_attribution: asset.author_attribution,
                epistemic_role: asset.epistemic_role,
                markdown_copy: asset.markdown_copy,
                reader_note: link.reader_note,
                page_id,
                canvas_card,
            })
        })
        .collect()
}

fn open_store(root: &Path) -> Result<SqliteArtifactStore, String> {
    SqliteArtifactStore::open(&root.join("mathscape.sqlite3")).map_err(|e| e.to_string())
}

async fn root_for(
    investigation_id: Option<String>,
    desktop: &DesktopState,
    sandbox: &SandboxState,
) -> Result<PathBuf, String> {
    match investigation_id {
        Some(investigation) if !investigation.trim().is_empty() => {
            workspace_for(desktop, sandbox, &investigation).await
        }
        _ => Ok(desktop.service().workspace_root().to_path_buf()),
    }
}

pub(crate) fn sha256_hex(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn locate_utf8_byte_range(haystack: &str, needle: &str) -> Option<(u64, u64)> {
    let trimmed = needle.trim();
    if trimmed.is_empty() {
        return None;
    }
    let first = haystack.find(trimmed)?;
    let end = first + trimmed.len();
    // Only record an automatic span when unambiguous; ambiguous duplicates leave range unset.
    if haystack[end..].contains(trimmed) {
        return None;
    }
    Some((first as u64, end as u64))
}

fn validate_targets_for_write(
    store: &SqliteArtifactStore,
    targets: &[StudyAssetAttachTarget],
) -> Result<(), String> {
    for target in targets {
        if target.host_kind == StudyAssetHostKind::InkNote {
            let note = store
                .ink_note(&target.host_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("目标手稿不存在：{}", target.host_id))?;
            if note.lifecycle == InkLifecycle::Trashed {
                return Err("回收站中的手稿不可写入摘录，请先恢复手稿。".to_owned());
            }
        }
    }
    Ok(())
}

fn enrich_dialogue_source(
    home: &SandboxHome,
    src: &mut StudyAssetDialogueSource,
    markdown_copy: Option<&str>,
) {
    let Ok(entries) = home.read_transcript(&src.session_id) else {
        return;
    };
    let Some(entry) = entries.iter().rev().find(|item| {
        item.round_id.as_deref() == Some(src.round_id.as_str())
            && item.role == TranscriptRole::Agent
            && (src.thread_id.trim().is_empty() || item.thread() == src.thread_id.trim())
    }) else {
        return;
    };
    if src.thread_id.trim().is_empty() {
        src.thread_id = entry.thread().to_owned();
    }
    src.content_hash = Some(sha256_hex(&entry.text));
    if let (Some(start), Some(end)) = (src.byte_start, src.byte_end) {
        let s = start as usize;
        let e = end as usize;
        if e <= entry.text.len()
            && s <= e
            && entry.text.is_char_boundary(s)
            && entry.text.is_char_boundary(e)
        {
            return;
        }
    }
    if let Some(copy) = markdown_copy
        && let Some((start, end)) = locate_utf8_byte_range(&entry.text, copy)
    {
        src.byte_start = Some(start);
        src.byte_end = Some(end);
    }
}

fn resolve_source_status(
    root: &Path,
    home: &SandboxHome,
    asset: &StudyAssetRecord,
) -> StudyAssetSourceStatus {
    match asset.kind {
        StudyAssetKind::DialogueExcerpt => {
            let Some(src) = asset.dialogue_source.as_ref() else {
                return StudyAssetSourceStatus::Missing;
            };
            let Ok(entries) = home.read_transcript(&src.session_id) else {
                return StudyAssetSourceStatus::Missing;
            };
            let Some(entry) = entries.iter().rev().find(|item| {
                item.round_id.as_deref() == Some(src.round_id.as_str())
                    && item.role == TranscriptRole::Agent
                    && (src.thread_id.trim().is_empty() || item.thread() == src.thread_id.trim())
            }) else {
                return StudyAssetSourceStatus::Missing;
            };
            if let Some(expected_hash) = src.content_hash.as_deref()
                && sha256_hex(&entry.text) != expected_hash
            {
                return StudyAssetSourceStatus::Changed;
            }
            if let (Some(start), Some(end)) = (src.byte_start, src.byte_end) {
                let s = start as usize;
                let e = end as usize;
                if e > entry.text.len()
                    || s > e
                    || !entry.text.is_char_boundary(s)
                    || !entry.text.is_char_boundary(e)
                {
                    return StudyAssetSourceStatus::Changed;
                }
            }
            StudyAssetSourceStatus::Available
        }
        StudyAssetKind::Sketch => {
            let Some(id) = asset.external_ref_id.as_deref() else {
                return StudyAssetSourceStatus::Missing;
            };
            if MathSketchStore::for_workspace(root).load(id).is_ok() {
                StudyAssetSourceStatus::Available
            } else {
                StudyAssetSourceStatus::Missing
            }
        }
        StudyAssetKind::MathScene => {
            let Some(id) = asset.external_ref_id.as_deref() else {
                return StudyAssetSourceStatus::Missing;
            };
            if MathSceneStore::for_workspace(root).load(id).is_ok() {
                StudyAssetSourceStatus::Available
            } else {
                StudyAssetSourceStatus::Missing
            }
        }
    }
}

fn resolve_ink_anchor_status(
    store: &SqliteArtifactStore,
    document_id: &str,
    anchor: Option<&StudyAssetHostAnchor>,
) -> (StudyAssetInkAnchorStatus, Option<usize>) {
    let Some(anchor) = anchor else {
        return (StudyAssetInkAnchorStatus::None, None);
    };
    let Some(page_id) = anchor.page_id.as_deref() else {
        return (StudyAssetInkAnchorStatus::None, None);
    };
    let Ok(Some(stored)) = store.open_ink_document(document_id) else {
        return (StudyAssetInkAnchorStatus::PageMissing, None);
    };
    let Some(page_index) = stored.document.pages.iter().position(|p| p.id == page_id) else {
        return (StudyAssetInkAnchorStatus::PageMissing, None);
    };
    if anchor.stroke_ids.is_empty() {
        return (StudyAssetInkAnchorStatus::PageOnly, Some(page_index));
    }
    let visible = stored
        .document
        .project_visible_strokes()
        .unwrap_or_default();
    let visible_on_page: BTreeSet<&str> = visible
        .iter()
        .filter(|s| s.page_id == page_id)
        .map(|s| s.id.as_str())
        .collect();
    let all_present = anchor
        .stroke_ids
        .iter()
        .all(|id| visible_on_page.contains(id.as_str()));
    if all_present {
        (StudyAssetInkAnchorStatus::SelectionActive, Some(page_index))
    } else {
        (StudyAssetInkAnchorStatus::SelectionErased, Some(page_index))
    }
}

pub fn create_or_attach_in(
    root: &Path,
    home: &SandboxHome,
    mut request: CreateStudyAssetRequest,
) -> Result<StudyAssetMutationReceipt, String> {
    let mut store = open_store(root)?;
    validate_targets_for_write(&store, &request.targets)?;

    match request.kind {
        StudyAssetKind::DialogueExcerpt => {
            if let Some(src) = request.dialogue_source.as_mut() {
                enrich_dialogue_source(home, src, request.markdown_copy.as_deref());
            }
        }
        StudyAssetKind::Sketch => {
            let sketch_id = request
                .external_ref_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "缺少交互图解 ID（sketch_id）".to_owned())?;
            let stored = MathSketchStore::for_workspace(root)
                .load(sketch_id)
                .map_err(|e| format!("未找到交互图解 {sketch_id}：{e}"))?;
            if request.title.trim().is_empty() {
                request.title = stored.spec.title.clone();
            }
            if request.summary.trim().is_empty() {
                request.summary = stored.spec.summary.clone();
            }
        }
        StudyAssetKind::MathScene => {
            let scene_id = request
                .external_ref_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "缺少交互场景 ID（scene_id）".to_owned())?;
            let stored = MathSceneStore::for_workspace(root)
                .load(scene_id)
                .map_err(|e| format!("未找到交互场景 {scene_id}：{e}"))?;
            if request.title.trim().is_empty() {
                request.title = stored.spec.title.clone();
            }
            if request.summary.trim().is_empty() {
                request.summary = stored
                    .spec
                    .subtitle
                    .clone()
                    .unwrap_or_else(|| stored.spec.title.clone());
            }
        }
    }

    store
        .create_and_attach_study_asset(&request)
        .map_err(|e| e.to_string())
}

pub fn attach_in(
    root: &Path,
    home: &SandboxHome,
    request: AttachStudyAssetCommandRequest,
) -> Result<StudyAssetMutationReceipt, String> {
    if let Some(asset_id) = request
        .asset_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let mut store = open_store(root)?;
        validate_targets_for_write(&store, std::slice::from_ref(&request.target))?;
        return store
            .attach_existing_study_asset(&AttachExistingStudyAssetRequest {
                request_id: request.request_id,
                asset_id: asset_id.to_owned(),
                target: request.target,
            })
            .map_err(|e| e.to_string());
    }

    let kind = request
        .kind
        .ok_or_else(|| "缺少 asset_id 或动画类型".to_owned())?;
    if kind == StudyAssetKind::DialogueExcerpt {
        return Err("挂载已有文字摘录需要提供 asset_id".to_owned());
    }
    create_or_attach_in(
        root,
        home,
        CreateStudyAssetRequest {
            request_id: request.request_id,
            kind,
            title: String::new(),
            summary: String::new(),
            author_attribution: "小π".to_owned(),
            markdown_copy: None,
            external_ref_id: request.external_ref_id,
            dialogue_source: None,
            targets: vec![request.target],
        },
    )
}

pub fn list_host_in(
    root: &Path,
    home: &SandboxHome,
    host_kind: StudyAssetHostKind,
    host_id: &str,
) -> Result<Vec<ResolvedStudyAssetLink>, String> {
    let store = open_store(root)?;
    let items = store
        .list_study_assets_for_host(host_kind, host_id)
        .map_err(|e| e.to_string())?;
    let all_counts: HashMap<String, u64> = store
        .list_active_study_assets(None, None)
        .unwrap_or_default()
        .into_iter()
        .map(|entry| (entry.asset.asset_id, entry.active_link_count))
        .collect();

    let mut out = Vec::with_capacity(items.len());
    for StudyAssetWithLink { asset, link } in items {
        let source_status = resolve_source_status(root, home, &asset);
        let (ink_anchor_status, ink_page_index) = if host_kind == StudyAssetHostKind::InkNote {
            resolve_ink_anchor_status(&store, host_id, link.host_anchor.as_ref())
        } else {
            (StudyAssetInkAnchorStatus::None, None)
        };
        let total = all_counts.get(&asset.asset_id).copied().unwrap_or(1);
        out.push(ResolvedStudyAssetLink {
            asset,
            link,
            source_status,
            ink_anchor_status,
            ink_page_index,
            other_active_link_count: total.saturating_sub(1),
        });
    }
    Ok(out)
}

pub fn list_library_in(
    root: &Path,
    home: &SandboxHome,
    query: Option<&str>,
    kind_filter: Option<StudyAssetKind>,
) -> Result<Vec<StudyAssetLibraryItem>, String> {
    let store = open_store(root)?;
    let promoted = store
        .list_active_study_assets(query, kind_filter)
        .map_err(|e| e.to_string())?;

    let mut seen_external: HashSet<(StudyAssetKind, String)> = HashSet::new();
    let mut items = Vec::new();
    for entry in promoted {
        if let Some(ext) = entry.asset.external_ref_id.as_ref() {
            seen_external.insert((entry.asset.kind, ext.clone()));
        }
        let source_status = resolve_source_status(root, home, &entry.asset);
        let created_at_label = entry.asset.created_at.to_string();
        items.push(StudyAssetLibraryItem {
            asset_id: Some(entry.asset.asset_id.clone()),
            kind: entry.asset.kind,
            title: entry.asset.title,
            summary: entry.asset.summary,
            author_attribution: entry.asset.author_attribution,
            epistemic_role: entry.asset.epistemic_role,
            markdown_copy: entry.asset.markdown_copy,
            external_ref_id: entry.asset.external_ref_id,
            dialogue_source: entry.asset.dialogue_source,
            source_status,
            promoted: true,
            active_link_count: entry.active_link_count,
            created_at_label,
        });
    }

    let needle = query
        .map(|q| q.trim().to_lowercase())
        .filter(|q| !q.is_empty());

    // Surface workspace sketches that haven't been promoted to study_assets yet.
    if (kind_filter.is_none() || kind_filter == Some(StudyAssetKind::Sketch))
        && let Ok(sketches) = MathSketchStore::for_workspace(root).list_all()
    {
        for sketch in sketches {
            if seen_external.contains(&(StudyAssetKind::Sketch, sketch.sketch_id.clone())) {
                continue;
            }
            if let Some(ref q) = needle {
                let hay = format!(
                    "{} {} {}",
                    sketch.spec.title.to_lowercase(),
                    sketch.spec.summary.to_lowercase(),
                    sketch.sketch_id.to_lowercase()
                );
                if !hay.contains(q.as_str()) {
                    continue;
                }
            }
            items.push(StudyAssetLibraryItem {
                asset_id: None,
                kind: StudyAssetKind::Sketch,
                title: sketch.spec.title,
                summary: sketch.spec.summary,
                author_attribution: "小π".to_owned(),
                epistemic_role: EPISTEMIC_ROLE_PI_SCAFFOLD.to_owned(),
                markdown_copy: None,
                external_ref_id: Some(sketch.sketch_id),
                dialogue_source: None,
                source_status: StudyAssetSourceStatus::Available,
                promoted: false,
                active_link_count: 0,
                created_at_label: sketch.created_at,
            });
        }
    }

    // Surface workspace math scenes that haven't been promoted yet.
    if (kind_filter.is_none() || kind_filter == Some(StudyAssetKind::MathScene))
        && let Ok(scenes) = MathSceneStore::for_workspace(root).list_all()
    {
        for scene in scenes {
            if seen_external.contains(&(StudyAssetKind::MathScene, scene.scene_id.clone())) {
                continue;
            }
            let summary = scene
                .spec
                .subtitle
                .clone()
                .unwrap_or_else(|| scene.spec.title.clone());
            if let Some(ref q) = needle {
                let hay = format!(
                    "{} {} {}",
                    scene.spec.title.to_lowercase(),
                    summary.to_lowercase(),
                    scene.scene_id.to_lowercase()
                );
                if !hay.contains(q.as_str()) {
                    continue;
                }
            }
            items.push(StudyAssetLibraryItem {
                asset_id: None,
                kind: StudyAssetKind::MathScene,
                title: scene.spec.title,
                summary,
                author_attribution: "小π".to_owned(),
                epistemic_role: EPISTEMIC_ROLE_PI_SCAFFOLD.to_owned(),
                markdown_copy: None,
                external_ref_id: Some(scene.scene_id),
                dialogue_source: None,
                source_status: StudyAssetSourceStatus::Available,
                promoted: false,
                active_link_count: 0,
                created_at_label: scene.created_at,
            });
        }
    }

    Ok(items)
}

fn truncate_clean(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .map(|ch| {
            if ch.is_control() && ch != '\n' {
                ' '
            } else {
                ch
            }
        })
        .collect::<String>()
        .trim()
        .chars()
        .take(max_chars)
        .collect()
}

/// Compact read-only JSON payload of study assets attached to one Ink note,
/// safe to embed into `<mathscape_turn_context>` for both `PiInkTurn` and
/// dialogue rounds referencing that hand-written note.
pub(crate) fn collect_ink_study_assets_json(
    store: &SqliteArtifactStore,
    document_id: &str,
) -> Vec<Value> {
    let Ok(items) = store.list_study_assets_for_host(StudyAssetHostKind::InkNote, document_id)
    else {
        return Vec::new();
    };
    items
        .into_iter()
        .take(MAX_CONTEXT_ASSETS_PER_DOC)
        .map(|StudyAssetWithLink { asset, link }| {
            let mut obj = serde_json::Map::new();
            obj.insert("asset_id".into(), json!(asset.asset_id));
            obj.insert("kind".into(), json!(asset.kind.as_str()));
            obj.insert("origin".into(), json!(EPISTEMIC_ROLE_PI_SCAFFOLD));
            obj.insert("author".into(), json!(asset.author_attribution));
            obj.insert("title".into(), json!(truncate_clean(&asset.title, 120)));
            if !link.reader_note.trim().is_empty() {
                obj.insert(
                    "reader_note".into(),
                    json!(truncate_clean(&link.reader_note, MAX_CONTEXT_NOTE_CHARS)),
                );
            }
            if let Some(page_id) = link.host_anchor.as_ref().and_then(|a| a.page_id.as_ref()) {
                obj.insert("page_id".into(), json!(page_id));
            }
            if let Some(card) = link
                .host_anchor
                .as_ref()
                .and_then(|a| a.canvas_card.as_ref())
            {
                let height = estimate_canvas_card_height(
                    card,
                    asset.markdown_copy.as_deref(),
                    &link.reader_note,
                );
                obj.insert(
                    "canvas_card".into(),
                    json!({
                        "x": card.x,
                        "y": card.y,
                        "width": card.width,
                        "height": height,
                        "collapsed": card.collapsed,
                    }),
                );
            }
            if let Some(md) = asset.markdown_copy.as_deref() {
                obj.insert(
                    "excerpt_preview".into(),
                    json!(truncate_clean(md, MAX_CONTEXT_EXCERPT_CHARS)),
                );
            }
            if let Some(ext) = asset.external_ref_id.as_deref() {
                match asset.kind {
                    StudyAssetKind::Sketch => {
                        obj.insert("sketch_id".into(), json!(ext));
                    }
                    StudyAssetKind::MathScene => {
                        obj.insert("scene_id".into(), json!(ext));
                    }
                    StudyAssetKind::DialogueExcerpt => {}
                }
            }
            if let Some(src) = asset.dialogue_source.as_ref() {
                obj.insert("source_session_id".into(), json!(src.session_id));
                obj.insert("source_thread_id".into(), json!(src.thread_id));
                obj.insert("source_round_id".into(), json!(src.round_id));
            }
            Value::Object(obj)
        })
        .collect()
}

/// Builds a bounded `mathscape.ink_study_assets` context note whenever a
/// dialogue message or focused inquiry references one or more Ink notes that
/// carry attached Xiao-Pi study assets.
pub(crate) fn ink_study_assets_context_note(
    store: &SqliteArtifactStore,
    referenced_document_ids: &[String],
) -> Option<ContextNote> {
    if referenced_document_ids.is_empty() {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut docs_payload = Vec::new();
    for doc_id in referenced_document_ids {
        if docs_payload.len() >= MAX_CONTEXT_DOCS {
            break;
        }
        if !seen.insert(doc_id.as_str()) {
            continue;
        }
        let assets = collect_ink_study_assets_json(store, doc_id);
        if assets.is_empty() {
            continue;
        }
        let title = store
            .ink_note(doc_id)
            .ok()
            .flatten()
            .map(|n| truncate_clean(&n.title, 120))
            .unwrap_or_else(|| doc_id.clone());
        docs_payload.push(json!({
            "document_id": doc_id,
            "document_title": title,
            "study_assets": assets,
        }));
    }
    if docs_payload.is_empty() {
        return None;
    }
    let body = serde_json::to_string_pretty(&json!({
        "epistemic_guard": "以下条目为手稿上挂载的小π历史直观解释与图解支架（pi_scaffold）及用户个人注记，仅供衔接上下文参考；它们不是教材原文或形式化证明，不可当作正式证据，也不替代用户本人的演绎回执。若含 sketch_id / scene_id 可按需调用 sketch.get / scene.get 查看细节。",
        "ink_notes": docs_payload,
    }))
    .unwrap_or_default()
    .replace('<', "\\u003c")
    .replace('>', "\\u003e");
    Some(ContextNote {
        key: "mathscape.ink_study_assets".to_owned(),
        text: body,
    })
}

#[tauri::command]
pub async fn create_or_attach_study_asset(
    request: CreateStudyAssetRequest,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<StudyAssetMutationReceipt, String> {
    let is_mother = investigation_id
        .as_deref()
        .is_none_or(|id| id.trim().is_empty());
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    let home = sandbox.home();
    let receipt = blocking(move || {
        let guard = home
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        create_or_attach_in(&root, &guard, request)
    })
    .await?;
    if is_mother {
        for link in &receipt.links {
            if link.host_kind == StudyAssetHostKind::InkNote {
                desktop.service().ink_study_cards_changed(&link.host_id);
            }
        }
    }
    Ok(receipt)
}

#[tauri::command]
pub async fn attach_study_asset(
    request: AttachStudyAssetCommandRequest,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<StudyAssetMutationReceipt, String> {
    let is_mother = investigation_id
        .as_deref()
        .is_none_or(|id| id.trim().is_empty());
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    let home = sandbox.home();
    let receipt = blocking(move || {
        let guard = home
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        attach_in(&root, &guard, request)
    })
    .await?;
    if is_mother {
        for link in &receipt.links {
            if link.host_kind == StudyAssetHostKind::InkNote {
                desktop.service().ink_study_cards_changed(&link.host_id);
            }
        }
    }
    Ok(receipt)
}

#[tauri::command]
pub async fn update_study_asset_link(
    request: UpdateStudyAssetLinkRequest,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<StudyAssetWithLink, String> {
    let is_mother = investigation_id
        .as_deref()
        .is_none_or(|id| id.trim().is_empty());
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    let updated = blocking(move || {
        open_store(&root)?
            .update_study_asset_link(&request)
            .map_err(|e| e.to_string())
    })
    .await?;
    if is_mother && updated.link.host_kind == StudyAssetHostKind::InkNote {
        desktop
            .service()
            .ink_study_cards_changed(&updated.link.host_id);
    }
    Ok(updated)
}

#[tauri::command]
pub async fn set_study_asset_canvas_card(
    request: SetStudyAssetCanvasCardRequest,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<StudyAssetWithLink, String> {
    let is_mother = investigation_id
        .as_deref()
        .is_none_or(|id| id.trim().is_empty());
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    let updated = blocking(move || {
        open_store(&root)?
            .set_study_asset_canvas_card(&request)
            .map_err(|e| e.to_string())
    })
    .await?;
    if is_mother && updated.link.host_kind == StudyAssetHostKind::InkNote {
        desktop
            .service()
            .ink_study_cards_changed(&updated.link.host_id);
    }
    Ok(updated)
}

#[tauri::command]
pub async fn unlink_study_asset(
    request_id: String,
    link_id: String,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<StudyAssetUnlinkReceipt, String> {
    let is_mother = investigation_id
        .as_deref()
        .is_none_or(|id| id.trim().is_empty());
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    let receipt = blocking(move || {
        open_store(&root)?
            .unlink_study_asset(&request_id, &link_id)
            .map_err(|e| e.to_string())
    })
    .await?;
    if is_mother {
        desktop.service().ink_study_cards_broadcast_all();
    }
    Ok(receipt)
}

#[tauri::command]
pub async fn delete_study_asset(
    request_id: String,
    asset_id: String,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<StudyAssetDeleteReceipt, String> {
    let is_mother = investigation_id
        .as_deref()
        .is_none_or(|id| id.trim().is_empty());
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    let receipt = blocking(move || {
        open_store(&root)?
            .delete_study_asset(&request_id, &asset_id)
            .map_err(|e| e.to_string())
    })
    .await?;
    if is_mother {
        desktop.service().ink_study_cards_broadcast_all();
    }
    Ok(receipt)
}

#[tauri::command]
pub async fn list_host_study_assets(
    host_kind: StudyAssetHostKind,
    host_id: String,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<Vec<ResolvedStudyAssetLink>, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    let home = sandbox.home();
    blocking(move || {
        let guard = home
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        list_host_in(&root, &guard, host_kind, &host_id)
    })
    .await
}

#[tauri::command]
pub async fn list_study_asset_library(
    query: Option<String>,
    kind_filter: Option<StudyAssetKind>,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<Vec<StudyAssetLibraryItem>, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    let home = sandbox.home();
    blocking(move || {
        let guard = home
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        list_library_in(&root, &guard, query.as_deref(), kind_filter)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use mathscape_domain::{InkLabDocument, InkLabOperation};
    use mathscape_scene::{parse_and_validate_scene, parse_and_validate_sketch};

    fn temp_workspace(label: &str) -> (PathBuf, SandboxHome) {
        let dir = std::env::temp_dir().join(format!(
            "mathscape-desktop-study-assets-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let _store = SqliteArtifactStore::prepare(&dir.join("mathscape.sqlite3")).unwrap();
        let home = SandboxHome::open(dir.join("sandbox")).unwrap();
        (dir, home)
    }

    fn seed_ink_note(root: &Path, doc_id: &str, page_id: &str, stroke_id: &str) -> InkLabDocument {
        let mut store = open_store(root).unwrap();
        let doc: InkLabDocument = serde_json::from_value(json!({
            "version": "mathscape-ink-lab-1",
            "document_id": doc_id,
            "title": "正交分解演算稿",
            "created_at": "2026-12-27T00:00:00Z",
            "exported_at": "2026-12-27T00:00:00Z",
            "pages": [{ "id": page_id, "width": 800.0, "height": 1100.0 }],
            "capture_segments": [{
                "id": "seg-1",
                "started_at": "2026-12-27T00:00:00Z",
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
        let session_id = format!("sess-{doc_id}");
        store
            .create_ink_document(
                &doc,
                &session_id,
                "desktop-local",
                &json!({"source": "desktop"}),
            )
            .unwrap();
        let stroke_op: InkLabOperation = serde_json::from_value(json!({
            "seq": 1,
            "command_id": "cmd-stroke-1",
            "kind": "stroke",
            "stroke": {
                "id": stroke_id,
                "page_id": page_id,
                "capture_segment_id": "seg-1",
                "pointer_type": "pen",
                "status": "completed",
                "brush": {
                    "renderer": "perfect-freehand@1.2.3",
                    "color": "#222222",
                    "width": 2.0,
                    "smoothing": 0.5,
                    "streamline": 0.5,
                    "thinning": 0.5,
                    "simulate_pressure": false
                },
                "points": [
                    { "x": 10.0, "y": 20.0, "t_us": 0, "pressure": 0.5, "tilt_x_deg": null, "tilt_y_deg": null, "buttons": 1 },
                    { "x": 40.0, "y": 35.0, "t_us": 1000, "pressure": 0.5, "tilt_x_deg": null, "tilt_y_deg": null, "buttons": 1 }
                ]
            }
        }))
        .unwrap();
        store
            .append_ink_operation(
                "req-stroke-1",
                doc_id,
                &session_id,
                1,
                0,
                &doc.metadata(),
                &stroke_op,
            )
            .unwrap();
        doc
    }

    #[test]
    fn ink_selection_degrades_to_erased_and_copy_remains_readable_when_source_missing() {
        let (root, home) = temp_workspace("degrade");
        let doc = seed_ink_note(&root, "ink-ortho", "page-1", "stroke-a");

        let receipt = create_or_attach_in(
            &root,
            &home,
            CreateStudyAssetRequest {
                request_id: "req-1".into(),
                kind: StudyAssetKind::DialogueExcerpt,
                title: "残差正交性".into(),
                summary: String::new(),
                author_attribution: "小π".into(),
                markdown_copy: Some("对任意 $u \\in U$ 有 $\\langle v-p, u \\rangle = 0$。".into()),
                external_ref_id: None,
                dialogue_source: Some(StudyAssetDialogueSource {
                    session_id: "deleted-session".into(),
                    thread_id: "t-1".into(),
                    round_id: "r-1".into(),
                    speaker: "agent".into(),
                    content_hash: Some("abc".into()),
                    byte_start: Some(0),
                    byte_end: Some(20),
                }),
                targets: vec![StudyAssetAttachTarget {
                    host_kind: StudyAssetHostKind::InkNote,
                    host_id: "ink-ortho".into(),
                    reader_note: "注意内积对称性".into(),
                    host_anchor: Some(StudyAssetHostAnchor {
                        page_id: Some("page-1".into()),
                        captured_head_seq: Some(1),
                        stroke_ids: vec!["stroke-a".into()],
                        bbox: None,
                        canvas_card: None,
                        object_revision: None,
                    }),
                }],
            },
        )
        .unwrap();
        assert_eq!(receipt.links.len(), 1);

        let before = list_host_in(&root, &home, StudyAssetHostKind::InkNote, "ink-ortho").unwrap();
        assert_eq!(before.len(), 1);
        assert_eq!(before[0].source_status, StudyAssetSourceStatus::Missing);
        assert_eq!(
            before[0].ink_anchor_status,
            StudyAssetInkAnchorStatus::SelectionActive
        );
        assert_eq!(before[0].ink_page_index, Some(0));
        assert!(
            before[0]
                .asset
                .markdown_copy
                .as_deref()
                .unwrap()
                .contains("\\langle v-p, u \\rangle = 0")
        );

        // Erase the anchored stroke: page-level link and copy must remain, status becomes SelectionErased.
        let mut store = open_store(&root).unwrap();
        let erase_op: InkLabOperation = serde_json::from_value(json!({
            "seq": 2,
            "command_id": "cmd-erase-1",
            "kind": "erase",
            "stroke_ids": ["stroke-a"]
        }))
        .unwrap();
        store
            .append_ink_operation(
                "req-erase-1",
                "ink-ortho",
                "sess-ink-ortho",
                1,
                1,
                &doc.metadata(),
                &erase_op,
            )
            .unwrap();
        drop(store);

        let after = list_host_in(&root, &home, StudyAssetHostKind::InkNote, "ink-ortho").unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(
            after[0].ink_anchor_status,
            StudyAssetInkAnchorStatus::SelectionErased
        );
        assert_eq!(after[0].link.reader_note, "注意内积对称性");

        // Context note for Pi includes the attached asset with explicit pi_scaffold guard.
        let store = open_store(&root).unwrap();
        let note = ink_study_assets_context_note(&store, &["ink-ortho".to_owned()]).unwrap();
        assert_eq!(note.key, "mathscape.ink_study_assets");
        assert!(note.text.contains("pi_scaffold"));
        assert!(note.text.contains("残差正交性"));
        assert!(note.text.contains("注意内积对称性"));
    }

    #[test]
    fn library_merges_promoted_excerpts_and_unpromoted_workspace_sketches_and_scenes() {
        let (root, home) = temp_workspace("library");
        let sketch_out = parse_and_validate_sketch(
            json!({
                "title": "残差流二部图",
                "summary": "双层激活示意",
                "html": "<div class=\"ms-card\">sketch</div>",
                "epistemic_status": "illustration",
                "caveats": ["示意图，非证明"]
            }),
            None,
        );
        let sketch = MathSketchStore::for_workspace(&root)
            .store_validated(
                sketch_out.spec.unwrap(),
                sketch_out.diagnostics,
                sketch_out.sage_receipt_provenance,
            )
            .unwrap();

        let scene_out = parse_and_validate_scene(
            json!({
                "ir_version": "math_scene_ir v0",
                "kind": "matrix_stepper",
                "title": "正交投影步进",
                "subtitle": "3D 投影演进",
                "epistemic_status": "illustration",
                "caveats": ["示意动画，非证明"],
                "matrices": [{
                    "id": "P",
                    "label": "P",
                    "role": "input",
                    "rows": [[{ "latex": "1" }, { "latex": "0" }], [{ "latex": "0" }, { "latex": "0" }]]
                }],
                "steps": [{
                    "id": "s1",
                    "title": "步骤 1",
                    "caption": "投影",
                    "visible_matrices": ["P"]
                }]
            }),
            None,
        );
        let scene = MathSceneStore::for_workspace(&root)
            .store_validated(
                scene_out.spec.unwrap(),
                scene_out.diagnostics,
                scene_out.sage_receipt_provenance,
            )
            .unwrap();

        let library = list_library_in(&root, &home, None, None).unwrap();
        assert_eq!(library.len(), 2);
        assert!(library.iter().all(|item| !item.promoted));

        // Attaching an unpromoted sketch directly promotes and links it in one idempotent call.
        let attached = attach_in(
            &root,
            &home,
            AttachStudyAssetCommandRequest {
                request_id: "req-attach-sketch".into(),
                asset_id: None,
                kind: Some(StudyAssetKind::Sketch),
                external_ref_id: Some(sketch.sketch_id.clone()),
                target: StudyAssetAttachTarget {
                    host_kind: StudyAssetHostKind::MapObject,
                    host_id: "mathscape:concept/residual".into(),
                    reader_note: "概念卡片旁回放".into(),
                    host_anchor: None,
                },
            },
        )
        .unwrap();
        assert!(attached.created_asset);
        assert_eq!(
            attached.asset.external_ref_id.as_deref(),
            Some(sketch.sketch_id.as_str())
        );

        let library_after = list_library_in(&root, &home, None, None).unwrap();
        assert_eq!(library_after.len(), 2);
        let promoted_sketch = library_after
            .iter()
            .find(|i| i.external_ref_id.as_deref() == Some(sketch.sketch_id.as_str()))
            .unwrap();
        assert!(promoted_sketch.promoted);
        assert_eq!(promoted_sketch.active_link_count, 1);

        let unpromoted_scene = library_after
            .iter()
            .find(|i| i.external_ref_id.as_deref() == Some(scene.scene_id.as_str()))
            .unwrap();
        assert!(!unpromoted_scene.promoted);
    }
}
