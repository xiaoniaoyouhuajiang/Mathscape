use mathscape_store_sqlite::{NewInquiry, SqliteArtifactStore as Store, StudyRoute};
use serde_json::json;
fn seed(store: &mut Store) -> StudyRoute {
    let owner = "mathscape:inquiry/parent";
    for (id, parent) in [(owner, None), ("mathscape:inquiry/child", Some(owner))] {
        let question: NewInquiry = serde_json::from_value(
            json!({"text":"Projection?", "mode":"unblock", "parent_id":parent}),
        )
        .unwrap();
        store.create_inquiry(id, &question, "tester", "t1").unwrap();
    }
    let digest = "a".repeat(64);
    let artifact = format!("mathscape:artifact/sha256/{digest}");
    let hash = format!("sha256:{digest}");
    serde_json::from_value(json!({"id":"path","inquiry_id":owner,"revision":0,"goal":"Explain directional intervention", "resume_step_id":"b", "steps":[
        {"id":"a","action":"derive decomposition","last_attempt":"","skipped":false,"readings":[{"label":"definition","pin":{"kind":"source","object_id":"mathscape:unit/one","revision":hash,"span_revision":hash}},{"label":"theorem","pin":null},{"label":"exercise","pin":null}]},
        {"id":"b","action":"project by hand","last_attempt":"checked the sign","skipped":false,"readings":[{"label":"formula","pin":{"kind":"markdown","artifact_id":artifact,"content_hash":hash,"start":0,"end":6}},{"label":"3D exercise","pin":{"kind":"pdf","artifact_id":format!("mathscape:artifact/sha256/{}", "b".repeat(64)),"content_hash":format!("sha256:{}", "b".repeat(64)),"first":8,"last":8}}]},
        {"id":"c","action":"test optimality","last_attempt":"","skipped":false,"readings":[{"label":"best approximation","pin":null}]}
    ]})).unwrap()
}

#[test]
fn upgrade_reopen_reorder_and_retry() {
    let dir = std::env::temp_dir().join(format!(
        "study-route-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("catalog.db");
    let initial = seed(&mut Store::prepare(&path).unwrap());
    rusqlite::Connection::open(&path).unwrap().execute_batch("DROP TABLE working_claims; DROP TABLE study_route_writes; DROP TABLE study_routes; DELETE FROM schema_migrations WHERE version IN (36, 37); PRAGMA user_version=35;").unwrap();
    assert!(Store::open(&path).is_err());
    let mut db = Store::prepare(&path).unwrap();
    assert!(db.study_routes(&initial.inquiry_id).unwrap().is_empty());
    db.save_study_route("req-initial", &initial).unwrap();
    let mut edit = db.study_routes(&initial.inquiry_id).unwrap().remove(0);
    let mut stale = edit.clone();
    let mut other = Store::open(&path).unwrap();
    edit.steps.swap(1, 2);
    db.save_study_route("req-edit", &edit).unwrap();
    other.save_study_route("req-initial", &initial).unwrap();
    other.save_study_route("req-edit", &edit).unwrap();
    stale.goal = "stale".into();
    assert!(
        other
            .save_study_route("req-stale", &stale)
            .unwrap_err()
            .to_string()
            .contains("study_route_conflict")
    );
    drop(db);
    drop(other);
    let mut db = Store::open(&path).unwrap();
    assert!(
        db.study_routes("mathscape:inquiry/child")
            .unwrap()
            .is_empty()
    );
    edit.revision = 2;
    assert_eq!(
        db.study_routes(&initial.inquiry_id).unwrap(),
        vec![edit.clone()]
    );
    edit.inquiry_id = "mathscape:inquiry/child".into();
    assert!(db.save_study_route("req-move", &edit).is_err());
    drop(db);
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn invalid_resume_never_silently_moves_to_a_neighbor() {
    let mut db = Store::open_in_memory().unwrap();
    let mut route = seed(&mut db);
    let mut duplicate = route.clone();
    duplicate.steps.push(route.steps[0].clone());
    assert!(db.save_study_route("req-duplicate", &duplicate).is_err());
    route.steps[1].skipped = true;
    assert!(db.save_study_route("req-route", &route).is_err());
    route.steps.remove(1);
    assert!(db.save_study_route("req-route", &route).is_err());
    route.resume_step_id = None;
    db.save_study_route("req-route", &route).unwrap();
}

#[test]
fn retries_bind_the_request_to_its_payload_and_aliases_are_rejected() {
    let mut db = Store::open_in_memory().unwrap();
    let mut route = seed(&mut db);
    db.save_study_route("write", &route).unwrap();
    route.id = "another".into();
    assert!(db.save_study_route("write", &route).is_err());
    if let Some(mathscape_store_sqlite::ReadingPin::Markdown { artifact_id, .. }) =
        &mut route.steps[1].readings[0].pin
    {
        *artifact_id = "mathscape:canonical/latest".into();
    }
    assert!(db.save_study_route("other", &route).is_err());
    assert_eq!(db.study_routes(&route.inquiry_id).unwrap().len(), 1);
}

#[test]
fn optional_guidance_roundtrips_alongside_old_steps() {
    let mut db = Store::open_in_memory().unwrap();
    let mut route = seed(&mut db);
    let original = serde_json::to_value(&route).unwrap();
    assert!(original["steps"][0].get("criterion").is_none());
    route.steps[0].criterion = Some("Two components".into());
    route.steps[0].minutes = Some(5);
    route.steps[0].readings[1].gap_reason = Some("Unregistered".into());
    db.save_study_route("guidance", &route).unwrap();
    route.revision = 1;
    assert_eq!(
        db.study_routes(&route.inquiry_id).unwrap(),
        vec![route.clone()]
    );
    assert!(db.delete_study_route(&route.id, &route.inquiry_id).unwrap());
    assert!(db.study_routes(&route.inquiry_id).unwrap().is_empty());
    assert!(!db.delete_study_route(&route.id, &route.inquiry_id).unwrap());
}
