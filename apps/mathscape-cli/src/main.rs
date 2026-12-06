//! `mathscape` command-line entry point.
//!
//! Subcommands:
//! - `mathscape mcp --workspace <path> [--round <token>] [--round-file <path>]`: MCP server on
//!   stdio. The default catalog is read-only and has a round-bound staging
//!   exception.
//! - `mathscape mathlib-baseline recheck --workspace <path>`: re-check every
//!   mathlib name on the map against the local Lean profile's mathlib source.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use mathscape_mcp::tools::TOOL_NAMES;
use mathscape_mcp::{McpServer, McpWorkspace};

/// Help text. The tool list comes from [`TOOL_NAMES`] so it cannot drift.
fn usage() -> String {
    format!(
        "用法：\n  mathscape mcp --workspace <path> [--round <token>] [--round-file <path>]\n  mathscape mathlib-baseline recheck --workspace <path>\n\n子命令：\n  mcp    以 stdio 运行 Mathscape MCP 服务（{} 个工具：{}）\n  mathlib-baseline recheck    在本地 Lean profile 的 mathlib 源码里重新核对地图上的 mathlib 名称",
        TOOL_NAMES.len(),
        TOOL_NAMES.join("、")
    )
}

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Help,
    Mcp {
        workspace: PathBuf,
        round: Option<String>,
        round_file: Option<PathBuf>,
    },
    MathlibRecheck {
        workspace: PathBuf,
    },
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Command, String> {
    match args.next().as_deref() {
        None | Some("-h" | "--help" | "help") => Ok(Command::Help),
        Some("mcp") => {
            let mut workspace = None;
            let mut round = None;
            let mut round_file = None;
            while let Some(arg) = args.next() {
                let (flag, inline) = match arg.split_once('=') {
                    Some((flag, value)) => (flag.to_owned(), Some(value.to_owned())),
                    None => (arg, None),
                };
                let mut value = |name: &str| {
                    inline
                        .clone()
                        .or_else(|| args.next())
                        .ok_or_else(|| format!("{name} 需要一个值"))
                };
                match flag.as_str() {
                    "--workspace" => {
                        let path = value("--workspace")?;
                        if path.is_empty() {
                            return Err("--workspace 需要一个非空路径".to_owned());
                        }
                        workspace = Some(PathBuf::from(path));
                    }
                    "--round" => round = Some(value("--round")?),
                    "--round-file" => {
                        let path = value("--round-file")?;
                        if path.is_empty() {
                            return Err("--round-file 需要一个非空路径".to_owned());
                        }
                        round_file = Some(PathBuf::from(path));
                    }
                    "-h" | "--help" => return Ok(Command::Help),
                    other => return Err(format!("未知参数：{other}")),
                }
            }
            let workspace = workspace.ok_or("缺少 --workspace <path>")?;
            Ok(Command::Mcp {
                workspace,
                round,
                round_file,
            })
        }
        Some("mathlib-baseline") => {
            match args.next().as_deref() {
                Some("recheck") => {}
                Some("-h" | "--help") | None => return Ok(Command::Help),
                Some(other) => return Err(format!("未知子命令：mathlib-baseline {other}")),
            }
            let mut workspace = None;
            while let Some(arg) = args.next() {
                let path = match arg.split_once('=') {
                    Some(("--workspace", value)) => value.to_owned(),
                    None if arg == "--workspace" => args.next().ok_or("--workspace 需要一个值")?,
                    _ if arg == "-h" || arg == "--help" => return Ok(Command::Help),
                    _ => return Err(format!("未知参数：{arg}")),
                };
                if path.is_empty() {
                    return Err("--workspace 需要一个非空路径".to_owned());
                }
                workspace = Some(PathBuf::from(path));
            }
            let workspace = workspace.ok_or("缺少 --workspace <path>")?;
            Ok(Command::MathlibRecheck { workspace })
        }
        Some(other) => Err(format!("未知子命令：{other}")),
    }
}

fn main() -> ExitCode {
    let command = match parse_args(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("{message}\n\n{}", usage());
            return ExitCode::from(2);
        }
    };
    match command {
        Command::Help => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        Command::Mcp {
            workspace,
            round,
            round_file,
        } => run_mcp(workspace, round, round_file),
        Command::MathlibRecheck { workspace } => run_mathlib_recheck(workspace),
    }
}

fn run_mathlib_recheck(workspace: PathBuf) -> ExitCode {
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let time = match mathscape_domain::Timestamp::parse(format!(
        "unix:{}.{}",
        elapsed.as_secs(),
        elapsed.subsec_nanos()
    )) {
        Ok(time) => time,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    match mathscape_mcp::mathlib_baseline::recheck_mathlib_baselines(&workspace, time) {
        Ok(report) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&report).unwrap_or_default()
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("核对失败：{error}");
            ExitCode::FAILURE
        }
    }
}

fn run_mcp(workspace: PathBuf, round: Option<String>, round_file: Option<PathBuf>) -> ExitCode {
    let workspace = match McpWorkspace::open(&workspace) {
        Ok(opened) => opened.with_round(round).with_round_file(round_file),
        Err(error) => {
            eprintln!("{error}（{}）", workspace.display());
            return ExitCode::FAILURE;
        }
    };
    // stdout carries protocol messages only; diagnostics go to stderr.
    let stdin = io::stdin().lock();
    let stdout = io::stdout().lock();
    match McpServer::new(workspace).serve(stdin, stdout) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = writeln!(io::stderr(), "MCP 服务异常退出：{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Command, String> {
        parse_args(args.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn parses_mcp_with_workspace_and_round() {
        assert_eq!(
            parse(&["mcp", "--workspace", "/tmp/ws", "--round", "r1"]),
            Ok(Command::Mcp {
                workspace: PathBuf::from("/tmp/ws"),
                round: Some("r1".into()),
                round_file: None,
            })
        );
        assert_eq!(
            parse(&[
                "mcp",
                "--workspace",
                "/tmp/ws",
                "--round-file",
                "/tmp/s/current_round"
            ]),
            Ok(Command::Mcp {
                workspace: PathBuf::from("/tmp/ws"),
                round: None,
                round_file: Some(PathBuf::from("/tmp/s/current_round")),
            })
        );
        assert_eq!(
            parse(&["mcp", "--workspace=/tmp/ws"]),
            Ok(Command::Mcp {
                workspace: PathBuf::from("/tmp/ws"),
                round: None,
                round_file: None,
            })
        );
    }

    #[test]
    fn rejects_missing_workspace_and_unknown_flags() {
        assert!(parse(&["mcp"]).is_err());
        assert!(parse(&["mcp", "--workspace"]).is_err());
        assert!(parse(&["mcp", "--workspace", "/tmp/ws", "--bogus"]).is_err());
        assert!(parse(&["bogus"]).is_err());
        assert_eq!(
            parse(&["mathlib-baseline", "recheck", "--workspace", "/tmp/ws"]),
            Ok(Command::MathlibRecheck {
                workspace: PathBuf::from("/tmp/ws")
            })
        );
        assert!(parse(&["mathlib-baseline", "recheck"]).is_err());
        assert!(parse(&["mathlib-baseline", "bogus"]).is_err());
        assert_eq!(parse(&[]), Ok(Command::Help));
    }

    #[test]
    fn help_lists_every_mcp_tool() {
        let text = usage();
        assert!(
            text.contains(&format!("{} 个工具", TOOL_NAMES.len())),
            "{text}"
        );
        for name in TOOL_NAMES {
            assert!(text.contains(name), "help is missing {name}: {text}");
        }
    }

    #[test]
    fn rejects_empty_workspace_path() {
        for args in [&["mcp", "--workspace="][..], &["mcp", "--workspace", ""]] {
            let message = parse(args).unwrap_err();
            assert!(
                message.contains("非空"),
                "expected a non-empty path error for {args:?}, got {message}"
            );
        }
    }
}
