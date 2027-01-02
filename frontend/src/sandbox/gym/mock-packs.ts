/**
 * Preview packs for 2A, taken verbatim from `fixtures/gym/`. Loaded only in dev and tests
 * (see `resolveGymPlayHost`): these files contain Teacher data.
 */
import type { PacketHandle, ReaderPacket } from "./types";

export interface TeacherFact {
  readonly fact_id: string;
  readonly item_id: string | null;
  readonly value: string;
}

export interface TeacherStage {
  readonly stage_index: number;
  readonly title: string;
  readonly text: string;
  readonly data: Readonly<Record<string, unknown>>;
}

/** The slice of `gym-teacher-packet/1` the preview host needs. Never handed to the UI. */
export interface TeacherSlice {
  readonly items: readonly {
    readonly item_id: string;
    readonly scope: string | null;
    readonly conclusion: Readonly<Record<string, unknown>>;
  }[];
  readonly review: {
    readonly facts: readonly TeacherFact[];
    readonly item_hints: Readonly<Record<string, readonly string[]>>;
    readonly stages: readonly TeacherStage[];
  };
}

export interface PreviewPack {
  readonly handle: PacketHandle;
  readonly reader: ReaderPacket;
  readonly teacher: TeacherSlice;
}

/** The fixture JSON is validated against the Rust contract in `mathscape-gym`; here it is only narrowed. */
function pack(index: number, source: unknown): PreviewPack {
  const { reader_packet, teacher_packet } = source as {
    reader_packet: ReaderPacket;
    teacher_packet: TeacherSlice;
  };
  return { handle: `preview-${index}`, reader: reader_packet, teacher: teacher_packet };
}

export async function loadPreviewPacks(): Promise<PreviewPack[]> {
  const [linear, affine, time, matrix, duality, inequality, triad] = await Promise.all([
    import("../../../../fixtures/gym/f2_linear_twin.json"),
    import("../../../../fixtures/gym/extra_affine_packet.json"),
    import("../../../../fixtures/gym/extra_time_packet.json"),
    import("../../../../fixtures/gym/extra_matrix_packet.json"),
    import("../../../../fixtures/gym/extra_duality_packet.json"),
    import("../../../../fixtures/gym/f3_inequality_d06.json"),
    import("../../../../fixtures/gym/f6_review_5step.json"),
  ]);
  return [
    linear.default,
    affine.default,
    time.default,
    matrix.default,
    duality.default.flow_network_cap_9,
    duality.default.quant_arbitrage,
    inequality.default.shift_2,
    inequality.default.shift_3,
    triad.default,
  ].map((source, index) => pack(index + 1, source));
}
