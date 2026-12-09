BEGIN IMMEDIATE;

INSERT INTO schema_migrations(version, name)
VALUES (29, 'inquiries_v1');

-- Learner-layer questions (docs/proposals/inquiry-anchored-learning-map-v0.1.md §2).
-- User-owned notebook state: never part of `map_objects`, never a map revision.
CREATE TABLE inquiries (
    inquiry_id        TEXT PRIMARY KEY NOT NULL,
    text              TEXT NOT NULL,
    refined_text      TEXT,
    mode              TEXT NOT NULL CHECK (mode IN ('mastery', 'unblock', 'perspective')),
    status            TEXT NOT NULL CHECK (status IN ('open', 'narrowed', 'answered', 'dormant', 'dropped')),
    parent_id         TEXT REFERENCES inquiries(inquiry_id) ON DELETE RESTRICT,
    anchors_json      TEXT NOT NULL DEFAULT '[]',
    mode_history_json TEXT NOT NULL DEFAULT '[]',
    created_by        TEXT NOT NULL,
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL
) STRICT;

CREATE INDEX idx_inquiries_parent ON inquiries(parent_id);

-- Which change set serves which inquiry. `inquiry_id IS NULL` is an
-- exploration record (`serves: "exploration"` or no `serves`) that the user
-- may attach to an inquiry later. Rows with origin `proposal` follow the
-- active version of the change set; `user` rows are the user's attachments.
CREATE TABLE inquiry_links (
    link_id          TEXT PRIMARY KEY NOT NULL,
    change_set_id    TEXT NOT NULL REFERENCES proposed_change_sets(change_set_id) ON DELETE CASCADE,
    investigation_id TEXT NOT NULL,
    inquiry_id       TEXT REFERENCES inquiries(inquiry_id) ON DELETE RESTRICT,
    origin           TEXT NOT NULL CHECK (origin IN ('proposal', 'user')),
    note             TEXT,
    recorded_at      TEXT NOT NULL,
    recorded_by      TEXT NOT NULL
) STRICT;

CREATE UNIQUE INDEX idx_inquiry_links_unique
    ON inquiry_links(change_set_id, ifnull(inquiry_id, ''), origin);
CREATE INDEX idx_inquiry_links_inquiry ON inquiry_links(inquiry_id);

PRAGMA user_version = 29;

COMMIT;
