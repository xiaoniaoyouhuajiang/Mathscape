import { describe, expect, it } from "vitest";
import snapshot from "../../../testdata/ink/p2/snapshot.json";
import { appendInk, isInfinite, parseInkDocument, projectInk } from "../../src/ink/model";
import { layoutOf, paperOf } from "../../src/ink/paper";
import { PageIndex } from "../../src/ink/spatial";

describe("paper, extent and viewport indexing", () => {
  it("keeps sheet identity independent of paper and history navigation", () => {
    const doc = parseInkDocument(structuredClone(snapshot.document));
    const history = projectInk(doc);
    const [a,b] = doc.pages;
    expect(layoutOf(paperOf(doc)).ruling).toBe("lines");
    appendInk(doc, {kind:"layout", color:"#000000", ruling:"dots", intensity:26, spacing:48, adapt:true, grain:true});
    appendInk(doc, {kind:"canvas", page_id:a.id, infinite:true});
    const saved = parseInkDocument(JSON.parse(JSON.stringify(doc)));
    expect(projectInk(saved)).toEqual(history);
    expect(isInfinite(saved,a.id)).toBe(true);
    expect(isInfinite(saved,b.id)).toBe(false);
    expect(paperOf(saved).dark).toBe(true);
    appendInk(saved, {kind:"canvas", page_id:a.id, infinite:false});
    expect(isInfinite(saved,a.id)).toBe(false);
    expect(isInfinite(doc,a.id)).toBe(true);
    expect(() => parseInkDocument({...doc,operations:doc.operations.map(op =>
      op.kind === "layout" ? {...op, spacing:0} : op)})).toThrow();
    expect(() => parseInkDocument({...doc,operations:doc.operations.map(op =>
      op.kind === "canvas" ? {...op, page_id:"missing"} : op)})).toThrow();
  });

  it("deduplicates cross-cell strokes in paint order and bounds work on wide queries", () => {
    const source = projectInk(parseInkDocument(structuredClone(snapshot.document))).visible[0];
    const line = (id:string, x:number, end:number) => ({...source,id,points:[
      {...source.points[0],x,y:-320}, {...source.points[0],x:end,y:-320}
    ]});
    const index = new PageIndex([line("right",3,340),line("left",-324,-2),line("far",10000,10321)]);
    index.append(line("wide",-900000,900000));
    const area = {minX:-321,maxX:321,minY:-327,maxY:-310};
    expect(index.query(area).map(s=>s.id)).toEqual(["right","left","wide"]);
    expect(index.query({...area,minY:20,maxY:40})).toEqual([]);
    expect(index.query({...area,minX:-1e6,maxX:1e6})).toHaveLength(4);
  });
});
