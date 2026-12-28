import { invoke } from "@tauri-apps/api/core";
import type { DesktopSnapshot } from "../artifact/types";
import { textElement } from "../core/dom";
import { eventBus } from "../core/events";
import { errorMessage } from "../core/ipc";
import { openDiscoveryPatchReview } from "../reader/selection";
import { findSourceArtifactNode } from "../reader/openable";
import { openReviewWorkspace } from "../review/workspace";
import {
  discoveryRunStatusLabel,
  discoveryStageLabel,
  discoveryWorkflowStatusLabel,
  shortRunId,
} from "./labels";
import type {
  DiscoveryReviewEnvelopeView,
  DiscoveryRunDiagnosticsView,
  DiscoveryRunSummaryView,
  DiscoveryDispositionRequest,
  DiscoveryDispositionReceipt,
} from "./types";
import { openRegistrationReversal, openRegistrationHistory, openSourceRegistrationReview } from "./registration-workspace";
import type { SourceRegistrationCommitPlan } from "./registration-types";
import { LOCALE_CHANGED, t } from "../i18n";

export interface DiscoveryLedgerDelegate {
  getSnapshot: () => DesktopSnapshot | undefined;
  showToast: (message: string, kind: "success" | "error") => void;
}

export class DiscoveryLedgerController {
  private static readonly PREVIEW_LIMIT = 20;
  private showAllRuns = false;
  private unsubscribeEvent?: () => void;
  private readonly onLocaleChanged = () => { void this.loadDiscoveryRuns(); };
  private readonly dispositionRequests=new Map<string,DiscoveryDispositionRequest>();

  constructor(
    private readonly listContainer: HTMLElement,
    private readonly refreshButton: HTMLButtonElement,
    private readonly delegate: DiscoveryLedgerDelegate,
  ) {
    this.refreshButton.addEventListener("click", () => void this.loadDiscoveryRuns());
    this.unsubscribeEvent = eventBus.on("discovery-runs-changed", () => {
      void this.loadDiscoveryRuns();
    });
    window.addEventListener(LOCALE_CHANGED, this.onLocaleChanged);
  }

  destroy(): void {
    this.unsubscribeEvent?.();
    window.removeEventListener(LOCALE_CHANGED, this.onLocaleChanged);
  }

  getArtifactDisplayName(artifactId: string, fallbackName?: string | null): string {
    const snapshot = this.delegate.getSnapshot();
    // A head snapshot folded into a canonical node is labeled by that node.
    const node = findSourceArtifactNode(snapshot?.landscape_graph.nodes ?? [], artifactId);
    if (node?.label) {
      return node.label;
    }
    const pdf = snapshot?.pdf_artifacts.find((p) => p.artifact_id === artifactId);
    if (pdf?.filename) {
      return pdf.filename;
    }
    if (fallbackName && fallbackName !== "document.md") {
      return fallbackName;
    }
    return fallbackName || artifactId;
  }

  async loadDiscoveryRuns(): Promise<void> {
    this.refreshButton.disabled = true;
    try {
      const runs = await invoke<DiscoveryRunSummaryView[]>("list_discovery_runs", {
        request: { artifact_id: null },
      });
      this.listContainer.replaceChildren();
      if (runs.length === 0) {
        this.listContainer.append(textElement("p", "ledger-empty", t("discovery.ledger.empty")));
        return;
      }
      const visible = this.showAllRuns
        ? runs
        : runs.slice(0, DiscoveryLedgerController.PREVIEW_LIMIT);
      visible.forEach((run) => this.renderDiscoveryRunItem(run));
      if (runs.length > DiscoveryLedgerController.PREVIEW_LIMIT) {
        const toggle = textElement(
          "button",
          "ledger-more",
          this.showAllRuns ? t("discovery.ledger.recentOnly") : t("discovery.ledger.showAll", { count: runs.length }),
        );
        toggle.type = "button";
        toggle.onclick = () => {
          this.showAllRuns = !this.showAllRuns;
          void this.loadDiscoveryRuns();
        };
        this.listContainer.append(toggle);
      }
    } catch (error) {
      this.listContainer.replaceChildren(
        textElement("p", "ledger-error", t("discovery.ledger.loadFailed", { reason: errorMessage(error) })),
      );
    } finally {
      this.refreshButton.disabled = false;
    }
  }

  private renderDiscoveryRunItem(run: DiscoveryRunSummaryView): void {
    const item = textElement("article", `discovery-run-item state-${run.review_status}`, "");
    const heading = textElement("div", "discovery-run-item-heading", "");
    const displayName = this.getArtifactDisplayName(run.artifact_id, run.artifact_name);
    heading.append(
      textElement("strong", "", displayName),
      textElement("span", "discovery-run-state", discoveryRunStatusLabel(run.review_status)),
    );
    const registrations=run.registrations??[];
    const withdrawn=registrations.filter(r=>r.state==="withdrawn").length;
    const counts = textElement(
      "span",
      "discovery-run-counts",
      t("discovery.ledger.counts", {
        status: discoveryWorkflowStatusLabel(run.status),
        units: run.unit_count,
        relations: run.relation_count,
        unresolved: run.unresolved_reference_count,
        reg: registrations.length ? t("discovery.ledger.regSuffix", { total: registrations.length, withdrawn }) : "",
      }),
    );
    const actions = textElement("div", "discovery-run-actions", "");
    const recoverable =
      run.result_fingerprint !== null &&
      ["completed", "partial", "needs_attention"].includes(run.status);
    const open = textElement(
      "button",
      "",
      run.status === "awaiting_patch_review"
        ? t("discovery.ledger.openPatch")
        : recoverable
          ? t("discovery.ledger.openReview")
          : t("discovery.ledger.openDiagnostics"),
    );
    open.type = "button";
    if (run.status === "running") {
      open.title = t("discovery.ledger.runningTooltip");
    }
    open.onclick = () => void this.openPersistedDiscoveryRun(run, open);
    actions.append(open);
    if (["reviewable","accepted"].includes(run.review_status) && registrations.length===0 && run.result_fingerprint !== null) {
      const discard = textElement("button", "", t("discovery.ledger.discard"));
      discard.type = "button";
      discard.onclick = () => void this.discardPersistedDiscoveryRun(run, discard);
      actions.append(discard);
    }
    if(run.review_status==="discarded"&&registrations.length===0&&run.result_fingerprint!==null&&run.disposition?.disposition==="discarded") {
      const restore=textElement("button","",t("discovery.ledger.restore"));restore.type="button";
      restore.title=t("discovery.ledger.restoreTitle");
      restore.onclick=()=>void this.restorePersistedDiscoveryRun(run,restore);actions.append(restore);
    }
    if(run.review_status==="accepted") {
      const resume=textElement("button","",t("discovery.ledger.resumeReg"));resume.type="button";
      resume.onclick=()=>void (async()=>{
        resume.disabled=true;
        try {
          const plans=await invoke<SourceRegistrationCommitPlan[]>("get_pending_source_registration_plans",{runId:run.run_id});
          if(plans.length===1)openSourceRegistrationReview(plans[0]);
          else if(plans.length>1) {
            const choose=document.createElement("dialog");choose.className="discovery-diagnostics-dialog";choose.append(textElement("h2","",t("discovery.ledger.choosePendingReg")));
            for(const plan of plans){const b=textElement("button","",t("discovery.ledger.planObjects",{count:plan.objects.length,id:plan.request.decision_id.slice(-12)}));b.onclick=()=>{choose.close();openSourceRegistrationReview(plan);};choose.append(b);}
            const close=textElement("button","",t("discovery.ledger.cancel"));close.onclick=()=>choose.close();choose.append(close);choose.onclose=()=>choose.remove();document.body.append(choose);choose.showModal();
          } else this.delegate.showToast(t("discovery.ledger.noPendingPlans"),"success");
        } catch(e){this.delegate.showToast(errorMessage(e),"error");}finally{resume.disabled=false;}
      })();actions.append(resume);
    }
    for(const registration of registrations) {
      const label=registrations.length>1?` · ${registration.selected_unit_refs.join(t("discovery.ledger.refSep"))||registration.decision_id.slice(-8)}`:"";
      const history=textElement("button","",registration.state==="withdrawn"?t("discovery.ledger.viewWithdrawn",{label}):t("discovery.ledger.viewSnapshot",{label}));history.type="button";history.onclick=()=>void openRegistrationHistory(registration);actions.append(history);
      if(registration.state==="registered") {
        const reverse=textElement("button","",t("discovery.ledger.withdraw",{label}));reverse.type="button";reverse.onclick=()=>void openRegistrationReversal(registration);actions.append(reverse);
      }
    }
    if(withdrawn>0) {
      const rediscover=textElement("button","",t("discovery.ledger.rediscover"));rediscover.type="button";
      rediscover.onclick=()=>void (async()=>{
        try{
          const envelope=await invoke<DiscoveryReviewEnvelopeView>("get_discovery_review",{runId:run.run_id});
          const source=envelope.outcome.view.source;
          const range=source?.requested_range;
          if(!source)throw new Error(t("discovery.ledger.sourceUnrecoverable"));
          eventBus.emit("open-source",{artifactId:source.artifact_id,conversionId:source.conversion_id,title:displayName,focus:range?{...range}:undefined});
          this.delegate.showToast(t("discovery.ledger.locatedRangeToast"),"success");
        }catch(e){eventBus.emit("open-source",{artifactId:run.artifact_id,conversionId:run.conversion_id,title:displayName});this.delegate.showToast(t("discovery.ledger.reselectToast",{reason:errorMessage(e)}),"error");}
      })();actions.append(rediscover);
    }
    item.append(
      heading,
      counts,
      textElement("span", "discovery-run-id", shortRunId(run.run_id)),
      actions,
    );
    this.listContainer.append(item);
  }

  private async openPersistedDiscoveryRun(
    run: DiscoveryRunSummaryView,
    button: HTMLButtonElement,
  ): Promise<void> {
    button.disabled = true;
    const displayName = this.getArtifactDisplayName(run.artifact_id, run.artifact_name);
    try {
      if (run.status === "awaiting_patch_review") {
        openDiscoveryPatchReview(run.run_id, run.artifact_id, run.conversion_id, displayName);
        return;
      }
      const recoverable =
        run.result_fingerprint !== null &&
        ["completed", "partial", "needs_attention"].includes(run.status);
      if (!recoverable) {
        const diagnostics = await invoke<DiscoveryRunDiagnosticsView>(
          "get_discovery_diagnostics",
          {
            runId: run.run_id,
          },
        );
        this.showDiscoveryDiagnostics(run, diagnostics, displayName);
        return;
      }
      const envelope = await invoke<DiscoveryReviewEnvelopeView>("get_discovery_review", {
        runId: run.run_id,
      });
      openReviewWorkspace(envelope.outcome, {
        title: displayName,
        review_status: envelope.review_status,
        created_at: envelope.created_at,
        updated_at: envelope.updated_at,
        registrations: envelope.registrations,
        disposition: envelope.disposition,
      });
    } catch (error) {
      this.delegate.showToast(t("discovery.ledger.restoreFailed", { reason: errorMessage(error) }), "error");
    } finally {
      button.disabled = false;
    }
  }

  showDiscoveryDiagnostics(
    run: DiscoveryRunSummaryView,
    diagnostics: DiscoveryRunDiagnosticsView,
    displayName = this.getArtifactDisplayName(run.artifact_id, run.artifact_name),
  ): void {
    const dialog = document.createElement("dialog");
    dialog.className = "discovery-diagnostics-dialog";
    dialog.setAttribute("aria-labelledby", "discovery-diagnostics-title");
    const title = textElement("h2", "", t("discovery.ledger.diagTitle"));
    title.id = "discovery-diagnostics-title";
    const meta = textElement(
      "p",
      "discovery-diagnostics-meta",
      `${displayName} · ${discoveryWorkflowStatusLabel(run.status)} · ${shortRunId(run.run_id)}`,
    );
    const message = textElement("p", "discovery-diagnostics-message", diagnostics.message);
    const attempts = textElement("section", "discovery-diagnostics-section", "");
    attempts.append(textElement("h3", "", t("discovery.ledger.attemptsHeading")));
    if (diagnostics.attempts.length === 0) {
      attempts.append(textElement("p", "ledger-empty", t("discovery.ledger.noAttempts")));
    } else {
      const list = document.createElement("ol");
      list.className = "discovery-diagnostics-list";
      diagnostics.attempts.forEach((attempt) => {
        const item = document.createElement("li");
        const response = attempt.response_received
          ? t("discovery.ledger.responseReceived", { elapsed: attempt.elapsed_ms === null ? "" : ` · ${attempt.elapsed_ms} ms` })
          : t("discovery.ledger.noFullResponse");
        item.append(
          textElement(
            "strong",
            "",
            t("discovery.ledger.attemptHeading", {
              ordinal: attempt.ordinal,
              stage: discoveryStageLabel(attempt.stage),
              repair: attempt.repair ? t("discovery.ledger.repairTag") : "",
            }),
          ),
          textElement("span", "", `${attempt.status} · ${response}`),
        );
        if (attempt.error) {
          item.append(textElement("p", "discovery-diagnostics-error", attempt.error));
        }
        list.append(item);
      });
      attempts.append(list);
    }
    const validation = textElement("section", "discovery-diagnostics-section", "");
    validation.append(textElement("h3", "", t("discovery.ledger.validationHeading")));
    if (diagnostics.diagnostics.length === 0) {
      validation.append(textElement("p", "ledger-empty", t("discovery.ledger.noDiagnostics")));
    } else {
      const list = document.createElement("ul");
      list.className = "discovery-diagnostics-list";
      diagnostics.diagnostics.forEach((item) => {
        const row = document.createElement("li");
        row.append(
          textElement("strong", "", t("discovery.ledger.diagReport", { code: item.code, report: item.report })),
          textElement("span", "", `${item.path} · ${item.message}`),
        );
        list.append(row);
      });
      validation.append(list);
    }
    const events = textElement("details", "discovery-diagnostics-section", "");
    events.append(textElement("summary", "", t("discovery.ledger.workflowEvents")));
    const eventList = document.createElement("ol");
    eventList.className = "discovery-diagnostics-list";
    diagnostics.events.forEach((event) => eventList.append(textElement("li", "", event)));
    events.append(eventList);
    const close = textElement("button", "", t("discovery.ledger.close"));
    close.type = "button";
    close.onclick = () => dialog.close();
    dialog.append(title, meta, message, attempts, validation, events, close);
    dialog.addEventListener("close", () => dialog.remove(), { once: true });
    document.body.append(dialog);
    dialog.showModal();
  }

  private async discardPersistedDiscoveryRun(
    run: DiscoveryRunSummaryView,
    button: HTMLButtonElement,
  ): Promise<void> {
    if (run.result_fingerprint === null) return;
    const reason = t("discovery.ledger.discardReason");
    button.disabled = true;
    try {
      await invoke("discard_discovery_run", {request:this.dispositionRequest(run,"discarded",reason)});
      eventBus.emit("discovery-runs-changed");
      await this.loadDiscoveryRuns();
      this.delegate.showToast(t("discovery.ledger.discardedToast"), "success");
    } catch (error) {
      this.delegate.showToast(t("discovery.ledger.discardFailed", { reason: errorMessage(error) }), "error");
      button.disabled = false;
    }
  }
  private dispositionRequest(run:DiscoveryRunSummaryView,action:string,reason:string):DiscoveryDispositionRequest {
    const key=`${run.run_id}:${action}:${run.disposition?.request_id??"none"}`;
    let request=this.dispositionRequests.get(key);
    if(!request) {
      request={run_id:run.run_id,request_id:`mathscape:discovery-disposition/${crypto.randomUUID()}`,expected_result_fingerprint:run.result_fingerprint!,expected_disposition_request_id:run.disposition?.request_id??null,reason};
      this.dispositionRequests.set(key,request);
    }
    return request;
  }
  private async restorePersistedDiscoveryRun(run:DiscoveryRunSummaryView,button:HTMLButtonElement):Promise<void> {
    button.disabled=true;
    try {
      await invoke<DiscoveryDispositionReceipt>("restore_discovery_review",{request:this.dispositionRequest(run,"restored",t("discovery.ledger.restoreReason"))});
      eventBus.emit("discovery-runs-changed");
      await this.loadDiscoveryRuns();
      const envelope=await invoke<DiscoveryReviewEnvelopeView>("get_discovery_review",{runId:run.run_id});
      openReviewWorkspace(envelope.outcome,{title:this.getArtifactDisplayName(run.artifact_id,run.artifact_name),review_status:envelope.review_status,created_at:envelope.created_at,updated_at:envelope.updated_at,registrations:envelope.registrations,disposition:envelope.disposition});
      this.delegate.showToast(envelope.review_status==="discarded"?t("discovery.ledger.restoredReDiscarded"):t("discovery.ledger.restoredToast"),"success");
    } catch(error) {
      this.delegate.showToast(t("discovery.ledger.restoreReviewFailed", { reason: errorMessage(error) }),"error");
      button.disabled=false;
    }
  }
}
