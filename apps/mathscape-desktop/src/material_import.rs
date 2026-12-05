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
use mathscape_domain::{ActorRef, MediaType, RightsRecord, RightsStatus};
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
        let source_path = source_path.as_ref();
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
            detail_json: None,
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

async fn import_on_worker(
    service: DesktopService,
    source_paths: Vec<PathBuf>,
) -> Result<MarkdownImportBatch, String> {
    tauri::async_runtime::spawn_blocking(move || service.import_markdown_files(&source_paths))
        .await
        .map_err(|error| format!("Markdown import worker failed: {error}"))?
        .map_err(|error| error.to_string())
}
