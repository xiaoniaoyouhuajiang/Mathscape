//! Curation requests, proposed items and directory grants (migration 0031;
//! docs/proposals/inquiry-curation-v0.1.md).
//!
//! A request names what one curation round may read; the user approves it
//! (Desktop) or it is auto-approved inside a grant. The round only proposes
//! items (`ingest.propose`); Desktop imports the ones the user picks from
//! their original bytes. Nothing here touches the map.

use std::path::{Component, Path};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::SqliteStoreError;

const MAX_REASON_CHARS: usize = 2_000;
const MAX_LOCATOR_CHARS: usize = 2_048;
const MAX_FOCUS_CHARS: usize = 500;
const MAX_ROOTS: usize = 12;
const MAX_URLS: usize = 20;
const MAX_QUERIES: usize = 10;
const MAX_QUERY_CHARS: usize = 300;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurationOrigin {
    User,
    Agent,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurationState {
    Pending,
    Approved,
    Declined,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl CurationState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Declined => "declined",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    fn parse(raw: &str) -> Result<Self, SqliteStoreError> {
        serde_json::from_value(serde_json::Value::String(raw.to_owned())).map_err(|_| {
            SqliteStoreError::InvalidStoredValue {
                field: "curation_requests.state",
                value: raw.to_owned(),
            }
        })
    }

    /// The round is over (or never ran).
    pub fn is_final(self) -> bool {
        matches!(
            self,
            Self::Declined | Self::Completed | Self::Failed | Self::Cancelled
        )
    }
}

/// How a proposed item enters the workspace.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurationMedia {
    Markdown,
    Pdf,
    /// Code or plain text, imported as a fenced Managed Markdown snapshot.
    Text,
    Web,
}

impl CurationMedia {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Markdown => "markdown",
            Self::Pdf => "pdf",
            Self::Text => "text",
            Self::Web => "web",
        }
    }
}

/// Fence language of a code / plain-text extension a text snapshot accepts.
pub fn text_fence_language(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "txt" | "text" | "log" | "csv" | "tsv" => "text",
        "py" | "pyi" | "ipynb" | "sage" => "python",
        "rs" => "rust",
        "ts" | "tsx" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "json" => "json",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "tex" | "sty" | "bib" => "latex",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" => "cpp",
        "cu" | "cuh" => "cuda",
        "java" => "java",
        "kt" => "kotlin",
        "go" => "go",
        "jl" => "julia",
        "m" => "matlab",
        "r" => "r",
        "lean" => "lean",
        "hs" => "haskell",
        "ml" | "mli" => "ocaml",
        "sh" | "bash" | "zsh" => "bash",
        "sql" => "sql",
        "ini" | "cfg" | "conf" => "ini",
        "xml" => "xml",
        "html" | "htm" => "html",
        "css" => "css",
        _ => return None,
    })
}

/// The media a local file is imported as, by extension.
pub fn curation_media_for_path(path: &Path) -> Option<CurationMedia> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "md" | "markdown" => Some(CurationMedia::Markdown),
        "pdf" => Some(CurationMedia::Pdf),
        other => text_fence_language(other).map(|_| CurationMedia::Text),
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct CurationDossier {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub premise_note: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<DossierSection>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gaps: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub follow_up_questions: Vec<DossierFollowUp>,
}

impl CurationDossier {
    pub fn is_empty(&self) -> bool {
        self.premise_note
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
            && self.sections.is_empty()
            && self.gaps.is_empty()
            && self.follow_up_questions.is_empty()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DossierSection {
    pub sub_question: String,
    #[serde(default)]
    pub item_indices: Vec<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading_note: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DossierFollowUp {
    pub question: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_scope: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CurationRequest {
    pub request_id: String,
    pub investigation_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inquiry_id: Option<String>,
    pub origin: CurationOrigin,
    /// Absolute directories the round may read.
    pub roots: Vec<String>,
    pub urls: Vec<String>,
    pub queries: Vec<String>,
    pub network: bool,
    pub reason: String,
    pub state: CurationState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_items: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_file_bytes: Option<u64>,
    /// Harness round of the curation run, once started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dossier: Option<CurationDossier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index_shelf_path: Option<String>,
    pub requested_by: String,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewCurationRequest {
    #[serde(default)]
    pub inquiry_id: Option<String>,
    #[serde(default)]
    pub roots: Vec<String>,
    #[serde(default)]
    pub urls: Vec<String>,
    #[serde(default)]
    pub queries: Vec<String>,
    #[serde(default)]
    pub network: bool,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurationItemKind {
    File,
    Url,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurationItemState {
    /// In the round's list, not on the shelf yet.
    Proposed,
    /// A file under `<workspace>/shelf/` the agent can read.
    Shelved,
    Failed,
    /// Taken off the shelf by the user.
    Removed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CurationItem {
    pub item_id: String,
    pub request_id: String,
    pub ordinal: u32,
    pub kind: CurationItemKind,
    /// Absolute path or URL.
    pub locator: String,
    pub media: CurationMedia,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub byte_size: Option<u64>,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
    pub state: CurationItemState,
    /// Workspace-relative file on the shelf (`shelf/...`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shelf_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Source material the user registered it as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registered_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_at: Option<String>,
}

/// What shelving one item stored.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShelvedFile {
    pub shelf_path: String,
    pub media: CurationMedia,
    pub byte_size: u64,
    pub sha256: String,
    pub content_type: Option<String>,
    pub title: Option<String>,
}

/// One shelved item with its request's question, for the agent's turn context.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ShelfEntry {
    pub item: CurationItem,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inquiry_id: Option<String>,
}

/// One checked item `ingest.propose` stores.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NewCurationItem {
    pub kind: CurationItemKind,
    pub locator: String,
    pub media: CurationMedia,
    pub byte_size: Option<u64>,
    pub reason: String,
    pub focus: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CurationGrant {
    pub grant_id: String,
    pub investigation_id: String,
    pub inquiry_id: String,
    pub root: String,
    pub network: bool,
    pub granted_at: String,
}

pub const MAX_MOUNTED_ROOTS_PER_INQUIRY: usize = 16;
const MAX_MOUNT_LABEL_CHARS: usize = 120;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MountedRootStatus {
    Active,
    Detached,
}

impl MountedRootStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Detached => "detached",
        }
    }

    fn parse(raw: &str) -> Result<Self, SqliteStoreError> {
        match raw {
            "active" => Ok(Self::Active),
            "detached" => Ok(Self::Detached),
            other => Err(SqliteStoreError::InvalidStoredValue {
                field: "inquiry_mounted_roots.status",
                value: other.to_owned(),
            }),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InquiryMountedRoot {
    pub mount_id: String,
    pub inquiry_id: String,
    pub root_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub status: MountedRootStatus,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detached_at: Option<String>,
}

/// Validates a problem-level read-only mounted directory path: absolute, no `..`,
/// and never a broad OS/system root.
pub fn clean_mounted_root(root: &str) -> Result<String, SqliteStoreError> {
    let cleaned = clean_root(root)?;
    let lower = cleaned.replace('\\', "/").to_ascii_lowercase();
    const FORBIDDEN_EXACT: &[&str] = &[
        "/system",
        "/usr",
        "/bin",
        "/sbin",
        "/etc",
        "/var",
        "/library",
        "/dev",
        "/proc",
        "/sys",
        "/private",
        "/private/var",
        "/private/etc",
        "/users",
        "/home",
        "/root",
        "c:/windows",
        "c:/program files",
        "c:/program files (x86)",
        "c:/programdata",
        "c:/users",
    ];
    const FORBIDDEN_PREFIXES: &[&str] = &[
        "/system/",
        "/usr/",
        "/bin/",
        "/sbin/",
        "/etc/",
        "/dev/",
        "/proc/",
        "/sys/",
        "/private/etc/",
        "c:/windows/",
    ];
    if FORBIDDEN_EXACT.contains(&lower.as_str())
        || FORBIDDEN_PREFIXES
            .iter()
            .any(|prefix| lower.starts_with(prefix))
    {
        return Err(invariant(format!(
            "system directory {cleaned:?} cannot be mounted"
        )));
    }
    Ok(cleaned)
}

fn invariant(message: impl Into<String>) -> SqliteStoreError {
    SqliteStoreError::CurationInvariant(message.into())
}

fn clean(text: &str, field: &str, max: usize) -> Result<String, SqliteStoreError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(invariant(format!("{field} must not be empty")));
    }
    if text.chars().count() > max || text.chars().any(|c| c.is_control() && c != '\n') {
        return Err(invariant(format!(
            "{field} is too long or has control characters"
        )));
    }
    Ok(text.to_owned())
}

/// An absolute, normalized path with no `..`.
pub fn clean_root(root: &str) -> Result<String, SqliteStoreError> {
    let root = root.trim();
    let path = Path::new(root);
    if root.is_empty()
        || root.chars().count() > MAX_LOCATOR_CHARS
        || !path.is_absolute()
        || path.components().any(|c| c == Component::ParentDir)
    {
        return Err(invariant(format!(
            "curation directory {root:?} must be an absolute path without '..'"
        )));
    }
    let root = root.trim_end_matches(['/', '\\']);
    if root.is_empty()
        || !Path::new(root)
            .components()
            .any(|c| matches!(c, Component::Normal(_)))
    {
        return Err(invariant("the file system root cannot be granted"));
    }
    Ok(root.to_owned())
}

/// A public-looking http(s) URL (the import pipeline re-checks the host).
pub fn clean_url(url: &str) -> Result<String, SqliteStoreError> {
    let url = url.trim();
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or_else(|| invariant(format!("{url:?} is not an http(s) URL")))?;
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .rsplit('@')
        .next()
        .unwrap_or_default();
    let host = host
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let private = host.is_empty()
        || host == "localhost"
        || host.ends_with(".local")
        || host.ends_with(".localhost")
        || host.starts_with("127.")
        || host.starts_with("10.")
        || host.starts_with("192.168.")
        || host.starts_with("169.254.")
        || host.starts_with("0.")
        || host.starts_with('[')
        || (host.starts_with("172.")
            && host
                .split('.')
                .nth(1)
                .and_then(|n| n.parse::<u8>().ok())
                .is_some_and(|n| (16..=31).contains(&n)));
    if private || url.chars().count() > MAX_LOCATOR_CHARS || url.contains(char::is_whitespace) {
        return Err(invariant(format!("{url:?} is not a public http(s) URL")));
    }
    Ok(url.to_owned())
}

fn clean_list(
    values: &[String],
    max: usize,
    field: &str,
    each: impl Fn(&str) -> Result<String, SqliteStoreError>,
) -> Result<Vec<String>, SqliteStoreError> {
    if values.len() > max {
        return Err(invariant(format!("at most {max} {field}")));
    }
    let mut out: Vec<String> = vec![];
    for value in values {
        let value = each(value)?;
        if !out.contains(&value) {
            out.push(value);
        }
    }
    Ok(out)
}

const SELECT_REQUEST: &str = "SELECT request_id, investigation_id, inquiry_id, origin, roots_json,
    urls_json, queries_json, network, reason, state, max_items, max_file_bytes, round_ref,
    summary, error, requested_by, created_at, decided_at, finished_at, dossier_json,
    index_shelf_path FROM curation_requests";
const SELECT_ITEM: &str = "SELECT item_id, request_id, ordinal, kind, locator, media, byte_size,
    reason, focus, state, artifact_id, error, created_at, decided_at, shelf_path, content_type,
    sha256, title, registered_at FROM curation_items";
const SELECT_MOUNTED_ROOT: &str = "SELECT mount_id, inquiry_id, root_path, label, status,
    created_at, detached_at FROM inquiry_mounted_roots";

pub(crate) fn validate_schema(connection: &Connection) -> Result<(), SqliteStoreError> {
    for (name, select) in [
        ("curation_requests", SELECT_REQUEST),
        ("curation_items", SELECT_ITEM),
        (
            "hidden_materials",
            "SELECT artifact_id, hidden_at, hidden_by FROM hidden_materials",
        ),
        (
            "curation_grants",
            "SELECT grant_id, investigation_id, inquiry_id, root, network, granted_at, revoked_at FROM curation_grants",
        ),
        ("inquiry_mounted_roots", SELECT_MOUNTED_ROOT),
    ] {
        let exists: Option<i64> = connection
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [name],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(SqliteStoreError::MissingSchemaObject {
                object_kind: "table",
                name: match name {
                    "curation_requests" => "curation_requests",
                    "curation_items" => "curation_items",
                    "hidden_materials" => "hidden_materials",
                    "inquiry_mounted_roots" => "inquiry_mounted_roots",
                    _ => "curation_grants",
                },
            });
        }
        connection.prepare(&format!("{select} LIMIT 0"))?;
    }
    Ok(())
}

fn read_requests(
    connection: &Connection,
    filter: &str,
    args: impl rusqlite::Params,
) -> Result<Vec<CurationRequest>, SqliteStoreError> {
    let mut stmt = connection.prepare(&format!("{SELECT_REQUEST} {filter}"))?;
    let rows = stmt.query_map(args, |row| {
        Ok((
            (
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, i64>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
            ),
            (
                row.get::<_, Option<i64>>(10)?,
                row.get::<_, Option<i64>>(11)?,
                row.get::<_, Option<String>>(12)?,
                row.get::<_, Option<String>>(13)?,
                row.get::<_, Option<String>>(14)?,
                row.get::<_, String>(15)?,
                row.get::<_, String>(16)?,
                row.get::<_, Option<String>>(17)?,
                row.get::<_, Option<String>>(18)?,
                row.get::<_, Option<String>>(19)?,
                row.get::<_, Option<String>>(20)?,
            ),
        ))
    })?;
    rows.map(|row| {
        let (
            (id, investigation, inquiry, origin, roots, urls, queries, network, reason, state),
            (
                max_items,
                max_bytes,
                round,
                summary,
                error,
                by,
                created,
                decided,
                finished,
                dossier_json,
                index_shelf_path,
            ),
        ) = row?;
        let dossier = dossier_json
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(serde_json::from_str::<CurationDossier>)
            .transpose()?;
        Ok(CurationRequest {
            request_id: id,
            investigation_id: investigation,
            inquiry_id: inquiry,
            origin: if origin == "agent" {
                CurationOrigin::Agent
            } else {
                CurationOrigin::User
            },
            roots: serde_json::from_str(&roots)?,
            urls: serde_json::from_str(&urls)?,
            queries: serde_json::from_str(&queries)?,
            network: network != 0,
            reason,
            state: CurationState::parse(&state)?,
            max_items: max_items.map(|n| n as u32),
            max_file_bytes: max_bytes.map(|n| n as u64),
            round_ref: round,
            summary,
            error,
            dossier,
            index_shelf_path,
            requested_by: by,
            created_at: created,
            decided_at: decided,
            finished_at: finished,
        })
    })
    .collect()
}

pub(crate) fn list_requests(
    connection: &Connection,
    investigation_id: &str,
) -> Result<Vec<CurationRequest>, SqliteStoreError> {
    read_requests(
        connection,
        "WHERE investigation_id = ?1 ORDER BY created_at ASC, request_id ASC",
        [investigation_id],
    )
}

pub(crate) fn list_all_requests(
    connection: &Connection,
) -> Result<Vec<CurationRequest>, SqliteStoreError> {
    read_requests(connection, "ORDER BY created_at ASC, request_id ASC", [])
}

pub(crate) fn list_requests_for_inquiry(
    connection: &Connection,
    inquiry_id: &str,
) -> Result<Vec<CurationRequest>, SqliteStoreError> {
    read_requests(
        connection,
        "WHERE inquiry_id = ?1 ORDER BY created_at ASC, request_id ASC",
        [inquiry_id],
    )
}

pub(crate) fn get_request(
    connection: &Connection,
    request_id: &str,
) -> Result<Option<CurationRequest>, SqliteStoreError> {
    Ok(
        read_requests(connection, "WHERE request_id = ?1", [request_id])?
            .into_iter()
            .next(),
    )
}

pub(crate) fn create_request(
    connection: &mut Connection,
    request_id: &str,
    investigation_id: &str,
    origin: CurationOrigin,
    input: &NewCurationRequest,
    requested_by: &str,
    at: &str,
) -> Result<CurationRequest, SqliteStoreError> {
    let reason = clean(&input.reason, "reason", MAX_REASON_CHARS)?;
    let roots = clean_list(&input.roots, MAX_ROOTS, "directories", clean_root)?;
    let urls = clean_list(&input.urls, MAX_URLS, "URLs", clean_url)?;
    let queries = clean_list(&input.queries, MAX_QUERIES, "search topics", |q| {
        clean(q, "search topic", MAX_QUERY_CHARS)
    })?;
    if roots.is_empty() && urls.is_empty() && queries.is_empty() {
        return Err(invariant(
            "a curation request names at least one directory, URL or search topic",
        ));
    }
    if !input.network && (!urls.is_empty() || !queries.is_empty()) {
        return Err(invariant("URLs and search topics need network access"));
    }
    let tx = connection.transaction()?;
    if let Some(inquiry) = input.inquiry_id.as_deref() {
        let exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM inquiries WHERE inquiry_id = ?1",
                [inquiry],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(invariant(format!("inquiry {inquiry} does not exist")));
        }
    }
    tx.execute(
        "INSERT INTO curation_requests(request_id, investigation_id, inquiry_id, origin, roots_json,
             urls_json, queries_json, network, reason, state, requested_by, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'pending', ?10, ?11)",
        params![
            request_id,
            investigation_id,
            input.inquiry_id,
            if origin == CurationOrigin::Agent {
                "agent"
            } else {
                "user"
            },
            serde_json::to_string(&roots)?,
            serde_json::to_string(&urls)?,
            serde_json::to_string(&queries)?,
            input.network as i64,
            reason,
            requested_by,
            at,
        ],
    )?;
    let created = get_request(&tx, request_id)?.ok_or_else(|| invariant("request vanished"))?;
    tx.commit()?;
    Ok(created)
}

fn pending(tx: &Transaction<'_>, request_id: &str) -> Result<CurationRequest, SqliteStoreError> {
    let request = get_request(tx, request_id)?
        .ok_or_else(|| invariant(format!("curation request {request_id} does not exist")))?;
    if request.state != CurationState::Pending {
        return Err(invariant(format!(
            "curation request {request_id} is {}, not pending",
            request.state.as_str()
        )));
    }
    Ok(request)
}

/// The user's approval: the scope may be narrowed or widened (it is the
/// user's decision), and the limits of this round are fixed here.
pub(crate) fn approve_request(
    connection: &mut Connection,
    request_id: &str,
    scope: Option<&NewCurationRequest>,
    max_items: u32,
    max_file_bytes: u64,
    at: &str,
) -> Result<CurationRequest, SqliteStoreError> {
    let tx = connection.transaction()?;
    let mut request = pending(&tx, request_id)?;
    if let Some(scope) = scope {
        request.roots = clean_list(&scope.roots, MAX_ROOTS, "directories", clean_root)?;
        request.urls = clean_list(&scope.urls, MAX_URLS, "URLs", clean_url)?;
        request.queries = clean_list(&scope.queries, MAX_QUERIES, "search topics", |q| {
            clean(q, "search topic", MAX_QUERY_CHARS)
        })?;
        request.network = scope.network;
        if request.roots.is_empty() && request.urls.is_empty() && request.queries.is_empty() {
            return Err(invariant("the approved scope is empty"));
        }
        if !request.network && (!request.urls.is_empty() || !request.queries.is_empty()) {
            return Err(invariant("URLs and search topics need network access"));
        }
    }
    tx.execute(
        "UPDATE curation_requests SET state = 'approved', roots_json = ?2, urls_json = ?3,
             queries_json = ?4, network = ?5, max_items = ?6, max_file_bytes = ?7, decided_at = ?8
         WHERE request_id = ?1",
        params![
            request_id,
            serde_json::to_string(&request.roots)?,
            serde_json::to_string(&request.urls)?,
            serde_json::to_string(&request.queries)?,
            request.network as i64,
            max_items as i64,
            max_file_bytes as i64,
            at,
        ],
    )?;
    let approved = get_request(&tx, request_id)?.ok_or_else(|| invariant("request vanished"))?;
    tx.commit()?;
    Ok(approved)
}

pub(crate) fn decline_request(
    connection: &mut Connection,
    request_id: &str,
    at: &str,
) -> Result<CurationRequest, SqliteStoreError> {
    let tx = connection.transaction()?;
    pending(&tx, request_id)?;
    tx.execute(
        "UPDATE curation_requests SET state = 'declined', decided_at = ?2, finished_at = ?2
         WHERE request_id = ?1",
        params![request_id, at],
    )?;
    let declined = get_request(&tx, request_id)?.ok_or_else(|| invariant("request vanished"))?;
    tx.commit()?;
    Ok(declined)
}

/// Lifecycle of an approved request's round: `approved → running → completed
/// | failed | cancelled`; `approved` may also fail to start.
pub(crate) fn set_run_state(
    connection: &Connection,
    request_id: &str,
    state: CurationState,
    round_ref: Option<&str>,
    summary: Option<&str>,
    error: Option<&str>,
    at: &str,
) -> Result<(), SqliteStoreError> {
    let from: &[&str] = match state {
        CurationState::Running => &["approved"],
        CurationState::Completed | CurationState::Failed | CurationState::Cancelled => {
            &["approved", "running"]
        }
        _ => return Err(invariant("not a run state")),
    };
    let changed = connection.execute(
        &format!(
            "UPDATE curation_requests SET state = ?2, round_ref = coalesce(?3, round_ref),
                 summary = coalesce(?4, summary), error = ?5,
                 finished_at = CASE WHEN ?2 = 'running' THEN finished_at ELSE ?6 END
             WHERE request_id = ?1 AND state IN ({})",
            from.iter()
                .map(|s| format!("'{s}'"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        params![request_id, state.as_str(), round_ref, summary, error, at],
    )?;
    if changed == 0 {
        return Err(invariant(format!(
            "curation request {request_id} cannot move to {}",
            state.as_str()
        )));
    }
    Ok(())
}

fn read_items(
    connection: &Connection,
    filter: &str,
    args: impl rusqlite::Params,
) -> Result<Vec<CurationItem>, SqliteStoreError> {
    let mut stmt = connection.prepare(&format!("{SELECT_ITEM} {filter}"))?;
    let rows = stmt.query_map(args, |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, String>(5)?,
            row.get::<_, Option<i64>>(6)?,
            row.get::<_, String>(7)?,
            row.get::<_, Option<String>>(8)?,
            row.get::<_, String>(9)?,
            row.get::<_, Option<String>>(10)?,
            row.get::<_, Option<String>>(11)?,
            row.get::<_, String>(12)?,
            row.get::<_, Option<String>>(13)?,
            (
                row.get::<_, Option<String>>(14)?,
                row.get::<_, Option<String>>(15)?,
                row.get::<_, Option<String>>(16)?,
                row.get::<_, Option<String>>(17)?,
                row.get::<_, Option<String>>(18)?,
            ),
        ))
    })?;
    rows.map(|row| {
        let (
            id,
            request,
            ordinal,
            kind,
            locator,
            media,
            size,
            reason,
            focus,
            state,
            art,
            err,
            at,
            dec,
            (shelf_path, content_type, sha256, title, registered_at),
        ) = row?;
        let stored = |field: &'static str, value: String| SqliteStoreError::InvalidStoredValue {
            field,
            value,
        };
        Ok(CurationItem {
            item_id: id,
            request_id: request,
            ordinal: ordinal as u32,
            kind: serde_json::from_value(serde_json::Value::String(kind.clone()))
                .map_err(|_| stored("curation_items.kind", kind))?,
            locator,
            media: serde_json::from_value(serde_json::Value::String(media.clone()))
                .map_err(|_| stored("curation_items.media", media))?,
            byte_size: size.map(|n| n as u64),
            reason,
            focus,
            state: serde_json::from_value(serde_json::Value::String(state.clone()))
                .map_err(|_| stored("curation_items.state", state))?,
            shelf_path,
            content_type,
            sha256,
            title,
            artifact_id: art,
            registered_at,
            error: err,
            created_at: at,
            decided_at: dec,
        })
    })
    .collect()
}

pub(crate) fn list_items(
    connection: &Connection,
    request_id: &str,
) -> Result<Vec<CurationItem>, SqliteStoreError> {
    read_items(
        connection,
        "WHERE request_id = ?1 ORDER BY ordinal ASC",
        [request_id],
    )
}

/// Replaces the proposed items of a running request (imported ones stay).
pub(crate) fn replace_items(
    connection: &mut Connection,
    request_id: &str,
    items: &[NewCurationItem],
    at: &str,
) -> Result<Vec<CurationItem>, SqliteStoreError> {
    replace_items_with_dossier(connection, request_id, items, None, at)
}

/// Replaces the proposed items of a running request and optionally updates its
/// structured dossier atomically in the same transaction.
pub(crate) fn replace_items_with_dossier(
    connection: &mut Connection,
    request_id: &str,
    items: &[NewCurationItem],
    dossier: Option<&CurationDossier>,
    at: &str,
) -> Result<Vec<CurationItem>, SqliteStoreError> {
    let tx = connection.transaction()?;
    let request = get_request(&tx, request_id)?
        .ok_or_else(|| invariant(format!("curation request {request_id} does not exist")))?;
    if request.state != CurationState::Running {
        return Err(invariant(format!(
            "curation request {request_id} is {}, not running",
            request.state.as_str()
        )));
    }
    if let Some(max) = request.max_items
        && items.len() > max as usize
    {
        return Err(invariant(format!("at most {max} items per curation list")));
    }
    tx.execute(
        "DELETE FROM curation_items WHERE request_id = ?1 AND state = 'proposed'",
        [request_id],
    )?;
    for (ordinal, item) in items.iter().enumerate() {
        let reason = clean(&item.reason, "reason", MAX_REASON_CHARS)?;
        let focus = item
            .focus
            .as_deref()
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map(|f| clean(f, "focus", MAX_FOCUS_CHARS))
            .transpose()?;
        let item_id = {
            use sha2::{Digest, Sha256};
            let digest = Sha256::digest(format!("{request_id}\0{}", item.locator));
            format!("mathscape:curation-item/{digest:x}")
        };
        tx.execute(
            "INSERT INTO curation_items(item_id, request_id, ordinal, kind, locator, media,
                 byte_size, reason, focus, state, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'proposed', ?10)
             ON CONFLICT(item_id) DO NOTHING",
            params![
                item_id,
                request_id,
                ordinal as i64,
                if item.kind == CurationItemKind::Url {
                    "url"
                } else {
                    "file"
                },
                item.locator,
                item.media.as_str(),
                item.byte_size.map(|n| n as i64),
                reason,
                focus,
                at,
            ],
        )?;
    }
    if let Some(dossier) = dossier {
        let serialized = if dossier.is_empty() {
            None
        } else {
            Some(serde_json::to_string(dossier)?)
        };
        tx.execute(
            "UPDATE curation_requests SET dossier_json = ?2 WHERE request_id = ?1",
            params![request_id, serialized],
        )?;
    }
    let stored = list_items(&tx, request_id)?;
    tx.commit()?;
    Ok(stored)
}

/// Records the workspace-relative path of the rendered `INDEX.md` dossier.
pub(crate) fn set_index_shelf_path(
    connection: &Connection,
    request_id: &str,
    index_shelf_path: Option<&str>,
) -> Result<(), SqliteStoreError> {
    let changed = connection.execute(
        "UPDATE curation_requests SET index_shelf_path = ?2 WHERE request_id = ?1",
        params![request_id, index_shelf_path],
    )?;
    if changed == 0 {
        return Err(invariant(format!(
            "curation request {request_id} does not exist"
        )));
    }
    Ok(())
}

fn one_changed(changed: usize, item_id: &str, what: &str) -> Result<(), SqliteStoreError> {
    if changed == 0 {
        return Err(invariant(format!(
            "curation item {item_id} cannot be {what}"
        )));
    }
    Ok(())
}

/// Desktop put the item on the shelf (from proposed, or retrying a failure).
pub(crate) fn set_item_shelved(
    connection: &Connection,
    item_id: &str,
    file: &ShelvedFile,
    at: &str,
) -> Result<(), SqliteStoreError> {
    let changed = connection.execute(
        "UPDATE curation_items SET state = 'shelved', shelf_path = ?2, media = ?3,
             byte_size = ?4, sha256 = ?5, content_type = ?6, title = ?7, error = NULL,
             decided_at = ?8
         WHERE item_id = ?1 AND state IN ('proposed', 'failed')",
        params![
            item_id,
            file.shelf_path,
            file.media.as_str(),
            file.byte_size as i64,
            file.sha256,
            file.content_type,
            file.title,
            at,
        ],
    )?;
    one_changed(changed, item_id, "shelved")
}

pub(crate) fn set_item_failed(
    connection: &Connection,
    item_id: &str,
    error: &str,
    at: &str,
) -> Result<(), SqliteStoreError> {
    let changed = connection.execute(
        "UPDATE curation_items SET state = 'failed', error = ?2, decided_at = ?3
         WHERE item_id = ?1 AND state IN ('proposed', 'failed')",
        params![item_id, error, at],
    )?;
    one_changed(changed, item_id, "marked failed")
}

/// The user takes an item off the shelf (registered material stays).
pub(crate) fn set_item_removed(
    connection: &Connection,
    item_id: &str,
    at: &str,
) -> Result<(), SqliteStoreError> {
    let changed = connection.execute(
        "UPDATE curation_items SET state = 'removed', decided_at = ?2
         WHERE item_id = ?1 AND state IN ('shelved', 'failed', 'proposed')",
        params![item_id, at],
    )?;
    one_changed(changed, item_id, "removed")
}

/// The user registered a shelved item as source material.
pub(crate) fn set_item_registered(
    connection: &Connection,
    item_id: &str,
    artifact_id: &str,
    at: &str,
) -> Result<(), SqliteStoreError> {
    let changed = connection.execute(
        "UPDATE curation_items SET artifact_id = ?2, registered_at = ?3
         WHERE item_id = ?1 AND state = 'shelved' AND artifact_id IS NULL",
        params![item_id, artifact_id, at],
    )?;
    one_changed(changed, item_id, "registered")
}

pub(crate) fn get_item(
    connection: &Connection,
    item_id: &str,
) -> Result<Option<CurationItem>, SqliteStoreError> {
    Ok(read_items(connection, "WHERE item_id = ?1", [item_id])?
        .into_iter()
        .next())
}

/// Shelved items of an investigation (with a file), newest request first.
pub(crate) fn list_shelf(
    connection: &Connection,
    investigation_id: &str,
) -> Result<Vec<ShelfEntry>, SqliteStoreError> {
    let requests = list_requests(connection, investigation_id)?;
    let mut entries = vec![];
    for request in requests.iter().rev() {
        for item in list_items(connection, &request.request_id)? {
            if item.state == CurationItemState::Shelved && item.shelf_path.is_some() {
                entries.push(ShelfEntry {
                    item,
                    inquiry_id: request.inquiry_id.clone(),
                });
            }
        }
    }
    Ok(entries)
}

pub(crate) fn hide_material(
    connection: &Connection,
    artifact_id: &str,
    hidden_by: &str,
    at: &str,
) -> Result<(), SqliteStoreError> {
    connection.execute(
        "INSERT INTO hidden_materials(artifact_id, hidden_at, hidden_by) VALUES (?1, ?2, ?3)
         ON CONFLICT(artifact_id) DO NOTHING",
        params![artifact_id, at, hidden_by],
    )?;
    Ok(())
}

pub(crate) fn unhide_material(
    connection: &Connection,
    artifact_id: &str,
) -> Result<bool, SqliteStoreError> {
    Ok(connection.execute(
        "DELETE FROM hidden_materials WHERE artifact_id = ?1",
        [artifact_id],
    )? > 0)
}

pub(crate) fn hidden_materials(
    connection: &Connection,
) -> Result<std::collections::BTreeSet<String>, SqliteStoreError> {
    let mut stmt = connection.prepare("SELECT artifact_id FROM hidden_materials")?;
    let ids = stmt.query_map([], |row| row.get(0))?;
    Ok(ids.collect::<Result<_, _>>()?)
}

pub(crate) fn add_grant(
    connection: &Connection,
    grant: &CurationGrant,
) -> Result<(), SqliteStoreError> {
    connection.execute(
        "INSERT INTO curation_grants(grant_id, investigation_id, inquiry_id, root, network,
             granted_at, revoked_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)
         ON CONFLICT(investigation_id, inquiry_id, root)
         DO UPDATE SET network = max(network, excluded.network), revoked_at = NULL",
        params![
            grant.grant_id,
            grant.investigation_id,
            grant.inquiry_id,
            clean_root(&grant.root)?,
            grant.network as i64,
            grant.granted_at,
        ],
    )?;
    Ok(())
}

/// Live grants of an investigation whose question is still open
/// (answered, dormant or dropped questions end their grants).
pub(crate) fn list_grants(
    connection: &Connection,
    investigation_id: &str,
) -> Result<Vec<CurationGrant>, SqliteStoreError> {
    let mut stmt = connection.prepare(
        "SELECT g.grant_id, g.investigation_id, g.inquiry_id, g.root, g.network, g.granted_at
         FROM curation_grants g JOIN inquiries i ON i.inquiry_id = g.inquiry_id
         WHERE g.investigation_id = ?1 AND g.revoked_at IS NULL
           AND i.status IN ('open', 'narrowed')
         ORDER BY g.granted_at ASC, g.grant_id ASC",
    )?;
    let rows = stmt.query_map([investigation_id], |row| {
        Ok(CurationGrant {
            grant_id: row.get(0)?,
            investigation_id: row.get(1)?,
            inquiry_id: row.get(2)?,
            root: row.get(3)?,
            network: row.get::<_, i64>(4)? != 0,
            granted_at: row.get(5)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn read_mounted_roots(
    connection: &Connection,
    filter: &str,
    args: impl rusqlite::Params,
) -> Result<Vec<InquiryMountedRoot>, SqliteStoreError> {
    let mut stmt = connection.prepare(&format!("{SELECT_MOUNTED_ROOT} {filter}"))?;
    let rows = stmt.query_map(args, |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, String>(5)?,
            row.get::<_, Option<String>>(6)?,
        ))
    })?;
    rows.map(|row| {
        let (mount_id, inquiry_id, root_path, label, status, created_at, detached_at) = row?;
        Ok(InquiryMountedRoot {
            mount_id,
            inquiry_id,
            root_path,
            label,
            status: MountedRootStatus::parse(&status)?,
            created_at,
            detached_at,
        })
    })
    .collect()
}

fn clean_mount_label(label: Option<&str>) -> Result<Option<String>, SqliteStoreError> {
    let Some(raw) = label.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if raw.chars().count() > MAX_MOUNT_LABEL_CHARS || raw.chars().any(char::is_control) {
        return Err(invariant(format!(
            "mount label exceeds {MAX_MOUNT_LABEL_CHARS} characters or contains control characters"
        )));
    }
    Ok(Some(raw.to_owned()))
}

pub(crate) fn mount_inquiry_root(
    connection: &mut Connection,
    mount_id: &str,
    inquiry_id: &str,
    root_path: &str,
    label: Option<&str>,
    at: &str,
) -> Result<InquiryMountedRoot, SqliteStoreError> {
    let root_path = clean_mounted_root(root_path)?;
    let label = clean_mount_label(label)?;
    let tx = connection.transaction()?;
    let exists: Option<i64> = tx
        .query_row(
            "SELECT 1 FROM inquiries WHERE inquiry_id = ?1",
            [inquiry_id],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Err(invariant(format!("inquiry {inquiry_id} does not exist")));
    }
    let existing = read_mounted_roots(
        &tx,
        "WHERE inquiry_id = ?1 AND root_path = ?2 ORDER BY created_at ASC LIMIT 1",
        params![inquiry_id, root_path],
    )?
    .into_iter()
    .next();
    if let Some(existing) = existing {
        let active_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM inquiry_mounted_roots WHERE inquiry_id = ?1 AND status = 'active'",
            [inquiry_id],
            |row| row.get(0),
        )?;
        if existing.status == MountedRootStatus::Detached
            && active_count as usize >= MAX_MOUNTED_ROOTS_PER_INQUIRY
        {
            return Err(invariant(format!(
                "at most {MAX_MOUNTED_ROOTS_PER_INQUIRY} active mounted roots per inquiry"
            )));
        }
        let next_label = label.or(existing.label);
        tx.execute(
            "UPDATE inquiry_mounted_roots
             SET status = 'active', detached_at = NULL, label = ?2
             WHERE mount_id = ?1",
            params![existing.mount_id, next_label],
        )?;
        let updated = get_mounted_root(&tx, &existing.mount_id)?
            .ok_or_else(|| invariant("mounted root vanished"))?;
        tx.commit()?;
        return Ok(updated);
    }
    let active_count: i64 = tx.query_row(
        "SELECT COUNT(*) FROM inquiry_mounted_roots WHERE inquiry_id = ?1 AND status = 'active'",
        [inquiry_id],
        |row| row.get(0),
    )?;
    if active_count as usize >= MAX_MOUNTED_ROOTS_PER_INQUIRY {
        return Err(invariant(format!(
            "at most {MAX_MOUNTED_ROOTS_PER_INQUIRY} active mounted roots per inquiry"
        )));
    }
    tx.execute(
        "INSERT INTO inquiry_mounted_roots(mount_id, inquiry_id, root_path, label, status, created_at, detached_at)
         VALUES (?1, ?2, ?3, ?4, 'active', ?5, NULL)",
        params![mount_id, inquiry_id, root_path, label, at],
    )?;
    let created =
        get_mounted_root(&tx, mount_id)?.ok_or_else(|| invariant("mounted root vanished"))?;
    tx.commit()?;
    Ok(created)
}

pub(crate) fn detach_inquiry_root(
    connection: &mut Connection,
    mount_id: &str,
    at: &str,
) -> Result<InquiryMountedRoot, SqliteStoreError> {
    let tx = connection.transaction()?;
    let existing = get_mounted_root(&tx, mount_id)?
        .ok_or_else(|| invariant(format!("mounted root {mount_id} does not exist")))?;
    if existing.status == MountedRootStatus::Active {
        tx.execute(
            "UPDATE inquiry_mounted_roots SET status = 'detached', detached_at = ?2 WHERE mount_id = ?1",
            params![mount_id, at],
        )?;
    }
    let updated =
        get_mounted_root(&tx, mount_id)?.ok_or_else(|| invariant("mounted root vanished"))?;
    tx.commit()?;
    Ok(updated)
}

pub(crate) fn get_mounted_root(
    connection: &Connection,
    mount_id: &str,
) -> Result<Option<InquiryMountedRoot>, SqliteStoreError> {
    Ok(
        read_mounted_roots(connection, "WHERE mount_id = ?1", [mount_id])?
            .into_iter()
            .next(),
    )
}

pub(crate) fn list_mounted_roots(
    connection: &Connection,
    inquiry_id: Option<&str>,
    include_detached: bool,
) -> Result<Vec<InquiryMountedRoot>, SqliteStoreError> {
    match (inquiry_id, include_detached) {
        (Some(inquiry_id), true) => read_mounted_roots(
            connection,
            "WHERE inquiry_id = ?1 ORDER BY created_at ASC, mount_id ASC",
            [inquiry_id],
        ),
        (Some(inquiry_id), false) => read_mounted_roots(
            connection,
            "WHERE inquiry_id = ?1 AND status = 'active' ORDER BY created_at ASC, mount_id ASC",
            [inquiry_id],
        ),
        (None, true) => read_mounted_roots(connection, "ORDER BY created_at ASC, mount_id ASC", []),
        (None, false) => read_mounted_roots(
            connection,
            "WHERE status = 'active' ORDER BY created_at ASC, mount_id ASC",
            [],
        ),
    }
}

/// Active mounted roots effective for `inquiry_id`: the inquiry's own active
/// mounts followed by any active mounts inherited along its ancestor chain
/// (direct parent, then grandparent; deduplicated by `root_path`).
pub(crate) fn list_effective_mounted_roots(
    connection: &Connection,
    inquiry_id: &str,
) -> Result<Vec<InquiryMountedRoot>, SqliteStoreError> {
    let mut roots = list_mounted_roots(connection, Some(inquiry_id), false)?;
    let mut cursor = inquiry_id.to_owned();
    let mut visited = std::collections::HashSet::from([cursor.clone()]);
    for _ in 0..4 {
        let parent_id: Option<String> = connection
            .query_row(
                "SELECT parent_id FROM inquiries WHERE inquiry_id = ?1",
                [&cursor],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        let Some(parent_id) = parent_id else {
            break;
        };
        if !visited.insert(parent_id.clone()) {
            break;
        }
        for mount in list_mounted_roots(connection, Some(&parent_id), false)? {
            if !roots.iter().any(|own| own.root_path == mount.root_path) {
                roots.push(mount);
            }
        }
        cursor = parent_id;
    }
    Ok(roots)
}
