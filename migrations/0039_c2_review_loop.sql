BEGIN IMMEDIATE;
INSERT INTO schema_migrations(version, name) VALUES (39, 'c2_claim_provenance_and_review_loop_v1');

-- Tracks asynchronous agent review states for accepted map objects after
-- substantive user amendments in R4 (C2 / V7: docs/proposals/participatory-subgraph-v0.1.md §4.5).
-- Strictly review metadata: never mutates `map_objects` payloads or raises `Trust`.
CREATE TABLE map_object_review_states (
    object_id TEXT PRIMARY KEY NOT NULL,
    object_revision TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN (
        'pending_agent_review',
        'agent_confirmed',
        'counterexample_warning'
    )),
    change_set_id TEXT NOT NULL,
    change_set_version INTEGER NOT NULL,
    amended_fields_json TEXT NOT NULL CHECK (json_valid(amended_fields_json)),
    agent_note TEXT,
    counterexample_summary TEXT,
    evidence_ref TEXT,
    suggested_change_set_id TEXT,
    user_acknowledged INTEGER NOT NULL DEFAULT 0 CHECK (user_acknowledged IN (0, 1)),
    acknowledged_at TEXT,
    updated_by TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;

CREATE INDEX map_object_review_states_by_status
    ON map_object_review_states(status, updated_at DESC);

PRAGMA user_version = 39;
COMMIT;
