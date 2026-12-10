//! A static web page as managed reading material.
//!
//! The page is fetched once over HTTP(S) and never executed or rendered. What
//! is kept:
//!
//! - the cleaned Markdown (`text/markdown`, no conversion run): the version
//!   the Reader shows and NoteLinks point at;
//! - the page's raster images, each a managed artifact the Markdown refers to
//!   by a content-derived `resources/<hash>.<ext>` path;
//! - optionally the HTML response bytes as received, archived only: nothing
//!   reads it back into a view. It is one HTTP response, not a replay of the
//!   site.
//!
//! How the snapshot was made (addresses, fetch time, extractor version, the
//! resource manifest) is the `detail_json` of its `web_extract` provenance
//! record. Everything is fetched and checked in memory first, so a page that
//! cannot be extracted leaves no material behind. Fetching the same address
//! later stores a new snapshot when the text changed and never rewrites an
//! old one.

mod extract;

use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use futures::StreamExt;
use mathscape_artifact::{ArtifactImportOutcome, ArtifactMetadata, ArtifactPool};
use mathscape_domain::{ActorRef, MediaType, RightsRecord, RightsStatus};
use mathscape_orchestrator::MAX_MARKDOWN_BYTES;
use mathscape_store_sqlite::{
    MaterialOrigin, MaterialProvenanceRecord, RecordMaterialProvenanceInput, SqliteArtifactStore,
};
use reqwest::{
    dns::{Addrs, Name, Resolve, Resolving},
    header::{CONTENT_TYPE, LOCATION},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::State;
use url::{Host, Url};

use crate::{
    DesktopService, DesktopServiceError, DesktopSnapshot, DesktopState, PdfImportOutcome,
    canonical_sync_timestamp,
};
use extract::{EXTRACTOR_VERSION, ExtractedPage, escape_inline};

pub(crate) const SNAPSHOT_SCHEMA: &str = "mathscape-web-snapshot-1";
const IMPORT_ACTOR: &str = "mathscape-desktop";
const USER_AGENT: &str = concat!(
    "Mathscape/",
    env!("CARGO_PKG_VERSION"),
    " (static page import)"
);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(90);
const MAX_REDIRECTS: usize = 5;
const MAX_PAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_IMAGES_TOTAL_BYTES: usize = 48 * 1024 * 1024;
const MAX_IMAGES: usize = 60;
const MAX_URL_CHARS: usize = 2048;
/// Below this much text the page is taken to need scripts to show its content.
const MIN_TEXT_CHARS: usize = 40;

#[derive(Clone, Copy, Debug)]
pub struct WebImportOptions {
    /// Keep the HTML response bytes as an archive-only artifact.
    pub archive_raw_html: bool,
    /// Allow loopback, private and link-local hosts. Off in the app, so a
    /// page (or a redirect, or an image address) cannot reach into the local
    /// network; tests serve their fixtures from loopback.
    pub allow_private_hosts: bool,
}

impl Default for WebImportOptions {
    fn default() -> Self {
        Self {
            archive_raw_html: true,
            allow_private_hosts: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WebImportError {
    #[error("网址无效：{0}")]
    InvalidUrl(String),
    #[error("只能导入 http / https 网页：{0}")]
    UnsupportedScheme(String),
    #[error("不能访问本机或内网地址：{0}")]
    PrivateHost(String),
    #[error("网页请求失败：{0}")]
    Request(String),
    #[error("网页返回 HTTP {0}，没有导入")]
    HttpStatus(u16),
    #[error("跳转次数过多，没有导入")]
    TooManyRedirects,
    #[error("网页超过 8 MiB，没有导入")]
    PageTooLarge,
    #[error("这个地址不是 HTML 网页（{0}），没有导入")]
    NotHtml(String),
    #[error("静态提取不到正文：这个页面的内容多半要靠脚本生成。可以把内容另存为 Markdown 后导入")]
    NoStaticContent,
    #[error("提取出的正文超过 16 MiB，没有导入")]
    MarkdownTooLarge,
}

/// One stored resource of a snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSnapshotResource {
    /// The path the Markdown refers to.
    pub path: String,
    pub artifact_id: String,
    pub source_url: String,
    pub media_type: String,
    pub byte_size: u64,
}

/// A resource the page referred to that was not stored, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSnapshotSkippedResource {
    pub reference: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSnapshotRawHtml {
    pub artifact_id: String,
    pub content_hash: String,
    pub byte_size: u64,
}

/// The `detail_json` of a `web_extract` provenance record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSnapshotDetail {
    pub schema: String,
    pub requested_url: String,
    /// The address that answered, after redirects.
    pub final_url: String,
    pub redirects: Vec<String>,
    pub fetched_at: String,
    pub http_status: u16,
    pub content_type: Option<String>,
    pub charset: String,
    pub title: Option<String>,
    pub author: Option<String>,
    pub extractor: String,
    /// The HTTP response body as received; archived, never rendered.
    pub raw_html: Option<WebSnapshotRawHtml>,
    pub resources: Vec<WebSnapshotResource>,
    pub skipped_resources: Vec<WebSnapshotSkippedResource>,
}

impl WebSnapshotDetail {
    pub(crate) fn of(record: &MaterialProvenanceRecord) -> Option<Self> {
        if record.origin != MaterialOrigin::WebExtract {
            return None;
        }
        serde_json::from_str::<Self>(record.detail_json.as_deref()?)
            .ok()
            .filter(|detail| detail.schema == SNAPSHOT_SCHEMA)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct WebImportItem {
    artifact_id: String,
    content_hash: String,
    byte_size: u64,
    title: String,
    outcome: PdfImportOutcome,
    origin: MaterialOrigin,
    detail: WebSnapshotDetail,
}

impl WebImportItem {
    pub fn artifact_id(&self) -> &str {
        &self.artifact_id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn outcome(&self) -> PdfImportOutcome {
        self.outcome
    }

    pub fn detail(&self) -> &WebSnapshotDetail {
        &self.detail
    }
}

#[derive(Debug, Serialize)]
pub struct WebImportResult {
    imported: WebImportItem,
    snapshot: DesktopSnapshot,
}

impl WebImportResult {
    pub fn imported(&self) -> &WebImportItem {
        &self.imported
    }

    pub fn snapshot(&self) -> &DesktopSnapshot {
        &self.snapshot
    }
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                || a == 0
                || (a == 100 && (64..128).contains(&b))
                || (a == 198 && (18..20).contains(&b))
                || a >= 240)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_ip(IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80)
        }
    }
}

fn is_local_domain(host: &str) -> bool {
    let name = host.trim_end_matches('.').to_ascii_lowercase();
    name == "localhost" || name.ends_with(".localhost") || name.ends_with(".local")
}

/// RFC 2544 benchmarking addresses (`198.18.0.0/15`), widely used by local
/// desktop TUN proxies in Fake-IP mode to route public domains through a
/// virtual network interface. Not routed on LANs and never accepted as a
/// literal IP URL in [`checked_url`].
fn is_tun_fake_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            a == 198 && (18..20).contains(&b)
        }
        IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .is_some_and(|v4| is_tun_fake_ip(IpAddr::V4(v4))),
    }
}

fn filter_resolved_addrs(
    host: &str,
    addrs: impl IntoIterator<Item = SocketAddr>,
) -> Vec<SocketAddr> {
    let resolved: Vec<SocketAddr> = addrs.into_iter().collect();
    let public: Vec<SocketAddr> = resolved
        .iter()
        .copied()
        .filter(|addr| is_public_ip(addr.ip()))
        .collect();
    if !public.is_empty() {
        return public;
    }
    let normalized = host.trim_end_matches('.');
    if normalized.contains('.')
        && normalized.parse::<IpAddr>().is_err()
        && !is_local_domain(normalized)
    {
        return resolved
            .into_iter()
            .filter(|addr| is_tun_fake_ip(addr.ip()))
            .collect();
    }
    Vec::new()
}

/// An address the importer may request: http(s), no credentials, and (unless
/// allowed) not a literal local or private host. Names are checked when they
/// resolve, see [`PublicResolver`].
fn checked_url(raw: &str, allow_private_hosts: bool) -> Result<Url, WebImportError> {
    let raw = raw.trim();
    if raw.is_empty() || raw.chars().count() > MAX_URL_CHARS {
        return Err(WebImportError::InvalidUrl(raw.chars().take(80).collect()));
    }
    let mut url = Url::parse(raw).map_err(|_| WebImportError::InvalidUrl(raw.to_owned()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(WebImportError::UnsupportedScheme(url.scheme().to_owned()));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(WebImportError::InvalidUrl(
            "网址里不能带用户名或密码".to_owned(),
        ));
    }
    url.set_fragment(None);
    let private = match url.host() {
        None => return Err(WebImportError::InvalidUrl(raw.to_owned())),
        Some(Host::Ipv4(ip)) => !is_public_ip(IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => !is_public_ip(IpAddr::V6(ip)),
        Some(Host::Domain(name)) => is_local_domain(name),
    };
    if private && !allow_private_hosts {
        return Err(WebImportError::PrivateHost(
            url.host_str().unwrap_or_default().to_owned(),
        ));
    }
    Ok(url)
}

/// Resolves names but drops loopback, LAN and link-local addresses, so a
/// public-looking name cannot point the request at the local network while
/// still working behind a desktop TUN proxy in Fake-IP mode (`198.18.0.0/15`).
struct PublicResolver;

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let host = name.as_str().to_owned();
            let resolved = tokio::net::lookup_host((host.as_str(), 0)).await?;
            let allowed = filter_resolved_addrs(&host, resolved);
            if allowed.is_empty() {
                return Err(format!("{host} 没有可访问的公网地址").into());
            }
            Ok(Box::new(allowed.into_iter()) as Addrs)
        })
    }
}

struct Fetched {
    final_url: Url,
    redirects: Vec<String>,
    status: u16,
    content_type: Option<String>,
    bytes: Vec<u8>,
}

struct Fetcher {
    client: reqwest::Client,
    allow_private_hosts: bool,
}

impl Fetcher {
    fn new(allow_private_hosts: bool) -> Result<Self, WebImportError> {
        let mut builder = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(REQUEST_TIMEOUT)
            .connect_timeout(Duration::from_secs(10));
        if !allow_private_hosts {
            builder = builder.dns_resolver(Arc::new(PublicResolver));
        }
        let client = builder
            .build()
            .map_err(|error| WebImportError::Request(error.to_string()))?;
        Ok(Self {
            client,
            allow_private_hosts,
        })
    }

    /// GET with every redirect target checked like the first address, and
    /// the body cut off at `max_bytes` (`None` when it is larger).
    async fn get(
        &self,
        url: &Url,
        accept: &str,
        max_bytes: usize,
    ) -> Result<(Fetched, bool), WebImportError> {
        let mut current = url.clone();
        let mut redirects = Vec::new();
        loop {
            let response = self
                .client
                .get(current.clone())
                .header(reqwest::header::ACCEPT, accept)
                .send()
                .await
                .map_err(|error| WebImportError::Request(request_reason(&error)))?;
            let status = response.status();
            if status.is_redirection() {
                let location = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or(WebImportError::HttpStatus(status.as_u16()))?;
                if redirects.len() >= MAX_REDIRECTS {
                    return Err(WebImportError::TooManyRedirects);
                }
                let next = current
                    .join(location)
                    .map_err(|_| WebImportError::InvalidUrl(location.to_owned()))?;
                current = checked_url(next.as_str(), self.allow_private_hosts)?;
                redirects.push(current.to_string());
                continue;
            }
            if !status.is_success() {
                return Err(WebImportError::HttpStatus(status.as_u16()));
            }
            let content_type = response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            let too_large_up_front = response
                .content_length()
                .is_some_and(|length| length > max_bytes as u64);
            let mut bytes = Vec::new();
            let mut complete = !too_large_up_front;
            if complete {
                let mut stream = response.bytes_stream();
                while let Some(chunk) = stream.next().await {
                    let chunk =
                        chunk.map_err(|error| WebImportError::Request(request_reason(&error)))?;
                    if bytes.len() + chunk.len() > max_bytes {
                        complete = false;
                        break;
                    }
                    bytes.extend_from_slice(&chunk);
                }
            }
            return Ok((
                Fetched {
                    final_url: current,
                    redirects,
                    status: status.as_u16(),
                    content_type,
                    bytes,
                },
                complete,
            ));
        }
    }
}

fn request_reason(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        return "请求超时".to_owned();
    }
    let mut reason = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(inner) = source {
        reason = inner.to_string();
        source = inner.source();
    }
    reason
}

fn mime_of(content_type: Option<&str>) -> Option<String> {
    content_type
        .and_then(|value| value.split(';').next())
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
}

fn charset_label(value: &str) -> Option<&str> {
    let lower = value.to_ascii_lowercase();
    let start = lower.find("charset=")? + "charset=".len();
    let rest = value[start..].trim_start_matches(['"', '\'', ' ']);
    let end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.')))
        .unwrap_or(rest.len());
    (end > 0).then(|| &rest[..end])
}

/// Decodes the response: BOM, then the header's charset, then a `<meta>`
/// charset near the top, else UTF-8.
fn decode_html(bytes: &[u8], content_type: Option<&str>) -> (String, &'static str) {
    let encoding = encoding_rs::Encoding::for_bom(bytes)
        .map(|(encoding, _)| encoding)
        .or_else(|| {
            content_type
                .and_then(charset_label)
                .and_then(|label| encoding_rs::Encoding::for_label(label.as_bytes()))
        })
        .or_else(|| {
            let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
            charset_label(&head)
                .and_then(|label| encoding_rs::Encoding::for_label(label.as_bytes()))
        })
        .unwrap_or(encoding_rs::UTF_8);
    let (text, used, _) = encoding.decode(bytes);
    (text.into_owned(), used.name())
}

/// The raster types the Reader shows, told from the bytes rather than the
/// header. SVG is left out: it can carry scripts and is not sanitized here.
fn sniff_image(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("image/png", "png"))
    } else if bytes.starts_with(b"\xFF\xD8\xFF") {
        Some(("image/jpeg", "jpg"))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(("image/gif", "gif"))
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some(("image/webp", "webp"))
    } else {
        None
    }
}

fn sha256_hex(parts: &[&[u8]]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update((part.len() as u64).to_le_bytes());
        hasher.update(part);
    }
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

struct FetchedImage {
    path: String,
    source_url: String,
    media_type: &'static str,
    bytes: Vec<u8>,
}

/// Everything a snapshot needs, fetched and checked, nothing stored yet.
struct PreparedSnapshot {
    requested_url: Url,
    page: Fetched,
    charset: &'static str,
    extracted: ExtractedPage,
    markdown: String,
    images: Vec<FetchedImage>,
    skipped: Vec<WebSnapshotSkippedResource>,
}

async fn prepare(
    raw_url: &str,
    options: WebImportOptions,
) -> Result<PreparedSnapshot, WebImportError> {
    let requested_url = checked_url(raw_url, options.allow_private_hosts)?;
    let fetcher = Fetcher::new(options.allow_private_hosts)?;
    let (page, complete) = fetcher
        .get(
            &requested_url,
            "text/html,application/xhtml+xml;q=0.9,*/*;q=0.1",
            MAX_PAGE_BYTES,
        )
        .await?;
    if !complete {
        return Err(WebImportError::PageTooLarge);
    }
    let mime = mime_of(page.content_type.as_deref());
    let looks_like_html = || {
        let head =
            String::from_utf8_lossy(&page.bytes[..page.bytes.len().min(1024)]).to_ascii_lowercase();
        head.contains("<!doctype html") || head.contains("<html")
    };
    match mime.as_deref() {
        Some("text/html" | "application/xhtml+xml") => {}
        None if looks_like_html() => {}
        other => {
            return Err(WebImportError::NotHtml(
                other.unwrap_or("未声明类型").to_owned(),
            ));
        }
    }
    let (html, charset) = decode_html(&page.bytes, page.content_type.as_deref());
    let extracted = extract::extract(&html, &page.final_url);
    let text_chars = extracted
        .render(|_| String::new())
        .chars()
        .filter(|c| c.is_alphanumeric())
        .count();
    let title_chars = extracted.title.as_deref().map_or(0, |title| {
        title.chars().filter(|c| c.is_alphanumeric()).count()
    });
    if !extracted.has_text() || text_chars.saturating_sub(title_chars) < MIN_TEXT_CHARS {
        return Err(WebImportError::NoStaticContent);
    }

    // Each distinct address is fetched once; a failed image is noted, not fatal.
    let mut images: Vec<FetchedImage> = Vec::new();
    let mut skipped = Vec::new();
    let mut slot_paths: Vec<Option<String>> = Vec::with_capacity(extracted.images.len());
    let mut by_url: std::collections::HashMap<String, Option<String>> = Default::default();
    let mut total_bytes = 0usize;
    for slot in &extracted.images {
        let mut skip = |reason: &str| {
            skipped.push(WebSnapshotSkippedResource {
                reference: slot.reference.chars().take(MAX_URL_CHARS).collect(),
                reason: reason.to_owned(),
            });
            None
        };
        let path = match &slot.url {
            None => skip("页面没有给出可下载的图片地址"),
            Some(url) => match by_url.get(url.as_str()) {
                Some(known) => known.clone(),
                None => {
                    let fetched = if by_url.len() >= MAX_IMAGES {
                        Err("页面图片超过数量上限".to_owned())
                    } else {
                        match checked_url(url.as_str(), options.allow_private_hosts) {
                            Err(error) => Err(error.to_string()),
                            Ok(url) => fetcher
                                .get(&url, "image/*", MAX_IMAGE_BYTES)
                                .await
                                .map_err(|error| error.to_string())
                                .and_then(|(image, complete)| {
                                    if !complete {
                                        return Err("图片超过 8 MiB".to_owned());
                                    }
                                    if total_bytes + image.bytes.len() > MAX_IMAGES_TOTAL_BYTES {
                                        return Err("页面图片总量超过上限".to_owned());
                                    }
                                    let (media_type, extension) = sniff_image(&image.bytes)
                                        .ok_or("不是可显示的 PNG / JPEG / GIF / WebP 图片")?;
                                    Ok((image.bytes, media_type, extension))
                                }),
                        }
                    };
                    let path = match fetched {
                        Ok((bytes, media_type, extension)) => {
                            total_bytes += bytes.len();
                            let digest = sha256_hex(&[&bytes]);
                            let path = format!("resources/{}.{extension}", &digest[..32]);
                            if !images.iter().any(|image| image.path == path) {
                                images.push(FetchedImage {
                                    path: path.clone(),
                                    source_url: url.to_string(),
                                    media_type,
                                    bytes,
                                });
                            }
                            Some(path)
                        }
                        Err(reason) => skip(&reason),
                    };
                    by_url.insert(url.to_string(), path.clone());
                    path
                }
            },
        };
        slot_paths.push(path);
    }

    let markdown = extracted.render(|index| {
        let slot = &extracted.images[index];
        let alt = escape_inline(&slot.alt);
        match &slot_paths[index] {
            Some(path) => format!("![{alt}]({path})"),
            None if alt.is_empty() => "*[图片未保存]*".to_owned(),
            None => format!("*[图片未保存：{alt}]*"),
        }
    });
    if markdown.len() > MAX_MARKDOWN_BYTES {
        return Err(WebImportError::MarkdownTooLarge);
    }
    Ok(PreparedSnapshot {
        requested_url,
        page,
        charset,
        extracted,
        markdown,
        images,
        skipped,
    })
}

/// What a curation item fetched for the shelf turned out to be.
pub(crate) enum ShelfFetch {
    /// An HTML page, reduced to its readable Markdown (images as alt text).
    Page {
        markdown: String,
        title: Option<String>,
        final_url: String,
    },
    /// Anything else (JSON, plain text, code, Markdown, PDF), byte for byte.
    Raw {
        bytes: Vec<u8>,
        content_type: Option<String>,
        final_url: String,
    },
}

/// `github.com/<owner>/<repo>/blob/<ref>/<path>` shows GitHub's page around
/// a file; the file itself is on `raw.githubusercontent.com`.
pub(crate) fn raw_file_url(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://github.com/")?;
    let mut parts = rest.splitn(4, '/');
    let (owner, repo, blob, tail) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    if blob != "blob" || owner.is_empty() || repo.is_empty() || tail.is_empty() {
        return None;
    }
    let tail = tail.split(['?', '#']).next()?;
    Some(format!(
        "https://raw.githubusercontent.com/{owner}/{repo}/{tail}"
    ))
}

/// Fetches one curation URL for the shelf (public hosts only): pages become
/// readable Markdown, every other type is kept as fetched.
pub(crate) async fn fetch_for_shelf(
    raw_url: &str,
    max_bytes: usize,
) -> Result<ShelfFetch, WebImportError> {
    fetch_for_shelf_with(raw_url, max_bytes, false).await
}

async fn fetch_for_shelf_with(
    raw_url: &str,
    max_bytes: usize,
    allow_private_hosts: bool,
) -> Result<ShelfFetch, WebImportError> {
    let target = raw_file_url(raw_url).unwrap_or_else(|| raw_url.to_owned());
    let url = checked_url(&target, allow_private_hosts)?;
    let fetcher = Fetcher::new(allow_private_hosts)?;
    let (fetched, complete) = tokio::time::timeout(
        TOTAL_TIMEOUT,
        fetcher.get(
            &url,
            "text/html,application/xhtml+xml;q=0.9,*/*;q=0.8",
            max_bytes,
        ),
    )
    .await
    .map_err(|_| WebImportError::Request("请求超时".to_owned()))??;
    if !complete {
        return Err(WebImportError::PageTooLarge);
    }
    let mime = mime_of(fetched.content_type.as_deref());
    let looks_like_html = || {
        let head = String::from_utf8_lossy(&fetched.bytes[..fetched.bytes.len().min(1024)])
            .to_ascii_lowercase();
        head.contains("<!doctype html") || head.contains("<html")
    };
    let html = match mime.as_deref() {
        Some("text/html" | "application/xhtml+xml") => true,
        None => looks_like_html(),
        _ => false,
    };
    let final_url = fetched.final_url.to_string();
    if !html {
        return Ok(ShelfFetch::Raw {
            bytes: fetched.bytes,
            content_type: fetched.content_type,
            final_url,
        });
    }
    let (page, _) = decode_html(&fetched.bytes, fetched.content_type.as_deref());
    let extracted = extract::extract(&page, &fetched.final_url);
    if !extracted.has_text() {
        return Err(WebImportError::NoStaticContent);
    }
    let markdown = extracted.render(|index| {
        let alt = escape_inline(&extracted.images[index].alt);
        if alt.is_empty() {
            "*[图片]*".to_owned()
        } else {
            format!("*[图片：{alt}]*")
        }
    });
    Ok(ShelfFetch::Page {
        markdown,
        title: extracted.title.clone(),
        final_url,
    })
}

fn display_title(prepared: &PreparedSnapshot) -> String {
    prepared
        .extracted
        .title
        .clone()
        .map(|title| title.chars().take(200).collect::<String>())
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| {
            let url = &prepared.page.final_url;
            format!("{}{}", url.host_str().unwrap_or_default(), url.path())
        })
}

impl DesktopService {
    /// Saves one static web page as a Markdown material with its images.
    ///
    /// The network part runs first and stores nothing; only a page that
    /// extracted to real text reaches the Artifact Pool.
    pub async fn import_web_page(
        &self,
        url: &str,
        options: WebImportOptions,
    ) -> Result<WebImportItem, DesktopServiceError> {
        let prepared = tokio::time::timeout(TOTAL_TIMEOUT, prepare(url, options))
            .await
            .map_err(|_| WebImportError::Request("请求超时".to_owned()))??;
        let service = self.clone();
        tokio::task::spawn_blocking(move || service.store_web_snapshot(prepared, options))
            .await
            .map_err(|error| WebImportError::Request(format!("入库任务失败：{error}")))?
    }

    fn store_web_snapshot(
        &self,
        prepared: PreparedSnapshot,
        options: WebImportOptions,
    ) -> Result<WebImportItem, DesktopServiceError> {
        let title = display_title(&prepared);
        let actor = || ActorRef::parse(IMPORT_ACTOR);
        let metadata = |media_type: &str, filename: Option<String>| {
            Ok::<_, DesktopServiceError>(ArtifactMetadata::new(
                None,
                MediaType::parse(media_type)?,
                filename,
                None,
                RightsRecord::new(RightsStatus::NotAssessed, vec![], None)?,
            ))
        };
        let mut pool = ArtifactPool::open(&self.workspace_root)?;
        let mut resources = Vec::with_capacity(prepared.images.len());
        for image in &prepared.images {
            let filename = image.path.rsplit('/').next().map(str::to_owned);
            let stored = pool.import_bytes(
                &image.bytes,
                metadata(image.media_type, filename)?,
                actor()?,
            )?;
            resources.push(WebSnapshotResource {
                path: image.path.clone(),
                artifact_id: stored.stable_id().as_str().to_owned(),
                source_url: image.source_url.clone(),
                media_type: image.media_type.to_owned(),
                byte_size: stored.byte_size(),
            });
        }
        let imported = pool.import_bytes(
            prepared.markdown.as_bytes(),
            metadata("text/markdown", Some(title.clone()))?,
            actor()?,
        )?;
        let outcome = match imported.outcome() {
            ArtifactImportOutcome::Inserted => PdfImportOutcome::Inserted,
            ArtifactImportOutcome::Deduplicated => PdfImportOutcome::Deduplicated,
        };
        let artifact_id = imported.stable_id().as_str().to_owned();
        let content_hash = imported.content_hash().as_str().to_owned();
        let byte_size = imported.byte_size();
        drop(pool);

        let origin = MaterialOrigin::WebExtract;
        let provenance_id = format!(
            "mathscape:material-provenance/sha256/{}",
            sha256_hex(&[
                artifact_id.as_bytes(),
                origin.as_str().as_bytes(),
                prepared.page.final_url.as_str().as_bytes(),
            ])
        );
        // Unchanged text from the same address: the first snapshot stands as it
        // is, and this response is not archived a second time.
        let known = SqliteArtifactStore::open(&self.workspace_root.join("mathscape.sqlite3"))?
            .list_material_provenance()?
            .into_iter()
            .find(|record| record.provenance_id == provenance_id);
        if let Some(detail) = known.as_ref().and_then(WebSnapshotDetail::of) {
            return Ok(WebImportItem {
                artifact_id,
                content_hash,
                byte_size,
                title,
                outcome,
                origin,
                detail,
            });
        }

        let mut pool = ArtifactPool::open(&self.workspace_root)?;
        let raw_html = if options.archive_raw_html {
            let stored = pool.import_bytes(
                &prepared.page.bytes,
                metadata("text/html", Some(format!("{title}.html")))?,
                actor()?,
            )?;
            Some(WebSnapshotRawHtml {
                artifact_id: stored.stable_id().as_str().to_owned(),
                content_hash: stored.content_hash().as_str().to_owned(),
                byte_size: stored.byte_size(),
            })
        } else {
            None
        };
        drop(pool);

        let fetched_at = canonical_sync_timestamp().as_str().to_owned();
        let detail = WebSnapshotDetail {
            schema: SNAPSHOT_SCHEMA.to_owned(),
            requested_url: prepared.requested_url.to_string(),
            final_url: prepared.page.final_url.to_string(),
            redirects: prepared.page.redirects.clone(),
            fetched_at: fetched_at.clone(),
            http_status: prepared.page.status,
            content_type: prepared.page.content_type.clone(),
            charset: prepared.charset.to_owned(),
            title: prepared.extracted.title.clone(),
            author: prepared.extracted.author.clone(),
            extractor: EXTRACTOR_VERSION.to_owned(),
            raw_html,
            resources,
            skipped_resources: prepared.skipped,
        };
        let mut store = SqliteArtifactStore::open(&self.workspace_root.join("mathscape.sqlite3"))?;
        let record = store.record_material_provenance(&RecordMaterialProvenanceInput {
            provenance_id,
            artifact_id: artifact_id.clone(),
            origin,
            original_filename: Some(title.clone()),
            detail_json: Some(
                serde_json::to_string(&detail)
                    .map_err(|error| WebImportError::Request(error.to_string()))?,
            ),
            recorded_at: fetched_at,
            recorded_by: IMPORT_ACTOR.to_owned(),
        })?;
        // Unchanged text from the same address: the first snapshot's record stands.
        let detail = WebSnapshotDetail::of(&record).unwrap_or(detail);

        Ok(WebImportItem {
            artifact_id,
            content_hash,
            byte_size,
            title,
            outcome,
            origin,
            detail,
        })
    }

    pub async fn import_web_page_with_snapshot(
        &self,
        url: &str,
        options: WebImportOptions,
    ) -> Result<WebImportResult, DesktopServiceError> {
        let imported = self.import_web_page(url, options).await?;
        Ok(WebImportResult {
            imported,
            snapshot: self.snapshot()?,
        })
    }
}

#[tauri::command]
pub(crate) async fn import_web_page(
    state: State<'_, DesktopState>,
    url: String,
) -> Result<WebImportResult, String> {
    let service = state.service();
    service
        .import_web_page_with_snapshot(&url, WebImportOptions::default())
        .await
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn shelf_fetch_keeps_json_raw_and_reduces_pages_to_markdown() {
        use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};
        let server = MockServer::start().await;
        Mock::given(path("/assets/benchmarks.json"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_raw(b"{\"acc\": 0.9}".to_vec(), "application/json"),
            )
            .mount(&server)
            .await;
        Mock::given(path("/post"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(
                b"<!doctype html><html><head><title>Weight Space</title></head><body><article><h1>Weight Space</h1><p>We scale attention by one over the square root of the key dimension so logits stay well conditioned.</p><img src=\"f.png\" alt=\"logits\"></article></body></html>".to_vec(),
                "text/html; charset=utf-8",
            ))
            .mount(&server)
            .await;
        match fetch_for_shelf_with(
            &format!("{}/assets/benchmarks.json", server.uri()),
            1 << 20,
            true,
        )
        .await
        .unwrap()
        {
            ShelfFetch::Raw {
                bytes,
                content_type,
                ..
            } => {
                assert_eq!(bytes, b"{\"acc\": 0.9}");
                assert_eq!(content_type.as_deref(), Some("application/json"));
            }
            ShelfFetch::Page { .. } => panic!("json is not a page"),
        }
        match fetch_for_shelf_with(&format!("{}/post", server.uri()), 1 << 20, true)
            .await
            .unwrap()
        {
            ShelfFetch::Page {
                markdown, title, ..
            } => {
                assert_eq!(title.as_deref(), Some("Weight Space"));
                assert!(
                    markdown.contains("square root of the key dimension"),
                    "{markdown}"
                );
                assert!(markdown.contains("*[图片：logits]*"), "{markdown}");
            }
            ShelfFetch::Raw { .. } => panic!("html is a page"),
        }
        // Too large is refused, not cut short; the app never reaches loopback.
        assert!(matches!(
            fetch_for_shelf_with(&format!("{}/post", server.uri()), 10, true).await,
            Err(WebImportError::PageTooLarge)
        ));
        assert!(matches!(
            fetch_for_shelf(&format!("{}/post", server.uri()), 1 << 20).await,
            Err(WebImportError::PrivateHost(_))
        ));
    }

    #[test]
    fn only_public_http_addresses_pass() {
        assert!(
            checked_url("https://example.org/a#frag", false)
                .is_ok_and(|url| url.fragment().is_none())
        );
        for blocked in [
            "http://127.0.0.1/",
            "http://localhost:8080/",
            "http://10.1.2.3/",
            "http://192.168.1.1/",
            "http://169.254.169.254/latest/meta-data",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[fd00::1]/",
            "http://printer.local/",
            "http://0.0.0.0/",
            "http://198.18.2.253/",
        ] {
            assert!(
                matches!(
                    checked_url(blocked, false),
                    Err(WebImportError::PrivateHost(_))
                ),
                "{blocked}"
            );
            assert!(checked_url(blocked, true).is_ok(), "{blocked}");
        }
        assert!(matches!(
            checked_url("file:///etc/passwd", true),
            Err(WebImportError::UnsupportedScheme(_))
        ));
        assert!(matches!(
            checked_url("https://user:pw@example.org/", true),
            Err(WebImportError::InvalidUrl(_))
        ));
        assert!(matches!(
            checked_url("not a url", true),
            Err(WebImportError::InvalidUrl(_))
        ));
    }

    #[test]
    fn charset_comes_from_header_then_meta() {
        let gbk = encoding_rs::GBK.encode("<p>线性代数</p>").0.into_owned();
        assert_eq!(
            decode_html(&gbk, Some("text/html; charset=GBK")).0,
            "<p>线性代数</p>"
        );
        let mut page = b"<meta charset=\"gb2312\">".to_vec();
        page.extend_from_slice(&gbk);
        assert!(
            decode_html(&page, Some("text/html"))
                .0
                .ends_with("<p>线性代数</p>")
        );
        assert_eq!(
            decode_html("<p>π</p>".as_bytes(), None),
            ("<p>π</p>".to_owned(), "UTF-8")
        );
    }

    #[test]
    fn images_are_told_from_their_bytes() {
        assert_eq!(
            sniff_image(b"\x89PNG\r\n\x1a\n...."),
            Some(("image/png", "png"))
        );
        assert_eq!(
            sniff_image(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"),
            None
        );
        assert_eq!(sniff_image(b"<html>"), None);
    }

    #[test]
    fn resolver_allows_tun_fake_ip_for_public_domains_only() {
        let fake = SocketAddr::from(([198, 18, 2, 253], 0));
        let public = SocketAddr::from(([185, 199, 108, 153], 0));
        let lan = SocketAddr::from(([192, 168, 1, 10], 0));
        let loopback = SocketAddr::from(([127, 0, 0, 1], 0));
        let metadata = SocketAddr::from(([169, 254, 169, 254], 0));

        assert_eq!(
            filter_resolved_addrs("rikiyat.github.io", [fake]),
            vec![fake]
        );
        assert_eq!(
            filter_resolved_addrs("rikiyat.github.io", [fake, public]),
            vec![public]
        );
        assert!(filter_resolved_addrs("rikiyat.github.io", [lan, loopback, metadata]).is_empty());
        assert!(filter_resolved_addrs("198.18.2.253", [fake]).is_empty());
        assert!(filter_resolved_addrs("localhost", [fake]).is_empty());
        assert!(filter_resolved_addrs("printer.local", [fake]).is_empty());
        assert!(filter_resolved_addrs("intranet", [fake]).is_empty());
    }
}
