//! End-to-end tests of the read-only MCP slice on a fixture workspace built
//! through the real artifact pool (markdown + generated PDFs).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io;
use std::path::Path;

use lopdf::{
    Bookmark, Document, Object, ObjectId, Stream, content::Content, content::Operation, dictionary,
};
use mathscape_agent::{CommandOutput, CommandRunner};
use mathscape_artifact::{ArtifactMetadata, ArtifactPool};
use mathscape_domain::{
    ActorRef, CanonicalMarkdownKey, CommandRecordStatus, ConversionExitStatus,
    ConversionParameters, ConversionRun, EntityHeader, EntityKind, LifecycleStatus, MediaType,
    PageIndexBase, PageRange, RevisionId, RightsRecord, RightsStatus, SchemaVersion, Timestamp,
};
use mathscape_mcp::tools::{
    MAX_GREP_HITS, MAX_OUTLINE_ENTRIES, MAX_OUTLINE_ENTRIES_BYTES, MAX_OUTLINE_TITLE_CHARS,
    MAX_READ_BYTES, MAX_SCAN_BYTES, TOOL_NAMES,
};
use mathscape_mcp::{McpServer, McpWorkspace};
use mathscape_query::search::{SearchKind, SearchQuery, SearchRegistry, search};
use mathscape_store_sqlite::SqliteArtifactStore;
use serde_json::{Value, json};
use tempfile::TempDir;

const UNKNOWN_ID: &str =
    "mathscape:artifact/sha256/0000000000000000000000000000000000000000000000000000000000000000";

/// CommandRunner where nothing is installed (Marker missing).
struct NothingInstalled;

impl CommandRunner for NothingInstalled {
    fn run(&self, _program: &Path, _args: &[&str]) -> io::Result<CommandOutput> {
        Err(io::Error::from(io::ErrorKind::NotFound))
    }
    fn env_var(&self, _key: &str) -> Option<OsString> {
        None
    }
    fn is_file(&self, _path: &Path) -> bool {
        false
    }
}

struct Fixture {
    _dir: TempDir,
    server: McpServer,
    root: std::path::PathBuf,
    markdown: String,
    big_markdown: String,
    plain_text: String,
    pdf: String,
    scanned_pdf: String,
    outlined_pdf: String,
    markdown_body: String,
}

/// `pages[i]` = text lines of page i+1 (empty = no text layer).
fn pdf_bytes(pages: &[&[&str]]) -> Vec<u8> {
    let mut document = pdf_document(pages);
    finish_pdf(&mut document)
}

fn pdf_document(pages: &[&[&str]]) -> Document {
    let mut document = Document::with_version("1.5");
    let pages_id = document.new_object_id();
    let font_id = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });
    let resources_id = document.add_object(dictionary! {
        "Font" => dictionary! { "F1" => font_id },
    });
    let mut kids = Vec::new();
    for lines in pages {
        let mut operations = Vec::new();
        if !lines.is_empty() {
            operations.push(Operation::new("BT", vec![]));
            operations.push(Operation::new("Tf", vec!["F1".into(), 18.into()]));
            operations.push(Operation::new("Td", vec![72.into(), 700.into()]));
            for (index, line) in lines.iter().enumerate() {
                if index > 0 {
                    operations.push(Operation::new("Td", vec![0.into(), (-24).into()]));
                }
                operations.push(Operation::new("Tj", vec![Object::string_literal(*line)]));
            }
            operations.push(Operation::new("ET", vec![]));
        }
        let content = Content { operations };
        let content_id =
            document.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
        });
        kids.push(page_id.into());
    }
    let count = kids.len() as i64;
    document.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => count,
            "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        }),
    );
    let catalog_id = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    document.trailer.set("Root", catalog_id);
    document
}

/// Writes bookmarks into `/Outlines` before serializing. `save` alone does not.
fn finish_pdf(document: &mut Document) -> Vec<u8> {
    if let Some(outline_id) = document.build_outline() {
        document
            .catalog_mut()
            .expect("catalog")
            .set("Outlines", Object::Reference(outline_id));
    }
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    bytes
}

/// Three text pages and a nested embedded outline.
/// 第一章 → page index 0, 引理 → 1, Chapter 2 → 2.
fn save_pdf(document: &mut Document) -> Vec<u8> {
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    bytes
}

fn one_page_outline_document() -> (Document, ObjectId) {
    let document = pdf_document(&[&["Page"]]);
    let page_id = document.get_pages()[&1];
    (document, page_id)
}

fn fit_dest(page_id: ObjectId) -> Object {
    Object::Array(vec![page_id.into(), Object::Name(b"Fit".to_vec())])
}

fn attach_outline(document: &mut Document, first: ObjectId) {
    let outlines_id = document.add_object(dictionary! {
        "Type" => "Outlines",
        "First" => first,
        "Last" => first,
        "Count" => 1,
    });
    document
        .catalog_mut()
        .expect("catalog")
        .set("Outlines", Object::Reference(outlines_id));
}

/// `/Dest` has one element. `get_toc` indexes `[0]` and `[1]`.
fn short_dest_pdf() -> Vec<u8> {
    let (mut document, page_id) = one_page_outline_document();
    let item = document.add_object(dictionary! {
        "Title" => Object::string_literal("Short"),
        "Dest" => vec![page_id.into()],
    });
    attach_outline(&mut document, item);
    save_pdf(&mut document)
}

/// `/First` points at the item itself.
fn first_cycle_pdf() -> Vec<u8> {
    let (mut document, page_id) = one_page_outline_document();
    let item_id = document.new_object_id();
    document.set_object(
        item_id,
        dictionary! {
            "Title" => Object::string_literal("Loop"),
            "Dest" => fit_dest(page_id),
            "First" => item_id,
        },
    );
    attach_outline(&mut document, item_id);
    save_pdf(&mut document)
}

/// `/Next` links A → B → A.
fn next_cycle_pdf() -> Vec<u8> {
    let (mut document, page_id) = one_page_outline_document();
    let left = document.new_object_id();
    let right = document.new_object_id();
    document.set_object(
        left,
        dictionary! {
            "Title" => Object::string_literal("A"),
            "Dest" => fit_dest(page_id),
            "Next" => right,
        },
    );
    document.set_object(
        right,
        dictionary! {
            "Title" => Object::string_literal("B"),
            "Dest" => fit_dest(page_id),
            "Next" => left,
        },
    );
    attach_outline(&mut document, left);
    save_pdf(&mut document)
}

fn outlined_pdf_bytes() -> Vec<u8> {
    let mut document = pdf_document(&[&["Chapter page"], &["Section page"], &["Last page"]]);
    let pages = document.get_pages();
    let chapter = document.add_bookmark(
        Bookmark::new("第一章".into(), [0.0, 0.0, 0.0], 0, pages[&1]),
        None,
    );
    document.add_bookmark(
        Bookmark::new("引理".into(), [0.0, 0.0, 0.0], 0, pages[&2]),
        Some(chapter),
    );
    document.add_bookmark(
        Bookmark::new("Chapter 2".into(), [0.0, 0.0, 0.0], 0, pages[&3]),
        None,
    );
    finish_pdf(&mut document)
}

/// One page, top-level bookmarks with the given titles, all on page 1.
fn bookmarks_pdf_bytes(titles: &[String]) -> Vec<u8> {
    let mut document = pdf_document(&[&["Only page"]]);
    let page = document.get_pages()[&1];
    for title in titles {
        document.add_bookmark(Bookmark::new(title.clone(), [0.0, 0.0, 0.0], 0, page), None);
    }
    finish_pdf(&mut document)
}

fn import(
    pool: &mut ArtifactPool,
    bytes: Vec<u8>,
    media: &str,
    name: &str,
    pages: Option<u32>,
) -> String {
    let metadata = ArtifactMetadata::new(
        None,
        MediaType::parse(media).unwrap(),
        Some(name.to_owned()),
        pages,
        RightsRecord::new(RightsStatus::NotAssessed, vec![], None).unwrap(),
    );
    pool.import_bytes(&bytes, metadata, ActorRef::parse("test").unwrap())
        .unwrap()
        .stable_id()
        .to_string()
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("ws");
    let mut pool = ArtifactPool::create(&root).unwrap();
    let markdown_body = "# 引理 Lemma\n\nEvery bounded monotone sequence converges.\n".to_owned();
    let markdown = import(
        &mut pool,
        markdown_body.clone().into_bytes(),
        "text/markdown",
        "lemma-notes.md",
        None,
    );
    let big: String = "αβγ lemma line\n".repeat(4000);
    let big_markdown = import(
        &mut pool,
        big.into_bytes(),
        "text/markdown",
        "big-lemma.md",
        None,
    );
    let plain_text = import(
        &mut pool,
        b"plain".to_vec(),
        "text/plain",
        "plain.txt",
        None,
    );
    let pdf = import(
        &mut pool,
        pdf_bytes(&[
            &["First text run", "Second text run"],
            &[],
            &["Third page text"],
        ]),
        "application/pdf",
        "lemma-paper.pdf",
        Some(3),
    );
    let scanned_pdf = import(
        &mut pool,
        pdf_bytes(&[&[]]),
        "application/pdf",
        "scan.pdf",
        Some(1),
    );
    let outlined_pdf = import(
        &mut pool,
        outlined_pdf_bytes(),
        "application/pdf",
        "outlined-paper.pdf",
        Some(3),
    );
    drop(pool);
    let workspace = McpWorkspace::open(&root)
        .unwrap()
        .with_round(Some("placeholder".into()))
        .with_capability_runner(Box::new(NothingInstalled));
    Fixture {
        _dir: dir,
        server: McpServer::new(workspace),
        root,
        markdown,
        big_markdown,
        plain_text,
        pdf,
        scanned_pdf,
        outlined_pdf,
        markdown_body,
    }
}

fn request(server: &McpServer, id: i64, method: &str, params: Value) -> Value {
    server
        .handle_message(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
        .expect("requests get a response")
}

/// Returns `(structuredContent, isError)` and checks the text mirror.
fn call(server: &McpServer, name: &str, arguments: Value) -> (Value, bool) {
    let response = request(
        server,
        7,
        "tools/call",
        json!({ "name": name, "arguments": arguments }),
    );
    let result = &response["result"];
    assert!(
        response.get("error").is_none(),
        "unexpected JSON-RPC error: {response}"
    );
    let structured = result["structuredContent"].clone();
    let text: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text, structured, "text content mirrors structuredContent");
    (structured, result["isError"].as_bool().unwrap())
}

fn read(server: &McpServer, arguments: Value) -> Value {
    let (result, is_error) = call(server, "material.read", arguments);
    assert!(!is_error, "unexpected call error: {result}");
    result
}

fn read_error(server: &McpServer, arguments: Value) -> Value {
    let (result, is_error) = call(server, "material.read", arguments);
    assert!(is_error, "expected call error, got {result}");
    result["error"].clone()
}

fn grep(server: &McpServer, arguments: Value) -> Value {
    let (result, is_error) = call(server, "material.grep", arguments);
    assert!(!is_error, "unexpected call error: {result}");
    result
}

fn outline(server: &McpServer, arguments: Value) -> Value {
    let (result, is_error) = call(server, "pdf.outline", arguments);
    assert!(!is_error, "unexpected call error: {result}");
    result
}

fn grep_error(server: &McpServer, arguments: Value) -> Value {
    let (result, is_error) = call(server, "material.grep", arguments);
    assert!(is_error, "expected call error, got {result}");
    result["error"].clone()
}

fn outline_error(server: &McpServer, arguments: Value) -> Value {
    let (result, is_error) = call(server, "pdf.outline", arguments);
    assert!(is_error, "expected call error, got {result}");
    result["error"].clone()
}

fn artifact_count(root: &Path) -> usize {
    SqliteArtifactStore::open(&root.join("mathscape.sqlite3"))
        .unwrap()
        .read_catalog_snapshot()
        .unwrap()
        .artifacts()
        .len()
}

fn map_object_count(root: &Path) -> usize {
    let connection = rusqlite::Connection::open(root.join("mathscape.sqlite3")).unwrap();
    connection
        .query_row("SELECT COUNT(*) FROM map_objects", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap() as usize
}

fn seed_source_span(root: &Path, markdown: &str) -> String {
    let object_id = "mathscape:source-span/phase2-fixture";
    let revision = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let connection = rusqlite::Connection::open(root.join("mathscape.sqlite3")).unwrap();
    connection
        .execute(
            "INSERT INTO map_objects(object_id, object_shape, entity_kind, current_revision)
             VALUES (?1, 'entity', 'SourceSpan', ?2)",
            rusqlite::params![object_id, revision],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO map_object_revisions
             (object_id, revision_id, schema_version, lifecycle, created_at, created_by, generation_run, payload_json)
             VALUES (?1, ?2, 'mathscape-source-1', 'active', '2026-11-09T00:00:00Z', 'test', NULL, ?3)",
            rusqlite::params![
                object_id,
                revision,
                json!({
                    "payload_kind": "span",
                    "payload": { "markdown": { "artifact": markdown } }
                })
                .to_string()
            ],
        )
        .unwrap();
    object_id.to_owned()
}

#[test]
fn initialize_ping_and_notifications() {
    let f = fixture();
    let response = request(
        &f.server,
        1,
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "0" },
        }),
    );
    assert_eq!(response["id"], 1);
    assert_eq!(response["result"]["serverInfo"]["name"], "mathscape");
    assert_eq!(response["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(
        response["result"]["capabilities"]["tools"]["listChanged"],
        false
    );
    assert!(
        f.server
            .handle_message(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .is_none()
    );
    assert_eq!(
        request(&f.server, 2, "ping", Value::Null)["result"],
        json!({})
    );
    assert_eq!(
        request(&f.server, 3, "resources/list", Value::Null)["error"]["code"],
        -32601
    );
    assert_eq!(
        f.server.handle_line("{nope").unwrap()["error"]["code"],
        -32700
    );
    let unknown_tool = request(&f.server, 4, "tools/call", json!({ "name": "graph.path" }));
    assert_eq!(unknown_tool["error"]["code"], -32602);
    assert_eq!(f.server.workspace().round().as_deref(), Some("placeholder"));
}

#[test]
fn round_file_overrides_the_fixed_round_on_every_call() {
    let dir = tempfile::tempdir().unwrap();
    let f = fixture();
    let round_file = dir.path().join("current_round");
    let workspace = McpWorkspace::open(&f.root)
        .unwrap()
        .with_round(Some("startup".into()))
        .with_round_file(Some(round_file.clone()));
    // Missing or blank file: fall back to the startup value.
    assert_eq!(workspace.round().as_deref(), Some("startup"));
    std::fs::write(&round_file, "  \n").unwrap();
    assert_eq!(workspace.round().as_deref(), Some("startup"));
    std::fs::write(&round_file, "codex-1-1\n").unwrap();
    assert_eq!(workspace.round().as_deref(), Some("codex-1-1"));
    std::fs::write(&round_file, "codex-1-2").unwrap();
    assert_eq!(workspace.round().as_deref(), Some("codex-1-2"));
}

#[test]
fn tools_list_order_and_text_are_fixed() {
    let f = fixture();
    let first = request(&f.server, 1, "tools/list", json!({}));
    let tools = first["result"]["tools"].as_array().unwrap();
    let names: Vec<_> = tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, TOOL_NAMES);
    assert_eq!(
        names,
        [
            "workspace.search",
            "material.read",
            "material.grep",
            "pdf.outline",
            "graph.get",
            "graph.neighborhood",
            "ink.page_image",
            "pdf.page_image",
            "mathlib.search",
            "lean.check",
            "artifact.stage",
            "propose_changes",
            "get_change_set",
            "material.locate",
            "list_change_sets",
            "user.ask",
            "sage.docs",
            "sage.probe",
            "scene.propose",
            "scene.get",
            "inquiry.list",
            "curation.request",
            "ingest.propose",
            "sketch.propose",
            "sketch.get",
            "claim.upsert",
            "review.record_verdict"
        ]
    );
    for tool in tools {
        assert!(!tool["description"].as_str().unwrap().is_empty());
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert_eq!(tool["inputSchema"]["additionalProperties"], json!(false));
        if tool["name"] == "material.read" {
            assert_eq!(
                tool["annotations"],
                json!({
                    "readOnlyHint": false,
                    "destructiveHint": false,
                    "idempotentHint": true,
                    "openWorldHint": false,
                }),
                "material.read may run a bounded ensure and must say so"
            );
        } else if matches!(
            tool["name"].as_str(),
            Some("artifact.stage")
                | Some("propose_changes")
                | Some("user.ask")
                | Some("curation.request")
                | Some("ingest.propose")
                | Some("claim.upsert")
                | Some("review.record_verdict")
        ) {
            assert_eq!(
                tool["annotations"],
                json!({
                    "readOnlyHint": false,
                    "destructiveHint": false,
                    "idempotentHint": true,
                    "openWorldHint": false,
                }),
                "write-like tools are bounded staging/proposal exceptions"
            );
        } else if matches!(
            tool["name"].as_str(),
            Some("get_change_set") | Some("list_change_sets")
        ) {
            assert_eq!(
                tool["annotations"],
                json!({
                    "readOnlyHint": true,
                    "destructiveHint": false,
                    "idempotentHint": true,
                    "openWorldHint": false,
                })
            );
        } else {
            assert_eq!(
                tool["annotations"],
                json!({
                    "readOnlyHint": true,
                    "destructiveHint": false,
                    "openWorldHint": false,
                }),
                "{} must stay read-only for Codex approval",
                tool["name"]
            );
        }
    }
    assert_eq!(tools[0]["inputSchema"]["required"], json!(["query"]));
    assert_eq!(
        tools[1]["inputSchema"]["required"],
        json!(["artifact_id", "locator"])
    );
    assert_eq!(tools[2]["name"], "material.grep");
    assert_eq!(tools[2]["inputSchema"]["required"], json!(["pattern"]));
    let grep_description = tools[2]["description"].as_str().unwrap();
    assert!(grep_description.contains("case-sensitive"));
    assert!(grep_description.contains("material.read"));
    assert!(grep_description.contains("shelf_paths"));
    assert_eq!(tools[3]["name"], "pdf.outline");
    assert_eq!(tools[3]["inputSchema"]["required"], json!(["artifact_id"]));
    let outline_description = tools[3]["description"].as_str().unwrap();
    assert!(
        outline_description.contains("0-based"),
        "{outline_description}"
    );
    assert!(
        outline_description.contains("1-based"),
        "{outline_description}"
    );
    assert_eq!(tools[4]["inputSchema"]["required"], json!(["node_id"]));
    assert!(tools[5]["inputSchema"].get("required").is_none());
    for tool in &tools[4..6] {
        let description = tool["description"].as_str().unwrap();
        assert!(description.contains("content_ref"), "{description}");
        assert!(description.contains("material.read"), "{description}");
        assert!(!description.contains("not callable"), "{description}");
    }
    // Phase1d-b: the 7th tool is appended; the first six are unchanged.
    assert_eq!(tools[6]["name"], "ink.page_image");
    assert_eq!(tools[6]["inputSchema"]["required"], json!(["node_id"]));
    assert_eq!(
        tools[6]["inputSchema"]["properties"]["format"]["enum"],
        json!(["png"])
    );
    assert_eq!(
        tools[6]["inputSchema"]["properties"]["crop"]["enum"],
        json!(["page", "strokes", "selection"])
    );
    // The 8th tool is appended after ink.page_image; earlier names keep their order.
    assert_eq!(tools[7]["name"], "pdf.page_image");
    assert_eq!(
        tools[7]["inputSchema"]["required"],
        json!(["artifact_id", "page"])
    );
    assert_eq!(
        tools[7]["inputSchema"]["properties"]["format"]["enum"],
        json!(["png"])
    );
    let page_image_description = tools[7]["description"].as_str().unwrap();
    assert!(
        page_image_description.contains("1-based"),
        "{page_image_description}"
    );
    assert_eq!(tools[8]["name"], "mathlib.search");
    assert_eq!(
        tools[8]["inputSchema"]["required"],
        json!(["profile_id", "query"])
    );
    assert!(tools[8]["description"].as_str().unwrap().contains("Loogle"));
    assert_eq!(tools[9]["name"], "lean.check");
    assert_eq!(
        tools[9]["inputSchema"]["required"],
        json!(["profile_id", "source_text"])
    );
    assert!(
        tools[9]["description"]
            .as_str()
            .unwrap()
            .contains("receipt")
    );
    assert_eq!(tools[10]["name"], "artifact.stage");
    assert_eq!(
        tools[10]["annotations"],
        json!({
            "readOnlyHint": false,
            "destructiveHint": false,
            "idempotentHint": true,
            "openWorldHint": false,
        })
    );
    assert_eq!(
        tools[10]["inputSchema"]["required"],
        json!(["request_id", "media_type", "name", "content"])
    );
    assert_eq!(tools[11]["name"], "propose_changes");
    assert_eq!(
        tools[11]["inputSchema"]["required"],
        json!(["request_id", "rationale"])
    );
    assert_eq!(tools[11]["annotations"]["readOnlyHint"], false);
    assert_eq!(tools[12]["name"], "get_change_set");
    assert_eq!(
        tools[12]["inputSchema"]["required"],
        json!(["change_set_id"])
    );
    assert_eq!(tools[12]["annotations"]["readOnlyHint"], true);
    let second = request(&f.server, 2, "tools/list", json!({}));
    assert_eq!(
        first["result"], second["result"],
        "tools/list is byte-stable"
    );
}

#[test]
fn lean_tools_are_read_only_and_report_missing_managed_profiles() {
    let f = fixture();
    for (name, arguments) in [
        (
            "mathlib.search",
            json!({ "profile_id": "missing-profile", "query": "add_comm" }),
        ),
        (
            "lean.check",
            json!({
                "profile_id": "missing-profile",
                "source_text": "import Mathlib\nexample : True := by trivial"
            }),
        ),
    ] {
        let (result, is_error) = call(&f.server, name, arguments);
        assert!(!is_error, "{name} capability absence is a business result");
        assert_eq!(result["status"], "capability_unavailable");
        assert_eq!(result["profile_id"], "missing-profile");
        assert!(result["diagnostics"].is_array());
    }
    let (result, is_error) = call(
        &f.server,
        "mathlib.search",
        json!({ "profile_id": "missing-profile", "query": "add_comm", "extra": true }),
    );
    assert!(is_error);
    assert_eq!(result["error"]["code"], "invalid_arg");
}

#[test]
fn artifact_stage_requires_round_and_does_not_become_a_workspace_artifact() {
    let f = fixture();
    let (result, is_error) = call(
        &f.server,
        "artifact.stage",
        json!({
            "request_id": "stage-1",
            "media_type": "text/markdown",
            "name": "proof.md",
            "content": "# Proof\n\nThis is a staged draft."
        }),
    );
    assert!(!is_error);
    assert_eq!(result["status"], "ok");
    assert_eq!(result["stage"]["status"], "staged");
    let staged_id = result["stage"]["staged_artifact_id"].as_str().unwrap();
    assert!(staged_id.starts_with("mathscape:staged-artifact/"));
    assert_eq!(artifact_count(&f.root), 6);

    let (retry, is_error) = call(
        &f.server,
        "artifact.stage",
        json!({
            "request_id": "stage-1",
            "media_type": "text/markdown",
            "name": "proof.md",
            "content": "# Proof\n\nThis is a staged draft."
        }),
    );
    assert!(!is_error);
    assert_eq!(retry["stage"]["staged_artifact_id"], staged_id);

    let (conflict, is_error) = call(
        &f.server,
        "artifact.stage",
        json!({
            "request_id": "stage-1",
            "media_type": "text/markdown",
            "name": "proof.md",
            "content": "changed"
        }),
    );
    assert!(is_error);
    assert_eq!(conflict["error"]["code"], "invalid_arg");
    assert_eq!(
        conflict["error"]["details"]["reason"],
        "idempotency_conflict"
    );
}

#[test]
fn artifact_stage_requires_round_and_blocks_unverified_validation_refs() {
    let f = fixture();
    let no_round = McpServer::new(McpWorkspace::open(&f.root).unwrap());
    let (result, is_error) = call(
        &no_round,
        "artifact.stage",
        json!({
            "request_id": "without-round",
            "media_type": "text/plain",
            "name": "draft.txt",
            "content": "draft"
        }),
    );
    assert!(is_error);
    assert_eq!(result["error"]["code"], "forbidden");
    assert_eq!(result["error"]["details"]["reason"], "round_not_bound");

    let (result, is_error) = call(
        &f.server,
        "artifact.stage",
        json!({
            "request_id": "unsupported-validator",
            "media_type": "text/markdown",
            "name": "proof.md",
            "content": "# Draft",
            "validation_refs": [{
                "validator": "unknown.validator",
                "receipt_id": "receipt-1"
            }]
        }),
    );
    assert!(!is_error);
    assert_eq!(result["status"], "ok");
    assert_eq!(result["stage"]["status"], "blocked");
    assert_eq!(result["stage"]["validation"][0]["state"], "not_run");
    assert_eq!(
        result["stage"]["validation"][0]["diagnostics"][0]["code"],
        "validator_not_available"
    );

    let (result, is_error) = call(
        &f.server,
        "artifact.stage",
        json!({
            "request_id": "lean-validator-on-markdown",
            "media_type": "text/markdown",
            "name": "proof.md",
            "content": "# Draft",
            "validation_refs": [{
                "validator": "lean.check",
                "receipt_id": "receipt-1",
                "profile_id": "profile-1"
            }]
        }),
    );
    assert!(!is_error);
    assert_eq!(result["stage"]["status"], "blocked");
    assert_eq!(
        result["stage"]["validation"][0]["diagnostics"][0]["code"],
        "validator_media_type_mismatch"
    );
}

#[test]
fn phase2_source_proposals_stage_and_read_back_without_changing_the_map() {
    let f = fixture();
    let span = seed_source_span(&f.root, &f.markdown);
    let initial_objects = map_object_count(&f.root);
    let proposal = json!({
        "request_id": "proposal-one",
        "rationale": "登记一个来源定理单元",
        "proposed_objects": [{
            "local_ref": "u1",
            "kind": "source_unit",
            "op": "create",
            "payload": {
                "kind": "statement",
                "display_title": "测试定理",
                "parent": null,
                "source_spans": [span],
                "completeness": "complete"
            }
        }]
    });
    let (staged, is_error) = call(&f.server, "propose_changes", proposal.clone());
    assert!(!is_error, "unexpected proposal error: {staged}");
    assert_eq!(staged["status"], "staged", "{staged}");
    assert!(
        staged["change_set_id"]
            .as_str()
            .unwrap()
            .starts_with("mathscape:change-set/")
    );
    assert_eq!(staged["version"], 1);
    let staged_id = staged["staged_ids"]["u1"].as_str().unwrap();
    assert!(staged_id.starts_with("mathscape:source-unit/"));
    assert_eq!(map_object_count(&f.root), initial_objects);
    assert_eq!(artifact_count(&f.root), 6);

    let (read_back, is_error) = call(
        &f.server,
        "get_change_set",
        json!({ "change_set_id": staged["change_set_id"] }),
    );
    assert!(!is_error);
    assert_eq!(read_back["status"], "ok");
    assert_eq!(read_back["state"], "staged");
    assert_eq!(read_back["staged_ids"]["u1"], staged_id);
    assert_eq!(read_back["proposal"]["request_id"], "proposal-one");

    let (retry, is_error) = call(&f.server, "propose_changes", proposal);
    assert!(!is_error);
    assert_eq!(retry, staged);

    let (blocked, is_error) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "proposal-blocked",
            "rationale": "尝试写入尚未支持的节点种类",
            "proposed_objects": [{
                "local_ref": "entity",
                "kind": "transport_edge",
                "op": "create",
                "payload": {}
            }]
        }),
    );
    assert!(!is_error);
    assert_eq!(blocked["status"], "blocked");
    assert_eq!(blocked["diagnostics"][0]["code"], "kind_not_supported");
    let (blocked_read, is_error) = call(
        &f.server,
        "get_change_set",
        json!({ "change_set_id": blocked["change_set_id"] }),
    );
    assert!(!is_error);
    assert_eq!(blocked_read["state"], "blocked");
    assert_eq!(blocked_read["diagnostics"][0]["code"], "kind_not_supported");
    assert_eq!(map_object_count(&f.root), initial_objects);
}

/// Seeds two accepted source units and one `applies_method` relation between
/// them; returns (unit a, unit a revision, relation, relation revision).
fn seed_source_relation(root: &Path, span: &str) -> (String, String, String, String) {
    let connection = rusqlite::Connection::open(root.join("mathscape.sqlite3")).unwrap();
    let insert = |id: &str, shape: &str, kind: &str, revision: &str, payload: Value| {
        connection
            .execute(
                "INSERT INTO map_objects(object_id, object_shape, entity_kind, current_revision)
                 VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![id, shape, kind, revision],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO map_object_revisions
                 (object_id, revision_id, schema_version, lifecycle, created_at, created_by, generation_run, payload_json)
                 VALUES (?1, ?2, 'mathscape-source-1', 'active', '2026-11-09T00:00:00Z', 'test', NULL, ?3)",
                rusqlite::params![id, revision, payload.to_string()],
            )
            .unwrap();
    };
    let trust = json!({
        "provenance": "exact", "parse": "reviewed", "segmentation": "checked",
        "typing": "unchecked", "proof": "none", "alignment": "unmatched",
        "curation": "accepted", "confidence": 0.95, "evidence": [], "reviewers": ["test"]
    });
    let unit = |title: &str| {
        json!({
            "payload_kind": "semantic_unit",
            "payload": {
                "edition_binding": {"status": "unresolved"},
                "kind": "statement", "display_title": title, "source_title": null,
                "source_labels": [], "parent_unit": null, "source_spans": [span],
                "dialect_binding": {"status": "uncontextualized"},
                "resulting_dialect_scope": null, "surface_content_artifact": null,
                "local_references": [], "completeness": "complete",
                "facts_pending": false, "trust": trust
            }
        })
    };
    let (a, b) = (
        "mathscape:source-unit/retire-a",
        "mathscape:source-unit/retire-b",
    );
    let relation = "mathscape:source-relation/retire-ab";
    let revision = |n: u8| format!("sha256:{}", n.to_string().repeat(64));
    insert(
        a,
        "entity",
        "SourceSemanticUnit",
        &revision(1),
        unit("习题 8"),
    );
    insert(
        b,
        "entity",
        "SourceSemanticUnit",
        &revision(2),
        unit("定理 4"),
    );
    insert(
        relation,
        "relation",
        "SourceUnitRelation",
        &revision(3),
        json!({ "payload_kind": "unit_relation", "payload": { "relation": "applies_method", "trust": trust } }),
    );
    for (role, ordinal_key, ordinal, entity) in [
        ("source", -1, None, a),
        ("target", -1, None, b),
        ("evidence", 0, Some(0), span),
    ] {
        connection
            .execute(
                "INSERT INTO map_relation_endpoints
                 (relation_id, revision_id, role, ordinal_key, ordinal, entity_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![relation, revision(3), role, ordinal_key, ordinal, entity],
            )
            .unwrap();
    }
    (a.to_owned(), revision(1), relation.to_owned(), revision(3))
}

#[test]
fn source_relation_retire_stages_from_either_array_and_stays_relation_only() {
    let f = fixture();
    let span = seed_source_span(&f.root, &f.markdown);
    let (unit, unit_revision, relation, relation_revision) = seed_source_relation(&f.root, &span);
    let initial_objects = map_object_count(&f.root);
    let retire = |kind: &str, target: &str, revision: &str| {
        json!({ "local_ref": "r", "kind": kind, "op": "retire",
                "target_id": target, "expected_revision": revision })
    };
    let propose = |request_id: &str, objects: Vec<Value>, relations: Vec<Value>| {
        let (result, is_error) = call(
            &f.server,
            "propose_changes",
            json!({ "request_id": request_id, "rationale": "退役连错的书内关系",
                    "proposed_objects": objects, "proposed_relations": relations }),
        );
        assert!(!is_error, "{result}");
        result
    };

    let staged = propose(
        "retire-in-relations",
        vec![],
        vec![retire("source_relation", &relation, &relation_revision)],
    );
    assert_eq!(staged["status"], "staged", "{staged}");
    assert_eq!(
        staged["compiled_operations"][0]["operation"],
        "retire_object"
    );
    assert_eq!(staged["compiled_operations"][0]["object_id"], relation);

    // The same retire written in proposed_objects is stored in proposed_relations.
    let moved = propose(
        "retire-in-objects",
        vec![retire("source_relation", &relation, &relation_revision)],
        vec![],
    );
    assert_eq!(moved["status"], "staged", "{moved}");
    let (read_back, _) = call(
        &f.server,
        "get_change_set",
        json!({ "change_set_id": moved["change_set_id"] }),
    );
    assert_eq!(read_back["proposal"]["proposed_objects"], json!([]));
    assert_eq!(
        read_back["proposal"]["proposed_relations"][0]["op"],
        "retire"
    );
    assert_eq!(
        read_back["proposal"]["proposed_relations"][0]["target_id"],
        relation
    );

    let blocked = |result: Value, code: &str| {
        assert_eq!(result["status"], "blocked", "{result}");
        assert!(
            diagnostic_codes(&result).contains(&code.to_owned()),
            "{result}"
        );
    };
    // Create / edit of a relation in proposed_objects names the right array.
    let misplaced = propose(
        "create-in-objects",
        vec![json!({ "local_ref": "r", "kind": "source_relation", "op": "create", "payload": {} })],
        vec![],
    );
    assert!(
        misplaced["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("proposed_relations")
    );
    blocked(misplaced, "wrong_slot");
    // Source units stay a Desktop retire, also when disguised as a relation.
    blocked(
        propose(
            "retire-unit",
            vec![retire("source_unit", &unit, &unit_revision)],
            vec![],
        ),
        "operation_not_supported",
    );
    blocked(
        propose(
            "retire-unit-as-relation",
            vec![],
            vec![retire("source_relation", &unit, &unit_revision)],
        ),
        "invalid_reference_kind",
    );
    blocked(
        propose(
            "retire-with-body",
            vec![],
            vec![
                json!({ "local_ref": "r", "kind": "source_relation", "op": "retire",
                         "target_id": relation, "expected_revision": relation_revision,
                         "relation": "cites" }),
            ],
        ),
        "invalid_arg",
    );
    let stale = propose(
        "retire-stale",
        vec![],
        vec![retire("source_relation", &relation, &unit_revision)],
    );
    assert_eq!(stale["status"], "blocked", "{stale}");
    assert_eq!(map_object_count(&f.root), initial_objects);
}

/// Regression: sandbox change set a8cdc8 anchored its section unit on a body
/// sentence because the heading lived in another snapshot.
#[test]
fn section_unit_anchored_on_body_text_gets_review_item() {
    let f = fixture();
    let body = "# 引理 Lemma\n\nEvery bounded monotone sequence converges.\n";
    let heading_end = "# 引理 Lemma".len() as u64;
    let sentence = "Every bounded monotone sequence converges.";
    let sentence_start = body.find(sentence).unwrap() as u64;
    let propose = |request_id: &str, start: u64, end: u64, quote: &str| {
        call(
            &f.server,
            "propose_changes",
            json!({
                "request_id": request_id,
                "rationale": "【来源锚定】章节锚点",
                "proposed_objects": [
                    {"local_ref": "s1", "kind": "source_span", "op": "create", "payload": {
                        "artifact_id": f.markdown.clone(),
                        "md_byte_range": {"start": start, "end": end},
                        "granularity": "inline",
                        "quote": quote
                    }},
                    {"local_ref": "u1", "kind": "source_unit", "op": "create", "payload": {
                        "kind": "section", "display_title": "引理", "parent": null,
                        "source_spans": ["$new:s1"], "completeness": "complete"
                    }}
                ]
            }),
        )
    };
    let codes = |result: &Value| -> Vec<String> {
        result["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["code"] == "section_anchor_not_heading")
            .map(|d| {
                format!(
                    "{}:{}",
                    d["level"].as_str().unwrap(),
                    d["local_ref"].as_str().unwrap()
                )
            })
            .collect()
    };
    let (heading, is_error) = propose("section-heading", 0, heading_end, "# 引理 Lemma");
    assert!(!is_error, "{heading}");
    assert_eq!(heading["status"], "staged", "{heading}");
    assert!(codes(&heading).is_empty(), "{heading}");

    let (sentence_anchor, is_error) = propose(
        "section-sentence",
        sentence_start,
        sentence_start + sentence.len() as u64,
        sentence,
    );
    assert!(!is_error, "{sentence_anchor}");
    assert_eq!(sentence_anchor["status"], "staged", "{sentence_anchor}");
    assert_eq!(codes(&sentence_anchor), vec!["info:u1".to_owned()]);
}

#[test]
fn phase2_source_span_proposals_validate_ranges_and_use_content_identity() {
    let f = fixture();
    let end = "# 引理 Lemma".len() as u64;
    let proposal = json!({
        "request_id": "span-proposal",
        "rationale": "以精确 Markdown 范围登记定理",
        "proposed_objects": [
            {"local_ref": "s1", "kind": "source_span", "op": "create", "payload": {
                "artifact_id": f.markdown.clone(),
                "md_byte_range": {"start": 0, "end": end},
                "granularity": "block",
                "quote": "# 引理 Lemma"
            }},
            {"local_ref": "u1", "kind": "source_unit", "op": "create", "payload": {
                "kind": "statement", "display_title": "引理", "parent": null,
                "source_spans": ["$new:s1"], "completeness": "complete"
            }}
        ]
    });
    let (result, is_error) = call(&f.server, "propose_changes", proposal);
    assert!(!is_error, "{result}");
    assert_eq!(result["status"], "staged", "{result}");
    assert!(
        result["staged_ids"]["s1"]
            .as_str()
            .unwrap()
            .starts_with("mathscape:source-span/")
    );
    assert!(
        result["staged_ids"]["u1"]
            .as_str()
            .unwrap()
            .starts_with("mathscape:source-unit/")
    );

    let (blocked, is_error) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "span-bad-quote",
            "rationale": "错误范围",
            "proposed_objects": [{"local_ref": "s1", "kind": "source_span", "op": "create", "payload": {
                "artifact_id": f.markdown, "md_byte_range": {"start": 0, "end": end},
                "granularity": "inline", "quote": "不是这个范围"
            }}]
        }),
    );
    assert!(!is_error);
    assert_eq!(blocked["status"], "blocked");
    assert_eq!(blocked["diagnostics"][0]["code"], "quote_mismatch");
}

#[test]
fn investigation_graph_reads_staged_nodes_without_changing_accepted_map() {
    let f = fixture();
    let server = McpServer::new(
        McpWorkspace::open(&f.root)
            .unwrap()
            .with_round(Some("round-1".into()))
            .with_investigation(Some("sandbox:session:thread".into())),
    );
    let (result, is_error) = call(
        &server,
        "propose_changes",
        json!({
            "request_id": "graph-staged",
            "rationale": "显示未审批来源单元",
            "proposed_objects": [{"local_ref": "u1", "kind": "source_unit", "op": "create", "payload": {
                "kind": "statement", "display_title": "暂存定理", "parent": null,
                "source_spans": [seed_source_span(&f.root, &f.markdown)], "completeness": "complete"
            }}]
        }),
    );
    assert!(!is_error);
    assert_eq!(result["status"], "staged");
    let staged_id = result["staged_ids"]["u1"].as_str().unwrap();
    let (node, is_error) = call(
        &server,
        "graph.get",
        json!({"node_id": staged_id, "scope": "investigation"}),
    );
    assert!(!is_error);
    assert_eq!(node["status"], "ok");
    assert_eq!(node["node"]["staged"], true);
    assert_eq!(node["node"]["change_set_id"], result["change_set_id"]);
}

#[test]
fn proposals_can_depend_on_another_staged_change_set_in_one_investigation() {
    let f = fixture();
    let span = seed_source_span(&f.root, &f.markdown);
    let server = McpServer::new(
        McpWorkspace::open(&f.root)
            .unwrap()
            .with_round(Some("round-a".into()))
            .with_investigation(Some("investigation-deps".into())),
    );
    let (first, is_error) = call(
        &server,
        "propose_changes",
        json!({
            "request_id": "dep-a",
            "rationale": "先登记父单元",
            "proposed_objects": [{"local_ref": "a", "kind": "source_unit", "op": "create", "payload": {
                "kind": "section", "display_title": "父", "parent": null,
                "source_spans": [span.clone()], "completeness": "complete"
            }}]
        }),
    );
    assert!(!is_error);
    assert_eq!(first["status"], "staged", "{first}");
    let parent = first["staged_ids"]["a"].as_str().unwrap().to_owned();
    let (second, is_error) = call(
        &server,
        "propose_changes",
        json!({
            "request_id": "dep-b",
            "rationale": "再登记子单元",
            "proposed_objects": [{"local_ref": "b", "kind": "source_unit", "op": "create", "payload": {
                "kind": "statement", "display_title": "子", "parent": parent,
                "source_spans": [span], "completeness": "complete"
            }}]
        }),
    );
    assert!(!is_error);
    assert_eq!(second["status"], "staged", "{second}");
    assert_eq!(
        second["dependencies"][0]["change_set_id"],
        first["change_set_id"]
    );
}

#[test]
fn search_matches_a_direct_search_registry_call() {
    let f = fixture();
    let corpus = SqliteArtifactStore::open(&f.root.join("mathscape.sqlite3"))
        .unwrap()
        .read_search_corpus(Default::default())
        .unwrap();
    for (arguments, query) in [
        (
            json!({ "query": "lemma" }),
            SearchQuery {
                text: "lemma".into(),
                include_trashed: false,
                kinds: vec![],
                limit_per_group: None,
                include_shelf: false,
                inquiry_id: None,
            },
        ),
        (
            json!({ "query": "lemma", "kinds": ["material"], "limit_per_group": 2, "include_trashed": true }),
            SearchQuery {
                text: "lemma".into(),
                include_trashed: true,
                kinds: vec![SearchKind::Material],
                limit_per_group: Some(2),
                include_shelf: false,
                inquiry_id: None,
            },
        ),
    ] {
        let (mut result, is_error) = call(&f.server, "workspace.search", arguments);
        assert!(!is_error);
        assert_eq!(result["status"], "ok");
        assert_eq!(result["scope"], "accepted");
        assert!(result.get("diagnostics").is_none());
        assert!(
            result.get("revision").is_none(),
            "revision is omitted, never faked"
        );
        let object = result.as_object_mut().unwrap();
        object.remove("status");
        object.remove("scope");
        let direct =
            serde_json::to_value(search(&SearchRegistry::with_defaults(), &corpus, &query))
                .unwrap();
        assert_eq!(result, direct);
        assert!(direct["total"].as_u64().unwrap() >= 1);
    }
}

#[test]
fn search_scope_investigation_and_bad_args() {
    let f = fixture();
    let (result, is_error) = call(
        &f.server,
        "workspace.search",
        json!({ "query": "lemma", "scope": "investigation" }),
    );
    assert!(!is_error);
    assert_eq!(result["status"], "ok");
    assert_eq!(result["scope"], "accepted");
    assert_eq!(result["diagnostics"][0]["code"], "scope_not_supported");

    for bad in [
        json!({}),
        json!({ "query": 3 }),
        json!({ "query": "x", "kinds": ["nope"] }),
        json!({ "query": "x", "extra": 1 }),
        json!("x"),
    ] {
        let (result, is_error) = call(&f.server, "workspace.search", bad);
        assert!(is_error);
        assert_eq!(result["error"]["code"], "invalid_arg");
    }
}

#[test]
fn read_markdown_range_echoes_actual_locator() {
    let f = fixture();
    let body = f.markdown_body.as_bytes();
    let result = read(
        &f.server,
        json!({ "artifact_id": f.markdown, "locator": { "md_byte_range": { "start": 0, "end": 8 } } }),
    );
    assert_eq!(result["status"], "ok");
    assert_eq!(result["content_type"], "markdown");
    assert_eq!(result["truncated"], false);
    assert_eq!(result["text"], "# 引理");
    assert_eq!(
        result["locator"],
        json!({ "md_byte_range": { "start": 0, "end": 8 } })
    );
    assert_eq!(result["total_bytes"], body.len());
    assert!(result["revision"].as_str().unwrap().starts_with("sha256:"));

    // Start inside "引" (bytes 2..5) and end inside "理" (5..8): widened to boundaries.
    let result = read(
        &f.server,
        json!({ "artifact_id": f.markdown, "locator": { "md_byte_range": { "start": 3, "end": 6 } } }),
    );
    assert_eq!(result["text"], "引理");
    assert_eq!(
        result["locator"],
        json!({ "md_byte_range": { "start": 2, "end": 8 } })
    );

    // expand is in bytes; end beyond EOF is clamped and reported.
    let result = read(
        &f.server,
        json!({
            "artifact_id": f.markdown,
            "locator": { "md_byte_range": { "start": 8, "end": 9999 } },
            "expand": { "before": 6, "after": 10 },
        }),
    );
    assert_eq!(result["status"], "ok");
    assert_eq!(
        result["locator"],
        json!({ "md_byte_range": { "start": 2, "end": body.len() } })
    );
    assert_eq!(result["text"], &f.markdown_body[2..]);
    assert_eq!(result["diagnostics"][0]["code"], "range_clamped");
}

#[test]
fn read_markdown_oversize_is_truncated_at_32kib() {
    let f = fixture();
    let result = read(
        &f.server,
        json!({ "artifact_id": f.big_markdown, "locator": { "md_byte_range": { "start": 1, "end": 50000 } } }),
    );
    assert_eq!(result["status"], "truncated");
    assert_eq!(result["truncated"], true);
    let text = result["text"].as_str().unwrap();
    assert!(text.len() <= MAX_READ_BYTES && text.len() > MAX_READ_BYTES - 4);
    let start = result["locator"]["md_byte_range"]["start"]
        .as_u64()
        .unwrap();
    let end = result["locator"]["md_byte_range"]["end"].as_u64().unwrap();
    assert_eq!(start, 0, "start snapped back to the 'α' boundary");
    assert_eq!((end - start) as usize, text.len());
    assert!(text.starts_with("αβγ lemma"));
}

#[test]
fn read_not_found_and_invalid_args() {
    let f = fixture();
    let result = read(
        &f.server,
        json!({ "artifact_id": UNKNOWN_ID, "locator": { "md_byte_range": { "start": 0, "end": 1 } } }),
    );
    assert_eq!(result["status"], "not_found");
    assert_eq!(result["artifact_id"], UNKNOWN_ID);
    assert!(result.get("text").is_none());

    let invalid = [
        json!({ "artifact_id": "not-an-id", "locator": { "md_byte_range": { "start": 0, "end": 1 } } }),
        json!({ "artifact_id": f.markdown }),
        json!({ "artifact_id": f.markdown, "locator": {} }),
        json!({ "artifact_id": f.markdown, "locator": { "md_byte_range": { "start": 0, "end": 1 }, "pdf_pages": { "from": 1, "to": 1 } } }),
        json!({ "artifact_id": f.markdown, "locator": { "md_byte_range": { "start": 5, "end": 1 } } }),
        json!({ "artifact_id": f.markdown, "locator": { "md_byte_range": { "start": 9999, "end": 10000 } } }),
        json!({ "artifact_id": f.markdown, "locator": { "md_byte_range": { "start": -1, "end": 1 } } }),
        json!({ "artifact_id": f.markdown, "locator": { "pdf_pages": { "from": 1, "to": 1 } } }),
        json!({ "artifact_id": f.pdf, "locator": { "md_byte_range": { "start": 0, "end": 1 } } }),
        json!({ "artifact_id": f.pdf, "locator": { "pdf_pages": { "from": 0, "to": 1 } } }),
        json!({ "artifact_id": f.pdf, "locator": { "pdf_pages": { "from": 4, "to": 5 } } }),
        json!({ "artifact_id": f.plain_text, "locator": { "md_byte_range": { "start": 0, "end": 1 } } }),
        json!({ "artifact_id": f.markdown, "locator": { "md_byte_range": { "start": 0, "end": 1 } }, "bogus": true }),
    ];
    for arguments in invalid {
        let error = read_error(&f.server, arguments.clone());
        assert_eq!(error["code"], "invalid_arg", "for {arguments}: {error}");
        assert!(!error["message"].as_str().unwrap().is_empty());
    }
}

#[test]
fn read_pdf_text_layer_pages_never_serve_the_text_layer() {
    // Careful reads only serve canonical Marker markdown. Marker is missing
    // here and no snapshot exists, so even pages with a text layer are
    // capability_unavailable instead of returning raw extract.
    let f = fixture();
    let result = read(
        &f.server,
        json!({ "artifact_id": f.pdf, "locator": { "pdf_pages": { "from": 1, "to": 9 } } }),
    );
    assert_eq!(result["status"], "capability_unavailable", "{result}");
    assert_eq!(result["content_type"], "markdown");
    assert!(result.get("text").is_none(), "{result}");
    assert_eq!(result["total_pages"], 3);
    assert_eq!(
        result["locator"],
        json!({ "pdf_pages": { "from": 1, "to": 3 } })
    );
    assert!(result.get("page_spans").is_none(), "{result}");
    let codes: Vec<_> = result["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        [
            "range_clamped",
            "pdf_text_layer_not_served",
            "canonical_ensure_capability_unavailable",
        ]
    );
    let not_served = &result["diagnostics"][1];
    assert_eq!(not_served["pages_with_text"], json!([1, 3]));
    assert_eq!(not_served["probed_pages"], json!({ "from": 1, "to": 3 }));
    assert!(
        !result.to_string().contains("First text run"),
        "text layer leaked into a careful read: {result}"
    );
    assert_eq!(
        result["details"]["ensure"]["status"],
        "capability_unavailable"
    );

    let single = read(
        &f.server,
        json!({ "artifact_id": f.pdf, "locator": { "pdf_pages": { "from": 3, "to": 3 } }, "expand": { "before": 1 } }),
    );
    assert_eq!(single["status"], "capability_unavailable");
    assert!(single.get("text").is_none(), "{single}");
    assert_eq!(
        single["locator"],
        json!({ "pdf_pages": { "from": 3, "to": 3 } })
    );
    assert_eq!(single["diagnostics"][0]["code"], "expand_not_applicable");
    assert_eq!(
        single["diagnostics"][1]["code"],
        "pdf_text_layer_not_served"
    );
}

#[test]
fn read_pdf_without_text_layer_reports_marker_capability() {
    let f = fixture();
    let result = read(
        &f.server,
        json!({ "artifact_id": f.scanned_pdf, "locator": { "pdf_pages": { "from": 1, "to": 1 } } }),
    );
    assert_eq!(result["status"], "capability_unavailable");
    assert!(result.get("text").is_none());
    assert_eq!(result["details"]["capability"], "marker");
    assert_eq!(result["details"]["state"], "missing");
    assert_eq!(
        result["details"]["install_hint"],
        "scripts/install/marker.sh"
    );
    assert_eq!(result["diagnostics"][0]["code"], "pdf_no_text_layer");
    // Page 2 of the mixed PDF alone has no text either.
    let result = read(
        &f.server,
        json!({ "artifact_id": f.pdf, "locator": { "pdf_pages": { "from": 2, "to": 2 } } }),
    );
    assert_eq!(result["status"], "capability_unavailable");
}

#[test]
fn serve_speaks_newline_delimited_json_rpc() {
    let f = fixture();
    let input = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "1999-01-01" } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "material.read", "arguments": { "artifact_id": f.markdown, "locator": { "md_byte_range": { "start": 0, "end": 1 } } } } }),
    ]
    .iter()
    .map(Value::to_string)
    .collect::<Vec<_>>()
    .join("\n");
    let mut output = Vec::new();
    f.server.serve(input.as_bytes(), &mut output).unwrap();
    let lines: Vec<Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 2, "notifications get no response");
    assert_eq!(lines[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(lines[1]["id"], 2);
    assert_eq!(lines[1]["result"]["structuredContent"]["text"], "#");
}

#[test]
fn opening_a_non_workspace_fails() {
    let dir = tempfile::tempdir().unwrap();
    assert!(McpWorkspace::open(dir.path()).is_err());
}

#[test]
fn rejects_invalid_jsonrpc_envelopes_and_ignores_client_responses() {
    let f = fixture();
    let server = &f.server;

    let missing = server
        .handle_message(json!({ "id": 1, "method": "initialize", "params": {} }))
        .unwrap();
    assert_eq!(missing["error"]["code"], -32600);
    assert!(missing["id"].is_null());
    assert!(
        missing["error"]["message"]
            .as_str()
            .unwrap()
            .contains("jsonrpc")
    );

    let wrong = server
        .handle_message(json!({ "jsonrpc": "1.0", "id": "req", "method": "ping" }))
        .unwrap();
    assert_eq!(wrong["error"]["code"], -32600);
    assert!(wrong["id"].is_null());

    for id in [json!(null), json!(true), json!({ "n": 1 }), json!([1])] {
        let response = server
            .handle_message(json!({ "jsonrpc": "2.0", "id": id, "method": "ping" }))
            .unwrap();
        assert_eq!(response["error"]["code"], -32600, "id {id}");
        assert!(response["id"].is_null(), "id {id}");
        assert!(
            response["error"]["message"]
                .as_str()
                .unwrap()
                .contains("id"),
            "id {id}: {response}"
        );
    }

    assert!(
        server
            .handle_message(json!({ "jsonrpc": "2.0", "id": 9, "result": { "ok": true } }))
            .is_none(),
        "client responses get no reply"
    );
    assert!(
        server
            .handle_message(json!({ "id": "resp", "error": { "code": -32601, "message": "nope" } }))
            .is_none()
    );

    let input = [
        json!({ "jsonrpc": "2.0", "id": { "bad": true }, "method": "ping" }),
        json!({ "jsonrpc": "2.0", "id": 4, "result": {} }),
        json!({
            "jsonrpc": "2.0",
            "id": "init",
            "method": "initialize",
            "params": { "protocolVersion": "2025-06-18" },
        }),
    ]
    .iter()
    .map(Value::to_string)
    .collect::<Vec<_>>()
    .join("\n");
    let mut output = Vec::new();
    server.serve(input.as_bytes(), &mut output).unwrap();
    let lines: Vec<Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(
        lines.len(),
        2,
        "the client response produced no line: {lines:?}"
    );
    assert_eq!(lines[0]["error"]["code"], -32600);
    assert!(lines[0]["id"].is_null());
    assert_eq!(lines[1]["id"], "init");
    assert_eq!(lines[1]["result"]["protocolVersion"], "2025-06-18");
    assert!(lines[1].get("error").is_none());
}

#[test]
fn unsupported_protocol_version_falls_back_to_latest() {
    let f = fixture();
    for version in ["2025-06-18", "2025-03-26", "2024-11-05"] {
        let response = request(
            &f.server,
            1,
            "initialize",
            json!({ "protocolVersion": version }),
        );
        assert_eq!(response["result"]["protocolVersion"], version);
    }
    let newer = request(
        &f.server,
        2,
        "initialize",
        json!({ "protocolVersion": "2025-11-25" }),
    );
    assert_eq!(
        newer["result"]["protocolVersion"], "2025-06-18",
        "2025-11-25 is not implemented"
    );
}

#[test]
fn outline_entries_are_zero_based_and_drive_material_read() {
    let f = fixture();
    let before = artifact_count(&f.root);
    let result = outline(&f.server, json!({ "artifact_id": f.outlined_pdf }));
    assert_eq!(result["status"], "ok");
    assert_eq!(result["source"], "embedded_toc");
    assert_eq!(result["artifact_id"], f.outlined_pdf);
    assert_eq!(result["total_pages"], 3);
    assert!(!result["revision"].as_str().unwrap().is_empty());
    assert!(result.get("document_index_id").is_none());
    assert!(result.get("diagnostics").is_none());
    assert_eq!(result["truncated"], false);
    assert_eq!(result["total_entries"], 3);
    assert!(result["entries"][0].get("printed_label").is_none());
    assert_eq!(
        result["entries"],
        json!([
            { "title": "第一章", "level": 1, "pdf_page_index": 0 },
            { "title": "引理", "level": 2, "pdf_page_index": 1 },
            { "title": "Chapter 2", "level": 1, "pdf_page_index": 2 },
        ])
    );
    assert_eq!(
        artifact_count(&f.root),
        before,
        "pdf.outline must not persist a catalog row"
    );

    let page = result["entries"][1]["pdf_page_index"].as_u64().unwrap() as u32 + 1;
    let body = read(
        &f.server,
        json!({
            "artifact_id": f.outlined_pdf,
            "locator": { "pdf_pages": { "from": page, "to": page } },
        }),
    );
    // The outline page drives the read locator; without Marker the careful
    // read is capability_unavailable rather than the raw text layer.
    assert_eq!(body["status"], "capability_unavailable", "{body}");
    assert_eq!(
        body["locator"],
        json!({ "pdf_pages": { "from": page, "to": page } })
    );
    assert!(body.get("text").is_none(), "{body}");
    assert_eq!(body["diagnostics"][0]["code"], "pdf_text_layer_not_served");
}

#[test]
fn outline_without_bookmarks_is_ok_and_empty() {
    let f = fixture();
    let result = outline(
        &f.server,
        json!({ "artifact_id": f.pdf, "persist_index": false }),
    );
    assert_eq!(result["status"], "ok");
    assert_eq!(result["entries"], json!([]));
    assert_eq!(result["source"], "embedded_toc");
    assert_eq!(result["total_pages"], 3);
    assert!(result.get("document_index_id").is_none());
    assert!(result.get("revision").is_some());
    let codes: Vec<_> = result["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["outline_empty"]);
}

#[test]
fn outline_hostile_bookmark_graphs_are_ok_and_unreadable() {
    let f = fixture();
    let mut pool = ArtifactPool::open(&f.root).unwrap();
    let samples = [
        (short_dest_pdf(), "short.pdf", "panicked"),
        (first_cycle_pdf(), "first-cycle.pdf", "cycle"),
        (next_cycle_pdf(), "next-cycle.pdf", "cycle"),
    ];
    let mut imported = Vec::new();
    for (bytes, name, fragment) in samples {
        let id = import(&mut pool, bytes, "application/pdf", name, Some(1));
        imported.push((id, fragment));
    }
    drop(pool);

    for (id, fragment) in imported {
        let result = outline(&f.server, json!({ "artifact_id": id }));
        assert_eq!(result["status"], "ok", "{result}");
        assert_eq!(result["entries"], json!([]), "{result}");
        assert_eq!(result["source"], "embedded_toc");
        assert_eq!(result["total_pages"], 1, "{result}");
        assert!(result.get("revision").is_some());
        let diagnostics = result["diagnostics"].as_array().unwrap();
        assert_eq!(diagnostics.len(), 1, "{result}");
        assert_eq!(diagnostics[0]["code"], "outline_unreadable", "{result}");
        let message = diagnostics[0]["message"].as_str().unwrap();
        assert!(message.contains(fragment), "{message}");
    }
}

fn import_outline_pdf(f: &Fixture, titles: &[String], name: &str) -> String {
    let mut pool = ArtifactPool::open(&f.root).unwrap();
    let id = import(
        &mut pool,
        bookmarks_pdf_bytes(titles),
        "application/pdf",
        name,
        Some(1),
    );
    drop(pool);
    id
}

fn assert_truncated(result: &Value) {
    assert_eq!(result["status"], "truncated", "{result}");
    assert_eq!(result["truncated"], true, "{result}");
    assert_eq!(result["source"], "embedded_toc");
    let codes: Vec<&str> = result["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["code"].as_str().unwrap())
        .collect();
    assert!(codes.contains(&"outline_truncated"), "{codes:?}");
    let bytes = serde_json::to_vec(&result["entries"]).unwrap().len();
    assert!(
        bytes <= MAX_OUTLINE_ENTRIES_BYTES,
        "entries are {bytes} bytes"
    );
}

#[test]
fn outline_huge_title_is_cut_on_a_char_boundary() {
    let f = fixture();
    let huge = format!("题{}", "x".repeat(4 * 1024 * 1024));
    let id = import_outline_pdf(&f, &[huge, "Short".to_owned()], "huge-title.pdf");
    let result = outline(&f.server, json!({ "artifact_id": id }));
    assert_truncated(&result);
    assert_eq!(result["total_entries"], 2);
    let entries = result["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "{entries:?}");
    let title = entries[0]["title"].as_str().unwrap();
    assert_eq!(title.chars().count(), MAX_OUTLINE_TITLE_CHARS);
    assert!(title.starts_with('题'));
    assert_eq!(entries[0]["title_truncated"], true);
    assert_eq!(
        entries[1],
        json!({ "title": "Short", "level": 1, "pdf_page_index": 0 })
    );
    let response = serde_json::to_vec(&result).unwrap().len();
    assert!(response < 8 * 1024, "response is {response} bytes");
}

#[test]
fn outline_entry_count_is_capped() {
    let f = fixture();
    let total = MAX_OUTLINE_ENTRIES + 500;
    let titles: Vec<String> = (0..total).map(|index| format!("E{index:05}")).collect();
    let id = import_outline_pdf(&f, &titles, "many-entries.pdf");
    let result = outline(&f.server, json!({ "artifact_id": id }));
    assert_truncated(&result);
    assert_eq!(result["total_entries"], total);
    let entries = result["entries"].as_array().unwrap();
    assert_eq!(entries.len(), MAX_OUTLINE_ENTRIES);
    for (index, entry) in entries.iter().enumerate() {
        assert_eq!(entry["title"], format!("E{index:05}"));
        assert!(entry.get("title_truncated").is_none());
    }
}

#[test]
fn outline_total_bytes_are_capped() {
    // 900 × ~500-char titles ≈ 450 KB uncapped, under the entry-count cap;
    // the byte budget cuts first.
    let f = fixture();
    let titles: Vec<String> = (0..900)
        .map(|index| format!("{index:04} {}", "lemma ".repeat(82)))
        .collect();
    assert!(titles[0].chars().count() <= MAX_OUTLINE_TITLE_CHARS);
    let id = import_outline_pdf(&f, &titles, "wide-entries.pdf");
    let result = outline(&f.server, json!({ "artifact_id": id }));
    assert_truncated(&result);
    assert_eq!(result["total_entries"], 900);
    let entries = result["entries"].as_array().unwrap();
    assert!(
        entries.len() > 50 && entries.len() < 900,
        "{} entries",
        entries.len()
    );
    for (index, entry) in entries.iter().enumerate() {
        assert_eq!(entry["title"].as_str().unwrap(), titles[index]);
    }
    let response = serde_json::to_vec(&result).unwrap().len();
    assert!(response < 80 * 1024, "response is {response} bytes");
}

#[test]
fn outline_file_that_will_not_open_is_internal() {
    let f = fixture();
    let mut pool = ArtifactPool::open(&f.root).unwrap();
    let id = import(
        &mut pool,
        b"this is not a pdf".to_vec(),
        "application/pdf",
        "broken.pdf",
        Some(1),
    );
    drop(pool);
    let error = outline_error(&f.server, json!({ "artifact_id": id }));
    assert_eq!(error["code"], "internal", "{error}");
}

#[test]
fn outline_rejects_missing_id_non_pdf_and_bad_args() {
    let f = fixture();
    let missing = outline(&f.server, json!({ "artifact_id": UNKNOWN_ID }));
    assert_eq!(missing["status"], "not_found");
    assert_eq!(missing["entries"], json!([]));
    assert_eq!(missing["details"]["reason"], "artifact_not_found");
    assert!(missing.get("source").is_none());
    assert!(missing.get("revision").is_none());

    for id in [f.markdown.as_str(), f.plain_text.as_str()] {
        let error = outline_error(&f.server, json!({ "artifact_id": id }));
        assert_eq!(error["code"], "invalid_arg", "{error}");
        assert!(error["details"]["media_type"].as_str().is_some());
    }

    let persist = outline_error(
        &f.server,
        json!({ "artifact_id": f.pdf, "persist_index": true }),
    );
    assert_eq!(persist["code"], "invalid_arg");
    assert!(
        persist["message"]
            .as_str()
            .unwrap()
            .contains("persist_index"),
        "{persist}"
    );

    for bad in [
        json!({ "artifact_id": "not-an-id" }),
        json!({}),
        json!({ "artifact_id": f.pdf, "bogus": true }),
        json!({ "artifact_id": f.outlined_pdf, "persist_index": false, "document_index_id": "x" }),
    ] {
        let error = outline_error(&f.server, bad);
        assert_eq!(error["code"], "invalid_arg", "{error}");
    }
}

fn managed_object_files(root: &Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    let mut dirs = vec![root.join("objects")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let entry = entry.unwrap();
            let file_type = entry.file_type().unwrap();
            if file_type.is_dir() {
                dirs.push(entry.path());
            } else if file_type.is_file() {
                files.push(entry.path());
            }
        }
    }
    assert!(!files.is_empty(), "fixture should contain managed objects");
    files
}

#[test]
fn missing_managed_object_is_business_not_found() {
    let f = fixture();
    for path in managed_object_files(&f.root) {
        std::fs::remove_file(path).unwrap();
    }
    for (id, locator) in [
        (
            f.markdown.as_str(),
            json!({ "md_byte_range": { "start": 0, "end": 1 } }),
        ),
        (
            f.pdf.as_str(),
            json!({ "pdf_pages": { "from": 1, "to": 1 } }),
        ),
    ] {
        let result = read(&f.server, json!({ "artifact_id": id, "locator": locator }));
        assert_eq!(result["status"], "not_found", "{result}");
        assert_eq!(result["details"]["reason"], "content_unavailable");
        assert!(result.get("text").is_none());
    }
    let outlined = outline(&f.server, json!({ "artifact_id": f.outlined_pdf }));
    assert_eq!(outlined["status"], "not_found", "{outlined}");
    assert_eq!(outlined["details"]["reason"], "content_unavailable");
    assert_eq!(outlined["entries"], json!([]));
}

#[test]
#[cfg(unix)]
fn symlinked_managed_object_is_forbidden() {
    let f = fixture();
    let target = f.root.join("secret-managed-target");
    std::fs::write(&target, b"not the managed bytes").unwrap();
    for path in managed_object_files(&f.root) {
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
    }
    for (id, locator) in [
        (
            f.markdown.as_str(),
            json!({ "md_byte_range": { "start": 0, "end": 1 } }),
        ),
        (
            f.pdf.as_str(),
            json!({ "pdf_pages": { "from": 1, "to": 1 } }),
        ),
    ] {
        let error = read_error(&f.server, json!({ "artifact_id": id, "locator": locator }));
        assert_eq!(error["code"], "forbidden", "{error}");
        let message = error["message"].as_str().unwrap();
        assert!(!message.contains("secret-managed-target"), "{message}");
        assert!(
            !message.contains(&f.root.display().to_string()),
            "{message}"
        );
    }
    let error = outline_error(&f.server, json!({ "artifact_id": f.outlined_pdf }));
    assert_eq!(error["code"], "forbidden", "{error}");
    assert!(
        !error["message"]
            .as_str()
            .unwrap()
            .contains("secret-managed-target")
    );
}

#[test]
fn grep_markdown_hits_round_trip_through_material_read() {
    let f = fixture();
    let result = grep(
        &f.server,
        json!({ "artifact_ids": [f.markdown], "pattern": "Lemma" }),
    );
    assert_eq!(result["status"], "ok");
    assert_eq!(result["truncated"], false);
    assert!(result.get("diagnostics").is_none());
    let hits = result["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 1);
    let hit = &hits[0];
    assert_eq!(hit["artifact_id"], f.markdown);
    assert_eq!(hit["score"], 1);
    assert!(hit["revision"].as_str().unwrap().starts_with("sha256:"));
    let start = f.markdown_body.find("Lemma").unwrap();
    assert_eq!(
        hit["locator"],
        json!({ "md_byte_range": { "start": start, "end": start + "Lemma".len() } })
    );
    assert_eq!(hit["snippet"], "# 引理 Lemma");
    let quoted = read(
        &f.server,
        json!({ "artifact_id": f.markdown, "locator": hit["locator"] }),
    );
    assert_eq!(quoted["status"], "ok");
    assert_eq!(quoted["text"], "Lemma");

    let lemma = grep(
        &f.server,
        json!({ "artifact_ids": [f.markdown], "pattern": "引理" }),
    );
    assert_eq!(lemma["hits"].as_array().unwrap().len(), 1);
    let quoted = read(
        &f.server,
        json!({
            "artifact_id": f.markdown,
            "locator": lemma["hits"][0]["locator"],
        }),
    );
    assert_eq!(quoted["text"], "引理");

    // Case-sensitive literal: "lemma" and a regex-looking pattern miss "Lemma".
    for pattern in ["lemma", "L.mma"] {
        let missed = grep(
            &f.server,
            json!({ "artifact_ids": [f.markdown], "pattern": pattern }),
        );
        assert_eq!(missed["status"], "ok", "{pattern}");
        assert_eq!(missed["hits"].as_array().unwrap().len(), 0, "{pattern}");
        assert_eq!(missed["truncated"], false);
    }

    // Only the named materials are scanned, in the given order.
    let ordered = grep(
        &f.server,
        json!({
            "artifact_ids": [f.big_markdown, f.markdown],
            "pattern": "Lemma",
            "max_hits": 5,
        }),
    );
    assert_eq!(ordered["status"], "ok");
    assert_eq!(ordered["hits"].as_array().unwrap().len(), 1);
    assert_eq!(ordered["hits"][0]["artifact_id"], f.markdown);

    let first_file = grep(
        &f.server,
        json!({
            "artifact_ids": [f.markdown, f.big_markdown],
            "pattern": "e",
            "max_hits": 1,
        }),
    );
    assert_eq!(first_file["status"], "truncated");
    assert_eq!(first_file["hits"][0]["artifact_id"], f.markdown);
}

#[test]
fn grep_rejects_empty_ids_and_bad_args() {
    let f = fixture();
    let invalid = [
        json!({ "artifact_ids": [], "pattern": "Lemma" }),
        json!({ "pattern": "Lemma" }),
        json!({ "artifact_ids": [f.markdown] }),
        json!({ "artifact_ids": [f.markdown], "pattern": "" }),
        json!({ "artifact_ids": [f.markdown], "pattern": "Lemma", "terms": ["Lemma"] }),
        json!({ "artifact_ids": [f.markdown, f.markdown], "pattern": "Lemma" }),
        json!({ "artifact_ids": ["not-an-id"], "pattern": "Lemma" }),
        json!({ "artifact_ids": [f.markdown], "pattern": "Lemma", "max_hits": 0 }),
        json!({ "artifact_ids": [f.markdown], "pattern": "Lemma", "max_hits": MAX_GREP_HITS + 1 }),
        json!({ "artifact_ids": [f.markdown], "pattern": "a".repeat(201) }),
        json!({ "artifact_ids": [f.plain_text], "pattern": "plain" }),
        json!({ "artifact_ids": [f.markdown, f.plain_text], "pattern": "Lemma" }),
        json!("Lemma"),
    ];
    for arguments in invalid {
        let error = grep_error(&f.server, arguments.clone());
        assert_eq!(error["code"], "invalid_arg", "for {arguments}: {error}");
        assert!(!error["message"].as_str().unwrap().is_empty());
    }
    let empty = grep_error(&f.server, json!({ "artifact_ids": [], "pattern": "Lemma" }));
    assert!(
        empty["message"].as_str().unwrap().contains("non-empty"),
        "{empty}"
    );
    let plain = grep_error(
        &f.server,
        json!({ "artifact_ids": [f.markdown, f.plain_text], "pattern": "plain" }),
    );
    assert!(
        plain["message"].as_str().unwrap().contains("text/markdown"),
        "{plain}"
    );
    assert_eq!(
        plain["details"]["supported_media_types"],
        json!(["text/markdown", "application/pdf"])
    );
    assert_eq!(plain["details"]["artifacts"].as_array().unwrap().len(), 1);
    assert_eq!(
        plain["details"]["artifacts"][0]["artifact_id"],
        f.plain_text
    );
}

#[test]
fn grep_pdf_text_layer_hits_locate_pages_only() {
    let f = fixture();
    let result = grep(
        &f.server,
        json!({ "artifact_ids": [f.markdown, f.pdf, f.scanned_pdf], "pattern": "text" }),
    );
    assert_eq!(result["status"], "ok", "{result}");
    let hits = result["hits"].as_array().unwrap();
    let pages: Vec<_> = hits
        .iter()
        .map(|hit| hit["locator"]["pdf_pages"].clone())
        .collect();
    assert_eq!(
        pages,
        [
            json!({ "from": 1, "to": 1 }),
            json!({ "from": 1, "to": 1 }),
            json!({ "from": 3, "to": 3 }),
        ]
    );
    for hit in hits {
        assert_eq!(hit["artifact_id"], f.pdf);
        assert_eq!(hit["surface"], "pdf_text_layer");
        assert!(hit.get("canonical_id").is_none(), "{hit}");
    }
    assert!(
        hits[2]["snippet"]
            .as_str()
            .unwrap()
            .contains("Third page text")
    );
    let codes: Vec<_> = result["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["pdf_text_layer_hits"]);

    // Markdown hits keep md_byte_range and no surface marker.
    let md = grep(
        &f.server,
        json!({ "artifact_ids": [f.markdown, f.pdf], "pattern": "Lemma" }),
    );
    assert_eq!(md["hits"].as_array().unwrap().len(), 1);
    assert!(md["hits"][0]["locator"]["md_byte_range"].is_object());
    assert!(md["hits"][0].get("surface").is_none());

    // max_hits applies across PDF pages.
    let limited = grep(
        &f.server,
        json!({ "artifact_ids": [f.pdf], "pattern": "text", "max_hits": 2 }),
    );
    assert_eq!(limited["status"], "truncated");
    assert_eq!(limited["truncated"], true);
    assert_eq!(limited["hits"].as_array().unwrap().len(), 2);

    // The locator feeds material.read, which never returns the text layer.
    let page = read(
        &f.server,
        json!({ "artifact_id": f.pdf, "locator": hits[2]["locator"] }),
    );
    assert_eq!(page["status"], "capability_unavailable");
    assert!(page.get("text").is_none(), "{page}");
}

#[test]
fn grep_missing_artifact_is_not_found() {
    let f = fixture();
    let result = grep(
        &f.server,
        json!({ "artifact_ids": [UNKNOWN_ID], "pattern": "Lemma" }),
    );
    assert_eq!(result["status"], "not_found");
    assert_eq!(result["hits"].as_array().unwrap().len(), 0);
    assert_eq!(result["details"]["reason"], "artifact_not_found");
    assert_eq!(result["details"]["artifact_ids"], json!([UNKNOWN_ID]));
    assert_eq!(result["diagnostics"][0]["code"], "artifact_not_found");
    assert!(result.get("truncated").is_none());

    // A missing id fails the whole call; the existing material is not partially scanned.
    let mixed = grep(
        &f.server,
        json!({ "artifact_ids": [f.markdown, UNKNOWN_ID], "pattern": "Lemma" }),
    );
    assert_eq!(mixed["status"], "not_found");
    assert_eq!(mixed["hits"].as_array().unwrap().len(), 0);
    assert_eq!(mixed["details"]["artifact_ids"], json!([UNKNOWN_ID]));
}

#[test]
fn grep_hit_limit_is_truncated() {
    let f = fixture();
    let line = "αβγ lemma line\n";
    let result = grep(
        &f.server,
        json!({ "artifact_ids": [f.big_markdown], "pattern": "lemma", "max_hits": 2 }),
    );
    assert_eq!(result["status"], "truncated");
    assert_eq!(result["truncated"], true);
    assert_eq!(result["diagnostics"][0]["code"], "hit_limit");
    let hits = result["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 2);
    let first = line.find("lemma").unwrap() as u64;
    let second = line.len() as u64 + first;
    assert_eq!(
        hits[0]["locator"],
        json!({ "md_byte_range": { "start": first, "end": first + 5 } })
    );
    assert_eq!(
        hits[1]["locator"],
        json!({ "md_byte_range": { "start": second, "end": second + 5 } })
    );
    assert_eq!(hits[0]["snippet"], "αβγ lemma line");
    assert_eq!(hits[0]["artifact_id"], f.big_markdown);
    let quoted = read(
        &f.server,
        json!({ "artifact_id": f.big_markdown, "locator": hits[0]["locator"] }),
    );
    assert_eq!(quoted["text"], "lemma");

    let all_default = grep(
        &f.server,
        json!({ "artifact_ids": [f.markdown], "pattern": "converges" }),
    );
    assert_eq!(all_default["status"], "ok");
    assert_eq!(all_default["hits"].as_array().unwrap().len(), 1);
    assert_eq!(all_default["truncated"], false);
}

#[test]
fn grep_does_not_scan_past_the_byte_cap() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("ws");
    let mut pool = ArtifactPool::create(&root).unwrap();
    let head = "token at head\n";
    let mut body = head.to_owned();
    let pad = (MAX_SCAN_BYTES as usize).saturating_sub(body.len()) + 8;
    body.push_str(&"x".repeat(pad));
    body.push_str("TAIL_ONLY");
    assert!(body.len() as u64 > MAX_SCAN_BYTES);
    assert!((body.find("TAIL_ONLY").unwrap() as u64) >= MAX_SCAN_BYTES);
    let id = import(
        &mut pool,
        body.into_bytes(),
        "text/markdown",
        "capped.md",
        None,
    );
    drop(pool);
    let server = McpServer::new(
        McpWorkspace::open(&root)
            .unwrap()
            .with_capability_runner(Box::new(NothingInstalled)),
    );

    let head_hit = grep(&server, json!({ "artifact_ids": [id], "pattern": "token" }));
    assert_eq!(head_hit["status"], "truncated");
    assert_eq!(head_hit["truncated"], true);
    assert_eq!(head_hit["hits"].as_array().unwrap().len(), 1);
    assert_eq!(head_hit["diagnostics"][0]["code"], "scan_capped");
    assert_eq!(head_hit["hits"][0]["snippet"], "token at head");
    let quoted = read(
        &server,
        json!({ "artifact_id": id, "locator": head_hit["hits"][0]["locator"] }),
    );
    assert_eq!(quoted["text"], "token");

    let tail = grep(
        &server,
        json!({ "artifact_ids": [id], "pattern": "TAIL_ONLY" }),
    );
    assert_eq!(tail["status"], "truncated");
    assert_eq!(tail["truncated"], true);
    assert!(tail["hits"].as_array().unwrap().is_empty());
    assert_eq!(tail["diagnostics"][0]["code"], "scan_capped");
}

#[test]
#[cfg(unix)]
fn grep_missing_object_is_not_found_and_symlink_is_forbidden() {
    let f = fixture();
    for path in managed_object_files(&f.root) {
        std::fs::remove_file(path).unwrap();
    }
    let missing = grep(
        &f.server,
        json!({ "artifact_ids": [f.markdown], "pattern": "Lemma" }),
    );
    assert_eq!(missing["status"], "not_found");
    assert_eq!(missing["details"]["reason"], "content_unavailable");
    assert!(missing["hits"].as_array().unwrap().is_empty());

    let f = fixture();
    let target = f.root.join("secret-managed-target");
    std::fs::write(&target, b"not the managed bytes").unwrap();
    for path in managed_object_files(&f.root) {
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
    }
    let error = grep_error(
        &f.server,
        json!({ "artifact_ids": [f.markdown], "pattern": "Lemma" }),
    );
    assert_eq!(error["code"], "forbidden", "{error}");
    let message = error["message"].as_str().unwrap();
    assert!(!message.contains("secret-managed-target"), "{message}");
    assert!(
        !message.contains(&f.root.display().to_string()),
        "{message}"
    );
}

#[test]
fn scanned_pdf_read_reports_canonical_coverage_without_running_marker() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("ws");
    let mut pool = ArtifactPool::create(&root).unwrap();
    let actor = ActorRef::parse("canonical-test").unwrap();
    let pdf = import(
        &mut pool,
        pdf_bytes(&[&[], &[]]),
        "application/pdf",
        "scan-book.pdf",
        Some(2),
    );
    let markdown_body = "扫描页正文\n";
    let markdown = import(
        &mut pool,
        markdown_body.as_bytes().to_vec(),
        "text/markdown",
        "scan-book.md",
        None,
    );
    let conversion = ConversionRun::new(
        "marker_single".to_owned(),
        Some("2.0.0".to_owned()),
        None,
        CommandRecordStatus::Recorded,
        ConversionParameters::new(
            Some(PageRange::new(0, 0, PageIndexBase::Zero).unwrap()),
            "markdown".to_owned(),
            Some(false),
            BTreeMap::from([(
                "marker_profile".to_owned(),
                "mathscape.marker.math-ocr.v1".to_owned(),
            )]),
        )
        .unwrap(),
        None,
        Some(Timestamp::parse("2026-11-02T00:00:00+08:00").unwrap()),
        Some(Timestamp::parse("2026-11-02T00:01:00+08:00").unwrap()),
        ConversionExitStatus::Succeeded,
        vec![],
        None,
    )
    .unwrap()
    .into_record(
        EntityHeader::new(
            mathscape_domain::StableId::parse("mathscape:conversion/marker/scan").unwrap(),
            RevisionId::parse(format!("sha256:{}", "c".repeat(64))).unwrap(),
            EntityKind::ConversionRun,
            SchemaVersion::parse("canonical-test-v1").unwrap(),
            LifecycleStatus::Active,
            Timestamp::parse("2026-11-02T00:01:00+08:00").unwrap(),
            actor,
            None,
        ),
        vec![mathscape_domain::StableId::parse(&pdf).unwrap()],
        vec![mathscape_domain::StableId::parse(&markdown).unwrap()],
    )
    .unwrap();
    pool.record_conversion(&conversion).unwrap();
    drop(pool);

    let server = McpServer::new(
        McpWorkspace::open(&root)
            .unwrap()
            .with_capability_runner(Box::new(NothingInstalled)),
    );
    let canonical = CanonicalMarkdownKey::new(
        mathscape_domain::StableId::parse(&pdf).unwrap(),
        "mathscape.marker.math-ocr.v1",
        "marker-2.0.0",
    )
    .unwrap();

    let covered = read(
        &server,
        json!({ "artifact_id": pdf, "locator": { "pdf_pages": { "from": 1, "to": 1 } } }),
    );
    assert_eq!(covered["status"], "ok");
    assert_eq!(covered["content_type"], "markdown");
    assert_eq!(covered["text"], markdown_body);
    assert_eq!(covered["partial"], true);
    assert_eq!(covered["canonical_id"], canonical.canonical_id().as_str());
    assert_eq!(covered["served_artifact_id"], markdown);
    assert_eq!(
        covered["details"]["served_segments"],
        json!([{
            "artifact_id": markdown, "canonical_id": canonical.canonical_id().as_str(),
            "pages": { "from": 1, "to": 1 }, "snapshot_pages": { "from": 1, "to": 1 },
            "md_byte_range": { "start": 0, "end": markdown_body.len() },
            "trimmed_to_pages": true, "is_head": true
        }]),
        "{covered}"
    );
    assert_eq!(covered["coverage"]["complete"], false);
    assert_eq!(covered["coverage"]["page_index_base"], "one");
    assert_eq!(
        covered["coverage"]["covered"],
        json!([{ "from": 1, "to": 1 }])
    );
    assert_eq!(
        covered["coverage"]["missing"],
        json!([{ "from": 2, "to": 2 }])
    );
    assert_eq!(covered["coverage"]["total_pages"], 2);
    assert!(
        covered["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["code"] == "served_canonical_markdown")
    );

    let missing = read(
        &server,
        json!({ "artifact_id": pdf, "locator": { "pdf_pages": { "from": 2, "to": 2 } } }),
    );
    assert_eq!(missing["status"], "capability_unavailable");
    assert!(missing.get("text").is_none());
    assert_eq!(missing["partial"], true);
    assert_eq!(missing["canonical_id"], canonical.canonical_id().as_str());
    assert_eq!(missing["details"]["state"], "missing");

    let via_canonical = read(
        &server,
        json!({
            "artifact_id": canonical.canonical_id().as_str(),
            "locator": { "md_byte_range": { "start": 0, "end": 64 } },
        }),
    );
    assert_eq!(via_canonical["text"], markdown_body);
    assert_eq!(via_canonical["artifact_id"], markdown);
    assert_eq!(via_canonical["partial"], true);
    assert!(
        via_canonical["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["code"] == "canonical_id_resolved"),
        "{via_canonical}"
    );

    // A PDF id with a current canonical head greps its snapshots' markdown for
    // covered pages, the (empty) text layer only for the rest, and never runs
    // Marker.
    let via_pdf = grep(&server, json!({ "artifact_ids": [pdf], "pattern": "扫描" }));
    assert_eq!(via_pdf["status"], "ok", "{via_pdf}");
    let hit = &via_pdf["hits"][0];
    assert_eq!(hit["artifact_id"], markdown, "{via_pdf}");
    assert_eq!(hit["canonical_id"], canonical.canonical_id().as_str());
    assert_eq!(hit["partial"], true);
    assert!(hit.get("surface").is_none(), "{hit}");
    assert_eq!(hit["locator"]["md_byte_range"]["start"], 0, "{hit}");
    let resolved = via_pdf["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["code"] == "pdf_resolved_to_canonical")
        .unwrap_or_else(|| panic!("missing pdf_resolved_to_canonical: {via_pdf}"));
    assert_eq!(resolved["artifact_id"], pdf);
    assert_eq!(resolved["canonical_id"], canonical.canonical_id().as_str());
    assert_eq!(resolved["searched_pages"], json!([{ "from": 1, "to": 1 }]));
    // The uncovered page 2 is searched in its (empty) text layer, honestly.
    assert_eq!(
        resolved["text_layer_pages"],
        json!([{ "from": 2, "to": 2 }])
    );
    assert_eq!(resolved["unsearched_pages"], json!([]));
    assert_eq!(via_pdf["hits"].as_array().unwrap().len(), 1, "{via_pdf}");
    let round_trip = read(
        &server,
        json!({ "artifact_id": hit["artifact_id"], "locator": hit["locator"] }),
    );
    assert!(
        round_trip["text"].as_str().unwrap().contains("扫描"),
        "{round_trip}"
    );

    let hits = grep(
        &server,
        json!({ "artifact_ids": [markdown], "pattern": "扫描" }),
    );
    assert_eq!(
        hits["hits"][0]["canonical_id"],
        canonical.canonical_id().as_str()
    );
    assert_eq!(hits["hits"][0]["partial"], true);
    assert_eq!(
        hits["hits"][0]["coverage"]["covered"],
        json!([{ "from": 1, "to": 1 }])
    );

    let (found, is_error) = call(
        &server,
        "workspace.search",
        json!({ "query": "scan-book", "kinds": ["material"] }),
    );
    assert!(!is_error);
    let annotated = found["groups"][0]["hits"]
        .as_array()
        .unwrap()
        .iter()
        .any(|hit| {
            hit["canonical_id"] == canonical.canonical_id().as_str() && hit["partial"] == true
        });
    assert!(annotated, "{found}");

    let outline = outline(&server, json!({ "artifact_id": pdf }));
    assert_eq!(outline["status"], "ok");
    assert_eq!(outline["canonical_id"], canonical.canonical_id().as_str());
    assert_eq!(outline["partial"], true);
}

#[test]
fn scanned_pdf_read_refuses_snapshot_that_only_overlaps_the_request() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("ws");
    let mut pool = ArtifactPool::create(&root).unwrap();
    let actor = ActorRef::parse("canonical-test").unwrap();
    let pdf = import(
        &mut pool,
        pdf_bytes(&[&[], &[], &[]]),
        "application/pdf",
        "scan-overlap.pdf",
        Some(3),
    );
    let markdown_body = "仅第二、三页\n";
    let markdown = import(
        &mut pool,
        markdown_body.as_bytes().to_vec(),
        "text/markdown",
        "scan-overlap.md",
        None,
    );
    // Snapshot covers 1-based pages 2–3 only (0-based 1..=2).
    let conversion = ConversionRun::new(
        "marker_single".to_owned(),
        Some("2.0.0".to_owned()),
        None,
        CommandRecordStatus::Recorded,
        ConversionParameters::new(
            Some(PageRange::new(1, 2, PageIndexBase::Zero).unwrap()),
            "markdown".to_owned(),
            Some(false),
            BTreeMap::from([(
                "marker_profile".to_owned(),
                "mathscape.marker.math-ocr.v1".to_owned(),
            )]),
        )
        .unwrap(),
        None,
        Some(Timestamp::parse("2026-11-02T00:00:00+08:00").unwrap()),
        Some(Timestamp::parse("2026-11-02T00:01:00+08:00").unwrap()),
        ConversionExitStatus::Succeeded,
        vec![],
        None,
    )
    .unwrap()
    .into_record(
        EntityHeader::new(
            mathscape_domain::StableId::parse("mathscape:conversion/marker/overlap").unwrap(),
            RevisionId::parse(format!("sha256:{}", "d".repeat(64))).unwrap(),
            EntityKind::ConversionRun,
            SchemaVersion::parse("canonical-test-v1").unwrap(),
            LifecycleStatus::Active,
            Timestamp::parse("2026-11-02T00:01:00+08:00").unwrap(),
            actor,
            None,
        ),
        vec![mathscape_domain::StableId::parse(&pdf).unwrap()],
        vec![mathscape_domain::StableId::parse(&markdown).unwrap()],
    )
    .unwrap();
    pool.record_conversion(&conversion).unwrap();
    drop(pool);

    let server = McpServer::new(
        McpWorkspace::open(&root)
            .unwrap()
            .with_capability_runner(Box::new(NothingInstalled)),
    );

    // Request 1–3 only overlaps the 2–3 snapshot: the body must not be
    // returned under a 1–3 locator.
    let overlapping = read(
        &server,
        json!({ "artifact_id": pdf, "locator": { "pdf_pages": { "from": 1, "to": 3 } } }),
    );
    assert_eq!(
        overlapping["status"], "capability_unavailable",
        "{overlapping}"
    );
    assert!(overlapping.get("text").is_none(), "{overlapping}");
    assert!(
        overlapping.get("served_artifact_id").is_none(),
        "{overlapping}"
    );
    assert_eq!(overlapping["partial"], true);

    // A fully covered request is still served.
    let covered = read(
        &server,
        json!({ "artifact_id": pdf, "locator": { "pdf_pages": { "from": 2, "to": 3 } } }),
    );
    assert_eq!(covered["status"], "ok", "{covered}");
    assert_eq!(covered["text"], markdown_body);
    assert_eq!(covered["served_artifact_id"], markdown);
    assert_eq!(covered["locator"]["pdf_pages"]["from"], 2);
    assert_eq!(covered["locator"]["pdf_pages"]["to"], 3);
}

/// A `pages`-page PDF plus one Marker snapshot of the zero-based PDF pages
/// `from..=to` with `body`, recorded as a conversion so it is a canonical
/// segment. Returns `(dir, root, pdf, markdown)`.
fn canonical_book(
    pages: usize,
    from: u32,
    to: u32,
    body: &str,
) -> (TempDir, std::path::PathBuf, String, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("ws");
    let mut pool = ArtifactPool::create(&root).unwrap();
    let blank: Vec<&[&str]> = vec![&[]; pages];
    let pdf = import(
        &mut pool,
        pdf_bytes(&blank),
        "application/pdf",
        "book.pdf",
        Some(pages as u32),
    );
    let markdown = import(
        &mut pool,
        body.as_bytes().to_vec(),
        "text/markdown",
        "book.md",
        None,
    );
    let conversion = ConversionRun::new(
        "marker_single".to_owned(),
        Some("2.0.0".to_owned()),
        None,
        CommandRecordStatus::Recorded,
        ConversionParameters::new(
            Some(PageRange::new(from, to, PageIndexBase::Zero).unwrap()),
            "markdown".to_owned(),
            Some(true),
            BTreeMap::from([(
                "marker_profile".to_owned(),
                "mathscape.marker.math-ocr.v1".to_owned(),
            )]),
        )
        .unwrap(),
        None,
        Some(Timestamp::parse("2026-11-02T00:00:00+08:00").unwrap()),
        Some(Timestamp::parse("2026-11-02T00:01:00+08:00").unwrap()),
        ConversionExitStatus::Succeeded,
        vec![],
        None,
    )
    .unwrap()
    .into_record(
        EntityHeader::new(
            mathscape_domain::StableId::parse("mathscape:conversion/marker/book").unwrap(),
            RevisionId::parse(format!("sha256:{}", "d".repeat(64))).unwrap(),
            EntityKind::ConversionRun,
            SchemaVersion::parse("canonical-test-v1").unwrap(),
            LifecycleStatus::Active,
            Timestamp::parse("2026-11-02T00:01:00+08:00").unwrap(),
            ActorRef::parse("canonical-test").unwrap(),
            None,
        ),
        vec![mathscape_domain::StableId::parse(&pdf).unwrap()],
        vec![mathscape_domain::StableId::parse(&markdown).unwrap()],
    )
    .unwrap();
    pool.record_conversion(&conversion).unwrap();
    drop(pool);
    // The Desktop syncs the canonical registry on open; do the same here.
    SqliteArtifactStore::open(&root.join("mathscape.sqlite3"))
        .unwrap()
        .sync_canonical_markdown_from_catalog(
            &Timestamp::parse("2026-11-02T00:02:00+08:00").unwrap(),
        )
        .unwrap();
    (dir, root, pdf, markdown)
}

fn book_server(root: &Path, round: Option<&str>) -> McpServer {
    McpServer::new(
        McpWorkspace::open(root)
            .unwrap()
            .with_capability_runner(Box::new(NothingInstalled))
            .with_round(round.map(str::to_owned))
            .with_investigation(Some("sandbox:book".to_owned())),
    )
}

fn diagnostic_codes(value: &Value) -> Vec<String> {
    value["diagnostics"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["code"].as_str().map(str::to_owned))
        .collect()
}

/// Round-2 gap: `material.locate` on a snapshot with Marker page markers
/// resolves the page, and a page-granularity span stores it; an inline span
/// over the same range gets the non-blocking `page_granularity_available`.
#[test]
fn locate_on_a_paginated_snapshot_resolves_the_page_and_page_spans_store_it() {
    let body = "{7}----------------\n\n习题 8 设 $f$ 在 $[a,b]$ 上连续。\n\n{8}----------------\n\n习题 9 求极限。\n";
    let (_dir, root, _pdf, markdown) = canonical_book(10, 7, 8, body);
    let server = book_server(&root, Some("round-book"));
    // The agent reads the pages first; this also syncs the canonical view.
    let (_, _) = call(
        &server,
        "material.read",
        json!({ "artifact_id": _pdf, "locator": { "pdf_pages": { "from": 8, "to": 9 } } }),
    );
    for (quote, page) in [
        ("习题 8 设 $f$ 在 $[a,b]$ 上连续。", 8),
        ("习题 9 求极限。", 9),
    ] {
        let (found, is_error) = call(
            &server,
            "material.locate",
            json!({ "artifact_id": markdown, "quote": quote }),
        );
        assert!(!is_error, "{found}");
        assert_eq!(found["status"], "ok", "{found}");
        assert_eq!(found["page"]["page_number"], page, "{found}");
        assert_eq!(found["page"]["pdf_page_index"], page - 1, "{found}");
        assert_eq!(found["page_granularity_available"], true, "{found}");
        let codes = diagnostic_codes(&found);
        assert!(
            !codes
                .iter()
                .any(|code| code == "page_markers_absent" || code == "page_unresolved"),
            "{found}"
        );
    }
    let (found, _) = call(
        &server,
        "material.locate",
        json!({ "artifact_id": markdown, "quote": "习题 9 求极限。" }),
    );
    let proposal = |request: &str, granularity: &str| {
        json!({
            "request_id": request, "rationale": "登记习题 9",
            "proposed_objects": [
                { "local_ref": "s", "kind": "source_span", "op": "create", "payload": {
                    "artifact_id": markdown, "md_byte_range": found["md_byte_range"],
                    "granularity": granularity, "quote": "习题 9 求极限。" }},
                { "local_ref": "u", "kind": "source_unit", "op": "create", "payload": {
                    "kind": "problem", "display_title": "习题 9", "parent": null,
                    "source_spans": ["$new:s"], "completeness": "complete" }}
            ]
        })
    };
    let (paged, is_error) = call(&server, "propose_changes", proposal("paged", "page"));
    assert!(!is_error, "{paged}");
    assert_eq!(paged["status"], "staged", "{paged}");
    let page_payload = paged["compiled_operations"].to_string();
    assert!(page_payload.contains("\"pdf_page_index\":8"), "{paged}");
    let (inline, is_error) = call(&server, "propose_changes", proposal("inline", "inline"));
    assert!(!is_error, "{inline}");
    assert_eq!(inline["status"], "staged", "{inline}");
    let hint = inline["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["code"] == "page_granularity_available")
        .unwrap_or_else(|| panic!("{inline}"));
    assert_eq!(hint["level"], "info");
    assert!(
        hint["message"].as_str().unwrap().contains("第 9 页"),
        "{hint}"
    );
}

/// The sandbox b1455 case: Marker snapshots begin with blank lines before
/// the first page's own `{7}------` marker, and `material.read` serves the
/// first page as `0..{8}`. That segment must map to page 8 (it used to be
/// treated as crossing the leading marker), so locate offers page
/// granularity and a page span over it is staged with the page stored.
#[test]
fn first_page_served_segment_with_leading_marker_maps_to_its_page() {
    let dashes = "-".repeat(48);
    let body = format!(
        "\n\n{{7}}{dashes}\n\n习题 8 设 $f$ 在 $[a,b]$ 上连续。\n\n习题 9 求极限。\n\n{{8}}{dashes}\n\n习题 10 证明之。\n"
    );
    let (_dir, root, pdf, markdown) = canonical_book(10, 7, 8, &body);
    let server = book_server(&root, Some("round-book"));
    let (read, is_error) = call(
        &server,
        "material.read",
        json!({ "artifact_id": pdf, "locator": { "pdf_pages": { "from": 8, "to": 8 } } }),
    );
    assert!(!is_error, "{read}");
    let segment = read["details"]["served_segments"][0]["md_byte_range"].clone();
    let end = body.find("{8}").unwrap();
    assert_eq!(segment, json!({ "start": 0, "end": end }), "{read}");
    let quote = &body[..end];
    let (found, is_error) = call(
        &server,
        "material.locate",
        json!({ "artifact_id": markdown, "quote": quote, "within": segment }),
    );
    assert!(!is_error, "{found}");
    assert_eq!(found["status"], "ok", "{found}");
    assert_eq!(found["md_byte_range"], segment, "{found}");
    assert_eq!(found["page"]["page_number"], 8, "{found}");
    assert_eq!(found["page_granularity_available"], true, "{found}");
    assert!(
        !diagnostic_codes(&found)
            .iter()
            .any(|code| code == "page_unresolved"),
        "{found}"
    );
    let (paged, is_error) = call(
        &server,
        "propose_changes",
        json!({
            "request_id": "first-page", "rationale": "登记第 8 页",
            "proposed_objects": [
                { "local_ref": "s", "kind": "source_span", "op": "create", "payload": {
                    "artifact_id": markdown, "md_byte_range": segment,
                    "granularity": "page", "quote": quote }},
                { "local_ref": "u", "kind": "source_unit", "op": "create", "payload": {
                    "kind": "problem", "display_title": "第 8 页习题", "parent": null,
                    "source_spans": ["$new:s"], "completeness": "complete" }}
            ]
        }),
    );
    assert!(!is_error, "{paged}");
    assert_eq!(paged["status"], "staged", "{paged}");
    assert!(
        !diagnostic_codes(&paged)
            .iter()
            .any(|code| code == "page_mapping_unavailable"),
        "{paged}"
    );
    let payload = paged["compiled_operations"].to_string();
    assert!(payload.contains("\"pdf_page_index\":7"), "{paged}");
}

/// The sandbox 854f case: a snapshot of PDF pages 1–3 without page markers.
/// `material.locate` cannot give a page and now says why
/// (`page_markers_absent`, like `material.read`).
#[test]
fn locate_on_an_unmarked_multi_page_snapshot_reports_page_markers_absent() {
    let body = "# 第一章\n\n定理 1.1 有界单调数列收敛。\n\n定理 1.2 闭区间上的连续函数有界。\n";
    let (_dir, root, pdf, markdown) = canonical_book(5, 0, 2, body);
    let server = book_server(&root, None);
    let (_, _) = call(
        &server,
        "material.read",
        json!({ "artifact_id": pdf, "locator": { "pdf_pages": { "from": 1, "to": 3 } } }),
    );
    let (found, is_error) = call(
        &server,
        "material.locate",
        json!({ "artifact_id": markdown, "quote": "定理 1.1 有界单调数列收敛。" }),
    );
    assert!(!is_error, "{found}");
    assert_eq!(found["status"], "ok", "{found}");
    assert_eq!(found["page"], Value::Null, "{found}");
    assert_eq!(found["page_granularity_available"], false, "{found}");
    let absent = found["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["code"] == "page_markers_absent")
        .unwrap_or_else(|| panic!("{found}"));
    assert_eq!(absent["snapshot_pages"], json!({ "from": 1, "to": 3 }));
    assert_eq!(absent["artifact_id"], markdown);
    // A plain imported Markdown (no PDF) is not "markers absent": it maps to no PDF at all.
    let f = fixture();
    let (plain, _) = call(
        &f.server,
        "material.locate",
        json!({ "artifact_id": f.markdown, "quote": "Every bounded monotone sequence converges." }),
    );
    assert_eq!(plain["status"], "ok", "{plain}");
    assert_eq!(diagnostic_codes(&plain), ["page_unresolved"], "{plain}");
}

fn semantic_base(span: &str) -> Vec<Value> {
    vec![
        json!({
            "local_ref": "u1",
            "kind": "source_unit",
            "op": "create",
            "payload": {
                "kind": "statement",
                "display_title": "有界单调数列收敛",
                "parent": null,
                "source_spans": [span],
                "completeness": "complete"
            }
        }),
        json!({
            "local_ref": "e.theory",
            "kind": "semantic_entity",
            "op": "create",
            "payload": {
                "semantic_kind": "theory",
                "preferred_labels": [{ "lang": "zh", "label": "实数列" }]
            }
        }),
        json!({
            "local_ref": "e.mct",
            "kind": "semantic_entity",
            "op": "create",
            "payload": {
                "semantic_kind": "concept",
                "home_theory": "$new:e.theory",
                "preferred_labels": [{ "lang": "zh", "label": "单调收敛定理" }],
                "plain_label": "单调又有界的数列一定收敛",
                "mathlib_baseline": {
                    "decl": "tendsto_atTop_ciSup",
                    "status": "unchecked"
                }
            }
        }),
        json!({
            "local_ref": "a1",
            "kind": "alignment",
            "op": "create",
            "payload": {
                "source": "$new:u1",
                "target": "$new:e.mct",
                "relation": "expresses",
                "source_context": {
                    "binding": "uncontextualized",
                    "reason": "测试材料没有约定卡"
                },
                "evidence_spans": [span],
                "status": "retrieved_candidate"
            }
        }),
        json!({
            "local_ref": "d1",
            "kind": "debt",
            "op": "create",
            "payload": {
                "debt_kind": "alignment_debt",
                "attached_to": "$new:a1",
                "status": "open",
                "obligation": "核对教材里的“有界”是上有界",
                "quantifier": "对所有实数列",
                "failure_mode": "statement"
            }
        }),
    ]
}

fn propose_semantic(f: &Fixture, request_id: &str, objects: Vec<Value>) -> Value {
    let (result, is_error) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": request_id,
            "rationale": "语义层测试",
            "target_object": "e.mct",
            "proposed_objects": objects
        }),
    );
    assert!(!is_error, "unexpected tool error: {result}");
    result
}

fn codes(result: &Value) -> Vec<String> {
    result["diagnostics"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|d| d["code"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn semantic_layer_proposals_stage_with_review_items_and_never_touch_the_map() {
    let f = fixture();
    let span = seed_source_span(&f.root, &f.markdown);
    let initial_objects = map_object_count(&f.root);
    let staged = propose_semantic(&f, "semantic-ok", semantic_base(&span));
    assert_eq!(staged["status"], "staged", "{staged}");
    for (local_ref, prefix) in [
        ("e.theory", "mathscape:semantic-entity/"),
        ("e.mct", "mathscape:semantic-entity/"),
        ("a1", "mathscape:alignment/"),
        ("d1", "mathscape:debt/"),
    ] {
        let id = staged["staged_ids"][local_ref].as_str().unwrap_or_default();
        assert!(id.starts_with(prefix), "{local_ref}: {staged}");
    }
    let found = codes(&staged);
    assert!(
        found.contains(&"mathlib_baseline_unchecked".to_owned()),
        "{staged}"
    );
    assert!(found.contains(&"uncontextualized".to_owned()), "{staged}");
    assert!(
        found.contains(&"theory_aliases_missing".to_owned()),
        "{staged}"
    );
    assert!(found.contains(&"label_lang_missing".to_owned()), "{staged}");
    assert!(
        !found.contains(&"possible_duplicate_name".to_owned()),
        "{staged}"
    );
    assert!(
        !found.contains(&"duplicate_mathlib_decl".to_owned()),
        "{staged}"
    );
    assert_eq!(map_object_count(&f.root), initial_objects);

    let mut bilingual = semantic_base(&span);
    bilingual[1]["payload"]["preferred_labels"] = json!([
        { "lang": "zh", "label": "实数列" },
        { "lang": "en", "label": "Real sequences" }
    ]);
    bilingual[2]["payload"]["preferred_labels"] = json!([
        { "lang": "zh", "label": "单调收敛定理" },
        { "lang": "en", "label": "Monotone convergence theorem" }
    ]);
    let bilingual_res = propose_semantic(&f, "semantic-bilingual", bilingual);
    assert_eq!(bilingual_res["status"], "staged", "{bilingual_res}");
    assert!(
        !codes(&bilingual_res).contains(&"label_lang_missing".to_owned()),
        "{bilingual_res}"
    );

    let mut regional = semantic_base(&span);
    for i in [1, 2] {
        regional[i]["payload"]["preferred_labels"] = json!([
            { "lang": "zh-CN", "label": format!("名称{i}") },
            { "lang": "en", "label": format!("Name {i}") }
        ]);
    }
    let regional_res = propose_semantic(&f, "semantic-regional-lang", regional);
    assert_eq!(regional_res["status"], "staged", "{regional_res}");
    assert!(
        codes(&regional_res).contains(&"label_lang_missing".to_owned()),
        "{regional_res}"
    );

    let mut duplicates = semantic_base(&span);
    duplicates.push(json!({
        "local_ref": "e.theory2",
        "kind": "semantic_entity",
        "op": "create",
        "payload": {
            "semantic_kind": "theory",
            "preferred_labels": [{ "lang": "en", "label": "Sequences" }],
            "aliases": ["实 数 列"]
        }
    }));
    duplicates.push(json!({
        "local_ref": "e.mct2",
        "kind": "semantic_entity",
        "op": "create",
        "payload": {
            "semantic_kind": "concept",
            "home_theory": "$new:e.theory",
            "preferred_labels": [{ "lang": "en", "label": "Monotone limits" }],
            "mathlib_baseline": { "decl": "tendsto_atTop_ciSup", "status": "unchecked" }
        }
    }));
    let duplicate_res = propose_semantic(&f, "semantic-duplicates", duplicates);
    assert_eq!(duplicate_res["status"], "staged", "{duplicate_res}");
    let duplicate_codes = codes(&duplicate_res);
    assert!(
        duplicate_codes.contains(&"possible_duplicate_name".to_owned()),
        "{duplicate_res}"
    );
    assert!(
        duplicate_codes.contains(&"duplicate_mathlib_decl".to_owned()),
        "{duplicate_res}"
    );

    let mut formula_theory = semantic_base(&span);
    formula_theory[1]["payload"]["preferred_labels"] =
        json!([{ "lang": "zh", "label": "递推 a_{n+1} = 3n + 1" }]);
    let formula_res = propose_semantic(&f, "semantic-formula-theory", formula_theory);
    assert_eq!(formula_res["status"], "staged", "{formula_res}");
    assert!(
        codes(&formula_res).contains(&"theory_name_too_specific".to_owned()),
        "{formula_res}"
    );
}

#[test]
fn semantic_layer_proposals_block_with_contract_codes() {
    let f = fixture();
    let span = seed_source_span(&f.root, &f.markdown);
    type Mutate = fn(&mut Vec<Value>);
    let cases: Vec<(&str, Mutate, &str)> = vec![
        (
            "same-as",
            |o| o[3]["payload"]["relation"] = json!("same_as"),
            "same_as_forbidden",
        ),
        (
            "bad-relation",
            |o| o[3]["payload"]["relation"] = json!("restricts"),
            "invalid_relation",
        ),
        (
            "accepted-status",
            |o| o[3]["payload"]["status"] = json!("accepted"),
            "forbidden_alignment_status",
        ),
        (
            "paid-debt",
            |o| o[4]["payload"]["status"] = json!("paid"),
            "forbidden_debt_status",
        ),
        (
            "confirmed-baseline",
            |o| o[2]["payload"]["mathlib_baseline"]["status"] = json!("confirmed"),
            "forbidden_baseline_status",
        ),
        (
            "trust-claim",
            |o| o[2]["payload"]["trust"] = json!({ "alignment": "accepted" }),
            "forbidden_trust_claim",
        ),
        (
            "bare-ref",
            |o| o[3]["payload"]["target"] = json!("e.mct"),
            "dangling_new_ref",
        ),
        (
            "target-is-source",
            |o| o[3]["payload"]["target"] = json!("$new:u1"),
            "invalid_reference_kind",
        ),
        (
            "missing-home",
            |o| {
                o[2]["payload"]
                    .as_object_mut()
                    .unwrap()
                    .remove("home_theory");
            },
            "missing_required_field",
        ),
        (
            "no-evidence",
            |o| o[3]["payload"]["evidence_spans"] = json!([]),
            "missing_required_field",
        ),
    ];
    for (name, mutate, expected) in cases {
        let mut objects = semantic_base(&span);
        mutate(&mut objects);
        let result = propose_semantic(&f, &format!("semantic-{name}"), objects);
        assert_eq!(result["status"], "blocked", "{name}: {result}");
        assert!(
            codes(&result).contains(&expected.to_owned()),
            "{name}: expected {expected}, got {result}"
        );
    }
}

// ------------------------------------------------ EMIR fixture (S11)

fn emir_fixture_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/emir/fibonacci-two-books")
}

/// Rewrites every fixture-computed id the earlier change sets staged into
/// the id this workspace actually staged (the fixture ids are derived from
/// the fixture's own investigation id).
fn remap_ids(value: &mut Value, ids: &std::collections::BTreeMap<String, String>) {
    match value {
        Value::String(text) => {
            if let Some(actual) = ids.get(text.as_str()) {
                *text = actual.clone();
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| remap_ids(item, ids)),
        Value::Object(map) => map.values_mut().for_each(|item| remap_ids(item, ids)),
        _ => {}
    }
}

#[test]
fn emir_fixture_change_sets_all_stage_in_order() {
    let dir = emir_fixture_dir();
    let objects: Value =
        serde_json::from_slice(&std::fs::read(dir.join("objects.json")).unwrap()).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("ws");
    let mut pool = ArtifactPool::create(&root).unwrap();
    for artifact in objects["artifacts"].as_object().unwrap().values() {
        let file = artifact["file"].as_str().unwrap();
        let bytes = std::fs::read(dir.join(file)).unwrap();
        let id = import(
            &mut pool,
            bytes,
            "text/markdown",
            std::path::Path::new(file)
                .file_name()
                .unwrap()
                .to_str()
                .unwrap(),
            None,
        );
        assert_eq!(
            id, artifact["artifact_id"],
            "content-addressed artifact id of {file}"
        );
    }
    drop(pool);
    let workspace = McpWorkspace::open(&root)
        .unwrap()
        .with_round(Some("placeholder".into()))
        .with_capability_runner(Box::new(NothingInstalled));
    let server = McpServer::new(workspace);
    let initial_objects = map_object_count(&root);

    let mut ids = std::collections::BTreeMap::new();
    let mut targets = Vec::new();
    for change_set in objects["change_sets"].as_array().unwrap() {
        let mut proposed = change_set["proposed_objects"].clone();
        remap_ids(&mut proposed, &ids);
        let mut relations = change_set["proposed_relations"].clone();
        remap_ids(&mut relations, &ids);
        let (result, is_error) = call(
            &server,
            "propose_changes",
            json!({
                "request_id": change_set["request_id"],
                "rationale": change_set["rationale"],
                "target_object": change_set["target_object"],
                "proposed_objects": proposed,
                "proposed_relations": relations,
            }),
        );
        assert!(!is_error, "{}: {result}", change_set["request_id"]);
        assert_eq!(
            result["status"], "staged",
            "{}: {result}",
            change_set["request_id"]
        );
        assert!(
            !codes(&result)
                .iter()
                .any(|code| code == "same_as_forbidden"),
            "{result}"
        );
        let expected = change_set["staged_ids"].as_object().unwrap();
        for (local_ref, fixture_id) in expected {
            let actual = result["staged_ids"][local_ref]
                .as_str()
                .unwrap_or_else(|| panic!("{local_ref} not staged: {result}"));
            let prefix = fixture_id.as_str().unwrap().rsplit_once('/').unwrap().0;
            assert!(actual.starts_with(prefix), "{local_ref}: {actual}");
            ids.insert(fixture_id.as_str().unwrap().to_owned(), actual.to_owned());
        }
        targets.push(change_set["target_object"].as_str().unwrap().to_owned());
    }
    assert_eq!(
        targets,
        [
            "jia.u.sec",
            "yi.u.sec",
            "e.fib",
            "e.qpow",
            "e.cassini",
            "e.puzzle"
        ]
    );
    // Staging never touches the accepted map.
    assert_eq!(map_object_count(&root), initial_objects);

    // Search with scope=accepted sees no semantic objects yet; scope=investigation
    // finds the staged theory and shared objects by labels, aliases and mathlib name.
    let (accepted_search, err) = call(
        &server,
        "workspace.search",
        json!({ "query": "Cassini", "scope": "accepted" }),
    );
    assert!(!err);
    assert_eq!(accepted_search["scope"], "accepted");
    assert_eq!(accepted_search["total"], 0);

    let (theory_search, err) = call(
        &server,
        "workspace.search",
        json!({ "query": "线性递推", "kinds": ["theory"], "scope": "investigation" }),
    );
    assert!(!err);
    assert_eq!(theory_search["scope"], "investigation");
    let theory_id = ids
        .iter()
        .find_map(|(_, actual)| {
            let (node, _) = call(
                &server,
                "graph.get",
                json!({ "node_id": actual, "scope": "investigation" }),
            );
            (node["node"]["semantic_kind"] == "theory").then(|| actual.clone())
        })
        .expect("staged theory");
    assert_eq!(theory_search["groups"][0]["kind"], "theory");
    assert_eq!(theory_search["groups"][0]["hits"][0]["id"], theory_id);

    let (entity_search, err) = call(
        &server,
        "workspace.search",
        json!({
            "query": "fib_succ_mul_fib_pred",
            "kinds": ["semantic_entity"],
            "scope": "investigation"
        }),
    );
    assert!(!err);
    assert_eq!(entity_search["groups"][0]["kind"], "semantic_entity");
    let cassini_id = entity_search["groups"][0]["hits"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // graph.get returns semantic payload details and edge_summary (not unsupported).
    let (got, err) = call(
        &server,
        "graph.get",
        json!({ "node_id": cassini_id, "scope": "investigation" }),
    );
    assert!(!err);
    assert_eq!(got["node"]["kind"], "semantic_entity");
    assert_eq!(got["node"]["semantic_kind"], "declaration");
    assert_eq!(got["node"]["semantic"]["home_theory"], theory_id);
    assert!(
        got["node"]["edge_summary"]["aligns"]["in"]
            .as_u64()
            .unwrap()
            >= 2
    );
    assert_eq!(got["node"]["edge_summary"]["in_theory"]["out"], 1);

    // graph.neighborhood traverses aligns, in_theory and debt_on when requested.
    let (hood, err) = call(
        &server,
        "graph.neighborhood",
        json!({
            "node_id": cassini_id,
            "depth": 1,
            "direction": "both",
            "edge_types": ["aligns", "in_theory", "debt_on"],
            "scope": "investigation"
        }),
    );
    assert!(!err, "{hood}");
    assert_eq!(hood["status"], "ok");
    let kinds: Vec<&str> = hood["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n["kind"].as_str())
        .collect();
    assert!(kinds.contains(&"semantic_entity"), "{hood}");
    assert!(kinds.contains(&"source_unit"), "{hood}");
    assert!(kinds.contains(&"debt"), "{hood}");
}

#[test]
fn user_ask_persists_pending_question_and_blocks_same_round_propose_changes() {
    let body = "{7}----------------\n\n习题 8 求证组合恒等式。\n";
    let (_dir, root, _pdf, markdown) = canonical_book(10, 7, 7, body);

    // 1. Unbound round is rejected with round_not_bound.
    let unbound = book_server(&root, None);
    let (err, is_error) = call(&unbound, "user.ask", json!({ "question": "指哪一章？" }));
    assert!(is_error, "{err}");
    assert_eq!(err["error"]["code"], "forbidden");
    assert_eq!(err["error"]["details"]["reason"], "round_not_bound");

    // 2. Argument validation rejects empty question, 1 option, and duplicate options.
    let round1 = book_server(&root, Some("round-ask-1"));
    for bad in [
        json!({ "question": "   " }),
        json!({ "question": "选哪个？", "options": ["仅一项"] }),
        json!({ "question": "选哪个？", "options": ["第一章", "第一章"] }),
    ] {
        let (bad_res, bad_err) = call(&round1, "user.ask", bad.clone());
        assert!(bad_err, "expected error for {bad}: {bad_res}");
        assert_eq!(bad_res["error"]["code"], "invalid_arg");
    }

    // 3. Valid user.ask persists a pending row and returns end_turn immediately.
    let ask_args = json!({
        "question": "习题 8 提到的“母函数方法”是否要升格为独立题型，还是直接连向已有定理？",
        "options": [
            "升格为独立题型（problem_schema）",
            "仅建立来源层应用关系（source_relation）"
        ],
        "ink_requested": true
    });
    let (asked, is_error) = call(&round1, "user.ask", ask_args.clone());
    assert!(!is_error, "{asked}");
    assert_eq!(asked["status"], "ok");
    assert_eq!(asked["state"], "pending");
    assert_eq!(asked["next"], "end_turn");
    let question_id = asked["question_id"].as_str().unwrap().to_owned();
    assert!(question_id.starts_with("mathscape:question/"));

    // Exact replay in the same round is idempotent.
    let (replayed, is_error) = call(&round1, "user.ask", ask_args);
    assert!(!is_error, "{replayed}");
    assert_eq!(replayed, asked);

    // 4. A second distinct user.ask in the same round is forbidden (`awaiting_user`).
    let (second_ask, is_error) = call(
        &round1,
        "user.ask",
        json!({ "question": "顺便确认一下第三题？" }),
    );
    assert!(is_error, "{second_ask}");
    assert_eq!(second_ask["error"]["code"], "forbidden");
    assert_eq!(second_ask["error"]["details"]["reason"], "awaiting_user");

    // 5. Calling propose_changes in the same round after user.ask is forbidden (`awaiting_user`).
    let (found, _) = call(
        &round1,
        "material.locate",
        json!({ "artifact_id": markdown, "quote": "习题 8 求证组合恒等式。" }),
    );
    let proposal = json!({
        "request_id": "req-after-ask",
        "rationale": "【题型提炼】登记习题 8",
        "proposed_objects": [
            { "local_ref": "s", "kind": "source_span", "op": "create", "payload": {
                "artifact_id": markdown, "md_byte_range": found["md_byte_range"],
                "granularity": "page", "quote": "习题 8 求证组合恒等式。" }},
            { "local_ref": "u", "kind": "source_unit", "op": "create", "payload": {
                "kind": "problem", "display_title": "习题 8", "parent": null,
                "source_spans": ["$new:s"], "completeness": "complete" }}
        ]
    });
    let (blocked_prop, is_error) = call(&round1, "propose_changes", proposal.clone());
    assert!(is_error, "{blocked_prop}");
    assert_eq!(blocked_prop["error"]["code"], "forbidden");
    assert_eq!(blocked_prop["error"]["details"]["reason"], "awaiting_user");

    // Verify the row is persisted in SQLite under `sandbox:book`.
    let store = SqliteArtifactStore::open(&root.join("mathscape.sqlite3")).unwrap();
    let pending = store.list_pending_questions("sandbox:book", true).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].question_id, question_id);
    assert!(pending[0].ink_requested);
    drop(store);

    // 6. Once the next round starts (`round-ask-2`), propose_changes succeeds cleanly.
    let round2 = book_server(&root, Some("round-ask-2"));
    let (staged, is_error) = call(&round2, "propose_changes", proposal);
    assert!(!is_error, "{staged}");
    assert_eq!(staged["status"], "staged", "{staged}");
}

fn emir_gf_fixture_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/emir/generating-functions-two-books")
}

#[test]
fn stage2_generating_functions_fixture_stages_searches_and_bridges_representations() {
    let dir = emir_gf_fixture_dir();
    let objects: Value =
        serde_json::from_slice(&std::fs::read(dir.join("objects.json")).unwrap()).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("ws");
    let mut pool = ArtifactPool::create(&root).unwrap();
    for artifact in objects["artifacts"].as_object().unwrap().values() {
        let file = artifact["file"].as_str().unwrap();
        let bytes = std::fs::read(dir.join(file)).unwrap();
        let id = import(
            &mut pool,
            bytes,
            "text/markdown",
            std::path::Path::new(file)
                .file_name()
                .unwrap()
                .to_str()
                .unwrap(),
            None,
        );
        assert_eq!(id, artifact["artifact_id"], "artifact id of {file}");
    }
    drop(pool);
    let workspace = McpWorkspace::open(&root)
        .unwrap()
        .with_round(Some("gf-round-1".into()))
        .with_capability_runner(Box::new(NothingInstalled));
    let server = McpServer::new(workspace);

    let mut ids = std::collections::BTreeMap::new();
    let mut by_local = std::collections::BTreeMap::new();
    for change_set in objects["change_sets"].as_array().unwrap() {
        let mut proposed = change_set["proposed_objects"].clone();
        remap_ids(&mut proposed, &ids);
        let mut relations = change_set["proposed_relations"].clone();
        remap_ids(&mut relations, &ids);
        let (result, is_error) = call(
            &server,
            "propose_changes",
            json!({
                "request_id": change_set["request_id"],
                "rationale": change_set["rationale"],
                "target_object": change_set["target_object"],
                "proposed_objects": proposed,
                "proposed_relations": relations,
            }),
        );
        assert!(!is_error, "{}: {result}", change_set["request_id"]);
        assert_eq!(
            result["status"], "staged",
            "{}: {result}",
            change_set["request_id"]
        );
        let diag_codes = codes(&result);
        assert!(
            !diag_codes.contains(&"multi_target_change_set".to_owned()),
            "unexpected multi_target_change_set in {}: {result}",
            change_set["request_id"]
        );
        assert!(
            !diag_codes.contains(&"label_lang_missing".to_owned()),
            "unexpected label_lang_missing in {}: {result}",
            change_set["request_id"]
        );
        let expected = change_set["staged_ids"].as_object().unwrap();
        for (local_ref, fixture_id) in expected {
            let actual = result["staged_ids"][local_ref]
                .as_str()
                .unwrap_or_else(|| panic!("{local_ref} not staged: {result}"));
            let prefix = fixture_id.as_str().unwrap().rsplit_once('/').unwrap().0;
            assert!(actual.starts_with(prefix), "{local_ref}: {actual}");
            ids.insert(fixture_id.as_str().unwrap().to_owned(), actual.to_owned());
            by_local.insert(local_ref.clone(), actual.to_owned());
        }
    }

    let r_fps_id = by_local["r.fps"].clone();
    let rb_yi_fps_id = by_local["rb.yi.fps"].clone();
    let e_geom_fin_id = by_local["e.geom_fin"].clone();
    let jia_sec_id = by_local["jia.u.sec"].clone();
    let yi_sec_id = by_local["yi.u.sec"].clone();

    // 1. workspace.search finds staged RepresentationCore by mathlib_baseline.decl.
    let (rep_search, err) = call(
        &server,
        "workspace.search",
        json!({
            "query": "PowerSeries",
            "kinds": ["representation_core"],
            "scope": "investigation"
        }),
    );
    assert!(!err, "{rep_search}");
    assert_eq!(rep_search["groups"][0]["kind"], "representation_core");
    assert_eq!(rep_search["groups"][0]["hits"][0]["id"], r_fps_id);

    // 2. graph.get resolves RepresentationCore, RepresentationBinding, and multi-branch SemanticEntity.
    let (got_core, err) = call(
        &server,
        "graph.get",
        json!({ "node_id": r_fps_id, "scope": "investigation" }),
    );
    assert!(!err, "{got_core}");
    assert_eq!(got_core["node"]["kind"], "representation_core");
    assert_eq!(
        got_core["node"]["edge_summary"]["binds_representation"]["in"],
        2
    );
    assert_eq!(got_core["node"]["edge_summary"]["in_theory"]["out"], 1);
    assert_eq!(got_core["node"]["edge_summary"]["of_concept"]["out"], 1);
    // Debt hung on rb.yi.fps attaches visually to r.fps!
    assert_eq!(got_core["node"]["edge_summary"]["debt_on"]["in"], 1);

    let (got_binding, err) = call(
        &server,
        "graph.get",
        json!({ "node_id": rb_yi_fps_id, "scope": "investigation" }),
    );
    assert!(!err, "{got_binding}");
    assert_eq!(got_binding["node"]["kind"], "relation");
    assert_eq!(got_binding["node"]["relation"], "binds_representation");
    assert_eq!(
        got_binding["node"]["semantic"]["symbol_map"][0]["local_symbol"],
        "g(t)"
    );

    let (got_geom, err) = call(
        &server,
        "graph.get",
        json!({ "node_id": e_geom_fin_id, "scope": "investigation" }),
    );
    assert!(!err, "{got_geom}");
    assert_eq!(
        got_geom["node"]["semantic"]["declaration"]["branches"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // 3. Default heuristic 2-hop neighborhood bridges Book A's section across shared R to Book B's section!
    let (hood, err) = call(
        &server,
        "graph.neighborhood",
        json!({
            "node_id": jia_sec_id,
            "depth": 2,
            "preset": "heuristic",
            "scope": "investigation"
        }),
    );
    assert!(!err, "{hood}");
    let reached: Vec<&str> = hood["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n["id"].as_str())
        .collect();
    assert!(
        reached.contains(&r_fps_id.as_str()),
        "expected r.fps in neighborhood: {hood}"
    );
    assert!(
        reached.contains(&yi_sec_id.as_str()),
        "expected Book B section reached via shared R in depth=2: {hood}"
    );

    // 4. Negative & review diagnostic checks in a follow-up proposal:
    //    - bad guard ref -> invalid_guard_ref
    //    - bad target_branches -> invalid_branch_ref
    //    - duplicate local symbol -> duplicate_local_symbol
    let (bad_guard, err) = call(
        &server,
        "propose_changes",
        json!({
            "request_id": "gf-bad-guard",
            "rationale": "bad guard ref check",
            "proposed_objects": [{
                "local_ref": "e.bad",
                "kind": "semantic_entity",
                "op": "create",
                "payload": {
                    "semantic_kind": "declaration",
                    "home_theory": by_local["e.theory"],
                    "preferred_labels": [
                        { "lang": "zh", "label": "坏守卫测试" },
                        { "lang": "en", "label": "Bad guard test" }
                    ],
                    "declaration": {
                        "declaration_kind": "theorem",
                        "guards": [{ "guard_id": "g1", "predicate": { "text": "$x > 0$" } }],
                        "branches": [{
                            "branch_id": "b1",
                            "guards": ["nonexistent_guard"],
                            "conclusion": { "text": "$x > 0$" }
                        }]
                    }
                }
            }]
        }),
    );
    assert!(!err);
    assert_eq!(bad_guard["status"], "blocked", "{bad_guard}");
    assert!(
        codes(&bad_guard).contains(&"invalid_guard_ref".to_owned()),
        "{bad_guard}"
    );

    let (bad_branch, err) = call(
        &server,
        "propose_changes",
        json!({
            "request_id": "gf-bad-branch-align",
            "rationale": "bad target_branches check",
            "proposed_objects": [{
                "local_ref": "a.bad",
                "kind": "alignment",
                "op": "create",
                "payload": {
                    "source": by_local["yi.u.prop"],
                    "target": e_geom_fin_id,
                    "relation": "specializes",
                    "source_context": { "dialect_scope": by_local["ds.yi"] },
                    "target_branches": ["missing_branch"],
                    "evidence_spans": [by_local["yi.s.prop"]],
                    "status": "retrieved_candidate"
                }
            }]
        }),
    );
    assert!(!err);
    assert_eq!(bad_branch["status"], "blocked", "{bad_branch}");
    assert!(
        codes(&bad_branch).contains(&"invalid_branch_ref".to_owned()),
        "{bad_branch}"
    );

    let (warn_branch, err) = call(
        &server,
        "propose_changes",
        json!({
            "request_id": "gf-warn-branch-coverage",
            "rationale": "unspecified branch coverage warn check",
            "target_object": e_geom_fin_id,
            "proposed_objects": [{
                "local_ref": "a.warn",
                "kind": "alignment",
                "op": "create",
                "payload": {
                    "source": by_local["yi.u.rem"],
                    "target": e_geom_fin_id,
                    "relation": "expresses",
                    "source_context": { "dialect_scope": by_local["ds.yi"] },
                    "evidence_spans": [by_local["yi.s.rem"]],
                    "status": "retrieved_candidate"
                }
            }]
        }),
    );
    assert!(!err);
    assert_eq!(warn_branch["status"], "staged", "{warn_branch}");
    assert!(
        codes(&warn_branch).contains(&"branch_coverage_unspecified".to_owned()),
        "{warn_branch}"
    );
}

#[test]
fn proposals_serve_user_inquiries_or_leave_exploration_records() {
    use mathscape_store_sqlite::{InquiryMode, NewInquiry};

    let f = fixture();
    let server = McpServer::new(
        McpWorkspace::open(&f.root)
            .unwrap()
            .with_round(Some("round-inq".into()))
            .with_investigation(Some("sandbox:inquiry".into())),
    );
    let (empty, is_error) = call(&server, "inquiry.list", json!({}));
    assert!(!is_error, "{empty}");
    assert_eq!(empty["total"], 0);

    let inquiry_id = "mathscape:inquiry/lemma";
    SqliteArtifactStore::open(&f.root.join("mathscape.sqlite3"))
        .unwrap()
        .create_inquiry(
            inquiry_id,
            &NewInquiry {
                text: "单调有界为什么一定收敛？".into(),
                refined_text: None,
                mode: InquiryMode::Unblock,
                parent_id: None,
                anchors: vec![],
            },
            "mathscape-desktop-user",
            "2026-12-09T10:00:00Z",
        )
        .unwrap();

    let span = seed_source_span(&f.root, &f.markdown);
    let propose = |request_id: &str, serves: Option<Value>| {
        let mut args = json!({
            "request_id": request_id,
            "rationale": "【来源锚定】登记引理",
            "proposed_objects": [{"local_ref": "u1", "kind": "source_unit", "op": "create", "payload": {
                "kind": "statement", "display_title": "引理", "parent": null,
                "source_spans": [span.clone()], "completeness": "complete"
            }}]
        });
        if let Some(serves) = serves {
            args["serves"] = serves;
        }
        call(&server, "propose_changes", args)
    };
    let codes = |result: &Value| -> Vec<String> {
        result["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["code"].as_str().unwrap().to_owned())
            .collect()
    };

    let (served, is_error) = propose("serves-inquiry", Some(json!([inquiry_id])));
    assert!(!is_error, "{served}");
    assert_eq!(served["status"], "staged", "{served}");
    assert_eq!(served["serves"], json!([inquiry_id]));
    assert!(!codes(&served).contains(&"serves_unspecified".to_owned()));

    let (unknown, is_error) = propose("serves-unknown", Some(json!(["mathscape:inquiry/nope"])));
    assert!(!is_error, "{unknown}");
    assert_eq!(unknown["status"], "blocked", "{unknown}");
    assert!(codes(&unknown).contains(&"unknown_inquiry".to_owned()));

    let (unspecified, is_error) = propose("serves-missing", None);
    assert!(!is_error, "{unspecified}");
    assert_eq!(unspecified["status"], "staged", "{unspecified}");
    assert_eq!(unspecified["serves"], "exploration");
    assert!(codes(&unspecified).contains(&"serves_unspecified".to_owned()));

    let (_, is_error) = call(
        &server,
        "propose_changes",
        json!({"request_id": "serves-bad", "rationale": "x", "serves": "everything"}),
    );
    assert!(is_error, "serves must be ids or \"exploration\"");

    let (listed, is_error) = call(&server, "inquiry.list", json!({}));
    assert!(!is_error, "{listed}");
    assert_eq!(listed["total"], 1);
    assert_eq!(listed["inquiries"][0]["mode"], "unblock");
    assert_eq!(
        listed["inquiries"][0]["serving_change_sets"],
        json!([served["change_set_id"]])
    );
    assert_eq!(listed["unattached_explorations"], 1);
    assert_eq!(listed["inquiries"][0]["receipts"], json!([]));

    // The user's receipts and self-assessment are listed, read-only.
    {
        use mathscape_store_sqlite::{NewReceipt, ReceiptForm, ReceiptSource, SelfAssessment};
        let mut store = SqliteArtifactStore::open(&f.root.join("mathscape.sqlite3")).unwrap();
        for (id, assessment) in [
            ("r-live", SelfAssessment::Partly),
            ("r-gone", SelfAssessment::NotYet),
        ] {
            store
                .create_inquiry_receipt(
                    id,
                    &NewReceipt {
                        inquiry_id: inquiry_id.into(),
                        form: ReceiptForm::ExplainBack,
                        body: "上确界存在，数列被它从下方逼近。".repeat(60),
                        source: ReceiptSource::Typed,
                        covers: vec![],
                        covered_objects: vec![],
                        referenced_shelf_paths: vec![],
                        self_assessment: Some(assessment),
                    },
                    "mathscape-desktop-user",
                    "2026-12-10T10:00:00Z",
                )
                .unwrap();
        }
        store
            .withdraw_inquiry_receipt("r-gone", "2026-12-10T10:01:00Z")
            .unwrap();
        // An older receipt with a whole change set, plus an object-level cover.
        rusqlite::Connection::open(f.root.join("mathscape.sqlite3"))
            .unwrap()
            .execute(
                "UPDATE inquiry_receipts SET covers_json = ?1, covered_objects_json = ?2
                 WHERE receipt_id = 'r-live'",
                rusqlite::params![
                    json!([served["change_set_id"]]).to_string(),
                    json!([{ "object_id": "obj-a", "revision_id": "rev-1" }]).to_string()
                ],
            )
            .unwrap();
    }
    let (listed, is_error) = call(&server, "inquiry.list", json!({}));
    assert!(!is_error, "{listed}");
    let receipts = listed["inquiries"][0]["receipts"].as_array().unwrap();
    assert_eq!(receipts.len(), 1, "withdrawn receipts are not listed");
    assert_eq!(receipts[0]["receipt_id"], "r-live");
    assert_eq!(receipts[0]["form"], "explain_back");
    assert_eq!(receipts[0]["self_assessment"], "partly");
    assert_eq!(receipts[0]["body_truncated"], true);
    assert_eq!(
        receipts[0]["covers_change_sets"],
        json!([served["change_set_id"]])
    );
    assert_eq!(
        receipts[0]["covers_objects"],
        json!([{ "object_id": "obj-a", "revision_id": "rev-1" }])
    );
}

#[test]
fn curation_requests_wait_for_the_user_and_rounds_stay_inside_the_approved_scope() {
    use mathscape_store_sqlite::{CurationState, InquiryMode, NewInquiry};

    let f = fixture();
    let server = McpServer::new(
        McpWorkspace::open(&f.root)
            .unwrap()
            .with_round(Some("round-cur".into()))
            .with_investigation(Some("sandbox:cur".into())),
    );
    SqliteArtifactStore::open(&f.root.join("mathscape.sqlite3"))
        .unwrap()
        .create_inquiry(
            "mathscape:inquiry/attn",
            &NewInquiry {
                text: "注意力为什么除以根号 d？".into(),
                refined_text: None,
                mode: InquiryMode::Unblock,
                parent_id: None,
                anchors: vec![],
            },
            "mathscape-desktop-user",
            "t0",
        )
        .unwrap();
    let outside = tempfile::tempdir().unwrap();
    let granted = tempfile::tempdir().unwrap();
    std::fs::write(granted.path().join("attn.py"), "scale = d ** -0.5\n").unwrap();
    std::fs::write(granted.path().join("notes.md"), "# Notes\n").unwrap();
    std::fs::write(granted.path().join("tool.exe"), "MZ").unwrap();
    std::fs::write(outside.path().join("secret.py"), "x = 1\n").unwrap();
    let root = granted.path().display().to_string();

    // Without a curation round, ingest.propose is refused.
    let (refused, is_error) = call(&server, "ingest.propose", json!({ "items": [] }));
    assert!(is_error, "{refused}");
    assert_eq!(
        refused["error"]["details"]["reason"],
        "not_a_curation_round"
    );

    let (asked, is_error) = call(
        &server,
        "curation.request",
        json!({
            "reason": "读用户 notebook 里的 attention 实现",
            "inquiry_id": "mathscape:inquiry/attn",
            "roots": [root],
        }),
    );
    assert!(!is_error, "{asked}");
    assert_eq!(asked["state"], "pending");
    assert_eq!(asked["next"], "end_turn");
    let request_id = asked["request_id"].as_str().unwrap().to_owned();
    let (again, is_error) = call(
        &server,
        "curation.request",
        json!({ "reason": "再要一次", "roots": ["/tmp"] }),
    );
    assert!(is_error, "{again}");
    assert_eq!(again["error"]["details"]["reason"], "awaiting_user");
    let (no_net, is_error) = call(
        &server,
        "curation.request",
        json!({ "reason": "x", "urls": ["https://example.org"] }),
    );
    assert!(is_error, "URLs need network: {no_net}");

    // The user approves; Desktop starts the round bound to the request.
    {
        let mut store = SqliteArtifactStore::open(&f.root.join("mathscape.sqlite3")).unwrap();
        store
            .approve_curation_request(&request_id, None, 3, 1024, "t1")
            .unwrap();
        store
            .set_curation_run_state(&request_id, CurationState::Running, None, None, None, "t2")
            .unwrap();
    }
    let round = McpServer::new(
        McpWorkspace::open(&f.root)
            .unwrap()
            .with_investigation(Some("sandbox:cur".into()))
            .with_curation_request(Some(request_id.clone())),
    );
    let (nested, is_error) = call(
        &round,
        "curation.request",
        json!({ "reason": "x", "roots": [root] }),
    );
    assert!(is_error, "{nested}");
    let file = |name: &str| granted.path().join(name).display().to_string();
    let (listed, is_error) = call(
        &round,
        "ingest.propose",
        json!({ "items": [
            { "kind": "file", "path": file("attn.py"), "reason": "缩放因子在这里", "focus": "第 1 行" },
            { "kind": "file", "path": file("notes.md"), "reason": "用户的笔记" },
            { "kind": "file", "path": file("tool.exe"), "reason": "x" },
            { "kind": "file", "path": outside.path().join("secret.py").display().to_string(), "reason": "x" },
            { "kind": "file", "path": format!("{root}/../secret.py"), "reason": "x" },
            { "kind": "url", "url": "https://example.org", "reason": "x" },
            { "kind": "file", "path": file("attn.py"), "reason": "again" }
        ] }),
    );
    assert!(!is_error, "{listed}");
    let codes: Vec<&str> = listed["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        vec![
            "unsupported_type",
            "outside_approved_roots",
            "path_not_found",
            "network_not_approved",
            "duplicate"
        ]
    );
    let items = listed["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["media"], "text");
    assert_eq!(items[1]["media"], "markdown");

    // Structured dossier persists alongside items and remaps indices cleanly.
    let (with_dossier, is_error) = call(
        &round,
        "ingest.propose",
        json!({
            "items": [
                { "kind": "file", "path": file("tool.exe"), "reason": "bad" },
                { "kind": "file", "path": file("attn.py"), "reason": "scale = d ** -0.5" },
                { "kind": "file", "path": file("notes.md"), "reason": "推导说明" }
            ],
            "dossier": {
                "premise_note": "缩放针对点积方差而非 L2 范数",
                "sections": [
                    { "sub_question": "代码里怎么缩放？", "item_indices": [1, 2, 99], "reading_note": "先看 attn.py 再对照 notes.md" }
                ],
                "gaps": ["未包含消融实验数据"],
                "follow_up_questions": [
                    { "question": "RMSNorm 下是否仍需要缩放？", "reason": "对比现代架构变体" }
                ]
            }
        }),
    );
    assert!(!is_error, "{with_dossier}");
    assert_eq!(
        with_dossier["dossier"]["sections"][0]["item_indices"],
        json!([0, 1])
    );
    assert!(
        with_dossier["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "dossier_invalid_item_index")
    );
    let saved_req = SqliteArtifactStore::open(&f.root.join("mathscape.sqlite3"))
        .unwrap()
        .get_curation_request(&request_id)
        .unwrap()
        .unwrap();
    let saved_dossier = saved_req.dossier.expect("dossier persisted");
    assert_eq!(
        saved_dossier.premise_note.as_deref(),
        Some("缩放针对点积方差而非 L2 范数")
    );
    assert_eq!(saved_dossier.sections[0].item_indices, vec![0, 1]);
    assert_eq!(saved_dossier.gaps, vec!["未包含消融实验数据".to_owned()]);
    assert_eq!(saved_dossier.follow_up_questions.len(), 1);
}

#[test]
fn slice_g_shelf_search_grep_and_focused_inquiry_archiving() {
    use mathscape_store_sqlite::{
        CurationItemKind, CurationMedia, CurationOrigin, CurationState, InquiryMode,
        NewCurationItem, NewCurationRequest, NewInquiry, ShelvedFile,
    };

    let f = fixture();
    let inquiry_id = "mathscape:inquiry/sliceg01";
    {
        let mut store = SqliteArtifactStore::open(&f.root.join("mathscape.sqlite3")).unwrap();
        store
            .create_inquiry(
                inquiry_id,
                &NewInquiry {
                    text: "权重空间稀疏编辑为什么能修复循环？".into(),
                    refined_text: None,
                    mode: InquiryMode::Unblock,
                    parent_id: None,
                    anchors: vec![],
                },
                "mathscape-desktop-user",
                "2026-12-15T00:00:00Z",
            )
            .unwrap();
        let exp8_root = if cfg!(windows) {
            "C:/work/exp8"
        } else {
            "/work/exp8"
        };
        store
            .create_curation_request(
                "mathscape:curation/sliceg",
                "sandbox:s",
                CurationOrigin::User,
                &NewCurationRequest {
                    inquiry_id: Some(inquiry_id.into()),
                    roots: vec![exp8_root.into()],
                    urls: vec![],
                    queries: vec![],
                    network: false,
                    reason: "实验 8 日志".into(),
                },
                "mathscape-desktop-user",
                "2026-12-15T00:01:00Z",
            )
            .unwrap();
        store
            .approve_curation_request(
                "mathscape:curation/sliceg",
                None,
                10,
                1024 * 1024,
                "2026-12-15T00:01:01Z",
            )
            .unwrap();
        store
            .set_curation_run_state(
                "mathscape:curation/sliceg",
                CurationState::Running,
                Some("r-g"),
                None,
                None,
                "2026-12-15T00:01:02Z",
            )
            .unwrap();
        let items = store
            .replace_curation_items(
                "mathscape:curation/sliceg",
                &[NewCurationItem {
                    kind: CurationItemKind::File,
                    locator: format!("{exp8_root}/trajectory.md"),
                    media: CurationMedia::Markdown,
                    byte_size: Some(256),
                    reason: "记录稀疏列更新".into(),
                    focus: Some("outer(u, mask64)".into()),
                }],
                "2026-12-15T00:01:03Z",
            )
            .unwrap();
        store
            .set_curation_item_shelved(
                &items[0].item_id,
                &ShelvedFile {
                    shelf_path: "shelf/inq-sliceg01/local/exp8/trajectory.md".into(),
                    media: CurationMedia::Markdown,
                    byte_size: 80,
                    sha256: "abc".into(),
                    content_type: Some("text/markdown".into()),
                    title: Some("exp8 trajectory".into()),
                },
                "2026-12-15T00:01:04Z",
            )
            .unwrap();
        store
            .set_curation_index_shelf_path(
                "mathscape:curation/sliceg",
                Some("shelf/inq-sliceg01/INDEX.md"),
            )
            .unwrap();
    }

    let shelf_file = f.root.join("shelf/inq-sliceg01/local/exp8/trajectory.md");
    std::fs::create_dir_all(shelf_file.parent().unwrap()).unwrap();
    std::fs::write(
        &shelf_file,
        "# Experiment 8\nLine two has W = W0 - 6 * outer(u, mask64) update.\nDone.\n",
    )
    .unwrap();
    std::fs::write(
        f.root.join("shelf/inq-sliceg01/INDEX.md"),
        "# 问题资料导览\n参见 trajectory.md 里的 mask64 公式。\n",
    )
    .unwrap();

    // 1. workspace.search omits shelf by default, includes it when include_shelf=true.
    let (default_search, is_err) = call(
        &f.server,
        "workspace.search",
        json!({ "query": "trajectory" }),
    );
    assert!(!is_err, "{default_search}");
    assert_eq!(default_search["total"], 0);

    let (with_shelf, is_err) = call(
        &f.server,
        "workspace.search",
        json!({ "query": "trajectory", "include_shelf": true, "inquiry_id": inquiry_id }),
    );
    assert!(!is_err, "{with_shelf}");
    assert_eq!(with_shelf["total"], 1);
    assert_eq!(with_shelf["groups"][0]["kind"], "shelf");
    assert_eq!(
        with_shelf["groups"][0]["hits"][0]["target"]["shelf_path"],
        "shelf/inq-sliceg01/local/exp8/trajectory.md"
    );

    // 2. material.grep supports explicit shelf_paths and include_shelf=true.
    let (explicit_grep, is_err) = call(
        &f.server,
        "material.grep",
        json!({
            "shelf_paths": ["shelf/inq-sliceg01/local/exp8/trajectory.md"],
            "pattern": "mask64"
        }),
    );
    assert!(!is_err, "{explicit_grep}");
    assert_eq!(explicit_grep["status"], "ok");
    assert_eq!(explicit_grep["hits"].as_array().unwrap().len(), 1);
    assert_eq!(explicit_grep["hits"][0]["surface"], "shelf");
    assert_eq!(
        explicit_grep["hits"][0]["shelf_path"],
        "shelf/inq-sliceg01/local/exp8/trajectory.md"
    );
    assert_eq!(explicit_grep["hits"][0]["line_number"], 2);
    assert!(explicit_grep["hits"][0].get("artifact_id").is_none());

    let (include_grep, is_err) = call(
        &f.server,
        "material.grep",
        json!({
            "include_shelf": true,
            "inquiry_id": inquiry_id,
            "pattern": "mask64"
        }),
    );
    assert!(!is_err, "{include_grep}");
    assert_eq!(include_grep["hits"].as_array().unwrap().len(), 2);

    // Reject path traversal in shelf_paths.
    let (_traversal, is_err) = call(
        &f.server,
        "material.grep",
        json!({ "shelf_paths": ["shelf/../mathscape.sqlite3"], "pattern": "SQLite" }),
    );
    assert!(is_err);

    // 3. Focused inquiry live file auto-stamps inquiry_id on scene.propose and sketch.propose.
    let focus_file = f.root.join("focused-inquiry.txt");
    std::fs::write(&focus_file, format!("{inquiry_id}\n")).unwrap();
    let focused_server = McpServer::new(
        McpWorkspace::open(&f.root)
            .unwrap()
            .with_focused_inquiry_file(Some(focus_file)),
    );
    let (scene_res, is_err) = call(
        &focused_server,
        "scene.propose",
        json!({
            "scene": {
                "ir_version": "math_scene_ir v0",
                "kind": "matrix_stepper",
                "title": "稀疏列更新示意",
                "epistemic_status": "illustration",
                "caveats": ["示意用小矩阵，非形式证明"],
                "matrices": [
                    {
                        "id": "W",
                        "label": "W",
                        "role": "input",
                        "rows": [
                            [{ "latex": "1" }, { "latex": "0" }],
                            [{ "latex": "0" }, { "latex": "1" }]
                        ]
                    }
                ],
                "steps": [
                    { "id": "s1", "title": "初始权重", "caption": "原矩阵", "visible_matrices": ["W"] }
                ]
            }
        }),
    );
    assert!(!is_err, "{scene_res}");
    assert_eq!(scene_res["status"], "ok");
    assert_eq!(scene_res["scene"]["spec"]["inquiry_id"], inquiry_id);

    let (sketch_res, is_err) = call(
        &focused_server,
        "sketch.propose",
        json!({
            "title": "残差流二分图",
            "summary": "展示列向量写入残差流。",
            "html": "<div class=\"ms-card\">sketch</div>",
            "caveats": ["简化示意，非证明"]
        }),
    );
    assert!(!is_err, "{sketch_res}");
    assert_eq!(sketch_res["status"], "ok");
    assert_eq!(sketch_res["sketch"]["spec"]["inquiry_id"], inquiry_id);
}

#[test]
fn e1_shared_semantic_subclasses_stage_validate_search_and_project() {
    let f = fixture();
    let span = seed_source_span(&f.root, &f.markdown);

    // Seed a source-level statement unit so we can test negative cases
    // (source_unit rejected as proof.target_declaration or method_pattern.instance_refs).
    let (src_stage, err) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e1-seed-source",
            "rationale": "【来源锚定】用于校验局部与共享身份隔离",
            "proposed_objects": [{
                "local_ref": "u.stmt",
                "kind": "source_unit",
                "op": "create",
                "payload": {
                    "kind": "statement",
                    "display_title": "原书定理",
                    "parent": null,
                    "source_spans": [span],
                    "completeness": "complete"
                }
            }]
        }),
    );
    assert!(!err, "{src_stage}");
    assert_eq!(src_stage["status"], "staged", "{src_stage}");
    let u_stmt_id = src_stage["staged_ids"]["u.stmt"]
        .as_str()
        .unwrap()
        .to_owned();

    // 1. Valid E1 bundle: theory, concept, 2 declarations, mathematical_object,
    //    representation_core, proof (outline_only), and single-instance method_pattern.
    let (staged, err) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e1-valid-bundle",
            "rationale": "【概念/定理升格】验证 E1 三个新增共享子类与钩子 E-H2",
            "target_object": "e.method.ogf",
            "proposed_objects": [
                {
                    "local_ref": "e.theory",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "theory",
                        "preferred_labels": [
                            { "lang": "zh", "label": "线性递推与母函数" },
                            { "lang": "en", "label": "Linear recurrences and generating functions" }
                        ],
                        "aliases": ["OGF"]
                    }
                },
                {
                    "local_ref": "e.concept.seq",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "concept",
                        "home_theory": "$new:e.theory",
                        "preferred_labels": [
                            { "lang": "zh", "label": "递推数列" },
                            { "lang": "en", "label": "Recurrence sequence" }
                        ]
                    }
                },
                {
                    "local_ref": "e.decl.pow2_rec",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "declaration",
                        "home_theory": "$new:e.theory",
                        "preferred_labels": [
                            { "lang": "zh", "label": "2的幂递推定义" },
                            { "lang": "en", "label": "Powers of two recurrence" }
                        ],
                        "declaration": {
                            "declaration_kind": "definition",
                            "definiens": { "text": "$a_0 = 1,\\ a_{n+1} = 2 a_n$" }
                        }
                    }
                },
                {
                    "local_ref": "e.decl.pow2_closed",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "declaration",
                        "home_theory": "$new:e.theory",
                        "preferred_labels": [
                            { "lang": "zh", "label": "2的幂闭式公式" },
                            { "lang": "en", "label": "Closed form of powers of two" }
                        ],
                        "declaration": {
                            "declaration_kind": "theorem",
                            "statement": { "text": "$\\forall n \\in \\mathbb{N},\\ a_n = 2^n$" },
                            "uses_entities": ["$new:e.decl.pow2_rec"]
                        }
                    }
                },
                {
                    "local_ref": "e.obj.pow2",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "mathematical_object",
                        "home_theory": "$new:e.theory",
                        "preferred_labels": [
                            { "lang": "zh", "label": "公比为2的等比数列" },
                            { "lang": "en", "label": "Sequence of powers of two" }
                        ],
                        "mathematical_object": {
                            "concept": "$new:e.concept.seq",
                            "canonical_type": { "text": "$\\mathbb{N} \\to \\mathbb{Q}$" },
                            "defining_declaration": "$new:e.decl.pow2_rec",
                            "defining_properties": [{ "text": "$a_0 = 1$" }]
                        }
                    }
                },
                {
                    "local_ref": "r.fps",
                    "kind": "representation_core",
                    "op": "create",
                    "payload": {
                        "home_theory": "$new:e.theory",
                        "preferred_labels": [
                            { "lang": "zh", "label": "形式幂级数表示" },
                            { "lang": "en", "label": "Formal power series" }
                        ],
                        "carrier": { "text": "$\\mathbb{Q}[[x]]$" },
                        "represented_object": "$new:e.obj.pow2"
                    }
                },
                {
                    "local_ref": "e.proof.pow2_ogf",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "proof",
                        "home_theory": "$new:e.theory",
                        "preferred_labels": [
                            { "lang": "zh", "label": "普通母函数法证2的幂" },
                            { "lang": "en", "label": "OGF proof for powers of two" }
                        ],
                        "proof": {
                            "target_declaration": "$new:e.decl.pow2_closed",
                            "proof_strategy_kind": "generating_function",
                            "outline_steps": [
                                { "step_id": "s1", "summary": { "text": "设 $A(x)=\\sum_{n\\ge 0} a_n x^n$" } },
                                { "step_id": "s2", "summary": { "text": "移位求和得 $(1-2x)A(x)=1$" } }
                            ],
                            "uses_entities": ["$new:e.obj.pow2"]
                        }
                    }
                },
                {
                    "local_ref": "e.method.ogf",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "method_pattern",
                        "home_theory": "$new:e.theory",
                        "preferred_labels": [
                            { "lang": "zh", "label": "常系数线性递推母函数法" },
                            { "lang": "en", "label": "OGF method for linear recurrences" }
                        ],
                        "method_pattern": {
                            "applicability_guards": [{
                                "guard_id": "const_coeff",
                                "predicate": { "text": "有限阶常系数线性递推" }
                            }],
                            "input_contract": { "text": "递推关系与初值" },
                            "output_contract": { "text": "有理母函数及系数提取" },
                            "skeleton_steps": [
                                { "step_id": "encode", "summary": { "text": "编码为普通母函数" } }
                            ],
                            "instance_refs": ["$new:e.proof.pow2_ogf"],
                            "trigger_cues": [{ "text": "离散递推移位消项特征" }],
                            "uses_representations": ["$new:r.fps"]
                        }
                    }
                }
            ]
        }),
    );
    assert!(!err, "{staged}");
    assert_eq!(staged["status"], "staged", "{staged}");
    assert!(
        codes(&staged).contains(&"single_instance_method_pattern".to_owned()),
        "single-instance method should warn: {staged}"
    );
    let theory_id = staged["staged_ids"]["e.theory"]
        .as_str()
        .unwrap()
        .to_owned();
    let decl_closed_id = staged["staged_ids"]["e.decl.pow2_closed"]
        .as_str()
        .unwrap()
        .to_owned();
    let obj_id = staged["staged_ids"]["e.obj.pow2"]
        .as_str()
        .unwrap()
        .to_owned();
    let proof_id = staged["staged_ids"]["e.proof.pow2_ogf"]
        .as_str()
        .unwrap()
        .to_owned();
    let method_id = staged["staged_ids"]["e.method.ogf"]
        .as_str()
        .unwrap()
        .to_owned();

    // 2. Verify server-authored derived fields & synthetic edges via graph.get.
    let (got_proof, err) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": proof_id, "scope": "investigation" }),
    );
    assert!(!err, "{got_proof}");
    assert_eq!(
        got_proof["node"]["semantic"]["structural_completeness"],
        "outline_only"
    );
    assert_eq!(
        got_proof["node"]["edge_summary"]["proves_declaration"]["out"],
        1
    );
    assert_eq!(
        got_proof["node"]["edge_summary"]["instantiated_by"]["in"],
        1
    );

    let (got_obj, err) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": obj_id, "scope": "investigation" }),
    );
    assert!(!err, "{got_obj}");
    assert_eq!(got_obj["node"]["edge_summary"]["defined_by"]["out"], 1);
    assert_eq!(got_obj["node"]["edge_summary"]["of_concept"]["out"], 1);

    let (got_method, err) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": method_id, "scope": "investigation" }),
    );
    assert!(!err, "{got_method}");
    assert_eq!(
        got_method["node"]["semantic"]["promotion_status"],
        "candidate_single_instance"
    );
    assert_eq!(
        got_method["node"]["edge_summary"]["uses_representation"]["out"],
        1
    );

    // 3. workspace.search filters by semantic_kind and finds method_pattern by trigger_cues (E-H2).
    let (obj_search, err) = call(
        &f.server,
        "workspace.search",
        json!({
            "query": "2的幂",
            "kinds": ["semantic_entity"],
            "semantic_kind": "proof",
            "scope": "investigation"
        }),
    );
    assert!(!err, "{obj_search}");
    let hit_ids: Vec<&str> = obj_search["groups"][0]["hits"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|h| h["id"].as_str())
        .collect();
    assert_eq!(hit_ids, vec![proof_id.as_str()]);

    let (cue_search, err) = call(
        &f.server,
        "workspace.search",
        json!({
            "query": "移位消项",
            "semantic_kind": "method_pattern",
            "scope": "investigation"
        }),
    );
    assert!(!err, "{cue_search}");
    assert_eq!(cue_search["groups"][0]["hits"][0]["id"], method_id);

    // 4. Two proofs targeting the SAME declaration do NOT double-count to promote.
    let (same_decl, err) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e1-same-decl-method",
            "rationale": "【概念/定理升格】验证同定理双证不重复计入升格",
            "proposed_objects": [
                {
                    "local_ref": "e.proof.pow2_alt",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "proof",
                        "home_theory": theory_id,
                        "preferred_labels": [
                            { "lang": "zh", "label": "另一母函数写法" },
                            { "lang": "en", "label": "Alt OGF proof" }
                        ],
                        "proof": {
                            "target_declaration": decl_closed_id,
                            "proof_strategy_kind": "generating_function",
                            "outline_steps": [{ "step_id": "s1", "summary": { "text": "形式逆展开" } }]
                        }
                    }
                },
                {
                    "local_ref": "e.method.dup_target",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "method_pattern",
                        "home_theory": theory_id,
                        "preferred_labels": [
                            { "lang": "zh", "label": "同目标双证方法" },
                            { "lang": "en", "label": "Same target method" }
                        ],
                        "method_pattern": {
                            "applicability_guards": [{ "guard_id": "g1", "predicate": { "text": "常系数" } }],
                            "input_contract": { "text": "in" },
                            "output_contract": { "text": "out" },
                            "instance_refs": [proof_id, "$new:e.proof.pow2_alt"]
                        }
                    }
                }
            ]
        }),
    );
    assert!(!err, "{same_decl}");
    assert_eq!(same_decl["status"], "staged", "{same_decl}");
    assert!(codes(&same_decl).contains(&"single_instance_method_pattern".to_owned()));
    let dup_method_id = same_decl["staged_ids"]["e.method.dup_target"]
        .as_str()
        .unwrap();
    let (got_dup, err) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": dup_method_id, "scope": "investigation" }),
    );
    assert!(!err, "{got_dup}");
    assert_eq!(
        got_dup["node"]["semantic"]["promotion_status"],
        "candidate_single_instance"
    );

    // 5. Two proofs targeting DISTINCT declarations automatically promote to promoted_multi_instance.
    let (promoted, err) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e1-promoted-method",
            "rationale": "【概念/定理升格】验证独立双实例自动升格",
            "proposed_objects": [
                {
                    "local_ref": "e.decl.pow3",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "declaration",
                        "home_theory": theory_id,
                        "preferred_labels": [
                            { "lang": "zh", "label": "3的幂闭式" },
                            { "lang": "en", "label": "Powers of three" }
                        ],
                        "declaration": {
                            "declaration_kind": "theorem",
                            "statement": { "text": "$b_n = 3^n$" }
                        }
                    }
                },
                {
                    "local_ref": "e.proof.pow3",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "proof",
                        "home_theory": theory_id,
                        "preferred_labels": [
                            { "lang": "zh", "label": "3的幂母函数证法" },
                            { "lang": "en", "label": "OGF proof for powers of three" }
                        ],
                        "proof": {
                            "target_declaration": "$new:e.decl.pow3",
                            "proof_strategy_kind": "generating_function",
                            "outline_steps": [{ "step_id": "s1", "summary": { "text": "$(1-3x)B(x)=1$" } }]
                        }
                    }
                },
                {
                    "local_ref": "e.method.promoted",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "method_pattern",
                        "home_theory": theory_id,
                        "preferred_labels": [
                            { "lang": "zh", "label": "已升格母函数法" },
                            { "lang": "en", "label": "Promoted OGF method" }
                        ],
                        "method_pattern": {
                            "applicability_guards": [{ "guard_id": "g1", "predicate": { "text": "常系数线性递推" } }],
                            "input_contract": { "text": "in" },
                            "output_contract": { "text": "out" },
                            "instance_refs": [proof_id, "$new:e.proof.pow3"]
                        }
                    }
                }
            ]
        }),
    );
    assert!(!err, "{promoted}");
    assert_eq!(promoted["status"], "staged", "{promoted}");
    assert!(!codes(&promoted).contains(&"single_instance_method_pattern".to_owned()));
    let promo_method_id = promoted["staged_ids"]["e.method.promoted"]
        .as_str()
        .unwrap();
    let (got_promo, err) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": promo_method_id, "scope": "investigation" }),
    );
    assert!(!err, "{got_promo}");
    assert_eq!(
        got_promo["node"]["semantic"]["promotion_status"],
        "promoted_multi_instance"
    );

    // 6. Negative cases: source_unit as target_declaration, empty outline_steps,
    //    missing guards/instances, server-authored fields, missing body, statement unit as instance.
    let (bad, err) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e1-negatives",
            "rationale": "【概念/定理升格】反向校验集",
            "proposed_objects": [
                {
                    "local_ref": "bad.proof",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "proof",
                        "home_theory": theory_id,
                        "preferred_labels": [{ "lang": "zh", "label": "坏证明" }],
                        "proof": {
                            "target_declaration": u_stmt_id,
                            "proof_strategy_kind": "direct",
                            "outline_steps": []
                        }
                    }
                },
                {
                    "local_ref": "bad.method",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "method_pattern",
                        "home_theory": theory_id,
                        "preferred_labels": [{ "lang": "zh", "label": "坏方法" }],
                        "method_pattern": {
                            "applicability_guards": [],
                            "input_contract": { "text": "in" },
                            "output_contract": { "text": "out" },
                            "instance_refs": []
                        }
                    }
                },
                {
                    "local_ref": "bad.method_inst_kind",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "method_pattern",
                        "home_theory": theory_id,
                        "preferred_labels": [{ "lang": "zh", "label": "错实例方法" }],
                        "method_pattern": {
                            "applicability_guards": [{ "guard_id": "g1", "predicate": { "text": "g" } }],
                            "input_contract": { "text": "in" },
                            "output_contract": { "text": "out" },
                            "instance_refs": [u_stmt_id]
                        }
                    }
                },
                {
                    "local_ref": "bad.obj_no_body",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "mathematical_object",
                        "home_theory": theory_id,
                        "preferred_labels": [{ "lang": "zh", "label": "空对象" }]
                    }
                }
            ]
        }),
    );
    assert!(!err, "{bad}");
    assert_eq!(bad["status"], "blocked", "{bad}");
    let bad_codes = codes(&bad);
    for expected in [
        "invalid_reference_kind",
        "empty_outline_steps",
        "missing_applicability_guard",
        "missing_instance_refs",
        "missing_required_field",
    ] {
        assert!(
            bad_codes.contains(&expected.to_owned()),
            "expected {expected} in {bad}"
        );
    }

    let (bad_server_field, err) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e1-forbidden-server",
            "rationale": "【概念/定理升格】禁止自填服务端字段",
            "proposed_objects": [{
                "local_ref": "bad.promo",
                "kind": "semantic_entity",
                "op": "create",
                "payload": {
                    "semantic_kind": "method_pattern",
                    "home_theory": theory_id,
                    "preferred_labels": [{ "lang": "zh", "label": "自封升格" }],
                    "promotion_status": "promoted_multi_instance",
                    "method_pattern": {
                        "applicability_guards": [{ "guard_id": "g1", "predicate": { "text": "g" } }],
                        "input_contract": { "text": "in" },
                        "output_contract": { "text": "out" },
                        "instance_refs": [proof_id]
                    }
                }
            }]
        }),
    );
    assert!(!err, "{bad_server_field}");
    assert_eq!(bad_server_field["status"], "blocked");
    assert!(codes(&bad_server_field).contains(&"forbidden_server_field".to_owned()));

    // 7. graph.neighborhood semantic_only traverses E1 synthetic edges.
    let (hood, err) = call(
        &f.server,
        "graph.neighborhood",
        json!({
            "node_id": method_id,
            "depth": 2,
            "preset": "semantic_only",
            "scope": "investigation"
        }),
    );
    assert!(!err, "{hood}");
    let edge_rels: Vec<&str> = hood["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["relation"].as_str())
        .collect();
    for rel in [
        "instantiated_by",
        "uses_representation",
        "proves_declaration",
    ] {
        assert!(edge_rels.contains(&rel), "expected {rel} in {hood}");
    }
}

#[test]
fn e2_proof_local_branches_scope_isolation_and_readback() {
    let f = fixture();
    let span = seed_source_span(&f.root, &f.markdown);
    let diag_codes = |resp: &Value| -> Vec<String> {
        resp["diagnostics"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|d| d["code"].as_str().map(str::to_owned))
            .collect()
    };

    // 1. Stage base source section + dialect_scope + theory + declaration.
    let (base, err) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e2-base",
            "rationale": "【来源锚定】为 ax=b 分支证明准备约定卡与目标声明",
            "proposed_objects": [
                {
                    "local_ref": "u.sec",
                    "kind": "source_unit",
                    "op": "create",
                    "payload": {
                        "kind": "section",
                        "display_title": "§1 一次方程",
                        "parent": null,
                        "source_spans": [span],
                        "completeness": "complete"
                    }
                },
                {
                    "local_ref": "ds.real",
                    "kind": "dialect_scope",
                    "op": "create",
                    "payload": {
                        "label": "实数域一次方程约定",
                        "anchor_unit": "$new:u.sec",
                        "applies_to": "anchor_subtree",
                        "parent_scope": null,
                        "conventions": [{
                            "key": "notation",
                            "subject": "R",
                            "value": "field",
                            "text": "a, b, x 均取自实数域 R",
                            "explicitness": "explicit",
                            "evidence_spans": [span]
                        }]
                    }
                },
                {
                    "local_ref": "e.theory",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "theory",
                        "preferred_labels": [
                            { "lang": "zh", "label": "线性方程" },
                            { "lang": "en", "label": "Linear equations" }
                        ],
                        "aliases": ["linear equations"]
                    }
                },
                {
                    "local_ref": "e.decl.axb",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "declaration",
                        "home_theory": "$new:e.theory",
                        "preferred_labels": [
                            { "lang": "zh", "label": "一次方程 ax = b 的解集" },
                            { "lang": "en", "label": "Solution set of ax = b" }
                        ],
                        "declaration": {
                            "declaration_kind": "theorem",
                            "statement": { "text": "对 $a, b \\in \\mathbb{R}$，按 $a=0$ 与 $a \\ne 0$ 刻画 $ax=b$ 的解集。" }
                        }
                    }
                }
            ]
        }),
    );
    assert!(!err, "{base}");
    assert_eq!(base["status"], "staged", "{base}");
    let ds_id = base["staged_ids"]["ds.real"].as_str().unwrap().to_owned();
    let theory_id = base["staged_ids"]["e.theory"].as_str().unwrap().to_owned();
    let decl_id = base["staged_ids"]["e.decl.axb"]
        .as_str()
        .unwrap()
        .to_owned();

    // 2. Stage full ax = b two-branch proof bundle (plus an inline source_span used
    //    only by expression_candidate.source_spans to prove no `unused_span` false positive).
    let inline_quote = "Every bounded monotone sequence converges.";
    let inline_start = f.markdown_body.find(inline_quote).unwrap() as u64;
    let inline_end = inline_start + inline_quote.len() as u64;
    let (bundle, err) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e2-ax-eq-b",
            "rationale": "【证明结构】以两分支证明重建 ax = b，含假设隔离、E-H3 instantiations 与挂账",
            "target_object": "e.proof.axb",
            "proposed_objects": [
                {
                    "local_ref": "sp.inline",
                    "kind": "source_span",
                    "op": "create",
                    "payload": {
                        "artifact_id": f.markdown,
                        "md_byte_range": { "start": inline_start, "end": inline_end },
                        "granularity": "inline",
                        "quote": inline_quote
                    }
                },
                {
                    "local_ref": "ctx.root",
                    "kind": "proof_context",
                    "op": "create",
                    "payload": {
                        "parent_context": null,
                        "dialect_scope": ds_id,
                        "branch_label": "root",
                        "introduced_locals": [
                            { "name": "a", "type": "ℝ", "role": "parameter" },
                            { "name": "b", "type": "ℝ", "role": "parameter" },
                            { "name": "x", "type": "ℝ", "role": "universal" }
                        ],
                        "introduced_assumptions": [],
                        "discharged_assumptions": []
                    }
                },
                {
                    "local_ref": "expr.a_ne_0",
                    "kind": "expression_candidate",
                    "op": "create",
                    "payload": {
                        "surface_latex": "a \\neq 0",
                        "dialect_scope": ds_id,
                        "proof_context": "$new:ctx.root",
                        "source_spans": ["$new:sp.inline"],
                        "candidate_status": "disambiguated",
                        "plain_note": "系数非零"
                    }
                },
                {
                    "local_ref": "ctx.zero",
                    "kind": "proof_context",
                    "op": "create",
                    "payload": {
                        "parent_context": "$new:ctx.root",
                        "dialect_scope": ds_id,
                        "branch_label": "a = 0",
                        "introduced_assumptions": [{
                            "assumption_id": "a_eq_0",
                            "surface_statement": { "text": "$a = 0$" },
                            "explicitness": "explicit"
                        }]
                    }
                },
                {
                    "local_ref": "ctx.nonzero",
                    "kind": "proof_context",
                    "op": "create",
                    "payload": {
                        "parent_context": "$new:ctx.root",
                        "dialect_scope": ds_id,
                        "branch_label": "a != 0",
                        "introduced_assumptions": [{
                            "assumption_id": "a_ne_0",
                            "surface_statement": { "text": "$a \\neq 0$" },
                            "expression": "$new:expr.a_ne_0",
                            "explicitness": "explicit"
                        }]
                    }
                },
                {
                    "local_ref": "ctx.nonzero_discharged",
                    "kind": "proof_context",
                    "op": "create",
                    "payload": {
                        "parent_context": "$new:ctx.nonzero",
                        "dialect_scope": ds_id,
                        "branch_label": "after discharging a != 0",
                        "discharged_assumptions": [
                            { "proof_context": "$new:ctx.nonzero", "assumption_id": "a_ne_0" }
                        ]
                    }
                },
                {
                    "local_ref": "expr.goal_root",
                    "kind": "expression_candidate",
                    "op": "create",
                    "payload": {
                        "surface_latex": "ax = b",
                        "dialect_scope": ds_id,
                        "proof_context": "$new:ctx.root",
                        "candidate_status": "disambiguated"
                    }
                },
                {
                    "local_ref": "expr.goal_zero",
                    "kind": "expression_candidate",
                    "op": "create",
                    "payload": {
                        "surface_latex": "0 = b",
                        "dialect_scope": ds_id,
                        "proof_context": "$new:ctx.zero",
                        "candidate_status": "parsed"
                    }
                },
                {
                    "local_ref": "expr.goal_nonzero",
                    "kind": "expression_candidate",
                    "op": "create",
                    "payload": {
                        "surface_latex": "x = b / a",
                        "dialect_scope": ds_id,
                        "proof_context": "$new:ctx.nonzero",
                        "candidate_status": "disambiguated"
                    }
                },
                {
                    "local_ref": "st.root",
                    "kind": "proof_state",
                    "op": "create",
                    "payload": { "context": "$new:ctx.root", "state_kind": "open", "goals": ["$new:expr.goal_root"], "label": "初始目标" }
                },
                {
                    "local_ref": "st.zero",
                    "kind": "proof_state",
                    "op": "create",
                    "payload": { "context": "$new:ctx.zero", "state_kind": "open", "goals": ["$new:expr.goal_zero"] }
                },
                {
                    "local_ref": "st.zero_closed",
                    "kind": "proof_state",
                    "op": "create",
                    "payload": { "context": "$new:ctx.zero", "state_kind": "closed", "goals": [] }
                },
                {
                    "local_ref": "st.nonzero_in",
                    "kind": "proof_state",
                    "op": "create",
                    "payload": { "context": "$new:ctx.nonzero", "state_kind": "open", "goals": ["$new:expr.goal_root"] }
                },
                {
                    "local_ref": "st.nonzero_out",
                    "kind": "proof_state",
                    "op": "create",
                    "payload": { "context": "$new:ctx.nonzero", "state_kind": "open", "goals": ["$new:expr.goal_nonzero"] }
                },
                {
                    "local_ref": "tr.split_a",
                    "kind": "proof_transition",
                    "op": "create",
                    "payload": {
                        "transition_kind": "case_split",
                        "input_states": ["$new:st.root"],
                        "output_states": ["$new:st.zero", "$new:st.nonzero_in"],
                        "operator_label": "按 a = 0 / a != 0 分情况"
                    }
                },
                {
                    "local_ref": "tr.div_a",
                    "kind": "proof_transition",
                    "op": "create",
                    "payload": {
                        "transition_kind": "apply",
                        "input_states": ["$new:st.nonzero_in"],
                        "output_states": ["$new:st.nonzero_out"],
                        "operator_label": "两边同除以非零元素 a",
                        "used_assumptions": [{ "proof_context": "$new:ctx.nonzero", "assumption_id": "a_ne_0" }],
                        "instantiations": [{ "binder": "c", "value_expr": "a^{-1}", "note": "左乘逆元" }],
                        "evidence_refs": []
                    }
                },
                {
                    "local_ref": "tr.close_zero",
                    "kind": "proof_transition",
                    "op": "create",
                    "payload": {
                        "transition_kind": "close",
                        "input_states": ["$new:st.zero"],
                        "output_states": ["$new:st.zero_closed"],
                        "operator_label": "退化情形分 b=0 与 b!=0 结案",
                        "used_assumptions": [{ "proof_context": "$new:ctx.zero", "assumption_id": "a_eq_0" }]
                    }
                },
                {
                    "local_ref": "debt.inv",
                    "kind": "debt",
                    "op": "create",
                    "payload": {
                        "debt_kind": "assumption_debt",
                        "attached_to": "$new:tr.div_a",
                        "status": "open",
                        "obligation": "确认实数域中非零元存在乘法逆元",
                        "quantifier": "∀ a ∈ ℝ, a ≠ 0",
                        "failure_mode": "route"
                    }
                },
                {
                    "local_ref": "e.proof.axb",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "proof",
                        "home_theory": theory_id,
                        "preferred_labels": [
                            { "lang": "zh", "label": "一次方程分情况证明" },
                            { "lang": "en", "label": "Case-split proof for ax = b" }
                        ],
                        "proof": {
                            "target_declaration": decl_id,
                            "proof_strategy_kind": "case_split",
                            "root_state": "$new:st.root",
                            "transition_refs": ["$new:tr.split_a", "$new:tr.div_a", "$new:tr.close_zero"],
                            "terminal_state_refs": ["$new:st.zero_closed", "$new:st.nonzero_out"]
                        }
                    }
                }
            ]
        }),
    );
    assert!(!err, "{bundle}");
    assert_eq!(bundle["status"], "staged", "{bundle}");
    let codes = diag_codes(&bundle);
    assert!(!codes.iter().any(|c| c == "unused_span"), "{codes:?}");

    let sid = |k: &str| bundle["staged_ids"][k].as_str().unwrap().to_owned();
    let ctx_root_id = sid("ctx.root");
    let ctx_zero_id = sid("ctx.zero");
    let ctx_nonzero_id = sid("ctx.nonzero");
    let ctx_discharged_id = sid("ctx.nonzero_discharged");
    let expr_nonzero_id = sid("expr.goal_nonzero");
    let st_zero_id = sid("st.zero");
    let st_nonzero_out_id = sid("st.nonzero_out");
    let st_zero_closed_id = sid("st.zero_closed");
    let tr_div_id = sid("tr.div_a");
    let proof_id = sid("e.proof.axb");

    // 3. graph.get materializes effective_assumptions and keeps trust.proof = none.
    let (got_nz, err) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": ctx_nonzero_id, "scope": "investigation" }),
    );
    assert!(!err, "{got_nz}");
    assert_eq!(got_nz["node"]["kind"], "proof_context");
    assert!(
        got_nz["node"]["semantic"]["effective_context_hash"]
            .as_str()
            .is_some_and(|h| h.starts_with("sha256:"))
    );
    let eff_nz = got_nz["node"]["effective_assumptions"].as_array().unwrap();
    assert_eq!(eff_nz.len(), 1, "{got_nz}");
    assert_eq!(
        eff_nz[0]["fragment"],
        format!("{ctx_nonzero_id}#asm/a_ne_0")
    );

    let (got_discharged, err) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": ctx_discharged_id, "scope": "investigation" }),
    );
    assert!(!err, "{got_discharged}");
    assert_eq!(
        got_discharged["node"]["effective_assumptions"]
            .as_array()
            .unwrap()
            .len(),
        0,
        "discharged assumption must vanish from effective_assumptions"
    );

    let (got_closed, err) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": st_zero_closed_id, "scope": "investigation" }),
    );
    assert!(!err, "{got_closed}");
    assert_eq!(got_closed["node"]["semantic"]["trust"]["proof"], "none");

    let (got_proof, err) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": proof_id, "scope": "investigation" }),
    );
    assert!(!err, "{got_proof}");
    assert_eq!(
        got_proof["node"]["semantic"]["structural_completeness"],
        "transition_partial"
    );
    assert_eq!(got_proof["node"]["semantic"]["trust"]["proof"], "none");

    let (got_tr, err) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": tr_div_id, "scope": "investigation" }),
    );
    assert!(!err, "{got_tr}");
    assert_eq!(
        got_tr["node"]["semantic"]["instantiations"][0]["value_expr"],
        "a^{-1}"
    );

    // 4. Default-collapsed in heuristic & semantic_only; visible in proof_local.
    for preset in ["heuristic", "semantic_only"] {
        let (hood, err) = call(
            &f.server,
            "graph.neighborhood",
            json!({ "node_id": proof_id, "depth": 3, "preset": preset, "scope": "investigation" }),
        );
        assert!(!err, "{hood}");
        let kinds: Vec<&str> = hood["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|n| n["kind"].as_str())
            .collect();
        for hidden in [
            "proof_context",
            "proof_state",
            "proof_transition",
            "expression_candidate",
        ] {
            assert!(
                !kinds.contains(&hidden),
                "preset {preset} must not expand {hidden}: {kinds:?}"
            );
        }
    }
    let (pl_hood, err) = call(
        &f.server,
        "graph.neighborhood",
        json!({ "node_id": proof_id, "depth": 3, "preset": "proof_local", "scope": "investigation" }),
    );
    assert!(!err, "{pl_hood}");
    let pl_kinds: Vec<&str> = pl_hood["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n["kind"].as_str())
        .collect();
    for expected in [
        "proof_state",
        "proof_transition",
        "proof_context",
        "expression_candidate",
        "debt",
    ] {
        assert!(
            pl_kinds.contains(&expected),
            "preset proof_local should include {expected}: {pl_kinds:?}"
        );
    }

    // 5. Duplicate ProofContext (reordered locals + different branch_label) gets same hash & warn.
    //    Put the duplicate pair together (and also reference ctx.root to bring e2-ax-eq-b into dependency closure).
    let (dup_ctx, err) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e2-dup-ctx",
            "rationale": "【证明结构】验证同哈希上下文去重提醒",
            "proposed_objects": [
                {
                    "local_ref": "ctx.pair_a",
                    "kind": "proof_context",
                    "op": "create",
                    "payload": {
                        "parent_context": null,
                        "dialect_scope": ds_id,
                        "branch_label": "first",
                        "introduced_locals": [
                            { "name": "a", "type": "ℝ", "role": "parameter" },
                            { "name": "b", "type": "ℝ", "role": "parameter" }
                        ]
                    }
                },
                {
                    "local_ref": "ctx.pair_b",
                    "kind": "proof_context",
                    "op": "create",
                    "payload": {
                        "parent_context": null,
                        "dialect_scope": ds_id,
                        "branch_label": "renamed second",
                        "introduced_locals": [
                            { "name": "b", "type": "ℝ", "role": "parameter" },
                            { "name": "a", "type": "ℝ", "role": "parameter" }
                        ]
                    }
                }
            ]
        }),
    );
    assert!(!err, "{dup_ctx}");
    assert_eq!(dup_ctx["status"], "staged", "{dup_ctx}");
    assert!(
        diag_codes(&dup_ctx).contains(&"duplicate_proof_context".to_owned()),
        "{dup_ctx}"
    );
    let pair_a_id = dup_ctx["staged_ids"]["ctx.pair_a"]
        .as_str()
        .unwrap()
        .to_owned();
    let pair_b_id = dup_ctx["staged_ids"]["ctx.pair_b"]
        .as_str()
        .unwrap()
        .to_owned();
    let (got_a, _) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": pair_a_id, "scope": "investigation" }),
    );
    let (got_b, _) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": pair_b_id, "scope": "investigation" }),
    );
    assert_eq!(
        got_a["node"]["semantic"]["effective_context_hash"],
        got_b["node"]["semantic"]["effective_context_hash"]
    );

    // 6. Negative / blocking cases.
    let (steal, _) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e2-bad-steal",
            "rationale": "反向：在 a=0 分支偷用 a!=0 假设",
            "proposed_objects": [{
                "local_ref": "tr.steal",
                "kind": "proof_transition",
                "op": "create",
                "payload": {
                    "transition_kind": "apply",
                    "input_states": [st_zero_id],
                    "output_states": [st_zero_closed_id],
                    "operator_label": "非法除以 a",
                    "used_assumptions": [{ "proof_context": ctx_nonzero_id, "assumption_id": "a_ne_0" }]
                }
            }]
        }),
    );
    assert_eq!(steal["status"], "blocked", "{steal}");
    assert!(
        diag_codes(&steal).contains(&"assumption_out_of_scope".to_owned()),
        "{steal}"
    );

    let (use_discharged, _) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e2-bad-discharged",
            "rationale": "反向：使用已被释放的假设",
            "proposed_objects": [
                {
                    "local_ref": "st.d",
                    "kind": "proof_state",
                    "op": "create",
                    "payload": { "context": ctx_discharged_id, "state_kind": "open", "goals": [bundle["staged_ids"]["expr.goal_root"]] }
                },
                {
                    "local_ref": "tr.d",
                    "kind": "proof_transition",
                    "op": "create",
                    "payload": {
                        "transition_kind": "close",
                        "input_states": ["$new:st.d"],
                        "output_states": [],
                        "operator_label": "使用已释放假设",
                        "used_assumptions": [{ "proof_context": ctx_nonzero_id, "assumption_id": "a_ne_0" }]
                    }
                }
            ]
        }),
    );
    assert_eq!(use_discharged["status"], "blocked", "{use_discharged}");
    assert!(
        diag_codes(&use_discharged).contains(&"assumption_out_of_scope".to_owned()),
        "{use_discharged}"
    );

    let (bad_expr_scope, _) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e2-bad-expr-scope",
            "rationale": "反向：状态引用兄弟分支表达式",
            "proposed_objects": [{
                "local_ref": "st.leak",
                "kind": "proof_state",
                "op": "create",
                "payload": { "context": ctx_zero_id, "state_kind": "open", "goals": [expr_nonzero_id] }
            }]
        }),
    );
    assert_eq!(bad_expr_scope["status"], "blocked", "{bad_expr_scope}");
    assert!(
        diag_codes(&bad_expr_scope).contains(&"expression_out_of_scope".to_owned()),
        "{bad_expr_scope}"
    );

    let (cycle, _) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e2-bad-cycle",
            "rationale": "反向：自环与双节点环上下文",
            "proposed_objects": [
                {
                    "local_ref": "ctx.self",
                    "kind": "proof_context",
                    "op": "create",
                    "payload": { "parent_context": "$new:ctx.self", "dialect_scope": ds_id }
                },
                {
                    "local_ref": "ctx.c1",
                    "kind": "proof_context",
                    "op": "create",
                    "payload": { "parent_context": "$new:ctx.c2", "dialect_scope": ds_id }
                },
                {
                    "local_ref": "ctx.c2",
                    "kind": "proof_context",
                    "op": "create",
                    "payload": { "parent_context": "$new:ctx.c1", "dialect_scope": ds_id }
                }
            ]
        }),
    );
    assert_eq!(cycle["status"], "blocked", "{cycle}");
    assert!(
        diag_codes(&cycle).contains(&"context_cycle".to_owned()),
        "{cycle}"
    );

    let (misc_bad, _) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e2-bad-misc",
            "rationale": "反向：空目标、空输入、空输出、重复假设、非法释放、typechecked 与保留字段",
            "proposed_objects": [
                {
                    "local_ref": "ctx.dup_asm",
                    "kind": "proof_context",
                    "op": "create",
                    "payload": {
                        "dialect_scope": ds_id,
                        "introduced_assumptions": [
                            { "assumption_id": "h", "surface_statement": { "text": "$p$" } },
                            { "assumption_id": "h", "surface_statement": { "text": "$q$" } }
                        ],
                        "discharged_assumptions": [{ "proof_context": ctx_zero_id, "assumption_id": "a_eq_0" }]
                    }
                },
                {
                    "local_ref": "st.empty",
                    "kind": "proof_state",
                    "op": "create",
                    "payload": { "context": ctx_root_id, "state_kind": "open", "goals": [] }
                },
                {
                    "local_ref": "tr.empty",
                    "kind": "proof_transition",
                    "op": "create",
                    "payload": { "transition_kind": "rewrite", "input_states": [], "output_states": [], "operator_label": "空步" }
                },
                {
                    "local_ref": "expr.tc",
                    "kind": "expression_candidate",
                    "op": "create",
                    "payload": { "surface_latex": "1=1", "dialect_scope": ds_id, "candidate_status": "typechecked" }
                },
                {
                    "local_ref": "ctx.hash",
                    "kind": "proof_context",
                    "op": "create",
                    "payload": { "dialect_scope": ds_id, "effective_context_hash": "sha256:fake" }
                }
            ]
        }),
    );
    assert_eq!(misc_bad["status"], "blocked", "{misc_bad}");
    let mc = diag_codes(&misc_bad);
    for expected in ["forbidden_candidate_status", "forbidden_server_field"] {
        assert!(
            mc.contains(&expected.to_owned()),
            "missing {expected} in {mc:?}"
        );
    }

    let (graph_bad, _) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e2-bad-graph",
            "rationale": "反向：规划期确定性校验码",
            "proposed_objects": [
                {
                    "local_ref": "ctx.dup_asm",
                    "kind": "proof_context",
                    "op": "create",
                    "payload": {
                        "dialect_scope": ds_id,
                        "introduced_assumptions": [
                            { "assumption_id": "h", "surface_statement": { "text": "$p$" } },
                            { "assumption_id": "h", "surface_statement": { "text": "$q$" } }
                        ],
                        "discharged_assumptions": [{ "proof_context": ctx_zero_id, "assumption_id": "a_eq_0" }]
                    }
                },
                {
                    "local_ref": "st.empty",
                    "kind": "proof_state",
                    "op": "create",
                    "payload": { "context": ctx_root_id, "state_kind": "open", "goals": [] }
                },
                {
                    "local_ref": "tr.empty",
                    "kind": "proof_transition",
                    "op": "create",
                    "payload": { "transition_kind": "rewrite", "input_states": [], "output_states": [], "operator_label": "空步" }
                }
            ]
        }),
    );
    assert_eq!(graph_bad["status"], "blocked", "{graph_bad}");
    let gc = diag_codes(&graph_bad);
    for expected in [
        "duplicate_assumption_id",
        "assumption_out_of_scope",
        "empty_open_goals",
        "empty_input_states",
        "empty_output_states",
    ] {
        assert!(
            gc.contains(&expected.to_owned()),
            "missing {expected} in {gc:?}"
        );
    }

    // 7. Transition cycle warns (non-blocking) and never falsely marks proof as transition_closed.
    let (tr_cyc, err) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e2-tr-cycle",
            "rationale": "【证明结构】验证证明过渡环路告警与不误判闭环",
            "proposed_objects": [
                {
                    "local_ref": "tr.back",
                    "kind": "proof_transition",
                    "op": "create",
                    "payload": {
                        "transition_kind": "rewrite",
                        "input_states": [st_nonzero_out_id],
                        "output_states": [bundle["staged_ids"]["st.nonzero_in"]],
                        "operator_label": "回乘 a"
                    }
                },
                {
                    "local_ref": "e.proof.cyc",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "proof",
                        "home_theory": theory_id,
                        "preferred_labels": [
                            { "lang": "zh", "label": "含环路证明" },
                            { "lang": "en", "label": "Cyclic proof" }
                        ],
                        "proof": {
                            "target_declaration": decl_id,
                            "proof_strategy_kind": "other",
                            "root_state": bundle["staged_ids"]["st.nonzero_in"],
                            "transition_refs": [tr_div_id, "$new:tr.back"]
                        }
                    }
                }
            ]
        }),
    );
    assert!(!err, "{tr_cyc}");
    assert_eq!(tr_cyc["status"], "staged", "{tr_cyc}");
    assert!(
        diag_codes(&tr_cyc).contains(&"proof_transition_cycle".to_owned()),
        "{tr_cyc}"
    );
    let cyc_proof_id = tr_cyc["staged_ids"]["e.proof.cyc"]
        .as_str()
        .unwrap()
        .to_owned();
    let (got_cyc_proof, _) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": cyc_proof_id, "scope": "investigation" }),
    );
    assert_eq!(
        got_cyc_proof["node"]["semantic"]["structural_completeness"], "transition_partial",
        "cyclic proof without closed leaves must never report transition_closed"
    );
}

#[test]
fn e3_local_symbols_evidence_profiles_adapters_and_alignment_hooks() {
    use mathscape_tool_sage::{
        SAGE_EPISTEMIC_GRADE, SAGE_RECEIPT_SCHEMA_VERSION, SageAssertion, SageBackendKind,
        SageExactness, SageProbePurpose, SageProbeReceipt, SageProbeStatus, SageProfileSummary,
        SageReceiptStore, SageStructuredOutputs,
    };

    let f = fixture();
    let span = seed_source_span(&f.root, &f.markdown);
    let diag_codes = |resp: &Value| -> Vec<String> {
        resp["diagnostics"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|d| d["code"].as_str().map(str::to_owned))
            .collect()
    };

    // Save one exact and one numeric_float Sage probe receipt in the workspace store.
    let sage_store = SageReceiptStore::for_workspace(&f.root);
    let profile = SageProfileSummary {
        id: "sage-e3".into(),
        backend_kind: SageBackendKind::SympyFallback,
        version: "SymPy 1.13".into(),
        fingerprint: "sha256:e3".into(),
    };
    let save_sage = |exactness: SageExactness, tag: &str| -> String {
        let code_sha = SageProbeReceipt::sha256_hex(tag.as_bytes());
        let assertions = vec![SageAssertion {
            name: tag.into(),
            passed: true,
            latex: None,
            detail: None,
        }];
        let id = SageProbeReceipt::compute_receipt_id(
            &profile,
            SageProbePurpose::VerifyIdentity,
            SageProbeStatus::Ok,
            exactness,
            &code_sha,
            &assertions,
            &SageStructuredOutputs::default(),
        );
        sage_store
            .save(&SageProbeReceipt {
                schema_version: SAGE_RECEIPT_SCHEMA_VERSION.into(),
                receipt_id: id.clone(),
                profile: profile.clone(),
                purpose: SageProbePurpose::VerifyIdentity,
                target_refs: vec![],
                inquiry_id: None,
                status: SageProbeStatus::Ok,
                epistemic_grade: SAGE_EPISTEMIC_GRADE.into(),
                exactness,
                assertions,
                structured_outputs: SageStructuredOutputs::default(),
                diagnostics: vec![],
                stdout_excerpt: String::new(),
                error_message: None,
                elapsed_ms: 4,
                code_sha256: code_sha,
                created_at: "2026-12-18T00:00:00Z".into(),
            })
            .unwrap();
        id
    };
    let sage_exact = save_sage(SageExactness::ExactSymbolic, "exact_fps");
    let sage_float = save_sage(SageExactness::NumericFloat, "float_fps");

    // 1. Base bundle: parent/child scopes, source_unit with unresolved local_reference,
    //    theories, guarded declaration, representation_core, operational_profile,
    //    theory_adapter, evidence (exact, float, manual counterexample with E-H1 broken_guards,
    //    llm_analysis), alignment (LocalSymbolRef + E-H1 target_guards + evidence_refs only),
    //    representation_binding (E-H3 symbol_id + adapter + profile + evidence_refs only),
    //    proof with formal_evidence_refs, and expression_candidate with $new:<ds>#sym/<sid>.
    let (ok, err) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e3-full",
            "rationale": "【表示建模】E3 全链路：父子约定卡、局部符号/引用、证据、运行特性、适配器与钩子",
            "target_object": "ta.an_to_fps",
            "proposed_objects": [
                {
                    "local_ref": "u.sec",
                    "kind": "source_unit",
                    "op": "create",
                    "payload": {
                        "kind": "section",
                        "display_title": "§1 幂级数",
                        "parent": null,
                        "source_spans": [span],
                        "completeness": "complete",
                        "local_references": [{
                            "ref_id": "def_4_1_2",
                            "surface_form": "参看定义 4.1.2",
                            "source_span": span,
                            "target_local_label": "定义 4.1.2",
                            "candidate_targets": [],
                            "status": "unresolved",
                            "resolution_reason": "第 4 章尚未摘录"
                        }]
                    }
                },
                {
                    "local_ref": "u.sub",
                    "kind": "source_unit",
                    "op": "create",
                    "payload": {
                        "kind": "section",
                        "display_title": "§1.3 解析级数",
                        "parent": "$new:u.sec",
                        "source_spans": [span],
                        "completeness": "complete"
                    }
                },
                {
                    "local_ref": "ds.root",
                    "kind": "dialect_scope",
                    "op": "create",
                    "payload": {
                        "label": "§1 根约定",
                        "anchor_unit": "$new:u.sec",
                        "applies_to": "anchor_subtree",
                        "conventions": [{ "key": "notation", "subject": "a_n", "value": "real", "text": "实数列", "evidence_spans": [span] }],
                        "local_symbols": [
                            { "symbol": "a_n", "role": "sequence", "meaning": "自动派生 symbol_id" }
                        ]
                    }
                },
                {
                    "local_ref": "ds.child",
                    "kind": "dialect_scope",
                    "op": "create",
                    "payload": {
                        "label": "§1.3 约定",
                        "anchor_unit": "$new:u.sub",
                        "applies_to": "anchor_subtree",
                        "parent_scope": "$new:ds.root",
                        "conventions": [{ "key": "notation", "subject": "g(t)", "value": "analytic", "text": "绝对收敛", "evidence_spans": [span] }],
                        "local_symbols": [
                            {
                                "symbol_id": "g_of_t",
                                "symbol": "g(t)",
                                "role": "series",
                                "meaning": "实解析幂级数",
                                "introduced_at": span,
                                "evidence_spans": [span]
                            },
                            { "symbol_id": "f_real", "symbol": "f", "role": "overloaded", "meaning": "实函数重载" },
                            { "symbol_id": "f_formal", "symbol": "f", "role": "overloaded", "meaning": "形式级数重载" },
                            { "symbol_id": "sum_op", "symbol": "\\sum", "role": "notation", "meaning": "求和记号" }
                        ]
                    }
                },
                {
                    "local_ref": "th.fps",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "theory",
                        "preferred_labels": [{ "lang": "zh", "label": "形式幂级数" }, { "lang": "en", "label": "Formal power series" }],
                        "aliases": ["FPS"]
                    }
                },
                {
                    "local_ref": "th.an",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "theory",
                        "preferred_labels": [{ "lang": "zh", "label": "实解析函数" }, { "lang": "en", "label": "Real analytic functions" }],
                        "aliases": ["analytic"]
                    }
                },
                {
                    "local_ref": "e.decl",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "declaration",
                        "home_theory": "$new:th.fps",
                        "preferred_labels": [{ "lang": "zh", "label": "几何级数恒等式" }, { "lang": "en", "label": "Geometric series identity" }],
                        "declaration": {
                            "declaration_kind": "theorem",
                            "statement": { "text": "$(1-2x)A(x)=1$" },
                            "guards": [{ "guard_id": "g_main", "predicate": { "text": "$|x|<1/2$" } }]
                        }
                    }
                },
                {
                    "local_ref": "e.decl_an",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "declaration",
                        "home_theory": "$new:th.an",
                        "preferred_labels": [{ "lang": "zh", "label": "实几何级数求和" }, { "lang": "en", "label": "Real geometric sum" }],
                        "declaration": {
                            "declaration_kind": "theorem",
                            "statement": { "text": "$\\sum 2^n x^n = 1/(1-2x)$" }
                        }
                    }
                },
                {
                    "local_ref": "r.fps",
                    "kind": "representation_core",
                    "op": "create",
                    "payload": {
                        "home_theory": "$new:th.fps",
                        "preferred_labels": [{ "lang": "zh", "label": "形式幂级数环" }, { "lang": "en", "label": "FPS ring" }],
                        "carrier": { "text": "$\\mathbb{R}[[X]]$" },
                        "default_profile": "$new:op.hand"
                    }
                },
                {
                    "local_ref": "op.hand",
                    "kind": "operational_profile",
                    "op": "create",
                    "payload": {
                        "representation_core": "$new:r.fps",
                        "label": "手算递推画像",
                        "granularity": "L1",
                        "audience_kind": "learner_intro",
                        "preferred_operators": ["shift_mul_x", "coeff"],
                        "cost_notes": "适合低阶递推"
                    }
                },
                {
                    "local_ref": "ta.an_to_fps",
                    "kind": "theory_adapter",
                    "op": "create",
                    "payload": {
                        "label": "解析 -> 形式",
                        "source": "$new:ds.child",
                        "target_theory": "$new:th.fps",
                        "directionality": "one_way",
                        "symbol_map": [{
                            "source_symbol": "g(t)",
                            "source_symbol_id": "g_of_t",
                            "target_expr": { "text": "$F(X)$" }
                        }],
                        "required_guards": [{ "guard_id": "g_conv", "predicate": { "text": "$|t|<r$" } }],
                        "lost_information": [{
                            "short": "丢失收敛半径",
                            "claim": "遗忘逐点收敛",
                            "direction": "source_has_target_lacks"
                        }],
                        "evidence_refs": [span]
                    }
                },
                {
                    "local_ref": "ev.exact",
                    "kind": "evidence",
                    "op": "create",
                    "payload": {
                        "evidence_kind": "computation",
                        "supports": ["$new:e.decl"],
                        "summary": "Sage 精确验证 (1-2x)A(x)=1",
                        "receipt_refs": [{ "kind": "sage_receipt", "id": sage_exact }]
                    }
                },
                {
                    "local_ref": "ev.float",
                    "kind": "evidence",
                    "op": "create",
                    "payload": {
                        "evidence_kind": "computation",
                        "summary": "浮点抽查",
                        "receipt_refs": [{ "kind": "sage_receipt", "id": sage_float }]
                    }
                },
                {
                    "local_ref": "ev.cex",
                    "kind": "evidence",
                    "op": "create",
                    "payload": {
                        "evidence_kind": "counterexample",
                        "supports": ["$new:ta.an_to_fps"],
                        "refutation_scope": "adapter",
                        "broken_guards": ["g_conv"],
                        "witness_summary": {
                            "assignment": { "x": "1" },
                            "expected_if_valid": "收敛到 -1",
                            "actual": "部分和发散到 +infty"
                        },
                        "caveats": ["仅否定 |x| >= 1/2 处代值"]
                    }
                },
                {
                    "local_ref": "ev.llm",
                    "kind": "evidence",
                    "op": "create",
                    "payload": {
                        "evidence_kind": "llm_analysis",
                        "summary": "直觉说明（非证明）"
                    }
                },
                {
                    "local_ref": "expr.g",
                    "kind": "expression_candidate",
                    "op": "create",
                    "payload": {
                        "surface_latex": "g(t)",
                        "dialect_scope": "$new:ds.child",
                        "symbol_refs": ["$new:ds.child#sym/g_of_t"],
                        "candidate_status": "disambiguated"
                    }
                },
                {
                    "local_ref": "a.sym",
                    "kind": "alignment",
                    "op": "create",
                    "payload": {
                        "source": { "dialect_scope": "$new:ds.child", "symbol_id": "g_of_t" },
                        "target": "$new:e.decl",
                        "relation": "notation_for",
                        "source_context": { "dialect_scope": "$new:ds.child" },
                        "theory_adapter": "$new:ta.an_to_fps",
                        "target_guards": ["g_main"],
                        "evidence_spans": [],
                        "evidence_refs": ["$new:ev.exact"],
                        "status": "context_checked"
                    }
                },
                {
                    "local_ref": "a.cross",
                    "kind": "alignment",
                    "op": "create",
                    "payload": {
                        "source": "$new:e.decl_an",
                        "target": "$new:e.decl",
                        "relation": "specializes",
                        "source_context": { "home_theory": "$new:th.an" },
                        "evidence_refs": ["$new:ev.exact"],
                        "status": "partially_aligned"
                    }
                },
                {
                    "local_ref": "rb.fps",
                    "kind": "representation_binding",
                    "op": "create",
                    "payload": {
                        "dialect_scope": "$new:ds.child",
                        "representation": "$new:r.fps",
                        "symbol_map": [{
                            "symbol_id": "g_of_t",
                            "local_symbol": "g(t)",
                            "target_expr": { "text": "$F(X)$" }
                        }],
                        "theory_adapter": "$new:ta.an_to_fps",
                        "operational_profile": "$new:op.hand",
                        "evidence_refs": ["$new:ev.exact"],
                        "status": "context_checked"
                    }
                },
                {
                    "local_ref": "e.proof",
                    "kind": "semantic_entity",
                    "op": "create",
                    "payload": {
                        "semantic_kind": "proof",
                        "home_theory": "$new:th.fps",
                        "preferred_labels": [{ "lang": "zh", "label": "形式证明" }, { "lang": "en", "label": "Formal proof" }],
                        "proof": {
                            "target_declaration": "$new:e.decl",
                            "proof_strategy_kind": "direct",
                            "outline_steps": [{ "step_id": "s1", "summary": { "text": "展开乘积" } }],
                            "formal_evidence_refs": ["$new:ev.exact"]
                        }
                    }
                },
                {
                    "local_ref": "d.ta",
                    "kind": "debt",
                    "op": "create",
                    "payload": {
                        "debt_kind": "assumption_debt",
                        "attached_to": "$new:ta.an_to_fps",
                        "status": "open",
                        "obligation": "补全反向收敛守卫",
                        "quantifier": "forall t",
                        "failure_mode": "route"
                    }
                }
            ]
        }),
    );
    assert!(!err, "{ok}");
    assert_eq!(ok["status"], "staged", "{ok}");
    let codes = diag_codes(&ok);
    assert!(codes.contains(&"numeric_float_receipt".to_owned()), "{ok}");
    assert!(codes.contains(&"unverified_witness".to_owned()), "{ok}");
    assert!(codes.contains(&"non_proof_evidence".to_owned()), "{ok}");

    // Auto-derived symbol_id on ds.root and trust.proof = none on ev.exact.
    let ds_root_id = ok["staged_ids"]["ds.root"].as_str().unwrap();
    let ds_child_id = ok["staged_ids"]["ds.child"].as_str().unwrap();
    let ev_exact_id = ok["staged_ids"]["ev.exact"].as_str().unwrap();
    let ta_id = ok["staged_ids"]["ta.an_to_fps"].as_str().unwrap();
    let u_sec_id = ok["staged_ids"]["u.sec"].as_str().unwrap();

    let (got_root, _) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": ds_root_id, "scope": "investigation" }),
    );
    assert_eq!(
        got_root["node"]["semantic"]["local_symbols"][0]["symbol_id"],
        "a_n"
    );
    let (got_ev, _) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": ev_exact_id, "scope": "investigation" }),
    );
    assert_eq!(got_ev["node"]["kind"], "evidence");
    assert_eq!(
        got_ev["node"]["semantic"]["verification_tag"],
        "sage_receipt_backed"
    );
    assert_eq!(got_ev["node"]["semantic"]["trust"]["proof"], "none");

    // Neighborhood: aligns edge carries source_symbol_id; child_of_scope & adapts_from/to exist.
    let (nb, _) = call(
        &f.server,
        "graph.neighborhood",
        json!({ "node_id": ds_child_id, "scope": "investigation", "depth": 1 }),
    );
    let edges = nb["edges"].as_array().unwrap();
    assert!(
        edges
            .iter()
            .any(|e| e["relation"] == "aligns" && e["source_symbol_id"] == "g_of_t"),
        "{nb}"
    );
    assert!(
        edges.iter().any(|e| e["relation"] == "child_of_scope"),
        "{nb}"
    );
    assert!(edges.iter().any(|e| e["relation"] == "adapts_from"), "{nb}");

    // Unresolved local_reference must NOT project as a `cites` edge.
    let (nb_u, _) = call(
        &f.server,
        "graph.neighborhood",
        json!({ "node_id": u_sec_id, "scope": "investigation", "depth": 1 }),
    );
    assert!(
        !nb_u["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["relation"] == "cites"),
        "{nb_u}"
    );

    // 2. Negative checks: scope_cycle, duplicate_local_symbol_id, forbidden_evidence_kind,
    //    missing_verified_receipt, invalid_receipt_ref, invalid_enum_value,
    //    contradictory_bidirectionality, invalid_guard_ref, inconsistent_local_reference,
    //    forbidden_server_field (verification_tag).
    let (bad, _) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e3-neg",
            "rationale": "【纠错重连】E3 反向校验",
            "proposed_objects": [
                {
                    "local_ref": "ds.cyc",
                    "kind": "dialect_scope",
                    "op": "create",
                    "payload": {
                        "label": "环",
                        "anchor_unit": u_sec_id,
                        "applies_to": "anchor_subtree",
                        "parent_scope": "$new:ds.cyc",
                        "conventions": [{ "key": "other", "subject": "x", "value": "1", "text": "t", "evidence_spans": [span] }],
                        "local_symbols": [
                            { "symbol_id": "x", "symbol": "x", "role": "variable", "meaning": "a" },
                            { "symbol_id": "x", "symbol": "x", "role": "variable", "meaning": "b" }
                        ]
                    }
                },
                {
                    "local_ref": "u.badref",
                    "kind": "source_unit",
                    "op": "create",
                    "payload": {
                        "kind": "remark",
                        "display_title": "bad",
                        "parent": null,
                        "source_spans": [span],
                        "completeness": "complete",
                        "local_references": [{
                            "ref_id": "r1",
                            "surface_form": "see 1",
                            "source_span": span,
                            "candidate_targets": [],
                            "status": "resolved",
                            "resolution_reason": "empty"
                        }]
                    }
                },
                {
                    "local_ref": "ev.no_lean",
                    "kind": "evidence",
                    "op": "create",
                    "payload": { "evidence_kind": "kernel_certificate" }
                },
                {
                    "local_ref": "ev.bad_guard",
                    "kind": "evidence",
                    "op": "create",
                    "payload": {
                        "evidence_kind": "counterexample",
                        "supports": [ta_id],
                        "refutation_scope": "adapter",
                        "broken_guards": ["does_not_exist"],
                        "witness_summary": { "assignment": { "x": "2" }, "expected_if_valid": "a", "actual": "b" }
                    }
                },
                {
                    "local_ref": "ev.bad_sage",
                    "kind": "evidence",
                    "op": "create",
                    "payload": {
                        "evidence_kind": "computation",
                        "receipt_refs": [{ "kind": "sage_receipt", "id": format!("mathscape:sage-receipt/{}", "a".repeat(64)) }]
                    }
                },
                {
                    "local_ref": "ta.bidir",
                    "kind": "theory_adapter",
                    "op": "create",
                    "payload": {
                        "label": "非法双向",
                        "source": ds_child_id,
                        "target_theory": ok["staged_ids"]["th.fps"],
                        "directionality": "bidirectional",
                        "symbol_map": [{ "source_symbol": "g", "target_expr": { "text": "$F$" } }],
                        "lost_information": [{ "short": "r", "claim": "loss", "direction": "source_has_target_lacks" }]
                    }
                },
                {
                    "local_ref": "op.bad_enum",
                    "kind": "operational_profile",
                    "op": "create",
                    "payload": {
                        "representation_core": ok["staged_ids"]["r.fps"],
                        "label": "bad",
                        "granularity": "L99"
                    }
                },
                {
                    "local_ref": "ev.forged",
                    "kind": "evidence",
                    "op": "create",
                    "payload": {
                        "evidence_kind": "llm_analysis",
                        "summary": "x",
                        "verification_tag": "forged"
                    }
                },
                {
                    "local_ref": "ev.human",
                    "kind": "evidence",
                    "op": "create",
                    "payload": { "evidence_kind": "human_review" }
                }
            ]
        }),
    );
    assert_eq!(bad["status"], "blocked", "{bad}");
    let bad_codes = diag_codes(&bad);
    for expected in [
        "forbidden_evidence_kind",
        "forbidden_server_field",
        "invalid_enum_value",
        "invalid_receipt_ref",
    ] {
        assert!(
            bad_codes.contains(&expected.to_owned()),
            "missing {expected} in {bad_codes:?}"
        );
    }

    // Planner-level negative checks (separate request with valid precheck/receipts).
    let (bad2, _) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e3-neg-plan",
            "rationale": "【纠错重连】E3 规划器反向校验",
            "proposed_objects": [
                {
                    "local_ref": "ds.cyc",
                    "kind": "dialect_scope",
                    "op": "create",
                    "payload": {
                        "label": "环",
                        "anchor_unit": u_sec_id,
                        "applies_to": "anchor_subtree",
                        "parent_scope": "$new:ds.cyc",
                        "conventions": [{ "key": "other", "subject": "x", "value": "1", "text": "t", "evidence_spans": [span] }],
                        "local_symbols": [
                            { "symbol_id": "x", "symbol": "x", "role": "variable", "meaning": "a" },
                            { "symbol_id": "x", "symbol": "x", "role": "variable", "meaning": "b" }
                        ]
                    }
                },
                {
                    "local_ref": "u.badref",
                    "kind": "source_unit",
                    "op": "create",
                    "payload": {
                        "kind": "remark",
                        "display_title": "bad",
                        "parent": null,
                        "source_spans": [span],
                        "completeness": "complete",
                        "local_references": [{
                            "ref_id": "r1",
                            "surface_form": "see 1",
                            "source_span": span,
                            "candidate_targets": [],
                            "status": "resolved",
                            "resolution_reason": "empty"
                        }]
                    }
                },
                {
                    "local_ref": "ev.no_lean",
                    "kind": "evidence",
                    "op": "create",
                    "payload": { "evidence_kind": "kernel_certificate" }
                },
                {
                    "local_ref": "ev.bad_guard",
                    "kind": "evidence",
                    "op": "create",
                    "payload": {
                        "evidence_kind": "counterexample",
                        "supports": [ta_id],
                        "refutation_scope": "adapter",
                        "broken_guards": ["does_not_exist"],
                        "witness_summary": { "assignment": { "x": "2" }, "expected_if_valid": "a", "actual": "b" }
                    }
                },
                {
                    "local_ref": "ta.bidir",
                    "kind": "theory_adapter",
                    "op": "create",
                    "payload": {
                        "label": "非法双向",
                        "source": ds_child_id,
                        "target_theory": ok["staged_ids"]["th.fps"],
                        "directionality": "bidirectional",
                        "symbol_map": [{ "source_symbol": "g", "target_expr": { "text": "$F$" } }],
                        "lost_information": [{ "short": "r", "claim": "loss", "direction": "source_has_target_lacks" }]
                    }
                },
                {
                    "local_ref": "rb.bad_sym",
                    "kind": "representation_binding",
                    "op": "create",
                    "payload": {
                        "dialect_scope": ds_child_id,
                        "representation": ok["staged_ids"]["r.fps"],
                        "symbol_map": [{ "symbol_id": "missing_sid", "local_symbol": "z", "target_expr": { "text": "$Z$" } }],
                        "evidence_spans": [span],
                        "status": "context_checked"
                    }
                }
            ]
        }),
    );
    assert_eq!(bad2["status"], "blocked", "{bad2}");
    let bad2_codes = diag_codes(&bad2);
    for expected in [
        "scope_cycle",
        "duplicate_local_symbol_id",
        "inconsistent_local_reference",
        "missing_verified_receipt",
        "invalid_guard_ref",
        "contradictory_bidirectionality",
        "referenced_local_symbol",
    ] {
        assert!(
            bad2_codes.contains(&expected.to_owned()),
            "missing {expected} in {bad2_codes:?}"
        );
    }
}

#[test]
fn e4_inference_transport_macro_search_and_guards() {
    use mathscape_tool_sage::{
        SAGE_EPISTEMIC_GRADE, SAGE_RECEIPT_SCHEMA_VERSION, SageAssertion, SageBackendKind,
        SageExactness, SageProbePurpose, SageProbeReceipt, SageProbeStatus, SageProfileSummary,
        SageReceiptStore, SageStructuredOutputs,
    };

    let f = fixture();
    let span = seed_source_span(&f.root, &f.markdown);
    let diag_codes = |resp: &Value| -> Vec<String> {
        resp["diagnostics"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|d| d["code"].as_str().map(str::to_owned))
            .collect()
    };

    // Save one exact Sage receipt to verify Transport.verification_status = computation_checked.
    let sage_store = SageReceiptStore::for_workspace(&f.root);
    let profile = SageProfileSummary {
        id: "sage-e4".into(),
        backend_kind: SageBackendKind::SympyFallback,
        version: "SymPy 1.13".into(),
        fingerprint: "sha256:e4".into(),
    };
    let code_sha = SageProbeReceipt::sha256_hex(b"pow2_ogf");
    let assertions = vec![SageAssertion {
        name: "coeff".into(),
        passed: true,
        latex: None,
        detail: None,
    }];
    let sage_id = SageProbeReceipt::compute_receipt_id(
        &profile,
        SageProbePurpose::VerifyIdentity,
        SageProbeStatus::Ok,
        SageExactness::ExactSymbolic,
        &code_sha,
        &assertions,
        &SageStructuredOutputs::default(),
    );
    sage_store
        .save(&SageProbeReceipt {
            schema_version: SAGE_RECEIPT_SCHEMA_VERSION.into(),
            receipt_id: sage_id.clone(),
            profile,
            purpose: SageProbePurpose::VerifyIdentity,
            target_refs: vec![],
            inquiry_id: None,
            status: SageProbeStatus::Ok,
            epistemic_grade: SAGE_EPISTEMIC_GRADE.into(),
            exactness: SageExactness::ExactSymbolic,
            assertions,
            structured_outputs: SageStructuredOutputs::default(),
            diagnostics: vec![],
            stdout_excerpt: String::new(),
            error_message: None,
            elapsed_ms: 2,
            code_sha256: code_sha,
            created_at: "2026-12-18T00:00:00Z".into(),
        })
        .unwrap();

    // 1. Valid E4 proposal: ax=b AND inference + a_n=2^n OGF transport + macro + E-H2 cue +
    //    proof.inference_refs + method_pattern.macro_refs + trust-boundary macro + mutual ref x=1.
    let mut objs = json!([
                { "local_ref": "u.1", "kind": "source_unit", "op": "create",
                  "payload": { "kind": "statement", "display_title": "母函数与线性方程", "parent": null, "source_spans": [span], "completeness": "complete" } },
                { "local_ref": "ds.1", "kind": "dialect_scope", "op": "create",
                  "payload": { "label": "E4 约定", "anchor_unit": "$new:u.1", "applies_to": "anchor_subtree",
                               "conventions": [{ "key": "other", "subject": "x", "value": "formal", "text": "x 为形式不定元", "evidence_spans": [span] }],
                               "local_symbols": [] } },
                { "local_ref": "e.th", "kind": "semantic_entity", "op": "create",
                  "payload": { "semantic_kind": "theory", "preferred_labels": [{ "lang": "zh", "label": "形式幂级数" }, { "lang": "en", "label": "FPS" }], "aliases": ["OGF"] } },
                { "local_ref": "e.decl", "kind": "semantic_entity", "op": "create",
                  "payload": { "semantic_kind": "declaration", "home_theory": "$new:e.th",
                               "preferred_labels": [{ "lang": "zh", "label": "一阶递推闭式" }, { "lang": "en", "label": "Order-1 recurrence" }],
                               "declaration": { "declaration_kind": "theorem", "statement": { "text": "$a_n = 2^n$" } } } },
                { "local_ref": "r.seq", "kind": "representation_core", "op": "create",
                  "payload": { "home_theory": "$new:e.th", "preferred_labels": [{ "lang": "zh", "label": "数列" }, { "lang": "en", "label": "Seq" }], "carrier": { "text": "$\\mathbb{N}\\to\\mathbb{Q}$" } } },
                { "local_ref": "r.fps", "kind": "representation_core", "op": "create",
                  "payload": { "home_theory": "$new:e.th", "preferred_labels": [{ "lang": "zh", "label": "幂级数" }, { "lang": "en", "label": "FPS" }], "carrier": { "text": "$\\mathbb{Q}[[x]]$" } } },
                { "local_ref": "r.eval", "kind": "representation_core", "op": "create",
                  "payload": { "home_theory": "$new:e.th", "preferred_labels": [{ "lang": "zh", "label": "点态求值" }, { "lang": "en", "label": "Eval" }], "carrier": { "text": "$\\mathbb{R}$" } } },
                { "local_ref": "rb.seq", "kind": "representation_binding", "op": "create",
                  "payload": { "dialect_scope": "$new:ds.1", "representation": "$new:r.seq",
                               "symbol_map": [{ "local_symbol": "a_n", "target_expr": { "text": "$a(n)$" } }],
                               "evidence_spans": [span], "status": "context_checked" } },
                { "local_ref": "rb.fps", "kind": "representation_binding", "op": "create",
                  "payload": { "dialect_scope": "$new:ds.1", "representation": "$new:r.fps",
                               "symbol_map": [{ "local_symbol": "A(x)", "target_expr": { "text": "$\\sum a_n x^n$" } }],
                               "evidence_spans": [span], "status": "context_checked" } },
                { "local_ref": "ctx.root", "kind": "proof_context", "op": "create",
                  "payload": { "dialect_scope": "$new:ds.1", "representation_binding": "$new:rb.fps", "branch_label": "root", "introduced_locals": [], "introduced_assumptions": [], "discharged_assumptions": [] } },
                { "local_ref": "ctx.z", "kind": "proof_context", "op": "create",
                  "payload": { "parent_context": "$new:ctx.root", "dialect_scope": "$new:ds.1", "branch_label": "a=0",
                               "introduced_locals": [], "introduced_assumptions": [{ "assumption_id": "a0", "surface_statement": { "text": "$a=0$" }, "explicitness": "explicit" }], "discharged_assumptions": [] } },
                { "local_ref": "ctx.nz", "kind": "proof_context", "op": "create",
                  "payload": { "parent_context": "$new:ctx.root", "dialect_scope": "$new:ds.1", "branch_label": "a!=0",
                               "introduced_locals": [], "introduced_assumptions": [{ "assumption_id": "an0", "surface_statement": { "text": "$a\\ne 0$" }, "explicitness": "explicit" }], "discharged_assumptions": [] } },
                { "local_ref": "ex.g", "kind": "expression_candidate", "op": "create",
                  "payload": { "surface_latex": "ax=b", "dialect_scope": "$new:ds.1", "proof_context": "$new:ctx.root", "candidate_status": "disambiguated" } },
                { "local_ref": "st.root", "kind": "proof_state", "op": "create",
                  "payload": { "context": "$new:ctx.root", "state_kind": "open", "goals": ["$new:ex.g"], "representation_binding": "$new:rb.fps" } },
                { "local_ref": "st.z", "kind": "proof_state", "op": "create",
                  "payload": { "context": "$new:ctx.z", "state_kind": "closed", "goals": [], "representation_binding": "$new:rb.fps" } },
                { "local_ref": "st.nz", "kind": "proof_state", "op": "create",
                  "payload": { "context": "$new:ctx.nz", "state_kind": "closed", "goals": [], "representation_binding": "$new:rb.fps" } },
                { "local_ref": "st.seq", "kind": "proof_state", "op": "create",
                  "payload": { "context": "$new:ctx.root", "state_kind": "open", "goals": ["$new:ex.g"], "representation_binding": "$new:rb.seq" } }
    ])
    .as_array()
    .unwrap()
    .clone();
    objs.extend(
        json!([
                { "local_ref": "ev.sage", "kind": "evidence", "op": "create",
                  "payload": { "evidence_kind": "computation", "supports": ["$new:t.seq_fps"],
                               "receipt_refs": [{ "kind": "sage_receipt", "id": sage_id }] } },
                { "local_ref": "ev.x1", "kind": "evidence", "op": "create",
                  "payload": { "evidence_kind": "counterexample", "supports": ["$new:t.fps_eval"], "refutation_scope": "transport_direction",
                               "broken_guards": ["radius_half"], "witness_summary": { "assignment": { "x": "1" }, "expected_if_valid": "-1", "actual": "+infty" } } },
                { "local_ref": "t.seq_fps", "kind": "transport", "op": "create",
                  "payload": { "label": "普通母函数双程运输", "source_representation": "$new:r.seq", "target_representation": "$new:r.fps",
                               "transport_tier": "equivalence",
                               "forward_map": { "text": "$a_n \\mapsto \\sum a_n x^n$" },
                               "reverse_map": { "text": "$A(x) \\mapsto [x^n]A(x)$" },
                               "preconditions": [{ "guard_id": "same_ring", "predicate": { "text": "同环" } }],
                               "rebuild_evidence_refs": ["$new:ev.sage"],
                               "witness_transitions": ["$new:tr.extract"] } },
                { "local_ref": "t.fps_eval", "kind": "transport", "op": "create",
                  "payload": { "label": "点态实级数条件运输", "source_representation": "$new:r.fps", "target_representation": "$new:r.eval",
                               "transport_tier": "goal_reduction",
                               "forward_map": { "text": "$|x|<1/2$ 代值求和" }, "reverse_map": null,
                               "preconditions": [{ "guard_id": "radius_half", "predicate": { "text": "$|x|<1/2$" } }],
                               "lost_information": [{ "short": "收敛域外不可代值", "claim": "x=1 发散", "direction": "source_has_target_lacks" }],
                               "exclusions": [{ "case": { "text": "$x=1$" }, "kind": "diverges", "reason": "发散", "evidence_refs": ["$new:ev.x1"] }] } },
                { "local_ref": "t.eval_fps_rev", "kind": "transport", "op": "create",
                  "payload": { "label": "解析函数泰勒展开反向运输", "source_representation": "$new:r.eval", "target_representation": "$new:r.fps",
                               "transport_tier": "embedding", "forward_map": { "text": "Taylor 系数" } } },
                { "local_ref": "tr.split", "kind": "proof_transition", "op": "create",
                  "payload": { "transition_kind": "case_split", "input_states": ["$new:st.root"], "output_states": ["$new:st.z", "$new:st.nz"], "operator_label": "分情况" } },
                { "local_ref": "tr.extract", "kind": "proof_transition", "op": "create",
                  "payload": { "transition_kind": "transport_step", "input_states": ["$new:st.root"], "output_states": ["$new:st.seq"], "operator_label": "提取系数",
                               "transport_ref": { "transport": "$new:t.seq_fps", "direction": "reverse" } } },
                { "local_ref": "tr.rev_ok", "kind": "proof_transition", "op": "create",
                  "payload": { "transition_kind": "transport_step", "input_states": ["$new:st.root"], "output_states": ["$new:st.z"], "operator_label": "经反向运输返回",
                               "transport_ref": { "transport": "$new:t.fps_eval", "direction": "reverse", "reverse_transport": "$new:t.eval_fps_rev" } } },
                { "local_ref": "e.method", "kind": "semantic_entity", "op": "create",
                  "payload": { "semantic_kind": "method_pattern", "home_theory": "$new:e.th",
                               "preferred_labels": [{ "lang": "zh", "label": "母函数解法" }, { "lang": "en", "label": "OGF method" }],
                               "method_pattern": { "applicability_guards": [{ "guard_id": "g1", "predicate": { "text": "常系数" } }],
                                                   "input_contract": { "text": "递推" }, "output_contract": { "text": "闭式" },
                                                   "instance_refs": ["$new:e.proof"], "macro_refs": ["$new:x.ogf"] } } },
                { "local_ref": "x.ogf", "kind": "macro", "op": "create",
                  "payload": { "label": "一阶常系数母函数宏", "extension_kind": "bridge",
                               "parameters": [{ "name": "r", "type": "Q", "role": "parameter" }],
                               "contract": { "text": "$a_n = c r^n$" },
                               "declaration": "$new:e.decl", "method_pattern": "$new:e.method",
                               "expansion_refs": [{ "kind": "transport", "id": "$new:t.seq_fps" }, { "kind": "inference", "id": "$new:inf.inner" }],
                               "trigger_cues": [{ "text": "移位消项求解一阶线性递推" }],
                               "scope": "theory",
                               "value_notes": { "compression_note": "4步折1步", "transfer_note": "任意 r", "pedagogical_note": "可展开" } } },
                { "local_ref": "x.boundary", "kind": "macro", "op": "create",
                  "payload": { "label": "外部CAS信任边界宏", "extension_kind": "interface", "parameters": [],
                               "contract": { "text": "外包符号展开" }, "expansion_refs": [],
                               "trust_boundary_note": "由 Sage 回执支撑", "evidence_refs": ["$new:ev.sage"], "scope": "document" } },
                { "local_ref": "inf.inner", "kind": "inference", "op": "create",
                  "payload": { "representation": "$new:r.fps", "conclusion": "$new:st.z", "premises": [], "aggregation": "AND",
                               "level": "tactic_level", "operator_label": "直接闭合" } },
                { "local_ref": "inf.join", "kind": "inference", "op": "create",
                  "payload": { "representation": "$new:r.fps", "conclusion": "$new:st.root", "premises": ["$new:st.z", "$new:st.nz"], "aggregation": "AND",
                               "level": "macro_level", "macro_ref": "$new:x.ogf", "operator_label": "分情况汇合",
                               "witness_transition": "$new:tr.split", "expands_to": ["$new:inf.inner"] } },
                { "local_ref": "e.proof", "kind": "semantic_entity", "op": "create",
                  "payload": { "semantic_kind": "proof", "home_theory": "$new:e.th",
                               "preferred_labels": [{ "lang": "zh", "label": "递推推理证明" }, { "lang": "en", "label": "Proof" }],
                               "proof": { "target_declaration": "$new:e.decl", "proof_strategy_kind": "transport", "inference_refs": ["$new:inf.join"] } } }
        ])
        .as_array()
        .unwrap()
        .clone(),
    );
    let (ok, is_err) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e4-valid",
            "rationale": "【正常建图】E4 D/T/X 端到端闭环（含双向/单向运输、宏展开、AND 推理与反例）",
            "target_object": "t.seq_fps",
            "serves": "exploration",
            "proposed_objects": objs
        }),
    );
    assert!(!is_err, "{ok}");
    assert_eq!(ok["status"], "staged", "{ok}");

    let sid = |k: &str| ok["staged_ids"][k].as_str().unwrap().to_owned();
    let t_seq_id = sid("t.seq_fps");
    let mac_id = sid("x.ogf");
    let inf_id = sid("inf.join");
    let r_seq_id = sid("r.seq");
    let r_fps_id = sid("r.fps");
    let st_root_id = sid("st.root");
    let st_seq_id = sid("st.seq");
    let t_eval_id = sid("t.fps_eval");
    let st_z_id = sid("st.z");
    let st_nz_id = sid("st.nz");
    let e_proof_id = sid("e.proof");
    let e_method_id = sid("e.method");

    // graph.get: derived fields, direction_semantics, reuse_sites, extension_event.
    let (got_t, _) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": t_seq_id, "scope": "investigation" }),
    );
    assert_eq!(
        got_t["node"]["semantic"]["verification_status"], "computation_checked",
        "{got_t}"
    );
    let (got_inf, _) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": inf_id, "scope": "investigation" }),
    );
    assert_eq!(
        got_inf["node"]["semantic"]["certification_status"], "candidate",
        "{got_inf}"
    );
    assert_eq!(
        got_inf["node"]["direction_semantics"]["certificate_direction"],
        "premises_to_goal"
    );
    assert_eq!(
        got_inf["node"]["direction_semantics"]["search_direction"],
        "goal_to_premises"
    );
    let (got_mac, _) = call(
        &f.server,
        "graph.get",
        json!({ "node_id": mac_id, "scope": "investigation" }),
    );
    assert_eq!(got_mac["node"]["reuse_sites"], json!([inf_id]), "{got_mac}");
    assert_eq!(
        got_mac["node"]["extension_event"]["derivation"],
        "map_object_revision"
    );
    assert_eq!(got_mac["node"]["semantic"]["validity"], "unverified");

    // graph.neighborhood: Transport visible in heuristic; Inference visible in proof_local.
    let (nb_h, _) = call(
        &f.server,
        "graph.neighborhood",
        json!({ "node_id": t_seq_id, "preset": "heuristic", "scope": "investigation" }),
    );
    let h_rels: Vec<&str> = nb_h["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["relation"].as_str())
        .collect();
    assert!(
        h_rels.contains(&"transports_from") && h_rels.contains(&"transports_to"),
        "{h_rels:?}"
    );
    let (nb_pl, _) = call(
        &f.server,
        "graph.neighborhood",
        json!({ "node_id": inf_id, "preset": "proof_local", "scope": "investigation" }),
    );
    let pl_rels: Vec<&str> = nb_pl["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["relation"].as_str())
        .collect();
    for rel in [
        "has_premise",
        "concludes",
        "invokes_macro",
        "witnessed_by",
        "expands_to",
        "has_inference",
    ] {
        assert!(pl_rels.contains(&rel), "missing {rel} in {pl_rels:?}");
    }
    let (nb_m, _) = call(
        &f.server,
        "graph.neighborhood",
        json!({ "node_id": e_method_id, "preset": "semantic_only", "scope": "investigation" }),
    );
    let m_rels: Vec<&str> = nb_m["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["relation"].as_str())
        .collect();
    assert!(
        m_rels.contains(&"implemented_by_macro"),
        "missing implemented_by_macro in {m_rels:?}"
    );
    let _ = e_proof_id;

    // workspace.search finds transport by label and macro by E-H2 trigger_cues in investigation scope.
    let (sr_t, _) = call(
        &f.server,
        "workspace.search",
        json!({ "query": "双程运输", "kinds": ["transport"], "scope": "investigation" }),
    );
    assert!(
        sr_t["groups"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["kind"] == "transport" && !g["hits"].as_array().unwrap().is_empty()),
        "{sr_t}"
    );
    let (sr_m, _) = call(
        &f.server,
        "workspace.search",
        json!({ "query": "移位消项", "kinds": ["macro"], "scope": "investigation" }),
    );
    assert!(
        sr_m["groups"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["kind"] == "macro" && !g["hits"].as_array().unwrap().is_empty()),
        "{sr_m}"
    );

    // 2. Precheck negatives: forbidden_system_kind, forbidden_server_field, invalid_enum_value.
    let (bad1, _) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e4-bad-precheck",
            "rationale": "【纠错重连】E4 precheck 反向测试",
            "proposed_objects": [
                { "local_ref": "sys", "kind": "source_artifact", "op": "create", "payload": {} },
                { "local_ref": "b.inf", "kind": "inference", "op": "create",
                  "payload": { "representation": r_fps_id, "conclusion": st_root_id, "premises": [], "aggregation": "AND",
                               "level": "tactic_level", "operator_label": "x", "certification_status": "certified" } },
                { "local_ref": "b.tr", "kind": "transport", "op": "create",
                  "payload": { "label": "x", "source_representation": r_seq_id, "target_representation": r_fps_id,
                               "transport_tier": "invalid_tier", "forward_map": { "text": "x" } } },
                { "local_ref": "b.mac", "kind": "macro", "op": "create",
                  "payload": { "label": "x", "extension_kind": "bridge", "contract": { "text": "x" },
                               "scope": "theory", "validity": "verified" } }
            ]
        }),
    );
    assert_eq!(bad1["status"], "blocked", "{bad1}");
    let b1 = diag_codes(&bad1);
    for expected in [
        "forbidden_system_kind",
        "forbidden_server_field",
        "invalid_enum_value",
    ] {
        assert!(
            b1.contains(&expected.to_owned()),
            "missing {expected} in {b1:?}"
        );
    }

    // 3. Planner negatives: self_cyclic_inference, cross_representation_inference,
    //    inference_expansion_cycle, same_representation_transport, missing_reverse_map,
    //    unidirectional_transport_reversal, unexpandable_macro, macro_cycle.
    let (bad2, _) = call(
        &f.server,
        "propose_changes",
        json!({
            "request_id": "e4-bad-plan",
            "rationale": "【纠错重连】E4 planner 反向测试",
            "proposed_objects": [
                { "local_ref": "i.self", "kind": "inference", "op": "create",
                  "payload": { "representation": r_fps_id, "conclusion": st_root_id, "premises": [st_root_id], "aggregation": "AND",
                               "level": "tactic_level", "operator_label": "loop" } },
                { "local_ref": "i.xrep", "kind": "inference", "op": "create",
                  "payload": { "representation": r_fps_id, "conclusion": st_root_id, "premises": [st_seq_id], "aggregation": "AND",
                               "level": "tactic_level", "operator_label": "cross" } },
                { "local_ref": "i.c1", "kind": "inference", "op": "create",
                  "payload": { "representation": r_fps_id, "conclusion": st_root_id, "premises": [], "aggregation": "AND",
                               "level": "tactic_level", "operator_label": "c1", "expands_to": ["$new:i.c2"] } },
                { "local_ref": "i.c2", "kind": "inference", "op": "create",
                  "payload": { "representation": r_fps_id, "conclusion": st_nz_id, "premises": [], "aggregation": "AND",
                               "level": "tactic_level", "operator_label": "c2", "expands_to": ["$new:i.c1"] } },
                { "local_ref": "t.bad", "kind": "transport", "op": "create",
                  "payload": { "label": "bad", "source_representation": r_fps_id, "target_representation": r_fps_id,
                               "transport_tier": "equivalence", "forward_map": { "text": "id" }, "reverse_map": null } },
                { "local_ref": "tr.bad_rev", "kind": "proof_transition", "op": "create",
                  "payload": { "transition_kind": "transport_step", "input_states": [st_root_id], "output_states": [st_z_id],
                               "operator_label": "非法反转", "transport_ref": { "transport": t_eval_id, "direction": "reverse" } } },
                { "local_ref": "m.empty", "kind": "macro", "op": "create",
                  "payload": { "label": "blackbox", "extension_kind": "schema", "contract": { "text": "x" },
                               "expansion_refs": [], "scope": "global" } },
                { "local_ref": "m.cyc", "kind": "macro", "op": "create",
                  "payload": { "label": "rec", "extension_kind": "bridge", "contract": { "text": "x" },
                               "expansion_refs": [{ "kind": "inference", "id": "$new:i.mc" }], "scope": "theory" } },
                { "local_ref": "i.mc", "kind": "inference", "op": "create",
                  "payload": { "representation": r_fps_id, "conclusion": st_nz_id, "premises": [st_z_id], "aggregation": "AND",
                               "level": "macro_level", "macro_ref": "$new:m.cyc", "operator_label": "call self" } }
            ]
        }),
    );
    assert_eq!(bad2["status"], "blocked", "{bad2}");
    let b2 = diag_codes(&bad2);
    for expected in [
        "self_cyclic_inference",
        "cross_representation_inference",
        "inference_expansion_cycle",
        "same_representation_transport",
        "missing_reverse_map",
        "unidirectional_transport_reversal",
        "unexpandable_macro",
        "macro_cycle",
    ] {
        assert!(
            b2.contains(&expected.to_owned()),
            "missing {expected} in {b2:?}"
        );
    }
}
