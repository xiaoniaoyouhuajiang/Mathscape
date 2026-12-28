import { t, type MessageKey } from "../i18n";
import type { LeanProfileSummary, LeanRuntimeStatus } from "./types";

/**
 * Source-layer card for Lean profiles. Profiles are an environment /
 * external library, not workspace sources: the card only shows the recorded
 * `profile.json` state. It never builds, upgrades, or re-probes a profile,
 * and a ready profile says nothing about whether a proof is faithful.
 */
export interface LeanStatusView {
  state: string;
  ready: boolean;
  summary: string;
  profiles: LeanProfileLine[];
  problem: string;
}

export interface LeanProfileLine {
  id: string;
  ready: boolean;
  title: string;
  versions: string;
  fingerprint: string;
  problem: string | null;
}

const SOURCE_LABEL_KEY: Record<string, MessageKey> = {
  environment: "lean.source.environment",
  workspace: "lean.source.workspace",
  workspace_parent: "lean.source.workspace_parent",
  current_directory: "lean.source.current_directory",
  platform_data: "lean.source.platform_data",
};

const STATE_LABEL_KEY: Record<string, MessageKey> = {
  ready: "lean.state.ready",
  incomplete: "lean.state.incomplete",
  unverified: "lean.state.unverified",
  mismatch: "lean.state.mismatch",
};

const FINGERPRINT_LABEL_KEY: Record<string, MessageKey> = {
  verified: "lean.fp.verified",
  unverified: "lean.fp.unverified",
  incomplete: "lean.fp.incomplete",
};

export function leanProfileLine(profile: LeanProfileSummary): LeanProfileLine {
  const ready = profile.state === "ready" && profile.fingerprint_status === "verified";
  const stateKey = profile.state ? STATE_LABEL_KEY[profile.state] : undefined;
  const state = profile.state ? (stateKey ? t(stateKey) : profile.state) : t("lean.state.unreadable");
  const versions = [
    profile.lean_toolchain ? `Lean ${profile.lean_toolchain}` : null,
    profile.mathlib_reference ? `Mathlib ${profile.mathlib_reference}` : null,
    profile.detected_mathlib_revision ? `rev ${profile.detected_mathlib_revision.slice(0, 12)}` : null,
  ].filter(Boolean).join(" · ") || t("lean.versionUnknown");
  const fpKey = profile.fingerprint_status ? FINGERPRINT_LABEL_KEY[profile.fingerprint_status] : undefined;
  const fingerprintLabel = profile.fingerprint_status
    ? (fpKey ? t(fpKey) : profile.fingerprint_status)
    : t("lean.fp.none");
  const digest = profile.fingerprint_digest ? ` ${profile.fingerprint_digest.slice(0, 12)}` : "";
  return {
    id: profile.id,
    ready,
    title: t("lean.profileTitle", { id: profile.id, state }),
    versions,
    fingerprint: `${fingerprintLabel}${digest}`,
    problem: profile.problem,
  };
}

export function leanStatusView(status: LeanRuntimeStatus | undefined | null): LeanStatusView {
  if (!status || status.root === null) {
    return {
      state: t("lean.state.unconfigured"),
      ready: false,
      summary: "—",
      profiles: [],
      problem: status?.problem ?? t("lean.dirNotFound"),
    };
  }
  const profiles = status.profiles.map(leanProfileLine);
  const readyCount = profiles.filter(line => line.ready).length;
  const ready = readyCount > 0;
  const state = !status.root_exists
    ? t("lean.state.missingDir")
    : profiles.length === 0
      ? t("lean.state.noProfiles")
      : ready ? t("lean.state.ready") : t("lean.state.notReady");
  const sourceKey = status.source ? SOURCE_LABEL_KEY[status.source] : undefined;
  const source = status.source ? (sourceKey ? t(sourceKey) : status.source) : t("lean.source.unknown");
  return {
    state,
    ready,
    summary: profiles.length === 0
      ? t("lean.noRegistered")
      : t("lean.summaryCount", { total: profiles.length, ready: readyCount }),
    profiles,
    problem: status.problem ?? `${source}：${status.root}`,
  };
}

export interface LeanStatusElements {
  state: HTMLElement;
  summary: HTMLElement;
  profiles: HTMLElement;
  problem: HTMLElement;
}

export function renderLeanStatus(elements: LeanStatusElements, status: LeanRuntimeStatus | undefined): void {
  const view = leanStatusView(status);
  elements.state.textContent = view.state;
  elements.state.classList.toggle("is-ready", view.ready);
  elements.summary.textContent = view.summary;
  elements.problem.textContent = view.problem;
  const items = view.profiles.map(line => {
    const item = document.createElement("li");
    item.className = "lean-profile-item";
    item.classList.toggle("is-ready", line.ready);
    item.dataset.profileId = line.id;
    const title = document.createElement("strong");
    title.textContent = line.title;
    const versions = document.createElement("span");
    versions.textContent = line.versions;
    const fingerprint = document.createElement("span");
    fingerprint.className = "lean-fingerprint";
    fingerprint.textContent = line.fingerprint;
    item.append(title, versions, fingerprint);
    if (line.problem) {
      const problem = document.createElement("span");
      problem.textContent = line.problem;
      item.append(problem);
    }
    return item;
  });
  elements.profiles.replaceChildren(...items);
}
