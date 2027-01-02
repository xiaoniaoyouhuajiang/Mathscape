use super::*;
use mathscape_gym::{
    GYM_POLICY_VERSION, GateARecord, GateBRecord, GateDecisionState as Decision, ItemId, Pinned,
    ReaderPacket, TeacherPacket, UnlockBlockSpec, validate_gate_b_promotion, validate_unlock_graph,
    verify_packet_pair_binding,
};
use std::collections::BTreeSet;

pub struct Packet<'a> {
    pub revision: u64,
    pub version: &'a str,
    pub runtime: &'a ContentHash,
    pub reader: &'a [u8],
    pub teacher: &'a [u8],
    /// Exact JSON bytes of the unlock_dependencies array.
    pub policy: &'a [u8],
    pub manifest: &'a [u8],
    pub attachments: &'a [Attachment<'a>],
}

pub(super) fn graph(reader: &ReaderPacket) -> Result<(Vec<ItemId>, Vec<UnlockBlockSpec>)> {
    let items = reader
        .items
        .iter()
        .map(|i| ItemId::parse(&i.item_id))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    check(items.iter().collect::<BTreeSet<_>>().len() == items.len())?;
    let blocks = UnlockBlockSpec::from_wire_dependencies(&reader.unlock_dependencies)?;
    validate_unlock_graph(&items, &blocks)?;
    for b in &blocks {
        check(b.reveals.iter().collect::<BTreeSet<_>>().len() == b.reveals.len())?;
        match b.kind {
            mathscape_gym::UnlockDependencyKind::ProgressiveHint => {
                let level = b.level.ok_or(GymError::Invalid)?;
                check(level == 0 || !b.requires_blocks.is_empty())?;
                check(
                    b.reveals.iter().any(|item| {
                        b.block_id.as_str() == format!("item_hint:{item}:{}", level + 1)
                    }),
                )?;
            }
            mathscape_gym::UnlockDependencyKind::GroupReviewStage => {
                check(b.level == Some(1) || !b.requires_blocks.is_empty())?;
            }
            mathscape_gym::UnlockDependencyKind::SingleItemFeedback => {
                check(
                    b.reveals
                        .iter()
                        .any(|item| b.block_id.as_str() == format!("item_feedback:{item}")),
                )?;
            }
        }
    }
    Ok((items, blocks))
}

struct Binding {
    reader: String,
    teacher: String,
    policy: String,
    manifest: String,
    runtime: String,
    core: String,
    verifier: String,
}
fn binding(db: &Connection, packet: &str) -> Result<Binding> {
    Ok(db.query_row("SELECT reader_hash,teacher_hash,policy_hash,p.manifest_hash,p.runtime_hash,core_hash,verifier_hash
        FROM gym_packets p JOIN gym_runtimes USING(runtime_hash) WHERE packet_rev=?",[packet],|r|Ok(Binding{
            reader:r.get(0)?,teacher:r.get(1)?,policy:r.get(2)?,manifest:r.get(3)?,runtime:r.get(4)?,core:r.get(5)?,verifier:r.get(6)?
        }))?)
}
fn matches(a: &GateARecord, p: &Binding) -> Result<()> {
    check(
        a.reader_digest.as_str() == p.reader
            && a.teacher_digest.as_str() == p.teacher
            && a.unlock_policy_digest.as_str() == p.policy
            && a.core_sha256.as_str() == p.core
            && a.verifier_sha256.as_str() == p.verifier
            && a.policy_version == GYM_POLICY_VERSION
            && !a.receipt_id.is_empty(),
    )
}
pub(super) fn active(db: &Connection, packet: &str, receipt: &str) -> Result<()> {
    if !db.query_row("SELECT EXISTS(SELECT 1 FROM gym_packets p JOIN gym_gate_a a USING(packet_rev)
        WHERE p.packet_rev=? AND p.status='gate_a_verified' AND a.receipt_id=? AND a.decision='pass'
        AND a.policy_rev=? AND a.rowid=(SELECT max(rowid) FROM gym_gate_a WHERE packet_rev=p.packet_rev))",
        params![packet,receipt,GYM_POLICY_VERSION],|r|r.get::<_,bool>(0))?{return Err(GymError::Denied)}
    Ok(())
}

pub(super) struct VerifiedPacket {
    pub reader: ReaderPacket,
    pub teacher: TeacherPacket,
    pub gate: GateARecord,
}
impl Repository<'_> {
    pub fn stage_packet(&mut self, p: &Packet<'_>, now: i64) -> Result<String> {
        let raw = mathscape_gym::parse_strict_json(p.reader)?;
        let teacher = Pinned::<TeacherPacket>::from_raw_json(p.teacher)?.decoded;
        let reader = verify_packet_pair_binding(&raw, &teacher)?;
        check(
            p.revision > 0
                && teacher.policy_version == GYM_POLICY_VERSION
                && reader.origin == teacher.origin
                && teacher.review.unlock_dependencies == reader.unlock_dependencies
                && teacher.review.reveal_policy == reader.reveal_policy
                && mathscape_gym::parse_strict_json(p.policy)? == raw["unlock_dependencies"],
        )?;
        let (items, blocks) = graph(&reader)?;
        check(
            teacher.review.domain_task == reader.domain_task
                && items.iter().map(ItemId::as_str).eq(teacher
                    .review
                    .item_ids
                    .iter()
                    .map(String::as_str)),
        )?;
        for stage in &teacher.review.stages {
            let block = blocks
                .iter()
                .find(|b| b.block_id.as_str() == stage.block_id)
                .ok_or(GymError::Invalid)?;
            check(
                block.kind == mathscape_gym::UnlockDependencyKind::GroupReviewStage
                    && block.level == Some(stage.stage_index)
                    && stage
                        .affected_item_ids
                        .iter()
                        .all(|i| block.reveals.iter().any(|r| r.as_str() == i))
                    && stage
                        .requires_unlocked_items
                        .iter()
                        .all(|i| block.requires_submitted.iter().any(|r| r.as_str() == i)),
            )?;
        }
        let key = format!("{}@{}", reader.packet_id, p.revision);
        let r = self.put(p.reader)?;
        let t = self.put(p.teacher)?;
        let policy = self.put(p.policy)?;
        let manifest = self.manifest(p.manifest, p.attachments)?;
        self.read(p.runtime.as_str())?;
        let tx = immediate(self.db)?;
        check(tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM gym_generators WHERE version_id=?1 AND domain=?2
              AND (?3 IS NULL OR lineage_id=?3) AND execution IN ('builtin','bounded','isolated'))",
            params![
                p.version,
                reader.domain_task.as_str(),
                teacher.generator_ref
            ],
            |r| r.get(0),
        )?)?;
        for obj in [&r, &t, &policy] {
            obj.register(&tx, now)?;
        }
        manifest.register(&tx, now)?;
        one(tx.execute("INSERT INTO gym_packets(packet_rev,version_id,runtime_hash,reader_hash,teacher_hash,policy_hash,manifest_hash,status,created_ms)
            VALUES(?,?,?,?,?,?,?,'staging',?)",params![key,p.version,p.runtime.as_str(),r.key(),t.key(),policy.key(),manifest.root.key(),now])?)?;
        tx.commit()?;
        Ok(key)
    }

    /// Only the trusted host verifier may issue a receipt. A rejection can be
    /// followed by a new review. An approved revision can only be withdrawn.
    pub fn record_gate_a(&mut self, a: &GateARecord, now: i64) -> Result<()> {
        let key = format!("{}@{}", a.packet_id, a.packet_rev);
        let p = binding(self.db, &key)?;
        matches(a, &p)?;
        let (decision, status) = match a.state {
            Decision::Approved => {
                for h in [&p.reader, &p.teacher, &p.policy, &p.manifest, &p.runtime] {
                    self.read(h)?;
                }
                ("pass", "gate_a_verified")
            }
            Decision::Rejected => ("fail", "staging"),
            Decision::Revoked => ("withdraw", "withdrawn"),
            Decision::Pending => return Err(GymError::Invalid),
        };
        let report = self.json(a)?;
        let tx = immediate(self.db)?;
        matches(a, &binding(&tx, &key)?)?;
        report.register(&tx, now)?;
        one(tx.execute("INSERT INTO gym_gate_a(receipt_id,packet_rev,policy_rev,decision,report_hash,created_ms)
            VALUES(?,?,?,?,?,?)",params![a.receipt_id,key,a.policy_version,decision,report.key(),now])?)?;
        one(tx.execute(
            "UPDATE gym_packets SET status=? WHERE packet_rev=? AND status=?",
            params![
                status,
                key,
                if a.state == Decision::Revoked {
                    "gate_a_verified"
                } else {
                    "staging"
                }
            ],
        )?)?;
        if a.state == Decision::Revoked {
            tx.execute("UPDATE gym_families SET status='withdrawn' WHERE family_rev IN
                (SELECT family_rev FROM gym_family_packets WHERE packet_rev=?) AND status<>'withdrawn'",[key])?;
        }
        Ok(tx.commit()?)
    }

    pub(super) fn verified(&self, packet: &str, receipt: &str) -> Result<VerifiedPacket> {
        active(self.db, packet, receipt)?;
        let p = binding(self.db, packet)?;
        let report: String = self.db.query_row(
            "SELECT report_hash FROM gym_gate_a WHERE receipt_id=?",
            [receipt],
            |r| r.get(0),
        )?;
        let gate: GateARecord = self.decode(&report)?;
        matches(&gate, &p)?;
        check(
            gate.state == Decision::Approved
                && gate.receipt_id == receipt
                && format!("{}@{}", gate.packet_id, gate.packet_rev) == packet,
        )?;
        for key in [&p.manifest, &p.policy, &p.runtime] {
            self.read(key)?;
        }
        Ok(VerifiedPacket {
            reader: self.decode(&p.reader)?,
            teacher: self.decode(&p.teacher)?,
            gate,
        })
    }
}

pub struct Family<'a> {
    pub lineage: &'a str,
    pub revision: u32,
    pub version: &'a str,
    pub statement: &'a [u8],
    pub evidence_grade: &'a str,
    pub receipts: &'a [&'a str],
}
pub struct Review<'a> {
    pub decision_id: &'a str,
    pub review_ref: &'a str,
    pub evaluator: &'a str,
    pub policy: &'a str,
}

impl Repository<'_> {
    pub fn freeze_family(&mut self, f: &Family<'_>, now: i64) -> Result<String> {
        check(!f.receipts.is_empty())?;
        let key = format!("{}@{}", f.lineage, f.revision);
        let statement = self.put(f.statement)?;
        let tx = immediate(self.db)?;
        statement.register(&tx, now)?;
        one(tx.execute("INSERT INTO gym_families(family_rev,lineage_id,revision,version_id,statement_hash,evidence_grade,status,created_ms)
            VALUES(?,?,?,?,?,?,'candidate',?)",params![key,f.lineage,f.revision,f.version,statement.key(),f.evidence_grade,now])?)?;
        for receipt in f.receipts {
            let packet: String = tx.query_row(
                "SELECT packet_rev FROM gym_gate_a JOIN gym_packets USING(packet_rev)
                WHERE receipt_id=? AND version_id=?",
                params![receipt, f.version],
                |r| r.get(0),
            )?;
            active(&tx, &packet, receipt)?;
            one(tx.execute(
                "INSERT INTO gym_family_packets(family_rev,packet_rev,receipt_id) VALUES(?,?,?)",
                params![key, packet, receipt],
            )?)?;
        }
        one(tx.execute(
            "UPDATE gym_families SET status='reviewing' WHERE family_rev=? AND status='candidate'",
            [&key],
        )?)?;
        tx.commit()?;
        Ok(key)
    }

    pub fn record_gate_b(&mut self, b: &GateBRecord, review: &Review<'_>, now: i64) -> Result<()> {
        let key = format!("{}@{}", b.family_id, b.family_rev);
        let (decision, status) = match b.state {
            Decision::Approved => ("approve", "promoted"),
            Decision::Rejected => ("reject", "reviewing"),
            Decision::Revoked => ("withdraw", "withdrawn"),
            Decision::Pending => return Err(GymError::Invalid),
        };
        check(
            !review.review_ref.is_empty()
                && !review.evaluator.is_empty()
                && !review.policy.is_empty()
                && !review.decision_id.is_empty(),
        )?;
        let statement: String = self.db.query_row(
            "SELECT statement_hash FROM gym_families WHERE family_rev=?",
            [&key],
            |r| r.get(0),
        )?;
        self.read(&statement)?;
        let members = family_members(self.db, &key)?;
        let mut receipts = Vec::new();
        let mut expected = BTreeSet::new();
        for (packet, receipt) in &members {
            let a = self.verified(packet, receipt)?.gate;
            expected.insert(a.reader_digest.clone());
            receipts.push(a);
        }
        check(
            receipts.len() == b.gate_a_receipt_ids.len()
                && expected.len() == receipts.len()
                && b.member_reader_digests.len() == receipts.len()
                && b.gate_a_receipt_ids.iter().collect::<BTreeSet<_>>().len() == receipts.len()
                && b.gate_a_receipt_ids
                    .iter()
                    .zip(&b.member_reader_digests)
                    .all(|(id, h)| {
                        receipts
                            .iter()
                            .any(|a| a.receipt_id == *id && a.reader_digest == *h)
                    }),
        )?;
        if b.state == Decision::Approved {
            validate_gate_b_promotion(b, &receipts)?;
        }
        let evidence = self.json(b)?;
        let tx = immediate(self.db)?;
        check(family_members(&tx, &key)? == members)?;
        for (p, a) in members {
            active(&tx, &p, &a)?;
        }
        let seq: i64 = tx.query_row(
            "SELECT COALESCE(max(decision_seq),0)+1 FROM gym_gate_b WHERE family_rev=?",
            [&key],
            |r| r.get(0),
        )?;
        check(seq as u64 == b.decision_seq)?;
        evidence.register(&tx, now)?;
        one(tx.execute("INSERT INTO gym_gate_b(decision_id,family_rev,decision,review_ref,evaluator,evidence_hash,policy_rev,decision_seq,created_ms)
            VALUES(?,?,?,?,?,?,?,?,?)",params![review.decision_id,key,decision,review.review_ref,review.evaluator,evidence.key(),review.policy,seq,now])?)?;
        one(tx.execute(
            "UPDATE gym_families SET status=?1 WHERE family_rev=?2 AND version_id=?3
            AND (status='reviewing' OR (status='promoted' AND ?1='withdrawn'))
            AND EXISTS(SELECT 1 FROM gym_generators WHERE version_id=?3 AND lineage_id=?4)",
            params![status, key, b.generator_version, b.generator_ref.as_str()],
        )?)?;
        Ok(tx.commit()?)
    }
}
fn family_members(db: &Connection, key: &str) -> Result<Vec<(String, String)>> {
    let mut q=db.prepare("SELECT packet_rev,receipt_id FROM gym_family_packets WHERE family_rev=? ORDER BY packet_rev")?;
    Ok(q.query_map([key], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
}
