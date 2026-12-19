//! Lightweight rows for workspace search (N3d).
//!
//! `read_search_corpus` reads only identifiers, names and the few context
//! fields a result row needs, for every searchable type, inside ONE read
//! transaction so the groups are mutually consistent. It deliberately does not
//! build the landscape / desktop snapshot: no payload bodies, endpoints,
//! locations or manifests are loaded. Scoring lives in `mathscape-query`.
//!
//! Extension point: a new searchable type (for example semantic-layer
//! entities) adds one `Vec<...Row>` section here, read in the same
//! transaction, plus a provider in `mathscape_query::search`.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

use crate::{SqliteArtifactStore, SqliteStoreError};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchCorpus {
    pub notes: Vec<SearchNoteRow>,
    pub snapshots: Vec<SearchSnapshotRow>,
    pub artifacts: Vec<SearchArtifactRow>,
    pub source_units: Vec<SearchSourceUnitRow>,
    #[serde(default)]
    pub semantic_entities: Vec<SearchSemanticEntityRow>,
    #[serde(default)]
    pub representation_cores: Vec<SearchSemanticEntityRow>,
    #[serde(default)]
    pub transports: Vec<SearchSemanticEntityRow>,
    #[serde(default)]
    pub macros: Vec<SearchSemanticEntityRow>,
    /// Registered canonical markdown lineages (the same rows the map folds),
    /// so the material provider collapses folded snapshots into one hit.
    #[serde(default)]
    pub canonical_markdown: Vec<mathscape_domain::CanonicalMarkdownView>,
    /// Shelved problem-dossier files and rendered `INDEX.md` summaries under `shelf/`.
    #[serde(default)]
    pub shelf_items: Vec<SearchShelfRow>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchShelfRow {
    pub shelf_path: String,
    pub inquiry_id: Option<String>,
    pub inquiry_text: Option<String>,
    pub title: String,
    pub reason: String,
    pub focus: Option<String>,
    pub media: String,
    #[serde(default)]
    pub is_index: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchNoteRow {
    pub document_id: String,
    pub title: String,
    pub trashed: bool,
    /// Unix milliseconds; 0 when never recorded.
    pub last_used_at: i64,
}

/// Only named snapshots are searchable.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchSnapshotRow {
    pub snapshot_id: String,
    pub artifact_id: String,
    pub document_id: String,
    pub through_seq: u64,
    pub label: String,
    pub created_at: String,
    pub note_title: String,
    pub note_trashed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchArtifactRow {
    pub artifact_id: String,
    pub media_type: String,
    pub original_filename: Option<String>,
    pub lifecycle: String,
    /// File names of the inputs of conversions that produced this artifact.
    pub origin_filenames: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchSourceUnitRow {
    pub object_id: String,
    pub lifecycle: String,
    pub unit_kind: Option<String>,
    pub display_title: Option<String>,
    pub source_title: Option<String>,
    pub source_labels: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchSemanticEntityRow {
    pub object_id: String,
    pub lifecycle: String,
    pub semantic_kind: Option<String>,
    pub plain_label: Option<String>,
    /// Name to show for the current display language.
    pub display_label: Option<String>,
    pub preferred_labels: Vec<String>,
    pub aliases: Vec<String>,
    pub mathlib_decl: Option<String>,
    pub home_theory_id: Option<String>,
}

fn unsigned(value: i64, column: usize) -> rusqlite::Result<u64> {
    u64::try_from(value).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(column, value))
}

fn notes(connection: &Connection) -> Result<Vec<SearchNoteRow>, SqliteStoreError> {
    let mut statement = connection.prepare(
        "SELECT document_id,title,lifecycle,last_used_at FROM ink_documents ORDER BY document_id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(SearchNoteRow {
            document_id: row.get(0)?,
            title: row.get(1)?,
            trashed: row.get::<_, String>(2)? == "trashed",
            last_used_at: row.get(3)?,
        })
    })?;
    rows.collect::<Result<_, _>>().map_err(Into::into)
}

fn snapshots(connection: &Connection) -> Result<Vec<SearchSnapshotRow>, SqliteStoreError> {
    let mut statement = connection.prepare(
        "SELECT s.snapshot_id,s.artifact_id,s.document_id,s.through_seq,s.label,s.created_at,
                d.title,d.lifecycle
         FROM ink_snapshots s JOIN ink_documents d ON d.document_id=s.document_id
         WHERE s.label IS NOT NULL
         ORDER BY s.snapshot_id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(SearchSnapshotRow {
            snapshot_id: row.get(0)?,
            artifact_id: row.get(1)?,
            document_id: row.get(2)?,
            through_seq: unsigned(row.get(3)?, 3)?,
            label: row.get(4)?,
            created_at: row.get(5)?,
            note_title: row.get(6)?,
            note_trashed: row.get::<_, String>(7)? == "trashed",
        })
    })?;
    rows.collect::<Result<_, _>>().map_err(Into::into)
}

fn artifacts(connection: &Connection) -> Result<Vec<SearchArtifactRow>, SqliteStoreError> {
    let mut origins: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut statement = connection.prepare(
        "SELECT DISTINCT o.artifact_id, r.original_filename
         FROM conversion_endpoints o
         JOIN conversion_endpoints i
           ON i.run_id=o.run_id AND i.revision_id=o.revision_id AND i.role='input'
         JOIN artifacts a ON a.artifact_id=i.artifact_id
         JOIN artifact_revisions r ON r.artifact_id=a.artifact_id AND r.revision_id=a.current_revision
         WHERE o.role='output' AND r.original_filename IS NOT NULL
         ORDER BY o.artifact_id, r.original_filename",
    )?;
    for row in statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get(1)?)))? {
        let (artifact, filename) = row?;
        origins.entry(artifact).or_default().push(filename);
    }
    drop(statement);
    let mut statement = connection.prepare(
        "SELECT a.artifact_id, r.media_type, r.original_filename, r.lifecycle
         FROM artifacts a
         JOIN artifact_revisions r ON r.artifact_id=a.artifact_id AND r.revision_id=a.current_revision
         ORDER BY a.artifact_id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, String>(3)?,
        ))
    })?;
    let mut result = Vec::new();
    for row in rows {
        let (artifact_id, media_type, original_filename, lifecycle) = row?;
        result.push(SearchArtifactRow {
            origin_filenames: origins.remove(&artifact_id).unwrap_or_default(),
            artifact_id,
            media_type,
            original_filename,
            lifecycle,
        });
    }
    Ok(result)
}

fn text(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn source_units(connection: &Connection) -> Result<Vec<SearchSourceUnitRow>, SqliteStoreError> {
    // Only the name fields are extracted; bodies stay in SQLite. Stored
    // payloads may wrap the unit in a `payload` envelope.
    let mut statement = connection.prepare(
        "SELECT o.object_id, r.lifecycle,
                COALESCE(json_extract(r.payload_json,'$.payload.kind'), json_extract(r.payload_json,'$.kind')),
                COALESCE(json_extract(r.payload_json,'$.payload.display_title'), json_extract(r.payload_json,'$.display_title')),
                COALESCE(json_extract(r.payload_json,'$.payload.source_title.text'), json_extract(r.payload_json,'$.source_title.text')),
                COALESCE(json_extract(r.payload_json,'$.payload.source_labels'), json_extract(r.payload_json,'$.source_labels'))
         FROM map_objects o
         JOIN map_object_revisions r ON r.object_id=o.object_id AND r.revision_id=o.current_revision
         WHERE o.entity_kind='SourceSemanticUnit' AND o.object_shape='entity'
         ORDER BY o.object_id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, Option<String>>(4)?,
            row.get::<_, Option<String>>(5)?,
        ))
    })?;
    let mut result = Vec::new();
    for row in rows {
        let (object_id, lifecycle, unit_kind, display_title, source_title, labels) = row?;
        let source_labels = match labels {
            Some(json) => serde_json::from_str::<Value>(&json)?
                .as_array()
                .map(|labels| {
                    labels
                        .iter()
                        .filter_map(|label| label.get("text").and_then(Value::as_str))
                        .map(str::trim)
                        .filter(|label| !label.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            None => vec![],
        };
        result.push(SearchSourceUnitRow {
            object_id,
            lifecycle,
            unit_kind,
            display_title: text(display_title),
            source_title: text(source_title),
            source_labels,
        });
    }
    Ok(result)
}

pub fn search_semantic_entity_row_from_payload(
    object_id: String,
    lifecycle: String,
    payload: &Value,
    lang: mathscape_domain::DisplayLang,
) -> SearchSemanticEntityRow {
    let inner = payload.get("payload").unwrap_or(payload);
    let str_field = |key: &str| {
        inner
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    // Display-language labels first, so search titles match map display.
    let preferred_labels = mathscape_domain::preferred_labels_for(inner, lang);
    let display_label = mathscape_domain::semantic_display_label(inner, lang);
    let mut aliases: Vec<String> = inner
        .get("aliases")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|alias| !alias.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    // Hook E-H2: index method_pattern / Macro trigger_cues as retrieval aliases without
    // changing the SearchCorpus schema.
    for ptr in ["/method_pattern/trigger_cues", "/trigger_cues"] {
        if let Some(cues) = inner.pointer(ptr).and_then(Value::as_array) {
            for cue in cues {
                if let Some(text) = cue
                    .get("text")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                    && !aliases.iter().any(|existing| existing == text)
                {
                    aliases.push(text.to_owned());
                }
            }
        }
    }
    let mathlib_decl = inner
        .get("mathlib_baseline")
        .and_then(|baseline| baseline.get("decl"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|decl| !decl.is_empty())
        .map(str::to_owned);
    SearchSemanticEntityRow {
        object_id,
        lifecycle,
        semantic_kind: str_field("semantic_kind"),
        plain_label: str_field("plain_label").or_else(|| str_field("label")),
        display_label,
        preferred_labels,
        aliases,
        mathlib_decl,
        home_theory_id: str_field("home_theory"),
    }
}

fn semantic_rows_by_kind(
    connection: &Connection,
    entity_kind: &str,
    default_semantic_kind: Option<&str>,
    lang: mathscape_domain::DisplayLang,
) -> Result<Vec<SearchSemanticEntityRow>, SqliteStoreError> {
    let mut statement = connection.prepare(
        "SELECT o.object_id, r.lifecycle, r.payload_json
         FROM map_objects o
         JOIN map_object_revisions r ON r.object_id=o.object_id AND r.revision_id=o.current_revision
         WHERE o.entity_kind=?1 AND o.object_shape='entity'
         ORDER BY o.object_id",
    )?;
    let rows = statement.query_map([entity_kind], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let mut result = Vec::new();
    for row in rows {
        let (object_id, lifecycle, payload_json) = row?;
        let payload: Value = serde_json::from_str(&payload_json)?;
        let mut entry =
            search_semantic_entity_row_from_payload(object_id, lifecycle, &payload, lang);
        if entry.semantic_kind.is_none()
            && let Some(kind) = default_semantic_kind
        {
            entry.semantic_kind = Some(kind.to_owned());
        }
        result.push(entry);
    }
    Ok(result)
}

fn shelf_items(connection: &Connection) -> Result<Vec<SearchShelfRow>, SqliteStoreError> {
    let mut by_path: BTreeMap<String, SearchShelfRow> = BTreeMap::new();
    let mut statement = connection.prepare(
        "SELECT ci.shelf_path, cr.inquiry_id, i.text, ci.title, ci.locator, ci.reason, ci.focus, ci.media
         FROM curation_items ci
         JOIN curation_requests cr ON cr.request_id = ci.request_id
         LEFT JOIN inquiries i ON i.inquiry_id = cr.inquiry_id
         WHERE ci.state = 'shelved' AND ci.shelf_path IS NOT NULL
         ORDER BY COALESCE(ci.decided_at, ci.created_at) DESC, ci.item_id DESC",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, String>(5)?,
            row.get::<_, Option<String>>(6)?,
            row.get::<_, String>(7)?,
        ))
    })?;
    for row in rows {
        let (shelf_path, inquiry_id, inquiry_text, title, locator, reason, focus, media) = row?;
        if by_path.contains_key(&shelf_path) {
            continue;
        }
        let fallback_name = shelf_path
            .rsplit('/')
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or(&locator)
            .to_owned();
        let display_title = text(title).unwrap_or(fallback_name);
        by_path.insert(
            shelf_path.clone(),
            SearchShelfRow {
                shelf_path,
                inquiry_id,
                inquiry_text: text(inquiry_text),
                title: display_title,
                reason: reason.trim().to_owned(),
                focus: text(focus),
                media,
                is_index: false,
            },
        );
    }
    drop(statement);

    let mut index_stmt = connection.prepare(
        "SELECT cr.index_shelf_path, cr.inquiry_id, i.text, cr.summary, cr.reason
         FROM curation_requests cr
         LEFT JOIN inquiries i ON i.inquiry_id = cr.inquiry_id
         WHERE cr.index_shelf_path IS NOT NULL
         ORDER BY COALESCE(cr.finished_at, cr.created_at) DESC, cr.request_id DESC",
    )?;
    let index_rows = index_stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, String>(4)?,
        ))
    })?;
    for row in index_rows {
        let (shelf_path, inquiry_id, inquiry_text, summary, reason) = row?;
        if by_path.contains_key(&shelf_path) {
            continue;
        }
        let inquiry_text = text(inquiry_text);
        let summary_text = text(summary).unwrap_or_else(|| reason.trim().to_owned());
        by_path.insert(
            shelf_path.clone(),
            SearchShelfRow {
                shelf_path,
                inquiry_id,
                inquiry_text,
                title: "INDEX.md".to_owned(),
                reason: summary_text,
                focus: None,
                media: "markdown".to_owned(),
                is_index: true,
            },
        );
    }
    Ok(by_path.into_values().collect())
}

impl SqliteArtifactStore {
    /// Every searchable row, read in one transaction (N3d).
    pub fn read_search_corpus(
        &self,
        lang: mathscape_domain::DisplayLang,
    ) -> Result<SearchCorpus, SqliteStoreError> {
        let transaction = self.connection.unchecked_transaction()?;
        let corpus = SearchCorpus {
            notes: notes(&transaction)?,
            snapshots: snapshots(&transaction)?,
            artifacts: artifacts(&transaction)?,
            source_units: source_units(&transaction)?,
            semantic_entities: semantic_rows_by_kind(&transaction, "SemanticEntity", None, lang)?,
            representation_cores: semantic_rows_by_kind(
                &transaction,
                "RepresentationCore",
                Some("representation_core"),
                lang,
            )?,
            transports: semantic_rows_by_kind(&transaction, "Transport", Some("transport"), lang)?,
            macros: semantic_rows_by_kind(&transaction, "Macro", Some("macro"), lang)?,
            canonical_markdown: crate::canonical_markdown::list_canonical_markdown(&transaction)?,
            shelf_items: shelf_items(&transaction)?,
        };
        transaction.commit()?;
        Ok(corpus)
    }
}
