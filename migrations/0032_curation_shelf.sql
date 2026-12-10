BEGIN IMMEDIATE;

INSERT INTO schema_migrations(version, name)
VALUES (32, 'curation_shelf_v1');

-- The curation shelf (docs/proposals/inquiry-curation-v0.1.md §4): proposed
-- items land under `<workspace>/shelf/` as files the agent reads with its own
-- tools; they are not source material. Registering one as source material is
-- a separate, explicit user action (`artifact_id`).
CREATE TABLE curation_items_v2 (
    item_id       TEXT PRIMARY KEY NOT NULL,
    request_id    TEXT NOT NULL REFERENCES curation_requests(request_id) ON DELETE CASCADE,
    ordinal       INTEGER NOT NULL,
    kind          TEXT NOT NULL CHECK (kind IN ('file', 'url')),
    locator       TEXT NOT NULL,
    media         TEXT NOT NULL CHECK (media IN ('markdown', 'pdf', 'text', 'web')),
    byte_size     INTEGER,
    reason        TEXT NOT NULL,
    focus         TEXT,
    state         TEXT NOT NULL CHECK (state IN ('proposed', 'shelved', 'failed', 'removed')),
    shelf_path    TEXT,
    content_type  TEXT,
    sha256        TEXT,
    title         TEXT,
    artifact_id   TEXT,
    registered_at TEXT,
    error         TEXT,
    created_at    TEXT NOT NULL,
    decided_at    TEXT
) STRICT;

-- Items imported before the shelf existed were registered as source material.
INSERT INTO curation_items_v2(item_id, request_id, ordinal, kind, locator, media, byte_size,
    reason, focus, state, artifact_id, registered_at, error, created_at, decided_at)
SELECT item_id, request_id, ordinal, kind, locator, media, byte_size, reason, focus,
    CASE state WHEN 'imported' THEN 'shelved' ELSE state END,
    artifact_id, CASE state WHEN 'imported' THEN decided_at END, error, created_at, decided_at
FROM curation_items;

DROP TABLE curation_items;
ALTER TABLE curation_items_v2 RENAME TO curation_items;
CREATE INDEX idx_curation_items_request ON curation_items(request_id, ordinal);

-- 「移出地图」: materials the user took off the map. The artifact bytes stay
-- (immutable); only the map and the material list leave them out.
CREATE TABLE hidden_materials (
    artifact_id TEXT PRIMARY KEY NOT NULL,
    hidden_at   TEXT NOT NULL,
    hidden_by   TEXT NOT NULL
) STRICT;

PRAGMA user_version = 32;

COMMIT;
