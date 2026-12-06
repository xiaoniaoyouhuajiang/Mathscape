//! Managed SageMath / SymPy profile discovery, smoke verification, and
//! deterministic fingerprinting.

use std::{
    env, fs,
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

use mathscape_resident::{ProcessSpec, ReadLineError, ResidentChild};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::SageError;

/// Explicit `sage` executable path (invoked as `<sage> -python`).
pub const SAGE_BINARY_ENV: &str = "MATHSCAPE_SAGE_BINARY";
/// Explicit Python executable path with SageMath or SymPy installed.
pub const SAGE_PYTHON_ENV: &str = "MATHSCAPE_SAGE_PYTHON";
/// Workspace-local managed profile configuration relative path.
pub const WORKSPACE_PROFILE_REL: &str = ".mathscape/sage/profiles/profile.json";

const SMOKE_TIMEOUT: Duration = Duration::from_secs(20);
const SMOKE_MARKER: &str = "MATHSCAPE_SAGE_SMOKE ";

const SMOKE_SCRIPT: &str = r#"
import io, json, sys
_out = sys.stdout
sys.stdout = io.StringIO()
result = {"ok": False}
try:
    from sage.all import factor, QQ, ZZ, PolynomialRing, Matrix, version
    f = str(factor(2024))
    R = PolynomialRing(QQ, names=("x",))
    x = R.gen()
    det = int(Matrix(ZZ, [[1, 2], [3, 4]]).det())
    if "23" in f and (x**2 - 1).factor() is not None and det == -2:
        result = {"ok": True, "backend_kind": "sagemath", "version": str(version())}
    else:
        result = {"ok": False, "reason": "sagemath smoke assertion failed"}
except Exception as sage_err:
    try:
        import sympy
        f = sympy.factorint(2024)
        det = int(sympy.Matrix([[1, 2], [3, 4]]).det())
        if f == {2: 3, 11: 1, 23: 1} and det == -2:
            result = {
                "ok": True,
                "backend_kind": "sympy_fallback",
                "version": f"SymPy {sympy.__version__}",
            }
        else:
            result = {"ok": False, "reason": "sympy smoke assertion failed"}
    except Exception as sympy_err:
        result = {"ok": False, "reason": f"sage: {sage_err}; sympy: {sympy_err}"}
_out.write("MATHSCAPE_SAGE_SMOKE " + json.dumps(result) + "\n")
_out.flush()
"#;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SageBackendKind {
    #[serde(rename = "sagemath")]
    SageMath,
    #[serde(rename = "sympy_fallback")]
    SympyFallback,
}

impl SageBackendKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SageMath => "sagemath",
            Self::SympyFallback => "sympy_fallback",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SageProfileSource {
    Environment,
    WorkspaceConfig,
    MacosApp,
    Path,
    CondaEnv,
    PythonFallback,
    Custom,
}

#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct SageLaunchSpec {
    pub program: PathBuf,
    pub prefix_args: Vec<String>,
}

impl SageLaunchSpec {
    pub fn sage_binary(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            prefix_args: vec!["-python".to_owned()],
        }
    }

    pub fn python_binary(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            prefix_args: Vec::new(),
        }
    }

    pub(crate) fn to_process_spec(&self, script: &str) -> ProcessSpec {
        let mut spec = ProcessSpec::new(&self.program);
        for arg in &self.prefix_args {
            spec = spec.arg(arg);
        }
        spec = spec.arg("-u").arg("-c").arg(script);
        spec = spec.env("PYTHONUNBUFFERED", "1");
        spec
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SageProfile {
    pub id: String,
    pub backend_kind: SageBackendKind,
    pub version: String,
    pub fingerprint: String,
    pub launch: SageLaunchSpec,
    pub source: SageProfileSource,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SageProfileSummary {
    pub id: String,
    pub backend_kind: SageBackendKind,
    pub version: String,
    pub fingerprint: String,
}

impl SageProfile {
    pub fn summary(&self) -> SageProfileSummary {
        SageProfileSummary {
            id: self.id.clone(),
            backend_kind: self.backend_kind,
            version: self.version.clone(),
            fingerprint: self.fingerprint.clone(),
        }
    }

    /// Probes an explicit Python executable (useful for tests and explicit bindings).
    pub fn probe_python(
        program: impl Into<PathBuf>,
        id_override: Option<String>,
    ) -> Result<Self, SageError> {
        let launch = SageLaunchSpec::python_binary(program);
        probe_candidate(&launch, SageProfileSource::Custom, id_override.as_deref())
    }

    /// Probes an explicit `sage` binary (invoked with `-python`).
    pub fn probe_sage(
        program: impl Into<PathBuf>,
        id_override: Option<String>,
    ) -> Result<Self, SageError> {
        let launch = SageLaunchSpec::sage_binary(program);
        probe_candidate(&launch, SageProfileSource::Custom, id_override.as_deref())
    }

    /// Constructs a synthetic profile without running the default smoke test
    /// (used in unit tests with custom fake worker scripts).
    pub fn custom_unchecked(
        id: impl Into<String>,
        backend_kind: SageBackendKind,
        version: impl Into<String>,
        launch: SageLaunchSpec,
    ) -> Self {
        let id = id.into();
        let version = version.into();
        let fingerprint = compute_fingerprint(backend_kind, &version, &launch);
        Self {
            id,
            backend_kind,
            version,
            fingerprint,
            launch,
            source: SageProfileSource::Custom,
        }
    }
}

#[derive(Debug, Deserialize)]
struct WorkspaceProfileFile {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    binary: Option<PathBuf>,
    #[serde(default)]
    python: Option<PathBuf>,
}

#[derive(Debug, Deserialize)]
struct SmokeOutcome {
    ok: bool,
    #[serde(default)]
    backend_kind: Option<SageBackendKind>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

/// Discovers and smoke-tests the best local SageMath (or SymPy fallback) profile.
///
/// Discovery priority:
/// 1. `MATHSCAPE_SAGE_PYTHON` / `MATHSCAPE_SAGE_BINARY`
/// 2. `<workspace>/.mathscape/sage/profiles/profile.json`
/// 3. macOS `/Applications/SageMath-*.app/.../local/bin/sage` (`-python`)
/// 4. `sage` on `PATH`
/// 5. Common conda Sage environments (`sagemath-env`, `sage_env`, `sage`, `sagemath`)
/// 6. Fallback `python3` with `sympy`
pub fn discover_profile(
    workspace_root: Option<&Path>,
    requested_profile_id: Option<&str>,
) -> Result<SageProfile, SageError> {
    let requested = requested_profile_id
        .map(str::trim)
        .filter(|id| !id.is_empty() && *id != "auto");

    let candidates = collect_candidates(workspace_root);
    let mut failure_reasons = Vec::new();
    let mut discovered_ids = Vec::new();

    for (launch, source, id_override) in candidates {
        match probe_candidate(&launch, source, id_override.as_deref()) {
            Ok(profile) => {
                if let Some(req) = requested {
                    if profile.id == req {
                        return Ok(profile);
                    }
                    discovered_ids.push(profile.id);
                } else {
                    return Ok(profile);
                }
            }
            Err(err) => {
                failure_reasons.push(format!("{} ({err})", launch.program.display()));
            }
        }
    }

    if let Some(req) = requested
        && !discovered_ids.is_empty()
    {
        return Err(SageError::ProfileNotFound {
            requested: req.to_owned(),
            available: discovered_ids.join(", "),
        });
    }

    let summary = if failure_reasons.is_empty() {
        "no SageMath binary or SymPy-enabled Python executable was found; install SageMath or set MATHSCAPE_SAGE_BINARY / MATHSCAPE_SAGE_PYTHON".to_owned()
    } else {
        let shown: Vec<_> = failure_reasons.into_iter().take(4).collect();
        format!(
            "checked candidates failed smoke verification: {}",
            shown.join("; ")
        )
    };

    Err(SageError::CapabilityUnavailable { reason: summary })
}

fn collect_candidates(
    workspace_root: Option<&Path>,
) -> Vec<(SageLaunchSpec, SageProfileSource, Option<String>)> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::<(PathBuf, Vec<String>)>::new();
    let mut push = |launch: SageLaunchSpec, source: SageProfileSource, id: Option<String>| {
        if !launch.program.is_file() {
            return;
        }
        let key = (launch.program.clone(), launch.prefix_args.clone());
        if seen.insert(key) {
            out.push((launch, source, id));
        }
    };

    // 1. Explicit environment overrides.
    if let Some(py) = env::var_os(SAGE_PYTHON_ENV).filter(|v| !v.is_empty()) {
        push(
            SageLaunchSpec::python_binary(PathBuf::from(py)),
            SageProfileSource::Environment,
            None,
        );
    }
    if let Some(bin) = env::var_os(SAGE_BINARY_ENV).filter(|v| !v.is_empty()) {
        let path = PathBuf::from(bin);
        let is_python = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("python"));
        let launch = if is_python {
            SageLaunchSpec::python_binary(path)
        } else {
            SageLaunchSpec::sage_binary(path)
        };
        push(launch, SageProfileSource::Environment, None);
    }

    // 2. Workspace-local managed profile config.
    if let Some(root) = workspace_root {
        let cfg_path = root.join(WORKSPACE_PROFILE_REL);
        if let Ok(text) = fs::read_to_string(&cfg_path)
            && let Ok(cfg) = serde_json::from_str::<WorkspaceProfileFile>(&text)
        {
            if let Some(py) = cfg.python {
                push(
                    SageLaunchSpec::python_binary(py),
                    SageProfileSource::WorkspaceConfig,
                    cfg.id.clone(),
                );
            }
            if let Some(bin) = cfg.binary {
                push(
                    SageLaunchSpec::sage_binary(bin),
                    SageProfileSource::WorkspaceConfig,
                    cfg.id,
                );
            }
        }
    }

    // 3. macOS `/Applications/SageMath-*.app` (sorted descending so newest wins).
    for app_sage in discover_macos_sagemath_apps() {
        push(
            SageLaunchSpec::sage_binary(app_sage),
            SageProfileSource::MacosApp,
            None,
        );
    }

    // 4. `sage` on PATH.
    if let Some(path_sage) = find_on_path("sage") {
        push(
            SageLaunchSpec::sage_binary(path_sage),
            SageProfileSource::Path,
            None,
        );
    }
    for common in ["/usr/local/bin/sage", "/opt/homebrew/bin/sage"] {
        push(
            SageLaunchSpec::sage_binary(common),
            SageProfileSource::Path,
            None,
        );
    }

    // 5. Common conda environments.
    for (launch, id) in discover_conda_candidates() {
        push(launch, SageProfileSource::CondaEnv, id);
    }

    // 6. Lightweight Python fallback (SymPy).
    if let Some(path_py) = find_on_path("python3") {
        push(
            SageLaunchSpec::python_binary(path_py),
            SageProfileSource::PythonFallback,
            None,
        );
    }
    for common_py in [
        "/opt/homebrew/bin/python3",
        "/usr/local/bin/python3",
        "/usr/bin/python3",
    ] {
        push(
            SageLaunchSpec::python_binary(common_py),
            SageProfileSource::PythonFallback,
            None,
        );
    }

    out
}

fn discover_macos_sagemath_apps() -> Vec<PathBuf> {
    let apps_dir = Path::new("/Applications");
    let Ok(entries) = fs::read_dir(apps_dir) else {
        return Vec::new();
    };
    let mut app_dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("SageMath") && name.ends_with(".app"))
        })
        .collect();
    // Reverse lexicographical sort prefers higher versions (e.g. SageMath-10-10 over SageMath-10-4).
    app_dirs.sort_by(|a, b| b.cmp(a));
    app_dirs
        .into_iter()
        .map(|app| app.join("Contents/Frameworks/Sage.framework/Versions/Current/local/bin/sage"))
        .filter(|p| p.is_file())
        .collect()
}

fn discover_conda_candidates() -> Vec<(SageLaunchSpec, Option<String>)> {
    let mut bases = Vec::new();
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        for sub in [
            "miniforge3",
            "miniconda3",
            "anaconda3",
            "mambaforge",
            "opt/miniconda3",
        ] {
            bases.push(home.join(sub));
        }
    }
    bases.push(PathBuf::from("/opt/homebrew/Caskroom/miniforge/base"));
    bases.push(PathBuf::from("/opt/conda"));

    let mut out = Vec::new();
    for base in bases {
        for env_name in ["sagemath-env", "sage_env", "sage", "sagemath"] {
            let env_bin = base.join("envs").join(env_name).join("bin");
            let sage_bin = env_bin.join("sage");
            if sage_bin.is_file() {
                out.push((SageLaunchSpec::sage_binary(sage_bin), None));
            }
            let py_bin = env_bin.join("python");
            if py_bin.is_file() {
                out.push((SageLaunchSpec::python_binary(py_bin), None));
            }
        }
    }
    out
}

fn find_on_path(binary: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn probe_candidate(
    launch: &SageLaunchSpec,
    source: SageProfileSource,
    id_override: Option<&str>,
) -> Result<SageProfile, SageError> {
    if !launch.program.is_file() {
        return Err(SageError::CapabilityUnavailable {
            reason: format!("executable does not exist: {}", launch.program.display()),
        });
    }

    let spec = launch.to_process_spec(SMOKE_SCRIPT);
    let mut child =
        ResidentChild::spawn(&spec).map_err(|err| SageError::CapabilityUnavailable {
            reason: format!("failed to spawn {}: {err}", launch.program.display()),
        })?;

    let deadline = std::time::Instant::now() + SMOKE_TIMEOUT;
    let outcome = loop {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            child.kill();
            return Err(SageError::CapabilityUnavailable {
                reason: "smoke check timed out".to_owned(),
            });
        }
        match child.read_line(remaining) {
            Ok(line) => {
                if let Some(json_part) = line.strip_prefix(SMOKE_MARKER) {
                    let parsed: SmokeOutcome = serde_json::from_str(json_part).map_err(|err| {
                        SageError::CapabilityUnavailable {
                            reason: format!("malformed smoke JSON: {err}"),
                        }
                    })?;
                    break parsed;
                }
            }
            Err(ReadLineError::Closed) => {
                let stderr = child.stderr_tail();
                return Err(SageError::CapabilityUnavailable {
                    reason: if stderr.is_empty() {
                        "process exited before completing smoke check".to_owned()
                    } else {
                        format!("process exited during smoke check: {stderr}")
                    },
                });
            }
            Err(ReadLineError::Timeout) => {
                child.kill();
                return Err(SageError::CapabilityUnavailable {
                    reason: "smoke check timed out".to_owned(),
                });
            }
            Err(ReadLineError::Io(err)) => {
                child.kill();
                return Err(SageError::CapabilityUnavailable {
                    reason: format!("smoke read error: {err}"),
                });
            }
        }
    };

    child.shutdown(None, Duration::from_millis(500));

    if !outcome.ok {
        return Err(SageError::CapabilityUnavailable {
            reason: outcome
                .reason
                .unwrap_or_else(|| "smoke test returned ok=false".to_owned()),
        });
    }

    let backend_kind = outcome
        .backend_kind
        .ok_or_else(|| SageError::CapabilityUnavailable {
            reason: "smoke test omitted backend_kind".to_owned(),
        })?;
    let version = outcome
        .version
        .unwrap_or_else(|| backend_kind.as_str().to_owned());

    let id = id_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| derive_profile_id(backend_kind, &version));
    let fingerprint = compute_fingerprint(backend_kind, &version, launch);

    Ok(SageProfile {
        id,
        backend_kind,
        version,
        fingerprint,
        launch: launch.clone(),
        source,
    })
}

fn derive_profile_id(backend_kind: SageBackendKind, version: &str) -> String {
    // Extract a concise version token like `10.10` or `1.13.3` if present.
    let ver_token = version
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.'))
        .find(|tok| tok.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .unwrap_or("local");
    match backend_kind {
        SageBackendKind::SageMath => format!("sage-{ver_token}-local"),
        SageBackendKind::SympyFallback => format!("sympy-{ver_token}-fallback"),
    }
}

fn compute_fingerprint(
    backend_kind: SageBackendKind,
    version: &str,
    launch: &SageLaunchSpec,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"mathscape-sage-profile-v0\n");
    hasher.update(backend_kind.as_str().as_bytes());
    hasher.update(b"\n");
    hasher.update(version.as_bytes());
    hasher.update(b"\n");
    let canonical = fs::canonicalize(&launch.program).unwrap_or_else(|_| launch.program.clone());
    hasher.update(canonical.to_string_lossy().as_bytes());
    hasher.update(b"\n");
    for arg in &launch.prefix_args {
        hasher.update(arg.as_bytes());
        hasher.update(b"\0");
    }
    if let Ok(meta) = fs::metadata(&canonical) {
        hasher.update(meta.len().to_le_bytes());
        if let Ok(modified) = meta.modified()
            && let Ok(dur) = modified.duration_since(UNIX_EPOCH)
        {
            hasher.update(dur.as_secs().to_le_bytes());
        }
    }
    let hex: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("sha256:{hex}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_clean_profile_ids() {
        assert_eq!(
            derive_profile_id(
                SageBackendKind::SageMath,
                "SageMath version 10.10, Release Date: 2026-09-28"
            ),
            "sage-10.10-local"
        );
        assert_eq!(
            derive_profile_id(SageBackendKind::SympyFallback, "SymPy 1.13.3"),
            "sympy-1.13.3-fallback"
        );
    }
}
