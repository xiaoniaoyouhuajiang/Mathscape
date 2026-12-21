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
