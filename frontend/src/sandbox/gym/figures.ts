/**
 * Neutral tables for the six public problem shapes. They restate the given data and nothing
 * else; every cell the review may point at carries a stable target id
 * (`<item>.public.<field>[.<row>]`, `<item>.result`).
 */
import { t } from "../../i18n";
import { promptKey } from "./domains";
import type { ExactRationalWire, ReaderItemView } from "./types";

export interface FigureCell {
  readonly text: string;
  readonly target?: string;
  readonly header?: boolean;
}

export interface FigureRow {
  readonly cells: readonly FigureCell[];
  readonly target?: string;
}

const MINUS = "−";
const variable = (index: number): string =>
  index < 26 ? String.fromCharCode(97 + index) : `v${index + 1}`;
const number = (value: ExactRationalWire): string => String(value).replace(/^-/, MINUS);

/** `[1, -1, 0]` reads as `a − b`. */
export function linearForm(coefficients: readonly ExactRationalWire[]): string {
  let text = "";
  coefficients.forEach((raw, index) => {
    const value = String(raw);
    if (value === "0") return;
    const negative = value.startsWith("-");
    const size = negative ? value.slice(1) : value;
    const factor = size === "1" ? "" : size.includes("/") ? `(${size})` : size;
    const sign = text === "" ? (negative ? MINUS : "") : negative ? ` ${MINUS} ` : " + ";
    text += `${sign}${factor}${variable(index)}`;
  });
  return text || "0";
}

const subscript = (value: number): string =>
  String(value).replace(/\d/g, (digit) => String.fromCharCode(0x2080 + Number(digit)));

export function figureRows(item: ReaderItemView): FigureRow[] {
  const problem = item.public;
  const at = (path: string) => `${item.item_id}.public.${path}`;
  const unknown: FigureCell = { text: t("gym.figure.unknown"), target: `${item.item_id}.result` };
  const head = (text: string): FigureCell => ({ text, header: true });

  switch (problem.task) {
    case "linear_observation/v1":
      return [
        ...problem.A.map((row, index) => ({
          target: at(`A.${index}`),
          cells: [{ text: linearForm(row) }, { text: "=" }, { text: number(problem.y[index]), target: at(`y.${index}`) }],
        })),
        { target: at("c"), cells: [{ text: linearForm(problem.c) }, { text: "=" }, unknown] },
      ];
    case "affine_orbit/v1": {
      const left = problem.L === 1 ? "" : String(problem.L);
      const shift = problem.B < 0 ? `${MINUS} ${-problem.B}` : `+ ${problem.B}`;
      return [
        { target: at("initial"), cells: [head(t("gym.figure.start")), { text: `x₀ = ${number(problem.initial)}` }] },
        { target: at("M"), cells: [head(t("gym.figure.multiply")), { text: `× ${number(problem.M)}` }] },
        { target: at("B"), cells: [head(t("gym.figure.shift")), { text: shift }] },
        {
          target: at("L"),
          cells: [
            head(t("gym.figure.rule")),
            { text: `${left}xₙ₊₁ = ${problem.M === 1 ? "" : number(problem.M)}xₙ ${shift}` },
          ],
        },
        { target: at("N"), cells: [head(`x${subscript(problem.N)}`), unknown] },
      ];
    }
    case "time_observation/v1":
      return [
        {
          cells: [
            head(t("gym.figure.reading")),
            ...problem.y.map((_, round) => head(t("gym.figure.round", { round }))),
          ],
        },
        ...problem.A.map((row, index) => ({
          target: at(`A.${index}`),
          cells: [
            { text: linearForm(row) },
            ...problem.y.map((round, k) => ({ text: number(round[index]), target: at(`y.${k}`) })),
          ],
        })),
        ...problem.P.map((row, index) => ({
          target: at(`P.${index}`),
          cells: [head(t("gym.figure.nextValue", { name: variable(index) })), { text: linearForm(row) }],
        })),
        {
          target: at("c"),
          cells: [head(t("gym.figure.initialValue", { name: linearForm(problem.c) })), unknown],
        },
      ];
    case "matrix_orbit/v1":
      return problem.M.map((row, index) => ({
        target: at(`M.${index}`),
        cells: row.map((value) => ({ text: number(value) })),
      }));
    case "duality_farkas/v1":
      if (problem.skin === "flow") {
        return [
          { cells: [head(t("gym.figure.pipe")), head(t("gym.figure.limit"))] },
          ...problem.edges.map(([from, to, cap], index) => ({
            target: at(`edges.${index}`),
            cells: [{ text: `${from} → ${to}` }, { text: number(cap) }],
          })),
          {
            target: at("target"),
            cells: [head(t("gym.figure.deliver", { from: problem.source, to: problem.sink })), { text: `≥ ${number(problem.target)}` }],
          },
        ];
      }
      return [
        {
          cells: [
            head(t("gym.figure.contract")),
            ...problem.payoffs[0].map((_, index) => head(t("gym.figure.outcome", { index: index + 1 }))),
            head(t("gym.figure.price")),
          ],
        },
        ...problem.payoffs.map((row, index) => ({
          target: at(`payoffs.${index}`),
          cells: [
            head(String(index + 1)),
            ...row.map((value) => ({ text: number(value) })),
            { text: number(problem.prices[index]), target: at(`prices.${index}`) },
          ],
        })),
      ];
    case "inequality_tightness/v1":
      return [
        {
          target: at("domain"),
          cells: [
            head(problem.vars.join(", ")),
            { text: t(problem.domain === "R" ? "gym.figure.anyValue" : "gym.figure.nonNegative") },
          ],
        },
        ...problem.assumptions.map((assumption, index) => ({
          target: at(`assumptions.${index}`),
          cells: [head(t("gym.figure.given")), { text: `${assumption.poly} ${assumption.kind === "eq" ? "=" : "≥"} 0` }],
        })),
        { target: at("lhs"), cells: [head(t("gym.figure.left")), { text: problem.lhs }] },
        { target: at("rhs"), cells: [head(t("gym.figure.right")), { text: problem.rhs }] },
      ];
  }
}

/** The target itself, or its closest ancestor that is on screen (a host may point at finer detail). */
export function visibleTarget(name: string, onScreen: ReadonlySet<string>): string {
  let target = name;
  while (!onScreen.has(target) && target.includes(".")) target = target.slice(0, target.lastIndexOf("."));
  return onScreen.has(target) ? target : name;
}

export function renderFigure(item: ReaderItemView): HTMLTableElement {
  const table = document.createElement("table");
  table.className = "gym-figure";
  table.dataset.gymTask = item.public.task;
  const caption = document.createElement("caption");
  caption.className = "sr-only";
  caption.textContent = `${item.prompt_title} · ${t(promptKey(item))}`;
  const body = document.createElement("tbody");
  const rows = figureRows(item);
  const columns = Math.max(...rows.map((row) => row.cells.length));
  for (const row of rows) {
    const line = document.createElement("tr");
    if (row.target) line.dataset.gymTarget = row.target;
    for (const cell of row.cells) {
      const node = document.createElement(cell.header ? "th" : "td");
      node.textContent = cell.text;
      if (cell.target) node.dataset.gymTarget = cell.target;
      if (cell === row.cells[row.cells.length - 1]) node.colSpan = columns - row.cells.length + 1;
      line.append(node);
    }
    body.append(line);
  }
  table.append(caption, body);
  return table;
}
