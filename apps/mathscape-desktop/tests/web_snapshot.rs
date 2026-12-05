use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use mathscape_desktop::{
    DesktopService, DesktopServiceError, PdfImportOutcome, WebImportError, WebImportOptions,
};
use mathscape_store_sqlite::MaterialOrigin;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

const ARTICLE: &str = include_str!("../../../testdata/web_snapshot/article.html");
const DYNAMIC: &str = include_str!("../../../testdata/web_snapshot/dynamic.html");
/// A 1x1 PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];
const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn create(case: &str) -> Self {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(".test-runs")
            .join(format!("{case}-{timestamp}-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn cleanup(self) {
        let parent = self.0.parent().unwrap().to_owned();
        fs::remove_dir_all(self.0).unwrap();
        let _ = fs::remove_dir(parent);
    }
}

fn html(body: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body.as_bytes().to_vec(), "text/html; charset=utf-8")
}

async fn article_server() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/go"))
        .respond_with(ResponseTemplate::new(302).insert_header("location", "/post/rank-nullity"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/post/rank-nullity"))
        .respond_with(html(ARTICLE))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/post/img/kernel.png"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(PNG.to_vec(), "image/png"))
        .mount(&server)
        .await;
    // Declared as PNG, but the bytes say SVG: it is not stored.
    Mock::given(method("GET"))
        .and(path("/post/img/diagram.svg"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(SVG.as_bytes().to_vec(), "image/png"))
        .mount(&server)
        .await;
    server
}

/// Loopback fixtures need the private-host allowance the app never grants.
fn local() -> WebImportOptions {
    WebImportOptions {
        archive_raw_html: true,
        allow_private_hosts: true,
    }
}

#[tokio::test]
async fn saves_a_static_page_as_markdown_with_local_images_and_archived_html() {
    let directory = TestDirectory::create("web-snapshot");
    let server = article_server().await;
    let workspace = directory.path().join("workspace");
    let service = DesktopService::open(&workspace).unwrap();
    let requested = format!("{}/go#section", server.uri());

    let result = service
        .import_web_page_with_snapshot(&requested, local())
        .await
        .unwrap();
    let imported = result.imported();
    assert_eq!(imported.outcome(), PdfImportOutcome::Inserted);
    assert_eq!(imported.title(), "秩–零化度定理 | 线性代数笔记");
    let artifact_id = imported.artifact_id().to_owned();

    // Provenance: where it came from, after the redirect, and how it was made.
    let detail = imported.detail().clone();
    assert_eq!(detail.requested_url, format!("{}/go", server.uri()));
    assert_eq!(
        detail.final_url,
        format!("{}/post/rank-nullity", server.uri())
    );
    assert_eq!(detail.redirects, std::slice::from_ref(&detail.final_url));
    assert_eq!(detail.http_status, 200);
    assert_eq!(detail.charset, "UTF-8");
    assert_eq!(detail.author.as_deref(), Some("Ada Lovelace"));
    assert_eq!(detail.extractor, "mathscape-web-extract/1");
    assert!(detail.fetched_at.starts_with("unix:"));

    // The material list shows it as a web extract; no conversion run was invented.
    let [material] = result.snapshot().materials() else {
        panic!("one material expected");
    };
    assert_eq!(material.artifact_id(), artifact_id);
    assert_eq!(material.origin(), MaterialOrigin::WebExtract);
    assert_eq!(material.source_url(), Some(detail.final_url.as_str()));
    assert_eq!(result.snapshot().conversion_count(), 0);

    // The Reader's version: cleaned Markdown, anchored into blocks like any other.
    let document = service.markdown_document(&artifact_id, None).unwrap();
    let text = &document.source;
    assert!(
        text.starts_with(
            "# 秩–零化度定理\n\n设 *T* 是有限维空间 $V$ 上的线性映射，则有下面的**维数公式**。"
        ),
        "{text}"
    );
    assert!(
        text.contains("$$\n\\dim V = \\operatorname{rank} T + \\operatorname{nullity} T\n$$"),
        "{text}"
    );
    assert!(
        text.contains("MathJax 写法 \\(\\ker T\\) 与 $\\operatorname{im} T$ 也保留。"),
        "{text}"
    );
    assert!(
        text.contains(
            "| 映射 | 秩 | 零化度 |\n| --- | --- | --- |\n| 零映射 | 0 | n |\n| 恒等映射 | n | 0 |"
        ),
        "{text}"
    );
    assert!(
        text.contains("[Axler 的书](https://example.org/axler)"),
        "{text}"
    );
    for gone in [
        "首页",
        "版权所有",
        "订阅",
        "fetch(",
        "changed by script",
        "color: red",
        "javascript:",
        "onclick",
        "iframe",
        "<",
    ] {
        assert!(!text.contains(gone), "{gone} should be cleaned out: {text}");
    }
    assert!(document.blocks.len() >= 8);

    // One image stored once, referred to by a local path, readable offline.
    let [resource] = detail.resources.as_slice() else {
        panic!("one stored image expected: {:?}", detail.resources);
    };
    assert_eq!(resource.media_type, "image/png");
    assert_eq!(
        resource.source_url,
        format!("{}/post/img/kernel.png", server.uri())
    );
    assert!(resource.path.starts_with("resources/") && resource.path.ends_with(".png"));
    assert_eq!(text.matches(&format!("]({})", resource.path)).count(), 2);
    assert!(
        text.contains(&format!(
            "![核与像的示意图]({})\n\n*图 1：核与像*",
            resource.path
        )),
        "{text}"
    );
    assert!(
        !text.contains(&server.uri()),
        "no remote image address is left in the text"
    );
    let info = serde_json::to_value(service.content_info(&artifact_id).unwrap()).unwrap();
    assert_eq!(info["contexts"], serde_json::json!([]));
    assert_eq!(
        info["resources"],
        serde_json::json!([{ "path": resource.path, "artifact_id": resource.artifact_id }])
    );
    assert_eq!(
        service
            .read_artifact_bytes(&resource.artifact_id, 0, PNG.len() as u32)
            .unwrap(),
        PNG
    );

    // What could not be stored is said in the text and in the record.
    assert!(text.contains("*[图片未保存：交换图]*"), "{text}");
    assert!(text.contains("*[图片未保存：不存在]*"), "{text}");
    assert!(text.contains("*[图片未保存：内网]*"), "{text}");
    assert_eq!(detail.skipped_resources.len(), 3);
    assert!(detail.skipped_resources[0].reason.contains("不是可显示的"));
    assert!(detail.skipped_resources[1].reason.contains("404"));

    // The response bytes are archived as received, apart from the reading version.
    let raw = detail.raw_html.clone().expect("raw HTML archived");
    assert_ne!(raw.artifact_id, artifact_id);
    assert_eq!(raw.byte_size, ARTICLE.len() as u64);
    let raw_info = serde_json::to_value(service.content_info(&raw.artifact_id).unwrap()).unwrap();
    assert_eq!(raw_info["media_type"], "text/html");
    assert_eq!(
        service
            .read_artifact_bytes(&raw.artifact_id, 0, ARTICLE.len() as u32)
            .unwrap(),
        ARTICLE.as_bytes()
    );
    // It is not a material, and cannot be opened as a Markdown document.
    assert!(service.markdown_document(&raw.artifact_id, None).is_err());

    // Same page again: same snapshot, the first record stands.
    let again = service
        .import_web_page(&detail.final_url, local())
        .await
        .unwrap();
    assert_eq!(again.outcome(), PdfImportOutcome::Deduplicated);
    assert_eq!(again.artifact_id(), artifact_id);
    assert_eq!(again.detail().fetched_at, detail.fetched_at);
    assert_eq!(service.snapshot().unwrap().materials().len(), 1);

    // The page changed: a new snapshot; the old one is untouched.
    server.reset().await;
    Mock::given(method("GET"))
        .and(path("/post/rank-nullity"))
        .respond_with(html(&ARTICLE.replace("维数公式", "维数公式（修订）")))
        .mount(&server)
        .await;
    let revised = service
        .import_web_page(&detail.final_url, local())
        .await
        .unwrap();
    assert_ne!(revised.artifact_id(), artifact_id);
    assert!(
        revised.detail().resources.is_empty(),
        "images are gone from the server now"
    );
    let reopened = DesktopService::open(&workspace).unwrap();
    assert_eq!(reopened.snapshot().unwrap().materials().len(), 2);
    assert_eq!(
        reopened
            .markdown_document(&artifact_id, None)
            .unwrap()
            .source,
        *text
    );
    let info = serde_json::to_value(reopened.content_info(&artifact_id).unwrap()).unwrap();
    assert_eq!(info["resources"][0]["artifact_id"], resource.artifact_id);

    // Without the archive option no HTML is kept.
    let no_archive = service
        .import_web_page(
            &detail.final_url,
            WebImportOptions {
                archive_raw_html: false,
                allow_private_hosts: true,
            },
        )
        .await
        .unwrap();
    // Same text from the same address: the earlier record (with its archive) stands.
    assert_eq!(no_archive.artifact_id(), revised.artifact_id());

    directory.cleanup();
}

#[tokio::test]
async fn pages_that_cannot_be_saved_leave_nothing_behind() {
    let directory = TestDirectory::create("web-snapshot-rejects");
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/app"))
        .respond_with(html(DYNAMIC))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/paper.pdf"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(b"%PDF-1.7".to_vec(), "application/pdf"),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/huge"))
        .respond_with(html(&"<p>x</p>".repeat(1024 * 1024 + 8)))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/loop"))
        .respond_with(ResponseTemplate::new(301).insert_header("location", "/loop"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/to-file"))
        .respond_with(ResponseTemplate::new(302).insert_header("location", "file:///etc/passwd"))
        .mount(&server)
        .await;
    let workspace = directory.path().join("workspace");
    let service = DesktopService::open(&workspace).unwrap();
    let url = |path: &str| format!("{}{path}", server.uri());
    let error = |result: Result<_, DesktopServiceError>| match result {
        Err(DesktopServiceError::WebImport(error)) => error,
        other => panic!(
            "a web import error expected, got {:?}",
            other.map(|_: mathscape_desktop::WebImportItem| ())
        ),
    };

    assert_eq!(
        error(service.import_web_page(&url("/app"), local()).await),
        WebImportError::NoStaticContent
    );
    assert!(
        WebImportError::NoStaticContent
            .to_string()
            .contains("Markdown")
    );
    assert_eq!(
        error(service.import_web_page(&url("/paper.pdf"), local()).await),
        WebImportError::NotHtml("application/pdf".into())
    );
    assert_eq!(
        error(service.import_web_page(&url("/huge"), local()).await),
        WebImportError::PageTooLarge
    );
    assert_eq!(
        error(service.import_web_page(&url("/missing"), local()).await),
        WebImportError::HttpStatus(404)
    );
    assert_eq!(
        error(service.import_web_page(&url("/loop"), local()).await),
        WebImportError::TooManyRedirects
    );
    assert_eq!(
        error(service.import_web_page(&url("/to-file"), local()).await),
        WebImportError::UnsupportedScheme("file".into())
    );
    assert!(matches!(
        error(
            service
                .import_web_page("ftp://example.org/a.html", local())
                .await
        ),
        WebImportError::UnsupportedScheme(_)
    ));
    assert!(matches!(
        error(service.import_web_page("   ", local()).await),
        WebImportError::InvalidUrl(_)
    ));

    // The app's own policy: no loopback or private hosts, first hop or redirect.
    let strict = WebImportOptions::default();
    assert!(matches!(
        error(service.import_web_page(&url("/app"), strict).await),
        WebImportError::PrivateHost(_)
    ));
    assert!(matches!(
        error(
            service
                .import_web_page("http://localhost:1/x", strict)
                .await
        ),
        WebImportError::PrivateHost(_)
    ));

    let snapshot = service.snapshot().unwrap();
    assert_eq!(snapshot.artifact_count(), 0);
    assert!(snapshot.materials().is_empty());
    directory.cleanup();
}

#[tokio::test]
async fn saved_web_page_enters_study_mode_and_scaffolds_outline_idempotently() {
    let directory = TestDirectory::create("web-snapshot-study-outline");
    let server = article_server().await;
    let workspace = directory.path().join("workspace");
    let service = DesktopService::open(&workspace).unwrap();
    let requested = format!("{}/post/rank-nullity", server.uri());

    let imported = service.import_web_page(&requested, local()).await.unwrap();
    let artifact_id = imported.artifact_id().to_owned();

    // Before scaffolding, the saved web page is already listed in Study Mode.
    let before = service.learning_view(false).unwrap();
    let mat_before = before
        .materials
        .iter()
        .find(|m| m.artifact_id == artifact_id)
        .expect("saved web page must appear in LearningView before discovery");
    assert!(mat_before.outline_units.is_empty());

    // Deterministic outline scaffolding creates anchored section units on the map.
    let first = service.scaffold_markdown_outline(&artifact_id).unwrap();
    assert!(first.created_units >= 1);
    assert_eq!(first.skipped_existing, 0);
    assert_eq!(first.total_units, first.created_units);

    let after = service.learning_view(false).unwrap();
    let mat_after = after
        .materials
        .iter()
        .find(|m| m.artifact_id == artifact_id)
        .unwrap();
    assert_eq!(mat_after.outline_units.len(), first.total_units);

    // Repeating scaffolding is idempotent and creates no duplicates.
    let second = service.scaffold_markdown_outline(&artifact_id).unwrap();
    assert_eq!(second.created_units, 0);
    assert_eq!(second.skipped_existing, first.total_units);

    directory.cleanup();
}
