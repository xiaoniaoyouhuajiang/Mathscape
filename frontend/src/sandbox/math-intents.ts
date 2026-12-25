/**
 * Unified math active-learning intents shared by 「可以怎么问」 (`QuestionStarters`)
 * and composer `/` slash commands (PI-3).
 *
 * Epistemic invariant: picking any starter or `/` command ONLY writes an
 * editable prompt into the composer draft — it NEVER auto-sends and NEVER
 * triggers write tools implicitly.
 */
import { t, type MessageKey } from "../i18n/core";

export type StarterIntentId = "source" | "route" | "try" | "experiment";
export type MathIntentId = StarterIntentId | "example" | "counterexample" | "check";

export interface MathIntentDef {
  readonly id: MathIntentId;
  /** Displayed in 「可以怎么问」 popover (preserves exact 4-item starter list). */
  readonly inStarters: boolean;
  /** Localized slash command token (without leading `/`), e.g. `前置` / `prereq`. */
  readonly commandKey: MessageKey;
  /** Short human description shown in the `/` palette. */
  readonly titleKey: MessageKey;
  /** Prompt text inserted into the editable draft. */
  readonly promptKey: MessageKey;
  /** Extra search aliases across zh/en so `/source`, `/前置`, `/依据` all match. */
  readonly aliases: readonly string[];
}

export const MATH_INTENTS: readonly MathIntentDef[] = [
  {
    id: "source",
    inStarters: true,
    commandKey: "sandbox.slash.sourceCmd",
    titleKey: "sandbox.starters.source",
    promptKey: "sandbox.starters.sourcePrompt",
    aliases: ["前置", "依据", "教材", "prereq", "source", "cite", "lemma"],
  },
  {
    id: "route",
    inStarters: true,
    commandKey: "sandbox.slash.routeCmd",
    titleKey: "sandbox.starters.route",
    promptKey: "sandbox.starters.routePrompt",
    aliases: ["路线", "规划", "学习路线", "route", "roadmap", "plan"],
  },
  {
    id: "try",
    inStarters: true,
    commandKey: "sandbox.slash.tryCmd",
    titleKey: "sandbox.starters.try",
    promptKey: "sandbox.starters.tryPrompt",
    aliases: ["提示", "启发", "下一步", "hint", "try", "nudge"],
  },
  {
    id: "experiment",
    inStarters: true,
    commandKey: "sandbox.slash.experimentCmd",
    titleKey: "sandbox.starters.experiment",
    promptKey: "sandbox.starters.experimentPrompt",
    aliases: ["实验", "验算", "sage", "experiment", "probe", "verify"],
  },
  {
    id: "example",
    inStarters: false,
    commandKey: "sandbox.slash.exampleCmd",
    titleKey: "sandbox.slash.exampleTitle",
    promptKey: "sandbox.slash.examplePrompt",
    aliases: ["例子", "举例", "实例", "example", "ex"],
  },
  {
    id: "counterexample",
    inStarters: false,
    commandKey: "sandbox.slash.counterexampleCmd",
    titleKey: "sandbox.slash.counterexampleTitle",
    promptKey: "sandbox.slash.counterexamplePrompt",
    aliases: ["反例", "边界", "去条件", "counterexample", "ce", "counter"],
  },
  {
    id: "check",
    inStarters: false,
    commandKey: "sandbox.slash.checkCmd",
    titleKey: "sandbox.slash.checkTitle",
    promptKey: "sandbox.slash.checkPrompt",
    aliases: ["检验", "检查", "推导", "手稿", "check", "review", "proof"],
  },
];

export const STARTER_INTENTS: readonly StarterIntentId[] = MATH_INTENTS
  .filter((item): item is MathIntentDef & { id: StarterIntentId } => item.inStarters)
  .map((item) => item.id);

export interface SlashCommandItem {
  id: MathIntentId;
  /** Canonical display trigger, e.g. `/前置` or `/prereq`. */
  command: string;
  title: string;
  prompt: string;
  aliases: readonly string[];
}

export interface SlashTrigger {
  /** Index of the `/` or full-width `／` trigger character in expanded text. */
  start: number;
  /** Raw query typed after the slash up to the caret. */
  query: string;
}

const SLASH_QUERY_MAX = 24;

/** Current localized slash command list built from the shared `MATH_INTENTS` catalog. */
export function mathSlashCommands(): SlashCommandItem[] {
  return MATH_INTENTS.map((def) => ({
    id: def.id,
    command: `/${t(def.commandKey)}`,
    title: t(def.titleKey),
    prompt: t(def.promptKey),
    aliases: def.aliases,
  }));
}

/**
 * Detects an active `/` or full-width `／` command at `caret`.
 * Only triggers at start of input or immediately after whitespace/newline so
 * URLs (`https://...`), paths (`src/main.ts`), and fractions (`3/5`) never open it.
 */
export function slashTrigger(
  text: string,
  caret: number,
  blocked: readonly [number, number][] = [],
): SlashTrigger | null {
  if (caret < 1 || caret > text.length) return null;
  const from = Math.max(0, caret - SLASH_QUERY_MAX - 1);
  let start = -1;
  for (let i = caret - 1; i >= from; i -= 1) {
    const ch = text[i];
    if (ch === "/" || ch === "\uFF0F") {
      start = i;
      break;
    }
    if (/\s/.test(ch)) return null;
  }
  if (start < 0) return null;
  if (start > 0 && !/\s/.test(text[start - 1])) return null;
  const query = text.slice(start + 1, caret);
  if (/[\s/\uFF0F]/.test(query)) return null;
  if (blocked.some(([a, b]) => a < caret && b > start)) return null;
  return { start, query };
}

/** Filters & ranks math slash commands for `query` (NFKC + case-insensitive). */
export function slashSuggestions(
  commands: readonly SlashCommandItem[],
  query: string,
): SlashCommandItem[] {
  const needle = query.normalize("NFKC").trim().toLowerCase();
  if (!needle) return [...commands];
  const scored: { item: SlashCommandItem; score: number }[] = [];
  for (const item of commands) {
    const cmd = item.command.slice(1).normalize("NFKC").toLowerCase();
    const title = item.title.normalize("NFKC").toLowerCase();
    const aliases = item.aliases.map((a) => a.normalize("NFKC").toLowerCase());
    let score: number | null = null;
    if (cmd.startsWith(needle)) score = 0;
    else if (aliases.some((a) => a.startsWith(needle))) score = 1;
    else if (cmd.includes(needle) || title.includes(needle)) score = 2;
    else if (aliases.some((a) => a.includes(needle))) score = 3;
    if (score !== null) scored.push({ item, score });
  }
  scored.sort((a, b) => a.score - b.score);
  return scored.map((entry) => entry.item);
}
