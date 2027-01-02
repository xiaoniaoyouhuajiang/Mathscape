//! Durable run queue. Host authorization and monotonic timing are inputs,
//! never worker-supplied values. UTC milliseconds are used for lease recovery.
use super::*;
use mathscape_gym::{GymRunState as State, SeedU64};
use serde::Deserialize;

const LEASE_MS: i64 = 20_000;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Budget {
    pub candidates: u32,
    pub bytes: i64,
    pub millis: i64,
    pub failures: u32,
}
impl Budget {
    fn covers(self, b: Self) -> bool {
        self.candidates >= b.candidates
            && self.bytes >= b.bytes
            && self.millis >= b.millis
            && self.failures >= b.failures
    }
    fn charge(&mut self, b: Self) -> Result<()> {
        if !self.covers(b) {
            return Err(GymError::Budget);
        }
        self.candidates -= b.candidates;
        self.bytes -= b.bytes;
        self.millis -= b.millis;
        self.failures -= b.failures;
        Ok(())
    }
}

/// Non-secret snapshot, supplied only after the host authenticates the caller.
#[derive(Serialize)]
pub struct Grant<'a> {
    pub grant_ref: &'a str,
    pub scope: &'a str,
    pub bundle: &'a str,
    pub manifest: &'a ContentHash,
    pub expires_ms: i64,
    pub max_submits: u32,
    pub ceiling: Budget,
    pub total: Budget,
}
#[derive(Serialize)]
pub struct Submit<'a> {
    pub stage: &'a str,
    pub runtime: &'a ContentHash,
    pub seed: SeedU64,
    pub budget: Budget,
    pub parent_run: Option<&'a str>,
}

#[derive(Debug)]
pub struct Run {
    pub seed: SeedU64,
    pub stage: String,
    pub version: String,
    pub state: State,
    pub seq: i64,
    pub attempted: i64,
    pub accepted: i64,
    pub reserved_bytes: i64,
    pub elapsed_ms: i64,
    pub next_index: i64,
    pub checkpoint: Option<ContentHash>,
    pub report: Option<ContentHash>,
}
#[derive(Debug, Clone)]
pub struct Lease {
    run: String,
    attempt: String,
    owner: String,
    epoch: i64,
    baseline: i64,
    budget: Budget,
}
impl Lease {
    pub fn run(&self) -> &str {
        &self.run
    }
    pub fn attempt(&self) -> &str {
        &self.attempt
    }
    pub fn epoch(&self) -> i64 {
        self.epoch
    }
    pub fn budget(&self) -> Budget {
        self.budget
    }
}
/// elapsed_ms is monotonic time since this attempt began, not a heartbeat delta.
#[derive(Clone, Copy)]
pub struct Tick {
    pub now: i64,
    pub elapsed_ms: i64,
}

fn snapshot(db: &Connection, run: &str) -> Result<Run> {
    let mut query = db.prepare(
        "SELECT state,seq,attempted,accepted,reserved_bytes,elapsed_ms,next_index,
                checkpoint_hash,report_hash,seed,stage_id,version_id
         FROM gym_runs WHERE run_id=?",
    )?;
    let mut rows = query.query([run])?;
    let row = rows.next()?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
    let seed: String = row.get("seed")?;
    let state: String = row.get("state")?;
    let checkpoint: Option<String> = row.get("checkpoint_hash")?;
    let report: Option<String> = row.get("report_hash")?;
    Ok(Run {
        seed: SeedU64::parse_decimal_str(&seed)?,
        stage: row.get("stage_id")?,
        version: row.get("version_id")?,
        state: serde_json::from_value(state.into())?,
        seq: row.get("seq")?,
        attempted: row.get("attempted")?,
        accepted: row.get("accepted")?,
        reserved_bytes: row.get("reserved_bytes")?,
        elapsed_ms: row.get("elapsed_ms")?,
        next_index: row.get("next_index")?,
        checkpoint: checkpoint.map(ContentHash::parse).transpose()?,
        report: report.map(ContentHash::parse).transpose()?,
    })
}

fn event(
    tx: &Transaction<'_>,
    run: &str,
    attempt: Option<&str>,
    kind: &str,
    now: i64,
    detail: Option<&Object>,
) -> Result<i64> {
    if let Some(obj) = detail {
        obj.register(tx, now)?;
    }
    one(tx.execute(
        "UPDATE gym_runs SET seq=seq+1,updated_ms=? WHERE run_id=?",
        params![now, run],
    )?)?;
    one(tx.execute(
        "INSERT INTO gym_events(run_id,seq,attempt_id,kind,at_ms,detail_hash)
        SELECT run_id,seq,?,?,?,? FROM gym_runs WHERE run_id=?",
        params![attempt, kind, now, detail.map(Object::key), run],
    )?)?;
    Ok(
        tx.query_row("SELECT seq FROM gym_runs WHERE run_id=?", [run], |r| {
            r.get(0)
        })?,
    )
}

fn allowed(db: &Connection, run: &str) -> Result<()> {
    let ok: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM gym_runs JOIN gym_bundles USING(bundle_id)
        JOIN gym_generators USING(version_id) WHERE run_id=? AND revoked_ms IS NULL
        AND execution IN ('builtin','bounded','isolated') AND lint='pass')",
        [run],
        |r| r.get(0),
    )?;
    if !ok {
        return Err(GymError::Denied);
    }
    Ok(())
}

fn authorize(db: &Connection, g: &Grant<'_>, s: &Submit<'_>, now: i64) -> Result<()> {
    let ok:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM gym_bundles b JOIN gym_stages s USING(bundle_id)
       JOIN gym_generators g USING(version_id) WHERE b.bundle_id=?1 AND b.scope_id=?2 AND b.manifest_hash=?3
       AND b.revoked_ms IS NULL AND stage_id=?4 AND purpose='experiment' AND disposition='ready'
       AND g.execution IN ('builtin','bounded','isolated') AND g.lint='pass'
       AND (?5 IS NULL OR EXISTS(SELECT 1 FROM gym_runs WHERE run_id=?5 AND bundle_id=b.bundle_id)))",
        params![g.bundle,g.scope,g.manifest.as_str(),s.stage,s.parent_run],|r|r.get(0))?;
    if !ok || now >= g.expires_ms || g.grant_ref.is_empty() {
        return Err(GymError::Denied);
    }
    Ok(())
}

fn used(db: &Connection, grant: &str) -> Result<Vec<(String, String)>> {
    let mut q = db.prepare(
        "SELECT grant_snapshot_hash,budget_hash FROM gym_runs WHERE grant_ref=? ORDER BY run_id",
    )?;
    Ok(q.query_map([grant], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

impl Repository<'_> {
    /// The run itself is the durable reservation. Charge the entire requested
    /// ceiling at submit, including for failed/cancelled runs. Read immutable
    /// budgets outside the writer lock and compare the set under the lock.
    pub fn submit(
        &mut self,
        g: &Grant<'_>,
        s: &Submit<'_>,
        request_id: &str,
        now: i64,
    ) -> Result<String> {
        authorize(self.db, g, s, now)?;
        let req = Request::new(g.scope, "submit", request_id, (g.grant_ref, s))?;
        let b = s.budget;
        check(b.candidates > 0 && b.bytes > 0 && b.millis > 0 && b.failures > 0)?;
        let grant = self.json(g)?;
        let budget = self.json(&b)?;
        self.read(g.manifest.as_str())?;
        self.read(s.runtime.as_str())?;
        let previous = used(self.db, g.grant_ref)?;
        let mut total = g.total;
        for (pin, digest) in &previous {
            if pin != grant.key() {
                return Err(GymError::Denied);
            }
            total.charge(self.decode(digest)?)?;
        }
        let tx = immediate(self.db)?;
        authorize(&tx, g, s, now)?;
        if let Some(v) = req.replay(&tx)? {
            return Ok(v);
        }
        if used(&tx, g.grant_ref)? != previous {
            return Err(GymError::Lost);
        }
        if previous.len() >= g.max_submits as usize || !g.ceiling.covers(b) {
            return Err(GymError::Budget);
        }
        total.charge(b)?;
        grant.register(&tx, now)?;
        budget.register(&tx, now)?;
        let run = id(&tx)?;
        one(tx.execute("INSERT INTO gym_runs(run_id,stage_id,bundle_id,version_id,runtime_hash,parent_run,seed,budget_hash,
            grant_ref,grant_snapshot_hash,state,created_ms,updated_ms)
            SELECT ?,stage_id,bundle_id,version_id,?,?,?,?,?,?,'queued',?,? FROM gym_stages WHERE stage_id=?",
            params![run,s.runtime.as_str(),s.parent_run,s.seed.to_decimal_string(),budget.key(),g.grant_ref,grant.key(),now,now,s.stage])?)?;
        event(&tx, &run, None, "queued", now, None)?;
        req.commit(tx, run, now)
    }

    pub fn run(&self, run: &str) -> Result<Run> {
        snapshot(self.db, run)
    }

    /// Read through the run reference, never a caller-supplied digest.
    pub fn report(&self, run: &str) -> Result<Vec<u8>> {
        allowed(self.db, run)?;
        let s = snapshot(self.db, run)?;
        check(s.state == State::Succeeded)?;
        let bytes = self.read(s.report.ok_or(GymError::Object)?.as_str())?;
        allowed(self.db, run)?;
        Ok(bytes)
    }

    pub fn next_queued(&self, runtime: &ContentHash) -> Result<Option<String>> {
        Ok(self.db.query_row("SELECT run_id FROM gym_runs JOIN gym_bundles USING(bundle_id) JOIN gym_generators USING(version_id)
            WHERE state='queued' AND runtime_hash=? AND revoked_ms IS NULL AND execution IN ('builtin','bounded','isolated')
            ORDER BY gym_runs.created_ms,run_id LIMIT 1",[runtime.as_str()],|r|r.get(0)).optional()?)
    }

    fn inputs(&self, run: &str, runtime: &ContentHash) -> Result<(Budget, Run)> {
        allowed(self.db, run)?;
        let snap = snapshot(self.db, run)?;
        let keys=self.db.query_row("SELECT r.budget_hash,r.grant_snapshot_hash,b.manifest_hash,s.proposal_hash,s.stage_hash,
            g.payload_hash,g.manifest_hash,r.runtime_hash FROM gym_runs r JOIN gym_bundles b USING(bundle_id)
            JOIN gym_generators g USING(version_id) JOIN gym_stages s USING(stage_id)
            WHERE run_id=? AND r.runtime_hash=?",params![run,runtime.as_str()],
            |r|(0..8).map(|i|r.get::<_,String>(i)).collect::<rusqlite::Result<Vec<_>>>()).optional()?.ok_or(GymError::Denied)?;
        for h in &keys[1..] {
            self.read(h)?;
        }
        if let Some(h) = &snap.checkpoint {
            self.read(h.as_str())?;
        }
        let budget: Budget = self.decode(&keys[0])?;
        if snap.elapsed_ms >= budget.millis
            || snap.attempted >= i64::from(budget.candidates)
            || snap.reserved_bytes >= budget.bytes
        {
            return Err(GymError::Budget);
        }
        Ok((budget, snap))
    }

    pub fn claim(
        &mut self,
        run: &str,
        owner: &str,
        runtime: &ContentHash,
        now: i64,
    ) -> Result<Lease> {
        check(!owner.is_empty())?;
        let (budget, s) = self.inputs(run, runtime)?;
        let tx = immediate(self.db)?;
        allowed(&tx, run)?;
        one(tx.execute("UPDATE gym_runs SET state='running' WHERE run_id=? AND state='queued' AND seq=? AND runtime_hash=?",
            params![run,s.seq,runtime.as_str()])?)?;
        let epoch = tx.query_row(
            "SELECT COALESCE(max(epoch),0)+1 FROM gym_attempts WHERE run_id=?",
            [run],
            |r| r.get(0),
        )?;
        let attempt = id(&tx)?;
        one(tx.execute("INSERT INTO gym_attempts(attempt_id,run_id,epoch,owner,state,lease_until_ms,started_ms)
            VALUES(?,?,?,?,'live',?,?)",params![attempt,run,epoch,owner,now.checked_add(LEASE_MS).ok_or(GymError::Invalid)?,now])?)?;
        event(&tx, run, Some(&attempt), "running", now, None)?;
        tx.commit()?;
        Ok(Lease {
            run: run.into(),
            attempt,
            epoch,
            owner: owner.into(),
            budget,
            baseline: s.elapsed_ms,
        })
    }

    /// Runtime input is the approved, frozen stage from the current lease.
    pub fn stage_bytes(&self, l: &Lease, now: i64) -> Result<Vec<u8>> {
        let s = snapshot(self.db, &l.run)?;
        let key: String = self.db.query_row(
            "SELECT stage_hash FROM gym_stages WHERE stage_id=?",
            [&s.stage],
            |r| r.get(0),
        )?;
        let bytes = self.read(&key)?;
        self.check_lease(l, now, s.seq)?;
        Ok(bytes)
    }

    pub fn checkpoint(&self, l: &Lease, now: i64) -> Result<Option<Vec<u8>>> {
        let s = snapshot(self.db, &l.run)?;
        let data = s.checkpoint.map(|h| self.read(h.as_str())).transpose()?;
        self.check_lease(l, now, s.seq)?;
        Ok(data)
    }

    fn check_lease(&self, l: &Lease, now: i64, seq: i64) -> Result<()> {
        let ok:bool=self.db.query_row("SELECT EXISTS(SELECT 1 FROM gym_attempts a JOIN gym_runs r USING(run_id)
            JOIN gym_bundles b USING(bundle_id) JOIN gym_generators g USING(version_id)
            WHERE a.state='live' AND r.state='running' AND a.attempt_id=? AND lease_until_ms>? AND r.seq=?
            AND a.run_id=? AND a.owner=? AND a.epoch=? AND b.revoked_ms IS NULL
            AND g.execution IN ('builtin','bounded','isolated'))",
            params![l.attempt,now,seq,l.run,l.owner,l.epoch],|r|r.get(0))?;
        if !ok {
            return Err(GymError::Lost);
        }
        Ok(())
    }

    pub fn heartbeat(&mut self, l: &Lease, t: Tick) -> Result<()> {
        let tx = immediate(self.db)?;
        live(&tx, l, t)?;
        one(tx.execute(
            "UPDATE gym_attempts SET lease_until_ms=?1 WHERE attempt_id=?2 AND state='live'
            AND lease_until_ms>?3 AND lease_until_ms<=?1",
            params![
                t.now.checked_add(LEASE_MS).ok_or(GymError::Invalid)?,
                l.attempt,
                t.now
            ],
        )?)?;
        Ok(tx.commit()?)
    }

    pub fn resume(
        &mut self,
        run: &str,
        expected_seq: i64,
        runtime: &ContentHash,
        now: i64,
    ) -> Result<()> {
        let (_, s) = self.inputs(run, runtime)?;
        if s.seq != expected_seq {
            return Err(GymError::Lost);
        }
        check(s.checkpoint.is_some() || s.next_index == 0)?;
        let tx = immediate(self.db)?;
        allowed(&tx, run)?;
        one(tx.execute("UPDATE gym_runs SET state='queued' WHERE run_id=? AND state='interrupted' AND seq=? AND runtime_hash=?",
            params![run,expected_seq,runtime.as_str()])?)?;
        event(&tx, run, None, "resumed", now, None)?;
        Ok(tx.commit()?)
    }
}

// One short write transaction holds the SQLite writer lock from this CAS
// through the dependent mutations. No other writer can revoke or cancel in between.
fn live(tx: &Transaction<'_>, l: &Lease, t: Tick) -> Result<()> {
    let elapsed = l
        .baseline
        .checked_add(t.elapsed_ms)
        .ok_or(GymError::Invalid)?;
    check(t.elapsed_ms >= 0)?;
    allowed(tx, &l.run)?;
    one(tx.execute("UPDATE gym_runs SET elapsed_ms=?1,updated_ms=?3 WHERE run_id=?2 AND state='running' AND elapsed_ms<=?1
        AND updated_ms<=?3 AND EXISTS(SELECT 1 FROM gym_attempts WHERE run_id=?2 AND attempt_id=?4 AND owner=?5
        AND epoch=?6 AND state='live' AND lease_until_ms>?3 AND started_ms<=?3)",
        params![elapsed,l.run,t.now,l.attempt,l.owner,l.epoch])?)?;
    if elapsed > l.budget.millis {
        return Err(GymError::Budget);
    }
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct Reservation {
    run: String,
    attempt: String,
    seq: i64,
    first: i64,
    count: u32,
    bytes: i64,
}
impl Reservation {
    pub fn first(&self) -> i64 {
        self.first
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Accepted,
    Rejected,
    Duplicate,
    Unknown,
    Invalid,
    Unsupported,
}
pub struct Example<'a> {
    pub hypothesis: &'a [u8],
    pub example: &'a [u8],
    pub trace: &'a [u8],
}
pub struct Case<'a> {
    pub structure_key: Option<&'a str>,
    pub outcome: Outcome,
    pub reason: Option<&'a str>,
    pub certificate: Option<&'a [u8]>,
    pub counterexample: Option<Example<'a>>,
}
pub struct Batch<'a> {
    pub cases: &'a [Case<'a>],
    pub raw: &'a [u8],
    pub checkpoint: &'a [u8],
}

impl Repository<'_> {
    pub fn reserve(
        &mut self,
        l: &Lease,
        t: Tick,
        first: i64,
        count: u32,
        bytes: i64,
    ) -> Result<Reservation> {
        check((1..=16).contains(&count) && bytes > 0)?;
        let s = snapshot(self.db, &l.run)?;
        let reservation = Reservation {
            run: l.run.clone(),
            attempt: l.attempt.clone(),
            seq: s.seq + 1,
            first,
            count,
            bytes,
        };
        let detail = self.json(&reservation)?;
        let tx = immediate(self.db)?;
        live(&tx, l, t)?;
        let failures:i64=tx.query_row("SELECT count(*) FROM gym_cases WHERE run_id=? AND outcome IN ('unknown','invalid','unsupported')",
            [&l.run],|r|r.get(0))?;
        if failures >= i64::from(l.budget.failures)
            || s.attempted > i64::from(l.budget.candidates) - i64::from(count)
            || s.reserved_bytes > l.budget.bytes - bytes
        {
            return Err(GymError::Budget);
        }
        one(tx.execute(
            "UPDATE gym_runs SET attempted=attempted+?1,reserved_bytes=reserved_bytes+?2
            WHERE run_id=?3 AND state='running' AND next_index=?4 AND seq=?5
            AND NOT EXISTS(SELECT 1 FROM gym_events WHERE run_id=?3 AND seq=?5 AND kind='reserve')",
            params![count, bytes, l.run, first, s.seq],
        )?)?;
        event(
            &tx,
            &l.run,
            Some(&l.attempt),
            "reserve",
            t.now,
            Some(&detail),
        )?;
        tx.commit()?;
        Ok(reservation)
    }

    pub fn batch(&mut self, l: &Lease, t: Tick, r: &Reservation, b: &Batch<'_>) -> Result<()> {
        check(l.run == r.run && l.attempt == r.attempt && b.cases.len() == r.count as usize)?;
        let mut bytes = b.raw.len().saturating_add(b.checkpoint.len());
        let mut accepted = 0;
        for c in b.cases {
            if c.outcome == Outcome::Accepted {
                check(c.certificate.is_some_and(|v| !v.is_empty()))?;
                accepted += 1;
            }
            bytes = bytes.saturating_add(c.certificate.map_or(0, <[u8]>::len));
            if let Some(ex) = &c.counterexample {
                for v in [ex.hypothesis, ex.example, ex.trace] {
                    bytes = bytes.saturating_add(v.len())
                }
            }
        }
        if bytes as u64 > r.bytes as u64 {
            return Err(GymError::Budget);
        }
        let raw = self.put(b.raw)?;
        let checkpoint = self.put(b.checkpoint)?;
        let mut rows = Vec::new();
        for c in b.cases {
            let cert = c.certificate.map(|v| self.put(v)).transpose()?;
            let example = if let Some(ex) = &c.counterexample {
                Some([
                    self.put(ex.hypothesis)?,
                    self.put(ex.example)?,
                    self.put(ex.trace)?,
                ])
            } else {
                None
            };
            rows.push((c, cert, example));
        }
        let tx = immediate(self.db)?;
        live(&tx, l, t)?;
        raw.register(&tx, t.now)?;
        checkpoint.register(&tx, t.now)?;
        let end = r.first + i64::from(r.count);
        one(tx.execute("UPDATE gym_runs SET next_index=?1,accepted=accepted+?2,checkpoint_hash=?3
            WHERE run_id=?4 AND seq=?5 AND next_index=?6 AND state='running'
            AND EXISTS(SELECT 1 FROM gym_events WHERE run_id=?4 AND seq=?5 AND kind='reserve' AND attempt_id=?7)",
            params![end,accepted,checkpoint.key(),l.run,r.seq,r.first,l.attempt])?)?;
        one(tx.execute("INSERT INTO gym_batches(run_id,first_idx,end_exclusive,attempt_id,cases_hash,checkpoint_hash)
            VALUES(?,?,?,?,?,?)",params![l.run,r.first,end,l.attempt,raw.key(),checkpoint.key()])?)?;
        for (i, (c, cert, example)) in rows.iter().enumerate() {
            if let Some(obj) = cert {
                obj.register(&tx, t.now)?;
            }
            let idx = r.first + i as i64;
            one(tx.execute("INSERT INTO gym_cases(run_id,idx,batch_start,structure_key,outcome,reason,certificate_hash)
                VALUES(?,?,?,?,?,?,?)",params![l.run,idx,r.first,c.structure_key,serde_json::to_value(c.outcome)?.as_str(),c.reason,cert.as_ref().map(Object::key)])?)?;
            if let Some([hyp, ex, trace]) = example {
                for obj in [hyp, ex, trace] {
                    obj.register(&tx, t.now)?;
                }
                one(tx.execute("INSERT INTO gym_counterexamples(counterexample_id,run_id,idx,hypothesis_hash,example_hash,trace_hash,minimality)
                    VALUES(?,?,?,?,?,?,'unchecked')",params![id(&tx)?,l.run,idx,hyp.key(),ex.key(),trace.key()])?)?;
            }
        }
        event(&tx, &l.run, Some(&l.attempt), "batch", t.now, None)?;
        Ok(tx.commit()?)
    }

    /// Returns zero on a lost race. Raw output may already be an orphan.
    pub fn finish(&mut self, l: &Lease, t: Tick, report: &[u8]) -> Result<usize> {
        let obj = self.put(report)?;
        let tx = immediate(self.db)?;
        match live(&tx, l, t) {
            Err(GymError::Lost | GymError::Denied) => return Ok(0),
            other => other?,
        }
        let size = report.len() as i64;
        if snapshot(&tx, &l.run)?.reserved_bytes > l.budget.bytes - size {
            return Err(GymError::Budget);
        }
        obj.register(&tx, t.now)?;
        let n=tx.execute("UPDATE gym_runs SET state='succeeded',report_hash=?1,reserved_bytes=reserved_bytes+?3 WHERE run_id=?2 AND state='running'
            AND NOT EXISTS(SELECT 1 FROM gym_events WHERE run_id=?2 AND seq=gym_runs.seq AND kind='reserve')",
            params![obj.key(),l.run,size])?;
        if n == 0 {
            return Ok(0);
        }
        one(n)?;
        end(&tx, &l.run, &l.attempt, "succeeded", t.now)?;
        event(
            &tx,
            &l.run,
            Some(&l.attempt),
            "succeeded",
            t.now,
            Some(&obj),
        )?;
        tx.commit()?;
        Ok(n)
    }

    pub fn fail(&mut self, l: &Lease, t: Tick) -> Result<()> {
        let tx = immediate(self.db)?;
        match live(&tx, l, t) {
            Ok(()) | Err(GymError::Budget) => {}
            Err(e) => return Err(e),
        }
        one(tx.execute(
            "UPDATE gym_runs SET state='failed' WHERE run_id=? AND state='running'",
            [&l.run],
        )?)?;
        end(&tx, &l.run, &l.attempt, "failed", t.now)?;
        event(&tx, &l.run, Some(&l.attempt), "failed", t.now, None)?;
        Ok(tx.commit()?)
    }

    pub fn cancel(&mut self, run: &str, now: i64) -> Result<State> {
        let tx = immediate(self.db)?;
        let state = cancel(&tx, run, now)?;
        tx.commit()?;
        Ok(state)
    }

    /// Only after the supervisor confirms this attempt has stopped.
    pub fn cancelled(&mut self, l: &Lease, now: i64) -> Result<()> {
        let tx = immediate(self.db)?;
        one(tx.execute(
            "UPDATE gym_attempts SET state='cancelled',ended_ms=? WHERE run_id=? AND attempt_id=?
            AND owner=? AND epoch=? AND state='live'",
            params![now, l.run, l.attempt, l.owner, l.epoch],
        )?)?;
        cancelled(&tx, &l.run, Some(&l.attempt), now)?;
        Ok(tx.commit()?)
    }

    pub fn revoke_bundle(&mut self, scope: &str, bundle: &str, now: i64) -> Result<Vec<String>> {
        let tx = immediate(self.db)?;
        one(tx.execute("UPDATE gym_bundles SET revoked_ms=? WHERE bundle_id=? AND scope_id=? AND revoked_ms IS NULL",
            params![now,bundle,scope])?)?;
        let runs=tx.prepare("SELECT run_id FROM gym_runs WHERE bundle_id=? AND state IN ('running','queued','interrupted','cancel_requested')")?
            .query_map([bundle],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        for run in &runs {
            cancel(&tx, run, now)?;
        }
        tx.commit()?;
        Ok(runs)
    }

    pub fn revoke_generator(&mut self, version: &str, now: i64) -> Result<Vec<String>> {
        let tx = immediate(self.db)?;
        one(tx.execute("UPDATE gym_generators SET execution='revoked' WHERE version_id=? AND execution<>'revoked'",[version])?)?;
        let runs=tx.prepare("SELECT run_id FROM gym_runs WHERE version_id=? AND state IN ('running','queued','interrupted','cancel_requested')")?
            .query_map([version],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        for run in &runs {
            cancel(&tx, run, now)?;
        }
        tx.commit()?;
        Ok(runs)
    }

    /// Keep queued work and unexpired foreign leases. Pass only owners known
    /// by the supervisor to be dead. Never implicitly resume interrupted work.
    pub fn restart(&mut self, now: i64, dead_owners: &[&str]) -> Result<Vec<String>> {
        let tx = immediate(self.db)?;
        let rows=tx.prepare("SELECT r.run_id,r.state,a.attempt_id,a.owner,a.lease_until_ms,a.started_ms,r.updated_ms
            FROM gym_runs r LEFT JOIN gym_attempts a ON a.run_id=r.run_id AND a.state='live'
            WHERE r.state IN ('running','cancel_requested')")?.query_map([],|r|Ok((
                r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?,
                r.get::<_,Option<String>>(3)?,r.get::<_,Option<i64>>(4)?,r.get::<_,Option<i64>>(5)?,r.get::<_,i64>(6)?
            )))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut changed = Vec::new();
        for (run, state, attempt, owner, until, started, updated) in rows {
            if let (Some(attempt), Some(owner), Some(until)) = (&attempt, owner, until) {
                if until > now && !dead_owners.contains(&owner.as_str()) {
                    continue;
                }
                end(&tx, &run, attempt, "lost", now)?;
            }
            if state == "cancel_requested" {
                cancelled(&tx, &run, attempt.as_deref(), now)?;
            } else {
                // Conservatively account for time after the last persisted tick.
                let extra = now
                    .min(until.unwrap_or(now))
                    .saturating_sub(updated.max(started.unwrap_or(updated)))
                    .max(0);
                one(tx.execute(
                    "UPDATE gym_runs SET state='interrupted',elapsed_ms=elapsed_ms+?
                    WHERE run_id=? AND state='running'",
                    params![extra, run],
                )?)?;
                event(&tx, &run, attempt.as_deref(), "interrupted", now, None)?;
            }
            changed.push(run);
        }
        tx.commit()?;
        Ok(changed)
    }
}

fn end(tx: &Transaction<'_>, run: &str, attempt: &str, state: &str, now: i64) -> Result<()> {
    one(tx.execute("UPDATE gym_attempts SET state=?,ended_ms=? WHERE run_id=? AND attempt_id=? AND state='live'",
        params![state,now,run,attempt])?)
}
fn cancelled(tx: &Transaction<'_>, run: &str, attempt: Option<&str>, now: i64) -> Result<()> {
    one(tx.execute(
        "UPDATE gym_runs SET state='cancelled' WHERE run_id=? AND state='cancel_requested'",
        [run],
    )?)?;
    event(tx, run, attempt, "cancelled", now, None)?;
    Ok(())
}
fn cancel(tx: &Transaction<'_>, run: &str, now: i64) -> Result<State> {
    let state = snapshot(tx, run)?.state;
    if !matches!(state, State::Queued | State::Running | State::Interrupted) {
        return Ok(state);
    }
    one(tx.execute("UPDATE gym_runs SET state='cancel_requested' WHERE run_id=? AND state IN ('queued','running','interrupted')",[run])?)?;
    let attempt = tx
        .query_row(
            "SELECT attempt_id FROM gym_attempts WHERE run_id=? AND state='live'",
            [run],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    event(tx, run, attempt.as_deref(), "cancel_requested", now, None)?;
    if attempt.is_none() {
        cancelled(tx, run, None, now)?;
        Ok(State::Cancelled)
    } else {
        Ok(State::CancelRequested)
    }
}
