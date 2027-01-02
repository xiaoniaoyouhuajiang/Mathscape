/**
 * Frozen `gym/1` release pin constants and pure runtime contract guards for Frontend 2A/2C.
 *
 * Mirrors `crates/mathscape-gym/src/{pin,digest,types,wire}.rs`.
 */

import type {
  ContentHash,
  ExactRationalString,
  GymProductDefaults,
  GymReleasePin,
  SeedU64String,
} from "./types";

export const GYM_RELEASE_PIN: GymReleasePin = {
  protocol: "gym/1",
  protocol_major: 1,
  core_name: "mathscape-gym-core",
  core_version: "0.1.0",
  policy_version: "gate-a/1",
  entry: "synthesis.gym.worker",
  core_sha256: "sha256:d5ffe175d7e690eaf196f07a3881455f5b91a6394a13799c5f5beeeb5684d8de",
  verifier_sha256: "sha256:50f7d235c2c0b02c0a44ebb57eef992f84b4e67caf60aa45c3e15ff9292128ca",
  schema_sha256: "sha256:9561667ce1bd454924b20944e4aa162242c02969b4a434f247b5a6fa31ad5c1c",
  file_count: 62,
  total_bytes: 511336,
};

export const APPROVED_PRODUCT_DEFAULTS: GymProductDefaults = {
  single_item_feedback_independent_only: true,
  allow_explicit_early_reveal_with_exposure: true,
  research_auto_wake_model_default: false,
  dynamic_isolation_default_enabled: false,
};

/** Keys strictly forbidden anywhere inside Learner-facing payloads (`ReaderPacket` / `GymPlayView`). */
export const FORBIDDEN_READER_KEYS: ReadonlySet<string> = new Set([
  "teacher",
  "teacher_packet",
  "certificate",
  "certificates",
  "proof",
  "proofs",
  "conclusion",
  "conclusions",
  "generator_ref",
  "generator",
  "answer",
  "answer_digest",
  "reference_answer",
  "target_label",
  "verdict",
  "review",
  "hints",
  "progressive_hints",
]);

const CONTENT_HASH_RE = /^sha256:[0-9a-f]{64}$/;
const U64_DEC_RE = /^(?:0|[1-9][0-9]{0,19})$/;
const U64_MAX = 18446744073709551615n;
const SIGNED_INT_RE = /^-?(?:0|[1-9][0-9]*)$/;
const POS_INT_RE = /^[1-9][0-9]*$/;

export function isValidContentHash(value: unknown): value is ContentHash {
  return typeof value === "string" && CONTENT_HASH_RE.test(value);
}

/** Validate a canonical unsigned 64-bit decimal string using BigInt (never JS Number). */
export function isValidSeedU64String(value: unknown): value is SeedU64String {
  if (typeof value !== "string" || !U64_DEC_RE.test(value)) {
    return false;
  }
  const n = BigInt(value);
  return n >= 0n && n <= U64_MAX;
}

function gcdBigInt(a: bigint, b: bigint): bigint {
  let x = a < 0n ? -a : a;
  let y = b < 0n ? -b : b;
  while (y !== 0n) {
    const r = x % y;
    x = y;
    y = r;
  }
  return x;
}

/** Validate a canonical reduced exact rational string (`"p"` or `"p/q"`, `q > 1`, `gcd(|p|, q) == 1`). */
export function isValidExactRationalString(value: unknown): value is ExactRationalString {
  if (typeof value !== "string" || value.length === 0 || value.length > 256) {
    return false;
  }
  const slashIdx = value.indexOf("/");
  if (slashIdx === -1) {
    return value !== "-0" && SIGNED_INT_RE.test(value);
  }
  if (value.indexOf("/", slashIdx + 1) !== -1) {
    return false;
  }
  const numStr = value.slice(0, slashIdx);
  const denStr = value.slice(slashIdx + 1);
  if (
    numStr === "-0" ||
    numStr === "0" ||
    denStr === "1" ||
    !SIGNED_INT_RE.test(numStr) ||
    !POS_INT_RE.test(denStr)
  ) {
    return false;
  }
  return gcdBigInt(BigInt(numStr), BigInt(denStr)) === 1n;
}

/**
 * `ItemPlayState.answer` is a frozen progress flag that shares its name with the forbidden
 * answer key. Only its two enum values pass; any other value under `answer` is a spoiler.
 */
function isAnswerProgressFlag(key: string, value: unknown): boolean {
  return key === "answer" && (value === "unanswered" || value === "submitted");
}

/**
 * Recursively scan a JSON payload for forbidden spoiler keys.
 * Returns the first violating JSONPath, or `null` when clean.
 */
export function findSpoilerKeyPath(value: unknown, path = "$"): string | null {
  if (Array.isArray(value)) {
    for (let i = 0; i < value.length; i += 1) {
      const hit = findSpoilerKeyPath(value[i], `${path}[${i}]`);
      if (hit !== null) {
        return hit;
      }
    }
    return null;
  }
  if (value !== null && typeof value === "object") {
    for (const [k, v] of Object.entries(value as Record<string, unknown>)) {
      const nextPath = `${path}.${k}`;
      if (FORBIDDEN_READER_KEYS.has(k.toLowerCase()) && !isAnswerProgressFlag(k, v)) {
        return nextPath;
      }
      const hit = findSpoilerKeyPath(v, nextPath);
      if (hit !== null) {
        return hit;
      }
    }
  }
  return null;
}

/** Throw if a Learner-facing payload contains any forbidden spoiler key. */
export function assertReaderSafePayload(value: unknown): void {
  const hit = findSpoilerKeyPath(value);
  if (hit !== null) {
    throw new Error(`Forbidden spoiler key in learner payload at ${hit}`);
  }
}

/**
 * Canonical JSON serialization matching Task A's
 * `json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False)`.
 */
export function canonicalJsonStringify(value: unknown): string {
  if (value === null) {
    return "null";
  }
  if (typeof value === "boolean") {
    return value ? "true" : "false";
  }
  if (typeof value === "number") {
    if (!Number.isFinite(value)) {
      throw new Error("Non-finite number forbidden in canonical JSON");
    }
    return JSON.stringify(value);
  }
  if (typeof value === "string") {
    return JSON.stringify(value);
  }
  if (Array.isArray(value)) {
    return `[${value.map((item) => canonicalJsonStringify(item)).join(",")}]`;
  }
  if (typeof value === "object") {
    const obj = value as Record<string, unknown>;
    const keys = Object.keys(obj).sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
    const parts: string[] = [];
    for (const key of keys) {
      const v = obj[key];
      if (v === undefined) {
        continue;
      }
      parts.push(`${JSON.stringify(key)}:${canonicalJsonStringify(v)}`);
    }
    return `{${parts.join(",")}}`;
  }
  throw new Error(`Unsupported value type in canonical JSON: ${typeof value}`);
}
