import { t } from "../i18n/core";
import type { PaperLayout } from "./model";
import { fromLayout, layoutOf, rememberPaper, type InkPaper } from "./paper";
import { paintPaper } from "./paper-render";

const styles = [
  ["plain", "#fffaf0", "lines", 40, 15, false],
  ["white", "#ffffff", "blank", 40, 16, false],
  ["night", "#1d2026", "blank", 40, 15, false],
  ["chalk", "#143e35", "blank", 40, 18, true],
  ["scroll", "#eedbb6", "blank", 40, 17, true],
  ["math", "#fffdf8", "grid", 32, 18, false],
] as const;
const presets = styles.map(([id, color, ruling, spacing, intensity, grain]) =>
  ({ id, layout: { color, ruling, spacing, intensity, grain, adapt: true } }));

function node<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string) {
  const el = document.createElement(tag);
  if (text) el.textContent = text;
  return el;
}
function button(label: string, action: string, click: () => void) {
  const el = node("button", label);
  el.type = "button"; el.dataset.action = action; el.onclick = click;
  return el;
}
function dialog(title: string) {
  const el = node("dialog");
  el.className = "ink-paper-dialog";
  el.setAttribute("aria-label", title);
  el.append(node("h3", title));
  el.onclose = () => el.remove();
  document.body.append(el);
  return el;
}
function field(label: string, el: HTMLElement) {
  const row = node("label");
  row.append(node("span", label), el);
  return row;
}
function input(type: string, id: string) {
  const el = node("input");
  el.type = type; el.dataset.paper = id;
  return el;
}

function sample(layout: PaperLayout, width: number, height: number) {
  const c = node("canvas");
  c.width = 2 * width; c.height = 2 * height;
  c.setAttribute("aria-hidden", "true");
  const ctx = c.getContext("2d")!, paper = fromLayout(layout);
  ctx.scale(2, 2);
  const scale = width > 200 ? 0.66 : 0.38;
  ctx.save();
  ctx.scale(scale, scale);
  paintPaper(ctx, paper, { x: 0, y: 0, width: width/scale, height: height/scale }, scale);
  ctx.restore();
  ctx.fillStyle = paper.dark ? "#f4f1e9" : layout.color === "#eedbb6" ? "#593d26" : "#193a66";
  ctx.font = "italic " + Math.min(28, width * .16) + "px Georgia, serif";
  ctx.textAlign = "center";
  ctx.fillText("∫ x² dx", width/2, height*.57);
  ctx.beginPath();
  ctx.moveTo(width*.29, height*.73);
  ctx.quadraticCurveTo(width*.51, height*.66, width*.71, height*.7);
  ctx.strokeStyle = paper.dark ? "#82ebbb" : "#b45a38";
  ctx.lineWidth = 1.7; ctx.lineCap = "round"; ctx.stroke();
  return c;
}

export function choosePaper(paper: InkPaper, infinite: boolean, desktop: boolean,
  apply: (layout: PaperLayout | undefined, infinite: boolean) => boolean): void {
  const modal = dialog(t("ink.layout.title"));
  const original = layoutOf(paper);
  let draft = { ...original };
  const cards = node("div"), controls = node("div"), preview = node("div");
  cards.className = "ink-paper-cards"; controls.className = "ink-paper-options";
  preview.className = "ink-paper-preview";
  const color = input("color", "color");
  const ruling = node("select"); ruling.dataset.paper = "ruling";
  for (const id of ["blank", "lines", "grid", "dots"] as const) ruling.add(new Option(t(`ink.layout.${id}`), id));
  const spacing = input("range", "spacing"), intensity = input("range", "intensity");
  spacing.min = "16"; spacing.max = "96"; spacing.step = "1";
  intensity.min = "0"; intensity.max = "100";
  const grain = input("checkbox", "grain"), adapt = input("checkbox", "adapt");
  const expand = input("checkbox", "infinite"), save = input("checkbox", "default");
  expand.checked = infinite;
  function render() {
    preview.replaceChildren(sample(draft, 432, 76));
    color.value = draft.color; ruling.value = draft.ruling;
    spacing.value = String(draft.spacing); intensity.value = String(draft.intensity);
    grain.checked = draft.grain; adapt.checked = draft.adapt;
    spacing.disabled = intensity.disabled = draft.ruling === "blank";
    cards.querySelectorAll("button").forEach((el, i) => {
      const item = presets[i].layout;
      el.setAttribute("aria-pressed", String(item.color === draft.color && item.ruling === draft.ruling && item.grain === draft.grain));
    });
  }
  for (const {id, layout} of presets) {
    const card = button(t(`ink.layout.${id}`), id, () => { draft = { ...layout }; render(); });
    card.prepend(sample(layout, 136, 56)); cards.append(card);
  }
  const colors = node("div");
  colors.className = "ink-paper-colors";
  for (const [id, hex] of [...styles.map(([id, hex]) => [id, hex] as const), ["black", "#000000"] as const]) {
    const swatch = button("", "paper-" + id, () => { draft.color = hex; draft.adapt = true; render(); });
    swatch.style.backgroundColor = hex; swatch.title = t("ink.layout.color") + " · " + t(`ink.layout.${id}`);
    swatch.setAttribute("aria-label", swatch.title);
    colors.append(swatch);
  }
  color.setAttribute("aria-label", t("ink.layout.color"));
  colors.append(color);
  controls.append(field(t("ink.layout.ruling"), ruling), field(t("ink.layout.spacing"), spacing),
    field(t("ink.layout.strength"), intensity), field(t("ink.layout.texture"), grain),
    field(t("ink.edit.adapt"), adapt), field(t("ink.layout.infinite"), expand));
  const update = () => {
    draft = {color: color.value, ruling: ruling.value as PaperLayout["ruling"], spacing: +spacing.value,
      intensity: +intensity.value, grain: grain.checked, adapt: adapt.checked};
    render();
  };
  controls.oninput = update; color.oninput = update;
  modal.append(node("p", t("ink.layout.hint")), cards, preview, colors, controls, node("p", t("ink.layout.extent")));
  if (desktop) modal.append(field(t("ink.layout.default"), save));
  const actions = node("footer");
  actions.append(button(t("ink.edit.cancel"), "dismiss", () => modal.close()),
    button(t("ink.layout.apply"), "apply-paper", () => {
      const changed = JSON.stringify(original) !== JSON.stringify(draft);
      if (apply(changed ? draft : undefined, expand.checked) && save.checked) rememberPaper(fromLayout(draft));
      modal.close();
    }));
  modal.append(actions);
  render(); modal.showModal();
}

export interface ExportOptions { area: "page" | "viewport" | "selection"; clean: boolean }
export function chooseExport(infinite: boolean, selected: boolean, apply: (options: ExportOptions) => void): void {
  const modal = dialog(t("ink.layout.export"));
  const area = node("select");
  if (!infinite) area.add(new Option(t("ink.layout.page"), "page"));
  area.add(new Option(t("ink.layout.view"), "viewport"));
  if (selected) area.add(new Option(t("ink.layout.selection"), "selection"));
  if (selected && infinite) area.value = "selection";
  const clean = input("checkbox", "clean");
  modal.append(field(t("ink.layout.scope"), area), field(t("ink.layout.clean"), clean));
  const actions = node("footer");
  actions.append(button(t("ink.edit.cancel"), "dismiss", () => modal.close()),
    button(t("ink.layout.export"), "save-png", () => {
      modal.close(); apply({ area: area.value as ExportOptions["area"], clean: clean.checked });
    }));
  modal.append(actions);
  modal.showModal();
}
