//! Local Markdown files as managed reading material.
//!
//! The picked or dropped file is copied into the content-addressed Artifact
//! Pool as `text/markdown` with no conversion run, so the Reader, block
//! selection and NoteLinks treat it like any other Markdown snapshot. How it
//! arrived is kept in `material_provenance`, apart from the artifact row.

use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use mathscape_artifact::{ArtifactImportOutcome, ArtifactMetadata, ArtifactPool};
use mathscape_domain::{
    ActorRef, AnchoredMarkdown, ByteRange, DiscoveryUnitKind, ImpactPlanStatus, LayoutKind,
    MarkdownLocator, MediaType, RightsRecord, RightsStatus, SourceSpanDraft, SourceUnitDraft,
    SpanGranularity, StableId, UnitCompleteness, UserChangeOperation, UserChangeRequest,
};
use mathscape_orchestrator::MAX_MARKDOWN_BYTES;
use mathscape_store_sqlite::{
    MaterialOrigin, MaterialProvenanceRecord, RecordMaterialProvenanceInput, SqliteArtifactStore,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::{
    DesktopService, DesktopServiceError, DesktopSnapshot, DesktopState, PdfImportOutcome,
    canonical_sync_timestamp,
};

const MARKDOWN_MEDIA_TYPE: &str = "text/markdown";
const MARKDOWN_EXTENSIONS: [&str; 2] = ["md", "markdown"];
const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";
const IMPORT_ACTOR: &str = "mathscape-desktop";

/// One provenance record joined with what the material list needs to show.
#[derive(Clone, Debug, Serialize)]
pub struct MaterialSummary {
    artifact_id: String,
    filename: Option<String>,
    media_type: String,
    origin: MaterialOrigin,
    recorded_at: String,
    /// The page a web extract was saved from (after redirects).
    #[serde(skip_serializing_if = "Option::is_none")]
    source_url: Option<String>,
}

impl MaterialSummary {
    pub fn source_url(&self) -> Option<&str> {
        self.source_url.as_deref()
    }

    pub fn artifact_id(&self) -> &str {
        &self.artifact_id
    }

    pub fn filename(&self) -> Option<&str> {
        self.filename.as_deref()
    }

    pub fn origin(&self) -> MaterialOrigin {
        self.origin
    }
}

pub(crate) fn material_summaries(
    records: Vec<MaterialProvenanceRecord>,
    media_type_of: impl Fn(&str) -> Option<String>,
) -> Vec<MaterialSummary> {
    records
        .into_iter()
        .filter_map(|record| {
            let media_type = media_type_of(&record.artifact_id)?;
            let source_url =
                crate::web_snapshot::WebSnapshotDetail::of(&record).map(|detail| detail.final_url);
            Some(MaterialSummary {
                source_url,
                artifact_id: record.artifact_id,
                filename: record.original_filename,
                media_type,
                origin: record.origin,
                recorded_at: record.recorded_at,
            })
        })
        .collect()
}

#[derive(Clone, Debug, Serialize)]
pub struct MarkdownImportItem {
    artifact_id: String,
    content_hash: String,
    byte_size: u64,
    filename: String,
    outcome: PdfImportOutcome,
    origin: MaterialOrigin,
}

impl MarkdownImportItem {
    pub fn artifact_id(&self) -> &str {
        &self.artifact_id
    }

    pub fn filename(&self) -> &str {
        &self.filename
    }

    pub fn outcome(&self) -> PdfImportOutcome {
        self.outcome
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct MarkdownImportFailure {
    filename: String,
    reason: String,
}

impl MarkdownImportFailure {
    pub fn filename(&self) -> &str {
        &self.filename
    }

    pub fn reason(&self) -> &str {
        &self.reason
    }
}

/// Result of one pick or drop. Each file stands alone: a rejected file never
/// keeps the others out, and leaves no artifact or provenance record behind.
#[derive(Debug, Serialize)]
pub struct MarkdownImportBatch {
    imported: Vec<MarkdownImportItem>,
    failed: Vec<MarkdownImportFailure>,
    snapshot: DesktopSnapshot,
}

#[derive(Debug, Serialize)]
pub struct MarkdownOutlineResult {
    pub artifact_id: String,
    pub created_units: usize,
    pub skipped_existing: usize,
    pub total_units: usize,
    pub snapshot: DesktopSnapshot,
}

impl MarkdownImportBatch {
    pub fn imported(&self) -> &[MarkdownImportItem] {
        &self.imported
    }

    pub fn failed(&self) -> &[MarkdownImportFailure] {
        &self.failed
    }

    pub fn snapshot(&self) -> &DesktopSnapshot {
        &self.snapshot
    }
}

impl DesktopService {
    /// Copies one local `.md` / `.markdown` file into the workspace.
    ///
    /// The bytes are read once, checked (size, UTF-8, not blank) and stored
    /// from memory, so what was checked is what is kept. A leading UTF-8 BOM
    /// is dropped; nothing else is rewritten. Only the filename is recorded,
    /// never the source path, and the source file is not needed afterwards.
    pub fn import_markdown(
        &self,
        source_path: impl AsRef<Path>,
    ) -> Result<MarkdownImportItem, DesktopServiceError> {
        self.import_markdown_detailed(source_path.as_ref(), None)
    }

    /// [`Self::import_markdown`] with a provenance detail (e.g. curation).
    pub(crate) fn import_markdown_detailed(
        &self,
        source_path: &Path,
        detail: Option<serde_json::Value>,
    ) -> Result<MarkdownImportItem, DesktopServiceError> {
        let filename = source_path
            .file_name()
            .and_then(|value| value.to_str())
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| DesktopServiceError::InvalidFilename(source_path.to_owned()))?
            .to_owned();
        let is_markdown_extension = source_path
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| {
                MARKDOWN_EXTENSIONS
                    .iter()
                    .any(|extension| value.eq_ignore_ascii_case(extension))
            });
        if !is_markdown_extension {
            return Err(DesktopServiceError::UnsupportedMarkdownImportType(
                source_path.to_owned(),
            ));
        }
        let bytes = read_bounded(source_path)?;
        let bytes = bytes.strip_prefix(UTF8_BOM).unwrap_or(&bytes);
        let text = std::str::from_utf8(bytes)
            .map_err(|_| DesktopServiceError::MarkdownNotUtf8(source_path.to_owned()))?;
        if text.trim().is_empty() {
            return Err(DesktopServiceError::MarkdownEmpty(source_path.to_owned()));
        }
        self.store_markdown_bytes(bytes, filename, detail)
    }

    /// Records one more arrival of an existing artifact (e.g. a curated PDF
    /// or web page) with its detail.
    pub(crate) fn record_provenance(
        &self,
        artifact_id: &str,
        origin: MaterialOrigin,
        filename: &str,
        detail: serde_json::Value,
    ) -> Result<(), DesktopServiceError> {
        let mut store = SqliteArtifactStore::open(&self.workspace_root.join("mathscape.sqlite3"))?;
        store.record_material_provenance(&RecordMaterialProvenanceInput {
            provenance_id: provenance_id(artifact_id, origin, &format!("{filename}\u{0}{detail}")),
            artifact_id: artifact_id.to_owned(),
            origin,
            original_filename: Some(filename.to_owned()),
            detail_json: Some(detail.to_string()),
            recorded_at: canonical_sync_timestamp().as_str().to_owned(),
            recorded_by: IMPORT_ACTOR.to_owned(),
        })?;
        Ok(())
    }

    /// Stores checked Markdown bytes as a managed artifact and records how
    /// they arrived (`detail` carries e.g. the curation request and source).
    pub(crate) fn store_markdown_bytes(
        &self,
        bytes: &[u8],
        filename: String,
        detail: Option<serde_json::Value>,
    ) -> Result<MarkdownImportItem, DesktopServiceError> {
        let metadata = ArtifactMetadata::new(
            None,
            MediaType::parse(MARKDOWN_MEDIA_TYPE)?,
            Some(filename.clone()),
            None,
            RightsRecord::new(RightsStatus::NotAssessed, vec![], None)?,
        );
        let mut pool = ArtifactPool::open(&self.workspace_root)?;
        let imported = pool.import_bytes(bytes, metadata, ActorRef::parse(IMPORT_ACTOR)?)?;
        let outcome = match imported.outcome() {
            ArtifactImportOutcome::Inserted => PdfImportOutcome::Inserted,
            ArtifactImportOutcome::Deduplicated => PdfImportOutcome::Deduplicated,
        };
        let artifact_id = imported.stable_id().as_str().to_owned();
        let content_hash = imported.content_hash().as_str().to_owned();
        let byte_size = imported.byte_size();
        drop(pool);

        let origin = MaterialOrigin::UserImport;
        let mut store = SqliteArtifactStore::open(&self.workspace_root.join("mathscape.sqlite3"))?;
        store.record_material_provenance(&RecordMaterialProvenanceInput {
            provenance_id: provenance_id(&artifact_id, origin, &filename),
            artifact_id: artifact_id.clone(),
            origin,
            original_filename: Some(filename.clone()),
            detail_json: detail.map(|detail| detail.to_string()),
            recorded_at: canonical_sync_timestamp().as_str().to_owned(),
            recorded_by: IMPORT_ACTOR.to_owned(),
        })?;

        Ok(MarkdownImportItem {
            artifact_id,
            content_hash,
            byte_size,
            filename,
            outcome,
            origin,
        })
    }

    /// Imports a local code or plain-text file as Managed Markdown: a title,
    /// a line saying where it came from, and the content in a fenced block
    /// (a notebook is unrolled cell by cell). The original path, hash and the
    /// line offset of the fenced content go into the provenance detail.
    pub fn import_text_snapshot(
        &self,
        source_path: impl AsRef<Path>,
        detail: Option<serde_json::Value>,
    ) -> Result<MarkdownImportItem, DesktopServiceError> {
        let source_path = source_path.as_ref();
        let filename = source_path
            .file_name()
            .and_then(|value| value.to_str())
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| DesktopServiceError::InvalidFilename(source_path.to_owned()))?
            .to_owned();
        let extension = source_path
            .extension()
            .and_then(|value| value.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if text_language(&extension).is_none() {
            return Err(DesktopServiceError::UnsupportedMarkdownImportType(
                source_path.to_owned(),
            ));
        }
        let bytes = read_bounded(source_path)?;
        let bytes = bytes.strip_prefix(UTF8_BOM).unwrap_or(&bytes);
        let text = std::str::from_utf8(bytes)
            .map_err(|_| DesktopServiceError::MarkdownNotUtf8(source_path.to_owned()))?;
        if text.trim().is_empty() {
            return Err(DesktopServiceError::MarkdownEmpty(source_path.to_owned()));
        }
        let (markdown, line_offset) = text_snapshot_markdown(&filename, &extension, text);
        if markdown.len() > MAX_MARKDOWN_BYTES {
            return Err(DesktopServiceError::MarkdownTooLarge(
                source_path.to_owned(),
            ));
        }
        let mut detail = detail.unwrap_or_else(|| serde_json::json!({}));
        detail["text_snapshot"] = serde_json::json!({
            "source_extension": extension,
            "source_sha256": Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>(),
            "line_offset": line_offset,
        });
        self.store_markdown_bytes(markdown.as_bytes(), format!("{filename}.md"), Some(detail))
    }

    /// The one entry behind both the file picker and drag-and-drop.
    pub fn import_markdown_files(
        &self,
        source_paths: &[PathBuf],
    ) -> Result<MarkdownImportBatch, DesktopServiceError> {
        let mut imported = Vec::new();
        let mut failed = Vec::new();
        for source_path in source_paths {
            match self.import_markdown(source_path) {
                Ok(item) => imported.push(item),
                Err(error) => failed.push(MarkdownImportFailure {
                    filename: source_path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| source_path.display().to_string()),
                    reason: error.to_string(),
                }),
            }
        }
        Ok(MarkdownImportBatch {
            imported,
            failed,
            snapshot: self.snapshot()?,
        })
    }

    /// Deterministically scaffolds chapter/section `SourceSemanticUnit`s from a
    /// Markdown (or web-extract) artifact's headings so it can enter Study Mode
    /// immediately without waiting for LLM discovery. Idempotent on repeated runs.
    pub fn scaffold_markdown_outline(
        &self,
        artifact_id: &str,
    ) -> Result<MarkdownOutlineResult, String> {
        let stable_artifact = StableId::parse(artifact_id).map_err(|e| e.to_string())?;
        let doc = self.markdown_document(artifact_id, None)?;
        let store = SqliteArtifactStore::open(&self.workspace_root.join("mathscape.sqlite3"))
            .map_err(|e| e.to_string())?;
        let fallback_title = store
            .list_material_provenance()
            .ok()
            .and_then(|records| {
                records
                    .into_iter()
                    .find(|record| record.artifact_id == artifact_id)
                    .and_then(|record| record.original_filename)
            })
            .unwrap_or_else(|| "全文".to_owned());
        let sections = extract_markdown_outline_sections(&doc, &fallback_title);
        if sections.is_empty() {
            return Err("文档内容为空，无法生成章节骨架".to_owned());
        }

        let map_snapshot = store.map_edit_snapshot().map_err(|e| e.to_string())?;
        let active_ids: std::collections::HashSet<&str> = map_snapshot
            .objects
            .iter()
            .filter(|obj| obj.lifecycle == "active")
            .map(|obj| obj.object_id.as_str())
            .collect();

        let mut span_ids = Vec::with_capacity(sections.len());
        let mut unit_ids = Vec::with_capacity(sections.len());
        for section in &sections {
            let hash = outline_item_hash(
                artifact_id,
                section.byte_start,
                section.byte_end,
                &section.title,
            );
            span_ids.push(format!("mathscape:source-span/outline-{hash}"));
            unit_ids.push(format!("mathscape:source-unit/outline-{hash}"));
        }

        let mut operations = Vec::new();
        let mut created_units = 0usize;
        let mut skipped_existing = 0usize;
        for (idx, section) in sections.iter().enumerate() {
            let span_id = &span_ids[idx];
            let unit_id = &unit_ids[idx];
            if active_ids.contains(unit_id.as_str()) {
                skipped_existing += 1;
                continue;
            }
            if !active_ids.contains(span_id.as_str()) {
                let byte_range = ByteRange::new(section.byte_start as u64, section.byte_end as u64)
                    .map_err(|e| e.to_string())?;
                operations.push(UserChangeOperation::CreateSourceSpan {
                    object_id: span_id.clone(),
                    draft: SourceSpanDraft {
                        granularity: SpanGranularity::Block,
                        layout: if section.from_heading {
                            LayoutKind::Heading
                        } else {
                            LayoutKind::Other
                        },
                        page: None,
                        bounding_boxes: Vec::new(),
                        marker_block_ids: section.block_ids.clone(),
                        markdown: Some(MarkdownLocator::new(
                            stable_artifact.clone(),
                            byte_range,
                            None,
                        )),
                        exact_text_artifact: None,
                        normalized_text_hash: None,
                    },
                });
            }
            let parent = section.parent_index.map(|p| unit_ids[p].clone());
            operations.push(UserChangeOperation::CreateSourceUnit {
                object_id: unit_id.clone(),
                draft: SourceUnitDraft {
                    kind: DiscoveryUnitKind::Section,
                    display_title: Some(section.title.clone()),
                    parent,
                    source_spans: vec![span_id.clone()],
                    completeness: UnitCompleteness::Complete,
                    local_references: vec![],
                },
            });
            created_units += 1;
        }

        if !operations.is_empty() {
            let req_hash = outline_item_hash(
                artifact_id,
                created_units,
                sections.len(),
                map_snapshot.base_commit.as_deref().unwrap_or("root"),
            );
            let request = UserChangeRequest {
                request_id: format!("mathscape:change-request/outline-{req_hash}"),
                base_commit: map_snapshot.base_commit,
                reason: "按 Markdown 标题生成章节骨架".to_owned(),
                operations,
            };
            let plan = crate::map_edit::plan(self, request.clone())?;
            if plan.status != ImpactPlanStatus::Ready {
                let detail = plan
                    .diagnostics
                    .iter()
                    .map(|d| d.message.as_str())
                    .collect::<Vec<_>>()
                    .join("；");
                return Err(format!("生成章节骨架受阻：{detail}"));
            }
            crate::map_edit::commit(self, request, plan.plan_fingerprint)?;
        }

        Ok(MarkdownOutlineResult {
            artifact_id: artifact_id.to_owned(),
            created_units,
            skipped_existing,
            total_units: sections.len(),
            snapshot: self.snapshot().map_err(|e| e.to_string())?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OutlineSection {
    title: String,
    level: u8,
    byte_start: usize,
    byte_end: usize,
    block_ids: Vec<String>,
    parent_index: Option<usize>,
    from_heading: bool,
}

fn outline_item_hash(artifact_id: &str, start: usize, end: usize, title: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(artifact_id.as_bytes());
    hasher.update([0]);
    hasher.update((start as u64).to_le_bytes());
    hasher.update((end as u64).to_le_bytes());
    hasher.update(title.as_bytes());
    hasher
        .finalize()
        .iter()
        .take(12)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn clean_heading_title(raw: &str) -> String {
    let mut text = raw.trim().trim_start_matches('#').trim();
    text = text.trim_end_matches('#').trim();
    // Unwrap simple Markdown links `[label](url)` -> `label`.
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        if let Some(close) = after_open.find("](") {
            let label = &after_open[..close];
            let after_mid = &after_open[close + 2..];
            if let Some(end_paren) = after_mid.find(')') {
                out.push_str(label);
                rest = &after_mid[end_paren + 1..];
                continue;
            }
        }
        out.push('[');
        rest = after_open;
    }
    out.push_str(rest);
    let cleaned = out
        .replace("**", "")
        .replace("__", "")
        .replace(['`', '*'], "");
    cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(120)
        .collect()
}

fn parse_atx_heading(slice: &str) -> Option<(u8, String)> {
    let first_line = slice.lines().find(|line| !line.trim().is_empty())?.trim();
    let hashes = first_line.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let title = clean_heading_title(&first_line[hashes..]);
    (!title.is_empty()).then_some((hashes as u8, title))
}

fn extract_markdown_outline_sections(
    doc: &AnchoredMarkdown,
    fallback_title: &str,
) -> Vec<OutlineSection> {
    let source_len = doc.source.len();
    if source_len == 0 || doc.blocks.is_empty() {
        return Vec::new();
    }
    let mut headings: Vec<(u8, usize, String)> = Vec::new();
    for block in &doc.blocks {
        if block.kind != "heading" {
            continue;
        }
        let start = block.range.start as usize;
        let end = block.range.end as usize;
        let Some(slice) = doc.source.get(start..end) else {
            continue;
        };
        if let Some((level, title)) = parse_atx_heading(slice) {
            headings.push((level, start, title));
        }
    }

    // If the document has a single top-level H1 title plus deeper headings,
    // use H2..H4 as the spine so the H1 doesn't duplicate the artifact header.
    let h1_count = headings.iter().filter(|(lvl, _, _)| *lvl == 1).count();
    let has_deeper = headings.iter().any(|(lvl, _, _)| *lvl >= 2 && *lvl <= 4);
    let min_level = if h1_count <= 1 && has_deeper { 2 } else { 1 };
    let selected: Vec<(u8, usize, String)> = headings
        .into_iter()
        .filter(|(lvl, _, _)| *lvl >= min_level && *lvl <= 4)
        .collect();

    if selected.is_empty() {
        let mut end = source_len;
        while end > 1 && doc.source.as_bytes()[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
        let block_ids: Vec<String> = doc.blocks.iter().map(|b| b.id.clone()).collect();
        let title = clean_heading_title(fallback_title);
        return vec![OutlineSection {
            title: if title.is_empty() {
                "全文".to_owned()
            } else {
                title
            },
            level: 1,
            byte_start: (doc.blocks[0].range.start as usize).min(end.saturating_sub(1)),
            byte_end: end,
            block_ids,
            parent_index: None,
            from_heading: false,
        }];
    }

    let mut sections: Vec<OutlineSection> = Vec::with_capacity(selected.len());
    let mut stack: Vec<(u8, usize)> = Vec::new();
    for (idx, (level, byte_start, title)) in selected.iter().enumerate() {
        while stack
            .last()
            .is_some_and(|(prev_lvl, _)| *prev_lvl >= *level)
        {
            stack.pop();
        }
        let parent_index = stack.last().map(|(_, parent_idx)| *parent_idx);
        stack.push((*level, idx));

        let raw_end = selected[idx + 1..]
            .iter()
            .find(|(next_lvl, _, _)| *next_lvl <= *level)
            .map(|(_, start, _)| *start)
            .unwrap_or(source_len);
        let mut byte_end = raw_end.min(source_len);
        while byte_end > *byte_start + 1
            && doc.source.as_bytes()[byte_end - 1].is_ascii_whitespace()
        {
            byte_end -= 1;
        }
        if byte_end <= *byte_start {
            byte_end = (*byte_start + 1).min(source_len);
        }

        let mut block_ids: Vec<String> = doc
            .blocks
            .iter()
            .filter(|b| {
                let b_start = b.range.start as usize;
                b_start >= *byte_start && b_start < byte_end
            })
            .map(|b| b.id.clone())
            .collect();
        if block_ids.is_empty()
            && let Some(block) = doc
                .blocks
                .iter()
                .find(|b| b.range.start as usize == *byte_start)
        {
            block_ids.push(block.id.clone());
        }
        if block_ids.is_empty() {
            block_ids.push(doc.blocks[0].id.clone());
        }

        sections.push(OutlineSection {
            title: title.clone(),
            level: *level,
            byte_start: *byte_start,
            byte_end,
            block_ids,
            parent_index,
            from_heading: true,
        });
    }
    sections
}

/// Fence language of a supported code / plain-text extension.
pub(crate) fn text_language(extension: &str) -> Option<&'static str> {
    mathscape_store_sqlite::text_fence_language(extension)
}

/// A fence longer than any backtick run in `text`.
fn fence_for(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for ch in text.chars() {
        run = if ch == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    "`".repeat((longest + 1).max(3))
}

/// The Markdown body of a text snapshot and the line number (1-based) at
/// which the source's first line sits inside it (0 for notebooks, which are
/// re-flowed by cell).
pub(crate) fn text_snapshot_markdown(
    filename: &str,
    extension: &str,
    text: &str,
) -> (String, usize) {
    let language = text_language(extension).unwrap_or("text");
    if extension == "ipynb"
        && let Ok(notebook) = serde_json::from_str::<serde_json::Value>(text)
        && let Some(cells) = notebook["cells"].as_array()
    {
        let language = notebook["metadata"]["kernelspec"]["language"]
            .as_str()
            .or(notebook["metadata"]["language_info"]["name"].as_str())
            .unwrap_or(language)
            .to_owned();
        let mut out = format!("# {filename}\n\n> 代码快照（notebook，按单元格展开，输出已省略）\n");
        for (index, cell) in cells.iter().enumerate() {
            let source = match &cell["source"] {
                serde_json::Value::Array(lines) => lines
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .collect::<String>(),
                serde_json::Value::String(source) => source.clone(),
                _ => String::new(),
            };
            if source.trim().is_empty() {
                continue;
            }
            out.push('\n');
            if cell["cell_type"] == "markdown" {
                out.push_str(source.trim_end());
                out.push('\n');
            } else {
                let fence = fence_for(&source);
                out.push_str(&format!(
                    "<!-- cell {} -->\n{fence}{language}\n{}\n{fence}\n",
                    index + 1,
                    source.trim_end()
                ));
            }
        }
        return (out, 0);
    }
    let fence = fence_for(text);
    let header = format!(
        "# {filename}\n\n> 代码快照（原文件行号从围栏内第 1 行起算）\n\n{fence}{language}\n"
    );
    let line_offset = header.lines().count() + 1;
    (
        format!("{header}{}\n{fence}\n", text.trim_end_matches(['\n', '\r'])),
        line_offset,
    )
}

fn read_bounded(source_path: &Path) -> Result<Vec<u8>, DesktopServiceError> {
    let read_error = |error: std::io::Error| DesktopServiceError::MarkdownUnreadable {
        path: source_path.to_owned(),
        reason: error.to_string(),
    };
    let metadata = fs::metadata(source_path).map_err(read_error)?;
    if !metadata.is_file() {
        return Err(DesktopServiceError::MarkdownUnreadable {
            path: source_path.to_owned(),
            reason: "不是普通文件".to_owned(),
        });
    }
    // The BOM is dropped before storing, so it does not count against the limit.
    let limit = (MAX_MARKDOWN_BYTES + UTF8_BOM.len()) as u64;
    let mut bytes = Vec::new();
    fs::File::open(source_path)
        .map_err(read_error)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(read_error)?;
    let stored_len = bytes.strip_prefix(UTF8_BOM).unwrap_or(&bytes).len();
    if stored_len > MAX_MARKDOWN_BYTES {
        return Err(DesktopServiceError::MarkdownTooLarge(
            source_path.to_owned(),
        ));
    }
    Ok(bytes)
}

fn provenance_id(artifact_id: &str, origin: MaterialOrigin, filename: &str) -> String {
    let mut hasher = Sha256::new();
    for part in [artifact_id, origin.as_str(), filename] {
        hasher.update((part.len() as u64).to_le_bytes());
        hasher.update(part.as_bytes());
    }
    let digest = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!("mathscape:material-provenance/sha256/{digest}")
}

#[tauri::command]
pub(crate) async fn choose_and_import_markdown(
    app: AppHandle,
    state: State<'_, DesktopState>,
) -> Result<Option<MarkdownImportBatch>, String> {
    let selected = app
        .dialog()
        .file()
        .add_filter("Markdown", &MARKDOWN_EXTENSIONS)
        .blocking_pick_files();
    let Some(selected) = selected else {
        return Ok(None);
    };
    let source_paths = selected
        .into_iter()
        .map(|file| file.into_path())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("selected file is not a local path: {error}"))?;
    import_on_worker(state.service(), source_paths)
        .await
        .map(Some)
}

/// Drag-and-drop: the webview hands over the dropped paths.
#[tauri::command]
pub(crate) async fn import_markdown_files(
    state: State<'_, DesktopState>,
    paths: Vec<String>,
) -> Result<MarkdownImportBatch, String> {
    let source_paths = paths.into_iter().map(PathBuf::from).collect();
    import_on_worker(state.service(), source_paths).await
}

#[tauri::command]
pub(crate) async fn scaffold_markdown_outline(
    state: State<'_, DesktopState>,
    artifact_id: String,
) -> Result<MarkdownOutlineResult, String> {
    let service = state.service();
    tauri::async_runtime::spawn_blocking(move || service.scaffold_markdown_outline(&artifact_id))
        .await
        .map_err(|error| format!("outline scaffold worker failed: {error}"))?
}

async fn import_on_worker(
    service: DesktopService,
    source_paths: Vec<PathBuf>,
) -> Result<MarkdownImportBatch, String> {
    tauri::async_runtime::spawn_blocking(move || service.import_markdown_files(&source_paths))
        .await
        .map_err(|error| format!("Markdown import worker failed: {error}"))?
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mathscape_orchestrator::anchor_markdown;

    #[test]
    fn hidden_materials_leave_the_map_unless_map_objects_cite_them() {
        let dir = tempfile::tempdir().unwrap();
        let service = DesktopService::open_with_credential_store(
            dir.path().join("ws"),
            std::sync::Arc::new(mathscape_llm::MemoryCredentialResolver::default()),
        )
        .unwrap();
        let file = |name: &str, body: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, body).unwrap();
            path
        };
        let loose = service
            .import_markdown(file("loose.md", "# Fragment\n\nA page nobody cites.\n"))
            .unwrap()
            .artifact_id()
            .to_owned();
        let cited = service
            .import_markdown(file("cited.md", "# Notes\n\n## Lemma\n\nBody.\n"))
            .unwrap()
            .artifact_id()
            .to_owned();
        service.scaffold_markdown_outline(&cited).unwrap();
        let on_map = |snapshot: &DesktopSnapshot, id: &str| {
            snapshot
                .landscape_graph
                .nodes()
                .iter()
                .any(|node| node.domain_id().is_some_and(|d| d.as_str() == id))
        };
        let before = service.snapshot().unwrap();
        assert!(on_map(&before, &loose));
        let after = service
            .hide_materials(std::slice::from_ref(&loose))
            .unwrap();
        assert!(!on_map(&after, &loose));
        assert!(after.materials().iter().all(|m| m.artifact_id() != loose));
        assert_eq!(after.hidden_materials, vec![loose.clone()]);
        // Cited by scaffolded units: refused, nothing hidden.
        assert!(
            service
                .hide_materials(std::slice::from_ref(&cited))
                .unwrap_err()
                .contains("引用")
        );
        assert!(on_map(&service.snapshot().unwrap(), &cited));
        let restored = service.restore_hidden_materials().unwrap();
        assert!(on_map(&restored, &loose));
        assert!(restored.hidden_materials.is_empty());
    }

    #[test]
    fn text_snapshots_fence_code_keep_line_offsets_and_unroll_notebooks() {
        let (md, offset) = text_snapshot_markdown("attn.py", "py", "x = 1\ny = \"```\"\n\n");
        // The fence outgrows backtick runs in the content.
        assert!(
            md.contains("````python\nx = 1\ny = \"```\"\n````\n"),
            "{md}"
        );
        assert_eq!(md.lines().nth(offset - 1), Some("x = 1"));
        let notebook = r##"{"metadata":{"kernelspec":{"language":"julia"}},"cells":[
            {"cell_type":"markdown","source":["# Softmax\n","why divide by $\\sqrt d$"]},
            {"cell_type":"code","source":"softmax(x) = exp.(x) ./ sum(exp.(x))","outputs":[{"text":"skip"}]},
            {"cell_type":"code","source":[]}]}"##;
        let (md, offset) = text_snapshot_markdown("attn.ipynb", "ipynb", notebook);
        assert_eq!(offset, 0);
        assert!(md.contains("why divide by $\\sqrt d$"), "{md}");
        assert!(md.contains("<!-- cell 2 -->\n```julia\nsoftmax(x)"), "{md}");
        assert!(!md.contains("skip") && !md.contains("cell 3"), "{md}");
        assert_eq!(text_language("exe"), None);
    }

    #[test]
    fn extracts_nested_heading_sections_and_skips_single_h1_title() {
        let md = "# Main Paper\n\nIntro paragraph.\n\n## Section A\n\nBody A.\n\n### Experiment 1\n\nExp 1.\n\n### Experiment 2\n\nExp 2.\n\n## Section B\n\nBody B.\n";
        let doc = anchor_markdown(
            StableId::parse("mathscape:artifact/sha256/0123456789abcdef").unwrap(),
            None,
            md.to_owned(),
        )
        .unwrap();
        let sections = extract_markdown_outline_sections(&doc, "Main Paper");
        let titles: Vec<&str> = sections.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(
            titles,
            vec!["Section A", "Experiment 1", "Experiment 2", "Section B"]
        );
        assert_eq!(sections[0].parent_index, None);
        assert_eq!(sections[1].parent_index, Some(0));
        assert_eq!(sections[2].parent_index, Some(0));
        assert_eq!(sections[3].parent_index, None);
        assert!(sections.iter().all(|s| !s.block_ids.is_empty()));
        assert!(sections[0].byte_end <= sections[3].byte_start);
    }

    #[test]
    fn falls_back_to_single_section_when_markdown_has_no_headings() {
        let md = "Just a note without headings.\n\nAnother paragraph.\n";
        let doc = anchor_markdown(
            StableId::parse("mathscape:artifact/sha256/fedcba9876543210").unwrap(),
            None,
            md.to_owned(),
        )
        .unwrap();
        let sections = extract_markdown_outline_sections(&doc, "note.md");
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].title, "note.md");
        assert!(!sections[0].from_heading);
        assert_eq!(sections[0].block_ids.len(), 2);
    }
}
