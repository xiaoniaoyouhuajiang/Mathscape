BEGIN IMMEDIATE;

INSERT INTO schema_migrations(version, name)
VALUES (28, 'material_provenance_v1');

-- How a managed material entered the workspace. Kept apart from `artifacts`
-- because identical bytes share one content-addressed artifact while each
-- way they arrived (user import, web extract, agent generated) keeps its own
-- record. `detail_json` is reserved for origin-specific fields.
CREATE TABLE material_provenance (
    provenance_id     TEXT PRIMARY KEY NOT NULL,
    artifact_id       TEXT NOT NULL REFERENCES artifacts(artifact_id) ON DELETE RESTRICT,
    origin            TEXT NOT NULL CHECK (origin IN ('user_import', 'web_extract', 'agent_generated')),
    original_filename TEXT,
    detail_json       TEXT,
    recorded_at       TEXT NOT NULL,
    recorded_by       TEXT NOT NULL
) STRICT;

CREATE INDEX idx_material_provenance_artifact
    ON material_provenance(artifact_id, recorded_at, provenance_id);

PRAGMA user_version = 28;

COMMIT;
