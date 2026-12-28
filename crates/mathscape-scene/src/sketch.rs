//! Controlled sandboxed interactive sketch explainers (`sketch.propose` / `sketch.get`).
//!
//! Bridges open-domain engineering structures, data flows, and multi-representation
//! spatial isomorphisms (e.g. neural bipartite graph <-> matrix columns <-> residual
//! stream) into Mathscape's declarative mathematical scenes (`scene.propose`) without
//! violating the host WebView security boundary or epistemic guarantees.
//!
//! Pure domain module: zero UI, zero SQLite.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use mathscape_tool_sage::{SAGE_RECEIPT_ID_PREFIX, SageProbeStatus, SageReceiptStore};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{SageReceiptProvenance, SceneDiagnostic, SceneDiagnosticSeverity, SceneError};

pub const SKETCH_ARTIFACT_SCHEMA: &str = "math_sketch_artifact v0";
pub const SKETCH_ID_PREFIX: &str = "mathscape:sketch/";
pub const DEFAULT_SKETCHES_REL_DIR: &str = ".mathscape/sketch";

/// Hard byte cap on self-contained sketch HTML (Proposal 1 SP-D6: 48 KiB).
pub const MAX_SKETCH_HTML_BYTES: usize = 48 * 1024;
pub const LARGE_SKETCH_WARN_BYTES: usize = 36 * 1024;
pub const MAX_SKETCH_TITLE_CHARS: usize = 160;
pub const MAX_SKETCH_SUMMARY_CHARS: usize = 400;
pub const MAX_SKETCH_CAVEATS: usize = 8;
pub const MAX_SKETCH_ILLUSTRATES: usize = 16;
pub const MAX_SKETCH_LIBS: usize = 4;

/// Allowlisted local sandbox libraries injectable by the host without network access.
/// Plan A ships offline KaTeX by default and keeps `libs` extensible for future local packs.
pub const ALLOWED_SKETCH_LIBS: [&str; 1] = ["katex"];

fn default_sketch_libs() -> Vec<String> {
    vec!["katex".to_owned()]
}

/// Epistemic status of a sandboxed sketch explainer.
/// Strictly locked to `illustration` — never `numeric_check`, `proof`, or `verified`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SketchEpistemicStatus {
    #[default]
    Illustration,
}

impl SketchEpistemicStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Illustration => "illustration",
        }
    }
}

/// Validated sketch specification submitted through `sketch.propose`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SketchSpec {
    pub title: String,
    pub summary: String,
    pub html: String,
    #[serde(default)]
    pub epistemic_status: SketchEpistemicStatus,
    #[serde(default)]
    pub caveats: Vec<String>,
    #[serde(default)]
    pub illustrates: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inquiry_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sage_receipt_ref: Option<String>,
    #[serde(default = "default_sketch_libs")]
    pub libs: Vec<String>,
}

/// Immutable persisted sketch artifact stored under `.mathscape/sketch/<sha256>.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoredMathSketch {
    pub schema_version: String,
    pub sketch_id: String,
    pub spec: SketchSpec,
    #[serde(default)]
    pub diagnostics: Vec<SceneDiagnostic>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sage_receipt_provenance: Option<SageReceiptProvenance>,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SketchValidationOutcome {
    pub spec: Option<SketchSpec>,
    pub diagnostics: Vec<SceneDiagnostic>,
    pub sage_receipt_provenance: Option<SageReceiptProvenance>,
}

impl SketchValidationOutcome {
    pub fn has_errors(&self) -> bool {
        self.spec.is_none()
            || self
                .diagnostics
                .iter()
                .any(|d| d.severity == SceneDiagnosticSeverity::Error)
    }
}

fn err(code: &str, message: impl Into<String>, path: Option<&str>) -> SceneDiagnostic {
    SceneDiagnostic {
        code: code.to_owned(),
        severity: SceneDiagnosticSeverity::Error,
        message: message.into(),
        path: path.map(str::to_owned),
    }
}

fn warn(code: &str, message: impl Into<String>, path: Option<&str>) -> SceneDiagnostic {
    SceneDiagnostic {
        code: code.to_owned(),
        severity: SceneDiagnosticSeverity::Warning,
        message: message.into(),
        path: path.map(str::to_owned),
    }
}

/// Parses raw JSON into [`SketchSpec`] and runs full epistemic, security,
/// structural, and optional `SageProbeReceipt` validation.
pub fn parse_and_validate_sketch(
    raw: Value,
    receipt_store: Option<&SageReceiptStore>,
) -> SketchValidationOutcome {
    // Intercept any non-`illustration` epistemic_status early with a dedicated diagnostic.
    if let Some(status_val) = raw.get("epistemic_status")
        && !status_val.is_null()
    {
        let ok = status_val
            .as_str()
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("illustration"));
        if !ok {
            return SketchValidationOutcome {
                spec: None,
                diagnostics: vec![err(
                    "sketch_epistemic_status_must_be_illustration",
                    "sketch epistemic_status is strictly fixed to `illustration` (never `numeric_check`, `proof`, or `verified`)",
                    Some("epistemic_status"),
                )],
                sage_receipt_provenance: None,
            };
        }
    }

    let spec: SketchSpec = match serde_json::from_value(raw) {
        Ok(spec) => spec,
        Err(parse_err) => {
            return SketchValidationOutcome {
                spec: None,
                diagnostics: vec![err(
                    "schema_invalid",
                    format!("sketch payload does not match math_sketch v0: {parse_err}"),
                    None,
                )],
                sage_receipt_provenance: None,
            };
        }
    };

    validate_sketch(&spec, receipt_store)
}

/// Validates a parsed [`SketchSpec`].
pub fn validate_sketch(
    spec: &SketchSpec,
    receipt_store: Option<&SageReceiptStore>,
) -> SketchValidationOutcome {
    let mut diagnostics = Vec::new();

    // 1. Metadata bounds
    let title = spec.title.trim();
    if title.is_empty() {
        diagnostics.push(err(
            "empty_title",
            "sketch title must not be blank",
            Some("title"),
        ));
    } else if title.chars().count() > MAX_SKETCH_TITLE_CHARS {
        diagnostics.push(err(
            "title_too_long",
            format!("sketch title exceeds {MAX_SKETCH_TITLE_CHARS} characters"),
            Some("title"),
        ));
    }

    let summary = spec.summary.trim();
    if summary.is_empty() {
        diagnostics.push(err(
            "empty_summary",
            "sketch summary must not be blank (state in 1-2 sentences what the visual bridges)",
            Some("summary"),
        ));
    } else if summary.chars().count() > MAX_SKETCH_SUMMARY_CHARS {
        diagnostics.push(err(
            "summary_too_long",
            format!("sketch summary exceeds {MAX_SKETCH_SUMMARY_CHARS} characters"),
            Some("summary"),
        ));
    }

    if spec.caveats.is_empty() {
        diagnostics.push(err(
            "missing_caveats",
            "caveats must contain at least one explicit epistemic caveat describing what this illustration simplifies or does not prove",
            Some("caveats"),
        ));
    } else if spec.caveats.len() > MAX_SKETCH_CAVEATS {
        diagnostics.push(err(
            "too_many_caveats",
            format!("caveats supports at most {MAX_SKETCH_CAVEATS} entries"),
            Some("caveats"),
        ));
    }
    for (idx, caveat) in spec.caveats.iter().enumerate() {
        if caveat.trim().is_empty() {
            diagnostics.push(err(
                "empty_caveat",
                "caveat entry must not be blank",
                Some(&format!("caveats[{idx}]")),
            ));
        }
    }

    if spec.illustrates.len() > MAX_SKETCH_ILLUSTRATES {
        diagnostics.push(err(
            "too_many_illustrates",
            format!("illustrates supports at most {MAX_SKETCH_ILLUSTRATES} references"),
            Some("illustrates"),
        ));
    }

    if let Some(inq) = spec.inquiry_id.as_deref()
        && inq.trim().is_empty()
    {
        diagnostics.push(err(
            "empty_inquiry_id",
            "inquiry_id must not be blank when provided",
            Some("inquiry_id"),
        ));
    }

    // 2. Allowlisted local libraries
    if spec.libs.len() > MAX_SKETCH_LIBS {
        diagnostics.push(err(
            "too_many_libs",
            format!("libs supports at most {MAX_SKETCH_LIBS} entries"),
            Some("libs"),
        ));
    }
    let mut normalized_libs = Vec::new();
    for (idx, lib) in spec.libs.iter().enumerate() {
        let name = lib.trim().to_ascii_lowercase();
        if !ALLOWED_SKETCH_LIBS.contains(&name.as_str()) {
            diagnostics.push(err(
                "unsupported_sketch_lib",
                format!(
                    "library `{lib}` is not supported; allowed local sandbox libraries are: {}",
                    ALLOWED_SKETCH_LIBS.join(", ")
                ),
                Some(&format!("libs[{idx}]")),
            ));
        } else if !normalized_libs.contains(&name) {
            normalized_libs.push(name);
        }
    }

    // 3. Optional SageProbeReceipt binding verification
    let mut sage_receipt_provenance = None;
    if let Some(ref_id) = spec.sage_receipt_ref.as_deref() {
        let trimmed = ref_id.trim();
        let valid_format = trimmed
            .strip_prefix(SAGE_RECEIPT_ID_PREFIX)
            .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()));
        if !valid_format {
            diagnostics.push(err(
                "invalid_sage_receipt_ref",
                format!(
                    "sage_receipt_ref `{ref_id}` must have format `{SAGE_RECEIPT_ID_PREFIX}<64-hex>`"
                ),
                Some("sage_receipt_ref"),
            ));
        } else if let Some(store) = receipt_store {
            match store.load(trimmed) {
                Ok(receipt) => {
                    if receipt.status != SageProbeStatus::Ok {
                        diagnostics.push(err(
                            "sage_receipt_not_ok",
                            format!(
                                "referenced Sage receipt `{trimmed}` has status `{:?}`; only `ok` receipts may be linked",
                                receipt.status
                            ),
                            Some("sage_receipt_ref"),
                        ));
                    } else {
                        sage_receipt_provenance = Some(SageReceiptProvenance {
                            receipt_id: receipt.receipt_id,
                            backend_kind: receipt.profile.backend_kind,
                            exactness: receipt.exactness,
                            version: receipt.profile.version,
                            elapsed_ms: receipt.elapsed_ms,
                        });
                    }
                }
                Err(_) => {
                    diagnostics.push(err(
                        "sage_receipt_not_found",
                        format!(
                            "referenced Sage receipt `{trimmed}` was not found in this workspace; run `sage.probe` first or omit `sage_receipt_ref`"
                        ),
                        Some("sage_receipt_ref"),
                    ));
                }
            }
        }
    }

    // 4. HTML size, static security red lines, and structural sanity checks
    validate_sketch_html(&spec.html, &mut diagnostics);

    let has_errors = diagnostics
        .iter()
        .any(|d| d.severity == SceneDiagnosticSeverity::Error);

    let normalized_spec = if has_errors {
        None
    } else {
        let mut clean = spec.clone();
        clean.title = title.to_owned();
        clean.summary = summary.to_owned();
        clean.inquiry_id = clean
            .inquiry_id
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        clean.sage_receipt_ref = clean
            .sage_receipt_ref
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        clean.libs = normalized_libs;
        Some(clean)
    };

    SketchValidationOutcome {
        spec: normalized_spec,
        diagnostics,
        sage_receipt_provenance,
    }
}

/// Allowed standard XML namespace URIs inside inline SVG / MathML elements.
const ALLOWED_XMLNS_URIS: [&str; 3] = [
    "http://www.w3.org/2000/svg",
    "http://www.w3.org/1999/xlink",
    "http://www.w3.org/1998/math/mathml",
];

fn line_number_at(source: &str, byte_offset: usize) -> usize {
    let clamped = byte_offset.min(source.len());
    source[..clamped].bytes().filter(|&b| b == b'\n').count() + 1
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

fn validate_sketch_html(html: &str, diagnostics: &mut Vec<SceneDiagnostic>) {
    if html.trim().is_empty() {
        diagnostics.push(err(
            "sketch_html_empty",
            "sketch html must not be blank",
            Some("html"),
        ));
        return;
    }

    let bytes_len = html.len();
    if bytes_len > MAX_SKETCH_HTML_BYTES {
        diagnostics.push(err(
            "sketch_html_too_large",
            format!(
                "sketch html exceeds the {MAX_SKETCH_HTML_BYTES}-byte (48 KiB) cap ({bytes_len} bytes); lean on the injected Sketch Kit styles instead of duplicating CSS"
            ),
            Some("html"),
        ));
        return;
    }

    if bytes_len > LARGE_SKETCH_WARN_BYTES {
        diagnostics.push(warn(
            "sketch_html_large",
            format!(
                "sketch html is {bytes_len} bytes (> {LARGE_SKETCH_WARN_BYTES}); consider using Sketch Kit utility classes (.ms-card, .ms-grid-2, .ms-controls) to keep sketches compact"
            ),
            Some("html"),
        ));
    }

    let lower = html.to_ascii_lowercase();

    // 4a. Forbidden tags & external script/link tags
    check_tags(&lower, html, diagnostics);

    // 4b. External URLs and CSS @import
    check_external_urls(&lower, html, diagnostics);

    // 4c. Forbidden network & host-escape APIs
    check_forbidden_apis(html, diagnostics);

    // 4d. Lightweight tag balance & JS syntax sanity inside <script> blocks
    check_structural_balance(&lower, html, diagnostics);
}

fn check_tags(lower: &str, orig: &str, diagnostics: &mut Vec<SceneDiagnostic>) {
    let bytes = lower.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        // Skip HTML comments <!-- ... -->
        if lower[i..].starts_with("<!--") {
            if let Some(end) = lower[i + 4..].find("-->") {
                i = i + 4 + end + 3;
                continue;
            } else {
                break;
            }
        }
        // Check opening tags (ignore closing tags `</` and declarations `<!`)
        let start = i;
        let next = i + 1;
        if next >= len || !bytes[next].is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        let mut name_end = next;
        while name_end < len
            && (bytes[name_end].is_ascii_alphanumeric()
                || bytes[name_end] == b'-'
                || bytes[name_end] == b':')
        {
            name_end += 1;
        }
        let tag_name = &lower[next..name_end];

        // Find end of opening tag `>` (respecting quoted attribute values)
        let mut tag_end = name_end;
        let mut quote: Option<u8> = None;
        while tag_end < len {
            let b = bytes[tag_end];
            if let Some(q) = quote {
                if b == q {
                    quote = None;
                }
            } else if b == b'"' || b == b'\'' {
                quote = Some(b);
            } else if b == b'>' {
                break;
            }
            tag_end += 1;
        }
        let attrs = &lower[name_end..tag_end.min(len)];
        let line = line_number_at(orig, start);

        if tag_name == "link" {
            diagnostics.push(err(
                "sketch_external_link_forbidden",
                format!(
                    "line {line}: `<link>` tags are forbidden in sandboxed sketches (theme tokens and KaTeX are injected by the host)"
                ),
                Some("html"),
            ));
        } else if matches!(
            tag_name,
            "iframe"
                | "object"
                | "embed"
                | "applet"
                | "base"
                | "meta"
                | "portal"
                | "frame"
                | "frameset"
        ) {
            diagnostics.push(err(
                "sketch_forbidden_tag",
                format!("line {line}: `<{tag_name}>` is forbidden inside sandboxed sketches"),
                Some("html"),
            ));
        } else if tag_name == "script" && has_attr_name(attrs, "src") {
            diagnostics.push(err(
                "sketch_external_script_forbidden",
                format!(
                    "line {line}: `<script src=...>` is forbidden; write inline self-contained JS only"
                ),
                Some("html"),
            ));
        }

        // If entering `<script>`, skip ahead to `</script>` so JS comparisons like `a < b`
        // are not misparsed as HTML tags.
        if tag_name == "script" && tag_end < len {
            if let Some(close_rel) = lower[tag_end + 1..].find("</script") {
                i = tag_end + 1 + close_rel + 8;
                continue;
            } else {
                break;
            }
        }
        i = (tag_end + 1).min(len);
    }
}

fn has_attr_name(attrs_lower: &str, attr: &str) -> bool {
    let bytes = attrs_lower.as_bytes();
    let needle = attr.as_bytes();
    let mut i = 0;
    while i + needle.len() < bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let left_ok = i == 0 || bytes[i - 1].is_ascii_whitespace() || bytes[i - 1] == b'/';
            if left_ok {
                let mut j = i + needle.len();
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'=' {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

fn check_external_urls(lower: &str, orig: &str, diagnostics: &mut Vec<SceneDiagnostic>) {
    // 1. Block CSS `@import`
    if let Some(abs) = lower.find("@import") {
        let line = line_number_at(orig, abs);
        diagnostics.push(err(
            "sketch_external_url_forbidden",
            format!("line {line}: CSS `@import` is forbidden in offline sandboxed sketches"),
            Some("html"),
        ));
    }

    // 2. Block network / host URI schemes except standard SVG/MathML xmlns URIs.
    const SCHEMES: [&str; 8] = [
        "https://", "http://", "ws://", "wss://", "ftp://", "file://", "tauri://", "asset://",
    ];
    for scheme in SCHEMES {
        let mut from = 0;
        while let Some(rel) = lower[from..].find(scheme) {
            let abs = from + rel;
            let rest = &lower[abs..];
            let is_allowed_xmlns = ALLOWED_XMLNS_URIS.iter().any(|allowed| {
                if !rest.starts_with(allowed) {
                    return false;
                }
                // Next byte after the namespace URI must close the quote or attribute.
                let after = rest.as_bytes().get(allowed.len()).copied();
                let end_ok = matches!(
                    after,
                    Some(b'"' | b'\'' | b'>' | b' ' | b'\t' | b'\n' | b'\r') | None
                );
                if !end_ok {
                    return false;
                }
                // Preceded closely by `xmlns` attribute (`xmlns="http://..."` or `xmlns:xlink="http://..."`).
                let prefix_start = abs.saturating_sub(24);
                lower[prefix_start..abs].contains("xmlns")
            });
            if !is_allowed_xmlns {
                let line = line_number_at(orig, abs);
                diagnostics.push(err(
                    "sketch_external_url_forbidden",
                    format!(
                        "line {line}: external or local URI scheme `{scheme}` is forbidden in zero-network sandboxed sketches"
                    ),
                    Some("html"),
                ));
                return;
            }
            from = abs + scheme.len();
        }
    }

    // 3. Block protocol-relative resource references (`src="//..."`, `href="//..."`, `url(//...)`).
    const PROTO_REL: [&str; 7] = [
        "src=\"//",
        "src='//",
        "href=\"//",
        "href='//",
        "url(//",
        "url(\"//",
        "url('//",
    ];
    for pat in PROTO_REL {
        if let Some(pos) = lower.find(pat) {
            let line = line_number_at(orig, pos);
            diagnostics.push(err(
                "sketch_external_url_forbidden",
                format!(
                    "line {line}: protocol-relative external URL (`{pat}...`) is forbidden in offline sandboxed sketches"
                ),
                Some("html"),
            ));
            return;
        }
    }
}

fn check_forbidden_apis(orig: &str, diagnostics: &mut Vec<SceneDiagnostic>) {
    // Network APIs (word-boundary matched; `fetch` requires `(` after optional whitespace).
    if let Some(pos) = find_call_pattern(orig, "fetch") {
        let line = line_number_at(orig, pos);
        diagnostics.push(err(
            "sketch_network_api_forbidden",
            format!("line {line}: `fetch(...)` is forbidden in offline sandboxed sketches"),
            Some("html"),
        ));
    }
    for ident in ["XMLHttpRequest", "WebSocket", "EventSource", "sendBeacon"] {
        if let Some(pos) = find_identifier(orig, ident) {
            let line = line_number_at(orig, pos);
            diagnostics.push(err(
                "sketch_network_api_forbidden",
                format!(
                    "line {line}: network API `{ident}` is forbidden in offline sandboxed sketches"
                ),
                Some("html"),
            ));
            break;
        }
    }

    // Host escape / privileged / cross-frame / persistent storage APIs.
    for ident in [
        "__TAURI__",
        "__TAURI_INTERNALS__",
        "__TAURI_IPC__",
        "frameElement",
        "localStorage",
        "sessionStorage",
        "indexedDB",
    ] {
        if let Some(pos) = find_identifier(orig, ident) {
            let line = line_number_at(orig, pos);
            diagnostics.push(err(
                "sketch_host_escape_forbidden",
                format!(
                    "line {line}: host/storage API `{ident}` is forbidden inside sandboxed sketches"
                ),
                Some("html"),
            ));
            return;
        }
    }

    for (lhs, rhs) in [
        ("window", "parent"),
        ("window", "top"),
        ("window", "opener"),
        ("self", "parent"),
        ("self", "top"),
        ("globalThis", "parent"),
        ("globalThis", "top"),
        ("parent", "postMessage"),
        ("top", "postMessage"),
        ("opener", "postMessage"),
        ("parent", "location"),
        ("top", "location"),
        ("document", "domain"),
        ("document", "cookie"),
        ("window", "open"),
    ] {
        if let Some(pos) = find_member_access(orig, lhs, rhs) {
            let line = line_number_at(orig, pos);
            diagnostics.push(err(
                "sketch_host_escape_forbidden",
                format!(
                    "line {line}: `{lhs}.{rhs}` is forbidden inside sandboxed sketches (auto-resize and KaTeX are handled automatically by the host Sketch Kit)"
                ),
                Some("html"),
            ));
            return;
        }
    }
}

fn find_identifier(haystack: &str, ident: &str) -> Option<usize> {
    let bytes = haystack.as_bytes();
    let mut from = 0;
    while let Some(rel) = haystack[from..].find(ident) {
        let abs = from + rel;
        let end = abs + ident.len();
        let left_ok = abs == 0 || !is_ident_byte(bytes[abs - 1]);
        let right_ok = end == bytes.len() || !is_ident_byte(bytes[end]);
        if left_ok && right_ok {
            return Some(abs);
        }
        from = abs + 1;
    }
    None
}

fn find_call_pattern(haystack: &str, name: &str) -> Option<usize> {
    let bytes = haystack.as_bytes();
    let mut from = 0;
    while let Some(rel) = haystack[from..].find(name) {
        let abs = from + rel;
        let end = abs + name.len();
        let left_ok = abs == 0 || !is_ident_byte(bytes[abs - 1]);
        if left_ok {
            let mut j = end;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'(' {
                return Some(abs);
            }
        }
        from = abs + 1;
    }
    None
}

fn find_member_access(haystack: &str, lhs: &str, rhs: &str) -> Option<usize> {
    let bytes = haystack.as_bytes();
    let mut from = 0;
    while let Some(rel) = haystack[from..].find(lhs) {
        let abs = from + rel;
        let end = abs + lhs.len();
        let left_ok = abs == 0 || (!is_ident_byte(bytes[abs - 1]) && bytes[abs - 1] != b'.');
        if left_ok {
            let mut j = end;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'.' {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if haystack[j..].starts_with(rhs) {
                    let rhs_end = j + rhs.len();
                    let right_ok = rhs_end == bytes.len() || !is_ident_byte(bytes[rhs_end]);
                    if right_ok {
                        return Some(abs);
                    }
                }
            }
        }
        from = abs + 1;
    }
    None
}

fn check_structural_balance(lower: &str, orig: &str, diagnostics: &mut Vec<SceneDiagnostic>) {
    // 1. Check <script>...</script> balance and lightweight JS lexical sanity inside each block.
    let mut pos = 0;
    let bytes = lower.as_bytes();
    let len = bytes.len();
    while pos < len {
        let Some(rel_open) = lower[pos..].find("<script") else {
            // Check for stray </script>
            if let Some(rel_close) = lower[pos..].find("</script") {
                let line = line_number_at(orig, pos + rel_close);
                diagnostics.push(err(
                    "sketch_unbalanced_script_tag",
                    format!(
                        "line {line}: unexpected closing `</script>` without matching `<script>`"
                    ),
                    Some("html"),
                ));
            }
            break;
        };
        let open_start = pos + rel_open;
        let after_name = open_start + 7;
        let is_tag = after_name < len
            && (bytes[after_name].is_ascii_whitespace()
                || bytes[after_name] == b'>'
                || bytes[after_name] == b'/');
        if !is_tag {
            pos = after_name;
            continue;
        }
        let Some(gt_rel) = lower[after_name..].find('>') else {
            let line = line_number_at(orig, open_start);
            diagnostics.push(err(
                "sketch_unbalanced_script_tag",
                format!("line {line}: unclosed `<script` opening tag"),
                Some("html"),
            ));
            return;
        };
        let body_start = after_name + gt_rel + 1;
        let Some(close_rel) = lower[body_start..].find("</script") else {
            let line = line_number_at(orig, open_start);
            diagnostics.push(err(
                "sketch_unbalanced_script_tag",
                format!("line {line}: `<script>` is missing a matching `</script>` closing tag"),
                Some("html"),
            ));
            return;
        };
        let body_end = body_start + close_rel;
        check_js_lexical_sanity(&orig[body_start..body_end], orig, body_start, diagnostics);
        let close_gt = lower[body_end..]
            .find('>')
            .map(|r| body_end + r + 1)
            .unwrap_or(len);
        pos = close_gt;
    }

    // 2. Check <style>...</style> balance.
    let style_opens = count_opening_tags(lower, "style", false);
    let style_closes = count_closing_tags(lower, "style");
    if style_opens != style_closes {
        diagnostics.push(err(
            "sketch_unbalanced_style_tag",
            format!("unbalanced `<style>` tags: {style_opens} opening vs {style_closes} closing"),
            Some("html"),
        ));
    }

    // 3. Check <svg>...</svg> balance (excluding self-closing `<svg .../>`).
    // Scan outside `<script>` blocks so JS template strings building SVG don't confuse counts.
    let without_scripts = strip_script_bodies(lower);
    let svg_opens = count_opening_tags(&without_scripts, "svg", true);
    let svg_closes = count_closing_tags(&without_scripts, "svg");
    if svg_opens != svg_closes {
        diagnostics.push(err(
            "sketch_unbalanced_svg_tag",
            format!("unbalanced `<svg>` tags: {svg_opens} opening vs {svg_closes} closing"),
            Some("html"),
        ));
    }
}

fn strip_script_bodies(lower: &str) -> String {
    let mut out = String::with_capacity(lower.len());
    let mut pos = 0;
    while pos < lower.len() {
        if let Some(rel) = lower[pos..].find("<script") {
            let start = pos + rel;
            out.push_str(&lower[pos..start]);
            if let Some(close_rel) = lower[start..].find("</script>") {
                pos = start + close_rel + "</script>".len();
            } else {
                break;
            }
        } else {
            out.push_str(&lower[pos..]);
            break;
        }
    }
    out
}

fn count_opening_tags(lower: &str, tag: &str, ignore_self_closing: bool) -> usize {
    let needle = format!("<{tag}");
    let bytes = lower.as_bytes();
    let mut count = 0;
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find(&needle) {
        let start = pos + rel;
        let after = start + needle.len();
        if after < bytes.len()
            && (bytes[after].is_ascii_whitespace() || bytes[after] == b'>' || bytes[after] == b'/')
            && let Some(gt_rel) = lower[after..].find('>')
        {
            let gt = after + gt_rel;
            let self_closing = ignore_self_closing && lower[after..gt].trim_end().ends_with('/');
            if !self_closing {
                count += 1;
            }
            pos = gt + 1;
            continue;
        }
        pos = after;
    }
    count
}

fn count_closing_tags(lower: &str, tag: &str) -> usize {
    let needle = format!("</{tag}");
    let bytes = lower.as_bytes();
    let mut count = 0;
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find(&needle) {
        let after = pos + rel + needle.len();
        if after < bytes.len() && (bytes[after].is_ascii_whitespace() || bytes[after] == b'>') {
            count += 1;
        }
        pos = after;
    }
    count
}

/// Checks for definite lexical errors inside a `<script>` block (unclosed block
/// comments `/* ...`, unclosed template literals, or unclosed single-line quotes)
/// without false-positiving on valid JS regex literals or escapes.
fn check_js_lexical_sanity(
    js: &str,
    full_orig: &str,
    base_offset: usize,
    diagnostics: &mut Vec<SceneDiagnostic>,
) {
    let bytes = js.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        let b = bytes[i];
        // Line comment
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // Block comment
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            let mut closed = false;
            while i + 1 < len {
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                let line = line_number_at(full_orig, base_offset + start);
                diagnostics.push(err(
                    "sketch_js_syntax_error",
                    format!("line {line}: unclosed block comment `/*` in `<script>`"),
                    Some("html"),
                ));
                return;
            }
            continue;
        }
        // Single-line string literal ('...' or "...")
        if b == b'\'' || b == b'"' {
            let quote = b;
            let start = i;
            i += 1;
            let mut closed = false;
            while i < len {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'\n' {
                    break;
                }
                if bytes[i] == quote {
                    i += 1;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                let line = line_number_at(full_orig, base_offset + start);
                diagnostics.push(err(
                    "sketch_js_syntax_error",
                    format!(
                        "line {line}: unclosed string literal `{}` in `<script>`",
                        quote as char
                    ),
                    Some("html"),
                ));
                return;
            }
            continue;
        }
        // Template literal (`...`) — allow multi-line & nested ${...}
        if b == b'`' {
            let start = i;
            i += 1;
            let mut closed = false;
            while i < len {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'`' {
                    i += 1;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                let line = line_number_at(full_orig, base_offset + start);
                diagnostics.push(err(
                    "sketch_js_syntax_error",
                    format!("line {line}: unclosed template literal `` ` `` in `<script>`"),
                    Some("html"),
                ));
                return;
            }
            continue;
        }
        i += 1;
    }
}

/// Computes deterministic content-addressed `sketch_id` from a canonicalized [`SketchSpec`].
pub fn compute_sketch_id(spec: &SketchSpec) -> Result<String, SceneError> {
    let value = serde_json::to_value(spec)
        .map_err(|err| SceneError::InvalidArg(format!("failed to serialize sketch spec: {err}")))?;
    let canonical = sorted_json(&value);
    let bytes = serde_json::to_vec(&canonical).map_err(|err| {
        SceneError::InvalidArg(format!("failed to encode canonical sketch: {err}"))
    })?;
    let hex: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(format!("{SKETCH_ID_PREFIX}{hex}"))
}

fn sorted_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(k, v)| (k.clone(), sorted_json(v)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted_json).collect()),
        other => other.clone(),
    }
}

/// Persists immutable validated interactive sketches under `.mathscape/sketch/<sha256>.json`.
#[derive(Clone, Debug)]
pub struct MathSketchStore {
    root: PathBuf,
}

impl MathSketchStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn for_workspace(workspace_root: &Path) -> Self {
        Self {
            root: workspace_root.join(DEFAULT_SKETCHES_REL_DIR),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn sketch_path(&self, sketch_id: &str) -> Result<PathBuf, SceneError> {
        let digest = sketch_id
            .strip_prefix(SKETCH_ID_PREFIX)
            .ok_or_else(|| SceneError::InvalidArg(format!("invalid sketch_id `{sketch_id}`")))?;
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(SceneError::InvalidArg(format!(
                "invalid sketch_id digest `{sketch_id}`"
            )));
        }
        Ok(self.root.join(format!("{digest}.json")))
    }

    /// Builds and atomically persists an immutable [`StoredMathSketch`].
    /// If an identical sketch already exists, reloads and returns it unchanged.
    pub fn store_validated(
        &self,
        spec: SketchSpec,
        diagnostics: Vec<SceneDiagnostic>,
        sage_receipt_provenance: Option<SageReceiptProvenance>,
    ) -> Result<StoredMathSketch, SceneError> {
        let sketch_id = compute_sketch_id(&spec)?;
        let dest = self.sketch_path(&sketch_id)?;
        if dest.is_file()
            && let Ok(existing) = self.load(&sketch_id)
        {
            return Ok(existing);
        }

        let stored = StoredMathSketch {
            schema_version: SKETCH_ARTIFACT_SCHEMA.to_owned(),
            sketch_id: sketch_id.clone(),
            spec,
            diagnostics,
            sage_receipt_provenance,
            created_at: chrono::Utc::now().to_rfc3339(),
        };

        fs::create_dir_all(&self.root).map_err(|source| SceneError::Io {
            path: self.root.clone(),
            source,
        })?;
        let encoded = serde_json::to_vec_pretty(&stored)
            .map_err(|err| SceneError::InvalidArg(format!("failed to encode sketch: {err}")))?;
        let tmp = self.root.join(format!(
            ".tmp-{}-{}.json",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let mut file = fs::File::create(&tmp).map_err(|source| SceneError::Io {
            path: tmp.clone(),
            source,
        })?;
        file.write_all(&encoded).map_err(|source| SceneError::Io {
            path: tmp.clone(),
            source,
        })?;
        file.sync_all().map_err(|source| SceneError::Io {
            path: tmp.clone(),
            source,
        })?;
        drop(file);
        fs::rename(&tmp, &dest).map_err(|source| SceneError::Io {
            path: dest.clone(),
            source,
        })?;
        Ok(stored)
    }

    pub fn load(&self, sketch_id: &str) -> Result<StoredMathSketch, SceneError> {
        let path = self.sketch_path(sketch_id)?;
        if !path.is_file() {
            return Err(SceneError::NotFound(sketch_id.to_owned()));
        }
        let raw = fs::read(&path).map_err(|source| SceneError::Io {
            path: path.clone(),
            source,
        })?;
        serde_json::from_slice(&raw)
            .map_err(|err| SceneError::InvalidArg(format!("corrupt sketch artifact: {err}")))
    }

    /// Lists all persisted sketches in this workspace, newest first.
    pub fn list_all(&self) -> Result<Vec<StoredMathSketch>, SceneError> {
        if !self.root.is_dir() {
            return Ok(Vec::new());
        }
        let entries = fs::read_dir(&self.root).map_err(|source| SceneError::Io {
            path: self.root.clone(),
            source,
        })?;
        let mut all = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.') || !name.ends_with(".json") {
                continue;
            }
            let Ok(raw) = fs::read(&path) else {
                continue;
            };
            let Ok(stored) = serde_json::from_slice::<StoredMathSketch>(&raw) else {
                continue;
            };
            all.push(stored);
        }
        all.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| a.sketch_id.cmp(&b.sketch_id))
        });
        Ok(all)
    }

    /// Lists all persisted sketches anchored to a specific `inquiry_id`, oldest first.
    pub fn list_for_inquiry(&self, inquiry_id: &str) -> Result<Vec<StoredMathSketch>, SceneError> {
        let target = inquiry_id.trim();
        if target.is_empty() || !self.root.is_dir() {
            return Ok(Vec::new());
        }
        let entries = fs::read_dir(&self.root).map_err(|source| SceneError::Io {
            path: self.root.clone(),
            source,
        })?;
        let mut matches = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.') || !name.ends_with(".json") {
                continue;
            }
            let Ok(raw) = fs::read(&path) else {
                continue;
            };
            let Ok(stored) = serde_json::from_slice::<StoredMathSketch>(&raw) else {
                continue;
            };
            if stored.spec.inquiry_id.as_deref() == Some(target) {
                matches.push(stored);
            }
        }
        matches.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.sketch_id.cmp(&b.sketch_id))
        });
        Ok(matches)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn sample_astra_sketch() -> Value {
        json!({
            "title": "二分图连线 ↔ W_down 第 j 列 ↔ 残差流写入",
            "summary": "悬停第 j 个 MLP 神经元或拖动激活标量 a_j，同步高亮二分图红线束、矩阵第 j 列与残差流叠加项。",
            "html": r#"<div class="ms-grid-2">
  <div class="ms-card">
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 220 120" width="100%">
      <circle id="n0" cx="40" cy="40" r="12" fill="var(--ms-accent)" />
      <line x1="52" y1="40" x2="170" y2="30" stroke="var(--ms-star-gold)" stroke-width="2" />
    </svg>
    <div data-tex="h_{16} = \sum_j a_j w_j"></div>
  </div>
  <div class="ms-card">
    <input id="a" class="ms-slider" type="range" min="-2" max="2" step="0.1" value="1" />
    <span id="out" class="ms-readout">1.0</span>
  </div>
</div>
<script>
const slider = document.getElementById("a");
const out = document.getElementById("out");
slider.addEventListener("input", () => {
  // Update scalar readout smoothly
  out.textContent = Number(slider.value).toFixed(1);
});
</script>"#,
            "caveats": ["本图解为 3 维微型示意结构，用于建立二分图与矩阵列的对应直觉，非完整模型实测。"],
            "illustrates": ["mathscape:semantic/mlp-down-proj"],
            "inquiry_id": "inq-07704792"
        })
    }

    #[test]
    fn validates_and_persists_astra_sketch_with_svg_xmlns_and_inquiry_index() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = MathSketchStore::for_workspace(dir.path());
        let outcome = parse_and_validate_sketch(sample_astra_sketch(), None);
        assert!(
            !outcome.has_errors(),
            "unexpected diagnostics: {:?}",
            outcome.diagnostics
        );
        let spec = outcome.spec.expect("spec");
        assert_eq!(spec.epistemic_status, SketchEpistemicStatus::Illustration);
        assert_eq!(spec.libs, vec!["katex".to_owned()]);
        assert_eq!(spec.inquiry_id.as_deref(), Some("inq-07704792"));

        let stored = store
            .store_validated(spec, outcome.diagnostics, outcome.sage_receipt_provenance)
            .expect("store sketch");
        assert!(stored.sketch_id.starts_with(SKETCH_ID_PREFIX));

        let reloaded = store.load(&stored.sketch_id).expect("reload");
        assert_eq!(reloaded, stored);

        let for_inq = store.list_for_inquiry("inq-07704792").expect("list");
        assert_eq!(for_inq.len(), 1);
        assert_eq!(for_inq[0].sketch_id, stored.sketch_id);
        assert!(
            store
                .list_for_inquiry("inq-other")
                .expect("list")
                .is_empty()
        );
    }

    #[test]
    fn enforces_epistemic_red_lines_and_mandatory_caveats() {
        let mut bad_status = sample_astra_sketch();
        bad_status["epistemic_status"] = json!("proof");
        let res = parse_and_validate_sketch(bad_status, None);
        assert!(res.has_errors());
        assert_eq!(
            res.diagnostics[0].code,
            "sketch_epistemic_status_must_be_illustration"
        );

        let mut numeric = sample_astra_sketch();
        numeric["epistemic_status"] = json!("numeric_check");
        let res2 = parse_and_validate_sketch(numeric, None);
        assert!(res2.has_errors());
        assert_eq!(
            res2.diagnostics[0].code,
            "sketch_epistemic_status_must_be_illustration"
        );

        let mut no_caveats = sample_astra_sketch();
        no_caveats["caveats"] = json!([]);
        let res3 = parse_and_validate_sketch(no_caveats, None);
        assert!(res3.has_errors());
        assert!(res3.diagnostics.iter().any(|d| d.code == "missing_caveats"));
    }

    #[test]
    fn enforces_48kib_cap_and_allowlisted_libs() {
        let mut oversized = sample_astra_sketch();
        oversized["html"] = json!(format!(
            "<div>{}</div>",
            "x".repeat(MAX_SKETCH_HTML_BYTES + 1)
        ));
        let res = parse_and_validate_sketch(oversized, None);
        assert!(res.has_errors());
        assert!(
            res.diagnostics
                .iter()
                .any(|d| d.code == "sketch_html_too_large")
        );

        let mut unknown_lib = sample_astra_sketch();
        unknown_lib["libs"] = json!(["katex", "plotly"]);
        let res2 = parse_and_validate_sketch(unknown_lib, None);
        assert!(res2.has_errors());
        assert!(
            res2.diagnostics
                .iter()
                .any(|d| d.code == "unsupported_sketch_lib")
        );
    }

    #[test]
    fn blocks_external_resources_network_apis_and_host_escape() {
        let cases: [(&str, &str); 9] = [
            (
                "<script src=\"https://cdn.example.com/lib.js\"></script>",
                "sketch_external_script_forbidden",
            ),
            (
                "<link rel=\"stylesheet\" href=\"foo.css\"><div>x</div>",
                "sketch_external_link_forbidden",
            ),
            (
                "<iframe src=\"about:blank\"></iframe>",
                "sketch_forbidden_tag",
            ),
            (
                "<img src=\"https://evil.example/pixel.png\" />",
                "sketch_external_url_forbidden",
            ),
            (
                "<style>@import url('foo.css');</style><div>x</div>",
                "sketch_external_url_forbidden",
            ),
            (
                "<div>x</div><script>fetch('/api')</script>",
                "sketch_network_api_forbidden",
            ),
            (
                "<div>x</div><script>const x = new XMLHttpRequest();</script>",
                "sketch_network_api_forbidden",
            ),
            (
                "<div>x</div><script>window.parent.postMessage('x', '*')</script>",
                "sketch_host_escape_forbidden",
            ),
            (
                "<div>x</div><script>window.__TAURI__.invoke('x')</script>",
                "sketch_host_escape_forbidden",
            ),
        ];
        for (html, expected_code) in cases {
            let mut payload = sample_astra_sketch();
            payload["html"] = json!(html);
            let res = parse_and_validate_sketch(payload, None);
            assert!(
                res.diagnostics.iter().any(|d| d.code == expected_code),
                "html `{html}` expected `{expected_code}`, got {:?}",
                res.diagnostics
            );
        }
    }

    #[test]
    fn allows_benign_identifiers_and_catches_structural_errors() {
        // Benign words containing substrings like `top`, `parent`, `fetch` as part of larger identifiers
        let mut benign = sample_astra_sketch();
        benign["html"] = json!(
            "<div class=\"topic\">apparent</div><script>const stop = 1; const myFetch = 2; const topLabel = 'ok';</script>"
        );
        let ok = parse_and_validate_sketch(benign, None);
        assert!(!ok.has_errors(), "unexpected errors: {:?}", ok.diagnostics);

        let mut unbalanced = sample_astra_sketch();
        unbalanced["html"] = json!("<div>x</div><script>const a = 1;");
        let bad1 = parse_and_validate_sketch(unbalanced, None);
        assert!(
            bad1.diagnostics
                .iter()
                .any(|d| d.code == "sketch_unbalanced_script_tag")
        );

        let mut unclosed_str = sample_astra_sketch();
        unclosed_str["html"] = json!("<div>x</div><script>const s = 'hello;\n</script>");
        let bad2 = parse_and_validate_sketch(unclosed_str, None);
        assert!(
            bad2.diagnostics
                .iter()
                .any(|d| d.code == "sketch_js_syntax_error")
        );
    }
}
