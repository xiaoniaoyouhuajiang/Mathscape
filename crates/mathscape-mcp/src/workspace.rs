//! Workspace handle shared by the material tools.
//!
//! The workspace manifest and catalog are validated once at startup; every
//! tool call then opens a fresh catalog connection, like the desktop
//! commands do, so results reflect concurrent edits from the desktop app.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use mathscape_agent::{CommandRunner, SystemCommandRunner, ToolError, ToolErrorCode};
use mathscape_artifact::{ArtifactPool, ArtifactPoolError, WorkspaceRoot};
use mathscape_scene::{MathSceneStore, MathSketchStore};
use mathscape_store_sqlite::{SqliteArtifactStore, SqliteStoreError};
use mathscape_tool_lean::{LeanProfileRootSource, LeanProfileStore, discover_profile_root};
use mathscape_tool_sage::{SageProfile, SageReceiptStore, SageResident};

use crate::tools::EnsurePolicy;

#[derive(Debug, thiserror::Error)]
pub enum WorkspaceOpenError {
    #[error("无法打开工作区：{0}")]
    Workspace(#[from] ArtifactPoolError),
    #[error("无法打开工作区数据库：{0}")]
    Catalog(#[from] SqliteStoreError),
}

pub struct McpWorkspace {
    root: WorkspaceRoot,
    round: Option<String>,
    /// `--round-file`: a long-lived MCP process (one per harness session)
    /// reads the current round token from this file on every call.
    round_file: Option<PathBuf>,
    investigation: Option<String>,
    /// `MATHSCAPE_CURATION_REQUEST`: set only in a curation round; the one
    /// request `ingest.propose` may write items for.
    curation_request: Option<String>,
    /// Optional focused inquiry id (or live file refreshed per turn by Desktop)
    /// so `scene.propose`, `sketch.propose`, and `sage.probe` auto-index into
    /// the focused inquiry's archive when the caller omits `inquiry_id`.
    focused_inquiry_id: Option<String>,
    focused_inquiry_file: Option<PathBuf>,
    capability_runner: Box<dyn CommandRunner>,
    ensure_policy: EnsurePolicy,
    lean_profile_store: Option<LeanProfileStore>,
    sage_resident: Arc<Mutex<SageResident>>,
}

impl McpWorkspace {
    /// Opens an existing, prepared Mathscape workspace. Never creates or
    /// migrates anything beyond what [`WorkspaceRoot::open`] already does.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, WorkspaceOpenError> {
        let root = WorkspaceRoot::open(path)?;
        SqliteArtifactStore::open(&root.database_path())?;
        let workspace_path = root.path().to_path_buf();
        Ok(Self {
            root,
            round: None,
            round_file: None,
            investigation: std::env::var("MATHSCAPE_INVESTIGATION_ID")
                .ok()
                .filter(|value| !value.trim().is_empty()),
            curation_request: std::env::var("MATHSCAPE_CURATION_REQUEST")
                .ok()
                .filter(|value| !value.trim().is_empty()),
            focused_inquiry_id: std::env::var("MATHSCAPE_FOCUSED_INQUIRY_ID")
                .ok()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty()),
            focused_inquiry_file: std::env::var_os("MATHSCAPE_FOCUSED_INQUIRY_FILE")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from),
            capability_runner: Box::new(SystemCommandRunner::default()),
            ensure_policy: EnsurePolicy::default(),
            lean_profile_store: None,
            sage_resident: Arc::new(Mutex::new(SageResident::new(Some(workspace_path)))),
        })
    }

    /// `--round <token>`: read-only tools keep it as an opaque placeholder;
    /// write-like staging tools require a non-empty bound token.
    pub fn with_round(mut self, round: Option<String>) -> Self {
        self.round = round;
        self
    }

    /// `--round-file <path>`: 常驻 MCP 进程（跟着一个 harness 会话活）每次
    /// 工具调用时从这个文件读当前 round token（适配器在每轮 `turn/start`
    /// 之前写入）。文件缺失或为空时回到 `--round` 的值。
    pub fn with_round_file(mut self, path: Option<PathBuf>) -> Self {
        self.round_file = path;
        self
    }

    /// Binds a round to a durable investigation identity. The round token is
    /// still the one-shot execution authority; multiple rounds may share this
    /// investigation when a dialogue thread continues.
    pub fn with_investigation(mut self, investigation: Option<String>) -> Self {
        self.investigation = investigation.filter(|value| !value.trim().is_empty());
        self
    }

    /// Replaces the environment seam used for CapabilityProbe (tests).
    pub fn with_capability_runner(mut self, runner: Box<dyn CommandRunner>) -> Self {
        self.capability_runner = runner;
        self
    }

    /// Replaces ensure budgets, locks and waits (tests, desktop overrides).
    pub fn with_ensure_policy(mut self, policy: EnsurePolicy) -> Self {
        self.ensure_policy = policy;
        self
    }

    /// Overrides the managed Lean profile store used by the Lean MCP tools.
    /// Desktop and tests can use this to bind a workspace to an explicit
    /// profile root without changing process-global environment variables.
    pub fn with_lean_profile_store(mut self, store: LeanProfileStore) -> Self {
        self.lean_profile_store = Some(store);
        self
    }

    /// Overrides the managed SageMath / SymPy profile used by `sage.docs` and
    /// `sage.probe` (tests and explicit bindings).
    pub fn with_sage_profile(mut self, profile: SageProfile) -> Self {
        self.sage_resident = Arc::new(Mutex::new(SageResident::with_profile(profile)));
        self
    }

    pub(crate) fn sage_resident(&self) -> &Mutex<SageResident> {
        self.sage_resident.as_ref()
    }

    pub(crate) fn sage_receipt_store(&self) -> SageReceiptStore {
        SageReceiptStore::for_workspace(self.root.path())
    }

    pub(crate) fn scene_store(&self) -> MathSceneStore {
        MathSceneStore::for_workspace(self.root.path())
    }

    pub(crate) fn sketch_store(&self) -> MathSketchStore {
        MathSketchStore::for_workspace(self.root.path())
    }

    pub(crate) fn ensure_policy(&self) -> EnsurePolicy {
        self.ensure_policy
    }

    pub(crate) fn database_path(&self) -> PathBuf {
        self.root.database_path()
    }

    pub fn path(&self) -> &Path {
        self.root.path()
    }

    /// Current round token: the round file's first line when set and
    /// non-empty, otherwise the fixed `--round` value.
    pub fn round(&self) -> Option<String> {
        if let Some(path) = &self.round_file
            && let Ok(text) = std::fs::read_to_string(path)
            && let Some(line) = text.lines().next().map(str::trim)
            && !line.is_empty()
        {
            return Some(line.to_owned());
        }
        self.round.clone()
    }

    pub fn investigation(&self) -> Option<&str> {
        self.investigation.as_deref()
    }

    /// Binds this process to one approved curation request (tests; Desktop
    /// passes `MATHSCAPE_CURATION_REQUEST`).
    pub fn with_curation_request(mut self, request_id: Option<String>) -> Self {
        self.curation_request = request_id.filter(|value| !value.trim().is_empty());
        self
    }

    pub fn curation_request(&self) -> Option<&str> {
        self.curation_request.as_deref()
    }

    pub fn with_focused_inquiry(mut self, inquiry_id: Option<String>) -> Self {
        self.focused_inquiry_id = inquiry_id
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        self
    }

    pub fn with_focused_inquiry_file(mut self, path: Option<PathBuf>) -> Self {
        self.focused_inquiry_file = path;
        self
    }

    /// Current focused inquiry id: reads the live per-turn focus file first
    /// (empty file means no inquiry is focused), falling back to
    /// `MATHSCAPE_FOCUSED_INQUIRY_ID` / [`Self::with_focused_inquiry`].
    pub fn focused_inquiry_id(&self) -> Option<String> {
        if let Some(path) = &self.focused_inquiry_file
            && let Ok(text) = std::fs::read_to_string(path)
        {
            return text
                .lines()
                .next()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_owned);
        }
        self.focused_inquiry_id.clone()
    }

    pub(crate) fn capability_runner(&self) -> &dyn CommandRunner {
        self.capability_runner.as_ref()
    }

    pub(crate) fn lean_profile_store(&self) -> Result<LeanProfileStore, ToolError> {
        if let Some(store) = &self.lean_profile_store {
            return Ok(store.clone());
        }

        // Same search order the desktop uses for the source layer and for
        // sandbox rounds (`mathscape_tool_lean::discover_profile_root`):
        // explicit environment, workspace-local .mathscape roots, cwd, then
        // the platform data directory. An explicit root keeps the store's
        // create-on-open behaviour; discovered roots already exist.
        match discover_profile_root(Some(self.path())) {
            Some(found) if found.source != LeanProfileRootSource::Environment => {
                LeanProfileStore::new(found.root).map_err(|error| {
                    ToolError::new(
                        ToolErrorCode::Internal,
                        format!("failed to open workspace Lean profile store: {error}"),
                    )
                })
            }
            _ => LeanProfileStore::from_env_or_default().map_err(|error| {
                ToolError::new(
                    ToolErrorCode::Internal,
                    format!("failed to open Lean profile store: {error}"),
                )
            }),
        }
    }

    pub(crate) fn store(&self) -> Result<SqliteArtifactStore, ToolError> {
        SqliteArtifactStore::open(&self.root.database_path()).map_err(|error| {
            ToolError::new(
                ToolErrorCode::Internal,
                format!("failed to open workspace catalog: {error}"),
            )
        })
    }

    pub(crate) fn pool(&self) -> Result<ArtifactPool, ToolError> {
        ArtifactPool::open(self.root.path()).map_err(|error| {
            ToolError::new(
                ToolErrorCode::Internal,
                format!("failed to open artifact pool: {error}"),
            )
        })
    }
}
