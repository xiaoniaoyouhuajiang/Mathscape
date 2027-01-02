use super::*;
use mathscape_gym::{
    DomainTask, GYM_POLICY_VERSION, GYM_PROTOCOL_VERSION, GeneratorRef, PINNED_CORE_SHA256,
    PINNED_SCHEMA_SHA256, PINNED_VERIFIER_SHA256, Pinned, RuntimeManifest,
};

/// Inputs come from the trusted importer. Policy approval for executable
/// recipes and dynamic generators is deliberately outside this API.
pub struct Builtin<'a> {
    pub version: &'a str,
    pub lineage: &'a GeneratorRef,
    pub revision: u32,
    pub domain: DomainTask,
    pub payload: &'a [u8],
    pub manifest: &'a [u8],
}
pub struct Experiment<'a> {
    pub scope: &'a str,
    pub bundle: &'a str,
    pub manifest: &'a [u8],
    pub attachments: &'a [Attachment<'a>],
    pub stage: &'a str,
    pub version: &'a str,
    pub proposal: &'a [u8],
    pub stage_bytes: &'a [u8],
    pub round: &'a str,
}

impl Repository<'_> {
    pub fn register_runtime(&mut self, raw: &[u8], profile: &str, now: i64) -> Result<ContentHash> {
        let r = Pinned::<RuntimeManifest>::from_raw_json(raw)?.decoded;
        check(
            r.schema == "gym-runtime/1"
                && r.protocol == GYM_PROTOCOL_VERSION
                && r.core_sha256.as_str() == PINNED_CORE_SHA256
                && r.verifier_sha256.as_str() == PINNED_VERIFIER_SHA256
                && r.schema_sha256.as_str() == PINNED_SCHEMA_SHA256
                && r.policy_version == GYM_POLICY_VERSION,
        )?;
        let obj = self.put(raw)?;
        let tx = immediate(self.db)?;
        obj.register(&tx, now)?;
        tx.execute("INSERT INTO gym_runtimes(runtime_hash,profile_fingerprint,protocol,backend,core_hash,verifier_hash,recorded_ms)
            VALUES(?,?,?,?,?,?,?) ON CONFLICT(runtime_hash) DO NOTHING",
            params![obj.key(),profile,r.protocol,serde_json::to_value(r.backend_kind)?.as_str(),r.core_sha256.as_str(),r.verifier_sha256.as_str(),now])?;
        check(tx.query_row(
            "SELECT profile_fingerprint=? FROM gym_runtimes WHERE runtime_hash=?",
            params![profile, obj.key()],
            |r| r.get(0),
        )?)?;
        tx.commit()?;
        Ok(obj.hash().clone())
    }

    pub fn register_builtin(&mut self, g: &Builtin<'_>, now: i64) -> Result<()> {
        let payload = self.put(g.payload)?;
        let manifest = self.put(g.manifest)?;
        let tx = immediate(self.db)?;
        payload.register(&tx, now)?;
        manifest.register(&tx, now)?;
        one(tx.execute("INSERT INTO gym_generators(version_id,lineage_id,revision,domain,kind,payload_hash,manifest_hash,lint,execution,policy_rev,created_ms)
             VALUES(?,?,?,?,'builtin',?,?,'pass','builtin',?,?)",
             params![g.version,g.lineage.as_str(),g.revision,g.domain.as_str(),payload.key(),manifest.key(),GYM_POLICY_VERSION,now])?)?;
        Ok(tx.commit()?)
    }

    /// Resolve by the host-authorized bundle reference, verifying every
    /// reachable dependency even when only the manifest is requested.
    pub fn bundle_manifest(&self, scope: &str, bundle: &str) -> Result<Vec<u8>> {
        let resolve = || {
            self.db.query_row(
            "SELECT manifest_hash FROM gym_bundles WHERE bundle_id=? AND scope_id=? AND revoked_ms IS NULL",
            params![bundle,scope],|r|r.get::<_,String>(0)
        ).optional()?.ok_or(GymError::Denied)
        };
        let hash = resolve()?;
        let bytes = self.read(&hash)?;
        if resolve()? != hash {
            return Err(GymError::Denied);
        }
        Ok(bytes)
    }

    /// Freeze a new experiment bundle and its first approved stage.
    pub fn stage_experiment(&mut self, e: &Experiment<'_>, now: i64) -> Result<()> {
        let bundle = self.manifest(e.manifest, e.attachments)?;
        let proposal = self.put(e.proposal)?;
        let stage = self.put(e.stage_bytes)?;
        let tx = immediate(self.db)?;
        bundle.register(&tx, now)?;
        proposal.register(&tx, now)?;
        stage.register(&tx, now)?;
        one(tx.execute(
            "INSERT INTO gym_bundles(bundle_id,manifest_hash,scope_id,created_ms) VALUES(?,?,?,?)",
            params![e.bundle, bundle.root.key(), e.scope, now],
        )?)?;
        one(tx.execute("INSERT INTO gym_stages(stage_id,bundle_id,version_id,disposition,proposal_hash,stage_hash,round_ref,created_ms)
            VALUES(?,?,?,'ready',?,?,?,?)",params![e.stage,e.bundle,e.version,proposal.key(),stage.key(),e.round,now])?)?;
        Ok(tx.commit()?)
    }
}
