BEGIN IMMEDIATE;

INSERT INTO schema_migrations(version, name)
VALUES (35, 'receipt_object_covers_v1');

-- Accepted map objects a demonstration receipt covers, each with the revision
-- current when the user confirmed it (docs/proposals/expansion-flow-v0.2.md §9,
-- decision V1). `covers_json` keeps legacy proposal-level covers unchanged.
ALTER TABLE inquiry_receipts
    ADD COLUMN covered_objects_json TEXT NOT NULL DEFAULT '[]'
    CHECK (json_valid(covered_objects_json));

PRAGMA user_version = 35;

COMMIT;
