//! Imports the curation items the user picked (docs/proposals/inquiry-curation-v0.1.md §4).
//!
//! Every item is read again from its original path or URL and stored through
//! the ordinary immutable pipelines (Managed Markdown, PDF, text snapshot,
//! web snapshot); the agent's words never become a source. Each arrival keeps
//! a provenance detail naming the curation request, item and question.

use std::path::{Path, PathBuf};

use mathscape_store_sqlite::{
    CurationItem, CurationItemKind, CurationItemState, CurationMedia, CurationRequest,
    MaterialOrigin, SqliteArtifactStore,
};
use serde::Serialize;
use serde_json::json;
use tauri::State;

use crate::sandbox::SandboxState;
use crate::web_snapshot::WebImportOptions;
use crate::{DesktopService, DesktopState};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurationImportOutcome {
    pub item_id: String,
    pub artifact_id: Option<String>,
    pub error: Option<String>,
}

fn canonical_within(path: &str, roots: &[String]) -> Option<PathBuf> {
    let path = std::fs::canonicalize(path).ok()?;
    roots
        .iter()
        .filter_map(|root| std::fs::canonicalize(root).ok())
        .any(|root| path.starts_with(root))
        .then_some(path)
}

fn import_file(
    service: &DesktopService,
    request: &CurationRequest,
    item: &CurationItem,
    detail: serde_json::Value,
) -> Result<String, String> {
    let path = canonical_within(&item.locator, &request.roots)
        .ok_or_else(|| format!("{} 已不在批准的目录内或不存在", item.locator))?;
    if let Some(max) = request.max_file_bytes
        && std::fs::metadata(&path)
            .map(|m| m.len())
            .unwrap_or(u64::MAX)
            > max
    {
        return Err(format!("{} 超过单文件大小上限", item.locator));
    }
    let filename = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    match item.media {
        CurationMedia::Markdown => service
            .import_markdown_detailed(&path, Some(detail))
            .map(|item| item.artifact_id().to_owned())
            .map_err(|e| e.to_string()),
        CurationMedia::Text => service
            .import_text_snapshot(&path, Some(detail))
            .map(|item| item.artifact_id().to_owned())
            .map_err(|e| e.to_string()),
        CurationMedia::Pdf => {
            let imported = service.import_pdf(&path).map_err(|e| e.to_string())?;
            let artifact = imported.artifact_id().to_owned();
            service
                .record_provenance(&artifact, MaterialOrigin::UserImport, &filename, detail)
                .map_err(|e| e.to_string())?;
            Ok(artifact)
        }
        CurationMedia::Web => Err("网页条目不是本地文件".into()),
    }
}

/// Imports `item_ids` of one request into the window's workspace, which
/// must be the request's sandbox session.
pub(crate) async fn import_items(
    service: DesktopService,
    workspace: &Path,
    request_id: &str,
    item_ids: &[String],
) -> Result<Vec<CurationImportOutcome>, String> {
    let same = std::fs::canonicalize(service.workspace_root()).ok()
        == std::fs::canonicalize(workspace).ok();
    if !same {
        return Err("请先在本窗口进入这个沙箱，再导入取材清单。".into());
    }
    let db = workspace.join("mathscape.sqlite3");
    let (request, items) = {
        let store = SqliteArtifactStore::open(&db).map_err(|e| e.to_string())?;
        let request = store
            .get_curation_request(request_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("未找到取材请求 {request_id}"))?;
        let items = store
            .list_curation_items(request_id)
            .map_err(|e| e.to_string())?;
        (request, items)
    };
    let mut outcomes = vec![];
    for item in items
        .into_iter()
        .filter(|item| item_ids.contains(&item.item_id))
        .filter(|item| item.state != CurationItemState::Imported)
    {
        let detail = json!({
            "via": "curation",
            "curation_request": request.request_id,
            "curation_item": item.item_id,
            "source": item.locator,
            "inquiry_id": request.inquiry_id,
            "reason": item.reason,
            "focus": item.focus,
        });
        let result = match item.kind {
            CurationItemKind::File => {
                let (service, request, item, detail) =
                    (service.clone(), request.clone(), item.clone(), detail);
                tauri::async_runtime::spawn_blocking(move || {
                    import_file(&service, &request, &item, detail)
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r)
            }
            CurationItemKind::Url => {
                if !request.network {
                    Err("这次取材没有批准联网".to_owned())
                } else {
                    match service
                        .import_web_page(&item.locator, WebImportOptions::default())
                        .await
                    {
                        Ok(page) => {
                            let artifact = page.artifact_id().to_owned();
                            service
                                .record_provenance(
                                    &artifact,
                                    MaterialOrigin::UserImport,
                                    &item.locator,
                                    detail,
                                )
                                .map(|()| artifact)
                                .map_err(|e| e.to_string())
                        }
                        Err(error) => Err(error.to_string()),
                    }
                }
            }
        };
        let store = SqliteArtifactStore::open(&db).map_err(|e| e.to_string())?;
        let at = mathscape_sandbox::now_rfc3339();
        match result {
            Ok(artifact) => {
                store
                    .set_curation_item_result(&item.item_id, Some(&artifact), None, &at)
                    .map_err(|e| e.to_string())?;
                outcomes.push(CurationImportOutcome {
                    item_id: item.item_id,
                    artifact_id: Some(artifact),
                    error: None,
                });
            }
            Err(error) => {
                store
                    .set_curation_item_result(&item.item_id, None, Some(&error), &at)
                    .map_err(|e| e.to_string())?;
                outcomes.push(CurationImportOutcome {
                    item_id: item.item_id,
                    artifact_id: None,
                    error: Some(error),
                });
            }
        }
    }
    Ok(outcomes)
}

#[tauri::command]
pub async fn sandbox_import_curation_items(
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
    sandbox_session_id: String,
    request_id: String,
    item_ids: Vec<String>,
) -> Result<Vec<CurationImportOutcome>, String> {
    let workspace = sandbox
        .run("curation import", move |home| {
            let view = home.live_session(&sandbox_session_id)?;
            Ok(view
                .workspace_root
                .unwrap_or_else(|| home.session_workspace(&sandbox_session_id)))
        })
        .await?;
    import_items(desktop.service(), &workspace, &request_id, &item_ids).await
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
    fn picked_items_are_imported_from_original_bytes_inside_the_approved_directories() {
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
            "# Attention\\n\\nScale by $1/\\\\sqrt d$.\\n",
        )
        .unwrap();
        std::fs::write(notes.join("attn.py"), "scale = d ** -0.5\\n").unwrap();
        std::fs::write(elsewhere.join("secret.py"), "x = 1\\n").unwrap();
        let root = std::fs::canonicalize(&notes).unwrap().display().to_string();
        let db = workspace.join("mathscape.sqlite3");
        let mut store = SqliteArtifactStore::open(&db).unwrap();
        store
            .create_curation_request(
                "cur",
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
        store
            .approve_curation_request("cur", None, 10, 1 << 20, "t1")
            .unwrap();
        store
            .set_curation_run_state("cur", CurationState::Running, None, None, None, "t2")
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
                "cur",
                &[
                    item(notes.join("attention.md"), CurationMedia::Markdown),
                    item(notes.join("attn.py"), CurationMedia::Text),
                    item(elsewhere.join("secret.py"), CurationMedia::Text),
                ],
                "t3",
            )
            .unwrap();
        drop(store);
        let ids: Vec<String> = items.iter().map(|i| i.item_id.clone()).collect();
        let outcomes =
            tauri::async_runtime::block_on(import_items(service.clone(), &workspace, "cur", &ids))
                .unwrap();
        assert!(outcomes[0].artifact_id.is_some(), "{outcomes:?}");
        assert!(outcomes[1].artifact_id.is_some(), "{outcomes:?}");
        assert!(
            outcomes[2]
                .error
                .as_deref()
                .is_some_and(|e| e.contains("不在批准的目录内")),
            "{outcomes:?}"
        );
        let store = SqliteArtifactStore::open(&db).unwrap();
        let states: Vec<CurationItemState> = store
            .list_curation_items("cur")
            .unwrap()
            .into_iter()
            .map(|i| i.state)
            .collect();
        assert_eq!(
            states,
            vec![
                CurationItemState::Imported,
                CurationItemState::Imported,
                CurationItemState::Failed
            ]
        );
        let provenance = store.list_material_provenance().unwrap();
        let text = provenance
            .iter()
            .find(|p| p.original_filename.as_deref() == Some("attn.py.md"))
            .expect("text snapshot provenance");
        let detail: serde_json::Value =
            serde_json::from_str(text.detail_json.as_deref().unwrap()).unwrap();
        assert_eq!(detail["curation_request"], "cur");
        assert_eq!(detail["text_snapshot"]["source_extension"], "py");
        // Already imported items are not imported twice.
        let again =
            tauri::async_runtime::block_on(import_items(service.clone(), &workspace, "cur", &ids))
                .unwrap();
        assert_eq!(again.len(), 1);
        // Another workspace than the window's is refused.
        assert!(
            tauri::async_runtime::block_on(import_items(service, dir.path(), "cur", &ids)).is_err()
        );
    }
}
