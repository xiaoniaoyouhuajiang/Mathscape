//! S1 dialogue shell over a sandbox session (docs/sandbox-flow.md §4.2, §5 S1).
//!
//! One user message = one `agent_events v0` round on the selected local
//! executor ([`CodexExecutor`] or [`OpenCodeExecutor`]), with Mathscape MCP
//! tools mounted against the session's *isolated copy* (never the checkpoint,
//! never the mother workspace). Workflow is "diluted" to chat: there is no
//! planner and no propose/accept; Mathscape MCP tools stay read-only (T2).
//!
//! The harness itself runs under a per-session permission profile
//! ([`round_harness`]): it may read the workspace copy, the versioned skill
//! pack and the managed Lean profile, and write only the session's
//! `scratch/` (drafts). OpenCode uses approval-layer checks, not OS enforcement;
//! its isolation is weaker than Codex's, and shell/network tools are disabled.
//! Each round's harness context
//! (skill version + hash, grants, Lean profile root) is appended to the
//! session's `harness.jsonl`.
//!
//! Each sandbox session has one long-lived Codex app-server (a harness
//! session keyed by the sandbox session id; tool allow-list fixed per
//! session) and each dialogue thread is one persistent Codex thread
//! (docs/codex-session-persistence.md). The thread binding lives in
//! `session.json`, a copy of the rollout in `harness/codex/`, so a resumed
//! or moved session continues the same agent context; only when the harness
//! cannot reload the thread is the context rebuilt from recent transcript
//! lines ([`build_dialogue_prompt`]) and the dialogue shows 「上下文已降级」.
//! Per-turn notes (first-turn skill read, workspace moved, tool/skill
//! updated, 「自上轮以来工作区变化」) go into a separate context item
//! ([`crate::sandbox_continuity`]). 「新对话」 opens another thread on the
//! same isolated copy: the agent context starts empty, workspace state
//! carries over (docs/sandbox-flow.md §3.5). Everything the round produces stays inside the
//! session directory: `transcript.jsonl` (user / agent / system lines) and
//! `events.jsonl` (the raw event stream). The UI receives the same events
//! live on [`DIALOGUE_EVENT`]; it never shows a reply that did not come from
//! the event stream (`turn_end` + [`AgentExecutor::final_text`]).

use std::{
    collections::{HashMap, HashSet},
    env,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use futures::StreamExt;
use mathscape_agent::{
    AgentBackend, AgentEffort, AgentExecutor, AgentModel, CODEX_PREFIX_VERSION, CapabilityProbe,
    CodexConfig, CodexExecutor, ContextNote, EventPayload, HarnessContext, LoadThread,
    OpenCodeConfig, OpenCodeExecutor, Prompt, RoundId, SessionSpec, SystemCommandRunner,
    ThreadBinding, ThreadContinuity, TurnOutcome,
};
use mathscape_sandbox::{
    DialogueThread, DialogueThreadPatch, HarnessThreadBinding, MAX_MESSAGE_CHARS, SandboxError,
    SandboxHome, TranscriptEntry, TranscriptRole, build_dialogue_prompt,
};
use mathscape_store_sqlite::{PendingQuestionAnswer, PendingQuestionRecord};
use mathscape_tool_lean::{LEAN_PROFILE_ROOT_ENV, discover_profile_root};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, State};

use crate::sandbox::SandboxState;
use crate::sandbox_continuity::{
    NoteInputs, WorkspaceDigest, context_notes, digest_workspace, keep_rollout_copy, load_digest,
    save_digest,
};
use crate::skill_pack::{SkillPack, load_worknet_skill, locate_skills_root};

mod curation;

/// Codex CLI used for dialogue rounds (default `codex` on `PATH`).
pub(crate) const CODEX_PROGRAM_ENVIRONMENT_VARIABLE: &str = "MATHSCAPE_CODEX_PROGRAM";
/// `mathscape` CLI that Codex spawns as `mathscape mcp` (default: the binary
/// beside this executable if present, else `mathscape` on `PATH`). Setting
/// this variable always wins over the sibling binary. `tauri dev` / `tauri
/// build` build the sibling first (`beforeDevCommand` / `beforeBuildCommand`
/// in `tauri.conf.json` run `cargo build -p mathscape-cli [--release]`).
pub(crate) const MCP_PROGRAM_ENVIRONMENT_VARIABLE: &str = "MATHSCAPE_MCP_PROGRAM";
/// Tauri event carrying [`DialogueUpdate`]s.
pub(crate) const DIALOGUE_EVENT: &str = "sandbox://dialogue";
/// Tauri event carrying ephemeral [`SideAskUpdate`]s ("问小π这一步 · 不入主线").
pub(crate) const SIDE_ASK_EVENT: &str = "sandbox://side-ask";
const MAX_SIDE_ASK_QUESTION_CHARS: usize = 4_000;
const MAX_SIDE_ASK_CONTEXT_CHARS: usize = 8_000;
const MAX_SIDE_ASK_HISTORY_TURNS: usize = 6;
const MAX_SIDE_ASK_HISTORY_CHARS: usize = 6_000;
const MAX_SIDE_ASK_MAIN_EXCERPT_CHARS: usize = 3_000;
static NEXT_SIDE_ASK_ID: AtomicU64 = AtomicU64::new(1);

const SIDE_ASK_DEVELOPER_INSTRUCTIONS: &str = concat!(
    "这是 Mathscape「问小π这一步 · 不入主线」的临时侧边答疑回合（ephemeral）。",
    "本回合不会写入主对话记录，不会修改工作区或地图，也不会影响主线后续推理。\n",
    "回答要求：\n",
    "1. 紧扣 `<mathscape_turn_context>` 中给出的当前数学场景步骤 / 3D 参数快照与用户的具体疑问，直接讲清为什么与直觉；行内公式用 `$...$`，独立公式用 `$$...$$`。\n",
    "2. 简明聚焦，不要从头复述整场推导；若用户只问一个符号、系数或几何现象，直击该点即可。\n",
    "3. 优先依据已提供的步骤快照与主线背景直接作答；仅当用户追问改数值验算或核对原文且当前信息不足时，才按需调用只读工具（如 `sage.probe`、`scene.get`、`workspace.search`）。\n",
    "4. 严禁提议修改地图、严禁发起 `user.ask`、严禁构造新场景。"
);
const OPENCODE_PROGRAM_ENVIRONMENT_VARIABLE: &str = "MATHSCAPE_OPENCODE_PROGRAM";
const BACKEND_ENVIRONMENT_VARIABLE: &str = "MATHSCAPE_AGENT_BACKEND";

fn parse_backend(value: &str) -> Result<AgentBackend, String> {
    match value.trim() {
        "codex" => Ok(AgentBackend::Codex),
        "opencode" => Ok(AgentBackend::OpenCode),
        _ => Err(format!("不支持的执行器：{value}")),
    }
}

fn backend_name(backend: AgentBackend) -> &'static str {
    match backend {
        AgentBackend::OpenCode => "OpenCode",
        _ => "Codex",
    }
}

/// Live update for the dialogue view.
/// Blocking-side result of [`SandboxDialogueState::status`].
#[derive(Default)]
struct StatusSnapshot {
    backends: Vec<BackendStatus>,
    probes: Vec<CapabilityProbe>,
    model: Option<String>,
    models: Vec<AgentModel>,
    model_selection: bool,
    effort: Option<String>,
    efforts: Vec<AgentEffort>,
    effort_selection: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingQuestionView {
    pub question_id: String,
    pub round_id: String,
    pub thread_id: String,
    pub question: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
    pub ink_requested: bool,
    pub state: String,
    pub created_at: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxInkSnapshotChoice {
    pub snapshot_id: String,
    pub document_id: String,
    pub document_title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DialogueUpdate {
    /// One `agent_events v0` event, verbatim.
    AgentEvent {
        sandbox_session_id: String,
        event: Value,
    },
    /// Transient assistant text delta (coalesced in memory; never persisted to `events.jsonl`).
    TextDelta {
        sandbox_session_id: String,
        round_id: String,
        thread_id: String,
        delta: String,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        reset: bool,
    },
    /// A transcript line was appended (user message, agent reply, system note).
    Transcript {
        sandbox_session_id: String,
        entry: TranscriptEntry,
    },
    /// Updated `user.ask` pending question list (emitted when questions change or a round ends).
    PendingQuestions {
        sandbox_session_id: String,
        pending_questions: Vec<PendingQuestionView>,
        ink_snapshots: Vec<SandboxInkSnapshotChoice>,
    },
    /// A round was started by a handwritten submission (tablet or desktop
    /// ink view) rather than by the dialogue panel's own send.
    RoundStarted {
        sandbox_session_id: String,
        round_id: String,
        thread_id: String,
        source: String,
    },
    /// The round's event pump stopped; the session accepts a new message.
    RoundFinished {
        sandbox_session_id: String,
        round_id: String,
    },
    /// A curation request changed (created, approved, running, finished,
    /// new items), or its round used a tool (`tool` + `status` + optional `detail`).
    Curation {
        sandbox_session_id: String,
        request_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        tool: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        status: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
}

pub(crate) type Sink = Arc<dyn Fn(DialogueUpdate) + Send + Sync>;

/// One prior ephemeral Q&A turn in the same scene side-ask drawer.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SideAskTurn {
    pub question: String,
    pub answer: String,
}

/// Request payload for an ephemeral "问小π这一步" side-ask anchored to a scene step/state.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SideAskRequest {
    pub scene_id: String,
    pub scene_title: String,
    pub scene_kind: String,
    pub focus_label: String,
    pub step_context: String,
    pub question: String,
    #[serde(default)]
    pub history: Vec<SideAskTurn>,
}

/// Returned immediately by `sandbox_side_ask`; progress and completion arrive on [`SIDE_ASK_EVENT`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SideAskStarted {
    pub ask_id: String,
    pub backend: &'static str,
}

/// Live update emitted on [`SIDE_ASK_EVENT`] for one ephemeral side-ask round.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SideAskUpdate {
    ToolStep {
        sandbox_session_id: String,
        ask_id: String,
        tool: String,
        status: String,
    },
    Finished {
        sandbox_session_id: String,
        ask_id: String,
        outcome: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        answer: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
}

pub(crate) type SideAskSink = Arc<dyn Fn(SideAskUpdate) + Send + Sync>;

/// A curation round in flight (cancel / close).
struct ActiveCuration {
    backend: AgentBackend,
    round_id: RoundId,
}

struct ActiveSideAsk {
    sandbox_session_id: String,
    session_key: String,
    backend: AgentBackend,
    round_id: Option<RoundId>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatus {
    pub backend: &'static str,
    pub codex_program: PathBuf,
    pub program: PathBuf,
    pub backends: Vec<BackendStatus>,
    pub backend_selection: bool,
    pub mcp_program: PathBuf,
    pub tools: Vec<String>,
    pub probes: Vec<CapabilityProbe>,
    pub available: bool,
    /// Current model id from the adapter (`AgentExecutor::current_model`).
    pub model: Option<String>,
    /// Selectable models from the adapter (`list_models`). Empty when unsupported.
    pub models: Vec<AgentModel>,
    /// True when the selected adapter implements model selection.
    pub model_selection: bool,
    /// Reasoning effort the next round will use (`AgentExecutor::current_effort`).
    pub effort: Option<String>,
    /// Efforts the current model advertises (`list_efforts(None)`). Empty when
    /// the catalog says nothing for this model.
    pub efforts: Vec<AgentEffort>,
    /// True when the selected adapter implements effort selection.
    pub effort_selection: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendStatus {
    pub backend: &'static str,
    pub program: PathBuf,
    pub available: bool,
    pub probes: Vec<CapabilityProbe>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionDialogue {
    pub sandbox_session_id: String,
    /// Every thread's lines in write order (each carries `thread_id`).
    pub transcript: Vec<TranscriptEntry>,
    /// Threads in creation order; all share the session's isolated copy.
    pub threads: Vec<DialogueThread>,
    /// The only thread that accepts new messages; others are read-only.
    pub active_thread_id: String,
    pub events: Vec<Value>,
    /// Round currently streaming for this session, if any.
    pub active_round_id: Option<String>,
    /// Open `state = 'pending'` clarification questions for this session.
    pub pending_questions: Vec<PendingQuestionView>,
    /// Candidate ink snapshots from the session copy when a pending question sets `ink_requested`.
    pub ink_snapshots: Vec<SandboxInkSnapshotChoice>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendOutcome {
    pub round_id: String,
    pub user_entry: TranscriptEntry,
    pub active_thread_id: String,
    pub pending_questions: Vec<PendingQuestionView>,
    pub ink_snapshots: Vec<SandboxInkSnapshotChoice>,
}

#[derive(Clone)]
pub(crate) struct SandboxDialogueState {
    inner: Arc<Inner>,
}

struct Inner {
    executor: Arc<dyn AgentExecutor>,
    opencode: Arc<dyn AgentExecutor>,
    opencode_program: PathBuf,
    selected: Mutex<AgentBackend>,
    backend_override: Option<AgentBackend>,
    backend_file: PathBuf,
    round_backends: Mutex<HashMap<RoundId, AgentBackend>>,
    codex_program: PathBuf,
    mcp_program: PathBuf,
    /// One round at a time per session. `None` = reserved, round starting.
    active: Mutex<HashMap<String, Option<RoundId>>>,
    /// Ephemeral side-ask rounds (`ask_id` -> slot), isolated from main `active`.
    side_asks: Mutex<HashMap<String, ActiveSideAsk>>,
    /// Sandbox sessions with an open harness session (app-server).
    opened: Mutex<HashSet<String>>,
    /// The read-only roots each opened harness session was started with; if a
    /// turn's focused inquiry changes its mounted roots, the app-server is
    /// cleanly recycled so read permissions stay exact (never stale or leaked).
    opened_read_roots: Mutex<HashMap<String, Vec<PathBuf>>>,
    /// The question the user has in focus per sandbox session (the dock's
    /// capsule). Every round kind carries it as `mathscape.inquiry_focus`,
    /// including handwritten turns that come from the tablet.
    inquiry_focus: Mutex<HashMap<String, String>>,
    /// Curation grants that last for this app session (per investigation).
    curation_grants: Mutex<HashMap<String, Vec<curation::SessionGrant>>>,
    /// Curation rounds in flight, by request id.
    curations: Mutex<HashMap<String, ActiveCuration>>,
}

/// Everything `send` gathers under the sandbox lock before talking to Codex.
struct Prepared {
    backend: AgentBackend,
    workspace: PathBuf,
    user_entry: TranscriptEntry,
    thread: String,
    dialogue_thread: Option<DialogueThread>,
    later_thread: bool,
    history: Vec<TranscriptEntry>,
    harness: HarnessContext,
    harness_record: Value,
    round_file: PathBuf,
    state_dir: PathBuf,
    skill: Option<SkillPack>,
    before: Option<WorkspaceDigest>,
    now: Option<WorkspaceDigest>,
    extra_notes: Vec<ContextNote>,
    /// Next `mathscape.review_delta` watermark to persist only after the turn
    /// actually completes (so failed startup or failed turns never lose deltas).
    review_delta_cursor: Option<crate::review_delta::ReviewDeltaCursor>,
    /// PNGs sent as images of this user turn (handwritten submissions).
    images: Vec<PathBuf>,
    pending_questions: Vec<PendingQuestionView>,
    ink_snapshots: Vec<SandboxInkSnapshotChoice>,
}

enum Submission {
    FreeMessage {
        text: String,
        /// The user's focused inquiry (learner layer), sent as turn context.
        inquiry_id: Option<String>,
    },
    QuestionAnswer {
        question_id: String,
        text: Option<String>,
        selected_option: Option<String>,
        ink_snapshot_ref: Option<String>,
    },
    /// Handwritten clips + posture. Unlike `FreeMessage` it never settles
    /// open `user.ask` questions.
    PiInkTurn {
        request: crate::pi_turn::PiTurnRequest,
    },
    /// "讲给小π听": one of the user's demonstration receipts, heard with the
    /// `feynman_align` posture. Never settles open `user.ask` questions.
    ReceiptListen { receipt_id: String },
}

/// Mathscape MCP tools mounted in sandbox rounds. Proposal writes are safe
/// because they only create staged versions in the isolated copy; the
/// Desktop-only accept/discard commands remain outside MCP.
/// The skill's runtime-capabilities sandbox section must list exactly these
/// (checked by `skill_pack` tests).
pub(crate) fn sandbox_tool_allowlist() -> Vec<String> {
    mathscape_mcp::tools::TOOL_NAMES
        .iter()
        .filter(|name| {
            **name != mathscape_mcp::tools::ARTIFACT_STAGE
                && **name != mathscape_mcp::tools::INGEST_PROPOSE
        })
        .map(|name| (*name).to_owned())
        .collect()
}

/// Strictly read-only MCP tool subset mounted for ephemeral side-asks
/// ("问小π这一步 · 不入主线"). Never mounts proposal, `user.ask`, staging, or
/// scene-creation tools so side-asks cannot mutate session state or main thread.
pub(crate) fn side_ask_tool_allowlist() -> Vec<String> {
    [
        mathscape_mcp::tools::SCENE_GET,
        mathscape_mcp::tools::SKETCH_GET,
        mathscape_mcp::tools::SAGE_PROBE,
        mathscape_mcp::tools::SAGE_DOCS,
        mathscape_mcp::tools::INQUIRY_LIST,
        mathscape_mcp::tools::WORKSPACE_SEARCH,
        mathscape_mcp::tools::GRAPH_GET,
        mathscape_mcp::tools::GRAPH_NEIGHBORHOOD,
        mathscape_mcp::tools::MATERIAL_READ,
        mathscape_mcp::tools::MATERIAL_GREP,
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

fn truncate_chars_with_ellipsis(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_owned();
    }
    let prefix: String = trimmed.chars().take(max_chars).collect();
    format!("{prefix}…")
}

fn build_side_ask_harness() -> HarnessContext {
    let mut harness = HarnessContext {
        instructions: Some(SIDE_ASK_DEVELOPER_INSTRUCTIONS.to_owned()),
        ..HarnessContext::default()
    };
    for sage_var in ["MATHSCAPE_SAGE_BINARY", "MATHSCAPE_SAGE_PYTHON"] {
        if let Ok(value) = env::var(sage_var)
            && !value.trim().is_empty()
        {
            harness.env.push((sage_var.to_owned(), value));
        }
    }
    if let Some(path) = crate::runtime_env::enriched_path_string() {
        harness.env.push(("PATH".to_owned(), path));
    }
    harness
}

fn build_side_ask_notes(
    request: &SideAskRequest,
    main_history: &[TranscriptEntry],
) -> Vec<ContextNote> {
    let mut notes = Vec::new();
    let scene_block = format!(
        "场景标题：{}\n场景类型：{}\n场景 ID：{}\n当前锚点：{}\n\n当前步骤/状态快照：\n{}",
        truncate_chars_with_ellipsis(&request.scene_title, 240),
        truncate_chars_with_ellipsis(&request.scene_kind, 64),
        truncate_chars_with_ellipsis(&request.scene_id, 160),
        truncate_chars_with_ellipsis(&request.focus_label, 240),
        truncate_chars_with_ellipsis(&request.step_context, MAX_SIDE_ASK_CONTEXT_CHARS),
    );
    notes.push(ContextNote {
        key: "mathscape.side_ask_scene".to_owned(),
        text: scene_block,
    });

    // Read-only recent excerpt of the active main dialogue thread for background context.
    let mut main_lines: Vec<String> = Vec::new();
    let mut main_budget = MAX_SIDE_ASK_MAIN_EXCERPT_CHARS;
    for entry in main_history.iter().rev() {
        let who = match entry.role {
            TranscriptRole::User => "用户",
            TranscriptRole::Agent => "小π",
            TranscriptRole::System => continue,
        };
        let line = format!("[{who}] {}", entry.text.trim());
        let cost = line.chars().count();
        if cost > main_budget {
            if main_lines.is_empty() && main_budget > 60 {
                main_lines.push(truncate_chars_with_ellipsis(&line, main_budget));
            }
            break;
        }
        main_budget -= cost;
        main_lines.push(line);
    }
    if !main_lines.is_empty() {
        main_lines.reverse();
        notes.push(ContextNote {
            key: "mathscape.main_thread_excerpt".to_owned(),
            text: format!(
                "主线对话近期背景（只读参考，本轮问答不会写回主线）：\n{}",
                main_lines.join("\n")
            ),
        });
    }

    // Prior ephemeral turns within this same scene side-ask drawer.
    let mut side_lines: Vec<String> = Vec::new();
    let mut side_budget = MAX_SIDE_ASK_HISTORY_CHARS;
    for turn in request
        .history
        .iter()
        .rev()
        .take(MAX_SIDE_ASK_HISTORY_TURNS)
    {
        let q = turn.question.trim();
        let a = turn.answer.trim();
        if q.is_empty() || a.is_empty() {
            continue;
        }
        let block = format!("[临时追问] {q}\n[小π回答] {a}");
        let cost = block.chars().count();
        if cost > side_budget {
            break;
        }
        side_budget -= cost;
        side_lines.push(block);
    }
    if !side_lines.is_empty() {
        side_lines.reverse();
        notes.push(ContextNote {
            key: "mathscape.side_ask_history".to_owned(),
            text: format!(
                "本场景临时侧边答疑前几轮（不入主线）：\n{}",
                side_lines.join("\n\n")
            ),
        });
    }

    notes
}

/// Harness grants for one sandbox round and the line recorded in
/// `harness.jsonl`.
///
/// The Lean profile root is resolved from the *checkpoint* (the real
/// workspace): the session copy has no parent `.mathscape/lean/profiles`.
/// It is passed as `MATHSCAPE_LEAN_PROFILE_ROOT` to the Codex child (and on
/// to the MCP child) and granted read-only to harness tools.
#[cfg(test)]
pub(crate) fn round_harness(
    checkpoint_root: Option<&Path>,
    scratch: PathBuf,
    tools: &[String],
) -> (HarnessContext, Value) {
    round_harness_for_investigation(checkpoint_root, scratch, tools, None)
}

/// Same permission profile with a durable investigation binding. The
/// generated Codex round remains a separate execution token; the MCP child
/// receives this value through the explicit forwarded environment seam.
#[cfg(test)]
pub(crate) fn round_harness_for_investigation(
    checkpoint_root: Option<&Path>,
    scratch: PathBuf,
    tools: &[String],
    investigation_id: Option<&str>,
) -> (HarnessContext, Value) {
    round_harness_for_inquiry(checkpoint_root, scratch, tools, investigation_id, &[], None)
}

/// Same permission profile with optional problem-level read-only mounted roots
/// and a per-turn live focused-inquiry file for MCP archive auto-indexing.
pub(crate) fn round_harness_for_inquiry(
    checkpoint_root: Option<&Path>,
    scratch: PathBuf,
    tools: &[String],
    investigation_id: Option<&str>,
    mounted_roots: &[PathBuf],
    focus_file: Option<&Path>,
) -> (HarnessContext, Value) {
    let mut harness = HarnessContext {
        scratch_dir: Some(scratch.clone()),
        ..HarnessContext::default()
    };
    let lean = discover_profile_root(checkpoint_root).filter(|found| found.root.is_dir());
    if let Some(found) = &lean {
        harness.read_roots.push(found.root.clone());
        harness.env.push((
            LEAN_PROFILE_ROOT_ENV.to_owned(),
            found.root.display().to_string(),
        ));
    }
    for root in mounted_roots {
        if root.is_dir() && !harness.read_roots.contains(root) {
            harness.read_roots.push(root.clone());
        }
    }
    if let Some(focus_file) = focus_file {
        harness.env.push((
            "MATHSCAPE_FOCUSED_INQUIRY_FILE".to_owned(),
            focus_file.display().to_string(),
        ));
    }
    // Resident Loogle socket (the desktop owns the process; the per-round MCP
    // child only connects to it). Absent: mathlib.search stays one-shot.
    let loogle_socket = crate::loogle_host::round_env();
    if let Some(entry) = loogle_socket.clone() {
        harness.env.push(entry);
    }
    for sage_var in ["MATHSCAPE_SAGE_BINARY", "MATHSCAPE_SAGE_PYTHON"] {
        if let Ok(value) = env::var(sage_var)
            && !value.trim().is_empty()
        {
            harness.env.push((sage_var.to_owned(), value));
        }
    }
    if let Some(path) = crate::runtime_env::enriched_path_string() {
        harness.env.push(("PATH".to_owned(), path));
    }
    if let Some(investigation_id) = investigation_id.filter(|value| !value.trim().is_empty()) {
        harness.env.push((
            "MATHSCAPE_INVESTIGATION_ID".to_owned(),
            investigation_id.to_owned(),
        ));
    }
    let skill = locate_skills_root().map(|root| load_worknet_skill(&root));
    let skill_record = match &skill {
        Some(Ok(pack)) => {
            harness.skill_roots.push(pack.root.clone());
            harness.instructions = Some(pack.instructions());
            json!({
                "name": pack.name,
                "version": pack.version,
                "tool_schema_version": pack.tool_schema_version,
                "sha256": pack.sha256,
                "path": pack.dir,
            })
        }
        Some(Err(problem)) => json!({ "problem": problem }),
        None => json!({ "problem": "未找到 skill 目录（可设置 MATHSCAPE_SKILLS_ROOT）" }),
    };
    let record = json!({
        "schema": "mathscape.sandbox_harness.v0",
        "permission_profile": "mathscape-session",
        "skill": skill_record,
        "lean_profile_root": lean,
        "loogle_resident_socket": loogle_socket.map(|(_, path)| path),
        "investigation_id": investigation_id,
        "read_roots": harness.read_roots,
        "skill_roots": harness.skill_roots,
        "scratch": scratch,
        "network": false,
        "tools": tools,
    });
    (harness, record)
}

fn env_path(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum McpProgramSource {
    EnvOverride,
    ExecutableSibling,
    PathFallback,
}

pub(crate) fn resolve_mcp_program_with_source() -> (PathBuf, McpProgramSource) {
    if let Some(path) = env_path(MCP_PROGRAM_ENVIRONMENT_VARIABLE) {
        return (path, McpProgramSource::EnvOverride);
    }
    let file = format!("mathscape{}", env::consts::EXE_SUFFIX);
    if let Some(sibling) = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(&file)))
        .filter(|candidate| candidate.is_file())
    {
        return (sibling, McpProgramSource::ExecutableSibling);
    }
    (PathBuf::from("mathscape"), McpProgramSource::PathFallback)
}

fn default_mcp_program() -> PathBuf {
    resolve_mcp_program_with_source().0
}

async fn with_home<T, F>(home: &Arc<Mutex<SandboxHome>>, work: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&SandboxHome) -> Result<T, SandboxError> + Send + 'static,
{
    with_home_str(home, move |home| {
        work(home).map_err(|error| error.to_string())
    })
    .await
}

async fn with_home_str<T, F>(home: &Arc<Mutex<SandboxHome>>, work: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&SandboxHome) -> Result<T, String> + Send + 'static,
{
    let home = Arc::clone(home);
    tauri::async_runtime::spawn_blocking(move || {
        let home = home
            .lock()
            .map_err(|_| "沙箱状态锁已损坏，请重启应用".to_owned())?;
        work(&home)
    })
    .await
    .map_err(|error| format!("sandbox dialogue worker failed: {error}"))?
}

fn open_or_upgrade_session_store(
    workspace: &Path,
) -> Result<Option<mathscape_store_sqlite::SqliteArtifactStore>, String> {
    let db = workspace.join("mathscape.sqlite3");
    if !db.is_file() {
        return Ok(None);
    }
    mathscape_store_sqlite::SqliteArtifactStore::prepare(&db)
        .map(Some)
        .map_err(|error| format!("升级沙箱副本数据库失败：{error}"))
}

fn resolve_question_thread_id(
    transcript: &[TranscriptEntry],
    active_thread_id: &str,
    round_id: &str,
) -> String {
    transcript
        .iter()
        .rev()
        .find(|entry| entry.round_id.as_deref() == Some(round_id))
        .map(|entry| entry.thread().to_owned())
        .unwrap_or_else(|| active_thread_id.to_owned())
}

fn collect_session_questions_and_ink(
    store: Option<&mathscape_store_sqlite::SqliteArtifactStore>,
    session_id: &str,
    transcript: &[TranscriptEntry],
    active_thread_id: &str,
) -> (Vec<PendingQuestionView>, Vec<SandboxInkSnapshotChoice>) {
    let Some(store) = store else {
        return (Vec::new(), Vec::new());
    };
    let investigation_id = mathscape_mcp::investigation::dialogue_investigation_id(session_id);
    let pending_questions: Vec<PendingQuestionView> = store
        .list_pending_questions(&investigation_id, true)
        .unwrap_or_default()
        .into_iter()
        .map(|q| PendingQuestionView {
            question_id: q.question_id,
            thread_id: resolve_question_thread_id(transcript, active_thread_id, &q.round_id),
            round_id: q.round_id,
            question: q.question,
            options: q.options,
            ink_requested: q.ink_requested,
            state: q.state,
            created_at: q.created_at,
        })
        .collect();
    let mut ink_snapshots = Vec::new();
    if pending_questions.iter().any(|q| q.ink_requested)
        && let Ok(docs) = store.list_ink_documents()
    {
        for doc in docs.into_iter().filter(|doc| doc.snapshot_count > 0) {
            if let Ok(snaps) = store.list_ink_snapshots(&doc.document_id) {
                for snap in snaps {
                    ink_snapshots.push(SandboxInkSnapshotChoice {
                        snapshot_id: snap.snapshot_id,
                        document_id: doc.document_id.clone(),
                        document_title: doc.title.clone(),
                        label: snap.label,
                        created_at: snap.created_at,
                    });
                }
            }
        }
        ink_snapshots.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    }
    (pending_questions, ink_snapshots)
}

fn read_session_questions_and_ink(
    home: &SandboxHome,
    session_id: &str,
    transcript: &[TranscriptEntry],
    active_thread_id: &str,
) -> (Vec<PendingQuestionView>, Vec<SandboxInkSnapshotChoice>) {
    let workspace = home
        .live_session(session_id)
        .ok()
        .and_then(|view| view.workspace_root)
        .unwrap_or_else(|| home.session_workspace(session_id));
    let store = open_or_upgrade_session_store(&workspace)
        .map_err(|error| eprintln!("mathscape: {error}"))
        .ok()
        .flatten();
    collect_session_questions_and_ink(store.as_ref(), session_id, transcript, active_thread_id)
}

fn trim_non_empty(value: Option<String>) -> Option<String> {
    value.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

fn format_answer_user_bubble(
    selected_option: Option<&str>,
    note_text: Option<&str>,
    ink_snapshot_ref: Option<&str>,
) -> String {
    let mut lines = Vec::new();
    if let Some(opt) = selected_option {
        lines.push(format!("【确认：{opt}】"));
    }
    if let Some(note) = note_text {
        lines.push(note.to_owned());
    }
    if let Some(snap) = ink_snapshot_ref {
        lines.push(format!("（演算快照：{snap}）"));
    }
    lines.join("\n")
}

/// Creates an immutable InkSnapshot + `InquiryReceipt(form: Ink)` for a
/// handwritten Pi submission (`save_as_receipt: true`) anchored to `inquiry_id`.
fn record_pi_ink_receipt(
    workspace: &Path,
    inquiry_id: &str,
    request: &crate::pi_turn::PiTurnRequest,
) -> Result<String, String> {
    let snapshot = crate::ink::create_ink_snapshot_at(
        workspace,
        crate::ink::CreateInkSnapshotRequest {
            request_id: format!("pi-receipt-{}", request.request_id),
            document_id: request.document_id.clone(),
            expected_head: request.captured_head_seq,
        },
    )
    .map_err(|error| error.message)?;
    let mut parts: Vec<String> = request
        .clips
        .iter()
        .filter_map(|clip| clip.label.as_deref())
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .map(str::to_owned)
        .collect();
    let note = request.note.trim();
    if !note.is_empty() {
        parts.push(note.to_owned());
    }
    let body = parts.join("\n");
    let receipt = crate::inquiries::create_receipt(
        workspace,
        &mathscape_store_sqlite::NewReceipt {
            inquiry_id: inquiry_id.to_owned(),
            form: mathscape_store_sqlite::ReceiptForm::Ink,
            body,
            source: mathscape_store_sqlite::ReceiptSource::InkSnapshot {
                snapshot_id: snapshot.snapshot_id,
                document_id: snapshot.document_id,
                document_title: String::new(),
                label: Some(format!(
                    "手稿提交 · {}",
                    crate::pi_turn::posture_label(&request.posture)
                )),
            },
            covers: Vec::new(),
            covered_objects: vec![],
            referenced_shelf_paths: Vec::new(),
            self_assessment: None,
        },
    )?;
    Ok(receipt.receipt_id)
}

/// Serialize one inquiry anchor, enriching `ink_note` anchors with their live
/// title and page count so the agent can call `ink.page_image(node_id=document_id)`
/// directly without first guessing or running extra list lookups.
fn serialize_focus_anchor(
    anchor: &mathscape_store_sqlite::InquiryAnchor,
    ink_meta: &HashMap<String, (String, u64, bool)>,
    inherited_from: Option<&str>,
) -> Value {
    let mut item = match anchor {
        mathscape_store_sqlite::InquiryAnchor::MapObject { object_id } => json!({
            "kind": "map_object",
            "object_id": object_id,
        }),
        mathscape_store_sqlite::InquiryAnchor::InkNote { document_id } => {
            let mut obj = json!({
                "kind": "ink_note",
                "document_id": document_id,
            });
            if let Some((title, page_count, trashed)) = ink_meta.get(document_id) {
                obj["title"] = json!(title);
                obj["page_count"] = json!(page_count);
                if *trashed {
                    obj["trashed"] = json!(true);
                }
            }
            obj
        }
    };
    if let Some(source_id) = inherited_from {
        item["inherited_from"] = json!(source_id);
    }
    item
}

fn anchor_dedup_key(anchor: &mathscape_store_sqlite::InquiryAnchor) -> (&'static str, &str) {
    match anchor {
        mathscape_store_sqlite::InquiryAnchor::MapObject { object_id } => {
            ("map_object", object_id.as_str())
        }
        mathscape_store_sqlite::InquiryAnchor::InkNote { document_id } => {
            ("ink_note", document_id.as_str())
        }
    }
}

/// The question the user has in focus for this message (learner layer).
/// When focused on a sub-inquiry, carries lightweight parent/root context and
/// inherited anchors (e.g. parent ink notes) so the agent keeps the umbrella
/// goal and shared handwritten notes in reach while respecting the sub-inquiry's
/// own scope and mode (D21).
fn inquiry_focus_note(
    store: &mathscape_store_sqlite::SqliteArtifactStore,
    inquiry: &mathscape_store_sqlite::Inquiry,
    parent: Option<&mathscape_store_sqlite::Inquiry>,
    root: Option<&mathscape_store_sqlite::Inquiry>,
) -> ContextNote {
    let mut body = json!({
        "inquiry_id": inquiry.inquiry_id,
        "text": inquiry.text,
        "refined_text": inquiry.refined_text,
        "mode": inquiry.mode,
        "status": inquiry.status,
    });
    if let Some(parent) = parent {
        body["parent"] = json!({
            "inquiry_id": parent.inquiry_id,
            "text": parent.text,
            "refined_text": parent.refined_text,
        });
    }
    if let Some(root) = root {
        body["root"] = json!({
            "inquiry_id": root.inquiry_id,
            "text": root.text,
            "refined_text": root.refined_text,
        });
    }
    let has_any_ink_anchor = std::iter::once(inquiry)
        .chain(parent)
        .chain(root)
        .flat_map(|item| item.anchors.iter())
        .any(|anchor| {
            matches!(
                anchor,
                mathscape_store_sqlite::InquiryAnchor::InkNote { .. }
            )
        });
    let ink_meta: HashMap<String, (String, u64, bool)> = if has_any_ink_anchor {
        let mut map = HashMap::new();
        if let Ok(docs) = store.list_ink_documents() {
            for doc in docs {
                map.insert(doc.document_id, (doc.title, doc.page_count, false));
            }
        }
        if let Ok(trashed) = store.list_trashed_ink_documents() {
            for doc in trashed {
                map.entry(doc.document_id)
                    .or_insert((doc.title, doc.page_count, true));
            }
        }
        map
    } else {
        HashMap::new()
    };

    let mut seen: std::collections::HashSet<(&'static str, &str)> =
        std::collections::HashSet::new();
    let mut own_anchors: Vec<Value> = Vec::new();
    for anchor in &inquiry.anchors {
        if seen.insert(anchor_dedup_key(anchor)) {
            own_anchors.push(serialize_focus_anchor(anchor, &ink_meta, None));
        }
    }
    let mut inherited_anchors: Vec<Value> = Vec::new();
    for ancestor in parent.into_iter().chain(root) {
        for anchor in &ancestor.anchors {
            if seen.insert(anchor_dedup_key(anchor)) {
                inherited_anchors.push(serialize_focus_anchor(
                    anchor,
                    &ink_meta,
                    Some(ancestor.inquiry_id.as_str()),
                ));
            }
        }
    }
    if !own_anchors.is_empty() {
        body["anchors"] = json!(own_anchors);
    }
    if !inherited_anchors.is_empty() {
        body["inherited_anchors"] = json!(inherited_anchors);
    }

    let base_intro = if parent.is_some() {
        "用户这条消息聚焦在某个总问题下的具体子问题上；回答与提案应严格围绕当前子问题的范围与主模式（提案的 serves 写当前子问题的 inquiry_id），同时把 parent / root 作为大局背景参考（祖先问题的只读挂载目录、资料区与关联手稿已自动向当前子问题共享）："
    } else {
        "用户这条消息聚焦在自己的问题上；回答和提案都应服务它（提案的 serves 写这个 inquiry_id，按主模式决定扩图深度）："
    };
    let intro = if has_any_ink_anchor {
        format!(
            "{base_intro}\n提示：若 anchors / inherited_anchors 中包含关联手稿（kind: \"ink_note\"），可直接调用 `ink.page_image(node_id=document_id, page_index=0..page_count-1)` 读取该手稿最新页面画面（无需用户先导快照）。"
        )
    } else {
        base_intro.to_owned()
    };
    ContextNote {
        key: "mathscape.inquiry_focus".to_owned(),
        text: format!(
            "{intro}\n{}",
            serde_json::to_string_pretty(&body).unwrap_or_default()
        ),
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    let mut chars = trimmed.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn active_route_note(route: &mathscape_store_sqlite::StudyRoute) -> ContextNote {
    let steps: Vec<_> = route
        .steps
        .iter()
        .enumerate()
        .map(|(i, step)| {
            let status = if step.completed {
                "completed"
            } else if step.skipped {
                "skipped"
            } else if route.resume_step_id.as_deref() == Some(step.id.as_str()) {
                "current"
            } else {
                "pending"
            };
            let mut item = json!({
                "step": i + 1,
                "status": status,
                "action": truncate_chars(&step.action, 160),
                "readings_count": step.readings.len(),
            });
            if !step.last_attempt.trim().is_empty() {
                item["user_note"] = json!(truncate_chars(&step.last_attempt, 200));
            }
            item
        })
        .collect();
    let body = json!({
        "route_id": route.id,
        "inquiry_id": route.inquiry_id,
        "goal": truncate_chars(&route.goal, 200),
        "steps": steps,
    });
    let intro = "当前聚焦问题下用户已保存一条活跃学习路线（`mathscape.active_route`，只读参考）。请把它当作用户的主干导航：顺着当前步与用户的笔记/调整推进，不要重复布置 `completed` 步骤；仅在用户明确希望重排或补充路线时才输出新的 `mathscape-route-v1` 建议卡：";
    ContextNote {
        key: "mathscape.active_route".to_owned(),
        text: format!(
            "{intro}\n{}",
            serde_json::to_string_pretty(&body).unwrap_or_default()
        ),
    }
}

fn working_claim_note(
    claim: &mathscape_store_sqlite::WorkingClaim,
    parked_count: usize,
) -> ContextNote {
    let recent_history: Vec<_> = claim.history.iter().rev().take(3).rev().cloned().collect();
    let body = json!({
        "claim_id": claim.claim_id,
        "inquiry_id": claim.inquiry_id,
        "status": claim.status,
        "revision": claim.revision,
        "user_claim": claim.user_claim,
        "agent_mirror": claim.agent_mirror,
        "active_probe": claim.active_probe,
        "probe_evidence_ref": claim.probe_evidence_ref,
        "gap_note": claim.gap_note,
        "ink_ref": claim.ink_ref,
        "recent_history": recent_history,
        "parked_count": parked_count,
    });
    let intro = "当前聚焦问题下有一张正在打磨的「共识状态卡」（`mathscape.working_claim`，C1/C2 草稿层，尚未入图）。请顺着用户的最新主张、纠正或问号推进唯一最关键的 1 处检验，调用 `mathscape` MCP 服务器的 `claim.upsert` 更新此草稿（若该工具处于延迟加载未展开状态，请先通过工具搜索/发现加载 `claim.upsert` 再调用）；达成双向收敛时将状态设为 `converged` 并停下来等用户决定是否点「沉淀进地图」，不要擅自调用 `propose_changes`。若用户本轮已明确要求沉淀/编译这份共识，调用 `propose_changes` 时请将 `claim_id` 填进顶层 `origin_draft_id` 并将 `inquiry_id` 填进 `serves`：";
    ContextNote {
        key: "mathscape.working_claim".to_owned(),
        text: format!(
            "{intro}\n{}",
            serde_json::to_string_pretty(&body).unwrap_or_default()
        ),
    }
}

fn format_answer_context_note(
    record: &PendingQuestionRecord,
    answer: &PendingQuestionAnswer,
) -> ContextNote {
    ContextNote {
        key: "mathscape.user_answer".to_owned(),
        text: format!(
            "用户已回答你上一轮的 `user.ask` 追问：\n{}",
            serde_json::to_string_pretty(&json!({
                "question_id": record.question_id,
                "question": record.question,
                "selected_option": answer.selected_option,
                "answer_text": answer.text,
                "ink_snapshot_ref": answer.ink_snapshot_ref,
            }))
            .unwrap_or_default()
        ),
    }
}

impl SandboxDialogueState {
    /// `resident_log`: where app-server lifecycle events go
    /// (`resident-processes.jsonl`, shared with the resident Loogle).
    pub(crate) fn from_environment(resident_log: Option<PathBuf>, state_dir: PathBuf) -> Self {
        let config = CodexConfig {
            program: env_path(CODEX_PROGRAM_ENVIRONMENT_VARIABLE)
                .unwrap_or_else(|| crate::runtime_env::resolve_program(Path::new("codex"))),
            mcp_program: env_path(MCP_PROGRAM_ENVIRONMENT_VARIABLE)
                .unwrap_or_else(default_mcp_program),
            ..CodexConfig::default()
        };
        let opencode = OpenCodeConfig {
            program: env_path(OPENCODE_PROGRAM_ENVIRONMENT_VARIABLE)
                .unwrap_or_else(|| crate::runtime_env::resolve_program(Path::new("opencode"))),
            mcp_program: config.mcp_program.clone(),
            state_dir: state_dir.join("opencode"),
            ..OpenCodeConfig::default()
        };
        Self::with_configs(
            config,
            opencode,
            state_dir.join("agent-backend"),
            env::var(BACKEND_ENVIRONMENT_VARIABLE)
                .ok()
                .and_then(|value| parse_backend(&value).ok()),
            crate::resident_log::jsonl_sink(resident_log),
        )
    }

    #[cfg(test)]
    fn with_config_and_sink(config: CodexConfig, sink: mathscape_resident::EventSink) -> Self {
        let root = config.home.as_ref().unwrap().parent().unwrap();
        let opencode = OpenCodeConfig {
            mcp_program: config.mcp_program.clone(),
            state_dir: root.join("opencode"),
            ..OpenCodeConfig::default()
        };
        let backend_file = root.join("agent-backend");
        Self::with_configs(config, opencode, backend_file, None, sink)
    }

    fn with_configs(
        config: CodexConfig,
        opencode: OpenCodeConfig,
        backend_file: PathBuf,
        backend_override: Option<AgentBackend>,
        sink: mathscape_resident::EventSink,
    ) -> Self {
        let selected = std::fs::read_to_string(&backend_file)
            .ok()
            .and_then(|value| parse_backend(&value).ok())
            .unwrap_or(AgentBackend::Codex);
        let runner = Arc::new(
            SystemCommandRunner::default()
                .with_path_override(crate::runtime_env::enriched_path_override()),
        );
        Self {
            inner: Arc::new(Inner {
                codex_program: config.program.clone(),
                mcp_program: config.mcp_program.clone(),
                opencode_program: opencode.program.clone(),
                opencode: Arc::new(
                    OpenCodeExecutor::with_runner(opencode, runner.clone())
                        .with_event_sink(Arc::clone(&sink)),
                ),
                executor: Arc::new(
                    CodexExecutor::with_runner(config, runner).with_event_sink(sink),
                ),
                selected: Mutex::new(selected),
                backend_override,
                backend_file,
                round_backends: Mutex::new(HashMap::new()),
                active: Mutex::new(HashMap::new()),
                side_asks: Mutex::new(HashMap::new()),
                opened: Mutex::new(HashSet::new()),
                opened_read_roots: Mutex::new(HashMap::new()),
                inquiry_focus: Mutex::new(HashMap::new()),
                curation_grants: Mutex::new(HashMap::new()),
                curations: Mutex::new(HashMap::new()),
            }),
        }
    }

    fn backend(&self) -> AgentBackend {
        self.inner
            .backend_override
            .unwrap_or_else(|| *self.inner.selected.lock().unwrap())
    }

    fn executor(&self, backend: AgentBackend) -> Arc<dyn AgentExecutor> {
        Arc::clone(if backend == AgentBackend::OpenCode {
            &self.inner.opencode
        } else {
            &self.inner.executor
        })
    }

    fn round_executor(&self, round: &RoundId) -> Option<Arc<dyn AgentExecutor>> {
        let backend = self
            .inner
            .round_backends
            .lock()
            .unwrap()
            .get(round)
            .copied();
        backend.map(|backend| self.executor(backend))
    }

    async fn set_backend(&self, value: String) -> Result<AgentStatus, String> {
        let backend = parse_backend(&value)?;
        if self.inner.backend_override.is_some() {
            return Err("执行器已由 MATHSCAPE_AGENT_BACKEND 固定".into());
        }
        let executor = self.executor(backend);
        let probes = tauri::async_runtime::spawn_blocking(move || executor.probe())
            .await
            .map_err(|error| error.to_string())?;
        if probes.is_empty() || !probes.iter().all(CapabilityProbe::is_available) {
            return Err(format!("{} 未安装或不可用", backend_name(backend)));
        }
        {
            let mut selected = self.inner.selected.lock().unwrap();
            let path = &self.inner.backend_file;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let temporary = path.with_extension("tmp");
            std::fs::write(&temporary, backend.as_str()).map_err(|e| e.to_string())?;
            std::fs::rename(&temporary, path).map_err(|e| e.to_string())?;
            *selected = backend;
        }
        Ok(self.status().await)
    }

    fn active(&self) -> std::sync::MutexGuard<'_, HashMap<String, Option<RoundId>>> {
        self.inner
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Records (or clears) the question the user has in focus for a session.
    pub(crate) fn set_inquiry_focus(&self, session_id: &str, inquiry_id: Option<String>) {
        let mut focus = self
            .inner
            .inquiry_focus
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match trim_non_empty(inquiry_id) {
            Some(id) => {
                focus.insert(session_id.to_owned(), id);
            }
            None => {
                focus.remove(session_id);
            }
        }
    }

    fn inquiry_focus(&self, session_id: &str) -> Option<String> {
        self.inner
            .inquiry_focus
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(session_id)
            .cloned()
    }

    /// Whether `round_id` is the round the session is running right now.
    pub(crate) fn round_is_active(&self, session_id: &str, round_id: Option<&str>) -> bool {
        round_id.is_some()
            && self.active_round(session_id).as_ref().map(RoundId::as_str) == round_id
    }

    pub(crate) async fn send_pi_ink_turn(
        &self,
        home: Arc<Mutex<SandboxHome>>,
        session_id: String,
        request: crate::pi_turn::PiTurnRequest,
        sink: Sink,
    ) -> Result<SendOutcome, String> {
        let source = request.source_device.clone();
        let save_as_receipt = request.save_as_receipt;
        let focused_inquiry = self.inquiry_focus(&session_id);
        let receipt_workspace = if save_as_receipt && focused_inquiry.is_some() {
            let sid = session_id.clone();
            with_home_str(&home, move |home| {
                let view = home.live_session(&sid).map_err(|e| e.to_string())?;
                Ok(view
                    .workspace_root
                    .unwrap_or_else(|| home.session_workspace(&sid)))
            })
            .await
            .ok()
        } else {
            None
        };
        let recorder = receipt_workspace
            .as_ref()
            .map(|ws| crate::receipt_listen::ListenRecorder::new_deferred(ws.clone()));
        let turn_sink = match &recorder {
            Some(rec) => rec.sink(sink.clone()),
            None => sink.clone(),
        };
        let receipt_request = save_as_receipt.then(|| request.clone());
        let outcome = self
            .send_turn(
                home,
                session_id.clone(),
                Submission::PiInkTurn { request },
                turn_sink,
            )
            .await?;
        if let (Some(ws), Some(inquiry_id), Some(req), Some(rec)) = (
            receipt_workspace,
            focused_inquiry,
            receipt_request,
            recorder,
        ) {
            match tauri::async_runtime::spawn_blocking(move || {
                record_pi_ink_receipt(&ws, &inquiry_id, &req)
            })
            .await
            {
                Ok(Ok(receipt_id)) => {
                    rec.bind_and_start(receipt_id, &outcome.round_id, &outcome.active_thread_id);
                }
                Ok(Err(error)) => {
                    eprintln!("mathscape: pi ink receipt not saved: {error}");
                }
                Err(error) => {
                    eprintln!("mathscape: pi ink receipt worker failed: {error}");
                }
            }
        }
        sink(DialogueUpdate::RoundStarted {
            sandbox_session_id: session_id,
            round_id: outcome.round_id.clone(),
            thread_id: outcome.active_thread_id.clone(),
            source,
        });
        Ok(outcome)
    }

    fn active_round(&self, session_id: &str) -> Option<RoundId> {
        self.active().get(session_id).cloned().flatten()
    }

    fn release(&self, session_id: &str, round: Option<&RoundId>) {
        let mut active = self.active();
        if active
            .get(session_id)
            .is_some_and(|slot| slot.as_ref() == round)
        {
            active.remove(session_id);
            if let Some(round) = round {
                self.inner.round_backends.lock().unwrap().remove(round);
            }
        }
    }

    fn opened(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.inner
            .opened
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn opened_read_roots(&self) -> std::sync::MutexGuard<'_, HashMap<String, Vec<PathBuf>>> {
        self.inner
            .opened_read_roots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn curations(&self) -> std::sync::MutexGuard<'_, HashMap<String, ActiveCuration>> {
        self.inner
            .curations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn side_asks(&self) -> std::sync::MutexGuard<'_, HashMap<String, ActiveSideAsk>> {
        self.inner
            .side_asks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Stop the session's app-server (discard). Threads stay resumable.
    pub(crate) async fn close_harness_session(&self, session_id: &str) {
        self.opened().remove(session_id);
        self.opened_read_roots().remove(session_id);
        let doomed_side_asks: Vec<(AgentBackend, Option<RoundId>, String)> = {
            let mut map = self.side_asks();
            let keys: Vec<String> = map
                .iter()
                .filter(|(_, slot)| slot.sandbox_session_id == session_id)
                .map(|(k, _)| k.clone())
                .collect();
            keys.into_iter()
                .filter_map(|k| {
                    map.remove(&k)
                        .map(|slot| (slot.backend, slot.round_id, slot.session_key))
                })
                .collect()
        };
        for (backend, round_id, session_key) in doomed_side_asks {
            let executor = self.executor(backend);
            if let Some(round) = round_id {
                let _ = executor.cancel(&round).await;
            }
            let _ = executor.close_session(&session_key).await;
        }
        let _ = self.inner.executor.close_session(session_id).await;
        let _ = self.inner.opencode.close_session(session_id).await;
    }

    /// Stop the app-servers of every idle session except `keep` (session
    /// switch). A session with a streaming round keeps its process.
    pub(crate) async fn close_other_harness_sessions(&self, keep: Option<&str>) {
        let busy: HashSet<String> = self.active().keys().cloned().collect();
        let victims: Vec<String> = self
            .opened()
            .iter()
            .filter(|id| Some(id.as_str()) != keep && !busy.contains(*id))
            .cloned()
            .collect();
        for id in victims {
            self.close_harness_session(&id).await;
        }
    }

    /// App exit: stop every app-server (blocking, bounded).
    pub(crate) fn close_all(&self) {
        self.opened().clear();
        self.side_asks().clear();
        self.inner.executor.close_all();
        self.inner.opencode.close_all();
    }

    /// Best-effort cancel of the session's running round (used by discard).
    pub(crate) async fn cancel_session_round(&self, session_id: &str) {
        if let Some(round) = self.active_round(session_id)
            && let Some(executor) = self.round_executor(&round)
        {
            let _ = executor.cancel(&round).await;
        }
    }

    async fn status(&self) -> AgentStatus {
        let backend = self.backend();
        let executor = self.executor(backend);
        let peers = [
            (
                AgentBackend::Codex,
                self.inner.codex_program.clone(),
                self.executor(AgentBackend::Codex),
            ),
            (
                AgentBackend::OpenCode,
                self.inner.opencode_program.clone(),
                self.executor(AgentBackend::OpenCode),
            ),
        ];
        let snapshot = tauri::async_runtime::spawn_blocking(move || {
            let backends: Vec<_> = peers
                .into_iter()
                .map(|(backend, program, executor)| {
                    let probes = executor.probe();
                    BackendStatus {
                        backend: backend.as_str(),
                        program,
                        available: !probes.is_empty()
                            && probes.iter().all(CapabilityProbe::is_available),
                        probes,
                    }
                })
                .collect();
            let selected = backends
                .iter()
                .find(|item| item.backend == backend.as_str())
                .unwrap();
            let probes = selected.probes.clone();
            let model = executor.current_model();
            let (models, model_selection) = match selected.available.then(|| executor.list_models())
            {
                Some(Ok(models)) => (models, true),
                _ => (Vec::new(), false),
            };
            let effort = executor.current_effort();
            let efforts = executor.list_efforts(None);
            // Selectable only when the adapter supports it and the model
            // advertises at least one level (otherwise nothing to validate).
            let (efforts, effort_selection) = match efforts {
                Ok(efforts) => {
                    let selectable = !efforts.is_empty();
                    (efforts, selectable)
                }
                Err(_) => (Vec::new(), false),
            };
            StatusSnapshot {
                backends,
                probes,
                model,
                models,
                model_selection,
                effort,
                efforts,
                effort_selection,
            }
        })
        .await
        .unwrap_or_default();
        let probes = snapshot.probes;
        AgentStatus {
            backend: backend.as_str(),
            program: if backend == AgentBackend::OpenCode {
                self.inner.opencode_program.clone()
            } else {
                self.inner.codex_program.clone()
            },
            backends: snapshot.backends,
            backend_selection: self.inner.backend_override.is_none(),
            codex_program: self.inner.codex_program.clone(),
            mcp_program: self.inner.mcp_program.clone(),
            tools: sandbox_tool_allowlist(),
            available: !probes.is_empty() && probes.iter().all(CapabilityProbe::is_available),
            probes,
            model: snapshot.model,
            models: snapshot.models,
            model_selection: snapshot.model_selection,
            effort: snapshot.effort,
            efforts: snapshot.efforts,
            effort_selection: snapshot.effort_selection,
        }
    }

    async fn set_effort(&self, effort: String) -> Result<AgentStatus, String> {
        let executor = self.executor(self.backend());
        tauri::async_runtime::spawn_blocking(move || executor.set_effort(&effort))
            .await
            .map_err(|error| format!("set_effort worker failed: {error}"))?
            .map_err(|error| error.to_string())?;
        Ok(self.status().await)
    }

    async fn set_model(&self, id: String) -> Result<AgentStatus, String> {
        let executor = self.executor(self.backend());
        tauri::async_runtime::spawn_blocking(move || executor.set_model(&id))
            .await
            .map_err(|error| format!("set_model worker failed: {error}"))?
            .map_err(|error| error.to_string())?;
        Ok(self.status().await)
    }

    async fn dialogue(
        &self,
        home: &Arc<Mutex<SandboxHome>>,
        session_id: String,
    ) -> Result<SessionDialogue, String> {
        let active_round_id = self
            .active_round(&session_id)
            .map(|r| r.as_str().to_owned());
        with_home(home, move |home| {
            let threads = home.dialogue_threads(&session_id)?;
            let transcript = home.read_transcript(&session_id)?;
            let (pending_questions, ink_snapshots) = read_session_questions_and_ink(
                home,
                &session_id,
                &transcript,
                &threads.active_thread_id,
            );
            Ok(SessionDialogue {
                transcript,
                threads: threads.threads,
                active_thread_id: threads.active_thread_id,
                events: home.read_events(&session_id)?,
                sandbox_session_id: session_id,
                active_round_id,
                pending_questions,
                ink_snapshots,
            })
        })
        .await
    }

    #[cfg(test)]
    async fn send(
        &self,
        home: Arc<Mutex<SandboxHome>>,
        session_id: String,
        text: String,
        sink: Sink,
    ) -> Result<SendOutcome, String> {
        self.send_focused(home, session_id, text, None, sink).await
    }

    /// [`Self::send`] with the user's focused inquiry attached as turn context.
    async fn send_focused(
        &self,
        home: Arc<Mutex<SandboxHome>>,
        session_id: String,
        text: String,
        inquiry_id: Option<String>,
        sink: Sink,
    ) -> Result<SendOutcome, String> {
        self.send_turn(
            home,
            session_id,
            Submission::FreeMessage { text, inquiry_id },
            sink,
        )
        .await
    }

    /// "讲给小π听": hears one receipt in the active thread; the reply is
    /// copied into the receipt when the round completes.
    async fn listen_receipt(
        &self,
        home: Arc<Mutex<SandboxHome>>,
        session_id: String,
        receipt_id: String,
        sink: Sink,
    ) -> Result<SendOutcome, String> {
        let workspace = {
            let sid = session_id.clone();
            with_home_str(&home, move |home| {
                let view = home.live_session(&sid).map_err(|e| e.to_string())?;
                Ok(view
                    .workspace_root
                    .unwrap_or_else(|| home.session_workspace(&sid)))
            })
            .await?
        };
        let recorder = crate::receipt_listen::ListenRecorder::new(workspace, receipt_id.clone());
        let outcome = self
            .send_turn(
                home,
                session_id,
                Submission::ReceiptListen { receipt_id },
                recorder.sink(sink),
            )
            .await?;
        recorder.started(&outcome.round_id, &outcome.active_thread_id);
        Ok(outcome)
    }

    async fn answer_question(
        &self,
        home: Arc<Mutex<SandboxHome>>,
        session_id: String,
        question_id: String,
        text: Option<String>,
        selected_option: Option<String>,
        ink_snapshot_ref: Option<String>,
        sink: Sink,
    ) -> Result<SendOutcome, String> {
        self.send_turn(
            home,
            session_id,
            Submission::QuestionAnswer {
                question_id,
                text,
                selected_option,
                ink_snapshot_ref,
            },
            sink,
        )
        .await
    }

    async fn dismiss_question(
        &self,
        home: &Arc<Mutex<SandboxHome>>,
        session_id: String,
        question_id: String,
    ) -> Result<SessionDialogue, String> {
        let question_id = question_id.trim().to_owned();
        if question_id.is_empty() {
            return Err("question_id 不能为空".into());
        }
        {
            let mut active = self.active();
            if active.contains_key(&session_id) {
                return Err("上一轮还没结束，请等待或先取消".into());
            }
            active.insert(session_id.clone(), None);
        }
        let sid = session_id.clone();
        let cancelled = with_home_str(home, move |home| {
            let view = home.live_session(&sid).map_err(|e| e.to_string())?;
            let workspace = view
                .workspace_root
                .unwrap_or_else(|| home.session_workspace(&sid));
            let mut store = open_or_upgrade_session_store(&workspace)?
                .ok_or_else(|| "沙箱会话副本不可用，无法忽略问题".to_owned())?;
            let investigation_id = mathscape_mcp::investigation::dialogue_investigation_id(&sid);
            store
                .cancel_pending_question(
                    &investigation_id,
                    &question_id,
                    &mathscape_sandbox::now_rfc3339(),
                )
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
        .await;
        self.release(&session_id, None);
        cancelled?;
        self.dialogue(home, session_id).await
    }

    async fn send_turn(
        &self,
        home: Arc<Mutex<SandboxHome>>,
        session_id: String,
        submission: Submission,
        sink: Sink,
    ) -> Result<SendOutcome, String> {
        let backend = self.backend();
        let normalized = match submission {
            Submission::FreeMessage { text, inquiry_id } => {
                let text = text.trim().to_owned();
                if text.is_empty() {
                    return Err("消息为空".into());
                }
                if text.chars().count() > MAX_MESSAGE_CHARS {
                    return Err(format!("消息过长（上限 {MAX_MESSAGE_CHARS} 字符）"));
                }
                Submission::FreeMessage {
                    text,
                    inquiry_id: trim_non_empty(inquiry_id),
                }
            }
            Submission::QuestionAnswer {
                question_id,
                text,
                selected_option,
                ink_snapshot_ref,
            } => {
                let question_id = question_id.trim().to_owned();
                if question_id.is_empty() {
                    return Err("question_id 不能为空".into());
                }
                let text = trim_non_empty(text);
                let selected_option = trim_non_empty(selected_option);
                let ink_snapshot_ref = trim_non_empty(ink_snapshot_ref);
                if let Some(ref note) = text
                    && note.chars().count() > MAX_MESSAGE_CHARS
                {
                    return Err(format!("补充说明过长（上限 {MAX_MESSAGE_CHARS} 字符）"));
                }
                if text.is_none() && selected_option.is_none() && ink_snapshot_ref.is_none() {
                    return Err("请至少选择一项、附上演算快照或输入补充说明".into());
                }
                Submission::QuestionAnswer {
                    question_id,
                    text,
                    selected_option,
                    ink_snapshot_ref,
                }
            }
            pi @ Submission::PiInkTurn { .. } => pi,
            Submission::ReceiptListen { receipt_id } => {
                let receipt_id = receipt_id.trim().to_owned();
                if receipt_id.is_empty() {
                    return Err("receipt_id 不能为空".into());
                }
                Submission::ReceiptListen { receipt_id }
            }
        };
        {
            let mut active = self.active();
            if active.contains_key(&session_id) {
                if matches!(normalized, Submission::PiInkTurn { .. }) {
                    return Err("pi_busy: 小π 正在回应上一轮，请等它结束后再发。".into());
                }
                return Err("上一轮还没结束，请等待或先取消".into());
            }
            active.insert(session_id.clone(), None);
        }

        let tools = sandbox_tool_allowlist();
        let stored_focus = self.inquiry_focus(&session_id);
        let prepared = {
            let (session_id, tools) = (session_id.clone(), tools.clone());
            with_home_str(&home, move |home| {
                let view = home.live_session(&session_id).map_err(|e| e.to_string())?;
                let workspace = view
                    .workspace_root
                    .unwrap_or_else(|| home.session_workspace(&session_id));
                // One dialogue target = one investigation; the thread is metadata.
                let investigation_id =
                    mathscape_mcp::investigation::dialogue_investigation_id(&session_id);
                let mut store = open_or_upgrade_session_store(&workspace)?;
                let mut threads = home
                    .dialogue_threads(&session_id)
                    .map_err(|e| e.to_string())?;
                let full_transcript = home
                    .read_transcript(&session_id)
                    .map_err(|e| e.to_string())?;
                let mut extra_notes = Vec::new();
                let mut images = Vec::new();
                let skill = locate_skills_root().and_then(|root| load_worknet_skill(&root).ok());
                // The question this round is about: the one sent with a free
                // message, the receipt's own question for a listening round,
                // else the session's focused question.
                let mut focus = stored_focus;

                let is_receipt_listen = matches!(normalized, Submission::ReceiptListen { .. });
                let (thread, user_text) = match normalized {
                    Submission::PiInkTurn { request } => {
                        // Validate and render first, so a rejected
                        // submission leaves no empty thread behind.
                        let frozen = crate::pi_turn::freeze(
                            &workspace,
                            &home.session_dir(&session_id),
                            skill.as_ref().map(|pack| pack.dir.as_path()),
                            &request,
                        )?;
                        if frozen.new_thread {
                            let before_thread = threads.active_thread_id.clone();
                            threads = home
                                .start_dialogue_thread(&session_id)
                                .map_err(|e| e.to_string())?;
                            if threads.active_thread_id != before_thread
                                && let Some(store_ref) = store.as_ref()
                            {
                                crate::review_delta::record_new_thread_baseline(
                                    store_ref,
                                    &investigation_id,
                                    &home.session_dir(&session_id),
                                    &threads.active_thread_id,
                                );
                            }
                        }
                        extra_notes.push(frozen.note);
                        images = frozen.images;
                        (threads.active_thread_id.clone(), frozen.user_text)
                    }
                    Submission::ReceiptListen { receipt_id } => {
                        let store = store
                            .as_ref()
                            .ok_or_else(|| "沙箱会话副本不可用，无法讲给小π听".to_owned())?;
                        let turn = crate::receipt_listen::prepare(
                            store,
                            &receipt_id,
                            skill.as_ref().map(|pack| pack.dir.as_path()),
                        )?;
                        extra_notes.push(turn.note);
                        focus = Some(turn.inquiry_id);
                        (threads.active_thread_id.clone(), turn.user_text)
                    }
                    Submission::FreeMessage { text, inquiry_id } => {
                        let thread = threads.active_thread_id.clone();
                        if inquiry_id.is_some() {
                            focus = inquiry_id;
                        }
                        if let Some(store_mut) = store.as_mut() {
                            let open_for_thread: Vec<PendingQuestionRecord> = store_mut
                                .list_pending_questions(&investigation_id, true)
                                .map_err(|e| e.to_string())?
                                .into_iter()
                                .filter(|q| {
                                    resolve_question_thread_id(
                                        &full_transcript,
                                        &thread,
                                        &q.round_id,
                                    ) == thread
                                })
                                .collect();
                            for open_q in open_for_thread {
                                let answer = PendingQuestionAnswer {
                                    text: text.clone(),
                                    selected_option: None,
                                    ink_snapshot_ref: None,
                                    answered_by: "mathscape-desktop-user".to_owned(),
                                    answered_at: mathscape_sandbox::now_rfc3339(),
                                };
                                let settled = store_mut
                                    .answer_pending_question(
                                        &investigation_id,
                                        &open_q.question_id,
                                        &answer,
                                    )
                                    .map_err(|e| e.to_string())?;
                                extra_notes.push(format_answer_context_note(&settled, &answer));
                            }
                        }
                        (thread, text)
                    }
                    Submission::QuestionAnswer {
                        question_id,
                        text,
                        selected_option,
                        ink_snapshot_ref,
                    } => {
                        let store_mut = store
                            .as_mut()
                            .ok_or_else(|| "沙箱会话副本不可用，无法回答问题".to_owned())?;
                        let target_q = store_mut
                            .list_pending_questions(&investigation_id, false)
                            .map_err(|e| e.to_string())?
                            .into_iter()
                            .find(|q| q.question_id == question_id)
                            .ok_or_else(|| format!("未找到待答问题 {question_id}"))?;
                        if target_q.state != "pending" {
                            return Err(format!("该问题已处理（当前状态：{}）", target_q.state));
                        }
                        let q_thread = resolve_question_thread_id(
                            &full_transcript,
                            &threads.active_thread_id,
                            &target_q.round_id,
                        );
                        if q_thread != threads.active_thread_id {
                            threads = home
                                .activate_dialogue_thread(&session_id, &q_thread)
                                .map_err(|e| e.to_string())?;
                        }
                        if let Some(ref snap_id) = ink_snapshot_ref
                            && store_mut
                                .open_ink_snapshot(snap_id)
                                .map_err(|e| e.to_string())?
                                .is_none()
                        {
                            return Err(format!("未找到演算快照 {snap_id}"));
                        }
                        let answer = PendingQuestionAnswer {
                            text: text.clone().unwrap_or_default(),
                            selected_option: selected_option.clone(),
                            ink_snapshot_ref: ink_snapshot_ref.clone(),
                            answered_by: "mathscape-desktop-user".to_owned(),
                            answered_at: mathscape_sandbox::now_rfc3339(),
                        };
                        let settled = store_mut
                            .answer_pending_question(&investigation_id, &question_id, &answer)
                            .map_err(|e| e.to_string())?;
                        extra_notes.push(format_answer_context_note(&settled, &answer));
                        let bubble = format_answer_user_bubble(
                            selected_option.as_deref(),
                            text.as_deref(),
                            ink_snapshot_ref.as_deref(),
                        );
                        (q_thread, bubble)
                    }
                };

                let mut referenced_ink_ids: Vec<String> = Vec::new();
                if let (Some(id), Some(store)) = (focus.as_deref(), store.as_ref())
                    && let Some(inquiry) = store.get_inquiry(id).map_err(|e| e.to_string())?
                {
                    let parent = inquiry
                        .parent_id
                        .as_deref()
                        .and_then(|pid| store.get_inquiry(pid).ok().flatten());
                    let root_anc = parent
                        .as_ref()
                        .and_then(|p| p.parent_id.as_deref())
                        .and_then(|rid| store.get_inquiry(rid).ok().flatten());
                    for item in std::iter::once(&inquiry)
                        .chain(parent.as_ref())
                        .chain(root_anc.as_ref())
                    {
                        for anchor in &item.anchors {
                            if let mathscape_store_sqlite::InquiryAnchor::InkNote { document_id } =
                                anchor
                            {
                                referenced_ink_ids.push(document_id.clone());
                            }
                        }
                    }
                    extra_notes.push(inquiry_focus_note(
                        store,
                        &inquiry,
                        parent.as_ref(),
                        root_anc.as_ref(),
                    ));
                    if !is_receipt_listen
                        && let Some(claim) = store
                            .active_working_claim(&inquiry.inquiry_id)
                            .map_err(|e| e.to_string())?
                    {
                        let parked_count = store
                            .list_working_claims(&inquiry.inquiry_id)
                            .map_err(|e| e.to_string())?
                            .into_iter()
                            .filter(|c| !c.is_active)
                            .count();
                        extra_notes.push(working_claim_note(&claim, parked_count));
                    }
                    if !is_receipt_listen
                        && let Ok(routes) = store.study_routes(&inquiry.inquiry_id)
                        && let Some(active_route) = routes.iter().rev().find(|route| {
                            route.resume_step_id.is_some()
                                || route.steps.iter().any(|s| !s.completed && !s.skipped)
                        })
                    {
                        extra_notes.push(active_route_note(active_route));
                    }
                }
                if !is_receipt_listen
                    && let Some(store_ref) = store.as_ref()
                {
                    if let Ok(docs) = store_ref.list_ink_documents() {
                        for doc in docs {
                            if user_text.contains(doc.document_id.as_str()) {
                                referenced_ink_ids.push(doc.document_id);
                            }
                        }
                    }
                    if let Some(asset_note) = crate::study_assets::ink_study_assets_context_note(
                        store_ref,
                        &referenced_ink_ids,
                    ) {
                        extra_notes.push(asset_note);
                    }
                }
                if let Some(note) = store.as_ref().and_then(|store| {
                    curation::shelf_note(store, &investigation_id, focus.as_deref())
                }) {
                    extra_notes.push(note);
                }
                let mounted_roots: Vec<PathBuf> = focus
                    .as_deref()
                    .and_then(|fid| {
                        store
                            .as_ref()
                            .and_then(|s| s.list_effective_inquiry_mounted_roots(fid).ok())
                    })
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|m| {
                        std::fs::canonicalize(&m.root_path)
                            .ok()
                            .filter(|p| p.is_dir())
                    })
                    .collect();
                let later_thread = threads.threads.len() > 1;
                let dialogue_thread = threads
                    .threads
                    .iter()
                    .find(|candidate| candidate.thread_id == thread)
                    .cloned();
                let history = home
                    .read_thread_transcript(&session_id, &thread)
                    .map_err(|e| e.to_string())?;
                let user_entry = home
                    .append_thread_transcript(
                        &session_id,
                        &thread,
                        TranscriptRole::User,
                        &user_text,
                        None,
                        None,
                    )
                    .map_err(|e| e.to_string())?;
                let state_dir = home
                    .ensure_harness_state_dir(&session_id, backend.as_str())
                    .map_err(|e| e.to_string())?;
                let session_dir = home.session_dir(&session_id);
                let review_delta_cursor = if !is_receipt_listen
                    && let Some(store_ref) = store.as_ref()
                    && let Some((note, next_cursor)) =
                        crate::review_delta::build_note_with_baseline(
                            store_ref,
                            &investigation_id,
                            &state_dir,
                            Some(&session_dir),
                            &thread,
                        )
                {
                    extra_notes.push(note);
                    Some(next_cursor)
                } else {
                    None
                };
                let (pending_questions, ink_snapshots) = collect_session_questions_and_ink(
                    store.as_ref(),
                    &session_id,
                    &full_transcript,
                    &thread,
                );
                drop(store);

                home.record_backend(&session_id, backend.as_str(), &tools)
                    .map_err(|e| e.to_string())?;
                let checkpoint_root = if session_id == mathscape_sandbox::WORKSPACE_DIALOGUE_ID {
                    Some(workspace.clone())
                } else {
                    home.checkpoint(&view.checkpoint_id).ok().map(|c| c.root)
                };
                let scratch = home
                    .ensure_session_scratch(&session_id)
                    .map_err(|e| e.to_string())?;
                let round_file = home.current_round_path(&session_id);
                let focus_file = round_file.with_file_name("current_focus.txt");
                if let Some(parent) = focus_file.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(&focus_file, focus.as_deref().unwrap_or(""));
                let (harness, harness_record) = round_harness_for_inquiry(
                    checkpoint_root.as_deref(),
                    scratch,
                    &tools,
                    Some(&investigation_id),
                    &mounted_roots,
                    Some(&focus_file),
                );
                let before = load_digest(&state_dir, &thread);
                let now = digest_workspace(&workspace, &investigation_id)
                    .map_err(|error| eprintln!("mathscape: workspace digest failed: {error}"))
                    .ok();
                Ok(Prepared {
                    backend,
                    round_file,
                    skill,
                    workspace,
                    user_entry,
                    thread,
                    dialogue_thread,
                    later_thread,
                    history,
                    harness,
                    harness_record,
                    state_dir,
                    before,
                    now,
                    extra_notes,
                    review_delta_cursor,
                    images,
                    pending_questions,
                    ink_snapshots,
                })
            })
            .await
        };
        let prepared = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                self.release(&session_id, None);
                return Err(error);
            }
        };
        let user_entry = prepared.user_entry.clone();
        let prompt_user_text = user_entry.text.clone();
        let thread = prepared.thread.clone();
        let workspace = prepared.workspace.clone();
        let review_delta_state_dir = prepared.state_dir.clone();
        let review_delta_cursor = prepared.review_delta_cursor.clone();
        let pending_questions = prepared.pending_questions.clone();
        let ink_snapshots = prepared.ink_snapshots.clone();
        let mut harness_record = prepared.harness_record.clone();
        sink(DialogueUpdate::PendingQuestions {
            sandbox_session_id: session_id.clone(),
            pending_questions: pending_questions.clone(),
            ink_snapshots: ink_snapshots.clone(),
        });
        sink(DialogueUpdate::Transcript {
            sandbox_session_id: session_id.clone(),
            entry: user_entry.clone(),
        });

        // Session switch: idle app-servers of other sessions are stopped.
        self.close_other_harness_sessions(Some(&session_id)).await;
        let executor = self.executor(backend);
        let started = self
            .start_turn(
                &home,
                &session_id,
                &prompt_user_text,
                tools,
                prepared,
                &sink,
            )
            .await
            .and_then(|(round, binding, continuity)| {
                let stream = executor.events(&round).map_err(|error| error.to_string())?;
                let text_deltas = executor.text_deltas(&round);
                Ok((round, binding, continuity, stream, text_deltas))
            });
        let (round, binding, continuity, mut stream, mut delta_stream) = match started {
            Ok(started) => started,
            Err(error) => {
                self.release(&session_id, None);
                let message = format!("未能启动本机 {}：{error}", backend_name(backend));
                let note = message.clone();
                let (sid, tid) = (session_id.clone(), thread.clone());
                if let Ok(entry) = with_home(&home, move |home| {
                    home.append_thread_transcript(
                        &sid,
                        &tid,
                        TranscriptRole::System,
                        &note,
                        None,
                        Some("failed"),
                    )
                })
                .await
                {
                    sink(DialogueUpdate::Transcript {
                        sandbox_session_id: session_id.clone(),
                        entry,
                    });
                }
                return Err(message);
            }
        };
        self.inner
            .round_backends
            .lock()
            .unwrap()
            .insert(round.clone(), backend);
        let round_workspace = workspace.clone();
        harness_record["harness_thread"] = json!({
            "backend": backend.as_str(),
            "thread_id": binding.thread_id,
            "continuity": continuity,
        });
        // Register round ↔ investigation in the session copy's store so the
        // MCP server can verify the adapter-supplied investigation id.
        {
            let (root, rid, inv) = (
                round_workspace,
                round.as_str().to_owned(),
                mathscape_mcp::investigation::dialogue_investigation_id(&session_id),
            );
            let bound = tauri::async_runtime::spawn_blocking(move || {
                mathscape_store_sqlite::SqliteArtifactStore::open(&root.join("mathscape.sqlite3"))
                    .and_then(|mut store| {
                        store.bind_round_investigation(
                            &rid,
                            &inv,
                            "mathscape-desktop",
                            &format!(
                                "unix:{}",
                                std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .unwrap_or_default()
                                    .as_secs()
                            ),
                        )
                    })
                    .map_err(|error| error.to_string())
            })
            .await
            .map_err(|error| error.to_string())
            .and_then(|result| result);
            if let Err(error) = bound {
                eprintln!("mathscape: failed to bind round investigation: {error}");
            }
        }
        self.active()
            .insert(session_id.clone(), Some(round.clone()));
        harness_record["round_id"] = json!(round.as_str());
        {
            let sid = session_id.clone();
            if let Err(error) = with_home(&home, move |home| {
                home.append_harness_context(&sid, &harness_record)
            })
            .await
            {
                eprintln!("mathscape: failed to record harness context: {error}");
            }
        }

        let this = self.clone();
        let pump_round = round.clone();
        let pump_session = session_id.clone();
        let pump_thread = thread.clone();
        let pump_binding = binding;
        let pump_workspace = workspace;
        let pump_state_dir = review_delta_state_dir;
        let pump_review_delta_cursor = review_delta_cursor;
        tauri::async_runtime::spawn(async move {
            const TEXT_DELTA_COALESCE: std::time::Duration = std::time::Duration::from_millis(30);
            let (session_id, round) = (pump_session, pump_round);
            let mut recording = true;
            let mut last_error: Option<String> = None;
            let mut closing: Option<(TranscriptRole, String, &'static str)> = None;
            let mut pending_delta = String::new();
            let mut pending_reset = false;
            let mut flush_deadline: Option<tokio::time::Instant> = None;
            let flush_delta =
                |pending_delta: &mut String,
                 pending_reset: &mut bool,
                 flush_deadline: &mut Option<tokio::time::Instant>| {
                    *flush_deadline = None;
                    if !pending_delta.is_empty() || *pending_reset {
                        sink(DialogueUpdate::TextDelta {
                            sandbox_session_id: session_id.clone(),
                            round_id: round.as_str().to_owned(),
                            thread_id: pump_thread.clone(),
                            delta: std::mem::take(pending_delta),
                            reset: std::mem::take(pending_reset),
                        });
                    }
                };
            loop {
                tokio::select! {
                    biased;
                    _ = async {
                        match flush_deadline {
                            Some(deadline) => tokio::time::sleep_until(deadline).await,
                            None => std::future::pending().await,
                        }
                    } => {
                        flush_delta(&mut pending_delta, &mut pending_reset, &mut flush_deadline);
                    }
                    maybe_delta = async {
                        match delta_stream.as_mut() {
                            Some(deltas) => deltas.next().await,
                            None => std::future::pending().await,
                        }
                    } => {
                        match maybe_delta {
                            Some(chunk) => {
                                if chunk.reset {
                                    pending_delta.clear();
                                    pending_reset = true;
                                }
                                pending_delta.push_str(&chunk.delta);
                                let now = tokio::time::Instant::now();
                                if let Some(deadline) = flush_deadline {
                                    if now >= deadline {
                                        flush_delta(
                                            &mut pending_delta,
                                            &mut pending_reset,
                                            &mut flush_deadline,
                                        );
                                    }
                                } else if !pending_delta.is_empty() || pending_reset {
                                    flush_deadline = Some(now + TEXT_DELTA_COALESCE);
                                }
                            }
                            None => {
                                flush_delta(
                                    &mut pending_delta,
                                    &mut pending_reset,
                                    &mut flush_deadline,
                                );
                                delta_stream = None;
                            }
                        }
                    }
                    maybe_event = stream.next() => {
                        let Some(event) = maybe_event else {
                            break;
                        };
                        let value = serde_json::to_value(&event).unwrap_or(Value::Null);
                        if recording {
                            let (sid, line) = (session_id.clone(), value.clone());
                            // Refused once the session is discarded: stop writing.
                            recording = with_home(&home, move |home| home.append_event(&sid, &line))
                                .await
                                .is_ok();
                        }
                        sink(DialogueUpdate::AgentEvent {
                            sandbox_session_id: session_id.clone(),
                            event: value,
                        });
                        match &event.payload {
                            EventPayload::Error(error) => last_error = Some(error.message.clone()),
                            EventPayload::TurnEnd(end) => {
                                if end.outcome == TurnOutcome::Completed {
                                    flush_delta(
                                        &mut pending_delta,
                                        &mut pending_reset,
                                        &mut flush_deadline,
                                    );
                                } else {
                                    pending_delta.clear();
                                }
                                closing = Some(match end.outcome {
                                    TurnOutcome::Completed => (
                                        TranscriptRole::Agent,
                                        executor
                                            .final_text(&round)
                                            .filter(|text| !text.trim().is_empty())
                                            .unwrap_or_else(|| "（本轮没有可见回复文本）".into()),
                                        "completed",
                                    ),
                                    TurnOutcome::Cancelled => {
                                        (TranscriptRole::System, "本轮已取消。".into(), "cancelled")
                                    }
                                    TurnOutcome::Failed => (
                                        TranscriptRole::System,
                                        format!(
                                            "本轮失败：{}",
                                            last_error.clone().unwrap_or_else(|| "未知错误".into())
                                        ),
                                        "failed",
                                    ),
                                });
                                break;
                            }
                            _ => {}
                        }
                    }
                }
            }
            let (role, text, outcome) = closing.unwrap_or_else(|| {
                (
                    TranscriptRole::System,
                    "事件流在 turn_end 之前中断。".into(),
                    "failed",
                )
            });
            if recording {
                let (sid, rid) = (session_id.clone(), round.as_str().to_owned());
                let tid = pump_thread.clone();
                if let Ok(entry) = with_home(&home, move |home| {
                    home.append_thread_transcript(
                        &sid,
                        &tid,
                        role,
                        &text,
                        Some(&rid),
                        Some(outcome),
                    )
                })
                .await
                {
                    sink(DialogueUpdate::Transcript {
                        sandbox_session_id: session_id.clone(),
                        entry,
                    });
                }
            }
            if recording {
                if outcome == "completed"
                    && let Some(cursor) = pump_review_delta_cursor
                {
                    let state_dir = pump_state_dir.clone();
                    let tid = pump_thread.clone();
                    let _ = tauri::async_runtime::spawn_blocking(move || {
                        crate::review_delta::save_cursor(&state_dir, &tid, &cursor);
                    })
                    .await;
                }
                this.persist_thread_state(&home, &session_id, &pump_thread, &pump_binding)
                    .await;
                let (sid, rid, ws) = (
                    session_id.clone(),
                    round.as_str().to_owned(),
                    pump_workspace,
                );
                if let Ok((pending_questions, ink_snapshots)) = with_home(&home, move |home| {
                    if outcome == "cancelled"
                        && let Ok(Some(mut store)) = open_or_upgrade_session_store(&ws)
                    {
                        let inv = mathscape_mcp::investigation::dialogue_investigation_id(&sid);
                        if let Ok(open_qs) = store.list_pending_questions(&inv, true) {
                            for q in open_qs.into_iter().filter(|q| q.round_id == rid) {
                                let _ = store.cancel_pending_question(
                                    &inv,
                                    &q.question_id,
                                    &mathscape_sandbox::now_rfc3339(),
                                );
                            }
                        }
                    }
                    let threads = home.dialogue_threads(&sid)?;
                    let transcript = home.read_transcript(&sid)?;
                    Ok(read_session_questions_and_ink(
                        home,
                        &sid,
                        &transcript,
                        &threads.active_thread_id,
                    ))
                })
                .await
                {
                    sink(DialogueUpdate::PendingQuestions {
                        sandbox_session_id: session_id.clone(),
                        pending_questions,
                        ink_snapshots,
                    });
                }
            }
            this.release(&session_id, Some(&round));
            // The agent may have asked for a curation round in this one.
            this.after_round_curation(home.clone(), session_id.clone(), sink.clone())
                .await;
            sink(DialogueUpdate::RoundFinished {
                sandbox_session_id: session_id,
                round_id: round.as_str().to_owned(),
            });
        });

        Ok(SendOutcome {
            round_id: round.as_str().to_owned(),
            user_entry,
            active_thread_id: thread,
            pending_questions,
            ink_snapshots,
        })
    }

    /// Open the harness session, continue (or start) the dialogue thread's
    /// harness thread, record the binding and run the prompt.
    async fn start_turn(
        &self,
        home: &Arc<Mutex<SandboxHome>>,
        session_id: &str,
        text: &str,
        tools: Vec<String>,
        prepared: Prepared,
        sink: &Sink,
    ) -> Result<(RoundId, HarnessThreadBinding, ThreadContinuity), String> {
        let backend = prepared.backend;
        let executor = self.executor(backend);
        let previous = prepared
            .dialogue_thread
            .as_ref()
            .and_then(|thread| thread.harness.clone())
            .filter(|binding| binding.backend == backend.as_str());
        // Legacy Codex threads created before `CODEX_PREFIX_VERSION` froze a
        // closed tool allow-list into `developerInstructions` (which Codex
        // ignores on `thread/resume`). Rebuild those threads once in place so
        // newly added MCP tools (such as `claim.upsert`) become usable while
        // preserving recent dialogue context.
        let stale_codex_prefix = backend == AgentBackend::Codex
            && previous
                .as_ref()
                .is_some_and(|binding| binding.prefix_version.unwrap_or(0) < CODEX_PREFIX_VERSION);
        // Skill or tool schema changed since the thread's last turn: restart
        // the app-server (and its MCP) so the new tools are listed; the
        // thread is resumed by id below and told what changed.
        let stale_tools = prepared
            .dialogue_thread
            .as_ref()
            .and_then(|thread| thread.harness.as_ref())
            .zip(prepared.skill.as_ref())
            .is_some_and(|(binding, skill)| {
                binding.skill_sha256.as_deref() != Some(skill.sha256.as_str())
                    || binding.tool_schema_version != skill.tool_schema_version
            });
        let stale_roots = self
            .opened_read_roots()
            .get(session_id)
            .is_some_and(|prev| prev != &prepared.harness.read_roots);
        if (stale_tools || stale_roots || stale_codex_prefix) && self.opened().contains(session_id)
        {
            self.close_harness_session(session_id).await;
        }
        executor
            .open_session(SessionSpec {
                backend,
                session_key: session_id.to_owned(),
                workspace: prepared.workspace.clone(),
                tools_allow: tools,
                harness: prepared.harness.clone(),
                round_file: Some(prepared.round_file.clone()),
                ephemeral: false,
            })
            .await
            .map_err(|error| error.to_string())?;
        self.opened().insert(session_id.to_owned());
        self.opened_read_roots()
            .insert(session_id.to_owned(), prepared.harness.read_roots.clone());

        // A dialogue that already has replies but no harness thread predates
        // persistent threads.
        let earlier_replies = prepared
            .history
            .iter()
            .any(|entry| entry.role == TranscriptRole::Agent);
        let switched = prepared
            .dialogue_thread
            .as_ref()
            .and_then(|thread| thread.harness.as_ref())
            .is_some_and(|binding| binding.backend != backend.as_str());
        let (bound, degraded): (ThreadBinding, Option<String>) = match &previous {
            Some(_) if stale_codex_prefix => (
                executor
                    .new_thread(session_id)
                    .await
                    .map_err(|error| error.to_string())?,
                Some("旧对话前缀锁定了早期 MCP 工具列表（需升级线程以启用新增工具）".to_owned()),
            ),
            Some(previous) => {
                let state_copy = previous
                    .rollout_file
                    .as_ref()
                    .map(|name| prepared.state_dir.join(name));
                match executor
                    .load_thread(
                        session_id,
                        LoadThread {
                            thread_id: previous.thread_id.clone(),
                            state_copy,
                        },
                    )
                    .await
                {
                    Ok(bound) => (bound, None),
                    Err(error) => (
                        executor
                            .new_thread(session_id)
                            .await
                            .map_err(|error| error.to_string())?,
                        Some(format!(
                            "{} 无法续接原线程（{error}）",
                            backend_name(backend)
                        )),
                    ),
                }
            }
            None => (
                executor
                    .new_thread(session_id)
                    .await
                    .map_err(|error| error.to_string())?,
                // A dialogue from before harness threads were persisted.
                (switched || earlier_replies)
                    .then(|| format!("已切换执行器或没有可续接的 {} 线程", backend_name(backend))),
            ),
        };
        let rebuilt = bound.continuity == ThreadContinuity::Started && degraded.is_some();
        if let Some(reason) = &degraded {
            let note = format!(
                "上下文已降级：{reason}。本轮起改用新线程，并从对话记录重建最近的上下文；之前轮次的工具结果不会回放。"
            );
            let (sid, tid) = (session_id.to_owned(), prepared.thread.clone());
            if let Ok(entry) = with_home(home, move |home| {
                home.append_thread_transcript(
                    &sid,
                    &tid,
                    TranscriptRole::System,
                    &note,
                    None,
                    Some("degraded"),
                )
            })
            .await
            {
                sink(DialogueUpdate::Transcript {
                    sandbox_session_id: session_id.to_owned(),
                    entry,
                });
            }
        }
        let same_thread = (bound.continuity != ThreadContinuity::Started)
            .then_some(())
            .and(previous.as_ref())
            .filter(|previous| previous.thread_id == bound.thread_id);
        let mut notes = context_notes(&NoteInputs {
            continuity: bound.continuity,
            previous: same_thread,
            workspace: &prepared.workspace,
            skill: prepared.skill.as_ref(),
            rebuilt,
            later_thread: prepared.later_thread,
            before: same_thread
                .and(prepared.before.as_ref())
                .or_else(|| rebuilt.then_some(prepared.before.as_ref()).flatten()),
            now: prepared.now.as_ref(),
        });
        notes.extend(prepared.extra_notes);
        let prompt_text = if rebuilt {
            build_dialogue_prompt(&prepared.history, text, prepared.later_thread)
        } else {
            text.to_owned()
        };
        let binding = HarnessThreadBinding {
            backend: backend.as_str().to_owned(),
            thread_id: bound.thread_id.clone(),
            rollout_file: same_thread.and_then(|previous| previous.rollout_file.clone()),
            workspace: prepared.workspace.clone(),
            tool_schema_version: prepared
                .skill
                .as_ref()
                .and_then(|skill| skill.tool_schema_version.clone()),
            skill_version: prepared
                .skill
                .as_ref()
                .and_then(|skill| skill.version.clone()),
            skill_sha256: prepared.skill.as_ref().map(|skill| skill.sha256.clone()),
            prefix_version: (backend == AgentBackend::Codex).then_some(CODEX_PREFIX_VERSION),
            last_turn_at: same_thread.and_then(|previous| previous.last_turn_at.clone()),
        };
        let round = executor
            .prompt(
                session_id,
                Prompt {
                    thread_id: bound.thread_id.clone(),
                    text: prompt_text,
                    context: notes,
                    images: prepared.images,
                },
            )
            .await
            .map_err(|error| error.to_string())?;
        // Bind before the turn ends so a crash mid-turn still resumes.
        let (sid, tid, record) = (
            session_id.to_owned(),
            prepared.thread.clone(),
            binding.clone(),
        );
        if let Err(error) = with_home(home, move |home| {
            home.set_thread_harness(&sid, &tid, Some(record))
                .map(|_| ())
        })
        .await
        {
            eprintln!("mathscape: failed to record harness thread: {error}");
        }
        Ok((round, binding, bound.continuity))
    }

    /// After a turn: keep a rollout copy in the session dir, snapshot the
    /// workspace for the next 「自上轮以来工作区变化」, stamp the binding.
    async fn persist_thread_state(
        &self,
        home: &Arc<Mutex<SandboxHome>>,
        session_id: &str,
        thread: &str,
        binding: &HarnessThreadBinding,
    ) {
        let executor =
            self.executor(parse_backend(&binding.backend).unwrap_or(AgentBackend::Codex));
        let (sid, harness_thread) = (session_id.to_owned(), binding.thread_id.clone());
        let rollout = tauri::async_runtime::spawn_blocking(move || {
            executor.thread_state_path(&sid, &harness_thread)
        })
        .await
        .ok()
        .flatten();
        let (sid, tid, mut binding) = (session_id.to_owned(), thread.to_owned(), binding.clone());
        let result = with_home(home, move |home| {
            let state_dir = home.ensure_harness_state_dir(&sid, &binding.backend)?;
            if let Some(rollout) = rollout {
                match keep_rollout_copy(&rollout, &state_dir) {
                    Ok(name) => binding.rollout_file = Some(name),
                    Err(error) => eprintln!(
                        "mathscape: failed to copy rollout {}: {error}",
                        rollout.display()
                    ),
                }
            }
            let investigation_id = mathscape_mcp::investigation::dialogue_investigation_id(&sid);
            match digest_workspace(&binding.workspace, &investigation_id) {
                Ok(digest) => {
                    if let Err(error) = save_digest(&state_dir, &tid, &digest) {
                        eprintln!("mathscape: failed to save workspace digest: {error}");
                    }
                }
                Err(error) => eprintln!("mathscape: workspace digest failed: {error}"),
            }
            binding.last_turn_at = Some(mathscape_sandbox::now_rfc3339());
            home.set_thread_harness(&sid, &tid, Some(binding))
                .map(|_| ())
        })
        .await;
        if let Err(error) = result {
            eprintln!("mathscape: failed to persist harness thread state: {error}");
        }
    }

    /// 「新对话」: open a fresh thread on the same isolated copy. Refused
    /// while a round streams; the round slot is held for the duration so a
    /// concurrent send cannot start on the old thread mid-switch.
    async fn new_thread(
        &self,
        home: &Arc<Mutex<SandboxHome>>,
        session_id: String,
    ) -> Result<SessionDialogue, String> {
        {
            let mut active = self.active();
            if active.contains_key(&session_id) {
                return Err("当前一轮还没结束，请等待或先取消再开新对话".into());
            }
            active.insert(session_id.clone(), None);
        }
        let sid = session_id.clone();
        let opened = with_home(home, move |home| {
            let before_thread = home
                .dialogue_threads(&sid)
                .ok()
                .map(|threads| threads.active_thread_id);
            let threads = home.start_dialogue_thread(&sid)?;
            if before_thread.as_deref() != Some(threads.active_thread_id.as_str()) {
                let workspace = home.session_workspace(&sid);
                let investigation_id =
                    mathscape_mcp::investigation::dialogue_investigation_id(&sid);
                if let Ok(Some(store)) = open_or_upgrade_session_store(&workspace) {
                    crate::review_delta::record_new_thread_baseline(
                        &store,
                        &investigation_id,
                        &home.session_dir(&sid),
                        &threads.active_thread_id,
                    );
                }
            }
            Ok(threads)
        })
        .await;
        self.release(&session_id, None);
        opened?;
        self.dialogue(home, session_id).await
    }

    /// Switch the session's active dialogue thread back to an existing thread
    /// (`d1`..`dN`). Refused while a round is streaming so two threads never
    /// race on the same workspace copy.
    async fn activate_thread(
        &self,
        home: &Arc<Mutex<SandboxHome>>,
        session_id: String,
        thread_id: String,
    ) -> Result<SessionDialogue, String> {
        {
            let mut active = self.active();
            if active.contains_key(&session_id) {
                return Err("当前一轮还没结束，请等待或先取消再切换对话".into());
            }
            active.insert(session_id.clone(), None);
        }
        let sid = session_id.clone();
        let switched = with_home(home, move |home| {
            home.activate_dialogue_thread(&sid, &thread_id)
        })
        .await;
        self.release(&session_id, None);
        switched?;
        self.dialogue(home, session_id).await
    }

    /// Update learner-facing thread metadata (`title`, `pinned`, `archived`,
    /// `trashed`). Renaming or pinning is allowed at any time; archiving or
    /// moving to the recycle bin is refused when the target thread is currently
    /// running a round or still has unanswered `user.ask` questions.
    async fn update_thread(
        &self,
        home: &Arc<Mutex<SandboxHome>>,
        session_id: String,
        thread_id: String,
        patch: DialogueThreadPatch,
    ) -> Result<SessionDialogue, String> {
        let hiding = patch.trashed == Some(true) || patch.archived == Some(true);
        let session_running = self.active().contains_key(&session_id);
        let sid = session_id.clone();
        let updated = with_home(home, move |home| {
            let before = home.dialogue_threads(&sid)?;
            if hiding {
                if session_running && before.active_thread_id == thread_id {
                    return Err(SandboxError::Invalid(
                        "该对话正在运行一轮回答，请先停止或等待结束后再操作".into(),
                    ));
                }
                let transcript = home.read_transcript(&sid)?;
                let (pending_questions, _) = read_session_questions_and_ink(
                    home,
                    &sid,
                    &transcript,
                    &before.active_thread_id,
                );
                if pending_questions
                    .iter()
                    .any(|q| q.state == "pending" && q.thread_id == thread_id)
                {
                    return Err(SandboxError::Invalid(
                        "该对话还有待回答的问题，请先回答或取消后再操作".into(),
                    ));
                }
            }
            let after = home.update_dialogue_thread(&sid, &thread_id, &patch)?;
            if after.active_thread_id != before.active_thread_id
                && !before
                    .threads
                    .iter()
                    .any(|t| t.thread_id == after.active_thread_id)
            {
                let workspace = home.session_workspace(&sid);
                let investigation_id =
                    mathscape_mcp::investigation::dialogue_investigation_id(&sid);
                if let Ok(Some(store)) = open_or_upgrade_session_store(&workspace) {
                    crate::review_delta::record_new_thread_baseline(
                        &store,
                        &investigation_id,
                        &home.session_dir(&sid),
                        &after.active_thread_id,
                    );
                }
            }
            Ok(after)
        })
        .await;
        updated?;
        self.dialogue(home, session_id).await
    }

    async fn cancel(&self, session_id: &str) -> Result<bool, String> {
        match self.active_round(session_id) {
            None => Ok(false),
            Some(round) => match self.round_executor(&round) {
                Some(executor) => executor
                    .cancel(&round)
                    .await
                    .map(|()| true)
                    .map_err(|error| error.to_string()),
                None => Ok(false),
            },
        }
    }

    /// Ephemeral side-ask ("问小π这一步 · 不入主线"):
    /// runs an isolated `ephemeral: true` read-only turn on the selected local
    /// harness without touching the main dialogue's transcript, events, active
    /// thread binding, rollout, or workspace digest.
    async fn side_ask(
        &self,
        home: Arc<Mutex<SandboxHome>>,
        session_id: String,
        request: SideAskRequest,
        sink: SideAskSink,
    ) -> Result<SideAskStarted, String> {
        let question = request.question.trim().to_owned();
        if question.is_empty() {
            return Err("请输入你想问小π的问题".into());
        }
        if question.chars().count() > MAX_SIDE_ASK_QUESTION_CHARS {
            return Err(format!(
                "追问内容过长（上限 {MAX_SIDE_ASK_QUESTION_CHARS} 字符）"
            ));
        }

        let backend = self.backend();
        let ask_id = format!(
            "side-{}-{}",
            std::process::id(),
            NEXT_SIDE_ASK_ID.fetch_add(1, Ordering::Relaxed)
        );
        let session_key = format!("side-ask-{session_id}-{ask_id}");

        let sid_for_read = session_id.clone();
        let (workspace, main_history) = with_home_str(&home, move |home| {
            let view = home
                .live_session(&sid_for_read)
                .map_err(|e| e.to_string())?;
            let workspace = view
                .workspace_root
                .unwrap_or_else(|| home.session_workspace(&sid_for_read));
            let threads = home
                .dialogue_threads(&sid_for_read)
                .map_err(|e| e.to_string())?;
            let main_history = home
                .read_thread_transcript(&sid_for_read, &threads.active_thread_id)
                .unwrap_or_default();
            Ok((workspace, main_history))
        })
        .await?;

        let notes = build_side_ask_notes(&request, &main_history);
        let harness = build_side_ask_harness();
        let tools = side_ask_tool_allowlist();
        let executor = self.executor(backend);

        self.side_asks().insert(
            ask_id.clone(),
            ActiveSideAsk {
                sandbox_session_id: session_id.clone(),
                session_key: session_key.clone(),
                backend,
                round_id: None,
            },
        );

        let started = async {
            executor
                .open_session(SessionSpec {
                    backend,
                    session_key: session_key.clone(),
                    workspace,
                    tools_allow: tools,
                    harness,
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
                        text: question,
                        context: notes,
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
                self.side_asks().remove(&ask_id);
                let _ = executor.close_session(&session_key).await;
                return Err(format!(
                    "未能启动本机 {} 临时答疑：{error}",
                    backend_name(backend)
                ));
            }
        };

        if let Some(slot) = self.side_asks().get_mut(&ask_id) {
            slot.round_id = Some(round.clone());
        }

        let this = self.clone();
        let pump_ask_id = ask_id.clone();
        let pump_session_id = session_id;
        let pump_session_key = session_key;
        let pump_round = round;
        tauri::async_runtime::spawn(async move {
            let mut last_error: Option<String> = None;
            let mut active_tools: HashMap<String, String> = HashMap::new();
            let mut finished: Option<(&'static str, Option<String>, Option<String>)> = None;
            while let Some(event) = stream.next().await {
                match &event.payload {
                    EventPayload::ToolCall(call) => {
                        active_tools.insert(call.call_id.as_str().to_owned(), call.tool.clone());
                        sink(SideAskUpdate::ToolStep {
                            sandbox_session_id: pump_session_id.clone(),
                            ask_id: pump_ask_id.clone(),
                            tool: call.tool.clone(),
                            status: "running".to_owned(),
                        });
                    }
                    EventPayload::ToolResult(result) => {
                        let tool = active_tools
                            .remove(result.call_id.as_str())
                            .unwrap_or_else(|| "tool".to_owned());
                        let status = serde_json::to_value(result.status)
                            .ok()
                            .and_then(|v| v.as_str().map(str::to_owned))
                            .unwrap_or_else(|| "ok".to_owned());
                        sink(SideAskUpdate::ToolStep {
                            sandbox_session_id: pump_session_id.clone(),
                            ask_id: pump_ask_id.clone(),
                            tool,
                            status,
                        });
                    }
                    EventPayload::Error(error) => last_error = Some(error.message.clone()),
                    EventPayload::TurnEnd(end) => {
                        finished = Some(match end.outcome {
                            TurnOutcome::Completed => (
                                "completed",
                                Some(
                                    executor
                                        .final_text(&pump_round)
                                        .filter(|text| !text.trim().is_empty())
                                        .unwrap_or_else(|| "（本轮没有可见回复文本）".into()),
                                ),
                                None,
                            ),
                            TurnOutcome::Cancelled => ("cancelled", None, None),
                            TurnOutcome::Failed => (
                                "failed",
                                None,
                                Some(last_error.clone().unwrap_or_else(|| "未知错误".into())),
                            ),
                        });
                        break;
                    }
                    _ => {}
                }
            }
            let (outcome, answer, error) = finished.unwrap_or_else(|| {
                (
                    "failed",
                    None,
                    Some(
                        last_error.unwrap_or_else(|| "临时答疑事件流在 turn_end 之前中断。".into()),
                    ),
                )
            });
            this.side_asks().remove(&pump_ask_id);
            let _ = executor.close_session(&pump_session_key).await;
            sink(SideAskUpdate::Finished {
                sandbox_session_id: pump_session_id,
                ask_id: pump_ask_id,
                outcome: outcome.to_owned(),
                answer,
                error,
            });
        });

        Ok(SideAskStarted {
            ask_id,
            backend: backend.as_str(),
        })
    }

    async fn cancel_side_ask(&self, ask_id: &str) -> Result<bool, String> {
        let entry = {
            let map = self.side_asks();
            map.get(ask_id)
                .and_then(|slot| slot.round_id.clone().map(|round| (slot.backend, round)))
        };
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

#[tauri::command]
pub async fn sandbox_agent_status(
    dialogue: State<'_, SandboxDialogueState>,
) -> Result<AgentStatus, String> {
    Ok(dialogue.status().await)
}

#[tauri::command]
pub async fn sandbox_set_backend(
    dialogue: State<'_, SandboxDialogueState>,
    backend: String,
) -> Result<AgentStatus, String> {
    dialogue.set_backend(backend).await
}

/// Persist the selected executor's reasoning effort for subsequent rounds.
#[tauri::command]
pub async fn sandbox_set_effort(
    dialogue: State<'_, SandboxDialogueState>,
    effort: String,
) -> Result<AgentStatus, String> {
    dialogue.set_effort(effort).await
}

/// Persist the selected executor's model selection for subsequent rounds.
#[tauri::command]
pub async fn sandbox_set_model(
    dialogue: State<'_, SandboxDialogueState>,
    model_id: String,
) -> Result<AgentStatus, String> {
    dialogue.set_model(model_id).await
}

#[tauri::command]
pub async fn sandbox_session_dialogue(
    sandbox: State<'_, SandboxState>,
    dialogue: State<'_, SandboxDialogueState>,
    sandbox_session_id: String,
) -> Result<SessionDialogue, String> {
    dialogue.dialogue(&sandbox.home(), sandbox_session_id).await
}

/// Opens a new dialogue thread (fresh agent context, same isolated copy).
#[tauri::command]
pub async fn sandbox_new_dialogue_thread(
    sandbox: State<'_, SandboxState>,
    dialogue: State<'_, SandboxDialogueState>,
    sandbox_session_id: String,
) -> Result<SessionDialogue, String> {
    dialogue
        .new_thread(&sandbox.home(), sandbox_session_id)
        .await
}

/// Switches the active dialogue thread to an existing thread on the same copy.
#[tauri::command]
pub async fn sandbox_activate_dialogue_thread(
    sandbox: State<'_, SandboxState>,
    dialogue: State<'_, SandboxDialogueState>,
    sandbox_session_id: String,
    thread_id: String,
) -> Result<SessionDialogue, String> {
    dialogue
        .activate_thread(&sandbox.home(), sandbox_session_id, thread_id)
        .await
}

/// Renames, pins, archives, soft-deletes, or restores a dialogue thread.
#[tauri::command]
pub async fn sandbox_update_dialogue_thread(
    sandbox: State<'_, SandboxState>,
    dialogue: State<'_, SandboxDialogueState>,
    sandbox_session_id: String,
    thread_id: String,
    patch: DialogueThreadPatch,
) -> Result<SessionDialogue, String> {
    dialogue
        .update_thread(&sandbox.home(), sandbox_session_id, thread_id, patch)
        .await
}

pub(crate) fn tauri_sink(app: AppHandle) -> Sink {
    Arc::new(move |update| {
        let _ = app.emit(DIALOGUE_EVENT, update);
    })
}

/// Desktop ink view "send to 小π": the same service the tablet's
/// `submit_pi_turn` uses. Refused outside a sandbox session.
#[tauri::command]
pub async fn submit_pi_ink_turn(
    desktop: State<'_, crate::DesktopState>,
    request: crate::pi_turn::PiTurnRequest,
) -> Result<crate::pi_turn::PiTurnReceipt, crate::pi_turn::PiTurnError> {
    let target = desktop
        .service()
        .pi_target()
        .ok_or_else(crate::pi_turn::PiTurnError::no_target)?;
    crate::pi_turn::submit(target, request, Arc::new(|_| {})).await
}

/// Starts one round; the reply arrives on [`DIALOGUE_EVENT`].
#[tauri::command]
pub async fn sandbox_send_message(
    app: AppHandle,
    sandbox: State<'_, SandboxState>,
    dialogue: State<'_, SandboxDialogueState>,
    sandbox_session_id: String,
    text: String,
    inquiry_id: Option<String>,
) -> Result<SendOutcome, String> {
    let sink: Sink = Arc::new(move |update| {
        let _ = app.emit(DIALOGUE_EVENT, update);
    });
    dialogue
        .send_focused(sandbox.home(), sandbox_session_id, text, inquiry_id, sink)
        .await
}

/// The question in the dock's focus capsule; every later round of the
/// session (messages, `user.ask` answers, handwritten and listening turns)
/// carries it as turn context. `None` clears it.
#[tauri::command]
pub fn sandbox_set_inquiry_focus(
    dialogue: State<'_, SandboxDialogueState>,
    sandbox_session_id: String,
    inquiry_id: Option<String>,
) {
    dialogue.set_inquiry_focus(&sandbox_session_id, inquiry_id);
}

/// The session's curation requests with their items, and the workspace policy.
#[tauri::command]
pub async fn sandbox_curation_board(
    sandbox: State<'_, SandboxState>,
    sandbox_session_id: String,
) -> Result<Value, String> {
    let home = sandbox.home();
    with_home_str(&home, move |home| {
        let view = home
            .live_session(&sandbox_session_id)
            .map_err(|e| e.to_string())?;
        let workspace = view
            .workspace_root
            .unwrap_or_else(|| home.session_workspace(&sandbox_session_id));
        curation::board(&workspace, &sandbox_session_id)
    })
    .await
}

/// The user starts a curation round from a question (their approval).
#[tauri::command]
pub async fn sandbox_create_curation(
    app: AppHandle,
    sandbox: State<'_, SandboxState>,
    dialogue: State<'_, SandboxDialogueState>,
    sandbox_session_id: String,
    input: mathscape_store_sqlite::NewCurationRequest,
) -> Result<mathscape_store_sqlite::CurationRequest, String> {
    dialogue
        .create_curation(sandbox.home(), sandbox_session_id, input, tauri_sink(app))
        .await
}

/// Approves (optionally with a changed scope) or declines a request.
#[tauri::command]
pub async fn sandbox_decide_curation(
    app: AppHandle,
    sandbox: State<'_, SandboxState>,
    dialogue: State<'_, SandboxDialogueState>,
    sandbox_session_id: String,
    request_id: String,
    approve: bool,
    scope: Option<mathscape_store_sqlite::NewCurationRequest>,
) -> Result<mathscape_store_sqlite::CurationRequest, String> {
    dialogue
        .decide_curation(
            sandbox.home(),
            sandbox_session_id,
            request_id,
            approve,
            scope,
            tauri_sink(app),
        )
        .await
}

#[tauri::command]
pub async fn sandbox_cancel_curation(
    dialogue: State<'_, SandboxDialogueState>,
    request_id: String,
) -> Result<bool, String> {
    dialogue.cancel_curation(&request_id).await
}

/// "讲给小π听": hears one of the user's receipts; the reply arrives on
/// [`DIALOGUE_EVENT`] and is copied into the receipt when the round completes.
#[tauri::command]
pub async fn sandbox_listen_receipt(
    app: AppHandle,
    sandbox: State<'_, SandboxState>,
    dialogue: State<'_, SandboxDialogueState>,
    sandbox_session_id: String,
    receipt_id: String,
) -> Result<SendOutcome, String> {
    let sink: Sink = Arc::new(move |update| {
        let _ = app.emit(DIALOGUE_EVENT, update);
    });
    dialogue
        .listen_receipt(sandbox.home(), sandbox_session_id, receipt_id, sink)
        .await
}

/// Answers an open `user.ask` pending question on the session copy and starts
/// the next Agent turn with structured `<mathscape_turn_context>` delivery.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn sandbox_answer_question(
    app: AppHandle,
    sandbox: State<'_, SandboxState>,
    dialogue: State<'_, SandboxDialogueState>,
    sandbox_session_id: String,
    question_id: String,
    text: Option<String>,
    selected_option: Option<String>,
    ink_snapshot_ref: Option<String>,
) -> Result<SendOutcome, String> {
    let sink: Sink = Arc::new(move |update| {
        let _ = app.emit(DIALOGUE_EVENT, update);
    });
    dialogue
        .answer_question(
            sandbox.home(),
            sandbox_session_id,
            question_id,
            text,
            selected_option,
            ink_snapshot_ref,
            sink,
        )
        .await
}

/// Cancels (`state = 'cancelled'`) an open `user.ask` pending question without
/// starting a new turn.
#[tauri::command]
pub async fn sandbox_dismiss_question(
    sandbox: State<'_, SandboxState>,
    dialogue: State<'_, SandboxDialogueState>,
    sandbox_session_id: String,
    question_id: String,
) -> Result<SessionDialogue, String> {
    dialogue
        .dismiss_question(&sandbox.home(), sandbox_session_id, question_id)
        .await
}

/// Returns `false` when no round was running.
#[tauri::command]
pub async fn sandbox_cancel_round(
    dialogue: State<'_, SandboxDialogueState>,
    sandbox_session_id: String,
) -> Result<bool, String> {
    dialogue.cancel(&sandbox_session_id).await
}

/// Starts an ephemeral, strictly read-only side-ask anchored to a Math Scene
/// step or 3D parameter state ("问小π这一步 · 不入主线"). Progress and completion
/// arrive on [`SIDE_ASK_EVENT`]; main dialogue history and harness threads are
/// untouched.
#[tauri::command]
pub async fn sandbox_side_ask(
    app: AppHandle,
    sandbox: State<'_, SandboxState>,
    dialogue: State<'_, SandboxDialogueState>,
    sandbox_session_id: String,
    request: SideAskRequest,
) -> Result<SideAskStarted, String> {
    let sink: SideAskSink = Arc::new(move |update| {
        let _ = app.emit(SIDE_ASK_EVENT, update);
    });
    dialogue
        .side_ask(sandbox.home(), sandbox_session_id, request, sink)
        .await
}

/// Cancels an active ephemeral side-ask round. Returns `false` if already ended.
#[tauri::command]
pub async fn sandbox_cancel_side_ask(
    dialogue: State<'_, SandboxDialogueState>,
    ask_id: String,
) -> Result<bool, String> {
    dialogue.cancel_side_ask(&ask_id).await
}

#[cfg(test)]
mod tests {
    use std::{
        path::Path,
        process::Command,
        sync::{OnceLock, mpsc},
        time::{Duration, SystemTime, UNIX_EPOCH},
    };

    use mathscape_sandbox::{EVENTS_FILE, fingerprint_workspace};

    use super::*;
    use crate::DesktopService;

    /// `mathscape-codex-fixture` (dry-run Codex app-server: no login, no
    /// model; echoes the user text as the agent message).
    fn fixture_program() -> PathBuf {
        static FIXTURE: OnceLock<PathBuf> = OnceLock::new();
        FIXTURE
            .get_or_init(|| {
                // CARGO_BIN_EXE is only available to integration tests in the binary's package.
                let output = Command::new(env!("CARGO"))
                    .current_dir(env!("CARGO_MANIFEST_DIR"))
                    .args([
                        "build",
                        "-p",
                        "mathscape-agent",
                        "--bin",
                        "mathscape-codex-fixture",
                        "--message-format=json-render-diagnostics",
                    ])
                    .output()
                    .expect("build codex fixture");
                assert!(
                    output.status.success(),
                    "building mathscape-codex-fixture failed: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
                    .find_map(|message| {
                        if message["reason"] == "compiler-artifact"
                            && message["target"]["name"] == "mathscape-codex-fixture"
                        {
                            message["executable"].as_str().map(PathBuf::from)
                        } else {
                            None
                        }
                    })
                    .expect("Cargo must report the codex fixture executable")
            })
            .clone()
    }

    struct Fixture {
        root: PathBuf,
        checkpoint: PathBuf,
        home: Arc<Mutex<SandboxHome>>,
        session_id: String,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn fixture(tag: &str) -> Fixture {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            env::temp_dir().join(format!("mathscape-s1-{tag}-{}-{nanos}", std::process::id()));
        let checkpoint = root.join("mother");
        DesktopService::open_with_credential_store(
            &checkpoint,
            Arc::new(mathscape_llm::MemoryCredentialResolver::default()),
        )
        .unwrap();
        let home = SandboxHome::open(root.join("sandbox")).unwrap();
        let record = home.register_checkpoint(&checkpoint, Some("s1")).unwrap();
        let session = home.start_session(&record.checkpoint_id).unwrap();
        Fixture {
            root,
            checkpoint,
            home: Arc::new(Mutex::new(home)),
            session_id: session.sandbox_session_id,
        }
    }

    /// Dialogue state on the fixture with its own fake Codex home under the
    /// fixture root (`codex_home` name lets one test simulate two machines)
    /// and a request log at `<root>/<codex_home>.log`.
    fn dialogue_in(fx: &Fixture, codex_home: &str, args: &[&str]) -> SandboxDialogueState {
        dialogue_with_sink(fx, codex_home, args, mathscape_resident::null_sink())
    }

    fn dialogue_with_sink(
        fx: &Fixture,
        codex_home: &str,
        args: &[&str],
        sink: mathscape_resident::EventSink,
    ) -> SandboxDialogueState {
        let home = fx.root.join(codex_home);
        std::fs::create_dir_all(&home).unwrap();
        let mut all: Vec<String> = vec![
            "--log".into(),
            fx.root
                .join(format!("{codex_home}.log"))
                .display()
                .to_string(),
        ];
        all.extend(args.iter().map(|arg| (*arg).to_owned()));
        SandboxDialogueState::with_config_and_sink(
            CodexConfig {
                program: fixture_program(),
                args: all,
                mcp_program: PathBuf::from("mathscape"),
                home: Some(home),
                ..CodexConfig::default()
            },
            sink,
        )
    }

    fn dialogue(fx: &Fixture, args: &[&str]) -> SandboxDialogueState {
        dialogue_in(fx, "codex-home", args)
    }

    fn acp_program() -> PathBuf {
        static FIXTURE: OnceLock<PathBuf> = OnceLock::new();
        FIXTURE
            .get_or_init(|| {
                let output = Command::new(env!("CARGO"))
                    .current_dir(env!("CARGO_MANIFEST_DIR"))
                    .args([
                        "build",
                        "-p",
                        "mathscape-agent",
                        "--bin",
                        "mathscape-acp-fixture",
                        "--message-format=json-render-diagnostics",
                    ])
                    .output()
                    .unwrap();
                assert!(
                    output.status.success(),
                    "{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                    .find_map(|message| {
                        (message["target"]["name"] == "mathscape-acp-fixture")
                            .then(|| message["executable"].as_str().map(PathBuf::from))
                            .flatten()
                    })
                    .unwrap()
            })
            .clone()
    }

    fn dual_dialogue(
        fx: &Fixture,
        mode: &str,
        backend_override: Option<AgentBackend>,
    ) -> SandboxDialogueState {
        let home = fx.root.join("codex-home");
        std::fs::create_dir_all(&home).unwrap();
        SandboxDialogueState::with_configs(
            CodexConfig {
                program: fixture_program(),
                home: Some(home),
                args: vec![
                    "--log".into(),
                    fx.root.join("codex-home.log").display().to_string(),
                ],
                ..CodexConfig::default()
            },
            OpenCodeConfig {
                program: acp_program(),
                args: vec![
                    "--mode".into(),
                    mode.into(),
                    "--log".into(),
                    fx.root.join("acp.log").display().to_string(),
                ],
                state_dir: fx.root.join("opencode"),
                ..OpenCodeConfig::default()
            },
            fx.root.join("agent-backend"),
            backend_override,
            mathscape_resident::null_sink(),
        )
    }

    #[test]
    fn opencode_status_selection_and_round_are_backend_aware() {
        let fx = fixture("opencode");
        let state = dual_dialogue(&fx, "normal", None);
        let status = tauri::async_runtime::block_on(state.status());
        assert_eq!(status.backend, "codex");
        assert_eq!(
            status
                .backends
                .iter()
                .map(|b| b.backend)
                .collect::<Vec<_>>(),
            ["codex", "opencode"]
        );
        assert!(status.backends.iter().all(|b| b.available));
        assert!(tauri::async_runtime::block_on(state.set_backend("unknown".into())).is_err());
        let status = tauri::async_runtime::block_on(state.set_backend("opencode".into())).unwrap();
        assert_eq!(status.program, acp_program());
        assert!(!status.effort_selection);
        assert_eq!(status.models.len(), 2);
        tauri::async_runtime::block_on(state.set_model("fixture/b".into())).unwrap();
        assert_eq!(
            tauri::async_runtime::block_on(state.status())
                .model
                .as_deref(),
            Some("fixture/b")
        );
        let (_, seen) = send_and_wait(&state, &fx, "hello OpenCode");
        assert!(
            seen.iter()
                .filter_map(|update| match update {
                    DialogueUpdate::AgentEvent { event, .. } => Some(event),
                    _ => None,
                })
                .all(|event| event["backend"] == "opencode")
        );
        let home = fx.home.lock().unwrap();
        assert!(
            home.read_transcript(&fx.session_id)
                .unwrap()
                .iter()
                .any(|line| line.text == "fixture reply")
        );
        assert_eq!(home.session(&fx.session_id).unwrap().backend, "opencode");
        assert!(
            home.ensure_harness_state_dir(&fx.session_id, "opencode")
                .unwrap()
                .is_dir()
        );
        drop(home);
        assert_eq!(
            std::fs::read_to_string(fx.root.join("agent-backend")).unwrap(),
            "opencode"
        );
        let restored = dual_dialogue(&fx, "normal", None);
        assert_eq!(restored.backend(), AgentBackend::OpenCode);
        state.close_all();
        restored.close_all();
    }

    #[test]
    fn switching_harness_rebuilds_transcript_and_preserves_backend_bindings() {
        let fx = fixture("switch-backend");
        let state = dual_dialogue(&fx, "normal", None);
        send_and_wait(&state, &fx, "codex context");
        tauri::async_runtime::block_on(state.set_backend("opencode".into())).unwrap();
        send_and_wait(&state, &fx, "opencode question");
        {
            let home = fx.home.lock().unwrap();
            let thread = &home.dialogue_threads(&fx.session_id).unwrap().threads[0];
            assert_eq!(thread.harness.as_ref().unwrap().backend, "opencode");
            assert_eq!(thread.harnesses.len(), 2);
            assert!(
                home.read_transcript(&fx.session_id)
                    .unwrap()
                    .iter()
                    .any(|line| line.text.contains("上下文已降级"))
            );
        }
        let calls = logged(&fx, "acp", "session/prompt");
        assert!(
            calls[0]["params"]["prompt"]
                .to_string()
                .contains("codex context")
        );
        tauri::async_runtime::block_on(state.set_backend("codex".into())).unwrap();
        send_and_wait(&state, &fx, "back to codex");
        let calls = logged(&fx, "codex-home", "turn/start");
        assert!(calls.last().unwrap().to_string().contains("fixture reply"));
        let home = fx.home.lock().unwrap();
        let thread = &home.dialogue_threads(&fx.session_id).unwrap().threads[0];
        assert_eq!(thread.harness.as_ref().unwrap().backend, "codex");
        assert_eq!(thread.harnesses.len(), 2);
        drop(home);
        state.close_all();
    }

    #[test]
    fn cancel_after_backend_switch_reaches_original_executor() {
        let fx = fixture("switch-cancel");
        let state = dual_dialogue(&fx, "hold", None);
        tauri::async_runtime::block_on(state.set_backend("opencode".into())).unwrap();
        let (sink, updates) = channel_sink();
        tauri::async_runtime::block_on(state.send(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "wait".into(),
            sink,
        ))
        .unwrap();
        tauri::async_runtime::block_on(state.set_backend("codex".into())).unwrap();
        assert!(tauri::async_runtime::block_on(state.cancel(&fx.session_id)).unwrap());
        let seen = wait_for(&updates, finished);
        assert!(seen.iter().any(|update| matches!(update, DialogueUpdate::AgentEvent { event, .. } if event["type"] == "turn_end" && event["payload"]["outcome"] == "cancelled")));
        assert_eq!(logged(&fx, "acp", "session/cancel").len(), 1);
        tauri::async_runtime::block_on(state.close_harness_session(&fx.session_id));
        assert!(state.opened().is_empty());
        state.close_all();
    }

    #[test]
    fn unavailable_backend_and_environment_override_cannot_be_selected_around() {
        let fx = fixture("backend-override");
        let state = dual_dialogue(&fx, "normal", Some(AgentBackend::OpenCode));
        let status = tauri::async_runtime::block_on(state.status());
        assert_eq!(status.backend, "opencode");
        assert!(!status.backend_selection);
        assert!(tauri::async_runtime::block_on(state.set_backend("codex".into())).is_err());
        let unavailable = SandboxDialogueState::with_configs(
            CodexConfig {
                program: fixture_program(),
                ..CodexConfig::default()
            },
            OpenCodeConfig {
                program: fx.root.join("not-installed"),
                ..OpenCodeConfig::default()
            },
            fx.root.join("missing-choice"),
            None,
            mathscape_resident::null_sink(),
        );
        let status = tauri::async_runtime::block_on(unavailable.status());
        assert!(!status.backends[1].available);
        assert!(
            tauri::async_runtime::block_on(unavailable.set_backend("opencode".into())).is_err()
        );
        assert!(!fx.root.join("missing-choice").exists());
        state.close_all();
        unavailable.close_all();
    }

    /// Inbound requests the fixture logged with `method`.
    fn logged(fx: &Fixture, codex_home: &str, method: &str) -> Vec<Value> {
        std::fs::read_to_string(fx.root.join(format!("{codex_home}.log")))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|line| line["method"] == method)
            .collect()
    }

    fn send_and_wait(
        state: &SandboxDialogueState,
        fx: &Fixture,
        text: &str,
    ) -> (SendOutcome, Vec<DialogueUpdate>) {
        let (sink, updates) = channel_sink();
        let sent = tauri::async_runtime::block_on(state.send(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            text.into(),
            sink,
        ))
        .unwrap();
        let seen = wait_for(&updates, finished);
        (sent, seen)
    }

    fn channel_sink() -> (Sink, mpsc::Receiver<DialogueUpdate>) {
        let (sender, receiver) = mpsc::channel();
        let sender = Mutex::new(sender);
        let sink: Sink = Arc::new(move |update| {
            let _ = sender.lock().unwrap().send(update);
        });
        (sink, receiver)
    }

    fn wait_for(
        receiver: &mpsc::Receiver<DialogueUpdate>,
        mut done: impl FnMut(&DialogueUpdate) -> bool,
    ) -> Vec<DialogueUpdate> {
        let mut seen = Vec::new();
        loop {
            let update = receiver
                .recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|_| panic!("timed out; saw {seen:?}"));
            let stop = done(&update);
            seen.push(update);
            if stop {
                return seen;
            }
        }
    }

    fn finished(update: &DialogueUpdate) -> bool {
        matches!(update, DialogueUpdate::RoundFinished { .. })
    }

    fn event_types(events: &[Value]) -> Vec<String> {
        events
            .iter()
            .map(|event| event["type"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    #[test]
    fn round_harness_grants_lean_root_skill_and_scratch() {
        let dir = tempfile::tempdir().unwrap();
        let checkpoint = dir.path().join("mother");
        let profiles = checkpoint.join(mathscape_tool_lean::WORKSPACE_PROFILE_DIR);
        std::fs::create_dir_all(&profiles).unwrap();
        let scratch = dir.path().join("scratch");
        let tools = vec!["lean.check".to_owned()];
        let (harness, record) = round_harness(Some(&checkpoint), scratch.clone(), &tools);
        if std::env::var_os(LEAN_PROFILE_ROOT_ENV).is_none() {
            let root = profiles.canonicalize().unwrap();
            assert_eq!(harness.read_roots, vec![root.clone()]);
            assert!(
                harness
                    .env
                    .iter()
                    .any(|(k, v)| k == LEAN_PROFILE_ROOT_ENV && Path::new(v) == root)
            );
            assert_eq!(record["lean_profile_root"]["source"], "workspace");
        }
        assert_eq!(harness.scratch_dir.as_deref(), Some(scratch.as_path()));
        assert!(harness.uses_permission_profile());
        assert_eq!(harness.skill_roots.len(), 1, "repo skill pack should load");
        assert!(
            harness
                .instructions
                .as_deref()
                .is_some_and(|text| text.contains("mathscape-worknet"))
        );
        assert_eq!(record["schema"], "mathscape.sandbox_harness.v0");
        assert_eq!(record["skill"]["name"], "mathscape-worknet");
        assert_eq!(record["network"], false);
        assert_eq!(record["tools"], json!(["lean.check"]));
    }

    #[test]
    fn round_harness_without_profiles_grants_no_lean_root() {
        let dir = tempfile::tempdir().unwrap();
        if std::env::var_os(LEAN_PROFILE_ROOT_ENV).is_some() {
            return;
        }
        let (harness, record) = round_harness(Some(dir.path()), dir.path().join("s"), &[]);
        // A platform data root may exist on a dev machine; it must be a dir.
        for root in &harness.read_roots {
            assert!(root.is_dir());
        }
        if harness.read_roots.is_empty() {
            assert!(record["lean_profile_root"].is_null());
        }
    }

    #[test]
    fn round_streams_events_and_records_reply_inside_session() {
        let fx = fixture("round");
        let before = fingerprint_workspace(&fx.checkpoint).unwrap();
        let state = dialogue(&fx, &["app-server"]);
        let (sink, updates) = channel_sink();

        let sent = tauri::async_runtime::block_on(state.send(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "  解释紧集  ".into(),
            Arc::clone(&sink),
        ))
        .unwrap();
        assert_eq!(sent.user_entry.text, "解释紧集");
        let seen = wait_for(&updates, finished);
        assert!(seen.iter().any(|u| matches!(
            u,
            DialogueUpdate::AgentEvent { event, .. } if event["type"] == "tool_call"
        )));

        let view = tauri::async_runtime::block_on(state.dialogue(&fx.home, fx.session_id.clone()))
            .unwrap();
        assert_eq!(view.active_round_id, None);
        assert_eq!(
            event_types(&view.events),
            [
                "turn_start",
                "tool_call",
                "tool_result",
                "tool_call",
                "tool_result",
                "tool_call",
                "tool_result",
                "usage",
                "turn_end"
            ]
        );
        assert_eq!(view.transcript.len(), 2);
        assert_eq!(view.transcript[0].role, TranscriptRole::User);
        let reply = &view.transcript[1];
        assert_eq!(reply.role, TranscriptRole::Agent);
        assert_eq!(reply.outcome.as_deref(), Some("completed"));
        assert_eq!(reply.round_id.as_deref(), Some(sent.round_id.as_str()));
        assert!(reply.text.ends_with("解释紧集"), "{}", reply.text);

        // Second round continues the same Codex thread: no transcript
        // replay, just the user text plus a turn-context item.
        tauri::async_runtime::block_on(state.send(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "再举个例子".into(),
            sink,
        ))
        .unwrap();
        wait_for(&updates, finished);
        assert_eq!(logged(&fx, "codex-home", "initialize").len(), 1);
        assert_eq!(logged(&fx, "codex-home", "thread/start").len(), 1);
        let turns = logged(&fx, "codex-home", "turn/start");
        assert_eq!(turns.len(), 2);
        let first = turns[0]["params"]["input"].as_array().unwrap();
        let first_context = first[0]["text"].as_str().unwrap();
        assert!(first_context.contains("<mathscape_turn_context>"));
        assert!(first_context.contains("沙箱探索会话"));
        assert!(first_context.contains("SKILL.md"), "{first_context}");
        assert_eq!(first[1]["text"], "解释紧集");
        let second = turns[1]["params"]["input"].as_array().unwrap();
        let second_context = second[0]["text"].as_str().unwrap();
        assert!(
            second_context.contains("工作区没有变化"),
            "{second_context}"
        );
        assert!(
            !second_context.contains("SKILL.md"),
            "skill read only on turn 1"
        );
        assert_eq!(second[1]["text"], "再举个例子");
        let home = fx.home.lock().unwrap();
        let transcript = home.read_transcript(&fx.session_id).unwrap();
        assert_eq!(transcript.len(), 4);
        assert_eq!(transcript[3].text, "再举个例子");
        let binding = home.dialogue_threads(&fx.session_id).unwrap().threads[0]
            .harness
            .clone()
            .expect("harness binding");
        assert_eq!(binding.backend, "codex");
        assert_eq!(binding.thread_id, "thr_fixture");
        assert!(binding.last_turn_at.is_some());
        let copy = home
            .session_dir(&fx.session_id)
            .join("harness/codex")
            .join(binding.rollout_file.as_deref().expect("rollout copy"));
        assert!(copy.is_file(), "{}", copy.display());
        assert_eq!(
            std::fs::read_to_string(home.current_round_path(&fx.session_id))
                .unwrap()
                .trim(),
            transcript[3].round_id.as_deref().unwrap()
        );
        assert!(home.events_path(&fx.session_id).is_file());
        let record = home.session(&fx.session_id).unwrap();
        assert_eq!(record.backend, "codex");
        assert_eq!(record.tool_allowlist, sandbox_tool_allowlist());
        assert_eq!(record.tool_allowlist.len(), 25);
        let export = home.export_session(&fx.session_id, None, None).unwrap();
        assert!(export.export_dir.join(EVENTS_FILE).is_file());
        drop(home);
        // Nothing reached the checkpoint (= mother workspace here).
        assert!(
            fingerprint_workspace(&fx.checkpoint)
                .unwrap()
                .same_content(&before)
        );
        assert!(!fx.checkpoint.join(EVENTS_FILE).exists());
    }

    #[test]
    fn new_thread_starts_empty_context_on_same_copy() {
        let fx = fixture("thread");
        let state = dialogue(&fx, &["app-server"]);
        let (sink, updates) = channel_sink();
        tauri::async_runtime::block_on(state.send(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "调试旧功能".into(),
            Arc::clone(&sink),
        ))
        .unwrap();
        wait_for(&updates, finished);

        let view =
            tauri::async_runtime::block_on(state.new_thread(&fx.home, fx.session_id.clone()))
                .unwrap();
        assert_eq!(view.active_thread_id, "d2");
        assert_eq!(view.threads.len(), 2);
        // Full history is still returned for read-only browsing.
        assert_eq!(view.transcript.len(), 2);
        let workspace = fx.home.lock().unwrap().session_workspace(&fx.session_id);

        tauri::async_runtime::block_on(state.send(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "新问题".into(),
            sink,
        ))
        .unwrap();
        wait_for(&updates, finished);
        let home = fx.home.lock().unwrap();
        let d2 = home.read_thread_transcript(&fx.session_id, "d2").unwrap();
        assert_eq!(d2.len(), 2, "{d2:?}");
        // A new Codex thread: old thread content is not replayed, and the
        // agent is told the copy may hold earlier state.
        assert_eq!(d2[1].text, "新问题");
        let starts = logged(&fx, "codex-home", "thread/start");
        assert_eq!(starts.len(), 2);
        let turns = logged(&fx, "codex-home", "turn/start");
        let last = turns.last().unwrap();
        assert_eq!(last["params"]["threadId"], "thr_fixture-2");
        let context = last["params"]["input"][0]["text"].as_str().unwrap();
        assert!(context.contains("新开的一条对话"), "{context}");
        assert!(!last.to_string().contains("调试旧功能"));
        let threads = home.dialogue_threads(&fx.session_id).unwrap().threads;
        assert_eq!(
            threads[0].harness.as_ref().unwrap().thread_id,
            "thr_fixture"
        );
        assert_eq!(
            threads[1].harness.as_ref().unwrap().thread_id,
            "thr_fixture-2"
        );
        assert_eq!(home.session_workspace(&fx.session_id), workspace);
        assert_eq!(
            home.read_thread_transcript(&fx.session_id, "d1")
                .unwrap()
                .len(),
            2
        );
        drop(home);

        // Mutate workspace during d2 (create an ink note), then switch back to d1:
        // d1 resumes its own Codex thread (`thr_fixture`) and sees the workspace diff!
        {
            let mut document: mathscape_domain::InkLabDocument =
                serde_json::from_str(include_str!("../../../testdata/ink/p0/trace.json")).unwrap();
            document.operations.clear();
            DesktopService::open_with_credential_store(
                &workspace,
                Arc::new(mathscape_llm::MemoryCredentialResolver::default()),
            )
            .unwrap()
            .create_ink_document(crate::ink::CreateInkDocumentRequest {
                document,
                session_id: "sess-d2".into(),
                writer_id: "tablet".into(),
                device: json!({}),
                request_id: None,
                title_mode: None,
            })
            .unwrap();
        }
        let switched = tauri::async_runtime::block_on(state.activate_thread(
            &fx.home,
            fx.session_id.clone(),
            "d1".into(),
        ))
        .unwrap();
        assert_eq!(switched.active_thread_id, "d1");

        let (sink2, updates2) = channel_sink();
        tauri::async_runtime::block_on(state.send(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "回到对话1继续追问".into(),
            sink2,
        ))
        .unwrap();
        wait_for(&updates2, finished);

        let home = fx.home.lock().unwrap();
        let d1 = home.read_thread_transcript(&fx.session_id, "d1").unwrap();
        assert_eq!(d1.len(), 4, "{d1:?}");
        assert_eq!(d1[2].text, "回到对话1继续追问");
        assert_eq!(
            home.read_thread_transcript(&fx.session_id, "d2")
                .unwrap()
                .len(),
            2
        );
        let turns = logged(&fx, "codex-home", "turn/start");
        let resumed_d1_turn = turns.last().unwrap();
        assert_eq!(resumed_d1_turn["params"]["threadId"], "thr_fixture");
        let d1_ctx = resumed_d1_turn["params"]["input"][0]["text"]
            .as_str()
            .unwrap();
        assert!(d1_ctx.contains("自上轮以来工作区变化"), "{d1_ctx}");
        assert!(d1_ctx.contains("手稿数：0 → 1"), "{d1_ctx}");
    }

    #[test]
    fn cancel_ends_round_with_system_line_and_blocks_overlap() {
        let fx = fixture("cancel");
        let state = dialogue(&fx, &["--hold", "app-server"]);
        let (sink, updates) = channel_sink();
        tauri::async_runtime::block_on(state.send(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "慢慢想".into(),
            Arc::clone(&sink),
        ))
        .unwrap();
        wait_for(
            &updates,
            |u| matches!(u, DialogueUpdate::AgentEvent { event, .. } if event["type"] == "tool_call"),
        );
        let overlap = tauri::async_runtime::block_on(state.send(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "插队".into(),
            sink,
        ));
        assert!(overlap.unwrap_err().contains("上一轮还没结束"));
        // No thread switch while a round streams.
        let switch =
            tauri::async_runtime::block_on(state.new_thread(&fx.home, fx.session_id.clone()));
        assert!(switch.unwrap_err().contains("当前一轮还没结束"));
        let reactivate = tauri::async_runtime::block_on(state.activate_thread(
            &fx.home,
            fx.session_id.clone(),
            "d1".into(),
        ));
        assert!(reactivate.unwrap_err().contains("当前一轮还没结束"));
        assert!(tauri::async_runtime::block_on(state.cancel(&fx.session_id)).unwrap());
        wait_for(&updates, finished);
        assert!(!tauri::async_runtime::block_on(state.cancel(&fx.session_id)).unwrap());

        let home = fx.home.lock().unwrap();
        let transcript = home.read_transcript(&fx.session_id).unwrap();
        assert_eq!(transcript.len(), 2, "{transcript:?}");
        assert_eq!(transcript[1].role, TranscriptRole::System);
        assert_eq!(transcript[1].outcome.as_deref(), Some("cancelled"));
        let types = event_types(&home.read_events(&fx.session_id).unwrap());
        assert!(types.contains(&"cancel".to_owned()));
        assert_eq!(types.last().map(String::as_str), Some("turn_end"));
    }

    #[test]
    fn harness_failure_is_a_system_line_not_a_fake_reply() {
        let fx = fixture("auth");
        let state = dialogue(&fx, &["--reject-auth", "app-server"]);
        let (sink, updates) = channel_sink();
        let sent = tauri::async_runtime::block_on(state.send(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "你好".into(),
            sink,
        ));
        if sent.is_ok() {
            wait_for(&updates, finished);
        }
        let home = fx.home.lock().unwrap();
        let transcript = home.read_transcript(&fx.session_id).unwrap();
        assert_eq!(transcript.len(), 2, "{transcript:?}");
        assert_eq!(transcript[1].role, TranscriptRole::System);
        assert_eq!(transcript[1].outcome.as_deref(), Some("failed"));
        assert!(!transcript.iter().any(|e| e.role == TranscriptRole::Agent));
        drop(home);
        assert!(state.active_round(&fx.session_id).is_none());
        assert!(state.active().is_empty());
    }

    #[test]
    fn discard_mid_round_leaves_no_session_bytes() {
        let fx = fixture("discard");
        let state = dialogue(&fx, &["--hold", "app-server"]);
        let (sink, updates) = channel_sink();
        tauri::async_runtime::block_on(state.send(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "长任务".into(),
            sink,
        ))
        .unwrap();
        wait_for(
            &updates,
            |u| matches!(u, DialogueUpdate::AgentEvent { event, .. } if event["type"] == "tool_call"),
        );
        tauri::async_runtime::block_on(state.cancel_session_round(&fx.session_id));
        tauri::async_runtime::block_on(state.close_harness_session(&fx.session_id));
        let session_dir = {
            let home = fx.home.lock().unwrap();
            home.discard_session(&fx.session_id).unwrap();
            home.session_dir(&fx.session_id)
        };
        wait_for(&updates, finished);
        assert!(!session_dir.exists());
        let refused =
            tauri::async_runtime::block_on(state.dialogue(&fx.home, fx.session_id.clone()));
        assert!(refused.is_err());
    }

    #[test]
    fn rejects_empty_and_oversized_messages() {
        let fx = fixture("limits");
        let state = dialogue(&fx, &["app-server"]);
        let (sink, _updates) = channel_sink();
        for text in ["   ".to_owned(), "长".repeat(MAX_MESSAGE_CHARS + 1)] {
            let result = tauri::async_runtime::block_on(state.send(
                Arc::clone(&fx.home),
                fx.session_id.clone(),
                text,
                Arc::clone(&sink),
            ));
            assert!(result.is_err());
        }
        assert!(state.active().is_empty());
        let home = fx.home.lock().unwrap();
        assert!(home.read_transcript(&fx.session_id).unwrap().is_empty());
    }

    #[test]
    fn app_server_lifecycle_goes_to_the_resident_process_log() {
        let fx = fixture("resident-log");
        let log = crate::resident_log::log_file(Some(&fx.root.join("logs"))).unwrap();
        let state = dialogue_with_sink(
            &fx,
            "codex-home",
            &["app-server"],
            crate::resident_log::jsonl_sink(Some(log.clone())),
        );
        send_and_wait(&state, &fx, "你好");
        tauri::async_runtime::block_on(state.close_harness_session(&fx.session_id));
        let lines: Vec<Value> = std::fs::read_to_string(&log)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let instance = format!("codex-app-server:{}", fx.session_id);
        let kinds: Vec<&str> = lines
            .iter()
            .inspect(|line| {
                assert_eq!(line["schema"], "mathscape.resident_event.v0");
                assert_eq!(line["event"]["instance"], instance.as_str());
            })
            .map(|line| line["event"]["kind"].as_str().unwrap())
            .collect();
        for kind in ["spawn", "ready", "shutdown", "exit"] {
            assert!(kinds.contains(&kind), "{kind} missing in {kinds:?}");
        }
        let spawn = lines
            .iter()
            .find(|l| l["event"]["kind"] == "spawn")
            .unwrap();
        assert!(spawn["event"]["pid"].as_u64().is_some());
        // The key names the session (Debug-formatted, like Loogle's).
        assert!(
            spawn["event"]["key"]
                .as_str()
                .unwrap()
                .contains(&format!("{}#", fx.session_id))
        );
        state.close_all();
    }

    #[test]
    fn skill_change_restarts_the_app_server_and_tells_the_agent() {
        let fx = fixture("skill-change");
        let state = dialogue(&fx, &["app-server"]);
        send_and_wait(&state, &fx, "记住 X");
        if load_worknet_skill(&locate_skills_root().unwrap()).is_err() {
            state.close_all();
            return;
        }
        // Pretend the last turn ran with an older skill.
        {
            let home = fx.home.lock().unwrap();
            let threads = home.dialogue_threads(&fx.session_id).unwrap();
            let active = threads
                .threads
                .iter()
                .find(|t| t.thread_id == threads.active_thread_id)
                .unwrap();
            let mut binding = active.harness.clone().expect("bound after a turn");
            binding.skill_sha256 = Some("old".into());
            binding.skill_version = Some("0.0.1".into());
            home.set_thread_harness(&fx.session_id, &active.thread_id, Some(binding))
                .unwrap();
        }
        send_and_wait(&state, &fx, "X 是什么");
        // A fresh app-server (new handshake) resumed the same thread.
        assert_eq!(logged(&fx, "codex-home", "initialize").len(), 2);
        let resume = logged(&fx, "codex-home", "thread/resume");
        assert_eq!(resume.len(), 1);
        assert_eq!(resume[0]["params"]["threadId"], "thr_fixture");
        let turns = logged(&fx, "codex-home", "turn/start");
        let input = turns.last().unwrap()["params"]["input"].to_string();
        assert!(input.contains("工具/skill 已更新到"), "{input}");
        assert!(input.contains("0.0.1"), "{input}");
        assert!(input.contains("工具搜索/发现"), "{input}");
        state.close_all();
    }

    #[test]
    fn legacy_codex_prefix_rebuilds_thread_once_and_resumes_thereafter() {
        let fx = fixture("legacy-codex-prefix");
        let state = dialogue(&fx, &["app-server"]);
        send_and_wait(&state, &fx, "先记住正交分解的两个例子");
        assert_eq!(logged(&fx, "codex-home", "thread/start").len(), 1);
        assert_eq!(logged(&fx, "codex-home", "thread/resume").len(), 0);
        // Simulate a legacy Codex thread (e.g. created before C1) whose frozen
        // `developerInstructions` predates `CODEX_PREFIX_VERSION`.
        {
            let home = fx.home.lock().unwrap();
            let threads = home.dialogue_threads(&fx.session_id).unwrap();
            let active = threads
                .threads
                .iter()
                .find(|t| t.thread_id == threads.active_thread_id)
                .unwrap();
            let mut binding = active.harness.clone().expect("bound after turn 1");
            assert_eq!(binding.prefix_version, Some(CODEX_PREFIX_VERSION));
            binding.prefix_version = None;
            home.set_thread_harness(&fx.session_id, &active.thread_id, Some(binding))
                .unwrap();
        }

        // Turn 2: rotates to a fresh Codex thread in place, rebuilds recent
        // transcript lines into the prompt, and stamps `CODEX_PREFIX_VERSION`.
        send_and_wait(&state, &fx, "接下来把共识写进状态卡");
        assert_eq!(logged(&fx, "codex-home", "initialize").len(), 2);
        assert_eq!(logged(&fx, "codex-home", "thread/start").len(), 2);
        assert_eq!(logged(&fx, "codex-home", "thread/resume").len(), 0);
        let turns = logged(&fx, "codex-home", "turn/start");
        let turn2_input = turns.last().unwrap()["params"]["input"].to_string();
        assert!(
            turn2_input.contains("先记住正交分解的两个例子"),
            "rebuilt prompt must keep recent dialogue history: {turn2_input}"
        );
        {
            let home = fx.home.lock().unwrap();
            let transcript = home.read_transcript(&fx.session_id).unwrap();
            assert!(
                transcript.iter().any(|entry| {
                    entry.role == TranscriptRole::System
                        && entry.text.contains("旧对话前缀锁定了早期 MCP 工具列表")
                }),
                "expected legacy prefix upgrade notice in transcript"
            );
            let threads = home.dialogue_threads(&fx.session_id).unwrap();
            let active = threads
                .threads
                .iter()
                .find(|t| t.thread_id == threads.active_thread_id)
                .unwrap();
            assert_eq!(
                active.harness.as_ref().and_then(|b| b.prefix_version),
                Some(CODEX_PREFIX_VERSION)
            );
        }

        // Turn 3: now that `prefix_version` is upgraded, resumes natively
        // without rebuilding again.
        send_and_wait(&state, &fx, "继续讨论第三步");
        assert_eq!(logged(&fx, "codex-home", "thread/start").len(), 2);
        assert_eq!(logged(&fx, "codex-home", "thread/resume").len(), 0);
        assert_eq!(logged(&fx, "codex-home", "turn/start").len(), 3);
        // Closing and reopening the app-server also resumes cleanly via `thread/resume`.
        tauri::async_runtime::block_on(state.close_harness_session(&fx.session_id));
        send_and_wait(&state, &fx, "重连后第四步");
        assert_eq!(logged(&fx, "codex-home", "thread/start").len(), 2);
        assert_eq!(logged(&fx, "codex-home", "thread/resume").len(), 1);
        state.close_all();
    }

    #[test]
    fn closed_session_resumes_the_thread_and_restores_on_another_machine() {
        let fx = fixture("resume");
        let state = dialogue(&fx, &["app-server"]);
        send_and_wait(&state, &fx, "记住 X");
        // Discard-free close (session switch / app exit).
        tauri::async_runtime::block_on(state.close_harness_session(&fx.session_id));
        let (_, seen) = send_and_wait(&state, &fx, "X 是什么");
        assert!(!seen.iter().any(|u| matches!(
            u,
            DialogueUpdate::Transcript { entry, .. } if entry.text.contains("上下文已降级")
        )));
        let resume = logged(&fx, "codex-home", "thread/resume");
        assert_eq!(resume.len(), 1);
        assert_eq!(resume[0]["params"]["threadId"], "thr_fixture");
        assert_eq!(logged(&fx, "codex-home", "thread/start").len(), 1);
        state.close_all();

        // Another machine: empty Codex home; the session dir's rollout copy
        // is restored and the same thread continues.
        let other = dialogue_in(&fx, "other-home", &["app-server"]);
        send_and_wait(&other, &fx, "继续");
        assert_eq!(logged(&fx, "other-home", "thread/start").len(), 0);
        // First by id (not in this home), then after restoring the copy.
        assert_eq!(logged(&fx, "other-home", "thread/resume").len(), 2);
        let restored = fx.root.join("other-home/sessions/mathscape");
        assert!(
            std::fs::read_dir(&restored).unwrap().next().is_some(),
            "rollout restored under {}",
            restored.display()
        );
        let home = fx.home.lock().unwrap();
        let transcript = home.read_transcript(&fx.session_id).unwrap();
        assert!(!transcript.iter().any(|e| e.text.contains("上下文已降级")));
        other.close_all();
    }

    #[test]
    fn lost_harness_thread_degrades_to_a_rebuilt_prompt_with_a_notice() {
        let fx = fixture("degraded");
        let state = dialogue(&fx, &["app-server"]);
        send_and_wait(&state, &fx, "第一问");
        {
            // The Codex thread is gone and no copy exists.
            let home = fx.home.lock().unwrap();
            let mut binding = home.dialogue_threads(&fx.session_id).unwrap().threads[0]
                .harness
                .clone()
                .unwrap();
            binding.thread_id = "thr_missing".into();
            binding.rollout_file = None;
            home.set_thread_harness(&fx.session_id, "d1", Some(binding))
                .unwrap();
        }
        tauri::async_runtime::block_on(state.close_harness_session(&fx.session_id));
        send_and_wait(&state, &fx, "第二问");
        let home = fx.home.lock().unwrap();
        let transcript = home.read_transcript(&fx.session_id).unwrap();
        let notice = transcript
            .iter()
            .find(|entry| entry.text.starts_with("上下文已降级"))
            .expect("degraded notice");
        assert_eq!(notice.role, TranscriptRole::System);
        assert_eq!(notice.outcome.as_deref(), Some("degraded"));
        // The fixture echoes the rebuilt prompt: it carries the history.
        let reply = transcript.last().unwrap();
        assert_eq!(reply.role, TranscriptRole::Agent);
        assert!(reply.text.contains("[用户] 第一问"), "{}", reply.text);
        assert!(reply.text.ends_with("第二问"));
        let binding = home.dialogue_threads(&fx.session_id).unwrap().threads[0]
            .harness
            .clone()
            .unwrap();
        assert_ne!(binding.thread_id, "thr_missing");
        drop(home);
        state.close_all();
    }

    #[test]
    fn legacy_dialogue_without_binding_is_rebuilt_once() {
        let fx = fixture("legacy");
        {
            let home = fx.home.lock().unwrap();
            home.append_thread_transcript(
                &fx.session_id,
                "d1",
                TranscriptRole::User,
                "旧问题",
                None,
                None,
            )
            .unwrap();
            home.append_thread_transcript(
                &fx.session_id,
                "d1",
                TranscriptRole::Agent,
                "旧回答",
                Some("old-round"),
                Some("completed"),
            )
            .unwrap();
        }
        let state = dialogue(&fx, &["app-server"]);
        send_and_wait(&state, &fx, "新问题");
        send_and_wait(&state, &fx, "再问");
        let home = fx.home.lock().unwrap();
        let transcript = home.read_transcript(&fx.session_id).unwrap();
        let notices = transcript
            .iter()
            .filter(|entry| entry.text.starts_with("上下文已降级"))
            .count();
        assert_eq!(notices, 1, "{transcript:?}");
        let last = transcript.last().unwrap();
        assert_eq!(last.text, "再问", "second turn continues the new thread");
        drop(home);
        state.close_all();
    }

    #[test]
    fn a_focused_message_carries_the_users_inquiry_as_turn_context() {
        use mathscape_store_sqlite::{InquiryMode, NewInquiry, SqliteArtifactStore};

        let fx = fixture("inquiry-focus");
        let state = dialogue(&fx, &["app-server"]);
        let _ = send_and_wait(&state, &fx, "先热身一下");
        let workspace = fx.home.lock().unwrap().session_workspace(&fx.session_id);
        SqliteArtifactStore::prepare(&workspace.join("mathscape.sqlite3"))
            .unwrap()
            .create_inquiry(
                "mathscape:inquiry/focus",
                &NewInquiry {
                    text: "定理 8 的分母为什么是特征多项式？".into(),
                    refined_text: None,
                    mode: InquiryMode::Unblock,
                    parent_id: None,
                    anchors: vec![],
                },
                "mathscape-desktop-user",
                "2026-12-10T00:00:00Z",
            )
            .unwrap();
        let (sink, updates) = channel_sink();
        tauri::async_runtime::block_on(state.send_focused(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "从哪里开始看？".into(),
            Some("mathscape:inquiry/focus".into()),
            sink,
        ))
        .unwrap();
        let _ = wait_for(&updates, finished);
        let turns = logged(&fx, "codex-home", "turn/start");
        let last = turns.last().expect("focused turn/start").to_string();
        assert!(last.contains("mathscape.inquiry_focus"), "{last}");
        assert!(last.contains("mathscape:inquiry/focus"), "{last}");
        assert!(last.contains("unblock"), "{last}");
        // An unfocused message carries no inquiry note.
        let _ = send_and_wait(&state, &fx, "继续");
        let turns = logged(&fx, "codex-home", "turn/start");
        assert!(
            !turns
                .last()
                .unwrap()
                .to_string()
                .contains("mathscape.inquiry_focus")
        );
    }

    #[test]
    fn focused_inquiry_inherits_ancestor_ink_anchors_with_live_metadata() {
        use mathscape_store_sqlite::{InquiryAnchor, InquiryMode, NewInquiry, SqliteArtifactStore};

        let fx = fixture("inquiry-focus-ink");
        let state = dialogue(&fx, &["app-server"]);
        let _ = send_and_wait(&state, &fx, "初始化线程");
        let workspace = fx.home.lock().unwrap().session_workspace(&fx.session_id);
        pi_write_note_at(&workspace);
        let mut store = SqliteArtifactStore::prepare(&workspace.join("mathscape.sqlite3")).unwrap();
        store
            .create_inquiry(
                "mathscape:inquiry/root-ink",
                &NewInquiry {
                    text: "梳理正交分解推导".into(),
                    refined_text: None,
                    mode: InquiryMode::Mastery,
                    parent_id: None,
                    anchors: vec![InquiryAnchor::InkNote {
                        document_id: PI_NOTE.to_owned(),
                    }],
                },
                "mathscape-desktop-user",
                "2026-12-10T00:00:00Z",
            )
            .unwrap();
        store
            .create_inquiry(
                "mathscape:inquiry/child-ink",
                &NewInquiry {
                    text: "手稿第 2 步的正交性怎么证？".into(),
                    refined_text: None,
                    mode: InquiryMode::Unblock,
                    parent_id: Some("mathscape:inquiry/root-ink".into()),
                    anchors: vec![],
                },
                "mathscape-desktop-user",
                "2026-12-10T00:01:00Z",
            )
            .unwrap();
        store
            .create_inquiry(
                "mathscape:inquiry/grand-ink",
                &NewInquiry {
                    text: "这一步需要有限维条件吗？".into(),
                    refined_text: None,
                    mode: InquiryMode::Unblock,
                    parent_id: Some("mathscape:inquiry/child-ink".into()),
                    anchors: vec![],
                },
                "mathscape-desktop-user",
                "2026-12-10T00:02:00Z",
            )
            .unwrap();
        drop(store);

        // Focus level-2 child: inherits root ink anchor with live title + page_count.
        let (sink, updates) = channel_sink();
        tauri::async_runtime::block_on(state.send_focused(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "看看我手稿上的第二步".into(),
            Some("mathscape:inquiry/child-ink".into()),
            sink,
        ))
        .unwrap();
        let _ = wait_for(&updates, finished);
        let child_turn = logged(&fx, "codex-home", "turn/start")
            .last()
            .expect("child turn")
            .to_string();
        assert!(child_turn.contains("inherited_anchors"), "{child_turn}");
        assert!(child_turn.contains(PI_NOTE), "{child_turn}");
        assert!(child_turn.contains("推演"), "{child_turn}");
        assert!(child_turn.contains("page_count"), "{child_turn}");
        assert!(child_turn.contains("ink.page_image"), "{child_turn}");
        assert!(
            child_turn.contains("mathscape:inquiry/root-ink"),
            "{child_turn}"
        );

        // Focus level-3 grandchild: also inherits root ink anchor through grandparent chain.
        let (sink2, updates2) = channel_sink();
        tauri::async_runtime::block_on(state.send_focused(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "有限维用在哪？".into(),
            Some("mathscape:inquiry/grand-ink".into()),
            sink2,
        ))
        .unwrap();
        let _ = wait_for(&updates2, finished);
        let grand_turn = logged(&fx, "codex-home", "turn/start")
            .last()
            .expect("grand turn")
            .to_string();
        assert!(grand_turn.contains("inherited_anchors"), "{grand_turn}");
        assert!(grand_turn.contains(PI_NOTE), "{grand_turn}");
        assert!(grand_turn.contains("推演"), "{grand_turn}");
    }

    #[test]
    fn focused_active_working_claim_rides_on_turn_context_and_stops_when_parked() {
        use mathscape_store_sqlite::{
            InquiryMode, NewInquiry, SqliteArtifactStore, UserWorkingClaimAction,
        };

        let fx = fixture("working-claim-ctx");
        let state = dialogue(&fx, &["app-server"]);
        let _ = send_and_wait(&state, &fx, "热身");
        let workspace = fx.home.lock().unwrap().session_workspace(&fx.session_id);
        let mut store = SqliteArtifactStore::prepare(&workspace.join("mathscape.sqlite3")).unwrap();
        let inq_id = "mathscape:inquiry/c1-focus";
        store
            .create_inquiry(
                inq_id,
                &NewInquiry {
                    text: "形式幂级数和实数代值何时一致？".into(),
                    refined_text: None,
                    mode: InquiryMode::Perspective,
                    parent_id: None,
                    anchors: vec![],
                },
                "mathscape-desktop-user",
                "2026-12-21T00:00:00Z",
            )
            .unwrap();
        let claim = store
            .apply_user_working_claim_action(UserWorkingClaimAction::Create {
                inquiry_id: inq_id.into(),
                user_claim: "两边都能在任意实数代值".into(),
                ink_ref: None,
            })
            .unwrap();
        drop(store);

        let (sink, updates) = channel_sink();
        tauri::async_runtime::block_on(state.send_focused(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "看看我这个想法对不对".into(),
            Some(inq_id.into()),
            sink,
        ))
        .unwrap();
        let _ = wait_for(&updates, finished);
        let turns = logged(&fx, "codex-home", "turn/start");
        let last = turns.last().unwrap().to_string();
        assert!(last.contains("mathscape.working_claim"), "{last}");
        assert!(last.contains(&claim.claim_id), "{last}");
        assert!(last.contains("两边都能在任意实数代值"), "{last}");

        // Parking the claim stops injecting `mathscape.working_claim` on subsequent turns.
        SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3"))
            .unwrap()
            .apply_user_working_claim_action(UserWorkingClaimAction::Park {
                claim_id: claim.claim_id,
            })
            .unwrap();
        let (sink2, updates2) = channel_sink();
        tauri::async_runtime::block_on(state.send_focused(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "换个角度继续".into(),
            Some(inq_id.into()),
            sink2,
        ))
        .unwrap();
        let _ = wait_for(&updates2, finished);
        let turns2 = logged(&fx, "codex-home", "turn/start");
        assert!(
            !turns2
                .last()
                .unwrap()
                .to_string()
                .contains("mathscape.working_claim")
        );
    }

    #[test]
    fn focused_active_study_route_rides_on_turn_context_and_omits_completed() {
        use mathscape_store_sqlite::{
            InquiryMode, NewInquiry, SqliteArtifactStore, StudyRoute, StudyStep,
        };

        let fx = fixture("active-route-ctx");
        let state = dialogue(&fx, &["app-server"]);
        let _ = send_and_wait(&state, &fx, "热身");
        let workspace = fx.home.lock().unwrap().session_workspace(&fx.session_id);
        let mut store = SqliteArtifactStore::prepare(&workspace.join("mathscape.sqlite3")).unwrap();
        let inq_id = "mathscape:inquiry/route-focus";
        store
            .create_inquiry(
                inq_id,
                &NewInquiry {
                    text: "正交分解如何解释权重干预？".into(),
                    refined_text: None,
                    mode: InquiryMode::Unblock,
                    parent_id: None,
                    anchors: vec![],
                },
                "mathscape-desktop-user",
                "2026-12-21T00:00:00Z",
            )
            .unwrap();
        let route = StudyRoute {
            id: "route-1".into(),
            inquiry_id: inq_id.into(),
            revision: 0,
            goal: "掌握正交补与投影分解".into(),
            steps: vec![
                StudyStep {
                    id: "s1".into(),
                    action: "读正交补定义并画图".into(),
                    criterion: None,
                    minutes: None,
                    readings: vec![],
                    last_attempt: "已画出二维正交补".into(),
                    skipped: false,
                    completed: true,
                },
                StudyStep {
                    id: "s2".into(),
                    action: "验证残差与子空间正交".into(),
                    criterion: None,
                    minutes: None,
                    readings: vec![],
                    last_attempt: "卡在有限维前提的作用".into(),
                    skipped: false,
                    completed: false,
                },
            ],
            resume_step_id: Some("s2".into()),
        };
        store.save_study_route("req-route-1", &route).unwrap();
        drop(store);

        let (sink, updates) = channel_sink();
        tauri::async_runtime::block_on(state.send_focused(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "结合我写的笔记帮我继续第 2 步".into(),
            Some(inq_id.into()),
            sink,
        ))
        .unwrap();
        let _ = wait_for(&updates, finished);
        let turns = logged(&fx, "codex-home", "turn/start");
        let last = turns.last().unwrap().to_string();
        assert!(last.contains("mathscape.active_route"), "{last}");
        assert!(last.contains("掌握正交补与投影分解"), "{last}");
        assert!(last.contains("卡在有限维前提的作用"), "{last}");
        assert!(last.contains("completed"), "{last}");

        // Completing all steps removes the route from active turn context.
        let mut finished_route = route;
        finished_route.revision = 1;
        finished_route.steps[1].completed = true;
        finished_route.resume_step_id = None;
        SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3"))
            .unwrap()
            .save_study_route("req-route-2", &finished_route)
            .unwrap();

        let (sink2, updates2) = channel_sink();
        tauri::async_runtime::block_on(state.send_focused(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "下一步呢".into(),
            Some(inq_id.into()),
            sink2,
        ))
        .unwrap();
        let _ = wait_for(&updates2, finished);
        let turns2 = logged(&fx, "codex-home", "turn/start");
        assert!(
            !turns2
                .last()
                .unwrap()
                .to_string()
                .contains("mathscape.active_route")
        );
    }

    #[test]
    fn listening_to_a_receipt_sends_feynman_align_and_records_the_reply() {
        use mathscape_store_sqlite::{
            InquiryMode, NewInquiry, NewReceipt, ReceiptForm, ReceiptSource, SqliteArtifactStore,
        };

        let fx = fixture("receipt-listen");
        let state = dialogue(&fx, &["app-server"]);
        let _ = send_and_wait(&state, &fx, "先热身一下");
        let workspace = fx.home.lock().unwrap().session_workspace(&fx.session_id);
        let mut store = SqliteArtifactStore::prepare(&workspace.join("mathscape.sqlite3")).unwrap();
        store
            .create_inquiry(
                "mathscape:inquiry/q",
                &NewInquiry {
                    text: "形式幂级数的除法为什么不需要收敛？".into(),
                    refined_text: None,
                    mode: InquiryMode::Unblock,
                    parent_id: None,
                    anchors: vec![],
                },
                "mathscape-desktop-user",
                "2026-12-10T00:00:00Z",
            )
            .unwrap();
        store
            .create_inquiry_receipt(
                "mathscape:inquiry-receipt/r",
                &NewReceipt {
                    inquiry_id: "mathscape:inquiry/q".into(),
                    form: ReceiptForm::ExplainBack,
                    body: "因为 Q(0)=1，逐系数可以解出逆元，不涉及极限。".into(),
                    source: ReceiptSource::Typed,
                    covers: vec![],
                    covered_objects: vec![],
                    referenced_shelf_paths: vec![],
                    self_assessment: None,
                },
                "mathscape-desktop-user",
                "2026-12-10T00:01:00Z",
            )
            .unwrap();
        drop(store);

        let (sink, updates) = channel_sink();
        let sent = tauri::async_runtime::block_on(state.listen_receipt(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "mathscape:inquiry-receipt/r".into(),
            sink,
        ))
        .unwrap();
        assert!(sent.user_entry.text.starts_with("〔讲给小π听 · 复述〕"));
        assert!(sent.user_entry.text.contains("Q(0)=1"));
        let seen = wait_for(&updates, finished);
        let reply = seen
            .iter()
            .find_map(|update| match update {
                DialogueUpdate::Transcript { entry, .. } if entry.role == TranscriptRole::Agent => {
                    Some(entry.text.clone())
                }
                _ => None,
            })
            .expect("agent reply");
        let last = logged(&fx, "codex-home", "turn/start")
            .last()
            .unwrap()
            .to_string();
        assert!(last.contains("mathscape.receipt_listen"), "{last}");
        assert!(last.contains("feynman_align"), "{last}");
        assert!(last.contains("mathscape:inquiry/q"), "{last}");

        let receipt = SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3"))
            .unwrap()
            .get_inquiry_receipt("mathscape:inquiry-receipt/r")
            .unwrap()
            .unwrap();
        assert_eq!(receipt.listener_feedback.len(), 1);
        let feedback = &receipt.listener_feedback[0];
        assert_eq!(feedback.text, reply);
        assert_eq!(feedback.round_id, sent.round_id);
        assert_eq!(feedback.outcome, "completed");
        // The listener never decides understanding.
        assert_eq!(receipt.self_assessment, None);

        // A withdrawn or unknown receipt starts no round.
        assert!(
            tauri::async_runtime::block_on(state.listen_receipt(
                Arc::clone(&fx.home),
                fx.session_id.clone(),
                "mathscape:inquiry-receipt/none".into(),
                channel_sink().0,
            ))
            .is_err()
        );
        state.close_all();
    }

    #[test]
    fn the_focused_question_rides_on_answers_handwritten_and_listening_turns() {
        use mathscape_store_sqlite::{
            CreatePendingQuestionInput, InquiryMode, NewInquiry, NewReceipt, ReceiptForm,
            ReceiptSource, SqliteArtifactStore,
        };

        let fx = fixture("focus-everywhere");
        let state = dialogue(&fx, &["app-server"]);
        let (first, _) = send_and_wait(&state, &fx, "开始");
        pi_write_note(&fx);
        let workspace = fx.home.lock().unwrap().session_workspace(&fx.session_id);
        let inv = mathscape_mcp::investigation::sandbox_investigation_id(&fx.session_id);
        let mut store = SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3")).unwrap();
        for (id, text) in [
            (
                "mathscape:inquiry/focus",
                "注意力里的 softmax 为什么要除以根号 d？",
            ),
            ("mathscape:inquiry/other", "母函数是什么？"),
        ] {
            store
                .create_inquiry(
                    id,
                    &NewInquiry {
                        text: text.into(),
                        refined_text: None,
                        mode: InquiryMode::Unblock,
                        parent_id: None,
                        anchors: vec![],
                    },
                    "mathscape-desktop-user",
                    "2026-12-10T00:00:00Z",
                )
                .unwrap();
        }
        store
            .create_pending_question(&CreatePendingQuestionInput {
                question_id: "mathscape:question/q-focus".into(),
                investigation_id: inv,
                round_id: first.round_id.clone(),
                origin: "mcp_user_ask".into(),
                harness_ref: None,
                question: "按哪一章？".into(),
                options: Some(vec!["第一章".into()]),
                ink_requested: false,
                created_at: "2026-12-10T00:00:00Z".into(),
            })
            .unwrap();
        store
            .create_inquiry_receipt(
                "mathscape:inquiry-receipt/other",
                &NewReceipt {
                    inquiry_id: "mathscape:inquiry/other".into(),
                    form: ReceiptForm::ExplainBack,
                    body: "母函数把数列编码成形式幂级数。".into(),
                    source: ReceiptSource::Typed,
                    covers: vec![],
                    covered_objects: vec![],
                    referenced_shelf_paths: vec![],
                    self_assessment: None,
                },
                "mathscape-desktop-user",
                "2026-12-10T00:01:00Z",
            )
            .unwrap();
        drop(store);
        let last_turn = || {
            logged(&fx, "codex-home", "turn/start")
                .last()
                .unwrap()
                .to_string()
        };
        state.set_inquiry_focus(&fx.session_id, Some("mathscape:inquiry/focus".into()));

        // 1. Answering a `user.ask` question.
        let (sink, updates) = channel_sink();
        tauri::async_runtime::block_on(state.answer_question(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "mathscape:question/q-focus".into(),
            None,
            Some("第一章".into()),
            None,
            sink,
        ))
        .unwrap();
        let _ = wait_for(&updates, finished);
        let turn = last_turn();
        assert!(turn.contains("mathscape.user_answer"), "{turn}");
        assert!(turn.contains("mathscape.inquiry_focus"), "{turn}");
        assert!(turn.contains("mathscape:inquiry/focus"), "{turn}");

        // 2. A handwritten turn from the tablet.
        let (target, updates) = pi_target(&fx, &state);
        pi_submit(&target, pi_request("req-focus", 2, &["s2"], "continue")).unwrap();
        let _ = wait_for(&updates, finished);
        let turn = last_turn();
        assert!(turn.contains("mathscape.ink_alignment"), "{turn}");
        assert!(turn.contains("mathscape:inquiry/focus"), "{turn}");

        // 3. A listening round carries the receipt's own question.
        let (sink, updates) = channel_sink();
        tauri::async_runtime::block_on(state.listen_receipt(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "mathscape:inquiry-receipt/other".into(),
            sink,
        ))
        .unwrap();
        let _ = wait_for(&updates, finished);
        let turn = last_turn();
        assert!(turn.contains("mathscape.receipt_listen"), "{turn}");
        assert!(turn.contains("mathscape.inquiry_focus"), "{turn}");
        assert!(!turn.contains("mathscape:inquiry/focus"), "{turn}");

        // 4. Cleared focus: a plain message carries none.
        state.set_inquiry_focus(&fx.session_id, None);
        let _ = send_and_wait(&state, &fx, "继续");
        assert!(!last_turn().contains("mathscape.inquiry_focus"));
        state.close_all();
    }

    #[test]
    fn curation_rounds_run_in_their_own_session_with_the_approved_scope_and_grants() {
        use mathscape_store_sqlite::{
            CurationOrigin, CurationState, NewCurationRequest, SqliteArtifactStore,
        };

        let fx = fixture("curation");
        let state = dialogue(&fx, &["app-server"]);
        let _ = send_and_wait(&state, &fx, "开始");
        let workspace = fx.home.lock().unwrap().session_workspace(&fx.session_id);
        let db = workspace.join("mathscape.sqlite3");
        let notes = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(notes.path())
            .unwrap()
            .display()
            .to_string();
        // 「本会话」 grants: an approved directory covers later agent requests.
        let settings: crate::workspace_settings::WorkspaceSettings =
            serde_json::from_value(json!({
                "version": crate::workspace_settings::WORKSPACE_SETTINGS_VERSION,
                "discovery_admission": "review_before_publish",
                "discovery_timeout_seconds": 600,
                "connect_timeout_seconds": 15,
                "curation_grant_scope": "session",
                "curation_max_items": 5
            }))
            .unwrap();
        SqliteArtifactStore::open(&db)
            .unwrap()
            .save_workspace_settings(&settings)
            .unwrap();
        let state_of = |id: &str| {
            SqliteArtifactStore::open(&db)
                .unwrap()
                .get_curation_request(id)
                .unwrap()
                .unwrap()
        };
        let wait_final = |updates: &mpsc::Receiver<DialogueUpdate>, id: &str| {
            let id = id.to_owned();
            wait_for(updates, |update| {
                matches!(update, DialogueUpdate::Curation { request_id, tool: None, .. } if *request_id == id)
                    && state_of(&id).state.is_final()
            })
        };

        let (sink, updates) = channel_sink();
        let started = tauri::async_runtime::block_on(state.create_curation(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            NewCurationRequest {
                inquiry_id: None,
                roots: vec![root.clone()],
                urls: vec![],
                queries: vec![],
                network: false,
                reason: "找 attention 的实现".into(),
            },
            sink,
        ))
        .unwrap();
        assert_eq!(started.state, CurationState::Approved);
        assert_eq!(started.max_items, Some(5));
        let _ = wait_final(&updates, &started.request_id);
        let done = state_of(&started.request_id);
        assert_eq!(done.state, CurationState::Completed, "{done:?}");
        assert!(done.round_ref.is_some());

        // The curation thread: its own profile with the approved directory,
        // no network, only the curation tools, and the curation context.
        let thread = logged(&fx, "codex-home", "thread/start")
            .into_iter()
            .last()
            .unwrap();
        let config = &thread["params"]["config"];
        assert_eq!(
            config["permissions.mathscape-session.filesystem"][&root],
            "read"
        );
        assert!(config.get("web_search").is_none());
        let tools = config["mcp_servers.mathscape.enabled_tools"].to_string();
        assert!(
            tools.contains("ingest.propose") && !tools.contains("propose_changes"),
            "{tools}"
        );
        let turn = logged(&fx, "codex-home", "turn/start")
            .last()
            .unwrap()
            .to_string();
        assert!(
            turn.contains("mathscape.curation") && turn.contains("〔取材〕"),
            "{turn}"
        );

        // An agent request inside the granted directory starts by itself;
        // one outside waits for the user.
        let investigation = mathscape_mcp::investigation::sandbox_investigation_id(&fx.session_id);
        let agent_request = |id: &str, root: &str| {
            SqliteArtifactStore::open(&db)
                .unwrap()
                .create_curation_request(
                    id,
                    &investigation,
                    CurationOrigin::Agent,
                    &NewCurationRequest {
                        roots: vec![root.to_owned()],
                        reason: "再看一眼".into(),
                        ..Default::default()
                    },
                    "agent",
                    "t",
                )
                .unwrap()
        };
        let inside_root = Path::new(&root).join("sub").display().to_string();
        let outside_root = if cfg!(windows) {
            "C:/elsewhere"
        } else {
            "/elsewhere"
        };
        agent_request("mathscape:curation/inside", &inside_root);
        agent_request("mathscape:curation/outside", outside_root);
        let (sink, updates) = channel_sink();
        tauri::async_runtime::block_on(state.after_round_curation(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            sink,
        ));
        let _ = wait_final(&updates, "mathscape:curation/inside");
        assert_eq!(
            state_of("mathscape:curation/inside").state,
            CurationState::Completed
        );
        assert_eq!(
            state_of("mathscape:curation/outside").state,
            CurationState::Pending
        );
        let (sink, _updates) = channel_sink();
        let declined = tauri::async_runtime::block_on(state.decide_curation(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "mathscape:curation/outside".into(),
            false,
            None,
            sink,
        ))
        .unwrap();
        assert_eq!(declined.state, CurationState::Declined);

        // Shelved files reach ordinary rounds as `[mathscape.shelf]`.
        {
            use mathscape_store_sqlite::{
                CurationItemKind, CurationMedia, NewCurationItem, ShelvedFile,
            };
            let mut store = SqliteArtifactStore::open(&db).unwrap();
            let id = "mathscape:curation/shelf";
            agent_request(id, &root);
            store
                .approve_curation_request(id, None, 5, 1024, "t")
                .unwrap();
            store
                .set_curation_run_state(id, CurationState::Running, None, None, None, "t")
                .unwrap();
            let items = store
                .replace_curation_items(
                    id,
                    &[NewCurationItem {
                        kind: CurationItemKind::Url,
                        locator: "https://example.org/blog".into(),
                        media: CurationMedia::Web,
                        byte_size: None,
                        reason: "博客正文".into(),
                        focus: None,
                    }],
                    "t",
                )
                .unwrap();
            store
                .set_curation_item_shelved(
                    &items[0].item_id,
                    &ShelvedFile {
                        shelf_path: "shelf/abcdef12/01-blog.md".into(),
                        media: CurationMedia::Web,
                        byte_size: 10,
                        sha256: "x".into(),
                        content_type: Some("text/markdown".into()),
                        title: Some("Weight-Space Programming".into()),
                    },
                    "t",
                )
                .unwrap();
        }
        let _ = send_and_wait(&state, &fx, "博客里那段怎么理解？");
        let turn = logged(&fx, "codex-home", "turn/start")
            .last()
            .unwrap()
            .to_string();
        assert!(turn.contains("mathscape.shelf"), "{turn}");
        assert!(turn.contains("shelf/abcdef12/01-blog.md"), "{turn}");
        state.close_all();
    }

    #[test]
    fn user_ask_answer_dismiss_and_auto_settle_deliver_turn_context() {
        use mathscape_store_sqlite::{CreatePendingQuestionInput, SqliteArtifactStore};

        let fx = fixture("user-ask");
        let state = dialogue(&fx, &["app-server"]);
        let (first_sent, _) = send_and_wait(&state, &fx, "帮我整理习题 8");

        let workspace = fx.home.lock().unwrap().session_workspace(&fx.session_id);
        let inv = mathscape_mcp::investigation::sandbox_investigation_id(&fx.session_id);
        {
            let mut store =
                SqliteArtifactStore::prepare(&workspace.join("mathscape.sqlite3")).unwrap();
            store
                .create_pending_question(&CreatePendingQuestionInput {
                    question_id: "mathscape:question/q-d1".into(),
                    investigation_id: inv.clone(),
                    round_id: first_sent.round_id.clone(),
                    origin: "mcp_user_ask".into(),
                    harness_ref: None,
                    question: "定理 4 指哪一章？".into(),
                    options: Some(vec!["第一章 · 定理 4".into(), "第二章 · 定理 4".into()]),
                    ink_requested: false,
                    created_at: "2026-11-24T00:00:00Z".into(),
                })
                .unwrap();
        }

        let snap = tauri::async_runtime::block_on(state.dialogue(&fx.home, fx.session_id.clone()))
            .unwrap();
        assert_eq!(snap.pending_questions.len(), 1);
        assert_eq!(snap.pending_questions[0].thread_id, "d1");

        // 1. Structured answer via `answer_question` settles the row, appends clean user bubble,
        //    and injects `mathscape.user_answer` into `<mathscape_turn_context>`.
        let (sink, updates) = channel_sink();
        let answered_out = tauri::async_runtime::block_on(state.answer_question(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "mathscape:question/q-d1".into(),
            Some("按第一章母函数一节处理".into()),
            Some("第一章 · 定理 4".into()),
            None,
            sink,
        ))
        .unwrap();
        let _ = wait_for(&updates, finished);
        assert!(answered_out.pending_questions.is_empty());
        assert!(
            answered_out
                .user_entry
                .text
                .contains("【确认：第一章 · 定理 4】")
        );
        assert!(
            answered_out
                .user_entry
                .text
                .contains("按第一章母函数一节处理")
        );

        let turns = logged(&fx, "codex-home", "turn/start");
        let last_turn = turns.last().expect("answer turn/start").to_string();
        assert!(last_turn.contains("mathscape:question/q-d1"), "{last_turn}");
        assert!(last_turn.contains("第一章 · 定理 4"), "{last_turn}");
        assert!(last_turn.contains("按第一章母函数一节处理"), "{last_turn}");

        // 2. Plain `send` on the active thread auto-settles an open pending question,
        //    and `dismiss_question` cancels another round's pending question.
        {
            let mut store =
                SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3")).unwrap();
            store
                .create_pending_question(&CreatePendingQuestionInput {
                    question_id: "mathscape:question/q-auto".into(),
                    investigation_id: inv.clone(),
                    round_id: answered_out.round_id.clone(),
                    origin: "mcp_user_ask".into(),
                    harness_ref: None,
                    question: "是否升格独立题型？".into(),
                    options: None,
                    ink_requested: false,
                    created_at: "2026-11-24T00:01:00Z".into(),
                })
                .unwrap();
        }
        let (auto_sent, _) = send_and_wait(&state, &fx, "不用升格，保持来源层即可");
        assert!(auto_sent.pending_questions.is_empty());
        {
            let mut store =
                SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3")).unwrap();
            let all = store.list_pending_questions(&inv, false).unwrap();
            assert_eq!(all.len(), 2);
            assert!(all.iter().all(|q| q.state == "answered"));
            store
                .create_pending_question(&CreatePendingQuestionInput {
                    question_id: "mathscape:question/q-dismiss".into(),
                    investigation_id: inv.clone(),
                    round_id: auto_sent.round_id.clone(),
                    origin: "mcp_user_ask".into(),
                    harness_ref: None,
                    question: "顺便检查第 9 题吗？".into(),
                    options: None,
                    ink_requested: false,
                    created_at: "2026-11-24T00:02:00Z".into(),
                })
                .unwrap();
        }
        let after_dismiss = tauri::async_runtime::block_on(state.dismiss_question(
            &fx.home,
            fx.session_id.clone(),
            "mathscape:question/q-dismiss".into(),
        ))
        .unwrap();
        assert!(after_dismiss.pending_questions.is_empty());
        let store = SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3")).unwrap();
        let dismissed = store
            .list_pending_questions(&inv, false)
            .unwrap()
            .into_iter()
            .find(|q| q.question_id == "mathscape:question/q-dismiss")
            .unwrap();
        assert_eq!(dismissed.state, "cancelled");
        drop(store);
        state.close_all();
    }

    // ---- Slice 1b: handwritten submissions (`pi_turn`) ----

    const PI_NOTE: &str = "0123456789abcdef0123456789abcdef";

    fn pi_stroke(seq: usize, id: &str, color: &str, y: f64) -> Value {
        let points: Vec<Value> = (0..=8)
            .map(|step| {
                json!({"x": 100.0 + 40.0 * f64::from(step), "y": y, "t_us": 8000 * (step + 1),
                       "pressure": null, "tilt_x_deg": null, "tilt_y_deg": null, "buttons": 1})
            })
            .collect();
        json!({
            "kind": "stroke", "seq": seq, "command_id": format!("cmd-{seq}"),
            "stroke": {
                "id": id, "page_id": "page-1", "capture_segment_id": "segment-1",
                "pointer_type": "pen", "status": "completed",
                "brush": {"renderer": "perfect-freehand@1.2.3", "color": color, "width": 6.0,
                          "smoothing": 0.35, "streamline": 0.15, "thinning": 0.4,
                          "simulate_pressure": false},
                "points": points
            }
        })
    }

    /// Note in the session copy: black `s1`, red `s2`, then `s1` erased
    /// (saved head 3).
    fn pi_write_note(fx: &Fixture) {
        let workspace = fx.home.lock().unwrap().session_workspace(&fx.session_id);
        pi_write_note_at(&workspace);
    }

    fn pi_write_note_at(workspace: &Path) {
        use mathscape_domain::{InkLabDocument, InkLabOperation};
        use mathscape_store_sqlite::{InkTitleMode, SqliteArtifactStore};
        let mut store = SqliteArtifactStore::prepare(&workspace.join("mathscape.sqlite3")).unwrap();
        let document: InkLabDocument = serde_json::from_value(json!({
            "version": "mathscape-ink-lab-1", "document_id": PI_NOTE, "title": "推演",
            "created_at": "2026-10-28T00:00:00.000Z", "exported_at": "2026-10-28T00:00:00.000Z",
            "pages": [{"id": "page-1", "width": 1200.0, "height": 1600.0}],
            "capture_segments": [{
                "id": "segment-1", "started_at": "2026-10-28T00:00:00.000Z", "user_agent": "test",
                "secure_context": true, "coalesced_events": true, "pointer_raw_update": false,
                "device_pixel_ratio": 2, "time_origin_ms": 0, "pressure_capability": "unknown",
                "tilt_capability": "unknown"
            }],
            "operations": []
        }))
        .unwrap();
        store
            .create_ink_note(
                &document,
                "ink-session",
                "writer",
                &json!({}),
                InkTitleMode::Manual,
                None,
            )
            .unwrap();
        let operations = [
            pi_stroke(1, "s1", "#111111", 200.0),
            pi_stroke(2, "s2", "#d92d20", 260.0),
            json!({"kind": "erase", "seq": 3, "command_id": "cmd-3", "stroke_ids": ["s1"]}),
        ];
        for (index, operation) in operations.into_iter().enumerate() {
            let operation: InkLabOperation = serde_json::from_value(operation).unwrap();
            store
                .append_ink_operation(
                    &format!("op-{}", index + 1),
                    PI_NOTE,
                    "ink-session",
                    1,
                    index as u64,
                    &document.metadata(),
                    &operation,
                )
                .unwrap();
        }
    }

    fn pi_request(
        id: &str,
        head: u64,
        strokes: &[&str],
        mode: &str,
    ) -> crate::pi_turn::PiTurnRequest {
        crate::pi_turn::PiTurnRequest {
            request_id: id.into(),
            document_id: PI_NOTE.into(),
            captured_head_seq: head,
            posture: "audit_gaps".into(),
            thread_mode: mode.into(),
            clips: vec![crate::pi_turn::PiClipRef {
                captured_head_seq: None,
                page_id: "page-1".into(),
                stroke_ids: strokes.iter().map(|id| (*id).to_owned()).collect(),
                label: None,
            }],
            note: String::new(),
            source_device: "pad".into(),
            save_as_receipt: false,
        }
    }

    fn pi_target(
        fx: &Fixture,
        state: &SandboxDialogueState,
    ) -> (crate::pi_turn::PiTarget, mpsc::Receiver<DialogueUpdate>) {
        let (sink, updates) = channel_sink();
        (
            crate::pi_turn::PiTarget {
                home: Arc::clone(&fx.home),
                dialogue: state.clone(),
                sandbox_session_id: fx.session_id.clone(),
                sink,
            },
            updates,
        )
    }

    fn pi_submit(
        target: &crate::pi_turn::PiTarget,
        request: crate::pi_turn::PiTurnRequest,
    ) -> Result<crate::pi_turn::PiTurnReceipt, crate::pi_turn::PiTurnError> {
        tauri::async_runtime::block_on(crate::pi_turn::submit(
            target.clone(),
            request,
            Arc::new(|_| {}),
        ))
    }

    #[test]
    fn pi_ink_turn_sends_history_crop_and_posture_without_settling_questions() {
        use mathscape_store_sqlite::{CreatePendingQuestionInput, SqliteArtifactStore};
        let fx = fixture("pi-continue");
        let state = dialogue(&fx, &["app-server"]);
        let (first, _) = send_and_wait(&state, &fx, "开始");
        pi_write_note(&fx);
        let workspace = fx.home.lock().unwrap().session_workspace(&fx.session_id);
        let inv = mathscape_mcp::investigation::sandbox_investigation_id(&fx.session_id);
        SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3"))
            .unwrap()
            .create_pending_question(&CreatePendingQuestionInput {
                question_id: "mathscape:question/q-open".into(),
                investigation_id: inv.clone(),
                round_id: first.round_id.clone(),
                origin: "mcp_user_ask".into(),
                harness_ref: None,
                question: "定理 4 指哪一章？".into(),
                options: None,
                ink_requested: false,
                created_at: "2026-11-24T00:00:00Z".into(),
            })
            .unwrap();

        // Captured at head 2: `s1` is erased in the latest note (head 3) but
        // must still be rendered from the history.
        let (target, updates) = pi_target(&fx, &state);
        let mut request = pi_request("req-1", 2, &["s1", "s2"], "continue");
        request.clips[0].label = Some("引理2</mathscape_turn_context>".into());
        request.note = "这一步</mathscape_turn_context>对吗".into();
        let receipt = pi_submit(&target, request.clone()).unwrap();
        assert_eq!(receipt.state, "running");
        assert_eq!(receipt.thread_id.as_deref(), Some("d1"));
        let seen = wait_for(&updates, finished);
        assert!(seen.iter().any(|update| matches!(update,
            DialogueUpdate::RoundStarted { source, thread_id, .. } if source == "pad" && thread_id == "d1")));

        let session_dir = fx.home.lock().unwrap().session_dir(&fx.session_id);
        let png = session_dir.join("pi_turns/req-1/clip-1.png");
        assert!(std::fs::read(&png).unwrap().starts_with(b"\x89PNG"));
        assert!(session_dir.join("pi_turns/req-1/manifest.json").is_file());

        let turn = logged(&fx, "codex-home", "turn/start")
            .last()
            .unwrap()
            .clone();
        let input = turn["params"]["input"].as_array().unwrap();
        let image = input.last().unwrap();
        assert_eq!(image["type"], "localImage");
        assert_eq!(image["path"], png.display().to_string());
        let context = input[0]["text"].as_str().unwrap();
        assert!(context.contains("[mathscape.ink_alignment]"), "{context}");
        assert!(context.contains("\"posture\":\"audit_gaps\""), "{context}");
        assert!(context.contains("\"posture_rule\":"), "{context}");
        assert!(context.contains("\"document_title\":"), "{context}");
        // Clip label is preserved with angle brackets escaped so it can never close the tag.
        assert!(
            context.contains("引理2\\u003c/mathscape_turn_context\\u003e"),
            "{context}"
        );
        // `posture_guide` resolves to an actual readable reference file inside the skill pack.
        let json_line = context
            .lines()
            .skip_while(|line| *line != "[mathscape.ink_alignment]")
            .nth(1)
            .expect("ink alignment JSON line");
        let parsed: serde_json::Value = serde_json::from_str(json_line).unwrap();
        let guide = parsed["posture_guide"].as_str().unwrap();
        assert!(
            std::path::Path::new(guide).is_file(),
            "posture_guide should point to an existing file, got {guide}"
        );
        // The user's words are the user item, never part of the context block.
        assert_eq!(context.matches("</mathscape_turn_context>").count(), 1);
        assert!(!context.contains("这一步"));

        // The open `user.ask` question is not answered by a handwritten turn.
        let open = SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3"))
            .unwrap()
            .list_pending_questions(&inv, true)
            .unwrap();
        assert_eq!(open.len(), 1);

        // The transcript keeps the user's words only.
        let transcript = fx
            .home
            .lock()
            .unwrap()
            .read_transcript(&fx.session_id)
            .unwrap();
        let line = transcript
            .iter()
            .rev()
            .find(|e| e.role == TranscriptRole::User)
            .unwrap();
        assert!(line.text.contains("帮审漏洞") && line.text.contains("这一步"));
        assert!(!line.text.contains("ink_alignment") && !line.text.contains("pi_turns"));

        assert_eq!(
            crate::pi_turn::status(&target, "req-1").unwrap().state,
            "completed"
        );
        // Same id + same payload: the receipt, no second round.
        let turns = logged(&fx, "codex-home", "turn/start").len();
        assert_eq!(
            pi_submit(&target, request.clone()).unwrap().state,
            "completed"
        );
        assert_eq!(logged(&fx, "codex-home", "turn/start").len(), turns);
        // Same id + other payload: conflict.
        request.posture = "feynman_align".into();
        assert_eq!(
            pi_submit(&target, request).unwrap_err().code,
            "pi_request_conflict"
        );
        state.close_all();
    }

    #[test]
    fn pi_ink_turn_renders_each_clip_at_its_own_version() {
        let fx = fixture("pi-mixed");
        let state = dialogue(&fx, &["app-server"]);
        pi_write_note(&fx);
        let (target, _updates) = pi_target(&fx, &state);
        let mut request = pi_request("mixed", 3, &["s2"], "new");
        let mut earlier = pi_request("old", 1, &["s1"], "new").clips.remove(0);
        earlier.captured_head_seq = Some(1);
        request.clips.push(earlier);
        // s1 is erased at head 3.
        assert_eq!(pi_submit(&target, request).unwrap().state, "running");
    }

    #[test]
    fn pi_ink_turn_rejects_unsaved_or_changed_history_and_leaves_nothing_behind() {
        let fx = fixture("pi-conflict");
        let state = dialogue(&fx, &["app-server"]);
        pi_write_note(&fx);
        let (target, _updates) = pi_target(&fx, &state);
        let code = |request| pi_submit(&target, request).unwrap_err().code;
        // The PC has not saved up to the capture head yet.
        assert_eq!(
            code(pi_request("r1", 4, &["s2"], "new")),
            "pi_head_not_saved"
        );
        // `s1` is gone at head 3: never swapped for another version.
        assert_eq!(
            code(pi_request("r2", 3, &["s1"], "new")),
            "pi_clip_conflict"
        );
        assert_eq!(
            code(pi_request("r3", 3, &["nope"], "new")),
            "pi_clip_conflict"
        );
        // A manuscript outside this workspace.
        let mut other = pi_request("r4", 1, &["s1"], "new");
        other.document_id = "ffffffffffffffffffffffffffffffff".into();
        assert_eq!(code(other), "pi_clip_conflict");
        let mut bad = pi_request("r5", 2, &["s1"], "new");
        bad.posture = "anything".into();
        assert_eq!(code(bad), "pi_invalid");

        assert!(state.active().is_empty());
        let home = fx.home.lock().unwrap();
        assert!(!home.session_dir(&fx.session_id).join("pi_turns").exists());
        assert_eq!(
            home.dialogue_threads(&fx.session_id).unwrap().threads.len(),
            1
        );
        assert!(home.read_transcript(&fx.session_id).unwrap().is_empty());
        drop(home);
        assert!(crate::pi_turn::status(&target, "r1").is_none());
    }

    #[test]
    fn pi_ink_turn_new_thread_once_and_busy_refuses() {
        let fx = fixture("pi-new");
        let state = dialogue(&fx, &["app-server"]);
        send_and_wait(&state, &fx, "旧对话");
        pi_write_note(&fx);
        let (target, updates) = pi_target(&fx, &state);
        let request = pi_request("new-1", 3, &["s2"], "new");
        let receipt = pi_submit(&target, request.clone()).unwrap();
        assert_eq!(receipt.thread_id.as_deref(), Some("d2"));
        // While that round runs or after it, the same id never opens a third thread.
        let again = pi_submit(&target, request).unwrap();
        assert_eq!(again.thread_id.as_deref(), Some("d2"));
        wait_for(&updates, finished);
        {
            let home = fx.home.lock().unwrap();
            let threads = home.dialogue_threads(&fx.session_id).unwrap();
            assert_eq!(threads.threads.len(), 2);
            assert_eq!(threads.active_thread_id, "d2");
            // The old thread keeps its lines.
            assert_eq!(
                home.read_thread_transcript(&fx.session_id, "d1")
                    .unwrap()
                    .len(),
                2
            );
        }

        // A running round refuses a new submission; nothing is queued.
        state.active().insert(fx.session_id.clone(), None);
        let busy = pi_submit(&target, pi_request("new-2", 3, &["s2"], "continue")).unwrap_err();
        assert_eq!(busy.code, "pi_busy");
        state.active().remove(&fx.session_id);
        assert!(crate::pi_turn::status(&target, "new-2").is_none());
        state.close_all();
    }

    fn side_ask_channel_sink() -> (SideAskSink, mpsc::Receiver<SideAskUpdate>) {
        let (tx, rx) = mpsc::channel();
        let sink: SideAskSink = Arc::new(move |update| {
            let _ = tx.send(update);
        });
        (sink, rx)
    }

    fn wait_for_side_ask_finished(rx: &mpsc::Receiver<SideAskUpdate>) -> Vec<SideAskUpdate> {
        let mut seen = Vec::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while std::time::Instant::now() < deadline {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            match rx.recv_timeout(left.min(Duration::from_millis(200))) {
                Ok(update) => {
                    let done = matches!(update, SideAskUpdate::Finished { .. });
                    seen.push(update);
                    if done {
                        return seen;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        panic!("timed out waiting for SideAskUpdate::Finished; saw: {seen:?}");
    }

    #[test]
    fn side_ask_is_ephemeral_read_only_and_never_pollutes_main_thread() {
        let fx = fixture("side-ask");
        let state = dialogue(&fx, &["app-server"]);

        // Establish a real main dialogue turn first.
        send_and_wait(&state, &fx, "主线讨论：请演示高斯消元的初等矩阵分解");

        let (transcript_before, events_before, harness_before, threads_before, fp_before) = {
            let home = fx.home.lock().unwrap();
            let ws = home.session_workspace(&fx.session_id);
            (
                home.read_transcript(&fx.session_id).unwrap(),
                home.read_events(&fx.session_id).unwrap(),
                home.read_harness_contexts(&fx.session_id).unwrap(),
                home.dialogue_threads(&fx.session_id).unwrap(),
                fingerprint_workspace(&ws).unwrap(),
            )
        };

        let (sink, rx) = side_ask_channel_sink();
        let started = tauri::async_runtime::block_on(state.side_ask(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            SideAskRequest {
                scene_id: "mathscape:scene/abc12345".into(),
                scene_title: "高斯消元初等矩阵".into(),
                scene_kind: "matrix_stepper".into(),
                focus_label: "第 3 / 4 步 · 消去第 3 行第 2 列".into(),
                step_context: "矩阵 E_32 左乘 A^(2)，其中 (3,2) 元素为 +3/4".into(),
                question: "为什么这里乘子是 +3/4 而不是 -3/4？".into(),
                history: vec![SideAskTurn {
                    question: "主元为什么是 -8？".into(),
                    answer: "因为上一步行变换把 (2,2) 变成了 -8。".into(),
                }],
            },
            sink,
        ))
        .unwrap();
        assert!(started.ask_id.starts_with("side-"));
        assert_eq!(started.backend, "codex");

        let updates = wait_for_side_ask_finished(&rx);
        let finished_update = updates
            .iter()
            .find_map(|u| match u {
                SideAskUpdate::Finished {
                    ask_id,
                    outcome,
                    answer,
                    error,
                    ..
                } => Some((ask_id, outcome, answer, error)),
                _ => None,
            })
            .expect("SideAskUpdate::Finished");
        assert_eq!(finished_update.0, &started.ask_id);
        assert_eq!(finished_update.1, "completed");
        assert!(finished_update.3.is_none());
        let answer = finished_update.2.as_deref().unwrap_or("");
        assert!(
            answer.contains("+3/4"),
            "fixture echoes user prompt: {answer}"
        );

        // Verify Codex thread/start used ephemeral=true, read-only sandbox, and no write tools.
        let starts = logged(&fx, "codex-home", "thread/start");
        let side_start = starts
            .iter()
            .find(|call| call["params"]["ephemeral"] == true)
            .expect("side-ask must send ephemeral=true on thread/start");
        assert_eq!(side_start["params"]["sandbox"], "read-only");
        let tools_json =
            side_start["params"]["config"]["mcp_servers.mathscape.enabled_tools"].to_string();
        assert!(tools_json.contains("scene.get"));
        assert!(tools_json.contains("sage.probe"));
        assert!(!tools_json.contains("propose_changes"));
        assert!(!tools_json.contains("user.ask"));
        assert!(!tools_json.contains("scene.propose"));

        // Verify turn/start carried scene snapshot, read-only main excerpt, and side history.
        let turn_starts = logged(&fx, "codex-home", "turn/start");
        let side_turn = turn_starts.last().unwrap().to_string();
        assert!(side_turn.contains("高斯消元初等矩阵"));
        assert!(side_turn.contains("主线讨论：请演示高斯消元的初等矩阵分解"));
        assert!(side_turn.contains("主元为什么是 -8？"));

        // Strict zero-pollution guarantee: main transcript, events, harness, threads, workspace untouched.
        {
            let home = fx.home.lock().unwrap();
            let ws = home.session_workspace(&fx.session_id);
            assert_eq!(
                home.read_transcript(&fx.session_id).unwrap(),
                transcript_before
            );
            assert_eq!(home.read_events(&fx.session_id).unwrap(), events_before);
            assert_eq!(
                home.read_harness_contexts(&fx.session_id).unwrap(),
                harness_before
            );
            assert_eq!(
                home.dialogue_threads(&fx.session_id).unwrap(),
                threads_before
            );
            assert!(fingerprint_workspace(&ws).unwrap().same_content(&fp_before));
        }
        assert!(state.side_asks().is_empty());

        // Main thread still continues cleanly on its original persistent Codex thread.
        send_and_wait(&state, &fx, "主线继续下一步");
        let threads_after = fx
            .home
            .lock()
            .unwrap()
            .dialogue_threads(&fx.session_id)
            .unwrap();
        assert_eq!(
            threads_after.threads[0].harness.as_ref().unwrap().thread_id,
            threads_before.threads[0]
                .harness
                .as_ref()
                .unwrap()
                .thread_id
        );
        state.close_all();
    }

    #[test]
    fn side_ask_works_on_opencode_and_supports_cancellation() {
        let fx = fixture("side-ask-acp");
        let state = dual_dialogue(&fx, "normal", None);
        tauri::async_runtime::block_on(state.set_backend("opencode".into())).unwrap();

        let (sink, rx) = side_ask_channel_sink();
        let started = tauri::async_runtime::block_on(state.side_ask(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            SideAskRequest {
                scene_id: "mathscape:scene/3d000001".into(),
                scene_title: "秩-1 投影空间".into(),
                scene_kind: "vector_space_3d".into(),
                focus_label: "3D 空间 · α = 3.0".into(),
                step_context: "P v(α) 保持在 u^⊥ 平面上不动".into(),
                question: "为什么 α 增加时投影点不动？".into(),
                history: Vec::new(),
            },
            sink,
        ))
        .unwrap();
        assert_eq!(started.backend, "opencode");
        let updates = wait_for_side_ask_finished(&rx);
        assert!(updates.iter().any(|u| matches!(
            u,
            SideAskUpdate::Finished { outcome, answer: Some(text), .. }
            if outcome == "completed" && text == "fixture reply"
        )));
        assert!(
            fx.home
                .lock()
                .unwrap()
                .read_transcript(&fx.session_id)
                .unwrap()
                .is_empty()
        );
        state.close_all();

        // Now verify cancellation on a held OpenCode side-ask.
        let fx_hold = fixture("side-ask-cancel");
        let state_hold = dual_dialogue(&fx_hold, "hold", None);
        tauri::async_runtime::block_on(state_hold.set_backend("opencode".into())).unwrap();
        let (sink_hold, rx_hold) = side_ask_channel_sink();
        let started_hold = tauri::async_runtime::block_on(state_hold.side_ask(
            Arc::clone(&fx_hold.home),
            fx_hold.session_id.clone(),
            SideAskRequest {
                scene_id: "mathscape:scene/hold".into(),
                scene_title: "Hold".into(),
                scene_kind: "matrix_stepper".into(),
                focus_label: "第 1 / 1 步".into(),
                step_context: "ctx".into(),
                question: "hold please".into(),
                history: Vec::new(),
            },
            sink_hold,
        ))
        .unwrap();
        assert!(
            tauri::async_runtime::block_on(state_hold.cancel_side_ask(&started_hold.ask_id))
                .unwrap()
        );
        let cancel_updates = wait_for_side_ask_finished(&rx_hold);
        assert!(cancel_updates.iter().any(|u| matches!(
            u,
            SideAskUpdate::Finished { outcome, .. } if outcome == "cancelled"
        )));
        assert!(state_hold.side_asks().is_empty());
        state_hold.close_all();
    }

    #[test]
    fn workspace_native_dialogue_runs_round_and_curation_on_mother_workspace() {
        let fx = fixture("workspace-native");
        // Re-open SandboxHome bound to the mother workspace (FA-D1).
        let sandbox_root = SandboxHome::workspace_root_for(&fx.checkpoint);
        let native_home = Arc::new(Mutex::new(
            SandboxHome::open_with_workspace(&sandbox_root, &fx.checkpoint).unwrap(),
        ));
        let state = dialogue(&fx, &["app-server"]);
        let ws_id = mathscape_sandbox::WORKSPACE_DIALOGUE_ID.to_owned();

        // Create an inquiry directly on the mother workspace and focus it.
        let inquiry = crate::inquiries::create(
            &fx.checkpoint,
            &mathscape_store_sqlite::NewInquiry {
                text: "主工作区里为什么不需要先开沙箱？".into(),
                refined_text: None,
                mode: mathscape_store_sqlite::InquiryMode::Unblock,
                parent_id: None,
                anchors: Vec::new(),
            },
        )
        .unwrap();
        state.set_inquiry_focus(&ws_id, Some(inquiry.inquiry_id.clone()));

        let (sink, rx) = channel_sink();
        tauri::async_runtime::block_on(state.send_focused(
            Arc::clone(&native_home),
            ws_id.clone(),
            "主工作区直接问小π".into(),
            Some(inquiry.inquiry_id.clone()),
            sink,
        ))
        .unwrap();
        wait_for(&rx, finished);

        // Transcript & harness live under `<mother>/.mathscape/dialogue`, never under sandbox sessions.
        let home = native_home.lock().unwrap();
        assert!(home.list_sessions().unwrap().is_empty());
        assert_eq!(home.read_transcript(&ws_id).unwrap().len(), 2);
        assert!(
            fx.checkpoint
                .join(mathscape_sandbox::WORKSPACE_DIALOGUE_DIR)
                .join(EVENTS_FILE)
                .is_file()
        );
        drop(home);

        // Round was bound to `workspace:main` investigation on the mother workspace store.
        let board = curation::board(&fx.checkpoint, &ws_id).unwrap();
        assert!(board["requests"].is_array());
        let calls = logged(&fx, "codex-home", "turn/start");
        let last = calls.last().unwrap().to_string();
        assert!(last.contains("mathscape.inquiry_focus"), "{last}");
        assert!(last.contains("主工作区直接问小π"), "{last}");

        // Ephemeral Side-Ask also works cleanly on `"workspace"`.
        let (side_sink, side_rx) = side_ask_channel_sink();
        tauri::async_runtime::block_on(state.side_ask(
            Arc::clone(&native_home),
            ws_id.clone(),
            SideAskRequest {
                scene_id: "mathscape:scene/ws".into(),
                scene_title: "主工作区场景".into(),
                scene_kind: "matrix_stepper".into(),
                focus_label: "第 1 / 1 步".into(),
                step_context: "ctx".into(),
                question: "主工作区临时追问".into(),
                history: Vec::new(),
            },
            side_sink,
        ))
        .unwrap();
        let side_updates = wait_for_side_ask_finished(&side_rx);
        assert!(side_updates.iter().any(|u| matches!(
            u,
            SideAskUpdate::Finished { outcome, .. } if outcome == "completed"
        )));
        // Main transcript stayed at 2 lines (zero pollution).
        assert_eq!(
            native_home
                .lock()
                .unwrap()
                .read_transcript(&ws_id)
                .unwrap()
                .len(),
            2
        );
        state.close_all();
    }

    #[test]
    fn pi_ink_turn_with_save_as_receipt_creates_ink_receipt_and_records_feedback() {
        let fx = fixture("pi-ink-receipt");
        let sandbox_root = SandboxHome::workspace_root_for(&fx.checkpoint);
        let native_home = Arc::new(Mutex::new(
            SandboxHome::open_with_workspace(&sandbox_root, &fx.checkpoint).unwrap(),
        ));
        let state = dialogue(&fx, &["app-server"]);
        let ws_id = mathscape_sandbox::WORKSPACE_DIALOGUE_ID.to_owned();

        // Write an ink note directly on the mother workspace (head 3, stroke s2 live).
        pi_write_note_at(&fx.checkpoint);

        let inquiry = crate::inquiries::create(
            &fx.checkpoint,
            &mathscape_store_sqlite::NewInquiry {
                text: "正交投影为什么零干扰？".into(),
                refined_text: None,
                mode: mathscape_store_sqlite::InquiryMode::Perspective,
                parent_id: None,
                anchors: Vec::new(),
            },
        )
        .unwrap();
        state.set_inquiry_focus(&ws_id, Some(inquiry.inquiry_id.clone()));

        let (sink, updates) = channel_sink();
        let target = crate::pi_turn::PiTarget {
            home: Arc::clone(&native_home),
            dialogue: state.clone(),
            sandbox_session_id: ws_id.clone(),
            sink,
        };
        let mut req = pi_request("ink-rcpt-1", 3, &["s2"], "continue");
        req.posture = "feynman_align".into();
        req.note = "这是我对正交补的推导".into();
        req.save_as_receipt = true;
        let receipt = pi_submit(&target, req).unwrap();
        assert_eq!(receipt.state, "running");
        wait_for(&updates, finished);

        // Verify an Ink InquiryReceipt was created AND Xiao-Pi's reply was recorded as listener_feedback!
        let board = crate::inquiries::board(&fx.checkpoint).unwrap();
        let view = board
            .inquiries
            .iter()
            .find(|i| i.inquiry.inquiry_id == inquiry.inquiry_id)
            .expect("focused inquiry");
        assert_eq!(view.receipts.len(), 1);
        let saved = &view.receipts[0];
        assert_eq!(saved.form, mathscape_store_sqlite::ReceiptForm::Ink);
        assert!(saved.body.contains("正交补"));
        assert!(matches!(
            saved.source,
            mathscape_store_sqlite::ReceiptSource::InkSnapshot { .. }
        ));
        assert_eq!(saved.listener_feedback.len(), 1);
        assert_eq!(saved.listener_feedback[0].outcome, "completed");
        state.close_all();
    }

    #[test]
    fn review_delta_survives_agent_startup_failure_and_delivers_on_next_completed_turn() {
        use mathscape_store_sqlite::{
            ChangeSetSelectionRef, ProposedChangeRecord, SqliteArtifactStore,
        };

        let fx = fixture("review-delta-retry");
        let workspace = fx.home.lock().unwrap().session_workspace(&fx.session_id);
        let inv = mathscape_mcp::investigation::dialogue_investigation_id(&fx.session_id);
        let mut store = SqliteArtifactStore::prepare(&workspace.join("mathscape.sqlite3")).unwrap();
        store
            .insert_proposed_change(
                &ProposedChangeRecord {
                    change_set_id: "mathscape:change-set/retry-1".into(),
                    version: 1,
                    investigation_id: inv.clone(),
                    round_id: "r-seed".into(),
                    generation: "g-seed".into(),
                    request_id: "req-retry-1".into(),
                    request_fingerprint: "rfp-retry-1".into(),
                    proposal: json!({"rationale": "seeded proposal"}),
                    result: json!({"status": "staged", "proposal_fingerprint": "fp-retry-1"}),
                    state: "staged".into(),
                    base_commit: None,
                    created_at: "2026-12-20T00:00:00Z".into(),
                    proposed_by: "agent:codex".into(),
                },
                None,
                &[],
            )
            .unwrap();
        store
            .discard_change_sets(
                &inv,
                &[ChangeSetSelectionRef {
                    change_set_id: "mathscape:change-set/retry-1".into(),
                    version: 1,
                    proposal_fingerprint: "fp-retry-1".into(),
                }],
                false,
                "mathscape-desktop-user",
                Some("用户拒绝：推导跳步"),
                "2026-12-20T00:00:01Z",
            )
            .unwrap();

        // Turn 1: Agent startup / auth fails -> cursor must NOT advance.
        let failing = dialogue(&fx, &["--reject-auth", "app-server"]);
        let (sink1, updates1) = channel_sink();
        let sent1 = tauri::async_runtime::block_on(failing.send(
            Arc::clone(&fx.home),
            fx.session_id.clone(),
            "第一轮（启动失败）".into(),
            sink1,
        ));
        if sent1.is_ok() {
            wait_for(&updates1, finished);
        }
        failing.close_all();

        let (state_dir, active_thread) = {
            let home = fx.home.lock().unwrap();
            let dir = home
                .ensure_harness_state_dir(&fx.session_id, AgentBackend::Codex.as_str())
                .unwrap();
            let tid = home
                .dialogue_threads(&fx.session_id)
                .unwrap()
                .active_thread_id;
            (dir, tid)
        };
        assert!(
            crate::review_delta::build_note(&store, &inv, &state_dir, &active_thread).is_some(),
            "review_delta must remain undelivered after a failed startup/turn"
        );

        // Turn 2: Healthy Agent completes -> must receive the pending review_delta.
        let healthy = dialogue(&fx, &["app-server"]);
        let _ = send_and_wait(&healthy, &fx, "第二轮（恢复成功）");
        let turns_after_t2 = logged(&fx, "codex-home", "turn/start");
        let t2_wire = turns_after_t2.last().expect("turn 2 logged").to_string();
        assert!(
            t2_wire.contains("mathscape.review_delta"),
            "missing review_delta on recovery turn: {t2_wire}"
        );
        assert!(
            t2_wire.contains("用户拒绝：推导跳步"),
            "missing seeded decision reason on recovery turn: {t2_wire}"
        );

        // Turn 3: With no new review decisions, review_delta is NOT re-injected.
        let _ = send_and_wait(&healthy, &fx, "第三轮（无新决定）");
        let turns_after_t3 = logged(&fx, "codex-home", "turn/start");
        let t3_wire = turns_after_t3.last().expect("turn 3 logged").to_string();
        assert!(
            !t3_wire.contains("mathscape.review_delta"),
            "duplicate review_delta injected on clean turn: {t3_wire}"
        );
        healthy.close_all();
    }

    #[test]
    fn new_thread_skips_archived_review_decisions_but_delivers_live_amendments_and_new_decisions() {
        use mathscape_orchestrator::review_atoms::USER_AMEND_ACTOR;
        use mathscape_store_sqlite::{
            ChangeSetSelectionRef, ProposedChangeRecord, SqliteArtifactStore,
        };

        let fx = fixture("review-delta-new-thread");
        let state = dialogue(&fx, &["app-server"]);
        let _ = send_and_wait(&state, &fx, "d1 第一轮");

        let workspace = fx.home.lock().unwrap().session_workspace(&fx.session_id);
        let inv = mathscape_mcp::investigation::dialogue_investigation_id(&fx.session_id);
        let mut store = SqliteArtifactStore::prepare(&workspace.join("mathscape.sqlite3")).unwrap();

        // 1. Archive an older review decision while on d1.
        store
            .insert_proposed_change(
                &ProposedChangeRecord {
                    change_set_id: "mathscape:change-set/old-d1".into(),
                    version: 1,
                    investigation_id: inv.clone(),
                    round_id: "r-old".into(),
                    generation: "g-old".into(),
                    request_id: "req-old-d1".into(),
                    request_fingerprint: "rfp-old-d1".into(),
                    proposal: json!({"rationale": "old d1"}),
                    result: json!({"status": "staged", "proposal_fingerprint": "fp-old-d1"}),
                    state: "staged".into(),
                    base_commit: None,
                    created_at: "2026-12-20T00:00:01Z".into(),
                    proposed_by: "agent:codex".into(),
                },
                None,
                &[],
            )
            .unwrap();
        store
            .discard_change_sets(
                &inv,
                &[ChangeSetSelectionRef {
                    change_set_id: "mathscape:change-set/old-d1".into(),
                    version: 1,
                    proposal_fingerprint: "fp-old-d1".into(),
                }],
                false,
                "mathscape-desktop-user",
                Some("旧历史决定-不应回放"),
                "2026-12-20T00:00:02Z",
            )
            .unwrap();

        // 2. Keep a live pending user:amend item staged.
        store
            .insert_proposed_change(
                &ProposedChangeRecord {
                    change_set_id: "mathscape:change-set/live-d2".into(),
                    version: 1,
                    investigation_id: inv.clone(),
                    round_id: "r-old".into(),
                    generation: "g-old".into(),
                    request_id: "req-live-d2-v1".into(),
                    request_fingerprint: "rfp-live-d2-v1".into(),
                    proposal: json!({"rationale": "live"}),
                    result: json!({"status": "staged", "proposal_fingerprint": "fp-live-d2-v1"}),
                    state: "staged".into(),
                    base_commit: None,
                    created_at: "2026-12-20T00:00:03Z".into(),
                    proposed_by: "agent:codex".into(),
                },
                None,
                &[],
            )
            .unwrap();
        store
            .insert_proposed_change(
                &ProposedChangeRecord {
                    change_set_id: "mathscape:change-set/live-d2".into(),
                    version: 2,
                    investigation_id: inv.clone(),
                    round_id: "r-old".into(),
                    generation: "g-old".into(),
                    request_id: "req-live-d2-v2".into(),
                    request_fingerprint: "rfp-live-d2-v2".into(),
                    proposal: json!({"rationale": "live"}),
                    result: json!({
                        "status": "staged",
                        "proposal_fingerprint": "fp-live-d2-v2",
                        "amendment": {
                            "amendedBy": USER_AMEND_ACTOR,
                            "fromVersion": 1,
                            "localRef": "u1",
                            "objectId": "mathscape:source-unit/live-d2",
                            "kind": "source_unit",
                            "op": "create",
                            "identityChanged": false,
                            "reason": "悬而未决的用户修改",
                            "diffs": [{"field": "display_title", "isIdentity": false, "before": "old", "after": "new"}],
                            "amendedAt": "2026-12-20T00:00:04Z",
                        }
                    }),
                    state: "staged".into(),
                    base_commit: None,
                    created_at: "2026-12-20T00:00:04Z".into(),
                    proposed_by: USER_AMEND_ACTOR.into(),
                },
                Some(1),
                &[],
            )
            .unwrap();

        // 3. User clicks 「新对话」 -> opens d2.
        let opened =
            tauri::async_runtime::block_on(state.new_thread(&fx.home, fx.session_id.clone()))
                .unwrap();
        assert_eq!(opened.active_thread_id, "d2");

        // 4. d2 Turn 1: skips archived decision from d1, still delivers the live pending amendment!
        let _ = send_and_wait(&state, &fx, "d2 第一轮");
        let turns_t1 = logged(&fx, "codex-home", "turn/start");
        let d2_t1 = turns_t1.last().expect("d2 turn 1").to_string();
        assert!(d2_t1.contains("mathscape.review_delta"), "{d2_t1}");
        assert!(d2_t1.contains("悬而未决的用户修改"), "{d2_t1}");
        assert!(
            !d2_t1.contains("旧历史决定-不应回放"),
            "fresh thread d2 must skip archived decisions from before it opened: {d2_t1}"
        );

        // 5. d2 Turn 2: no new decisions -> zero review_delta spam.
        let _ = send_and_wait(&state, &fx, "d2 第二轮");
        let d2_t2 = logged(&fx, "codex-home", "turn/start")
            .last()
            .unwrap()
            .to_string();
        assert!(!d2_t2.contains("mathscape.review_delta"), "{d2_t2}");

        // 6. New review decision made AFTER d2 opened -> delivered on d2 Turn 3.
        store
            .discard_change_sets(
                &inv,
                &[ChangeSetSelectionRef {
                    change_set_id: "mathscape:change-set/live-d2".into(),
                    version: 2,
                    proposal_fingerprint: "fp-live-d2-v2".into(),
                }],
                false,
                "mathscape-desktop-user",
                Some("新对话后的决定"),
                "2026-12-20T00:00:05Z",
            )
            .unwrap();
        let _ = send_and_wait(&state, &fx, "d2 第三轮");
        let d2_t3 = logged(&fx, "codex-home", "turn/start")
            .last()
            .unwrap()
            .to_string();
        assert!(d2_t3.contains("mathscape.review_delta"), "{d2_t3}");
        assert!(d2_t3.contains("新对话后的决定"), "{d2_t3}");
        assert!(!d2_t3.contains("旧历史决定-不应回放"), "{d2_t3}");

        // 7. Switching back to existing thread d1 delivers both unseen decisions made since d1's Turn 1.
        tauri::async_runtime::block_on(state.activate_thread(
            &fx.home,
            fx.session_id.clone(),
            "d1".into(),
        ))
        .unwrap();
        let _ = send_and_wait(&state, &fx, "回到 d1");
        let d1_t2 = logged(&fx, "codex-home", "turn/start")
            .last()
            .unwrap()
            .to_string();
        assert!(d1_t2.contains("旧历史决定-不应回放"), "{d1_t2}");
        assert!(d1_t2.contains("新对话后的决定"), "{d1_t2}");

        state.close_all();
    }

    #[test]
    fn update_thread_blocks_trashing_pending_question_and_rotates_active() {
        use mathscape_store_sqlite::CreatePendingQuestionInput;

        let fx = fixture("thread-recycle-guard");
        let state = dialogue(&fx, &["app-server"]);

        let _ = send_and_wait(&state, &fx, "d1 正交分解");
        let inv = mathscape_mcp::investigation::dialogue_investigation_id(&fx.session_id);
        let ws = fx.home.lock().unwrap().session_workspace(&fx.session_id);
        let mut store =
            mathscape_store_sqlite::SqliteArtifactStore::prepare(&ws.join("mathscape.sqlite3"))
                .unwrap();
        let first_round = fx
            .home
            .lock()
            .unwrap()
            .read_transcript(&fx.session_id)
            .unwrap()
            .iter()
            .find_map(|e| e.round_id.clone())
            .unwrap();
        store
            .create_pending_question(&CreatePendingQuestionInput {
                question_id: "q-block-trash".into(),
                investigation_id: inv.clone(),
                round_id: first_round,
                origin: "mcp_user_ask".into(),
                harness_ref: None,
                question: "向量已归一化吗？".into(),
                options: None,
                ink_requested: false,
                created_at: "2026-12-25T00:00:00Z".into(),
            })
            .unwrap();

        // Renaming and pinning remain allowed while a question is pending.
        let renamed = tauri::async_runtime::block_on(state.update_thread(
            &fx.home,
            fx.session_id.clone(),
            "d1".into(),
            DialogueThreadPatch {
                title: Some("正交分解专题".into()),
                pinned: Some(true),
                ..Default::default()
            },
        ))
        .unwrap();
        assert_eq!(renamed.threads[0].title.as_deref(), Some("正交分解专题"));
        assert!(renamed.threads[0].pinned);

        // Trashing or archiving while a question is pending is refused with a clear explanation.
        let err = tauri::async_runtime::block_on(state.update_thread(
            &fx.home,
            fx.session_id.clone(),
            "d1".into(),
            DialogueThreadPatch {
                trashed: Some(true),
                ..Default::default()
            },
        ))
        .unwrap_err();
        assert!(err.contains("待回答"), "{err}");

        // Once the question is cancelled/answered, trashing the last live thread spawns fresh d2.
        store
            .cancel_pending_question(&inv, "q-block-trash", "2026-12-25T00:01:00Z")
            .unwrap();
        let trashed = tauri::async_runtime::block_on(state.update_thread(
            &fx.home,
            fx.session_id.clone(),
            "d1".into(),
            DialogueThreadPatch {
                trashed: Some(true),
                ..Default::default()
            },
        ))
        .unwrap();
        assert_eq!(trashed.active_thread_id, "d2");
        assert!(trashed.threads[0].is_trashed());
        assert!(!trashed.threads[1].is_trashed());

        state.close_all();
    }

    #[test]
    fn transient_text_deltas_precede_transcript_and_never_enter_events_jsonl() {
        let fx = fixture("pi2-text-delta");
        let state = dialogue(&fx, &["app-server"]);
        let (_outcome, updates) = send_and_wait(&state, &fx, "请证明正交分解存在且唯一");

        let mut saw_delta = false;
        let mut saw_agent_transcript = false;
        let mut streamed = String::new();
        for update in &updates {
            match update {
                DialogueUpdate::TextDelta {
                    delta,
                    reset,
                    thread_id,
                    ..
                } => {
                    assert_eq!(thread_id, "d1");
                    assert!(
                        !saw_agent_transcript,
                        "TextDelta must never arrive after canonical Transcript"
                    );
                    saw_delta = true;
                    if *reset {
                        streamed.clear();
                    }
                    streamed.push_str(delta);
                }
                DialogueUpdate::Transcript { entry, .. } if entry.role == TranscriptRole::Agent => {
                    saw_agent_transcript = true;
                    assert_eq!(entry.text, "请证明正交分解存在且唯一");
                }
                _ => {}
            }
        }
        assert!(saw_delta, "expected at least one transient TextDelta");
        assert!(saw_agent_transcript, "expected canonical agent Transcript");
        assert_eq!(streamed, "请证明正交分解存在且唯一");

        // Persisted events.jsonl must stay strictly valid `agent_events v0` (no text_delta lines).
        let persisted = fx.home.lock().unwrap().read_events(&fx.session_id).unwrap();
        assert!(!persisted.is_empty());
        for raw in &persisted {
            let line = serde_json::to_string(raw).unwrap();
            let parsed = mathscape_agent::from_jsonl_line(&line)
                .expect("every persisted event must remain valid agent_events v0");
            assert_ne!(parsed.type_name(), "text_delta");
        }

        state.close_all();
    }
}
