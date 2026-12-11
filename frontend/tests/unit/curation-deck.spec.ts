import { describe, expect, it } from "vitest";
import { extractUrlsFromText, lines, shortLocator, type CurationBoard, type CurationItem } from "../../src/curation/api";
import { formatElapsed, historyRequests, shelfItems, visibleRequests } from "../../src/curation/deck";

const request = (id: string, state: CurationBoard["requests"][number]["request"]["state"]) => ({
  request: {
    request_id: id, investigation_id: "sandbox:s", origin: "agent" as const, roots: [], urls: [], queries: [],
    network: false, reason: "x", state, created_at: "t",
  },
  items: [] as CurationItem[],
});

describe("curation deck", () => {
  it("shows open requests always and finished ones until dismissed; never declined ones", () => {
    const board: CurationBoard = {
      requests: [request("p", "pending"), request("r", "running"), request("c", "completed"), request("d", "declined"), request("f", "failed")],
      policy: { network: "allowed", grantScope: "round", maxItems: 30, maxFileBytes: 1 },
    };
    expect(visibleRequests(board, new Set()).map(entry => entry.request.request_id)).toEqual(["p", "r", "c", "f"]);
    expect(visibleRequests(board, new Set(["c", "p"])).map(entry => entry.request.request_id)).toEqual(["p", "r", "f"]);
    expect(visibleRequests(null, new Set())).toEqual([]);
    // History holds what the cards do not show, newest first.
    expect(historyRequests(board, new Set(["c"])).map(entry => entry.request.request_id)).toEqual(["d", "c"]);
  });

  it("lists importable items, short locators and form lines", () => {
    const item = (locator: string, kind: "file" | "url", state: CurationItem["state"]) =>
      ({ item_id: locator, request_id: "r", ordinal: 0, kind, locator, media: "text", reason: "x", state }) as CurationItem;
    expect(shelfItems([item("/a/b.py", "file", "removed"), item("/a/c.py", "file", "failed")]).map(i => i.item_id)).toEqual(["/a/c.py"]);
    expect(shortLocator(item("/Users/demo/notes/attn.py", "file", "proposed"))).toEqual({ name: "attn.py", where: "/Users/demo/notes" });
    expect(shortLocator(item("https://example.org/posts/attention/", "url", "proposed"))).toEqual({ name: "example.org/posts/attention", where: "" });
    expect(lines(" a \n\n b\n")).toEqual(["a", "b"]);
  });

  it("extracts deduplicated URLs from free-form question text and formats elapsed durations", () => {
    expect(extractUrlsFromText("先看 https://astramind.ai/blog/weight-space-programming，以及 (https://arxiv.org/abs/2501.00001)。重复：https://astramind.ai/blog/weight-space-programming"))
      .toEqual([
        "https://astramind.ai/blog/weight-space-programming",
        "https://arxiv.org/abs/2501.00001",
      ]);
    expect(extractUrlsFromText("没有链接的纯数学问题")).toEqual([]);
    expect(formatElapsed(0)).toBe("0s");
    expect(formatElapsed(18.9)).toBe("18s");
    expect(formatElapsed(65)).toBe("1m 05s");
    expect(formatElapsed(125)).toBe("2m 05s");
  });
});
