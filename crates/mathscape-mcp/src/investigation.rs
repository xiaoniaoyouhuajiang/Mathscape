//! Investigation identity and the single `scope=investigation` projection.
//!
//! `graph.get`, `graph.neighborhood` (MCP) and the Desktop map all call
//! [`investigation_landscape`]: the accepted landscape with the
//! investigation's active `staged` versions overlaid. Nothing here writes;
//! staged objects never enter the accepted head, exports, default search or
//! the formal edit entry points.

use std::collections::BTreeMap;

use mathscape_domain::{
    ActorRef, EntityKind, LifecycleStatus, MapEditObject, RevisionId, StableId, UserChangeOperation,
};
use mathscape_orchestrator::change_set_plan::{
    InvestigationOverlay, StagedChangeSet, project_investigation,
};
use mathscape_store_sqlite::{
    LandscapeSnapshot, PendingChangeSet, ProposedChangeRecord, SearchCorpus, SearchSourceUnitRow,
    SourceMapSnapshot, SqliteArtifactStore, SqliteStoreError, StoredMapEndpoint, StoredMapObject,
    search_semantic_entity_row_from_payload,
};
use serde::Serialize;
use serde_json::{Value, json};

/// Stable dialogue target id for the mother (regular) workspace (FA-D1).
pub const WORKSPACE_DIALOGUE_ID: &str = "workspace";

/// Stable investigation id for the mother (regular) workspace's native Xiao-Pi
/// dialogue. Proposals staged here stay strictly `staged` until accepted.
pub const WORKSPACE_INVESTIGATION_ID: &str = "workspace:main";

/// Investigation id of a sandbox session. One sandbox session is one
/// investigation; dialogue threads are only provenance metadata.
pub fn sandbox_investigation_id(sandbox_session_id: &str) -> String {
    format!("sandbox:{sandbox_session_id}")
}

/// Investigation id of any dialogue target: `"workspace"` maps to
/// [`WORKSPACE_INVESTIGATION_ID`], and sandbox sessions map to `sandbox:{id}`.
pub fn dialogue_investigation_id(dialogue_id: &str) -> String {
    if dialogue_id == WORKSPACE_DIALOGUE_ID {
        WORKSPACE_INVESTIGATION_ID.to_owned()
    } else {
        sandbox_investigation_id(dialogue_id)
    }
}

/// Compiled operations stored on a version at propose time.
pub fn record_operations(record: &ProposedChangeRecord) -> Vec<UserChangeOperation> {
    serde_json::from_value(
        record
            .result
            .get("compiled_operations")
            .cloned()
            .unwrap_or_else(|| json!([])),
    )
    .unwrap_or_default()
}

pub fn staged_change_sets(versions: &[PendingChangeSet]) -> Vec<StagedChangeSet> {
    versions
        .iter()
        .map(|item| StagedChangeSet {
            change_set_id: item.record.change_set_id.clone(),
            version: item.record.version,
            state: item.record.state.clone(),
            operations: record_operations(&item.record),
            depends_on: item
                .dependencies
                .iter()
                .map(|dep| (dep.depends_on_change_set_id.clone(), dep.depends_on_version))
                .collect(),
        })
        .collect()
}

/// Projection metadata of one node or relation (`staged: true`).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct StagedMark {
    pub staged: bool,
    pub change_set_id: String,
    pub change_set_version: i64,
    /// Every staged version that creates or edits the object.
    pub change_sets: Vec<String>,
    /// Accepted revision a staged edit replaces (`None` for creations).
    pub replaces_revision: Option<String>,
}

/// An accepted object with mutually exclusive staged replacements; the
/// projection shows the accepted version.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct StagedConflictMark {
    pub object_id: String,
    pub change_sets: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct InvestigationMarks {
    pub staged: BTreeMap<String, StagedMark>,
    pub conflicts: Vec<StagedConflictMark>,
}

fn key_label((id, version): &(String, i64)) -> String {
    format!("{id}@{version}")
}

pub fn investigation_overlay(
    store: &SqliteArtifactStore,
    investigation_id: &str,
) -> Result<InvestigationOverlay, SqliteStoreError> {
    let versions = store.list_change_set_versions(investigation_id)?;
    let sets = staged_change_sets(&versions);
    let snapshot = store.map_edit_snapshot()?;
    let actor = ActorRef::parse("mathscape-investigation-projection")?;
    Ok(project_investigation(&snapshot, &sets, &actor))
}

fn stored_object(object: &MapEditObject) -> Option<(StoredMapObject, Vec<StoredMapEndpoint>)> {
    let kind: EntityKind = serde_json::from_value(Value::String(object.kind.clone())).ok()?;
    let lifecycle: LifecycleStatus =
        serde_json::from_value(Value::String(object.lifecycle.clone())).ok()?;
    let endpoints = object
        .endpoints
        .iter()
        .map(|endpoint| StoredMapEndpoint {
            role: endpoint.role().as_str().to_owned(),
            ordinal: endpoint.ordinal(),
            entity_id: endpoint.entity().clone(),
        })
        .collect();
    Some((
        StoredMapObject {
            stable_id: StableId::parse(object.object_id.clone()).ok()?,
            revision_id: RevisionId::parse(&object.revision).ok()?,
            kind,
            relation: !object.endpoints.is_empty(),
            payload: object.payload.clone(),
            lifecycle,
        },
        endpoints,
    ))
}

/// Overlays staged objects onto an accepted source map (replacing accepted
/// objects that a staged edit revises) and returns the marks.
pub fn overlay_source_map(
    source_map: &mut SourceMapSnapshot,
    overlay: &InvestigationOverlay,
) -> InvestigationMarks {
    let mut marks = InvestigationMarks::default();
    for staged in &overlay.objects {
        let Some((object, endpoints)) = stored_object(&staged.object) else {
            continue;
        };
        if let Some(position) = source_map
            .objects
            .iter()
            .position(|candidate| candidate.stable_id == object.stable_id)
        {
            source_map.objects[position] = object.clone();
        } else {
            source_map.objects.push(object.clone());
        }
        if object.relation {
            source_map
                .relation_endpoints
                .insert(object.stable_id.clone(), endpoints);
        }
        marks.staged.insert(
            staged.object.object_id.clone(),
            StagedMark {
                staged: true,
                change_set_id: staged.change_set_id.clone(),
                change_set_version: staged.version,
                change_sets: staged.change_sets.iter().map(key_label).collect(),
                replaces_revision: staged.replaces_revision.clone(),
            },
        );
    }
    marks.conflicts = overlay
        .conflicts
        .iter()
        .map(|conflict| StagedConflictMark {
            object_id: conflict.object_id.clone(),
            change_sets: conflict.change_sets.iter().map(key_label).collect(),
        })
        .collect();
    marks
}

/// The accepted landscape with the investigation overlay applied. This is
/// the one projection shared by MCP `graph.*` and the Desktop map.
pub fn investigation_landscape(
    store: &SqliteArtifactStore,
    investigation_id: &str,
) -> Result<(LandscapeSnapshot, InvestigationMarks), SqliteStoreError> {
    let landscape = store.landscape_snapshot()?;
    let overlay = investigation_overlay(store, investigation_id)?;
    let mut sources = landscape.sources().clone();
    let marks = overlay_source_map(&mut sources, &overlay);
    Ok((landscape.with_sources(sources), marks))
}

fn staged_source_unit_row(object: &MapEditObject) -> SearchSourceUnitRow {
    let inner = object.payload.get("payload").unwrap_or(&object.payload);
    let str_field = |key: &str| {
        inner
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let source_title = inner
        .get("source_title")
        .and_then(|title| title.get("text"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let source_labels = inner
        .get("source_labels")
        .and_then(Value::as_array)
        .map(|labels| {
            labels
                .iter()
                .filter_map(|label| label.get("text").and_then(Value::as_str))
                .map(str::trim)
                .filter(|label| !label.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    SearchSourceUnitRow {
        object_id: object.object_id.clone(),
        lifecycle: object.lifecycle.clone(),
        unit_kind: str_field("kind"),
        display_title: str_field("display_title"),
        source_title,
        source_labels,
    }
}

/// Overlays active staged versions of `investigation_id` onto an accepted
/// [`SearchCorpus`], so `workspace.search` with `scope="investigation"` can
/// find theories, shared objects and source units staged earlier in the same
/// investigation.
pub fn overlay_search_corpus(corpus: &mut SearchCorpus, overlay: &InvestigationOverlay) {
    for staged in &overlay.objects {
        let obj = &staged.object;
        match obj.kind.as_str() {
            "SourceSemanticUnit" => {
                let row = staged_source_unit_row(obj);
                if let Some(pos) = corpus
                    .source_units
                    .iter()
                    .position(|existing| existing.object_id == obj.object_id)
                {
                    corpus.source_units[pos] = row;
                } else {
                    corpus.source_units.push(row);
                }
            }
            "SemanticEntity" => {
                let row = search_semantic_entity_row_from_payload(
                    obj.object_id.clone(),
                    obj.lifecycle.clone(),
                    &obj.payload,
                    mathscape_domain::DisplayLang::Zh,
                );
                if let Some(pos) = corpus
                    .semantic_entities
                    .iter()
                    .position(|existing| existing.object_id == obj.object_id)
                {
                    corpus.semantic_entities[pos] = row;
                } else {
                    corpus.semantic_entities.push(row);
                }
            }
            "RepresentationCore" => {
                let mut row = search_semantic_entity_row_from_payload(
                    obj.object_id.clone(),
                    obj.lifecycle.clone(),
                    &obj.payload,
                    mathscape_domain::DisplayLang::Zh,
                );
                if row.semantic_kind.is_none() {
                    row.semantic_kind = Some("representation_core".into());
                }
                if let Some(pos) = corpus
                    .representation_cores
                    .iter()
                    .position(|existing| existing.object_id == obj.object_id)
                {
                    corpus.representation_cores[pos] = row;
                } else {
                    corpus.representation_cores.push(row);
                }
            }
            "Transport" | "Macro" => {
                let default_kind = if obj.kind == "Transport" {
                    "transport"
                } else {
                    "macro"
                };
                let mut row = search_semantic_entity_row_from_payload(
                    obj.object_id.clone(),
                    obj.lifecycle.clone(),
                    &obj.payload,
                    mathscape_domain::DisplayLang::Zh,
                );
                if row.semantic_kind.is_none() {
                    row.semantic_kind = Some(default_kind.into());
                }
                let target = if obj.kind == "Transport" {
                    &mut corpus.transports
                } else {
                    &mut corpus.macros
                };
                if let Some(pos) = target
                    .iter()
                    .position(|existing| existing.object_id == obj.object_id)
                {
                    target[pos] = row;
                } else {
                    target.push(row);
                }
            }
            _ => {}
        }
    }
}
