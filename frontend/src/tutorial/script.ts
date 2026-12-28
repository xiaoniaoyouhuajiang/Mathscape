/**
 * 教程「两本书讲的是不是同一个东西？」的 13 镜（分镜见
 * fixtures/emir/fibonacci-two-books/tutorial-storyboard.md）。
 *
 * 纯函数：每一镜的文字都从只读投影里读（真实），或由投影里的对象算出来
 * （派生）；只有“反馈给 agent”按钮和“点接受”两处是演示。全片不出现
 * “平移 / 错开 / 滑动”这类说法：动的只是恒等式的编号 n（第几条）。
 *
 * 面向软件用户：只用地图上真实的节点类型和说法；两本书用书名，简称
 * 「星港」「灯塔」。卡片文字是 Markdown + TeX（`$…$`），由播放器渲染。
 */
import { LOCALES, t, type MessageKey } from "../i18n";
import { debtStatusLabel, relationLabel } from "../semantic/labels";
import { formatMergedUnitDetail, materialSummary, mergeLearningUnits, stripEntityTypePrefix } from "../semantic/learning-view";
import type { TutorialProjection } from "./projection";
import { graphLabel, payloadOf } from "./projection";

export type Provenance = string;

/** mathlib 的维基百科说明：维基百科没有单独的 mathlib 词条（Mathlib 重定向到这一节）。 */
export const MATHLIB_WIKI_URL = "https://en.wikipedia.org/wiki/Lean_(proof_assistant)#Libraries";

/** 说明页里的一条类型说明：类型名 + 系统里的类型代码 + 白话含义。 */
export interface TypeNote {
  name: string;
  code: string;
  plain: string;
}

/** 学习标签第一次出现时的说明。 */
export interface TagNote {
  tag: string;
  text: string;
}

/** 镜 2：两份材料里的原文片段（Markdown + TeX 原文，播放器渲染）。 */
export interface MaterialsPanel {
  kind: "materials";
  items: Array<{ file: string; book: string; markdown: string }>;
}

/** 镜 6：按项下标 k 对齐的数表。 */
export interface SequenceTable {
  kind: "sequence";
  ks: number[];
  rows: Array<{ label: string; cells: Array<number | null> }>;
  note: string;
}

/** 镜 7：两条 Cassini 公式 + “第几条”编号牌对照（数列行不动，只有灯塔的编号牌右移一格）。 */
export interface NumberingTable {
  kind: "numbering";
  formulas: Array<{ book: string; range: string; tex: string }>;
  explain: string[];
  sequenceNote: string;
  shared: Array<{ n: number; text: string }>;
  yi: Array<{ n: number; text: string; matches: number }>;
  missing: { n: number; text: string; note: string };
  shift: number;
}

/** 镜 9：对齐线的修订：v1 → 反馈给 agent → v2。 */
export interface RevisionPanel {
  kind: "revision";
  v1: { relation: string; plain: string; note: string };
  feedback: string;
  v2: { relation: string; plain: string; lost: string; note: string };
  why: string;
}

/** 镜 12：接受 ≠ 证明。 */
export interface AcceptPanel {
  kind: "accept";
  banner: string;
  badge: string;
  axes: string[];
  button: string;
}

/** 镜 13：回顾：读灯塔时的学习视图。 */
export interface LearningPanel {
  kind: "learning";
  units: Array<{ title: string; label: string; detail: string; note?: string; focus: string[] }>;
  conventions: Array<{ text: string; focus: string[] }>;
  summary: string;
  summaryFocus: string[];
  footerNote?: string;
}

/** 第 2 集镜 3：约定卡里的局部符号表对照。 */
export interface SymbolTablePanel {
  kind: "symbols";
  scopes: Array<{
    scopeLocal: string;
    title: string;
    conventions: string[];
    rows: Array<{ symbol: string; role: string; domain: string; meaning: string }>;
  }>;
}

/** 第 2 集镜 4/5：表示核与两条表示绑定对照。 */
export interface BindingComparePanel {
  kind: "bindings";
  coreTitle: string;
  carrier: string;
  operations: string[];
  items: Array<{
    bindingLocal: string;
    book: string;
    mapLabel: string;
    mappings: Array<{ symbol: string; targetExpr: string; note: string }>;
    adaptations: string[];
    lost: string[];
    debt?: string;
  }>;
}

/** 第 2 集镜 6/9：内聚多分支、守卫划分与显式排除边界面板。 */
export interface BranchesPanel {
  kind: "branches";
  partitionNote?: string;
  branches: Array<{
    branchId: string;
    label: string;
    guardPredicate: string;
    guardLabel: string;
    conclusion: string;
    isDegenerate: boolean;
  }>;
  exclusions: Array<{
    kindLabel: string;
    caseText: string;
    reason: string;
  }>;
  evaluations?: Array<{ label: string; formula: string; note: string }>;
}

export type ShotExtra =
  | MaterialsPanel
  | SequenceTable
  | NumberingTable
  | RevisionPanel
  | AcceptPanel
  | LearningPanel
  | SymbolTablePanel
  | BindingComparePanel
  | BranchesPanel;

export interface TutorialShot {
  id: string;
  title: string;
  seconds: number;
  provenance: Provenance[];
  /** 本镜新出现在地图上的对象（夹具 local_ref，或 artifact:<key>、derived:<key>）。 */
  reveal: string[];
  /** 本镜高亮的对象。 */
  focus: string[];
  /** 回顾镜：别的材料里见过的内容单元，绿色描边。 */
  seen?: string[];
  /** 回顾镜：新的内容单元，黄色描边。 */
  fresh?: string[];
  /** 一并点亮并收入镜头、但不展开成长标签的对象（约定卡、账、见过的共享对象）。 */
  accent?: string[];
  /** 本镜图例下的补充说明（例如回顾镜的绿/黄框）。 */
  legendNote?: string;
  caption: string;
  narration: string;
  card: { title: string; lines: string[] };
  /** 说明页：本镜第一次出现（或重点讲）的类型。 */
  types: TypeNote[];
  /** 本镜第一次出现的学习标签。 */
  tags?: TagNote[];
  extra?: ShotExtra;
}

const str = (value: unknown): string => (typeof value === "string" ? value : "");
const list = (value: unknown): Record<string, unknown>[] =>
  Array.isArray(value) ? (value as Record<string, unknown>[]) : [];
const record = (value: unknown): Record<string, unknown> =>
  value && typeof value === "object" ? (value as Record<string, unknown>) : {};

/** F_k（F₀ = 0, F₁ = 1）。 */
export function fib(k: number): number {
  let [a, b] = [0, 1];
  for (let i = 0; i < k; i++) [a, b] = [b, a + b];
  return a;
}

const cassiniShared = (n: number) => fib(n + 1) * fib(n - 1) - fib(n) ** 2;
const cassiniYi = (n: number) => fib(n) * fib(n + 2) - fib(n + 1) ** 2;

/** 对齐关系的白话：地图上那三种用同一份模板（说的就是它 / 特例 / 部分重合），其余用对照表。 */
export function relationPlain(relation: string): string {
  switch (relation) {
    case "expresses": return t("semantic.plainAlign.expresses");
    case "specializes": return t("semantic.plainAlign.specializes");
    case "generalizes": return t("semantic.plainAlign.generalizes");
    case "overlaps_with": return t("semantic.plainAlign.overlaps_with");
    default: return relationLabel(relation);
  }
}

const TYPE_NOTE_SPECS = {
  material: { nameKey: "tutorial.type.material.name", code: "SourceArtifact", plainKey: "tutorial.type.material.plain" },
  span: { nameKey: "tutorial.type.span.name", code: "SourceSpan", plainKey: "tutorial.type.span.plain" },
  unit: { nameKey: "tutorial.type.unit.name", code: "SourceSemanticUnit", plainKey: "tutorial.type.unit.plain" },
  derived: { nameKey: "tutorial.type.derived.name", code: "derived_from", plainKey: "tutorial.type.derived.plain" },
  relation: { nameKey: "tutorial.type.relation.name", code: "SourceUnitRelation", plainKey: "tutorial.type.relation.plain" },
  concept: { nameKey: "tutorial.type.concept.name", code: "concept", plainKey: "tutorial.type.concept.plain" },
  alignment: { nameKey: "tutorial.type.alignment.name", code: "Alignment", plainKey: "tutorial.type.alignment.plain" },
  declaration: { nameKey: "tutorial.type.declaration.name", code: "declaration", plainKey: "tutorial.type.declaration.plain" },
  theory: { nameKey: "tutorial.type.theory.name", code: "theory", plainKey: "tutorial.type.theory.plain" },
  dialect: { nameKey: "tutorial.type.dialect.name", code: "DialectScope", plainKey: "tutorial.type.dialect.plain" },
  problem: { nameKey: "tutorial.type.problem.name", code: "problem_schema", plainKey: "tutorial.type.problem.plain" },
  debt: { nameKey: "tutorial.type.debt.name", code: "Debt", plainKey: "tutorial.type.debt.plain" },
  trust: { nameKey: "tutorial.type.trust.name", code: "TrustRecord", plainKey: "tutorial.type.trust.plain" },
} as const satisfies Record<string, { nameKey: MessageKey; code: string; plainKey: MessageKey }>;

type TypeNoteKey = keyof typeof TYPE_NOTE_SPECS;

/** 地图上的节点类型名（说明页、地图标注、图例共用；随当前语言动态解析）。 */
export const TYPE_NOTES: Record<TypeNoteKey, TypeNote> = (() => {
  const out = {} as Record<TypeNoteKey, TypeNote>;
  for (const key of Object.keys(TYPE_NOTE_SPECS) as TypeNoteKey[]) {
    const spec = TYPE_NOTE_SPECS[key];
    Object.defineProperty(out, key, {
      enumerable: true,
      get: (): TypeNote => ({ name: t(spec.nameKey), code: spec.code, plain: t(spec.plainKey) }),
    });
  }
  return out;
})();

const RELATION_MEANING_KEYS: Record<string, MessageKey> = {
  expresses: "tutorial.rel.expresses",
  overlaps_with: "tutorial.rel.overlaps_with",
  specializes: "tutorial.rel.specializes",
  definitionally_equivalent: "tutorial.rel.definitionally_equivalent",
  logically_equivalent: "tutorial.rel.logically_equivalent",
};

/** 说明页里的对齐关系类型：类型代码 + 地图上的白话 + 一句解释。 */
export const relationNote = (relation: string): TypeNote => {
  const meaningKey = RELATION_MEANING_KEYS[relation];
  return {
    name: t("tutorial.rel.noteName", { plain: relationPlain(relation) }),
    code: relation,
    plain: meaningKey ? t(meaningKey) : relationPlain(relation),
  };
};

function convention(projection: TutorialProjection, scope: string, key: string): string {
  const found = list(payloadOf(projection, scope).conventions).find((c) => c.key === key);
  return str(found?.text);
}

function lost(projection: TutorialProjection, alignment: string): { short: string; claim: string } {
  const first = list(payloadOf(projection, alignment).lost_information)[0] ?? {};
  return { short: str(first.short), claim: str(first.claim) };
}

function shiftOf(projection: TutorialProjection, alignment: string): number {
  // 灯塔的第 n 条 ＝ 共享的第 n+1 条：编号牌右移的格数。
  const map = list(payloadOf(projection, alignment).parameter_map)[0];
  const match = /n\s*\+\s*(\d+)/.exec(str(map?.map));
  return match ? Number(match[1]) : 0;
}

/** 去掉标签前的类型前缀（“概念：”“精确说法：”……），地图上类型另起一行标注。 */
export function stripTypePrefix(label: string): string {
  return stripEntityTypePrefix(label);
}

/** 挂在某条对齐线上、状态为还欠着的账。shortLabel 取义务原文在第一个冒号前的短名。 */
export function debtsAttachedTo(
  objects: Record<string, { payload: Record<string, unknown> }>,
  alignmentId: string,
): Array<{ key: string; obligation: string; status: string; shortLabel: string }> {
  return Object.entries(objects).flatMap(([key, object]) => {
    if (object.payload.attached_to !== alignmentId) return [];
    const obligation = typeof object.payload.obligation === "string" ? object.payload.obligation : "";
    const status = typeof object.payload.status === "string" ? object.payload.status : "";
    if (status && status !== "open") return [];
    const colon = obligation.search(/[:\uFF1A]/);
    const shortLabel = (colon >= 0 ? obligation.slice(0, colon) : obligation).trim();
    return [{ key, obligation, status, shortLabel }];
  });
}

/** 接受面板上“这条线上的账”这一行，由挂在该对齐线上的未还清账推导，不写死笔数。 */
export function debtAxisLine(debts: Array<{ shortLabel: string }>): string {
  if (!debts.length) return t("tutorial.debtAxis.none");
  const listText = debts.map((debt) => debt.shortLabel).filter(Boolean).join(t("review.sep.list"));
  const detail = listText ? t("semantic.feedback.detailParen", { detail: listText }) : "";
  return t("tutorial.debtAxis.open", { count: debts.length, detail });
}

function localOf(projection: TutorialProjection, id: string): string | undefined {
  return Object.entries(projection.refs).find(([, value]) => value === id)?.[0];
}

function hintLocalFor(projection: TutorialProjection, unitLocal: string | undefined): string | undefined {
  if (!unitLocal?.endsWith(".ex")) return undefined;
  const hint = unitLocal.replace(/\.ex$/, ".hint");
  return projection.refs[hint] ? hint : undefined;
}

export function buildTutorialShots(projection: TutorialProjection): TutorialShot[] {
  const label = (local: string) => graphLabel(projection, local);
  const fibDef = payloadOf(projection, "e.fib_def");
  const baseline = record(fibDef.mathlib_baseline);
  const declaration = record(fibDef.declaration);
  const binder = list(declaration.binders)[0] ?? {};
  const definiens = str(record(declaration.definiens).text);
  const yiDefLost = lost(projection, "a.yi.def");
  const yiThmLost = lost(projection, "a.yi.thm");
  const shift = shiftOf(projection, "a.yi.thm");
  const jiaArtifact = projection.artifacts.jia;
  const yiArtifact = projection.artifacts.yi;
  const fileOf = (artifact: string) =>
    projection.graph.nodes.find((node) => node.domain_id === artifact && node.element_kind === "entity")?.label ?? "";
  const jiaFile = fileOf(jiaArtifact);
  const yiFile = fileOf(yiArtifact);
  const yiMaterial = projection.learning.materials.find((m) => m.artifact_id === yiArtifact);
  const seenFib = yiMaterial?.units.find((unit) => unit.entity_id === projection.refs["e.fib"]);
  const debts = ["d.yi.f_eq_F", "d.yi.lem.forward", "d.yi.thm.forward", "d.puzzle.all_k"];
  const lineDebts = debtsAttachedTo(projection.objects, projection.refs["a.yi.thm"]);
  const trust = record(payloadOf(projection, "a.yi.thm").trust);
  const quote = (local: string) => str(projection.objects[local]?.quote);
  const firstDebt = payloadOf(projection, "d.yi.f_eq_F");
  const relationOf = (local: string) => str(payloadOf(projection, local).relation);
  const revision = (projection.revisions ?? [])
    .flatMap((entry) => list(entry.diff_v1_to_v2).map((diff) => ({ entry, diff })))
    .find(({ diff }) => diff.local_ref === "a.yi.def");
  const v1Relation = str(record(revision?.diff.v1).relation);
  const v2 = record(revision?.diff.v2);
  const puzzle = record(payloadOf(projection, "e.puzzle").problem_schema);
  const instance = list(puzzle.known_instances)[0] ?? {};

  const sources = [
    "jia.u.sec", "jia.u.def", "jia.u.lem", "jia.u.lem_pf", "jia.u.thm", "jia.u.thm_pf", "jia.u.rem",
    "yi.u.sec", "yi.u.def", "yi.u.lem", "yi.u.thm", "yi.u.ex", "yi.u.hint",
    "jia.r.lem_proof", "jia.r.thm_proof", "jia.r.thm_cites_lem", "jia.r.rem_explains", "yi.r.hint", "yi.r.hint_cites_thm",
  ];

  const provReal = t("tutorial.prov.real");
  const provDerived = t("tutorial.prov.derived");
  const provDemo = t("tutorial.prov.demo");

  return [
    {
      id: "intro", title: t("tutorial.ep1.s1.title"), seconds: 8, provenance: [provReal],
      reveal: ["artifact:jia", "artifact:yi", "e.fib"], focus: [],
      caption: t("tutorial.ep1.s1.caption"),
      narration: t("tutorial.ep1.s1.narration"),
      card: { title: t("tutorial.ep1.s1.cardTitle"), lines: [
        t("tutorial.ep1.s1.line1", { name: stripTypePrefix(label("e.fib")) }),
        t("tutorial.ep1.s1.line2", { jiaFile, yiFile }),
      ] },
      types: [TYPE_NOTES.material, TYPE_NOTES.concept],
    },
    {
      id: "spans", title: t("tutorial.ep1.s2.title"), seconds: 10, provenance: [provReal],
      reveal: [], focus: ["artifact:jia", "artifact:yi"],
      caption: t("tutorial.ep1.s2.caption"),
      narration: t("tutorial.ep1.s2.narration"),
      card: { title: t("tutorial.ep1.s2.cardTitle"), lines: [] },
      types: [TYPE_NOTES.span],
      extra: { kind: "materials", items: [
        { file: jiaFile, book: t("tutorial.ep1.bookJia"), markdown: quote("jia.s.def") },
        { file: yiFile, book: t("tutorial.ep1.bookYi"), markdown: quote("yi.s.def") },
      ] },
    },
    {
      id: "units", title: t("tutorial.ep1.s3.title"), seconds: 10, provenance: [provReal, provDerived],
      reveal: [...sources, "derived:jia", "derived:yi"], focus: ["jia.u.def", "yi.u.def", "artifact:jia", "artifact:yi"],
      caption: t("tutorial.ep1.s3.caption"),
      narration: t("tutorial.ep1.s3.narration"),
      card: { title: t("tutorial.ep1.s3.cardTitle"), lines: [
        `${jiaFile} ⇢ ${label("jia.u.def")}`,
        `${yiFile} ⇢ ${label("yi.u.def")}`,
        t("tutorial.ep1.s3.otherUnits", { thm: label("jia.u.thm"), ex: label("yi.u.ex") }),
      ] },
      types: [TYPE_NOTES.unit, TYPE_NOTES.derived, TYPE_NOTES.relation],
    },
    {
      id: "same-concept", title: t("tutorial.ep1.s4.title"), seconds: 12, provenance: [provReal, provDerived],
      reveal: ["a.jia.def.fib", "a.yi.def.fib"], focus: ["e.fib", "jia.u.def", "yi.u.def"],
      caption: t("tutorial.ep1.s4.caption", {
        rel: relationOf("a.yi.def.fib"),
        plain: relationPlain(relationOf("a.yi.def.fib")),
      }),
      narration: t("tutorial.ep1.s4.narration"),
      card: { title: t("tutorial.ep1.s4.cardTitle"), lines: [
        t("tutorial.ep1.s4.lineJia", {
          name: stripTypePrefix(label("e.fib")),
          rel: relationOf("a.jia.def.fib"),
          label: label("a.jia.def.fib"),
        }),
        t("tutorial.ep1.s4.lineYi", {
          name: stripTypePrefix(label("e.fib")),
          rel: relationOf("a.yi.def.fib"),
          label: label("a.yi.def.fib"),
        }),
      ] },
      types: [TYPE_NOTES.alignment, relationNote(relationOf("a.yi.def.fib"))],
      tags: [{
        tag: seenFib?.label ?? t("semantic.study.cat.seen_elsewhere"),
        text: t("tutorial.ep1.s4.tagText"),
      }],
    },
    {
      id: "declaration", title: t("tutorial.ep1.s5.title"), seconds: 12, provenance: [provReal],
      reveal: ["e.theory", "e.fib_def", "a.jia.def"], focus: ["e.fib_def", "e.theory", "jia.u.def"],
      caption: t("tutorial.ep1.s5.caption"),
      narration: t("tutorial.ep1.s5.narration"),
      card: { title: label("e.fib_def"), lines: [
        t("tutorial.ep1.s5.lineBinders", {
          name: str(binder.name),
          type: str(binder.type) === "ℕ" ? "\\mathbb N" : str(binder.type),
        }),
        t("tutorial.ep1.s5.lineDefiniens", { text: definiens }),
        t("tutorial.ep1.s5.lineEvidence", { rel: relationOf("a.jia.def"), label: label("a.jia.def") }),
        t("tutorial.ep1.s5.lineTheory", { theory: stripTypePrefix(label("e.theory")) }),
        t("tutorial.ep1.s5.lineBaseline", { url: MATHLIB_WIKI_URL, decl: str(baseline.decl) }),
        t("tutorial.ep1.s5.linePremise", { url: MATHLIB_WIKI_URL }),
      ] },
      types: [TYPE_NOTES.declaration, TYPE_NOTES.theory],
    },
    {
      id: "index-zero", title: t("tutorial.ep1.s6.title"), seconds: 12, provenance: [provReal, provDerived],
      reveal: ["a.yi.def", "ds.jia", "ds.yi"], focus: ["e.fib_def", "yi.u.def", "ds.yi"],
      caption: t("tutorial.ep1.s6.caption"),
      narration: t("tutorial.ep1.s6.narration"),
      card: { title: t("tutorial.ep1.s6.cardTitle"), lines: [
        t("review.colonPair", { label: `\`${relationOf("a.yi.def")}\``, value: label("a.yi.def") }),
        t("tutorial.ep1.s6.lineScope", {
          origin: convention(projection, "ds.yi", "sequence_index_origin"),
          term: convention(projection, "ds.yi", "terminology"),
        }),
      ] },
      types: [TYPE_NOTES.dialect, relationNote(relationOf("a.yi.def"))],
      tags: [{ tag: t("semantic.study.newConv"), text: t("tutorial.ep1.s6.tagText") }],
      extra: {
        kind: "sequence", ks: [0, 1, 2, 3, 4, 5, 6],
        rows: [
          { label: t("tutorial.ep1.s6.rowJia"), cells: [0, 1, 2, 3, 4, 5, 6].map(fib) },
          { label: t("tutorial.ep1.s6.rowYi"), cells: [0, 1, 2, 3, 4, 5, 6].map((k) => (k === 0 ? null : fib(k))) },
        ],
        note: t("tutorial.ep1.s6.seqNote", { lost: yiDefLost.short }),
      },
    },
    {
      id: "cassini", title: t("tutorial.ep1.s7.title"), seconds: 18, provenance: [provReal, provDerived],
      reveal: ["e.cassini", "a.jia.thm", "a.yi.thm"], focus: ["jia.u.thm", "yi.u.thm", "jia.u.rem", "e.cassini"],
      caption: `\`${relationOf("a.yi.thm")}\` · ${label("a.yi.thm")}`,
      narration: t("tutorial.ep1.s7.narration"),
      card: { title: label("e.cassini"), lines: [
        t("tutorial.ep1.s7.lineJia", { rel: relationOf("a.jia.thm"), label: label("a.jia.thm") }),
        t("tutorial.ep1.s7.lineYi", { rel: relationOf("a.yi.thm"), label: label("a.yi.thm") }),
        t("tutorial.ep1.s7.lineLost", { lost: yiThmLost.short }),
      ] },
      types: [relationNote(relationOf("a.yi.thm"))],
      extra: {
        kind: "numbering",
        formulas: [
          { book: t("tutorial.ep1.bookJiaShort"), range: t("tutorial.ep1.s7.rangeJia"), tex: "F_{n+1}F_{n-1} - F_n^2 = (-1)^n" },
          { book: t("tutorial.ep1.bookYiShort"), range: t("tutorial.ep1.s7.rangeYi"), tex: "f_n f_{n+2} - f_{n+1}^2 = (-1)^{n+1}" },
        ],
        explain: [
          t("tutorial.ep1.s7.explain1"),
          t("tutorial.ep1.s7.explain2"),
          t("tutorial.ep1.s7.explain3"),
        ],
        sequenceNote: t("tutorial.ep1.s7.sequenceNote"), shift,
        shared: [1, 2, 3, 4].map((n) => ({ n, text: t("tutorial.ep1.s7.sharedPlate", { n, value: cassiniShared(n) }) })),
        yi: [1, 2, 3].map((n) => ({ n, text: t("tutorial.ep1.s7.yiPlate", { n, value: cassiniYi(n) }), matches: n + shift })),
        missing: {
          n: 1,
          text: t("tutorial.ep1.s7.missingText", { value: cassiniShared(1) }),
          note: t("tutorial.ep1.s7.missingNote"),
        },
      },
    },
    {
      id: "matrix", title: t("tutorial.ep1.s8.title"), seconds: 6, provenance: [provReal],
      reveal: ["e.qpow", "a.jia.lem", "a.yi.lem"], focus: ["e.qpow", "jia.u.lem", "yi.u.lem"],
      caption: t("tutorial.ep1.s8.caption"),
      narration: t("tutorial.ep1.s8.narration"),
      card: { title: label("e.qpow"), lines: [
        t("tutorial.ep1.s7.lineJia", { rel: relationOf("a.jia.lem"), label: label("a.jia.lem") }),
        t("tutorial.ep1.s7.lineYi", { rel: relationOf("a.yi.lem"), label: label("a.yi.lem") }),
      ] },
      types: [],
    },
    {
      id: "revision", title: t("tutorial.ep1.s9.title"), seconds: 14, provenance: [provReal, provDemo],
      reveal: [], focus: ["yi.u.def", "e.fib_def"],
      caption: t("tutorial.ep1.s9.caption"),
      narration: t("tutorial.ep1.s9.narration"),
      card: { title: t("tutorial.ep1.s6.cardTitle"), lines: [] },
      types: [relationNote(v1Relation || "definitionally_equivalent")],
      extra: {
        kind: "revision",
        v1: { relation: v1Relation, plain: relationPlain(v1Relation), note: t("tutorial.ep1.s9.v1Note") },
        feedback: str(revision?.entry.user_feedback),
        v2: {
          relation: str(v2.relation),
          plain: relationPlain(str(v2.relation)),
          lost: yiDefLost.claim,
          note: t("tutorial.ep1.s9.v2Note", { label: label("a.yi.def") }),
        },
        why: str(revision?.diff.why),
      },
    },
    {
      id: "plain-labels", title: t("tutorial.ep1.s10.title"), seconds: 12, provenance: [provReal],
      reveal: ["e.puzzle", "a.yi.ex"], focus: ["e.puzzle", "yi.u.ex"],
      caption: t("tutorial.ep1.s10.caption"),
      narration: t("tutorial.ep1.s10.narration"),
      card: { title: t("tutorial.ep1.s10.cardTitle"), lines: [
        ...["expresses", "overlaps_with", "specializes"].map((r) => `\`${r}\` · ${relationPlain(r)}`),
        t("tutorial.ep1.s10.lineEx", {
          name: stripTypePrefix(label("e.puzzle")),
          rel: relationOf("a.yi.ex"),
          label: label("a.yi.ex"),
        }),
        t("tutorial.ep1.s10.lineParam", { k: String(instance.k ?? 6), label: str(instance.label) }),
      ] },
      types: [TYPE_NOTES.problem],
    },
    {
      id: "debts", title: t("tutorial.ep1.s11.title"), seconds: 10, provenance: [provReal],
      reveal: debts, focus: debts,
      caption: t("tutorial.ep1.s11.caption"),
      narration: t("tutorial.ep1.s11.narration"),
      card: { title: TYPE_NOTES.debt.name, lines: [
        ...debts.map((local) => `${str(payloadOf(projection, local).obligation)}${t("semantic.feedback.detailParen", { detail: debtStatusLabel(str(payloadOf(projection, local).status)) })}`),
        t("tutorial.ep1.s11.firstDebt", { quantifier: str(firstDebt.quantifier), note: str(firstDebt.failure_note) }),
      ] },
      types: [TYPE_NOTES.debt],
    },
    {
      id: "accept", title: t("tutorial.ep1.s12.title"), seconds: 10, provenance: [provDemo, provReal],
      reveal: [], focus: ["yi.u.thm", "e.cassini", ...lineDebts.map((debt) => debt.key)],
      caption: t("tutorial.ep1.s12.caption"),
      narration: lineDebts.length === 1
        ? t("tutorial.ep1.s12.narrationOne")
        : t("tutorial.ep1.s12.narrationMany", { count: lineDebts.length }),
      card: { title: t("tutorial.ep1.s12.cardTitle"), lines: [] },
      types: [TYPE_NOTES.trust],
      extra: {
        kind: "accept",
        banner: t("tutorial.ep1.s12.banner"),
        badge: trust.alignment === "candidate"
          ? t("tutorial.ep1.s12.badgeCandidate")
          : t("tutorial.ep1.s12.badgeOther", { status: str(trust.alignment) }),
        button: t("tutorial.ep1.s12.button"),
        axes: [
          t("tutorial.ep1.s12.axisAlign", {
            value: trust.alignment === "candidate"
              ? t("semantic.alignStatus.retrieved_candidate")
              : str(trust.alignment),
          }),
          t("tutorial.ep1.s12.axisProof", {
            value: trust.proof === "none" ? t("tutorial.ep1.s12.proofNone") : str(trust.proof),
          }),
          debtAxisLine(lineDebts),
        ],
      },
    },
    (() => {
      const merged = mergeLearningUnits(yiMaterial?.units ?? []);
      const recapUnits = merged.map((unit) => {
        const unitLocal = localOf(projection, unit.unit_id);
        const hint = hintLocalFor(projection, unitLocal);
        const focus = [
          unitLocal,
          hint,
          ...unit.targets.flatMap((target) => [localOf(projection, target.entity_id), localOf(projection, target.alignment_id)]),
        ].filter((local): local is string => Boolean(local));
        return {
          title: unit.unit_title,
          label: unit.label,
          detail: formatMergedUnitDetail(unit, stripTypePrefix),
          note: hint ? t("tutorial.ep1.s13.unitHintNote", { hint: stripTypePrefix(label(hint)) }) : undefined,
          focus,
        };
      });
      const seenLabels = new Set([LOCALES["zh-CN"]["semantic.study.cat.seen_elsewhere"], LOCALES.en["semantic.study.cat.seen_elsewhere"]]);
      const freshLabels = new Set([LOCALES["zh-CN"]["semantic.study.cat.fresh"], LOCALES.en["semantic.study.cat.fresh"]]);
      const seenUnits = recapUnits.filter((unit) => seenLabels.has(unit.label)).flatMap((unit) => unit.focus.filter((local) => local.startsWith("yi.u.")));
      const freshUnits = recapUnits.filter((unit) => freshLabels.has(unit.label)).flatMap((unit) => unit.focus.filter((local) => local.startsWith("yi.u.")));
      const sharedAndAlignments = recapUnits.flatMap((unit) => unit.focus.filter((local) => !local.startsWith("yi.u.")));
      const conventionLocals = [...new Set((yiMaterial?.new_conventions ?? []).map((c) => localOf(projection, c.scope_id)).filter((local): local is string => Boolean(local)))];
      const debtLocals = (yiMaterial?.open_debts ?? []).map((debt) => localOf(projection, debt.debt_id)).filter((local): local is string => Boolean(local));
      return {
        id: "recap", title: t("tutorial.ep1.s13.title"), seconds: 10, provenance: [provDerived],
        reveal: [] as string[],
        focus: ["yi.u.def", "yi.u.lem", "yi.u.thm", "yi.u.ex", "yi.u.hint"],
        seen: seenUnits,
        fresh: freshUnits,
        accent: [...new Set([...sharedAndAlignments, ...conventionLocals, ...debtLocals])],
        legendNote: t("tutorial.ep1.s13.legendNote"),
        caption: t("tutorial.ep1.s13.caption"),
        narration: t("tutorial.ep1.s13.narration"),
        card: { title: t("tutorial.ep1.s13.cardTitle"), lines: [] as string[] },
        types: [],
        extra: {
          kind: "learning" as const,
          units: recapUnits,
          conventions: (yiMaterial?.new_conventions ?? []).map((c) => ({
            text: c.text,
            focus: [localOf(projection, c.scope_id)].filter((local): local is string => Boolean(local)),
          })),
          summary: yiMaterial ? materialSummary(yiMaterial) : "",
          summaryFocus: debtLocals,
        },
      };
    })(),
  ];
}

/** 一镜的全部文字（测试用：检查禁用词、确认没有花括号之类的原始数据）。 */
export function shotText(shot: TutorialShot): string[] {
  const out = [shot.title, shot.caption, shot.narration, shot.card.title, ...shot.card.lines];
  out.push(...shot.types.flatMap((t) => [t.name, t.plain]), ...(shot.tags ?? []).flatMap((t) => [t.tag, t.text]));
  const extra = shot.extra;
  if (extra?.kind === "materials") out.push(...extra.items.flatMap((i) => [i.file, i.book, i.markdown]));
  if (extra?.kind === "sequence") out.push(extra.note, ...extra.rows.map((row) => row.label));
  if (extra?.kind === "numbering") out.push(extra.sequenceNote, extra.missing.text, extra.missing.note, ...extra.explain, ...extra.formulas.flatMap((f) => [f.book, f.range]), ...extra.shared.map((s) => s.text), ...extra.yi.map((s) => s.text));
  if (extra?.kind === "revision") out.push(extra.v1.plain, extra.v1.note, extra.feedback, extra.v2.plain, extra.v2.lost, extra.v2.note, extra.why);
  if (shot.legendNote) out.push(shot.legendNote);
  if (extra?.kind === "accept") out.push(extra.banner, extra.badge, extra.button, ...extra.axes);
  if (extra?.kind === "learning") {
    out.push(extra.summary, ...extra.conventions.map((c) => c.text), ...extra.units.flatMap((u) => [u.title, u.label, u.detail, u.note ?? ""]));
    if (extra.footerNote) out.push(extra.footerNote);
  }
  if (extra?.kind === "symbols") {
    out.push(...extra.scopes.flatMap((s) => [s.title, ...s.conventions, ...s.rows.flatMap((r) => [r.symbol, r.role, r.domain, r.meaning])]));
  }
  if (extra?.kind === "bindings") {
    out.push(
      extra.coreTitle,
      extra.carrier,
      ...extra.operations,
      ...extra.items.flatMap((i) => [
        i.book,
        i.mapLabel,
        ...i.mappings.flatMap((m) => [m.symbol, m.targetExpr, m.note]),
        ...i.adaptations,
        ...i.lost,
        ...(i.debt ? [i.debt] : []),
      ]),
    );
  }
  if (extra?.kind === "branches") {
    if (extra.partitionNote) out.push(extra.partitionNote);
    out.push(
      ...extra.branches.flatMap((b) => [b.label, b.guardPredicate, b.guardLabel, b.conclusion]),
      ...extra.exclusions.flatMap((e) => [e.kindLabel, e.caseText, e.reason]),
      ...(extra.evaluations ?? []).flatMap((ev) => [ev.label, ev.formula, ev.note]),
    );
  }
  return out;
}
