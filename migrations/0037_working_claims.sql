BEGIN IMMEDIATE;
INSERT INTO schema_migrations(version, name) VALUES (37, 'working_claims_v1');

-- Participatory working claims (C1: docs/proposals/participatory-subgraph-v0.1.md §4).
-- Strictly separate from formal `map_objects`: drafts never touch the formal map.
CREATE TABLE working_claims (
    claim_id TEXT PRIMARY KEY NOT NULL,
    inquiry_id TEXT NOT NULL REFERENCES inquiries(inquiry_id) ON DELETE RESTRICT,
    status TEXT NOT NULL CHECK (status IN (
        'sketching', 'probing', 'agreed_gap', 'converged', 'archived', 'promoted'
    )),
    is_active INTEGER NOT NULL DEFAULT 0 CHECK (is_active IN (0, 1)),
    user_claim TEXT NOT NULL,
    agent_mirror TEXT,
    active_probe TEXT,
    probe_evidence_ref TEXT,
    gap_note TEXT,
    ink_ref_json TEXT CHECK (ink_ref_json IS NULL OR json_valid(ink_ref_json)),
    history_json TEXT NOT NULL CHECK (json_valid(history_json)),
    promoted_change_set_id TEXT,
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;
CREATE INDEX working_claims_by_inquiry ON working_claims(inquiry_id, updated_at DESC);
-- Single-focus invariant: at most one active working claim per inquiry.
CREATE UNIQUE INDEX working_claims_one_active_per_inquiry
    ON working_claims(inquiry_id) WHERE is_active = 1;

PRAGMA user_version = 37;
COMMIT;
