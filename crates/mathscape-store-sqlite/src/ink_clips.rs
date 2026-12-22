//! Only capture references cross devices. Rebuild previews from the saved prefix.
use crate::{SqliteArtifactStore, SqliteStoreError, ink, ink_lan, ink_note};
use mathscape_domain::InkSnapshotManifest;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const LIMIT: usize = 12;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    clip_id: String,
    page_id: String,
    stroke_ids: Vec<String>,
    captured_head_seq: u64,
    label: String,
    created_at: String,
    #[serde(default)]
    sent_count: u64,
    #[serde(default)]
    last_sent_at: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum InkClipEdit {
    Add { clip: Clip },
    Rename { clip_id: String, label: String },
    Remove { ids: Vec<String> },
    Sent { ids: Vec<String>, at: String },
}

#[derive(Debug, Serialize)]
pub struct InkClipTray {
    pub revision: i64,
    pub clips: Vec<Clip>,
}

fn invalid() -> SqliteStoreError {
    SqliteStoreError::InkInvariant("invalid clip edit".into())
}

pub(crate) fn validate_schema(db: &Connection) -> Result<(), SqliteStoreError> {
    let applied: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=38 AND name='ink_clip_trays_v1')", [], |row| row.get(0))?;
    if !applied {
        return Err(SqliteStoreError::InvalidSchema(
            "missing ink clip migration",
        ));
    }
    db.prepare("SELECT document_id,revision,clips_json FROM ink_clip_trays LIMIT 0")?;
    db.prepare("SELECT document_id,request_id,fingerprint FROM ink_clip_edits LIMIT 0")?;
    Ok(())
}

pub(crate) fn revision(db: &Connection, doc: &str) -> Result<i64, SqliteStoreError> {
    Ok(db
        .query_row(
            "SELECT revision FROM ink_clip_trays WHERE document_id=?1",
            [doc],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

fn valid_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

impl InkClipTray {
    fn apply(
        &mut self,
        db: &Connection,
        doc: &str,
        edit: InkClipEdit,
    ) -> Result<(), SqliteStoreError> {
        match edit {
            InkClipEdit::Add { clip } => {
                if !valid_text(&clip.clip_id, 200)
                    || !valid_text(&clip.label, 60)
                    || !valid_text(&clip.created_at, 64)
                    || !valid_text(&clip.page_id, 200)
                    || clip.stroke_ids.is_empty()
                    || clip.stroke_ids.len() > 5000
                    || clip.stroke_ids.iter().any(|id| id.len() > 200)
                    || clip.sent_count > 0
                    || clip.last_sent_at.is_some()
                    || self.clips.iter().any(|item| item.clip_id == clip.clip_id)
                {
                    return Err(invalid());
                }
                let saved = ink::open_document(db, doc)?.ok_or_else(invalid)?;
                let snapshot =
                    InkSnapshotManifest::from_document(&saved.document, clip.captured_head_seq)
                        .map_err(|_| invalid())?;
                snapshot
                    .validate_selection(&clip.page_id, &clip.stroke_ids)
                    .map_err(|_| invalid())?;
                if self.clips.len() >= LIMIT {
                    let index = self
                        .clips
                        .iter()
                        .position(|c| c.sent_count > 0)
                        .unwrap_or(0);
                    self.clips.remove(index);
                }
                self.clips.push(clip);
            }
            InkClipEdit::Rename { clip_id, label } => {
                if !valid_text(&label, 60) {
                    return Err(invalid());
                }
                if let Some(clip) = self.clips.iter_mut().find(|c| c.clip_id == clip_id) {
                    clip.label = label;
                }
            }
            InkClipEdit::Remove { ids } => {
                if ids.len() > LIMIT {
                    return Err(invalid());
                }
                self.clips.retain(|c| !ids.contains(&c.clip_id));
            }
            InkClipEdit::Sent { ids, at } => {
                if ids.len() > LIMIT || !valid_text(&at, 64) {
                    return Err(invalid());
                }
                for clip in &mut self.clips {
                    if ids.contains(&clip.clip_id) {
                        clip.sent_count += 1;
                        clip.last_sent_at = Some(at.clone());
                    }
                }
            }
        }
        Ok(())
    }
}

impl SqliteArtifactStore {
    /// Serialize edits in acceptance order. Replay returns the latest tray,
    /// including any intervening changes, without applying the edit twice.
    pub fn sync_ink_clips(
        &mut self,
        doc: &str,
        credential: Option<&str>,
        now: i64,
        known: Option<i64>,
        request_id: &str,
        edit: Option<InkClipEdit>,
    ) -> Result<Option<InkClipTray>, SqliteStoreError> {
        let behavior = if edit.is_some() {
            TransactionBehavior::Immediate
        } else {
            TransactionBehavior::Deferred
        };
        let tx = self.connection.transaction_with_behavior(behavior)?;
        if let Some(key) = credential {
            if ink_lan::authenticate(&tx, key, now)?.document_id != doc {
                return Err(invalid());
            }
        } else {
            ink_note::require_active(&tx, doc)?;
        }
        let revision = revision(&tx, doc)?;
        if edit.is_none() && known == Some(revision) {
            return Ok(None);
        }
        let json: Option<String> = tx
            .query_row(
                "SELECT clips_json FROM ink_clip_trays WHERE document_id=?1",
                [doc],
                |row| row.get(0),
            )
            .optional()?;
        let mut tray = InkClipTray {
            revision,
            clips: serde_json::from_str(json.as_deref().unwrap_or("[]"))?,
        };
        if let Some(edit) = edit {
            if !valid_text(request_id, 200) {
                return Err(invalid());
            }
            let fingerprint = Sha256::digest(serde_json::to_vec(&edit)?).to_vec();
            let prior: Option<Vec<u8>> = tx
                .query_row(
                    "SELECT fingerprint FROM ink_clip_edits WHERE document_id=?1 AND request_id=?2",
                    params![doc, request_id],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(existing) = prior {
                if existing != fingerprint {
                    return Err(invalid());
                }
            } else {
                tray.apply(&tx, doc, edit)?;
                tray.revision += 1;
                tx.execute(
                    "INSERT INTO ink_clip_trays(document_id, revision, clips_json) VALUES (?1, ?2, ?3)
                     ON CONFLICT(document_id) DO UPDATE SET
                     revision=excluded.revision, clips_json=excluded.clips_json",
                    params![doc, tray.revision, serde_json::to_string(&tray.clips)?],
                )?;
                tx.execute(
                    "INSERT INTO ink_clip_edits VALUES (?1,?2,?3)",
                    params![doc, request_id, fingerprint],
                )?;
            }
        }
        tx.commit()?;
        Ok(Some(tray))
    }
}
