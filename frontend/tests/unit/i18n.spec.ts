import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, describe, expect, it } from "vitest";
import { errorMessage } from "../../src/core/ipc";
import { EDGE_TYPES, NODE_TYPES, domainKindLabel } from "../../src/graph/taxonomy";
import { DEFAULT_LOCALE, LOCALES, formatDateTime, getLocale, setLocale, t } from "../../src/i18n";
import { applyDomI18n } from "../../src/i18n/dom";
import { en } from "../../src/i18n/en";
import { EP2_META, EP2_SHOTS, EP2_TYPE_NOTES } from "../../src/i18n/tutorial-ep2-copy";
import { zhCN } from "../../src/i18n/zh-CN";
import { pagesLabel } from "../../src/reader/canonical";
import { relationLabel, unitKindLabel, workflowStatusLabel } from "../../src/review/labels";
import { alignmentStatusLabel, debtStatusLabel, semanticKindLabel } from "../../src/semantic/labels";
import { BINDER_ROLE_LABELS, DECLARATION_KIND_LABELS, fieldLabel } from "../../src/semantic/semantic-diff";
import { buildEpisode2Shots } from "../../src/tutorial/episode2";
import type { TutorialProjection } from "../../src/tutorial/projection";
import { TYPE_NOTES, buildTutorialShots, debtAxisLine, relationNote, relationPlain } from "../../src/tutorial/script";

const placeholders = (text: string) => [...text.matchAll(/\{(\w+)\}/g)].map(match => match[1]).sort();
const ep1Projection = JSON.parse(
  readFileSync(resolve(__dirname, "../../../fixtures/emir/fibonacci-two-books/tutorial-projection.json"), "utf8"),
) as TutorialProjection;
const ep2Projection = JSON.parse(
  readFileSync(resolve(__dirname, "../../../fixtures/emir/generating-functions-two-books/tutorial-projection.json"), "utf8"),
) as TutorialProjection;

describe("i18n", () => {
  afterEach(() => setLocale(DEFAULT_LOCALE));

  it("keeps the same keys and placeholders in every dictionary", () => {
    const keys = Object.keys(zhCN).sort();
    for (const messages of Object.values(LOCALES)) {
      expect(Object.keys(messages).sort()).toEqual(keys);
      for (const key of keys) {
        const message = messages[key as keyof typeof zhCN];
        expect(message, key).not.toBe("");
        expect(placeholders(message), key).toEqual(placeholders(zhCN[key as keyof typeof zhCN]));
      }
    }
  });

  it("defaults to zh-CN and switches dictionaries", () => {
    expect(getLocale()).toBe("zh-CN");
    expect(t("theme.toggleTitle", { label: "A" })).toBe("当前主题：A；点击切换");
    setLocale("en");
    expect(t("theme.toggleTitle", { label: "A" })).toBe("Theme: A. Click to switch");
    expect(t("theme.toggleAriaLabel")).toBe(en["theme.toggleAriaLabel"]);
  });

  it("formats dates in the current locale", () => {
    const date = new Date(2026, 0, 2, 3, 4, 5);
    setLocale("en");
    expect(formatDateTime(date)).toBe(date.toLocaleString("en"));
  });

  it("translates errors by stable code and keeps other text", () => {
    expect(errorMessage({ code: "unknown", message: "backend text" })).toBe("发生了未知错误");
    expect(errorMessage("unknown: backend text")).toBe("发生了未知错误");
    expect(errorMessage({ code: "not_in_dictionary", message: "backend text" })).toBe("backend text");
    expect(errorMessage(new Error("proposal_not_found: 提案不存在"))).toBe("proposal_not_found: 提案不存在");
    expect(errorMessage(42)).toBe("发生了未知错误");
  });

  it("does not let Chinese literals in frontend/src grow past the baseline", () => {
    const script = fileURLToPath(new URL("../../scripts/check-i18n-ratchet.mjs", import.meta.url));
    expect(() => execFileSync(process.execPath, [script], { stdio: "pipe" })).not.toThrow();
  });

  it("updates declarative data-i18n DOM attributes on locale switch", async () => {
    const textEl = { dataset: { i18n: "shell.search.button" }, textContent: "" };
    const titleEl = { dataset: { i18nTitle: "shell.help.button" }, title: "" };
    const ariaAttrs: Record<string, string> = {};
    const ariaEl = {
      dataset: { i18nAria: "shell.map.aria" },
      setAttribute: (name: string, value: string) => { ariaAttrs[name] = value; },
    };
    const inputEl = { dataset: { i18nPlaceholder: "search.placeholder" }, placeholder: "" };
    const root = {
      querySelectorAll(selector: string) {
        if (selector === "[data-i18n]") return [textEl];
        if (selector === "[data-i18n-title]") return [titleEl];
        if (selector === "[data-i18n-aria]") return [ariaEl];
        if (selector === "[data-i18n-placeholder]") return [inputEl];
        return [];
      },
    } as unknown as ParentNode;

    applyDomI18n(root);
    expect(textEl.textContent).toBe("搜索");
    expect(titleEl.title).toBe("帮助");
    expect(ariaAttrs["aria-label"]).toBe("数学地图");
    expect(inputEl.placeholder).toContain("搜索手稿");

    await setLocale("en");
    applyDomI18n(root);
    expect(textEl.textContent).toBe("Search");
    expect(titleEl.title).toBe("Help");
    expect(ariaAttrs["aria-label"]).toBe("Math Map");
    expect(inputEl.placeholder).toContain("Search notes");
  });

  it("resolves live labels across graph, review, semantic, reader, and tutorials in both locales", async () => {
    expect(NODE_TYPES.semantic_unit.label).toBe("内容单元");
    expect(EDGE_TYPES.alignment.label).toBe("对齐线（教材内容 → 共享对象）");
    expect(domainKindLabel("DialectScope")).toBe("约定卡");
    expect(workflowStatusLabel("completed")).toBe("完成");
    expect(unitKindLabel("theorem")).toBe("theorem");
    expect(unitKindLabel("definition")).toBe("定义");
    expect(relationLabel("specializes")).toBe("是特例");
    expect(semanticKindLabel("concept")).toBe("概念");
    expect(semanticKindLabel("representation_core")).toBe("表示核");
    expect(semanticKindLabel("mathematical_object")).toBe("数学对象");
    expect(debtStatusLabel("open")).toBe("还欠着");
    expect(alignmentStatusLabel("retrieved_candidate")).toBe("候选");
    expect(DECLARATION_KIND_LABELS.theorem).toBe("定理");
    expect(BINDER_ROLE_LABELS.index).toBe("指标");
    expect(fieldLabel("lost_information")).toBe("对不上的部分");
    expect(pagesLabel({ from: 2, to: 5 })).toBe("第 2–5 页");
    expect(TYPE_NOTES.debt.name).toBe("一笔账");
    expect(relationPlain("expresses")).toBe("说的就是它");
    expect(EP2_META.title).toBe("教程（二）：退化边界与换一种表示");

    await setLocale("en");

    expect(NODE_TYPES.semantic_unit.label).toBe("Content unit");
    expect(EDGE_TYPES.alignment.label).toBe("Alignment (source unit → shared object)");
    expect(domainKindLabel("DialectScope")).toBe("Convention card");
    expect(workflowStatusLabel("completed")).toBe("Completed");
    expect(unitKindLabel("definition")).toBe("Definition");
    expect(relationLabel("specializes")).toBe("Specializes");
    expect(semanticKindLabel("concept")).toBe("Concept");
    expect(semanticKindLabel("representation_core")).toBe("Representation core");
    expect(semanticKindLabel("mathematical_object")).toBe("Mathematical object");
    expect(debtStatusLabel("open")).toBe("Open");
    expect(alignmentStatusLabel("retrieved_candidate")).toBe("Candidate");
    expect(DECLARATION_KIND_LABELS.theorem).toBe("Theorem");
    expect(BINDER_ROLE_LABELS.index).toBe("Index");
    expect(fieldLabel("lost_information")).toBe("Lost / differing details");
    expect(pagesLabel({ from: 2, to: 5 })).toBe("pp. 2–5");
    expect(TYPE_NOTES.debt.name).toBe("Open check");
    expect(relationPlain("expresses")).toBe("Expresses");
    expect(relationNote("overlaps_with").name).toBe('Relation "Overlaps with"');
    expect(debtAxisLine([])).toBe("Open checks on this edge: none");
    expect(EP2_META.title).toContain("Degenerate");
    expect(EP2_TYPE_NOTES.representationCore.name).toBe("Representation core");
    expect(EP2_SHOTS.intro.title).toContain("generating function");

    const ep1En = buildTutorialShots(ep1Projection);
    expect(ep1En).toHaveLength(13);
    expect(ep1En[0].title).toBe("Two books");
    expect(ep1En[11].extra?.kind === "accept" ? ep1En[11].extra.banner : "").toContain("never marks proof status as verified");

    const ep2En = buildEpisode2Shots(ep2Projection);
    expect(ep2En).toHaveLength(10);
    expect(ep2En[0].title).toBe(EP2_SHOTS.intro.title);
    expect(ep2En[9].extra?.kind === "learning" ? ep2En[9].extra.footerNote : "").toContain("formal");
  });
});
