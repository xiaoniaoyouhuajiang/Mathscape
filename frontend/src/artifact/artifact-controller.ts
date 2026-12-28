import { invoke } from "@tauri-apps/api/core";
import { definitionList, formatDuration, textElement } from "../core/dom";
import { errorMessage } from "../core/ipc";
import { t } from "../i18n";
import type {
  DesktopSnapshot,
  MarkdownImportBatch,
  MarkdownImportItem,
  MarkerProfileChoice,
  MaterialOrigin,
  MaterialSummary,
  MarkerRuntimeStatus,
  ParseRequest,
  PdfArtifactSummary,
  PdfImportResult,
  PdfParseResult,
  WebImportItem,
  WebImportResult,
} from "./types";

export interface ArtifactControllerElements {
  markerState: HTMLElement;
  markerVersion: HTMLElement;
  markerProblem: HTMLElement;
  lastImport: HTMLElement;
  lastParse: HTMLElement;
  materialList: HTMLElement;
}

export interface ArtifactControllerDelegate {
  showToast: (message: string, kind: "success" | "error") => void;
  setBusy: (busy: boolean, message?: string) => void;
  onSnapshotChanged: (
    snapshot: DesktopSnapshot,
    options?: { preserveReader?: boolean },
  ) => Promise<void> | void;
  getSnapshot: () => DesktopSnapshot | undefined;
  onParseStateChanged?: () => void;
  /** Open a material in the Reader (after a single import, or from the list). */
  onOpenMaterial?: (artifactId: string, title: string) => void;
  /** Enter Study Mode focused on a stored material. */
  onStudyMaterial?: (artifactId: string) => void;
}

export function materialOriginLabel(origin: MaterialOrigin): string {
  return t(`import.origin.${origin}`);
}

function webImageCount(item: WebImportItem): string {
  const { resources, skipped_resources: skipped } = item.detail;
  return skipped.length > 0
    ? t("import.web.imagesWithSkipped", { stored: resources.length, skipped: skipped.length })
    : t("import.web.imagesStored", { stored: resources.length });
}

/** Toast text for a saved page; images that could not be stored are never silent. */
export function webImportSummary(item: WebImportItem): { message: string; kind: "success" } {
  const title = item.title;
  const base = t(item.outcome === "inserted" ? "import.web.imported" : "import.web.deduplicated", { title });
  const skipped = item.detail.skipped_resources.length;
  return { message: skipped > 0 ? base + t("import.web.skippedSuffix", { count: skipped }) : base, kind: "success" };
}

const MAX_NAMED_FAILURES = 3;

/** Toast text for one pick or drop; failures win so they are never missed. */
export function markdownImportSummary(
  batch: Pick<MarkdownImportBatch, "imported" | "failed">,
): { message: string; kind: "success" | "error" } | null {
  const { imported, failed } = batch;
  if (failed.length > 0) {
    // Every rejected file is named with its own reason, up to a readable few.
    const named = failed.slice(0, MAX_NAMED_FAILURES)
      .map(({ filename, reason }) => t("import.markdown.failed", { filename, reason }));
    if (imported.length > 0) named.unshift(t("import.markdown.failedDone", { count: imported.length }));
    if (failed.length > MAX_NAMED_FAILURES) {
      named.push(t("import.markdown.failedRest", { count: failed.length - MAX_NAMED_FAILURES }));
    }
    return { message: named.join(t("import.markdown.failedSeparator")), kind: "error" };
  }
  if (imported.length === 0) return null;
  if (imported.length === 1) {
    const [item] = imported;
    return {
      message: t(
        item.outcome === "inserted" ? "import.markdown.imported" : "import.markdown.deduplicated",
        { filename: item.filename },
      ),
      kind: "success",
    };
  }
  return { message: t("import.markdown.importedMany", { count: imported.length }), kind: "success" };
}

export class ArtifactController {
  private activeParse: ParseRequest | null = null;
  private submittingParse = false;
  private pollingParse = false;
  private pollIntervalId: number | undefined;

  constructor(
    private readonly elements: ArtifactControllerElements,
    private readonly delegate: ArtifactControllerDelegate,
  ) {}

  isParseActive(): boolean {
    return this.activeParse !== null;
  }

  getActiveParse(): ParseRequest | null {
    return this.activeParse;
  }

  startPolling(intervalMs = 1000): () => void {
    this.pollIntervalId = window.setInterval(() => void this.syncParseState(), intervalMs);
    return () => {
      if (this.pollIntervalId !== undefined) {
        window.clearInterval(this.pollIntervalId);
        this.pollIntervalId = undefined;
      }
    };
  }

  async importPdf(): Promise<void> {
    this.delegate.setBusy(true, t("artifact.pdf.importing"));
    try {
      const result = await invoke<PdfImportResult | null>("choose_and_import_pdf");
      if (result === null) {
        return;
      }
      await this.delegate.onSnapshotChanged(result.snapshot);
      this.renderImportResult(result);
      this.delegate.showToast(
        result.outcome === "inserted"
          ? t("artifact.pdf.imported", { filename: result.filename })
          : t("artifact.pdf.deduplicated", { filename: result.filename }),
        "success",
      );
    } catch (error: unknown) {
      this.delegate.showToast(errorMessage(error), "error");
    } finally {
      this.delegate.setBusy(false);
    }
  }

  /** File picker entry for local Markdown. */
  async importMarkdown(): Promise<void> {
    await this.runMarkdownImport(() =>
      invoke<MarkdownImportBatch | null>("choose_and_import_markdown"));
  }

  /** Drag-and-drop entry: the same import, with the dropped paths. */
  async importMarkdownFiles(paths: string[]): Promise<void> {
    if (paths.length === 0) return;
    await this.runMarkdownImport(() =>
      invoke<MarkdownImportBatch>("import_markdown_files", { paths }));
  }

  /** Saves one static web page as a Markdown material and opens it. */
  async importWebPage(url: string): Promise<boolean> {
    const trimmed = url.trim();
    if (!trimmed) return false;
    this.delegate.setBusy(true, t("import.web.busy"));
    try {
      const result = await invoke<WebImportResult>("import_web_page", { url: trimmed });
      const item = result.imported;
      await this.delegate.onSnapshotChanged(result.snapshot, { preserveReader: true });
      this.renderWebImportResult(item);
      const summary = webImportSummary(item);
      this.delegate.showToast(summary.message, summary.kind);
      this.delegate.onOpenMaterial?.(item.artifact_id, item.title);
      return true;
    } catch (error: unknown) {
      this.delegate.showToast(errorMessage(error), "error");
      return false;
    } finally {
      this.delegate.setBusy(false);
    }
  }

  renderWebImportResult(item: WebImportItem): void {
    const { lastImport } = this.elements;
    lastImport.classList.remove("is-empty");
    lastImport.replaceChildren(
      textElement("span", "field-label", t("import.last.heading")),
      textElement("strong", "import-name", item.title),
      definitionList([
        [t("import.last.result"), t(item.outcome === "inserted" ? "import.last.inserted" : "import.last.deduplicated")],
        [t("import.last.kind"), t("import.markdown.kind")],
        [t("import.last.origin"), materialOriginLabel(item.origin)],
        [t("import.web.address"), item.detail.final_url],
        [t("import.web.images"), webImageCount(item)],
        [t("import.web.rawHtml"), t(item.detail.raw_html ? "import.web.rawHtmlKept" : "import.web.rawHtmlNone")],
      ]),
    );
  }

  private async runMarkdownImport(
    run: () => Promise<MarkdownImportBatch | null>,
  ): Promise<void> {
    this.delegate.setBusy(true, t("import.markdown.busy"));
    try {
      const batch = await run();
      if (batch === null) return;
      // A rejected file changes nothing; an import must not close what is being read.
      if (batch.imported.length > 0) {
        await this.delegate.onSnapshotChanged(batch.snapshot, { preserveReader: true });
      }
      const last = batch.imported.at(-1);
      if (last) this.renderMarkdownImportResult(last);
      const summary = markdownImportSummary(batch);
      if (summary) this.delegate.showToast(summary.message, summary.kind);
      if (batch.imported.length === 1 && batch.failed.length === 0) {
        this.delegate.onOpenMaterial?.(batch.imported[0].artifact_id, batch.imported[0].filename);
      }
    } catch (error: unknown) {
      this.delegate.showToast(errorMessage(error), "error");
    } finally {
      this.delegate.setBusy(false);
    }
  }

  renderMarkdownImportResult(item: MarkdownImportItem): void {
    const { lastImport } = this.elements;
    lastImport.classList.remove("is-empty");
    lastImport.replaceChildren(
      textElement("span", "field-label", t("import.last.heading")),
      textElement("strong", "import-name", item.filename),
      definitionList([
        [t("import.last.result"), t(item.outcome === "inserted" ? "import.last.inserted" : "import.last.deduplicated")],
        [t("import.last.kind"), t("import.markdown.kind")],
        [t("import.last.origin"), materialOriginLabel(item.origin)],
      ]),
    );
  }

  /** Source panel list of stored materials: every provenance record, newest first. */
  renderMaterials(materials: readonly MaterialSummary[]): void {
    const { materialList } = this.elements;
    materialList.hidden = materials.length === 0;
    const list = document.createElement("ul");
    list.className = "material-list-items";
    for (const material of [...materials].reverse()) {
      const title = material.filename ?? material.artifact_id;
      const row = document.createElement("li");
      const open = textElement("button", "material-open", title);
      open.type = "button";
      open.title = t("import.materials.openTitle", { title });
      open.dataset.artifactId = material.artifact_id;
      open.onclick = () => this.delegate.onOpenMaterial?.(material.artifact_id, title);
      const origin = textElement("span", "material-origin", materialOriginLabel(material.origin));
      if (material.source_url) origin.title = material.source_url;
      const meta = textElement("span", "material-meta", "");
      meta.append(origin);
      if (this.delegate.onStudyMaterial) {
        const study = textElement("button", "material-study", t("import.materials.study"));
        study.type = "button";
        study.title = t("import.materials.studyTitle", { title });
        study.dataset.artifactId = material.artifact_id;
        study.onclick = () => this.delegate.onStudyMaterial?.(material.artifact_id);
        meta.append(study);
      }
      row.append(open, meta);
      list.append(row);
    }
    materialList.replaceChildren(textElement("span", "field-label", t("import.materials.heading")), list);
  }

  renderMarkerStatus(marker: MarkerRuntimeStatus): void {
    const { markerState, markerVersion, markerProblem } = this.elements;
    markerState.textContent = marker.ready
      ? t("artifact.marker.ready")
      : marker.configured
        ? t("artifact.marker.error")
        : t("artifact.marker.unconfigured");
    markerState.classList.toggle("is-ready", marker.ready);
    markerVersion.textContent = marker.version === null ? "—" : `marker-pdf ${marker.version}`;
    markerProblem.textContent = marker.ready
      ? marker.executable ?? t("artifact.marker.probed")
      : marker.problem ?? t("artifact.marker.unavailable");
  }

  renderImportResult(result: PdfImportResult): void {
    const { lastImport } = this.elements;
    lastImport.classList.remove("is-empty");
    lastImport.replaceChildren(
      textElement("span", "field-label", t("artifact.import.heading")),
      textElement("strong", "import-name", result.filename),
      definitionList([
        [t("artifact.import.result"), t(result.outcome === "inserted" ? "artifact.import.inserted" : "artifact.import.deduplicated")],
        [t("artifact.import.pages"), `${result.page_count}`],
        [t("artifact.import.kind"), this.contentKindLabel(result.content_kind)],
        [t("artifact.import.ocrPages"), `${result.sampled_ocr_page_count}`],
      ]),
    );
  }

  async syncParseState(): Promise<void> {
    if (this.submittingParse || this.pollingParse) return;
    this.pollingParse = true;
    try {
      const task = await invoke<ParseRequest | null>("get_active_parse");
      if (this.submittingParse) return;
      const finished = this.activeParse !== null && task === null;
      if (JSON.stringify(task) !== JSON.stringify(this.activeParse)) {
        this.activeParse = task;
        this.refreshParseState();
        if (finished) {
          this.elements.lastParse.replaceChildren(
            textElement("span", "field-label", t("artifact.parse.finishedHeading")),
            textElement("p", "", t("artifact.parse.finishedNote")),
          );
          const currentSnapshot = this.delegate.getSnapshot();
          if (currentSnapshot) {
            await this.delegate.onSnapshotChanged(currentSnapshot);
          }
        }
      }
    } catch {
      // A transient IPC error must not clear the last known running task.
    } finally {
      this.pollingParse = false;
    }
  }

  refreshParseState(): void {
    const { lastParse } = this.elements;
    const currentSnapshot = this.delegate.getSnapshot();
    if (this.activeParse !== null) {
      const task = this.activeParse;
      lastParse.replaceChildren(
        textElement("span", "field-label", t("artifact.parse.runningHeading")),
        textElement(
          "strong",
          "import-name",
          currentSnapshot?.pdf_artifacts.find((pdf) => pdf.artifact_id === task.artifact_id)
            ?.filename ?? "PDF",
        ),
        textElement("p", "", t("artifact.parse.runningRange", { first: task.first_page, last: task.last_page, profile: task.profile })),
      );
      this.delegate.setBusy(true, t("artifact.parse.busy", { first: task.first_page, last: task.last_page }));
    } else {
      this.delegate.setBusy(false);
    }
    this.delegate.onParseStateChanged?.();
  }

  createParseForm(pdf: PdfArtifactSummary, marker: MarkerRuntimeStatus): HTMLFormElement {
    const form = document.createElement("form");
    form.className = "parse-form";
    const heading = textElement("span", "field-label", t("artifact.parse.formHeading"));
    const range = document.createElement("div");
    range.className = "range-fields";
    const firstPage = this.pageInput(t("artifact.parse.firstPage"), 1, pdf.page_count);
    const lastPage = this.pageInput(t("artifact.parse.lastPage"), pdf.page_count ?? 1, pdf.page_count);
    const running = this.activeParse?.artifact_id === pdf.artifact_id ? this.activeParse : null;
    if (running !== null) {
      firstPage.input.value = String(running.first_page);
      lastPage.input.value = String(running.last_page);
    }
    firstPage.input.disabled = this.activeParse !== null;
    lastPage.input.disabled = this.activeParse !== null;
    range.append(firstPage.label, lastPage.label);

    const profileLabel = document.createElement("label");
    profileLabel.className = "form-field profile-field";
    profileLabel.append(textElement("span", "", t("artifact.parse.strategy")));
    const profile = document.createElement("select");
    profile.append(
      new Option("Math OCR · balanced", "math_ocr_v1"),
      new Option("Fast native", "fast_native_v1"),
    );
    profileLabel.append(profile);
    if (running !== null) profile.value = running.profile;
    profile.disabled = this.activeParse !== null;

    const submit = document.createElement("button");
    submit.type = "submit";
    submit.className = "parse-button";
    submit.textContent = marker.ready ? t("artifact.parse.submit") : t("artifact.parse.markerNotReady");
    submit.disabled = !marker.ready || pdf.page_count === null;
    if (this.activeParse !== null) {
      submit.disabled = true;
      submit.textContent = running !== null ? t("artifact.parse.submitting") : t("artifact.parse.waitOther");
    }
    const note = textElement(
      "p",
      "form-note",
      pdf.page_count === null
        ? t("artifact.parse.noPageCount")
        : t("artifact.parse.pageRangeNote", { count: pdf.page_count }),
    );
    form.append(heading, range, profileLabel, submit, note);
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      const first = firstPage.input.valueAsNumber;
      const last = lastPage.input.valueAsNumber;
      if (
        !Number.isInteger(first) ||
        !Number.isInteger(last) ||
        first < 1 ||
        last < first ||
        pdf.page_count === null ||
        last > pdf.page_count
      ) {
        this.delegate.showToast(t("artifact.parse.invalidRange"), "error");
        return;
      }
      void this.parsePdf(pdf, first, last, profile.value as MarkerProfileChoice, submit);
    });
    return form;
  }

  async parsePdf(
    pdf: PdfArtifactSummary,
    firstPage: number,
    lastPage: number,
    profile: MarkerProfileChoice,
    submit: HTMLButtonElement,
  ): Promise<void> {
    if (this.activeParse !== null || this.submittingParse) return;
    this.submittingParse = true;
    this.activeParse = {
      artifact_id: pdf.artifact_id,
      first_page: firstPage,
      last_page: lastPage,
      profile,
    };
    this.refreshParseState();
    this.delegate.setBusy(true, t("artifact.parse.busy", { first: firstPage, last: lastPage }));
    submit.disabled = true;
    submit.textContent = t("artifact.parse.submitting");
    try {
      const result = await invoke<PdfParseResult>("parse_pdf", {
        request: {
          artifact_id: pdf.artifact_id,
          first_page: firstPage,
          last_page: lastPage,
          profile,
        },
      });
      await this.delegate.onSnapshotChanged(result.snapshot);
      this.renderParseResult(result, pdf.filename);
      this.delegate.showToast(
        t("artifact.parse.doneToast", { filename: pdf.filename, first: firstPage, last: lastPage, count: result.outputs.length }),
        "success",
      );
    } catch (error: unknown) {
      submit.disabled = false;
      submit.textContent = t("artifact.parse.submit");
      this.delegate.showToast(errorMessage(error), "error");
      this.elements.lastParse.replaceChildren(
        textElement("span", "field-label", t("artifact.parse.failedHeading")),
        textElement("p", "", errorMessage(error)),
      );
    } finally {
      this.activeParse = null;
      this.submittingParse = false;
      this.refreshParseState();
      void this.syncParseState();
      this.delegate.setBusy(false);
    }
  }

  renderParseResult(result: PdfParseResult, filename: string): void {
    const { lastParse } = this.elements;
    lastParse.classList.remove("is-empty");
    lastParse.replaceChildren(
      textElement("span", "field-label", t("artifact.parse.lastHeading")),
      textElement("strong", "import-name", filename),
      definitionList([
        [t("artifact.parse.pagesField"), `${result.first_page}–${result.last_page}`],
        ["Profile", result.profile],
        [t("artifact.parse.outputsField"), `${result.outputs.length}`],
        [t("artifact.parse.elapsedField"), formatDuration(result.elapsed_ms)],
      ]),
    );
    if (result.cleanup_warning !== null) {
      lastParse.append(textElement("p", "runtime-problem", result.cleanup_warning));
    }
  }

  private pageInput(
    caption: string,
    value: number,
    maximum: number | null,
  ): { label: HTMLLabelElement; input: HTMLInputElement } {
    const label = document.createElement("label");
    label.className = "form-field";
    label.append(textElement("span", "", caption));
    const input = document.createElement("input");
    input.type = "number";
    input.min = "1";
    input.step = "1";
    input.value = value.toString();
    if (maximum !== null) {
      input.max = maximum.toString();
    }
    label.append(input);
    return { label, input };
  }

  private contentKindLabel(kind: PdfImportResult["content_kind"]): string {
    return t(`artifact.import.kind.${kind}`);
  }
}
