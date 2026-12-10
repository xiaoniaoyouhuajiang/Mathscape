//! The curation shelf (docs/proposals/inquiry-curation-v0.1.md §4).
//!
//! When a curation round ends, every item of its list is fetched from its
//! original path or URL and kept under `<workspace>/shelf/`, where the agent
//! reads it with its own shell / file tools. Shelf files are not source
//! material: they do not appear on the map. The user registers a shelf item
//! as source material explicitly (the ordinary immutable pipelines), or
//! removes it from the shelf.

use std::path::{Path, PathBuf};

use futures::StreamExt;
use mathscape_store_sqlite::{
    CurationItem, CurationItemKind, CurationItemState, CurationMedia, CurationRequest,
    MaterialOrigin, ShelvedFile, SqliteArtifactStore, curation_media_for_path,
};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, State};

use crate::sandbox::SandboxState;
use crate::sandbox_dialogue::{DialogueUpdate, Sink, tauri_sink};
use crate::web_snapshot::{ShelfFetch, fetch_for_shelf};
use crate::{DesktopService, DesktopState};

/// Workspace-relative directory of the shelf.
pub(crate) const SHELF_DIR: &str = "shelf";
const SHELVE_CONCURRENCY: usize = 3;
const DEFAULT_MAX_BYTES: u64 = 8 * 1024 * 1024;

fn now() -> String {
    mathscape_sandbox::now_rfc3339()
}

fn canonical_within(path: &str, roots: &[String]) -> Option<PathBuf> {
    let path = std::fs::canonicalize(path).ok()?;
    roots
        .iter()
        .filter_map(|root| std::fs::canonicalize(root).ok())
        .any(|root| path.starts_with(root))
        .then_some(path)
}

/// A file name safe on every file system, keeping the extension readable.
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
    let mut name = if trimmed.is_empty() {
        "item".to_owned()
    } else {
        trimmed
    };
    if name.chars().count() > 80 {
        let ext = Path::new(&name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{e}"))
            .unwrap_or_default();
        name = name
            .chars()
            .take(80 - ext.chars().count())
            .collect::<String>()
            + &ext;
    }
    name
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

/// Writes one item's bytes under `shelf/<request>/` and says what was kept.
async fn shelve_one(
    workspace: &Path,
    request: &CurationRequest,
    item: &CurationItem,
) -> Result<ShelvedFile, String> {
    let max_bytes = request.max_file_bytes.unwrap_or(DEFAULT_MAX_BYTES);
    let (bytes, media, name, content_type, title) = match item.kind {
        CurationItemKind::File => {
            let path = canonical_within(&item.locator, &request.roots)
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
            (bytes, media, name, None, None)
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
                    (bytes, media, name, content_type, None)
                }
            }
        }
    };
    let short = &request.request_id[request.request_id.len().saturating_sub(8)..];
    let relative = format!(
        "{SHELF_DIR}/{short}/{:02}-{}",
        item.ordinal + 1,
        safe_name(&name)
    );
    let target = workspace.join(&relative);
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| e.to_string())?;
    }
    tokio::fs::write(&target, &bytes)
        .await
        .map_err(|e| e.to_string())?;
    Ok(ShelvedFile {
        shelf_path: relative,
        media,
        byte_size: bytes.len() as u64,
        sha256: sha256_hex(&bytes),
        content_type,
        title,
    })
}

/// Puts the request's proposed (or `only`) items on the shelf, a few at a
/// time; `progress(done, total)` follows along. Failures are recorded per
/// item and do not stop the others.
pub(crate) async fn shelve_items(
    workspace: &Path,
    request_id: &str,
    only: Option<&[String]>,
    progress: impl Fn(usize, usize),
) -> Result<(), String> {
    let db = workspace.join("mathscape.sqlite3");
    let (request, items) = {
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
        (request, items)
    };
    let total = items.len();
    progress(0, total);
    let mut done = 0;
    let mut results = futures::stream::iter(items.into_iter().map(|item| {
        let request = request.clone();
        async move {
            let outcome = shelve_one(workspace, &request, &item).await;
            (item, outcome)
        }
    }))
    .buffer_unordered(SHELVE_CONCURRENCY);
    while let Some((item, outcome)) = results.next().await {
        let store = SqliteArtifactStore::open(&db).map_err(|e| e.to_string())?;
        let recorded = match outcome {
            Ok(file) => store.set_curation_item_shelved(&item.item_id, &file, &now()),
            Err(error) => store.set_curation_item_failed(&item.item_id, &error, &now()),
        };
        if let Err(error) = recorded {
            eprintln!("mathscape: shelf bookkeeping failed: {error}");
        }
        done += 1;
        progress(done, total);
    }
    Ok(())
}

/// Registers one shelf item as source material through the ordinary
/// pipelines; the window's workspace must be the item's workspace.
pub(crate) fn register_item(
    service: &DesktopService,
    workspace: &Path,
    item_id: &str,
) -> Result<String, String> {
    let same = std::fs::canonicalize(service.workspace_root()).ok()
        == std::fs::canonicalize(workspace).ok();
    if !same {
        return Err("请先在本窗口进入这个沙箱，再登记取材区的材料。".into());
    }
    let db = workspace.join("mathscape.sqlite3");
    let store = SqliteArtifactStore::open(&db).map_err(|e| e.to_string())?;
    let item = store
        .get_curation_item(item_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("未找到取材条目 {item_id}"))?;
    if item.state != CurationItemState::Shelved || item.artifact_id.is_some() {
        return Err("只有取材区里尚未登记的材料可以登记".into());
    }
    let relative = item
        .shelf_path
        .clone()
        .ok_or_else(|| "这一项没有取材区文件".to_owned())?;
    let path = workspace.join(&relative);
    let request = store
        .get_curation_request(&item.request_id)
        .map_err(|e| e.to_string())?;
    let detail = json!({
        "via": "curation",
        "curation_request": item.request_id,
        "curation_item": item.item_id,
        "source": item.locator,
        "shelf_path": relative,
        "inquiry_id": request.and_then(|r| r.inquiry_id),
    });
    let artifact = match item.media {
        CurationMedia::Markdown | CurationMedia::Web => service
            .import_markdown_detailed(&path, Some(detail))
            .map(|imported| imported.artifact_id().to_owned()),
        CurationMedia::Text => service
            .import_text_snapshot(&path, Some(detail))
            .map(|imported| imported.artifact_id().to_owned()),
        CurationMedia::Pdf => service.import_pdf(&path).and_then(|imported| {
            let artifact = imported.artifact_id().to_owned();
            service
                .record_provenance(&artifact, MaterialOrigin::UserImport, &relative, detail)
                .map(|()| artifact)
        }),
    }
    .map_err(|e| e.to_string())?;
    store
        .set_curation_item_registered(item_id, &artifact, &now())
        .map_err(|e| e.to_string())?;
    Ok(artifact)
}

/// Takes an item off the shelf and deletes its shelf file (registered source
/// material stays).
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
        .map_err(|e| e.to_string())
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
    let id = item_id.clone();
    let artifact_id =
        tauri::async_runtime::spawn_blocking(move || register_item(&service, &workspace, &id))
            .await
            .map_err(|e| e.to_string())??;
    Ok(ShelfRegistration {
        item_id,
        artifact_id,
    })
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
        CurationOrigin, CurationState, NewCurationItem, NewCurationRequest,
    };

    use super::*;

    #[test]
    fn urls_and_names_route_to_the_right_shelf_files() {
        assert_eq!(
            crate::web_snapshot::raw_file_url(
                "https://github.com/RikiyaT/lm_understand-logs/blob/main/exp8_math/README.md?plain=1"
            )
            .as_deref(),
            Some("https://raw.githubusercontent.com/RikiyaT/lm_understand-logs/main/exp8_math/README.md")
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
    }

    #[test]
    fn shelved_files_stay_off_the_map_until_registered_and_can_be_removed() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("ws");
        let service = DesktopService::open_with_credential_store(
            &workspace,
            Arc::new(mathscape_llm::MemoryCredentialResolver::default()),
        )
        .unwrap();
        let notes = dir.path().join("notes");
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir_all(&notes).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(
            notes.join("attention.md"),
            "# Attention\n\nScale by $1/\\sqrt d$.\n",
        )
        .unwrap();
        std::fs::write(notes.join("attn.py"), "scale = d ** -0.5\n").unwrap();
        std::fs::write(elsewhere.join("secret.py"), "x = 1\n").unwrap();
        let root = std::fs::canonicalize(&notes).unwrap().display().to_string();
        let db = workspace.join("mathscape.sqlite3");
        let mut store = SqliteArtifactStore::open(&db).unwrap();
        store
            .create_curation_request(
                "mathscape:curation/0123456789abcdef",
                "sandbox:s",
                CurationOrigin::User,
                &NewCurationRequest {
                    roots: vec![root.clone()],
                    reason: "取材".into(),
                    ..Default::default()
                },
                "u",
                "t0",
            )
            .unwrap();
        let request = "mathscape:curation/0123456789abcdef";
        store
            .approve_curation_request(request, None, 10, 1 << 20, "t1")
            .unwrap();
        store
            .set_curation_run_state(request, CurationState::Running, None, None, None, "t2")
            .unwrap();
        let item = |path: PathBuf, media| NewCurationItem {
            kind: CurationItemKind::File,
            locator: path.display().to_string(),
            media,
            byte_size: None,
            reason: "相关".into(),
            focus: None,
        };
        let items = store
            .replace_curation_items(
                request,
                &[
                    item(notes.join("attention.md"), CurationMedia::Markdown),
                    item(notes.join("attn.py"), CurationMedia::Text),
                    item(elsewhere.join("secret.py"), CurationMedia::Text),
                ],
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
        let shelf_file = workspace.join(stored[1].shelf_path.as_deref().unwrap());
        assert!(
            stored[1]
                .shelf_path
                .as_deref()
                .unwrap()
                .starts_with("shelf/89abcdef/02-attn.py")
        );
        assert_eq!(
            std::fs::read_to_string(&shelf_file).unwrap(),
            "scale = d ** -0.5\n"
        );
        assert!(
            stored[2]
                .error
                .as_deref()
                .unwrap()
                .contains("不在批准的目录内")
        );
        // Shelving adds no material to the map.
        assert_eq!(
            service.snapshot().unwrap().materials().len(),
            artifacts_before
        );

        let artifact = register_item(&service, &workspace, &items[1].item_id).unwrap();
        assert_eq!(
            service.snapshot().unwrap().materials().len(),
            artifacts_before + 1
        );
        assert!(register_item(&service, &workspace, &items[1].item_id).is_err());
        let provenance = store.list_material_provenance().unwrap();
        let text = provenance
            .iter()
            .find(|p| p.artifact_id == artifact)
            .expect("registered provenance");
        let detail: serde_json::Value =
            serde_json::from_str(text.detail_json.as_deref().unwrap()).unwrap();
        assert_eq!(detail["curation_request"], request);
        assert_eq!(detail["shelf_path"], stored[1].shelf_path.clone().unwrap());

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
        assert!(register_item(&service, dir.path(), &items[0].item_id).is_err());
    }
}
