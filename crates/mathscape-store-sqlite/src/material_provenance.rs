//! How a managed material entered the workspace (`material_provenance`,
//! migration 0028).
//!
//! Identical bytes share one content-addressed artifact, so the artifact row
//! cannot say who brought them in. Each arrival keeps its own record here.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::SqliteStoreError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialOrigin {
    UserImport,
    WebExtract,
    AgentGenerated,
}

impl MaterialOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UserImport => "user_import",
            Self::WebExtract => "web_extract",
            Self::AgentGenerated => "agent_generated",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, SqliteStoreError> {
        match raw {
            "user_import" => Ok(Self::UserImport),
            "web_extract" => Ok(Self::WebExtract),
            "agent_generated" => Ok(Self::AgentGenerated),
            other => Err(SqliteStoreError::InvalidStoredValue {
                field: "material_provenance.origin",
                value: other.to_owned(),
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialProvenanceRecord {
    pub provenance_id: String,
    pub artifact_id: String,
    pub origin: MaterialOrigin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_filename: Option<String>,
    /// Origin-specific fields as JSON (a web extract keeps its snapshot
    /// manifest here); `None` for origins that need none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_json: Option<String>,
    pub recorded_at: String,
    pub recorded_by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordMaterialProvenanceInput {
    pub provenance_id: String,
    pub artifact_id: String,
    pub origin: MaterialOrigin,
    pub original_filename: Option<String>,
    pub detail_json: Option<String>,
    pub recorded_at: String,
    pub recorded_by: String,
}

pub(crate) fn validate_schema(connection: &Connection) -> Result<(), SqliteStoreError> {
    let exists: Option<i64> = connection
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'material_provenance'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Err(SqliteStoreError::MissingSchemaObject {
            object_kind: "table",
            name: "material_provenance",
        });
    }
    connection.prepare(
        "SELECT provenance_id, artifact_id, origin, original_filename, detail_json, recorded_at, recorded_by
         FROM material_provenance LIMIT 0",
    )?;
    Ok(())
}

/// Records one arrival. The same artifact arriving again the same way under
/// the same filename returns the existing record instead of a duplicate.
///
/// A web extract is identified by its `provenance_id` alone (the caller
/// derives it from the artifact and the page URL), so the same text saved
/// from two addresses keeps two records even when the titles match.
pub(crate) fn record(
    connection: &mut Connection,
    input: &RecordMaterialProvenanceInput,
) -> Result<MaterialProvenanceRecord, SqliteStoreError> {
    let transaction = connection.transaction()?;
    let existing = if input.origin == MaterialOrigin::WebExtract {
        transaction
            .query_row(
                "SELECT provenance_id, artifact_id, origin, original_filename, detail_json, recorded_at, recorded_by
                 FROM material_provenance
                 WHERE provenance_id = ?1",
                params![input.provenance_id],
                row_fields,
            )
            .optional()?
    } else {
        transaction
            .query_row(
                "SELECT provenance_id, artifact_id, origin, original_filename, detail_json, recorded_at, recorded_by
                 FROM material_provenance
                 WHERE artifact_id = ?1 AND origin = ?2 AND original_filename IS ?3
                 ORDER BY rowid ASC
                 LIMIT 1",
                params![
                    input.artifact_id,
                    input.origin.as_str(),
                    input.original_filename
                ],
                row_fields,
            )
            .optional()?
    };
    if let Some(fields) = existing {
        return into_record(fields);
    }
    transaction.execute(
        "INSERT INTO material_provenance
            (provenance_id, artifact_id, origin, original_filename, detail_json, recorded_at, recorded_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            input.provenance_id,
            input.artifact_id,
            input.origin.as_str(),
            input.original_filename,
            input.detail_json,
            input.recorded_at,
            input.recorded_by
        ],
    )?;
    transaction.commit()?;
    Ok(MaterialProvenanceRecord {
        provenance_id: input.provenance_id.clone(),
        artifact_id: input.artifact_id.clone(),
        origin: input.origin,
        original_filename: input.original_filename.clone(),
        detail_json: input.detail_json.clone(),
        recorded_at: input.recorded_at.clone(),
        recorded_by: input.recorded_by.clone(),
    })
}

pub(crate) fn list(
    connection: &Connection,
) -> Result<Vec<MaterialProvenanceRecord>, SqliteStoreError> {
    let mut statement = connection.prepare(
        "SELECT provenance_id, artifact_id, origin, original_filename, detail_json, recorded_at, recorded_by
         FROM material_provenance
         ORDER BY rowid ASC",
    )?;
    let rows = statement.query_map([], row_fields)?;
    rows.map(|row| into_record(row?)).collect()
}

type RowFields = (
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    String,
    String,
);

fn row_fields(row: &rusqlite::Row<'_>) -> rusqlite::Result<RowFields> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
    ))
}

fn into_record(fields: RowFields) -> Result<MaterialProvenanceRecord, SqliteStoreError> {
    let (
        provenance_id,
        artifact_id,
        origin,
        original_filename,
        detail_json,
        recorded_at,
        recorded_by,
    ) = fields;
    Ok(MaterialProvenanceRecord {
        provenance_id,
        artifact_id,
        origin: MaterialOrigin::parse(&origin)?,
        original_filename,
        detail_json,
        recorded_at,
        recorded_by,
    })
}
