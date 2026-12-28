/** Registration-level review. Eligibility belongs to Rust; the UI never traverses for retirement. */
import { invoke } from "@tauri-apps/api/core";
import cytoscape, { type Core, type ElementDefinition } from "cytoscape";
import { textElement as el } from "../core/dom";
import { eventBus } from "../core/events";
import { errorMessage } from "../core/ipc";
import { markdownDocument } from "../reader/selection";
import { markdownRenderer } from "../reader/markdown";
import { ArtifactReader } from "../reader/reader";
import { contentInfo } from "../reader/content";
import { getSourceBacklink } from "../reader/backlink";
import { renderAnchorFragment } from "../review/anchor-fragment";
import type { ImpactItem } from "../map-edit/types";
import type { DiscoveryReversalPlan, DiscoveryReversalReceipt, RegistrationSummary, SourceRegistrationCommitPlan, RegistrationReceipt, HistoricalMapObject, RegistrationSourceContext } from "./registration-types";
import "./registration-workspace.css";
import { t, type MessageKey } from "../i18n";

const LABEL_KEYS: Record<string, MessageKey> = {
  create: "reg.label.create",
  reuse: "reg.label.reuse",
  reactivate: "reg.label.reactivate",
  revise: "reg.label.revise",
  block: "reg.label.block",
  retire: "reg.label.retire",
  preserve: "reg.label.preserve",
  SourceSpan: "graph.node.sourceSpan",
  SourceSemanticUnit: "graph.node.semanticUnit",
  SourceUnitRelation: "graph.node.sourceRelation",
  already_inactive: "reg.label.already_inactive",
  reused_object: "reg.label.reused_object",
  preexisting_revised_object: "reg.label.preexisting_revised_object",
  subsequently_revised: "reg.label.subsequently_revised",
  adopted_by_other_registration: "reg.label.adopted_by_other_registration",
  referenced_by_live_object: "reg.label.referenced_by_live_object",
  required_by_preserved_object: "reg.label.required_by_preserved_object",
  created_by_registration: "reg.label.created_by_registration",
  reactivated_by_registration: "reg.label.reactivated_by_registration",
  "endpoint:source": "reg.label.endpointSource",
  "endpoint:target": "reg.label.endpointTarget",
  "endpoint:evidence": "reg.label.endpointEvidence",
  parent: "reg.label.parent",
  source_span: "reg.label.source_span",
  title_span: "reg.label.title_span",
  label_span: "reg.label.label_span",
  reference_span: "reg.label.reference_span",
  reference_target: "reg.label.reference_target",
  trust_evidence: "reg.label.trust_evidence",
};
function regLabel(key: string): string {
  const messageKey = LABEL_KEYS[key];
  return messageKey ? t(messageKey) : key;
}
const newId = () => `mathscape:registration-request/${crypto.randomUUID()}`;
function action(text:string,run:()=>void):HTMLButtonElement { const b=el("button","",text);b.type="button";b.onclick=run;return b; }
function notifyChange():void { eventBus.emit("source-map-changed");eventBus.emit("discovery-runs-changed"); }
interface SourceDetail {
  artifact_id:string|null;byte_range:{start:number;end:number}|null;excerpt:string|null;
  markdown_block_ids:string[];display_title:string|null;
}

export async function openRegistrationReversal(registration:RegistrationSummary):Promise<void> {
  const w=new RegistrationWorkspace(t("reg.title.withdraw"),registration.decision_id);
  w.reversal=registration;
  await w.replan();
}
export async function openRegistrationHistory(registration:RegistrationSummary):Promise<void> {
  const w=new RegistrationWorkspace(registration.state==="withdrawn"?t("reg.title.withdrawnHistory"):t("reg.title.history"),registration.decision_id);
  try {
    const snapshot=await invoke<{objects:HistoricalMapObject[]}>("get_registration_history",{decisionId:registration.decision_id});
    w.history=snapshot.objects;
    w.showHistory(registration);
  } catch(e) {w.feedback.textContent=errorMessage(e);}
}
export function openSourceRegistrationReview(plan:SourceRegistrationCommitPlan,onRegistered?:()=>void):void {
  const w=new RegistrationWorkspace(t("reg.title.review"),plan.request.decision_id);
  w.registrationPlan=plan;w.onRegistered=onRegistered;w.render();
}

class RegistrationWorkspace {
  readonly dialog=el("dialog","registration-workspace","");
  readonly list=el("section","registration-list","");
  readonly preview=el("section","registration-preview markdown-body","");
  readonly footer=el("footer","registration-footer","");
  readonly feedback=el("p","registration-feedback","");
  readonly reason=el("input","registration-reason","");
  private readonly controls=el("div","registration-actions","");
  private readonly counts=el("p","registration-counts","");
  private readonly graphHost=el("div","registration-graph","");
  private core:Core|null=null;
  private reader:ArtifactReader|null=null;
  private previewGeneration=0;
  private renderGeneration=0;
  private readonly sourceContexts=new Map<string,Promise<RegistrationSourceContext>>();
  private readonly selectedConversions=new Map<string,string>();
  private planning=false;
  private submitting=false;
  private dirty=false;
  private locked:string|null=null;
  private originalLabel:string;
  private reversalPlan:DiscoveryReversalPlan|null=null;
  reversal:RegistrationSummary|null=null;
  registrationPlan:SourceRegistrationCommitPlan|null=null;
  history:HistoricalMapObject[]=[];
  onRegistered?:()=>void;
  constructor(title:string,readonly decisionId:string) {
    this.originalLabel=title;
    const header=el("header","registration-header","");
    const heading=el("h2","",title);heading.id=`registration-title-${crypto.randomUUID()}`;this.dialog.setAttribute("aria-labelledby",heading.id);
    const close=action(t("reg.close"),()=>{if(!this.submitting)this.dialog.close();});
    header.append(heading,close);
    const split=el("div","registration-split","");split.append(this.list,this.preview);
    this.reason.type="text";this.reason.value=t("reg.reasonDefault");this.reason.setAttribute("aria-label",t("reg.reasonAria"));
    this.reason.oninput=()=>{this.dirty=true;this.syncControls();};
    this.feedback.setAttribute("role","status");
    this.footer.append(this.counts,this.controls,this.feedback);
    this.dialog.append(header,split,this.footer);
    this.dialog.addEventListener("cancel",e=>{if(this.submitting)e.preventDefault();});
    this.dialog.addEventListener("close",()=>{this.previewGeneration++;this.core?.destroy();this.reader?.close();this.dialog.remove();},{once:true});
    document.body.append(this.dialog);this.dialog.showModal();
    this.preview.append(el("p","",t("reg.previewEmpty")));
  }
  async replan():Promise<void> {
    if(this.planning||this.submitting)return;
    this.planning=true;this.syncControls();this.feedback.textContent=t("reg.replanning");
    try {
      const head=await invoke<string|null>("get_map_head");
      if(this.reversal) {
        this.reversalPlan=await invoke<DiscoveryReversalPlan>("plan_discovery_registration_reversal",{request:{request_id:newId(),decision_id:this.decisionId,registration_commit_id:this.reversal.registration_commit_id,base_commit:head,reason:this.reason.value}});
      } else if(this.registrationPlan) {
        this.registrationPlan=await invoke<SourceRegistrationCommitPlan>("plan_source_registration_commit",{request:{...this.registrationPlan.request,request_id:newId(),base_commit:head}});
      }
      this.dirty=false;this.feedback.textContent=t("reg.replanned");this.render();
    } catch(e) {this.feedback.textContent=errorMessage(e);}
    finally{this.planning=false;this.syncControls();}
  }
  render():void {
    const renderGeneration=++this.renderGeneration;
    const impact=this.reversalPlan?.impact??this.registrationPlan?.impact;
    if(!impact)return;
    this.list.replaceChildren();
    if(this.reversalPlan) {
      const label=el("label","registration-reason-label",t("reg.reasonLabel"));label.append(this.reason);this.list.append(label);
      const c=this.reversalPlan.summary;
      this.counts.textContent=c.retire===0?t("reg.countsNoRetire",{preserve:c.preserve,inactive:c.already_inactive}):t("reg.countsRetire",{retire:c.retire,preserve:c.preserve,inactive:c.already_inactive});
      const groups=new Map<string,ImpactItem[]>();
      for(const i of impact.direct_changes) {
        const group=i.action==="retire"?t("reg.label.retire"):i.reason_codes?.includes("already_inactive")?t("reg.label.already_inactive"):i.reason_codes?.includes("subsequently_revised")?t("reg.group.revisedPreserve"):t("reg.group.sharedPreserve");
        groups.set(group,[...(groups.get(group)??[]),i]);
      }
      for(const [label,items] of groups) {
        this.list.append(el("h3","",`${label} · ${items.length}`));
        for(const item of items)this.list.append(this.itemRow(item));
      }
    } else if(this.registrationPlan) {
      this.counts.textContent=t("reg.commitCounts");
      for(const item of impact.direct_changes) {
        const row=this.itemRow(item);
        const o=this.registrationPlan.objects.find(o=>o.object_id===item.object_id);
        if(o?.changed_fields.length&&o.current_revision) {
          const permitted=impact.diagnostics.some(d=>d.object_id===o.object_id&&d.code==="replacement_approval_required")||o.action==="revise"||o.action==="reactivate";
          const label=el("label","registration-approval",permitted?t("reg.approveReplacement"):t("reg.cannotReplace"));
          if(permitted) {
            const checkbox=el("input","","");checkbox.type="checkbox";checkbox.checked=this.registrationPlan.request.replacement_approvals.some(a=>a.object_id===o.object_id);
            checkbox.onchange=()=>{
              if(!this.registrationPlan)return;
              const approvals=this.registrationPlan.request.replacement_approvals.filter(a=>a.object_id!==o.object_id);
              if(checkbox.checked)approvals.push({object_id:o.object_id,expected_revision:o.current_revision!});
              this.registrationPlan.request.replacement_approvals=approvals;this.dirty=true;this.syncControls();void this.replan();
            };
            label.prepend(checkbox);
          }
          row.append(label);
        }
        this.list.append(row);
      }
    }
    for(const d of impact.diagnostics)this.list.append(el("p","registration-error",t("reg.diagnostic",{code:d.code,message:d.message})));
    this.syncControls();
    if(impact.direct_changes.length<40)void this.renderGraph(renderGeneration);
  }
  private itemRow(i:ImpactItem):HTMLElement {
    const row=el("article",`registration-item state-${i.action}`,"");
    const title=action(`${regLabel(i.action)} · ${regLabel(i.kind)} · ${i.display_title??i.object_id}`,()=>{this.locked=i.object_id;void this.showObject(i.object_id,false);});
    title.onmouseenter=()=>{if(!this.submitting)void this.showObject(i.object_id,false);};
    title.onmouseleave=()=>{if(this.locked&&this.locked!==i.object_id)void this.showObject(this.locked,false);};
    row.append(title,el("p","",i.reason));
    if(i.reason_codes?.length||i.related_objects?.length||i.protected_by_decisions?.length) {
      const details=el("details","","");details.append(el("summary","",t("reg.detailsSummary")));
      for(const code of i.reason_codes??[])details.append(el("p","",regLabel(code)));
      for(const ref of i.related_objects??[])details.append(action(`${ref.display_title??ref.object_id} · ${regLabel(ref.reference_kind)}`,()=>{this.locked=ref.object_id;void this.showObject(ref.object_id,false);}));
      for(const decision of i.protected_by_decisions??[])details.append(action(t("reg.viewProtecting",{id:decision.slice(-12)}),()=>void this.openProtectingRegistration(decision)));
      row.append(details);
    }
    return row;
  }
  private async openProtectingRegistration(decision:string):Promise<void> {
    try {const data=await invoke<{objects:HistoricalMapObject[]}>("get_registration_history",{decisionId:decision});const first=data.objects.find(o=>o.kind==="SourceSemanticUnit")??data.objects[0];if(first)await this.showObject(first.object_id,true,decision);}
    catch(e){this.feedback.textContent=errorMessage(e);}
  }
  private syncControls():void {
    const busy=this.planning||this.submitting;
    this.controls.replaceChildren();
    if(this.reversal||this.registrationPlan) {
      const replan=action(t("reg.replanBtn"),()=>void this.replan());replan.disabled=busy;
      const confirm=action(this.reversal?t("reg.confirmWithdraw"):t("reg.confirmRegister"),()=>void this.commit());
      confirm.disabled=busy||this.dirty||(this.reversalPlan?.impact??this.registrationPlan?.impact)?.status!=="ready"||(this.reversal!==null&&!this.reason.value.trim());
      this.controls.append(replan,confirm);
    }
    const close=action(t("reg.cancelClose"),()=>this.dialog.close());close.disabled=this.submitting;this.controls.append(close);
    this.reason.disabled=busy;
    this.list.querySelectorAll<HTMLInputElement>(".registration-approval input").forEach(c=>c.disabled=busy);
  }
  private async commit():Promise<void> {
    if(this.submitting||this.dirty)return;
    this.submitting=true;this.syncControls();this.feedback.textContent=t("reg.committing");
    try {
      if(this.reversalPlan) {
        const receipt=await invoke<DiscoveryReversalReceipt>("commit_discovery_registration_reversal",{request:{request:this.reversalPlan.request,expected_plan_fingerprint:this.reversalPlan.impact.plan_fingerprint}});
        notifyChange();this.reversal=null;this.reversalPlan=null;
        this.counts.textContent=t("reg.withdrawnCounts",{retired:receipt.retired_objects.length,preserved:receipt.preserved_objects.length,inactive:receipt.already_inactive_objects.length});
        this.feedback.textContent=t("reg.commitSuccessHistory");
      } else if(this.registrationPlan) {
        const receipt=await invoke<RegistrationReceipt>("commit_source_registration_commit",{request:this.registrationPlan.request,expectedPlanFingerprint:this.registrationPlan.impact.plan_fingerprint});
        notifyChange();this.registrationPlan=null;
        this.counts.textContent=t("reg.registeredCounts",{created:receipt.created_objects.length,reused:receipt.reused_objects.length,reactivated:receipt.reactivated_objects?.length??0,revised:receipt.revised_objects?.length??0});
        this.feedback.textContent=t("reg.commitSuccess");this.onRegistered?.();
      }
    } catch(e) {
      if(errorMessage(e).includes("already_withdrawn")&&this.reversal) {
        try {
          const receipt=await invoke<DiscoveryReversalReceipt|null>("get_discovery_registration_reversal",{decisionId:this.decisionId});
          if(receipt) {
            notifyChange();this.reversal=null;this.reversalPlan=null;
            this.counts.textContent=t("reg.alreadyWithdrawn",{retired:receipt.retired_objects.length,preserved:receipt.preserved_objects.length,reason:receipt.reason});
          }
        } catch { /* Keep the failed request so a subsequent read/retry remains explicit. */ }
      }
      if(/base_commit_conflict|plan_conflict|revision_conflict/.test(errorMessage(e)))this.dirty=true;
      this.feedback.textContent=t("reg.commitFailed",{reason:errorMessage(e)});
    } finally{this.submitting=false;this.syncControls();}
  }
  showHistory(r:RegistrationSummary):void {
    this.list.replaceChildren(el("p","",t("reg.historyIntro",{at:r.registered_at,count:r.object_count})));
    for(const o of this.history) {
      const row=action(`${regLabel(o.kind)} · ${String(o.payload.payload.display_title??o.object_id)}`,()=>{this.locked=o.object_id;void this.showObject(o.object_id,true);});
      row.onmouseenter=()=>void this.showObject(o.object_id,true);this.list.append(row);
    }
    const receipt=r.reversal_receipt;
    this.counts.textContent=receipt?t("reg.historyWithdrawn",{reason:receipt.reason,retired:receipt.retired_objects.length,preserved:receipt.preserved_objects.length,inactive:receipt.already_inactive_objects.length}):t("reg.historySnapshot",{count:r.object_count});
    this.syncControls();
  }
  private async showObject(id:string,historical:boolean,decision=this.decisionId):Promise<void> {
    const generation=++this.previewGeneration;this.reader?.close();this.reader=null;
    this.preview.replaceChildren(el("h3","",this.originalLabel),el("p","",t("reg.loadingSource")));
    const change=this.registrationPlan?.objects.find(o=>o.object_id===id);
    if(change?.changed_fields.length)this.renderDifference(change.before,change.proposed,change.changed_fields);
    try {
      let detail:SourceDetail;
      try {detail=await invoke<SourceDetail>(historical?"get_registration_object_detail":"get_source_node_detail",historical?{decisionId:decision,objectId:id}:{nodeId:id});}
      catch(e) {const proposed=this.proposedDetail(id);if(historical||!proposed)throw e;detail=proposed;}
      if(generation!==this.previewGeneration||!this.dialog.isConnected)return;
      this.preview.querySelector("p")?.remove();
      if(!detail.artifact_id||!detail.byte_range){this.preview.append(el("p","",t("reg.noMarkdownLocator")));return;}
      let pendingContext=this.sourceContexts.get(decision);
      if(!pendingContext) {
        pendingContext=invoke<RegistrationSourceContext>("get_source_registration_context",{decisionId:decision});
        this.sourceContexts.set(decision,pendingContext);
        void pendingContext.catch(()=>this.sourceContexts.delete(decision));
      }
      const source=await pendingContext;
      if(generation!==this.previewGeneration||!this.dialog.isConnected)return;
      // An outside dependency can belong to another Markdown. Never apply
      // this registration's conversion hint to a different artifact.
      const selectionKey=`${decision}\0${detail.artifact_id}`;
      let conversion=source.artifact_id===detail.artifact_id?source.conversion_id:null;
      if(conversion===null) {
        const info=await contentInfo(detail.artifact_id);
        if(generation!==this.previewGeneration||!this.dialog.isConnected)return;
        const chosen=this.selectedConversions.get(selectionKey);
        if(chosen&&info.contexts.some(c=>c.conversion_id===chosen))conversion=chosen;
        else if(info.contexts.length===1)conversion=info.contexts[0].conversion_id;
        else if(info.contexts.length>1) {
          const label=el("label","registration-conversion-label",t("reg.chooseConversionLabel"));
          const select=el("select","registration-conversion","");select.setAttribute("aria-label",t("reg.chooseConversionAria"));
          select.add(new Option(t("reg.chooseConversionPlaceholder"),""));
          info.contexts.forEach((context,index)=>{
            const path=context.paths.find(p=>p.artifact_id===detail.artifact_id)?.path;
            select.add(new Option(`${path??t("reg.conversionOption",{index:index+1})} · ${context.conversion_id.slice(-12)}`,context.conversion_id));
          });
          select.onchange=()=>{
            if(select.value){this.selectedConversions.set(selectionKey,select.value);void this.showObject(id,historical,decision);}
          };
          label.append(select);this.preview.append(label);return;
        }
      }
      const doc=await markdownDocument(detail.artifact_id,conversion);
      if(generation!==this.previewGeneration||!this.dialog.isConnected)return;
      const range=detail.byte_range;
      const bytes=new TextEncoder().encode(doc.source);
      if(range.start<0||range.end>bytes.length||range.end<=range.start)throw new Error(t("reg.invalidRange"));
      const blocks=doc.blocks.filter(b=>b.range.start<range.end&&b.range.end>range.start);
      this.preview.append(renderAnchorFragment(doc,bytes,{...range,block_ids:blocks.map(b=>b.id),excerpt:detail.excerpt??"",purpose:"unit"},blocks));
      const link=await getSourceBacklink({artifact_id:detail.artifact_id,conversion_id:conversion,...range,block_ids:blocks.map(b=>b.id)});
      if(generation!==this.previewGeneration||!this.dialog.isConnected)return;
      if(link.pdf_artifact_id&&link.pdf_page_indices?.length) {
        const bar=el("div","registration-pdf-actions","");
        for(const page of link.pdf_page_indices)bar.append(action(t("reg.viewPdfPage",{page:page+1,candidate:link.kind==="candidate_pdf_pages"?t("reg.candidateSuffix"):""}),()=>{
          const host=el("div","registration-pdf-reader","");this.preview.replaceChildren(action(t("reg.backToSource"),()=>void this.showObject(id,historical,decision)),host);
          this.reader=new ArtifactReader(host);void this.reader.open(link.pdf_artifact_id!,t("reg.originalPdf"),{pdfPageIndex:page});
        }));
        this.preview.prepend(bar);
      } else this.preview.append(el("p","",link.reason??t("reg.noPdfBacklink")));
    } catch(e) {
      if(generation!==this.previewGeneration||!this.dialog.isConnected)return;
      this.preview.append(el("p","registration-error",t("reg.previewUnavailable",{reason:errorMessage(e)})));
    }
  }
  private proposedDetail(id:string):SourceDetail|null {
    const objects=this.registrationPlan?.objects;
    const change=objects?.find(o=>o.object_id===id);
    if(!change)return null;
    type Proposal={payload?:{payload_kind?:string;payload?:{markdown?:{artifact?:string;byte_range?:{start:number;end:number}};source_spans?:string[]}};endpoints?:{role:string;entity:string}[]};
    const candidate=change.proposed as Proposal;
    const span=candidate.payload?.payload_kind==="span"?candidate:(objects?.find(o=>o.object_id===(candidate.payload?.payload?.source_spans?.[0]??candidate.endpoints?.find(e=>e.role==="evidence")?.entity))?.proposed as Proposal|undefined);
    const locator=span?.payload?.payload?.markdown;
    return locator?.artifact&&locator.byte_range?{artifact_id:locator.artifact,byte_range:locator.byte_range,excerpt:null,markdown_block_ids:[],display_title:change.display_title}:null;
  }
  private renderDifference(before:unknown,proposed:unknown,fields:string[]):void {
    const area=el("section","registration-diff","");area.append(el("h3","",t("reg.diffHeading")));
    const extract=(v:unknown):Record<string,unknown>=>((v as {payload?:{payload?:Record<string,unknown>}}|null)?.payload?.payload??{});
    const value=(v:unknown,field:string):unknown=>field==="endpoints"?(v as {endpoints?:unknown}|null)?.endpoints:field==="payload"?(v as {payload?:unknown}|null)?.payload:extract(v)[field];
    const render=(host:HTMLElement,v:unknown,depth=0):void=>{
      if(typeof v==="string") {
        const text=el("div","","");text.innerHTML=markdownRenderer().render(v);host.append(text);
      } else if(Array.isArray(v)&&depth<5) {
        const list=el("ol","registration-diff-values","");
        for(const entry of v){const row=el("li","","");render(row,entry,depth+1);list.append(row);}host.append(list);
        if(v.length===0)host.append(el("span","",t("reg.emptyList")));
      } else if(v!==null&&typeof v==="object"&&depth<5) {
        const dl=el("dl","registration-diff-values","");
        for(const [key,entry] of Object.entries(v)){const dd=el("dd","","");dl.append(el("dt","",regLabel(key)),dd);render(dd,entry,depth+1);}host.append(dl);
      } else host.append(el("pre","",JSON.stringify(v??null,null,2)));
    };
    for(const field of fields) {
      const row=el("div","registration-diff-row","");row.append(el("strong","",field));
      for(const [label,current] of [[t("reg.diffCurrent"),value(before,field)],[t("reg.diffProposed"),value(proposed,field)]] as const) {
        const cell=el("div","markdown-body","");cell.append(el("h4","",label));
        render(cell,current);
        row.append(cell);
      }
      area.append(row);
    }
    this.preview.append(area);
  }
  private async renderGraph(generation:number):Promise<void> {
    if(!this.reversalPlan)return;
    try {
      if(!this.dialog.isConnected||!this.reversalPlan||generation!==this.renderGeneration)return;
      this.core?.destroy();this.graphHost.replaceChildren();
      const items=this.reversalPlan.impact.direct_changes;
      const ids=new Set(items.map(i=>i.object_id));
      const elements:ElementDefinition[]=items.filter(i=>i.kind!=="SourceUnitRelation").map(i=>({data:{id:i.object_id,label:i.display_title??regLabel(i.kind)},classes:`state-${i.action}${i.reason_codes?.includes("already_inactive")?" inactive":""}`}));
      for(const r of items.filter(o=>o.kind==="SourceUnitRelation")) {
        const a=r.related_objects?.find(e=>e.reference_kind==="endpoint:source")?.object_id,b=r.related_objects?.find(e=>e.reference_kind==="endpoint:target")?.object_id;
        if(a&&b&&ids.has(a)&&ids.has(b))elements.push({data:{id:r.object_id,source:a,target:b},classes:`state-${r.action}`});
      }
      const wrap=el("details","registration-mini-map","");wrap.append(el("summary","",t("reg.miniMapSummary")),this.graphHost);this.list.append(wrap);
      wrap.ontoggle=()=>{if(wrap.open)this.core?.resize().layout({name:"cose",animate:false,fit:true}).run();};
      this.core=cytoscape({container:this.graphHost,elements,style:[{selector:"node",style:{label:"data(label)","font-size":9,"text-wrap":"wrap","text-max-width":"90px",width:22,height:22,"background-color":"#59bda7","border-width":2,"border-color":"#59bda7",color:"#deeae6"}},{selector:"node.state-retire",style:{"background-color":"#994c4c","border-style":"dashed","border-color":"#ffafa0"}},{selector:"node.inactive",style:{"background-color":"#687475","border-style":"dotted"}},{selector:"edge",style:{"line-color":"#78928c",width:1.5,"target-arrow-shape":"triangle","target-arrow-color":"#78928c","curve-style":"bezier"}}],layout:{name:"grid"}});
      this.core.on("tap","node",event=>{this.locked=event.target.id();void this.showObject(event.target.id(),false);});
      this.core.on("mouseover","node",event=>void this.showObject(event.target.id(),false));
    } catch { /* The list is authoritative; legacy preview failures do not block withdrawal. */ }
  }
}
