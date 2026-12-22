//! Learner-owned paths. A route is the concurrency boundary; step identity
//! is independent of its position in the ordered snapshot.
use crate::{SqliteArtifactStore, SqliteStoreError, inquiries::invariant};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReadingPin {
    Markdown {
        artifact_id: String,
        content_hash: String,
        start: u64,
        end: u64,
    },
    Pdf {
        artifact_id: String,
        content_hash: String,
        first: u32,
        last: u32,
    },
    Source {
        object_id: String,
        revision: String,
        /// A semantic unit can keep its revision while its span changes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        span_revision: Option<String>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudyReading {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_reason: Option<String>,
    /// None means an explicit gap, not a search query or a live alias.
    pub pin: Option<ReadingPin>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudyStep {
    pub id: String,
    pub action: String,
    // Omit absent metadata to preserve the canonical payload of pre-extension retries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub criterion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u16>,
    pub readings: Vec<StudyReading>,
    pub last_attempt: String,
    pub skipped: bool,
    #[serde(default)]
    pub completed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudyRoute {
    pub id: String,
    pub inquiry_id: String,
    /// Zero for a new client-generated ID; otherwise the revision read.
    pub revision: i64,
    pub goal: String,
    pub steps: Vec<StudyStep>,
    pub resume_step_id: Option<String>,
}

pub(crate) fn validate_schema(db: &Connection) -> Result<(), SqliteStoreError> {
    db.prepare("SELECT route_id,inquiry_id,revision,goal,steps_json,resume_step_id FROM study_routes LIMIT 0")?;
    db.prepare("SELECT request_id,route_id,base_revision,digest FROM study_route_writes LIMIT 0")?;
    Ok(())
}

fn present(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 512 && !s.contains(char::is_control)
}
fn physical(id: &str, hash: &str) -> bool {
    mathscape_domain::ContentHash::parse(hash).is_ok()
        && id.strip_prefix("mathscape:artifact/sha256/") == hash.strip_prefix("sha256:")
}

impl ReadingPin {
    pub fn is_valid(&self) -> bool {
        match self {
            Self::Markdown {
                artifact_id,
                content_hash,
                start,
                end,
            } => {
                physical(artifact_id, content_hash) && start < end && *end <= 9_007_199_254_740_991
            }
            Self::Pdf {
                artifact_id,
                content_hash,
                first,
                last,
            } => physical(artifact_id, content_hash) && *first > 0 && first <= last,
            Self::Source {
                object_id,
                revision,
                span_revision,
            } => {
                present(object_id)
                    && mathscape_domain::StableId::parse(object_id.as_str()).is_ok()
                    && mathscape_domain::RevisionId::parse(revision.as_str()).is_ok()
                    && span_revision
                        .as_ref()
                        .is_none_or(|v| mathscape_domain::RevisionId::parse(v.as_str()).is_ok())
            }
        }
    }
}
impl StudyRoute {
    fn validate(&self) -> Result<(), SqliteStoreError> {
        let mut ids = HashSet::new();
        if !present(&self.id)
            || !present(&self.inquiry_id)
            || self.revision < 0
            || self.revision >= 9_007_199_254_740_991
            || self.goal.trim().is_empty()
            || self.steps.is_empty()
            || self.steps.len() > 64
        {
            return Err(invariant("invalid study route"));
        }
        for step in &self.steps {
            if !present(&step.id)
                || !ids.insert(&step.id)
                || step.action.trim().is_empty()
                || step.minutes.is_some_and(|m| !(1..=1440).contains(&m))
                || step.readings.len() > 64
                || step.readings.iter().any(|r| {
                    r.label.trim().is_empty() || r.pin.as_ref().is_some_and(|p| !p.is_valid())
                })
            {
                return Err(invariant("invalid study step or reading"));
            }
        }
        if self.resume_step_id.as_ref().is_some_and(|id| {
            !self
                .steps
                .iter()
                .any(|s| &s.id == id && !s.skipped && !s.completed)
        }) {
            return Err(invariant("invalid study route resume step"));
        }
        Ok(())
    }
}

impl SqliteArtifactStore {
    pub fn study_routes(&self, inquiry_id: &str) -> Result<Vec<StudyRoute>, SqliteStoreError> {
        let mut stmt=self.connection.prepare("SELECT route_id,revision,goal,steps_json,resume_step_id FROM study_routes WHERE inquiry_id=?1 ORDER BY rowid")?;
        let mut rows = stmt.query([inquiry_id])?;
        let mut routes = Vec::new();
        while let Some(row) = rows.next()? {
            routes.push(StudyRoute {
                id: row.get(0)?,
                inquiry_id: inquiry_id.into(),
                revision: row.get(1)?,
                goal: row.get(2)?,
                steps: serde_json::from_str(&row.get::<_, String>(3)?)?,
                resume_step_id: row.get(4)?,
            });
        }
        Ok(routes)
    }

    /// An identical retry succeeds even after a subsequent edit. The caller
    /// always reloads current state instead of installing a stale reply.
    pub fn save_study_route(
        &mut self,
        request_id: &str,
        route: &StudyRoute,
    ) -> Result<(), SqliteStoreError> {
        if !present(request_id) {
            return Err(invariant("invalid request ID"));
        }
        route.validate()?;
        let payload = serde_json::to_vec(route)?;
        if payload.len() > 1_048_576 {
            return Err(invariant("study route too large"));
        }
        let digest = format!("{:x}", Sha256::digest(&payload));
        let tx = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let prior: Option<String> = tx
            .query_row(
                "SELECT digest FROM study_route_writes WHERE request_id=?1",
                [request_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(prior) = prior {
            return if prior == digest {
                Ok(())
            } else {
                Err(invariant("study_route_conflict"))
            };
        }
        let steps = serde_json::to_string(&route.steps)?;
        let n = if route.revision == 0 {
            tx.execute("INSERT INTO study_routes(route_id,inquiry_id,revision,goal,steps_json,resume_step_id)
                SELECT ?1,inquiry_id,1,?3,?4,?5 FROM inquiries WHERE inquiry_id=?2 ON CONFLICT(route_id) DO NOTHING",params![route.id,route.inquiry_id,route.goal,steps,route.resume_step_id])?
        } else {
            tx.execute("UPDATE study_routes SET revision=revision+1,goal=?3,steps_json=?4,resume_step_id=?5 WHERE route_id=?1 AND inquiry_id=?2 AND revision=?6",params![route.id,route.inquiry_id,route.goal,steps,route.resume_step_id,route.revision])?
        };
        if n != 1 {
            return Err(invariant("study_route_conflict"));
        }
        tx.execute(
            "INSERT INTO study_route_writes(route_id,base_revision,digest,request_id) VALUES(?1,?2,?3,?4)",params![route.id,route.revision,digest,request_id])?;
        tx.commit()?;
        Ok(())
    }

    /// Removes a learner-owned study route and its write ledger rows.
    pub fn delete_study_route(
        &mut self,
        route_id: &str,
        inquiry_id: &str,
    ) -> Result<bool, SqliteStoreError> {
        if !present(route_id) || !present(inquiry_id) {
            return Err(invariant("invalid study route delete arguments"));
        }
        let tx = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM study_routes WHERE route_id=?1 AND inquiry_id=?2",
                params![route_id, inquiry_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Ok(false);
        }
        tx.execute(
            "DELETE FROM study_route_writes WHERE route_id=?1",
            [route_id],
        )?;
        let n = tx.execute(
            "DELETE FROM study_routes WHERE route_id=?1 AND inquiry_id=?2",
            params![route_id, inquiry_id],
        )?;
        tx.commit()?;
        Ok(n > 0)
    }
}
