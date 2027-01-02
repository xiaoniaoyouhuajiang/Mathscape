mod common;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use mathscape_domain::{
    ActorRef, ContentHash, DiscoveryAdmission, DiscoveryUnitKind, StableId, Timestamp,
    UnitCompleteness,
};
use mathscape_llm::{
    CapabilitySupport, CredentialRef, LLM_PROFILE_VERSION, LlmCapabilities, LlmProfile,
    WireProtocol,
};
use mathscape_store_sqlite::{
    AcceptedRegistrationPlanRecord, DiscoveryAttemptCheckpoint, DiscoveryCheckpointStatus,
    DiscoveryDiagnosticCheckpoint, DiscoveryFactCheckpointRecord, DiscoveryRunCheckpoint,
    DiscoveryUnitCheckpointRecord, DiscoveryValidationCheckpoint, PendingDiscoveryTask,
    SqliteArtifactStore, SqliteStoreError, StoredAcceptanceAuthority,
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::json;
use url::Url;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn test_directory(case: &str) -> PathBuf {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let sequence = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(".test-runs")
        .join(format!(
            "{case}-{timestamp}-{}-{sequence}",
            std::process::id()
        ));
    fs::create_dir_all(&path).unwrap();
    path
}

fn cleanup(path: &Path) {
    let parent = path.parent().unwrap().to_owned();
    fs::remove_dir_all(path).unwrap();
    let _ = fs::remove_dir(parent);
}

#[test]
fn ordinary_open_never_creates_or_upgrades_a_catalog() {
    let directory = test_directory("connect-only");
    let database = directory.join("catalog.sqlite3");
    assert!(SqliteArtifactStore::open(&database).is_err());
    assert!(!database.exists());
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch(include_str!("../../../migrations/0001_artifact_pool.sql"))
        .unwrap();
    assert!(matches!(
        SqliteArtifactStore::open(&database),
        Err(SqliteStoreError::UnsupportedSchemaVersion { actual: 1, .. })
    ));
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 1);
    drop(connection);
    drop(SqliteArtifactStore::prepare(&database).unwrap());
    assert_eq!(
        SqliteArtifactStore::open(&database)
            .unwrap()
            .artifact_count()
            .unwrap(),
        0
    );
    cleanup(&directory);
}

#[test]
fn ordinary_open_does_not_repair_a_historical_v6_draft() {
    let directory = test_directory("prepare-only-reconciliation");
    let database = directory.join("catalog.sqlite3");
    drop(SqliteArtifactStore::prepare(&database).unwrap());
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch("DROP INDEX discovery_acceptance_by_run;")
        .unwrap();
    drop(SqliteArtifactStore::open(&database).unwrap());
    let count: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name = 'discovery_acceptance_by_run'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
    drop(SqliteArtifactStore::prepare(&database).unwrap());
    let count: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name = 'discovery_acceptance_by_run'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
    drop(connection);
    cleanup(&directory);
}

#[test]
fn healthy_catalog_opens_concurrently_while_another_connection_holds_the_writer_lock() {
    let directory = test_directory("concurrent-read-open");
    let database = directory.join("catalog.sqlite3");
    drop(SqliteArtifactStore::prepare(&database).unwrap());
    let writer = Connection::open(&database).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE;").unwrap();
    // Model independent PDF range requests. They must not need the writer slot.
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let database = &database;
                scope.spawn(move || {
                    let store = SqliteArtifactStore::open(database).unwrap();
                    assert_eq!(store.artifact_count().unwrap(), 0);
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
    });
    writer.execute_batch("ROLLBACK;").unwrap();
    drop(writer);
    cleanup(&directory);
}

#[test]
fn creates_and_reopens_the_versioned_artifact_schema() {
    let directory = test_directory("migration");
    let database = directory.join("catalog.sqlite3");
    drop(SqliteArtifactStore::prepare(&database).unwrap());

    let connection = Connection::open(&database).unwrap();
    let version = connection
        .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
        .unwrap();
    assert_eq!(version, 41);
    assert_eq!(
        connection
            .query_row(
                "SELECT name FROM schema_migrations WHERE version = 27",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        "pending_questions_v1"
    );
    assert_eq!(
        connection
            .query_row(
                "SELECT name FROM schema_migrations WHERE version = 21",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        "canonical_markdown_v1"
    );
    assert_eq!(
        connection
            .query_row(
                "SELECT name FROM schema_migrations WHERE version = 13",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        "ink_p1"
    );
    assert_eq!(
        connection
            .query_row(
                "SELECT name FROM schema_migrations WHERE version = 14",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        "ink_snapshots_p2"
    );
    let migration = connection
        .query_row(
            "SELECT name FROM schema_migrations WHERE version = 1",
            [],
            |row| row.get::<_, String>(0),
        )
        .unwrap();
    assert_eq!(migration, "artifact_pool_v1");
    let llm_migration = connection
        .query_row(
            "SELECT name FROM schema_migrations WHERE version = 2",
            [],
            |row| row.get::<_, String>(0),
        )
        .unwrap();
    assert_eq!(llm_migration, "llm_profiles_v1");
    let settings_migration = connection
        .query_row(
            "SELECT name FROM schema_migrations WHERE version = 3",
            [],
            |row| row.get::<_, String>(0),
        )
        .unwrap();
    assert_eq!(settings_migration, "workspace_settings_v1");
    let discovery_migration = connection
        .query_row(
            "SELECT name FROM schema_migrations WHERE version = 4",
            [],
            |row| row.get::<_, String>(0),
        )
        .unwrap();
    assert_eq!(discovery_migration, "discovery_runs_v1");
    let source_map_migration = connection
        .query_row(
            "SELECT name FROM schema_migrations WHERE version = 5",
            [],
            |row| row.get::<_, String>(0),
        )
        .unwrap();
    assert_eq!(source_map_migration, "source_map_v1");
    let discovery_v2_migration = connection
        .query_row(
            "SELECT name FROM schema_migrations WHERE version = 6",
            [],
            |row| row.get::<_, String>(0),
        )
        .unwrap();
    assert_eq!(discovery_v2_migration, "discovery_runs_v2");
    let result_fingerprint_column = connection
        .prepare("PRAGMA table_info(discovery_runs)")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(1))
        .unwrap()
        .map(Result::unwrap)
        .any(|name| name == "result_fingerprint");
    assert!(result_fingerprint_column);
    assert_eq!(
        connection
            .query_row(
                "SELECT name FROM schema_migrations WHERE version = 8",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        "markdown_patches"
    );
    assert_eq!(
        connection
            .query_row(
                "SELECT name FROM schema_migrations WHERE version = 9",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        "discovery_patch_review"
    );
    assert_eq!(
        connection
            .query_row(
                "SELECT name FROM schema_migrations WHERE version = 10",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        "discovery_run_recovery"
    );
    for table in [
        "markdown_patch_sets",
        "markdown_patch_operations",
        "markdown_patch_decisions",
        "markdown_patch_applications",
    ] {
        assert_eq!(
            connection
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    [table],
                    |row| row.get::<_, i64>(0),
                )
                .unwrap(),
            1,
            "missing Markdown patch table {table}"
        );
    }
    drop(connection);
    drop(SqliteArtifactStore::prepare(&database).unwrap());
    cleanup(&directory);
}

/// SQLite only reports a malformed foreign key ("foreign key mismatch") when a
/// row is written, so check every declared parent key against the schema.
#[test]
fn every_foreign_key_targets_a_primary_or_unique_key() {
    let directory = test_directory("foreign-keys");
    let database = directory.join("catalog.sqlite3");
    drop(SqliteArtifactStore::prepare(&database).unwrap());
    let connection = Connection::open(&database).unwrap();

    let tables: Vec<String> = connection
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let key_sets = |table: &str| -> Vec<Vec<String>> {
        let mut primary: Vec<(i64, String)> = connection
            .prepare(&format!("PRAGMA table_info(\"{table}\")"))
            .unwrap()
            .query_map([], |row| {
                Ok((row.get::<_, i64>(5)?, row.get::<_, String>(1)?))
            })
            .unwrap()
            .map(Result::unwrap)
            .filter(|(position, _)| *position > 0)
            .collect();
        primary.sort();
        let mut sets = vec![primary.into_iter().map(|(_, name)| name).collect()];
        let unique: Vec<String> = connection
            .prepare(&format!("PRAGMA index_list(\"{table}\")"))
            .unwrap()
            .query_map([], |row| {
                Ok((row.get::<_, String>(1)?, row.get::<_, i64>(2)?))
            })
            .unwrap()
            .map(Result::unwrap)
            .filter(|(_, unique)| *unique == 1)
            .map(|(name, _)| name)
            .collect();
        for index in unique {
            sets.push(
                connection
                    .prepare(&format!("PRAGMA index_info(\"{index}\")"))
                    .unwrap()
                    .query_map([], |row| row.get::<_, String>(2))
                    .unwrap()
                    .map(Result::unwrap)
                    .collect(),
            );
        }
        sets
    };

    for table in &tables {
        let mut keys: Vec<(i64, String, Option<String>)> = connection
            .prepare(&format!("PRAGMA foreign_key_list(\"{table}\")"))
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(2)?, row.get(4)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        keys.sort_by_key(|(id, _, _)| *id);
        let mut grouped: Vec<(String, Vec<Option<String>>)> = Vec::new();
        let mut last = None;
        for (id, parent, column) in keys {
            if last != Some(id) {
                grouped.push((parent, Vec::new()));
                last = Some(id);
            }
            grouped.last_mut().unwrap().1.push(column);
        }
        for (parent, columns) in grouped {
            let parent_keys = key_sets(&parent);
            let matches = if columns.iter().all(Option::is_none) {
                !parent_keys[0].is_empty()
            } else {
                let mut wanted: Vec<String> = columns.into_iter().flatten().collect();
                wanted.sort();
                parent_keys.into_iter().any(|mut key| {
                    key.sort();
                    key == wanted
                })
            };
            assert!(
                matches,
                "{table} has a foreign key that is not a key of {parent}"
            );
        }
    }
    drop(connection);
    cleanup(&directory);
}

#[test]
fn refuses_to_downgrade_an_unknown_future_schema() {
    let directory = test_directory("future-schema");
    let database = directory.join("catalog.sqlite3");
    let connection = Connection::open(&database).unwrap();
    connection.pragma_update(None, "user_version", 99).unwrap();
    drop(connection);

    assert!(matches!(
        SqliteArtifactStore::prepare(&database),
        Err(SqliteStoreError::UnsupportedSchemaVersion {
            actual: 99,
            supported: 41
        })
    ));
    cleanup(&directory);
}

#[test]
fn upgrades_an_existing_artifact_pool_database_through_workspace_settings() {
    let directory = test_directory("upgrade-v1");
    let database = directory.join("catalog.sqlite3");
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch(include_str!("../../../migrations/0001_artifact_pool.sql"))
        .unwrap();
    drop(connection);

    drop(SqliteArtifactStore::prepare(&database).unwrap());
    let connection = Connection::open(&database).unwrap();
    let version = connection
        .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
        .unwrap();
    assert_eq!(version, 41);
    assert_eq!(
        connection
            .query_row(
                "SELECT name FROM schema_migrations WHERE version = 27",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        "pending_questions_v1"
    );
    let migration = connection
        .query_row(
            "SELECT name FROM schema_migrations WHERE version = 2",
            [],
            |row| row.get::<_, String>(0),
        )
        .unwrap();
    assert_eq!(migration, "llm_profiles_v1");
    let migration = connection
        .query_row(
            "SELECT name FROM schema_migrations WHERE version = 3",
            [],
            |row| row.get::<_, String>(0),
        )
        .unwrap();
    assert_eq!(migration, "workspace_settings_v1");
    drop(connection);
    cleanup(&directory);
}

#[test]
fn upgrades_an_llm_profile_database_to_workspace_settings() {
    let directory = test_directory("upgrade-v2");
    let database = directory.join("catalog.sqlite3");
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch(include_str!("../../../migrations/0001_artifact_pool.sql"))
        .unwrap();
    connection
        .execute_batch(include_str!("../../../migrations/0002_llm_profiles.sql"))
        .unwrap();
    drop(connection);

    drop(SqliteArtifactStore::prepare(&database).unwrap());
    let connection = Connection::open(&database).unwrap();
    let version = connection
        .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
        .unwrap();
    assert_eq!(version, 41);
    assert_eq!(
        connection
            .query_row(
                "SELECT name FROM schema_migrations WHERE version = 27",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        "pending_questions_v1"
    );
    let migration = connection
        .query_row(
            "SELECT name FROM schema_migrations WHERE version = 3",
            [],
            |row| row.get::<_, String>(0),
        )
        .unwrap();
    assert_eq!(migration, "workspace_settings_v1");
    drop(connection);
    cleanup(&directory);
}

#[test]
fn upgrades_workspace_settings_database_to_discovery_runs() {
    let directory = test_directory("upgrade-v3");
    let database = directory.join("catalog.sqlite3");
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch(include_str!("../../../migrations/0001_artifact_pool.sql"))
        .unwrap();
    connection
        .execute_batch(include_str!("../../../migrations/0002_llm_profiles.sql"))
        .unwrap();
    connection
        .execute_batch(include_str!(
            "../../../migrations/0003_workspace_settings.sql"
        ))
        .unwrap();
    drop(connection);

    drop(SqliteArtifactStore::prepare(&database).unwrap());
    let connection = Connection::open(&database).unwrap();
    assert_eq!(
        connection
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        41
    );
    assert_eq!(
        connection
            .query_row(
                "SELECT name FROM schema_migrations WHERE version = 4",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        "discovery_runs_v1"
    );
    drop(connection);
    cleanup(&directory);
}

#[test]
fn repairs_a_v5_discovery_schema_missing_result_fingerprint() {
    let directory = test_directory("repair-v5-discovery-schema");
    let database = directory.join("catalog.sqlite3");
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch(include_str!("../../../migrations/0001_artifact_pool.sql"))
        .unwrap();
    connection
        .execute_batch(include_str!("../../../migrations/0002_llm_profiles.sql"))
        .unwrap();
    connection
        .execute_batch(include_str!(
            "../../../migrations/0003_workspace_settings.sql"
        ))
        .unwrap();
    let legacy_discovery_migration = include_str!("../../../migrations/0004_discovery_runs.sql")
        .replace("    result_fingerprint     TEXT,\n", "");
    connection
        .execute_batch(&legacy_discovery_migration)
        .unwrap();
    connection
        .execute_batch(
            "DROP INDEX discovery_acceptance_by_run;
             DROP TABLE discovery_acceptance_decisions;",
        )
        .unwrap();
    connection
        .execute_batch(include_str!("../../../migrations/0005_source_map.sql"))
        .unwrap();
    drop(connection);

    drop(SqliteArtifactStore::prepare(&database).unwrap());
    let connection = Connection::open(&database).unwrap();
    assert_eq!(
        connection
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        41
    );
    let has_result_fingerprint = connection
        .prepare("PRAGMA table_info(discovery_runs)")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(1))
        .unwrap()
        .map(Result::unwrap)
        .any(|name| name == "result_fingerprint");
    assert!(has_result_fingerprint);
    assert_eq!(
        connection
            .query_row(
                "SELECT name FROM sqlite_master
                 WHERE type = 'table' AND name = 'discovery_acceptance_decisions'",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        "discovery_acceptance_decisions"
    );
    assert_eq!(
        connection
            .query_row(
                "SELECT name FROM sqlite_master
                 WHERE type = 'index' AND name = 'discovery_acceptance_by_run'",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        "discovery_acceptance_by_run"
    );
    drop(connection);
    cleanup(&directory);
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct FixtureSettings {
    version: String,
    timeout_seconds: u64,
}

#[test]
fn persists_and_replaces_a_versioned_workspace_settings_document() {
    let directory = test_directory("workspace-settings");
    let database = directory.join("catalog.sqlite3");
    let mut store = SqliteArtifactStore::prepare(&database).unwrap();
    assert_eq!(store.workspace_settings::<FixtureSettings>().unwrap(), None);

    let mut settings = FixtureSettings {
        version: "fixture-settings-1".into(),
        timeout_seconds: 600,
    };
    store.save_workspace_settings(&settings).unwrap();
    settings.timeout_seconds = 900;
    store.save_workspace_settings(&settings).unwrap();
    drop(store);

    let store = SqliteArtifactStore::prepare(&database).unwrap();
    assert_eq!(
        store.workspace_settings::<FixtureSettings>().unwrap(),
        Some(settings)
    );
    let connection = Connection::open(&database).unwrap();
    let count = connection
        .query_row("SELECT COUNT(*) FROM workspace_settings", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap();
    assert_eq!(count, 1);
    drop(connection);
    drop(store);
    cleanup(&directory);
}

#[test]
fn persists_versioned_llm_profiles_without_secret_material() {
    let directory = test_directory("llm-profile");
    let database = directory.join("catalog.sqlite3");
    let mut store = SqliteArtifactStore::prepare(&database).unwrap();
    let profile = LlmProfile {
        display_name: None,
        version: LLM_PROFILE_VERSION.to_string(),
        id: "research-default".to_string(),
        provider: "custom-relay".to_string(),
        wire_protocol: WireProtocol::OpenAiChatCompletions,
        model: "fixture-model".to_string(),
        endpoint: Some(Url::parse("https://relay.example/v1/").unwrap()),
        credential: Some(CredentialRef::new("workspace:research-default").unwrap()),
        capabilities: LlmCapabilities {
            structured_output: CapabilitySupport::Supported,
            ..LlmCapabilities::default()
        },
    };
    let stored = store.upsert_llm_profile(&profile, true).unwrap();
    assert!(stored.is_default());
    drop(store);

    let store = SqliteArtifactStore::prepare(&database).unwrap();
    let reopened = store.default_llm_profile().unwrap().unwrap();
    assert_eq!(reopened.profile(), &profile);
    let bytes = fs::read(&database).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("fixture-secret"));
    drop(store);
    cleanup(&directory);
}

fn hash(digit: char) -> ContentHash {
    ContentHash::parse(format!("sha256:{}", digit.to_string().repeat(64))).unwrap()
}

fn insert_fixture_artifact(database: &Path, artifact_id: &StableId, content_hash: &ContentHash) {
    let connection = Connection::open(database).unwrap();
    connection
        .execute(
            "INSERT INTO artifacts (artifact_id, content_hash, byte_size, current_revision)
             VALUES (?1, ?2, 128, ?3)",
            [
                artifact_id.as_str(),
                content_hash.as_str(),
                hash('f').as_str(),
            ],
        )
        .unwrap();
}

fn discovery_checkpoint(run_id: StableId, artifact_id: StableId) -> DiscoveryRunCheckpoint {
    DiscoveryRunCheckpoint {
        run_id,
        artifact_id,
        conversion_id: Some(StableId::parse("mathscape:conversion/fixture").unwrap()),
        pipeline_version: "mathscape-discovery-pipeline-2".into(),
        input_fingerprint: hash('1'),
        selection_fingerprint: hash('2'),
        unit_set_fingerprint: Some(hash('3')),
        result_fingerprint: Some(hash('4')),
        status: DiscoveryCheckpointStatus::Partial,
        admission: DiscoveryAdmission::ReviewBeforePublish,
        profile_id: "fixture-profile".into(),
        snapshot: json!({"status":"partial"}),
        attempts: vec![DiscoveryAttemptCheckpoint {
            stage: "unit-discovery".into(),
            batch_fingerprint: None,
            repair: false,
            status: DiscoveryCheckpointStatus::Completed,
            request: json!({"task":"unit-discovery"}),
            raw_text: Some("{\"units\":[]}".into()),
            run: json!({"profile_id":"fixture-profile"}),
            error: None,
        }],
        reports: vec![DiscoveryValidationCheckpoint {
            report: json!({"diagnostics":[{"code":"ambiguous_quote"}]}),
            diagnostics: vec![DiscoveryDiagnosticCheckpoint {
                code: "ambiguous_quote".into(),
                path: "tasks.t1.references[0]".into(),
                message: "2 matches".into(),
                checked: true,
            }],
        }],
        units: vec![DiscoveryUnitCheckpointRecord {
            unit_ref: "u1".into(),
            parent_ref: None,
            unit_kind: DiscoveryUnitKind::Statement,
            completeness: UnitCompleteness::Complete,
            payload: json!({"ref":"u1","selectors":[{"start":0,"end":20}]}),
        }],
        facts: vec![DiscoveryFactCheckpointRecord {
            task_ref: "t1".into(),
            owner_unit_ref: "u1".into(),
            processed: true,
            requires_unit_revision: false,
            payload: json!({"task_ref":"t1","owner":"u1"}),
        }],
        pending_tasks: vec![PendingDiscoveryTask {
            task_ref: "t2".into(),
            owner_unit_ref: Some("u1".into()),
        }],
    }
}

#[test]
fn atomically_persists_and_replaces_discovery_checkpoints() {
    let directory = test_directory("discovery-checkpoint");
    let database = directory.join("catalog.sqlite3");
    drop(SqliteArtifactStore::prepare(&database).unwrap());
    let artifact_id = StableId::parse("mathscape:artifact/discovery-fixture").unwrap();
    insert_fixture_artifact(&database, &artifact_id, &hash('a'));

    let run_id = StableId::parse("mathscape:discovery-run/fixture").unwrap();
    let mut checkpoint = discovery_checkpoint(run_id.clone(), artifact_id);
    let mut store = SqliteArtifactStore::prepare(&database).unwrap();
    store.save_discovery_checkpoint(&checkpoint).unwrap();
    assert_eq!(store.discovery_run_count().unwrap(), 1);
    let stored = store.discovery_checkpoint(&run_id).unwrap().unwrap();
    assert_eq!(stored.checkpoint, checkpoint);
    checkpoint.status = DiscoveryCheckpointStatus::Completed;
    checkpoint.result_fingerprint = Some(hash('4'));
    checkpoint.pending_tasks.clear();
    checkpoint.snapshot = json!({"status":"completed"});
    store.save_discovery_checkpoint(&checkpoint).unwrap();
    let replaced = store.discovery_checkpoint(&run_id).unwrap().unwrap();
    assert_eq!(replaced.checkpoint, checkpoint);
    assert_eq!(store.discovery_run_count().unwrap(), 1);
    drop(store);
    cleanup(&directory);
}

#[test]
fn discarding_a_run_is_idempotent_and_blocks_acceptance() {
    let directory = test_directory("discovery-run-disposition");
    let database = directory.join("catalog.sqlite3");
    drop(SqliteArtifactStore::prepare(&database).unwrap());
    let artifact_id = StableId::parse("mathscape:artifact/disposition-fixture").unwrap();
    insert_fixture_artifact(&database, &artifact_id, &hash('a'));
    let run_id = StableId::parse("mathscape:discovery-run/disposition-fixture").unwrap();
    let mut store = SqliteArtifactStore::prepare(&database).unwrap();
    store
        .save_discovery_checkpoint(&discovery_checkpoint(run_id.clone(), artifact_id))
        .unwrap();
    let actor = ActorRef::parse("fixture-reviewer").unwrap();
    let request_id = StableId::parse("mathscape:discovery-disposition/fixture").unwrap();
    let receipt = store
        .discard_discovery_run(
            &run_id,
            &request_id,
            &hash('4'),
            &actor,
            "fixture discard",
            &Timestamp::parse("2026-09-28T00:00:00Z").unwrap(),
        )
        .unwrap();
    assert_eq!(receipt.disposition, "discarded");
    assert!(store.discovery_run_is_discarded(&run_id).unwrap());
    let repeated = store
        .discard_discovery_run(
            &run_id,
            &StableId::parse("mathscape:discovery-disposition/other").unwrap(),
            &hash('4'),
            &actor,
            "different text",
            &Timestamp::parse("2026-09-28T00:00:01Z").unwrap(),
        )
        .unwrap();
    assert_eq!(repeated.request_id, request_id);
    let record = AcceptedRegistrationPlanRecord {
        decision_id: StableId::parse("mathscape:acceptance/disposition-fixture").unwrap(),
        run_id,
        actor,
        decided_at: Timestamp::parse("2026-09-28T00:00:00Z").unwrap(),
        authority: StoredAcceptanceAuthority::HumanReview,
        expected_result_fingerprint: hash('4'),
        selection: json!({"kind":"all_validated"}),
        plan_fingerprint: hash('5'),
        plan: json!({"version":"fixture"}),
    };
    assert!(store.save_registration_plan(&record).is_err());
    drop(store);
    cleanup(&directory);
}

#[test]
fn restoring_review_preserves_audit_cycles_and_rejects_stale_decisions() {
    let directory = test_directory("restore-review");
    let database = directory.join("catalog.sqlite3");
    let mut store = SqliteArtifactStore::prepare(&database).unwrap();
    let artifact = StableId::parse("mathscape:artifact/restore").unwrap();
    insert_fixture_artifact(&database, &artifact, &hash('a'));
    let run = StableId::parse("mathscape:run/restore").unwrap();
    Connection::open(&database).unwrap().execute("INSERT INTO artifact_revisions(artifact_id,revision_id,media_type,rights_status,permitted_uses,schema_version,lifecycle,created_at,created_by) VALUES(?1,?2,'text/markdown','not_assessed','[]','mathscape-source-1','active','unix:1','reviewer')",rusqlite::params![artifact.as_str(),hash('f').as_str()]).unwrap();
    let checkpoint = discovery_checkpoint(run.clone(), artifact);
    store.save_discovery_checkpoint(&checkpoint).unwrap();
    let actor = ActorRef::parse("reviewer").unwrap();
    let time = Timestamp::parse("unix:1").unwrap();
    let discard = mathscape_domain::DiscoveryDispositionRequest {
        run_id: run.clone(),
        request_id: StableId::parse("mathscape:decision/discard-1").unwrap(),
        expected_result_fingerprint: hash('4'),
        expected_disposition_request_id: None,
        reason: "放弃".into(),
    };
    let first = store
        .discard_discovery_run_checked(&discard, &actor, &time)
        .unwrap();
    let restore = mathscape_domain::DiscoveryDispositionRequest {
        request_id: StableId::parse("mathscape:decision/restore-1").unwrap(),
        expected_disposition_request_id: Some(first.request_id.clone()),
        reason: "恢复".into(),
        ..discard.clone()
    };
    let mut wrong = checkpoint.clone();
    wrong.snapshot = json!({"not":"the validated checkpoint"});
    assert!(
        store
            .restore_discovery_review(&restore, &actor, &time, &wrong)
            .unwrap_err()
            .to_string()
            .contains("checkpoint_conflict")
    );
    assert!(store.discovery_run_is_discarded(&run).unwrap());
    assert_eq!(store.discovery_disposition_history(&run).unwrap().len(), 1);
    let restored = store
        .restore_discovery_review(&restore, &actor, &time, &checkpoint)
        .unwrap();
    assert_eq!(restored.disposition, "restored");
    assert!(!store.discovery_run_is_discarded(&run).unwrap());
    let pending = AcceptedRegistrationPlanRecord {
        decision_id: StableId::parse("mathscape:acceptance/restored-pending").unwrap(),
        run_id: run.clone(),
        actor: actor.clone(),
        decided_at: time.clone(),
        authority: StoredAcceptanceAuthority::HumanReview,
        expected_result_fingerprint: hash('4'),
        selection: json!({"kind":"all_validated"}),
        plan_fingerprint: hash('5'),
        plan: json!({"version":"fixture"}),
    };
    store.save_registration_plan(&pending).unwrap();
    assert_eq!(
        store
            .pending_registration_decisions(run.as_str())
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        store
            .discovery_checkpoint(&run)
            .unwrap()
            .unwrap()
            .checkpoint,
        checkpoint
    );
    assert_eq!(store.map_objects().unwrap().len(), 0);
    assert_eq!(
        store
            .restore_discovery_review(&restore, &actor, &time, &checkpoint)
            .unwrap(),
        restored
    );
    let second = mathscape_domain::DiscoveryDispositionRequest {
        request_id: StableId::parse("mathscape:decision/discard-2").unwrap(),
        expected_disposition_request_id: Some(restored.request_id.clone()),
        ..discard.clone()
    };
    let second_receipt = store
        .discard_discovery_run_checked(&second, &actor, &time)
        .unwrap();
    assert!(store.discovery_run_is_discarded(&run).unwrap());
    assert_eq!(
        store
            .restore_discovery_review(&restore, &actor, &time, &checkpoint)
            .unwrap(),
        restored
    ); // replay is historical, never changes current pointer
    let stale = mathscape_domain::DiscoveryDispositionRequest {
        request_id: StableId::parse("mathscape:decision/stale").unwrap(),
        ..restore.clone()
    };
    assert!(
        store
            .restore_discovery_review(&stale, &actor, &time, &checkpoint)
            .unwrap_err()
            .to_string()
            .contains("disposition_conflict")
    );
    let mut conflict = restore.clone();
    conflict.reason = "different".into();
    assert!(
        store
            .restore_discovery_review(&conflict, &actor, &time, &checkpoint)
            .unwrap_err()
            .to_string()
            .contains("idempotency_conflict")
    );
    let fresh = mathscape_domain::DiscoveryDispositionRequest {
        request_id: StableId::parse("mathscape:decision/restore-2").unwrap(),
        expected_disposition_request_id: Some(second_receipt.request_id),
        ..restore
    };
    store
        .restore_discovery_review(&fresh, &actor, &time, &checkpoint)
        .unwrap();
    assert_eq!(
        store
            .discovery_disposition_history(&run)
            .unwrap()
            .iter()
            .map(|r| r.disposition.as_str())
            .collect::<Vec<_>>(),
        ["discarded", "restored", "discarded", "restored"]
    );
    assert_eq!(
        store.list_discovery_run_summaries(None).unwrap()[0].review_status,
        "accepted"
    );
    drop(store);
    let reopened = SqliteArtifactStore::open(&database).unwrap();
    assert!(!reopened.discovery_run_is_discarded(&run).unwrap());
    assert_eq!(
        reopened.discovery_disposition_history(&run).unwrap().len(),
        4
    );
    drop(reopened);
    cleanup(&directory);
}

#[test]
fn restoring_review_is_atomic_and_v11_discard_migrates_to_history() {
    let directory = test_directory("restore-migration");
    let database = directory.join("catalog.sqlite3");
    let mut store = SqliteArtifactStore::prepare(&database).unwrap();
    let artifact = StableId::parse("mathscape:artifact/restore-migration").unwrap();
    insert_fixture_artifact(&database, &artifact, &hash('a'));
    let run = StableId::parse("mathscape:run/restore-migration").unwrap();
    let cp = discovery_checkpoint(run.clone(), artifact);
    store.save_discovery_checkpoint(&cp).unwrap();
    let actor = ActorRef::parse("reviewer").unwrap();
    let time = Timestamp::parse("unix:1").unwrap();
    let discard = StableId::parse("mathscape:decision/discard-old").unwrap();
    store
        .discard_discovery_run(&run, &discard, &hash('4'), &actor, "old discard", &time)
        .unwrap();
    drop(store);
    let sql = Connection::open(&database).unwrap();
    sql.execute_batch("PRAGMA foreign_keys=OFF; ALTER TABLE discovery_run_dispositions RENAME TO temp_dispositions; CREATE TABLE discovery_run_dispositions(run_id TEXT PRIMARY KEY,disposition TEXT NOT NULL CHECK(disposition='discarded'),reason TEXT NOT NULL,actor TEXT NOT NULL,request_id TEXT NOT NULL UNIQUE,decided_at TEXT NOT NULL); INSERT INTO discovery_run_dispositions SELECT * FROM temp_dispositions; DROP TABLE temp_dispositions; DROP TABLE discovery_run_disposition_events; CREATE INDEX discovery_run_dispositions_by_decision ON discovery_run_dispositions(request_id); DELETE FROM schema_migrations WHERE version=12; PRAGMA user_version=11;").unwrap();
    drop(sql);
    let mut store = SqliteArtifactStore::prepare(&database).unwrap();
    assert_eq!(store.discovery_disposition_history(&run).unwrap().len(), 1);
    assert!(store.discovery_run_is_discarded(&run).unwrap());
    let request = mathscape_domain::DiscoveryDispositionRequest {
        run_id: run.clone(),
        request_id: StableId::parse("mathscape:decision/restore-migrated").unwrap(),
        expected_result_fingerprint: hash('4'),
        expected_disposition_request_id: Some(discard),
        reason: "restore".into(),
    };
    let sql = Connection::open(&database).unwrap();
    sql.execute_batch("CREATE TRIGGER fail_restore BEFORE UPDATE ON discovery_run_dispositions BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    assert!(
        store
            .restore_discovery_review(&request, &actor, &time, &cp)
            .is_err()
    );
    assert_eq!(store.discovery_disposition_history(&run).unwrap().len(), 1);
    assert!(store.discovery_run_is_discarded(&run).unwrap());
    sql.execute_batch("DROP TRIGGER fail_restore;").unwrap();
    store
        .restore_discovery_review(&request, &actor, &time, &cp)
        .unwrap();
    assert_eq!(store.discovery_disposition_history(&run).unwrap().len(), 2);
    assert_eq!(
        sql.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r
            .get::<_, i64>(
            0
        ))
        .unwrap(),
        0
    );
    drop(sql);
    drop(store);
    cleanup(&directory);
}

#[test]
fn only_a_run_awaiting_patch_review_moves_onto_a_patched_snapshot() {
    let directory = test_directory("patch-review-rebind");
    let database = directory.join("catalog.sqlite3");
    drop(SqliteArtifactStore::prepare(&database).unwrap());
    let base = StableId::parse("mathscape:artifact/patch-base").unwrap();
    let patched = StableId::parse("mathscape:artifact/patch-revised").unwrap();
    insert_fixture_artifact(&database, &base, &hash('a'));
    insert_fixture_artifact(&database, &patched, &hash('b'));
    let mut store = SqliteArtifactStore::prepare(&database).unwrap();

    let run_id = StableId::parse("mathscape:discovery-run/patch-review").unwrap();
    let mut awaiting = discovery_checkpoint(run_id.clone(), base.clone());
    awaiting.status = DiscoveryCheckpointStatus::AwaitingPatchReview;
    awaiting.result_fingerprint = None;
    awaiting.facts.clear();
    awaiting.pending_tasks.clear();
    store.save_discovery_checkpoint(&awaiting).unwrap();
    let stored = store.discovery_checkpoint(&run_id).unwrap().unwrap();
    assert_eq!(
        stored.checkpoint.status,
        DiscoveryCheckpointStatus::AwaitingPatchReview
    );

    let mut continued = discovery_checkpoint(run_id.clone(), patched.clone());
    continued.conversion_id =
        Some(StableId::parse("mathscape:conversion/markdown-patch/x").unwrap());
    continued.input_fingerprint = hash('6');
    continued.selection_fingerprint = hash('7');
    continued.status = DiscoveryCheckpointStatus::Completed;
    store.save_discovery_checkpoint(&continued).unwrap();
    let stored = store.discovery_checkpoint(&run_id).unwrap().unwrap();
    assert_eq!(stored.checkpoint, continued);

    // Once B has run on the patched snapshot the identity is frozen again.
    let mut moved_back = continued.clone();
    moved_back.artifact_id = base.clone();
    moved_back.input_fingerprint = hash('1');
    assert!(matches!(
        store.save_discovery_checkpoint(&moved_back),
        Err(SqliteStoreError::DiscoveryInvariant(_))
    ));

    let mut invalid = awaiting.clone();
    invalid.run_id = StableId::parse("mathscape:discovery-run/patch-review-invalid").unwrap();
    invalid.result_fingerprint = Some(hash('4'));
    assert!(matches!(
        store.save_discovery_checkpoint(&invalid),
        Err(SqliteStoreError::DiscoveryInvariant(_))
    ));
    drop(store);
    cleanup(&directory);
}

#[test]
fn upgrading_to_v10_preserves_discovery_runs_and_their_children() {
    let directory = test_directory("upgrade-v8-patch-review");
    let database = directory.join("catalog.sqlite3");
    drop(SqliteArtifactStore::prepare(&database).unwrap());
    let artifact_id = StableId::parse("mathscape:artifact/upgrade-v8").unwrap();
    insert_fixture_artifact(&database, &artifact_id, &hash('c'));
    let run_id = StableId::parse("mathscape:discovery-run/upgrade-v8").unwrap();
    let checkpoint = discovery_checkpoint(run_id.clone(), artifact_id);
    {
        let mut store = SqliteArtifactStore::prepare(&database).unwrap();
        store.save_discovery_checkpoint(&checkpoint).unwrap();
    }
    // Recreate the v8 table shape (no awaiting_patch_review) with data in place.
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch(
            "PRAGMA foreign_keys = OFF;
             BEGIN;
             CREATE TABLE discovery_runs_v8 AS SELECT * FROM discovery_runs;
             DROP TABLE discovery_runs;
             CREATE TABLE discovery_runs (
                run_id TEXT PRIMARY KEY NOT NULL,
                artifact_id TEXT NOT NULL REFERENCES artifacts(artifact_id) ON DELETE RESTRICT,
                conversion_id TEXT,
                pipeline_version TEXT NOT NULL,
                input_fingerprint TEXT NOT NULL,
                selection_fingerprint TEXT NOT NULL,
                unit_set_fingerprint TEXT,
                result_fingerprint TEXT,
                status TEXT NOT NULL CHECK (status IN ('running', 'completed', 'partial',
                    'needs_attention', 'failed', 'cancelled')),
                admission TEXT NOT NULL,
                profile_id TEXT NOT NULL,
                snapshot_json TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
             ) STRICT;
             INSERT INTO discovery_runs SELECT * FROM discovery_runs_v8;
             DROP TABLE discovery_runs_v8;
             CREATE INDEX discovery_runs_by_source
                ON discovery_runs(artifact_id, input_fingerprint, updated_at);
             DROP TABLE discovery_run_dispositions;
             DROP TABLE discovery_run_disposition_events;
             DROP TABLE source_registration_requests;
             DROP TABLE discovery_registration_reversals;
             DROP INDEX map_commit_objects_by_object;
             DELETE FROM schema_migrations WHERE version IN (9, 10, 11, 12);
             PRAGMA user_version = 8;
             COMMIT;",
        )
        .unwrap();
    drop(connection);

    let mut store = SqliteArtifactStore::prepare(&database).unwrap();
    let stored = store.discovery_checkpoint(&run_id).unwrap().unwrap();
    assert_eq!(stored.checkpoint, checkpoint);
    let mut awaiting = checkpoint.clone();
    awaiting.status = DiscoveryCheckpointStatus::AwaitingPatchReview;
    awaiting.result_fingerprint = None;
    awaiting.facts.clear();
    awaiting.pending_tasks.clear();
    store.save_discovery_checkpoint(&awaiting).unwrap();
    drop(store);
    let connection = Connection::open(&database).unwrap();
    assert_eq!(
        connection
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        41
    );
    let violations = connection
        .prepare("PRAGMA foreign_key_check")
        .unwrap()
        .query_map([], |_| Ok(()))
        .unwrap()
        .count();
    assert_eq!(violations, 0);
    drop(connection);
    cleanup(&directory);
}

#[test]
fn persists_an_immutable_acceptance_decision_and_registration_plan() {
    let directory = test_directory("acceptance-plan");
    let database = directory.join("catalog.sqlite3");
    drop(SqliteArtifactStore::prepare(&database).unwrap());
    let artifact_id = StableId::parse("mathscape:artifact/acceptance-fixture").unwrap();
    insert_fixture_artifact(&database, &artifact_id, &hash('b'));
    let run_id = StableId::parse("mathscape:discovery-run/acceptance-fixture").unwrap();
    let mut store = SqliteArtifactStore::prepare(&database).unwrap();
    store
        .save_discovery_checkpoint(&discovery_checkpoint(run_id.clone(), artifact_id))
        .unwrap();
    let decision_id = StableId::parse("mathscape:acceptance/fixture").unwrap();
    let record = AcceptedRegistrationPlanRecord {
        decision_id: decision_id.clone(),
        run_id,
        actor: ActorRef::parse("fixture-reviewer").unwrap(),
        decided_at: Timestamp::parse("2026-09-12T12:00:00+08:00").unwrap(),
        authority: StoredAcceptanceAuthority::HumanReview,
        expected_result_fingerprint: hash('4'),
        selection: json!({"kind":"explicit_units","unit_refs":["u1"]}),
        plan_fingerprint: hash('5'),
        plan: json!({"version":"mathscape-source-registration-plan-1","units":["u1"]}),
    };
    store.save_registration_plan(&record).unwrap();
    store.save_registration_plan(&record).unwrap();
    assert_eq!(store.registration_plan(&decision_id).unwrap(), Some(record));
    drop(store);
    cleanup(&directory);
}

#[test]
fn study_marks_sidecar_upserts_lists_and_clears_unread_without_touching_map() {
    use mathscape_store_sqlite::{StudyMarkUpdate, StudyStatus};

    let mut store = SqliteArtifactStore::open_in_memory().unwrap();
    assert!(store.list_study_marks().unwrap().is_empty());

    store
        .set_study_marks_batch(
            &[
                StudyMarkUpdate {
                    object_id: "mathscape:source-unit/u1".into(),
                    status: StudyStatus::Mastered,
                    note: None,
                },
                StudyMarkUpdate {
                    object_id: "mathscape:source-unit/u2".into(),
                    status: StudyStatus::Studying,
                    note: Some("证明第三步待补".into()),
                },
            ],
            "unix:1700000000",
        )
        .unwrap();

    let marks = store.list_study_marks().unwrap();
    assert_eq!(marks.len(), 2);
    assert_eq!(
        marks["mathscape:source-unit/u1"].status,
        StudyStatus::Mastered
    );
    assert_eq!(
        marks["mathscape:source-unit/u2"].note.as_deref(),
        Some("证明第三步待补")
    );

    // Setting back to unread without note deletes the row cleanly.
    store
        .set_study_marks_batch(
            &[StudyMarkUpdate {
                object_id: "mathscape:source-unit/u1".into(),
                status: StudyStatus::Unread,
                note: None,
            }],
            "unix:1700000001",
        )
        .unwrap();
    let marks = store.list_study_marks().unwrap();
    assert_eq!(marks.len(), 1);
    assert!(!marks.contains_key("mathscape:source-unit/u1"));
    assert_eq!(store.map_edit_snapshot().unwrap().base_commit, None);
}

#[test]
fn markdown_errata_sidecar_upserts_supersedes_reverts_and_tracks_unit_reviews() {
    use mathscape_store_sqlite::{
        ErrataUnitReviewDecision, MarkdownErrataSourceKind, MarkdownErrataStatus,
        UpsertMarkdownErrata,
    };

    let mut store = SqliteArtifactStore::open_in_memory().unwrap();
    let artifact = "mathscape:artifact/md-demo";
    assert!(
        store
            .list_active_markdown_errata(artifact)
            .unwrap()
            .is_empty()
    );

    // 1. Insert single-block errata E1 on bytes [10, 40)
    let out1 = store
        .upsert_markdown_errata(UpsertMarkdownErrata {
            errata_id: "mathscape:markdown-errata/e1".into(),
            artifact_id: artifact.into(),
            base_content_hash: "sha256:aaa".into(),
            first_block_id: "block:b1".into(),
            last_block_id: "block:b1".into(),
            covered_block_ids: vec!["block:b1".into()],
            base_byte_start: 10,
            base_byte_end: 40,
            base_text_hash: "sha256:t1".into(),
            original_text: "$x^a$".into(),
            corrected_text: "$x^n$".into(),
            source_kind: MarkdownErrataSourceKind::Manual,
            actor: "mathscape:actor/desktop-user".into(),
            note: Some("核对 PDF 第 3 页".into()),
            verified_pdf_page: Some(2),
            discovery_run_id: None,
            patch_set_id: None,
            now: "unix:1700000010".into(),
        })
        .unwrap();
    assert!(out1.superseded_ids.is_empty());
    assert_eq!(out1.errata.status, MarkdownErrataStatus::Active);

    // 2. Partial overlap [20, 60) that fails to cover [10, 40) must be rejected
    let partial_err = store.upsert_markdown_errata(UpsertMarkdownErrata {
        errata_id: "mathscape:markdown-errata/bad".into(),
        artifact_id: artifact.into(),
        base_content_hash: "sha256:aaa".into(),
        first_block_id: "block:b1".into(),
        last_block_id: "block:b2".into(),
        covered_block_ids: vec!["block:b1".into(), "block:b2".into()],
        base_byte_start: 20,
        base_byte_end: 60,
        base_text_hash: "sha256:t12".into(),
        original_text: "old".into(),
        corrected_text: "new".into(),
        source_kind: MarkdownErrataSourceKind::Manual,
        actor: "mathscape:actor/desktop-user".into(),
        note: None,
        verified_pdf_page: None,
        discovery_run_id: None,
        patch_set_id: None,
        now: "unix:1700000011".into(),
    });
    assert!(partial_err.is_err());

    // 3. Full covering union [10, 80) supersedes E1 atomically
    let out2 = store
        .upsert_markdown_errata(UpsertMarkdownErrata {
            errata_id: "mathscape:markdown-errata/e2".into(),
            artifact_id: artifact.into(),
            base_content_hash: "sha256:aaa".into(),
            first_block_id: "block:b1".into(),
            last_block_id: "block:b2".into(),
            covered_block_ids: vec!["block:b1".into(), "block:b2".into()],
            base_byte_start: 10,
            base_byte_end: 80,
            base_text_hash: "sha256:t12".into(),
            original_text: "$x^a$\n\ncontinuation".into(),
            corrected_text: "$x^n + y^n$".into(),
            source_kind: MarkdownErrataSourceKind::Manual,
            actor: "mathscape:actor/desktop-user".into(),
            note: None,
            verified_pdf_page: Some(2),
            discovery_run_id: None,
            patch_set_id: None,
            now: "unix:1700000012".into(),
        })
        .unwrap();
    assert_eq!(out2.superseded_ids, vec!["mathscape:markdown-errata/e1"]);
    let active = store.list_active_markdown_errata(artifact).unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].errata_id, "mathscape:markdown-errata/e2");
    let e1 = store
        .get_markdown_errata("mathscape:markdown-errata/e1")
        .unwrap()
        .unwrap();
    assert_eq!(e1.status, MarkdownErrataStatus::Superseded);
    assert_eq!(
        e1.superseded_by.as_deref(),
        Some("mathscape:markdown-errata/e2")
    );

    // 4. Unit review acknowledgment records without map commit
    let review = store
        .mark_errata_unit_reviewed(
            "mathscape:source-unit/u1",
            "mathscape:markdown-errata/e2",
            ErrataUnitReviewDecision::Acknowledged,
            "unix:1700000013",
        )
        .unwrap();
    assert_eq!(review.decision, ErrataUnitReviewDecision::Acknowledged);
    assert_eq!(
        store
            .list_errata_unit_reviews(Some("mathscape:source-unit/u1"))
            .unwrap()
            .len(),
        1
    );

    // 5. Revert E2 cleanly without deleting history
    let reverted = store
        .revert_markdown_errata("mathscape:markdown-errata/e2", "unix:1700000014")
        .unwrap()
        .unwrap();
    assert_eq!(reverted.status, MarkdownErrataStatus::Reverted);
    assert!(
        store
            .list_active_markdown_errata(artifact)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        store
            .list_markdown_errata_history(artifact, None)
            .unwrap()
            .len(),
        2
    );
    assert_eq!(store.map_edit_snapshot().unwrap().base_commit, None);
}

#[test]
fn pending_questions_migrates_from_v26_and_enforces_round_and_answer_invariants() {
    use mathscape_store_sqlite::{CreatePendingQuestionInput, PendingQuestionAnswer};

    let directory = test_directory("pending-questions-v27");
    let database = directory.join("catalog.sqlite3");
    drop(SqliteArtifactStore::prepare(&database).unwrap());

    // Simulate a schema-26 catalog (e.g. an existing sandbox copy before 0027)
    // and ensure `prepare` upgrades it cleanly to schema 27.
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch(
            "DROP TABLE pending_questions;
             DELETE FROM schema_migrations WHERE version = 27;
             PRAGMA user_version = 26;",
        )
        .unwrap();
    drop(connection);
    assert!(matches!(
        SqliteArtifactStore::open(&database),
        Err(SqliteStoreError::UnsupportedSchemaVersion {
            actual: 26,
            supported: 41
        })
    ));

    let mut store = SqliteArtifactStore::prepare(&database).unwrap();
    let inv = "sandbox:session-1";
    let input = CreatePendingQuestionInput {
        question_id: "mathscape:question/q1".into(),
        investigation_id: inv.into(),
        round_id: "round-1".into(),
        origin: "mcp_user_ask".into(),
        harness_ref: None,
        question: "这里的“定理 4”指的是第一章还是第二章？".into(),
        options: Some(vec!["第一章 · 定理 4".into(), "第二章 · 定理 4".into()]),
        ink_requested: true,
        created_at: "unix:1700000100".into(),
    };
    let created = store.create_pending_question(&input).unwrap();
    assert_eq!(created.state, "pending");
    assert!(created.ink_requested);
    assert!(store.round_has_pending_question("round-1").unwrap());
    assert!(!store.round_has_pending_question("round-2").unwrap());

    // Exact replay is idempotent.
    let replayed = store.create_pending_question(&input).unwrap();
    assert_eq!(replayed, created);

    // A second distinct question in the same round is rejected (`awaiting_user`).
    let second_same_round = CreatePendingQuestionInput {
        question_id: "mathscape:question/q2".into(),
        question: "另一个问题".into(),
        ..input.clone()
    };
    let err = store
        .create_pending_question(&second_same_round)
        .unwrap_err();
    assert!(
        matches!(&err, SqliteStoreError::PendingQuestionConflict(msg) if msg.starts_with("awaiting_user:")),
        "unexpected error: {err:?}"
    );

    // Invalid selected_option is rejected.
    let bad_answer = PendingQuestionAnswer {
        text: String::new(),
        selected_option: Some("第三章 · 定理 4".into()),
        ink_snapshot_ref: None,
        answered_by: "reviewer".into(),
        answered_at: "unix:1700000105".into(),
    };
    assert!(matches!(
        store.answer_pending_question(inv, "mathscape:question/q1", &bad_answer),
        Err(SqliteStoreError::PendingQuestionConflict(msg)) if msg.starts_with("invalid_selected_option:")
    ));

    // Answering transitions state -> answered and records payload; round_has_pending_question
    // remains true for round-1 (historically asked in round-1) while pending_only listing drops to 0.
    let good_answer = PendingQuestionAnswer {
        text: "以第一章母函数一节为准".into(),
        selected_option: Some("第一章 · 定理 4".into()),
        ink_snapshot_ref: Some("snap-01".into()),
        answered_by: "reviewer".into(),
        answered_at: "unix:1700000106".into(),
    };
    let answered = store
        .answer_pending_question(inv, "mathscape:question/q1", &good_answer)
        .unwrap();
    assert_eq!(answered.state, "answered");
    assert_eq!(answered.answer, Some(good_answer.clone()));
    assert!(store.list_pending_questions(inv, true).unwrap().is_empty());
    assert_eq!(store.list_pending_questions(inv, false).unwrap().len(), 1);
    assert!(matches!(
        store.answer_pending_question(inv, "mathscape:question/q1", &good_answer),
        Err(SqliteStoreError::PendingQuestionConflict(msg)) if msg.starts_with("question_not_pending:")
    ));

    // A new round can create and cancel its own question.
    let q_round2 = store
        .create_pending_question(&CreatePendingQuestionInput {
            question_id: "mathscape:question/q-r2".into(),
            investigation_id: inv.into(),
            round_id: "round-2".into(),
            origin: "mcp_user_ask".into(),
            harness_ref: None,
            question: "是否需要升格独立题型？".into(),
            options: None,
            ink_requested: false,
            created_at: "unix:1700000110".into(),
        })
        .unwrap();
    assert_eq!(q_round2.state, "pending");
    let cancelled = store
        .cancel_pending_question(inv, "mathscape:question/q-r2", "unix:1700000112")
        .unwrap();
    assert_eq!(cancelled.state, "cancelled");
    assert!(store.list_pending_questions(inv, true).unwrap().is_empty());
    assert_eq!(store.list_pending_questions(inv, false).unwrap().len(), 2);

    drop(store);
    cleanup(&directory);
}

#[test]
fn material_provenance_migrates_from_v27_and_keeps_one_record_per_arrival() {
    use mathscape_store_sqlite::{MaterialOrigin, RecordMaterialProvenanceInput};

    let directory = test_directory("material-provenance-v28");
    let database = directory.join("catalog.sqlite3");
    drop(SqliteArtifactStore::prepare(&database).unwrap());

    // An existing workspace (or sandbox copy) from before 0028 upgrades in place.
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch(
            "DROP TABLE material_provenance;
             DELETE FROM schema_migrations WHERE version = 28;
             PRAGMA user_version = 27;",
        )
        .unwrap();
    drop(connection);
    assert!(matches!(
        SqliteArtifactStore::open(&database),
        Err(SqliteStoreError::UnsupportedSchemaVersion {
            actual: 27,
            supported: 41
        })
    ));
    let mut store = SqliteArtifactStore::prepare(&database).unwrap();
    assert!(store.list_material_provenance().unwrap().is_empty());

    let artifact = "mathscape:artifact/sha256/aa";
    let connection = Connection::open(&database).unwrap();
    connection
        .execute(
            "INSERT INTO artifacts(artifact_id, content_hash, byte_size, current_revision)
             VALUES (?1, 'sha256:aa', 3, 'rev-1')",
            [artifact],
        )
        .unwrap();
    drop(connection);

    let input =
        |id: &str, origin: MaterialOrigin, filename: Option<&str>| RecordMaterialProvenanceInput {
            provenance_id: format!("mathscape:material-provenance/{id}"),
            artifact_id: artifact.into(),
            origin,
            original_filename: filename.map(str::to_owned),
            detail_json: None,
            // Timestamps do not sort as text; the list keeps arrival order anyway.
            recorded_at: format!("unix:1700000100.{}", 9 - id.parse::<u32>().unwrap()),
            recorded_by: "mathscape-desktop".into(),
        };
    let first = store
        .record_material_provenance(&input("1", MaterialOrigin::UserImport, Some("notes.md")))
        .unwrap();
    // The same arrival again returns the first record.
    let again = store
        .record_material_provenance(&input("2", MaterialOrigin::UserImport, Some("notes.md")))
        .unwrap();
    assert_eq!(again, first);
    // Same bytes under another name, or arriving another way, are separate records.
    store
        .record_material_provenance(&input("3", MaterialOrigin::UserImport, Some("copy.md")))
        .unwrap();
    store
        .record_material_provenance(&input("4", MaterialOrigin::WebExtract, Some("notes.md")))
        .unwrap();
    store
        .record_material_provenance(&input("5", MaterialOrigin::AgentGenerated, None))
        .unwrap();
    let origins: Vec<_> = store
        .list_material_provenance()
        .unwrap()
        .into_iter()
        .map(|record| (record.origin, record.original_filename))
        .collect();
    assert_eq!(
        origins,
        [
            (MaterialOrigin::UserImport, Some("notes.md".to_owned())),
            (MaterialOrigin::UserImport, Some("copy.md".to_owned())),
            (MaterialOrigin::WebExtract, Some("notes.md".to_owned())),
            (MaterialOrigin::AgentGenerated, None),
        ]
    );

    // A record cannot point at an artifact the catalog does not hold.
    let mut orphan = input("6", MaterialOrigin::UserImport, Some("orphan.md"));
    orphan.artifact_id = "mathscape:artifact/sha256/missing".into();
    assert!(store.record_material_provenance(&orphan).is_err());
    drop(store);
    let connection = Connection::open(&database).unwrap();
    assert!(
        connection
            .execute(
                "INSERT INTO material_provenance
                    (provenance_id, artifact_id, origin, recorded_at, recorded_by)
                 VALUES ('p', ?1, 'scraped', 't', 'a')",
                [artifact],
            )
            .is_err()
    );
    drop(connection);
    cleanup(&directory);
}

#[test]
fn inquiries_migrate_from_v28_and_proposals_leave_serves_links_or_exploration_records() {
    use mathscape_store_sqlite::{
        InquiryAnchor, InquiryLinkOrigin, InquiryMode, InquiryStatus, InquiryUpdate, NewInquiry,
        ProposedChangeRecord,
    };

    let directory = test_directory("inquiries-v29");
    let database = directory.join("catalog.sqlite3");
    drop(SqliteArtifactStore::prepare(&database).unwrap());
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch(
            "DROP TABLE inquiry_mounted_roots;
             DROP TABLE inquiry_receipts;
             DROP TABLE inquiry_links;
             DROP TABLE study_route_writes;
             DROP TABLE study_routes;
             DROP TABLE working_claims;
             DROP TABLE inquiries;
             DELETE FROM schema_migrations WHERE version IN (29, 30, 34, 35, 36, 37);
             PRAGMA user_version = 28;",
        )
        .unwrap();
    drop(connection);
    assert!(matches!(
        SqliteArtifactStore::open(&database),
        Err(SqliteStoreError::UnsupportedSchemaVersion {
            actual: 28,
            supported: 41
        })
    ));
    let mut store = SqliteArtifactStore::prepare(&database).unwrap();
    assert!(store.list_inquiries().unwrap().is_empty());

    let question = store
        .create_inquiry(
            "mathscape:inquiry/q1",
            &NewInquiry {
                text: "  定理 8 的分母为什么是特征多项式？ ".into(),
                refined_text: None,
                mode: InquiryMode::Unblock,
                parent_id: None,
                anchors: vec![InquiryAnchor::MapObject {
                    object_id: "mathscape:source-unit/t8".into(),
                }],
            },
            "mathscape-desktop-user",
            "2026-12-09T10:00:00Z",
        )
        .unwrap();
    assert_eq!(question.text, "定理 8 的分母为什么是特征多项式？");
    assert_eq!(question.status, InquiryStatus::Open);
    assert_eq!(question.mode_history.len(), 1);

    // Mode switches are kept; "answered" needs a resolve with receipts; no cycles.
    let switched = store
        .update_inquiry(
            &InquiryUpdate {
                inquiry_id: question.inquiry_id.clone(),
                mode: Some(InquiryMode::Mastery),
                refined_text: Some(Some("为什么 Q·f 是次数小于 k 的多项式".into())),
                ..Default::default()
            },
            "2026-12-09T10:05:00Z",
        )
        .unwrap();
    assert_eq!(switched.mode, InquiryMode::Mastery);
    assert_eq!(switched.mode_history.len(), 2);
    assert!(matches!(
        store.update_inquiry(
            &InquiryUpdate {
                inquiry_id: question.inquiry_id.clone(),
                status: Some(InquiryStatus::Answered),
                ..Default::default()
            },
            "2026-12-09T10:06:00Z",
        ),
        Err(SqliteStoreError::InquiryInvariant(_))
    ));
    assert!(matches!(
        store.update_inquiry(
            &InquiryUpdate {
                inquiry_id: question.inquiry_id.clone(),
                parent_id: Some(Some(question.inquiry_id.clone())),
                ..Default::default()
            },
            "2026-12-09T10:06:00Z",
        ),
        Err(SqliteStoreError::InquiryInvariant(_))
    ));

    let record =
        |change_set_id: &str, version: i64, serves: serde_json::Value| ProposedChangeRecord {
            change_set_id: change_set_id.into(),
            version,
            investigation_id: "sandbox:s".into(),
            round_id: "r".into(),
            generation: "r".into(),
            request_id: format!("{change_set_id}-{version}"),
            request_fingerprint: "sha256:x".into(),
            proposal: json!({ "rationale": "【表示建模】试试表示核", "serves": serves }),
            result: json!({ "proposal_fingerprint": format!("sha256:{version}") }),
            state: "staged".into(),
            base_commit: None,
            created_at: format!("2026-12-09T11:0{version}:00Z"),
            proposed_by: "agent:codex".into(),
        };
    store
        .insert_proposed_change(
            &record(
                "cs-served",
                1,
                json!(["mathscape:inquiry/q1", "mathscape:inquiry/missing"]),
            ),
            None,
            &[],
        )
        .unwrap();
    store
        .insert_proposed_change(&record("cs-explore", 1, json!("exploration")), None, &[])
        .unwrap();
    let links = store.list_inquiry_links().unwrap();
    let served: Vec<_> = links
        .iter()
        .filter(|l| l.change_set_id == "cs-served")
        .collect();
    // The unknown inquiry id is skipped; the validator blocks such proposals.
    assert_eq!(served.len(), 1);
    assert_eq!(
        served[0].inquiry_id.as_deref(),
        Some("mathscape:inquiry/q1")
    );
    let exploration: Vec<_> = links
        .iter()
        .filter(|l| l.change_set_id == "cs-explore")
        .collect();
    assert_eq!(exploration.len(), 1);
    assert_eq!(exploration[0].inquiry_id, None);
    assert_eq!(
        exploration[0].note.as_deref(),
        Some("【表示建模】试试表示核")
    );

    // A new version replaces the proposal links; user attachments stay.
    store
        .attach_change_set_to_inquiry(
            "cs-explore",
            "mathscape:inquiry/q1",
            "mathscape-desktop-user",
            "2026-12-09T12:00:00Z",
        )
        .unwrap();
    store
        .insert_proposed_change(&record("cs-explore", 2, json!(null)), Some(1), &[])
        .unwrap();
    let explore: Vec<_> = store
        .list_inquiry_links()
        .unwrap()
        .into_iter()
        .filter(|l| l.change_set_id == "cs-explore")
        .map(|l| (l.inquiry_id, l.origin))
        .collect();
    assert_eq!(
        explore,
        vec![
            (None, InquiryLinkOrigin::Proposal),
            (
                Some("mathscape:inquiry/q1".to_owned()),
                InquiryLinkOrigin::User
            ),
        ]
    );
    assert!(
        store
            .detach_change_set_from_inquiry("cs-explore", "mathscape:inquiry/q1")
            .unwrap()
    );
    assert!(matches!(
        store.attach_change_set_to_inquiry("cs-none", "mathscape:inquiry/q1", "u", "t"),
        Err(SqliteStoreError::InquiryInvariant(_))
    ));
    drop(store);
    cleanup(&directory);
}

#[test]
fn receipts_migrate_from_v29_and_only_an_understood_receipt_resolves_an_inquiry() {
    use mathscape_store_sqlite::{
        InquiryMode, InquiryStatus, InquiryUpdate, ListenerFeedback, MachineCheck, NewInquiry,
        NewReceipt, ProposedChangeRecord, ReceiptForm, ReceiptSource, ReceiptUpdate,
        SelfAssessment,
    };

    let directory = test_directory("receipts-v30");
    let database = directory.join("catalog.sqlite3");
    drop(SqliteArtifactStore::prepare(&database).unwrap());
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch(
            "DROP TABLE inquiry_mounted_roots;
             DROP TABLE inquiry_receipts;
             ALTER TABLE inquiries DROP COLUMN status_history_json;
             ALTER TABLE inquiries DROP COLUMN resolution_json;
             DROP TABLE study_route_writes;
             DROP TABLE study_routes;
             DROP TABLE working_claims;
             DELETE FROM schema_migrations WHERE version IN (30, 34, 35, 36, 37);
             PRAGMA user_version = 29;
             INSERT INTO inquiries(inquiry_id, text, refined_text, mode, status, parent_id,
                 anchors_json, mode_history_json, created_by, created_at, updated_at)
             VALUES ('mathscape:inquiry/old', '旧问题', NULL, 'unblock', 'open', NULL, '[]',
                 '[]', 'mathscape-desktop-user', 't0', 't0');",
        )
        .unwrap();
    drop(connection);
    assert!(matches!(
        SqliteArtifactStore::open(&database),
        Err(SqliteStoreError::UnsupportedSchemaVersion {
            actual: 29,
            supported: 41
        })
    ));
    let mut store = SqliteArtifactStore::prepare(&database).unwrap();
    let old = store.get_inquiry("mathscape:inquiry/old").unwrap().unwrap();
    assert!(old.status_history.is_empty() && old.resolution.is_none());

    let q = store
        .create_inquiry(
            "mathscape:inquiry/q",
            &NewInquiry {
                text: "形式幂级数的除法为什么不需要收敛？".into(),
                refined_text: None,
                mode: InquiryMode::Unblock,
                parent_id: None,
                anchors: vec![],
            },
            "mathscape-desktop-user",
            "t1",
        )
        .unwrap();
    assert_eq!(q.status_history.len(), 1);
    let invariant = |result: Result<_, SqliteStoreError>| {
        assert!(
            matches!(result, Err(SqliteStoreError::InquiryInvariant(_))),
            "{result:?}"
        )
    };
    // No receipt yet: cannot be marked answered.
    invariant(store.resolve_inquiry(&q.inquiry_id, None, "t2").map(|_| ()));

    let typed = |form, body: &str| NewReceipt {
        inquiry_id: q.inquiry_id.clone(),
        form,
        body: body.into(),
        source: ReceiptSource::Typed,
        covers: vec![],
        covered_objects: vec![],
        referenced_shelf_paths: vec![],
        self_assessment: None,
    };
    invariant(
        store
            .create_inquiry_receipt("r-empty", &typed(ReceiptForm::Essay, "  \n "), "u", "t2")
            .map(|_| ()),
    );
    invariant(
        store
            .create_inquiry_receipt("r-ink", &typed(ReceiptForm::Ink, "图"), "u", "t2")
            .map(|_| ()),
    );
    invariant(
        store
            .create_inquiry_receipt(
                "r-snap",
                &NewReceipt {
                    source: ReceiptSource::InkSnapshot {
                        snapshot_id: "mathscape:ink-snapshot/none".into(),
                        document_id: "doc".into(),
                        document_title: String::new(),
                        label: None,
                    },
                    ..typed(ReceiptForm::Ink, "")
                },
                "u",
                "t2",
            )
            .map(|_| ()),
    );
    invariant(
        store
            .create_inquiry_receipt(
                "r-cover",
                &NewReceipt {
                    covers: vec!["cs-none".into()],
                    covered_objects: vec![],
                    ..typed(ReceiptForm::ExplainBack, "Q(0)=1 所以可逆")
                },
                "u",
                "t2",
            )
            .map(|_| ()),
    );

    store
        .insert_proposed_change(
            &ProposedChangeRecord {
                change_set_id: "cs-1".into(),
                version: 1,
                investigation_id: "sandbox:s".into(),
                round_id: "r".into(),
                generation: "r".into(),
                request_id: "cs-1-1".into(),
                request_fingerprint: "sha256:x".into(),
                proposal: json!({ "rationale": "形式幂级数", "serves": [q.inquiry_id] }),
                result: json!({ "proposal_fingerprint": "sha256:1" }),
                state: "staged".into(),
                base_commit: None,
                created_at: "t2".into(),
                proposed_by: "agent:codex".into(),
            },
            None,
            &[],
        )
        .unwrap();
    // V1: new receipts never cover a whole change set, even an existing one.
    invariant(
        store
            .create_inquiry_receipt(
                "r-cs",
                &NewReceipt {
                    covers: vec!["cs-1".into()],
                    covered_objects: vec![],
                    ..typed(ReceiptForm::ExplainBack, "Q(0)=1 所以可逆")
                },
                "u",
                "t2",
            )
            .map(|_| ()),
    );
    let code = "def f(x):\n    return 1/(1-x)\n\n";
    let receipt = store
        .create_inquiry_receipt(
            "r-1",
            &typed(ReceiptForm::Sage, code),
            "mathscape-desktop-user",
            "t3",
        )
        .unwrap();
    // Indentation is kept, trailing blank lines dropped.
    assert_eq!(receipt.body, "def f(x):\n    return 1/(1-x)");
    assert!(receipt.covers.is_empty() && receipt.covered_objects.is_empty());
    invariant(store.resolve_inquiry(&q.inquiry_id, None, "t4").map(|_| ()));

    // Listener feedback: one entry per round, a repeated round replaces.
    let feedback = |round: &str, text: &str| ListenerFeedback {
        text: text.into(),
        round_id: round.into(),
        thread_id: Some("d1".into()),
        outcome: "completed".into(),
        machine_checks: vec![MachineCheck {
            tool: "sage.probe".into(),
            args_summary: "1/(1-x)".into(),
            status: "ok".into(),
        }],
        at: "t5".into(),
    };
    store
        .append_receipt_feedback("r-1", &feedback("round-1", "初稿"))
        .unwrap();
    store
        .append_receipt_feedback("r-1", &feedback("round-1", "骨架是对的"))
        .unwrap();
    let after = store
        .append_receipt_feedback("r-1", &feedback("round-2", "缺 Q(0)=1"))
        .unwrap();
    assert_eq!(
        after
            .listener_feedback
            .iter()
            .map(|f| f.text.as_str())
            .collect::<Vec<_>>(),
        vec!["骨架是对的", "缺 Q(0)=1"]
    );

    store
        .update_inquiry_receipt(
            &ReceiptUpdate {
                receipt_id: "r-1".into(),
                self_assessment: Some(Some(SelfAssessment::Understood)),
                ..Default::default()
            },
            "t6",
        )
        .unwrap();
    let answered = store
        .resolve_inquiry(&q.inquiry_id, Some("  Q(0)=1 时形式逆存在 "), "t7")
        .unwrap();
    assert_eq!(answered.status, InquiryStatus::Answered);
    let resolution = answered.resolution.clone().unwrap();
    assert_eq!(resolution.receipt_ids, vec!["r-1".to_owned()]);
    assert_eq!(resolution.summary.as_deref(), Some("Q(0)=1 时形式逆存在"));
    assert_eq!(
        answered.status_history.last().unwrap().status,
        InquiryStatus::Answered
    );

    // The last understood receipt of an answered inquiry stays until reopened.
    invariant(store.withdraw_inquiry_receipt("r-1", "t8").map(|_| ()));
    invariant(
        store
            .update_inquiry_receipt(
                &ReceiptUpdate {
                    receipt_id: "r-1".into(),
                    self_assessment: Some(Some(SelfAssessment::Partly)),
                    ..Default::default()
                },
                "t8",
            )
            .map(|_| ()),
    );
    let reopened = store
        .update_inquiry(
            &InquiryUpdate {
                inquiry_id: q.inquiry_id.clone(),
                status: Some(InquiryStatus::Open),
                ..Default::default()
            },
            "t9",
        )
        .unwrap();
    assert!(reopened.resolution.is_none());
    assert_eq!(
        reopened
            .status_history
            .iter()
            .map(|c| c.status)
            .collect::<Vec<_>>(),
        vec![
            InquiryStatus::Open,
            InquiryStatus::Answered,
            InquiryStatus::Open
        ]
    );
    assert_eq!(
        reopened.status_history[1].summary.as_deref(),
        Some("Q(0)=1 时形式逆存在")
    );
    let withdrawn = store.withdraw_inquiry_receipt("r-1", "t10").unwrap();
    assert_eq!(withdrawn.withdrawn_at.as_deref(), Some("t10"));
    assert_eq!(store.list_inquiry_receipts().unwrap().len(), 1);
    invariant(
        store
            .resolve_inquiry(&q.inquiry_id, None, "t11")
            .map(|_| ()),
    );
    drop(store);
    cleanup(&directory);
}

#[test]
fn curation_migrates_from_v30_and_keeps_rounds_inside_the_approved_scope() {
    use mathscape_store_sqlite::{
        CurationGrant, CurationItemKind, CurationItemState, CurationMedia, CurationOrigin,
        CurationState, InquiryMode, InquiryStatus, InquiryUpdate, NewCurationItem,
        NewCurationRequest, NewInquiry, curation_media_for_path,
    };

    let directory = test_directory("curation-v31");
    let database = directory.join("catalog.sqlite3");
    drop(SqliteArtifactStore::prepare(&database).unwrap());
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch(
            "DROP TABLE curation_items;
             DROP TABLE curation_requests;
             DROP TABLE curation_grants;
             DROP TABLE hidden_materials;
             DELETE FROM schema_migrations WHERE version IN (31, 32, 33);
             PRAGMA user_version = 30;",
        )
        .unwrap();
    drop(connection);
    assert!(matches!(
        SqliteArtifactStore::open(&database),
        Err(SqliteStoreError::UnsupportedSchemaVersion {
            actual: 30,
            supported: 41
        })
    ));
    let mut store = SqliteArtifactStore::prepare(&database).unwrap();
    let inv = "sandbox:s";
    assert!(store.list_curation_requests(inv).unwrap().is_empty());
    store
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
    let invariant = |result: Result<(), SqliteStoreError>| {
        assert!(
            matches!(result, Err(SqliteStoreError::CurationInvariant(_))),
            "{result:?}"
        )
    };
    let request = |roots: &[&str], urls: &[&str], network: bool| NewCurationRequest {
        inquiry_id: Some("mathscape:inquiry/attn".into()),
        roots: roots.iter().map(|r| (*r).to_owned()).collect(),
        urls: urls.iter().map(|u| (*u).to_owned()).collect(),
        queries: vec![],
        network,
        reason: "找到 notebook 里 scaled dot-product 的实现".into(),
    };
    let create = |store: &mut SqliteArtifactStore, id: &str, input: &NewCurationRequest| {
        store
            .create_curation_request(id, inv, CurationOrigin::Agent, input, "agent:codex", "t1")
            .map(|_| ())
    };
    let abs = |path: &str| -> String {
        if cfg!(windows) {
            format!("C:{path}")
        } else {
            path.to_owned()
        }
    };
    let work_attn = abs("/work/attn");
    let work_attn_slash = abs("/work/attn/");
    let work_attn_a = abs("/work/attn/a.py");
    let work_attn_b = abs("/work/attn/b.py");
    let work_attn_c = abs("/work/attn/c.py");
    let work_attn_md = abs("/work/attn/a.md");
    let fs_root = abs("/");
    let dotdot = abs("/a/../etc");

    invariant(create(&mut store, "c-empty", &request(&[], &[], false)));
    invariant(create(
        &mut store,
        "c-rel",
        &request(&["notes"], &[], false),
    ));
    invariant(create(
        &mut store,
        "c-root",
        &request(&[&fs_root], &[], false),
    ));
    invariant(create(&mut store, "c-up", &request(&[&dotdot], &[], false)));
    invariant(create(
        &mut store,
        "c-net",
        &request(&[], &["https://example.org/post"], false),
    ));
    invariant(create(
        &mut store,
        "c-private",
        &request(&[], &["http://192.168.1.2/x"], true),
    ));
    create(
        &mut store,
        "c-1",
        &request(&[&work_attn_slash, &work_attn], &[], false),
    )
    .unwrap();
    let pending = store.get_curation_request("c-1").unwrap().unwrap();
    assert_eq!(pending.state, CurationState::Pending);
    assert_eq!(pending.roots, vec![work_attn.clone()]);

    // Items only while running, inside the request's limits.
    invariant(store.replace_curation_items("c-1", &[], "t2").map(|_| ()));
    let mut widened = request(&[&work_attn], &["https://example.org/post"], true);
    widened.reason = "x".into();
    let approved = store
        .approve_curation_request("c-1", Some(&widened), 2, 1024, "t2")
        .unwrap();
    assert_eq!(approved.state, CurationState::Approved);
    assert!(approved.network);
    assert_eq!(approved.max_items, Some(2));
    assert_eq!(
        approved.reason,
        "找到 notebook 里 scaled dot-product 的实现"
    );
    invariant(store.decline_curation_request("c-1", "t3").map(|_| ()));
    store
        .set_curation_run_state(
            "c-1",
            CurationState::Running,
            Some("round-9"),
            None,
            None,
            "t3",
        )
        .unwrap();
    let item = |locator: &str, kind| NewCurationItem {
        kind,
        locator: locator.into(),
        media: if kind == CurationItemKind::Url {
            CurationMedia::Web
        } else {
            CurationMedia::Text
        },
        byte_size: Some(10),
        reason: "实现在这里".into(),
        focus: Some(" 第 10–40 行 ".into()),
    };
    invariant(
        store
            .replace_curation_items(
                "c-1",
                &[
                    item(&work_attn_a, CurationItemKind::File),
                    item(&work_attn_b, CurationItemKind::File),
                    item("https://example.org/post", CurationItemKind::Url),
                ],
                "t4",
            )
            .map(|_| ()),
    );
    let items = store
        .replace_curation_items(
            "c-1",
            &[
                item(&work_attn_a, CurationItemKind::File),
                item("https://example.org/post", CurationItemKind::Url),
            ],
            "t4",
        )
        .unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].focus.as_deref(), Some("第 10–40 行"));
    let shelved = mathscape_store_sqlite::ShelvedFile {
        shelf_path: "shelf/attn/a.py".into(),
        media: CurationMedia::Text,
        byte_size: 10,
        sha256: "ab".into(),
        content_type: Some("text/x-python".into()),
        title: None,
    };
    store
        .set_curation_item_shelved(&items[0].item_id, &shelved, "t5")
        .unwrap();
    invariant(store.set_curation_item_shelved(&items[0].item_id, &shelved, "t5"));
    // A new list keeps shelved items and replaces the proposed ones.
    let items = store
        .replace_curation_items("c-1", &[item(&work_attn_c, CurationItemKind::File)], "t6")
        .unwrap();
    assert_eq!(
        items
            .iter()
            .map(|i| (i.locator.as_str(), i.state))
            .collect::<Vec<_>>(),
        vec![
            (work_attn_a.as_str(), CurationItemState::Shelved),
            (work_attn_c.as_str(), CurationItemState::Proposed),
        ]
    );
    // Registering is explicit and once; removing takes it off the shelf.
    store
        .set_curation_item_registered(&items[0].item_id, "mathscape:artifact/sha256/a", "t6")
        .unwrap();
    invariant(store.set_curation_item_registered(&items[0].item_id, "x", "t6"));
    let shelf = store.list_curation_shelf(inv).unwrap();
    assert_eq!(shelf.len(), 1);
    assert_eq!(
        shelf[0].inquiry_id.as_deref(),
        Some("mathscape:inquiry/attn")
    );
    assert_eq!(
        shelf[0].item.artifact_id.as_deref(),
        Some("mathscape:artifact/sha256/a")
    );
    store
        .set_curation_item_failed(&items[1].item_id, "404", "t6")
        .unwrap();
    store
        .set_curation_item_removed(&items[1].item_id, "t6")
        .unwrap();
    invariant(store.set_curation_item_removed(&items[1].item_id, "t6"));
    assert_eq!(
        store
            .get_curation_item(&items[1].item_id)
            .unwrap()
            .unwrap()
            .state,
        CurationItemState::Removed
    );
    // 「移出地图」 is reversible bookkeeping.
    store
        .hide_material("mathscape:artifact/sha256/a", "u", "t6")
        .unwrap();
    store
        .hide_material("mathscape:artifact/sha256/a", "u", "t7")
        .unwrap();
    assert_eq!(store.hidden_materials().unwrap().len(), 1);
    assert!(
        store
            .unhide_material("mathscape:artifact/sha256/a")
            .unwrap()
    );
    assert!(store.hidden_materials().unwrap().is_empty());
    store
        .set_curation_run_state(
            "c-1",
            CurationState::Completed,
            None,
            Some("挑了 2 个文件"),
            None,
            "t7",
        )
        .unwrap();
    invariant(store.set_curation_run_state("c-1", CurationState::Running, None, None, None, "t8"));
    assert_eq!(
        store
            .get_curation_request("c-1")
            .unwrap()
            .unwrap()
            .summary
            .as_deref(),
        Some("挑了 2 个文件")
    );

    // Grants of a question end when it is no longer open.
    store
        .add_curation_grant(&CurationGrant {
            grant_id: "g-1".into(),
            investigation_id: inv.into(),
            inquiry_id: "mathscape:inquiry/attn".into(),
            root: work_attn_slash.clone(),
            network: false,
            granted_at: "t9".into(),
        })
        .unwrap();
    let grants = store.list_curation_grants(inv).unwrap();
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].root, work_attn);
    store
        .update_inquiry(
            &InquiryUpdate {
                inquiry_id: "mathscape:inquiry/attn".into(),
                status: Some(InquiryStatus::Dormant),
                ..Default::default()
            },
            "t10",
        )
        .unwrap();
    assert!(store.list_curation_grants(inv).unwrap().is_empty());

    assert_eq!(
        curation_media_for_path(std::path::Path::new("/a/b.IPYNB")),
        Some(CurationMedia::Text)
    );
    assert_eq!(
        curation_media_for_path(std::path::Path::new("/a/b.pdf")),
        Some(CurationMedia::Pdf)
    );
    assert_eq!(
        curation_media_for_path(std::path::Path::new("/a/b.exe")),
        None
    );

    // Schema 33: structured dossier + index_shelf_path round-trip and inquiry queries.
    use mathscape_store_sqlite::{CurationDossier, DossierFollowUp, DossierSection};
    let req2 = request(&[&work_attn], &[], false);
    store
        .create_curation_request("c-dossier", inv, CurationOrigin::User, &req2, "u", "t11")
        .unwrap();
    store
        .approve_curation_request("c-dossier", None, 10, 1024, "t12")
        .unwrap();
    store
        .set_curation_run_state(
            "c-dossier",
            CurationState::Running,
            Some("r2"),
            None,
            None,
            "t13",
        )
        .unwrap();
    let dossier = CurationDossier {
        premise_note: Some("实测用的是练习集而非测试集".into()),
        sections: vec![DossierSection {
            sub_question: "残差方向如何构造？".into(),
            item_indices: vec![0],
            reading_note: Some("看 t008".into()),
        }],
        gaps: vec!["激活缓存未公开".into()],
        follow_up_questions: vec![DossierFollowUp {
            question: "Gemma 对照实验为何失败？".into(),
            reason: "提供反例对比".into(),
            suggested_scope: Some("https://example.org/gemma".into()),
        }],
    };
    store
        .replace_curation_items_with_dossier(
            "c-dossier",
            &[NewCurationItem {
                kind: CurationItemKind::File,
                locator: work_attn_md,
                media: CurationMedia::Markdown,
                byte_size: Some(42),
                reason: "核心推导".into(),
                focus: Some("## 1".into()),
            }],
            Some(&dossier),
            "t14",
        )
        .unwrap();
    store
        .set_curation_index_shelf_path("c-dossier", Some("shelf/inq-attn/INDEX.md"))
        .unwrap();
    let reloaded = store.get_curation_request("c-dossier").unwrap().unwrap();
    assert_eq!(reloaded.dossier, Some(dossier));
    assert_eq!(
        reloaded.index_shelf_path.as_deref(),
        Some("shelf/inq-attn/INDEX.md")
    );
    assert_eq!(
        store
            .list_curation_requests_for_inquiry("mathscape:inquiry/attn")
            .unwrap()
            .len(),
        2
    );
    assert_eq!(store.list_all_curation_requests().unwrap().len(), 2);

    drop(store);
    cleanup(&directory);
}

#[test]
fn inquiry_mounted_roots_receipt_shelf_refs_and_shelf_search_corpus() {
    use mathscape_domain::DisplayLang;
    use mathscape_store_sqlite::{
        CurationItemKind, CurationMedia, CurationOrigin, CurationState, InquiryMode,
        MountedRootStatus, NewCurationItem, NewCurationRequest, NewInquiry, NewReceipt,
        ReceiptForm, ReceiptSource, ReceiptUpdate, ShelvedFile,
    };

    let directory = test_directory("slice-g-store");
    let database = directory.join("catalog.sqlite3");
    let mut store = SqliteArtifactStore::prepare(&database).unwrap();

    let inquiry = store
        .create_inquiry(
            "mathscape:inquiry/slice-g",
            &NewInquiry {
                text: "Astra 实验如何定位 MLP 循环神经元？".into(),
                refined_text: None,
                mode: InquiryMode::Unblock,
                parent_id: None,
                anchors: vec![],
            },
            "mathscape-desktop-user",
            "2026-12-15T00:00:00Z",
        )
        .unwrap();

    // Mounted root path safety: reject relative, `..`, and system directories.
    assert!(
        store
            .mount_inquiry_root("m-rel", &inquiry.inquiry_id, "relative/path", None, "t1")
            .is_err()
    );
    assert!(
        store
            .mount_inquiry_root(
                "m-dotdot",
                &inquiry.inquiry_id,
                "/work/../secret",
                None,
                "t1"
            )
            .is_err()
    );
    assert!(
        store
            .mount_inquiry_root("m-sys", &inquiry.inquiry_id, "/etc", None, "t1")
            .is_err()
    );
    assert!(
        store
            .mount_inquiry_root("m-sys2", &inquiry.inquiry_id, "/System/Library", None, "t1")
            .is_err()
    );
    assert!(
        store
            .mount_inquiry_root(
                "m-missing",
                "mathscape:inquiry/missing",
                "/work/repo",
                None,
                "t1"
            )
            .is_err()
    );

    // Mount, dedup, detach, and re-activate an identical root path.
    let exp8_repo = if cfg!(windows) {
        "C:/work/exp8_repo"
    } else {
        "/work/exp8_repo"
    };
    let exp8_repo_slash = format!("{exp8_repo}/");
    let mounted = store
        .mount_inquiry_root(
            "m-1",
            &inquiry.inquiry_id,
            &exp8_repo_slash,
            Some("exp8 仓库"),
            "t1",
        )
        .unwrap();
    assert_eq!(mounted.root_path, exp8_repo);
    assert_eq!(mounted.label.as_deref(), Some("exp8 仓库"));
    assert_eq!(mounted.status, MountedRootStatus::Active);

    let dedup = store
        .mount_inquiry_root("m-dup", &inquiry.inquiry_id, exp8_repo, None, "t2")
        .unwrap();
    assert_eq!(dedup.mount_id, "m-1");
    assert_eq!(dedup.label.as_deref(), Some("exp8 仓库"));

    let detached = store.detach_inquiry_root("m-1", "t3").unwrap();
    assert_eq!(detached.status, MountedRootStatus::Detached);
    assert_eq!(detached.detached_at.as_deref(), Some("t3"));
    assert!(
        store
            .list_inquiry_mounted_roots(Some(&inquiry.inquiry_id), false)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        store
            .list_inquiry_mounted_roots(Some(&inquiry.inquiry_id), true)
            .unwrap()
            .len(),
        1
    );

    let reactivated = store
        .mount_inquiry_root(
            "m-2",
            &inquiry.inquiry_id,
            exp8_repo,
            Some("exp8 完整日志"),
            "t4",
        )
        .unwrap();
    assert_eq!(reactivated.mount_id, "m-1");
    assert_eq!(reactivated.status, MountedRootStatus::Active);
    assert_eq!(reactivated.detached_at, None);
    assert_eq!(reactivated.label.as_deref(), Some("exp8 完整日志"));

    // Receipt shelf citations: validation, create, and update.
    assert!(
        store
            .create_inquiry_receipt(
                "rc-bad",
                &NewReceipt {
                    inquiry_id: inquiry.inquiry_id.clone(),
                    form: ReceiptForm::ExplainBack,
                    body: "bad ref".into(),
                    source: ReceiptSource::Typed,
                    covers: vec![],
                    covered_objects: vec![],
                    referenced_shelf_paths: vec!["shelf/../etc/passwd".into()],
                    self_assessment: None,
                },
                "user",
                "t5",
            )
            .is_err()
    );
    assert!(
        store
            .create_inquiry_receipt(
                "rc-bad2",
                &NewReceipt {
                    inquiry_id: inquiry.inquiry_id.clone(),
                    form: ReceiptForm::ExplainBack,
                    body: "bad ref".into(),
                    source: ReceiptSource::Typed,
                    covers: vec![],
                    covered_objects: vec![],
                    referenced_shelf_paths: vec!["notes/a.md".into()],
                    self_assessment: None,
                },
                "user",
                "t5",
            )
            .is_err()
    );
    let receipt = store
        .create_inquiry_receipt(
            "rc-1",
            &NewReceipt {
                inquiry_id: inquiry.inquiry_id.clone(),
                form: ReceiptForm::ExplainBack,
                body: "利用配对残差差找到方向 u 后投影到 MLP 列向量".into(),
                source: ReceiptSource::Typed,
                covers: vec![],
                covered_objects: vec![],
                referenced_shelf_paths: vec![
                    "shelf/inq-slice-g/local/exp8/trajectory.md".into(),
                    "shelf/inq-slice-g/local/exp8/trajectory.md".into(),
                ],
                self_assessment: None,
            },
            "user",
            "t5",
        )
        .unwrap();
    assert_eq!(
        receipt.referenced_shelf_paths,
        vec!["shelf/inq-slice-g/local/exp8/trajectory.md".to_owned()]
    );
    let updated_receipt = store
        .update_inquiry_receipt(
            &ReceiptUpdate {
                receipt_id: "rc-1".into(),
                self_assessment: None,
                referenced_shelf_paths: Some(vec![
                    "shelf/inq-slice-g/INDEX.md".into(),
                    "shelf/inq-slice-g/local/exp8/trajectory.md".into(),
                ]),
                ..Default::default()
            },
            "t6",
        )
        .unwrap();
    assert_eq!(
        updated_receipt.referenced_shelf_paths,
        vec![
            "shelf/inq-slice-g/INDEX.md".to_owned(),
            "shelf/inq-slice-g/local/exp8/trajectory.md".to_owned(),
        ]
    );

    // SearchCorpus shelf_items includes shelved curation items + INDEX.md.
    store
        .create_curation_request(
            "cur-g",
            "workspace:default",
            CurationOrigin::User,
            &NewCurationRequest {
                inquiry_id: Some(inquiry.inquiry_id.clone()),
                roots: vec![exp8_repo.into()],
                urls: vec![],
                queries: vec![],
                network: false,
                reason: "冻结关键日志".into(),
            },
            "user",
            "t7",
        )
        .unwrap();
    store
        .approve_curation_request("cur-g", None, 10, 1024, "t7")
        .unwrap();
    store
        .set_curation_run_state(
            "cur-g",
            CurationState::Running,
            Some("r-g"),
            None,
            None,
            "t7",
        )
        .unwrap();
    let items = store
        .replace_curation_items(
            "cur-g",
            &[NewCurationItem {
                kind: CurationItemKind::File,
                locator: format!("{exp8_repo}/trajectory.md"),
                media: CurationMedia::Markdown,
                byte_size: Some(128),
                reason: "稀疏秩一权重更新公式".into(),
                focus: Some("outer(u, mask64)".into()),
            }],
            "t7",
        )
        .unwrap();
    store
        .set_curation_item_shelved(
            &items[0].item_id,
            &ShelvedFile {
                shelf_path: "shelf/inq-slice-g/local/exp8/trajectory.md".into(),
                media: CurationMedia::Markdown,
                byte_size: 128,
                sha256: "abc123".into(),
                content_type: Some("text/markdown".into()),
                title: Some("exp8 trajectory".into()),
            },
            "t8",
        )
        .unwrap();
    store
        .set_curation_index_shelf_path("cur-g", Some("shelf/inq-slice-g/INDEX.md"))
        .unwrap();

    let corpus = store.read_search_corpus(DisplayLang::Zh).unwrap();
    assert_eq!(corpus.shelf_items.len(), 2);
    let file_row = corpus
        .shelf_items
        .iter()
        .find(|row| row.shelf_path == "shelf/inq-slice-g/local/exp8/trajectory.md")
        .expect("shelved item row");
    assert_eq!(file_row.title, "exp8 trajectory");
    assert_eq!(
        file_row.inquiry_id.as_deref(),
        Some(inquiry.inquiry_id.as_str())
    );
    assert!(!file_row.is_index);
    let idx_row = corpus
        .shelf_items
        .iter()
        .find(|row| row.shelf_path == "shelf/inq-slice-g/INDEX.md")
        .expect("INDEX.md row");
    assert!(idx_row.is_index);
    assert_eq!(idx_row.title, "INDEX.md");

    drop(store);
    cleanup(&directory);
}

#[test]
fn sub_inquiry_two_level_cap_effective_mounts_and_parent_resolution() {
    use mathscape_store_sqlite::{
        InquiryMode, InquiryStatus, InquiryUpdate, NewInquiry, NewReceipt, ReceiptForm,
        ReceiptSource, SelfAssessment,
    };

    let directory = test_directory("sub-inquiry-semantics");
    let database = directory.join("mathscape.sqlite3");
    let mut store = SqliteArtifactStore::prepare(&database).unwrap();

    let parent = store
        .create_inquiry(
            "mathscape:inquiry/parent",
            &NewInquiry {
                text: "补充完整机器视觉项目下的理论基础".into(),
                refined_text: None,
                mode: InquiryMode::Mastery,
                parent_id: None,
                anchors: vec![],
            },
            "mathscape-desktop-user",
            "t1",
        )
        .unwrap();
    let other_top = store
        .create_inquiry(
            "mathscape:inquiry/other-top",
            &NewInquiry {
                text: "另一个顶层问题".into(),
                refined_text: None,
                mode: InquiryMode::Unblock,
                parent_id: None,
                anchors: vec![],
            },
            "mathscape-desktop-user",
            "t2",
        )
        .unwrap();
    let child = store
        .create_inquiry(
            "mathscape:inquiry/child-calib",
            &NewInquiry {
                text: "相机径向畸变标定的投影模型".into(),
                refined_text: None,
                mode: InquiryMode::Unblock,
                parent_id: Some(parent.inquiry_id.clone()),
                anchors: vec![],
            },
            "mathscape-desktop-user",
            "t3",
        )
        .unwrap();
    assert_eq!(child.parent_id.as_deref(), Some(parent.inquiry_id.as_str()));

    // 3-level cap (root -> child -> grandchild): level 3 succeeds, level 4 rejected.
    let grandchild = store
        .create_inquiry(
            "mathscape:inquiry/grandchild",
            &NewInquiry {
                text: "第三层具体数学卡点（有限维前提）".into(),
                refined_text: None,
                mode: InquiryMode::Unblock,
                parent_id: Some(child.inquiry_id.clone()),
                anchors: vec![],
            },
            "mathscape-desktop-user",
            "t4",
        )
        .unwrap();
    assert_eq!(
        grandchild.parent_id.as_deref(),
        Some(child.inquiry_id.as_str())
    );

    let err = store
        .create_inquiry(
            "mathscape:inquiry/great-grandchild",
            &NewInquiry {
                text: "第四层不允许".into(),
                refined_text: None,
                mode: InquiryMode::Unblock,
                parent_id: Some(grandchild.inquiry_id.clone()),
                anchors: vec![],
            },
            "mathscape-desktop-user",
            "t4b",
        )
        .unwrap_err();
    assert!(matches!(err, SqliteStoreError::InquiryInvariant(_)));

    // Reparenting `parent` (height 2 because it owns `grandchild`) under `other_top` exceeds 3 levels.
    let reparent_err = store
        .update_inquiry(
            &InquiryUpdate {
                inquiry_id: parent.inquiry_id.clone(),
                parent_id: Some(Some(other_top.inquiry_id.clone())),
                ..Default::default()
            },
            "t5",
        )
        .unwrap_err();
    assert!(matches!(
        reparent_err,
        SqliteStoreError::InquiryInvariant(_)
    ));

    // D21: child inherits parent's active mounted roots without duplicating identical root_path.
    let repo_dir = directory.join("industrial_capture");
    let extra_dir = directory.join("camera_notes");
    fs::create_dir_all(&repo_dir).unwrap();
    fs::create_dir_all(&extra_dir).unwrap();
    let repo_str = repo_dir.display().to_string();
    let extra_str = extra_dir.display().to_string();
    store
        .mount_inquiry_root(
            "mathscape:mount/parent-repo",
            &parent.inquiry_id,
            &repo_str,
            Some("industrial_capture"),
            "t6",
        )
        .unwrap();
    store
        .mount_inquiry_root(
            "mathscape:mount/child-extra",
            &child.inquiry_id,
            &extra_str,
            Some("camera_notes"),
            "t7",
        )
        .unwrap();
    let effective = store
        .list_effective_inquiry_mounted_roots(&child.inquiry_id)
        .unwrap();
    assert_eq!(effective.len(), 2);
    assert_eq!(effective[0].inquiry_id, child.inquiry_id);
    assert_eq!(effective[1].inquiry_id, parent.inquiry_id);

    // Grandchild inherits mounted roots along the entire ancestor chain (child + root).
    let effective_grand = store
        .list_effective_inquiry_mounted_roots(&grandchild.inquiry_id)
        .unwrap();
    assert_eq!(effective_grand.len(), 2);
    assert_eq!(effective_grand[0].inquiry_id, child.inquiry_id);
    assert_eq!(effective_grand[1].inquiry_id, parent.inquiry_id);

    // D22: parent cannot resolve before child is answered; once child is answered,
    // parent can resolve backed by child's understood receipt, and child's receipt stays guarded.
    assert!(
        store
            .resolve_inquiry(&parent.inquiry_id, Some("过早结项"), "t8")
            .is_err()
    );
    let child_receipt = store
        .create_inquiry_receipt(
            "mathscape:inquiry-receipt/child-r1",
            &NewReceipt {
                inquiry_id: child.inquiry_id.clone(),
                form: ReceiptForm::ExplainBack,
                body: "针孔模型叠加径向畸变 k1/k2，再用 LM 最小化重投影误差。".into(),
                source: ReceiptSource::Typed,
                covers: vec![],
                covered_objects: vec![],
                referenced_shelf_paths: vec![],
                self_assessment: Some(SelfAssessment::Understood),
            },
            "mathscape-desktop-user",
            "t9",
        )
        .unwrap();
    // Child still open -> parent still cannot resolve.
    assert!(
        store
            .resolve_inquiry(&parent.inquiry_id, None, "t10")
            .is_err()
    );

    store
        .resolve_inquiry(&child.inquiry_id, Some("标定推导已通"), "t11")
        .unwrap();
    let resolved_parent = store
        .resolve_inquiry(
            &parent.inquiry_id,
            Some("整体机器视觉核心链路已打通"),
            "t12",
        )
        .unwrap();
    assert_eq!(resolved_parent.status, InquiryStatus::Answered);
    assert_eq!(
        resolved_parent
            .resolution
            .as_ref()
            .expect("parent resolution")
            .receipt_ids,
        vec![child_receipt.receipt_id.clone()]
    );

    // Even if child is reopened, its receipt still backs the answered parent until parent reopens.
    store
        .update_inquiry(
            &InquiryUpdate {
                inquiry_id: child.inquiry_id.clone(),
                status: Some(InquiryStatus::Open),
                ..Default::default()
            },
            "t13",
        )
        .unwrap();
    assert!(
        store
            .withdraw_inquiry_receipt(&child_receipt.receipt_id, "t14")
            .is_err()
    );

    drop(store);
    cleanup(&directory);
}

/// V1 (docs/proposals/expansion-flow-v0.2.md §9): a receipt covers accepted,
/// live map objects only, each pinned to the revision the user confirmed.
/// Older change-set covers can be removed but never added.
#[test]
fn receipts_cover_only_accepted_objects_pinned_to_their_revision() {
    use mathscape_store_sqlite::{
        CoveredObject, InquiryMode, NewInquiry, NewReceipt, ReceiptForm, ReceiptSource,
        ReceiptUpdate,
    };

    let directory = test_directory("receipt-object-covers");
    let database = directory.join("catalog.sqlite3");
    let mut store = SqliteArtifactStore::prepare(&database).unwrap();
    let sql = Connection::open(&database).unwrap();
    let revise = |object: &str, revision: &str, lifecycle: &str| {
        sql.execute(
            "INSERT INTO map_object_revisions
             (object_id, revision_id, schema_version, lifecycle, created_at, created_by, generation_run, payload_json)
             VALUES (?1, ?2, 'test', ?3, 't0', 'test', NULL, '{}')",
            rusqlite::params![object, revision, lifecycle],
        )
        .unwrap();
        sql.execute(
            "INSERT INTO map_objects(object_id, object_shape, entity_kind, current_revision)
             VALUES (?1, 'entity', 'SemanticEntity', ?2)
             ON CONFLICT(object_id) DO UPDATE SET current_revision = excluded.current_revision",
            rusqlite::params![object, revision],
        )
        .unwrap();
    };
    sql.execute_batch("PRAGMA foreign_keys = OFF;").unwrap();
    revise("obj-a", "rev-a1", "active");
    revise("obj-b", "rev-b1", "active");
    revise("obj-old", "rev-o1", "deprecated");

    let q = store
        .create_inquiry(
            "mathscape:inquiry/cover",
            &NewInquiry {
                text: "两本书里的 1/(1-x) 是同一个对象吗？".into(),
                refined_text: None,
                mode: InquiryMode::Mastery,
                parent_id: None,
                anchors: vec![],
            },
            "u",
            "t1",
        )
        .unwrap();
    let typed = |covered: &[&str]| NewReceipt {
        inquiry_id: q.inquiry_id.clone(),
        form: ReceiptForm::ExplainBack,
        body: "形式幂级数不需要收敛。".into(),
        source: ReceiptSource::Typed,
        covers: vec![],
        covered_objects: covered.iter().map(|id| (*id).to_owned()).collect(),
        referenced_shelf_paths: vec![],
        self_assessment: None,
    };
    let refused = |result: Result<_, SqliteStoreError>| {
        assert!(
            matches!(result, Err(SqliteStoreError::InquiryInvariant(_))),
            "{result:?}"
        )
    };
    let pinned = |pairs: &[(&str, &str)]| -> Vec<CoveredObject> {
        pairs
            .iter()
            .map(|(object, revision)| CoveredObject {
                object_id: (*object).into(),
                revision_id: (*revision).into(),
            })
            .collect()
    };

    // Staged (not yet accepted) and retired objects cannot be covered.
    refused(
        store
            .create_inquiry_receipt("r-staged", &typed(&["staged-x"]), "u", "t2")
            .map(|_| ()),
    );
    refused(
        store
            .create_inquiry_receipt("r-old", &typed(&["obj-old"]), "u", "t2")
            .map(|_| ()),
    );
    let receipt = store
        .create_inquiry_receipt("r-1", &typed(&["obj-a", " obj-a "]), "u", "t2")
        .unwrap();
    assert_eq!(receipt.covered_objects, pinned(&[("obj-a", "rev-a1")]));

    // A later edit leaves the pinned revision behind; adding obj-b pins its current one.
    revise("obj-a", "rev-a2", "active");
    let update = |covered: Option<&[&str]>, reconfirm: &[&str]| ReceiptUpdate {
        receipt_id: "r-1".into(),
        covered_objects: covered.map(|ids| ids.iter().map(|id| (*id).to_owned()).collect()),
        reconfirm_objects: reconfirm.iter().map(|id| (*id).to_owned()).collect(),
        ..Default::default()
    };
    let updated = store
        .update_inquiry_receipt(&update(Some(&["obj-a", "obj-b"]), &[]), "t3")
        .unwrap();
    assert_eq!(
        updated.covered_objects,
        pinned(&[("obj-a", "rev-a1"), ("obj-b", "rev-b1")])
    );
    // The user reconfirms obj-a at its current revision.
    let updated = store
        .update_inquiry_receipt(&update(None, &["obj-a"]), "t4")
        .unwrap();
    assert_eq!(
        updated.covered_objects,
        pinned(&[("obj-a", "rev-a2"), ("obj-b", "rev-b1")])
    );
    refused(
        store
            .update_inquiry_receipt(&update(None, &["obj-old"]), "t4")
            .map(|_| ()),
    );

    // A covered object retired later stays listed but cannot be reconfirmed.
    revise("obj-b", "rev-b2", "superseded");
    let kept = store
        .update_inquiry_receipt(&update(Some(&["obj-b", "obj-a"]), &[]), "t5")
        .unwrap();
    assert_eq!(
        kept.covered_objects,
        pinned(&[("obj-b", "rev-b1"), ("obj-a", "rev-a2")])
    );
    refused(
        store
            .update_inquiry_receipt(&update(None, &["obj-b"]), "t5")
            .map(|_| ()),
    );
    let removed = store
        .update_inquiry_receipt(&update(Some(&["obj-a"]), &[]), "t6")
        .unwrap();
    assert_eq!(removed.covered_objects, pinned(&[("obj-a", "rev-a2")]));

    // Legacy change-set covers survive as recorded and can only shrink.
    sql.execute(
        "UPDATE inquiry_receipts SET covers_json = '[\"cs-1\",\"cs-2\"]' WHERE receipt_id = 'r-1'",
        [],
    )
    .unwrap();
    let legacy = |covers: &[&str]| ReceiptUpdate {
        receipt_id: "r-1".into(),
        covers: Some(covers.iter().map(|id| (*id).to_owned()).collect()),
        ..Default::default()
    };
    refused(
        store
            .update_inquiry_receipt(&legacy(&["cs-1", "cs-3"]), "t7")
            .map(|_| ()),
    );
    let shrunk = store
        .update_inquiry_receipt(&legacy(&["cs-2"]), "t7")
        .unwrap();
    assert_eq!(shrunk.covers, vec!["cs-2".to_owned()]);
    assert_eq!(shrunk.covered_objects, pinned(&[("obj-a", "rev-a2")]));
}

#[test]
fn gym_upgrade_is_side_tables_only_and_requires_its_guards() {
    let directory = test_directory("gym-v41");
    let path = directory.join("catalog.sqlite3");
    drop(SqliteArtifactStore::prepare(&path).unwrap());
    let db = Connection::open(&path).unwrap();
    let inquiry = || {
        db.query_row(
            "SELECT sql FROM sqlite_schema WHERE name='inquiries'",
            [],
            |r| r.get::<_, String>(0),
        )
        .unwrap()
    };
    let original = inquiry();
    common::rollback_gym(&db);
    assert!(SqliteArtifactStore::open(&path).is_err());
    SqliteArtifactStore::prepare(&path)
        .unwrap()
        .gym_check_integrity()
        .unwrap();
    assert_eq!(original, inquiry());
    for (kind, n) in [("table", 24), ("index", 7), ("trigger", 45)] {
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM sqlite_schema WHERE type=? AND name GLOB 'gym_*'",
                [kind],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            n
        );
    }
    db.execute_batch("PRAGMA user_version=40;").unwrap();
    drop(SqliteArtifactStore::prepare(&path).unwrap());
    db.execute_batch("DROP INDEX gym_one_live;").unwrap();
    assert!(SqliteArtifactStore::open(&path).is_err());
    drop(db);
    cleanup(&directory);
}
