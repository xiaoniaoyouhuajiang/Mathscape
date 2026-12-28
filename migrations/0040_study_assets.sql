BEGIN IMMEDIATE;
INSERT INTO schema_migrations(version, name) VALUES (40, 'study_assets_v1');

-- Batch 4A (docs/proposals/learner-guided-study-v0.1.md §2 第四批 & §3):
-- First-class learner study assets (`dialogue_excerpt`, `sketch`, `math_scene`)
-- and multi-host attachments (`ink_note`, `map_object`, `inquiry`).
-- Strictly learner-layer reference scaffolds (`pi_scaffold`): never mutates
-- `map_objects`, never raises `Trust`, and never replaces learner receipts (R6b).

CREATE TABLE study_assets (
    asset_id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('dialogue_excerpt', 'sketch', 'math_scene')),
    title TEXT NOT NULL,
    summary TEXT NOT NULL DEFAULT '',
    author_attribution TEXT NOT NULL,
    epistemic_role TEXT NOT NULL DEFAULT 'pi_scaffold' CHECK (epistemic_role = 'pi_scaffold'),
    markdown_copy TEXT,
    external_ref_id TEXT,
    source_session_id TEXT,
    source_thread_id TEXT,
    source_round_id TEXT,
    source_speaker TEXT,
    source_content_hash TEXT,
    source_byte_start INTEGER CHECK (source_byte_start IS NULL OR source_byte_start >= 0),
    source_byte_end INTEGER CHECK (source_byte_end IS NULL OR source_byte_end >= 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
) STRICT;

-- One active canonical asset record per persisted workspace sketch/scene.
CREATE UNIQUE INDEX study_assets_active_external_ref
    ON study_assets(kind, external_ref_id)
    WHERE external_ref_id IS NOT NULL AND deleted_at IS NULL;

CREATE INDEX study_assets_active_updated
    ON study_assets(deleted_at, updated_at DESC);

-- Multi-host attachments with context-specific learner notes and host anchors.
-- No FK to map_objects/ink_documents/inquiries: losing a host or deleting a
-- dialogue must never destroy the learner's saved excerpt copy.
CREATE TABLE study_asset_links (
    link_id TEXT PRIMARY KEY NOT NULL,
    asset_id TEXT NOT NULL REFERENCES study_assets(asset_id) ON DELETE CASCADE,
    host_kind TEXT NOT NULL CHECK (host_kind IN ('ink_note', 'map_object', 'inquiry')),
    host_id TEXT NOT NULL,
    reader_note TEXT NOT NULL DEFAULT '',
    host_anchor_json TEXT CHECK (host_anchor_json IS NULL OR json_valid(host_anchor_json)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    removed_at INTEGER
) STRICT;

CREATE INDEX study_asset_links_by_host
    ON study_asset_links(host_kind, host_id, removed_at, created_at);

CREATE INDEX study_asset_links_by_asset
    ON study_asset_links(asset_id, removed_at);

-- Idempotency log so retried requests never produce duplicate excerpts or links.
CREATE TABLE study_asset_writes (
    request_id TEXT PRIMARY KEY NOT NULL,
    operation TEXT NOT NULL,
    result_json TEXT NOT NULL CHECK (json_valid(result_json)),
    created_at INTEGER NOT NULL
) STRICT;

PRAGMA user_version = 40;
COMMIT;
