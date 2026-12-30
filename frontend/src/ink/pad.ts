import { choosePaper, chooseExport } from "./paper-picker";
import { isInfinite } from "./model";
import { InkClipboard } from "./clipboard";
import { paperOf } from "./paper";
import { InkCanvas,type CanvasMetrics,type InkTool } from "./canvas";
import { appendInk,encodeInk,inkId,inkMetadata,normalizeInkTitle,INK_TITLE_MAX,parseInkDocument,projectInk,type InkDocument,type InkStroke,type InkBrush,type CaptureSegment,type InkPage,type InkProjection } from "./model";
import { formatPadDraftLabel,reconcilePadDrafts,type PadDraftSummary } from "./pad-drafts";
import { InkPadStore,hasHistoryConflict,type PadBinding,type PadDraft } from "./pad-store";
import { InkPadStandbyTransport,InkPadTransport,PadTransportError,TRASHED_REASON,type PadContext,type PadNote,type PadProblemCard,type PadStudyCard,type PadSwitchOffer,type StandbyCredentials } from "./pad-transport";
/** Keep role labels here so the pad bundle does not pull Tauri IPC via links.ts. */
const PAD_ROLE_LABELS:Record<string,string>={attempt:"尝试",alt_proof:"另证",check:"验算",study:"学习笔记",question:"疑问",reference:"参考"};
function padRoleLabel(role:string):string{return PAD_ROLE_LABELS[role]??role;}
import type { InkOutboxItem } from "./outbox";
import { isDeleteKey,isTypingTarget } from "./keys";
import { createInkPalette,INK_DEFAULT_COLOR,PAD_COLOR_KEY,presets,type InkPalette } from "./palette";
import { drawStudyStickersOnCanvas,StudyStickerLayer,type CanvasStudySticker } from "./study-stickers";
import { problemCardMarkdown } from "./problem-card";
import { LOCALE_CHANGED,t } from "../i18n/core";
import { buildInkClip,InkClipTrayStore,PAD_CLIPS_KEY,piTurnPayload,piTurnStateMessage,postureLabel,type InkClip,type PiSubmissionDraft,type PiTurnStatus } from "./clips";
import type { ClipArea } from "./canvas";
import { SelectionTools } from "./selection-tools";
import type { SelectionShape } from "./lasso";
import { InkLassoMenu } from "./lasso-menu";
import { InkPiDock } from "./pi-dock";
import { PadRecoveryPanel } from "./pad-recovery";
import "./lab.css";
import "./pad.css";
import "./pi-clip-ui.css";

const root=document.querySelector<HTMLElement>("#inkpad-root")!;
function element<T extends HTMLElement>(selector:string):T{return root.querySelector<T>(selector)!;}
function download(blob:Blob,name:string):void{const url=URL.createObjectURL(blob),anchor=document.createElement("a");anchor.href=url;anchor.download=name;document.body.append(anchor);anchor.click();anchor.remove();setTimeout(()=>URL.revokeObjectURL(url),1000);}
function credential():string{return Array.from(crypto.getRandomValues(new Uint8Array(32)),value=>value.toString(16).padStart(2,"0")).join("");}
/** Offline rename intent, kept in the meta store under `rename:<binding key>`. */
interface RenameIntent { request_id:string;document_id:string;title:string;expected:number }
function canonical(value:unknown):string {function ordered(value:unknown):unknown {if(Array.isArray(value))return value.map(ordered);if(value!==null&&typeof value==="object")return Object.fromEntries(Object.entries(value).sort(([a],[b])=>a.localeCompare(b)).map(([key,value])=>[key,ordered(value)]));return value;}return JSON.stringify(ordered(value));}

interface PendingPi {
  id: string;
  ids?: string[];
  submittedAt?: string;
}

class InkPad {
  private recovery!: PadRecoveryPanel;
  private startupIssue?: string;
  private disconnectedAt?: number;
  private database:InkPadStore|undefined;
  private binding:PadBinding|undefined;
  private document:InkDocument|undefined;
  private page="";
  private segment:CaptureSegment|undefined;
  private selectionTools!: SelectionTools;
  private tool:InkTool="pen";
  private board:InkCanvas|undefined;
  private layoutEnabled = false;
  private paperClipboard = false;
  private readonly clipboard = new InkClipboard(() => this.board);
  private palette:InkPalette|undefined;
  private readonly clipStore=new InkClipTrayStore(PAD_CLIPS_KEY);
  private piDock:InkPiDock|undefined;
  private lassoMenu:InkLassoMenu|undefined;
  private gestureActive=false;
  private transport:InkPadTransport|undefined;
  private standby:InkPadStandbyTransport|undefined;
  private standbyReady=false;
  private cleanableStaleKeys:string[]=[];
  private draftsRevision=0;
  private sharedTray = false;
  private clipHeads = false;
  private confirmed=0;
  private pending=0;
  private persisted=true;
  private fenced=false;
  private fenceCode:string|undefined;
  private static readonly STANDBY_FENCE_CODES=new Set(["writer_revoked","credential_expired","authentication_failed",TRASHED_REASON]);
  private enqueueTail:Promise<void>=Promise.resolve();
  private buffered=new Map<string,{draft:PadDraft;item:InkOutboxItem}>();
  private flushing:Promise<boolean>|undefined;
  private state:"connecting"|"ready"|"offline"|"conflict"="offline";
  private metrics:CanvasMetrics={pointerEvents:0,coalescedSamples:0,cancelled:0,lastPointer:"—",frameMs:0,activePoints:0};
  private snapshotRequest:{id:string;head:number}|undefined;
  private projection:{document:InkDocument;count:number;value:InkProjection}|undefined;
  private lastMetricsSummary=0;
  private navigationRevision=0;
  private note:PadNote|undefined;
  private problemCard:PadProblemCard|null|undefined;
  private studyCards:PadStudyCard[]=[];
  private stickerLayer:StudyStickerLayer|undefined;
  private stickersHidden=false;
  private focusMode=false;
  private focusPillCollapsed=false;
  private focusPopoverOpen=false;
  private focusProblemPeek=false;
  private enteredNativeFullscreen=false;
  private renaming:Promise<void>|undefined;
  private static readonly FOCUS_MODE_KEY="mathscape:ink-pad-focus-mode";

  async start():Promise<void> {
    root.innerHTML=`<main class="lab-pad"><header class="pad-header"><div class="pad-title"><span class="lab-mark">M</span><strong id="pad-title">Mathscape InkPad</strong><button id="pad-rename" type="button" class="pad-rename-button" title="修改手稿标题">改名</button><span class="lab-badge">P3</span></div><div class="pad-header-right"><button id="pad-focus-enter" type="button" class="pad-focus-enter-btn" title="${t("ink.pad.focusEnterTitle")}">${t("ink.pad.focusEnter")}</button><span id="pad-connection" role="status">正在准备本机存储…</span></div></header>
      <form id="pad-rename-form" class="pad-rename" hidden><input id="pad-rename-input" maxlength="${INK_TITLE_MAX}" aria-label="手稿标题" placeholder="留空恢复自动标题" autocomplete="off"><button id="pad-rename-save" type="submit">保存标题</button><button id="pad-rename-cancel" type="button">取消</button></form>
      <div id="pad-title-choice" class="pad-rename" role="group" aria-label="标题冲突" hidden><span id="pad-title-choice-text"></span><button id="pad-title-theirs" type="button"></button><button id="pad-title-mine" type="button"></button></div>
      <nav class="ink-toolbar" aria-label="书写工具"><div class="ink-tool-group"><button id="pad-pen" class="is-active">笔</button><button id="pad-select">套索选择</button><button id="pad-erase">整笔擦除</button><button id="pad-partial_erase">局部擦除</button><button id="pad-undo">撤销</button><button id="pad-redo">重做</button></div>
      <div class="ink-tool-group"><span id="pad-palette-host"></span><label class="ink-control">笔宽<input id="pad-width" type="range" min="1" max="16" step="0.5" value="4"></label><label class="ink-control"><input id="pad-finger" type="checkbox">手指书写</label></div>
      <div class="ink-tool-group"><select id="pad-page" aria-label="页面"></select><button id="pad-add-page">新增页面</button><button id="pad-zoom-out" aria-label="缩小">−</button><button id="pad-fit">整页</button><button id="pad-zoom-in" aria-label="放大">＋</button></div></nav>
      <details id="pad-problem-card" class="pad-problem-card" hidden>
        <summary class="pad-problem-card-summary"><span id="pad-problem-card-title">题目卡片</span><span id="pad-problem-card-meta" class="pad-problem-card-meta"></span></summary>
        <div id="pad-problem-card-status" class="pad-problem-card-status" hidden></div>
        <div id="pad-problem-card-body" class="pad-problem-card-body"></div>
        <p id="pad-problem-card-truncated" class="pad-problem-card-truncated" hidden>正文已截断</p>
        <button id="pad-problem-card-retry" class="pad-problem-card-retry" type="button" hidden>重新读取原文</button>
      </details>
      <section id="pad-board" class="ink-board" aria-label="平板画板">
        <div id="pad-focus-dock" class="pad-focus-dock" hidden>
          <div id="pad-focus-pill" class="pad-focus-pill" role="toolbar" aria-label="${t("ink.pad.focusBarAria")}">
            <span id="pad-focus-dot" class="pad-focus-dot" data-state="offline" aria-hidden="true"></span>
            <button id="pad-focus-pen" type="button" class="pad-focus-tool is-active" title="${t("ink.pad.toolPen")}">${t("ink.pad.toolPen")}</button>
            <button id="pad-focus-partial_erase" type="button" class="pad-focus-tool" title="${t("ink.pad.toolPartialErase")}">${t("ink.pad.toolEraseShort")}</button>
            <button id="pad-focus-select" type="button" class="pad-focus-tool" title="${t("ink.pad.toolSelect")}">${t("ink.pad.toolSelectShort")}</button>
            <span class="pad-focus-sep" aria-hidden="true"></span>
            <span id="pad-focus-swatches" class="pad-focus-swatches" role="group" aria-label="${t("ink.pad.focusColors")}"></span>
            <span class="pad-focus-sep" aria-hidden="true"></span>
            <button id="pad-focus-undo" type="button" class="pad-focus-tool" title="${t("ink.pad.toolUndo")}" aria-label="${t("ink.pad.toolUndo")}">↶</button>
            <button id="pad-focus-redo" type="button" class="pad-focus-tool" title="${t("ink.pad.toolRedo")}" aria-label="${t("ink.pad.toolRedo")}">↷</button>
            <button id="pad-focus-more" type="button" class="pad-focus-tool" aria-expanded="false" aria-controls="pad-focus-popover" title="${t("ink.pad.focusMore")}">⋯</button>
            <button id="pad-focus-collapse" type="button" class="pad-focus-tool" title="${t("ink.pad.focusCollapseBar")}" aria-label="${t("ink.pad.focusCollapseBar")}">‹</button>
            <button id="pad-focus-exit" type="button" class="pad-focus-exit" title="${t("ink.pad.focusExitTitle")}">${t("ink.pad.focusExit")}</button>
          </div>
          <button id="pad-focus-expand" type="button" class="pad-focus-mini-pill" hidden title="${t("ink.pad.focusExpandBar")}">${t("ink.pad.focusToolsShort")} ›</button>
          <div id="pad-focus-popover" class="pad-focus-popover" hidden>
            <div class="pad-focus-pop-row">
              <label class="pad-focus-pop-label"><span>${t("ink.pad.focusWidth")}</span><input id="pad-focus-width" type="range" min="1" max="16" step="0.5" value="4"></label>
            </div>
            <div class="pad-focus-pop-row">
              <button id="pad-focus-erase" type="button" class="pad-focus-pop-btn">${t("ink.pad.toolWholeErase")}</button>
              <label class="pad-focus-pop-check"><input id="pad-focus-finger" type="checkbox"><span>${t("ink.pad.focusFinger")}</span></label>
            </div>
            <div class="pad-focus-pop-row">
              <select id="pad-focus-page" class="pad-focus-pop-select" aria-label="${t("ink.pad.focusPage")}"></select>
              <button id="pad-focus-add-page" type="button" class="pad-focus-pop-btn">${t("ink.pad.focusAddPage")}</button>
              <button id="pad-focus-fit" type="button" class="pad-focus-pop-btn">${t("ink.pad.focusFit")}</button>
              <button id="pad-focus-paper" type="button" class="pad-focus-pop-btn">${t("ink.pad.focusPaper")}</button>
            </div>
            <div class="pad-focus-pop-row">
              <button id="pad-focus-stickers" type="button" class="pad-focus-pop-btn" hidden>${t("studyAssets.sticker.hideAll")}</button>
              <button id="pad-focus-problem" type="button" class="pad-focus-pop-btn" hidden>${t("ink.pad.focusProblemCard")}</button>
            </div>
            <p id="pad-focus-status" class="pad-focus-pop-status"></p>
          </div>
        </div>
      </section>
      <footer class="pad-footer"><div class="pad-save-state"><span id="pad-local-status">尚未打开手稿</span><span id="pad-desktop-status">尚未连接电脑</span></div><div class="ink-file-actions"><button id="pad-sync">立即同步</button><button id="pad-snapshot">保存快照</button><button id="pad-export">导出恢复草稿</button><button id="pad-png">导出 PNG</button><button id="pad-retry">重试连接</button><select id="pad-drafts" aria-label="最近手稿"></select><button id="pad-clean-stale" type="button" class="pad-clean-stale" hidden title="仅清理已完全同步且失去写入权的旧缓存，绝不删除任何未同步笔迹">清理旧缓存</button></div><p id="pad-status" class="lab-status" role="status">请使用 Mathscape 中展示的二维码配对。</p><details class="ink-diagnostics"><summary>输入与恢复诊断</summary><div id="pad-diagnostics"></div></details></footer></main>`;
    // N3.0: shared presets + custom colour; the tablet remembers its own choice.
    this.palette=createInkPalette({storageKey:PAD_COLOR_KEY,idPrefix:"pad",onPaper:()=>this.openPaper(),onChange:()=>this.syncFocusSwatches()});element("#pad-palette-host").replaceWith(this.palette.element);
    element("#pad-redo").after(this.clipboard.button);
    this.recovery = new PadRecoveryPanel(element(".pad-footer"));
    this.initPiWidgets();
    this.events();this.initFocusMode();this.controls();this.initProblemCard();
    let pairing = false;
    try{
      this.database=await InkPadStore.open(false);
      // Preserve access to existing IndexedDB rows when writes fail at startup.
      try { await this.database.checkWritable(); }
      catch { this.startupIssue = "storage_boot"; }
      const target=new URLSearchParams(location.hash.slice(1));
      let missingDocument=false;
      if(target.has("doc")&&!target.has("pair")){
        // Resume links carry no credential; they select one already stored on this device.
        const id=target.get("doc")!;
        const match=(await this.database.drafts()).filter(draft=>draft.binding.lease.document_id===id).sort((a,b)=>b.binding.lease.writer_epoch-a.binding.lease.writer_epoch)[0];
        if(match){
          this.binding=match.binding;
          if(!this.startupIssue)await this.database.activate(match.binding);
        }else missingDocument=true;
        history.replaceState(null,"",location.pathname);
      }
      if(!missingDocument)this.binding ??= await this.database.active();
      if(this.binding){
        const cached=await this.database.draft(this.binding.key);
        if(cached)await this.mountCached(cached);
      }
      if(this.startupIssue){
        element("#pad-connection").textContent=t("ink.recovery.storage");
        this.summary();
        return;
      }
      await this.refreshDrafts();
      const token=new URLSearchParams(location.hash.slice(1)).get("pair");
      if(token){
        await this.enqueueTail;this.clearSurface();
        this.message("正在配对当前手稿…");
        pairing=true;
        await this.acceptPairing(token,"qr");
        pairing=false;
        history.replaceState(null,"",location.pathname);
      }
      if(!this.binding)this.startupIssue=missingDocument?"missing":"unpaired";
      if(this.binding)this.connect();else{element("#pad-connection").textContent="尚未配对";this.connectStandby();}
      this.summary();
      if(missingDocument)this.message(t("ink.recovery.missingAccess"));
      setInterval(()=>{void this.syncClips();this.transport?.report(this.pending,this.persisted,this.page);this.summary();},1000);
      const quiet=this.fenced||!this.binding;
      if("serviceWorker" in navigator){try{if(!navigator.serviceWorker.controller)await navigator.serviceWorker.register("/pad/sw.js",{scope:"/pad/"});await navigator.serviceWorker.ready;if(!quiet&&!this.fenced&&this.binding)this.message("画板已准备离线恢复；书写会自动同步到电脑。");}catch{if(!quiet&&!this.fenced&&this.binding)this.message("操作队列可恢复，离线页面缓存未完成；保持本页打开或先导出恢复草稿。");}}
    }catch(error){
      this.startupIssue=!window.isSecureContext?"insecure":pairing&&!(error instanceof DOMException)?"pairing":"storage_boot";
      this.fenced=true;
      if(this.document)this.mount(this.document,this.page);
      this.controls();
      this.summary();
      if(this.startupIssue==="storage_boot")this.message(t("ink.recovery.checkStorage"));
      else if(this.startupIssue==="insecure")this.message(t("ink.recovery.trust"));
      else this.message(error instanceof Error ? error.message : t("ink.recovery.pairAgain"));
      element("#pad-connection").textContent="配对或本机恢复存储不可用";
    }
  }
  private async mountCached(draft: PadDraft): Promise<void> {
    const [reason, pending] = await Promise.all([
      this.database!.blockedReason(draft.key), this.database!.pending(draft.binding),
    ]);
    if(this.binding?.key !== draft.key)return;
    this.confirmed = draft.confirmed_head;
    this.pending = pending.length;
    this.fenceCode = this.startupIssue ?? reason;
    this.fenced = !!this.fenceCode;
    this.layoutEnabled = !!draft.layout;
    this.paperClipboard = !!draft.paper_clipboard;
    this.mount(parseInkDocument(draft.document),draft.page_id);
    this.summary();
  }

  private showRecovery(): void {
    // Do not resize the drawing surface in the middle of a pen gesture.
    if(this.gestureActive)return;
    const delayed = this.disconnectedAt !== undefined && Date.now() - this.disconnectedAt >= 5000;
    const code = this.startupIssue ?? (this.fenced ? this.fenceCode : delayed ? "unreachable" : undefined);
    if (code && code !== "unreachable" && this.focusMode) this.setFocusMode(false, false);
    this.recovery.render(code ? {
      code, document: !!this.document, pending: this.pending, buffered: this.buffered.size,
      standby: this.standbyReady, host: location.host,
    } : null);
  }

  private events():void {
    const form=element<HTMLFormElement>("#pad-rename-form"),input=element<HTMLInputElement>("#pad-rename-input");
    element<HTMLButtonElement>("#pad-rename").onclick=()=>{if(!this.document||this.fenced)return;element("#pad-title-choice").hidden=true;form.hidden=false;input.value=this.document.title;input.focus();input.select();};
    element<HTMLButtonElement>("#pad-rename-cancel").onclick=()=>{form.hidden=true;};
    input.onkeydown=event=>{if(event.key==="Escape"){event.preventDefault();form.hidden=true;}};
    form.onsubmit=event=>{event.preventDefault();void this.requestRename(input.value);};
    for(const tool of ["pen","select","erase","partial_erase"] as const)element<HTMLButtonElement>("#pad-"+tool).onclick=()=>{this.setTool(tool);};
    // N3.0: delete the lasso selection with one multi-stroke erase (one undo restores it).
    window.addEventListener("keydown", event => {
      if (!this.document || isTypingTarget(event.target) || document.querySelector('[role="dialog"]:not([hidden]), dialog[open]')) return;
      if (this.clipboard.shortcut(event)) event.preventDefault();
    });
    window.addEventListener("keydown",event=>{if(document.querySelector("dialog[open]")||!isDeleteKey(event)||isTypingTarget(event.target)||!this.document||this.fenced||this.tool!=="select"||!this.board?.selectionCount())return;event.preventDefault();this.board.deleteSelection();this.summary();});
    for(const kind of ["undo","redo"] as const)element<HTMLButtonElement>("#pad-"+kind).onclick=()=>{if(!this.document||this.fenced)return;this.board?.resetTransientInteraction();const target=projectInk(this.document)[kind].at(-1);if(target)this.commit({kind,target_command_id:target});};
    element<HTMLButtonElement>("#pad-add-page").onclick=()=>{if(!this.document||this.fenced)return;this.board?.resetTransientInteraction();const page:InkPage={id:inkId(),width:1200,height:1600};this.document.pages.push(page);this.commit({kind:"page_add",page});this.page=page.id;this.pages();this.board?.setSelection([]);this.board?.fit();this.stickerLayer?.syncViewport();this.syncFocusToolbar();};
    element<HTMLSelectElement>("#pad-page").onchange=()=>{this.board?.resetTransientInteraction();this.page=element<HTMLSelectElement>("#pad-page").value;element<HTMLSelectElement>("#pad-focus-page").value=this.page;this.board?.setSelection([]);this.board?.fit();this.stickerLayer?.syncViewport();this.summary();};
    element<HTMLButtonElement>("#pad-fit").onclick=()=>this.board?.fit();element<HTMLButtonElement>("#pad-zoom-in").onclick=()=>this.board?.zoom(1.3);element<HTMLButtonElement>("#pad-zoom-out").onclick=()=>this.board?.zoom(1/1.3);
    element<HTMLButtonElement>("#pad-sync").onclick=()=>{this.board?.finish();void this.retryBuffered().then(()=>{if(this.storageBlocked()&&!this.buffered.size)this.connect();else void this.flush();});};
    element<HTMLButtonElement>("#pad-retry").onclick=async()=>{
      await this.retryBuffered();
      if(this.buffered.size)return;
      if(this.fenced && this.fenceCode!=="device_busy" && !this.storageBlocked()){
        if(InkPad.STANDBY_FENCE_CODES.has(this.fenceCode??""))this.connectStandby();
        this.message(t(this.pending ? "ink.recovery.downloadFirst" : "ink.recovery.paused"));
        return;
      }
      this.connect();
    };
    element<HTMLButtonElement>("#pad-snapshot").onclick=()=>void this.snapshot();
    element<HTMLButtonElement>("#pad-export").onclick=()=>{
      if(!this.document)return;
      try {
        this.board?.finish();
        let json:string;
        let validated=true;
        try { json=encodeInk(this.document); }
        catch { json=JSON.stringify(this.document); validated=false; }
        download(new Blob([json],{type:"application/json"}),`mathscape-ink-recovery-${this.document.document_id}.json`);
        this.message(t(validated ? "ink.recovery.savedFile" : "ink.recovery.rawFile"));
      } catch(error){ this.message(String(error)); }
    };
    element<HTMLButtonElement>("#pad-png").onclick = () => {
      const board = this.board, page = this.page;
      if (!board || !this.document) return;
      chooseExport(isInfinite(this.document, page), !!board.selectionCount(), options => {
        if (this.board !== board || page !== this.page) return;
        try {
          board.png(options).toBlob(blob => { if (blob) download(blob,"mathscape-ink-page.png"); });
        } catch (error) { this.message(String(error)); }
      });
    };
    element<HTMLSelectElement>("#pad-drafts").onchange=()=>void this.openDraft(element<HTMLSelectElement>("#pad-drafts").value);
    element<HTMLButtonElement>("#pad-clean-stale").onclick=()=>void this.cleanStaleDrafts();
    // H1: back in the foreground or on the network, check the connection instead of trusting OPEN.
    const wake=()=>{if(this.standby)this.standby.probe();else this.transport?.probe();};
    window.addEventListener("online",wake);
    document.addEventListener("visibilitychange",()=>{if(document.visibilityState==="visible")wake();});
    window.addEventListener("pagehide",()=>{this.board?.finish();this.transport?.close();this.closeStandby();});
    window.addEventListener("pageshow",event=>{if(event.persisted){if(this.binding&&!this.fenced)this.connect();else if(!this.binding||InkPad.STANDBY_FENCE_CODES.has(this.fenceCode??""))this.connectStandby();}});
    window.addEventListener("hashchange",()=>{
      const next=new URLSearchParams(location.hash.slice(1));
      if(!next.has("pair")&&!next.has("doc"))return;
      this.board?.finish();void this.enqueueTail.then(()=>{if(this.buffered.size)this.message("当前笔迹尚未保存到本机，请先导出恢复草稿，再打开新的配对链接。");else location.reload();});
    });
    window.addEventListener("beforeunload",event=>{if(this.buffered.size){event.preventDefault();event.returnValue="";}});
  }
  private brush():InkBrush{return {renderer:"perfect-freehand@1.2.3",color:this.palette?.value()??INK_DEFAULT_COLOR,width:Number(element<HTMLInputElement>("#pad-width").value),smoothing:0.35,streamline:0.15,thinning:0.4,simulate_pressure:false};}
  private segmentId():string {
    if(!this.segment){this.segment={id:inkId(),started_at:new Date().toISOString(),user_agent:navigator.userAgent,secure_context:window.isSecureContext,coalesced_events:typeof PointerEvent.prototype.getCoalescedEvents==="function",pointer_raw_update:"onpointerrawupdate" in window,device_pixel_ratio:window.devicePixelRatio||1,time_origin_ms:performance.timeOrigin,pressure_capability:"unknown",tilt_capability:"unknown"};this.document!.capture_segments.push(this.segment);}return this.segment.id;
  }
  private openPaper(): void {
    const doc = this.document, page = this.page;
    if (!doc || this.fenced || !this.layoutEnabled) return;
    this.board?.resetTransientInteraction();
    const previous = isInfinite(doc, page);
    choosePaper(paperOf(doc), previous, false, (layout, infinite) => {
      if (doc !== this.document || page !== this.page || this.fenced || !this.layoutEnabled) {
        this.message(t("ink.layout.changed"));
        return false;
      }
      if (layout) this.commit({ kind: "layout", ...layout });
      if (previous !== infinite) {
        this.board?.setSelection([]);
        this.commit({ kind: "canvas", page_id: page, infinite });
      }
      return true;
    });
  }

  private setTool(tool:InkTool, shape: SelectionShape = "lasso"):void {
    this.board?.resetTransientInteraction();
    this.tool=tool;
    this.selectionTools.activate(tool === "select", shape);
    for(const value of ["pen","erase","partial_erase"])element("#pad-"+value).classList.toggle("is-active",value===tool);
    this.board?.refresh();
    this.lassoMenu?.update();
    this.syncFocusToolbar();
    this.summary();
  }
  private initPiWidgets():void {
    this.selectionTools = new SelectionTools(element<HTMLButtonElement>("#pad-select"), shape => {
      this.setTool("select", shape);
      this.board?.setSelection([]);
      if (shape === "band") this.message(t("ink.pi.bandHint"));
    });
    const boardHost=element("#pad-board");
    this.piDock?.dispose();
    this.lassoMenu?.dispose();
    this.piDock=new InkPiDock({
      host:boardHost,
      store:this.clipStore,
      sourceDevice:"ipad_inkpad",
      idPrefix:"pad-pi",
      storageKeyPrefix:"mathscape:ink-pad-pi",
      pinnedTheme:"parchment",
      currentDocumentId:()=>this.document?.document_id,
      onStageArea: area => this.stageSelectionToPi(area),
      onLocateClip:clip=>this.locateClip(clip),
      onSubmit:draft=>this.submitToPi(draft),
      onStatus:message=>this.message(message),
    });
    this.lassoMenu=new InkLassoMenu({
      host:boardHost,
      getAnchorRect:()=>this.board?.selectionHostRect(),
      getSelectionCount:()=>this.board?.selectionCount()??0,
      isReadOnly:()=>this.fenced,
      isVisible:()=>Boolean(this.document&&this.board&&this.tool==="select"&&!this.gestureActive),
      onCopy: cut => this.clipboard.copy(cut),
      isDark: () => !!this.document && paperOf(this.document).dark,
      getCurrentColor:()=>this.palette?.value()??INK_DEFAULT_COLOR,
      getSendPostureLabel:()=>postureLabel(this.piDock?.getPosture()??"feynman_align"),
      onStageToPi:()=>{this.stageSelectionToPi();},
      onSendToPi:()=>{void this.sendSelectionDirectlyToPi();},
      onRecolor:color=>this.recolorSelection(color),
      onDelete:()=>{if(!this.document||this.fenced||this.tool!=="select")return;this.board?.deleteSelection();this.lassoMenu?.update();this.summary();},
    });
    window.addEventListener(LOCALE_CHANGED,()=>{this.selectionTools.refreshCopy();this.lassoMenu?.refreshCopy();this.piDock?.refreshCopy();});
  }
  private recolorSelection(color:string):void {
    if(!this.document||this.fenced||this.tool!=="select"||!this.board?.selectionCount())return;
    const ids=this.board.selectedIds();
    this.palette?.set(color);
    this.commit({kind:"restyle",stroke_ids:ids,color});
    this.board.setSelection(ids);
    this.lassoMenu?.update();
    this.summary();
  }
  private async syncClips(): Promise<void> {
    const transport = this.transport;
    if (!this.document || this.fenced || !transport?.isReady()) {
      this.piDock?.setClipStatus(this.clipStore.syncStatus());
      return;
    }
    if (!this.sharedTray) {
      this.piDock?.setClipStatus(t("ink.pi.clipLocal"));
      return;
    }
    try {
      await this.clipStore.sync(this.document, this.confirmed, request => transport.syncClips(request));
      this.piDock?.setClipStatus(this.clipStore.syncStatus());
    } catch {
      this.piDock?.setClipStatus(t("ink.pi.clipSyncError"));
    }
  }

  private captureSelectionClip(area: ClipArea = "selection"):{clip:InkClip;duplicate:boolean}|undefined {
    if(!this.document||!this.board)return undefined;
    const strokes=this.board.clipStrokes(area);
    if (!strokes.length || strokes.length > 5000) {
      const message = t(strokes.length ? "ink.pi.clipLimit" : area === "selection" ? "ink.pi.statusNoSelection" : "ink.pi.emptyArea");
      this.piDock?.setFeedback(message);
      this.message(message);
      return undefined;
    }
    const pageIndex=Math.max(1,this.document.pages.findIndex(page=>page.id===this.page)+1);
    const clip=buildInkClip({
      paper:paperOf(this.document),
      documentId:this.document.document_id,
      documentTitle:this.document.title,
      pageId:this.page,
      pageIndex,
      capturedHeadSeq:this.document.operations.length,
      strokes,
      defaultIndex:this.clipStore.nextIndex(),
    });
    if(!clip)return undefined;
    return this.clipStore.add(clip);
  }
  private stageSelectionToPi(area: ClipArea = "selection"):boolean {
    const added=this.captureSelectionClip(area);
    if(!added)return false;
    this.piDock?.pulseReceived();
    const msg=added.duplicate?t("ink.pi.statusDuplicate"):t("ink.pi.statusStaged",{count:this.clipStore.count()});
    this.message(msg);
    this.piDock?.setFeedback(msg);
    return true;
  }
  private async sendSelectionDirectlyToPi():Promise<void> {
    const added=this.captureSelectionClip();
    if(!added)return;
    this.piDock?.pulseReceived();
    await this.piDock?.submitDirect(added.clip);
  }
  private locateClip(clip:InkClip):void {
    if(!this.document||clip.document_id!==this.document.document_id){
      const msg=t("ink.pi.statusOtherDocLocate",{title:clip.document_title||t("ink.pi.clipOtherDoc")});
      this.piDock?.setFeedback(msg);
      this.message(msg);
      return;
    }
    this.setTool("select");
    if(this.page!==clip.page_id&&this.document.pages.some(page=>page.id===clip.page_id)){
      this.page=clip.page_id;
      this.pages();
      this.board?.fit();
    }
    this.board?.setSelection(clip.stroke_ids);
    this.board?.focusSelection();
    if(!(this.board?.selectionCount()??0)){
      const msg=t("ink.pi.statusStrokesMissing");
      this.piDock?.setFeedback(msg);
      this.message(msg);
    }
    this.board?.refresh();
    this.lassoMenu?.update();
    this.summary();
  }
  private mount(document:InkDocument,pageId?:string):void {
    this.recovery.render(null);
    if (this.document?.document_id !== document.document_id) this.selectionTools.stopCollecting();
    this.stickerLayer?.dispose();this.stickerLayer=undefined;
    this.board?.dispose();this.gestureActive=false;this.lassoMenu?.hide();this.piDock?.setReceiving(false);this.document=document;this.page=document.pages.some(page=>page.id===pageId)?pageId!:document.pages[0].id;this.segment=undefined;
    if (this.binding) this.clipStore.bind(document, this.binding.key, () => void this.syncClips(), () => !!this.piDock?.composing());
    this.clipboard.bind(location.origin);
    const boardHost = element("#pad-board");
    this.board=new InkCanvas(boardHost,{document:()=>this.document!,page:()=>this.document!.pages.find(page=>page.id===this.page)!,segmentId:()=>this.segmentId(),brush:()=>this.brush(),tool:()=>this.tool,fingerWriting:()=>element<HTMLInputElement>("#pad-finger").checked,readOnly:this.fenced,refitOnResize:true,
      fitButton: element("#pad-fit"),
      onCollect: () => this.selectionTools.collecting && this.stageSelectionToPi(),
      clipboard: this.clipboard,
      writable: () => this.paperClipboard && !this.fenced && !!this.binding && !!this.database,
      onPaste: strokes => {
        this.setTool("select");
        this.commit({ kind: "paste", strokes });
      },
      selectionShape: () => this.selectionTools.shape,
      onBandStart: active => this.selectionTools.markStart(active),
      drawUnderlay: (ctx, box, paper) => {
        const stickers = this.stickerLayer?.visibleStickersForPage(this.page) ?? [];
        if (stickers.length) {
          drawStudyStickersOnCanvas(ctx, stickers, box, paper, (linkId) =>
            this.stickerLayer?.measuredWorldHeight(linkId) ?? null,
          );
        }
      },
      onStroke:stroke=>this.commit({kind:"stroke",stroke}),onErase:stroke_ids=>this.commit({kind:"erase",stroke_ids}),onPartialErase:(source_stroke_id,fragments)=>this.commit(fragments.length?{kind:"partial_erase",source_stroke_id,fragments}:{kind:"erase",stroke_ids:[source_stroke_id]}),onTransform:(stroke_ids,matrix)=>this.commit({kind:"transform",stroke_ids,matrix}),onSelection:()=>{this.lassoMenu?.update();this.summary();},onViewportChange:()=>{this.lassoMenu?.update();this.stickerLayer?.syncViewport();},onGestureChange:active=>{this.gestureActive=active;this.stickerLayer?.setGestureActive(active);if(active){this.lassoMenu?.hide();this.setFocusPopoverOpen(false);}else this.lassoMenu?.update();},onSelectionDragMove:(clientX,clientY)=>{const hit=this.piDock?.hitTestDropZone(clientX,clientY)??false;this.piDock?.setReceiving(hit);return hit;},onSelectionDragDrop:(_ids,clientX,clientY)=>{const hit=this.piDock?.hitTestDropZone(clientX,clientY)??false;this.piDock?.setReceiving(false);if(!hit)return false;this.stageSelectionToPi();return true;},onSelectionDragCancel:()=>{this.piDock?.setReceiving(false);},onMetrics:metrics=>{this.metrics=metrics;if(performance.now()-this.lastMetricsSummary>=100){this.lastMetricsSummary=performance.now();this.summary();}},onMessage:message=>this.message(message),onPreview:stroke=>this.transport?.preview(stroke)});
    this.stickerLayer = new StudyStickerLayer({
      host: boardHost,
      viewport: () => this.board?.viewport() ?? { scale: 1, offsetX: 0, offsetY: 0, width: 0, height: 0 },
      pageId: () => this.page,
      isDarkPaper: () => !!this.document && paperOf(this.document).dark,
      readOnly: () => this.fenced || !this.transport?.isReady(),
      canUnpin: false,
      canJumpDialogue: false,
      canReplayVisual: false,
      onUpdatePlacement: (linkId, cardPageId, card) => {
        this.studyCards = this.studyCards.map((entry) =>
          entry.link_id === linkId ? { ...entry, page_id: cardPageId, canvas_card: card } : entry,
        );
        this.stickerLayer?.setStickers(this.toCanvasStickers());
        this.stickerLayer?.syncViewport();
        void this.transport
          ?.updateStudyCard(inkId(), linkId, cardPageId, card)
          .then((cards) => {
            if (cards && this.binding) this.applyStudyCards(cards, this.binding.lease.document_id);
          })
          .catch(() => { /* Keep optimistic tablet placement until reconnect. */ });
      },
      onToast: (msg) => this.message(msg),
    });
    this.stickerLayer.setHidden(this.stickersHidden);
    this.stickerLayer.setStickers(this.toCanvasStickers());
    element("#pad-title").textContent=document.title;this.pages();this.controls();this.piDock?.render();this.board.refresh();this.stickerLayer.syncViewport();this.lassoMenu?.update();this.syncFocusToolbar();
  }
  /** Tear down the canvas before clearing the document so callbacks cannot read `.pages` on undefined. */
  private clearSurface():void {
    this.stickerLayer?.dispose();
    this.stickerLayer=undefined;
    this.studyCards=[];
    this.board?.finish();
    this.board?.dispose();
    this.board=undefined;
    this.gestureActive=false;
    this.lassoMenu?.hide();
    this.piDock?.setReceiving(false);
    this.document=undefined;
    this.page="";
    this.segment=undefined;
    this.projection=undefined;
    this.note=undefined;
    this.problemCard=undefined;
    this.renderProblemCard();
    this.snapshotRequest=undefined;
    this.fenced=false;
    this.fenceCode=undefined;
    this.startupIssue=undefined;
    this.disconnectedAt=undefined;
    this.recovery.render(null);
    this.confirmed=0;
    this.pending=0;
    if (this.focusMode) this.setFocusMode(false, false);
    element("#pad-title").textContent="Mathscape InkPad";
    this.controls();
  }
  /** Shared with the #pair= bootstrap path: activate the lease then reconnect for session_context → mount. */
  private async acceptPairing(pairingToken:string,via:"qr"|"desktop_push"):Promise<void> {
    if(!this.database)throw new Error("本机存储尚未就绪。");
    if(!/^[0-9a-f]{64}$/.test(pairingToken))throw new Error(via==="desktop_push"?"切换令牌无效。":"二维码凭据不完整，请重新扫码。");
    const pair=await this.database.pairing(pairingToken,credential());
    const response=await fetch("/api/pair",{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({pairing_token:pair.token,resume_secret:pair.credential,device:{user_agent:navigator.userAgent,secure_context:window.isSecureContext,storage_recovery:true,via}})});
    const result=await response.json();
    if(!response.ok)throw new Error(result.message??(via==="desktop_push"?"切换失败，请在电脑重新推送或扫码。":"配对失败，请在电脑重新生成二维码。"));
    const binding:PadBinding={key:`${result.lease.session_id}:${result.lease.writer_epoch}`,credential:pair.credential,lease:result.lease};
    await this.database.activate(binding);
    if(typeof result.standby_token==="string")await this.database.setStandbyToken(result.standby_token);
    this.binding=binding;
    this.startupIssue=undefined;
    this.buffered.clear();
    this.persisted=true;
  }
  private draft(document=this.document!,binding=this.binding!):PadDraft {return {layout:this.layoutEnabled,paper_clipboard:this.paperClipboard,key:binding.key,binding,document:{...inkMetadata(document),operations:document.operations},confirmed_head:this.confirmed,page_id:this.page,updated_at:new Date().toISOString()};}
  private commit(command:Parameters<typeof appendInk>[1]):void {
    if(!this.document||!this.binding||!this.database||this.fenced)return;
    try{
      appendInk(this.document,command);const operation=this.document.operations.at(-1)!;
      const item:InkOutboxItem={request_id:inkId(),document_id:this.document.document_id,session_id:this.binding.lease.session_id,writer_epoch:this.binding.lease.writer_epoch,expected_head:operation.seq-1,client_seq:operation.seq,queued_at:new Date().toISOString(),metadata:inkMetadata(this.document),operation};
      const draft=this.draft();this.buffered.set(item.request_id,{draft,item});this.pending++;this.persisted=false;
      this.enqueueTail=this.enqueueTail.then(async()=>{
        try{await this.database!.enqueue(draft,item);this.buffered.delete(item.request_id);this.persisted=!this.buffered.size;}
        catch(error){this.persisted=false;this.pauseForStorage(error);}
        this.summary();
      });
      void this.enqueueTail.then(()=>this.flush());this.board?.refresh();this.summary();
    }catch(error){this.message(String(error));}
  }
  private storageBlocked(): boolean {
    return this.fenceCode === "local_storage_failed" || this.fenceCode === "quota";
  }

  private pauseForStorage(error: unknown): void {
    if(!this.fenced) {
      this.board?.finish();
      this.fenced=true;
      this.fenceCode=error instanceof DOMException && error.name==="QuotaExceededError" ? "quota" : "local_storage_failed";
      this.transport?.close();
      this.state="conflict";
      element("#pad-connection").textContent=t("ink.recovery.storageError");
      if(this.document)this.mount(this.document,this.page);
    }
    this.message(t("ink.recovery.storageError"));
    this.summary();
  }

  private async retryBuffered():Promise<void> {await this.enqueueTail;for(const [id,value] of this.buffered){try{await this.database!.enqueue(value.draft,value.item);this.buffered.delete(id);}catch(error){this.message(String(error));break;}}this.persisted=!this.buffered.size;this.summary();}
  private closeStandby():void {
    this.standby?.close();
    this.standby=undefined;
    this.standbyReady=false;
    element("#pad-connection").classList.remove("is-standby");
  }
  private async standbyCredentials():Promise<StandbyCredentials|undefined> {
    if(!this.database)return undefined;
    const standby_token=await this.database.getStandbyToken();
    let credential=this.binding?.credential;
    if(!credential){
      const drafts=await this.database.drafts();
      credential=drafts[0]?.binding.credential;
    }
    if(!standby_token&&!credential)return undefined;
    return {standby_token,credential};
  }
  private connectStandby():void {
    if(!this.database)return;
    if(this.transport?.isReady()&&!this.fenced)return;
    this.closeStandby();
    const standby=new InkPadStandbyTransport(
      ()=>this.standbyCredentials(),
      (state,token)=>{
        if(this.standby!==standby)return;
        if(token)void this.database?.setStandbyToken(token);
        this.standbyReady=state==="ready";
        const conn=element("#pad-connection");
        conn.classList.toggle("is-standby",this.standbyReady);
        if(state==="ready"){
          if(this.fenced){
            conn.textContent=this.fenceCode===TRASHED_REASON
              ?"手稿已进回收站（只读）· 已在线待命，等待电脑推送"
              :"会话已失效/写入权已转移（只读）· 已在线待命，等待电脑推送";
          }else if(!this.binding){
            conn.textContent="平板已在线待命 · 等待电脑推送手稿";
          }
        }else if(state==="offline"){
          if(this.fenced){
            conn.textContent=this.fenceCode===TRASHED_REASON
              ?"手稿已进回收站（只读）· 待命连接中断，正在重连…"
              :"会话已失效/写入权已转移（只读）· 待命连接中断，正在重连…";
          }else if(!this.binding){
            conn.textContent="待命连接中断 · 正在重连电脑…";
          }
        }else if(state==="revoked"){
          void this.database?.clearStandbyToken();
          if(this.fenced)conn.textContent="会话已失效/写入权已转移 · 请重新扫码配对";
          else if(!this.binding)conn.textContent="电脑已停止配对服务 · 请重新扫码配对";
        }
        this.summary();
      },
      offer=>{if(this.standby===standby)void this.handleSwitchOffer(offer);},
    );
    this.standby=standby;
    standby.connect();
  }
  private connect():void {
    if(!this.binding||!this.database)return;
    this.closeStandby();
    this.transport?.close();
    this.disconnectedAt=Date.now();
    const binding=this.binding;
    const current=()=>this.transport===transport&&this.binding?.key===binding.key;
    const transport=new InkPadTransport(()=>binding,context=>this.restore(context,binding,current),(state,message,code)=>{
      if(!current())return;
      if(state==="offline"||state==="connecting")this.disconnectedAt??=Date.now();
      else this.disconnectedAt=undefined;
      this.state=state;element("#pad-connection").textContent=message;
      if(state==="conflict"){
        this.board?.finish();this.fenced=true;this.fenceCode=code;if(this.document)this.mount(this.document,this.page);this.message(message);
        if(code==="protocol_mismatch"&&!this.pending){const status=element("#pad-status");if(!status.querySelector("[data-reload]")){const button=document.createElement("button");button.type="button";button.dataset.reload="";button.textContent="刷新页面";button.onclick=()=>location.reload();status.append(" ",button);}}
        if(code && (InkPad.STANDBY_FENCE_CODES.has(code)||hasHistoryConflict(code))){
          void this.database?.markNeedsReauth(binding.key,code).then(()=>this.refreshDrafts()).catch(()=>this.message(t("ink.recovery.storageError")));
        }
        if(InkPad.STANDBY_FENCE_CODES.has(code??""))this.connectStandby();
      }
      if(state==="ready")void this.database?.clearNeedsReauth(binding.key).then(()=>this.refreshDrafts()).catch(()=>this.message(t("ink.recovery.checkStorage")));
      this.controls();this.summary();
    }, () => {
      if (!current()) return;
      void this.syncClips();
      const pending = this.piPending();
      if (pending) {
        this.piDock?.setState("busy");
        transport.queryPiTurn(pending.id);
      }
      void this.sendRename();
      void (this.flushing ?? Promise.resolve()).then(() => {
        if (current()) void this.flush();
      });
    }, note => { if (current()) void this.applyNote(note); },
    offer => { if (current()) void this.handleSwitchOffer(offer); },
    (card, documentId) => { if (current()) this.applyProblemCard(card, documentId); },
    status => { if (current()) this.applyPiStatus(status); },
    (cards, documentId) => { if (current()) this.applyStudyCards(cards, documentId); });
    this.transport = transport;
    transport.connect();
  }
  private async restore(context:PadContext,binding:PadBinding,current:()=>boolean):Promise<void> {
    if(!current())return;
    if(context.lease.document_id!==binding.lease.document_id||context.lease.session_id!==binding.lease.session_id||context.lease.writer_epoch!==binding.lease.writer_epoch)throw new PadTransportError("writer_revoked","会话身份或写入权已变化，原恢复队列将保持不变。");
    this.board?.finish();await this.enqueueTail;
    if(!current())return;
    if(this.buffered.size)throw new Error("本机尚有未成功保存的内容，请导出恢复草稿后重试。");
    const wasStorageBlocked=this.storageBlocked();
    const document=parseInkDocument(context.document);
    const pending=await this.database!.pending(binding);
    if(!current())return;
    // An older desktop backup, or a cleared local outbox, must not truncate the
    // only remaining full copy. Leave the mounted document available for export.
    if(context.head_seq < this.confirmed ||
      (this.document && this.document.operations.length > Math.max(context.head_seq, pending.at(-1)?.operation.seq ?? 0))){
      throw new PadTransportError("sequence_conflict",t("ink.recovery.conflict"));
    }
    if (!context.capabilities?.layout && pending.some(item => ["layout", "canvas"].includes(item.operation.kind))) {
      throw new PadTransportError("protocol_mismatch", t("ink.edit.upgrade"));
    }
    if (!context.capabilities?.paper_clipboard && pending.some(item => ["paper", "paste"].includes(item.operation.kind))) {
      throw new PadTransportError("protocol_mismatch", t("ink.edit.upgrade"));
    }
    for(const item of pending){
      if(item.operation.seq<=context.head_seq){if(canonical(document.operations[item.operation.seq-1])!==canonical(item.operation))throw new PadTransportError("sequence_conflict","本机队列与电脑历史不一致，请导出恢复草稿。");}
      else {if(item.operation.seq!==document.operations.length+1)throw new PadTransportError("sequence_conflict","恢复队列有序号缺口，原内容将保持不变。");Object.assign(document,structuredClone(item.metadata));document.operations.push(structuredClone(item.operation));}
    }
    // Queued metadata carries the title from when it was written; the server's note wins (H1).
    document.title=context.note?.title??context.document.title;this.note=context.note;
    parseInkDocument(document);if(!current())return;
    await this.database!.cache({...this.draft(document,binding),layout:!!context.capabilities?.layout,paper_clipboard:!!context.capabilities?.paper_clipboard,confirmed_head:context.head_seq});
    if(!current())return;
    this.layoutEnabled = !!context.capabilities?.layout;
    this.paperClipboard = !!context.capabilities?.paper_clipboard;
    this.sharedTray = !!context.capabilities?.clip_tray;
    this.clipHeads = !!context.capabilities?.clip_heads;
    this.confirmed=context.head_seq;this.pending=pending.length;this.fenced=false;this.fenceCode=undefined;
    this.disconnectedAt=undefined;
    if(wasStorageBlocked)this.message(t("ink.recovery.resumed"));
    this.mount(document,this.page);await this.refreshDrafts();
    if(!current())return;
    if(typeof context.standby_token==="string")await this.database!.setStandbyToken(context.standby_token);
    if(!current())return;
    // N3b: session_context may carry the primary-link card (or null / omitted).
    if("problem_card" in context)this.applyProblemCard(context.problem_card??null,binding.lease.document_id);
    if("study_cards" in context && Array.isArray(context.study_cards)){
      this.applyStudyCards(context.study_cards,binding.lease.document_id);
    }
  }
  private async requestRename(raw:string):Promise<void> {
    const binding=this.binding,document=this.document;if(!binding||!document||!this.database||this.fenced)return;
    let title:string;try{title=normalizeInkTitle(raw)??"";}catch(error){this.message(error instanceof Error?error.message:String(error));return;}
    element("#pad-rename-form").hidden=true;
    if(!this.note){this.message("电脑上的 Mathscape 版本不支持从平板改名，请在电脑上修改标题。");return;}
    if(title===document.title||(!title&&this.note.title_mode==="auto"))return;
    const intent:RenameIntent={request_id:inkId(),document_id:binding.lease.document_id,title,expected:this.note.title_revision};
    await this.database.metaPut("rename:"+binding.key,intent);
    this.message(this.transport?.isReady()?"正在同步标题…":"新标题已保存在本机，连接电脑后自动同步。");
    await this.sendRename();
  }
  /** Sends the stored rename intent once; retries reuse its request id. */
  private async sendRename():Promise<void> {
    if(this.renaming)return this.renaming;
    const task=this.sendRenameOnce();this.renaming=task;try{await task;}finally{if(this.renaming===task)this.renaming=undefined;}
  }
  private async sendRenameOnce():Promise<void> {
    const binding=this.binding,transport=this.transport,database=this.database;
    if(!binding||!database||!transport?.isReady()||this.fenced)return;
    const key="rename:"+binding.key,intent=await database.metaGet<RenameIntent>(key);if(!intent)return;
    try{
      const note=await transport.rename(intent.request_id,intent.title,intent.expected);
      await database.metaDelete(key);await this.applyNote(note);
      this.message(intent.title?"标题已同步到电脑。":"已恢复自动标题。");
    }catch(error){
      const code=error instanceof PadTransportError?error.code:"";
      if(code==="offline"||code==="ack_timeout"){this.message("标题尚未同步，重新连接后会自动重试。");return;}
      await database.metaDelete(key);
      if(code==="title_conflict"&&error instanceof PadTransportError){this.titleConflict(binding,intent,String(error.details.current_title??""),Number(error.details.current_title_revision??intent.expected));return;}
      this.message("改名失败："+(error instanceof Error?error.message:String(error)));
    }
  }
  private titleConflict(binding:PadBinding,intent:RenameIntent,current:string,revision:number):void {
    const box=element("#pad-title-choice");
    element("#pad-title-choice-text").textContent=`标题已在电脑上改为「${current}」。`;
    const theirs=element<HTMLButtonElement>("#pad-title-theirs"),mine=element<HTMLButtonElement>("#pad-title-mine");
    theirs.textContent=`保留「${current}」`;mine.textContent=`使用「${intent.title||"自动标题"}」`;
    theirs.onclick=()=>{box.hidden=true;this.message("已保留电脑上的标题。");};
    mine.onclick=()=>{box.hidden=true;if(this.binding?.key!==binding.key||!this.database)return;
      void this.database.metaPut("rename:"+binding.key,{...intent,request_id:inkId(),expected:revision}).then(()=>this.sendRename());};
    box.hidden=false;
  }
  private async applyNote(note:PadNote):Promise<void> {
    const binding=this.binding;if(!binding||note.document_id!==binding.lease.document_id)return;
    if(this.note&&this.note.title_revision>note.title_revision)return;
    this.note=note;
    if(!this.document)return;
    this.document.title=note.title;element("#pad-title").textContent=note.title;
    try{await this.database?.cache(this.draft());await this.refreshDrafts();}catch{/* The draft title refreshes on the next save. */}
  }
  private async flush():Promise<boolean> {
    if(this.flushing)return this.flushing;
    const task=this.flushSerial();this.flushing=task;try{return await task;}finally{if(this.flushing===task)this.flushing=undefined;}
  }
  private async flushSerial():Promise<boolean> {
    await this.enqueueTail;
    const binding=this.binding,document=this.document,transport=this.transport;
    if(!binding||!document||!transport?.isReady()||!this.database||this.buffered.size||this.fenced)return false;
    try{
      for(;;){const items=await this.database.pending(binding);if(!items.length)break;
        for(const item of items){
          const previous=document.operations[item.operation.seq-2]?.command_id??null;
          const receipt=await transport.submit(item,previous);
          try { await this.database.ack(item.request_id,binding,receipt.seq); }
          catch(error){
            // The server has already committed. Keep the same request for replay.
            if(this.binding?.key===binding.key)this.pauseForStorage(error);
            return false;
          }
          if(this.binding?.key===binding.key){
            this.confirmed=Math.max(this.confirmed,receipt.seq);
            this.pending=Math.max(0,this.pending-1);
            this.summary();
          }
        }
        await this.enqueueTail;if(this.buffered.size)throw new Error("本机队列尚未保存完成。");
      }
      if(this.binding?.key===binding.key){this.pending=(await this.database.pending(binding)).length;this.summary();}return true;
    }catch(error){
      if(this.fenced||transport!==this.transport)return false;
      if(error instanceof PadTransportError && ["invalid_ack","operation_limit"].includes(error.code)){
        this.board?.finish();
        this.fenceCode=error.code;
        this.fenced=true;
        this.state="conflict";
        transport.close();
        element("#pad-connection").textContent=t("ink.recovery.paused");
        this.mount(document,this.page);
        this.summary();
      }else if(error instanceof DOMException){
        this.pauseForStorage(error);
      }else{
        this.message("同步尚未完成，原操作会保留后重试。"+(error instanceof Error?error.message:String(error)));
      }
      return false;
    }
  }
  private static readonly PI_PENDING_KEY="mathscape:ink-pad-pi-pending";
  private readonly runningTurns = new Map<string, PendingPi>();

  private piKey(): string {
    return InkPad.PI_PENDING_KEY + ":" + this.binding?.key;
  }

  private piPending(): PendingPi | undefined {
    const key = this.piKey();
    const active = this.runningTurns.get(key);
    if (active) return active;
    try {
      const stored = localStorage.getItem(key);
      if (stored) return JSON.parse(stored);
      const legacy = localStorage.getItem(InkPad.PI_PENDING_KEY);
      if (legacy) return { id: legacy };
    } catch { /* Local storage can be unavailable. */ }
    return undefined;
  }

  private setPiPending(turn?: PendingPi): void {
    const key = this.piKey();
    if (turn) this.runningTurns.set(key, turn);
    else this.runningTurns.delete(key);
    try {
      if (turn) localStorage.setItem(key, JSON.stringify(turn));
      else localStorage.removeItem(key);
      localStorage.removeItem(InkPad.PI_PENDING_KEY);
    } catch { /* The in-memory entry still covers a socket reconnect. */ }
  }
  /** Slice 1b: the PC must have saved the strokes before it is asked to render them. */
  private async submitToPi(draft:PiSubmissionDraft):Promise<"busy"|void> {
    const binding = this.binding;
    const payload=piTurnPayload(draft,this.document?.document_id,inkId());
    if (!this.clipHeads && payload.clips.some(clip => clip.captured_head_seq !== undefined)) {
      throw new Error(t("ink.pi.updateHost"));
    }
    this.board?.finish();await this.enqueueTail;
    if(!await this.flush()||this.binding!==binding||this.confirmed<payload.captured_head_seq)throw new Error(t("ink.pi.submitNeedSync"));
    // A refused send must not hide the round this pad is still waiting on.
    const waiting=this.piPending();
    this.setPiPending({ id: payload.request_id, ids: draft.clips.map(clip => clip.clip_id), submittedAt: draft.submitted_at });
    let status:PiTurnStatus;
    try{status=await this.transport!.submitPiTurn(payload);}
    catch(error){
      // A refusal is final; a lost connection is resolved by the reconnect query.
      if(error instanceof PadTransportError&&(error.code==="offline"||error.code==="ack_timeout"))throw new Error(t("ink.pi.submitOffline"));
      if (binding === this.binding) this.setPiPending(waiting);
      throw error;
    }
    if (binding !== this.binding) return;
    return this.applyPiStatus(status)?"busy":undefined;
  }
  /** Returns true while the round is still running. Only server states move the badge. */
  private applyPiStatus(status:PiTurnStatus):boolean {
    const pending = this.piPending();
    if (!pending || status.request_id !== pending.id) return false;
    // A reconnect status can be the first proof that the desktop accepted
    // the submission. Never resubmit the model request to recover a lost ACK.
    if (pending.ids && status.state !== "unknown") {
      this.clipStore.markSent(pending.ids, pending.submittedAt, "turn-" + pending.id);
      this.setPiPending({ id: pending.id });
    }
    const message=piTurnStateMessage(status);
    this.piDock?.setFeedback(message);this.message(message);
    if(status.state==="running"){this.piDock?.setState("busy");return true;}
    this.setPiPending(undefined);
    this.piDock?.setState(status.state==="completed"?"ready":"idle");
    return false;
  }
  private async snapshot():Promise<void> {
    if(!this.document||!this.binding)return;const binding=this.binding;this.board?.finish();await this.enqueueTail;
    if(this.binding!==binding)return;
    if(!await this.flush()){this.message("请先完成同步，再保存包含当前书写内容的快照。");return;}
    if(this.binding!==binding)return;
    if(!this.snapshotRequest)this.snapshotRequest={id:inkId(),head:this.confirmed};
    const request=this.snapshotRequest;
    try{const result=await this.transport!.snapshot(request.id,request.head);if(this.binding===binding&&this.snapshotRequest===request){this.message(`电脑已保存快照，截止 head ${result.through_seq}。可以在 Mathscape 的历史快照中查看。`);this.snapshotRequest=undefined;}}
    catch(error){if(this.binding===binding)this.message("快照尚未确认，重试将沿用原请求。"+String(error));}
  }

  /** N3a: desktop push-switch. Drain the current note first; never discard strokes. */

  private static readonly PROBLEM_CARD_COLLAPSED_KEY="mathscape:ink-pad-problem-card-collapsed";
  private initProblemCard():void {
    const card=element<HTMLDetailsElement>("#pad-problem-card");
    try{if(localStorage.getItem(InkPad.PROBLEM_CARD_COLLAPSED_KEY)==="1")card.open=false;else card.open=true;}catch{card.open=true;}
    card.addEventListener("toggle",()=>{
      try{localStorage.setItem(InkPad.PROBLEM_CARD_COLLAPSED_KEY,card.open?"0":"1");}catch{/* optional */}
    });
    element<HTMLButtonElement>("#pad-problem-card-retry").onclick=()=>{
      // Reconnect with the same note credential; session_context refreshes only its primary card.
      element<HTMLButtonElement>("#pad-retry").click();
    };
  }
  private applyProblemCard(card:PadProblemCard|null,documentId:string):void {
    if(this.binding&&documentId&&documentId!==this.binding.lease.document_id)return;
    this.problemCard=card;
    if (!card) this.setFocusProblemPeek(false);
    this.renderProblemCard();
    this.syncFocusToolbar();
  }
  private toCanvasStickers():CanvasStudySticker[] {
    return this.studyCards.map((item)=>({
      linkId:item.link_id,
      assetId:item.asset_id,
      kind:item.kind,
      title:item.title,
      summary:item.summary,
      authorAttribution:item.author_attribution,
      markdownCopy:item.markdown_copy,
      readerNote:item.reader_note,
      pageId:item.page_id,
      card:item.canvas_card,
    }));
  }
  private applyStudyCards(cards:PadStudyCard[],documentId:string):void {
    if(this.binding&&documentId&&documentId!==this.binding.lease.document_id)return;
    this.studyCards=cards;
    this.stickerLayer?.setStickers(this.toCanvasStickers());
    this.stickerLayer?.syncViewport();
    this.syncFocusToolbar();
  }
  private initFocusMode():void {
    element<HTMLButtonElement>("#pad-focus-enter").onclick=()=>this.setFocusMode(true);
    element<HTMLButtonElement>("#pad-focus-exit").onclick=()=>this.setFocusMode(false);
    element<HTMLButtonElement>("#pad-focus-collapse").onclick=()=>{
      this.focusPillCollapsed=true;
      this.setFocusPopoverOpen(false);
      this.syncFocusToolbar();
    };
    element<HTMLButtonElement>("#pad-focus-expand").onclick=()=>{
      this.focusPillCollapsed=false;
      this.syncFocusToolbar();
    };
    element<HTMLButtonElement>("#pad-focus-more").onclick=()=>{
      this.setFocusPopoverOpen(!this.focusPopoverOpen);
    };
    element<HTMLButtonElement>("#pad-focus-pen").onclick=()=>this.setTool("pen");
    element<HTMLButtonElement>("#pad-focus-partial_erase").onclick=()=>this.setTool("partial_erase");
    element<HTMLButtonElement>("#pad-focus-select").onclick=()=>this.setTool("select");
    element<HTMLButtonElement>("#pad-focus-erase").onclick=()=>{this.setTool("erase");this.setFocusPopoverOpen(false);};
    element<HTMLButtonElement>("#pad-focus-undo").onclick=()=>element<HTMLButtonElement>("#pad-undo").click();
    element<HTMLButtonElement>("#pad-focus-redo").onclick=()=>element<HTMLButtonElement>("#pad-redo").click();
    const mainWidth=element<HTMLInputElement>("#pad-width");
    const focusWidth=element<HTMLInputElement>("#pad-focus-width");
    focusWidth.value=mainWidth.value;
    mainWidth.addEventListener("input",()=>{focusWidth.value=mainWidth.value;});
    focusWidth.addEventListener("input",()=>{mainWidth.value=focusWidth.value;});
    const mainFinger=element<HTMLInputElement>("#pad-finger");
    const focusFinger=element<HTMLInputElement>("#pad-focus-finger");
    focusFinger.checked=mainFinger.checked;
    mainFinger.addEventListener("change",()=>{focusFinger.checked=mainFinger.checked;});
    focusFinger.addEventListener("change",()=>{mainFinger.checked=focusFinger.checked;});
    element<HTMLSelectElement>("#pad-focus-page").onchange=()=>{
      const value=element<HTMLSelectElement>("#pad-focus-page").value;
      element<HTMLSelectElement>("#pad-page").value=value;
      this.board?.resetTransientInteraction();
      this.page=value;
      this.board?.setSelection([]);
      this.board?.fit();
      this.stickerLayer?.syncViewport();
      this.summary();
    };
    element<HTMLButtonElement>("#pad-focus-add-page").onclick=()=>{element<HTMLButtonElement>("#pad-add-page").click();this.setFocusPopoverOpen(false);};
    element<HTMLButtonElement>("#pad-focus-fit").onclick=()=>{this.board?.fit();this.setFocusPopoverOpen(false);};
    element<HTMLButtonElement>("#pad-focus-paper").onclick=()=>{this.setFocusPopoverOpen(false);this.openPaper();};
    element<HTMLButtonElement>("#pad-focus-stickers").onclick=()=>{
      this.stickersHidden=!this.stickersHidden;
      this.stickerLayer?.setHidden(this.stickersHidden);
      this.syncFocusToolbar();
    };
    element<HTMLButtonElement>("#pad-focus-problem").onclick=()=>{
      this.setFocusProblemPeek(!this.focusProblemPeek);
      this.setFocusPopoverOpen(false);
    };
    document.addEventListener("fullscreenchange",()=>{
      if(this.enteredNativeFullscreen&&!document.fullscreenElement){
        this.enteredNativeFullscreen=false;
        if(this.focusMode)this.setFocusMode(false);
      }
    });
    window.addEventListener("keydown",(event)=>{
      if(event.key==="Escape"&&this.focusMode&&!isTypingTarget(event.target)&&!document.querySelector('[role="dialog"]:not([hidden]), dialog[open]')){
        if(this.focusPopoverOpen){this.setFocusPopoverOpen(false);return;}
        if(this.focusProblemPeek){this.setFocusProblemPeek(false);return;}
        this.setFocusMode(false);
      }
    });
    this.syncFocusSwatches();
    this.syncFocusToolbar();
  }
  private setFocusMode(enabled:boolean,persist=true):void {
    if(enabled&&(!this.document||this.fenced))return;
    this.focusMode=enabled;
    if(!enabled){
      this.focusPillCollapsed=false;
      this.setFocusPopoverOpen(false);
      this.setFocusProblemPeek(false);
    }
    element(".lab-pad").classList.toggle("is-focus-mode",enabled);
    element("#pad-focus-dock").hidden=!enabled;
    if(persist){
      try{localStorage.setItem(InkPad.FOCUS_MODE_KEY,enabled?"1":"0");}catch{/* optional */}
    }
    if(enabled){
      const shell=document.documentElement;
      if(!document.fullscreenElement&&typeof shell.requestFullscreen==="function"){
        void shell.requestFullscreen().then(()=>{this.enteredNativeFullscreen=true;}).catch(()=>{this.enteredNativeFullscreen=false;});
      }
    }else if(this.enteredNativeFullscreen&&document.fullscreenElement&&typeof document.exitFullscreen==="function"){
      this.enteredNativeFullscreen=false;
      void document.exitFullscreen().catch(()=>{/* ignore */});
    }
    this.syncFocusSwatches();
    this.syncFocusToolbar();
    requestAnimationFrame(()=>{this.board?.fit();this.stickerLayer?.syncViewport();});
  }
  private setFocusPopoverOpen(open:boolean):void {
    this.focusPopoverOpen=open&&this.focusMode&&!this.focusPillCollapsed;
    element("#pad-focus-popover").hidden=!this.focusPopoverOpen;
    element<HTMLButtonElement>("#pad-focus-more").setAttribute("aria-expanded",String(this.focusPopoverOpen));
  }
  private setFocusProblemPeek(open:boolean):void {
    this.focusProblemPeek=open&&this.focusMode&&Boolean(this.problemCard);
    element(".lab-pad").classList.toggle("is-focus-problem-peek",this.focusProblemPeek);
    if(this.focusProblemPeek)element<HTMLDetailsElement>("#pad-problem-card").open=true;
    element<HTMLButtonElement>("#pad-focus-problem").classList.toggle("is-active",this.focusProblemPeek);
  }
  private syncFocusSwatches():void {
    const host=element("#pad-focus-swatches");
    const dark=!!this.document&&paperOf(this.document).dark;
    const current=this.palette?.value()??INK_DEFAULT_COLOR;
    const quick=presets(dark).slice(0,4);
    host.replaceChildren();
    for(const item of quick){
      const btn=document.createElement("button");
      btn.type="button";
      btn.className="pad-focus-swatch";
      btn.style.setProperty("--swatch",item.color);
      btn.dataset.color=item.color;
      btn.title=item.name;
      btn.setAttribute("aria-label",item.name);
      btn.setAttribute("aria-pressed",String(item.color===current));
      btn.disabled=!this.document||this.fenced;
      btn.onclick=()=>{this.palette?.set(item.color);this.syncFocusSwatches();};
      host.append(btn);
    }
  }
  private syncFocusToolbar():void {
    const dock=element("#pad-focus-dock");
    const dark=!!this.document&&paperOf(this.document).dark;
    dock.classList.toggle("is-dark-paper",dark);
    dock.hidden=!this.focusMode;
    element("#pad-focus-pill").hidden=this.focusPillCollapsed;
    element("#pad-focus-expand").hidden=!this.focusPillCollapsed;
    if(this.focusPillCollapsed)this.setFocusPopoverOpen(false);
    element("#pad-focus-dot").dataset.state=this.state;
    const disabled=!this.document||this.fenced;
    element<HTMLButtonElement>("#pad-focus-enter").disabled=disabled;
    for(const tool of ["pen","partial_erase","select","erase"] as const){
      const btn=element<HTMLButtonElement>("#pad-focus-"+tool);
      btn.classList.toggle("is-active",this.tool===tool);
      btn.disabled=disabled;
    }
    element<HTMLButtonElement>("#pad-focus-undo").disabled=element<HTMLButtonElement>("#pad-undo").disabled;
    element<HTMLButtonElement>("#pad-focus-redo").disabled=element<HTMLButtonElement>("#pad-redo").disabled;
    element<HTMLButtonElement>("#pad-focus-add-page").disabled=disabled;
    element<HTMLButtonElement>("#pad-focus-paper").disabled=disabled||!this.layoutEnabled;
    element<HTMLSelectElement>("#pad-focus-page").disabled=!this.document;
    const stickerBtn=element<HTMLButtonElement>("#pad-focus-stickers");
    const stickerCount=this.studyCards.length;
    stickerBtn.hidden=stickerCount===0;
    stickerBtn.textContent=this.stickersHidden
      ? t("studyAssets.sticker.showAll",{count:stickerCount})
      : t("studyAssets.sticker.hideAll");
    stickerBtn.classList.toggle("is-active",!this.stickersHidden&&stickerCount>0);
    const problemBtn=element<HTMLButtonElement>("#pad-focus-problem");
    problemBtn.hidden=!this.problemCard;
    problemBtn.classList.toggle("is-active",this.focusProblemPeek);
    element("#pad-focus-status").textContent=`${element("#pad-connection").textContent??""} · ${element("#pad-local-status").textContent??""}`;
  }
  private renderProblemCard():void {
    const host=element<HTMLDetailsElement>("#pad-problem-card");
    const card=this.problemCard;
    if(!card){host.hidden=true;element("#pad-problem-card-body").textContent="";element("#pad-problem-card-status").hidden=true;element("#pad-problem-card-truncated").hidden=true;element("#pad-problem-card-retry").hidden=true;return;}
    host.hidden=false;
    const role=padRoleLabel(card.role);
    element("#pad-problem-card-title").textContent=card.target_label||"题目卡片";
    element("#pad-problem-card-meta").textContent=`${role} · 主关联`;
    const status=element("#pad-problem-card-status");
    if(card.status==="ok"){status.hidden=true;status.textContent="";}
    else{
      status.hidden=false;
      status.textContent=card.status==="stale"?"原文已更新，以下为关联时的摘要。可在电脑中打开主关联重新定位。":card.status==="missing"?"原文暂时无法读取。可重试，或在电脑中打开主关联检查。":"这类关联暂时没有可显示的文字原文。可在电脑中打开主关联查看。";
      status.dataset.status=card.status;
    }
    const body=element("#pad-problem-card-body");
    body.hidden=!card.body.trim();
    body.classList.toggle("is-plain",card.body_format!=="markdown");
    if(card.body_format==="markdown")body.innerHTML=problemCardMarkdown(card.body);
    else body.textContent=card.body;
    element("#pad-problem-card-retry").hidden=card.status==="ok";
    element("#pad-problem-card-truncated").hidden=!card.body_truncated;
  }
  private async handleSwitchOffer(offer:PadSwitchOffer):Promise<void> {
    if(!this.database)return;
    if(!this.fenced&&this.transport?.isReady()&&offer.document_id===this.binding?.lease.document_id){this.message(`电脑推送的是当前手稿「${offer.title}」，无需切换。`);return;}
    const takeover=offer.requires_takeover
      ? "\n\n注意：目标手稿正被其他设备书写。接手后对方未同步的内容会被隔离，对方可以导出恢复草稿。"
      : "";
    const choice=window.confirm(`${offer.message}\n\n切换前会先把当前手稿保存到本机。未同步的内容会保留在「最近手稿」里。${takeover}\n\n要切换到「${offer.title}」吗？`);
    if(!choice){this.message("已取消切换。");return;}
    this.board?.finish();await this.enqueueTail;
    if(this.buffered.size){this.message("当前笔迹尚未保存到本机，请先导出恢复草稿或点“立即同步”，再接受切换。");return;}
    try{
      if(this.transport?.isReady())await this.flush();
    }catch{/* Keep going; local draft is durable. */}
    this.transport?.close();
    this.closeStandby();
    // Same teardown as the #pair= bootstrap: dispose the old canvas before clearing the document.
    this.clearSurface();
    try{
      this.message(`正在切换到「${offer.title}」…`);
      await this.acceptPairing(offer.pairing_token,"desktop_push");
      this.connect();
      await this.refreshDrafts();
      // Title/canvas come from session_context → restore → mount; wait until then before claiming success.
    }catch(error){
      this.message("切换未完成："+(error instanceof Error?error.message:String(error)));
      if(this.binding){
        const cached=await this.database.draft(this.binding.key);
        if(cached)await this.mountCached(cached);
        this.connect();
      }else{
        this.connectStandby();
      }
      return;
    }
    // restore() mounts asynchronously via the transport; surface the intent immediately,
    // then refreshDrafts again once ready so the new title is selected.
    this.message(`正在打开「${offer.title}」…`);
    const title=offer.title;
    const waitReady=async()=>{
      for(let i=0;i<50;i++){
        if(this.document&&this.state==="ready"&&(this.document.title===title||this.binding?.lease.document_id===offer.document_id))return true;
        await new Promise(resolve=>setTimeout(resolve,100));
      }
      return !!(this.document&&(this.document.title===title||this.binding?.lease.document_id===offer.document_id));
    };
    // A later save, cleanup or recovery message must win over this delayed notice.
    const opening=element("#pad-status").textContent;
    const ready=await waitReady();
    if(element("#pad-status").textContent===opening && this.binding?.lease.document_id===offer.document_id){
      if(ready)this.message(`已切换到「${title}」。`);
      else this.message(`已配对「${title}」，正在等待电脑会话…`);
    }
    await this.refreshDrafts();
  }

  private async refreshDrafts():Promise<void> {
    if(!this.database)return;
    const rev=++this.draftsRevision;
    const drafts=await this.database.drafts();
    const summaries:PadDraftSummary[]=await Promise.all(drafts.map(async draft=>{
      const reason=await this.database!.blockedReason(draft.key);
      return {
        key:draft.key,
        documentId:draft.binding.lease.document_id,
        title:draft.document.title,
        writerEpoch:draft.binding.lease.writer_epoch,
        updatedAt:draft.updated_at,
        pendingCount:(await this.database!.pending(draft.binding)).length,
        needsReauth:!!reason,
        historyConflict:hasHistoryConflict(reason),
      };
    }));
    const plan=reconcilePadDrafts(summaries,this.binding?.key);
    for(const key of plan.pruneKeys){
      await this.database.deleteDraftIfSynced(key);
    }
    if(rev!==this.draftsRevision)return;
    this.cleanableStaleKeys=plan.cleanableStaleKeys;
    const select=element<HTMLSelectElement>("#pad-drafts");select.replaceChildren();
    const grouped=plan.pendingOffline.length>0||plan.readonlyHistory.length>0;
    const appendGroup=(label:string,items:PadDraftSummary[])=>{
      if(!items.length)return;
      if(!grouped){
        for(const item of items)select.add(new Option(formatPadDraftLabel(item),item.key));
        return;
      }
      const group=document.createElement("optgroup");
      group.label=label;
      for(const item of items)group.append(new Option(formatPadDraftLabel(item),item.key));
      select.append(group);
    };
    appendGroup("可续写手稿",plan.active);
    appendGroup("有未同步笔迹（请导出恢复）",plan.pendingOffline);
    appendGroup("仅本机历史（需电脑重新推送）",plan.readonlyHistory);
    if(this.binding)select.value=this.binding.key;
    else if(select.options.length) {
      const placeholder = new Option(t("ink.recovery.chooseDraft"), "", true, true);
      placeholder.disabled = true;
      select.prepend(placeholder);
      select.value = "";
    }
    const cleanBtn=element<HTMLButtonElement>("#pad-clean-stale");
    cleanBtn.hidden=this.cleanableStaleKeys.length===0;
    cleanBtn.textContent=`清理旧缓存 (${this.cleanableStaleKeys.length})`;
  }
  private async cleanStaleDrafts():Promise<void> {
    if(!this.database||!this.cleanableStaleKeys.length)return;
    const keys=[...this.cleanableStaleKeys];
    let removed=0;
    for(const key of keys){
      if(await this.database.deleteDraftIfSynced(key))removed++;
    }
    await this.refreshDrafts();
    this.message(removed>0?`已清理 ${removed} 份已同步的旧缓存；所有未同步笔迹均完整保留。`:"没有可安全清理的旧缓存。");
  }
  private async openDraft(key:string):Promise<void> {
    if(!this.database||!key||(key===this.binding?.key&&this.document))return;
    const revision=++this.navigationRevision;
    this.board?.finish();
    await this.enqueueTail;
    if(revision!==this.navigationRevision)return;
    if(this.buffered.size){element<HTMLSelectElement>("#pad-drafts").value=this.binding?.key??"";this.message("当前笔迹尚未保存到本机，请先导出恢复草稿或重试保存，再切换记录。");return;}
    const draft=await this.database.draft(key);
    if(!draft||revision!==this.navigationRevision)return;
    try { await this.database.activate(draft.binding); }
    catch{
      element<HTMLSelectElement>("#pad-drafts").value=this.binding?.key??"";
      this.message(t("ink.recovery.checkStorage"));
      return;
    }
    if(revision!==this.navigationRevision)return;
    this.transport?.close();
    this.closeStandby();
    this.clearSurface();
    this.binding=draft.binding;
    this.persisted=true;
    await this.mountCached(draft);
    if(revision===this.navigationRevision)this.connect();
  }
  private pages():void {
    const select=element<HTMLSelectElement>("#pad-page");
    const focusSelect=element<HTMLSelectElement>("#pad-focus-page");
    select.replaceChildren();
    focusSelect.replaceChildren();
    this.document?.pages.forEach((page,index)=>{
      const label=t("studyAssets.dialog.inkPageOption",{index:index+1});
      select.add(new Option(label,page.id));
      focusSelect.add(new Option(label,page.id));
    });
    select.value=this.page;
    focusSelect.value=this.page;
  }
  private controls():void {
    element<HTMLButtonElement>("#pad-sync").disabled=!this.document||(this.fenced&&!this.storageBlocked());
    element<HTMLButtonElement>("#pad-retry").disabled=!this.binding||!!this.startupIssue;
    const disabled=!this.document||this.fenced;element<HTMLButtonElement>("#pad-rename").disabled=disabled;if(disabled)element("#pad-rename-form").hidden=true;for(const name of ["pen","erase","partial_erase","undo","redo","add-page"])element<HTMLButtonElement>("#pad-"+name).disabled=disabled;for(const name of ["export","png"])element<HTMLButtonElement>("#pad-"+name).disabled=!this.document;element<HTMLButtonElement>("#pad-snapshot").disabled=!this.transport?.isReady()||this.fenced;
    this.syncFocusSwatches();
    this.syncFocusToolbar();
  }
  private summary():void {
    this.showRecovery();
    if(!this.document){this.syncFocusToolbar();return;}
    if(this.projection?.document!==this.document||this.projection.count!==this.document.operations.length)this.projection={document:this.document,count:this.document.operations.length,value:this.board?.projection() ?? projectInk(this.document)};
    this.clipboard.refresh();
    this.palette?.setPaper(paperOf(this.document), this.fenced || !this.layoutEnabled);
    const projection=this.projection.value;element<HTMLButtonElement>("#pad-undo").disabled=this.fenced||!projection.undo.length;element<HTMLButtonElement>("#pad-redo").disabled=this.fenced||!projection.redo.length;
    this.lassoMenu?.update();
    element("#pad-local-status").textContent=this.persisted?`本机已保存 · 待同步 ${this.pending} 个操作`:`本机尚有 ${this.buffered.size} 个操作未保存`;
    element("#pad-desktop-status").textContent=`电脑已保存至 head ${this.confirmed}`;
    element("#pad-diagnostics").textContent=`安全上下文：${window.isSecureContext} · IndexedDB 恢复队列：${!!this.database}\n${projection.visible.length} 笔 · ${projection.pointCount+this.metrics.activePoints} 点 · 本机 head ${this.document.operations.length}\n输入：${this.metrics.lastPointer} · 合并采样 ${this.metrics.coalescedSamples} · 前景绘制 ${this.metrics.frameMs.toFixed(2)} ms\n连接：${this.state} · 待命推送：${this.standbyReady?"已在线":"未连接"} · 写入 epoch ${this.binding?.lease.writer_epoch??"—"}`;
    this.syncFocusSwatches();
    this.syncFocusToolbar();
  }
  private message(text:string):void {element("#pad-status").textContent=text;}
}
void new InkPad().start();
