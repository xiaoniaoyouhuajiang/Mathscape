use super::*;
use mathscape_gym::sha256_raw_bytes;

/// A verified reference, constructible only inside the repository.
pub struct Object {
    hash: ContentHash,
    size: u64,
}
impl Object {
    pub fn hash(&self) -> &ContentHash {
        &self.hash
    }
    pub fn size(&self) -> u64 {
        self.size
    }
    pub(super) fn key(&self) -> &str {
        self.hash.as_str()
    }
    pub(super) fn register(&self, tx: &Transaction<'_>, now: i64) -> Result<()> {
        let n=tx.execute("INSERT INTO gym_objects(hash,byte_size,created_ms) VALUES(?,?,?) ON CONFLICT(hash) DO NOTHING",params![self.key(),self.size as i64,now])?;
        if n == 0 && lookup(tx, self.key())?.size != self.size {
            return Err(GymError::Object);
        }
        Ok(())
    }
}

/// Implemented by the managed workspace, never by a client-supplied path.
pub trait ObjectPool {
    fn promote(&self, object: &Object, bytes: &[u8]) -> Result<()>;
    fn read_verified(&self, object: &Object, limit: u64) -> Result<Vec<u8>>;
}
pub const MAX_OBJECT_BYTES: u64 = 16 * 1024 * 1024;

pub(super) fn lookup(db: &Connection, key: &str) -> Result<Object> {
    let size = db
        .query_row(
            "SELECT byte_size FROM gym_objects WHERE hash=?",
            [key],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        .ok_or(GymError::Object)?;
    Ok(Object {
        hash: ContentHash::parse(key)?,
        size: size as u64,
    })
}

impl Repository<'_> {
    pub(super) fn put(&self, bytes: &[u8]) -> Result<Object> {
        let size = bytes.len() as u64;
        check(size <= MAX_OBJECT_BYTES)?;
        let obj = Object {
            hash: sha256_raw_bytes(bytes),
            size,
        };
        self.pool.promote(&obj, bytes)?;
        Ok(obj)
    }
    pub(super) fn json(&self, value: &impl Serialize) -> Result<Object> {
        self.put(&serde_json::to_vec(value)?)
    }
    pub(super) fn read(&self, key: &str) -> Result<Vec<u8>> {
        let root = lookup(self.db, key)?;
        let bytes = self.pool.read_verified(&root, MAX_OBJECT_BYTES)?;
        let mut q = self.db.prepare(
            "WITH RECURSIVE reach(h) AS (
            VALUES(?1) UNION SELECT child_hash FROM gym_edges JOIN reach ON parent_hash=h
        ) SELECT h FROM reach WHERE h<>?1",
        )?;
        for child in q.query_map([key], |r| r.get::<_, String>(0))? {
            self.pool
                .read_verified(&lookup(self.db, &child?)?, MAX_OBJECT_BYTES)?;
        }
        Ok(bytes)
    }
    pub(super) fn decode<T: DeserializeOwned>(&self, key: &str) -> Result<T> {
        Ok(serde_json::from_slice(&self.read(key)?)?)
    }
}

/// External references extracted from an immutable manifest by the trusted importer.
pub struct Attachment<'a> {
    pub relation: &'a str,
    pub ordinal: u32,
    pub digest: &'a ContentHash,
    pub bytes: &'a [u8],
}
pub(super) struct Manifest<'a> {
    pub root: Object,
    children: Vec<(&'a str, u32, Object)>,
}
impl Repository<'_> {
    pub(super) fn manifest<'a>(
        &self,
        bytes: &[u8],
        edges: &[Attachment<'a>],
    ) -> Result<Manifest<'a>> {
        let root = self.put(bytes)?;
        let mut children = Vec::new();
        for edge in edges {
            check(!edge.relation.is_empty() && sha256_raw_bytes(edge.bytes) == *edge.digest)?;
            children.push((edge.relation, edge.ordinal, self.put(edge.bytes)?));
        }
        Ok(Manifest { root, children })
    }
}
impl Manifest<'_> {
    pub fn register(&self, tx: &Transaction<'_>, now: i64) -> Result<()> {
        self.root.register(tx, now)?;
        for (rel, ordinal, child) in &self.children {
            child.register(tx, now)?;
            tx.execute(
                "INSERT INTO gym_edges(parent_hash,relation,ordinal,child_hash)
                VALUES(?,?,?,?) ON CONFLICT DO NOTHING",
                params![self.root.key(), rel, ordinal, child.key()],
            )?;
            let stored: String = tx.query_row(
                "SELECT child_hash FROM gym_edges WHERE parent_hash=? AND relation=? AND ordinal=?",
                params![self.root.key(), rel, ordinal],
                |r| r.get(0),
            )?;
            check(stored == child.key())?;
        }
        Ok(())
    }
}

impl SqliteArtifactStore {
    /// Includes historical/withdrawn references. UNION terminates even on cyclic edges.
    pub fn gym_reachable(&self) -> std::result::Result<Vec<(String, u64)>, SqliteStoreError> {
        let mut q = self.connection.prepare(
            "WITH RECURSIVE reachable(h) AS (
            SELECT manifest_hash FROM gym_bundles
            UNION SELECT projection_hash FROM gym_items
            UNION SELECT frozen_hash FROM gym_items
            UNION SELECT locator_hash FROM gym_items
            UNION SELECT runtime_hash FROM gym_runtimes
            UNION SELECT manifest_hash FROM gym_generators
            UNION SELECT payload_hash FROM gym_generators
            UNION SELECT stage_hash FROM gym_stages
            UNION SELECT proposal_hash FROM gym_stages
            UNION SELECT report_hash FROM gym_runs
            UNION SELECT checkpoint_hash FROM gym_runs
            UNION SELECT grant_snapshot_hash FROM gym_runs
            UNION SELECT budget_hash FROM gym_runs
            UNION SELECT detail_hash FROM gym_events
            UNION SELECT checkpoint_hash FROM gym_batches
            UNION SELECT cases_hash FROM gym_batches
            UNION SELECT certificate_hash FROM gym_cases
            UNION SELECT trace_hash FROM gym_counterexamples
            UNION SELECT example_hash FROM gym_counterexamples
            UNION SELECT hypothesis_hash FROM gym_counterexamples
            UNION SELECT summary_hash FROM gym_handoffs
            UNION SELECT manifest_hash FROM gym_packets
            UNION SELECT policy_hash FROM gym_packets
            UNION SELECT teacher_hash FROM gym_packets
            UNION SELECT reader_hash FROM gym_packets
            UNION SELECT report_hash FROM gym_gate_a
            UNION SELECT statement_hash FROM gym_families
            UNION SELECT evidence_hash FROM gym_gate_b
            UNION SELECT judgment_hash FROM gym_answers
            UNION SELECT answer_hash FROM gym_answers
            UNION SELECT evidence_hash FROM gym_followups
            UNION SELECT child_hash FROM gym_edges JOIN reachable ON parent_hash=h
        ) SELECT h,byte_size FROM reachable LEFT JOIN gym_objects ON hash=h WHERE h IS NOT NULL",
        )?;
        Ok(
            q.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))?
                .collect::<rusqlite::Result<_>>()?,
        )
    }

    /// Offline restore check. Run after checkpointing WAL and stopping writers.
    pub fn gym_check_integrity(&self) -> std::result::Result<(), SqliteStoreError> {
        if self
            .connection
            .prepare("PRAGMA foreign_key_check")?
            .exists([])?
            || self
                .connection
                .query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))?
                != "ok"
        {
            return Err(SqliteStoreError::InvalidSchema(
                "database integrity check failed",
            ));
        }
        Ok(())
    }
}
