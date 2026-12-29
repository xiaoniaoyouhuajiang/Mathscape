import { mountDetailResizer } from "./panel-resizer";
import { requiredElement } from "../core/dom";
import { LOCALE_CHANGED, getLocale, setLocale, t } from "../i18n";
import { applyDomI18n } from "../i18n/dom";
import { mountThemeToggle } from "./theme-manager";

export interface AppElements {
  shell: HTMLElement;
  importButton: HTMLButtonElement;
  importMoreButton: HTMLButtonElement;
  importMenu: HTMLElement;
  importMarkdownButton: HTMLButtonElement;
  importWebForm: HTMLFormElement;
  importWebUrl: HTMLInputElement;
  importWebSubmit: HTMLButtonElement;
  sourceToggle: HTMLButtonElement;
  workspaceGrid: HTMLElement;
  serviceState: HTMLElement;
  artifactCount: HTMLElement;
  conversionCount: HTMLElement;
  workspaceId: HTMLElement;
  workspaceName: HTMLElement;
  workspaceRoot: HTMLElement;
  copyWorkspaceIdButton: HTMLButtonElement;
  canvasPanel: HTMLElement;
  graphContainer: HTMLElement;
  graphLegend: HTMLElement;
  focusBar: HTMLElement;
  focusRootLabel: HTMLElement;
  focusSummary: HTMLElement;
  graphViewTitle: HTMLElement;
  nodeFilterGroup: HTMLElement;
  renderModeToggle: HTMLInputElement;
  emptyState: HTMLElement;
  emptyStateTitle: HTMLElement;
  emptyStateMessage: HTMLElement;
  nodeDetail: HTMLElement;
  lastImport: HTMLElement;
  materialList: HTMLElement;
  lastParse: HTMLElement;
  discoveryRunsList: HTMLElement;
  refreshDiscoveryRunsButton: HTMLButtonElement;
  markerState: HTMLElement;
  markerVersion: HTMLElement;
  markerProblem: HTMLElement;
  leanState: HTMLElement;
  leanSummary: HTMLElement;
  leanProfiles: HTMLElement;
  leanProblem: HTMLElement;
  toast: HTMLElement;
  readerHost: HTMLElement;
  reviewWorkspaceHost: HTMLElement;
  llmSettingsHost: HTMLElement;
  llmSettingsButton: HTMLButtonElement;
  llmSettingsLabel: HTMLElement;
  sandboxHost: HTMLElement;
  sandboxButton: HTMLButtonElement;
  inkButton: HTMLButtonElement;
  studyShelfButton: HTMLButtonElement;
  searchButton: HTMLButtonElement;
  helpButton: HTMLButtonElement;
  helpMenu: HTMLElement;
  tutorialMenuItem: HTMLButtonElement;
  tutorialEp2MenuItem: HTMLButtonElement;
  diagnosticsMenuItem: HTMLButtonElement;
  /** Outer overlay that may host the N3c split layout. */
  inkWorkspace: HTMLElement;
  inkSplitReader: HTMLElement;
  inkSplitResizer: HTMLElement;
  /** DesktopInkWorkspace mounts here (right pane in split mode). */
  inkHost: HTMLElement;
}

export class AppShell {
  readonly elements: AppElements;
  private readonly root: HTMLElement;
  private toastTimer: number | undefined;
  private isParseActive: () => boolean;
  private serviceReady = false;
  private lastWorkspaceInfo: {
    artifactCount: number;
    conversionCount: number;
    workspaceId: string;
    workspaceRoot: string;
  } | null = null;
  private syncSidebarCopy: (() => void) | null = null;
  private syncLocaleToggle: (() => void) | null = null;

  constructor(
    root: HTMLElement,
    options: {
      isParseActive?: () => boolean;
    } = {},
  ) {
    this.root = root;
    this.isParseActive = options.isParseActive ?? (() => false);
    this.elements = this.mount(root);
    mountThemeToggle(requiredElement<HTMLButtonElement>("#theme-toggle-button", root));
    this.initLocaleToggle(requiredElement<HTMLButtonElement>("#locale-toggle-button", root));
    this.initSidebarToggle();
    this.initCanvasToolbar();
    const detailPanel = this.elements.workspaceGrid.querySelector<HTMLElement>(".detail-panel");
    if (detailPanel) mountDetailResizer(this.elements.workspaceGrid, detailPanel);
    this.applyLocale();
    window.addEventListener(LOCALE_CHANGED, () => this.applyLocale());
  }

  private initLocaleToggle(button: HTMLButtonElement): void {
    const zhSpan = document.createElement("span");
    zhSpan.className = "locale-pill-zh";
    zhSpan.textContent = t("locale.shortZh");
    const sep = document.createElement("span");
    sep.className = "locale-pill-sep";
    sep.textContent = "/";
    sep.setAttribute("aria-hidden", "true");
    const enSpan = document.createElement("span");
    enSpan.className = "locale-pill-en";
    enSpan.textContent = t("locale.shortEn");
    button.replaceChildren(zhSpan, sep, enSpan);

    const sync = () => {
      const current = getLocale();
      const label = current === "en" ? t("locale.en") : t("locale.zhCN");
      button.dataset.locale = current;
      zhSpan.classList.toggle("is-active", current === "zh-CN");
      enSpan.classList.toggle("is-active", current === "en");
      button.title = t("locale.toggleTitle", { label });
      button.setAttribute("aria-label", t("locale.toggleAriaLabel", { label }));
    };
    this.syncLocaleToggle = sync;
    sync();
    button.addEventListener("click", () => {
      void setLocale(getLocale() === "zh-CN" ? "en" : "zh-CN");
    });
  }

  private applyLocale(): void {
    applyDomI18n(this.root);
    this.syncLocaleToggle?.();
    this.syncSidebarCopy?.();
    if (this.serviceReady && !this.elements.importMoreButton.disabled) {
      this.elements.serviceState.textContent = t("shell.service.connected");
    }
    if (this.lastWorkspaceInfo) {
      this.renderWorkspaceInfo(this.lastWorkspaceInfo);
    } else {
      this.elements.workspaceName.textContent = t("shell.workspace.defaultName");
    }
    if (this.elements.nodeDetail.classList.contains("empty-detail")) {
      const p = this.elements.nodeDetail.querySelector("p");
      if (p) p.textContent = t("shell.inspector.empty");
    }
  }

  private mount(root: HTMLElement): AppElements {
    root.innerHTML = `
  <div class="shell">
    <header class="topbar">
      <div class="brand-block">
        <svg class="brand-mark" width="38" height="38" viewBox="0 0 38 38" aria-hidden="true" focusable="false">
  <defs>
    <radialGradient id="ms-brand-flare" cx="50%" cy="50%" r="50%">
      <stop offset="0%" stop-color="#ffe29e" stop-opacity="0.95" />
      <stop offset="45%" stop-color="#eab665" stop-opacity="0.35" />
      <stop offset="100%" stop-color="#050811" stop-opacity="0" />
    </radialGradient>
  </defs>
  <rect x="0.5" y="0.5" width="37" height="37" rx="9.5" fill="#060913" stroke="#8ec0ff" stroke-opacity="0.26" />
  <polyline
    points="6.5,23.5 13,13 17.5,25.5 23,23.8 27.8,13.5 32.5,22.5"
    fill="none"
    stroke="#b8d6ff"
    stroke-opacity="0.72"
    stroke-width="1.35"
    stroke-linecap="round"
    stroke-linejoin="round"
  />
  <circle cx="13" cy="13" r="7.5" fill="url(#ms-brand-flare)" />
  <path d="M9,13 H17 M13,9 V17" stroke="#ffd88a" stroke-width="0.9" stroke-linecap="round" stroke-opacity="0.85" />
  <circle cx="6.5" cy="23.5" r="1.35" fill="#dceaff" />
  <circle cx="13" cy="13" r="2.2" fill="#fffdf7" />
  <circle cx="17.5" cy="25.5" r="1.45" fill="#dceaff" />
  <circle cx="23" cy="23.8" r="1.35" fill="#dceaff" />
  <circle cx="27.8" cy="13.5" r="1.65" fill="#e8f2ff" />
  <circle cx="32.5" cy="22.5" r="1.2" fill="#bfd8ff" />
</svg>
        <div>
          <div class="brand">Mathscape</div>
          <div class="tagline" data-i18n="shell.tagline">${t("shell.tagline")}</div>
        </div>
      </div>
      <div class="topbar-actions">
        <span id="service-state" class="service-state">${t("shell.service.connecting")}</span>
        <button id="workspace-search-button" class="secondary-button workspace-search-button" type="button" data-i18n-title="shell.search.title" title="${t("shell.search.title")}" aria-keyshortcuts="Meta+K Control+K"><svg class="topbar-icon" viewBox="0 0 16 16" aria-hidden="true"><circle cx="7" cy="7" r="4.5" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M10.4 10.4 14 14" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg><span data-i18n="shell.search.button">${t("shell.search.button")}</span></button>
        <button id="ink-button" class="secondary-button" type="button" data-i18n="shell.ink.button" data-i18n-title="shell.ink.title" title="${t("shell.ink.title")}">${t("shell.ink.button")}</button>
        <button id="study-shelf-button" class="secondary-button study-shelf-trigger" type="button" data-i18n-title="studyAssets.shelf.triggerTitle" data-i18n-aria="studyAssets.shelf.trigger" title="${t("studyAssets.shelf.triggerTitle")}" aria-label="${t("studyAssets.shelf.trigger")}" aria-expanded="false" aria-controls="study-shelf-window"><svg class="topbar-icon" viewBox="0 0 18 18" aria-hidden="true"><path d="M5.25 3.75h7.5a.75.75 0 0 1 .75.75v9.75L9 11.4 4.5 14.25V4.5a.75.75 0 0 1 .75-.75Z" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"/></svg><span data-i18n="studyAssets.shelf.trigger">${t("studyAssets.shelf.trigger")}</span></button>
        <button id="sandbox-button" class="secondary-button" type="button" data-i18n="shell.sandbox.button" data-i18n-title="shell.sandbox.title" title="${t("shell.sandbox.title")}">${t("shell.sandbox.button")}</button>
        <button id="locale-toggle-button" class="icon-button locale-toggle-button" type="button"></button>
        <button id="theme-toggle-button" class="icon-button" type="button" aria-label="${t("theme.toggleAriaLabel", { label: "" })}"><svg class="topbar-icon" viewBox="0 0 20 20" aria-hidden="true"><circle cx="10" cy="10" r="6.5" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M10 3.5a6.5 6.5 0 0 0 0 13Z" fill="currentColor"/></svg></button>
        <button id="llm-settings-button" class="icon-button settings-button" type="button" data-i18n-title="shell.settings.button" title="${t("shell.settings.button")}">
          <span aria-hidden="true">⚙</span>
          <span id="llm-settings-label" class="sr-only" data-i18n="shell.settings.button">${t("shell.settings.button")}</span>
        </button>
        <div class="help-menu">
          <button id="help-button" class="icon-button" type="button" data-i18n-title="shell.help.button" data-i18n-aria="shell.help.button" title="${t("shell.help.button")}" aria-label="${t("shell.help.button")}" aria-haspopup="menu" aria-expanded="false" aria-controls="help-menu"><span aria-hidden="true">?</span></button>
          <div id="help-menu" class="help-menu-list" role="menu" hidden>
            <button id="tutorial-menu-item" type="button" role="menuitem" data-i18n="tutorial.ep1.menuTitle">${t("tutorial.ep1.menuTitle")}</button>
            <button id="tutorial-ep2-menu-item" type="button" role="menuitem" data-i18n="tutorial.ep2.menuTitle">${t("tutorial.ep2.menuTitle")}</button>
            <button id="diagnostics-menu-item" type="button" role="menuitem" data-i18n="diagnostics.menuTitle">${t("diagnostics.menuTitle")}</button>
          </div>
        </div>
        <div id="import-menu-root" class="help-menu import-menu">
          <button id="import-more" class="primary-button import-trigger" type="button" data-i18n-title="import.menu.more" title="${t("import.menu.more")}" aria-haspopup="menu" aria-expanded="false" aria-controls="import-menu">
            <span aria-hidden="true">＋</span> <span data-i18n="import.menu.trigger">${t("import.menu.trigger")}</span> <span class="import-trigger-caret" aria-hidden="true">▾</span>
          </button>
          <div id="import-menu" class="help-menu-list" role="menu" hidden>
            <button id="import-pdf" type="button" role="menuitem" data-i18n="import.menu.pdf">${t("import.menu.pdf")}</button>
            <button id="import-markdown" type="button" role="menuitem" data-i18n="import.menu.markdown">${t("import.menu.markdown")}</button>
            <p class="import-menu-hint" data-i18n="import.menu.dropHint">${t("import.menu.dropHint")}</p>
            <form id="import-web-form" class="import-web-form">
              <label for="import-web-url" data-i18n="import.menu.web">${t("import.menu.web")}</label>
              <div class="import-web-row">
                <input id="import-web-url" type="url" inputmode="url" autocomplete="off" spellcheck="false" required data-i18n-placeholder="import.menu.webPlaceholder" placeholder="${t("import.menu.webPlaceholder")}">
                <button id="import-web-submit" type="submit" data-i18n="import.menu.webSubmit">${t("import.menu.webSubmit")}</button>
              </div>
              <p class="import-menu-hint" data-i18n="import.menu.webHint">${t("import.menu.webHint")}</p>
            </form>
          </div>
        </div>
      </div>
    </header>

    <main class="workspace-grid">
      <aside class="panel source-panel">
        <button id="toggle-sources" type="button" aria-expanded="true" aria-label="${t("shell.sources.collapse")}">‹</button>
        <div class="panel-heading">
          <span class="eyebrow">SOURCE LAYER</span>
          <h1 data-i18n="shell.sources.heading">${t("shell.sources.heading")}</h1>
        </div>
        <div class="stat-grid">
          <article class="stat-card">
            <span data-i18n="shell.sources.artifacts">${t("shell.sources.artifacts")}</span>
            <strong id="artifact-count">—</strong>
          </article>
          <article class="stat-card">
            <span data-i18n="shell.sources.conversions">${t("shell.sources.conversions")}</span>
            <strong id="conversion-count">—</strong>
          </article>
        </div>
        <section class="workspace-card">
          <span class="field-label" data-i18n="shell.workspace.label">${t("shell.workspace.label")}</span>
          <strong id="workspace-name" class="import-name">${t("shell.workspace.defaultName")}</strong>
          <details class="technical-details">
          <summary data-i18n="shell.workspace.techDetails">${t("shell.workspace.techDetails")}</summary>
          <code id="workspace-id">${t("shell.workspace.initializing")}</code>
          <button id="copy-workspace-id" class="copy-button" type="button" data-i18n="shell.workspace.copyId">${t("shell.workspace.copyId")}</button>
          <span class="field-label" data-i18n="shell.workspace.localPath">${t("shell.workspace.localPath")}</span>
          <p id="workspace-root" class="path-value">—</p>
          </details>
        </section>
        <section class="marker-card">
          <div class="runtime-heading">
            <span class="field-label" data-i18n="shell.marker.label">${t("shell.marker.label")}</span>
            <span id="marker-state" class="runtime-state">${t("shell.marker.checking")}</span>
          </div>
          <strong id="marker-version" class="runtime-version">—</strong>
          <p id="marker-problem" class="runtime-problem">${t("shell.marker.probing")}</p>
        </section>
        <section class="lean-card" aria-label="Lean Profile">
          <div class="runtime-heading">
            <span class="field-label" data-i18n="shell.lean.label">${t("shell.lean.label")}</span>
            <span id="lean-state" class="runtime-state">${t("shell.lean.checking")}</span>
          </div>
          <strong id="lean-summary" class="runtime-version">—</strong>
          <ul id="lean-profiles" class="lean-profile-list"></ul>
          <p id="lean-problem" class="runtime-problem">${t("shell.lean.loading")}</p>
        </section>
        <section id="last-import" class="import-card is-empty">
          <span class="field-label" data-i18n="shell.lastImport.heading">${t("shell.lastImport.heading")}</span>
          <p data-i18n="shell.lastImport.empty">${t("shell.lastImport.empty")}</p>
        </section>
        <section id="material-list" class="import-card material-list" hidden></section>
        <section id="last-parse" class="import-card is-empty">
          <span class="field-label" data-i18n="shell.lastParse.heading">${t("shell.lastParse.heading")}</span>
          <p data-i18n="shell.lastParse.empty">${t("shell.lastParse.empty")}</p>
        </section>
        <section id="discovery-ledger" class="discovery-ledger">
          <div class="ledger-heading">
            <span class="field-label" data-i18n="shell.ledger.heading">${t("shell.ledger.heading")}</span>
            <button id="refresh-discovery-runs" class="copy-button" type="button" data-i18n="shell.ledger.refresh">${t("shell.ledger.refresh")}</button>
          </div>
          <div id="discovery-runs-list" class="discovery-runs-list">
            <p class="ledger-empty">${t("shell.ledger.loading")}</p>
          </div>
        </section>
      </aside>

      <section class="canvas-panel" data-i18n-aria="shell.map.aria" aria-label="${t("shell.map.aria")}">
        <div class="canvas-toolbar">
          <div>
            <span class="eyebrow">MAP</span>
            <h2 id="graph-view-title" data-i18n="shell.map.heading">${t("shell.map.heading")}</h2>
          </div>
          <div class="graph-controls" data-i18n-aria="shell.map.filterAria" aria-label="${t("shell.map.filterAria")}">
            <div class="preset-group">
              <button class="preset-button" data-preset="source" type="button" data-i18n="shell.map.preset.source">${t("shell.map.preset.source")}</button>
              <button class="preset-button" data-preset="material" type="button" data-i18n="shell.map.preset.material">${t("shell.map.preset.material")}</button>
              <button class="preset-button" data-preset="overview" type="button" data-i18n="shell.map.preset.overview">${t("shell.map.preset.overview")}</button>
              <button class="preset-button" data-preset="study" type="button" data-i18n="shell.map.preset.study" data-i18n-title="shell.map.preset.studyTitle" title="${t("shell.map.preset.studyTitle")}">${t("shell.map.preset.study")}</button>
            </div>
            <span class="filter-divider">│</span>
            <div class="filter-group" id="node-filter-group">
              <label class="graph-evidence-toggle"><input type="checkbox" data-node-kind="SourceArtifact"> <span data-i18n="shell.map.filter.artifact">${t("shell.map.filter.artifact")}</span></label>
              <label class="graph-evidence-toggle"><input type="checkbox" data-node-kind="SourceSemanticUnit"> <span data-i18n="shell.map.filter.unit">${t("shell.map.filter.unit")}</span></label>
              <label class="graph-evidence-toggle"><input type="checkbox" data-node-kind="SourceSpan"> <span data-i18n="shell.map.filter.span">${t("shell.map.filter.span")}</span></label>
              <label class="graph-evidence-toggle"><input type="checkbox" data-node-kind="SemanticEntity"> <span data-i18n="shell.map.filter.semantic">${t("shell.map.filter.semantic")}</span></label>
            </div>
            <span class="filter-divider">│</span>
            <label class="graph-evidence-toggle"><input id="render-mode-toggle" type="checkbox" checked> <span data-i18n="shell.map.filter.semanticEdge">${t("shell.map.filter.semanticEdge")}</span></label>
          </div>
        </div>
        <div id="graph" class="graph-canvas"></div>
        <div id="focus-bar" class="focus-bar" data-i18n-aria="shell.focus.aria" aria-label="${t("shell.focus.aria")}" hidden>
          <span class="focus-label"><span data-i18n="shell.focus.prefix">${t("shell.focus.prefix")}</span><strong id="focus-root">—</strong></span>
          <span class="focus-depth" data-i18n-aria="shell.focus.lensAria" aria-label="${t("shell.focus.lensAria")}">
            <span data-i18n="shell.focus.lensLabel">${t("shell.focus.lensLabel")}</span>
            <button class="lens-button" data-lens="heuristic" type="button" data-i18n="shell.focus.lens.heuristic" data-i18n-title="shell.focus.lens.heuristicTitle" title="${t("shell.focus.lens.heuristicTitle")}">${t("shell.focus.lens.heuristic")}</button>
            <button class="lens-button" data-lens="structural" type="button" data-i18n="shell.focus.lens.structural" data-i18n-title="shell.focus.lens.structuralTitle" title="${t("shell.focus.lens.structuralTitle")}">${t("shell.focus.lens.structural")}</button>
            <button class="lens-button" data-lens="semantic_only" type="button" data-i18n="shell.focus.lens.semanticOnly" data-i18n-title="shell.focus.lens.semanticOnlyTitle" title="${t("shell.focus.lens.semanticOnlyTitle")}">${t("shell.focus.lens.semanticOnly")}</button>
          </span>
          <span class="focus-depth">
            <span data-i18n="shell.focus.depthLabel">${t("shell.focus.depthLabel")}</span>
            <button class="depth-button" data-depth="1" type="button">1</button>
            <button class="depth-button" data-depth="2" type="button">2</button>
            <button class="depth-button" data-depth="all" type="button" data-i18n="shell.focus.depthAll">${t("shell.focus.depthAll")}</button>
          </span>
          <span id="focus-summary" class="focus-summary"></span>
          <button id="exit-focus" class="focus-exit" type="button" data-i18n="shell.focus.exit">${t("shell.focus.exit")}</button>
        </div>
        <div id="graph-legend" class="map-legend" data-i18n-aria="shell.map.legendAria" aria-label="${t("shell.map.legendAria")}"></div>
        <section id="reader" class="reader-panel" data-i18n-aria="shell.reader.aria" aria-label="${t("shell.reader.aria")}" hidden></section>
        <section id="review-workspace" hidden></section>
        <div id="empty-state" class="empty-state">
          <strong id="empty-state-title">${t("shell.empty.title")}</strong>
          <span id="empty-state-message">${t("shell.empty.message")}</span>
        </div>
      </section>

      <aside class="panel detail-panel">
        <div class="panel-heading">
          <span class="eyebrow">INSPECTOR</span>
          <h2 data-i18n="shell.inspector.heading">${t("shell.inspector.heading")}</h2>
        </div>
        <div id="node-detail" class="node-detail empty-detail">
          <div class="detail-symbol">⌁</div>
          <p>${t("shell.inspector.empty")}</p>
        </div>
      </aside>
    </main>

    <section id="ink-workspace" class="ink-workspace" hidden data-i18n-aria="shell.ink.workspaceAria" aria-label="${t("shell.ink.workspaceAria")}">
      <div id="ink-split-reader" class="ink-split-reader" hidden data-i18n-aria="shell.ink.splitReaderAria" aria-label="${t("shell.ink.splitReaderAria")}"></div>
      <div id="ink-split-resizer" class="ink-split-resizer" hidden></div>
      <div id="ink-desktop-host" class="ink-desktop-host" data-i18n-aria="shell.ink.hostAria" aria-label="${t("shell.ink.hostAria")}"></div>
    </section>

    <div id="llm-settings-host"></div>
    <div id="sandbox-host"></div>
    <div id="toast" class="toast" role="status" aria-live="polite"></div>
  </div>
`;

    return {
      shell: requiredElement<HTMLElement>(".shell", root),
      importButton: requiredElement<HTMLButtonElement>("#import-pdf", root),
      importMoreButton: requiredElement<HTMLButtonElement>("#import-more", root),
      importMenu: requiredElement<HTMLElement>("#import-menu", root),
      importMarkdownButton: requiredElement<HTMLButtonElement>("#import-markdown", root),
      importWebForm: requiredElement<HTMLFormElement>("#import-web-form", root),
      importWebUrl: requiredElement<HTMLInputElement>("#import-web-url", root),
      importWebSubmit: requiredElement<HTMLButtonElement>("#import-web-submit", root),
      sourceToggle: requiredElement<HTMLButtonElement>("#toggle-sources", root),
      workspaceGrid: requiredElement<HTMLElement>(".workspace-grid", root),
      serviceState: requiredElement<HTMLElement>("#service-state", root),
      artifactCount: requiredElement<HTMLElement>("#artifact-count", root),
      conversionCount: requiredElement<HTMLElement>("#conversion-count", root),
      workspaceId: requiredElement<HTMLElement>("#workspace-id", root),
      workspaceName: requiredElement<HTMLElement>("#workspace-name", root),
      workspaceRoot: requiredElement<HTMLElement>("#workspace-root", root),
      copyWorkspaceIdButton: requiredElement<HTMLButtonElement>("#copy-workspace-id", root),
      canvasPanel: requiredElement<HTMLElement>(".canvas-panel", root),
      graphContainer: requiredElement<HTMLElement>("#graph", root),
      graphLegend: requiredElement<HTMLElement>("#graph-legend", root),
      focusBar: requiredElement<HTMLElement>("#focus-bar", root),
      focusRootLabel: requiredElement<HTMLElement>("#focus-root", root),
      focusSummary: requiredElement<HTMLElement>("#focus-summary", root),
      graphViewTitle: requiredElement<HTMLElement>("#graph-view-title", root),
      nodeFilterGroup: requiredElement<HTMLElement>("#node-filter-group", root),
      renderModeToggle: requiredElement<HTMLInputElement>("#render-mode-toggle", root),
      emptyState: requiredElement<HTMLElement>("#empty-state", root),
      emptyStateTitle: requiredElement<HTMLElement>("#empty-state-title", root),
      emptyStateMessage: requiredElement<HTMLElement>("#empty-state-message", root),
      nodeDetail: requiredElement<HTMLElement>("#node-detail", root),
      lastImport: requiredElement<HTMLElement>("#last-import", root),
      materialList: requiredElement<HTMLElement>("#material-list", root),
      lastParse: requiredElement<HTMLElement>("#last-parse", root),
      discoveryRunsList: requiredElement<HTMLElement>("#discovery-runs-list", root),
      refreshDiscoveryRunsButton: requiredElement<HTMLButtonElement>("#refresh-discovery-runs", root),
      markerState: requiredElement<HTMLElement>("#marker-state", root),
      markerVersion: requiredElement<HTMLElement>("#marker-version", root),
      markerProblem: requiredElement<HTMLElement>("#marker-problem", root),
      leanState: requiredElement<HTMLElement>("#lean-state", root),
      leanSummary: requiredElement<HTMLElement>("#lean-summary", root),
      leanProfiles: requiredElement<HTMLElement>("#lean-profiles", root),
      leanProblem: requiredElement<HTMLElement>("#lean-problem", root),
      toast: requiredElement<HTMLElement>("#toast", root),
      readerHost: requiredElement<HTMLElement>("#reader", root),
      reviewWorkspaceHost: requiredElement<HTMLElement>("#review-workspace", root),
      llmSettingsHost: requiredElement<HTMLElement>("#llm-settings-host", root),
      llmSettingsButton: requiredElement<HTMLButtonElement>("#llm-settings-button", root),
      llmSettingsLabel: requiredElement<HTMLElement>("#llm-settings-label", root),
      sandboxHost: requiredElement<HTMLElement>("#sandbox-host", root),
      sandboxButton: requiredElement<HTMLButtonElement>("#sandbox-button", root),
      inkButton: requiredElement<HTMLButtonElement>("#ink-button", root),
      studyShelfButton: requiredElement<HTMLButtonElement>("#study-shelf-button", root),
      searchButton: requiredElement<HTMLButtonElement>("#workspace-search-button", root),
      helpButton: requiredElement<HTMLButtonElement>("#help-button", root),
      helpMenu: requiredElement<HTMLElement>("#help-menu", root),
      tutorialMenuItem: requiredElement<HTMLButtonElement>("#tutorial-menu-item", root),
      tutorialEp2MenuItem: requiredElement<HTMLButtonElement>("#tutorial-ep2-menu-item", root),
      diagnosticsMenuItem: requiredElement<HTMLButtonElement>("#diagnostics-menu-item", root),
      inkWorkspace: requiredElement<HTMLElement>("#ink-workspace", root),
      inkSplitReader: requiredElement<HTMLElement>("#ink-split-reader", root),
      inkSplitResizer: requiredElement<HTMLElement>("#ink-split-resizer", root),
      inkHost: requiredElement<HTMLElement>("#ink-desktop-host", root),
    };
  }

  private initSidebarToggle(): void {
    const { sourceToggle, workspaceGrid } = this.elements;
    const shell = workspaceGrid.closest<HTMLElement>(".shell")!;
    const sourcePanel = workspaceGrid.querySelector<HTMLElement>(".source-panel")!;
    let preferredCollapsed = false;
    let compact = false;
    let drawerOpen = false;
    try {
      preferredCollapsed = localStorage.getItem("mathscape:sources-collapsed") === "true";
    } catch { /* Optional presentation preference. */ }

    const update = () => {
      // Only keep the full directory if the map still has ~560px beside it.
      // This is temporary: closing the dock restores the user's directory preference.
      const nextCompact = shell.classList.contains("has-sandbox-sidebar") && workspaceGrid.clientWidth < 1100;
      if (nextCompact !== compact) drawerOpen = false;
      compact = nextCompact;
      const collapsed = compact ? !drawerOpen : preferredCollapsed;
      const changed = workspaceGrid.classList.contains("sources-collapsed") !== collapsed
        || workspaceGrid.classList.contains("sources-compact") !== compact;
      workspaceGrid.classList.toggle("sources-compact", compact);
      workspaceGrid.classList.toggle("sources-collapsed", collapsed);
      sourceToggle.textContent = collapsed ? "›" : "‹";
      sourceToggle.setAttribute("aria-expanded", String(!collapsed));
      sourceToggle.setAttribute("aria-label", collapsed ? t("shell.sources.expand") : t("shell.sources.collapse"));
      if (changed) window.dispatchEvent(new Event("resize"));
    };
    this.syncSidebarCopy = () => {
      const collapsed = workspaceGrid.classList.contains("sources-collapsed");
      sourceToggle.setAttribute("aria-label", collapsed ? t("shell.sources.expand") : t("shell.sources.collapse"));
    };
    update();
    sourceToggle.onclick = () => {
      if (compact) {
        drawerOpen = !drawerOpen;
        // WebKit does not focus a button on pointer click. Route Escape to
        // this shell even when the previous focus was in a floating dock.
        if (drawerOpen) sourceToggle.focus({ preventScroll: true });
      } else {
        preferredCollapsed = !preferredCollapsed;
        try {
          localStorage.setItem("mathscape:sources-collapsed", String(preferredCollapsed));
        } catch { /* Storage may be unavailable. */ }
      }
      update();
    };
    shell.addEventListener("click", (event) => {
      if (!drawerOpen || sourcePanel.contains(event.target as Node)) return;
      drawerOpen = false;
      update();
    });
    shell.addEventListener("keydown", (event) => {
      if (event.key !== "Escape" || !drawerOpen) return;
      drawerOpen = false;
      update();
      sourceToggle.focus();
    });
    window.addEventListener("resize", update);
    new ResizeObserver(update).observe(workspaceGrid);

    this.elements.copyWorkspaceIdButton.addEventListener("click", () => {
      void this.copyIdentifier(this.elements.workspaceId.textContent ?? "");
    });
  }

  /** Reader/review overlays follow the toolbar when its controls wrap. */
  private initCanvasToolbar(): void {
    const panel = this.elements.workspaceGrid.querySelector<HTMLElement>(".canvas-panel")!;
    const toolbar = panel.querySelector<HTMLElement>(".canvas-toolbar")!;
    let height = 0;
    new ResizeObserver(() => {
      const next = Math.ceil(toolbar.getBoundingClientRect().height);
      if (next === height) return;
      height = next;
      panel.style.setProperty("--canvas-toolbar-height", `${height}px`);
      window.dispatchEvent(new Event("resize"));
    }).observe(toolbar);
  }

  showToast(message: string, kind: "success" | "error"): void {
    window.clearTimeout(this.toastTimer);
    const { toast } = this.elements;
    toast.textContent = message;
    toast.dataset.kind = kind;
    toast.classList.add("is-visible");
    this.toastTimer = window.setTimeout(() => toast.classList.remove("is-visible"), 5000);
  }

  setBusy(busy: boolean, message = ""): void {
    if (this.isParseActive()) {
      busy = true;
    }
    const { importButton, importMoreButton, importMarkdownButton, importWebSubmit, serviceState } = this.elements;
    importMoreButton.disabled = busy;
    importMoreButton.classList.toggle("is-busy", busy);
    importButton.disabled = busy;
    importButton.classList.toggle("is-busy", busy);
    importMarkdownButton.disabled = busy;
    importWebSubmit.disabled = busy;
    if (busy) {
      serviceState.textContent = message;
    } else if (this.serviceReady) {
      serviceState.textContent = t("shell.service.connected");
    }
  }

  updateServiceState(text: string, isReady = false): void {
    const { serviceState } = this.elements;
    this.serviceReady = isReady;
    serviceState.textContent = isReady ? t("shell.service.connected") : text;
    serviceState.classList.toggle("is-ready", isReady);
  }

  renderWorkspaceInfo(info: {
    artifactCount: number;
    conversionCount: number;
    workspaceId: string;
    workspaceRoot: string;
  }): void {
    this.lastWorkspaceInfo = info;
    this.elements.artifactCount.textContent = info.artifactCount.toString();
    this.elements.conversionCount.textContent = info.conversionCount.toString();
    this.elements.workspaceId.textContent = info.workspaceId;
    const folder = info.workspaceRoot.split(/[\\/]/).filter(Boolean).at(-1);
    this.elements.workspaceName.textContent = !folder || folder === "workspace" ? t("shell.workspace.defaultName") : folder;
    this.elements.workspaceName.title = this.elements.workspaceName.textContent;
    this.elements.workspaceRoot.textContent = info.workspaceRoot;
  }

  async copyIdentifier(value: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(value);
      this.showToast(t("shell.workspace.copiedId"), "success");
    } catch {
      this.showToast(t("shell.workspace.clipboardUnavailable"), "error");
    }
  }
}
