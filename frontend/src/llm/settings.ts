import { THEME_CHANGED, getTheme, setTheme } from "../shell/theme-manager";
import { MAP_STYLE_CHANGED, getMapStyle, setMapStyle } from "../shell/map-style";
import { invoke } from "@tauri-apps/api/core";
import { eventBus } from "../core/events";
import { motionPreference, setMotionPreference, type MotionPreference } from "../core/motion";
import { createMapStylePickerCards, createThemePickerCards } from "./display-cards";

import "./settings.css";
import {
  announceWorkspaceSettings,
  getLoogleResidentStatus,
  getWorkspaceSettings,
  saveWorkspaceSettings,
  type CurationGrantScope,
  type CurationNetworkPolicy,
  type DiscoveryAdmissionPreference,
  type WorkspaceSettings,
} from "../workspace-settings";
import { LOCALE_CHANGED, getLocale, setLocale, t, type Locale } from "../i18n";
import { applyDomI18n } from "../i18n/dom";

type WireProtocol =
  | "open_ai_chat_completions"
  | "open_ai_responses"
  | "anthropic_messages"
  | "gemini_generate_content"
  | "ollama_native";

interface LlmProfileView {
  display_name?: string | null;
  id: string;
  provider: string;
  wire_protocol: WireProtocol;
  model: string;
  endpoint: string | null;
  is_default: boolean;
  has_credential: boolean;
}

interface LlmSettingsSnapshot {
  profiles: LlmProfileView[];
  default_profile_id: string | null;
}

interface LlmConnectionTest {
  profile_id: string;
  provider_model: string;
  elapsed_ms: number;
  response_preview: string;
  input_tokens: number | null;
  output_tokens: number | null;
}

type Toast = (message: string, kind: "success" | "error") => void;

const presets: Record<string, { protocol: WireProtocol; needsEndpoint: boolean }> = {
  openai: { protocol: "open_ai_chat_completions", needsEndpoint: false },
  anthropic: { protocol: "anthropic_messages", needsEndpoint: false },
  gemini: { protocol: "gemini_generate_content", needsEndpoint: false },
  deepseek: { protocol: "open_ai_chat_completions", needsEndpoint: false },
  groq: { protocol: "open_ai_chat_completions", needsEndpoint: false },
  openrouter: { protocol: "open_ai_chat_completions", needsEndpoint: false },
  moonshot: { protocol: "open_ai_chat_completions", needsEndpoint: false },
  aliyun: { protocol: "open_ai_chat_completions", needsEndpoint: false },
  zai: { protocol: "open_ai_chat_completions", needsEndpoint: false },
  xai: { protocol: "open_ai_chat_completions", needsEndpoint: false },
  together: { protocol: "open_ai_chat_completions", needsEndpoint: false },
  fireworks: { protocol: "open_ai_chat_completions", needsEndpoint: false },
  aihubmix: { protocol: "open_ai_chat_completions", needsEndpoint: false },
  minimax: { protocol: "anthropic_messages", needsEndpoint: false },
  ollama: { protocol: "ollama_native", needsEndpoint: false },
  "custom-relay": { protocol: "open_ai_chat_completions", needsEndpoint: true },
};

export class LlmSettingsController {
  private readonly host: HTMLElement;
  private readonly overlay: HTMLElement;
  private readonly form: HTMLFormElement;
  private readonly workspaceForm: HTMLFormElement;
  private readonly admission: HTMLSelectElement;
  private readonly discoveryTimeout: HTMLInputElement;
  private readonly connectTimeout: HTMLInputElement;
  private readonly loogleResident: HTMLInputElement;
  private readonly motion: HTMLSelectElement;
  private readonly loogleResidentNote: HTMLElement;
  private readonly curationNetwork: HTMLSelectElement;
  private readonly curationGrantScope: HTMLSelectElement;
  private readonly curationMaxItems: HTMLInputElement;
  private readonly curationMaxFileMib: HTMLInputElement;
  private readonly workspaceResult: HTMLElement;
  private readonly workspaceSaveButton: HTMLButtonElement;
  private readonly provider: HTMLSelectElement;
  private readonly protocol: HTMLSelectElement;
  private readonly model: HTMLInputElement;
  private readonly endpoint: HTMLInputElement;
  private readonly apiKey: HTMLInputElement;
  private readonly clearKey: HTMLInputElement;
  private readonly credentialState: HTMLElement;
  private readonly endpointNote: HTMLElement;
  private readonly result: HTMLElement;
  private readonly saveButton: HTMLButtonElement;
  private readonly testButton: HTMLButtonElement;
  private current: LlmProfileView | null = null;
  private profiles: LlmProfileView[] = [];
  private defaultId: string | null = null;
  private draftId = "desktop-default";
  private profileSelect!: HTMLSelectElement;
  private profileName!: HTMLInputElement;
  private loogleStatusMode: "default" | "forcedOff" | "unavailable" = "default";
  private syncLocaleButtons: (() => void) | null = null;
  private themePickerRefresh: (() => void) | null = null;
  private mapStylePickerRefresh: (() => void) | null = null;

  constructor(
    host: HTMLElement,
    private readonly trigger: HTMLButtonElement,
    private readonly triggerLabel: HTMLElement,
    private readonly toast: Toast,
  ) {
    this.host = host;
    host.innerHTML = `
      <div class="settings-overlay" hidden>
        <section class="settings-dialog" role="dialog" aria-modal="true" aria-labelledby="mathscape-settings-title">
          <header class="settings-header">
            <div>
              <span class="settings-eyebrow">WORKSPACE CONTROL</span>
              <h2 id="mathscape-settings-title" data-i18n="settings.title">${t("settings.title")}</h2>
              <p data-i18n="settings.subtitle">${t("settings.subtitle")}</p>
            </div>
            <button class="settings-close" type="button" data-i18n-aria="settings.close" aria-label="${t("settings.close")}">×</button>
          </header>
          <section class="motion-settings settings-section">
            <div class="settings-section-heading">
              <div>
                <span class="settings-eyebrow">DISPLAY</span>
                <h3 data-i18n="settings.display.heading">${t("settings.display.heading")}</h3>
              </div>
              <span class="settings-scope" data-i18n="settings.display.scope">${t("settings.display.scope")}</span>
            </div>
            <div class="settings-field locale-picker-field">
              <span id="settings-locale-heading" data-i18n="locale.settingsHeading">${t("locale.settingsHeading")}</span>
              <div class="locale-picker-group" role="radiogroup" aria-labelledby="settings-locale-heading">
                <button type="button" role="radio" class="locale-choice-pill" data-locale-choice="zh-CN" aria-checked="true">${t("locale.zhCN")}</button>
                <button type="button" role="radio" class="locale-choice-pill" data-locale-choice="en" aria-checked="false">${t("locale.en")}</button>
              </div>
              <small data-i18n="locale.settingsHint">${t("locale.settingsHint")}</small>
            </div>
            <div class="settings-field display-picker-field">
              <span id="settings-theme-heading" data-i18n="settings.theme.heading">${t("settings.theme.heading")}</span>
              <div class="theme-picker-mount"></div>
              <small data-i18n="settings.theme.hint">${t("settings.theme.hint")}</small>
            </div>
            <div class="settings-field display-picker-field">
              <span id="settings-mapstyle-heading" data-i18n="settings.mapStyle.heading">${t("settings.mapStyle.heading")}</span>
              <div class="mapstyle-picker-mount"></div>
              <small data-i18n="settings.mapStyle.hint">${t("settings.mapStyle.hint")}</small>
            </div>
            <label class="settings-field">
              <span data-i18n="settings.motion.heading">${t("settings.motion.heading")}</span>
              <select name="reduce-motion">
                <option value="system" data-i18n="settings.motion.system">${t("settings.motion.system")}</option>
                <option value="on" data-i18n="settings.motion.on">${t("settings.motion.on")}</option>
                <option value="off" data-i18n="settings.motion.off">${t("settings.motion.off")}</option>
              </select>
              <small data-i18n="settings.motion.hint">${t("settings.motion.hint")}</small>
            </label>
          </section>
          <form class="workspace-settings-form settings-section">
            <div class="settings-section-heading">
              <div>
                <span class="settings-eyebrow">MAP CONSTRUCTION</span>
                <h3 data-i18n="settings.discovery.heading">${t("settings.discovery.heading")}</h3>
              </div>
              <span class="settings-scope">Workspace</span>
            </div>
            <label class="settings-field">
              <span data-i18n="settings.discovery.admission">${t("settings.discovery.admission")}</span>
              <select name="discovery-admission">
                <option value="review_before_publish" data-i18n="settings.discovery.admission.review">${t("settings.discovery.admission.review")}</option>
                <option value="automatic_candidate" data-i18n="settings.discovery.admission.auto">${t("settings.discovery.admission.auto")}</option>
                <option value="ask_each_run" data-i18n="settings.discovery.admission.ask">${t("settings.discovery.admission.ask")}</option>
              </select>
              <small data-i18n="settings.discovery.admissionHint">${t("settings.discovery.admissionHint")}</small>
            </label>
            <label class="settings-field">
              <span data-i18n="settings.discovery.timeout">${t("settings.discovery.timeout")}</span>
              <input name="discovery-timeout" type="number" min="30" max="1800" step="1" required />
              <small data-i18n="settings.discovery.timeoutHint">${t("settings.discovery.timeoutHint")}</small>
            </label>
            <details class="settings-advanced">
              <summary data-i18n="settings.discovery.advanced">${t("settings.discovery.advanced")}</summary>
              <label class="settings-field">
                <span data-i18n="settings.discovery.connectTimeout">${t("settings.discovery.connectTimeout")}</span>
                <input name="connect-timeout" type="number" min="5" max="60" step="1" required />
                <small data-i18n="settings.discovery.connectTimeoutHint">${t("settings.discovery.connectTimeoutHint")}</small>
              </label>
            </details>
            <div class="settings-field loogle-resident-setting">
              <label class="clear-key-field">
                <input name="loogle-resident" type="checkbox" />
                <span data-i18n="settings.loogle.label">${t("settings.loogle.label")}</span>
              </label>
              <small class="loogle-resident-note">${t("settings.loogle.note")}</small>
            </div>
            <fieldset class="settings-field curation-settings">
              <legend data-i18n="settings.curation.heading">${t("settings.curation.heading")}</legend>
              <label class="settings-field">
                <span data-i18n="settings.curation.network">${t("settings.curation.network")}</span>
                <select name="curation-network">
                  <option value="allowed" data-i18n="settings.curation.network.allowed">${t("settings.curation.network.allowed")}</option>
                  <option value="off" data-i18n="settings.curation.network.off">${t("settings.curation.network.off")}</option>
                </select>
              </label>
              <label class="settings-field">
                <span data-i18n="settings.curation.grantScope">${t("settings.curation.grantScope")}</span>
                <select name="curation-grant-scope">
                  <option value="round" data-i18n="settings.curation.grantScope.round">${t("settings.curation.grantScope.round")}</option>
                  <option value="session" data-i18n="settings.curation.grantScope.session">${t("settings.curation.grantScope.session")}</option>
                  <option value="inquiry" data-i18n="settings.curation.grantScope.inquiry">${t("settings.curation.grantScope.inquiry")}</option>
                </select>
                <small data-i18n="settings.curation.grantHint">${t("settings.curation.grantHint")}</small>
              </label>
              <label class="settings-field">
                <span data-i18n="settings.curation.maxItems">${t("settings.curation.maxItems")}</span>
                <input name="curation-max-items" type="number" min="1" max="200" step="1" required />
              </label>
              <label class="settings-field">
                <span data-i18n="settings.curation.maxFileMib">${t("settings.curation.maxFileMib")}</span>
                <input name="curation-max-file-mib" type="number" min="1" max="64" step="1" required />
              </label>
            </fieldset>
            <div class="workspace-settings-result settings-result" aria-live="polite" hidden></div>
            <footer class="settings-actions compact-actions">
              <button class="settings-primary save-workspace-settings" type="submit" data-i18n="settings.workspace.save">${t("settings.workspace.save")}</button>
            </footer>
          </form>
          <form class="llm-settings-form">
            <div class="settings-section-heading">
              <div>
                <span class="settings-eyebrow">MODEL RUNTIME</span>
                <h3 data-i18n="settings.llm.heading">${t("settings.llm.heading")}</h3>
              </div>
              <span class="settings-scope">Workspace + Keychain</span>
            </div>
            <label class="settings-field"><span data-i18n="settings.llm.savedProfile">${t("settings.llm.savedProfile")}</span><select name="saved-profile"></select></label>
            <div class="settings-actions"><button type="button" class="new-profile" data-i18n="settings.llm.newProfileBtn">${t("settings.llm.newProfileBtn")}</button><button type="button" class="default-profile" data-i18n="settings.llm.setDefaultBtn">${t("settings.llm.setDefaultBtn")}</button></div>
            <label class="settings-field"><span data-i18n="settings.llm.profileName">${t("settings.llm.profileName")}</span><input name="profile-name" maxlength="120" required data-i18n-placeholder="settings.llm.profileNamePlaceholder" placeholder="${t("settings.llm.profileNamePlaceholder")}" /></label>
            <div class="settings-grid">
              <label class="settings-field">
                <span data-i18n="settings.llm.provider">${t("settings.llm.provider")}</span>
                <select name="provider">
                  <option value="openai">OpenAI</option>
                  <option value="anthropic">Anthropic</option>
                  <option value="gemini">Google Gemini</option>
                  <option value="deepseek">DeepSeek</option>
                  <option value="groq">Groq</option>
                  <option value="openrouter">OpenRouter</option>
                  <option value="moonshot">Moonshot</option>
                  <option value="aliyun" data-i18n="settings.llm.provider.aliyun">${t("settings.llm.provider.aliyun")}</option>
                  <option value="zai" data-i18n="settings.llm.provider.zai">${t("settings.llm.provider.zai")}</option>
                  <option value="xai">xAI</option>
                  <option value="together">Together AI</option>
                  <option value="fireworks">Fireworks AI</option>
                  <option value="aihubmix">AIHubMix</option>
                  <option value="minimax">MiniMax</option>
                  <option value="ollama" data-i18n="settings.llm.provider.ollama">${t("settings.llm.provider.ollama")}</option>
                  <option value="custom-relay" data-i18n="settings.llm.provider.customRelay">${t("settings.llm.provider.customRelay")}</option>
                </select>
              </label>
              <label class="settings-field">
                <span data-i18n="settings.llm.protocol">${t("settings.llm.protocol")}</span>
                <select name="protocol">
                  <option value="open_ai_chat_completions">OpenAI Chat Completions</option>
                  <option value="open_ai_responses">OpenAI Responses</option>
                  <option value="anthropic_messages">Anthropic Messages</option>
                  <option value="gemini_generate_content">Gemini GenerateContent</option>
                  <option value="ollama_native">Ollama Native</option>
                </select>
              </label>
            </div>
            <label class="settings-field">
              <span data-i18n="settings.llm.modelId">${t("settings.llm.modelId")}</span>
              <input name="model" type="text" autocomplete="off" required
                data-i18n-placeholder="settings.llm.modelIdPlaceholder" placeholder="${t("settings.llm.modelIdPlaceholder")}" />
            </label>
            <label class="settings-field">
              <span data-i18n="settings.llm.endpoint">${t("settings.llm.endpoint")}</span>
              <input name="endpoint" type="url" inputmode="url" autocomplete="off"
                placeholder="https://relay.example/v1/" />
              <small class="endpoint-note">${t("settings.llm.endpointDefaultNote")}</small>
            </label>
            <label class="settings-field">
              <span data-i18n="settings.llm.apiKey">${t("settings.llm.apiKey")}</span>
              <input name="api-key" type="password" autocomplete="new-password"
                data-i18n-placeholder="settings.llm.apiKeyPlaceholder" placeholder="${t("settings.llm.apiKeyPlaceholder")}" />
              <small class="credential-state">${t("settings.llm.credInitial")}</small>
            </label>
            <label class="clear-key-field">
              <input name="clear-key" type="checkbox" />
              <span data-i18n="settings.llm.clearKey">${t("settings.llm.clearKey")}</span>
            </label>
            <p class="connection-test-note" data-i18n="settings.llm.testNote">${t("settings.llm.testNote")}</p>
            <div class="llm-settings-result settings-result" aria-live="polite" hidden></div>
            <footer class="settings-actions">
              <button class="settings-secondary cancel-settings" type="button" data-i18n="settings.llm.cancel">${t("settings.llm.cancel")}</button>
              <button class="settings-secondary test-settings" type="button" data-i18n="settings.llm.saveAndTest">${t("settings.llm.saveAndTest")}</button>
              <button class="settings-primary save-settings" type="submit" data-i18n="settings.llm.save">${t("settings.llm.save")}</button>
            </footer>
          </form>
        </section>
      </div>
    `;
    this.overlay = required<HTMLElement>(host, ".settings-overlay");
    const localeButtons = [...host.querySelectorAll<HTMLButtonElement>(".locale-choice-pill")];
    const syncLocale = () => {
      const current = getLocale();
      for (const btn of localeButtons) {
        const active = btn.dataset.localeChoice === current;
        btn.classList.toggle("is-selected", active);
        btn.setAttribute("aria-checked", String(active));
      }
    };
    for (const btn of localeButtons) {
      btn.addEventListener("click", () => {
        const next = btn.dataset.localeChoice as Locale | undefined;
        if (next && next !== getLocale()) void setLocale(next);
      });
    }
    this.syncLocaleButtons = syncLocale;
    syncLocale();

    const themePicker = createThemePickerCards((next) => setTheme(next));
    themePicker.element.setAttribute("aria-labelledby", "settings-theme-heading");
    required<HTMLElement>(host, ".theme-picker-mount").replaceWith(themePicker.element);
    this.themePickerRefresh = () => themePicker.refreshLocale();
    const syncTheme = () => themePicker.sync(getTheme());
    syncTheme();
    window.addEventListener(THEME_CHANGED, syncTheme);

    const mapStylePicker = createMapStylePickerCards((next) => setMapStyle(next));
    mapStylePicker.element.setAttribute("aria-labelledby", "settings-mapstyle-heading");
    required<HTMLElement>(host, ".mapstyle-picker-mount").replaceWith(mapStylePicker.element);
    this.mapStylePickerRefresh = () => mapStylePicker.refreshLocale();
    const syncMapStyle = () => mapStylePicker.sync(getMapStyle());
    syncMapStyle();
    window.addEventListener(MAP_STYLE_CHANGED, syncMapStyle);
    this.form = required<HTMLFormElement>(host, ".llm-settings-form");
    this.workspaceForm = required<HTMLFormElement>(host, ".workspace-settings-form");
    this.admission = required<HTMLSelectElement>(host, "select[name=discovery-admission]");
    this.discoveryTimeout = required<HTMLInputElement>(host, "input[name=discovery-timeout]");
    this.connectTimeout = required<HTMLInputElement>(host, "input[name=connect-timeout]");
    this.loogleResident = required<HTMLInputElement>(host, "input[name=loogle-resident]");
    this.loogleResidentNote = required<HTMLElement>(host, ".loogle-resident-note");
    this.curationNetwork = required<HTMLSelectElement>(host, "select[name=curation-network]");
    this.curationGrantScope = required<HTMLSelectElement>(host, "select[name=curation-grant-scope]");
    this.curationMaxItems = required<HTMLInputElement>(host, "input[name=curation-max-items]");
    this.curationMaxFileMib = required<HTMLInputElement>(host, "input[name=curation-max-file-mib]");
    this.workspaceResult = required<HTMLElement>(host, ".workspace-settings-result");
    this.workspaceSaveButton = required<HTMLButtonElement>(host, ".save-workspace-settings");
    this.provider = required<HTMLSelectElement>(host, "select[name=provider]");
    this.protocol = required<HTMLSelectElement>(host, "select[name=protocol]");
    this.model = required<HTMLInputElement>(host, "input[name=model]");
    this.endpoint = required<HTMLInputElement>(host, "input[name=endpoint]");
    this.apiKey = required<HTMLInputElement>(host, "input[name=api-key]");
    this.clearKey = required<HTMLInputElement>(host, "input[name=clear-key]");
    this.credentialState = required<HTMLElement>(host, ".credential-state");
    this.endpointNote = required<HTMLElement>(host, ".endpoint-note");
    this.result = required<HTMLElement>(host, ".llm-settings-result");
    this.saveButton = required<HTMLButtonElement>(host, ".save-settings");
    this.testButton = required<HTMLButtonElement>(host, ".test-settings");

    const motion = required<HTMLSelectElement>(host, "select[name=reduce-motion]");
    motion.value = motionPreference();
    motion.onchange = () => setMotionPreference(motion.value as MotionPreference);
    this.motion = motion;
    this.trigger.onclick = () => void this.open();
    eventBus.on("open-settings", () => void this.open());
    this.profileSelect = required<HTMLSelectElement>(host, "select[name=saved-profile]");
    this.profileName = required<HTMLInputElement>(host, "input[name=profile-name]");
    this.profileSelect.onchange = () => {
      this.current = this.profiles.find(p => p.id === this.profileSelect.value) ?? null;
      this.draftId = this.current?.id ?? `profile-${crypto.randomUUID()}`;
      this.populateForm();
    };
    required<HTMLButtonElement>(host, ".new-profile").onclick = () => {
      this.current = null;
      this.draftId = `profile-${crypto.randomUUID()}`;
      this.profileSelect.value = "";
      this.populateForm();
      this.profileName.focus();
    };
    required<HTMLButtonElement>(host, ".default-profile").onclick = async () => {
      if (!this.current) { this.showResult(t("settings.llm.saveFirst"), false); return; }
      this.setBusy(true, t("settings.llm.switchingDefault"));
      try {
        this.applySnapshot(await invoke<LlmSettingsSnapshot>("set_default_llm_profile", { profileId: this.current.id }));
        this.showResult(t("settings.llm.switchedDefault"), true);
      } catch (error) { this.showResult(errorMessage(error), false); }
      finally { this.setBusy(false); }
    };
    required<HTMLButtonElement>(host, ".settings-close").onclick = () => this.close();
    required<HTMLButtonElement>(host, ".cancel-settings").onclick = () => this.close();
    this.overlay.addEventListener("click", (event) => {
      if (event.target === this.overlay) this.close();
    });
    this.provider.onchange = () => this.applyProviderPreset();
    this.clearKey.onchange = () => {
      this.apiKey.disabled = this.clearKey.checked;
      if (this.clearKey.checked) this.apiKey.value = "";
    };
    this.form.onsubmit = (event) => {
      event.preventDefault();
      void this.save(false);
    };
    this.workspaceForm.onsubmit = (event) => {
      event.preventDefault();
      void this.saveWorkspacePolicy();
    };
    this.testButton.onclick = () => void this.save(true);
    window.addEventListener(LOCALE_CHANGED, () => this.refreshLocaleCopy());
  }

  private refreshLocaleCopy(): void {
    applyDomI18n(this.host);
    this.syncLocaleButtons?.();
    this.themePickerRefresh?.();
    this.mapStylePickerRefresh?.();
    this.triggerLabel.textContent = t("shell.settings.button");
    this.renderProfileSelectOptions();
    this.populateCredentialState();
    this.applyProviderPreset(false);
    this.renderLoogleNote();
  }

  private renderLoogleNote(): void {
    this.loogleResidentNote.textContent = this.loogleStatusMode === "forcedOff"
      ? t("settings.loogle.forcedOff")
      : this.loogleStatusMode === "unavailable"
        ? t("settings.loogle.unavailable")
        : t("settings.loogle.note");
  }

  private renderProfileSelectOptions(): void {
    const selected = this.profileSelect.value || this.current?.id || "";
    this.profileSelect.replaceChildren(
      new Option(t("settings.llm.newProfileOption"), ""),
      ...this.profiles.map(p => new Option(`${p.display_name ?? p.model}${p.id === this.defaultId ? t("settings.llm.defaultSuffix") : ""}`, p.id)),
    );
    this.profileSelect.value = selected;
  }

  async loadSummary(): Promise<void> {
    try {
      const snapshot = await invoke<LlmSettingsSnapshot>("get_llm_settings");
      this.applySnapshot(snapshot);
      this.trigger.classList.toggle("is-configured", this.current !== null);
      this.triggerLabel.textContent = t("shell.settings.button");
    } catch {
      this.triggerLabel.textContent = t("shell.settings.button");
      this.trigger.classList.remove("is-configured");
    }
  }

  private async open(): Promise<void> {
    await this.loadSummary();
    this.populateForm();
    this.result.hidden = true;
    this.workspaceResult.hidden = true;
    this.motion.value = motionPreference();
    this.refreshLocaleCopy();
    this.overlay.hidden = false;
    this.admission.focus();
    try {
      this.populateWorkspaceForm(await getWorkspaceSettings());
    } catch (error: unknown) {
      this.showWorkspaceResult(errorMessage(error), false);
    }
    await this.loadLoogleResidentStatus();
  }

  private async loadLoogleResidentStatus(): Promise<void> {
    let status = null;
    try {
      status = await getLoogleResidentStatus();
    } catch {
      status = null;
    }
    const forcedOff = status?.forced_off === true;
    const unavailable = status?.available === false;
    this.loogleResident.disabled = forcedOff || unavailable;
    this.loogleStatusMode = forcedOff ? "forcedOff" : unavailable ? "unavailable" : "default";
    this.renderLoogleNote();
  }

  private close(): void {
    this.overlay.hidden = true;
    this.apiKey.value = "";
  }

  private applySnapshot(snapshot: LlmSettingsSnapshot): void {
    this.profiles = snapshot.profiles;
    this.defaultId = snapshot.default_profile_id;
    this.current = snapshot.profiles.find(p => p.id === this.draftId) ?? snapshot.profiles.find(
      (profile) => profile.id === snapshot.default_profile_id,
    ) ?? snapshot.profiles[0] ?? null;
    this.draftId = this.current?.id ?? this.draftId;
    this.renderProfileSelectOptions();
    this.profileSelect.value = this.current?.id ?? "";
  }

  private populateForm(): void {
    const profile = this.current;
    this.profileName.value = profile?.display_name ?? profile?.model ?? "";
    this.provider.value = profile?.provider ?? "openai";
    if (!(this.provider.value in presets)) this.provider.value = "custom-relay";
    this.protocol.value = profile?.wire_protocol ?? presets[this.provider.value].protocol;
    this.model.value = profile?.model ?? "";
    this.endpoint.value = profile?.endpoint ?? "";
    this.apiKey.value = "";
    this.clearKey.checked = false;
    this.apiKey.disabled = false;
    this.populateCredentialState();
    this.applyProviderPreset(false);
  }

  private populateWorkspaceForm(settings: WorkspaceSettings): void {
    this.admission.value = settings.discovery_admission;
    this.discoveryTimeout.value = String(settings.discovery_timeout_seconds);
    this.connectTimeout.value = String(settings.connect_timeout_seconds);
    this.loogleResident.checked = settings.loogle_resident !== false;
    this.curationNetwork.value = settings.curation_network ?? "allowed";
    this.curationGrantScope.value = settings.curation_grant_scope ?? "round";
    this.curationMaxItems.value = String(settings.curation_max_items ?? 30);
    this.curationMaxFileMib.value = String(settings.curation_max_file_mib ?? 8);
  }

  private async saveWorkspacePolicy(): Promise<void> {
    if (!this.workspaceForm.reportValidity()) return;
    this.workspaceSaveButton.disabled = true;
    this.workspaceSaveButton.textContent = t("settings.workspace.saving");
    this.showWorkspaceResult(t("settings.workspace.savingNotice"), true);
    try {
      const settings = await saveWorkspaceSettings({
        discovery_admission: this.admission.value as DiscoveryAdmissionPreference,
        discovery_timeout_seconds: this.discoveryTimeout.valueAsNumber,
        connect_timeout_seconds: this.connectTimeout.valueAsNumber,
        loogle_resident: this.loogleResident.checked,
        curation_network: this.curationNetwork.value as CurationNetworkPolicy,
        curation_grant_scope: this.curationGrantScope.value as CurationGrantScope,
        curation_max_items: this.curationMaxItems.valueAsNumber,
        curation_max_file_mib: this.curationMaxFileMib.valueAsNumber,
      });
      this.populateWorkspaceForm(settings);
      announceWorkspaceSettings(settings);
      this.showWorkspaceResult(t("settings.workspace.savedNotice"), true);
      this.toast(t("settings.workspace.savedToast"), "success");
    } catch (error: unknown) {
      const message = errorMessage(error);
      this.showWorkspaceResult(message, false);
      this.toast(message, "error");
    } finally {
      this.workspaceSaveButton.disabled = false;
      this.workspaceSaveButton.textContent = t("settings.workspace.save");
    }
  }

  private showWorkspaceResult(message: string, success: boolean): void {
    this.workspaceResult.hidden = false;
    this.workspaceResult.dataset.kind = success ? "success" : "error";
    this.workspaceResult.textContent = message;
  }

  private applyProviderPreset(changeProtocol = true): void {
    const preset = presets[this.provider.value] ?? presets["custom-relay"];
    if (changeProtocol) this.protocol.value = preset.protocol;
    this.endpoint.required = preset.needsEndpoint;
    this.endpointNote.textContent = preset.needsEndpoint
      ? t("settings.llm.endpointRelayNote")
      : t("settings.llm.endpointOptionalNote");
  }

  private async save(testAfterSave: boolean): Promise<void> {
    if (!this.form.reportValidity()) return;
    this.setBusy(true, testAfterSave ? t("settings.llm.savingAndTesting") : t("settings.llm.saving"));
    try {
      const snapshot = await invoke<LlmSettingsSnapshot>("save_llm_profile", {
        request: {
          profile_id: this.draftId,
          display_name: this.profileName.value.trim(),
          provider: this.provider.value,
          wire_protocol: this.protocol.value,
          model: this.model.value,
          endpoint: this.endpoint.value.trim() || null,
          api_key: this.apiKey.value || null,
          clear_api_key: this.clearKey.checked,
          make_default: false,
        },
      });
      this.applySnapshot(snapshot);
      this.apiKey.value = "";
      this.clearKey.checked = false;
      this.apiKey.disabled = false;
      await this.loadSummary();
      if (testAfterSave) {
        const tested = await invoke<LlmConnectionTest>("test_llm_profile", {
          profileId: this.current?.id ?? null,
        });
        this.showResult(
          t("settings.llm.testSuccess", {
            model: tested.provider_model,
            duration: formatDuration(tested.elapsed_ms),
            preview: tested.response_preview,
          }),
          true,
        );
        this.toast(t("settings.llm.testSuccessToast"), "success");
      } else {
        this.showResult(t("settings.llm.savedNotice"), true);
        this.toast(t("settings.llm.savedToast"), "success");
      }
      this.populateCredentialState();
    } catch (error: unknown) {
      const message = errorMessage(error);
      this.showResult(message, false);
      this.toast(message, "error");
    } finally {
      this.setBusy(false);
    }
  }

  private populateCredentialState(): void {
    this.credentialState.textContent = this.current?.has_credential
      ? t("settings.llm.credSaved")
      : t("settings.llm.credUnsaved");
  }

  private showResult(message: string, success: boolean): void {
    this.result.hidden = false;
    this.result.dataset.kind = success ? "success" : "error";
    this.result.textContent = message;
  }

  private setBusy(busy: boolean, message = ""): void {
    this.form.querySelectorAll<HTMLInputElement | HTMLSelectElement | HTMLButtonElement>("input, select, button").forEach(element => element.disabled = busy);
    if (!busy) this.apiKey.disabled = this.clearKey.checked;
    this.saveButton.disabled = busy;
    this.testButton.disabled = busy;
    this.saveButton.textContent = busy ? t("settings.llm.busy") : t("settings.llm.save");
    if (busy) this.showResult(message, true);
  }
}

function required<T extends Element>(host: ParentNode, selector: string): T {
  const element = host.querySelector<T>(selector);
  if (element === null) throw new Error(`required LLM settings element is missing: ${selector}`);
  return element;
}

function errorMessage(error: unknown): string {
  return typeof error === "string" ? error : t("settings.llm.opFailed");
}

function formatDuration(milliseconds: number): string {
  return milliseconds < 1_000
    ? `${milliseconds} ms`
    : `${(milliseconds / 1_000).toFixed(1)} s`;
}
