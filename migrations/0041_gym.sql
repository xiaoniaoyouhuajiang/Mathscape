-- Gym side tables (schema 41).
-- Existing mathscape.sqlite3. Configure foreign_keys=ON before BEGIN.
-- All times UTC epoch ms. Every *_hash FK is the digest of exact managed bytes.
BEGIN IMMEDIATE;
INSERT INTO schema_migrations(version,name) VALUES (41,'gym_v1');
CREATE TABLE gym_objects(
  hash TEXT PRIMARY KEY CHECK(length(hash)=71 AND substr(hash,1,7)='sha256:' AND substr(hash,8) NOT GLOB '*[^0-9a-f]*'),
  byte_size INTEGER NOT NULL CHECK(byte_size>=0),
  created_ms INTEGER NOT NULL
) STRICT;
CREATE TABLE gym_edges(
  parent_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  relation TEXT NOT NULL, ordinal INTEGER NOT NULL CHECK(ordinal>=0),
  child_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  PRIMARY KEY(parent_hash,relation,ordinal), CHECK(parent_hash<>child_hash)
) STRICT;
CREATE INDEX gym_edge_children ON gym_edges(child_hash);
-- Role and visibility live on references, not on a shared digest.
CREATE TABLE gym_bundles(
  bundle_id TEXT PRIMARY KEY,
  parent_id TEXT REFERENCES gym_bundles(bundle_id),
  manifest_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  scope_id TEXT NOT NULL, inquiry_id TEXT,
  created_ms INTEGER NOT NULL, revoked_ms INTEGER,
  CHECK(parent_id IS NULL OR parent_id<>bundle_id)
) STRICT;
CREATE TABLE gym_items(
  bundle_id TEXT NOT NULL REFERENCES gym_bundles(bundle_id),
  item_id TEXT NOT NULL,
  kind TEXT NOT NULL CHECK(kind IN('exercise','solution','theory','clip','statement','map','hint')),
  locator_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  frozen_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  projection_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  ordinal INTEGER NOT NULL CHECK(ordinal>=0),
  PRIMARY KEY(bundle_id,item_id), UNIQUE(bundle_id,ordinal)
) STRICT;
CREATE TABLE gym_runtimes(
  runtime_hash TEXT PRIMARY KEY REFERENCES gym_objects(hash),
  profile_fingerprint TEXT NOT NULL, protocol TEXT NOT NULL,
  backend TEXT NOT NULL, core_hash TEXT NOT NULL, verifier_hash TEXT NOT NULL,
  recorded_ms INTEGER NOT NULL
) STRICT;
CREATE TABLE gym_generators(
  version_id TEXT PRIMARY KEY, lineage_id TEXT NOT NULL, revision INTEGER NOT NULL CHECK(revision>0),
  parent_version TEXT, domain TEXT NOT NULL,
  kind TEXT NOT NULL CHECK(kind IN('builtin','recipe','python')),
  payload_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  manifest_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  lint TEXT NOT NULL CHECK(lint IN('pending','pass','fail')),
  execution TEXT NOT NULL CHECK(execution IN('staged','builtin','bounded','isolated','blocked','revoked')),
  policy_rev TEXT NOT NULL, created_ms INTEGER NOT NULL,
  UNIQUE(lineage_id,revision), UNIQUE(lineage_id,version_id),
  FOREIGN KEY(lineage_id,parent_version) REFERENCES gym_generators(lineage_id,version_id),
  CHECK(parent_version IS NULL OR parent_version<>version_id),
  CHECK(execution IN('staged','blocked','revoked') OR
    (lint='pass' AND ((kind='builtin' AND execution='builtin') OR
     (kind='recipe' AND execution='bounded') OR (kind='python' AND execution='isolated'))))
) STRICT;
CREATE TABLE gym_stages(
  stage_id TEXT PRIMARY KEY, bundle_id TEXT NOT NULL REFERENCES gym_bundles(bundle_id),
  version_id TEXT NOT NULL REFERENCES gym_generators(version_id),
  purpose TEXT NOT NULL DEFAULT 'experiment' CHECK(purpose IN('experiment','candidate_packet')),
  disposition TEXT NOT NULL CHECK(disposition IN('draft_only','blocked','ready','pending_gate_a')),
  source_run TEXT REFERENCES gym_runs(run_id), source_seq INTEGER,
  parent_stage TEXT REFERENCES gym_stages(stage_id), proposal_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  stage_hash TEXT NOT NULL REFERENCES gym_objects(hash), round_ref TEXT NOT NULL, created_ms INTEGER NOT NULL,
  UNIQUE(stage_id,bundle_id,version_id),
  CHECK((purpose='experiment' AND disposition<>'pending_gate_a') OR
        (purpose='candidate_packet' AND disposition='pending_gate_a' AND source_run IS NOT NULL AND source_seq IS NOT NULL))
) STRICT;
CREATE TABLE gym_runs(
  run_id TEXT PRIMARY KEY, stage_id TEXT NOT NULL, bundle_id TEXT NOT NULL, version_id TEXT NOT NULL,
  runtime_hash TEXT NOT NULL REFERENCES gym_runtimes(runtime_hash),
  parent_run TEXT REFERENCES gym_runs(run_id),
  seed TEXT NOT NULL CHECK(length(seed) BETWEEN 1 AND 20 AND seed NOT GLOB '*[^0-9]*'),
  budget_hash TEXT NOT NULL REFERENCES gym_objects(hash), grant_ref TEXT NOT NULL,
  grant_snapshot_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  reserved_bytes INTEGER NOT NULL DEFAULT 0 CHECK(reserved_bytes>=0),
  elapsed_ms INTEGER NOT NULL DEFAULT 0 CHECK(elapsed_ms>=0),
  state TEXT NOT NULL CHECK(state IN('queued','running','cancel_requested','cancelled','failed','interrupted','succeeded')),
  seq INTEGER NOT NULL DEFAULT 0 CHECK(seq>=0),
  attempted INTEGER NOT NULL DEFAULT 0 CHECK(attempted>=0),
  accepted INTEGER NOT NULL DEFAULT 0 CHECK(accepted>=0 AND accepted<=attempted),
  next_index INTEGER NOT NULL DEFAULT 0 CHECK(next_index>=0),
  checkpoint_hash TEXT REFERENCES gym_objects(hash), report_hash TEXT REFERENCES gym_objects(hash),
  reason TEXT, created_ms INTEGER NOT NULL, updated_ms INTEGER NOT NULL,
  FOREIGN KEY(stage_id,bundle_id,version_id) REFERENCES gym_stages(stage_id,bundle_id,version_id),
  CHECK(state<>'succeeded' OR report_hash IS NOT NULL)
) STRICT;
CREATE INDEX gym_queue ON gym_runs(state,created_ms);
CREATE INDEX gym_runs_bundle ON gym_runs(bundle_id,updated_ms);
CREATE TABLE gym_attempts(
  attempt_id TEXT PRIMARY KEY, run_id TEXT NOT NULL REFERENCES gym_runs(run_id),
  epoch INTEGER NOT NULL CHECK(epoch>0), owner TEXT NOT NULL,
  state TEXT NOT NULL CHECK(state IN('live','cancelled','failed','lost','succeeded')),
  lease_until_ms INTEGER NOT NULL, started_ms INTEGER NOT NULL, ended_ms INTEGER,
  UNIQUE(run_id,epoch), UNIQUE(run_id,attempt_id),
  CHECK((state='live')=(ended_ms IS NULL))
) STRICT;
CREATE UNIQUE INDEX gym_one_live ON gym_attempts(run_id) WHERE state='live';
CREATE TABLE gym_events(
  run_id TEXT NOT NULL REFERENCES gym_runs(run_id), seq INTEGER NOT NULL CHECK(seq>0),
  attempt_id TEXT, kind TEXT NOT NULL, at_ms INTEGER NOT NULL,
  detail_hash TEXT REFERENCES gym_objects(hash),
  PRIMARY KEY(run_id,seq), FOREIGN KEY(run_id,attempt_id) REFERENCES gym_attempts(run_id,attempt_id)
) STRICT;
CREATE TABLE gym_batches(
  run_id TEXT NOT NULL, first_idx INTEGER NOT NULL CHECK(first_idx>=0),
  end_exclusive INTEGER NOT NULL CHECK(end_exclusive>first_idx), attempt_id TEXT NOT NULL,
  cases_hash TEXT NOT NULL REFERENCES gym_objects(hash), checkpoint_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  PRIMARY KEY(run_id,first_idx), FOREIGN KEY(run_id,attempt_id) REFERENCES gym_attempts(run_id,attempt_id)
) STRICT;
CREATE TABLE gym_cases(
  run_id TEXT NOT NULL, idx INTEGER NOT NULL CHECK(idx>=0), batch_start INTEGER NOT NULL,
  structure_key TEXT, outcome TEXT NOT NULL CHECK(outcome IN('accepted','rejected','duplicate','unknown','invalid','unsupported')),
  reason TEXT, certificate_hash TEXT REFERENCES gym_objects(hash),
  PRIMARY KEY(run_id,idx), FOREIGN KEY(run_id,batch_start) REFERENCES gym_batches(run_id,first_idx),
  CHECK(outcome<>'accepted' OR certificate_hash IS NOT NULL)
) STRICT;
CREATE INDEX gym_outcomes ON gym_cases(run_id,outcome,idx);
CREATE TABLE gym_counterexamples(
  counterexample_id TEXT PRIMARY KEY, run_id TEXT NOT NULL, idx INTEGER NOT NULL,
  hypothesis_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  example_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  trace_hash TEXT NOT NULL REFERENCES gym_objects(hash), minimality TEXT NOT NULL CHECK(minimality IN('unchecked','local','proved')),
  FOREIGN KEY(run_id,idx) REFERENCES gym_cases(run_id,idx)
) STRICT;
CREATE TABLE gym_handoffs(
  handoff_id TEXT PRIMARY KEY, run_id TEXT NOT NULL REFERENCES gym_runs(run_id),
  seq INTEGER NOT NULL, round_ref TEXT NOT NULL, model_ref TEXT NOT NULL,
  summary_hash TEXT NOT NULL REFERENCES gym_objects(hash), created_ms INTEGER NOT NULL,
  FOREIGN KEY(run_id,seq) REFERENCES gym_events(run_id,seq)
) STRICT;
CREATE TABLE gym_packets(
  packet_rev TEXT PRIMARY KEY, supersedes TEXT REFERENCES gym_packets(packet_rev),
  nomination_stage TEXT REFERENCES gym_stages(stage_id),
  run_id TEXT REFERENCES gym_runs(run_id), version_id TEXT NOT NULL REFERENCES gym_generators(version_id),
  runtime_hash TEXT NOT NULL REFERENCES gym_runtimes(runtime_hash),
  reader_hash TEXT NOT NULL REFERENCES gym_objects(hash), teacher_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  policy_hash TEXT NOT NULL REFERENCES gym_objects(hash), manifest_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  status TEXT NOT NULL CHECK(status IN('staging','gate_a_verified','withdrawn')),
  created_ms INTEGER NOT NULL, CHECK(reader_hash<>teacher_hash)
) STRICT;
CREATE TABLE gym_gate_a(
  receipt_id TEXT PRIMARY KEY, packet_rev TEXT NOT NULL REFERENCES gym_packets(packet_rev),
  policy_rev TEXT NOT NULL, decision TEXT NOT NULL CHECK(decision IN('pass','fail','withdraw')),
  report_hash TEXT NOT NULL REFERENCES gym_objects(hash), created_ms INTEGER NOT NULL,
  UNIQUE(packet_rev,receipt_id)
) STRICT;
CREATE INDEX gym_a_history ON gym_gate_a(packet_rev,created_ms);
CREATE TABLE gym_families(
  family_rev TEXT PRIMARY KEY, lineage_id TEXT NOT NULL, revision INTEGER NOT NULL CHECK(revision>0),
  parent_rev TEXT REFERENCES gym_families(family_rev), version_id TEXT NOT NULL REFERENCES gym_generators(version_id),
  statement_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  evidence_grade TEXT NOT NULL CHECK(evidence_grade IN('conjecture','finite_checked','family_proof','kernel_checked')),
  status TEXT NOT NULL CHECK(status IN('candidate','reviewing','promoted','withdrawn')),
  created_ms INTEGER NOT NULL, UNIQUE(lineage_id,revision)
) STRICT;
CREATE TABLE gym_family_packets(
  family_rev TEXT NOT NULL REFERENCES gym_families(family_rev),
  packet_rev TEXT NOT NULL, receipt_id TEXT NOT NULL,
  PRIMARY KEY(family_rev,packet_rev),
  FOREIGN KEY(packet_rev,receipt_id) REFERENCES gym_gate_a(packet_rev,receipt_id)
) STRICT;
CREATE TABLE gym_gate_b(
  decision_id TEXT PRIMARY KEY, family_rev TEXT NOT NULL REFERENCES gym_families(family_rev),
  decision TEXT NOT NULL CHECK(decision IN('approve','reject','withdraw')),
  review_ref TEXT NOT NULL, evaluator TEXT NOT NULL, evidence_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  policy_rev TEXT NOT NULL, decision_seq INTEGER NOT NULL DEFAULT 1 CHECK(decision_seq>0),
  created_ms INTEGER NOT NULL, UNIQUE(family_rev,decision_seq)
) STRICT;
CREATE TABLE gym_plays(
  play_id TEXT PRIMARY KEY, packet_rev TEXT NOT NULL, receipt_id TEXT NOT NULL,
  rev INTEGER NOT NULL DEFAULT 0 CHECK(rev>=0),
  learner_key TEXT NOT NULL, exposure_scope TEXT NOT NULL, created_ms INTEGER NOT NULL, closed_ms INTEGER,
  FOREIGN KEY(packet_rev,receipt_id) REFERENCES gym_gate_a(packet_rev,receipt_id)
) STRICT;
CREATE INDEX gym_exposure_history ON gym_plays(learner_key,exposure_scope);
CREATE TABLE gym_answers(
  play_id TEXT NOT NULL REFERENCES gym_plays(play_id), item_id TEXT NOT NULL,
  revision INTEGER NOT NULL CHECK(revision>0),
  form TEXT NOT NULL CHECK(form IN('prediction','ink','both')),
  answer_hash TEXT NOT NULL REFERENCES gym_objects(hash),
  judgment_hash TEXT REFERENCES gym_objects(hash), submitted_ms INTEGER NOT NULL,
  PRIMARY KEY(play_id,item_id,revision)
) STRICT;
-- One record per affected item, even for a group reveal. No raw content in events.
CREATE TABLE gym_exposures(
  play_id TEXT NOT NULL REFERENCES gym_plays(play_id), seq INTEGER NOT NULL CHECK(seq>0),
  item_id TEXT NOT NULL, block_id TEXT NOT NULL, kind TEXT NOT NULL
    CHECK(kind IN('hint','feedback','review','early','research','prior','side_ask')),
  level INTEGER CHECK(level BETWEEN 0 AND 5), at_ms INTEGER NOT NULL,
  PRIMARY KEY(play_id,seq,item_id)
) STRICT;
CREATE TABLE gym_followups(
  followup_id TEXT PRIMARY KEY, first_play TEXT NOT NULL REFERENCES gym_plays(play_id),
  next_play TEXT REFERENCES gym_plays(play_id), due_ms INTEGER NOT NULL,
  evidence_hash TEXT REFERENCES gym_objects(hash), recorded_ms INTEGER
) STRICT;
CREATE TABLE gym_requests(
  scope_id TEXT NOT NULL, operation TEXT NOT NULL, request_id TEXT NOT NULL,
  input_hash TEXT NOT NULL, result_ref TEXT NOT NULL, created_ms INTEGER NOT NULL,
  PRIMARY KEY(scope_id,operation,request_id)
) STRICT;
CREATE TRIGGER gym_family_locked_insert BEFORE INSERT ON gym_family_packets
WHEN (SELECT status FROM gym_families WHERE family_rev=NEW.family_rev)<>'candidate'
BEGIN SELECT RAISE(ABORT,'frozen_members'); END;
CREATE TRIGGER gym_family_locked_delete BEFORE DELETE ON gym_family_packets
WHEN (SELECT status FROM gym_families WHERE family_rev=OLD.family_rev)<>'candidate'
BEGIN SELECT RAISE(ABORT,'frozen_members'); END;
CREATE TRIGGER gym_nomination BEFORE INSERT ON gym_stages
WHEN NEW.purpose='candidate_packet' AND NOT EXISTS(
 SELECT 1 FROM gym_runs r WHERE r.run_id=NEW.source_run AND r.seq=NEW.source_seq AND
 r.bundle_id=NEW.bundle_id AND r.version_id=NEW.version_id AND r.state='succeeded')
BEGIN SELECT RAISE(ABORT,'invalid_nomination'); END;
CREATE TRIGGER gym_run_initial BEFORE INSERT ON gym_runs WHEN NEW.state<>'queued' OR NOT EXISTS(
 SELECT 1 FROM gym_stages s JOIN gym_generators g USING(version_id) JOIN gym_bundles b USING(bundle_id)
 WHERE s.stage_id=NEW.stage_id AND s.purpose='experiment' AND s.disposition='ready'
 AND b.revoked_ms IS NULL AND g.execution IN('builtin','bounded','isolated'))
BEGIN SELECT RAISE(ABORT,'invalid_run_origin'); END;
CREATE TRIGGER gym_run_identity BEFORE UPDATE OF run_id,stage_id,bundle_id,version_id,runtime_hash,parent_run,seed,budget_hash,grant_ref,grant_snapshot_hash,created_ms ON gym_runs
BEGIN SELECT RAISE(ABORT,'immutable_run'); END;
CREATE TRIGGER gym_family_identity BEFORE UPDATE OF family_rev,lineage_id,revision,parent_rev,version_id,statement_hash,evidence_grade,created_ms ON gym_families
BEGIN SELECT RAISE(ABORT,'immutable_family'); END;
CREATE TRIGGER gym_run_edges BEFORE UPDATE OF state ON gym_runs
WHEN OLD.state<>NEW.state AND NOT (
 (OLD.state='queued' AND NEW.state IN('running','cancel_requested','failed')) OR
 (OLD.state='running' AND NEW.state IN('succeeded','failed','interrupted','cancel_requested')) OR
 (OLD.state='cancel_requested' AND NEW.state='cancelled') OR
 (OLD.state='interrupted' AND NEW.state IN('queued','cancel_requested','failed')))
BEGIN SELECT RAISE(ABORT,'invalid_run_transition'); END;
CREATE TRIGGER gym_gen_immutable BEFORE UPDATE OF version_id,lineage_id,revision,parent_version,domain,kind,payload_hash,manifest_hash,created_ms ON gym_generators
BEGIN SELECT RAISE(ABORT,'immutable_generator'); END;
CREATE TRIGGER gym_packet_immutable BEFORE UPDATE OF packet_rev,supersedes,nomination_stage,run_id,version_id,runtime_hash,reader_hash,teacher_hash,policy_hash,manifest_hash,created_ms ON gym_packets
BEGIN SELECT RAISE(ABORT,'immutable_packet'); END;
CREATE TRIGGER gym_a_initial BEFORE INSERT ON gym_packets WHEN NEW.status<>'staging'
BEGIN SELECT RAISE(ABORT,'stage_first'); END;
CREATE TRIGGER gym_a_guard BEFORE UPDATE OF status ON gym_packets WHEN NEW.status<>OLD.status AND NOT (
 (OLD.status='staging' AND NEW.status='gate_a_verified' AND EXISTS(
 SELECT 1 FROM gym_gate_a WHERE packet_rev=NEW.packet_rev AND decision='pass')
 AND NOT EXISTS(SELECT 1 FROM gym_gate_a WHERE packet_rev=NEW.packet_rev AND decision='withdraw'))
 OR NEW.status='withdrawn')
BEGIN SELECT RAISE(ABORT,'missing_gate_a'); END;
CREATE TRIGGER gym_play_guard BEFORE INSERT ON gym_plays WHEN NOT EXISTS(
 SELECT 1 FROM gym_packets p JOIN gym_gate_a a USING(packet_rev)
 WHERE p.packet_rev=NEW.packet_rev AND a.receipt_id=NEW.receipt_id
 AND p.status='gate_a_verified' AND a.decision='pass'
 AND NOT EXISTS(SELECT 1 FROM gym_gate_a x WHERE x.packet_rev=p.packet_rev AND x.decision='withdraw'))
BEGIN SELECT RAISE(ABORT,'unverified_packet'); END;
CREATE TRIGGER gym_b_initial BEFORE INSERT ON gym_families WHEN NEW.status<>'candidate'
BEGIN SELECT RAISE(ABORT,'candidate_first'); END;
CREATE TRIGGER gym_b_guard BEFORE UPDATE OF status ON gym_families
WHEN OLD.status<>NEW.status AND NOT (
 (OLD.status='candidate' AND NEW.status='reviewing') OR
 (OLD.status='reviewing' AND NEW.status='candidate') OR
 (OLD.status='reviewing' AND NEW.status='promoted' AND
 (SELECT decision FROM gym_gate_b WHERE family_rev=NEW.family_rev ORDER BY decision_seq DESC LIMIT 1) IS 'approve' AND
 EXISTS(SELECT 1 FROM gym_family_packets WHERE family_rev=NEW.family_rev) AND NOT EXISTS(
 SELECT 1 FROM gym_family_packets f JOIN gym_packets p USING(packet_rev)
 JOIN gym_gate_a a ON a.receipt_id=f.receipt_id AND a.packet_rev=f.packet_rev
 WHERE f.family_rev=NEW.family_rev AND (p.status<>'gate_a_verified' OR a.decision<>'pass')))
 OR NEW.status='withdrawn')
BEGIN SELECT RAISE(ABORT,'missing_gate_b'); END;
CREATE TRIGGER gym_objects_no_update BEFORE UPDATE ON gym_objects BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_objects_no_delete BEFORE DELETE ON gym_objects BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_edges_no_update BEFORE UPDATE ON gym_edges BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_edges_no_delete BEFORE DELETE ON gym_edges BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_gate_a_no_update BEFORE UPDATE ON gym_gate_a BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_gate_a_no_delete BEFORE DELETE ON gym_gate_a BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_gate_b_no_update BEFORE UPDATE ON gym_gate_b BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_gate_b_no_delete BEFORE DELETE ON gym_gate_b BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_events_no_update BEFORE UPDATE ON gym_events BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_events_no_delete BEFORE DELETE ON gym_events BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_exposures_no_update BEFORE UPDATE ON gym_exposures BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_exposures_no_delete BEFORE DELETE ON gym_exposures BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_batches_no_update BEFORE UPDATE ON gym_batches BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_batches_no_delete BEFORE DELETE ON gym_batches BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_items_no_update BEFORE UPDATE ON gym_items BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_items_no_delete BEFORE DELETE ON gym_items BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_stages_no_update BEFORE UPDATE ON gym_stages BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_stages_no_delete BEFORE DELETE ON gym_stages BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_runtimes_no_update BEFORE UPDATE ON gym_runtimes BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_runtimes_no_delete BEFORE DELETE ON gym_runtimes BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_handoffs_no_update BEFORE UPDATE ON gym_handoffs BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_handoffs_no_delete BEFORE DELETE ON gym_handoffs BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_family_packets_no_update BEFORE UPDATE ON gym_family_packets BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_requests_no_update BEFORE UPDATE ON gym_requests BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_requests_no_delete BEFORE DELETE ON gym_requests BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_cases_no_update BEFORE UPDATE ON gym_cases BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_cases_no_delete BEFORE DELETE ON gym_cases BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_counterexamples_no_update BEFORE UPDATE ON gym_counterexamples BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_counterexamples_no_delete BEFORE DELETE ON gym_counterexamples BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_answers_no_update BEFORE UPDATE ON gym_answers BEGIN SELECT RAISE(ABORT,'append_only'); END;
CREATE TRIGGER gym_answers_no_delete BEFORE DELETE ON gym_answers BEGIN SELECT RAISE(ABORT,'append_only'); END;
PRAGMA user_version=41;
COMMIT;
