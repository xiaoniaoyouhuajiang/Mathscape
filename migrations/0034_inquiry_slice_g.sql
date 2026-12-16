BEGIN IMMEDIATE;

INSERT INTO schema_migrations(version, name)
VALUES (34, 'inquiry_slice_g_v1');

-- Problem-level read-only mounted local roots (docs/proposals/inquiry-curation-v0.2.md §4).
-- Mounted roots are granted strictly read-only to focused dialogue and curation rounds;
-- nothing under a mounted root is copied or registered until the user freezes it.
CREATE TABLE inquiry_mounted_roots (
    mount_id TEXT PRIMARY KEY NOT NULL,
    inquiry_id TEXT NOT NULL REFERENCES inquiries(inquiry_id) ON DELETE CASCADE,
    root_path TEXT NOT NULL,
    label TEXT,
    status TEXT NOT NULL CHECK (status IN ('active', 'detached')),
    created_at TEXT NOT NULL,
    detached_at TEXT
) STRICT;

CREATE INDEX inquiry_mounted_roots_by_inquiry
    ON inquiry_mounted_roots(inquiry_id, status, created_at);

-- Shelf paths (`shelf/...`) cited by a demonstration receipt (docs/proposals/inquiry-curation-v0.2.md §6).
ALTER TABLE inquiry_receipts
    ADD COLUMN referenced_shelf_paths_json TEXT NOT NULL DEFAULT '[]'
    CHECK (json_valid(referenced_shelf_paths_json));

PRAGMA user_version = 34;

COMMIT;
