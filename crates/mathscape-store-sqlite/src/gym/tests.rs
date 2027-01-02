use super::*;
use mathscape_gym::{
    DomainTask, FamilyId, GateARecord, GateBEvidenceChecklist, GateBRecord, GateDecisionState,
    GeneratorRef, GymClosePlayRequest, GymRevealKind, GymRevealRequest, GymRunState as State,
    GymSubmitAnswerRequest, ItemId, PacketId, RequestId, RevealDecision, SeedU64, sha256_raw_bytes,
};
use std::{
    collections::HashMap,
    sync::{Barrier, Mutex},
};

#[derive(Default)]
struct Pool(Mutex<HashMap<ContentHash, Vec<u8>>>);
impl ObjectPool for Pool {
    fn promote(&self, o: &Object, b: &[u8]) -> Result<()> {
        self.0
            .lock()
            .unwrap()
            .entry(o.hash().clone())
            .or_insert_with(|| b.to_vec());
        Ok(())
    }
    fn read_verified(&self, o: &Object, limit: u64) -> Result<Vec<u8>> {
        self.0
            .lock()
            .unwrap()
            .get(o.hash())
            .filter(|b| {
                b.len() as u64 == o.size() && o.size() <= limit && sha256_raw_bytes(b) == *o.hash()
            })
            .cloned()
            .ok_or(GymError::Object)
    }
}
const GEN: &str = "builtin:linear_observation/twin@1";
const LEARNER: Learner<'static> = Learner {
    learner_key: "alice",
    exposure_scope: "twins",
};
fn setup(repo: &mut Repository<'_>) -> ContentHash {
    let f: serde_json::Value =
        serde_json::from_str(include_str!("../../../../fixtures/gym/f1_hello.json")).unwrap();
    let runtime = repo
        .register_runtime(
            &serde_json::to_vec(&f["exchanges"][0]["response"]["result"]["runtime"]).unwrap(),
            "profile",
            0,
        )
        .unwrap();
    repo.register_builtin(
        &Builtin {
            version: "v1",
            lineage: &GeneratorRef::parse(GEN).unwrap(),
            revision: 1,
            domain: DomainTask::LinearObservationV1,
            payload: b"generator",
            manifest: b"gen-manifest",
        },
        0,
    )
    .unwrap();
    repo.stage_experiment(
        &Experiment {
            scope: "s",
            bundle: "b",
            manifest: b"bundle",
            attachments: &[],
            stage: "stage",
            version: "v1",
            proposal: b"p",
            stage_bytes: b"stage",
            round: "r",
        },
        0,
    )
    .unwrap();
    runtime
}
fn packet(repo: &mut Repository<'_>) -> (String, GateARecord) {
    let runtime = setup(repo);
    let f: serde_json::Value =
        serde_json::from_str(include_str!("../../../../fixtures/gym/f2_linear_twin.json")).unwrap();
    let reader = serde_json::to_vec(&f["reader_packet"]).unwrap();
    let teacher = serde_json::to_vec(&f["teacher_packet"]).unwrap();
    let policy = serde_json::to_vec(&f["reader_packet"]["unlock_dependencies"]).unwrap();
    let packet = repo
        .stage_packet(
            &Packet {
                revision: 1,
                version: "v1",
                runtime: &runtime,
                reader: &reader,
                teacher: &teacher,
                policy: &policy,
                manifest: b"packet",
                attachments: &[Attachment {
                    relation: "proof",
                    ordinal: 0,
                    digest: &sha256_raw_bytes(b"proof"),
                    bytes: b"proof",
                }],
            },
            1,
        )
        .unwrap();
    let a = GateARecord {
        receipt_id: "A1".into(),
        packet_id: PacketId::parse(f["reader_packet"]["packet_id"].as_str().unwrap()).unwrap(),
        packet_rev: 1,
        reader_digest: sha256_raw_bytes(&reader),
        teacher_digest: sha256_raw_bytes(&teacher),
        unlock_policy_digest: sha256_raw_bytes(&policy),
        core_sha256: ContentHash::parse(mathscape_gym::PINNED_CORE_SHA256).unwrap(),
        verifier_sha256: ContentHash::parse(mathscape_gym::PINNED_VERIFIER_SHA256).unwrap(),
        policy_version: "gate-a/1".into(),
        state: GateDecisionState::Approved,
    };
    assert!(repo.open_play(LEARNER, &packet, "A1", "open", 1).is_err());
    assert!(
        repo.record_gate_a(
            &GateARecord {
                teacher_digest: a.reader_digest.clone(),
                ..a.clone()
            },
            1
        )
        .is_err()
    );
    repo.record_gate_a(&a, 2).unwrap();
    (packet, a)
}
fn count(r: &Repository<'_>, table: &str) -> i64 {
    r.db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}
fn key(v: &str) -> RequestId {
    RequestId::parse(v).unwrap()
}

#[test]
fn play_replay_revision_locked_sibling_atomic_exposure_and_withdrawal() {
    let pool = Pool::default();
    let mut db = SqliteArtifactStore::open_in_memory().unwrap();
    let mut repo = db.gym(&pool);
    let (packet, a) = packet(&mut repo);
    let play = repo.open_play(LEARNER, &packet, "A1", "open", 3).unwrap();
    assert_eq!(
        play,
        repo.open_play(LEARNER, &packet, "A1", "open", 4).unwrap()
    );
    assert!(
        repo.play_get(
            Learner {
                learner_key: "bob",
                ..LEARNER
            },
            &play
        )
        .is_err()
    );
    let mut ans = GymSubmitAnswerRequest {
        play_id: play.clone(),
        item_id: ItemId::parse("item_1").unwrap(),
        expected_rev: 0,
        request_id: key("a1"),
        prediction: Some("first".into()),
        ink_ref: None,
    };
    let first = repo.submit_answer(LEARNER, &ans, 5).unwrap();
    assert_eq!(first, repo.submit_answer(LEARNER, &ans, 6).unwrap());
    ans.prediction = Some("second".into());
    assert!(matches!(
        repo.submit_answer(LEARNER, &ans, 7),
        Err(GymError::Conflict)
    ));
    ans.request_id = key("a2");
    assert!(matches!(
        repo.submit_answer(LEARNER, &ans, 7),
        Err(GymError::StaleView)
    ));
    ans.expected_rev = 1;
    assert_eq!(repo.submit_answer(LEARNER, &ans, 8).unwrap().revision, 2);
    let mut r = GymRevealRequest {
        play_id: play.clone(),
        item_id: Some(ItemId::parse("item_2").unwrap()),
        expected_rev: 2,
        request_id: key("sibling"),
        kind: GymRevealKind::SingleItemFeedback,
        level: None,
        confirm_early: true,
    };
    assert!(matches!(
        repo.reveal(LEARNER, &r, 9).unwrap().decision,
        RevealDecision::Locked { .. }
    ));
    r.kind = GymRevealKind::ReviewStage;
    r.level = Some(1);
    r.item_id = None;
    r.request_id = key("preview");
    r.confirm_early = false;
    let preview = repo.reveal(LEARNER, &r, 10).unwrap();
    assert!(preview.block.is_none());
    assert!(matches!(
        preview.decision,
        RevealDecision::NeedsEarlyConfirmation { .. }
    ));
    assert_eq!(count(&repo, "gym_exposures"), 0);
    r.confirm_early = true;
    r.request_id = key("confirm");
    repo.db.execute_batch("CREATE TEMP TRIGGER stop_second BEFORE INSERT ON gym_exposures WHEN NEW.item_id='item_2' BEGIN SELECT RAISE(ABORT,'full'); END;").unwrap();
    assert!(repo.reveal(LEARNER, &r, 11).is_err());
    assert_eq!(count(&repo, "gym_exposures"), 0);
    assert_eq!(repo.play_get(LEARNER, &play).unwrap().rev, 2);
    repo.db.execute_batch("DROP TRIGGER stop_second").unwrap();
    let shown = repo.reveal(LEARNER, &r, 12).unwrap();
    assert!(shown.block.is_some());
    assert_eq!(shown.block, repo.reveal(LEARNER, &r, 13).unwrap().block);
    assert_eq!(count(&repo, "gym_exposures WHERE kind='early'"), 2);
    assert!(repo.db.execute("DELETE FROM gym_exposures", []).is_err());
    let close = GymClosePlayRequest {
        play_id: play.clone(),
        expected_rev: 3,
        request_id: key("close"),
    };
    assert_eq!(
        repo.close_play(LEARNER, &close, 14).unwrap(),
        repo.close_play(LEARNER, &close, 15).unwrap()
    );
    let view = repo.play_get(LEARNER, &play).unwrap();
    assert_eq!(view.rev, 4);
    assert_eq!(view.answers[0].prediction.as_deref(), Some("first"));
    assert_eq!(view.answers.len(), 2);
    assert_eq!(view.revealed.len(), 1);
    let redo = repo.open_play(LEARNER, &packet, "A1", "redo", 16).unwrap();
    assert_eq!(
        repo.play_get(LEARNER, &redo).unwrap().prior_exposure.len(),
        2
    );
    repo.record_gate_a(
        &GateARecord {
            receipt_id: "withdraw".into(),
            state: GateDecisionState::Revoked,
            ..a
        },
        17,
    )
    .unwrap();
    assert!(matches!(
        repo.reveal(LEARNER, &r, 18),
        Err(GymError::Denied)
    ));
    assert!(repo.open_play(LEARNER, &packet, "A1", "open", 19).is_err());
    assert_eq!(count(&repo, "gym_answers"), 2);
}

#[test]
fn lost_or_corrupted_private_dependencies_block_delivery() {
    let pool = Pool::default();
    let mut db = SqliteArtifactStore::open_in_memory().unwrap();
    let mut repo = db.gym(&pool);
    let (packet, a) = packet(&mut repo);
    let play = repo.open_play(LEARNER, &packet, "A1", "open", 3).unwrap();
    pool.0
        .lock()
        .unwrap()
        .insert(a.teacher_digest.clone(), b"tampered".to_vec());
    assert!(matches!(
        repo.play_get(LEARNER, &play),
        Err(GymError::Object)
    ));
    let pool = Pool::default();
    let mut second = SqliteArtifactStore::open_in_memory().unwrap();
    let mut repo = second.gym(&pool);
    let (packet, _) = self::packet(&mut repo);
    pool.0.lock().unwrap().remove(&sha256_raw_bytes(b"proof"));
    assert!(matches!(
        repo.open_play(LEARNER, &packet, "A1", "open", 3),
        Err(GymError::Object)
    ));
}

#[test]
fn gate_b_freezes_members_sequences_reviews_and_withdraws_atomically() {
    let pool = Pool::default();
    let mut db = SqliteArtifactStore::open_in_memory().unwrap();
    let mut repo = db.gym(&pool);
    let (_, a) = packet(&mut repo);
    repo.freeze_family(
        &Family {
            lineage: "family",
            revision: 1,
            version: "v1",
            statement: b"statement",
            evidence_grade: "finite_checked",
            receipts: &["A1"],
        },
        3,
    )
    .unwrap();
    assert!(
        repo.db
            .execute("DELETE FROM gym_family_packets", [])
            .is_err()
    );
    let mut b = GateBRecord {
        family_id: FamilyId::parse("family").unwrap(),
        family_rev: 1,
        decision_seq: 1,
        generator_ref: GeneratorRef::parse(GEN).unwrap(),
        generator_version: "v1".into(),
        member_reader_digests: vec![a.reader_digest.clone()],
        gate_a_receipt_ids: vec!["A1".into()],
        evidence: GateBEvidenceChecklist {
            has_counterexamples: true,
            has_held_out_structure: true,
            has_cross_session_handoff: true,
            has_delayed_user_transfer: true,
            has_human_review: false,
        },
        state: GateDecisionState::Approved,
    };
    let mut review = Review {
        decision_id: "D1",
        review_ref: "review",
        evaluator: "human",
        policy: "gate-b/1",
    };
    assert!(repo.record_gate_b(&b, &review, 4).is_err());
    b.state = GateDecisionState::Rejected;
    repo.record_gate_b(&b, &review, 5).unwrap();
    b.state = GateDecisionState::Approved;
    b.evidence.has_human_review = true;
    review.decision_id = "D2";
    assert!(repo.record_gate_b(&b, &review, 6).is_err());
    b.decision_seq = 2;
    b.member_reader_digests[0] = a.teacher_digest.clone();
    assert!(repo.record_gate_b(&b, &review, 7).is_err());
    b.member_reader_digests[0] = a.reader_digest.clone();
    repo.record_gate_b(&b, &review, 8).unwrap();
    assert_eq!(count(&repo, "gym_families WHERE status='promoted'"), 1);
    let withdraw = GateARecord {
        receipt_id: "A2".into(),
        state: GateDecisionState::Revoked,
        ..a
    };
    repo.db.execute_batch("CREATE TEMP TRIGGER stop_withdraw BEFORE UPDATE ON gym_families BEGIN SELECT RAISE(ABORT,'full'); END;").unwrap();
    assert!(repo.record_gate_a(&withdraw, 9).is_err());
    assert_eq!(count(&repo, "gym_gate_a"), 1);
    assert_eq!(
        count(&repo, "gym_packets WHERE status='gate_a_verified'"),
        1
    );
    repo.db.execute_batch("DROP TRIGGER stop_withdraw").unwrap();
    repo.record_gate_a(&withdraw, 10).unwrap();
    assert_eq!(count(&repo, "gym_families WHERE status='withdrawn'"), 1);
    for table in ["gym_gate_b", "gym_gate_a"] {
        assert_eq!(count(&repo, table), 2);
        assert!(
            repo.db
                .execute(&format!("DELETE FROM {table}"), [])
                .is_err()
        );
    }
    db.gym_check_integrity().unwrap();
}

const LIMIT: Budget = Budget {
    candidates: 4,
    bytes: 1024,
    millis: 60_000,
    failures: 2,
};
fn submit(
    repo: &mut Repository<'_>,
    runtime: &ContentHash,
    grant: &str,
    request: &str,
    seed: u64,
    now: i64,
) -> Result<String> {
    repo.submit(
        &Grant {
            grant_ref: grant,
            scope: "s",
            bundle: "b",
            manifest: &sha256_raw_bytes(b"bundle"),
            expires_ms: 100_000,
            max_submits: 2,
            ceiling: LIMIT,
            total: LIMIT,
        },
        &Submit {
            stage: "stage",
            runtime,
            seed: SeedU64::new(seed),
            budget: LIMIT,
            parent_run: None,
        },
        request,
        now,
    )
}
fn tick(now: i64) -> Tick {
    Tick {
        now,
        elapsed_ms: now - 10,
    }
}

#[test]
fn reserve_batch_and_terminal_cas_are_atomic() {
    let pool = Pool::default();
    let mut db = SqliteArtifactStore::open_in_memory().unwrap();
    let mut repo = db.gym(&pool);
    let runtime = setup(&mut repo);
    let run = submit(&mut repo, &runtime, "g", "req", u64::MAX, 1).unwrap();
    assert_eq!(
        run,
        submit(&mut repo, &runtime, "g", "req", u64::MAX, 2).unwrap()
    );
    assert!(matches!(
        submit(&mut repo, &runtime, "g", "req", 0, 2),
        Err(GymError::Conflict)
    ));
    assert!(matches!(
        submit(&mut repo, &runtime, "g", "req2", 0, 2),
        Err(GymError::Budget)
    ));
    assert_eq!(repo.run(&run).unwrap().seq, 1);
    assert_eq!(repo.next_queued(&runtime).unwrap(), Some(run.clone()));
    let lease = repo.claim(&run, "first", &runtime, 10).unwrap();
    assert!(repo.claim(&run, "second", &runtime, 11).is_err());
    repo.heartbeat(&lease, tick(5010)).unwrap();
    assert!(
        repo.heartbeat(
            &lease,
            Tick {
                now: 5011,
                elapsed_ms: 1
            }
        )
        .is_err()
    );
    assert!(matches!(
        repo.reserve(&lease, tick(5011), 0, 5, 10),
        Err(GymError::Budget)
    ));
    let r = repo.reserve(&lease, tick(5012), 0, 2, 200).unwrap();
    assert!(repo.reserve(&lease, tick(5013), 0, 1, 100).is_err());
    assert_eq!(repo.finish(&lease, tick(5014), b"premature").unwrap(), 0);
    let batch = Batch {
        raw: b"cases",
        checkpoint: b"checkpoint",
        cases: &[
            Case {
                structure_key: Some("k"),
                outcome: Outcome::Accepted,
                reason: None,
                certificate: Some(b"secret"),
                counterexample: None,
            },
            Case {
                structure_key: None,
                outcome: Outcome::Rejected,
                reason: Some("counterexample"),
                certificate: None,
                counterexample: Some(Example {
                    hypothesis: b"h",
                    example: b"example",
                    trace: b"trace",
                }),
            },
        ],
    };
    let before = count(&repo, "gym_objects");
    repo.db.execute_batch("CREATE TEMP TRIGGER stop_case BEFORE INSERT ON gym_cases BEGIN SELECT RAISE(ABORT,'full'); END;").unwrap();
    assert!(repo.batch(&lease, tick(5015), &r, &batch).is_err());
    assert_eq!(count(&repo, "gym_objects"), before);
    assert_eq!(repo.run(&run).unwrap().next_index, 0);
    repo.db.execute_batch("DROP TRIGGER stop_case").unwrap();
    repo.batch(&lease, tick(5016), &r, &batch).unwrap();
    assert!(repo.batch(&lease, tick(5017), &r, &batch).is_err());
    assert_eq!(
        repo.checkpoint(&lease, 5018).unwrap().unwrap(),
        b"checkpoint"
    );
    let state = repo.run(&run).unwrap();
    assert_eq!(
        (
            state.attempted,
            state.accepted,
            state.next_index,
            state.reserved_bytes
        ),
        (2, 1, 2, 200)
    );
    assert_eq!(repo.finish(&lease, tick(5020), b"done").unwrap(), 1);
    assert_eq!(repo.cancel(&run, 5021).unwrap(), State::Succeeded);
    assert_eq!(repo.report(&run).unwrap(), b"done");
    assert_eq!(repo.run(&run).unwrap().seq, count(&repo, "gym_events"));
    assert_eq!(count(&repo, "gym_counterexamples"), 1);
    pool.0.lock().unwrap().remove(&sha256_raw_bytes(b"done"));
    assert!(matches!(repo.report(&run), Err(GymError::Object)));
    db.gym_check_integrity().unwrap();
}

#[test]
fn restart_keeps_charges_rejects_stale_owner_and_completes_cancel() {
    let pool = Pool::default();
    let mut db = SqliteArtifactStore::open_in_memory().unwrap();
    let mut repo = db.gym(&pool);
    let runtime = setup(&mut repo);
    let run = submit(&mut repo, &runtime, "g", "req", 1, 1).unwrap();
    let lease = repo.claim(&run, "old", &runtime, 10).unwrap();
    repo.reserve(&lease, tick(20), 0, 2, 800).unwrap();
    repo.heartbeat(&lease, tick(5010)).unwrap();
    assert!(repo.restart(25009, &[]).unwrap().is_empty());
    assert!(repo.heartbeat(&lease, tick(25010)).is_err());
    assert_eq!(
        repo.restart(25010, &[]).unwrap(),
        std::slice::from_ref(&run)
    );
    let s = repo.run(&run).unwrap();
    assert_eq!(s.state, State::Interrupted);
    assert_eq!(
        (s.elapsed_ms, s.attempted, s.reserved_bytes),
        (25000, 2, 800)
    );
    assert!(
        repo.resume(&run, s.seq, &sha256_raw_bytes(b"drift"), 25011)
            .is_err()
    );
    repo.resume(&run, s.seq, &runtime, 25011).unwrap();
    let new = repo.claim(&run, "new", &runtime, 25012).unwrap();
    assert_eq!(new.epoch(), 2);
    assert_eq!(repo.finish(&lease, tick(25013), b"late").unwrap(), 0);
    let t = Tick {
        now: 25014,
        elapsed_ms: 2,
    };
    assert!(matches!(
        repo.reserve(&new, t, 0, 1, 225),
        Err(GymError::Budget)
    ));
    assert!(matches!(
        repo.heartbeat(
            &new,
            Tick {
                now: 25015,
                elapsed_ms: 35001
            }
        ),
        Err(GymError::Budget)
    ));
    assert_eq!(repo.cancel(&run, 25016).unwrap(), State::CancelRequested);
    assert_eq!(
        repo.finish(
            &new,
            Tick {
                now: 25017,
                elapsed_ms: 5
            },
            b"late"
        )
        .unwrap(),
        0
    );
    assert_eq!(
        repo.restart(25020, &["new"]).unwrap(),
        std::slice::from_ref(&run)
    );
    assert_eq!(repo.run(&run).unwrap().state, State::Cancelled);
    assert_eq!(count(&repo, "gym_attempts WHERE state='live'"), 0);
    assert_eq!(count(&repo, "gym_runs WHERE report_hash IS NOT NULL"), 0);
}

#[test]
fn revoke_precedes_replay_and_stops_live_and_queued_work() {
    let pool = Pool::default();
    let mut db = SqliteArtifactStore::open_in_memory().unwrap();
    let mut repo = db.gym(&pool);
    let runtime = setup(&mut repo);
    let run = submit(&mut repo, &runtime, "g", "req", 1, 1).unwrap();
    let other = submit(&mut repo, &runtime, "h", "req2", 2, 2).unwrap();
    let l = repo.claim(&run, "owner", &runtime, 10).unwrap();
    assert!(repo.revoke_bundle("wrong", "b", 11).is_err());
    assert_eq!(repo.revoke_bundle("s", "b", 12).unwrap().len(), 2);
    assert!(matches!(
        submit(&mut repo, &runtime, "g", "req", 1, 13),
        Err(GymError::Denied)
    ));
    assert_eq!(repo.run(&other).unwrap().state, State::Cancelled);
    assert_eq!(repo.finish(&l, tick(14), b"late").unwrap(), 0);
    repo.cancelled(&l, 15).unwrap();
    assert_eq!(repo.cancel(&run, 16).unwrap(), State::Cancelled);
}

#[test]
fn two_connections_share_one_request_and_only_one_claim() {
    let pool = Pool::default();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".test-runs")
        .join(format!("gym-{}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    let file = path.join("db");
    let mut db = SqliteArtifactStore::prepare(&file).unwrap();
    let runtime = setup(&mut db.gym(&pool));
    let barrier = Barrier::new(2);
    let worker = |owner: &str| {
        let mut other = SqliteArtifactStore::open(&file).unwrap();
        let mut repo = other.gym(&pool);
        barrier.wait();
        let run = submit(&mut repo, &runtime, "g", "req", 1, 1).unwrap();
        barrier.wait();
        let won = repo.claim(&run, owner, &runtime, 10).is_ok();
        (run, won)
    };
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| worker("a"));
        let b = s.spawn(|| worker("b"));
        (a.join().unwrap(), b.join().unwrap())
    });
    assert_eq!(a.0, b.0);
    assert_ne!(a.1, b.1);
    let repo = db.gym(&pool);
    assert_eq!(count(&repo, "gym_attempts"), 1);
    assert_eq!(count(&repo, "gym_runs"), 1);
    assert_eq!(count(&repo, "gym_events"), 2);
    drop(db);
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn research_marks_exposure_without_unlocking_feedback() {
    let pool = Pool::default();
    let mut db = SqliteArtifactStore::open_in_memory().unwrap();
    let mut repo = db.gym(&pool);
    let (packet, _) = packet(&mut repo);
    assert_eq!(repo.list_playable(None, 40).unwrap().len(), 1);
    let play = repo.open_play(LEARNER, &packet, "A1", "open", 3).unwrap();
    let item = ItemId::parse("item_1").unwrap();
    for now in [4, 5] {
        assert_eq!(
            repo.record_research_exposure(
                LEARNER,
                &play,
                0,
                "research",
                std::slice::from_ref(&item),
                now
            )
            .unwrap(),
            1
        );
    }
    let view = repo.play_get(LEARNER, &play).unwrap();
    assert_eq!(view.prior_exposure.len(), 1);
    assert!(view.revealed.is_empty() && view.answers.is_empty());
    assert_eq!(count(&repo, "gym_exposures"), 1);
    let reveal = GymRevealRequest {
        play_id: play,
        item_id: Some(item),
        expected_rev: 1,
        request_id: key("feedback"),
        kind: GymRevealKind::SingleItemFeedback,
        level: None,
        confirm_early: true,
    };
    assert!(repo.reveal(LEARNER, &reveal, 6).unwrap().block.is_none());
}

#[test]
fn runtime_input_and_report_budget_follow_the_live_lease() {
    let pool = Pool::default();
    let mut db = SqliteArtifactStore::open_in_memory().unwrap();
    let mut repo = db.gym(&pool);
    let runtime = setup(&mut repo);
    let run = submit(&mut repo, &runtime, "g", "req", u64::MAX, 1).unwrap();
    assert_eq!(repo.run(&run).unwrap().seed.get(), u64::MAX);
    let l = repo.claim(&run, "owner", &runtime, 10).unwrap();
    assert_eq!(repo.stage_bytes(&l, 11).unwrap(), b"stage");
    assert!(matches!(
        repo.finish(&l, tick(12), &[0; 1025]),
        Err(GymError::Budget)
    ));
    repo.revoke_generator("v1", 13).unwrap();
    assert!(repo.stage_bytes(&l, 14).is_err());
    assert_eq!(repo.finish(&l, tick(14), b"late").unwrap(), 0);
    repo.cancelled(&l, 15).unwrap();
}
