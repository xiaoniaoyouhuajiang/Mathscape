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

const CURATION_RULES: &str = concat!(
    "这是一轮取材，不是普通对话：只在批准的目录和联网范围内找回答这个问题所需的材料。",
    "可以使用原生只读文件工具（read / grep / glob / list），在当前后端允许时也可使用只读 shell（rg / cat / ls）翻目录，批准联网时可检索网页。",
    "选材纪律：",
    "（1）区分引子页与一手正文：论文链接优先提交 /html/ 或 /pdf/ 正文，不要只交 /abs/ 摘要壳；大型仓库先找总览/汇总（README、readable/、final_report 等）再补关键代码与输出，不要顺手凑数塞无关数据集主页。",
    "（2）按问题主模式控节奏：unblock 模式聚焦最短因果链，优先总览 + 3–8 份关键一手文件尽快收束；mastery / perspective 可覆盖更完整的章节与对照实现。",
    "（3）用 ingest.propose 提交取材清单与结构化 dossier（premise_note 校准原问题前提偏差或术语错位；sections 按 2–4 个引导性子问题分组 item_indices 与阅读提示；gaps 写清未公开或未找到的缺口；follow_up_questions 给出值得后续追问的延伸问题），Desktop 会据此确定性生成问题导览 INDEX.md。",
    "不要把内容复述成来源，本轮不写地图、不发提案。最后用两三句话告诉用户你找了哪里、挑了什么、还缺什么。"
);

fn clip_detail(raw: &str, max_chars: usize) -> Option<String> {
    let single_line: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if single_line.is_empty() {
        return None;
    }
    let count = single_line.chars().count();
    if count <= max_chars {
        Some(single_line)
    } else {
        let prefix: String = single_line
            .chars()
            .take(max_chars.saturating_sub(1))
            .collect();
        Some(format!("{prefix}…"))
    }
}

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
    let resolved = crate::runtime_env::resolve_program(Path::new("rg"));
    if !resolved.is_file() {
        return None;
    }
    std::fs::canonicalize(resolved)
        .ok()
        .and_then(|rg| rg.parent().map(Path::to_path_buf))
}

fn curation_harness(
    scratch: PathBuf,
    request: &CurationRequest,
    investigation_id: &str,
    mounted_roots: &[PathBuf],
) -> HarnessContext {
    let mut harness = HarnessContext {
        scratch_dir: Some(scratch),
        network: request.network,
        ..HarnessContext::default()
    };
    harness.read_roots = request.roots.iter().map(PathBuf::from).collect();
    for root in mounted_roots {
        if !harness.read_roots.contains(root) {
            harness.read_roots.push(root.clone());
        }
    }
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
    if let Some(path) = crate::runtime_env::enriched_path_string() {
        harness.env.push(("PATH".to_owned(), path));
    }
    harness
}

fn curation_note(store: &SqliteArtifactStore, request: &CurationRequest) -> ContextNote {
    let inquiry = request
        .inquiry_id
        .as_deref()
        .and_then(|id| store.get_inquiry(id).ok().flatten())
        .map(|inquiry| {
            let mut body = json!({
                "inquiry_id": inquiry.inquiry_id,
                "text": inquiry.text,
                "refined_text": inquiry.refined_text,
                "mode": inquiry.mode,
            });
            if let Some(parent) = inquiry
                .parent_id
                .as_deref()
                .and_then(|pid| store.get_inquiry(pid).ok().flatten())
            {
                body["parent"] = json!({
                    "inquiry_id": parent.inquiry_id,
                    "text": parent.text,
                    "refined_text": parent.refined_text,
                });
            }
            body
        });
    let mut approved_directories = request.roots.clone();
    if let Some(inquiry_id) = request.inquiry_id.as_deref()
        && let Ok(mounted) = store.list_effective_inquiry_mounted_roots(inquiry_id)
    {
        for m in mounted {
            if Path::new(&m.root_path).is_dir() && !approved_directories.contains(&m.root_path) {
                approved_directories.push(m.root_path);
            }
        }
    }
    let payload = json!({
        "request_id": request.request_id,
        "origin": request.origin,
        "reason": request.reason,
        "approved_directories": approved_directories,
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
        curation_request_id: Option<&str>,
    ) -> Result<(PathBuf, Option<PathBuf>), String> {
        let sid = session_id.to_owned();
        let req = curation_request_id.map(str::to_owned);
        with_home_str(home, move |home| {
            let view = home.live_session(&sid).map_err(|e| e.to_string())?;
            let workspace = view
                .workspace_root
                .unwrap_or_else(|| home.session_workspace(&sid));
            let scratch = match req.as_deref() {
                Some(request_id) => Some(
                    home.ensure_curation_scratch(&sid, request_id)
                        .map_err(|e| e.to_string())?,
                ),
                None => None,
            };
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
        let (workspace, _) = Self::session_workspace(&home, &session_id, None).await?;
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
        let (workspace, _) = Self::session_workspace(&home, &session_id, None).await?;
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
            detail: None,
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
        let Ok((workspace, _)) = Self::session_workspace(&home, &session_id, None).await else {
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
                    detail: None,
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
        let (workspace, scratch) =
            Self::session_workspace(&home, &session_id, Some(&request.request_id)).await?;
        let scratch = scratch.ok_or_else(|| "未能创建取材临时目录".to_owned())?;
        let db = workspace.join("mathscape.sqlite3");
        let investigation_id = request.investigation_id.clone();
        let backend = self.backend();
        let executor = self.executor(backend);
        let session_key = format!(
            "curation-{session_id}-{}",
            &request.request_id[request.request_id.len().saturating_sub(12)..]
        );
        let (note, mounted_roots) = {
            let store = SqliteArtifactStore::open(&db).map_err(|e| e.to_string())?;
            let roots: Vec<PathBuf> = request
                .inquiry_id
                .as_deref()
                .and_then(|fid| store.list_effective_inquiry_mounted_roots(fid).ok())
                .unwrap_or_default()
                .into_iter()
                .filter_map(|m| {
                    std::fs::canonicalize(&m.root_path)
                        .ok()
                        .filter(|p| p.is_dir())
                })
                .collect();
            (curation_note(&store, &request), roots)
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
                detail: None,
            });
        };
        let started = async {
            executor
                .open_session(SessionSpec {
                    backend,
                    session_key: session_key.clone(),
                    workspace: workspace.clone(),
                    tools_allow: curation_tool_allowlist(),
                    harness: curation_harness(
                        scratch.clone(),
                        &request,
                        &investigation_id,
                        &mounted_roots,
                    ),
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
                let cleanup_home = home.clone();
                let cleanup_sid = session_id.clone();
                let cleanup_req = request.request_id.clone();
                let _ = with_home_str(&cleanup_home, move |home| {
                    home.remove_curation_scratch(&cleanup_sid, &cleanup_req);
                    Ok(())
                })
                .await;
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
            detail: None,
        });

        let this = self.clone();
        let request_id = request.request_id.clone();
        let workspace = workspace.clone();
        let cleanup_home = home.clone();
        tauri::async_runtime::spawn(async move {
            let mut tools: std::collections::HashMap<String, (String, Option<String>)> =
                Default::default();
            let mut last_error: Option<String> = None;
            let mut finished: Option<(CurationState, Option<String>, Option<String>)> = None;
            let step = |tool: String, status: &str, detail: Option<String>| {
                sink(DialogueUpdate::Curation {
                    sandbox_session_id: session_id.clone(),
                    request_id: request_id.clone(),
                    tool: Some(tool),
                    status: Some(status.to_owned()),
                    detail,
                });
            };
            while let Some(event) = stream.next().await {
                match &event.payload {
                    EventPayload::ToolCall(call) => {
                        let detail = clip_detail(&call.args_summary, 72);
                        tools.insert(
                            call.call_id.as_str().to_owned(),
                            (call.tool.clone(), detail.clone()),
                        );
                        step(call.tool.clone(), "running", detail);
                    }
                    EventPayload::ToolResult(result) => {
                        let (tool, detail) = tools
                            .remove(result.call_id.as_str())
                            .unwrap_or_else(|| ("tool".to_owned(), None));
                        let status = serde_json::to_value(result.status)
                            .ok()
                            .and_then(|v| v.as_str().map(str::to_owned))
                            .unwrap_or_else(|| "ok".to_owned());
                        step(tool, &status, detail);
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
            {
                let cleanup_sid = session_id.clone();
                let cleanup_req = request_id.clone();
                let _ = with_home_str(&cleanup_home, move |home| {
                    home.remove_curation_scratch(&cleanup_sid, &cleanup_req);
                    Ok(())
                })
                .await;
            }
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
                detail: None,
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

/// `[mathscape.shelf]`: what the curation shelf holds, prioritizing the
/// currently focused inquiry's dossier (`INDEX.md`, premise calibration) and
/// files first so earlier inquiries cannot push them past the cap.
pub(crate) fn shelf_note(
    store: &SqliteArtifactStore,
    investigation_id: &str,
    focused_inquiry_id: Option<&str>,
) -> Option<ContextNote> {
    let entries = store.list_curation_shelf(investigation_id).ok()?;
    let mut ancestor_ids: Vec<String> = Vec::new();
    if let Some(fid) = focused_inquiry_id {
        let mut cursor = store
            .get_inquiry(fid)
            .ok()
            .flatten()
            .and_then(|inq| inq.parent_id);
        for _ in 0..4 {
            let Some(aid) = cursor else { break };
            if ancestor_ids.contains(&aid) {
                break;
            }
            cursor = store
                .get_inquiry(&aid)
                .ok()
                .flatten()
                .and_then(|inq| inq.parent_id);
            ancestor_ids.push(aid);
        }
    }
    let mounted_roots: Vec<Value> = focused_inquiry_id
        .and_then(|fid| store.list_effective_inquiry_mounted_roots(fid).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|m| Path::new(&m.root_path).is_dir())
        .map(|m| {
            let inherited = focused_inquiry_id.is_some_and(|fid| m.inquiry_id != fid);
            json!({
                "mount_id": m.mount_id,
                "root_path": m.root_path,
                "label": m.label,
                "inherited": inherited,
            })
        })
        .collect();
    if entries.is_empty() && mounted_roots.is_empty() {
        return None;
    }
    let requests = store.list_curation_requests(investigation_id).ok()?;
    let find_req = |target_id: &str| {
        requests
            .iter()
            .rev()
            .find(|r| r.inquiry_id.as_deref() == Some(target_id) && r.index_shelf_path.is_some())
            .or_else(|| {
                requests
                    .iter()
                    .rev()
                    .find(|r| r.inquiry_id.as_deref() == Some(target_id))
            })
    };
    let focused_req = focused_inquiry_id.and_then(find_req);
    let focused_index_path = focused_req.and_then(|r| r.index_shelf_path.clone());
    let focused_premise_note = focused_req
        .and_then(|r| r.dossier.as_ref())
        .and_then(|d| d.premise_note.clone());
    let ancestor_req = ancestor_ids.iter().find_map(|aid| find_req(aid));
    let parent_index_path = ancestor_req.and_then(|r| r.index_shelf_path.clone());
    let parent_premise_note = ancestor_req
        .and_then(|r| r.dossier.as_ref())
        .and_then(|d| d.premise_note.clone());

    let mut ordered: Vec<&mathscape_store_sqlite::ShelfEntry> = Vec::with_capacity(entries.len());
    if let Some(fid) = focused_inquiry_id {
        ordered.extend(
            entries
                .iter()
                .filter(|e| e.inquiry_id.as_deref() == Some(fid)),
        );
        for aid in &ancestor_ids {
            ordered.extend(
                entries
                    .iter()
                    .filter(|e| e.inquiry_id.as_deref() == Some(aid.as_str())),
            );
        }
        ordered.extend(entries.iter().filter(|e| {
            e.inquiry_id.as_deref() != Some(fid)
                && !e
                    .inquiry_id
                    .as_deref()
                    .is_some_and(|eid| ancestor_ids.iter().any(|aid| aid == eid))
        }));
    } else {
        ordered.extend(entries.iter());
    }
    let items: Vec<Value> = ordered
        .into_iter()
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
        "focused_index_path": focused_index_path,
        "focused_premise_note": focused_premise_note,
        "parent_index_path": parent_index_path,
        "parent_premise_note": parent_premise_note,
        "focused_mounted_roots": mounted_roots,
        "items": items,
        "rule": "取材区里的文件在工作区的 shelf/ 下；focused_mounted_roots 列出了当前聚焦问题（含 inherited=true 继承自父问题）以严格只读方式挂载的本地目录（不可写入，也不可修改其文件）。若 focused_index_path 或 parent_index_path 非空，回答前请先用原生只读文件工具（read / grep / glob / list，或在当前后端允许时用只读 shell）或 material.grep(include_shelf=true) 阅读该 INDEX.md 导览，再按需精读 shelf/ 或挂载目录中的具体文件。它们都不是来源层材料：不能作为提案证据引用；需要沉淀到长期档案时可请用户冻结到 shelf/，需要锚定正式地图证据时请用户登记为来源材料（registered_as 非空的已登记，可用 material.read 读取）。",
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
            dossier: None,
            index_shelf_path: None,
            requested_by: "agent".into(),
            created_at: "t".into(),
            decided_at: None,
            finished_at: None,
        }
    }

    fn abs(path: &str) -> String {
        #[cfg(windows)]
        {
            format!("C:{path}")
        }
        #[cfg(not(windows))]
        {
            path.to_owned()
        }
    }

    #[test]
    fn grants_cover_subdirectories_of_the_same_question_and_network_only_when_granted() {
        let work_attn = abs("/work/attn");
        let work_attn_nb = abs("/work/attn/nb");
        let work_attnx = abs("/work/attnx");
        let work_attn_up = abs("/work/attn/../etc");
        let papers = abs("/papers");
        let papers_a = abs("/papers/a");
        let session = vec![SessionGrant {
            root: work_attn.clone(),
            network: false,
        }];
        let inquiry = vec![CurationGrant {
            grant_id: "g".into(),
            investigation_id: "sandbox:s".into(),
            inquiry_id: "q1".into(),
            root: papers,
            network: true,
            granted_at: "t".into(),
        }];
        let allowed = CurationNetworkPolicy::Allowed;
        assert!(covered_by_grants(
            &request(&[&work_attn_nb], false, None),
            &session,
            &inquiry,
            allowed
        ));
        assert!(!covered_by_grants(
            &request(&[&work_attnx], false, None),
            &session,
            &inquiry,
            allowed
        ));
        assert!(!covered_by_grants(
            &request(&[&work_attn_up], false, None),
            &session,
            &inquiry,
            allowed
        ));
        assert!(!covered_by_grants(
            &request(&[&work_attn], true, None),
            &session,
            &inquiry,
            allowed
        ));
        assert!(covered_by_grants(
            &request(&[&papers_a], true, Some("q1")),
            &session,
            &inquiry,
            allowed
        ));
        assert!(!covered_by_grants(
            &request(&[&papers_a], false, Some("q2")),
            &session,
            &inquiry,
            allowed
        ));
        assert!(!covered_by_grants(
            &request(&[&papers_a], true, Some("q1")),
            &session,
            &inquiry,
            CurationNetworkPolicy::Off
        ));
        assert!(!covered_by_grants(
            &request(&[&work_attn], false, None),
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

    #[test]
    fn shelf_note_surfaces_focused_mounted_roots_even_when_shelf_is_empty() {
        use mathscape_store_sqlite::{InquiryMode, NewInquiry};

        let dir = tempfile::tempdir().unwrap();
        let mounted_dir = dir.path().join("local_repo");
        std::fs::create_dir_all(&mounted_dir).unwrap();
        let db = dir.path().join("mathscape.sqlite3");
        let mut store = SqliteArtifactStore::prepare(&db).unwrap();
        let inq = store
            .create_inquiry(
                "mathscape:inquiry/mnt",
                &NewInquiry {
                    text: "分析本地实验日志".into(),
                    refined_text: None,
                    mode: InquiryMode::Unblock,
                    parent_id: None,
                    anchors: vec![],
                },
                "mathscape-desktop-user",
                "t0",
            )
            .unwrap();
        store
            .mount_inquiry_root(
                "mathscape:mount/m1",
                &inq.inquiry_id,
                &mounted_dir.display().to_string(),
                Some("实验代码"),
                "t1",
            )
            .unwrap();

        // Unfocused: nothing on shelf and no focused mounts -> None.
        assert!(shelf_note(&store, "sandbox:s", None).is_none());

        // Focused on the inquiry with an active mount -> emits [mathscape.shelf] with focused_mounted_roots.
        let note = shelf_note(&store, "sandbox:s", Some(&inq.inquiry_id)).expect("shelf note");
        assert_eq!(note.key, "mathscape.shelf");
        assert!(note.text.contains("focused_mounted_roots"), "{}", note.text);
        assert!(note.text.contains("实验代码"), "{}", note.text);

        // Sub-inquiry inherits parent's mounted root with inherited=true even when its own shelf is empty.
        let child = store
            .create_inquiry(
                "mathscape:inquiry/mnt-child",
                &NewInquiry {
                    text: "聚焦其中某段标定代码".into(),
                    refined_text: None,
                    mode: InquiryMode::Mastery,
                    parent_id: Some(inq.inquiry_id.clone()),
                    anchors: vec![],
                },
                "mathscape-desktop-user",
                "t2",
            )
            .unwrap();
        let child_note =
            shelf_note(&store, "sandbox:s", Some(&child.inquiry_id)).expect("child shelf note");
        let parsed: Value = serde_json::from_str(&child_note.text).unwrap();
        let roots = parsed["focused_mounted_roots"].as_array().unwrap();
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0]["label"], "实验代码");
        assert_eq!(roots[0]["inherited"], true);
    }
}
