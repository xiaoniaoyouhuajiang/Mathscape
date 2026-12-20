import { getDocument, GlobalWorkerOptions } from "pdfjs-dist/legacy/build/pdf.mjs";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import { t } from "../i18n";

export interface PageAnnotation {
  label: string;
  context?: string;
}

function wasmUrl(): string {
  // PDF.js 6 needs the decoder files at runtime for scanned PDFs using JBIG2
  // or JPEG2000. Keep this as a directory URL with a trailing slash because
  // the worker appends the fixed decoder filenames itself.
  return new URL("/pdf-assets/wasm/", document.baseURI).href;
}

/** Render only the requested pages of the verified snapshot, never a live alias. */
export async function showPages(
  body: HTMLElement,
  bytes: Uint8Array,
  first: number,
  last: number,
  live: () => boolean,
  annotation?: PageAnnotation,
) {
  GlobalWorkerOptions.workerSrc = workerUrl;
  const task = getDocument({
    data: Uint8Array.from(bytes),
    wasmUrl: wasmUrl(),
    useWorkerFetch: true,
  });
  try {
    const pdf = await task.promise;
    if (last > pdf.numPages) throw new Error();
    if (!live()) return;
    // Keep at most one page rendered. Release the worker on collapse or dock refresh.
    let n = first;
    let settled!: () => void;
    const closed = new Promise<void>(resolve => { settled = resolve; });
    const observer = new MutationObserver(() => { if (!live() || !body.parentElement?.hasAttribute("open")) settled(); });
    observer.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ["open"] });
    try {
      const display = async () => {
        if (!live()) return;
        body.textContent = t("route.pending");
        const page = await pdf.getPage(n);
        const size = page.getViewport({ scale: 1 });
        const viewport = page.getViewport({ scale: 1400 / Math.max(size.width, size.height) });
        const canvas = document.createElement("canvas");
        canvas.width = viewport.width;
        canvas.height = viewport.height;
        canvas.setAttribute("aria-label", `PDF ${n}`);
        await page.render({ canvas, viewport }).promise;
        page.cleanup();
        if (!live()) return;
        const move = (label: string, delta: number) => {
          const button = document.createElement("button");
          button.type = "button";
          button.textContent = label;
          button.disabled = n + delta < first || n + delta > last;
          button.onclick = () => {
            n += delta;
            void display().catch(() => { if (live()) body.textContent = t("route.unavailable"); settled(); });
          };
          return button;
        };
        const pageHost = document.createElement("div");
        pageHost.className = "route-pdf-page";
        pageHost.append(canvas);
        if (annotation) {
          const note = document.createElement("aside");
          note.className = "route-page-annotation";
          note.setAttribute("role", "note");
          const title = document.createElement("strong");
          title.textContent = t("route.annotation");
          const label = document.createElement("div");
          label.textContent = annotation.label;
          note.append(title, label);
          if (annotation.context) {
            const context = document.createElement("small");
            context.textContent = annotation.context;
            note.append(context);
          }
          pageHost.append(note);
        }
        body.replaceChildren(pageHost);
        if (last > first) body.append(move(t("route.previous"), -1), ` ${n} `, move(t("route.following"), 1));
      };
      await display();
      if (live() && first !== last) await closed;
    } finally { observer.disconnect(); }
  } finally { await task.destroy(); }
}
