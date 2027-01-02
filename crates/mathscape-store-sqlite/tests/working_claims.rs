mod common;
use mathscape_store_sqlite::{
    InquiryMode, NewInquiry, SqliteArtifactStore, UpsertWorkingClaimInput, UserWorkingClaimAction,
    WorkingClaimInkRef, WorkingClaimStatus,
};
use rusqlite::Connection;

fn seed_inquiry(store: &mut SqliteArtifactStore, id: &str) {
    store
        .create_inquiry(
            id,
            &NewInquiry {
                text: "形式幂级数 1/(1-2x) 为什么不能直接代 x=1？".into(),
                refined_text: None,
                mode: InquiryMode::Unblock,
                parent_id: None,
                anchors: vec![],
            },
            "mathscape-desktop-user",
            "2026-12-21T00:00:00Z",
        )
        .unwrap();
}

#[test]
fn working_claims_migrate_from_v36_enforce_single_active_and_keep_map_untouched() {
    let dir = std::env::temp_dir().join(format!(
        "working-claims-v37-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let db_path = dir.join("catalog.sqlite3");

    // 1. Seed a v37 database, roll back to v36, verify open() refuses and prepare() migrates cleanly.
    let mut initial = SqliteArtifactStore::prepare(&db_path).unwrap();
    let inq_id = "mathscape:inquiry/c1-pow2";
    seed_inquiry(&mut initial, inq_id);
    drop(initial);

    Connection::open(&db_path)
        .unwrap()
        .execute_batch(
            "DROP TABLE working_claims;
             DELETE FROM schema_migrations WHERE version = 37;
             PRAGMA user_version = 36;",
        )
        .unwrap();
    assert!(SqliteArtifactStore::open(&db_path).is_err());

    let mut store = SqliteArtifactStore::prepare(&db_path).unwrap();
    assert!(store.list_working_claims(inq_id).unwrap().is_empty());
    assert!(store.active_working_claim(inq_id).unwrap().is_none());

    // 2. Unknown inquiry is rejected.
    assert!(
        store
            .upsert_working_claim(&UpsertWorkingClaimInput {
                claim_id: None,
                inquiry_id: "mathscape:inquiry/missing".into(),
                status: WorkingClaimStatus::Sketching,
                user_claim: Some("x=1".into()),
                agent_mirror: None,
                active_probe: None,
                probe_evidence_ref: None,
                gap_note: None,
                ink_ref: None,
                actor: "agent".into(),
                action: "agent_opened".into(),
                summary: None,
                make_active: true,
            })
            .is_err()
    );

    // 3. Probing without active_probe is rejected; valid probing claim persists with ink anchor.
    assert!(
        store
            .upsert_working_claim(&UpsertWorkingClaimInput {
                claim_id: None,
                inquiry_id: inq_id.into(),
                status: WorkingClaimStatus::Probing,
                user_claim: Some("A(x) = 1/(1-2x) 可以直接代任意实数".into()),
                agent_mirror: Some(Some("你画的箭头允许在任意实数代值".into())),
                active_probe: None,
                probe_evidence_ref: None,
                gap_note: None,
                ink_ref: None,
                actor: "agent".into(),
                action: "agent_probed".into(),
                summary: None,
                make_active: true,
            })
            .is_err()
    );

    let c1 = store
        .upsert_working_claim(&UpsertWorkingClaimInput {
            claim_id: None,
            inquiry_id: inq_id.into(),
            status: WorkingClaimStatus::Probing,
            user_claim: Some("A(x) = 1/(1-2x) 可以直接代任意实数".into()),
            agent_mirror: Some(Some("我读到你把形式级数箭头直接连到了实数代值".into())),
            active_probe: Some(Some(
                "取 x=1 时左边是 1+2+4+…，右边是 -1——你要给箭头补什么条件？".into(),
            )),
            probe_evidence_ref: Some(Some("mathscape:sage-receipt/abc123".into())),
            gap_note: None,
            ink_ref: Some(Some(WorkingClaimInkRef {
                snapshot_id: "mathscape:ink-snapshot/s1".into(),
                page_index: Some(0),
                label: Some("手稿第 1 页".into()),
            })),
            actor: "agent".into(),
            action: "agent_probed".into(),
            summary: Some("指出 x=1 反例".into()),
            make_active: true,
        })
        .unwrap();
    assert_eq!(c1.status, WorkingClaimStatus::Probing);
    assert!(c1.is_active);
    assert_eq!(c1.revision, 1);

    // 4. Learner corrects mirror paraphrase -> clears stale probe & sets status = sketching.
    let c1_fixed = store
        .apply_user_working_claim_action(UserWorkingClaimAction::CorrectMirror {
            claim_id: c1.claim_id.clone(),
            user_claim: "只在 |x| < 1/2 时才能代实数求值，形式系数不需要收敛".into(),
            note: Some("我其实只打算对系数".into()),
        })
        .unwrap();
    assert_eq!(c1_fixed.status, WorkingClaimStatus::Sketching);
    assert!(c1_fixed.active_probe.is_none());
    assert!(c1_fixed.agent_mirror.is_none());
    assert_eq!(c1_fixed.revision, 2);

    // 5. Learner marks `?` gap -> status = agreed_gap, preserves active focus.
    let c1_gap = store
        .apply_user_working_claim_action(UserWorkingClaimAction::MarkGap {
            claim_id: c1.claim_id.clone(),
            gap_note: "|x|<1/2 的绝对收敛证明暂留作欠账".into(),
        })
        .unwrap();
    assert_eq!(c1_gap.status, WorkingClaimStatus::AgreedGap);
    assert_eq!(
        c1_gap.gap_note.as_deref(),
        Some("|x|<1/2 的绝对收敛证明暂留作欠账")
    );

    // 6. Agent converges the claim -> clears active_probe, keeps gap_note & ink_ref.
    let c1_conv = store
        .upsert_working_claim(&UpsertWorkingClaimInput {
            claim_id: Some(c1.claim_id.clone()),
            inquiry_id: inq_id.into(),
            status: WorkingClaimStatus::Converged,
            user_claim: None,
            agent_mirror: Some(Some(
                "双方确认：形式环 Q[[x]] 无条件双程，实数代值限定 |x|<1/2 且收敛证明记为欠账"
                    .into(),
            )),
            active_probe: None,
            probe_evidence_ref: None,
            gap_note: None,
            ink_ref: None,
            actor: "agent".into(),
            action: "agent_converged".into(),
            summary: Some("达成双向收敛".into()),
            make_active: true,
        })
        .unwrap();
    assert_eq!(c1_conv.status, WorkingClaimStatus::Converged);
    assert!(c1_conv.is_active);
    assert!(c1_conv.ink_ref.is_some());

    // 7. Creating a second active claim atomically demotes the first (single-focus invariant).
    let c2 = store
        .apply_user_working_claim_action(UserWorkingClaimAction::Create {
            inquiry_id: inq_id.into(),
            user_claim: "系数提取能否作为逆映射？".into(),
            ink_ref: None,
        })
        .unwrap();
    assert!(c2.is_active);
    let c1_after = store.get_working_claim(&c1.claim_id).unwrap().unwrap();
    assert!(!c1_after.is_active);
    assert_eq!(
        store
            .active_working_claim(inq_id)
            .unwrap()
            .unwrap()
            .claim_id,
        c2.claim_id
    );

    // 8. Parking c2 leaves 0 active claims; resuming c2 restores it cleanly after DB reopen!
    let c2_parked = store
        .apply_user_working_claim_action(UserWorkingClaimAction::Park {
            claim_id: c2.claim_id.clone(),
        })
        .unwrap();
    assert_eq!(c2_parked.status, WorkingClaimStatus::Archived);
    assert!(!c2_parked.is_active);
    assert!(store.active_working_claim(inq_id).unwrap().is_none());

    drop(store);
    let mut reopened = SqliteArtifactStore::open(&db_path).unwrap();
    let c2_resumed = reopened
        .apply_user_working_claim_action(UserWorkingClaimAction::Resume {
            claim_id: c2.claim_id.clone(),
        })
        .unwrap();
    assert!(c2_resumed.is_active);
    assert_eq!(c2_resumed.status, WorkingClaimStatus::Sketching);
    assert_eq!(reopened.list_working_claims(inq_id).unwrap().len(), 2);

    // 9. Working claims NEVER mutate formal `map_objects`!
    assert!(reopened.map_edit_snapshot().unwrap().objects.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn c2_migration_v38_to_v39_claim_promotion_and_async_review_loop() {
    use mathscape_domain::{
        ActorRef, EntityEnvelope, EntityHeader, EntityKind, ImpactPlan, ImpactPlanStatus,
        LifecycleStatus, MapEditPayload, MapOperation, MapPatch, RevisionId, SchemaVersion,
        StableId, Timestamp, UserChangeOperation, UserChangeRequest,
    };
    use mathscape_store_sqlite::{
        AgentReviewVerdict, ChangeSetAcceptance, ChangeSetSelectionRef, ProposedChangeRecord,
        REVIEW_STATUS_CONFIRMED, REVIEW_STATUS_COUNTEREXAMPLE, REVIEW_STATUS_PENDING,
        RecordAgentVerdictInput,
    };
    use serde_json::json;

    let dir = std::env::temp_dir().join(format!(
        "c2-review-loop-v39-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let db_path = dir.join("catalog.sqlite3");

    // 1. Seed a current DB, roll back to v38 (dropping map_object_review_states), verify prepare() migrates cleanly.
    let mut initial = SqliteArtifactStore::prepare(&db_path).unwrap();
    let inq_id = "mathscape:inquiry/c2-demo";
    seed_inquiry(&mut initial, inq_id);
    drop(initial);

    let db = Connection::open(&db_path).unwrap();
    common::rollback_gym(&db);
    db.execute_batch(
        "DROP TABLE study_asset_writes;
             DROP TABLE study_asset_links;
             DROP TABLE study_assets;
             DROP TABLE map_object_review_states;
             DELETE FROM schema_migrations WHERE version >= 39;
             PRAGMA user_version = 38;",
    )
    .unwrap();
    drop(db);
    assert!(SqliteArtifactStore::open(&db_path).is_err());

    let mut store = SqliteArtifactStore::prepare(&db_path).unwrap();
    assert!(store.list_pending_agent_reviews().unwrap().is_empty());

    // 2. Create a converged working claim with ink reference & gap note.
    let claim = store
        .upsert_working_claim(&UpsertWorkingClaimInput {
            claim_id: None,
            inquiry_id: inq_id.into(),
            status: WorkingClaimStatus::Converged,
            user_claim: Some("形式幂级数仅在 |x|<1/2 时可代实数求值".into()),
            agent_mirror: Some(Some(
                "双方确认：形式系数无条件，实数求值限定 |x|<1/2".into(),
            )),
            active_probe: None,
            probe_evidence_ref: None,
            gap_note: Some(Some("收敛证明待补".into())),
            ink_ref: Some(Some(WorkingClaimInkRef {
                snapshot_id: "mathscape:ink-snapshot/c2-ink-1".into(),
                page_index: Some(0),
                label: Some("草图 P1".into()),
            })),
            actor: "agent".into(),
            action: "agent_converged".into(),
            summary: Some("收敛".into()),
            make_active: true,
        })
        .unwrap();

    // Helper to build a minimal valid CreateEntity operation for one SemanticEntity.
    let make_entity_op =
        |oid: &str, rev_hex: &str, label: &str, actor: &ActorRef, ts: &Timestamp| {
            let stable_id = StableId::parse(oid).unwrap();
            let payload = MapEditPayload(json!({
                "payload_kind": "semantic_entity",
                "schema_version": "0.1",
                "payload": {
                    "semantic_kind": "concept",
                    "plain_label": label
                }
            }));
            let header = EntityHeader::new(
                stable_id,
                RevisionId::parse(format!("sha256:{rev_hex}")).unwrap(),
                EntityKind::SemanticEntity,
                SchemaVersion::parse("0.1").unwrap(),
                LifecycleStatus::Active,
                ts.clone(),
                actor.clone(),
                None,
            );
            MapOperation::CreateEntity {
                entity: EntityEnvelope::new(header, payload).unwrap(),
            }
        };

    // 3. Stage a proposal linked to `origin_draft_id`, with a SUBSTANTIVE user amendment on `obj_sub`
    //    and an EDITORIAL-only user amendment on `obj_ed`.
    let inv = "sandbox:c2-store";
    let obj_sub = "mathscape:semantic-entity/c2sub001";
    let obj_ed = "mathscape:semantic-entity/c2ed001";
    let cs_id = "mathscape:change-set/c2-cs-1";
    let fp = "sha256:fp-c2-1";
    store
        .insert_proposed_change(
            &ProposedChangeRecord {
                change_set_id: cs_id.into(),
                version: 1,
                investigation_id: inv.into(),
                round_id: "r1".into(),
                generation: "g1".into(),
                request_id: "req-c2-1".into(),
                request_fingerprint: "rfp-c2-1".into(),
                proposal: json!({
                    "rationale": "编译收敛共识",
                    "origin_draft_id": claim.claim_id,
                    "serves": [inq_id],
                    "proposed_objects": [
                        { "local_ref": "e_sub", "kind": "semantic_entity", "op": "create", "payload": {} },
                        { "local_ref": "e_ed", "kind": "semantic_entity", "op": "create", "payload": {} }
                    ]
                }),
                result: json!({
                    "status": "staged",
                    "proposal_fingerprint": fp,
                    "staged_ids": { "e_sub": obj_sub, "e_ed": obj_ed },
                    "user_amendments": {
                        (obj_sub): {
                            "amendedBy": "user:amend",
                            "fromVersion": 1,
                            "localRef": "e_sub",
                            "objectId": obj_sub,
                            "kind": "semantic_entity",
                            "op": "create",
                            "identityChanged": true,
                            "substantiveChanged": true,
                            "diffs": [{
                                "field": "declaration.exclusions",
                                "isIdentity": false,
                                "isSubstantive": true,
                                "before": [],
                                "after": ["|x| >= 1/2"]
                            }],
                            "amendedAt": "2026-12-26T00:00:00Z"
                        },
                        (obj_ed): {
                            "amendedBy": "user:amend",
                            "fromVersion": 1,
                            "localRef": "e_ed",
                            "objectId": obj_ed,
                            "kind": "semantic_entity",
                            "op": "create",
                            "identityChanged": false,
                            "substantiveChanged": false,
                            "diffs": [{
                                "field": "plain_label",
                                "isIdentity": false,
                                "isSubstantive": false,
                                "before": "旧名",
                                "after": "新名"
                            }],
                            "amendedAt": "2026-12-26T00:00:00Z"
                        }
                    }
                }),
                state: "staged".into(),
                base_commit: None,
                created_at: "2026-12-26T00:00:00Z".into(),
                proposed_by: "user:amend".into(),
            },
            None,
            &[],
        )
        .unwrap();

    let actor = ActorRef::parse("mathscape-desktop-user").unwrap();
    let ts = Timestamp::parse("unix:1798000000.0").unwrap();
    let combined_patch = MapPatch::new(
        None,
        actor.clone(),
        None,
        Some("接受 C2 提案".into()),
        vec![
            make_entity_op(
                obj_sub,
                "1111111111111111111111111111111111111111111111111111111111111111",
                "带实质改动的节点",
                &actor,
                &ts,
            ),
            make_entity_op(
                obj_ed,
                "2222222222222222222222222222222222222222222222222222222222222222",
                "仅改表达的节点",
                &actor,
                &ts,
            ),
        ],
    )
    .unwrap();
    let combined_impact = ImpactPlan {
        version: "0.1".into(),
        request_id: "req-accept-c2".into(),
        base_commit: None,
        plan_fingerprint: "sha256:3333333333333333333333333333333333333333333333333333333333333333"
            .into(),
        status: ImpactPlanStatus::Ready,
        direct_changes: vec![],
        affected_objects: vec![],
        diagnostics: vec![],
        head_issues: vec![],
    };

    let receipt = store
        .accept_change_sets(
            &ChangeSetAcceptance {
                investigation_id: inv.into(),
                selections: vec![ChangeSetSelectionRef {
                    change_set_id: cs_id.into(),
                    version: 1,
                    proposal_fingerprint: fp.into(),
                }],
                request: UserChangeRequest {
                    request_id: "req-accept-c2".into(),
                    base_commit: None,
                    reason: "接受 C2 提案".into(),
                    operations: vec![UserChangeOperation::RetireObject {
                        object_id: obj_sub.into(),
                        expected_revision: "sha256:unused".into(),
                    }],
                },
                expected_plan: combined_impact.plan_fingerprint.clone(),
                actor: actor.clone(),
                time: ts.clone(),
                batch_id: None,
                is_batch: false,
                decided_at: "2026-12-26T00:00:10Z".into(),
            },
            |_| (combined_impact.clone(), Some(combined_patch.clone())),
        )
        .unwrap();

    let sub_rev = receipt
        .objects
        .iter()
        .find(|o| o.object_id == obj_sub)
        .unwrap()
        .current_revision
        .clone();
    let ed_rev = receipt
        .objects
        .iter()
        .find(|o| o.object_id == obj_ed)
        .unwrap()
        .current_revision
        .clone();

    // 4. Verify WorkingClaim atomically transitioned to `promoted` with `promoted_object_ids`!
    let promoted = store.get_working_claim(&claim.claim_id).unwrap().unwrap();
    assert_eq!(promoted.status, WorkingClaimStatus::Promoted);
    assert!(!promoted.is_active);
    assert_eq!(promoted.promoted_change_set_id.as_deref(), Some(cs_id));
    assert!(promoted.promoted_object_ids.contains(&obj_sub.to_owned()));
    assert!(promoted.promoted_object_ids.contains(&obj_ed.to_owned()));

    // 5. Verify substantive edit created `pending_agent_review`, editorial-only edit did NOT!
    let pending = store.list_pending_agent_reviews().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].object_id, obj_sub);
    assert_eq!(pending[0].status, REVIEW_STATUS_PENDING);
    assert_eq!(pending[0].amended_fields, vec!["declaration.exclusions"]);
    assert!(
        store
            .get_active_object_review_state(obj_ed)
            .unwrap()
            .is_none()
    );

    // 6. Ownership on BOTH objects carries `origin_draft` provenance, and `obj_sub` carries `agent_review`!
    let own_sub = store.map_object_ownership(obj_sub).unwrap().unwrap();
    assert_eq!(
        own_sub.origin_draft.as_ref().unwrap().claim_id,
        claim.claim_id
    );
    assert_eq!(
        own_sub
            .origin_draft
            .as_ref()
            .unwrap()
            .ink_snapshot_id
            .as_deref(),
        Some("mathscape:ink-snapshot/c2-ink-1")
    );
    assert_eq!(
        own_sub.agent_review.as_ref().unwrap().status,
        REVIEW_STATUS_PENDING
    );

    let own_ed = store.map_object_ownership(obj_ed).unwrap().unwrap();
    assert_eq!(
        own_ed.origin_draft.as_ref().unwrap().claim_id,
        claim.claim_id
    );
    assert!(own_ed.agent_review.is_none());

    // 7. `record_agent_review_verdict` enforces revision guard and refuses untouched objects.
    assert!(
        store
            .record_agent_review_verdict(&RecordAgentVerdictInput {
                object_id: obj_sub.into(),
                expected_revision: "sha256:stale".into(),
                verdict: AgentReviewVerdict::Confirmed,
                note: None,
                counterexample_summary: None,
                evidence_ref: None,
                suggested_change_set_id: None,
                updated_by: "agent".into(),
            })
            .is_err()
    );
    assert!(
        store
            .record_agent_review_verdict(&RecordAgentVerdictInput {
                object_id: obj_ed.into(),
                expected_revision: ed_rev,
                verdict: AgentReviewVerdict::Confirmed,
                note: None,
                counterexample_summary: None,
                evidence_ref: None,
                suggested_change_set_id: None,
                updated_by: "agent".into(),
            })
            .is_err()
    );

    // 8. Record `counterexample_warning` -> object remains active on map with visible warning;
    //    learner can explicitly acknowledge "keep with warning".
    let warned = store
        .record_agent_review_verdict(&RecordAgentVerdictInput {
            object_id: obj_sub.into(),
            expected_revision: sub_rev.clone(),
            verdict: AgentReviewVerdict::CounterexampleWarning,
            note: Some("边界点 x=1/2 发散".into()),
            counterexample_summary: Some("取 x = 1/2 时，1 + 1 + 1 + … 发散，右式分母为 0".into()),
            evidence_ref: Some("mathscape:sage-receipt/c2-ce-1".into()),
            suggested_change_set_id: None,
            updated_by: "agent".into(),
        })
        .unwrap();
    assert_eq!(warned.status, REVIEW_STATUS_COUNTEREXAMPLE);
    assert!(!warned.user_acknowledged);
    assert!(store.list_pending_agent_reviews().unwrap().is_empty());

    let acked = store
        .acknowledge_object_review_warning(obj_sub, "mathscape-desktop-user")
        .unwrap();
    assert_eq!(acked.status, REVIEW_STATUS_COUNTEREXAMPLE);
    assert!(acked.user_acknowledged);
    assert!(acked.acknowledged_at.is_some());

    // 9. Recording `confirmed` later clears counterexample warning cleanly.
    let confirmed = store
        .record_agent_review_verdict(&RecordAgentVerdictInput {
            object_id: obj_sub.into(),
            expected_revision: sub_rev,
            verdict: AgentReviewVerdict::Confirmed,
            note: Some("补充 |x|<1/2 严格不等式后成立".into()),
            counterexample_summary: None,
            evidence_ref: None,
            suggested_change_set_id: None,
            updated_by: "agent".into(),
        })
        .unwrap();
    assert_eq!(confirmed.status, REVIEW_STATUS_CONFIRMED);
    assert!(confirmed.counterexample_summary.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}
