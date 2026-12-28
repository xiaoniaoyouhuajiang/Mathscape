import { t } from "../i18n";
/**
 * N3c: left-pane empty state when 并排阅读 has no reader document yet.
 * Offers opening the note's primary link (原文), picking a source artifact,
 * or importing a PDF / Markdown file — all without leaving split mode.
 */
export interface SplitSourceItem {
  artifactId: string;
  label: string;
}

export interface SplitEmptyOptions {
  primaryLabel?: string;
  error?: string;
  /** Primary can be opened in the reader (markdown / readable artifact). */
  primaryOpenable: boolean;
  sources: SplitSourceItem[];
  onOpenPrimary: () => void;
  onOpenSource: (item: SplitSourceItem) => void;
  onImportPdf: () => void;
  onImportMarkdown: () => void;
  onBackToMap: () => void;
}

export function ensureSplitEmptyHost(parent: HTMLElement): HTMLElement {
  let host = parent.querySelector<HTMLElement>("#ink-split-empty");
  if (!host) {
    host = document.createElement("div");
    host.id = "ink-split-empty";
    host.className = "ink-split-empty";
    host.hidden = true;
    host.setAttribute("aria-label", t("shell.splitEmpty.aria"));
    parent.prepend(host);
  }
  return host;
}

export function showSplitEmpty(host: HTMLElement, options: SplitEmptyOptions): void {
  host.hidden = false;
  host.replaceChildren();
  const card = document.createElement("div");
  card.className = "ink-split-empty-card";
  const title = document.createElement("h3");
  title.textContent = t("shell.splitEmpty.heading");
  const blurb = document.createElement("p");
  blurb.textContent = t("shell.splitEmpty.blurb");
  card.append(title, blurb);
  if (options.error) {
    const error = document.createElement("p");
    error.setAttribute("role", "alert");
    error.textContent = t("shell.splitEmpty.openFailed", { error: options.error });
    card.append(error);
  }

  if (options.primaryLabel) {
    const primary = document.createElement("button");
    primary.type = "button";
    primary.className = "primary-button";
    primary.dataset.action = "primary";
    primary.textContent = options.primaryOpenable
      ? t("shell.splitEmpty.openPrimary", { label: options.primaryLabel })
      : t("shell.splitEmpty.primaryNotOpenable", { label: options.primaryLabel });
    primary.disabled = !options.primaryOpenable;
    if (options.primaryOpenable) primary.onclick = () => options.onOpenPrimary();
    card.append(primary);
  }

  if (options.sources.length) {
    const heading = document.createElement("h4");
    heading.textContent = t("shell.splitEmpty.sourcesHeading");
    const list = document.createElement("ul");
    list.className = "ink-split-empty-sources";
    for (const item of options.sources) {
      const li = document.createElement("li");
      const button = document.createElement("button");
      button.type = "button";
      button.className = "secondary-button";
      button.textContent = item.label;
      button.onclick = () => options.onOpenSource(item);
      li.append(button);
      list.append(li);
    }
    card.append(heading, list);
  } else {
    const none = document.createElement("p");
    none.className = "ink-split-empty-hint";
    none.textContent = t("shell.splitEmpty.noSources");
    card.append(none);
  }

  const actions = document.createElement("div");
  actions.className = "ink-split-empty-actions";
  const importBtn = document.createElement("button");
  importBtn.type = "button";
  importBtn.className = "secondary-button";
  importBtn.textContent = t("shell.splitEmpty.importPdf");
  importBtn.onclick = () => options.onImportPdf();
  const importMarkdownBtn = document.createElement("button");
  importMarkdownBtn.type = "button";
  importMarkdownBtn.className = "secondary-button";
  importMarkdownBtn.textContent = t("import.splitEmpty.markdown");
  importMarkdownBtn.onclick = () => options.onImportMarkdown();
  const mapBtn = document.createElement("button");
  mapBtn.type = "button";
  mapBtn.className = "secondary-button";
  mapBtn.textContent = t("shell.splitEmpty.backToMap");
  mapBtn.onclick = () => options.onBackToMap();
  actions.append(importBtn, importMarkdownBtn, mapBtn);
  card.append(actions);
  host.append(card);
}

export function hideSplitEmpty(host: HTMLElement | null | undefined): void {
  if (!host) return;
  host.hidden = true;
  host.replaceChildren();
}
