/// Reconstruct a pre-gym fixture, including the cyclic run/stage FKs.
/// Only called on fresh test catalogs without any gym records.
pub fn rollback_gym(db: &rusqlite::Connection) {
    db.pragma_update(None, "foreign_keys", false).unwrap();
    let tables = db
        .prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name GLOB 'gym_*'")
        .unwrap()
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(tables.len(), 24);
    for table in tables {
        db.execute_batch(&format!("DROP TABLE {table}")).unwrap();
    }
    db.execute_batch("DELETE FROM schema_migrations WHERE version=41; PRAGMA user_version=40;")
        .unwrap();
    db.pragma_update(None, "foreign_keys", true).unwrap();
}
