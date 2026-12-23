use mathscape_domain::{InkLabDocument, InkLabOperation, InkLabProjection, InkSnapshotManifest};
use serde_json::Value;

const TRACE: &str = include_str!("../../../testdata/ink/p0/trace.json");
const EXPECTED: &str = include_str!("../../../testdata/ink/p0/projection.json");
const INVALID: &str = include_str!("../../../testdata/ink/p0/invalid-cases.json");

#[test]
fn immutable_snapshot_and_page_selection_match_the_shared_fixture() {
    let document: InkLabDocument = serde_json::from_str(TRACE).unwrap();
    let manifest = InkSnapshotManifest::from_document(&document, 2).unwrap();
    let fixture: InkSnapshotManifest =
        serde_json::from_str(include_str!("../../../testdata/ink/p2/snapshot.json")).unwrap();
    assert_eq!(manifest, fixture);
    fixture
        .validate_selection("page-a", &["stroke-a".into()])
        .unwrap();
    assert!(
        fixture
            .validate_selection("page-a", &["stroke-b".into()])
            .is_err()
    );
    let mut bad = fixture;
    bad.visible_stroke_ids.clear();
    assert!(bad.validate().is_err());
}

#[test]
fn legacy_fragment_summary_is_compatible_but_new_snapshots_include_fragments() {
    let old: InkSnapshotManifest = serde_json::from_str(include_str!(
        "../../../testdata/ink/p2/legacy-fragments.json"
    ))
    .unwrap();
    old.validate_selection("page-a", &["fragment-a".into()])
        .unwrap();
    let new = InkSnapshotManifest::from_document(&old.document, 2).unwrap();
    assert_eq!(new.version, "mathscape-ink-snapshot-2");
    assert_eq!(new.visible_stroke_ids, vec!["fragment-a"]);
    let mut invalid = new.clone();
    invalid.visible_stroke_ids.clear();
    assert!(invalid.validate().is_err());
    let mut bad_document = new.document;
    if let InkLabOperation::PartialErase { fragments, .. } = &mut bad_document.operations[1] {
        fragments[0].points[0].pressure = Some(2.0);
    }
    assert!(bad_document.validate().is_err());
}

#[test]
fn interchange_replays_edits_and_preserves_cancelled_and_interrupted_samples() {
    let document: InkLabDocument = serde_json::from_str(TRACE).unwrap();
    assert_eq!(
        document.validate().unwrap(),
        serde_json::from_str::<InkLabProjection>(EXPECTED).unwrap()
    );
    let roundtrip: InkLabDocument =
        serde_json::from_str(&serde_json::to_string(&document).unwrap()).unwrap();
    assert_eq!(roundtrip, document);
    assert_eq!(roundtrip.validate().unwrap().point_count, 7);
    assert!(
        matches!(&document.operations[1], InkLabOperation::Stroke { stroke, .. } if stroke.points[0].pressure.is_none())
    );
}

#[test]
fn tablet_coordinates_survive_the_desktop_json_round_trip_bit_for_bit() {
    // H0: the tablet compares queued strokes with desktop history exactly after a lost ACK.
    let mut value: Value = serde_json::from_str(TRACE).unwrap();
    let samples = [996.8106995884773_f64, 930.9670781893003];
    value["operations"][1]["stroke"]["points"][0]["y"] = samples[0].into();
    value["operations"][1]["stroke"]["points"][0]["x"] = samples[1].into();
    let sent = serde_json::to_string(&value).unwrap();
    let document: InkLabDocument = serde_json::from_str(&sent).unwrap();
    let InkLabOperation::Stroke { stroke, .. } = &document.operations[1] else {
        panic!("fixture operation 1 must be a stroke");
    };
    assert_eq!(
        [stroke.points[0].y, stroke.points[0].x].map(f64::to_bits),
        samples.map(f64::to_bits)
    );
}

#[test]
fn rust_rejects_the_shared_invalid_interchange_cases() {
    let cases: Vec<Value> = serde_json::from_str(INVALID).unwrap();
    for case in cases {
        let mut value: Value = serde_json::from_str(TRACE).unwrap();
        for change in case["changes"].as_array().unwrap() {
            let path = change["path"].as_str().unwrap();
            if let Some(slot) = value.pointer_mut(path) {
                *slot = change["value"].clone();
            } else {
                let (parent, key) = path.rsplit_once('/').unwrap();
                value
                    .pointer_mut(parent)
                    .unwrap()
                    .as_object_mut()
                    .unwrap()
                    .insert(key.to_owned(), change["value"].clone());
            }
        }
        for path in case["removes"].as_array().unwrap() {
            let (parent, key) = path.as_str().unwrap().rsplit_once('/').unwrap();
            value
                .pointer_mut(parent)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .remove(key);
        }
        let accepted = serde_json::from_value::<InkLabDocument>(value)
            .is_ok_and(|document| document.validate().is_ok());
        assert!(!accepted, "accepted invalid case: {}", case["name"]);
    }
}

#[test]
fn schema_is_generated_from_the_rust_contract() {
    let current = serde_json::to_value(schemars::schema_for!(InkLabDocument)).unwrap();
    let saved: Value =
        serde_json::from_str(include_str!("../../../testdata/ink/p0/schema.json")).unwrap();
    assert_eq!(current, saved);
    let point = &current["$defs"]["InkLabPoint"];
    for field in ["pressure", "tilt_x_deg", "tilt_y_deg"] {
        assert!(
            point["required"]
                .as_array()
                .unwrap()
                .contains(&Value::String(field.to_owned()))
        );
        assert!(
            point["properties"][field]["type"]
                .as_array()
                .unwrap()
                .contains(&Value::String("null".to_owned()))
        );
    }
}

#[test]
fn restyle_changes_colour_and_is_undone_as_one_command() {
    let mut document: InkLabDocument = serde_json::from_str(TRACE).unwrap();
    // The fixture ends at head 2 with stroke-a and stroke-b visible.
    let next = document.operations.len() as u32 + 1;
    document.operations.push(InkLabOperation::Restyle {
        seq: next,
        command_id: "restyle-1".into(),
        stroke_ids: vec!["stroke-a".into()],
        color: "#c62828".into(),
        width: None,
    });
    document.validate().unwrap();
    document.operations.push(InkLabOperation::Undo {
        seq: next + 1,
        command_id: "undo-restyle".into(),
        target_command_id: "restyle-1".into(),
    });
    assert!(document.validate().is_ok());
    document.operations.push(InkLabOperation::Redo {
        seq: next + 2,
        command_id: "redo-restyle".into(),
        target_command_id: "restyle-1".into(),
    });
    assert!(document.validate().is_ok());
}

#[test]
fn restyle_rejects_bad_colour_width_duplicates_and_unknown_strokes() {
    let base: InkLabDocument = serde_json::from_str(TRACE).unwrap();
    let bad = |op: InkLabOperation| {
        let mut document = base.clone();
        document.operations.push(op);
        assert!(document.validate().is_err());
    };
    let seq = base.operations.len() as u32 + 1;
    bad(InkLabOperation::Restyle {
        seq,
        command_id: "r".into(),
        stroke_ids: vec!["stroke-a".into()],
        color: "red".into(),
        width: None,
    });
    bad(InkLabOperation::Restyle {
        seq,
        command_id: "r".into(),
        stroke_ids: vec!["stroke-a".into()],
        color: "#c62828".into(),
        width: Some(4.0),
    });
    bad(InkLabOperation::Restyle {
        seq,
        command_id: "r".into(),
        stroke_ids: vec!["stroke-a".into(), "stroke-a".into()],
        color: "#c62828".into(),
        width: None,
    });
    bad(InkLabOperation::Restyle {
        seq,
        command_id: "r".into(),
        stroke_ids: vec!["missing".into()],
        color: "#c62828".into(),
        width: None,
    });
    bad(InkLabOperation::Restyle {
        seq,
        command_id: "r".into(),
        stroke_ids: vec![],
        color: "#c62828".into(),
        width: None,
    });
}

#[test]
fn lan_protocol_version_is_v2() {
    assert_eq!(
        mathscape_domain::INK_LAN_PROTOCOL_VERSION,
        "mathscape-ink-lan-2"
    );
}

#[test]
fn paste_is_atomic_and_paper_follows_snapshot_head() {
    let mut doc: InkLabDocument = serde_json::from_str(TRACE).unwrap();
    doc.operations.truncate(2);
    let mut a = doc.project_visible_strokes().unwrap()[0].clone();
    let page = a.page_id.clone();
    a.id = "copy-a".into();
    let mut b = a.clone();
    b.id = "copy-b".into();
    doc.operations.push(InkLabOperation::Paste {
        seq: 3,
        command_id: "paste".into(),
        strokes: vec![a, b],
    });
    doc.operations.push(InkLabOperation::Paper {
        seq: 4,
        command_id: "dark".into(),
        dark: true,
        adapt: true,
    });
    let snapshot = InkSnapshotManifest::from_document(&doc, 3).unwrap();
    assert_eq!(snapshot.document.paper(), (false, true));
    snapshot
        .validate_selection(&page, &["copy-a".into(), "copy-b".into()])
        .unwrap();
    doc.operations.push(InkLabOperation::Undo {
        seq: 5,
        command_id: "undo".into(),
        target_command_id: "paste".into(),
    });
    assert_eq!(doc.paper(), (true, true));
    assert_eq!(doc.project_visible_strokes().unwrap().len(), 2);
    doc.operations.push(InkLabOperation::Redo {
        seq: 6,
        command_id: "redo".into(),
        target_command_id: "paste".into(),
    });
    assert_eq!(doc.project_visible_strokes().unwrap().len(), 4);
    if let InkLabOperation::Paste { strokes, .. } = &mut doc.operations[2] {
        strokes[1].id = "copy-a".into();
    }
    assert!(doc.validate().is_err());
}

#[test]
fn layout_and_infinite_pages_are_structural_and_historical() {
    let mut doc: InkLabDocument = serde_json::from_str(TRACE).unwrap();
    doc.operations.truncate(2);
    doc.operations.push(InkLabOperation::Layout {
        seq: 3,
        command_id: "style".into(),
        color: "#154438".into(),
        ruling: "dots".into(),
        spacing: 40,
        intensity: 22,
        grain: true,
        adapt: true,
    });
    doc.operations.push(InkLabOperation::Canvas {
        seq: 4,
        command_id: "expand".into(),
        page_id: "page-a".into(),
        infinite: true,
    });
    let snap = InkSnapshotManifest::from_document(&doc, 3).unwrap();
    assert!(!snap.document.infinite_page("page-a"));
    assert!(doc.infinite_page("page-a"));
    assert!(!doc.infinite_page("page-b"));
    assert_eq!(doc.paper(), (true, true));
    assert_eq!(
        doc.validate().unwrap().undo,
        snap.document.validate().unwrap().undo
    );
    if let InkLabOperation::Canvas { page_id, .. } = &mut doc.operations[3] {
        *page_id = "missing".into();
    }
    assert!(doc.validate().is_err());
    doc.operations.pop();
    if let InkLabOperation::Layout { spacing, .. } = &mut doc.operations[2] {
        *spacing = 0;
    }
    assert!(doc.validate().is_err());
}
