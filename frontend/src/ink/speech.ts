/**
 * Lightweight, zero-dependency Web Speech API dictation helper for both
 * iPad InkPad (Safari HTTPS) and Desktop Ink Workspace.
 *
 * Speech is ALWAYS transcribed into the editable text input first — never sent
 * as raw audio to the agent harness — so users can review math terminology
 * before submitting to Xiao-Pi. When the runtime lacks SpeechRecognition,
 * `isSpeechDictationSupported()` returns `false` and the mic button stays hidden.
 */

export type SpeechDictationErrorKind = "denied" | "no_speech" | "unavailable";

interface BrowserSpeechAlternative {
  readonly transcript: string;
}

interface BrowserSpeechResult {
  readonly isFinal: boolean;
  readonly length: number;
  readonly [index: number]: BrowserSpeechAlternative | undefined;
}

interface BrowserSpeechResultList {
  readonly length: number;
  readonly [index: number]: BrowserSpeechResult | undefined;
}

interface BrowserSpeechEvent {
  readonly resultIndex?: number;
  readonly results: BrowserSpeechResultList;
}

interface BrowserSpeechErrorEvent {
  readonly error?: string;
}

interface BrowserSpeechRecognition {
  lang: string;
  continuous: boolean;
  interimResults: boolean;
  maxAlternatives: number;
  onstart: (() => void) | null;
  onresult: ((event: BrowserSpeechEvent) => void) | null;
  onerror: ((event: BrowserSpeechErrorEvent) => void) | null;
  onend: (() => void) | null;
  start(): void;
  stop(): void;
  abort(): void;
}

type BrowserSpeechConstructor = new () => BrowserSpeechRecognition;

function getSpeechConstructor(): BrowserSpeechConstructor | undefined {
  if (typeof window === "undefined") return undefined;
  const host = window as unknown as {
    SpeechRecognition?: BrowserSpeechConstructor;
    webkitSpeechRecognition?: BrowserSpeechConstructor;
  };
  return host.SpeechRecognition ?? host.webkitSpeechRecognition;
}

export function isSpeechDictationSupported(): boolean {
  return typeof getSpeechConstructor() === "function";
}

export interface SpeechDictationCallbacks {
  getLang: () => string;
  onStateChange: (listening: boolean) => void;
  onTranscript: (text: string, isFinal: boolean) => void;
  onStarting: (starting: boolean) => void;
  onError: (kind: SpeechDictationErrorKind, code: string) => void;
}

export class SpeechDictationController {
  private recognition: BrowserSpeechRecognition | undefined;
  private listening = false;
  private startupTimer?: ReturnType<typeof setTimeout>;
  private disposed = false;

  constructor(private readonly callbacks: SpeechDictationCallbacks) {}

  isSupported(): boolean {
    return isSpeechDictationSupported();
  }

  isListening(): boolean {
    return this.listening;
  }

  toggle(): boolean {
    if (this.listening) {
      this.stop();
      return false;
    }
    return this.start();
  }

  start(): boolean {
    if (this.disposed) return false;
    if (this.recognition) return true;
    const Ctor = getSpeechConstructor();
    if (!Ctor) {
      this.callbacks.onError("unavailable", "unsupported");
      return false;
    }
    let hasText = false;
    try {
      const rec = new Ctor();
      rec.lang = this.callbacks.getLang();
      rec.continuous = false;
      rec.interimResults = true;
      rec.maxAlternatives = 1;

      rec.onstart = () => {
        if (this.recognition !== rec || this.disposed) return;
        this.endStartup();
        this.setListening(true);
      };

      rec.onresult = event => {
        if (this.recognition !== rec || this.disposed) return;
        let finalPart = "";
        let interimPart = "";
        for (let i = 0; i < event.results.length; i++) {
          const result = event.results[i];
          const text = result?.[0]?.transcript ?? "";
          if (!text) continue;
          if (result?.isFinal) finalPart += text;
          else interimPart += text;
        }
        const combined = (finalPart + interimPart).trim();
        if (combined) {
          hasText = true;
          this.callbacks.onTranscript(combined, interimPart.length === 0 && finalPart.length > 0);
        }
      };

      rec.onerror = event => {
        if (this.recognition !== rec || this.disposed) return;
        const code = String(event?.error || "unknown");
        if (code === "not-allowed" || code === "service-not-allowed") {
          this.callbacks.onError("denied", code);
        } else if (code === "no-speech") {
          this.callbacks.onError("no_speech", code);
        } else {
          this.callbacks.onError("unavailable", code);
        }
        this.finish(rec);
      };

      rec.onend = () => {
        if (this.recognition !== rec) return;
        if (!hasText) this.callbacks.onError("no_speech", "no-result");
        this.finish(rec);
      };

      this.recognition = rec;
      this.callbacks.onStarting(true);
      this.startupTimer = setTimeout(() => {
        if (this.recognition !== rec) return;
        this.abort();
        this.callbacks.onError("unavailable", "start-timeout");
      }, 12000);
      rec.start();
      return true;
    } catch (error) {
      this.abort();
      this.callbacks.onError("unavailable", error instanceof Error ? error.name : "start-failed");
      return false;
    }
  }

  stop(): void {
    const rec = this.recognition;
    if (!rec) {
      this.setListening(false);
      return;
    }
    if (!this.listening) return this.abort();
    rec.onerror = () => this.finish(rec);
    rec.onend = () => this.finish(rec);
    try { rec.stop(); } catch { this.finish(rec); }
  }

  abort(): void {
    const rec = this.recognition;
    if (!rec) {
      this.setListening(false);
      return;
    }
    this.recognition = undefined;
    this.endStartup();
    this.setListening(false);
    try { rec.abort(); } catch { /* ignore */ }
  }

  dispose(): void {
    this.disposed = true;
    this.abort();
  }

  private finish(rec: BrowserSpeechRecognition): void {
    if (this.recognition !== rec) return;
    this.recognition = undefined;
    this.endStartup();
    this.setListening(false);
  }

  private endStartup(): void {
    clearTimeout(this.startupTimer);
    this.startupTimer = undefined;
    if (!this.disposed) this.callbacks.onStarting(false);
  }

  private setListening(active: boolean): void {
    if (this.listening === active) return;
    this.listening = active;
    if (!this.disposed) this.callbacks.onStateChange(active);
  }
}
