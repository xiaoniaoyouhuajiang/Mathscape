import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import {
  APPROVED_PRODUCT_DEFAULTS,
  GYM_RELEASE_PIN,
  assertReaderSafePayload,
  canonicalJsonStringify,
  findSpoilerKeyPath,
  isValidContentHash,
  isValidExactRationalString,
  isValidSeedU64String,
} from "../../src/sandbox/gym/contract";
import {
  DOMAIN_TASKS,
  type DomainTask,
  type GymPlayView,
  type ReaderPacket,
} from "../../src/sandbox/gym/types";

const REPO_ROOT = resolve(__dirname, "../../..");
const FIXTURES_DIR = resolve(REPO_ROOT, "fixtures/gym");
const DISTRIBUTION_PATH = resolve(
  REPO_ROOT,
  "crates/mathscape-gym/vendor/gym-core/distribution.json",
);

function sha256Raw(buf: Buffer | string): string {
  return `sha256:${createHash("sha256").update(buf).digest("hex")}`;
}

interface FixtureIndexEntry {
  file: string;
  bytes: number;
  sha256: string;
}

interface FixtureIndex {
  protocol: string;
  core_version: string;
  core_sha256: string;
  verifier_sha256: string;
  schema_sha256: string;
  fixtures: FixtureIndexEntry[];
  byte_digest_vectors: {
    utf8_lf: { text: string; bytes: number; sha256: string };
    utf8_crlf: { text: string; bytes: number; sha256: string };
    canonical_u64_boundary: { object: Record<string, unknown>; canonical_sha256: string };
  };
}

describe("gym/1 frontend contract pin and golden fixtures", () => {
  it("matches crates/mathscape-gym vendored distribution.json and fixtures/gym/index.json exactly", () => {
    const dist = JSON.parse(readFileSync(DISTRIBUTION_PATH, "utf8")) as Record<string, unknown>;
    const index = JSON.parse(
      readFileSync(resolve(FIXTURES_DIR, "index.json"), "utf8"),
    ) as FixtureIndex;

    expect(GYM_RELEASE_PIN.protocol).toBe(dist.protocol);
    expect(GYM_RELEASE_PIN.core_name).toBe(dist.name);
    expect(GYM_RELEASE_PIN.core_version).toBe(dist.version);
    expect(GYM_RELEASE_PIN.policy_version).toBe(dist.policy_version);
    expect(GYM_RELEASE_PIN.entry).toBe(dist.entry);
    expect(GYM_RELEASE_PIN.core_sha256).toBe(dist.core_sha256);
    expect(GYM_RELEASE_PIN.verifier_sha256).toBe(dist.verifier_sha256);
    expect(GYM_RELEASE_PIN.schema_sha256).toBe(dist.schema_sha256);
    expect(GYM_RELEASE_PIN.file_count).toBe(dist.file_count);
    expect(GYM_RELEASE_PIN.total_bytes).toBe(dist.total_bytes);

    expect(index.protocol).toBe(GYM_RELEASE_PIN.protocol);
    expect(index.core_version).toBe(GYM_RELEASE_PIN.core_version);
    expect(index.core_sha256).toBe(GYM_RELEASE_PIN.core_sha256);
    expect(index.verifier_sha256).toBe(GYM_RELEASE_PIN.verifier_sha256);
    expect(index.schema_sha256).toBe(GYM_RELEASE_PIN.schema_sha256);

    expect(isValidContentHash(GYM_RELEASE_PIN.core_sha256)).toBe(true);
    expect(isValidContentHash(GYM_RELEASE_PIN.verifier_sha256)).toBe(true);
    expect(isValidContentHash(GYM_RELEASE_PIN.schema_sha256)).toBe(true);
  });

  it("verifies raw-byte SHA-256 of all 10 fixtures plus LF/CRLF and u64::MAX canonical vectors", () => {
    const index = JSON.parse(
      readFileSync(resolve(FIXTURES_DIR, "index.json"), "utf8"),
    ) as FixtureIndex;
    expect(index.fixtures).toHaveLength(10);

    for (const entry of index.fixtures) {
      const raw = readFileSync(resolve(FIXTURES_DIR, entry.file));
      expect(raw.byteLength, entry.file).toBe(entry.bytes);
      expect(sha256Raw(raw), entry.file).toBe(entry.sha256);
    }

    const { utf8_lf, utf8_crlf, canonical_u64_boundary } = index.byte_digest_vectors;
    const lfBuf = Buffer.from(utf8_lf.text, "utf8");
    const crlfBuf = Buffer.from(utf8_crlf.text, "utf8");
    expect(lfBuf.byteLength).toBe(utf8_lf.bytes);
    expect(crlfBuf.byteLength).toBe(utf8_crlf.bytes);
    expect(sha256Raw(lfBuf)).toBe(utf8_lf.sha256);
    expect(sha256Raw(crlfBuf)).toBe(utf8_crlf.sha256);
    expect(utf8_lf.sha256).not.toBe(utf8_crlf.sha256);

    const canonical = canonicalJsonStringify(canonical_u64_boundary.object);
    expect(sha256Raw(Buffer.from(canonical, "utf8"))).toBe(
      canonical_u64_boundary.canonical_sha256,
    );
    expect(isValidSeedU64String(canonical_u64_boundary.object.seed)).toBe(true);
  });

  it("validates anti-spoiler ReaderPacket hygiene across all 6 domains and rejects leaked keys", () => {
    const readerPackets: ReaderPacket[] = [];

    const f2 = JSON.parse(readFileSync(resolve(FIXTURES_DIR, "f2_linear_twin.json"), "utf8"));
    readerPackets.push(f2.reader_packet as ReaderPacket);

    const f3 = JSON.parse(readFileSync(resolve(FIXTURES_DIR, "f3_inequality_d06.json"), "utf8"));
    readerPackets.push(f3.shift_2.reader_packet as ReaderPacket);
    readerPackets.push(f3.shift_3.reader_packet as ReaderPacket);

    const f6 = JSON.parse(readFileSync(resolve(FIXTURES_DIR, "f6_review_5step.json"), "utf8"));
    readerPackets.push(f6.reader_packet as ReaderPacket);

    for (const file of [
      "extra_affine_packet.json",
      "extra_time_packet.json",
      "extra_matrix_packet.json",
    ]) {
      const data = JSON.parse(readFileSync(resolve(FIXTURES_DIR, file), "utf8"));
      readerPackets.push(data.reader_packet as ReaderPacket);
    }

    const duality = JSON.parse(
      readFileSync(resolve(FIXTURES_DIR, "extra_duality_packet.json"), "utf8"),
    );
    readerPackets.push(duality.flow_network_cap_9.reader_packet as ReaderPacket);
    readerPackets.push(duality.quant_arbitrage.reader_packet as ReaderPacket);

    const seenDomains = new Set<DomainTask>();
    for (const packet of readerPackets) {
      expect(() => assertReaderSafePayload(packet)).not.toThrow();
      expect(packet.schema).toBe("gym-reader-packet/1");
      expect(packet.reveal_policy.single_item_feedback).toBe("independent_only");
      expect(packet.reveal_policy.hint_mode).toBe("per_item_1_to_5");
      for (const item of packet.items) {
        expect(item.hint_count).toBe(5);
        expect(item.public.task).toBe(packet.domain_task);
      }
      seenDomains.add(packet.domain_task);
    }

    expect(seenDomains.size).toBe(DOMAIN_TASKS.length);
    for (const task of DOMAIN_TASKS) {
      expect(seenDomains.has(task)).toBe(true);
    }

    // Negative spoiler checks: teacher, certificate, hints, generator_ref must be caught.
    expect(findSpoilerKeyPath({ items: [{ certificate: {} }] })).toBe("$.items[0].certificate");
    expect(findSpoilerKeyPath({ hints: ["level 5 answer"] })).toBe("$.hints");
    expect(findSpoilerKeyPath({ nested: { generator_ref: "builtin:x" } })).toBe(
      "$.nested.generator_ref",
    );
    expect(() => assertReaderSafePayload({ teacher_packet: {} })).toThrow();
  });

  it("enforces exact u64 seed strings, exact canonical rationals, and approved product defaults", () => {
    expect(isValidSeedU64String("0")).toBe(true);
    expect(isValidSeedU64String("18446744073709551615")).toBe(true);
    expect(isValidSeedU64String("18446744073709551616")).toBe(false);
    expect(isValidSeedU64String("01")).toBe(false);
    expect(isValidSeedU64String("-1")).toBe(false);
    expect(isValidSeedU64String(42)).toBe(false);

    expect(isValidExactRationalString("0")).toBe(true);
    expect(isValidExactRationalString("-7/13")).toBe(true);
    expect(isValidExactRationalString("9999999999999999999999999/2")).toBe(true);
    expect(isValidExactRationalString("2/4")).toBe(false);
    expect(isValidExactRationalString("3/1")).toBe(false);
    expect(isValidExactRationalString("0/5")).toBe(false);
    expect(isValidExactRationalString("-0")).toBe(false);
    expect(isValidExactRationalString("1.25")).toBe(false);

    expect(APPROVED_PRODUCT_DEFAULTS).toEqual({
      single_item_feedback_independent_only: true,
      allow_explicit_early_reveal_with_exposure: true,
      research_auto_wake_model_default: false,
      dynamic_isolation_default_enabled: false,
    });

    // Ensure a sample GymPlayView passes the anti-spoiler assertion cleanly.
    const view: GymPlayView = {
      play_id: "play_01",
      packet_handle: "pkt_01",
      rev: 1,
      domain_task: "linear_observation/v1",
      title: "Linear twin",
      experimental: false,
      items: [],
      revealed_blocks: [],
      controls: [],
      prior_exposure: [],
    };
    expect(() => assertReaderSafePayload(view)).not.toThrow();
  });
});
