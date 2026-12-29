//! Startup & packaged-resource diagnostics (`mathscape.startup_diagnostics.v1`).
//!
//! Written to `<app_log_dir>/startup-diagnostics.json` on startup and exposed
//! via the `get_startup_diagnostics` Tauri command so packaged builds on macOS,
//! Windows, and Linux can be verified without source trees or dev env vars.

use std::{
    env, fs,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use mathscape_agent::{CapabilityProbe, SystemCommandRunner, probe_all};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::{
    DesktopState,
    runtime_env::{GuiPathReport, gui_path_report},
    sandbox_dialogue::{McpProgramSource, resolve_mcp_program_with_source},
    skill_pack::{
        SkillLocationSource, bundle_resource_dir, load_worknet_skill,
        locate_skills_root_with_source,
    },
};

pub const STARTUP_DIAGNOSTICS_SCHEMA: &str = "mathscape.startup_diagnostics.v1";
pub const STARTUP_DIAGNOSTICS_FILE: &str = "startup-diagnostics.json";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpCliDiagnostics {
    pub path: String,
    pub source: McpProgramSource,
    pub exists: bool,
    pub help_ok: bool,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillPackDiagnostics {
    pub ok: bool,
    pub source: Option<SkillLocationSource>,
    pub root: Option<String>,
    pub dir: Option<String>,
    pub name: Option<String>,
    pub version: Option<String>,
    pub tool_schema_version: Option<String>,
    pub sha256_short: Option<String>,
    pub files: usize,
    pub problem: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InkPadDiagnostics {
    pub ready: bool,
    pub embedded_files: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupDiagnostics {
    pub schema: &'static str,
    pub generated_at_ms: u64,
    pub app_version: &'static str,
    pub os: &'static str,
    pub arch: &'static str,
    pub build_mode: &'static str,
    pub executable_path: Option<String>,
    pub resource_dir: Option<String>,
    pub workspace_root: String,
    pub log_dir: Option<String>,
    pub diagnostics_log_path: Option<String>,
    pub gui_path: GuiPathReport,
    pub mcp_cli: McpCliDiagnostics,
    pub skill_pack: SkillPackDiagnostics,
    pub inkpad: InkPadDiagnostics,
    pub capabilities: Vec<CapabilityProbe>,
    pub bundle_ready: bool,
    pub issues: Vec<String>,
}

pub fn collect(workspace_root: &Path, log_dir: Option<&Path>) -> StartupDiagnostics {
    let generated_at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or_default();

    let executable_path = env::current_exe().ok().map(|p| p.display().to_string());
    let resource_dir = bundle_resource_dir().map(|p| p.display().to_string());
    let diagnostics_log_path =
        log_dir.map(|dir| dir.join(STARTUP_DIAGNOSTICS_FILE).display().to_string());

    let mcp_cli = probe_mcp_cli();
    let skill_pack = probe_skill_pack();
    let embedded_files = crate::ink_lan::embedded_asset_count();
    let inkpad = InkPadDiagnostics {
        ready: embedded_files > 0,
        embedded_files,
    };

    let runner = SystemCommandRunner::default()
        .with_timeout(Duration::from_secs(4))
        .with_path_override(crate::runtime_env::enriched_path_override());
    let capabilities = probe_all(&runner);

    let mut issues = Vec::new();
    if !mcp_cli.help_ok {
        issues.push(format!(
            "mathscape CLI 不可用（source={:?}, path={}）",
            mcp_cli.source, mcp_cli.path
        ));
    }
    if !skill_pack.ok {
        issues.push(
            skill_pack
                .problem
                .clone()
                .unwrap_or_else(|| "mathscape-worknet skill 不可用".to_owned()),
        );
    }
    if !inkpad.ready {
        issues.push("内嵌 InkPad 静态资源为空（构建前请运行 pad:build）".to_owned());
    }
    let bundle_ready = issues.is_empty();

    StartupDiagnostics {
        schema: STARTUP_DIAGNOSTICS_SCHEMA,
        generated_at_ms,
        app_version: env!("CARGO_PKG_VERSION"),
        os: env::consts::OS,
        arch: env::consts::ARCH,
        build_mode: if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        executable_path,
        resource_dir,
        workspace_root: workspace_root.display().to_string(),
        log_dir: log_dir.map(|dir| dir.display().to_string()),
        diagnostics_log_path,
        gui_path: gui_path_report(),
        mcp_cli,
        skill_pack,
        inkpad,
        capabilities,
        bundle_ready,
        issues,
    }
}

pub fn write_to_log_dir(diagnostics: &StartupDiagnostics, log_dir: Option<&Path>) {
    let Some(dir) = log_dir else {
        return;
    };
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let path = dir.join(STARTUP_DIAGNOSTICS_FILE);
    if let Ok(json) = serde_json::to_string_pretty(diagnostics) {
        let _ = fs::write(&path, format!("{json}\n"));
    }
    if !diagnostics.issues.is_empty() {
        eprintln!(
            "mathscape startup diagnostics issues ({}): {}",
            path.display(),
            diagnostics.issues.join("; ")
        );
    }
}

fn probe_mcp_cli() -> McpCliDiagnostics {
    let (path, source) = resolve_mcp_program_with_source();
    let exists = path.is_file();
    let (help_ok, detail) = run_mcp_help(&path);
    McpCliDiagnostics {
        path: path.display().to_string(),
        source,
        exists,
        help_ok,
        detail,
    }
}

fn run_mcp_help(program: &Path) -> (bool, Option<String>) {
    let mut command = Command::new(program);
    command
        .arg("--help")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => return (false, Some(format!("无法启动: {error}"))),
    };
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return (false, Some("执行 --help 超时".to_owned()));
            }
        }
    }
    match child.wait_with_output() {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if output.status.success() && stdout.contains("mcp") {
                (true, None)
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let msg = stderr.trim();
                (
                    false,
                    Some(if msg.is_empty() {
                        format!("exit={}，输出未包含 mcp 子命令", output.status)
                    } else {
                        msg.chars().take(200).collect()
                    }),
                )
            }
        }
        Err(error) => (false, Some(format!("读取输出失败: {error}"))),
    }
}

fn probe_skill_pack() -> SkillPackDiagnostics {
    match locate_skills_root_with_source() {
        Some((root, source)) => match load_worknet_skill(&root) {
            Ok(pack) => SkillPackDiagnostics {
                ok: true,
                source: Some(source),
                root: Some(pack.root.display().to_string()),
                dir: Some(pack.dir.display().to_string()),
                name: Some(pack.name.clone()),
                version: pack.version.clone(),
                tool_schema_version: pack.tool_schema_version.clone(),
                sha256_short: Some(pack.short_hash().to_owned()),
                files: pack.files,
                problem: None,
            },
            Err(problem) => SkillPackDiagnostics {
                ok: false,
                source: Some(source),
                root: Some(root.display().to_string()),
                dir: None,
                name: None,
                version: None,
                tool_schema_version: None,
                sha256_short: None,
                files: 0,
                problem: Some(problem),
            },
        },
        None => SkillPackDiagnostics {
            ok: false,
            source: None,
            root: None,
            dir: None,
            name: None,
            version: None,
            tool_schema_version: None,
            sha256_short: None,
            files: 0,
            problem: Some("未找到 mathscape-worknet skill 目录".to_owned()),
        },
    }
}

#[tauri::command]
pub async fn get_startup_diagnostics(
    app: AppHandle,
    state: State<'_, DesktopState>,
) -> Result<StartupDiagnostics, String> {
    let workspace_root = state.service().workspace_root().to_path_buf();
    let log_dir = app.path().app_log_dir().ok();
    tauri::async_runtime::spawn_blocking(move || {
        let diag = collect(&workspace_root, log_dir.as_deref());
        write_to_log_dir(&diag, log_dir.as_deref());
        diag
    })
    .await
    .map_err(|error| format!("诊断采集失败：{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_to_log_dir_persists_valid_schema_json() {
        let ws = tempfile::tempdir().unwrap();
        let logs = tempfile::tempdir().unwrap();
        let diag = collect(ws.path(), Some(logs.path()));
        write_to_log_dir(&diag, Some(logs.path()));

        let written = logs.path().join(STARTUP_DIAGNOSTICS_FILE);
        let parsed: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&written).unwrap()).unwrap();
        assert_eq!(parsed["schema"], STARTUP_DIAGNOSTICS_SCHEMA);
        assert_eq!(parsed["workspaceRoot"], ws.path().display().to_string());
        assert!(parsed["skillPack"]["ok"].as_bool().unwrap());
    }
}
