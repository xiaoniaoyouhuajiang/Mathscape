BEGIN IMMEDIATE;
INSERT INTO schema_migrations(version, name) VALUES (38, 'ink_clip_trays_v1');
CREATE TABLE ink_clip_trays (
    document_id TEXT PRIMARY KEY REFERENCES ink_documents(document_id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK(revision > 0),
    clips_json TEXT NOT NULL CHECK(json_valid(clips_json))
) STRICT;
CREATE TABLE ink_clip_edits (
    document_id TEXT NOT NULL REFERENCES ink_documents(document_id) ON DELETE CASCADE,
    request_id TEXT NOT NULL,
    fingerprint BLOB NOT NULL,
    PRIMARY KEY(document_id, request_id)
) STRICT;
PRAGMA user_version = 38;
COMMIT;
