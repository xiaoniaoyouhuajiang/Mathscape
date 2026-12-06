//! Static pre-execution checks for `sage.probe` pure-Python code.
//!
//! Catches two classes of issues before touching the resident worker:
//! 1. **Sage REPL preparser syntax traps** (`R.<x> = ...`, `^` used as
//!    exponentiation instead of `**`), which either crash or silently compute
//!    bitwise XOR (e.g. `2^3 == 1`) in pure Python.
//! 2. **Sandbox guardrails** (size caps and disallowed system/network/file-IO
//!    imports or calls; reinforced inside `worker.py` with restricted builtins).

use serde::{Deserialize, Serialize};

pub const MAX_CODE_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    Error,
    Warning,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SageDiagnostic {
    pub code: String,
    pub severity: DiagnosticSeverity,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LintReport {
    pub diagnostics: Vec<SageDiagnostic>,
}

impl LintReport {
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|diag| diag.severity == DiagnosticSeverity::Error)
    }
}

/// Runs pure-Python syntax and sandbox pre-checks on `code`.
pub fn lint_probe_code(code: &str) -> LintReport {
    let mut diagnostics = Vec::new();
    let trimmed = code.trim();
    if trimmed.is_empty() {
        diagnostics.push(SageDiagnostic {
            code: "empty_code".to_owned(),
            severity: DiagnosticSeverity::Error,
            message: "probe code must not be empty".to_owned(),
            line: Some(1),
        });
        return LintReport { diagnostics };
    }
    if code.len() > MAX_CODE_BYTES {
        diagnostics.push(SageDiagnostic {
            code: "code_too_large".to_owned(),
            severity: DiagnosticSeverity::Error,
            message: format!(
                "probe code exceeds the {MAX_CODE_BYTES}-byte limit ({} bytes)",
                code.len()
            ),
            line: None,
        });
        return LintReport { diagnostics };
    }

    let allow_bitwise_xor = code.contains("allow-bitwise-xor");
    let stripped = strip_strings_and_comments(code);

    for (index, line) in stripped.lines().enumerate() {
        let line_no = index + 1;

        if has_preparser_generator_syntax(line) {
            diagnostics.push(SageDiagnostic {
                code: "preparser_syntax".to_owned(),
                severity: DiagnosticSeverity::Error,
                message: "Sage REPL preparser syntax `R.<x> = ...` is not valid pure Python. Use explicit constructors such as `R = PolynomialRing(QQ, names=('x',)); x = R.gen()`.".to_owned(),
                line: Some(line_no),
            });
        }

        if !allow_bitwise_xor && has_suspicious_caret(line) {
            diagnostics.push(SageDiagnostic {
                code: "caret_exponentiation_in_python".to_owned(),
                severity: DiagnosticSeverity::Error,
                message: "Operator `^` is bitwise XOR in pure Python (for example, `2^3 == 1`), not exponentiation. Use `**` for powers, or add `# allow-bitwise-xor` if bitwise XOR is genuinely intended.".to_owned(),
                line: Some(line_no),
            });
        }

        if let Some(reason) = detect_forbidden_construct(line) {
            diagnostics.push(SageDiagnostic {
                code: "sandbox_forbidden".to_owned(),
                severity: DiagnosticSeverity::Error,
                message: reason,
                line: Some(line_no),
            });
        }
    }

    LintReport { diagnostics }
}

/// Replaces string literals and `#` comments with spaces while preserving
/// newlines so line numbers stay accurate and false positives inside strings
/// (such as LaTeX `u^\top` or `2^3`) never trigger syntax lints.
fn strip_strings_and_comments(code: &str) -> String {
    let bytes = code.as_bytes();
    let mut out = String::with_capacity(code.len());
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        // Comment until end of line.
        if b == b'#' {
            while i < bytes.len() && bytes[i] != b'\n' {
                out.push(' ');
                i += 1;
            }
            continue;
        }
        // Single or triple quoted string literal.
        if b == b'\'' || b == b'"' {
            let quote = b;
            let triple = i + 2 < bytes.len() && bytes[i + 1] == quote && bytes[i + 2] == quote;
            if triple {
                out.push_str("   ");
                i += 3;
                while i < bytes.len() {
                    if bytes[i] == b'\n' {
                        out.push('\n');
                        i += 1;
                    } else if bytes[i] == b'\\' && i + 1 < bytes.len() {
                        out.push(' ');
                        if bytes[i + 1] == b'\n' {
                            out.push('\n');
                        } else {
                            out.push(' ');
                        }
                        i += 2;
                    } else if i + 2 < bytes.len()
                        && bytes[i] == quote
                        && bytes[i + 1] == quote
                        && bytes[i + 2] == quote
                    {
                        out.push_str("   ");
                        i += 3;
                        break;
                    } else {
                        out.push(' ');
                        i += 1;
                    }
                }
            } else {
                out.push(' ');
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\n' {
                        out.push('\n');
                        i += 1;
                        break;
                    } else if bytes[i] == b'\\' && i + 1 < bytes.len() {
                        out.push(' ');
                        if bytes[i + 1] == b'\n' {
                            out.push('\n');
                        } else {
                            out.push(' ');
                        }
                        i += 2;
                    } else if bytes[i] == quote {
                        out.push(' ');
                        i += 1;
                        break;
                    } else {
                        out.push(' ');
                        i += 1;
                    }
                }
            }
            continue;
        }

        // Preserve UTF-8 characters safely.
        let ch = code[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

/// Detects Sage preparser ring generator syntax like `R.<x> = ...` or `K.<a,b> = ...`.
fn has_preparser_generator_syntax(line: &str) -> bool {
    let bytes = line.as_bytes();
    for i in 0..bytes.len().saturating_sub(2) {
        if bytes[i] == b'.' && bytes[i + 1] == b'<' {
            let before_ok = i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            if !before_ok {
                continue;
            }
            if let Some(close_rel) = line[i + 2..].find('>') {
                let inner = line[i + 2..i + 2 + close_rel].trim();
                if !inner.is_empty()
                    && inner
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ',' || c == ' ')
                {
                    return true;
                }
            }
        }
    }
    false
}

/// Detects `^` (including `^=`) outside strings/comments.
fn has_suspicious_caret(line: &str) -> bool {
    line.contains('^')
}

const FORBIDDEN_MODULES: &[&str] = &[
    "subprocess",
    "socket",
    "urllib",
    "http",
    "requests",
    "httpx",
    "aiohttp",
    "ctypes",
    "cffi",
    "shutil",
    "pathlib",
    "os",
    "sys",
    "pty",
    "signal",
    "multiprocessing",
    "threading",
    "webbrowser",
    "ftplib",
    "smtplib",
    "ssl",
    "importlib",
    "builtins",
];

fn detect_forbidden_construct(line: &str) -> Option<String> {
    let tokens = split_code_tokens(line);
    for (idx, token) in tokens.iter().enumerate() {
        if *token == "import" {
            // `import a, b` or `from x import y`
            if let Some(prev) = idx.checked_sub(1).and_then(|p| tokens.get(p))
                && *prev == "from"
            {
                continue;
            }
            for target in tokens.iter().skip(idx + 1) {
                if *target == "as" {
                    break;
                }
                let root = target.split('.').next().unwrap_or("");
                if FORBIDDEN_MODULES.contains(&root) {
                    return Some(format!(
                        "importing `{root}` is disallowed inside the read-only Sage probe sandbox"
                    ));
                }
            }
        } else if *token == "from"
            && let Some(target) = tokens.get(idx + 1)
        {
            let root = target.split('.').next().unwrap_or("");
            if FORBIDDEN_MODULES.contains(&root) {
                return Some(format!(
                    "importing from `{root}` is disallowed inside the read-only Sage probe sandbox"
                ));
            }
        }
    }

    for call in [
        "__import__",
        "open",
        "exec",
        "eval",
        "compile",
        "breakpoint",
        "input",
    ] {
        if contains_identifier_call(line, call) {
            return Some(format!(
                "calling `{call}(...)` is disallowed inside the read-only Sage probe sandbox"
            ));
        }
    }

    // Prevent dunder escapes like `().__class__.__base__.__subclasses__()`.
    for dunder in [
        "__subclasses__",
        "__globals__",
        "__builtins__",
        "__loader__",
    ] {
        if line.contains(dunder) {
            return Some(format!(
                "accessing `{dunder}` is disallowed inside the Sage probe sandbox"
            ));
        }
    }

    None
}

fn split_code_tokens(line: &str) -> Vec<&str> {
    line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
        .filter(|tok| !tok.is_empty())
        .collect()
}

fn contains_identifier_call(line: &str, name: &str) -> bool {
    let bytes = line.as_bytes();
    let needle = name.as_bytes();
    let mut start = 0;
    while let Some(pos) = line[start..].find(name) {
        let abs = start + pos;
        let before_ok = abs == 0
            || !(bytes[abs - 1].is_ascii_alphanumeric()
                || bytes[abs - 1] == b'_'
                || bytes[abs - 1] == b'.');
        let after = abs + needle.len();
        if before_ok {
            let rest = line[after..].trim_start();
            if rest.starts_with('(') {
                return true;
            }
        }
        start = after;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_clean_pure_python_with_latex_caret_in_string() {
        let code = r#"
alpha = var('alpha')
v = Matrix(QQ, [[QQ(1)/QQ(3)], [QQ(2)/QQ(3)], [QQ(2)/QQ(3)]])
assert_eq("unit", (v.T * v)[0, 0], QQ(1), latex=r"v^\top v = 1")
# Comment mentioning 2^3 and R.<x> is fine.
emit_latex("norm_sq", (v.T * v)[0, 0])
"#;
        let report = lint_probe_code(code);
        assert!(
            !report.has_errors(),
            "unexpected diagnostics: {:?}",
            report.diagnostics
        );
    }

    #[test]
    fn rejects_preparser_ring_syntax_and_caret() {
        let code = "R.<x> = QQ[]\np = x^2 + 1\n";
        let report = lint_probe_code(code);
        assert!(report.has_errors());
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.code == "preparser_syntax")
        );
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.code == "caret_exponentiation_in_python")
        );
    }

    #[test]
    fn allows_caret_when_explicitly_annotated() {
        let code = "# allow-bitwise-xor\nassert_eq('xor', 5 ^ 3, 6)\n";
        let report = lint_probe_code(code);
        assert!(!report.has_errors());
    }

    #[test]
    fn rejects_forbidden_imports_and_calls() {
        for bad in [
            "import subprocess\n",
            "from os import system\n",
            "import urllib.request\n",
            "open('/etc/passwd')\n",
            "__import__('os')\n",
            "x = ().__class__.__subclasses__()\n",
        ] {
            let report = lint_probe_code(bad);
            assert!(
                report
                    .diagnostics
                    .iter()
                    .any(|d| d.code == "sandbox_forbidden"),
                "expected sandbox_forbidden for {bad:?}, got {:?}",
                report.diagnostics
            );
        }
    }
}
