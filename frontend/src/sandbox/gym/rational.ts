import { isValidExactRationalString } from "./contract";
import type { ExactRationalString } from "./types";

const INPUT = /^([+-]?)(\d{1,120})(?:\/(\d{1,120}))?$/;

/**
 * Learner input to the canonical wire form: reduces fractions, accepts a typographic minus,
 * full-width digits and inner spaces. Returns null for anything that is not an exact integer or fraction.
 */
export function normalizeRationalInput(raw: string): ExactRationalString | null {
  const compact = raw.normalize("NFKC").replace(/[−–]/g, "-").replace(/\s+/g, "");
  const match = INPUT.exec(compact);
  if (!match) return null;
  let numerator = BigInt(match[2]);
  let denominator = BigInt(match[3] ?? "1");
  if (denominator === 0n) return null;
  let a = numerator;
  let b = denominator;
  while (b !== 0n) [a, b] = [b, a % b];
  if (a > 1n) {
    numerator /= a;
    denominator /= a;
  }
  const sign = match[1] === "-" && numerator !== 0n ? "-" : "";
  const text = `${sign}${numerator}${denominator === 1n ? "" : `/${denominator}`}`;
  return isValidExactRationalString(text) ? text : null;
}
