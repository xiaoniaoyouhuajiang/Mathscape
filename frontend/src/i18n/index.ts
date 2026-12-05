import { invoke } from "@tauri-apps/api/core";
import {
  DEFAULT_LOCALE,
  LOCALE_CHANGED,
  LOCALE_STORAGE_KEY,
  getLocale,
  isLocale,
  setActiveLocale,
  type Locale,
} from "./core";

export {
  DEFAULT_LOCALE,
  LOCALES,
  LOCALE_CHANGED,
  LOCALE_STORAGE_KEY,
  formatDateTime,
  getLocale,
  hasMessage,
  isLocale,
  t,
  type Locale,
  type MessageKey,
  type Messages,
} from "./core";

/** Resolves once the desktop backend, which also names shared objects, uses `current`. */
async function applyDocumentLang(): Promise<void> {
  const current = getLocale();
  if (typeof document !== "undefined") document.documentElement.lang = current;
  if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) {
    await invoke("set_display_locale", { locale: current }).catch(() => undefined);
  }
}

/** `t()` switches at once; `LOCALE_CHANGED` fires after the backend has switched, so listeners can reload backend-named data. */
export async function setLocale(locale: Locale): Promise<void> {
  setActiveLocale(locale);
  try { localStorage.setItem(LOCALE_STORAGE_KEY, locale); } catch { /* Restricted storage: keep this session usable. */ }
  await applyDocumentLang();
  if (getLocale() !== locale) return; // A later switch won; it announces itself.
  if (typeof window !== "undefined") window.dispatchEvent(new CustomEvent(LOCALE_CHANGED, { detail: { locale } }));
}

/**
 * Restores the saved locale. The default stays zh-CN rather than following the
 * system language until the English dictionary covers the whole UI.
 */
export function initializeLocale(): Promise<void> {
  try {
    const saved = localStorage.getItem(LOCALE_STORAGE_KEY);
    setActiveLocale(isLocale(saved) ? saved : DEFAULT_LOCALE);
  } catch { setActiveLocale(DEFAULT_LOCALE); }
  return applyDocumentLang();
}
