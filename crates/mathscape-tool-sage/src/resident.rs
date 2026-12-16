//! Resident SageMath / SymPy worker built on [`mathscape_resident::Supervisor`].

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use mathscape_resident::{
    AcquireError, Concurrency, ReadLineError, ResidentChild, ResidentPolicy, Supervisor,
    SystemClock, null_sink,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    DiagnosticSeverity, SAGE_EPISTEMIC_GRADE, SAGE_RECEIPT_SCHEMA_VERSION, SageAssertion,
    SageBackendKind, SageDiagnostic, SageError, SageExactness, SageExpectMode, SageProbePurpose,
    SageProbeReceipt, SageProbeStatus, SageProfile, SageProfileSummary, SageReceiptStore,
    SageStructuredOutputs, discover_profile, lint_probe_code,
};

pub const DEFAULT_TIMEOUT_MS: u64 = 15_000;
pub const MAX_TIMEOUT_MS: u64 = 60_000;
pub const MIN_TIMEOUT_MS: u64 = 200;
pub const DEFAULT_MAX_OUTPUT_BYTES: usize = 16 * 1024;
pub const MAX_OUTPUT_BYTES: usize = 64 * 1024;
pub const DEFAULT_DOCS_LIMIT: usize = 8;
pub const MAX_DOCS_LIMIT: usize = 20;

const WORKER_SCRIPT: &str = include_str!("worker.py");
const SAGE_INSTANCE_NAME: &str = "sage_probe";

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
struct SageResidentKey {
    profile_id: String,
    fingerprint: String,
    program: PathBuf,
    prefix_args: Vec<String>,
}

impl From<&SageProfile> for SageResidentKey {
    fn from(profile: &SageProfile) -> Self {
        Self {
            profile_id: profile.id.clone(),
            fingerprint: profile.fingerprint.clone(),
            program: profile.launch.program.clone(),
            prefix_args: profile.launch.prefix_args.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SageDocsRequest {
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub symbol: Option<String>,
    #[serde(default = "default_docs_limit")]
    pub limit: usize,
}

fn default_docs_limit() -> usize {
    DEFAULT_DOCS_LIMIT
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SageDocEntry {
    pub symbol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub doc_excerpt: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SageDocsResult {
    pub profile: SageProfileSummary,
    pub entries: Vec<SageDocEntry>,
    pub elapsed_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SageProbeRequest {
    #[serde(default)]
    pub profile_id: Option<String>,
    pub purpose: SageProbePurpose,
    #[serde(default)]
    pub target_refs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inquiry_id: Option<String>,
    pub code: String,
    #[serde(default = "default_expect_mode")]
    pub expect_mode: SageExpectMode,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub max_output_bytes: Option<usize>,
}

fn default_expect_mode() -> SageExpectMode {
    SageExpectMode::SymbolicExact
}

#[derive(Debug, Deserialize)]
struct ReadyBanner {
    ready: bool,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WorkerDocsResponse {
    ok: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    entries: Vec<SageDocEntry>,
    #[serde(default)]
    elapsed_ms: u64,
}

#[derive(Debug, Deserialize)]
struct WorkerProbeResponse {
    ok: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    status: Option<SageProbeStatus>,
    #[serde(default)]
    exactness: Option<SageExactness>,
    #[serde(default)]
    assertions: Vec<SageAssertion>,
    #[serde(default)]
    structured_outputs: SageStructuredOutputs,
    #[serde(default)]
    diagnostics: Vec<SageDiagnostic>,
    #[serde(default)]
    stdout_excerpt: String,
    #[serde(default)]
    error_message: Option<String>,
    #[serde(default)]
    elapsed_ms: u64,
}

/// Lifecycle policy for the resident SageMath / SymPy worker.
pub fn sage_resident_policy() -> ResidentPolicy {
    ResidentPolicy {
        startup_timeout: Duration::from_secs(45),
        request_timeout: Duration::from_millis(DEFAULT_TIMEOUT_MS),
        idle_timeout: Some(Duration::from_secs(15 * 60)),
        max_consecutive_failures: 3,
        backoff_initial: Duration::from_millis(250),
        backoff_max: Duration::from_secs(5),
        shutdown_grace: Duration::from_secs(2),
        concurrency: Concurrency::Serial,
        farewell: Some(r#"{"op":"shutdown"}"#.to_owned()),
    }
}

/// Manages a lazily-started, reusable SageMath / SymPy resident worker.
pub struct SageResident {
    workspace_root: Option<PathBuf>,
    pinned_profile: Option<SageProfile>,
    cached_profile: Option<SageProfile>,
    supervisor: Supervisor<SageResidentKey>,
}

impl std::fmt::Debug for SageResident {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SageResident")
            .field("workspace_root", &self.workspace_root)
            .field("cached_profile", &self.cached_profile)
            .field("state", &self.supervisor.state())
            .finish()
    }
}

impl SageResident {
    pub fn new(workspace_root: Option<PathBuf>) -> Self {
        Self {
            workspace_root,
            pinned_profile: None,
            cached_profile: None,
            supervisor: Supervisor::new(
                SAGE_INSTANCE_NAME,
                sage_resident_policy(),
                Arc::new(SystemClock),
                null_sink(),
            ),
        }
    }

    /// Creates a resident session pinned to a specific [`SageProfile`] (skips auto-discovery).
    pub fn with_profile(profile: SageProfile) -> Self {
        Self {
            workspace_root: None,
            pinned_profile: Some(profile),
            cached_profile: None,
            supervisor: Supervisor::new(
                SAGE_INSTANCE_NAME,
                sage_resident_policy(),
                Arc::new(SystemClock),
                null_sink(),
            ),
        }
    }

    pub fn shutdown(&mut self) {
        self.supervisor.shutdown();
    }

    fn resolve_profile(&mut self, requested_id: Option<&str>) -> Result<SageProfile, SageError> {
        let req = requested_id
            .map(str::trim)
            .filter(|id| !id.is_empty() && *id != "auto");

        if let Some(pinned) = &self.pinned_profile {
            if let Some(req) = req
                && req != pinned.id
            {
                return Err(SageError::ProfileNotFound {
                    requested: req.to_owned(),
                    available: pinned.id.clone(),
                });
            }
            return Ok(pinned.clone());
        }

        if let Some(cached) = &self.cached_profile
            && (req.is_none() || req == Some(cached.id.as_str()))
        {
            return Ok(cached.clone());
        }

        let found = discover_profile(self.workspace_root.as_deref(), req)?;
        self.cached_profile = Some(found.clone());
        Ok(found)
    }

    fn acquire_child<'a>(
        &'a mut self,
        profile: &SageProfile,
    ) -> Result<&'a mut ResidentChild, SageError> {
        let key = SageResidentKey::from(profile);
        let launch = profile.launch.clone();
        self.supervisor
            .acquire(
                &key,
                move || Ok(launch.to_process_spec(WORKER_SCRIPT)),
                handshake_worker,
            )
            .map_err(|err| match err {
                AcquireError::Disabled => {
                    SageError::Worker("resident worker is disabled".to_owned())
                }
                AcquireError::Fallback { reason } => {
                    SageError::Worker(format!("resident worker failed repeatedly: {reason}"))
                }
                AcquireError::Startup { reason, stderr } => {
                    if stderr.is_empty() {
                        SageError::Worker(format!("failed to start Sage worker: {reason}"))
                    } else {
                        SageError::Worker(format!(
                            "failed to start Sage worker: {reason} ({stderr})"
                        ))
                    }
                }
            })
    }

    /// Queries the live loaded SageMath / SymPy namespace for symbol signatures & docs.
    pub fn docs(&mut self, request: &SageDocsRequest) -> Result<SageDocsResult, SageError> {
        let query = request
            .query
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let symbol = request
            .symbol
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if query.is_none() && symbol.is_none() {
            return Err(SageError::InvalidArg(
                "at least one of `query` or `symbol` must be non-empty".to_owned(),
            ));
        }
        let limit = request.limit.clamp(1, MAX_DOCS_LIMIT);
        let profile = self.resolve_profile(request.profile_id.as_deref())?;
        let payload = json!({
            "op": "docs",
            "query": query.unwrap_or(""),
            "symbol": symbol.unwrap_or(""),
            "limit": limit,
        });
        let line = match self.send_and_read(&profile, &payload, Duration::from_secs(10), false) {
            Ok(line) => line,
            Err(SendReadError::Timeout) => {
                return Err(SageError::Worker("sage.docs timed out".to_owned()));
            }
            Err(SendReadError::Fatal(err)) => return Err(err),
        };
        let resp: WorkerDocsResponse = serde_json::from_str(&line)
            .map_err(|err| SageError::Worker(format!("malformed docs response JSON: {err}")))?;
        if !resp.ok {
            return Err(SageError::Worker(
                resp.error.unwrap_or_else(|| "docs query failed".to_owned()),
            ));
        }
        Ok(SageDocsResult {
            profile: profile.summary(),
            entries: resp.entries,
            elapsed_ms: resp.elapsed_ms,
        })
    }

    /// Lints and executes a pure-Python symbolic or numerical probe, returning
    /// (and optionally persisting) an immutable [`SageProbeReceipt`].
    pub fn probe(
        &mut self,
        request: &SageProbeRequest,
        receipt_store: Option<&SageReceiptStore>,
    ) -> Result<SageProbeReceipt, SageError> {
        let timeout_ms = request
            .timeout_ms
            .unwrap_or(DEFAULT_TIMEOUT_MS)
            .clamp(MIN_TIMEOUT_MS, MAX_TIMEOUT_MS);
        let max_output_bytes = request
            .max_output_bytes
            .unwrap_or(DEFAULT_MAX_OUTPUT_BYTES)
            .clamp(256, MAX_OUTPUT_BYTES);

        let profile = self.resolve_profile(request.profile_id.as_deref())?;
        let profile_summary = profile.summary();
        let code_sha256 = SageProbeReceipt::sha256_hex(request.code.as_bytes());

        // Static pure-Python + sandbox pre-check before touching the worker.
        let lint = lint_probe_code(&request.code);
        if lint.has_errors() {
            let exactness = match request.expect_mode {
                SageExpectMode::SymbolicExact => SageExactness::ExactSymbolic,
                SageExpectMode::NumericalSample => SageExactness::NumericFloat,
            };
            let error_summary = lint
                .diagnostics
                .iter()
                .filter(|d| d.severity == DiagnosticSeverity::Error)
                .map(|d| d.message.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let receipt = build_receipt(
                profile_summary,
                request,
                SageProbeStatus::LintRejected,
                exactness,
                Vec::new(),
                SageStructuredOutputs::default(),
                lint.diagnostics,
                String::new(),
                Some(error_summary),
                0,
                code_sha256,
            );
            if let Some(store) = receipt_store {
                store.save(&receipt)?;
            }
            return Ok(receipt);
        }

        let payload = json!({
            "op": "probe",
            "code": request.code,
            "expect_mode": request.expect_mode,
            "timeout_ms": timeout_ms,
            "max_output_bytes": max_output_bytes,
        });

        let started = Instant::now();
        // Give the Python soft alarm a tiny grace margin before Rust hard-kills the worker.
        let hard_timeout = Duration::from_millis(timeout_ms.saturating_add(750));
        let line = match self.send_and_read(&profile, &payload, hard_timeout, true) {
            Ok(line) => line,
            Err(SendReadError::Timeout) => {
                let elapsed_ms = started.elapsed().as_millis() as u64;
                let exactness = match request.expect_mode {
                    SageExpectMode::SymbolicExact => SageExactness::ExactSymbolic,
                    SageExpectMode::NumericalSample => SageExactness::NumericFloat,
                };
                let mut diagnostics = lint.diagnostics;
                diagnostics.push(SageDiagnostic {
                    code: "probe_timeout".to_owned(),
                    severity: DiagnosticSeverity::Error,
                    message: format!(
                        "probe exceeded the {timeout_ms} ms timeout; worker was terminated and will restart cleanly on the next call"
                    ),
                    line: None,
                });
                let receipt = build_receipt(
                    profile_summary,
                    request,
                    SageProbeStatus::Timeout,
                    exactness,
                    Vec::new(),
                    SageStructuredOutputs::default(),
                    diagnostics,
                    String::new(),
                    Some(format!("probe timed out after {timeout_ms} ms")),
                    elapsed_ms,
                    code_sha256,
                );
                if let Some(store) = receipt_store {
                    store.save(&receipt)?;
                }
                return Ok(receipt);
            }
            Err(SendReadError::Fatal(err)) => return Err(err),
        };

        let resp: WorkerProbeResponse = serde_json::from_str(&line)
            .map_err(|err| SageError::Worker(format!("malformed probe response JSON: {err}")))?;
        if !resp.ok {
            return Err(SageError::Worker(
                resp.error
                    .unwrap_or_else(|| "probe execution failed in worker".to_owned()),
            ));
        }

        let status = resp.status.unwrap_or(SageProbeStatus::RuntimeError);
        let exactness = resp.exactness.unwrap_or(match request.expect_mode {
            SageExpectMode::SymbolicExact => SageExactness::ExactSymbolic,
            SageExpectMode::NumericalSample => SageExactness::NumericFloat,
        });
        let mut diagnostics = lint.diagnostics;
        diagnostics.extend(resp.diagnostics);

        if profile.backend_kind == SageBackendKind::SympyFallback {
            diagnostics.push(SageDiagnostic {
                code: "sympy_fallback_backend".to_owned(),
                severity: DiagnosticSeverity::Warning,
                message: "Executed on the lightweight SymPy fallback backend (full SageMath is not installed).".to_owned(),
                line: None,
            });
        }

        let receipt = build_receipt(
            profile_summary,
            request,
            status,
            exactness,
            resp.assertions,
            resp.structured_outputs,
            diagnostics,
            resp.stdout_excerpt,
            resp.error_message,
            resp.elapsed_ms,
            code_sha256,
        );
        if let Some(store) = receipt_store {
            store.save(&receipt)?;
        }
        Ok(receipt)
    }

    fn send_and_read(
        &mut self,
        profile: &SageProfile,
        payload: &serde_json::Value,
        timeout: Duration,
        reset_breaker_on_timeout: bool,
    ) -> Result<String, SendReadError> {
        let encoded = serde_json::to_string(payload)
            .map_err(|err| SendReadError::Fatal(SageError::Worker(err.to_string())))?;
        let child = self.acquire_child(profile).map_err(SendReadError::Fatal)?;

        if let Err(err) = child.write_line(&encoded) {
            self.supervisor
                .report_failure(format!("stdin write failed: {err}"));
            return Err(SendReadError::Fatal(SageError::Worker(format!(
                "failed to write request to Sage worker: {err}"
            ))));
        }

        match child.read_line(timeout) {
            Ok(line) => {
                self.supervisor.report_success();
                Ok(line)
            }
            Err(ReadLineError::Timeout) => {
                // Immediately group-SIGKILL the hung process. Because a user-script
                // timeout is not a broken installation, reset the circuit breaker
                // cleanly so future probes can spawn a fresh worker.
                self.supervisor.report_failure("request timed out");
                if reset_breaker_on_timeout {
                    self.supervisor.set_enabled(false);
                    self.supervisor.set_enabled(true);
                }
                Err(SendReadError::Timeout)
            }
            Err(ReadLineError::Closed) => {
                let stderr = child.stderr_tail();
                self.supervisor
                    .report_failure(format!("worker exited unexpectedly: {stderr}"));
                Err(SendReadError::Fatal(SageError::Worker(
                    if stderr.is_empty() {
                        "Sage worker closed stdout unexpectedly".to_owned()
                    } else {
                        format!("Sage worker exited unexpectedly: {stderr}")
                    },
                )))
            }
            Err(ReadLineError::Io(err)) => {
                self.supervisor
                    .report_failure(format!("stdout read error: {err}"));
                Err(SendReadError::Fatal(SageError::Worker(format!(
                    "failed to read Sage worker output: {err}"
                ))))
            }
        }
    }
}

enum SendReadError {
    Timeout,
    Fatal(SageError),
}

fn handshake_worker(child: &mut ResidentChild, timeout: Duration) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("timed out waiting for Sage worker ready banner".to_owned());
        }
        match child.read_line(remaining) {
            Ok(line) => {
                let trimmed = line.trim();
                if !trimmed.starts_with('{') {
                    // Ignore non-JSON preamble emitted by wrapper scripts before Python runs.
                    continue;
                }
                let banner: ReadyBanner = serde_json::from_str(trimmed)
                    .map_err(|err| format!("malformed ready banner: {err}"))?;
                if banner.ready {
                    return Ok(());
                }
                return Err(banner
                    .error
                    .unwrap_or_else(|| "worker reported ready=false".to_owned()));
            }
            Err(ReadLineError::Timeout) => {
                return Err("timed out waiting for Sage worker ready banner".to_owned());
            }
            Err(ReadLineError::Closed) => {
                return Err("worker closed stdout before ready banner".to_owned());
            }
            Err(ReadLineError::Io(err)) => {
                return Err(format!("read error during handshake: {err}"));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_receipt(
    profile: SageProfileSummary,
    request: &SageProbeRequest,
    status: SageProbeStatus,
    exactness: SageExactness,
    assertions: Vec<SageAssertion>,
    structured_outputs: SageStructuredOutputs,
    diagnostics: Vec<SageDiagnostic>,
    stdout_excerpt: String,
    error_message: Option<String>,
    elapsed_ms: u64,
    code_sha256: String,
) -> SageProbeReceipt {
    let receipt_id = SageProbeReceipt::compute_receipt_id(
        &profile,
        request.purpose,
        status,
        exactness,
        &code_sha256,
        &assertions,
        &structured_outputs,
    );
    SageProbeReceipt {
        schema_version: SAGE_RECEIPT_SCHEMA_VERSION.to_owned(),
        receipt_id,
        profile,
        purpose: request.purpose,
        target_refs: request.target_refs.clone(),
        inquiry_id: request
            .inquiry_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        status,
        epistemic_grade: SAGE_EPISTEMIC_GRADE.to_owned(),
        exactness,
        assertions,
        structured_outputs,
        diagnostics,
        stdout_excerpt,
        error_message,
        elapsed_ms,
        code_sha256,
        created_at: chrono::Utc::now().to_rfc3339(),
    }
}
