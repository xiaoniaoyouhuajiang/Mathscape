BEGIN IMMEDIATE;

INSERT INTO schema_migrations(version, name)
VALUES (30, 'inquiry_receipts_v1');

-- Status changes of an inquiry (the user's own decisions) and the user's
-- resolution when it is marked answered
-- (docs/proposals/inquiry-anchored-learning-map-v0.1.md §4).
ALTER TABLE inquiries ADD COLUMN status_history_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE inquiries ADD COLUMN resolution_json TEXT;

-- Demonstration receipts: what the user produced to show their understanding
-- of an inquiry. User-owned; the body and source are frozen when the receipt
-- is recorded (a later version is a new receipt). Agents only read them and
-- give listener feedback, which Desktop copies here when that round ends.
CREATE TABLE inquiry_receipts (
    receipt_id              TEXT PRIMARY KEY NOT NULL,
    inquiry_id              TEXT NOT NULL REFERENCES inquiries(inquiry_id) ON DELETE RESTRICT,
    form                    TEXT NOT NULL CHECK (form IN (
                                'explain_back', 'essay', 'note',
                                'worked_example', 'exercise',
                                'ink', 'sage', 'lean')),
    body                    TEXT NOT NULL,
    source_json             TEXT NOT NULL,
    covers_json             TEXT NOT NULL DEFAULT '[]',
    self_assessment         TEXT CHECK (self_assessment IS NULL
                                OR self_assessment IN ('understood', 'partly', 'not_yet')),
    listener_feedback_json  TEXT NOT NULL DEFAULT '[]',
    withdrawn_at            TEXT,
    created_by              TEXT NOT NULL,
    created_at              TEXT NOT NULL,
    updated_at              TEXT NOT NULL
) STRICT;

CREATE INDEX idx_inquiry_receipts_inquiry ON inquiry_receipts(inquiry_id, created_at);

PRAGMA user_version = 30;

COMMIT;
