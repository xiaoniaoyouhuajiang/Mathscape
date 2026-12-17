import { describe, expect, it } from "vitest";
import { recoveryAdvice, type RecoveryState } from "../../src/ink/pad-recovery";

function advice(code: string, options: Partial<RecoveryState> = {}) {
  return recoveryAdvice({
    code, document: true, host: "localhost:2453", pending: 0, buffered: 0,
    standby: false, ...options,
  });
}

describe("InkPad recovery actions", () => {
  it.each(["writer_revoked", "credential_expired", "authentication_failed", "document_trashed", "protocol_mismatch"])(
    "protects unacknowledged ink before any other action for %s", code => {
      expect(advice(code, { pending: 2, standby: true }).action).toBe("export");
      expect(advice(code, { pending: 2, document: false }).action).not.toBe("export");
      expect(advice(code).action).toBeUndefined();
    },
  );

  it("gives a different next step when the tablet can receive a desktop push", () => {
    const reason = "writer_revoked";
    const standby = advice(reason, { standby: true });
    expect(standby.title).toBe(advice(reason).title);
    expect(standby.detail).not.toBe(advice(reason).detail);
  });

  it("distinguishes an interrupted connection from a confirmed trust or grant failure", () => {
    const lost = advice("unreachable");
    expect(lost.action).toBe("retry");
    expect(lost.networkHelp).toBe(true);
    expect(lost.title).toContain("localhost:2453");
    expect(lost.title).not.toMatch(/证书|授权/);
    expect(advice("unreachable", { pending: 1 }).action).toBe("export");
    expect(advice("insecure").detail).toContain("不要跳过警告");
    expect(advice("device_busy").action).toBe("retry");
  });

  it("offers export for memory-only changes even when a different error arrives", () => {
    expect(advice("device_busy", { buffered: 2 }).action).toBe("export");
    expect(advice("local_storage_failed").action).toBe("sync");
    expect(advice("storage_boot", { document: false }).action).toBeUndefined();
    expect(advice("sequence_conflict").action).toBe("export");
  });
});
