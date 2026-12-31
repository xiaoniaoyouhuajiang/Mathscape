import { invoke } from "@tauri-apps/api/core";
import { t } from "../i18n";

export interface StartupDiagnosticsView {
  schema: string;
  generatedAtMs: number;
  appVersion: string;
  os: string;
  arch: string;
  buildMode: string;
  executablePath: string | null;
  resourceDir: string | null;
  workspaceRoot: string;
  logDir: string | null;
  diagnosticsLogPath: string | null;
  guiPath: {
    enriched: boolean;
    addedEntries: string[];
    effectiveEntryCount: number;
  };
  mcpCli: {
    path: string;
    source: string;
    exists: boolean;
    helpOk: boolean;
    detail: string | null;
  };
  skillPack: {
    ok: boolean;
    source: string | null;
    root: string | null;
    dir: string | null;
    name: string | null;
    version: string | null;
    toolSchemaVersion: string | null;
    sha256Short: string | null;
    files: number;
    problem: string | null;
  };
  inkpad: {
    ready: boolean;
    embeddedFiles: number;
  };
  capabilities: Array<{
    capability: string;
    state: string;
    found_version: string | null;
    required: string | null;
    install_hint: string | null;
  }>;
  bundleReady: boolean;
  issues: string[];
}

function escapeHtml(text: string): string {
  return text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

export class DiagnosticsModal {
  private readonly overlay: HTMLElement;
  private readonly body: HTMLElement;
  private readonly titleEl: HTMLElement;
  private readonly copyBtn: HTMLButtonElement;
  private readonly refreshBtn: HTMLButtonElement;
  private readonly closeBtn: HTMLButtonElement;
  private readonly statusNote: HTMLElement;
  private latestJson = "";

  constructor(host: HTMLElement) {
    this.overlay = document.createElement("div");
    this.overlay.className = "settings-overlay";
    this.overlay.hidden = true;
    this.overlay.setAttribute("role", "dialog");
    this.overlay.setAttribute("aria-modal", "true");
    this.overlay.innerHTML = `
      <section class="settings-dialog" style="max-width:680px;width:min(92vw,680px);max-height:84vh;display:flex;flex-direction:column;">
        <header class="settings-header">
          <h2 class="diag-title"></h2>
          <button type="button" class="icon-button diag-close" aria-label="Close">×</button>
        </header>
        <div class="diag-body" style="overflow:auto;padding:12px 18px;font-size:13px;line-height:1.55;"></div>
        <footer style="display:flex;align-items:center;justify-content:space-between;gap:10px;padding:12px 18px;border-top:1px solid var(--ms-border, rgba(128,128,128,0.22));">
          <span class="diag-status" style="font-size:12px;opacity:0.8;"></span>
          <div style="display:flex;gap:8px;">
            <button type="button" class="secondary-button diag-refresh"></button>
            <button type="button" class="primary-button diag-copy"></button>
          </div>
        </footer>
      </section>
    `;
    host.appendChild(this.overlay);
    this.titleEl = this.overlay.querySelector<HTMLElement>(".diag-title")!;
    this.body = this.overlay.querySelector<HTMLElement>(".diag-body")!;
    this.statusNote = this.overlay.querySelector<HTMLElement>(".diag-status")!;
    this.copyBtn = this.overlay.querySelector<HTMLButtonElement>(".diag-copy")!;
    this.refreshBtn = this.overlay.querySelector<HTMLButtonElement>(".diag-refresh")!;
    this.closeBtn = this.overlay.querySelector<HTMLButtonElement>(".diag-close")!;

    this.closeBtn.addEventListener("click", () => this.close());
    this.overlay.addEventListener("click", (event) => {
      if (event.target === this.overlay) this.close();
    });
    this.refreshBtn.addEventListener("click", () => void this.load());
    this.copyBtn.addEventListener("click", () => void this.copyJson());
  }

  async open(): Promise<void> {
    this.titleEl.textContent = t("diagnostics.title");
    this.copyBtn.textContent = t("diagnostics.copyJson");
    this.refreshBtn.textContent = t("diagnostics.refresh");
    this.closeBtn.setAttribute("aria-label", t("diagnostics.close"));
    this.statusNote.textContent = "";
    this.overlay.hidden = false;
    await this.load();
  }

  close(): void {
    this.overlay.hidden = true;
  }

  private async load(): Promise<void> {
    this.body.textContent = t("diagnostics.loading");
    this.latestJson = "";
    try {
      const diag = await invoke<StartupDiagnosticsView>("get_startup_diagnostics");
      this.latestJson = JSON.stringify(diag, null, 2);
      this.render(diag);
    } catch (error) {
      const detail = error instanceof Error ? error.message : String(error);
      this.body.textContent = t("diagnostics.failed", { error: detail });
    }
  }

  private async copyJson(): Promise<void> {
    if (!this.latestJson) return;
    try {
      await navigator.clipboard.writeText(this.latestJson);
      this.statusNote.textContent = t("diagnostics.copied");
    } catch {
      this.statusNote.textContent = t("diagnostics.copyFailed");
    }
  }

  private render(d: StartupDiagnosticsView): void {
    const badge = (ok: boolean) =>
      ok
        ? `<span style="color:#1b7f4b;font-weight:600;">[OK]</span>`
        : `<span style="color:#b9382c;font-weight:600;">[ISSUE]</span>`;

    const skillDesc = d.skillPack.ok
      ? `${escapeHtml(d.skillPack.name ?? "mathscape-worknet")} ${escapeHtml(d.skillPack.version ?? "")} (${escapeHtml(d.skillPack.sha256Short ?? "")}, ${d.skillPack.files} files, ${escapeHtml(d.skillPack.source ?? "")})`
      : escapeHtml(d.skillPack.problem ?? "missing");

    const cliDesc = d.mcpCli.helpOk
      ? `${escapeHtml(d.mcpCli.path)} (${escapeHtml(d.mcpCli.source)})`
      : `${escapeHtml(d.mcpCli.path)} (${escapeHtml(d.mcpCli.source)}) — ${escapeHtml(d.mcpCli.detail ?? "unavailable")}`;

    const capRows = d.capabilities
      .map((cap) => {
        const ver = cap.found_version ? ` · ${escapeHtml(cap.found_version)}` : "";
        return `<li><code>${escapeHtml(cap.capability)}</code>: ${escapeHtml(cap.state)}${ver}</li>`;
      })
      .join("");

    const issueBlock =
      d.issues.length > 0
        ? `<div style="margin-bottom:12px;padding:8px 10px;border-radius:6px;background:rgba(185,56,44,0.1);border:1px solid rgba(185,56,44,0.35);">
             <strong>${escapeHtml(t("diagnostics.issuesHeading"))}</strong>
             <ul style="margin:6px 0 0 18px;padding:0;">${d.issues.map((i) => `<li>${escapeHtml(i)}</li>`).join("")}</ul>
           </div>`
        : "";

    this.body.innerHTML = `
      ${issueBlock}
      <p style="margin:0 0 10px;">
        <strong>${escapeHtml(t("diagnostics.summaryLabel"))}</strong>
        Mathscape ${escapeHtml(d.appVersion)} · ${escapeHtml(d.os)}/${escapeHtml(d.arch)} (${escapeHtml(d.buildMode)})
      </p>
      <ul style="margin:0 0 12px 18px;padding:0;display:flex;flex-direction:column;gap:6px;">
        <li>${badge(d.mcpCli.helpOk)} <strong>mathscape mcp</strong>: <code>${cliDesc}</code></li>
        <li>${badge(d.skillPack.ok)} <strong>Skill</strong>: ${skillDesc}</li>
        <li>${badge(d.inkpad.ready)} <strong>InkPad</strong>: ${d.inkpad.embeddedFiles} files</li>
        <li><strong>GUI PATH</strong>: ${d.guiPath.effectiveEntryCount} entries${d.guiPath.enriched ? ` (+${d.guiPath.addedEntries.length})` : ""}</li>
      </ul>
      <p style="margin:0 0 6px;"><strong>${escapeHtml(t("diagnostics.capabilitiesHeading"))}</strong></p>
      <ul style="margin:0 0 12px 18px;padding:0;display:flex;flex-direction:column;gap:3px;">${capRows}</ul>
      <p style="margin:0 0 4px;"><strong>${escapeHtml(t("diagnostics.pathsHeading"))}</strong></p>
      <ul style="margin:0 0 0 18px;padding:0;font-size:12px;opacity:0.85;word-break:break-all;">
        <li>Workspace: <code>${escapeHtml(d.workspaceRoot)}</code></li>
        ${d.resourceDir ? `<li>Resources: <code>${escapeHtml(d.resourceDir)}</code></li>` : ""}
        ${d.diagnosticsLogPath ? `<li>Log: <code>${escapeHtml(d.diagnosticsLogPath)}</code></li>` : ""}
      </ul>
    `;
  }
}
