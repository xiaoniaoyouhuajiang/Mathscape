mod common;
use mathscape_store_sqlite::{
    AttachExistingStudyAssetRequest, CreateStudyAssetRequest, EPISTEMIC_ROLE_PI_SCAFFOLD,
    SetStudyAssetCanvasCardRequest, SqliteArtifactStore, StudyAssetAttachTarget,
    StudyAssetCanvasCard, StudyAssetDialogueSource, StudyAssetHostAnchor, StudyAssetHostKind,
    StudyAssetKind, StudyAssetWorldBbox, UpdateStudyAssetLinkRequest,
};
use rusqlite::Connection;

fn temp_db(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mathscape-study-assets-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("catalog.sqlite3")
}

#[test]
fn v39_migrates_cleanly_to_v40_and_starts_empty() {
    let path = temp_db("v39-to-v40");
    let store = SqliteArtifactStore::prepare(&path).unwrap();
    drop(store);

    let db = Connection::open(&path).unwrap();
    common::rollback_gym(&db);
    db.execute_batch(
        "DROP TABLE study_asset_writes;
             DROP TABLE study_asset_links;
             DROP TABLE study_assets;
             DELETE FROM schema_migrations WHERE version = 40;
             PRAGMA user_version = 39;",
    )
    .unwrap();

    drop(db);
    assert!(SqliteArtifactStore::open(&path).is_err());

    let migrated = SqliteArtifactStore::prepare(&path).unwrap();
    assert!(
        migrated
            .list_active_study_assets(None, None)
            .unwrap()
            .is_empty()
    );
    assert!(
        migrated
            .list_study_assets_for_host(StudyAssetHostKind::InkNote, "ink-1")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn create_attach_multi_host_idempotent_retry_and_independent_unlink() {
    let mut store = SqliteArtifactStore::open_in_memory().unwrap();

    let req = CreateStudyAssetRequest {
        request_id: "req-excerpt-1".into(),
        kind: StudyAssetKind::DialogueExcerpt,
        title: "正交分解直觉".into(),
        summary: String::new(),
        author_attribution: "小π".into(),
        markdown_copy: Some(
            "把任意向量 $v$ 拆成 $v = p + r$，其中 $p \\in U$ 且 $r \\perp U$。\n\n| 分量 | 含义 |\n| --- | --- |\n| $p$ | 投影 |\n| $r$ | 残差 |"
                .into(),
        ),
        external_ref_id: None,
        dialogue_source: Some(StudyAssetDialogueSource {
            session_id: "workspace".into(),
            thread_id: "t-2".into(),
            round_id: "r-9".into(),
            speaker: "agent".into(),
            content_hash: Some("deadbeef".into()),
            byte_start: Some(12),
            byte_end: Some(148),
        }),
        targets: vec![
            StudyAssetAttachTarget {
                host_kind: StudyAssetHostKind::InkNote,
                host_id: "doc-1".into(),
                reader_note: "写习题 10.3.4 第 2 步时对照".into(),
                host_anchor: Some(StudyAssetHostAnchor {
                    page_id: Some("page-1".into()),
                    captured_head_seq: Some(42),
                    stroke_ids: vec!["s-1".into(), "s-2".into()],
                    bbox: Some(StudyAssetWorldBbox {
                        min_x: -120.0,
                        min_y: -45.5,
                        max_x: 310.0,
                        max_y: 88.25,
                    }),
                    canvas_card: None,
                    object_revision: None,
                }),
            },
            StudyAssetAttachTarget {
                host_kind: StudyAssetHostKind::MapObject,
                host_id: "mathscape:concept/ortho-decomp".into(),
                reader_note: "概念节点直观图景".into(),
                host_anchor: Some(StudyAssetHostAnchor {
                    object_revision: Some("rev-7".into()),
                    ..Default::default()
                }),
            },
        ],
    };

    let first = store.create_and_attach_study_asset(&req).unwrap();
    assert!(first.created_asset);
    assert!(!first.replayed);
    assert_eq!(first.asset.epistemic_role, EPISTEMIC_ROLE_PI_SCAFFOLD);
    assert_eq!(first.links.len(), 2);

    // Retry with identical request_id must be a zero-duplicate replay.
    let retry = store.create_and_attach_study_asset(&req).unwrap();
    assert!(retry.replayed);
    assert_eq!(retry.asset.asset_id, first.asset.asset_id);
    assert_eq!(retry.links.len(), 2);
    assert_eq!(store.list_active_study_assets(None, None).unwrap().len(), 1);

    let ink_links = store
        .list_study_assets_for_host(StudyAssetHostKind::InkNote, "doc-1")
        .unwrap();
    assert_eq!(ink_links.len(), 1);
    assert_eq!(ink_links[0].link.reader_note, "写习题 10.3.4 第 2 步时对照");
    assert_eq!(
        ink_links[0]
            .link
            .host_anchor
            .as_ref()
            .and_then(|a| a.bbox.as_ref())
            .map(|b| b.min_x),
        Some(-120.0)
    );

    let map_links = store
        .list_study_assets_for_host(
            StudyAssetHostKind::MapObject,
            "mathscape:concept/ortho-decomp",
        )
        .unwrap();
    assert_eq!(map_links.len(), 1);
    assert_eq!(map_links[0].link.reader_note, "概念节点直观图景");

    // Edit note on Ink link does not mutate Map link note or Pi's immutable Markdown copy.
    let updated = store
        .update_study_asset_link(&UpdateStudyAssetLinkRequest {
            link_id: ink_links[0].link.link_id.clone(),
            reader_note: "已补充维数检查".into(),
            title: Some("正交分解（直觉版）".into()),
        })
        .unwrap();
    assert_eq!(updated.link.reader_note, "已补充维数检查");
    assert_eq!(updated.asset.title, "正交分解（直觉版）");
    assert_eq!(
        store
            .list_study_assets_for_host(
                StudyAssetHostKind::MapObject,
                "mathscape:concept/ortho-decomp",
            )
            .unwrap()[0]
            .link
            .reader_note,
        "概念节点直观图景"
    );

    // Unlinking from Ink must NOT unlink from MapObject.
    let unlinked = store
        .unlink_study_asset("req-unlink-1", &ink_links[0].link.link_id)
        .unwrap();
    assert!(!unlinked.replayed);
    assert_eq!(unlinked.remaining_active_links, 1);
    assert!(
        store
            .list_study_assets_for_host(StudyAssetHostKind::InkNote, "doc-1")
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        store
            .list_study_assets_for_host(
                StudyAssetHostKind::MapObject,
                "mathscape:concept/ortho-decomp",
            )
            .unwrap()
            .len(),
        1
    );

    // Explicitly deleting the excerpt removes remaining links without affecting receipts/inquiries.
    let deleted = store
        .delete_study_asset("req-del-1", &first.asset.asset_id)
        .unwrap();
    assert_eq!(deleted.removed_links, 1);
    assert!(
        store
            .list_active_study_assets(None, None)
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .list_study_assets_for_host(
                StudyAssetHostKind::MapObject,
                "mathscape:concept/ortho-decomp",
            )
            .unwrap()
            .is_empty()
    );
}

#[test]
fn sketch_and_scene_reuse_canonical_asset_across_attachments_and_search() {
    let mut store = SqliteArtifactStore::open_in_memory().unwrap();

    let first = store
        .create_and_attach_study_asset(&CreateStudyAssetRequest {
            request_id: "req-sketch-1".into(),
            kind: StudyAssetKind::Sketch,
            title: "残差流二部图".into(),
            summary: "展示列向量与神经元激活".into(),
            author_attribution: "小π".into(),
            markdown_copy: None,
            external_ref_id: Some("mathscape:sketch/bipartite-1".into()),
            dialogue_source: None,
            targets: vec![StudyAssetAttachTarget {
                host_kind: StudyAssetHostKind::InkNote,
                host_id: "doc-a".into(),
                reader_note: "手稿第 1 页对照".into(),
                host_anchor: Some(StudyAssetHostAnchor {
                    page_id: Some("p1".into()),
                    ..Default::default()
                }),
            }],
        })
        .unwrap();
    assert!(first.created_asset);

    // Promoting the same sketch_id again from another surface reuses the exact asset_id.
    let second = store
        .create_and_attach_study_asset(&CreateStudyAssetRequest {
            request_id: "req-sketch-2".into(),
            kind: StudyAssetKind::Sketch,
            title: "残差流二部图".into(),
            summary: "展示列向量与神经元激活".into(),
            author_attribution: "小π".into(),
            markdown_copy: None,
            external_ref_id: Some("mathscape:sketch/bipartite-1".into()),
            dialogue_source: None,
            targets: vec![StudyAssetAttachTarget {
                host_kind: StudyAssetHostKind::MapObject,
                host_id: "mathscape:concept/rank1".into(),
                reader_note: "挂在秩一缩放节点".into(),
                host_anchor: None,
            }],
        })
        .unwrap();
    assert!(!second.created_asset);
    assert_eq!(second.asset.asset_id, first.asset.asset_id);

    // Attach existing by asset_id to another page on the same ink note succeeds as a distinct page link.
    let third = store
        .attach_existing_study_asset(&AttachExistingStudyAssetRequest {
            request_id: "req-sketch-3".into(),
            asset_id: first.asset.asset_id.clone(),
            target: StudyAssetAttachTarget {
                host_kind: StudyAssetHostKind::InkNote,
                host_id: "doc-a".into(),
                reader_note: "手稿第 2 页再次引用".into(),
                host_anchor: Some(StudyAssetHostAnchor {
                    page_id: Some("p2".into()),
                    ..Default::default()
                }),
            },
        })
        .unwrap();
    assert_eq!(third.links.len(), 1);

    let library = store
        .list_active_study_assets(Some("二部图"), Some(StudyAssetKind::Sketch))
        .unwrap();
    assert_eq!(library.len(), 1);
    assert_eq!(library[0].active_link_count, 3);
}

#[test]
fn canvas_card_pin_move_collapse_unpin_preserves_ink_anchor_and_link() {
    let mut store = SqliteArtifactStore::prepare(&temp_db("canvas_card")).unwrap();
    let created = store
        .create_and_attach_study_asset(&CreateStudyAssetRequest {
            request_id: "req-card-1".into(),
            kind: StudyAssetKind::DialogueExcerpt,
            title: "Cauchy-Schwarz 直觉".into(),
            summary: String::new(),
            author_attribution: "小π".into(),
            markdown_copy: Some("内积满足 $|\\langle u, v \\rangle| \\le \\|u\\|\\|v\\|$。".into()),
            external_ref_id: None,
            dialogue_source: None,
            targets: vec![StudyAssetAttachTarget {
                host_kind: StudyAssetHostKind::InkNote,
                host_id: "doc-cards".into(),
                reader_note: "放草稿上方对照".into(),
                host_anchor: Some(StudyAssetHostAnchor {
                    page_id: Some("p-1".into()),
                    captured_head_seq: Some(7),
                    stroke_ids: vec!["s-keep".into()],
                    bbox: None,
                    canvas_card: None,
                    object_revision: None,
                }),
            }],
        })
        .unwrap();
    let link_id = created.links[0].link_id.clone();

    // Pin onto infinite canvas with negative coordinates.
    let pinned = store
        .set_study_asset_canvas_card(&SetStudyAssetCanvasCardRequest {
            link_id: link_id.clone(),
            page_id: Some("p-1".into()),
            canvas_card: Some(StudyAssetCanvasCard {
                x: -240.5,
                y: 84.0,
                width: 340.0,
                height: Some(165.0),
                collapsed: false,
            }),
        })
        .unwrap();
    let anchor = pinned.link.host_anchor.as_ref().unwrap();
    assert_eq!(anchor.stroke_ids, vec!["s-keep"]);
    assert_eq!(anchor.captured_head_seq, Some(7));
    let card = anchor.canvas_card.as_ref().unwrap();
    assert_eq!(card.x, -240.5);
    assert_eq!(card.y, 84.0);
    assert_eq!(card.width, 340.0);
    assert_eq!(card.height, Some(165.0));
    assert!(!card.collapsed);

    // Move, resize (clamped to MAX_CANVAS_CARD_WIDTH), and collapse.
    let moved = store
        .set_study_asset_canvas_card(&SetStudyAssetCanvasCardRequest {
            link_id: link_id.clone(),
            page_id: None,
            canvas_card: Some(StudyAssetCanvasCard {
                x: 120.0,
                y: 220.0,
                width: 999.0,
                height: Some(42.0),
                collapsed: true,
            }),
        })
        .unwrap();
    let card2 = moved
        .link
        .host_anchor
        .as_ref()
        .unwrap()
        .canvas_card
        .as_ref()
        .unwrap();
    assert_eq!(card2.x, 120.0);
    assert_eq!(card2.width, 720.0);
    assert!(card2.collapsed);

    // Unpinning from canvas keeps the link in the drawer and preserves stroke anchor.
    let unpinned = store
        .set_study_asset_canvas_card(&SetStudyAssetCanvasCardRequest {
            link_id: link_id.clone(),
            page_id: None,
            canvas_card: None,
        })
        .unwrap();
    assert!(
        unpinned
            .link
            .host_anchor
            .as_ref()
            .unwrap()
            .canvas_card
            .is_none()
    );
    assert_eq!(
        unpinned.link.host_anchor.as_ref().unwrap().stroke_ids,
        vec!["s-keep"]
    );
    assert_eq!(
        store
            .list_study_assets_for_host(StudyAssetHostKind::InkNote, "doc-cards")
            .unwrap()
            .len(),
        1
    );
}
