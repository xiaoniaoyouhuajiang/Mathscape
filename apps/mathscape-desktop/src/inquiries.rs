//! Desktop commands for the user's own learning questions (learner layer,
//! docs/proposals/inquiry-anchored-learning-map-v0.1.md §2).
//!
//! Inquiries are user-owned notebook state: only these Desktop commands
//! create, rewrite or close them; agents read them with `inquiry.list` and
//! cite them in `propose_changes.serves`. Proposals that serve no inquiry
//! leave exploration records that the user can attach here.
//!
//! Every command may name an investigation (a live sandbox session reviewed
//! from the dialogue dock); its workspace is then used, as for change sets.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mathscape_store_sqlite::{
    Inquiry, InquiryLink, InquiryLinkOrigin, InquiryMode, InquiryStatus, InquiryUpdate, NewInquiry,
    ProposalServes, SqliteArtifactStore,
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
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InquiryView {
    #[serde(flatten)]
    pub inquiry: Inquiry,
    pub serving: Vec<LinkedChangeSet>,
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

/// `(title, state)` of the active version of every change set in `links`.
fn change_set_summaries(
    store: &SqliteArtifactStore,
    links: &[InquiryLink],
) -> Result<BTreeMap<String, (String, String)>, String> {
    let mut out = BTreeMap::new();
    let mut investigations: Vec<&str> = links.iter().map(|l| l.investigation_id.as_str()).collect();
    investigations.sort_unstable();
    investigations.dedup();
    for investigation in investigations {
        let versions = store
            .list_change_set_versions(investigation)
            .map_err(|error| error.to_string())?;
        for item in versions {
            let record = item.record;
            let newer = out
                .get(&record.change_set_id)
                .is_none_or(|(_, _, version): &(String, String, i64)| record.version > *version);
            if newer {
                let title: String = record.proposal["rationale"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .take(TITLE_CHARS)
                    .collect();
                out.insert(record.change_set_id, (title, record.state, record.version));
            }
        }
    }
    Ok(out
        .into_iter()
        .map(|(id, (title, state, _))| (id, (title, state)))
        .collect())
}

pub fn board(root: &Path) -> Result<InquiryBoard, String> {
    let store = open_store(root)?;
    let inquiries = store.list_inquiries().map_err(|error| error.to_string())?;
    let links = store
        .list_inquiry_links()
        .map_err(|error| error.to_string())?;
    let summaries = change_set_summaries(&store, &links)?;
    let linked = |link: &InquiryLink| {
        let summary = summaries.get(&link.change_set_id);
        LinkedChangeSet {
            change_set_id: link.change_set_id.clone(),
            investigation_id: link.investigation_id.clone(),
            title: summary.map(|(title, _)| title.clone()).unwrap_or_default(),
            state: summary.map(|(_, state)| state.clone()),
            origin: link.origin,
            recorded_at: link.recorded_at.clone(),
        }
    };
    let inquiries = inquiries
        .into_iter()
        .map(|inquiry| {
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
            InquiryView { inquiry, serving }
        })
        .collect();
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
pub async fn list_inquiries(
    investigation_id: Option<String>,
    desktop: State<'_, DesktopState>,
    sandbox: State<'_, SandboxState>,
) -> Result<InquiryBoard, String> {
    let root = root_for(investigation_id, &desktop, &sandbox).await?;
    blocking(move || board(&root)).await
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
