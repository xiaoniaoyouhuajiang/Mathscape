//! SageMath / SymPy resident probe and runtime API introspection MCP tools.
//!
//! Both tools are read-only from the workspace map perspective:
//! - `sage.docs`: runtime introspection over the live loaded SageMath / SymPy
//!   namespace (`inspect` / `sageinspect`), version-matched with zero static bloat.
//! - `sage.probe`: pure-Python symbolic / numerical probe execution with
//!   preparser lint, sandbox guardrails, float contamination reporting, and
//!   immutable `SageProbeReceipt v0` persistence under `.mathscape/sage/receipts/`.

use mathscape_agent::{ToolError, ToolErrorCode, ToolStatus};
use mathscape_tool_sage::{
    DEFAULT_DOCS_LIMIT, DEFAULT_MAX_OUTPUT_BYTES, DEFAULT_TIMEOUT_MS, MAX_CODE_BYTES,
    MAX_DOCS_LIMIT, MAX_OUTPUT_BYTES, MAX_TIMEOUT_MS, MIN_TIMEOUT_MS, SageDocsRequest, SageError,
    SageExpectMode, SageProbePurpose, SageProbeRequest,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{SAGE_DOCS, SAGE_PROBE, diagnostic, parse_args};
use crate::McpWorkspace;

const MAX_QUERY_CHARS: usize = 512;
const MAX_SYMBOL_CHARS: usize = 256;
const MAX_TARGET_REFS: usize = 32;

const DOCS_DESCRIPTION: &str = "Inspect signatures and docstrings from the live local SageMath (or SymPy fallback) runtime namespace. Use before sage.probe whenever unsure about pure-Python constructor names, keyword arguments, or module paths; always version-matched to the installed runtime and never contacts the network.";

const PROBE_DESCRIPTION: &str = "Run one pure-Python symbolic or numerical mathematical probe inside the resident SageMath (or SymPy fallback) worker and persist an immutable SageProbeReceipt v0. Standard pure Python syntax is required (no Sage REPL preparser syntax like `R.<x> = QQ[]`; use `**` for exponentiation and explicit `QQ(1)/QQ(3)` for exact rationals). Prelude helpers available: `assert_eq(name, lhs, rhs, latex=None)`, `assert_true(name, cond, latex=None)`, `emit_latex(name, expr)`, `emit_table(name, data)`, `emit_scene_payload(data)`, `to_latex(expr)`, `safe_rng(seed)`. Epistemic rule: receipts are `computational_probe` (with explicit `backend_kind` and `exactness`), never `kernel_verified`, and never modify the workspace map.";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DocsArgs {
    #[serde(default)]
    profile_id: Option<String>,
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    symbol: Option<String>,
    #[serde(default = "default_limit")]
    limit: usize,
}

fn default_limit() -> usize {
    DEFAULT_DOCS_LIMIT
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProbeArgs {
    #[serde(default)]
    profile_id: Option<String>,
    purpose: SageProbePurpose,
    #[serde(default)]
    target_refs: Vec<String>,
    #[serde(default)]
    inquiry_id: Option<String>,
    code: String,
    #[serde(default = "default_expect_mode")]
    expect_mode: SageExpectMode,
    #[serde(default)]
    timeout_ms: Option<u64>,
    #[serde(default)]
    max_output_bytes: Option<usize>,
}

fn default_expect_mode() -> SageExpectMode {
    SageExpectMode::SymbolicExact
}

pub(super) fn docs_definition() -> Value {
    json!({
        "name": SAGE_DOCS,
        "description": DOCS_DESCRIPTION,
        "inputSchema": {
            "type": "object",
            "properties": {
                "profile_id": {
                    "type": "string",
                    "description": "Optional Sage/SymPy profile id; omit or pass `auto` to use the auto-discovered local runtime.",
                },
                "query": {
                    "type": "string",
                    "description": format!("Keyword query matched against loaded SageMath/SymPy symbol names and docstrings (at most {MAX_QUERY_CHARS} chars). Provide `query`, `symbol`, or both."),
                },
                "symbol": {
                    "type": "string",
                    "description": format!("Exact symbol or dotted attribute/module path to inspect in full (e.g. `PolynomialRing`, `Matrix.right_kernel`, `sage.combinat.combinat.binomial`; at most {MAX_SYMBOL_CHARS} chars)."),
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": MAX_DOCS_LIMIT,
                    "default": DEFAULT_DOCS_LIMIT,
                    "description": "Maximum number of matching documentation entries to return.",
                },
            },
            "additionalProperties": false,
        },
    })
}

pub(super) fn probe_definition() -> Value {
    json!({
        "name": SAGE_PROBE,
        "description": PROBE_DESCRIPTION,
        "inputSchema": {
            "type": "object",
            "properties": {
                "profile_id": {
                    "type": "string",
                    "description": "Optional Sage/SymPy profile id; omit or pass `auto` to use the auto-discovered local runtime.",
                },
                "purpose": {
                    "type": "string",
                    "enum": [
                        "verify_identity",
                        "find_counterexample",
                        "check_cross_domain_bridge",
                        "compute_scene_data"
                    ],
                    "description": "Why this mathematical probe is being run.",
                },
                "target_refs": {
                    "type": "array",
                    "items": { "type": "string" },
                    "maxItems": MAX_TARGET_REFS,
                    "description": "Optional Mathscape object/node ids or references that this probe checks.",
                },
                "inquiry_id": {
                    "type": "string",
                    "description": "Optional focused inquiry_id so the receipt is indexed in that inquiry's archive for long-term replay (auto-filled when an inquiry is focused).",
                },
                "code": {
                    "type": "string",
                    "description": format!("Pure-Python probe script (at most {MAX_CODE_BYTES} bytes). No Sage preparser syntax (`R.<x>`) and use `**` instead of `^`. Use `assert_eq`, `assert_true`, `emit_latex`, and `emit_table` so results render cleanly in KaTeX receipt cards."),
                },
                "expect_mode": {
                    "type": "string",
                    "enum": ["symbolic_exact", "numerical_sample"],
                    "default": "symbolic_exact",
                    "description": "Expected exactness tier. If floating-point values appear during `symbolic_exact`, exactness is honestly downgraded to `numeric_float` with a diagnostic.",
                },
                "timeout_ms": {
                    "type": "integer",
                    "minimum": MIN_TIMEOUT_MS,
                    "maximum": MAX_TIMEOUT_MS,
                    "default": DEFAULT_TIMEOUT_MS,
                    "description": "Hard wall-clock timeout in milliseconds.",
                },
                "max_output_bytes": {
                    "type": "integer",
                    "minimum": 256,
                    "maximum": MAX_OUTPUT_BYTES,
                    "default": DEFAULT_MAX_OUTPUT_BYTES,
                    "description": "Maximum stdout bytes captured in `stdout_excerpt`.",
                },
            },
            "required": ["purpose", "code"],
            "additionalProperties": false,
        },
    })
}

pub(super) fn docs(workspace: &McpWorkspace, arguments: Value) -> Result<Value, ToolError> {
    let args: DocsArgs = parse_args(arguments)?;
    let query = args
        .query
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let symbol = args
        .symbol
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if query.is_none() && symbol.is_none() {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            "at least one of `query` or `symbol` must be provided",
        ));
    }
    if let Some(q) = query
        && q.chars().count() > MAX_QUERY_CHARS
    {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            format!("query exceeds {MAX_QUERY_CHARS} characters"),
        ));
    }
    if let Some(s) = symbol
        && s.chars().count() > MAX_SYMBOL_CHARS
    {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            format!("symbol exceeds {MAX_SYMBOL_CHARS} characters"),
        ));
    }
    if args.limit == 0 || args.limit > MAX_DOCS_LIMIT {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            format!("limit must be between 1 and {MAX_DOCS_LIMIT}"),
        ));
    }

    let request = SageDocsRequest {
        profile_id: args.profile_id.clone(),
        query: query.map(str::to_owned),
        symbol: symbol.map(str::to_owned),
        limit: args.limit,
    };

    let mut resident = workspace.sage_resident().lock().map_err(|_| {
        ToolError::new(
            ToolErrorCode::Internal,
            "Sage resident worker lock poisoned",
        )
    })?;
    match resident.docs(&request) {
        Ok(result) => Ok(json!({
            "status": ToolStatus::Ok,
            "profile": result.profile,
            "entries": result.entries,
            "elapsed_ms": result.elapsed_ms,
        })),
        Err(error) => map_sage_error(args.profile_id.as_deref(), SAGE_DOCS, error),
    }
}

pub(super) fn probe(workspace: &McpWorkspace, arguments: Value) -> Result<Value, ToolError> {
    let args: ProbeArgs = parse_args(arguments)?;
    if args.target_refs.len() > MAX_TARGET_REFS {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            format!("target_refs exceeds maximum of {MAX_TARGET_REFS} entries"),
        ));
    }
    if let Some(ms) = args.timeout_ms
        && !(MIN_TIMEOUT_MS..=MAX_TIMEOUT_MS).contains(&ms)
    {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            format!("timeout_ms must be between {MIN_TIMEOUT_MS} and {MAX_TIMEOUT_MS}"),
        ));
    }
    if let Some(max_bytes) = args.max_output_bytes
        && !(256..=MAX_OUTPUT_BYTES).contains(&max_bytes)
    {
        return Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            format!("max_output_bytes must be between 256 and {MAX_OUTPUT_BYTES}"),
        ));
    }

    let inquiry_id = args
        .inquiry_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| workspace.focused_inquiry_id());
    let request = SageProbeRequest {
        profile_id: args.profile_id.clone(),
        purpose: args.purpose,
        target_refs: args.target_refs,
        inquiry_id,
        code: args.code,
        expect_mode: args.expect_mode,
        timeout_ms: args.timeout_ms,
        max_output_bytes: args.max_output_bytes,
    };
    let receipt_store = workspace.sage_receipt_store();

    let mut resident = workspace.sage_resident().lock().map_err(|_| {
        ToolError::new(
            ToolErrorCode::Internal,
            "Sage resident worker lock poisoned",
        )
    })?;
    match resident.probe(&request, Some(&receipt_store)) {
        Ok(receipt) => Ok(json!({
            "status": ToolStatus::Ok,
            "receipt": receipt,
        })),
        Err(error) => map_sage_error(args.profile_id.as_deref(), SAGE_PROBE, error),
    }
}

fn map_sage_error(
    profile_id: Option<&str>,
    capability_name: &str,
    error: SageError,
) -> Result<Value, ToolError> {
    match error {
        SageError::CapabilityUnavailable { reason } => Ok(json!({
            "status": ToolStatus::CapabilityUnavailable,
            "profile_id": profile_id.unwrap_or("auto"),
            "diagnostics": [diagnostic("sage_unavailable", reason.clone())],
            "details": {
                "capability": capability_name,
                "reason": reason,
            },
        })),
        SageError::ProfileNotFound {
            requested,
            available,
        } => Err(ToolError::new(
            ToolErrorCode::InvalidArg,
            format!("Sage profile `{requested}` was not found (available: {available})"),
        )),
        SageError::InvalidArg(message) => Err(ToolError::new(ToolErrorCode::InvalidArg, message)),
        SageError::Worker(message) => Err(ToolError::new(ToolErrorCode::Internal, message)),
        SageError::ReceiptIo { path, source } => Err(ToolError::new(
            ToolErrorCode::Internal,
            format!(
                "failed to persist Sage receipt at {}: {source}",
                path.display()
            ),
        )),
    }
}
