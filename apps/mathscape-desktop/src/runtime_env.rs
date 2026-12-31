//! Desktop GUI startup environment enrichment (`PATH`) for packaged launches.
//!
//! When macOS launches a `.app` bundle from Finder / LaunchServices, `PATH` is
//! typically `/usr/bin:/bin:/usr/sbin:/sbin`, hiding user-installed CLIs such
//! as `codex`, `opencode`, `sage`, `lean`, and `marker_single`. Similarly on
//! Windows, GUI launches can miss per-user CLI directories if installed in a
//! separate session.
//!
//! Because this workspace enforces `#![forbid(unsafe_code)]` (making
//! `std::env::set_var` unavailable in Rust 2024), we compute the merged `PATH`
//! once at startup, keep it in a process-wide [`OnceLock`], and pass it
//! explicitly when resolving programs and spawning child processes (`Command::env`
//! / `HarnessContext::env` / `SystemCommandRunner`). Every existing `PATH` entry
//! stays first so explicit user or test overrides always take precedence.

use std::{
    collections::HashSet,
    env,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    sync::OnceLock,
};

use serde::Serialize;

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuiPathReport {
    pub enriched: bool,
    pub added_entries: Vec<String>,
    pub effective_entry_count: usize,
}

struct EffectivePathState {
    path: OsString,
    report: GuiPathReport,
}

static GUI_PATH_STATE: OnceLock<EffectivePathState> = OnceLock::new();

pub fn gui_path_report() -> GuiPathReport {
    GUI_PATH_STATE
        .get()
        .map(|state| state.report.clone())
        .unwrap_or_else(|| {
            let count = env::var_os("PATH")
                .map(|value| env::split_paths(&value).count())
                .unwrap_or(0);
            GuiPathReport {
                enriched: false,
                added_entries: Vec::new(),
                effective_entry_count: count,
            }
        })
}

/// Computes and caches the enriched GUI `PATH` once during desktop startup.
pub fn init_gui_path() -> GuiPathReport {
    let state = GUI_PATH_STATE.get_or_init(|| {
        let current = env::var_os("PATH").unwrap_or_default();
        let extras = platform_extra_path_candidates(&current);
        let (merged, report) = merge_path_entries(&current, &extras);
        EffectivePathState {
            path: merged,
            report,
        }
    });
    state.report.clone()
}

/// Effective `PATH` for desktop child-process resolution (enriched when
/// [`init_gui_path`] discovered additional directories, otherwise the inherited
/// process `PATH`).
pub fn effective_path() -> OsString {
    GUI_PATH_STATE
        .get()
        .map(|state| state.path.clone())
        .unwrap_or_else(|| env::var_os("PATH").unwrap_or_default())
}

/// Returns `Some(merged_path)` only when [`init_gui_path`] actually added one
/// or more directories beyond the inherited process `PATH`.
pub fn enriched_path_override() -> Option<OsString> {
    GUI_PATH_STATE
        .get()
        .filter(|state| state.report.enriched)
        .map(|state| state.path.clone())
}

/// UTF-8 form of [`enriched_path_override`] for string-valued harness env maps.
pub fn enriched_path_string() -> Option<String> {
    enriched_path_override().and_then(|value| value.into_string().ok())
}

/// Resolves a bare executable name (such as `codex` or `opencode`) against
/// [`effective_path`]. Explicit paths containing directory separators are
/// returned unchanged.
pub fn resolve_program(program: &Path) -> PathBuf {
    resolve_program_in_path(program, &effective_path())
}

fn resolve_program_in_path(program: &Path, path_var: &OsStr) -> PathBuf {
    if program.is_file() || program.components().count() > 1 {
        return program.to_path_buf();
    }
    #[cfg(windows)]
    let exts: &[&str] = if program.extension().is_some() {
        &[""]
    } else {
        &[".exe", ".cmd", ".bat"]
    };
    #[cfg(not(windows))]
    let exts: &[&str] = &[""];

    for dir in env::split_paths(path_var) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        for ext in exts {
            let mut name = program.as_os_str().to_os_string();
            name.push(ext);
            let candidate = dir.join(name);
            if is_executable_file(&candidate) {
                return candidate;
            }
        }
    }
    program.to_path_buf()
}

fn is_executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|meta| meta.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn merge_path_entries(current: &OsStr, extras: &[PathBuf]) -> (OsString, GuiPathReport) {
    let mut entries: Vec<PathBuf> = env::split_paths(current)
        .filter(|dir| !dir.as_os_str().is_empty())
        .collect();
    let mut seen: HashSet<PathBuf> = entries.iter().cloned().collect();
    let mut added_entries = Vec::new();

    for candidate in extras {
        if candidate.as_os_str().is_empty() || !candidate.is_dir() {
            continue;
        }
        if seen.insert(candidate.clone()) {
            added_entries.push(candidate.display().to_string());
            entries.push(candidate.clone());
        }
    }

    let enriched = !added_entries.is_empty();
    let effective_entry_count = entries.len();
    let merged = env::join_paths(&entries).unwrap_or_else(|_| current.to_os_string());
    (
        merged,
        GuiPathReport {
            enriched,
            added_entries,
            effective_entry_count,
        },
    )
}

#[cfg(target_os = "macos")]
fn platform_extra_path_candidates(current: &std::ffi::OsStr) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    let has_common_user_bin = env::split_paths(current).any(|p| {
        p == Path::new("/opt/homebrew/bin")
            || p == Path::new("/usr/local/bin")
            || p.to_string_lossy().contains(".cargo/bin")
    });
    if !has_common_user_bin {
        candidates.extend(probe_macos_login_shell_path());
    }
    for static_dir in ["/opt/homebrew/bin", "/opt/homebrew/sbin", "/usr/local/bin"] {
        candidates.push(PathBuf::from(static_dir));
    }
    if let Some(home) = env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        for rel in [
            ".local/bin",
            ".cargo/bin",
            ".elan/bin",
            ".opencode/bin",
            ".npm-global/bin",
            ".volta/bin",
            ".asdf/shims",
            ".mise/shims",
        ] {
            candidates.push(home.join(rel));
        }
        // Pick newest nvm node bin directory if installed.
        let nvm_versions = home.join(".nvm/versions/node");
        if let Ok(read_dir) = std::fs::read_dir(&nvm_versions) {
            let mut bins: Vec<PathBuf> = read_dir
                .flatten()
                .map(|entry| entry.path().join("bin"))
                .filter(|path| path.is_dir())
                .collect();
            bins.sort();
            if let Some(newest) = bins.pop() {
                candidates.push(newest);
            }
        }
    }
    // Discover macOS SageMath.app bundle CLI directory if present.
    if let Ok(apps) = std::fs::read_dir("/Applications") {
        let mut sage_bins: Vec<PathBuf> = apps
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("SageMath") && n.ends_with(".app"))
            })
            .map(|app| app.join("Contents/Frameworks/Sage.framework/Versions/Current/local/bin"))
            .filter(|bin| bin.is_dir())
            .collect();
        sage_bins.sort();
        if let Some(newest) = sage_bins.pop() {
            candidates.push(newest);
        }
    }
    candidates
}

#[cfg(target_os = "macos")]
fn probe_macos_login_shell_path() -> Vec<PathBuf> {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let shell = env::var("SHELL")
        .ok()
        .filter(|s| s.starts_with('/') && Path::new(s).is_file())
        .unwrap_or_else(|| "/bin/zsh".to_owned());

    let Ok(mut child) = Command::new(&shell)
        .args(["-lc", "printf %s \"$PATH\""])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };

    let deadline = Instant::now() + Duration::from_millis(1500);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Vec::new();
            }
        }
    }
    let Ok(output) = child.wait_with_output() else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let raw = String::from_utf8_lossy(&output.stdout);
    env::split_paths(raw.trim()).collect()
}

#[cfg(windows)]
fn platform_extra_path_candidates(_current: &std::ffi::OsStr) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(local) = env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        candidates.push(
            local
                .join("Programs")
                .join("OpenAI")
                .join("Codex")
                .join("bin"),
        );
        candidates.push(local.join("Programs").join("OpenCode"));
    }
    if let Some(roaming) = env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        candidates.push(roaming.join("npm"));
    }
    if let Some(profile) = env::var_os("USERPROFILE")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        candidates.push(profile.join(".cargo").join("bin"));
        candidates.push(profile.join(".elan").join("bin"));
        candidates.push(profile.join(".local").join("bin"));
    }
    candidates
}

#[cfg(not(any(target_os = "macos", windows)))]
fn platform_extra_path_candidates(_current: &std::ffi::OsStr) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(home) = env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        for rel in [
            ".local/bin",
            ".cargo/bin",
            ".elan/bin",
            ".opencode/bin",
            ".npm-global/bin",
        ] {
            candidates.push(home.join(rel));
        }
    }
    candidates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_preserves_existing_order_and_appends_unique_existing_dirs() {
        let dir_a = tempfile::tempdir().unwrap();
        let dir_b = tempfile::tempdir().unwrap();
        let missing = dir_a.path().join("does-not-exist");

        let current = env::join_paths([dir_a.path()]).unwrap();
        let (merged, report) = merge_path_entries(
            &current,
            &[
                dir_a.path().to_path_buf(),
                missing,
                dir_b.path().to_path_buf(),
            ],
        );
        let list: Vec<PathBuf> = env::split_paths(&merged).collect();
        assert_eq!(
            list,
            vec![dir_a.path().to_path_buf(), dir_b.path().to_path_buf()]
        );
        assert!(report.enriched);
        assert_eq!(
            report.added_entries,
            vec![dir_b.path().display().to_string()]
        );
        assert_eq!(report.effective_entry_count, 2);
    }

    #[test]
    fn merge_reports_not_enriched_when_no_new_dirs_exist() {
        let dir_a = tempfile::tempdir().unwrap();
        let current = env::join_paths([dir_a.path()]).unwrap();
        let (_, report) = merge_path_entries(&current, &[dir_a.path().to_path_buf()]);
        assert!(!report.enriched);
        assert!(report.added_entries.is_empty());
        assert_eq!(report.effective_entry_count, 1);
    }

    #[test]
    fn resolve_program_in_path_finds_binary_in_extra_dir_and_preserves_explicit_paths() {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(windows)]
        let bin_name = "demo-cli.cmd";
        #[cfg(not(windows))]
        let bin_name = "demo-cli";
        let bin_path = dir.path().join(bin_name);
        std::fs::write(&bin_path, "#!/bin/sh\necho ok\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&bin_path).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&bin_path, perms).unwrap();
        }

        let path_var = env::join_paths([dir.path()]).unwrap();
        assert_eq!(
            resolve_program_in_path(Path::new("demo-cli"), &path_var),
            bin_path
        );
        let explicit = PathBuf::from("/explicit/custom/codex");
        assert_eq!(resolve_program_in_path(&explicit, &path_var), explicit);
    }
}
