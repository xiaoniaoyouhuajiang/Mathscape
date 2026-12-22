use futures::{SinkExt, StreamExt};
use mathscape_desktop::{CreateInkDocumentRequest, DesktopService};
use mathscape_domain::{
    INK_LAN_PROTOCOL_VERSION, InkLabDocument, InkLabOperation, InkLanOperation,
};
use mathscape_llm::MemoryCredentialResolver;
use mathscape_store_sqlite::{
    InkLifecycleRequest, InkPairingOffer, InkRenameRequest, SqliteArtifactStore,
};
use rustls::pki_types::{CertificateDer, pem::PemObject};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream, connect_async_tls_with_config,
    tungstenite::{Message, client::IntoClientRequest},
};
type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

struct Fixture {
    root: PathBuf,
    service: DesktopService,
    base: String,
    port: u16,
    document: InkLabDocument,
    operation: InkLabOperation,
    client: reqwest::Client,
    tls: Arc<rustls::ClientConfig>,
}
impl Fixture {
    async fn new(name: &str) -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(".test-runs")
            .join(format!(
                "lan-{name}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        fs::create_dir_all(&root).unwrap();
        let service = DesktopService::open_with_credential_store(
            &root,
            Arc::new(MemoryCredentialResolver::default()),
        )
        .unwrap();
        let mut document: InkLabDocument =
            serde_json::from_str(include_str!("../../../testdata/ink/p0/trace.json")).unwrap();
        let operation = document.operations[0].clone();
        document.operations.clear();
        service
            .create_ink_document(CreateInkDocumentRequest {
                document: document.clone(),
                session_id: "native-session".into(),
                writer_id: "desktop-local".into(),
                device: json!({"source":"desktop"}),
                request_id: None,
                title_mode: None,
            })
            .unwrap();
        let status = service.start_ink_lan(Some(0)).await.unwrap();
        let base = format!("https://127.0.0.1:{}", status.port);
        let pem = fs::read(root.join("ink-lan/trust/ca.crt")).unwrap();
        let client = reqwest::Client::builder()
            .tls_certs_only([reqwest::Certificate::from_pem(&pem).unwrap()])
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap();
        let mut roots = rustls::RootCertStore::empty();
        roots
            .add(CertificateDer::from_pem_slice(&pem).unwrap())
            .unwrap();
        let tls = Arc::new(
            rustls::ClientConfig::builder()
                .with_root_certificates(roots)
                .with_no_client_auth(),
        );
        Self {
            root,
            service,
            base,
            port: status.port,
            document,
            operation,
            client,
            tls,
        }
    }
    async fn pair(&self) -> Value {
        let pairing = self
            .service
            .create_ink_pairing(self.document.document_id.clone(), 0)
            .await
            .unwrap();
        let token = pairing.urls[0].split("#pair=").nth(1).unwrap();
        self.client.post(format!("{}/api/pair",self.base)).header("Origin",&self.base).json(&json!({"pairing_token":token,"resume_secret":"2".repeat(64),"device":{"model":"fixture"}})).send().await.unwrap().error_for_status().unwrap().json::<Value>().await.unwrap()["lease"].clone()
    }
    async fn socket(&self, client: &str) -> Socket {
        self.socket_as(client, &"2".repeat(64)).await
    }
    async fn socket_as(&self, client: &str, credential: &str) -> Socket {
        self.connect_writer(client, credential, "").await
    }
    async fn connect_writer(&self, client: &str, credential: &str, query: &str) -> Socket {
        let mut request = format!("wss://127.0.0.1:{}/api/ws{query}", self.port)
            .into_client_request()
            .unwrap();
        request
            .headers_mut()
            .insert("origin", self.base.parse().unwrap());
        let (mut socket, _) = connect_async_tls_with_config(
            request,
            None,
            false,
            Some(Connector::Rustls(self.tls.clone())),
        )
        .await
        .unwrap();
        socket.send(Message::Text(json!({"type":"hello","protocol_version":INK_LAN_PROTOCOL_VERSION,"credential":credential,"client_id":client}).to_string().into())).await.unwrap();
        socket
    }
    async fn standby_socket_on(
        &self,
        port: u16,
        client: &str,
        standby_token: Option<&str>,
        credential: Option<&str>,
    ) -> Socket {
        let base = format!("https://127.0.0.1:{port}");
        let mut request = format!("wss://127.0.0.1:{port}/api/ws")
            .into_client_request()
            .unwrap();
        request
            .headers_mut()
            .insert("origin", base.parse().unwrap());
        let (mut socket, _) = connect_async_tls_with_config(
            request,
            None,
            false,
            Some(Connector::Rustls(self.tls.clone())),
        )
        .await
        .unwrap();
        socket
            .send(Message::Text(
                json!({
                    "type": "hello_standby",
                    "protocol_version": INK_LAN_PROTOCOL_VERSION,
                    "client_id": client,
                    "standby_token": standby_token,
                    "credential": credential,
                })
                .to_string()
                .into(),
            ))
            .await
            .unwrap();
        socket
    }
    async fn claim(&self, url: &str, credential: &str) -> reqwest::Response {
        let token = url.split("#pair=").nth(1).unwrap_or(url);
        self.client
            .post(format!("{}/api/pair", self.base))
            .header("Origin", &self.base)
            .json(&json!({"pairing_token":token,"resume_secret":credential,"device":{"model":"fixture"}}))
            .send()
            .await
            .unwrap()
    }
    async fn handoff(&self, body: &Value) -> reqwest::Response {
        self.client
            .post(format!("{}/api/setup/handoff", self.base))
            .header("Origin", &self.base)
            .json(body)
            .send()
            .await
            .unwrap()
    }
    async fn complete_setup(&self, token: &str) {
        self.client
            .post(format!("{}/api/setup/check", self.base))
            .header("Origin", &self.base)
            .json(&json!({"token":token,"check":{"secure_context":true,"indexed_db":true,"service_worker":true,"user_agent":"fixture"}}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    }
    async fn cleanup(self) {
        self.service.shutdown_ink_lan(false).await.unwrap();
        fs::remove_dir_all(self.root).unwrap();
    }
}
async fn next(socket: &mut Socket) -> Value {
    loop {
        match tokio::time::timeout(Duration::from_secs(10), socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
        {
            Message::Text(value) => return serde_json::from_str(&value).unwrap(),
            Message::Ping(value) => {
                socket.send(Message::Pong(value)).await.unwrap();
            }
            other => panic!("unexpected socket message: {other:?}"),
        }
    }
}

#[tokio::test]
async fn https_pairing_ws_durable_ack_replay_and_snapshot_share_the_desktop_store() {
    let f = Fixture::new("durable").await;
    assert!(
        reqwest::Client::new()
            .get(format!("{}/health", f.base))
            .send()
            .await
            .is_err()
    ); // Unknown CA is not trusted.
    assert_eq!(
        f.client
            .get(format!("{}/health", f.base))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        f.client
            .get(format!("{}/mathscape.sqlite3", f.base))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    let lease = f.pair().await;
    let mut socket = f.socket("client-one").await;
    let context = next(&mut socket).await;
    assert_eq!(context["type"], "session_context");
    assert_eq!(context["head_seq"], 0);
    let request = InkLanOperation {
        protocol_version: INK_LAN_PROTOCOL_VERSION.into(),
        request_id: "durable-request".into(),
        document_id: f.document.document_id.clone(),
        session_id: lease["session_id"].as_str().unwrap().into(),
        writer_epoch: lease["writer_epoch"].as_u64().unwrap(),
        operation_id: f.operation.command_id().into(),
        client_seq: 1,
        previous_operation_id: None,
        metadata: f.document.metadata(),
        operation: f.operation.clone(),
    };
    socket
        .send(Message::Text(
            json!({"type":"operation_submit","request":request})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    let ack = next(&mut socket).await;
    assert_eq!(ack["type"], "operation_ack");
    assert_eq!(ack["receipt"]["durable"], true);
    socket
        .send(Message::Text(
            json!({"type":"operation_submit","request":request})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    let replay = next(&mut socket).await;
    assert_eq!(replay["receipt"]["replayed"], true);
    assert_eq!(context["capabilities"]["clip_tray"], true);
    let stroke = &serde_json::to_value(&f.operation).unwrap()["stroke"];
    let add = json!({"type":"clip_sync","request_id":"stage-1","edit":{"kind":"add","clip":{
        "clip_id":"c1","page_id":stroke["page_id"],"stroke_ids":[stroke["id"]],
        "captured_head_seq":1,"label":"first","created_at":"t1"
    }}});
    send_json(&mut socket, add.clone()).await;
    let staged = next(&mut socket).await;
    assert_eq!(staged["tray"]["revision"], 1);
    assert_eq!(
        f.service
            .ink_lan_mirror(&f.document.document_id, 1)
            .unwrap()
            .delta
            .clip_revision,
        1
    );
    let mut db = mathscape_store_sqlite::SqliteArtifactStore::open(
        &f.service.workspace_root().join("mathscape.sqlite3"),
    )
    .unwrap();
    let rename =
        serde_json::from_value(json!({"kind":"rename","clip_id":"c1","label":"desktop"})).unwrap();
    db.sync_ink_clips(
        &f.document.document_id,
        None,
        0,
        None,
        "rename-1",
        Some(rename),
    )
    .unwrap();
    send_json(&mut socket, add.clone()).await;
    let replayed = next(&mut socket).await;
    assert_eq!(replayed["tray"]["revision"], 2);
    assert_eq!(replayed["tray"]["clips"][0]["label"], "desktop");
    let mut conflicting = add;
    conflicting["edit"]["clip"]["label"] = json!("stale");
    send_json(&mut socket, conflicting).await;
    assert_eq!(next(&mut socket).await["type"], "clip_rejected");
    drop(db);
    assert_eq!(
        f.service
            .open_ink_document(f.document.document_id.clone())
            .unwrap()
            .unwrap()
            .head_seq,
        1
    );
    socket
        .send(Message::Text(
            json!({"type":"snapshot_request","request_id":"remote-snapshot","expected_head":1})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    let saved = next(&mut socket).await;
    assert_eq!(saved["type"], "snapshot_receipt");
    assert_eq!(saved["through_seq"], 1);
    assert_eq!(
        f.service
            .list_ink_snapshots(f.document.document_id.clone())
            .unwrap()
            .len(),
        1
    );
    socket.close(None).await.unwrap();
    f.cleanup().await;
}

#[tokio::test]
async fn pairing_is_single_use_origin_checked_and_scoped_to_one_document() {
    let f = Fixture::new("scope").await;
    let pairing = f
        .service
        .create_ink_pairing(f.document.document_id.clone(), 0)
        .await
        .unwrap();
    let token = pairing.urls[0].split("#pair=").nth(1).unwrap();
    let body = json!({"pairing_token":token,"resume_secret":"2".repeat(64),"device":{}});
    assert_eq!(
        f.client
            .post(format!("{}/api/pair", f.base))
            .header("Origin", "https://unrelated.example")
            .json(&body)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        f.client
            .post(format!("{}/api/pair", f.base))
            .json(&body)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    let lease = f
        .client
        .post(format!("{}/api/pair", f.base))
        .header("Origin", &f.base)
        .json(&body)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["lease"]
        .clone();
    let retry = f
        .client
        .post(format!("{}/api/pair", f.base))
        .header("Origin", &f.base)
        .json(&body)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(retry["lease"], lease);
    let mut changed = body;
    changed["resume_secret"] = "3".repeat(64).into();
    assert_eq!(
        f.client
            .post(format!("{}/api/pair", f.base))
            .header("Origin", &f.base)
            .json(&changed)
            .send()
            .await
            .unwrap()
            .status(),
        409
    );
    let mut socket = f.socket("client-one").await;
    assert_eq!(next(&mut socket).await["type"], "session_context");
    let mut second = f.socket("other-tab").await;
    assert_eq!(next(&mut second).await["code"], "device_busy");
    let mut other = f.document.clone();
    other.document_id = "other-document".into();
    f.service
        .create_ink_document(CreateInkDocumentRequest {
            document: other.clone(),
            session_id: "other-local".into(),
            writer_id: "desktop-local".into(),
            device: json!({}),
            request_id: None,
            title_mode: None,
        })
        .unwrap();
    let request = InkLanOperation {
        protocol_version: INK_LAN_PROTOCOL_VERSION.into(),
        request_id: "scope-request".into(),
        document_id: other.document_id.clone(),
        session_id: lease["session_id"].as_str().unwrap().into(),
        writer_epoch: lease["writer_epoch"].as_u64().unwrap(),
        operation_id: f.operation.command_id().into(),
        client_seq: 1,
        previous_operation_id: None,
        metadata: other.metadata(),
        operation: f.operation.clone(),
    };
    socket
        .send(Message::Text(
            json!({"type":"operation_submit","request":request})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    assert_eq!(next(&mut socket).await["type"], "operation_conflict");
    assert_eq!(
        f.service
            .open_ink_document(other.document_id)
            .unwrap()
            .unwrap()
            .head_seq,
        0
    );
    socket.close(None).await.unwrap();
    f.cleanup().await;
}

#[tokio::test]
async fn desktop_restart_preserves_resume_authentication_but_takeover_revokes_it() {
    let mut f = Fixture::new("resume").await;
    let lease = f.pair().await;
    let mut first = f.socket("same-client").await;
    assert_eq!(next(&mut first).await["type"], "session_context");
    f.service.shutdown_ink_lan(false).await.unwrap();
    drop(first);
    f.service = DesktopService::open_with_credential_store(
        &f.root,
        Arc::new(MemoryCredentialResolver::default()),
    )
    .unwrap();
    f.service.start_ink_lan(Some(f.port)).await.unwrap();
    let mut resumed = f.socket("same-client").await;
    let context = next(&mut resumed).await;
    assert_eq!(context["type"], "session_context");
    assert_eq!(context["lease"]["writer_epoch"], lease["writer_epoch"]);
    let claimed = f
        .service
        .reclaim_ink_writer(
            &f.document.document_id,
            lease["writer_epoch"].as_u64().unwrap(),
            0,
            "take-back",
        )
        .unwrap();
    assert!(claimed.writer_epoch > lease["writer_epoch"].as_u64().unwrap());
    assert_eq!(next(&mut resumed).await["code"], "writer_revoked");
    drop(resumed);
    let mut denied = f.socket("same-client").await;
    assert_eq!(next(&mut denied).await["code"], "writer_revoked");
    drop(denied);
    f.cleanup().await;
}

#[tokio::test]
async fn expiry_predecessor_and_conflicting_replay_never_change_committed_history() {
    let f = Fixture::new("validation").await;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let mut database = SqliteArtifactStore::open(&f.root.join("mathscape.sqlite3")).unwrap();
    database
        .issue_ink_pairing(
            &InkPairingOffer {
                token_hash: "a".repeat(64),
                document_id: f.document.document_id.clone(),
                expected_head: 0,
                expected_epoch: 1,
                session_id: "expired-session".into(),
                writer_id: "expired-peer".into(),
                expires_at: now - 1,
                allow_transfer: false,
                claim_reason: "tablet_pairing".into(),
            },
            now - 120,
        )
        .unwrap();
    assert!(
        database
            .claim_ink_pairing(&"a".repeat(64), &"b".repeat(64), &json!({}), now)
            .unwrap_err()
            .to_string()
            .contains("pairing_expired")
    );
    let lease = f.pair().await;
    let mut socket = f.socket("validation-client").await;
    next(&mut socket).await;
    let request = InkLanOperation {
        protocol_version: INK_LAN_PROTOCOL_VERSION.into(),
        request_id: "valid-1".into(),
        document_id: f.document.document_id.clone(),
        session_id: lease["session_id"].as_str().unwrap().into(),
        writer_epoch: lease["writer_epoch"].as_u64().unwrap(),
        operation_id: f.operation.command_id().into(),
        client_seq: 1,
        previous_operation_id: None,
        metadata: f.document.metadata(),
        operation: f.operation.clone(),
    };
    let mut missing = request.clone();
    missing.previous_operation_id = Some("unknown".into());
    socket
        .send(Message::Text(
            json!({"type":"operation_submit","request":missing})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    assert_eq!(next(&mut socket).await["code"], "sequence_conflict");
    assert_eq!(
        f.service
            .open_ink_document(f.document.document_id.clone())
            .unwrap()
            .unwrap()
            .head_seq,
        0
    );
    socket
        .send(Message::Text(
            json!({"type":"operation_submit","request":request})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    assert_eq!(next(&mut socket).await["type"], "operation_ack");
    let mut altered = request;
    if let InkLabOperation::Stroke { stroke, .. } = &mut altered.operation {
        stroke.points[0].x += 1.0;
    }
    socket
        .send(Message::Text(
            json!({"type":"operation_submit","request":altered})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    assert_eq!(next(&mut socket).await["code"], "idempotency_conflict");
    let stored = f
        .service
        .open_ink_document(f.document.document_id.clone())
        .unwrap()
        .unwrap();
    assert_eq!(stored.document.operations[0], f.operation);
    let mirror = f
        .service
        .ink_lan_mirror(&f.document.document_id, 0)
        .unwrap();
    assert_eq!(mirror.delta.operations.len(), 1);
    assert_eq!(mirror.delta.server_head, 1);
    socket.close(None).await.unwrap();
    drop(database);
    f.cleanup().await;
}

#[tokio::test]
async fn explicit_stop_fences_old_authentication_and_recovery_import_is_an_independent_draft() {
    let f = Fixture::new("recovery").await;
    f.pair().await;
    let digest = format!("{:x}", Sha256::digest("2".repeat(64).as_bytes()));
    f.service.shutdown_ink_lan(true).await.unwrap();
    let database = SqliteArtifactStore::open(&f.root.join("mathscape.sqlite3")).unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    assert!(database.ink_remote_context(&digest, now).is_err());
    let mut recovery = f.document.clone();
    recovery.operations.push(f.operation.clone());
    let request = "a".repeat(32);
    let first = f
        .service
        .import_ink_recovery(recovery.clone(), &request)
        .unwrap();
    let retry = f.service.import_ink_recovery(recovery, &request).unwrap();
    assert_eq!(first.session_id, retry.session_id);
    assert_ne!(first.document_id, f.document.document_id);
    assert_eq!(
        f.service
            .open_ink_document(first.document_id)
            .unwrap()
            .unwrap()
            .head_seq,
        1
    );
    assert_eq!(
        f.service
            .open_ink_document(f.document.document_id.clone())
            .unwrap()
            .unwrap()
            .head_seq,
        0
    );
    drop(database);
    f.cleanup().await;
}

#[tokio::test]
async fn n3_addresses_are_labelled_lan_first_with_loopback_last() {
    let f = Fixture::new("address-kinds").await;
    let status = f.service.ink_lan_status().await.unwrap();
    assert_eq!(status.urls.len(), status.url_kinds.len());
    assert!(status.url_kinds.is_sorted());
    assert_eq!(
        status.url_kinds.last(),
        Some(&mathscape_desktop::AddressKind::Loopback)
    );
    assert!(status.urls.last().unwrap().contains("//localhost:"));
    let pairing = f
        .service
        .create_ink_pairing(f.document.document_id.clone(), 0)
        .await
        .unwrap();
    assert_eq!(pairing.url_kinds, status.url_kinds);
    let setup = f.service.start_ink_setup().await.unwrap();
    assert_eq!(setup.urls.len(), setup.url_kinds.len());
    assert_eq!(setup.url_kinds, status.url_kinds);
    let json = serde_json::to_value(&status).unwrap();
    assert_eq!(
        json["url_kinds"].as_array().unwrap().last().unwrap(),
        "loopback"
    );
    f.cleanup().await;
}

#[tokio::test]
async fn setup_guide_only_exposes_the_public_ca_and_reports_trust_progress() {
    let f = Fixture::new("setup").await;
    let setup = f.service.start_ink_setup().await.unwrap();
    let url = setup
        .urls
        .iter()
        .find(|url| url.contains("127.0.0.1"))
        .unwrap();
    let http_base = url.split("/setup/").next().unwrap().to_owned();
    let token = url
        .split("#setup=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_owned();
    let plain = reqwest::Client::builder().no_proxy().build().unwrap();
    assert_eq!(
        plain
            .get(format!("{http_base}/api/setup/open?t={}", "0".repeat(64)))
            .send()
            .await
            .unwrap()
            .status(),
        410
    );
    let rebound = http_base.clone();
    assert_eq!(
        plain
            .get(format!("{rebound}/api/setup/open?t={token}"))
            .header("Host", "evil.example")
            .send()
            .await
            .unwrap()
            .status(),
        403,
        "DNS-rebound hosts must not reach the setup helper"
    );
    let opened: Value = plain
        .get(format!("{http_base}/api/setup/open?t={token}"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(opened["https_port"], f.port);
    let der = plain
        .get(format!("{http_base}/setup/ca.crt?t={token}"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let pem = fs::read(f.root.join("ink-lan/trust/ca.crt")).unwrap();
    assert_eq!(
        der.as_ref(),
        CertificateDer::from_pem_slice(&pem).unwrap().as_ref()
    );
    assert!(!String::from_utf8_lossy(&der).contains("PRIVATE KEY"));
    assert!(
        plain
            .get(format!("{http_base}/pad/"))
            .send()
            .await
            .unwrap()
            .status()
            .is_client_error(),
        "the HTTP helper must not serve the writing pad"
    );
    assert_eq!(
        plain
            .post(format!("{http_base}/api/pair"))
            .json(&json!({}))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    let status = f.service.ink_setup_status();
    assert!(status.opened && status.certificate_downloaded && !status.https_trusted);
    let setup_origin = http_base.clone();
    assert_eq!(
        f.client
            .get(format!("{}/api/setup/probe?t={token}", f.base))
            .header("Origin", "http://evil.example")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    let probe = f
        .client
        .get(format!("{}/api/setup/probe?t={token}", f.base))
        .header("Origin", &setup_origin)
        .send()
        .await
        .unwrap();
    assert_eq!(probe.status(), 200);
    assert_eq!(
        probe.headers()["access-control-allow-origin"],
        setup_origin.as_str()
    );
    assert!(f.service.ink_setup_status().https_trusted);
    let check = json!({"token":token,"check":{"secure_context":true,"indexed_db":true,"service_worker":true,"user_agent":"fixture"}});
    assert_eq!(
        f.client
            .post(format!("{}/api/setup/check", f.base))
            .json(&check)
            .send()
            .await
            .unwrap()
            .status(),
        403,
        "the check report must come from the HTTPS setup page"
    );
    f.client
        .post(format!("{}/api/setup/check", f.base))
        .header("Origin", &f.base)
        .json(&check)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert!(f.service.ink_setup_status().complete);
    f.service.cancel_ink_setup().await;
    assert!(!f.service.ink_setup_status().active);
    assert!(
        plain
            .get(format!("{http_base}/setup/ca.crt?t={token}"))
            .send()
            .await
            .is_err(),
        "ending setup closes the HTTP helper"
    );
    assert_eq!(
        f.client
            .get(format!("{}/api/setup/probe?t={token}", f.base))
            .header("Origin", &setup_origin)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    f.cleanup().await;
}

#[tokio::test]
async fn transfer_offer_keeps_the_tablet_writing_until_a_new_device_claims_it() {
    let f = Fixture::new("transfer").await;
    let lease = f.pair().await;
    let mut old = f.socket("old-tablet").await;
    assert_eq!(next(&mut old).await["type"], "session_context");
    let document = f.document.document_id.clone();
    let Err(refused) = f.service.create_ink_pairing(document.clone(), 0).await else {
        panic!("pairing without a declared transfer must be refused");
    };
    assert!(refused.contains("takeover_required"), "{refused}");
    let offer = f
        .service
        .create_ink_pairing_with(document.clone(), 0, true)
        .await
        .unwrap();
    let view = f.service.ink_lan_mirror(&document, 0).unwrap().delta.writer;
    assert!(view.remote && view.pairing_pending);
    // The holder keeps syncing after the offer is issued; its ops move with the lease.
    let request = InkLanOperation {
        protocol_version: INK_LAN_PROTOCOL_VERSION.into(),
        request_id: "before-transfer".into(),
        document_id: document.clone(),
        session_id: lease["session_id"].as_str().unwrap().into(),
        writer_epoch: lease["writer_epoch"].as_u64().unwrap(),
        operation_id: f.operation.command_id().into(),
        client_seq: 1,
        previous_operation_id: None,
        metadata: f.document.metadata(),
        operation: f.operation.clone(),
    };
    old.send(Message::Text(
        json!({"type":"operation_submit","request":request})
            .to_string()
            .into(),
    ))
    .await
    .unwrap();
    assert_eq!(next(&mut old).await["type"], "operation_ack");
    let claimed = f.claim(&offer.urls[0], &"4".repeat(64)).await;
    assert_eq!(claimed.status(), 200);
    let new_lease = claimed.json::<Value>().await.unwrap()["lease"].clone();
    assert!(new_lease["writer_epoch"].as_u64() > lease["writer_epoch"].as_u64());
    let closed = next(&mut old).await;
    assert_eq!(closed["type"], "session_closed");
    assert_eq!(closed["code"], "writer_revoked");
    let mut fresh = f.socket_as("new-tablet", &"4".repeat(64)).await;
    let context = next(&mut fresh).await;
    assert_eq!(context["type"], "session_context");
    assert_eq!(context["head_seq"], 1);
    let mut stale = f.socket("old-tablet").await;
    assert_eq!(next(&mut stale).await["code"], "writer_revoked");
    // A transfer offer dies when the desktop reclaims first.
    let again = f
        .service
        .create_ink_pairing_with(document.clone(), 0, true)
        .await
        .unwrap();
    let view = f.service.ink_lan_mirror(&document, 0).unwrap().delta.writer;
    f.service
        .reclaim_ink_writer(&document, view.writer_epoch, view.head_seq, "reclaim-first")
        .unwrap();
    assert_eq!(f.claim(&again.urls[0], &"6".repeat(64)).await.status(), 409);
    drop((old, fresh, stale));
    f.cleanup().await;
}

#[tokio::test]
async fn setup_handoff_needs_the_fragment_grant_and_then_pairs_or_resumes() {
    let f = Fixture::new("handoff").await;
    let document = f.document.document_id.clone();
    let setup = f
        .service
        .start_ink_setup_for(Some(document.clone()))
        .await
        .unwrap();
    let url = setup
        .urls
        .iter()
        .find(|url| url.contains("127.0.0.1"))
        .unwrap();
    let fragment = url.split('#').nth(1).unwrap();
    let token = fragment
        .split("setup=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_owned();
    let grant = fragment.split("grant=").nth(1).unwrap().to_owned();
    assert_eq!(f.service.ink_setup_status().handoff, "idle");
    let body = json!({"token":token,"grant":grant,"credentials":[]});
    assert_eq!(
        f.handoff(&body).await.status(),
        403,
        "check must finish first"
    );
    f.complete_setup(&token).await;
    let without_origin = f
        .client
        .post(format!("{}/api/setup/handoff", f.base))
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(without_origin.status(), 403);
    let sniffed = json!({"token":token,"grant":token,"credentials":[]});
    assert_eq!(
        f.handoff(&sniffed).await.status(),
        403,
        "the HTTP setup token alone cannot obtain writing access"
    );
    let waiting: Value = f.handoff(&body).await.json().await.unwrap();
    assert_eq!(waiting["state"], "waiting");
    assert_eq!(waiting["reason"], "desktop");
    assert_eq!(f.service.ink_setup_status().handoff, "requested");
    let ready = f
        .service
        .prepare_ink_setup_handoff(Some(0), false)
        .await
        .unwrap();
    assert_eq!(ready.handoff, "ready");
    assert!(
        f.service
            .ink_lan_mirror(&document, 0)
            .unwrap()
            .delta
            .writer
            .pairing_pending,
        "the desktop becomes a read-only mirror only after the tablet asked"
    );
    let pair: Value = f.handoff(&body).await.json().await.unwrap();
    assert_eq!(pair["state"], "pair");
    let claimed = f
        .claim(pair["pairing_token"].as_str().unwrap(), &"5".repeat(64))
        .await;
    assert_eq!(claimed.status(), 200);
    assert_eq!(f.service.ink_setup_status().handoff, "claimed");
    f.service.cancel_ink_setup().await;

    // A second setup on the holder resumes; another device must be confirmed.
    let setup = f
        .service
        .start_ink_setup_for(Some(document.clone()))
        .await
        .unwrap();
    let url = setup
        .urls
        .iter()
        .find(|url| url.contains("127.0.0.1"))
        .unwrap();
    let fragment = url.split('#').nth(1).unwrap();
    let token = fragment
        .split("setup=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_owned();
    let grant = fragment.split("grant=").nth(1).unwrap().to_owned();
    f.complete_setup(&token).await;
    let other = json!({"token":token,"grant":grant,"credentials":["7".repeat(64)]});
    assert_eq!(
        f.handoff(&other).await.json::<Value>().await.unwrap()["state"],
        "waiting"
    );
    let pending = f
        .service
        .prepare_ink_setup_handoff(None, false)
        .await
        .unwrap();
    assert!(pending.transfer_confirmation);
    assert_eq!(pending.handoff, "requested");
    assert_eq!(
        f.handoff(&other).await.json::<Value>().await.unwrap()["reason"],
        "confirm"
    );
    let holder = json!({"token":token,"grant":grant,"credentials":["5".repeat(64)]});
    let resume: Value = f.handoff(&holder).await.json().await.unwrap();
    assert_eq!(resume["state"], "resume");
    assert_eq!(resume["document_id"], document.as_str());
    assert_eq!(f.service.ink_setup_status().handoff, "resumed");
    let mut socket = f.socket_as("holder", &"5".repeat(64)).await;
    assert_eq!(next(&mut socket).await["type"], "session_context");
    drop(socket);
    f.cleanup().await;
}

#[tokio::test]
async fn ending_setup_before_the_tablet_claims_returns_writing_to_the_desktop() {
    let f = Fixture::new("handoff-cancel").await;
    let document = f.document.document_id.clone();
    let setup = f
        .service
        .start_ink_setup_for(Some(document.clone()))
        .await
        .unwrap();
    let url = setup
        .urls
        .iter()
        .find(|url| url.contains("127.0.0.1"))
        .unwrap();
    let fragment = url.split('#').nth(1).unwrap();
    let token = fragment
        .split("setup=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_owned();
    let grant = fragment.split("grant=").nth(1).unwrap().to_owned();
    f.complete_setup(&token).await;
    let body = json!({"token":token,"grant":grant,"credentials":[]});
    assert_eq!(
        f.handoff(&body).await.json::<Value>().await.unwrap()["state"],
        "waiting"
    );
    assert_eq!(
        f.service
            .prepare_ink_setup_handoff(Some(0), false)
            .await
            .unwrap()
            .handoff,
        "ready"
    );
    let pairing = f.handoff(&body).await.json::<Value>().await.unwrap()["pairing_token"].clone();
    f.service.cancel_ink_setup().await;
    assert!(
        !f.service
            .ink_lan_mirror(&document, 0)
            .unwrap()
            .delta
            .writer
            .pairing_pending
    );
    assert_eq!(
        f.claim(pairing.as_str().unwrap(), &"8".repeat(64))
            .await
            .status(),
        409
    );
    f.cleanup().await;
}

async fn send_json(socket: &mut Socket, value: Value) {
    socket
        .send(Message::Text(value.to_string().into()))
        .await
        .unwrap();
}

fn lifecycle(document: &str, request: &str, expected: u64) -> InkLifecycleRequest {
    InkLifecycleRequest {
        request_id: request.into(),
        document_id: document.into(),
        expected_lifecycle_revision: expected,
    }
}

#[tokio::test]
async fn trashing_closes_the_tablet_with_an_old_pad_compatible_code_and_restore_needs_repairing() {
    let f = Fixture::new("trash").await;
    let document = f.document.document_id.clone();
    let lease = f.pair().await;
    let mut socket = f.socket("client-trash").await;
    let context = next(&mut socket).await;
    assert_eq!(context["type"], "session_context");
    assert_eq!(context["note"]["lifecycle"], "active");
    assert_eq!(context["note"]["title_revision"], 0);
    let impact = f.service.ink_trash_impact(document.clone()).unwrap();
    assert!(impact.connected);
    assert!(impact.impact.remote_session);
    assert_eq!(impact.impact.device_credentials, 1);

    let receipt = f
        .service
        .trash_ink_note(lifecycle(&document, "trash-1", 0))
        .await
        .unwrap();
    assert_eq!(receipt.revoked_devices, 1);
    let closed = next(&mut socket).await;
    // Old pads fence on `writer_revoked`; new pads also read the reason.
    assert_eq!(closed["type"], "session_closed");
    assert_eq!(closed["code"], "writer_revoked");
    assert_eq!(closed["reason"], "document_trashed");
    let close = tokio::time::timeout(Duration::from_secs(2), socket.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(matches!(close, Message::Close(_)));
    socket.flush().await.unwrap();

    // Reconnecting (old or new pad) gets the same fencing code.
    let mut again = f.socket("client-trash").await;
    let refused = next(&mut again).await;
    assert_eq!(refused["type"], "operation_conflict");
    assert_eq!(refused["code"], "writer_revoked");
    assert_eq!(refused["reason"], "document_trashed");
    let Err(error) = f.service.create_ink_pairing(document.clone(), 0).await else {
        panic!("pairing a trashed document must fail");
    };
    assert!(error.contains("document_trashed"), "{error}");
    assert!(
        f.service
            .start_ink_setup_for(Some(document.clone()))
            .await
            .is_err()
    );
    // Snapshots and reading stay available while trashed.
    assert!(f.service.list_ink_snapshots(document.clone()).is_ok());
    assert!(
        f.service
            .open_ink_document(document.clone())
            .unwrap()
            .is_some()
    );
    let structured = f
        .service
        .start_ink_session(mathscape_desktop::StartInkSessionRequest {
            document_id: document.clone(),
            session_id: "native-session".into(),
            writer_id: "desktop-local".into(),
            device: json!({}),
        })
        .unwrap_err();
    assert_eq!(structured.code, "document_trashed");

    let restored = f
        .service
        .restore_ink_note(lifecycle(&document, "restore-1", 1))
        .unwrap();
    assert!(restored.requires_repairing);
    // The revoked credential stays dead after restore.
    let mut stale = f.socket("client-trash").await;
    let refused = next(&mut stale).await;
    assert_eq!(refused["code"], "writer_revoked");
    assert!(refused.get("reason").is_none());
    // The old desktop session cannot be resurrected either (D13).
    let resumed = f
        .service
        .start_ink_session(mathscape_desktop::StartInkSessionRequest {
            document_id: document.clone(),
            session_id: "native-session".into(),
            writer_id: "desktop-local".into(),
            device: json!({}),
        })
        .unwrap_err();
    assert_eq!(resumed.code, "writer_epoch_conflict");
    assert!(lease["writer_epoch"].as_u64().unwrap() >= 1);
    // A fresh pairing works again.
    let view = f.service.ink_lan_mirror(&document, 0).unwrap();
    let pairing = f
        .service
        .create_ink_pairing(document.clone(), view.delta.head_seq)
        .await
        .unwrap();
    assert_eq!(
        f.claim(&pairing.urls[0], &"3".repeat(64)).await.status(),
        200
    );
    let mut fresh = f.socket_as("client-new", &"3".repeat(64)).await;
    assert_eq!(next(&mut fresh).await["type"], "session_context");
    f.cleanup().await;
}

/// Slice 1b: the frames are additive on `mathscape-ink-lan-2`. In the mother
/// workspace there is no dialogue to receive a submission, so it is refused
/// with a code the pad shows while keeping its draft; nothing is written.
#[tokio::test]
async fn pi_turn_frames_are_advertised_and_refused_without_a_sandbox_dialogue() {
    let f = Fixture::new("pi-turn").await;
    f.pair().await;
    let mut socket = f.socket("client-pi").await;
    let context = next(&mut socket).await;
    assert_eq!(context["type"], "session_context");
    assert_eq!(context["protocol_version"], "mathscape-ink-lan-2");
    assert_eq!(context["capabilities"]["pi_turn"], true);
    assert_eq!(context["pi_target_available"], false);

    send_json(
        &mut socket,
        json!({"type":"submit_pi_turn","request_id":"pi-1","captured_head_seq":0,"posture":"audit_gaps","thread_mode":"continue","clips":[{"page_id":"page-1","stroke_ids":["s1"]}],"note":""}),
    )
    .await;
    let refused = next(&mut socket).await;
    assert_eq!(refused["type"], "pi_turn_rejected");
    assert_eq!(refused["request_id"], "pi-1");
    assert_eq!(refused["code"], "pi_no_target");

    // A pad cannot name another manuscript or send pixels: unknown fields are invalid.
    send_json(
        &mut socket,
        json!({"type":"submit_pi_turn","request_id":"pi-2","document_id":"other","captured_head_seq":0,"posture":"audit_gaps","thread_mode":"continue","clips":[]}),
    )
    .await;
    assert_eq!(next(&mut socket).await["code"], "invalid_message");

    send_json(
        &mut socket,
        json!({"type":"pi_turn_status","request_id":"pi-1"}),
    )
    .await;
    let status = next(&mut socket).await;
    assert_eq!(status["type"], "pi_turn_status");
    assert_eq!(status["state"], "unknown");

    // The ordinary channel still works on the same socket.
    send_json(&mut socket, json!({"type":"ping"})).await;
    assert_eq!(next(&mut socket).await["type"], "pong");
}

#[tokio::test]
async fn tablet_and_desktop_renames_use_revisions_and_reach_each_other() {
    let f = Fixture::new("rename").await;
    let document = f.document.document_id.clone();
    let setup = f
        .service
        .start_ink_setup_for(Some(document.clone()))
        .await
        .unwrap();
    f.pair().await;
    let mut socket = f.socket("client-rename").await;
    assert_eq!(next(&mut socket).await["type"], "session_context");

    send_json(
        &mut socket,
        json!({"type":"rename_request","request_id":"pad-rename-1","title":"  平板命名  ","expected_title_revision":0}),
    )
    .await;
    let receipt = next(&mut socket).await;
    assert_eq!(receipt["type"], "rename_receipt");
    assert_eq!(receipt["note"]["title"], "平板命名");
    assert_eq!(receipt["note"]["title_revision"], 1);
    // The tablet also receives the broadcast of its own rename.
    let pushed = next(&mut socket).await;
    assert_eq!(pushed["type"], "note_metadata", "{pushed}");
    let mirror = f.service.ink_lan_mirror(&document, 0).unwrap();
    assert_eq!(mirror.delta.note.title, "平板命名");

    // Desktop rename reaches the tablet.
    let desktop = f
        .service
        .rename_ink_note(InkRenameRequest {
            request_id: "desk-rename-1".into(),
            document_id: document.clone(),
            title: "电脑命名".into(),
            expected_title_revision: 1,
        })
        .unwrap();
    assert_eq!(desktop.note.title_revision, 2);
    let pushed = next(&mut socket).await;
    assert_eq!(pushed["type"], "note_metadata");
    assert_eq!(pushed["note"]["title"], "电脑命名", "{pushed}");

    // A stale tablet rename reports the current title instead of overwriting.
    send_json(
        &mut socket,
        json!({"type":"rename_request","request_id":"pad-rename-2","title":"离线命名","expected_title_revision":1}),
    )
    .await;
    let conflict = next(&mut socket).await;
    assert_eq!(conflict["type"], "operation_conflict");
    assert_eq!(conflict["code"], "title_conflict");
    assert_eq!(conflict["request_id"], "pad-rename-2");
    assert_eq!(conflict["current_title"], "电脑命名");
    assert_eq!(conflict["current_title_revision"], 2);
    send_json(
        &mut socket,
        json!({"type":"rename_request","request_id":"pad-rename-3","title":"x".repeat(101),"expected_title_revision":2}),
    )
    .await;
    assert_eq!(next(&mut socket).await["code"], "title_invalid");
    // Replay of an accepted rename is idempotent.
    send_json(
        &mut socket,
        json!({"type":"rename_request","request_id":"pad-rename-1","title":"  平板命名  ","expected_title_revision":0}),
    )
    .await;
    let replay = next(&mut socket).await;
    assert_eq!(replay["type"], "rename_receipt");
    assert_eq!(replay["replayed"], true);

    // The setup hand-off page follows the rename.
    let url = setup
        .urls
        .iter()
        .find(|url| url.contains("127.0.0.1"))
        .unwrap();
    let fragment = url.split('#').nth(1).unwrap();
    let token = fragment
        .split("setup=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_owned();
    let grant = fragment.split("grant=").nth(1).unwrap().to_owned();
    f.complete_setup(&token).await;
    let body = json!({"token":token,"grant":grant,"credentials":["2".repeat(64)]});
    let handoff = f.handoff(&body).await.json::<Value>().await.unwrap();
    assert_eq!(handoff["title"], "电脑命名");

    // Trashing the bound document ends the setup.
    f.service
        .trash_ink_note(lifecycle(&document, "trash-rename", 0))
        .await
        .unwrap();
    assert!(!f.service.ink_setup_status().active);
    let rename_trashed = f
        .service
        .rename_ink_note(InkRenameRequest {
            request_id: "desk-rename-2".into(),
            document_id: document.clone(),
            title: "回收站里".into(),
            expected_title_revision: 2,
        })
        .unwrap_err();
    assert_eq!(rename_trashed.code, "document_trashed");
    f.cleanup().await;
}

#[tokio::test]
async fn n3a_push_to_an_offline_tablet_falls_back_without_issuing_a_token() {
    let f = Fixture::new("push-offline").await;
    let result = f
        .service
        .push_ink_to_tablet(&f.document.document_id, false)
        .await
        .unwrap();
    assert!(!result.pushed);
    assert_eq!(result.online, 0);
    assert!(result.message.contains("未连接"), "{}", result.message);
    f.cleanup().await;
}

#[tokio::test]
async fn n3a_push_to_a_connected_tablet_sends_switch_offer_and_audits_desktop_push() {
    let f = Fixture::new("push-online").await;
    let credential = "c".repeat(64);
    let pairing = f
        .service
        .create_ink_pairing(f.document.document_id.clone(), 0)
        .await
        .unwrap();
    let claim = f.claim(&pairing.urls[0], &credential).await;
    assert_eq!(claim.status(), 200);

    let mut socket = f.socket_as("tablet-push", &credential).await;
    // Authenticated hello yields session_context before any control frame.
    let hello = next(&mut socket).await;
    assert_eq!(hello["type"], "session_context");

    // Create a second note as the push target.
    let mut target_doc = f.document.clone();
    target_doc.document_id = "doc-push-target".into();
    target_doc.title = "推送目标".into();
    f.service
        .create_ink_document(CreateInkDocumentRequest {
            document: target_doc.clone(),
            session_id: "native-session-2".into(),
            writer_id: "desktop-local".into(),
            device: json!({"source": "desktop"}),
            request_id: Some("push-target".into()),
            title_mode: None,
        })
        .unwrap();

    let result = f
        .service
        .push_ink_to_tablet(&target_doc.document_id, false)
        .await
        .unwrap();
    assert!(result.pushed, "{result:?}");
    assert_eq!(result.online, 1);

    let offer = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let value = next(&mut socket).await;
            if value["type"] == "switch_offer" {
                break value;
            }
        }
    })
    .await
    .expect("timed out waiting for switch_offer");
    assert_eq!(offer["document_id"], target_doc.document_id);
    assert_eq!(offer["title"], "推送目标");
    let token = offer["pairing_token"].as_str().unwrap();
    assert_eq!(token.len(), 64);

    // Claim with the one-time token; reason on the offer path is desktop_push.
    let claimed = f
        .client
        .post(format!("{}/api/pair", f.base))
        .header("Origin", &f.base)
        .json(&json!({
            "pairing_token": token,
            "resume_secret": "d".repeat(64),
            "device": {"model": "pushed"}
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        claimed.status(),
        200,
        "{}",
        claimed.text().await.unwrap_or_default()
    );

    // Replay of the same token must fail.
    let replay = f
        .client
        .post(format!("{}/api/pair", f.base))
        .header("Origin", &f.base)
        .json(&json!({
            "pairing_token": token,
            "resume_secret": "e".repeat(64),
            "device": {"model": "replay"}
        }))
        .send()
        .await
        .unwrap();
    assert_ne!(replay.status(), 200);

    let _ = socket.close(None).await;
    f.cleanup().await;
}

#[tokio::test]
async fn n3a_preferred_host_persists_and_reorders_pairing_urls() {
    let f = Fixture::new("prefer-host").await;
    let saved = f
        .service
        .set_ink_lan_preferred_host(Some("127.0.0.1".into()))
        .unwrap();
    assert_eq!(saved.preferred_host.as_deref(), Some("127.0.0.1"));
    let status = f.service.ink_lan_status().await.unwrap();
    assert_eq!(status.preferred_host.as_deref(), Some("127.0.0.1"));
    let pairing = f
        .service
        .create_ink_pairing(f.document.document_id.clone(), 0)
        .await
        .unwrap();
    assert!(
        pairing.urls[0].contains("127.0.0.1"),
        "preferred host should lead pairing urls: {:?}",
        pairing.urls
    );
    f.service.set_ink_lan_preferred_host(None).unwrap();
    let status = f.service.ink_lan_status().await.unwrap();
    assert!(status.preferred_host.is_none());
    f.cleanup().await;
}

#[tokio::test]
async fn standby_channel_keeps_reclaimed_tablet_push_ready_and_read_only() {
    let f = Fixture::new("standby-push").await;
    let credential = "a".repeat(64);
    let pairing = f
        .service
        .create_ink_pairing(f.document.document_id.clone(), 0)
        .await
        .unwrap();
    let pair_resp = f.claim(&pairing.urls[0], &credential).await;
    assert_eq!(pair_resp.status(), 200);
    let pair_body = pair_resp.json::<Value>().await.unwrap();
    let pair_standby = pair_body["standby_token"].as_str().unwrap().to_owned();
    assert_eq!(pair_standby.len(), 64);

    let mut active_socket = f.socket_as("tablet-standby", &credential).await;
    let ctx = next(&mut active_socket).await;
    assert_eq!(ctx["type"], "session_context");
    assert_eq!(ctx["standby_token"].as_str(), Some(pair_standby.as_str()));
    let epoch = ctx["lease"]["writer_epoch"].as_u64().unwrap();

    // Desktop reclaims doc A; active socket is revoked and normal hello fails.
    f.service
        .reclaim_ink_writer(&f.document.document_id, epoch, 0, "reclaim-standby-1")
        .unwrap();
    let closed = next(&mut active_socket).await;
    assert_eq!(closed["type"], "session_closed");
    assert_eq!(closed["code"], "writer_revoked");
    let _ = active_socket.close(None).await;

    let mut rejected_hello = f.socket_as("tablet-standby", &credential).await;
    let err = next(&mut rejected_hello).await;
    assert_eq!(err["type"], "operation_conflict");
    assert_eq!(err["code"], "writer_revoked");
    let _ = rejected_hello.close(None).await;

    // Tablet enters read-only standby using ONLY the legacy revoked credential (zero-rescan upgrade).
    let mut standby = f
        .standby_socket_on(f.port, "tablet-standby", None, Some(&credential))
        .await;
    let ready = next(&mut standby).await;
    assert_eq!(ready["type"], "standby_ready");
    assert_eq!(ready["standby_token"].as_str(), Some(pair_standby.as_str()));

    // Desktop sees 1 online tablet globally, while doc A's active-writer mirror stays disconnected.
    let status = f.service.ink_lan_status().await.unwrap();
    assert_eq!(status.online_tablets, 1);
    let mirror = f
        .service
        .ink_lan_mirror(&f.document.document_id, 0)
        .unwrap();
    assert!(!mirror.connected);

    // Standby channel strictly rejects write operations.
    send_json(
        &mut standby,
        json!({
            "type": "rename_request",
            "request_id": "standby-bad-rename",
            "title": "不应写入",
            "expected_title_revision": 0,
        }),
    )
    .await;
    let denied = next(&mut standby).await;
    assert_eq!(denied["type"], "operation_conflict");
    assert_eq!(denied["code"], "standby_read_only");

    // Create doc B and push it to the standby tablet without rescanning QR.
    let mut doc_b = f.document.clone();
    doc_b.document_id = "doc-standby-target".into();
    doc_b.title = "待命推送目标".into();
    f.service
        .create_ink_document(CreateInkDocumentRequest {
            document: doc_b.clone(),
            session_id: "standby-native-b".into(),
            writer_id: "desktop-local".into(),
            device: json!({"source": "desktop"}),
            request_id: Some("standby-target-b".into()),
            title_mode: None,
        })
        .unwrap();

    let push_b = f
        .service
        .push_ink_to_tablet(&doc_b.document_id, false)
        .await
        .unwrap();
    assert!(push_b.pushed, "{push_b:?}");
    assert_eq!(push_b.online, 1);
    let offer_b = next(&mut standby).await;
    assert_eq!(offer_b["type"], "switch_offer");
    assert_eq!(offer_b["document_id"], doc_b.document_id);
    assert_eq!(offer_b["pairing_token"].as_str().unwrap().len(), 64);

    // Desktop can also push doc A back to re-authorize the tablet on the same note.
    let push_a = f
        .service
        .push_ink_to_tablet(&f.document.document_id, false)
        .await
        .unwrap();
    assert!(push_a.pushed, "{push_a:?}");
    let offer_a = next(&mut standby).await;
    assert_eq!(offer_a["type"], "switch_offer");
    assert_eq!(offer_a["document_id"], f.document.document_id);

    let _ = standby.close(None).await;
    f.cleanup().await;
}

#[tokio::test]
async fn explicit_stop_revokes_standby_token_and_legacy_fallback_but_restart_preserves_them() {
    let f = Fixture::new("standby-stop").await;
    let credential = "b".repeat(64);
    let pairing = f
        .service
        .create_ink_pairing(f.document.document_id.clone(), 0)
        .await
        .unwrap();
    let pair_body = f
        .claim(&pairing.urls[0], &credential)
        .await
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let token_1 = pair_body["standby_token"].as_str().unwrap().to_owned();

    // Non-revoking restart preserves standby_token.
    f.service.shutdown_ink_lan(false).await.unwrap();
    let restarted = f.service.start_ink_lan(Some(0)).await.unwrap();
    let mut after_restart = f
        .standby_socket_on(restarted.port, "tablet-restart", Some(&token_1), None)
        .await;
    assert_eq!(next(&mut after_restart).await["type"], "standby_ready");

    // Explicit Stop revokes both active standby socket and future standby logins.
    f.service.shutdown_ink_lan(true).await.unwrap();
    let closed = next(&mut after_restart).await;
    assert_eq!(closed["type"], "session_closed");
    assert_eq!(closed["code"], "writer_revoked");
    let _ = after_restart.close(None).await;

    let resumed = f.service.start_ink_lan(Some(0)).await.unwrap();

    // Old standby_token is rejected.
    let mut old_token_sock = f
        .standby_socket_on(resumed.port, "tablet-old-tok", Some(&token_1), None)
        .await;
    let old_tok_err = next(&mut old_token_sock).await;
    assert_eq!(old_tok_err["type"], "operation_conflict");
    assert_eq!(old_tok_err["code"], "writer_revoked");
    let _ = old_token_sock.close(None).await;

    // Legacy credential fallback is ALSO rejected after explicit Stop.
    let mut legacy_sock = f
        .standby_socket_on(resumed.port, "tablet-legacy", None, Some(&credential))
        .await;
    let legacy_err = next(&mut legacy_sock).await;
    assert_eq!(legacy_err["type"], "operation_conflict");
    assert_eq!(legacy_err["code"], "writer_revoked");
    let _ = legacy_sock.close(None).await;

    assert_eq!(f.service.ink_lan_status().await.unwrap().online_tablets, 0);

    // Fresh QR pairing issues a rotated standby_token that works.
    let new_pair = f
        .service
        .create_ink_pairing(f.document.document_id.clone(), 0)
        .await
        .unwrap();
    let new_token = new_pair.urls[0].split("#pair=").nth(1).unwrap();
    let new_base = format!("https://127.0.0.1:{}", resumed.port);
    let new_body = f
        .client
        .post(format!("{new_base}/api/pair"))
        .header("Origin", &new_base)
        .json(&json!({
            "pairing_token": new_token,
            "resume_secret": "f".repeat(64),
            "device": {"model": "repaired"}
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let token_2 = new_body["standby_token"].as_str().unwrap().to_owned();
    assert_ne!(token_2, token_1);

    let mut fresh_standby = f
        .standby_socket_on(resumed.port, "tablet-fresh", Some(&token_2), None)
        .await;
    assert_eq!(next(&mut fresh_standby).await["type"], "standby_ready");
    assert_eq!(f.service.ink_lan_status().await.unwrap().online_tablets, 1);

    let _ = fresh_standby.close(None).await;
    f.cleanup().await;
}

#[tokio::test]
async fn paper_history_requires_capable_pad_before_sending_context() {
    let f = Fixture::new("paper-history").await;
    let lease = f.pair().await;
    let mut writer = f
        .connect_writer("client-paper", &"2".repeat(64), "?paper_clipboard=1")
        .await;
    let context = next(&mut writer).await;
    assert_eq!(context["capabilities"]["paper_clipboard"], true);
    let request = InkLanOperation {
        protocol_version: INK_LAN_PROTOCOL_VERSION.into(),
        request_id: "paper-request".into(),
        document_id: f.document.document_id.clone(),
        session_id: lease["session_id"].as_str().unwrap().into(),
        writer_epoch: lease["writer_epoch"].as_u64().unwrap(),
        operation_id: "paper".into(),
        client_seq: 1,
        previous_operation_id: None,
        metadata: f.document.metadata(),
        operation: InkLabOperation::Paper {
            seq: 1,
            command_id: "paper".into(),
            dark: true,
            adapt: true,
        },
    };
    send_json(
        &mut writer,
        json!({"type":"operation_submit","request":request}),
    )
    .await;
    assert_eq!(next(&mut writer).await["type"], "operation_ack");
    let mut old = f.socket("client-paper").await;
    assert_eq!(next(&mut old).await["code"], "protocol_mismatch");
    let mut resumed = f
        .connect_writer("client-paper", &"2".repeat(64), "?paper_clipboard=1")
        .await;
    let restored = next(&mut resumed).await;
    assert_eq!(restored["head_seq"], 1);
    assert_eq!(restored["document"]["operations"][0]["dark"], true);
}
