//! Desktop commands for the user's own learning questions (learner layer,
//! docs/proposals/inquiry-anchored-learning-map-v0.1.md §2).
//!
//! Inquiries are user-owned notebook state: only these Desktop commands
//! create, rewrite or close them; agents read them with `inquiry.list` and
//! cite them in `propose_changes.serves`. Proposals that serve no inquiry
//! leave exploration records that the user can attach here.
//!
//! Demonstration receipts (§4) are the user's own: recorded, self-assessed
//! and withdrawn only here. An inquiry is marked answered only through
//! [`resolve`], which needs a receipt the user self-assessed `understood`.
//!
//! Every command may name an investigation (a live sandbox session reviewed
//! from the dialogue dock); its workspace is then used, as for change sets.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mathscape_domain::{DisplayLang, LifecycleStatus};
use mathscape_scene::{MathSceneStore, MathSketchStore, StoredMathScene, StoredMathSketch};
use mathscape_store_sqlite::{
    CurationDossier, CurationItem, CurationItemState, Inquiry, InquiryAnchor, InquiryLink,
    InquiryLinkOrigin, InquiryMode, InquiryMountedRoot, InquiryReceipt, InquiryStatus,
    InquiryUpdate, NewInquiry, NewReceipt, ProposalServes, ReceiptSource, ReceiptUpdate,
    SqliteArtifactStore, StoredMapObject,
};
use mathscape_tool_sage::{
    SageBackendKind, SageExactness, SageProbePurpose, SageProbeReceipt, SageProbeStatus,
    SageReceiptStore,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::State;

use crate::DesktopState;
use crate::change_sets::{blocking, workspace_for};
use crate::sandbox::SandboxState;

const ACTOR: &str = "mathscape-desktop-user";
const TITLE_CHARS: usize = 120;

fn now() -> String {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!("unix:{}.{:09}", duration.as_secs(), duration.subsec_nanos())
}

fn open_store(root: &Path) -> Result<SqliteArtifactStore, String> {
    SqliteArtifactStore::open(&root.join("mathscape.sqlite3")).map_err(|error| error.to_string())
}

/// A change set as the inquiry board shows it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LinkedChangeSet {
    pub change_set_id: String,
    pub investigation_id: String,
    /// First characters of the active version's rationale.
    pub title: String,
    /// Active version state (`staged`, `blocked`, `accepted`, …); `None` when unknown.
    pub state: Option<String>,
    pub origin: InquiryLinkOrigin,
    pub recorded_at: String,
    /// Map object ids the active version creates, edits or retires (staged
    /// creations keep their ids when accepted), plus every item an earlier
    /// version already wrote into the map; drives the inquiry map lens.
    pub objects: Vec<String>,
    /// The subset already accepted into the map, across all versions. Only
    /// these can be covered by a receipt (expansion flow v0.2, V1).
    pub accepted_objects: Vec<String>,
}

/// An accepted map object as the inquiry board names it: the receipt cover
/// picker offers these, and covered objects show whether they moved on.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MapObjectBrief {
    pub object_id: String,
    pub label: String,
    /// Entity kind, e.g. `SemanticEntity`, `SourceSemanticUnit`, `Alignment`.
    pub kind: String,
    pub current_revision: String,
    /// The current revision is deprecated, superseded or rejected.
    pub retired: bool,
}

/// Aggregated curation dossier & shelved files for one inquiry (available
/// whether the inquiry is `open` or already resolved `answered`).
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InquiryMaterialsView {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index_shelf_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dossier: Option<CurationDossier>,
    pub items: Vec<CurationItem>,
}

/// Lightweight summary of a persisted interactive sketch anchored to an inquiry.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InquirySketchSummary {
    pub sketch_id: String,
    pub title: String,
    pub summary: String,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sage_receipt_ref: Option<String>,
}

/// Active read-only mounted local root anchored to an inquiry, with a live
/// directory-existence health flag.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InquiryMountedRootView {
    #[serde(flatten)]
    pub mount: InquiryMountedRoot,
    pub exists: bool,
    /// True when this read-only root is inherited from the parent inquiry (D21).
    #[serde(default)]
    pub inherited: bool,
}

/// Lightweight summary of a persisted declarative Math Scene (`scene.propose`)
/// anchored to an inquiry.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InquirySceneSummary {
    pub scene_id: String,
    pub kind: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sage_receipt_ref: Option<String>,
}

/// Lightweight summary of a persisted SageMath / SymPy probe receipt
/// (`sage.probe`) anchored to an inquiry.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InquirySageSummary {
    pub receipt_id: String,
    pub purpose: SageProbePurpose,
    pub status: SageProbeStatus,
    pub exactness: SageExactness,
    pub backend_kind: SageBackendKind,
    pub assertion_count: usize,
    pub passed_count: usize,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InquiryView {
    #[serde(flatten)]
    pub inquiry: Inquiry,
    pub serving: Vec<LinkedChangeSet>,
    /// The user's live (not withdrawn) receipts, oldest first.
    pub receipts: Vec<InquiryReceipt>,
    /// Accepted objects of this question (serving proposals and map anchors,
    /// source spans left out) and every object its receipts cover.
    pub objects: Vec<MapObjectBrief>,
    /// Shelved curation files & structured dossier anchored to this question.
    pub materials: InquiryMaterialsView,
    /// Active problem-level read-only mounted local directories.
    #[serde(default)]
    pub mounted_roots: Vec<InquiryMountedRootView>,
    /// Persisted interactive sketches (`sketch.propose`) anchored to this question.
    #[serde(default)]
    pub sketches: Vec<InquirySketchSummary>,
    /// Persisted declarative Math Scenes (`scene.propose`) anchored to this question.
    #[serde(default)]
    pub scenes: Vec<InquirySceneSummary>,
    /// Persisted Sage/SymPy probe receipts (`sage.probe`) anchored to this question.
    #[serde(default)]
    pub sage_probes: Vec<InquirySageSummary>,
}

/// An ink snapshot a handwritten receipt can cite.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptInkChoice {
    pub snapshot_id: String,
    pub document_id: String,
    pub document_title: String,
    pub label: Option<String>,
    pub created_at: String,
}

/// An exploration record: a change set that serves no inquiry yet.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExplorationView {
    #[serde(flatten)]
    pub change_set: LinkedChangeSet,
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InquiryBoard {
    pub inquiries: Vec<InquiryView>,
    pub explorations: Vec<ExplorationView>,
    /// Newest first.
    pub ink_snapshots: Vec<ReceiptInkChoice>,
}

/// One inquiry a change set serves, for the review page header.
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ServedInquiry {
    pub inquiry_id: String,
    /// `None` when the id names no inquiry (the proposal is then blocked).
    pub text: Option<String>,
    pub refined_text: Option<String>,
    pub mode: Option<InquiryMode>,
    pub status: Option<InquiryStatus>,
    /// `proposal` (declared in `serves`) or `user` (attached in Desktop).
    pub origin: String,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ServesView {
    /// The proposal declares no inquiry (`"exploration"` or no `serves`).
    pub exploration: bool,
    pub inquiries: Vec<ServedInquiry>,
}

/// What one change set version serves: its declared `serves` plus the
/// user's attachments.
pub fn serves_view(
    proposal: &serde_json::Value,
    change_set_id: &str,
    inquiries: &BTreeMap<String, Inquiry>,
    links: &[InquiryLink],
) -> ServesView {
    let brief = |id: &str, origin: &str| {
        let inquiry = inquiries.get(id);
        ServedInquiry {
            inquiry_id: id.to_owned(),
            text: inquiry.map(|i| i.text.clone()),
            refined_text: inquiry.and_then(|i| i.refined_text.clone()),
            mode: inquiry.map(|i| i.mode),
            status: inquiry.map(|i| i.status),
            origin: origin.to_owned(),
        }
    };
    let (exploration, mut served) = match ProposalServes::of_proposal(proposal) {
        ProposalServes::Inquiries(ids) => {
            let mut out: Vec<ServedInquiry> = vec![];
            for id in ids {
                if !out.iter().any(|s| s.inquiry_id == id) {
                    out.push(brief(&id, "proposal"));
                }
            }
            (false, out)
        }
        ProposalServes::Exploration => (true, vec![]),
    };
    for link in links.iter().filter(|link| {
        link.change_set_id == change_set_id && link.origin == InquiryLinkOrigin::User
    }) {
        if let Some(id) = link.inquiry_id.as_deref()
            && !served.iter().any(|s| s.inquiry_id == id)
        {
            served.push(brief(id, "user"));
        }
    }
    ServesView {
        exploration,
        inquiries: served,
    }
}

/// Object ids a proposal version touches: its staged ids and the targets of
/// its edits and retirements.
fn touched_objects(record: &mathscape_store_sqlite::ProposedChangeRecord) -> Vec<String> {
    let mut ids: Vec<String> = vec![];
    let mut push = |id: Option<&str>| {
        if let Some(id) = id.filter(|id| !id.is_empty())
            && !ids.iter().any(|seen| seen == id)
        {
            ids.push(id.to_owned());
        }
    };
    if let Some(staged) = record.result["staged_ids"].as_object() {
        for id in staged.values() {
            push(id.as_str());
        }
    }
    for slot in ["proposed_objects", "proposed_relations"] {
        for item in record.proposal[slot].as_array().into_iter().flatten() {
            push(item["target_id"].as_str());
        }
    }
    ids
}

/// Objects an accepted version actually wrote: its touched ids that appear in
/// the commit receipt (a partial accept or a batch commits only some of them).
/// Older records without a decision receipt count as fully accepted.
fn accepted_objects(record: &mathscape_store_sqlite::ProposedChangeRecord) -> Vec<String> {
    if record.state != "accepted" {
        return vec![];
    }
    let touched = touched_objects(record);
    match record.result["decision"]["receipt"]["objects"].as_array() {
        Some(committed) => {
            let committed: BTreeSet<&str> = committed
                .iter()
                .filter_map(|object| object["object_id"].as_str())
                .collect();
            touched
                .into_iter()
                .filter(|id| committed.contains(id.as_str()))
                .collect()
        }
        None => touched,
    }
}

struct Summary {
    title: String,
    state: String,
    objects: Vec<String>,
    accepted_objects: Vec<String>,
}

/// Title and state of the active version of every change set in `links`, the
/// objects it touches plus those earlier versions already wrote, and the
/// accepted subset.
fn change_set_summaries(
    store: &SqliteArtifactStore,
    links: &[InquiryLink],
) -> Result<BTreeMap<String, Summary>, String> {
    let mut out = BTreeMap::new();
    let mut accepted: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut investigations: Vec<&str> = links.iter().map(|l| l.investigation_id.as_str()).collect();
    investigations.sort_unstable();
    investigations.dedup();
    for investigation in investigations {
        let versions = store
            .list_change_set_versions(investigation)
            .map_err(|error| error.to_string())?;
        for item in versions {
            let record = item.record;
            let written = accepted.entry(record.change_set_id.clone()).or_default();
            for id in accepted_objects(&record) {
                if !written.contains(&id) {
                    written.push(id);
                }
            }
            let newer = out
                .get(&record.change_set_id)
                .is_none_or(|(_, version): &(Summary, i64)| record.version > *version);
            if newer {
                let title: String = record.proposal["rationale"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .take(TITLE_CHARS)
                    .collect();
                let summary = Summary {
                    title,
                    objects: touched_objects(&record),
                    state: record.state.clone(),
                    accepted_objects: vec![],
                };
                out.insert(record.change_set_id.clone(), (summary, record.version));
            }
        }
    }
    Ok(out
        .into_iter()
        .map(|(id, (mut summary, _))| {
            let written = accepted.remove(&id).unwrap_or_default();
            for object in &written {
                if !summary.objects.contains(object) {
                    summary.objects.push(object.clone());
                }
            }
            summary.accepted_objects = written;
            (id, summary)
        })
        .collect())
}

/// A short human label for a map object, in the display language.
pub(crate) fn map_object_label(object: &StoredMapObject, lang: DisplayLang) -> String {
    let kind = kind_name(object);
    if kind.starts_with("Source") {
        return mathscape_store_sqlite::source_object_short_label(&object.payload, &kind);
    }
    let inner = object.payload.get("payload").unwrap_or(&object.payload);
    crate::change_sets::payload_short_title(inner, lang)
        .or_else(|| {
            inner
                .get("relation")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or(kind)
}

fn kind_name(object: &StoredMapObject) -> String {
    serde_json::to_value(object.kind)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn is_retired(lifecycle: LifecycleStatus) -> bool {
    matches!(
        lifecycle,
        LifecycleStatus::Deprecated | LifecycleStatus::Superseded | LifecycleStatus::Rejected
    )
}

/// Briefs of the named objects that are in the map, in the given order.
pub(crate) fn map_object_briefs(
    store: &SqliteArtifactStore,
    ids: &[String],
    lang: DisplayLang,
) -> Result<Vec<MapObjectBrief>, String> {
    Ok(store
        .map_objects_by_id(ids)
        .map_err(|error| error.to_string())?
        .iter()
        .map(|object| MapObjectBrief {
            object_id: object.stable_id.as_str().to_owned(),
            label: map_object_label(object, lang),
            kind: kind_name(object),
            current_revision: object.revision_id.as_str().to_owned(),
            retired: is_retired(object.lifecycle),
        })
        .collect())
}

fn ink_choices(store: &SqliteArtifactStore) -> Result<Vec<ReceiptInkChoice>, String> {
    let mut out = vec![];
    for doc in store
        .list_ink_documents()
        .map_err(|error| error.to_string())?
    {
        for snap in store
            .list_ink_snapshots(&doc.document_id)
            .map_err(|error| error.to_string())?
        {
            out.push(ReceiptInkChoice {
                snapshot_id: snap.snapshot_id,
                document_id: doc.document_id.clone(),
                document_title: doc.title.clone(),
                label: snap.label,
                created_at: snap.created_at,
            });
        }
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(out)
}

#[cfg(test)]
pub fn board(root: &Path) -> Result<InquiryBoard, String> {
    board_in(root, DisplayLang::Zh)
}

pub fn board_in(root: &Path, lang: DisplayLang) -> Result<InquiryBoard, String> {
    let store = open_store(root)?;
    let inquiries = store.list_inquiries().map_err(|error| error.to_string())?;
    let mut receipts: BTreeMap<String, Vec<InquiryReceipt>> = BTreeMap::new();
    for receipt in store
        .list_inquiry_receipts()
        .map_err(|error| error.to_string())?
        .into_iter()
        .filter(|receipt| receipt.withdrawn_at.is_none())
    {
        receipts
            .entry(receipt.inquiry_id.clone())
            .or_default()
            .push(receipt);
    }
    let links = store
        .list_inquiry_links()
        .map_err(|error| error.to_string())?;
    let summaries = change_set_summaries(&store, &links)?;
    let linked = |link: &InquiryLink| {
        let summary = summaries.get(&link.change_set_id);
        LinkedChangeSet {
            change_set_id: link.change_set_id.clone(),
            investigation_id: link.investigation_id.clone(),
            title: summary.map(|s| s.title.clone()).unwrap_or_default(),
            state: summary.map(|s| s.state.clone()),
            origin: link.origin,
            recorded_at: link.recorded_at.clone(),
            objects: summary.map(|s| s.objects.clone()).unwrap_or_default(),
            accepted_objects: summary
                .map(|s| s.accepted_objects.clone())
                .unwrap_or_default(),
        }
    };
    let mut materials_by_inquiry: BTreeMap<String, InquiryMaterialsView> = BTreeMap::new();
    for request in store
        .list_all_curation_requests()
        .map_err(|error| error.to_string())?
    {
        let Some(inquiry_id) = request.inquiry_id.as_deref() else {
            continue;
        };
        let entry = materials_by_inquiry
            .entry(inquiry_id.to_owned())
            .or_default();
        if let Some(index_path) = request.index_shelf_path.as_deref()
            && root.join(index_path).is_file()
        {
            entry.index_shelf_path = Some(index_path.to_owned());
        }
        if let Some(dossier) = request.dossier.filter(|d| !d.is_empty()) {
            entry.dossier = Some(dossier);
        }
        for item in store
            .list_curation_items(&request.request_id)
            .map_err(|error| error.to_string())?
            .into_iter()
            .filter(|i| i.state == CurationItemState::Shelved && i.shelf_path.is_some())
        {
            if let Some(pos) = entry
                .items
                .iter()
                .position(|existing| existing.shelf_path == item.shelf_path)
            {
                entry.items[pos] = item;
            } else {
                entry.items.push(item);
            }
        }
    }
    let mut mounted_by_inquiry: BTreeMap<String, Vec<InquiryMountedRootView>> = BTreeMap::new();
    for mount in store
        .list_inquiry_mounted_roots(None, false)
        .map_err(|error| error.to_string())?
    {
        let exists = Path::new(&mount.root_path).is_dir();
        mounted_by_inquiry
            .entry(mount.inquiry_id.clone())
            .or_default()
            .push(InquiryMountedRootView {
                mount,
                exists,
                inherited: false,
            });
    }
    let sketch_store = MathSketchStore::for_workspace(root);
    let all_scenes = MathSceneStore::for_workspace(root)
        .list_all()
        .unwrap_or_default();
    let all_sage_receipts = SageReceiptStore::for_workspace(root)
        .list_all()
        .unwrap_or_default();
    let parent_by_inquiry: BTreeMap<String, Option<String>> = inquiries
        .iter()
        .map(|inq| (inq.inquiry_id.clone(), inq.parent_id.clone()))
        .collect();
    let inquiries = inquiries
        .into_iter()
        .map(|inquiry| -> Result<InquiryView, String> {
            let mut serving: Vec<LinkedChangeSet> = vec![];
            for link in links
                .iter()
                .filter(|l| l.inquiry_id.as_deref() == Some(inquiry.inquiry_id.as_str()))
            {
                if !serving
                    .iter()
                    .any(|s| s.change_set_id == link.change_set_id)
                {
                    serving.push(linked(link));
                }
            }
            let linked_object_ids: BTreeSet<String> = serving
                .iter()
                .flat_map(|s| s.objects.iter().cloned())
                .collect();
            let receipts = receipts.remove(&inquiry.inquiry_id).unwrap_or_default();
            let materials = materials_by_inquiry
                .remove(&inquiry.inquiry_id)
                .unwrap_or_default();
            let mut mounted_roots = mounted_by_inquiry
                .get(&inquiry.inquiry_id)
                .cloned()
                .unwrap_or_default();
            let mut ancestor_cursor = inquiry.parent_id.as_deref();
            let mut ancestor_hops = 0;
            while let Some(ancestor_id) = ancestor_cursor {
                ancestor_hops += 1;
                if ancestor_hops > 4 {
                    break;
                }
                if let Some(ancestor_mounts) = mounted_by_inquiry.get(ancestor_id) {
                    for pm in ancestor_mounts {
                        if !mounted_roots
                            .iter()
                            .any(|own| own.mount.root_path == pm.mount.root_path)
                        {
                            mounted_roots.push(InquiryMountedRootView {
                                mount: pm.mount.clone(),
                                exists: pm.exists,
                                inherited: true,
                            });
                        }
                    }
                }
                ancestor_cursor = parent_by_inquiry
                    .get(ancestor_id)
                    .and_then(|parent| parent.as_deref());
            }
            let sketches: Vec<InquirySketchSummary> = sketch_store
                .list_for_inquiry(&inquiry.inquiry_id)
                .unwrap_or_default()
                .into_iter()
                .map(|item| InquirySketchSummary {
                    sketch_id: item.sketch_id,
                    title: item.spec.title,
                    summary: item.spec.summary,
                    created_at: item.created_at,
                    sage_receipt_ref: item.spec.sage_receipt_ref,
                })
                .collect();
            let scenes: Vec<InquirySceneSummary> = all_scenes
                .iter()
                .filter(|scene| {
                    scene.spec.inquiry_id.as_deref() == Some(inquiry.inquiry_id.as_str())
                        || scene
                            .spec
                            .illustrates
                            .iter()
                            .any(|r| r == &inquiry.inquiry_id || linked_object_ids.contains(r))
                })
                .map(|scene| InquirySceneSummary {
                    scene_id: scene.scene_id.clone(),
                    kind: scene.spec.body.kind_str().to_owned(),
                    title: scene.spec.title.clone(),
                    subtitle: scene.spec.subtitle.clone(),
                    created_at: scene.created_at.clone(),
                    sage_receipt_ref: scene.spec.sage_receipt_ref.clone(),
                })
                .collect();
            let mut linked_receipt_ids: BTreeSet<String> = BTreeSet::new();
            for s in &sketches {
                if let Some(r) = s.sage_receipt_ref.as_ref() {
                    linked_receipt_ids.insert(r.clone());
                }
            }
            for s in &scenes {
                if let Some(r) = s.sage_receipt_ref.as_ref() {
                    linked_receipt_ids.insert(r.clone());
                }
            }
            let sage_probes: Vec<InquirySageSummary> = all_sage_receipts
                .iter()
                .filter(|receipt| {
                    receipt.inquiry_id.as_deref() == Some(inquiry.inquiry_id.as_str())
                        || linked_receipt_ids.contains(&receipt.receipt_id)
                        || receipt
                            .target_refs
                            .iter()
                            .any(|r| r == &inquiry.inquiry_id || linked_object_ids.contains(r))
                })
                .map(|receipt| InquirySageSummary {
                    receipt_id: receipt.receipt_id.clone(),
                    purpose: receipt.purpose,
                    status: receipt.status,
                    exactness: receipt.exactness,
                    backend_kind: receipt.profile.backend_kind,
                    assertion_count: receipt.assertions.len(),
                    passed_count: receipt.assertions.iter().filter(|a| a.passed).count(),
                    created_at: receipt.created_at.clone(),
                })
                .collect();
            let mut object_ids: Vec<String> = vec![];
            let mut push = |id: &str| {
                if !object_ids.iter().any(|seen| seen == id) {
                    object_ids.push(id.to_owned());
                }
            };
            for id in serving.iter().flat_map(|s| s.accepted_objects.iter()) {
                push(id);
            }
            for anchor in &inquiry.anchors {
                if let InquiryAnchor::MapObject { object_id } = anchor {
                    push(object_id);
                }
            }
            let covered: BTreeSet<&str> = receipts
                .iter()
                .flat_map(|receipt| receipt.covered_objects.iter())
                .map(|object| object.object_id.as_str())
                .collect();
            for id in &covered {
                push(id);
            }
            let objects = map_object_briefs(&store, &object_ids, lang)?
                .into_iter()
                .filter(|brief| {
                    brief.kind != "SourceSpan" || covered.contains(brief.object_id.as_str())
                })
                .collect();
            Ok(InquiryView {
                inquiry,
                serving,
                receipts,
                objects,
                materials,
                mounted_roots,
                sketches,
                scenes,
                sage_probes,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let explorations = links
        .iter()
        .filter(|link| link.inquiry_id.is_none())
        .filter(|link| {
            !links.iter().any(|other| {
                other.change_set_id == link.change_set_id && other.inquiry_id.is_some()
            })
        })
        .map(|link| ExplorationView {
            change_set: linked(link),
            note: link.note.clone(),
        })
        .collect();
    Ok(InquiryBoard {
        inquiries,
        explorations,
        ink_snapshots: ink_choices(&store)?,
    })
}

pub fn create(root: &Path, input: &NewInquiry) -> Result<Inquiry, String> {
    let mut store = open_store(root)?;
    let at = now();
    let bytes = serde_json::to_vec(&(input, &at)).map_err(|error| error.to_string())?;
    let inquiry_id = format!("mathscape:inquiry/{:x}", Sha256::digest(bytes));
    store
        .create_inquiry(&inquiry_id, input, ACTOR, &at)
        .map_err(|error| error.to_string())
}

pub fn update(root: &Path, update: &InquiryUpdate) -> Result<Inquiry, String> {
    open_store(root)?
        .update_inquiry(update, &now())
        .map_err(|error| error.to_string())
}

/// Records a receipt. A handwritten one gets the note title and snapshot
/// label from the store, not from the caller.
pub fn create_receipt(root: &Path, input: &NewReceipt) -> Result<InquiryReceipt, String> {
    let mut store = open_store(root)?;
    let mut input = input.clone();
    if let ReceiptSource::InkSnapshot {
        snapshot_id,
        document_id,
        document_title,
        label,
    } = &mut input.source
    {
        let snapshot = store
            .open_ink_snapshot(snapshot_id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("ink snapshot {snapshot_id} does not exist"))?;
        document_id.clone_from(&snapshot.document_id);
        *label = snapshot.label;
        *document_title = store
            .list_ink_documents()
            .map_err(|error| error.to_string())?
            .into_iter()
            .find(|doc| doc.document_id == snapshot.document_id)
            .map(|doc| doc.title)
            .unwrap_or_default();
    }
    let at = now();
    let bytes = serde_json::to_vec(&(&input, &at)).map_err(|error| error.to_string())?;
    let receipt_id = format!("mathscape:inquiry-receipt/{:x}", Sha256::digest(bytes));
    store
        .create_inquiry_receipt(&receipt_id, &input, ACTOR, &at)
        .map_err(|error| error.to_string())
}

pub fn update_receipt(root: &Path, update: &ReceiptUpdate) -> Result<InquiryReceipt, String> {
    open_store(root)?
        .update_inquiry_receipt(update, &now())
        .map_err(|error| error.to_string())
}

pub fn withdraw_receipt(root: &Path, receipt_id: &str) -> Result<InquiryReceipt, String> {
    open_store(root)?
        .withdraw_inquiry_receipt(receipt_id, &now())
        .map_err(|error| error.to_string())
}

pub fn resolve(root: &Path, inquiry_id: &str, summary: Option<&str>) -> Result<Inquiry, String> {
    open_store(root)?
        .resolve_inquiry(inquiry_id, summary, &now())
        .map_err(|error| error.to_string())
}

pub fn attach(root: &Path, change_set_id: &str, inquiry_id: &str) -> Result<InquiryLink, String> {
    open_store(root)?
        .attach_change_set_to_inquiry(change_set_id, inquiry_id, ACTOR, &now())
        .map_err(|error| error.to_string())
}

pub fn detach(root: &Path, change_set_id: &str, inquiry_id: &str) -> Result<bool, String> {
    open_store(root)?
        .detach_change_set_from_inquiry(change_set_id, inquiry_id)
        .map_err(|error| error.to_string())
}

async fn root_for(
    investigation_id: Option<String>,
    desktop: &DesktopState,
    sandbox: &SandboxState,
) -> Result<PathBuf, String> {
    match investigation_id {
        Some(investigation) => workspace_for(desktop, sandbox, &investigation).await,
        None => Ok(desktop.service().workspace_root().to_path_buf()),
    }
}

#[tauri::command]
pub async fn open_study_reading(
    pin: mathscape_store_sqlite::ReadingPin,
    investigation_id: String,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<tauri::ipc::Response, String> {
    let root = workspace_for(&desktop, &sandbox, &investigation_id).await?;
    blocking(move || {
        crate::study_reading::open(&root, &pin)
            .map(tauri::ipc::Response::new)
            .ok_or_else(|| "study_reading_unavailable".into())
    })
    .await
}

#[tauri::command]
pub async fn resolve_study_reading(
    pin: mathscape_store_sqlite::ReadingPin,
    investigation_id: String,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<crate::study_reading::ResolvedStudyReading, String> {
    let root = workspace_for(&desktop, &sandbox, &investigation_id).await?;
    blocking(move || {
        crate::study_reading::resolve_for_reader(&root, &pin)
            .ok_or_else(|| "study_reading_unavailable".into())
    })
    .await
}

#[tauri::command]
pub async fn list_study_routes(
    inquiry_id: String,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<Vec<mathscape_store_sqlite::StudyRoute>, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || {
        open_store(&root)?
            .study_routes(&inquiry_id)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn save_study_route(
    request_id: String,
    route: mathscape_store_sqlite::StudyRoute,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<(), String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || {
        open_store(&root)?
            .save_study_route(&request_id, &route)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn delete_study_route(
    route_id: String,
    inquiry_id: String,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<bool, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || {
        open_store(&root)?
            .delete_study_route(&route_id, &inquiry_id)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn list_working_claims(
    inquiry_id: String,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<Vec<mathscape_store_sqlite::WorkingClaim>, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || {
        open_store(&root)?
            .list_working_claims(&inquiry_id)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn apply_working_claim_action(
    action: mathscape_store_sqlite::UserWorkingClaimAction,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<mathscape_store_sqlite::WorkingClaim, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || {
        open_store(&root)?
            .apply_user_working_claim_action(action)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn list_inquiries(
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<InquiryBoard, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    let lang = desktop.display_lang();
    blocking(move || board_in(&root, lang)).await
}

#[tauri::command]
pub async fn create_inquiry(
    input: NewInquiry,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<Inquiry, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || create(&root, &input)).await
}

#[tauri::command]
pub async fn update_inquiry(
    update: InquiryUpdate,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<Inquiry, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || self::update(&root, &update)).await
}

#[tauri::command]
pub async fn attach_change_set_to_inquiry(
    change_set_id: String,
    inquiry_id: String,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<InquiryLink, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || attach(&root, &change_set_id, &inquiry_id)).await
}

#[tauri::command]
pub async fn detach_change_set_from_inquiry(
    change_set_id: String,
    inquiry_id: String,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<bool, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || detach(&root, &change_set_id, &inquiry_id)).await
}

#[tauri::command]
pub async fn create_inquiry_receipt(
    input: NewReceipt,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<InquiryReceipt, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || create_receipt(&root, &input)).await
}

#[tauri::command]
pub async fn update_inquiry_receipt(
    update: ReceiptUpdate,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<InquiryReceipt, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || update_receipt(&root, &update)).await
}

#[tauri::command]
pub async fn withdraw_inquiry_receipt(
    receipt_id: String,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<InquiryReceipt, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || withdraw_receipt(&root, &receipt_id)).await
}

pub fn read_sketch(root: &Path, sketch_id: &str) -> Result<StoredMathSketch, String> {
    MathSketchStore::for_workspace(root)
        .load(sketch_id.trim())
        .map_err(|error| error.to_string())
}

pub fn read_scene(root: &Path, scene_id: &str) -> Result<StoredMathScene, String> {
    MathSceneStore::for_workspace(root)
        .load(scene_id.trim())
        .map_err(|error| error.to_string())
}

pub fn read_sage_receipt_at(root: &Path, receipt_id: &str) -> Result<SageProbeReceipt, String> {
    SageReceiptStore::for_workspace(root)
        .load(receipt_id.trim())
        .map_err(|error| error.to_string())
}

pub fn mount_root(
    root: &Path,
    inquiry_id: &str,
    root_path: &str,
    label: Option<&str>,
) -> Result<InquiryMountedRootView, String> {
    let trimmed = root_path.trim();
    let canon =
        std::fs::canonicalize(trimmed).map_err(|_| format!("目录不存在或无法访问：{trimmed}"))?;
    if !canon.is_dir() {
        return Err(format!("所选路径不是目录：{trimmed}"));
    }
    let canon_str = canon.display().to_string();
    let mut store = open_store(root)?;
    let at = now();
    let seed = format!("mount:{inquiry_id}:{canon_str}:{at}");
    let digest: String = Sha256::digest(seed.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let mount_id = format!("mathscape:mount/{}", &digest[..16]);
    let mount = store
        .mount_inquiry_root(&mount_id, inquiry_id, &canon_str, label, &at)
        .map_err(|error| error.to_string())?;
    Ok(InquiryMountedRootView {
        mount,
        exists: true,
        inherited: false,
    })
}

pub fn detach_root(root: &Path, mount_id: &str) -> Result<InquiryMountedRoot, String> {
    open_store(root)?
        .detach_inquiry_root(mount_id, &now())
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn mount_inquiry_root(
    inquiry_id: String,
    root_path: String,
    label: Option<String>,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<InquiryMountedRootView, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || mount_root(&root, &inquiry_id, &root_path, label.as_deref())).await
}

#[tauri::command]
pub async fn detach_inquiry_root(
    mount_id: String,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<InquiryMountedRoot, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || detach_root(&root, &mount_id)).await
}

#[tauri::command]
pub async fn read_math_scene(
    scene_id: String,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<StoredMathScene, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || read_scene(&root, &scene_id)).await
}

#[tauri::command]
pub async fn read_sage_receipt(
    receipt_id: String,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<SageProbeReceipt, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || read_sage_receipt_at(&root, &receipt_id)).await
}

#[tauri::command]
pub async fn resolve_inquiry(
    inquiry_id: String,
    summary: Option<String>,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<Inquiry, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || resolve(&root, &inquiry_id, summary.as_deref())).await
}

#[tauri::command]
pub async fn read_math_sketch(
    sketch_id: String,
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<StoredMathSketch, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || read_sketch(&root, &sketch_id)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use mathscape_store_sqlite::ProposedChangeRecord;
    use serde_json::json;

    #[test]
    fn the_lens_covers_created_edited_and_retired_objects_once() {
        let record = ProposedChangeRecord {
            change_set_id: "cs".into(),
            version: 1,
            investigation_id: "sandbox:s".into(),
            round_id: "r".into(),
            generation: "r".into(),
            request_id: "q".into(),
            request_fingerprint: "sha256:x".into(),
            proposal: json!({
                "proposed_objects": [
                    {"local_ref": "u1", "op": "create"},
                    {"local_ref": "e1", "op": "update", "target_id": "obj-old"}
                ],
                "proposed_relations": [{"local_ref": "r1", "op": "retire", "target_id": "rel-old"}]
            }),
            result: json!({ "staged_ids": { "u1": "obj-new", "e1": "obj-old" } }),
            state: "staged".into(),
            base_commit: None,
            created_at: "t".into(),
            proposed_by: "agent:codex".into(),
        };
        let mut objects = touched_objects(&record);
        objects.sort();
        assert_eq!(objects, vec!["obj-new", "obj-old", "rel-old"]);
    }

    #[test]
    fn board_aggregates_shelf_materials_and_dossier_even_after_inquiry_is_resolved() {
        use mathscape_store_sqlite::{
            CurationDossier, CurationItemKind, CurationMedia, CurationOrigin, CurationState,
            DossierFollowUp, DossierSection, InquiryMode, NewCurationItem, NewCurationRequest,
            NewInquiry, NewReceipt, ReceiptForm, ReceiptSource, SelfAssessment, ShelvedFile,
        };

        let dir = std::env::temp_dir().join(format!(
            "mathscape-inq-materials-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("mathscape.sqlite3");
        let mut store = SqliteArtifactStore::prepare(&db).unwrap();
        let inquiry = store
            .create_inquiry(
                "mathscape:inquiry/a1b2c3d4e5f6",
                &NewInquiry {
                    text: "权重空间为什么会出现稀疏线性结构？".into(),
                    refined_text: None,
                    mode: InquiryMode::Unblock,
                    parent_id: None,
                    anchors: vec![],
                },
                "mathscape-desktop-user",
                "2026-12-11T00:00:00Z",
            )
            .unwrap();
        let req = store
            .create_curation_request(
                "mathscape:curation/r1",
                "workspace:mother",
                CurationOrigin::User,
                &NewCurationRequest {
                    inquiry_id: Some(inquiry.inquiry_id.clone()),
                    roots: vec![],
                    urls: vec!["https://example.org/blog".into()],
                    queries: vec![],
                    network: true,
                    reason: "取材测试".into(),
                },
                "mathscape-desktop-user",
                "2026-12-11T00:01:00Z",
            )
            .unwrap();
        store
            .approve_curation_request(&req.request_id, None, 5, 10_000_000, "2026-12-11T00:01:30Z")
            .unwrap();
        store
            .set_curation_run_state(
                &req.request_id,
                CurationState::Running,
                Some("r-1"),
                None,
                None,
                "2026-12-11T00:01:45Z",
            )
            .unwrap();
        let dossier = CurationDossier {
            premise_note: Some("权重空间是参数空间而非激活空间。".into()),
            sections: vec![DossierSection {
                sub_question: "核心论文".into(),
                item_indices: vec![0],
                reading_note: Some("先看引言".into()),
            }],
            gaps: vec!["缺少完整证明附录".into()],
            follow_up_questions: vec![DossierFollowUp {
                question: "稀疏性和秩的关系是什么？".into(),
                reason: "决定能否压缩表达".into(),
                suggested_scope: None,
            }],
        };
        let items = store
            .replace_curation_items_with_dossier(
                &req.request_id,
                &[NewCurationItem {
                    kind: CurationItemKind::Url,
                    locator: "https://example.org/blog".into(),
                    media: CurationMedia::Web,
                    byte_size: Some(128),
                    reason: "核心引子".into(),
                    focus: Some("第一节".into()),
                }],
                Some(&dossier),
                "2026-12-11T00:02:00Z",
            )
            .unwrap();
        store
            .set_curation_item_shelved(
                &items[0].item_id,
                &ShelvedFile {
                    shelf_path: "shelf/inq-a1b2c3d4/web/example.org/blog.md".into(),
                    media: CurationMedia::Web,
                    content_type: Some("text/markdown".into()),
                    sha256: "abc".into(),
                    title: Some("Weight Space Blog".into()),
                    byte_size: 128,
                },
                "2026-12-11T00:03:00Z",
            )
            .unwrap();
        let index_file = dir.join("shelf/inq-a1b2c3d4/INDEX.md");
        std::fs::create_dir_all(index_file.parent().unwrap()).unwrap();
        std::fs::write(&index_file, "# 问题资料导览\n").unwrap();
        store
            .set_curation_index_shelf_path(&req.request_id, Some("shelf/inq-a1b2c3d4/INDEX.md"))
            .unwrap();
        store
            .set_curation_run_state(
                &req.request_id,
                CurationState::Completed,
                None,
                Some("已整理 1 份材料"),
                None,
                "2026-12-11T00:03:00Z",
            )
            .unwrap();
        let receipt = store
            .create_inquiry_receipt(
                "mathscape:receipt/r1",
                &NewReceipt {
                    inquiry_id: inquiry.inquiry_id.clone(),
                    form: ReceiptForm::ExplainBack,
                    body: "我复述了一遍核心机制".into(),
                    source: ReceiptSource::Typed,
                    covers: vec![],
                    covered_objects: vec![],
                    referenced_shelf_paths: vec![],
                    self_assessment: Some(SelfAssessment::Understood),
                },
                "mathscape-desktop-user",
                "2026-12-11T00:04:00Z",
            )
            .unwrap();
        assert_eq!(receipt.self_assessment, Some(SelfAssessment::Understood));
        store
            .resolve_inquiry(&inquiry.inquiry_id, Some("已理解"), "2026-12-11T00:05:00Z")
            .unwrap();
        drop(store);

        let sketch_outcome = mathscape_scene::parse_and_validate_sketch(
            json!({
                "title": "MLP 二分图与矩阵列对应",
                "summary": "交互查看神经元的输出列向量写入残差流。",
                "html": "<div class=\"ms-card\">ok</div>",
                "caveats": ["仅用于建立结构直觉示意。"],
                "inquiry_id": inquiry.inquiry_id
            }),
            None,
        );
        let stored_sketch = MathSketchStore::for_workspace(&dir)
            .store_validated(
                sketch_outcome.spec.unwrap(),
                sketch_outcome.diagnostics,
                sketch_outcome.sage_receipt_provenance,
            )
            .unwrap();

        let result = board(&dir).unwrap();
        let view = result
            .inquiries
            .iter()
            .find(|v| v.inquiry.inquiry_id == inquiry.inquiry_id)
            .expect("resolved inquiry still on board");
        assert_eq!(
            view.materials.index_shelf_path.as_deref(),
            Some("shelf/inq-a1b2c3d4/INDEX.md")
        );
        assert_eq!(
            view.materials
                .dossier
                .as_ref()
                .and_then(|d| d.premise_note.as_deref()),
            Some("权重空间是参数空间而非激活空间。")
        );
        assert_eq!(view.materials.items.len(), 1);
        assert_eq!(
            view.materials.items[0].shelf_path.as_deref(),
            Some("shelf/inq-a1b2c3d4/web/example.org/blog.md")
        );
        assert_eq!(view.sketches.len(), 1);
        assert_eq!(view.sketches[0].sketch_id, stored_sketch.sketch_id);
        let loaded = read_sketch(&dir, &stored_sketch.sketch_id).unwrap();
        assert_eq!(loaded.sketch_id, stored_sketch.sketch_id);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn slice_g_mounted_roots_freeze_and_archive_replay_aggregation() {
        use mathscape_scene::{MathSceneStore, parse_and_validate_scene};
        use mathscape_store_sqlite::{InquiryMode, NewInquiry};
        use mathscape_tool_sage::{
            SAGE_EPISTEMIC_GRADE, SAGE_RECEIPT_SCHEMA_VERSION, SageAssertion, SageBackendKind,
            SageExactness, SageProbePurpose, SageProbeReceipt, SageProbeStatus, SageProfileSummary,
            SageReceiptStore, SageStructuredOutputs,
        };

        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("ws");
        let external = dir.path().join("exp8_repo");
        let secret = dir.path().join("secret_outside");
        std::fs::create_dir_all(external.join("runs/p50c")).unwrap();
        std::fs::create_dir_all(external.join(".git")).unwrap();
        std::fs::create_dir_all(&secret).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();

        let original_bytes = b"# Trajectory\nW = W0 - 6 * outer(u, mask64)\n";
        std::fs::write(external.join("runs/p50c/trajectory.md"), original_bytes).unwrap();
        std::fs::write(external.join(".git/HEAD"), b"ref: refs/heads/main\n").unwrap();
        std::fs::write(secret.join("leak.md"), b"do not read\n").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(secret.join("leak.md"), external.join("escape.md")).unwrap();

        let db = workspace.join("mathscape.sqlite3");
        let mut store = SqliteArtifactStore::prepare(&db).unwrap();
        let inquiry = store
            .create_inquiry(
                "mathscape:inquiry/g01",
                &NewInquiry {
                    text: "实验 8 如何定位循环神经元？".into(),
                    refined_text: None,
                    mode: InquiryMode::Unblock,
                    parent_id: None,
                    anchors: vec![],
                },
                "mathscape-desktop-user",
                "2026-12-15T00:00:00Z",
            )
            .unwrap();
        drop(store);

        // 1. Mount local directory and list entries (skips .git and symlink escape).
        let mounted = mount_root(
            &workspace,
            &inquiry.inquiry_id,
            &external.display().to_string(),
            Some("exp8 仓库"),
        )
        .unwrap();
        assert!(mounted.exists);
        let top = crate::curation_import::list_mounted_entries_at(
            &workspace,
            &mounted.mount.mount_id,
            None,
        )
        .unwrap();
        assert_eq!(top.entries.len(), 1);
        assert_eq!(top.entries[0].name, "runs");
        assert!(top.entries[0].is_dir);

        // Symlink escaping mounted root is strictly rejected on read and freeze.
        #[cfg(unix)]
        {
            assert!(
                crate::curation_import::read_mounted_file_at(
                    &workspace,
                    &mounted.mount.mount_id,
                    "escape.md"
                )
                .is_err()
            );
            assert!(
                crate::curation_import::freeze_mounted_files_at(
                    &workspace,
                    "workspace:default",
                    &inquiry.inquiry_id,
                    &[crate::curation_import::FreezeFileInput {
                        mount_id: mounted.mount.mount_id.clone(),
                        rel_path: "escape.md".into(),
                        reason: None,
                    }],
                )
                .is_err()
            );
        }

        // 2. Read preview + freeze preserves exact bytes and updates INDEX.md, idempotent on retry.
        let preview = crate::curation_import::read_mounted_file_at(
            &workspace,
            &mounted.mount.mount_id,
            "runs/p50c/trajectory.md",
        )
        .unwrap();
        assert_eq!(preview.kind, "markdown");
        assert!(preview.frozen_shelf_path.is_none());

        let first_freeze = crate::curation_import::freeze_mounted_files_at(
            &workspace,
            "workspace:default",
            &inquiry.inquiry_id,
            &[crate::curation_import::FreezeFileInput {
                mount_id: mounted.mount.mount_id.clone(),
                rel_path: "runs/p50c/trajectory.md".into(),
                reason: Some("核心轨迹记录".into()),
            }],
        )
        .unwrap();
        assert_eq!(first_freeze.frozen.len(), 1);
        assert!(!first_freeze.frozen[0].reused);
        let shelf_path = &first_freeze.frozen[0].shelf_path;
        assert!(shelf_path.starts_with("shelf/inq-"));
        assert_eq!(
            std::fs::read(workspace.join(shelf_path)).unwrap(),
            original_bytes
        );
        assert!(first_freeze.index_shelf_path.is_some());

        let second_freeze = crate::curation_import::freeze_mounted_files_at(
            &workspace,
            "workspace:default",
            &inquiry.inquiry_id,
            &[crate::curation_import::FreezeFileInput {
                mount_id: mounted.mount.mount_id.clone(),
                rel_path: "runs/p50c/trajectory.md".into(),
                reason: None,
            }],
        )
        .unwrap();
        assert_eq!(second_freeze.frozen.len(), 1);
        assert!(second_freeze.frozen[0].reused);
        assert_eq!(&second_freeze.frozen[0].shelf_path, shelf_path);

        // 3. Persist one Sage receipt + one Math Scene anchored to this inquiry and verify board() aggregates them.
        let profile = SageProfileSummary {
            id: "sage-test".into(),
            backend_kind: SageBackendKind::SympyFallback,
            version: "SymPy 1.13".into(),
            fingerprint: "sha256:test".into(),
        };
        let assertions = vec![SageAssertion {
            name: "rank1".into(),
            passed: true,
            latex: Some("W = W_0 - 6 u v^\\top".into()),
            detail: None,
        }];
        let code_sha = SageProbeReceipt::sha256_hex(b"assert_eq('rank1', 1, 1)");
        let receipt_id = SageProbeReceipt::compute_receipt_id(
            &profile,
            SageProbePurpose::VerifyIdentity,
            SageProbeStatus::Ok,
            SageExactness::ExactSymbolic,
            &code_sha,
            &assertions,
            &SageStructuredOutputs::default(),
        );
        let sage_receipt = SageProbeReceipt {
            schema_version: SAGE_RECEIPT_SCHEMA_VERSION.into(),
            receipt_id: receipt_id.clone(),
            profile,
            purpose: SageProbePurpose::VerifyIdentity,
            target_refs: vec![],
            inquiry_id: Some(inquiry.inquiry_id.clone()),
            status: SageProbeStatus::Ok,
            epistemic_grade: SAGE_EPISTEMIC_GRADE.into(),
            exactness: SageExactness::ExactSymbolic,
            assertions,
            structured_outputs: SageStructuredOutputs::default(),
            diagnostics: vec![],
            stdout_excerpt: String::new(),
            error_message: None,
            elapsed_ms: 8,
            code_sha256: code_sha,
            created_at: "2026-12-15T00:05:00Z".into(),
        };
        let receipt_store = SageReceiptStore::for_workspace(&workspace);
        receipt_store.save(&sage_receipt).unwrap();

        let scene_outcome = parse_and_validate_scene(
            json!({
                "ir_version": "math_scene_ir v0",
                "kind": "matrix_stepper",
                "title": "稀疏列更新步骤",
                "inquiry_id": inquiry.inquiry_id,
                "sage_receipt_ref": receipt_id,
                "epistemic_status": "illustration",
                "caveats": ["仅用于示意，非形式证明"],
                "matrices": [{
                    "id": "W",
                    "label": "W",
                    "role": "input",
                    "rows": [[{ "latex": "1" }]]
                }],
                "steps": [{
                    "id": "s1",
                    "title": "原矩阵",
                    "caption": "未修改",
                    "visible_matrices": ["W"]
                }]
            }),
            Some(&receipt_store),
        );
        let stored_scene = MathSceneStore::for_workspace(&workspace)
            .store_validated(
                scene_outcome.spec.unwrap(),
                scene_outcome.diagnostics,
                scene_outcome.sage_receipt_provenance,
            )
            .unwrap();

        let b = board(&workspace).unwrap();
        let view = b
            .inquiries
            .iter()
            .find(|v| v.inquiry.inquiry_id == inquiry.inquiry_id)
            .expect("inquiry view");
        assert_eq!(view.mounted_roots.len(), 1);
        assert_eq!(view.mounted_roots[0].mount.mount_id, mounted.mount.mount_id);
        assert_eq!(view.scenes.len(), 1);
        assert_eq!(view.scenes[0].scene_id, stored_scene.scene_id);
        assert_eq!(view.sage_probes.len(), 1);
        assert_eq!(view.sage_probes[0].receipt_id, receipt_id);
        assert_eq!(view.sage_probes[0].passed_count, 1);

        assert_eq!(
            read_scene(&workspace, &stored_scene.scene_id)
                .unwrap()
                .scene_id,
            stored_scene.scene_id
        );
        assert_eq!(
            read_sage_receipt_at(&workspace, &receipt_id)
                .unwrap()
                .receipt_id,
            receipt_id
        );

        // Detaching removes the mount from active list and blocks further reads.
        detach_root(&workspace, &mounted.mount.mount_id).unwrap();
        assert!(
            board(&workspace).unwrap().inquiries[0]
                .mounted_roots
                .is_empty()
        );
        assert!(
            crate::curation_import::read_mounted_file_at(
                &workspace,
                &mounted.mount.mount_id,
                "runs/p50c/trajectory.md"
            )
            .is_err()
        );
    }

    #[test]
    fn sub_inquiry_inherits_parent_mounts_and_freezes_into_own_shelf() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("ws");
        let repo = dir.path().join("industrial_capture");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(repo.join("src")).unwrap();
        std::fs::write(
            repo.join("src/calib.py"),
            "def distort(r, k1): return r * (1 + k1 * r * r)\n",
        )
        .unwrap();
        SqliteArtifactStore::prepare(&workspace.join("mathscape.sqlite3")).unwrap();

        let parent = create(
            &workspace,
            &NewInquiry {
                text: "补充完整机器视觉项目下的理论基础".into(),
                refined_text: None,
                mode: InquiryMode::Mastery,
                parent_id: None,
                anchors: vec![],
            },
        )
        .unwrap();
        let child = create(
            &workspace,
            &NewInquiry {
                text: "相机径向畸变标定推导".into(),
                refined_text: None,
                mode: InquiryMode::Unblock,
                parent_id: Some(parent.inquiry_id.clone()),
                anchors: vec![],
            },
        )
        .unwrap();
        let unrelated = create(
            &workspace,
            &NewInquiry {
                text: "无关问题".into(),
                refined_text: None,
                mode: InquiryMode::Unblock,
                parent_id: None,
                anchors: vec![],
            },
        )
        .unwrap();

        let mounted = mount_root(
            &workspace,
            &parent.inquiry_id,
            &repo.display().to_string(),
            Some("industrial_capture"),
        )
        .unwrap();
        assert!(!mounted.inherited);

        let b = board(&workspace).unwrap();
        let child_view = b
            .inquiries
            .iter()
            .find(|v| v.inquiry.inquiry_id == child.inquiry_id)
            .expect("child view");
        assert_eq!(child_view.mounted_roots.len(), 1);
        assert!(child_view.mounted_roots[0].inherited);
        assert_eq!(
            child_view.mounted_roots[0].mount.mount_id,
            mounted.mount.mount_id
        );

        // Preview from child attributes inquiry_id to child; unrelated inquiry is rejected.
        let preview = crate::curation_import::read_mounted_file_for_inquiry(
            &workspace,
            &mounted.mount.mount_id,
            "src/calib.py",
            Some(&child.inquiry_id),
        )
        .unwrap();
        assert_eq!(preview.inquiry_id, child.inquiry_id);
        assert!(
            crate::curation_import::read_mounted_file_for_inquiry(
                &workspace,
                &mounted.mount.mount_id,
                "src/calib.py",
                Some(&unrelated.inquiry_id),
            )
            .is_err()
        );

        // Freezing from child using parent's mount writes strictly into child's shelf.
        let frozen = crate::curation_import::freeze_mounted_files_at(
            &workspace,
            "sandbox:s",
            &child.inquiry_id,
            &[crate::curation_import::FreezeFileInput {
                mount_id: mounted.mount.mount_id.clone(),
                rel_path: "src/calib.py".into(),
                reason: None,
            }],
        )
        .unwrap();
        assert_eq!(frozen.inquiry_id, child.inquiry_id);
        assert_eq!(frozen.frozen.len(), 1);
        assert!(workspace.join(&frozen.frozen[0].shelf_path).is_file());
        let b2 = board(&workspace).unwrap();
        let child_after = b2
            .inquiries
            .iter()
            .find(|v| v.inquiry.inquiry_id == child.inquiry_id)
            .unwrap();
        let parent_after = b2
            .inquiries
            .iter()
            .find(|v| v.inquiry.inquiry_id == parent.inquiry_id)
            .unwrap();
        assert_eq!(child_after.materials.items.len(), 1);
        assert!(parent_after.materials.items.is_empty());
    }
}
