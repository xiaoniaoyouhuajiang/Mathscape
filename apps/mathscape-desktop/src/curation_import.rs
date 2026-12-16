//! The curation shelf (docs/proposals/inquiry-curation-v0.1.md §4,
//! docs/proposals/inquiry-curation-v0.2.md §2–§3).
//!
//! When a curation round ends, every item of its list is fetched from its
//! original path or URL and kept under `<workspace>/shelf/` using semantic
//! relative paths grouped by inquiry, together with a deterministically
//! rendered `INDEX.md` dossier. Shelf files are not source material: they do
//! not appear on the map, can be read directly inside the app's read-only
//! Reader, and can be explicitly registered as immutable source material by
//! the user (with full web-page image backfill for web URLs).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use futures::StreamExt;
use mathscape_store_sqlite::{
    CurationItem, CurationItemKind, CurationItemState, CurationMedia, CurationOrigin,
    CurationRequest, CurationState, MaterialOrigin, MountedRootStatus, NewCurationItem,
    NewCurationRequest, ShelvedFile, SqliteArtifactStore, curation_media_for_path,
    text_fence_language,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, State};

use crate::sandbox::SandboxState;
use crate::sandbox_dialogue::{DialogueUpdate, Sink, tauri_sink};
use crate::web_snapshot::{ShelfFetch, WebImportOptions, fetch_for_shelf};
use crate::{DesktopService, DesktopState};

/// Workspace-relative directory of the shelf.
pub(crate) const SHELF_DIR: &str = "shelf";
const SHELVE_CONCURRENCY: usize = 3;
const DEFAULT_MAX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_TEXT_PREVIEW_BYTES: usize = 512 * 1024;
const MAX_PDF_PREVIEW_BYTES: usize = 24 * 1024 * 1024;
const MAX_MOUNT_DIR_ENTRIES: usize = 200;
const MAX_FREEZE_BATCH: usize = 30;
const MAX_FREEZE_FILE_BYTES: u64 = 16 * 1024 * 1024;

fn now() -> String {
    mathscape_sandbox::now_rfc3339()
}

fn canonical_within(path: &str, roots: &[String]) -> Option<(PathBuf, PathBuf)> {
    let path = std::fs::canonicalize(path).ok()?;
    for root in roots {
        if let Ok(canon_root) = std::fs::canonicalize(root)
            && path.starts_with(&canon_root)
        {
            return Some((path, canon_root));
        }
    }
    None
}

/// A single path segment safe on every file system, keeping the extension readable.
fn safe_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(['.', '_']).to_owned();
    let mut name = if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        "item".to_owned()
    } else {
        trimmed
    };
    if name.chars().count() > 64 {
        let ext = Path::new(&name)
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| e.chars().count() <= 12)
            .map(|e| format!(".{e}"))
            .unwrap_or_default();
        name = name
            .chars()
            .take(64 - ext.chars().count())
            .collect::<String>()
            + &ext;
    }
    name
}

fn short_id_tail(id: &str, len: usize) -> String {
    let alnum: String = id.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if alnum.len() > len {
        alnum[alnum.len() - len..].to_owned()
    } else if !alnum.is_empty() {
        alnum
    } else {
        "misc".to_owned()
    }
}

/// Workspace-relative folder grouping files for one inquiry (or standalone request).
pub(crate) fn shelf_scope_dir(request: &CurationRequest) -> String {
    match request.inquiry_id.as_deref() {
        Some(inquiry_id) => format!("{SHELF_DIR}/inq-{}", short_id_tail(inquiry_id, 8)),
        None => format!(
            "{SHELF_DIR}/general/{}",
            short_id_tail(&request.request_id, 8)
        ),
    }
}

/// Last path segment (or host) of a URL.
fn url_name(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let path = path.trim_end_matches('/');
    path.rsplit('/')
        .next()
        .filter(|segment| !segment.is_empty() && !segment.contains(':'))
        .unwrap_or("page")
        .to_owned()
}

/// Extracts `(owner, repo, file_path_segments)` from GitHub blob or raw URLs.
fn github_repo_path(url: &str) -> Option<(String, String, Vec<String>)> {
    let clean = url.split(['?', '#']).next()?;
    let (owner, repo, tail) = if let Some(rest) = clean.strip_prefix("https://github.com/") {
        let mut parts = rest.splitn(5, '/');
        let (owner, repo, kind, _branch, tail) = (
            parts.next()?,
            parts.next()?,
            parts.next()?,
            parts.next()?,
            parts.next()?,
        );
        if kind != "blob" && kind != "raw" {
            return None;
        }
        (owner, repo, tail)
    } else {
        let rest = clean.strip_prefix("https://raw.githubusercontent.com/")?;
        let mut parts = rest.splitn(4, '/');
        let (owner, repo, _branch, tail) =
            (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        (owner, repo, tail)
    };
    if owner.is_empty() || repo.is_empty() || tail.is_empty() {
        return None;
    }
    let segments: Vec<String> = tail
        .split('/')
        .filter(|s| !s.is_empty())
        .map(safe_name)
        .collect();
    if segments.is_empty() {
        return None;
    }
    Some((safe_name(owner), safe_name(repo), segments))
}

fn ensure_extension(mut filename: String, desired_name: &str) -> String {
    if let Some(ext) = Path::new(desired_name).extension().and_then(|e| e.to_str()) {
        let suffix = format!(".{ext}");
        if !filename
            .to_ascii_lowercase()
            .ends_with(&suffix.to_ascii_lowercase())
        {
            filename.push_str(&suffix);
        }
    }
    filename
}

fn disambiguate_path(relative: &str, locator: &str) -> String {
    let hash = sha256_hex(locator.as_bytes());
    let tag = &hash[..6];
    let path = Path::new(relative);
    let parent = path.parent().and_then(|p| p.to_str()).unwrap_or("");
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("item");
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    if parent.is_empty() {
        format!("{stem}-{tag}{ext}")
    } else {
        format!("{parent}/{stem}-{tag}{ext}")
    }
}

/// Computes a semantic, collision-safe workspace-relative path under `shelf/`.
fn semantic_shelf_path(
    request: &CurationRequest,
    item: &CurationItem,
    resolved_name: &str,
    final_url: Option<&str>,
    local_match: Option<(&Path, &Path)>,
) -> String {
    let scope = shelf_scope_dir(request);
    match item.kind {
        CurationItemKind::File => {
            if let Some((path, root)) = local_match {
                let root_name = root
                    .file_name()
                    .map(|n| safe_name(&n.to_string_lossy()))
                    .unwrap_or_else(|| "dir".into());
                let rel_segments: Vec<String> = path
                    .strip_prefix(root)
                    .ok()
                    .map(|rel| {
                        rel.components()
                            .filter_map(|c| match c {
                                Component::Normal(s) => Some(safe_name(&s.to_string_lossy())),
                                _ => None,
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if !rel_segments.is_empty() {
                    return format!("{scope}/local/{root_name}/{}", rel_segments.join("/"));
                }
            }
            format!("{scope}/local/{}", safe_name(resolved_name))
        }
        CurationItemKind::Url => {
            let url = final_url.unwrap_or(&item.locator);
            if let Some((owner, repo, mut segments)) =
                github_repo_path(&item.locator).or_else(|| github_repo_path(url))
            {
                if let Some(last) = segments.last_mut() {
                    *last = ensure_extension(std::mem::take(last), resolved_name);
                }
                return format!("{scope}/github/{owner}/{repo}/{}", segments.join("/"));
            }
            if let Ok(parsed) = reqwest::Url::parse(url) {
                let host = parsed
                    .host_str()
                    .map(safe_name)
                    .unwrap_or_else(|| "web".into());
                let mut segments: Vec<String> = parsed
                    .path_segments()
                    .into_iter()
                    .flatten()
                    .filter(|s| !s.is_empty())
                    .map(safe_name)
                    .collect();
                if segments.is_empty() {
                    segments.push(safe_name(resolved_name));
                } else if let Some(last) = segments.last_mut() {
                    *last = ensure_extension(std::mem::take(last), resolved_name);
                }
                // Keep nesting reasonable while preserving meaningful tail segments.
                if segments.len() > 6 {
                    let tail = segments.split_off(segments.len() - 6);
                    segments = tail;
                }
                return format!("{scope}/web/{host}/{}", segments.join("/"));
            }
            format!("{scope}/web/{}", safe_name(resolved_name))
        }
    }
}

/// What a fetched non-HTML body is kept as, by content type then extension.
fn raw_media(content_type: Option<&str>, name: &str) -> Option<(CurationMedia, String)> {
    let mime = content_type
        .and_then(|value| value.split(';').next())
        .map(|value| value.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let by_name = curation_media_for_path(Path::new(name));
    if mime == "application/pdf" || by_name == Some(CurationMedia::Pdf) {
        let name = if name.to_ascii_lowercase().ends_with(".pdf") {
            name.to_owned()
        } else {
            format!("{name}.pdf")
        };
        return Some((CurationMedia::Pdf, name));
    }
    if mime == "text/markdown" || by_name == Some(CurationMedia::Markdown) {
        return Some((CurationMedia::Markdown, name.to_owned()));
    }
    if by_name == Some(CurationMedia::Text) {
        return Some((CurationMedia::Text, name.to_owned()));
    }
    let texty = mime.starts_with("text/")
        || matches!(
            mime.as_str(),
            "application/json"
                | "application/x-ndjson"
                | "application/xml"
                | "application/javascript"
                | "application/x-yaml"
                | "application/toml"
        );
    if texty {
        let ext = if mime.contains("json") { "json" } else { "txt" };
        return Some((CurationMedia::Text, format!("{name}.{ext}")));
    }
    None
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

struct PreparedShelfWrite {
    relative: String,
    bytes: Vec<u8>,
    media: CurationMedia,
    content_type: Option<String>,
    title: Option<String>,
}

/// Fetches and prepares one item for writing under `shelf/`.
async fn prepare_shelf_one(
    request: &CurationRequest,
    item: &CurationItem,
) -> Result<PreparedShelfWrite, String> {
    let max_bytes = request.max_file_bytes.unwrap_or(DEFAULT_MAX_BYTES);
    let (bytes, media, name, content_type, title, final_url, local_match) = match item.kind {
        CurationItemKind::File => {
            let (path, root) = canonical_within(&item.locator, &request.roots)
                .ok_or_else(|| format!("{} 已不在批准的目录内或不存在", item.locator))?;
            let size = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
            if size > max_bytes {
                return Err(format!("{} 超过单文件大小上限", item.locator));
            }
            let media = curation_media_for_path(&path)
                .ok_or_else(|| format!("{} 的类型不受支持", item.locator))?;
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "file".into());
            let bytes = tokio::fs::read(&path).await.map_err(|e| e.to_string())?;
            (bytes, media, name, None, None, None, Some((path, root)))
        }
        CurationItemKind::Url => {
            if !request.network {
                return Err("这次取材没有批准联网".into());
            }
            match fetch_for_shelf(&item.locator, max_bytes as usize)
                .await
                .map_err(|e| e.to_string())?
            {
                ShelfFetch::Page {
                    markdown,
                    title,
                    final_url,
                } => {
                    let heading = title.clone().unwrap_or_else(|| url_name(&final_url));
                    let body = format!("# {heading}\n\n> 来源：<{final_url}>\n\n{markdown}\n");
                    let mut name = url_name(&final_url);
                    if !name.to_ascii_lowercase().ends_with(".md") {
                        name.push_str(".md");
                    }
                    (
                        body.into_bytes(),
                        CurationMedia::Web,
                        name,
                        Some("text/markdown".to_owned()),
                        title,
                        Some(final_url),
                        None,
                    )
                }
                ShelfFetch::Raw {
                    bytes,
                    content_type,
                    final_url,
                } => {
                    let (media, name) = raw_media(content_type.as_deref(), &url_name(&final_url))
                        .ok_or_else(|| {
                        format!(
                            "{} 的类型（{}）不能放入取材区",
                            item.locator,
                            content_type.as_deref().unwrap_or("未声明")
                        )
                    })?;
                    (
                        bytes,
                        media,
                        name,
                        content_type,
                        None,
                        Some(final_url),
                        None,
                    )
                }
            }
        }
    };
    let relative = semantic_shelf_path(
        request,
        item,
        &name,
        final_url.as_deref(),
        local_match
            .as_ref()
            .map(|(p, r)| (p.as_path(), r.as_path())),
    );
    Ok(PreparedShelfWrite {
        relative,
        bytes,
        media,
        content_type,
        title,
    })
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn media_label(media: CurationMedia) -> &'static str {
    match media {
        CurationMedia::Markdown => "Markdown",
        CurationMedia::Pdf => "PDF",
        CurationMedia::Text => "代码 / 文本",
        CurationMedia::Web => "网页",
    }
}

fn escape_table_cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

/// Deterministically renders `shelf/<scope>/INDEX.md` from SQLite state and
/// persists `index_shelf_path` on the contributing request(s).
pub(crate) fn render_inquiry_index(
    workspace: &Path,
    store: &SqliteArtifactStore,
    request_id: &str,
) -> Result<Option<String>, String> {
    let Some(anchor_req) = store
        .get_curation_request(request_id)
        .map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let scope_dir = shelf_scope_dir(&anchor_req);
    let requests: Vec<CurationRequest> = match anchor_req.inquiry_id.as_deref() {
        Some(inquiry_id) => store
            .list_curation_requests_for_inquiry(inquiry_id)
            .map_err(|e| e.to_string())?,
        None => vec![anchor_req.clone()],
    };
    let mut request_items: Vec<(CurationRequest, Vec<CurationItem>)> = Vec::new();
    let mut all_shelved: Vec<CurationItem> = Vec::new();
    for req in requests {
        let items: Vec<CurationItem> = store
            .list_curation_items(&req.request_id)
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(|item| item.state == CurationItemState::Shelved && item.shelf_path.is_some())
            .collect();
        if !items.is_empty() || req.dossier.is_some() {
            all_shelved.extend(items.iter().cloned());
            request_items.push((req, items));
        }
    }
    if all_shelved.is_empty() && request_items.iter().all(|(r, _)| r.dossier.is_none()) {
        return Ok(None);
    }

    let inquiry = anchor_req
        .inquiry_id
        .as_deref()
        .and_then(|id| store.get_inquiry(id).ok().flatten());

    let mut md = String::new();
    md.push_str("# 问题资料导览（INDEX）\n\n");
    if let Some(inq) = &inquiry {
        md.push_str(&format!("- **问题**：{}\n", inq.text));
        if let Some(refined) = inq.refined_text.as_deref().filter(|s| !s.trim().is_empty()) {
            md.push_str(&format!("- **精确问法**：{refined}\n"));
        }
        md.push_str(&format!("- **学习模式**：`{:?}`\n", inq.mode));
    } else {
        md.push_str(&format!("- **取材目的**：{}\n", anchor_req.reason));
    }
    md.push_str(&format!("- **更新时间**：{}\n\n", now()));

    let premise_notes: Vec<&str> = request_items
        .iter()
        .filter_map(|(r, _)| {
            r.dossier
                .as_ref()
                .and_then(|d| d.premise_note.as_deref())
                .filter(|s| !s.trim().is_empty())
        })
        .collect();
    if !premise_notes.is_empty() {
        for note in premise_notes {
            md.push_str(&format!("> **前提校准**：{note}\n\n"));
        }
    }

    // Section 2: Sub-question reading map.
    md.push_str("## 按子问题组织的材料地图\n\n");
    let mut covered_item_ids: BTreeSet<String> = BTreeSet::new();
    let mut rendered_sections = 0usize;
    for (req, items) in &request_items {
        let Some(dossier) = req.dossier.as_ref() else {
            continue;
        };
        let by_ordinal: BTreeMap<usize, &CurationItem> =
            items.iter().map(|i| (i.ordinal as usize, i)).collect();
        for section in &dossier.sections {
            rendered_sections += 1;
            md.push_str(&format!("### {}\n\n", section.sub_question));
            if let Some(note) = section.reading_note.as_deref() {
                md.push_str(&format!("{note}\n\n"));
            }
            let mut matched_any = false;
            for idx in &section.item_indices {
                if let Some(item) = by_ordinal.get(idx) {
                    matched_any = true;
                    covered_item_ids.insert(item.item_id.clone());
                    write_item_bullet(&mut md, item);
                }
            }
            if !matched_any {
                md.push_str("- *（本小节暂无已落盘条目）*\n");
            }
            md.push('\n');
        }
    }
    let uncovered: Vec<&CurationItem> = all_shelved
        .iter()
        .filter(|i| !covered_item_ids.contains(&i.item_id))
        .collect();
    if !uncovered.is_empty() {
        if rendered_sections > 0 {
            md.push_str("### 其他参考材料\n\n");
        }
        for item in uncovered {
            write_item_bullet(&mut md, item);
        }
        md.push('\n');
    }

    // Section 3: Known gaps & follow-up questions.
    let gaps: Vec<&str> = request_items
        .iter()
        .filter_map(|(r, _)| r.dossier.as_ref())
        .flat_map(|d| d.gaps.iter().map(String::as_str))
        .collect();
    let follow_ups: Vec<&mathscape_store_sqlite::DossierFollowUp> = request_items
        .iter()
        .filter_map(|(r, _)| r.dossier.as_ref())
        .flat_map(|d| d.follow_up_questions.iter())
        .collect();
    if !gaps.is_empty() || !follow_ups.is_empty() {
        md.push_str("## 已知缺口与延伸问题\n\n");
        if !gaps.is_empty() {
            md.push_str("### 已知缺口\n\n");
            for gap in gaps {
                md.push_str(&format!("- {gap}\n"));
            }
            md.push('\n');
        }
        if !follow_ups.is_empty() {
            md.push_str("### 建议延伸问题（需你确认后才转为正式问题）\n\n");
            for fu in follow_ups {
                md.push_str(&format!("- **{}** — {}", fu.question, fu.reason));
                if let Some(scope) = fu.suggested_scope.as_deref() {
                    md.push_str(&format!("（线索：`{scope}`）"));
                }
                md.push('\n');
            }
            md.push('\n');
        }
    }

    // Section 4: Source manifest table.
    md.push_str("## 来源清单\n\n");
    md.push_str("| 相对路径 | 类型 | 大小 | 出处 | 状态 |\n");
    md.push_str("| --- | --- | ---: | --- | --- |\n");
    for item in &all_shelved {
        let path = item.shelf_path.as_deref().unwrap_or("—");
        let size = item
            .byte_size
            .map(format_bytes)
            .unwrap_or_else(|| "—".into());
        let status = if item.artifact_id.is_some() {
            "已登记为来源材料"
        } else {
            "取材区（只读）"
        };
        md.push_str(&format!(
            "| `{}` | {} | {} | {} | {} |\n",
            escape_table_cell(path),
            media_label(item.media),
            size,
            escape_table_cell(&item.locator),
            status,
        ));
    }

    let index_rel = format!("{scope_dir}/INDEX.md");
    if let Some(inquiry_id) = anchor_req.inquiry_id.as_deref() {
        let mounted = store
            .list_inquiry_mounted_roots(Some(inquiry_id), false)
            .unwrap_or_default();
        if !mounted.is_empty() {
            md.push_str("\n## 挂载参考目录（只读）\n\n");
            for root in mounted {
                let label = root
                    .label
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("本地目录");
                md.push_str(&format!("- **{label}**：`{}`\n", root.root_path));
            }
        }
    }
    let target = workspace.join(&index_rel);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&target, md.as_bytes()).map_err(|e| e.to_string())?;
    for (req, _) in &request_items {
        let _ = store.set_curation_index_shelf_path(&req.request_id, Some(&index_rel));
    }
    let _ = store.set_curation_index_shelf_path(&anchor_req.request_id, Some(&index_rel));
    Ok(Some(index_rel))
}

fn write_item_bullet(md: &mut String, item: &CurationItem) {
    let path = item.shelf_path.as_deref().unwrap_or("—");
    let label = item
        .title
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(path);
    let tag = if item.artifact_id.is_some() {
        " · `已登记为来源材料`"
    } else {
        ""
    };
    md.push_str(&format!("- **`{path}`**（{label}{tag}）：{}", item.reason));
    if let Some(focus) = item.focus.as_deref().filter(|s| !s.trim().is_empty()) {
        md.push_str(&format!(" — *重点：{focus}*"));
    }
    md.push('\n');
}

/// Puts the request's proposed (or `only`) items on the shelf, a few at a
/// time; `progress(done, total)` follows along. Failures are recorded per
/// item and do not stop the others. Afterward renders `INDEX.md`.
pub(crate) async fn shelve_items(
    workspace: &Path,
    request_id: &str,
    only: Option<&[String]>,
    progress: impl Fn(usize, usize),
) -> Result<(), String> {
    let db = workspace.join("mathscape.sqlite3");
    let (request, items, mut occupied) = {
        let store = SqliteArtifactStore::open(&db).map_err(|e| e.to_string())?;
        let request = store
            .get_curation_request(request_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("未找到取材请求 {request_id}"))?;
        let items: Vec<CurationItem> = store
            .list_curation_items(request_id)
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(|item| {
                matches!(
                    item.state,
                    CurationItemState::Proposed | CurationItemState::Failed
                )
            })
            .filter(|item| only.is_none_or(|ids| ids.contains(&item.item_id)))
            .collect();
        // Track existing shelf_path -> locator mappings to prevent silent overwrite by different URLs.
        let mut occupied: BTreeMap<String, String> = BTreeMap::new();
        for existing in store
            .list_curation_shelf(&request.investigation_id)
            .unwrap_or_default()
        {
            if let Some(path) = existing.item.shelf_path {
                occupied.insert(path, existing.item.locator);
            }
        }
        (request, items, occupied)
    };
    let total = items.len();
    progress(0, total);
    let mut done = 0;
    let mut results = futures::stream::iter(items.into_iter().map(|item| {
        let request = request.clone();
        async move {
            let outcome = prepare_shelf_one(&request, &item).await;
            (item, outcome)
        }
    }))
    .buffer_unordered(SHELVE_CONCURRENCY);
    while let Some((item, outcome)) = results.next().await {
        let final_outcome: Result<ShelvedFile, String> = match outcome {
            Ok(prepared) => {
                let mut relative = prepared.relative;
                if occupied
                    .get(&relative)
                    .is_some_and(|existing_locator| existing_locator != &item.locator)
                {
                    relative = disambiguate_path(&relative, &item.locator);
                }
                let target = workspace.join(&relative);
                let write_res = async {
                    if let Some(parent) = target.parent() {
                        tokio::fs::create_dir_all(parent)
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                    tokio::fs::write(&target, &prepared.bytes)
                        .await
                        .map_err(|e| e.to_string())?;
                    Ok::<_, String>(())
                }
                .await;
                match write_res {
                    Ok(()) => {
                        occupied.insert(relative.clone(), item.locator.clone());
                        Ok(ShelvedFile {
                            shelf_path: relative,
                            media: prepared.media,
                            byte_size: prepared.bytes.len() as u64,
                            sha256: sha256_hex(&prepared.bytes),
                            content_type: prepared.content_type,
                            title: prepared.title,
                        })
                    }
                    Err(err) => Err(err),
                }
            }
            Err(err) => Err(err),
        };
        let store = SqliteArtifactStore::open(&db).map_err(|e| e.to_string())?;
        let recorded = match final_outcome {
            Ok(file) => store.set_curation_item_shelved(&item.item_id, &file, &now()),
            Err(error) => store.set_curation_item_failed(&item.item_id, &error, &now()),
        };
        if let Err(error) = recorded {
            eprintln!("mathscape: shelf bookkeeping failed: {error}");
        }
        done += 1;
        progress(done, total);
    }
    if let Ok(store) = SqliteArtifactStore::open(&db)
        && let Err(error) = render_inquiry_index(workspace, &store, request_id)
    {
        eprintln!("mathscape: render INDEX.md failed: {error}");
    }
    Ok(())
}

/// Registers one shelf item as source material through the ordinary
/// pipelines. For `Web` URLs, attempts a full `import_web_page` first to
/// backfill original images; falls back to the shelved Markdown on network error.
pub(crate) async fn register_item_async(
    service: &DesktopService,
    workspace: &Path,
    item_id: &str,
) -> Result<ShelfRegistration, String> {
    let same = std::fs::canonicalize(service.workspace_root()).ok()
        == std::fs::canonicalize(workspace).ok();
    if !same {
        return Err("请先在本窗口进入这个沙箱，再登记取材区的材料。".into());
    }
    let db = workspace.join("mathscape.sqlite3");
    let (item, request) = {
        let store = SqliteArtifactStore::open(&db).map_err(|e| e.to_string())?;
        let item = store
            .get_curation_item(item_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("未找到取材条目 {item_id}"))?;
        if item.state != CurationItemState::Shelved || item.artifact_id.is_some() {
            return Err("只有取材区里尚未登记的材料可以登记".into());
        }
        let request = store
            .get_curation_request(&item.request_id)
            .map_err(|e| e.to_string())?;
        (item, request)
    };
    let relative = item
        .shelf_path
        .clone()
        .ok_or_else(|| "这一项没有取材区文件".to_owned())?;
    let path = workspace.join(&relative);
    let detail = json!({
        "via": "curation",
        "curation_request": item.request_id,
        "curation_item": item.item_id,
        "source": item.locator,
        "shelf_path": relative,
        "inquiry_id": request.as_ref().and_then(|r| r.inquiry_id.clone()),
    });

    let mut fallback_note: Option<String> = None;
    let artifact_id = if item.media == CurationMedia::Web && item.kind == CurationItemKind::Url {
        match service
            .import_web_page(&item.locator, WebImportOptions::default())
            .await
        {
            Ok(imported) => imported.artifact_id().to_owned(),
            Err(web_err) => {
                fallback_note = Some(format!(
                    "未能从原网址回补网页图片（{web_err}），已改用取材区冻结正文登记。"
                ));
                let svc = service.clone();
                let path_clone = path.clone();
                let detail_clone = detail.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    svc.import_markdown_detailed(&path_clone, Some(detail_clone))
                        .map(|imported| imported.artifact_id().to_owned())
                        .map_err(|e| e.to_string())
                })
                .await
                .map_err(|e| e.to_string())??
            }
        }
    } else {
        let svc = service.clone();
        let media = item.media;
        let path_clone = path.clone();
        let rel_clone = relative.clone();
        let detail_clone = detail.clone();
        tauri::async_runtime::spawn_blocking(move || {
            match media {
                CurationMedia::Markdown | CurationMedia::Web => svc
                    .import_markdown_detailed(&path_clone, Some(detail_clone))
                    .map(|imported| imported.artifact_id().to_owned()),
                CurationMedia::Text => svc
                    .import_text_snapshot(&path_clone, Some(detail_clone))
                    .map(|imported| imported.artifact_id().to_owned()),
                CurationMedia::Pdf => svc.import_pdf(&path_clone).and_then(|imported| {
                    let artifact = imported.artifact_id().to_owned();
                    svc.record_provenance(
                        &artifact,
                        MaterialOrigin::UserImport,
                        &rel_clone,
                        detail_clone,
                    )
                    .map(|()| artifact)
                }),
            }
            .map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())??
    };

    let store = SqliteArtifactStore::open(&db).map_err(|e| e.to_string())?;
    store
        .set_curation_item_registered(item_id, &artifact_id, &now())
        .map_err(|e| e.to_string())?;
    let _ = render_inquiry_index(workspace, &store, &item.request_id);
    Ok(ShelfRegistration {
        item_id: item_id.to_owned(),
        artifact_id,
        fallback_note,
    })
}

/// Takes an item off the shelf and deletes its shelf file (registered source
/// material stays), then refreshes `INDEX.md`.
pub(crate) fn remove_item(workspace: &Path, item_id: &str) -> Result<(), String> {
    let store = SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3"))
        .map_err(|e| e.to_string())?;
    let item = store
        .get_curation_item(item_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("未找到取材条目 {item_id}"))?;
    if let Some(relative) = item.shelf_path.as_deref()
        && relative.starts_with(&format!("{SHELF_DIR}/"))
        && !relative.contains("..")
    {
        let _ = std::fs::remove_file(workspace.join(relative));
    }
    store
        .set_curation_item_removed(item_id, &now())
        .map_err(|e| e.to_string())?;
    let _ = render_inquiry_index(workspace, &store, &item.request_id);
    Ok(())
}

/// Read-only in-app preview payload for a file under `<workspace>/shelf/`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelfFilePreview {
    pub shelf_path: String,
    pub filename: String,
    /// `"markdown" | "text" | "pdf"`
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pdf_base64: Option<String>,
    pub byte_size: u64,
    pub truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locator: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artifact_id: Option<String>,
}

/// Validates that `shelf_path` strictly resides inside `<workspace>/shelf/`
/// without traversal or symlink escape, and reads a bounded read-only preview.
pub(crate) fn read_shelf_file_at(
    workspace: &Path,
    shelf_path: &str,
) -> Result<ShelfFilePreview, String> {
    let trimmed = shelf_path.trim();
    let rel = Path::new(trimmed);
    if !trimmed.starts_with(&format!("{SHELF_DIR}/"))
        || trimmed.contains('\\')
        || rel.is_absolute()
        || rel.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err("无效的取材区路径".into());
    }
    let shelf_root = std::fs::canonicalize(workspace.join(SHELF_DIR))
        .map_err(|_| "当前工作区尚无取材区目录".to_owned())?;
    let target = std::fs::canonicalize(workspace.join(rel))
        .map_err(|_| format!("未找到取材区文件：{trimmed}"))?;
    if !target.starts_with(&shelf_root) || !target.is_file() {
        return Err("取材区文件不在合法目录范围内".into());
    }
    let meta = std::fs::metadata(&target).map_err(|e| e.to_string())?;
    let byte_size = meta.len();
    let filename = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| trimmed.to_owned());
    let ext = target
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();

    let (kind, language, text, pdf_base64, truncated) = if ext == "pdf" {
        if byte_size > MAX_PDF_PREVIEW_BYTES as u64 {
            return Err(format!(
                "PDF 文件过大（{}），超过应用内直接预览上限",
                format_bytes(byte_size)
            ));
        }
        let bytes = std::fs::read(&target).map_err(|e| e.to_string())?;
        (
            "pdf".to_owned(),
            None,
            None,
            Some(encode_base64(&bytes)),
            false,
        )
    } else {
        let bytes = std::fs::read(&target).map_err(|e| e.to_string())?;
        let truncated = bytes.len() > MAX_TEXT_PREVIEW_BYTES;
        let slice = if truncated {
            &bytes[..MAX_TEXT_PREVIEW_BYTES]
        } else {
            &bytes[..]
        };
        let text = String::from_utf8_lossy(slice).into_owned();
        if matches!(ext.as_str(), "md" | "markdown") {
            ("markdown".to_owned(), None, Some(text), None, truncated)
        } else {
            let lang = text_fence_language(&ext).map(str::to_owned);
            ("text".to_owned(), lang, Some(text), None, truncated)
        }
    };

    // Enrich with SQLite metadata when this path matches a shelved item.
    let matched_item = SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3"))
        .ok()
        .and_then(|store| {
            let requests = store.list_all_curation_requests().ok()?;
            for req in requests.iter().rev() {
                if let Ok(items) = store.list_curation_items(&req.request_id)
                    && let Some(found) = items
                        .into_iter()
                        .find(|i| i.shelf_path.as_deref() == Some(trimmed))
                {
                    return Some(found);
                }
            }
            None
        });

    Ok(ShelfFilePreview {
        shelf_path: trimmed.to_owned(),
        filename,
        kind,
        language,
        text,
        pdf_base64,
        byte_size,
        truncated,
        item_id: matched_item.as_ref().map(|i| i.item_id.clone()),
        locator: matched_item.as_ref().map(|i| i.locator.clone()),
        title: matched_item.as_ref().and_then(|i| i.title.clone()),
        reason: matched_item.as_ref().map(|i| i.reason.clone()),
        focus: matched_item.as_ref().and_then(|i| i.focus.clone()),
        artifact_id: matched_item.as_ref().and_then(|i| i.artifact_id.clone()),
    })
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// The progress sink of a shelving run: `tool = "shelve"`, `status = "k/n"`.
pub(crate) fn shelve_progress(
    sink: Sink,
    session_id: String,
    request_id: String,
) -> impl Fn(usize, usize) {
    move |done, total| {
        sink(DialogueUpdate::Curation {
            sandbox_session_id: session_id.clone(),
            request_id: request_id.clone(),
            tool: Some("shelve".into()),
            status: Some(format!("{done}/{total}")),
            detail: None,
        });
    }
}

async fn session_workspace(sandbox: &SandboxState, session_id: String) -> Result<PathBuf, String> {
    sandbox
        .run("curation shelf", move |home| {
            let view = home.live_session(&session_id)?;
            Ok(view
                .workspace_root
                .unwrap_or_else(|| home.session_workspace(&session_id)))
        })
        .await
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelfRegistration {
    pub item_id: String,
    pub artifact_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_note: Option<String>,
}

/// Retries (or first shelves) items of a request.
#[tauri::command]
pub async fn sandbox_shelve_curation_items(
    app: AppHandle,
    sandbox: State<'_, SandboxState>,
    sandbox_session_id: String,
    request_id: String,
    item_ids: Vec<String>,
) -> Result<(), String> {
    let workspace = session_workspace(&sandbox, sandbox_session_id.clone()).await?;
    let sink = tauri_sink(app);
    let progress = shelve_progress(sink.clone(), sandbox_session_id.clone(), request_id.clone());
    let result = shelve_items(&workspace, &request_id, Some(&item_ids), progress).await;
    sink(DialogueUpdate::Curation {
        sandbox_session_id,
        request_id,
        tool: None,
        status: None,
        detail: None,
    });
    result
}

#[tauri::command]
pub async fn sandbox_register_shelf_item(
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
    sandbox_session_id: String,
    item_id: String,
) -> Result<ShelfRegistration, String> {
    let workspace = session_workspace(&sandbox, sandbox_session_id).await?;
    let service = desktop.service();
    register_item_async(&service, &workspace, &item_id).await
}

#[tauri::command]
pub async fn sandbox_remove_shelf_item(
    sandbox: State<'_, SandboxState>,
    sandbox_session_id: String,
    item_id: String,
) -> Result<(), String> {
    let workspace = session_workspace(&sandbox, sandbox_session_id).await?;
    tauri::async_runtime::spawn_blocking(move || remove_item(&workspace, &item_id))
        .await
        .map_err(|e| e.to_string())?
}

/// Reads a bounded read-only preview of a file inside `<workspace>/shelf/`.
#[tauri::command]
pub async fn read_shelf_file(
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
    sandbox_session_id: Option<String>,
    shelf_path: String,
) -> Result<ShelfFilePreview, String> {
    let workspace = match sandbox_session_id {
        Some(sid) if !sid.trim().is_empty() => session_workspace(&sandbox, sid).await?,
        _ => desktop.service().workspace_root().to_path_buf(),
    };
    tauri::async_runtime::spawn_blocking(move || read_shelf_file_at(&workspace, &shelf_path))
        .await
        .map_err(|e| e.to_string())?
}

/// One file or directory entry inside an active mounted root.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MountedRootEntry {
    pub rel_path: String,
    pub name: String,
    pub is_dir: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub byte_size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media: Option<CurationMedia>,
    pub supported: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frozen_shelf_path: Option<String>,
}

/// Directory listing inside one active mounted root.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MountedDirListing {
    pub mount_id: String,
    pub root_path: String,
    pub rel_dir: String,
    pub entries: Vec<MountedRootEntry>,
    pub truncated: bool,
}

/// Bounded read-only preview of one file inside an active mounted root.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MountedFilePreview {
    pub mount_id: String,
    pub inquiry_id: String,
    pub root_path: String,
    pub rel_path: String,
    pub abs_path: String,
    pub filename: String,
    /// `"markdown" | "text" | "pdf"`
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pdf_base64: Option<String>,
    pub byte_size: u64,
    pub truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frozen_shelf_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frozen_item_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artifact_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FreezeFileInput {
    pub mount_id: String,
    pub rel_path: String,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FrozenFileOutcome {
    pub mount_id: String,
    pub rel_path: String,
    pub item_id: String,
    pub shelf_path: String,
    pub sha256: String,
    pub byte_size: u64,
    pub reused: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FreezeMountedOutcome {
    pub inquiry_id: String,
    pub frozen: Vec<FrozenFileOutcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index_shelf_path: Option<String>,
}

fn validate_rel_subpath(raw: &str, allow_empty: bool) -> Result<String, String> {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        return if allow_empty {
            Ok(String::new())
        } else {
            Err("文件路径不能为空".into())
        };
    }
    if trimmed.contains('\\') || trimmed.chars().any(char::is_control) {
        return Err("路径包含非法字符".into());
    }
    let rel = Path::new(trimmed);
    if rel.is_absolute()
        || rel.components().any(|c| {
            matches!(
                c,
                Component::ParentDir
                    | Component::RootDir
                    | Component::Prefix(_)
                    | Component::CurDir
            )
        })
    {
        return Err("路径不允许包含 '..' 或绝对路径".into());
    }
    Ok(trimmed.to_owned())
}

fn resolve_active_mount_target(
    store: &SqliteArtifactStore,
    mount_id: &str,
    rel_subpath: &str,
    allow_empty: bool,
) -> Result<
    (
        mathscape_store_sqlite::InquiryMountedRoot,
        PathBuf,
        PathBuf,
        String,
    ),
    String,
> {
    let mount = store
        .get_inquiry_mounted_root(mount_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("未找到挂载目录 {mount_id}"))?;
    if mount.status != MountedRootStatus::Active {
        return Err("该本地目录已解除挂载".into());
    }
    let canon_root = std::fs::canonicalize(&mount.root_path)
        .map_err(|_| format!("挂载目录已不存在或无法访问：{}", mount.root_path))?;
    if !canon_root.is_dir() {
        return Err(format!("挂载路径不是目录：{}", mount.root_path));
    }
    let cleaned = validate_rel_subpath(rel_subpath, allow_empty)?;
    let candidate = if cleaned.is_empty() {
        canon_root.clone()
    } else {
        canon_root.join(&cleaned)
    };
    let canon_target =
        std::fs::canonicalize(&candidate).map_err(|_| format!("未找到路径：{cleaned}"))?;
    if !canon_target.starts_with(&canon_root) {
        return Err("目标路径超出了挂载目录范围（拒绝符号链接逃逸）".into());
    }
    Ok((mount, canon_root, canon_target, cleaned))
}

fn inquiry_frozen_by_locator(
    store: &SqliteArtifactStore,
    inquiry_id: &str,
) -> BTreeMap<String, CurationItem> {
    let mut map = BTreeMap::new();
    let Ok(requests) = store.list_curation_requests_for_inquiry(inquiry_id) else {
        return map;
    };
    for req in requests {
        let Ok(items) = store.list_curation_items(&req.request_id) else {
            continue;
        };
        for item in items {
            if item.state == CurationItemState::Shelved && item.shelf_path.is_some() {
                if let Ok(canon) = std::fs::canonicalize(&item.locator) {
                    map.insert(canon.display().to_string(), item.clone());
                }
                map.insert(item.locator.clone(), item);
            }
        }
    }
    map
}

fn should_skip_mounted_entry(name: &str, is_dir: bool) -> bool {
    if name.starts_with("._") || name == ".DS_Store" {
        return true;
    }
    if is_dir {
        matches!(
            name,
            ".git"
                | ".hg"
                | ".svn"
                | "node_modules"
                | "target"
                | ".venv"
                | "venv"
                | "__pycache__"
                | ".pytest_cache"
                | ".mypy_cache"
                | ".next"
                | "dist"
        )
    } else {
        false
    }
}

/// Lists one directory inside an active mounted root, read-only.
#[cfg(test)]
pub(crate) fn list_mounted_entries_at(
    workspace: &Path,
    mount_id: &str,
    rel_dir: Option<&str>,
) -> Result<MountedDirListing, String> {
    list_mounted_entries_for_inquiry(workspace, mount_id, rel_dir, None)
}

/// Lists one directory inside an active mounted root, read-only, resolving
/// frozen status against `target_inquiry_id` when browsing an inherited mount.
pub(crate) fn list_mounted_entries_for_inquiry(
    workspace: &Path,
    mount_id: &str,
    rel_dir: Option<&str>,
    target_inquiry_id: Option<&str>,
) -> Result<MountedDirListing, String> {
    let store = SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3"))
        .map_err(|e| e.to_string())?;
    let (mount, canon_root, target_dir, cleaned_dir) =
        resolve_active_mount_target(&store, mount_id, rel_dir.unwrap_or(""), true)?;
    if !target_dir.is_dir() {
        return Err(format!("路径不是目录：{cleaned_dir}"));
    }
    let owner_inquiry_id = resolve_mount_viewer_inquiry(&store, &mount, target_inquiry_id)?;
    let frozen_map = inquiry_frozen_by_locator(&store, &owner_inquiry_id);
    let read_dir = std::fs::read_dir(&target_dir).map_err(|e| e.to_string())?;
    let mut raw_entries: Vec<MountedRootEntry> = Vec::new();
    for entry in read_dir.flatten() {
        let path = entry.path();
        let Ok(canon_entry) = std::fs::canonicalize(&path) else {
            continue;
        };
        if !canon_entry.starts_with(&canon_root) {
            continue;
        }
        let Ok(meta) = std::fs::metadata(&canon_entry) else {
            continue;
        };
        let is_dir = meta.is_dir();
        let name = entry.file_name().to_string_lossy().into_owned();
        if should_skip_mounted_entry(&name, is_dir) {
            continue;
        }
        let rel_path = if cleaned_dir.is_empty() {
            name.clone()
        } else {
            format!("{cleaned_dir}/{name}")
        };
        let (byte_size, media, supported, frozen_shelf_path) = if is_dir {
            (None, None, true, None)
        } else {
            let media = curation_media_for_path(&canon_entry);
            let frozen = frozen_map
                .get(&canon_entry.display().to_string())
                .and_then(|item| item.shelf_path.clone());
            (Some(meta.len()), media, media.is_some(), frozen)
        };
        raw_entries.push(MountedRootEntry {
            rel_path,
            name,
            is_dir,
            byte_size,
            media,
            supported,
            frozen_shelf_path,
        });
    }
    raw_entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    let truncated = raw_entries.len() > MAX_MOUNT_DIR_ENTRIES;
    raw_entries.truncate(MAX_MOUNT_DIR_ENTRIES);
    Ok(MountedDirListing {
        mount_id: mount.mount_id,
        root_path: mount.root_path,
        rel_dir: cleaned_dir,
        entries: raw_entries,
        truncated,
    })
}

fn resolve_mount_viewer_inquiry(
    store: &SqliteArtifactStore,
    mount: &mathscape_store_sqlite::InquiryMountedRoot,
    target_inquiry_id: Option<&str>,
) -> Result<String, String> {
    let Some(target) = target_inquiry_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Ok(mount.inquiry_id.clone());
    };
    if target == mount.inquiry_id {
        return Ok(target.to_owned());
    }
    let inquiry = store
        .get_inquiry(target)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("未找到问题 {target}"))?;
    if inquiry.parent_id.as_deref() == Some(mount.inquiry_id.as_str()) {
        return Ok(target.to_owned());
    }
    Err("挂载目录不属于当前问题或其父问题".into())
}

/// Reads a bounded read-only preview of a file inside an active mounted root.
#[cfg(test)]
pub(crate) fn read_mounted_file_at(
    workspace: &Path,
    mount_id: &str,
    rel_path: &str,
) -> Result<MountedFilePreview, String> {
    read_mounted_file_for_inquiry(workspace, mount_id, rel_path, None)
}

/// Reads a bounded read-only preview of a file inside an active mounted root,
/// attributing freeze status to `target_inquiry_id` when opened from a sub-inquiry.
pub(crate) fn read_mounted_file_for_inquiry(
    workspace: &Path,
    mount_id: &str,
    rel_path: &str,
    target_inquiry_id: Option<&str>,
) -> Result<MountedFilePreview, String> {
    let store = SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3"))
        .map_err(|e| e.to_string())?;
    let (mount, _canon_root, target, cleaned_rel) =
        resolve_active_mount_target(&store, mount_id, rel_path, false)?;
    if !target.is_file() {
        return Err(format!("目标不是文件：{cleaned_rel}"));
    }
    let owner_inquiry_id = resolve_mount_viewer_inquiry(&store, &mount, target_inquiry_id)?;
    let meta = std::fs::metadata(&target).map_err(|e| e.to_string())?;
    let byte_size = meta.len();
    let filename = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| cleaned_rel.clone());
    let ext = target
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();

    let (kind, language, text, pdf_base64, truncated) = if ext == "pdf" {
        if byte_size > MAX_PDF_PREVIEW_BYTES as u64 {
            return Err(format!(
                "PDF 文件过大（{}），超过应用内直接预览上限",
                format_bytes(byte_size)
            ));
        }
        let bytes = std::fs::read(&target).map_err(|e| e.to_string())?;
        (
            "pdf".to_owned(),
            None,
            None,
            Some(encode_base64(&bytes)),
            false,
        )
    } else {
        let bytes = std::fs::read(&target).map_err(|e| e.to_string())?;
        let truncated = bytes.len() > MAX_TEXT_PREVIEW_BYTES;
        let slice = if truncated {
            &bytes[..MAX_TEXT_PREVIEW_BYTES]
        } else {
            &bytes[..]
        };
        let text = String::from_utf8_lossy(slice).into_owned();
        if matches!(ext.as_str(), "md" | "markdown") {
            ("markdown".to_owned(), None, Some(text), None, truncated)
        } else {
            let lang = text_fence_language(&ext).map(str::to_owned);
            ("text".to_owned(), lang, Some(text), None, truncated)
        }
    };

    let frozen_map = inquiry_frozen_by_locator(&store, &owner_inquiry_id);
    let abs_path = target.display().to_string();
    let matched = frozen_map.get(&abs_path);
    Ok(MountedFilePreview {
        mount_id: mount.mount_id,
        inquiry_id: owner_inquiry_id,
        root_path: mount.root_path,
        rel_path: cleaned_rel,
        abs_path,
        filename,
        kind,
        language,
        text,
        pdf_base64,
        byte_size,
        truncated,
        frozen_shelf_path: matched.and_then(|i| i.shelf_path.clone()),
        frozen_item_id: matched.map(|i| i.item_id.clone()),
        artifact_id: matched.and_then(|i| i.artifact_id.clone()),
    })
}

fn frozen_shelf_path(
    inquiry_id: &str,
    canon_root: &Path,
    cleaned_rel: &str,
    occupied: &mut BTreeSet<String>,
) -> String {
    let scope = format!("{SHELF_DIR}/inq-{}", short_id_tail(inquiry_id, 8));
    let root_name = canon_root
        .file_name()
        .and_then(|s| s.to_str())
        .map(safe_name)
        .unwrap_or_else(|| "local".to_owned());
    let segments: Vec<String> = cleaned_rel
        .split('/')
        .filter(|s| !s.is_empty())
        .map(safe_name)
        .collect();
    let base = format!("{scope}/local/{root_name}/{}", segments.join("/"));
    if occupied.insert(base.clone()) {
        return base;
    }
    let stem_path = Path::new(&base);
    let parent = stem_path
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = stem_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let ext = stem_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    for suffix in 2..=999 {
        let candidate = if parent.is_empty() {
            format!("{stem}-{suffix}{ext}")
        } else {
            format!("{parent}/{stem}-{suffix}{ext}")
        };
        if occupied.insert(candidate.clone()) {
            return candidate;
        }
    }
    base
}

/// Freezes selected files from an inquiry's active mounted roots into
/// `shelf/inq-<id>/local/<root>/<rel-path>` (exact bytes + sha256), records
/// them as shelved curation items, and refreshes `INDEX.md`.
pub(crate) fn freeze_mounted_files_at(
    workspace: &Path,
    investigation_id: &str,
    inquiry_id: &str,
    files: &[FreezeFileInput],
) -> Result<FreezeMountedOutcome, String> {
    if files.is_empty() {
        return Err("请至少选择一份要冻结的文件".into());
    }
    if files.len() > MAX_FREEZE_BATCH {
        return Err(format!("单次最多冻结 {MAX_FREEZE_BATCH} 份文件"));
    }
    let db = workspace.join("mathscape.sqlite3");
    let mut store = SqliteArtifactStore::open(&db).map_err(|e| e.to_string())?;
    let existing_frozen = inquiry_frozen_by_locator(&store, inquiry_id);

    let mut occupied: BTreeSet<String> = BTreeSet::new();
    for item in existing_frozen.values() {
        if let Some(p) = item.shelf_path.as_deref() {
            occupied.insert(p.to_owned());
        }
    }

    struct PendingFreeze {
        mount_id: String,
        root_path: String,
        rel_path: String,
        abs_path: String,
        filename: String,
        media: CurationMedia,
        bytes: Vec<u8>,
        sha256: String,
        shelf_path: String,
        reason: String,
    }

    let mut reused_outcomes: Vec<FrozenFileOutcome> = Vec::new();
    let mut pending: Vec<PendingFreeze> = Vec::new();
    let mut seen_abs: BTreeSet<String> = BTreeSet::new();

    for input in files {
        let (mount, canon_root, target, cleaned_rel) =
            resolve_active_mount_target(&store, &input.mount_id, &input.rel_path, false)?;
        resolve_mount_viewer_inquiry(&store, &mount, Some(inquiry_id))?;
        if !target.is_file() {
            return Err(format!("无法冻结非文件目标：{cleaned_rel}"));
        }
        let abs_path = target.display().to_string();
        if !seen_abs.insert(abs_path.clone()) {
            continue;
        }
        let media = curation_media_for_path(&target).ok_or_else(|| {
            format!("暂不支持冻结此文件类型：{cleaned_rel}（仅支持 Markdown / 文本代码 / PDF）")
        })?;
        let meta = std::fs::metadata(&target).map_err(|e| e.to_string())?;
        if meta.len() > MAX_FREEZE_FILE_BYTES {
            return Err(format!(
                "文件 {cleaned_rel} 过大（{}），超过单文件冻结上限 {}",
                format_bytes(meta.len()),
                format_bytes(MAX_FREEZE_FILE_BYTES)
            ));
        }
        let bytes = std::fs::read(&target).map_err(|e| e.to_string())?;
        let sha256: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();

        if let Some(prev) = existing_frozen.get(&abs_path)
            && prev.sha256.as_deref() == Some(sha256.as_str())
            && let Some(prev_path) = prev.shelf_path.as_deref()
            && workspace.join(prev_path).is_file()
        {
            reused_outcomes.push(FrozenFileOutcome {
                mount_id: mount.mount_id,
                rel_path: cleaned_rel,
                item_id: prev.item_id.clone(),
                shelf_path: prev_path.to_owned(),
                sha256,
                byte_size: bytes.len() as u64,
                reused: true,
            });
            continue;
        }

        let shelf_path = frozen_shelf_path(inquiry_id, &canon_root, &cleaned_rel, &mut occupied);
        let filename = target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| cleaned_rel.clone());
        let reason = input
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("从挂载目录冻结：{cleaned_rel}"));
        pending.push(PendingFreeze {
            mount_id: mount.mount_id,
            root_path: mount.root_path,
            rel_path: cleaned_rel,
            abs_path,
            filename,
            media,
            bytes,
            sha256,
            shelf_path,
            reason,
        });
    }

    let mut frozen = reused_outcomes;
    let mut index_shelf_path: Option<String> = None;

    if !pending.is_empty() {
        let ts = now();
        let mut unique_roots: Vec<String> = Vec::new();
        for p in &pending {
            if !unique_roots.contains(&p.root_path) {
                unique_roots.push(p.root_path.clone());
            }
        }
        let id_seed = format!(
            "freeze:{inquiry_id}:{ts}:{}",
            pending
                .iter()
                .map(|p| p.sha256.as_str())
                .collect::<Vec<_>>()
                .join(",")
        );
        let req_hash: String = Sha256::digest(id_seed.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let request_id = format!("mathscape:curation/freeze-{}", &req_hash[..16]);

        store
            .create_curation_request(
                &request_id,
                investigation_id,
                CurationOrigin::User,
                &NewCurationRequest {
                    inquiry_id: Some(inquiry_id.to_owned()),
                    roots: unique_roots,
                    urls: vec![],
                    queries: vec![],
                    network: false,
                    reason: format!("冻结 {} 份本地挂载参考文件", pending.len()),
                },
                "mathscape-desktop-user",
                &ts,
            )
            .map_err(|e| e.to_string())?;
        store
            .approve_curation_request(
                &request_id,
                None,
                MAX_FREEZE_BATCH as u32,
                MAX_FREEZE_FILE_BYTES,
                &ts,
            )
            .map_err(|e| e.to_string())?;
        store
            .set_curation_run_state(
                &request_id,
                CurationState::Running,
                Some("freeze"),
                None,
                None,
                &ts,
            )
            .map_err(|e| e.to_string())?;

        let new_items: Vec<NewCurationItem> = pending
            .iter()
            .map(|p| NewCurationItem {
                kind: CurationItemKind::File,
                locator: p.abs_path.clone(),
                media: p.media,
                byte_size: Some(p.bytes.len() as u64),
                reason: p.reason.clone(),
                focus: None,
            })
            .collect();
        let stored_items = store
            .replace_curation_items(&request_id, &new_items, &ts)
            .map_err(|e| e.to_string())?;

        for (p, item) in pending.into_iter().zip(stored_items) {
            let dest = workspace.join(&p.shelf_path);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&dest, &p.bytes).map_err(|e| e.to_string())?;
            let content_type = match p.media {
                CurationMedia::Markdown => Some("text/markdown".to_owned()),
                CurationMedia::Pdf => Some("application/pdf".to_owned()),
                CurationMedia::Text => Some("text/plain".to_owned()),
                CurationMedia::Web => Some("text/markdown".to_owned()),
            };
            let byte_size = p.bytes.len() as u64;
            store
                .set_curation_item_shelved(
                    &item.item_id,
                    &ShelvedFile {
                        shelf_path: p.shelf_path.clone(),
                        media: p.media,
                        byte_size,
                        sha256: p.sha256.clone(),
                        content_type,
                        title: Some(p.filename),
                    },
                    &ts,
                )
                .map_err(|e| e.to_string())?;
            frozen.push(FrozenFileOutcome {
                mount_id: p.mount_id,
                rel_path: p.rel_path,
                item_id: item.item_id,
                shelf_path: p.shelf_path,
                sha256: p.sha256,
                byte_size,
                reused: false,
            });
        }
        store
            .set_curation_run_state(
                &request_id,
                CurationState::Completed,
                None,
                Some(&format!("已冻结 {} 份参考文件到问题资料区", frozen.len())),
                None,
                &ts,
            )
            .map_err(|e| e.to_string())?;
        index_shelf_path = render_inquiry_index(workspace, &store, &request_id)?;
    } else if let Ok(reqs) = store.list_curation_requests_for_inquiry(inquiry_id) {
        index_shelf_path = reqs.iter().rev().find_map(|r| r.index_shelf_path.clone());
    }

    Ok(FreezeMountedOutcome {
        inquiry_id: inquiry_id.to_owned(),
        frozen,
        index_shelf_path,
    })
}

async fn resolve_workspace_for_investigation(
    investigation_id: Option<String>,
    desktop: &DesktopState,
    sandbox: &SandboxState,
) -> Result<(PathBuf, String), String> {
    match investigation_id {
        Some(inv) if !inv.trim().is_empty() => {
            let root = crate::change_sets::workspace_for(desktop, sandbox, &inv).await?;
            Ok((root, inv))
        }
        _ => Ok((
            desktop.service().workspace_root().to_path_buf(),
            mathscape_mcp::investigation::dialogue_investigation_id(
                mathscape_sandbox::WORKSPACE_DIALOGUE_ID,
            ),
        )),
    }
}

#[tauri::command]
pub async fn list_mounted_root_entries(
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
    mount_id: String,
    rel_dir: Option<String>,
    investigation_id: Option<String>,
    target_inquiry_id: Option<String>,
) -> Result<MountedDirListing, String> {
    let (workspace, _) =
        resolve_workspace_for_investigation(investigation_id, &desktop, &sandbox).await?;
    tauri::async_runtime::spawn_blocking(move || {
        list_mounted_entries_for_inquiry(
            &workspace,
            &mount_id,
            rel_dir.as_deref(),
            target_inquiry_id.as_deref(),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn read_mounted_file(
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
    mount_id: String,
    rel_path: String,
    investigation_id: Option<String>,
    target_inquiry_id: Option<String>,
) -> Result<MountedFilePreview, String> {
    let (workspace, _) =
        resolve_workspace_for_investigation(investigation_id, &desktop, &sandbox).await?;
    tauri::async_runtime::spawn_blocking(move || {
        read_mounted_file_for_inquiry(
            &workspace,
            &mount_id,
            &rel_path,
            target_inquiry_id.as_deref(),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn freeze_mounted_files(
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
    inquiry_id: String,
    files: Vec<FreezeFileInput>,
    investigation_id: Option<String>,
) -> Result<FreezeMountedOutcome, String> {
    let (workspace, inv_id) =
        resolve_workspace_for_investigation(investigation_id, &desktop, &sandbox).await?;
    tauri::async_runtime::spawn_blocking(move || {
        freeze_mounted_files_at(&workspace, &inv_id, &inquiry_id, &files)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A system folder picker for the curation form.
#[tauri::command]
pub async fn pick_curation_directory(app: tauri::AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked =
        tauri::async_runtime::spawn_blocking(move || app.dialog().file().blocking_pick_folder())
            .await
            .map_err(|e| e.to_string())?;
    Ok(picked
        .and_then(|folder| folder.into_path().ok())
        .map(|path| path.display().to_string()))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mathscape_store_sqlite::{
        CurationDossier, CurationOrigin, CurationState, DossierFollowUp, DossierSection,
        InquiryMode, NewCurationItem, NewCurationRequest, NewInquiry,
    };

    use super::*;

    #[test]
    fn urls_and_names_route_to_the_right_shelf_files() {
        assert_eq!(
            crate::web_snapshot::raw_file_url(
                "https://github.com/RikiyaT/lm_understand-logs/blob/main/exp8_math/README.md?plain=1"
            )
            .as_deref(),
            Some(
                "https://raw.githubusercontent.com/RikiyaT/lm_understand-logs/main/exp8_math/README.md"
            )
        );
        assert_eq!(
            crate::web_snapshot::raw_file_url("https://github.com/a/b"),
            None
        );
        assert_eq!(
            url_name("https://x.org/assets/benchmarks.json?v=2"),
            "benchmarks.json"
        );
        assert_eq!(url_name("https://x.org/"), "x.org");
        assert_eq!(
            raw_media(Some("application/json"), "benchmarks.json"),
            Some((CurationMedia::Text, "benchmarks.json".into()))
        );
        assert_eq!(
            raw_media(Some("application/json; charset=utf-8"), "data"),
            Some((CurationMedia::Text, "data.json".into()))
        );
        assert_eq!(
            raw_media(Some("text/plain"), "README.md"),
            Some((CurationMedia::Markdown, "README.md".into()))
        );
        assert_eq!(
            raw_media(Some("application/pdf"), "paper"),
            Some((CurationMedia::Pdf, "paper.pdf".into()))
        );
        assert_eq!(raw_media(Some("image/png"), "fig.png"), None);
        assert_eq!(safe_name("a b/../c?.py"), "a_b_.._c_.py");

        // Semantic GitHub & Web path preservation.
        let req = CurationRequest {
            request_id: "mathscape:curation/0123456789abcdef".into(),
            investigation_id: "workspace:main".into(),
            inquiry_id: Some("mathscape:inquiry/cb9bb3f720d5499f".into()),
            origin: CurationOrigin::User,
            roots: vec![],
            urls: vec![],
            queries: vec![],
            network: true,
            reason: "r".into(),
            state: CurationState::Completed,
            max_items: None,
            max_file_bytes: None,
            round_ref: None,
            summary: None,
            error: None,
            dossier: None,
            index_shelf_path: None,
            requested_by: "u".into(),
            created_at: "t".into(),
            decided_at: None,
            finished_at: None,
        };
        let gh_item = CurationItem {
            item_id: "i1".into(),
            request_id: req.request_id.clone(),
            ordinal: 0,
            kind: CurationItemKind::Url,
            locator: "https://github.com/RikiyaT/lm_understand-logs/blob/main/exp8_math/runs/p50c/turns/t068/answer.md".into(),
            media: CurationMedia::Markdown,
            byte_size: None,
            reason: "r".into(),
            focus: None,
            state: CurationItemState::Proposed,
            shelf_path: None,
            content_type: None,
            sha256: None,
            title: None,
            artifact_id: None,
            registered_at: None,
            error: None,
            created_at: "t".into(),
            decided_at: None,
        };
        assert_eq!(
            semantic_shelf_path(
                &req,
                &gh_item,
                "answer.md",
                Some(
                    "https://raw.githubusercontent.com/RikiyaT/lm_understand-logs/main/exp8_math/runs/p50c/turns/t068/answer.md"
                ),
                None,
            ),
            "shelf/inq-20d5499f/github/RikiyaT/lm_understand-logs/exp8_math/runs/p50c/turns/t068/answer.md"
        );
    }

    #[test]
    fn shelved_files_keep_semantic_paths_render_index_preview_and_register() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("ws");
        let service = DesktopService::open_with_credential_store(
            &workspace,
            Arc::new(mathscape_llm::MemoryCredentialResolver::default()),
        )
        .unwrap();
        let notes = dir.path().join("notes");
        let nested = notes.join("src");
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(
            notes.join("attention.md"),
            "# Attention\n\nScale by $1/\\sqrt d$.\n",
        )
        .unwrap();
        std::fs::write(nested.join("attn.py"), "scale = d ** -0.5\n").unwrap();
        std::fs::write(elsewhere.join("secret.py"), "x = 1\n").unwrap();
        let root = std::fs::canonicalize(&notes).unwrap().display().to_string();
        let db = workspace.join("mathscape.sqlite3");
        let mut store = SqliteArtifactStore::open(&db).unwrap();
        let inquiry_id = "mathscape:inquiry/000000001234abcd";
        store
            .create_inquiry(
                inquiry_id,
                &NewInquiry {
                    text: "注意力为什么要缩放？".into(),
                    refined_text: None,
                    mode: InquiryMode::Unblock,
                    parent_id: None,
                    anchors: vec![],
                },
                "u",
                "t0",
            )
            .unwrap();
        let request = "mathscape:curation/0123456789abcdef";
        store
            .create_curation_request(
                request,
                "workspace:main",
                CurationOrigin::User,
                &NewCurationRequest {
                    inquiry_id: Some(inquiry_id.into()),
                    roots: vec![root.clone()],
                    reason: "取材".into(),
                    ..Default::default()
                },
                "u",
                "t0",
            )
            .unwrap();
        store
            .approve_curation_request(request, None, 10, 1 << 20, "t1")
            .unwrap();
        store
            .set_curation_run_state(request, CurationState::Running, None, None, None, "t2")
            .unwrap();
        let item = |path: PathBuf, media, reason: &str| NewCurationItem {
            kind: CurationItemKind::File,
            locator: path.display().to_string(),
            media,
            byte_size: None,
            reason: reason.into(),
            focus: None,
        };
        let dossier = CurationDossier {
            premise_note: Some("缩放是为了稳定方差，并非归一化向量长度。".into()),
            sections: vec![DossierSection {
                sub_question: "代码和推导分别在哪里？".into(),
                item_indices: vec![0, 1],
                reading_note: Some("先读推导再看实现。".into()),
            }],
            gaps: vec!["缺少多头对比基准".into()],
            follow_up_questions: vec![DossierFollowUp {
                question: "温度系数与缩放因子是否等价？".into(),
                reason: "进一步区分训练期与推理期控制".into(),
                suggested_scope: None,
            }],
        };
        let items = store
            .replace_curation_items_with_dossier(
                request,
                &[
                    item(
                        notes.join("attention.md"),
                        CurationMedia::Markdown,
                        "公式推导",
                    ),
                    item(nested.join("attn.py"), CurationMedia::Text, "代码实现"),
                    item(elsewhere.join("secret.py"), CurationMedia::Text, "越界测试"),
                ],
                Some(&dossier),
                "t3",
            )
            .unwrap();
        drop(store);
        let artifacts_before = service.snapshot().unwrap().materials().len();
        let seen = std::sync::Mutex::new(vec![]);
        tauri::async_runtime::block_on(shelve_items(&workspace, request, None, |done, total| {
            seen.lock().unwrap().push((done, total));
        }))
        .unwrap();
        assert_eq!(seen.lock().unwrap().last(), Some(&(3, 3)));
        let store = SqliteArtifactStore::open(&db).unwrap();
        let stored = store.list_curation_items(request).unwrap();
        assert_eq!(
            stored.iter().map(|i| i.state).collect::<Vec<_>>(),
            vec![
                CurationItemState::Shelved,
                CurationItemState::Shelved,
                CurationItemState::Failed
            ]
        );
        // Preserves nested relative path under inquiry directory.
        assert_eq!(
            stored[1].shelf_path.as_deref(),
            Some("shelf/inq-1234abcd/local/notes/src/attn.py")
        );
        let shelf_file = workspace.join(stored[1].shelf_path.as_deref().unwrap());
        assert_eq!(
            std::fs::read_to_string(&shelf_file).unwrap(),
            "scale = d ** -0.5\n"
        );
        // INDEX.md rendered and linked on the curation request.
        let req_after = store.get_curation_request(request).unwrap().unwrap();
        let index_path = req_after.index_shelf_path.as_deref().unwrap();
        assert_eq!(index_path, "shelf/inq-1234abcd/INDEX.md");
        let index_text = std::fs::read_to_string(workspace.join(index_path)).unwrap();
        assert!(index_text.contains("前提校准"));
        assert!(index_text.contains("代码和推导分别在哪里？"));
        assert!(index_text.contains("shelf/inq-1234abcd/local/notes/src/attn.py"));
        assert!(index_text.contains("温度系数与缩放因子是否等价？"));

        // In-app read-only preview reads INDEX.md and code safely and blocks traversal.
        let preview = read_shelf_file_at(&workspace, index_path).unwrap();
        assert_eq!(preview.kind, "markdown");
        assert!(preview.text.unwrap().contains("问题资料导览"));
        let code_preview =
            read_shelf_file_at(&workspace, "shelf/inq-1234abcd/local/notes/src/attn.py").unwrap();
        assert_eq!(code_preview.kind, "text");
        assert_eq!(code_preview.language.as_deref(), Some("python"));
        assert_eq!(
            code_preview.item_id.as_deref(),
            Some(items[1].item_id.as_str())
        );
        assert!(read_shelf_file_at(&workspace, "shelf/../mathscape.sqlite3").is_err());

        // Shelving adds no material to the map.
        assert_eq!(
            service.snapshot().unwrap().materials().len(),
            artifacts_before
        );

        let reg = tauri::async_runtime::block_on(register_item_async(
            &service,
            &workspace,
            &items[1].item_id,
        ))
        .unwrap();
        assert!(reg.fallback_note.is_none());
        assert_eq!(
            service.snapshot().unwrap().materials().len(),
            artifacts_before + 1
        );
        assert!(
            tauri::async_runtime::block_on(register_item_async(
                &service,
                &workspace,
                &items[1].item_id
            ))
            .is_err()
        );
        // INDEX.md updated with registered status.
        let index_after_reg = std::fs::read_to_string(workspace.join(index_path)).unwrap();
        assert!(index_after_reg.contains("已登记为来源材料"));

        remove_item(&workspace, &items[0].item_id).unwrap();
        assert!(
            !workspace
                .join(stored[0].shelf_path.as_deref().unwrap())
                .exists()
        );
        assert_eq!(
            store
                .get_curation_item(&items[0].item_id)
                .unwrap()
                .unwrap()
                .state,
            CurationItemState::Removed
        );
        // Another workspace than the window's is refused.
        assert!(
            tauri::async_runtime::block_on(register_item_async(
                &service,
                dir.path(),
                &items[0].item_id
            ))
            .is_err()
        );
    }
}
