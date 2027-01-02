use super::gate::{VerifiedPacket, active, graph};
use super::*;
use mathscape_gym::{
    AnswerState, BlockId, GymClosePlayRequest, GymClosePlayResponse, GymRevealKind as Kind,
    GymRevealRequest, GymSubmitAnswerRequest, ItemId, ItemPlayState, PlayId, ReaderPacket,
    RevealDecision, UnlockBlockSpec, UnlockDependencyKind as Dependency, VisibleBlock,
    evaluate_reveal,
};
use mathscape_gym::{ExposureKind, PriorExposureSummary};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// The host derives both keys, including the workspace/subject in learner_key.
/// Related editions share exposure_scope. Neither field comes from a UI request.
#[derive(Clone, Copy)]
pub struct Learner<'a> {
    pub learner_key: &'a str,
    pub exposure_scope: &'a str,
}
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedAnswer {
    pub rev: u64,
    pub revision: u32,
}
#[derive(Debug)]
pub struct PlaySnapshot {
    pub reader: ReaderPacket,
    pub rev: u64,
    pub closed_ms: Option<i64>,
    pub answers: Vec<GymSubmitAnswerRequest>,
    pub revealed: Vec<VisibleBlock>,
    pub prior_exposure: Vec<PriorExposureSummary>,
}
#[derive(Debug)]
pub struct Reveal {
    pub rev: u64,
    pub decision: RevealDecision,
    pub block: Option<VisibleBlock>,
}

struct Play {
    packet: String,
    receipt: String,
    rev: i64,
    closed: Option<i64>,
}
fn authorized(db: &Connection, l: Learner<'_>, play: &PlayId) -> Result<Play> {
    let p = db
        .query_row(
            "SELECT packet_rev,receipt_id,rev,closed_ms FROM gym_plays
        WHERE play_id=? AND learner_key=? AND exposure_scope=?",
            params![play.as_str(), l.learner_key, l.exposure_scope],
            |r| {
                Ok(Play {
                    packet: r.get(0)?,
                    receipt: r.get(1)?,
                    rev: r.get(2)?,
                    closed: r.get(3)?,
                })
            },
        )
        .optional()?
        .ok_or(GymError::Denied)?;
    active(db, &p.packet, &p.receipt)?;
    Ok(p)
}
fn current(p: &Play, expected: u64) -> Result<()> {
    if p.rev as u64 != expected || p.closed.is_some() {
        return Err(GymError::StaleView);
    }
    Ok(())
}
fn advance(tx: &Transaction<'_>, play: &PlayId, p: &Play, close: Option<i64>) -> Result<u64> {
    one(tx.execute("UPDATE gym_plays SET rev=rev+1,closed_ms=? WHERE play_id=? AND rev=? AND closed_ms IS NULL",
        params![close,play.as_str(),p.rev])?)?;
    Ok(p.rev as u64 + 1)
}
fn revealed(db: &Connection, play: &PlayId) -> Result<BTreeSet<BlockId>> {
    let mut q=db.prepare("SELECT DISTINCT block_id FROM gym_exposures WHERE play_id=? AND kind IN ('hint','feedback','review','early')")?;
    q.query_map([play.as_str()], |r| r.get::<_, String>(0))?
        .map(|r| Ok(BlockId::parse(r?)?))
        .collect()
}

fn visible(packet: &VerifiedPacket, spec: &UnlockBlockSpec) -> Result<VisibleBlock> {
    let teacher = &packet.teacher;
    let name = spec.block_id.as_str();
    let (kind, title, text) = match spec.kind {
        Dependency::GroupReviewStage => {
            let s = teacher
                .review
                .stages
                .iter()
                .find(|s| s.block_id == name)
                .ok_or(GymError::Invalid)?;
            check(
                s.affected_item_ids
                    .iter()
                    .all(|i| spec.reveals.iter().any(|r| r.as_str() == i)),
            )?;
            (Kind::ReviewStage, Some(s.title.clone()), s.text.clone())
        }
        Dependency::ProgressiveHint => {
            let level = spec.level.ok_or(GymError::Invalid)?;
            let item = spec
                .reveals
                .iter()
                .find(|i| format!("item_hint:{i}:{}", level + 1) == name)
                .ok_or(GymError::Invalid)?;
            let text = teacher
                .review
                .item_hints
                .get(item.as_str())
                .and_then(|v| v.get(level as usize))
                .ok_or(GymError::Invalid)?;
            (Kind::Hint, None, text.clone())
        }
        Dependency::SingleItemFeedback => {
            let item = teacher
                .items
                .iter()
                .find(|i| format!("item_feedback:{}", i.item_id) == name)
                .ok_or(GymError::Invalid)?;
            // Only the preverified conclusion. Never return certificates, traces or siblings.
            (
                Kind::SingleItemFeedback,
                None,
                serde_json::to_string(&item.conclusion)?,
            )
        }
    };
    Ok(VisibleBlock {
        block_id: spec.block_id.clone(),
        kind,
        level: spec.level,
        affected_item_ids: spec.reveals.clone(),
        title,
        text: Some(text),
        ops: vec![],
    })
}

impl Repository<'_> {
    pub fn open_play(
        &mut self,
        l: Learner<'_>,
        packet: &str,
        receipt: &str,
        request_id: &str,
        now: i64,
    ) -> Result<PlayId> {
        check(!l.exposure_scope.is_empty())?;
        self.verified(packet, receipt)?;
        let req = Request::new(
            l.learner_key,
            "open",
            request_id,
            (packet, receipt, l.exposure_scope),
        )?;
        let tx = immediate(self.db)?;
        active(&tx, packet, receipt)?;
        if let Some(v) = req.replay(&tx)? {
            return Ok(v);
        }
        let play = PlayId::parse(id(&tx)?)?;
        one(tx.execute("INSERT INTO gym_plays(play_id,packet_rev,receipt_id,learner_key,exposure_scope,created_ms)
            VALUES(?,?,?,?,?,?)",params![play.as_str(),packet,receipt,l.learner_key,l.exposure_scope,now])?)?;
        req.commit(tx, play, now)
    }

    fn play_packet(&self, l: Learner<'_>, play: &PlayId) -> Result<VerifiedPacket> {
        let p = authorized(self.db, l, play)?;
        self.verified(&p.packet, &p.receipt)
    }

    pub fn play_get(&mut self, l: Learner<'_>, play: &PlayId) -> Result<PlaySnapshot> {
        let packet = self.play_packet(l, play)?;
        let tx = self.db.transaction()?;
        let p = authorized(&tx, l, play)?;
        let prior_exposure = prior(&tx, l, play, &p.packet, &packet.reader)?;
        let hashes = tx
            .prepare(
                "SELECT answer_hash FROM gym_answers WHERE play_id=? ORDER BY item_id,revision",
            )?
            .query_map([play.as_str()], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let seen = revealed(&tx, play)?;
        tx.commit()?;
        let answers = hashes
            .iter()
            .map(|h| {
                let answer: GymSubmitAnswerRequest = self.decode(h)?;
                check(answer.play_id == *play && answer.has_attempt())?;
                Ok(answer)
            })
            .collect::<Result<_>>()?;
        let (_, blocks) = graph(&packet.reader)?;
        let revealed = blocks
            .iter()
            .filter(|b| seen.contains(&b.block_id))
            .map(|b| visible(&packet, b))
            .collect::<Result<_>>()?;
        active(self.db, &p.packet, &p.receipt)?;
        Ok(PlaySnapshot {
            reader: packet.reader,
            rev: p.rev as u64,
            closed_ms: p.closed,
            answers,
            revealed,
            prior_exposure,
        })
    }

    /// Ink references must already identify a host-validated frozen selection.
    pub fn submit_answer(
        &mut self,
        l: Learner<'_>,
        a: &GymSubmitAnswerRequest,
        now: i64,
    ) -> Result<SavedAnswer> {
        let packet = self.play_packet(l, &a.play_id)?;
        check(
            a.has_attempt()
                && packet
                    .reader
                    .items
                    .iter()
                    .any(|i| i.item_id == a.item_id.as_str()),
        )?;
        let form = match (&a.prediction, &a.ink_ref) {
            (Some(_), Some(_)) => "both",
            (Some(_), None) => "prediction",
            _ => "ink",
        };
        let req = Request::new(l.learner_key, "answer", a.request_id.as_str(), a)?;
        let answer = self.json(a)?;
        let tx = immediate(self.db)?;
        let p = authorized(&tx, l, &a.play_id)?;
        if let Some(v) = req.replay(&tx)? {
            return Ok(v);
        }
        current(&p, a.expected_rev)?;
        let revision: u32 = tx.query_row(
            "SELECT COALESCE(max(revision),0)+1 FROM gym_answers WHERE play_id=? AND item_id=?",
            params![a.play_id.as_str(), a.item_id.as_str()],
            |r| r.get(0),
        )?;
        answer.register(&tx, now)?;
        one(tx.execute("INSERT INTO gym_answers(play_id,item_id,revision,form,answer_hash,submitted_ms) VALUES(?,?,?,?,?,?)",
            params![a.play_id.as_str(),a.item_id.as_str(),revision,form,answer.key(),now])?)?;
        let rev = advance(&tx, &a.play_id, &p, None)?;
        req.commit(tx, SavedAnswer { rev, revision }, now)
    }

    pub fn close_play(
        &mut self,
        l: Learner<'_>,
        c: &GymClosePlayRequest,
        now: i64,
    ) -> Result<GymClosePlayResponse> {
        let req = Request::new(l.learner_key, "close", c.request_id.as_str(), c)?;
        let tx = immediate(self.db)?;
        let p = authorized(&tx, l, &c.play_id)?;
        if let Some(v) = req.replay(&tx)? {
            return Ok(v);
        }
        current(&p, c.expected_rev)?;
        let rev = advance(&tx, &c.play_id, &p, Some(now))?;
        req.commit(
            tx,
            GymClosePlayResponse {
                play_id: c.play_id.clone(),
                closed_ms: now,
                rev,
            },
            now,
        )
    }

    pub fn reveal(&mut self, l: Learner<'_>, r: &GymRevealRequest, now: i64) -> Result<Reveal> {
        let packet = self.play_packet(l, &r.play_id)?;
        let (items, blocks) = graph(&packet.reader)?;
        let (name, kind, dep) = match (&r.kind, &r.item_id, r.level) {
            (Kind::Hint, Some(i), Some(n @ 0..=4)) => (
                format!("item_hint:{i}:{}", n + 1),
                "hint",
                Dependency::ProgressiveHint,
            ),
            (Kind::SingleItemFeedback, Some(i), None) => (
                format!("item_feedback:{i}"),
                "feedback",
                Dependency::SingleItemFeedback,
            ),
            (Kind::ReviewStage, None, Some(n @ 1..=5)) => {
                (format!("stage_{n}"), "review", Dependency::GroupReviewStage)
            }
            _ => return Err(GymError::Invalid),
        };
        let spec = blocks
            .iter()
            .find(|b| b.kind == dep && b.block_id.as_str() == name)
            .ok_or(GymError::Invalid)?;
        let req = Request::new(l.learner_key, "reveal", r.request_id.as_str(), r)?;
        // A row alone cannot establish a submission if the frozen answer is missing.
        // New answers advance rev and will be caught by current() under the lock.
        let mut states = BTreeMap::new();
        for row in self
            .db
            .prepare("SELECT item_id,answer_hash FROM gym_answers WHERE play_id=? AND revision=1")?
            .query_map([r.play_id.as_str()], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
        {
            let (item, hash) = row?;
            let a: GymSubmitAnswerRequest = self.decode(&hash)?;
            check(a.play_id == r.play_id && a.item_id.as_str() == item && a.has_attempt())?;
            states.insert(
                a.item_id,
                ItemPlayState {
                    answer: AnswerState::Submitted,
                    ..Default::default()
                },
            );
        }
        let tx = immediate(self.db)?;
        let p = authorized(&tx, l, &r.play_id)?;
        let (rev, decision) = if let Some(saved) = req.replay::<(u64, RevealDecision)>(&tx)? {
            tx.commit()?;
            saved
        } else {
            current(&p, r.expected_rev)?;
            let play = r.play_id.as_str();
            let submitted: i64 = tx.query_row(
                "SELECT count(*) FROM gym_answers WHERE play_id=? AND revision=1",
                [play],
                |row| row.get(0),
            )?;
            if submitted as usize != states.len() {
                return Err(GymError::StaleView);
            }
            let seen = revealed(&tx, &r.play_id)?;
            let decision = evaluate_reveal(
                &items,
                &blocks,
                &states,
                &seen,
                &spec.block_id,
                r.confirm_early,
            )?;
            let mut rev = r.expected_rev;
            if let RevealDecision::Allowed {
                affected_item_ids,
                exposures_to_record,
                ..
            } = &decision
                && !seen.contains(&spec.block_id)
            {
                rev = advance(&tx, &r.play_id, &p, None)?;
                let early = !exposures_to_record.is_empty()
                    || spec
                        .requires_submitted
                        .iter()
                        .any(|i| !states.contains_key(i));
                for item in affected_item_ids {
                    one(tx.execute(
                        "INSERT INTO gym_exposures(play_id,seq,item_id,block_id,kind,level,at_ms)
                        VALUES(?,?,?,?,?,?,?)",
                        params![
                            play,
                            p.rev + 1,
                            item.as_str(),
                            name,
                            if early { "early" } else { kind },
                            spec.level,
                            now
                        ],
                    )?)?;
                }
            }
            // Store only the decision and block identity, never the unlocked text.
            req.commit(tx, (rev, decision), now)?
        };
        let block = if matches!(decision, RevealDecision::Allowed { .. }) {
            Some(visible(&packet, spec)?)
        } else {
            None
        };
        Ok(Reveal {
            rev,
            decision,
            block,
        })
    }
}

/// Previous work does not unlock blocks in a fresh play. When a related
/// edition cannot be mapped item-for-item, no item counts as a blind test.
fn prior(
    db: &Connection,
    l: Learner<'_>,
    play: &PlayId,
    packet: &str,
    reader: &ReaderPacket,
) -> Result<Vec<PriorExposureSummary>> {
    let mut result = BTreeMap::new();
    let mut q=db.prepare("SELECT DISTINCT packet_rev,item_id,kind FROM gym_exposures JOIN gym_plays USING(play_id)
        WHERE learner_key=? AND exposure_scope=? AND (play_id<>? OR kind IN ('prior','research','side_ask'))")?;
    let rows = q.query_map(
        params![l.learner_key, l.exposure_scope, play.as_str()],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        },
    )?;
    for row in rows {
        let (source, item, kind) = row?;
        if source != packet {
            for i in &reader.items {
                result
                    .entry(ItemId::parse(&i.item_id)?)
                    .or_insert(ExposureKind::Unknown);
            }
        } else {
            let class = match kind.as_str() {
                "research" | "side_ask" => ExposureKind::PriorResearch,
                "early" => ExposureKind::EarlyReveal,
                _ => ExposureKind::CrossPackPropagated,
            };
            result.insert(ItemId::parse(item)?, class);
        }
    }
    Ok(result
        .into_iter()
        .map(|(item_id, kind)| PriorExposureSummary { item_id, kind })
        .collect())
}

/// Host-only packet keys. The Desktop maps these to session-local handles.
pub struct Playable {
    pub packet: String,
    pub receipt: String,
    pub reader: ReaderPacket,
}
impl Repository<'_> {
    pub fn list_playable(&self, after: Option<&str>, limit: u32) -> Result<Vec<Playable>> {
        check((1..=40).contains(&limit))?;
        let mut q=self.db.prepare("SELECT packet_rev,receipt_id FROM gym_packets JOIN gym_gate_a USING(packet_rev)
            WHERE status='gate_a_verified' AND decision='pass' AND packet_rev>? ORDER BY packet_rev LIMIT ?")?;
        let keys = q.query_map(params![after.unwrap_or(""), limit], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        keys.map(|row| {
            let (packet, receipt) = row?;
            let reader = self.verified(&packet, &receipt)?.reader;
            active(self.db, &packet, &receipt)?;
            Ok(Playable {
                packet,
                receipt,
                reader,
            })
        })
        .collect()
    }

    /// Research exposure never unlocks a teaching block or fakes an answer.
    pub fn record_research_exposure(
        &mut self,
        l: Learner<'_>,
        play: &PlayId,
        expected_rev: u64,
        request_id: &str,
        items: &[ItemId],
        now: i64,
    ) -> Result<u64> {
        let packet = self.play_packet(l, play)?;
        check(
            !items.is_empty()
                && items
                    .iter()
                    .all(|i| packet.reader.items.iter().any(|r| r.item_id == i.as_str())),
        )?;
        let request = Request::new(
            l.learner_key,
            "research",
            request_id,
            (play, expected_rev, items),
        )?;
        let tx = immediate(self.db)?;
        let p = authorized(&tx, l, play)?;
        if let Some(v) = request.replay(&tx)? {
            return Ok(v);
        }
        current(&p, expected_rev)?;
        let rev = advance(&tx, play, &p, None)?;
        for item in items {
            one(tx.execute(
                "INSERT INTO gym_exposures(play_id,seq,item_id,block_id,kind,at_ms)
                VALUES(?,?,?,'research','research',?)",
                params![play.as_str(), p.rev + 1, item.as_str(), now],
            )?)?;
        }
        request.commit(tx, rev, now)
    }
}
