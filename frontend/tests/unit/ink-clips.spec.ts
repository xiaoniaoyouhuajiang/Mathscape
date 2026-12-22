import { describe, expect, it } from "vitest";
import {
  buildInkClip,
  computeStrokeBbox,
  extractStrokeColors,
  InkClipTrayStore,
  MAX_INK_CLIPS,
  piTurnPayload,
} from "../../src/ink/clips";
import { appendInk, newDocument, type InkStroke } from "../../src/ink/model";

function makeStroke(id: string, color: string, points: Array<[number, number]>, width = 4): InkStroke {
  return {
    id,
    page_id: "page-1",
    capture_segment_id: "seg-1",
    pointer_type: "pen",
    status: "completed",
    brush: {
      renderer: "perfect-freehand@1.2.3",
      color,
      width,
      smoothing: 0.35,
      streamline: 0.15,
      thinning: 0.4,
      simulate_pressure: false,
    },
    points: points.map(([x, y], index) => ({
      x,
      y,
      t_us: index * 1000,
      pressure: 0.5,
      tilt_x_deg: null,
      tilt_y_deg: null,
      buttons: 1,
    })),
  };
}

class MemoryStorage {
  private readonly data = new Map<string, string>();
  failThumbnailWrite = false;
  getItem(key: string): string | null {
    return this.data.get(key) ?? null;
  }
  setItem(key: string, value: string): void {
    if (this.failThumbnailWrite && value.includes("data:image/")) {
      throw new Error("QuotaExceededError");
    }
    this.data.set(key, value);
  }
}

describe("ink clips model and tray store", () => {
  it("computes padded bounding boxes and deduplicates stroke colors in order", () => {
    const s1 = makeStroke("s1", "#C62828", [[10, 20], [50, 40]], 6);
    const s2 = makeStroke("s2", "#193a66", [[30, 10], [80, 90]], 4);
    const s3 = makeStroke("s3", "#c62828", [[40, 50]], 4);

    expect(computeStrokeBbox([])).toBeUndefined();
    expect(computeStrokeBbox([s1, s2])).toEqual({
      x: 7,
      y: 8,
      width: 75,
      height: 84,
    });
    expect(extractStrokeColors([s1, s2, s3])).toEqual(["#c62828", "#193a66"]);
  });

  it("builds clips with sanitized labels and deduplicates identical captures", () => {
    const storage = new MemoryStorage();
    const store = new InkClipTrayStore("test:clips", storage);
    const s1 = makeStroke("s1", "#193a66", [[10, 10], [40, 30]]);
    const s2 = makeStroke("s2", "#2e7d32", [[20, 20], [60, 50]]);

    const clip1 = buildInkClip({
      documentId: "doc-1",
      documentTitle: "Lemma 2",
      pageId: "page-1",
      pageIndex: 1,
      capturedHeadSeq: 5,
      strokes: [s1, s2],
      label: "  引理\t2  ",
      thumbnailDataUrl: "data:image/png;base64,AAA",
    })!;
    expect(clip1.label).toBe("引理 2");
    expect(clip1.colors).toEqual(["#193a66", "#2e7d32"]);

    const firstAdd = store.add(clip1);
    expect(firstAdd.duplicate).toBe(false);
    expect(store.count()).toBe(1);

    // Same strokes in reversed order at same head_seq should deduplicate and refresh.
    store.setChecked(clip1.clip_id, false);
    expect(store.checkedCount()).toBe(0);

    const clipDup = buildInkClip({
      documentId: "doc-1",
      documentTitle: "Lemma 2",
      pageId: "page-1",
      pageIndex: 1,
      capturedHeadSeq: 5,
      strokes: [s2, s1],
      thumbnailDataUrl: "data:image/png;base64,BBB",
    })!;
    const secondAdd = store.add(clipDup);
    expect(secondAdd.duplicate).toBe(true);
    expect(store.count()).toBe(1);
    expect(store.checkedCount()).toBe(1);
    expect(store.all()[0].thumbnail_data_url).toBe("data:image/png;base64,BBB");

    // Different head_seq is treated as a distinct snapshot clip.
    const clipLater = buildInkClip({
      documentId: "doc-1",
      documentTitle: "Lemma 2",
      pageId: "page-1",
      pageIndex: 1,
      capturedHeadSeq: 6,
      strokes: [s1, s2],
      defaultIndex: store.nextIndex(),
      thumbnailDataUrl: "",
    })!;
    expect(store.add(clipLater).duplicate).toBe(false);
    expect(store.count()).toBe(2);
  });

  it("supports rename, remove, clear, persistence reload, cap eviction, and quota fallback", () => {
    const storage = new MemoryStorage();
    const store = new InkClipTrayStore("test:clips-cap", storage);
    let notifications = 0;
    const unsubscribe = store.subscribe(() => { notifications += 1; });

    for (let i = 0; i < MAX_INK_CLIPS + 3; i++) {
      const stroke = makeStroke(`stroke-${i}`, "#193a66", [[i * 10, 0], [i * 10 + 5, 10]]);
      const clip = buildInkClip({
        documentId: "doc-1",
        documentTitle: "Notes",
        pageId: "page-1",
        pageIndex: 1,
        capturedHeadSeq: i,
        strokes: [stroke],
        label: `Clip ${i}`,
        thumbnailDataUrl: "data:image/png;base64,AAA",
      })!;
      store.add(clip);
    }

    expect(store.count()).toBe(MAX_INK_CLIPS);
    expect(store.all()[0].label).toBe("Clip 3");
    expect(notifications).toBe(MAX_INK_CLIPS + 3);

    const targetId = store.all()[0].clip_id;
    expect(store.rename(targetId, "卡壳处")).toBe(true);
    expect(store.all()[0].label).toBe("卡壳处");

    // Reload from persisted storage.
    const reloaded = new InkClipTrayStore("test:clips-cap", storage);
    expect(reloaded.count()).toBe(MAX_INK_CLIPS);
    expect(reloaded.all()[0].label).toBe("卡壳处");

    // Quota fallback drops thumbnails rather than failing persistence.
    storage.failThumbnailWrite = true;
    const extra = buildInkClip({
      documentId: "doc-2",
      documentTitle: "Notes 2",
      pageId: "page-2",
      pageIndex: 2,
      capturedHeadSeq: 1,
      strokes: [makeStroke("extra", "#c62828", [[0, 0], [10, 10]])],
      label: "Quota clip",
      thumbnailDataUrl: "data:image/png;base64,HUGE",
    })!;
    reloaded.add(extra);
    const reloadedAfterQuota = new InkClipTrayStore("test:clips-cap", storage);
    expect(reloadedAfterQuota.all().at(-1)?.label).toBe("Quota clip");
    expect(reloadedAfterQuota.all().at(-1)?.thumbnail_data_url).toBeUndefined();

    expect(store.remove(targetId)).toBe(true);
    expect(store.count()).toBe(MAX_INK_CLIPS - 1);
    store.clear();
    expect(store.count()).toBe(0);
    unsubscribe();
  });

  it("retains sent clips as unchecked bookmarks, supports clearSent, and evicts sent clips before unsent drafts", () => {
    const storage = new MemoryStorage();
    const store = new InkClipTrayStore("test:clips-sent", storage);

    const addedIds: string[] = [];
    for (let i = 0; i < MAX_INK_CLIPS; i++) {
      const clip = buildInkClip({
        documentId: "doc-1",
        documentTitle: "Notes",
        pageId: "page-1",
        pageIndex: 1,
        capturedHeadSeq: i,
        strokes: [makeStroke(`s-${i}`, "#193a66", [[i * 10, 0], [i * 10 + 5, 10]])],
        label: `Clip ${i}`,
        thumbnailDataUrl: "",
      })!;
      store.add(clip);
      addedIds.push(clip.clip_id);
    }

    // Mark clip #4 as sent (keeps it in tray, unchecks it, records sent_count).
    expect(store.markSent([addedIds[4]], "2026-12-06T04:00:00Z")).toBe(1);
    expect(store.count()).toBe(MAX_INK_CLIPS);
    expect(store.sentCount()).toBe(1);
    expect(store.checkedCount()).toBe(MAX_INK_CLIPS - 1);
    expect(store.all()[4]).toMatchObject({
      label: "Clip 4",
      checked: false,
      last_sent_at: "2026-12-06T04:00:00Z",
      sent_count: 1,
    });

    // Re-marking increments sent_count and persists across reload.
    store.setChecked(addedIds[4], true);
    expect(store.markSent([addedIds[4]], "2026-12-06T04:05:00Z")).toBe(1);
    const reloaded = new InkClipTrayStore("test:clips-sent", storage);
    expect(reloaded.all()[4]).toMatchObject({
      checked: false,
      last_sent_at: "2026-12-06T04:05:00Z",
      sent_count: 2,
    });

    // Adding a 13th clip evicts the sent & unchecked Clip 4 instead of unsent Clip 0!
    const overflow = buildInkClip({
      documentId: "doc-1",
      documentTitle: "Notes",
      pageId: "page-1",
      pageIndex: 1,
      capturedHeadSeq: 99,
      strokes: [makeStroke("s-99", "#c62828", [[0, 0], [10, 10]])],
      label: "Fresh clip",
      thumbnailDataUrl: "",
    })!;
    reloaded.add(overflow);
    expect(reloaded.count()).toBe(MAX_INK_CLIPS);
    const labels = reloaded.all().map(c => c.label);
    expect(labels).toContain("Clip 0");
    expect(labels).not.toContain("Clip 4");
    expect(labels.at(-1)).toBe("Fresh clip");

    // clearSent removes only sent clips and preserves unsent drafts.
    const secondId = reloaded.all()[1].clip_id;
    reloaded.markSent([secondId]);
    expect(reloaded.sentCount()).toBe(1);
    expect(reloaded.clearSent()).toBe(1);
    expect(reloaded.sentCount()).toBe(0);
    expect(reloaded.count()).toBe(MAX_INK_CLIPS - 1);
  });

  it("waits for ink, replays lost acknowledgements and restores the captured version", async () => {
    const doc = newDocument("Proof");
    doc.pages[0].id = "page-1";
    const stroke = makeStroke("s", "#193a66", [[0, 0], [20, 20]]);
    appendInk(doc, { kind: "stroke", stroke });
    const clip = buildInkClip({
      documentId: doc.document_id, documentTitle: doc.title, pageId: stroke.page_id,
      pageIndex: 1, capturedHeadSeq: 1, strokes: [stroke], thumbnailDataUrl: "data:image/png,local",
    })!;
    const storage = new MemoryStorage();
    const pad = new InkClipTrayStore("pad", storage);
    pad.bind(doc, "lease", () => {});
    pad.add(clip);
    await pad.sync(doc, 0, async () => { throw new Error("ink not saved yet"); });
    let requestId = "";
    await expect(pad.sync(doc, 1, async request => {
      requestId = request.request_id;
      expect(JSON.stringify(request)).not.toContain("data:image");
      throw new Error("offline");
    })).rejects.toThrow("offline");
    const reopened = new InkClipTrayStore("pad", storage);
    reopened.bind(doc, "lease", () => {});
    appendInk(doc, { kind: "erase", stroke_ids: ["s"] });
    const ref = {
      clip_id: clip.clip_id, page_id: stroke.page_id, label: "A", created_at: clip.created_at,
      stroke_ids: ["s"], captured_head_seq: 1,
    };
    await reopened.sync(doc, 2, async request => {
      expect(request.request_id).toBe(requestId);
      return {revision: 1, clips: [ref]};
    });
    expect(reopened.syncStatus()).toBe("");
    const desktop = new InkClipTrayStore("desktop", storage);
    desktop.bind(doc, "work", () => {});
    await desktop.sync(doc, 2, async () => ({revision: 1, clips: [ref]}));
    expect(desktop.all()[0].bbox).toEqual(clip.bbox);
    desktop.setChecked(clip.clip_id, false);
    await desktop.sync(doc, 2, async () => ({revision: 2, clips: [{...ref, label: "B"}]}));
    expect(desktop.checked()).toHaveLength(0);
    expect(desktop.all()[0].label).toBe("B");
    expect(reopened.checked()).toHaveLength(1);
    desktop.bind(doc, "other workspace", () => {});
    expect(desktop.count()).toBe(0);
  });

  it("serializes save_as_receipt in piTurnPayload only when explicitly enabled", () => {
    const clip = buildInkClip({
      documentId: "doc-1",
      documentTitle: "Notes",
      pageId: "page-1",
      pageIndex: 1,
      capturedHeadSeq: 7,
      strokes: [makeStroke("s-1", "#193a66", [[0, 0], [20, 20]])],
      label: "推导步骤",
      thumbnailDataUrl: "",
    })!;

    const baseDraft = {
      posture: "feynman_align" as const,
      thread_mode: "continue" as const,
      source_device: "desktop" as const,
      clips: [clip],
      user_note: "请听我讲这一步",
      submitted_at: "2026-12-11T00:00:00Z",
    };

    const plain = piTurnPayload(baseDraft, "doc-1", "req-plain");
    expect("save_as_receipt" in plain).toBe(false);

    const mixed = { ...baseDraft, clips: [clip, { ...clip, captured_head_seq: 9, page_id: "page-2" }] };
    const payload = piTurnPayload(mixed, "doc-1", "req-mixed");
    expect(payload.captured_head_seq).toBe(9);
    expect(payload.clips.map(c => c.captured_head_seq ?? payload.captured_head_seq)).toEqual([7, 9]);
    expect(() => piTurnPayload({ ...mixed, save_as_receipt: true }, "doc-1", "req-invalid")).toThrow();

    const asReceipt = piTurnPayload({ ...baseDraft, save_as_receipt: true }, "doc-1", "req-receipt");
    expect(asReceipt.save_as_receipt).toBe(true);
    expect(asReceipt.clips).toEqual([{ page_id: "page-1", stroke_ids: ["s-1"], label: "推导步骤" }]);
  });
});
