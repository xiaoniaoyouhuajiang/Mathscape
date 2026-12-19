BEGIN IMMEDIATE;
INSERT INTO schema_migrations(version, name) VALUES (36, 'study_routes_v1');

-- Ordered steps with immutable reading pins form a single revision. No FK to
-- materials: losing access must not delete a learner's steps or attempts.
CREATE TABLE study_routes (
    route_id TEXT PRIMARY KEY NOT NULL,
    inquiry_id TEXT NOT NULL REFERENCES inquiries(inquiry_id) ON DELETE RESTRICT,
    revision INTEGER NOT NULL CHECK (revision > 0),
    goal TEXT NOT NULL,
    steps_json TEXT NOT NULL CHECK (json_valid(steps_json)),
    resume_step_id TEXT
) STRICT;
CREATE INDEX study_routes_by_inquiry ON study_routes(inquiry_id);

-- One successful write per base revision. Only retain a digest for retries.
CREATE TABLE study_route_writes (
    route_id TEXT NOT NULL REFERENCES study_routes(route_id),
    request_id TEXT NOT NULL UNIQUE,
    base_revision INTEGER NOT NULL,
    digest TEXT NOT NULL,
    PRIMARY KEY(route_id, base_revision)
) STRICT;
PRAGMA user_version = 36;
COMMIT;
