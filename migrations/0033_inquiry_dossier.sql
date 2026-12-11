BEGIN IMMEDIATE;

INSERT INTO schema_migrations(version, name)
VALUES (33, 'inquiry_dossier_v1');

-- Structured curation dossier (premise calibration, sub-question reading map,
-- known gaps, follow-up questions) and the deterministically rendered
-- `shelf/.../INDEX.md` path (docs/proposals/inquiry-curation-v0.2.md §2).
ALTER TABLE curation_requests ADD COLUMN dossier_json TEXT;
ALTER TABLE curation_requests ADD COLUMN index_shelf_path TEXT;

PRAGMA user_version = 33;

COMMIT;
