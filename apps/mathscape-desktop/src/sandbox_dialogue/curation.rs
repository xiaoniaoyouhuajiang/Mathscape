//! Curation rounds (docs/proposals/inquiry-curation-v0.1.md §2–§3).
//!
//! A request is approved by the user (or auto-approved when a still-valid
//! grant covers it) and then runs as a separate, ephemeral harness session:
//! read the workspace, the approved directories and the skill; write only
//! scratch; network only when approved. The round may call read-only
//! Mathscape tools and `ingest.propose`; it never touches the dialogue
//! threads or the map. Progress and the outcome arrive as
//! [`DialogueUpdate::Curation`].

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use futures::StreamExt;
use mathscape_agent::{
    ContextNote, EventPayload, HarnessContext, Prompt, SessionSpec, TurnOutcome,
};
use mathscape_sandbox::SandboxHome;
use mathscape_store_sqlite::{
    CurationGrant, CurationOrigin, CurationRequest, CurationState, NewCurationRequest,
    SqliteArtifactStore,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{
    ActiveCuration, DialogueUpdate, SandboxDialogueState, Sink, backend_name, with_home_str,
};
use crate::skill_pack::{load_worknet_skill, locate_skills_root};
use crate::workspace_settings::{CurationGrantScope, CurationNetworkPolicy, WorkspaceSettings};

pub(crate) const CURATION_CONTEXT_KEY: &str = "mathscape.curation";
const ACTOR: &str = "mathscape-desktop-user";

const CURATION_RULES: &str = "这是一轮取材，不是普通对话：只在批准的目录和联网范围内找回答这个问题所需的材料。可以使用原生只读文件工具（read / grep / glob / list），在当前后端允许时也可使用只读 shell（rg / cat / ls）翻目录，批准联网时可检索网页；用 ingest.propose 提交取材清单（每项写清为什么能回答问题，可选给出重点范围：标题或行号）。只挑真正需要的，少而准；不要把内容复述成来源，入库由用户勾选后 Desktop 按原字节完成。本轮不写地图、不发提案。最后用两三句话告诉用户你找了哪里、挑了什么、还缺什么。";

/// The read-only Mathscape tools a curation round may use, plus the list.
pub(crate) fn curation_tool_allowlist() -> Vec<String> {
    use mathscape_mcp::tools::*;
    [
        WORKSPACE_SEARCH,
        MATERIAL_READ,
        MATERIAL_GREP,
        GRAPH_GET,
        GRAPH_NEIGHBORHOOD,
        INQUIRY_LIST,
        INGEST_PROPOSE,
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

fn now() -> String {
    mathscape_sandbox::now_rfc3339()
}

/// `path` lies inside `root` (component-wise; both absolute).
pub(crate) fn within(path: &str, root: &str) -> bool {
    let (path, root) = (Path::new(path), Path::new(root));
    path.is_absolute()
        && root.is_absolute()
        && !path.components().any(|c| c == Component::ParentDir)
        && path.starts_with(root)
}

/// A grant held in Desktop memory for the rest of the app session.
#[derive(Clone, Debug)]
pub(crate) struct SessionGrant {
    pub root: String,
    pub network: bool,
}

/// Whether still-valid grants cover every directory of `request`, and its
/// network use. Inquiry grants count only for the same question.
pub(crate) fn covered_by_grants(
    request: &CurationRequest,
    session: &[SessionGrant],
    inquiry: &[CurationGrant],
    policy: CurationNetworkPolicy,
) -> bool {
    if request.network && policy == CurationNetworkPolicy::Off {
        return false;
    }
    let grants: Vec<(&str, bool)> = session
        .iter()
        .map(|g| (g.root.as_str(), g.network))
        .chain(
            inquiry
                .iter()
                .filter(|g| request.inquiry_id.as_deref() == Some(g.inquiry_id.as_str()))
                .map(|g| (g.root.as_str(), g.network)),
        )
        .collect();
    let roots_ok = request
        .roots
        .iter()
        .all(|root| grants.iter().any(|(granted, _)| within(root, granted)));
    let network_ok = !request.network || grants.iter().any(|(_, network)| *network);
    !grants.is_empty() && roots_ok && network_ok
}

fn settings(store: &SqliteArtifactStore) -> WorkspaceSettings {
    store
        .workspace_settings::<WorkspaceSettings>()
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// The approved scope under the workspace policy: no network when the
/// settings turn curation network off.
fn enforce_policy(
    scope: &NewCurationRequest,
    policy: CurationNetworkPolicy,
) -> Result<NewCurationRequest, String> {
    let mut scope = scope.clone();
    if policy == CurationNetworkPolicy::Off && scope.network {
        if !scope.urls.is_empty() || !scope.queries.is_empty() {
            return Err("设置里关闭了取材联网：去掉网址和搜索主题，或先在设置里允许联网。".into());
        }
        scope.network = false;
    }
    Ok(scope)
}

/// The executable directory of `rg` (Codex's minimal profile cannot read
/// Homebrew), so the curation round can search with it.
fn ripgrep_dir() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join("rg"))
        .find(|candidate| candidate.is_file())
        .and_then(|rg| std::fs::canonicalize(rg).ok())
        .and_then(|rg| rg.parent().map(Path::to_path_buf))
}

fn curation_harness(
    scratch: PathBuf,
    request: &CurationRequest,
    investigation_id: &str,
) -> HarnessContext {
    let mut harness = HarnessContext {
        scratch_dir: Some(scratch),
        network: request.network,
        ..HarnessContext::default()
    };
    harness.read_roots = request.roots.iter().map(PathBuf::from).collect();
    if let Some(dir) = ripgrep_dir() {
        harness.read_roots.push(dir);
    }
    if let Some(Ok(pack)) = locate_skills_root().map(|root| load_worknet_skill(&root)) {
        harness.skill_roots.push(pack.root.clone());
        harness.instructions = Some(pack.instructions());
    }
    harness.env.push((
        "MATHSCAPE_INVESTIGATION_ID".to_owned(),
        investigation_id.to_owned(),
    ));
    harness.env.push((
        "MATHSCAPE_CURATION_REQUEST".to_owned(),
        request.request_id.clone(),
    ));
    harness
}

fn curation_note(store: &SqliteArtifactStore, request: &CurationRequest) -> ContextNote {
    let inquiry = request
        .inquiry_id
        .as_deref()
        .and_then(|id| store.get_inquiry(id).ok().flatten())
        .map(|inquiry| {
            json!({
                "inquiry_id": inquiry.inquiry_id,
                "text": inquiry.text,
                "refined_text": inquiry.refined_text,
                "mode": inquiry.mode,
            })
        });
    let payload = json!({
        "request_id": request.request_id,
        "origin": request.origin,
        "reason": request.reason,
        "approved_directories": request.roots,
        "urls": request.urls,
        "search_topics": request.queries,
        "network": request.network,
        "max_items": request.max_items,
        "max_file_bytes": request.max_file_bytes,
        "inquiry": inquiry,
        "rules": CURATION_RULES,
    });
    ContextNote {
        key: CURATION_CONTEXT_KEY.into(),
        text: payload
            .to_string()
            .replace('<', "\\u003c")
            .replace('>', "\\u003e"),
    }
}

impl SandboxDialogueState {
    fn session_grants(&self, investigation_id: &str) -> Vec<SessionGrant> {
        self.inner
            .curation_grants
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(investigation_id)
            .cloned()
            .unwrap_or_default()
    }

    fn remember_grants(
        &self,
        store: &SqliteArtifactStore,
        request: &CurationRequest,
        scope: CurationGrantScope,
    ) {
        match scope {
            CurationGrantScope::Round => {}
            CurationGrantScope::Session => {
                let mut grants = self
                    .inner
                    .curation_grants
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let list = grants.entry(request.investigation_id.clone()).or_default();
                for root in &request.roots {
                    list.push(SessionGrant {
                        root: root.clone(),
                        network: request.network,
                    });
                }
                if request.roots.is_empty() && request.network {
                    list.push(SessionGrant {
                        root: String::new(),
                        network: true,
                    });
                }
            }
            CurationGrantScope::Inquiry => {
                let Some(inquiry_id) = request.inquiry_id.as_deref() else {
                    return;
                };
                for root in &request.roots {
                    let digest = Sha256::digest(format!(
                        "{}\0{inquiry_id}\0{root}",
                        request.investigation_id
                    ));
                    let _ = store.add_curation_grant(&CurationGrant {
                        grant_id: format!("mathscape:curation-grant/{digest:x}"),
                        investigation_id: request.investigation_id.clone(),
                        inquiry_id: inquiry_id.to_owned(),
                        root: root.clone(),
                        network: request.network,
                        granted_at: now(),
                    });
                }
            }
        }
    }

    async fn session_workspace(
        home: &Arc<std::sync::Mutex<SandboxHome>>,
        session_id: &str,
    ) -> Result<(PathBuf, PathBuf), String> {
        let sid = session_id.to_owned();
        with_home_str(home, move |home| {
            let view = home.live_session(&sid).map_err(|e| e.to_string())?;
            let workspace = view
                .workspace_root
                .unwrap_or_else(|| home.session_workspace(&sid));
            let scratch = home
                .ensure_session_scratch(&sid)
                .map_err(|e| e.to_string())?;
            Ok((workspace, scratch))
        })
        .await
    }

    /// The user starts a curation round from a question: their request is
    /// their approval.
    pub(crate) async fn create_curation(
        &self,
        home: Arc<std::sync::Mutex<SandboxHome>>,
        session_id: String,
        input: NewCurationRequest,
        sink: Sink,
    ) -> Result<CurationRequest, String> {
        let (workspace, _) = Self::session_workspace(&home, &session_id).await?;
        let investigation_id = mathscape_mcp::investigation::dialogue_investigation_id(&session_id);
        let request = {
            let mut store = SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3"))
                .map_err(|e| e.to_string())?;
            let policy = settings(&store).curation_network();
            let input = enforce_policy(&input, policy)?;
            let digest = Sha256::digest(
                serde_json::to_vec(&json!([investigation_id, input, now()])).unwrap_or_default(),
            );
            store
                .create_curation_request(
                    &format!("mathscape:curation/{digest:x}"),
                    &investigation_id,
                    CurationOrigin::User,
                    &input,
                    ACTOR,
                    &now(),
                )
                .map_err(|e| e.to_string())?
        };
        self.decide_curation(home, session_id, request.request_id, true, None, sink)
            .await
    }

    /// Approves (optionally with a changed scope) and starts, or declines.
    pub(crate) async fn decide_curation(
        &self,
        home: Arc<std::sync::Mutex<SandboxHome>>,
        session_id: String,
        request_id: String,
        approve: bool,
        scope: Option<NewCurationRequest>,
        sink: Sink,
    ) -> Result<CurationRequest, String> {
        let (workspace, _) = Self::session_workspace(&home, &session_id).await?;
        let decided = {
            let mut store = SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3"))
                .map_err(|e| e.to_string())?;
            if approve {
                let settings = settings(&store);
                let current = store
                    .get_curation_request(&request_id)
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| format!("未找到取材请求 {request_id}"))?;
                let scope = scope.unwrap_or(NewCurationRequest {
                    inquiry_id: current.inquiry_id.clone(),
                    roots: current.roots.clone(),
                    urls: current.urls.clone(),
                    queries: current.queries.clone(),
                    network: current.network,
                    reason: current.reason.clone(),
                });
                let scope = enforce_policy(&scope, settings.curation_network())?;
                let approved = store
                    .approve_curation_request(
                        &request_id,
                        Some(&scope),
                        settings.curation_max_items(),
                        settings.curation_max_file_bytes(),
                        &now(),
                    )
                    .map_err(|e| e.to_string())?;
                self.remember_grants(&store, &approved, settings.curation_grant_scope());
                approved
            } else {
                store
                    .decline_curation_request(&request_id, &now())
                    .map_err(|e| e.to_string())?
            }
        };
        sink(DialogueUpdate::Curation {
            sandbox_session_id: session_id.clone(),
            request_id: request_id.clone(),
            tool: None,
            status: None,
        });
        if approve {
            self.start_curation(home, session_id, decided.clone(), sink)
                .await?;
        }
        Ok(decided)
    }

    /// After an ordinary round: auto-approve the agent's pending requests a
    /// still-valid grant covers; tell the view about the others.
    pub(crate) async fn after_round_curation(
        &self,
        home: Arc<std::sync::Mutex<SandboxHome>>,
        session_id: String,
        sink: Sink,
    ) {
        let Ok((workspace, _)) = Self::session_workspace(&home, &session_id).await else {
            return;
        };
        let investigation_id = mathscape_mcp::investigation::dialogue_investigation_id(&session_id);
        let (pending, auto) = {
            let Ok(store) = SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3")) else {
                return;
            };
            let policy = settings(&store).curation_network();
            let inquiry_grants = store
                .list_curation_grants(&investigation_id)
                .unwrap_or_default();
            let session_grants = self.session_grants(&investigation_id);
            let pending: Vec<CurationRequest> = store
                .list_curation_requests(&investigation_id)
                .unwrap_or_default()
                .into_iter()
                .filter(|r| r.state == CurationState::Pending && r.origin == CurationOrigin::Agent)
                .collect();
            let auto: Vec<String> = pending
                .iter()
                .filter(|r| covered_by_grants(r, &session_grants, &inquiry_grants, policy))
                .map(|r| r.request_id.clone())
                .collect();
            (pending, auto)
        };
        for request in &pending {
            if auto.contains(&request.request_id) {
                let _ = self
                    .decide_curation(
                        home.clone(),
                        session_id.clone(),
                        request.request_id.clone(),
                        true,
                        None,
                        sink.clone(),
                    )
                    .await;
            } else {
                sink(DialogueUpdate::Curation {
                    sandbox_session_id: session_id.clone(),
                    request_id: request.request_id.clone(),
                    tool: None,
                    status: None,
                });
            }
        }
    }

    async fn start_curation(
        &self,
        home: Arc<std::sync::Mutex<SandboxHome>>,
        session_id: String,
        request: CurationRequest,
        sink: Sink,
    ) -> Result<(), String> {
        let (workspace, scratch) = Self::session_workspace(&home, &session_id).await?;
        let db = workspace.join("mathscape.sqlite3");
        let investigation_id = request.investigation_id.clone();
        let backend = self.backend();
        let executor = self.executor(backend);
        let session_key = format!(
            "curation-{session_id}-{}",
            &request.request_id[request.request_id.len().saturating_sub(12)..]
        );
        let note = {
            let store = SqliteArtifactStore::open(&db).map_err(|e| e.to_string())?;
            curation_note(&store, &request)
        };
        let fail = |error: &str| {
            if let Ok(store) = SqliteArtifactStore::open(&db) {
                let _ = store.set_curation_run_state(
                    &request.request_id,
                    CurationState::Failed,
                    None,
                    None,
                    Some(error),
                    &now(),
                );
            }
            sink(DialogueUpdate::Curation {
                sandbox_session_id: session_id.clone(),
                request_id: request.request_id.clone(),
                tool: None,
                status: None,
            });
        };
        let started = async {
            executor
                .open_session(SessionSpec {
                    backend,
                    session_key: session_key.clone(),
                    workspace: workspace.clone(),
                    tools_allow: curation_tool_allowlist(),
                    harness: curation_harness(scratch, &request, &investigation_id),
                    round_file: None,
                    ephemeral: true,
                })
                .await
                .map_err(|error| error.to_string())?;
            let bound = executor
                .new_thread(&session_key)
                .await
                .map_err(|error| error.to_string())?;
            let round = executor
                .prompt(
                    &session_key,
                    Prompt {
                        thread_id: bound.thread_id,
                        text: format!("〔取材〕{}", request.reason),
                        context: vec![note],
                        images: Vec::new(),
                    },
                )
                .await
                .map_err(|error| error.to_string())?;
            let stream = executor.events(&round).map_err(|error| error.to_string())?;
            Ok::<_, String>((round, stream))
        }
        .await;
        let (round, mut stream) = match started {
            Ok(pair) => pair,
            Err(error) => {
                let _ = executor.close_session(&session_key).await;
                let message = format!("未能启动本机 {} 取材：{error}", backend_name(backend));
                fail(&message);
                return Err(message);
            }
        };
        {
            let store = SqliteArtifactStore::open(&db).map_err(|e| e.to_string())?;
            store
                .set_curation_run_state(
                    &request.request_id,
                    CurationState::Running,
                    Some(round.as_str()),
                    None,
                    None,
                    &now(),
                )
                .map_err(|e| e.to_string())?;
        }
        self.curations().insert(
            request.request_id.clone(),
            ActiveCuration {
                backend,
                round_id: round.clone(),
            },
        );
        sink(DialogueUpdate::Curation {
            sandbox_session_id: session_id.clone(),
            request_id: request.request_id.clone(),
            tool: None,
            status: None,
        });

        let this = self.clone();
        let request_id = request.request_id.clone();
        let workspace = workspace.clone();
        tauri::async_runtime::spawn(async move {
            let mut tools: std::collections::HashMap<String, String> = Default::default();
            let mut last_error: Option<String> = None;
            let mut finished: Option<(CurationState, Option<String>, Option<String>)> = None;
            let step = |tool: String, status: &str| {
                sink(DialogueUpdate::Curation {
                    sandbox_session_id: session_id.clone(),
                    request_id: request_id.clone(),
                    tool: Some(tool),
                    status: Some(status.to_owned()),
                });
            };
            while let Some(event) = stream.next().await {
                match &event.payload {
                    EventPayload::ToolCall(call) => {
                        tools.insert(call.call_id.as_str().to_owned(), call.tool.clone());
                        step(call.tool.clone(), "running");
                    }
                    EventPayload::ToolResult(result) => {
                        let tool = tools
                            .remove(result.call_id.as_str())
                            .unwrap_or_else(|| "tool".to_owned());
                        let status = serde_json::to_value(result.status)
                            .ok()
                            .and_then(|v| v.as_str().map(str::to_owned))
                            .unwrap_or_else(|| "ok".to_owned());
                        step(tool, &status);
                    }
                    EventPayload::Error(error) => last_error = Some(error.message.clone()),
                    EventPayload::TurnEnd(end) => {
                        finished = Some(match end.outcome {
                            TurnOutcome::Completed => (
                                CurationState::Completed,
                                executor
                                    .final_text(&round)
                                    .filter(|text| !text.trim().is_empty()),
                                None,
                            ),
                            TurnOutcome::Cancelled => (CurationState::Cancelled, None, None),
                            TurnOutcome::Failed => (
                                CurationState::Failed,
                                None,
                                Some(last_error.clone().unwrap_or_else(|| "未知错误".into())),
                            ),
                        });
                        break;
                    }
                    _ => {}
                }
            }
            let (state, summary, error) = finished.unwrap_or_else(|| {
                (
                    CurationState::Failed,
                    None,
                    Some(last_error.unwrap_or_else(|| "取材事件流在 turn_end 之前中断。".into())),
                )
            });
            this.curations().remove(&request_id);
            let _ = executor.close_session(&session_key).await;
            if let Ok(store) = SqliteArtifactStore::open(&db) {
                let _ = store.set_curation_run_state(
                    &request_id,
                    state,
                    None,
                    summary.as_deref(),
                    error.as_deref(),
                    &now(),
                );
            }
            // The list goes onto the shelf by itself; the user only removes
            // what is not needed and registers what should become source.
            if state == CurationState::Completed {
                let progress = crate::curation_import::shelve_progress(
                    sink.clone(),
                    session_id.clone(),
                    request_id.clone(),
                );
                if let Err(error) =
                    crate::curation_import::shelve_items(&workspace, &request_id, None, progress)
                        .await
                {
                    eprintln!("mathscape: curation shelf failed: {error}");
                }
            }
            sink(DialogueUpdate::Curation {
                sandbox_session_id: session_id,
                request_id,
                tool: None,
                status: None,
            });
        });
        Ok(())
    }

    pub(crate) async fn cancel_curation(&self, request_id: &str) -> Result<bool, String> {
        let entry = self
            .curations()
            .get(request_id)
            .map(|slot| (slot.backend, slot.round_id.clone()));
        match entry {
            None => Ok(false),
            Some((backend, round)) => self
                .executor(backend)
                .cancel(&round)
                .await
                .map(|()| true)
                .map_err(|error| error.to_string()),
        }
    }
}

const SHELF_NOTE_ITEMS: usize = 40;

/// `[mathscape.shelf]`: what the curation shelf holds, so ordinary rounds
/// can read it with their own tools. `None` while the shelf is empty.
pub(crate) fn shelf_note(
    store: &SqliteArtifactStore,
    investigation_id: &str,
) -> Option<ContextNote> {
    let entries = store.list_curation_shelf(investigation_id).ok()?;
    if entries.is_empty() {
        return None;
    }
    let items: Vec<Value> = entries
        .iter()
        .take(SHELF_NOTE_ITEMS)
        .map(|entry| {
            let item = &entry.item;
            json!({
                "path": item.shelf_path,
                "source": item.locator,
                "media": item.media,
                "title": item.title,
                "reason": item.reason,
                "focus": item.focus,
                "inquiry_id": entry.inquiry_id,
                "registered_as": item.artifact_id,
            })
        })
        .collect();
    let payload = json!({
        "dir": crate::curation_import::SHELF_DIR,
        "total": entries.len(),
        "items": items,
        "rule": "取材区里的文件在工作区的 shelf/ 下，请使用原生只读文件工具（read / grep / glob / list），在当前后端允许时也可使用只读 shell（rg / cat / ls），路径相对工作区根目录。它们不是来源层材料：不能作为提案证据引用；需要锚定证据时，请用户在取材卡片里把那一项登记为来源材料（registered_as 非空的已登记，可用 material.read 读取）。",
    });
    Some(ContextNote {
        key: "mathscape.shelf".into(),
        text: payload
            .to_string()
            .replace('<', "\\u003c")
            .replace('>', "\\u003e"),
    })
}

/// What the dock shows: every request of the session with its items, and
/// the workspace policy.
pub(crate) fn board(workspace: &Path, session_id: &str) -> Result<Value, String> {
    let store = SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3"))
        .map_err(|e| e.to_string())?;
    let investigation_id = mathscape_mcp::investigation::dialogue_investigation_id(session_id);
    let settings = settings(&store);
    let requests: Vec<Value> = store
        .list_curation_requests(&investigation_id)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|request| {
            let items = store
                .list_curation_items(&request.request_id)
                .unwrap_or_default();
            json!({ "request": request, "items": items })
        })
        .collect();
    Ok(json!({
        "requests": requests,
        "policy": {
            "network": settings.curation_network(),
            "grantScope": settings.curation_grant_scope(),
            "maxItems": settings.curation_max_items(),
            "maxFileBytes": settings.curation_max_file_bytes(),
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(roots: &[&str], network: bool, inquiry: Option<&str>) -> CurationRequest {
        CurationRequest {
            request_id: "r".into(),
            investigation_id: "sandbox:s".into(),
            inquiry_id: inquiry.map(str::to_owned),
            origin: CurationOrigin::Agent,
            roots: roots.iter().map(|r| (*r).to_owned()).collect(),
            urls: vec![],
            queries: vec![],
            network,
            reason: "x".into(),
            state: CurationState::Pending,
            max_items: None,
            max_file_bytes: None,
            round_ref: None,
            summary: None,
            error: None,
            requested_by: "agent".into(),
            created_at: "t".into(),
            decided_at: None,
            finished_at: None,
        }
    }

    #[test]
    fn grants_cover_subdirectories_of_the_same_question_and_network_only_when_granted() {
        let session = vec![SessionGrant {
            root: "/work/attn".into(),
            network: false,
        }];
        let inquiry = vec![CurationGrant {
            grant_id: "g".into(),
            investigation_id: "sandbox:s".into(),
            inquiry_id: "q1".into(),
            root: "/papers".into(),
            network: true,
            granted_at: "t".into(),
        }];
        let allowed = CurationNetworkPolicy::Allowed;
        assert!(covered_by_grants(
            &request(&["/work/attn/nb"], false, None),
            &session,
            &inquiry,
            allowed
        ));
        assert!(!covered_by_grants(
            &request(&["/work/attnx"], false, None),
            &session,
            &inquiry,
            allowed
        ));
        assert!(!covered_by_grants(
            &request(&["/work/attn/../etc"], false, None),
            &session,
            &inquiry,
            allowed
        ));
        assert!(!covered_by_grants(
            &request(&["/work/attn"], true, None),
            &session,
            &inquiry,
            allowed
        ));
        assert!(covered_by_grants(
            &request(&["/papers/a"], true, Some("q1")),
            &session,
            &inquiry,
            allowed
        ));
        assert!(!covered_by_grants(
            &request(&["/papers/a"], false, Some("q2")),
            &session,
            &inquiry,
            allowed
        ));
        assert!(!covered_by_grants(
            &request(&["/papers/a"], true, Some("q1")),
            &session,
            &inquiry,
            CurationNetworkPolicy::Off
        ));
        assert!(!covered_by_grants(
            &request(&["/work/attn"], false, None),
            &[],
            &[],
            allowed
        ));
    }

    #[test]
    fn policy_off_drops_network_and_refuses_web_scope() {
        let scope = NewCurationRequest {
            roots: vec!["/work".into()],
            network: true,
            reason: "x".into(),
            ..Default::default()
        };
        assert!(
            !enforce_policy(&scope, CurationNetworkPolicy::Off)
                .unwrap()
                .network
        );
        let web = NewCurationRequest {
            urls: vec!["https://example.org".into()],
            ..scope.clone()
        };
        assert!(enforce_policy(&web, CurationNetworkPolicy::Off).is_err());
        assert!(
            enforce_policy(&web, CurationNetworkPolicy::Allowed)
                .unwrap()
                .network
        );
    }
}
