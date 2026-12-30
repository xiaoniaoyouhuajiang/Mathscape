import { inkId, type InkDocument, type InkStroke } from "./model";
import type { InkOperationAck, InkOutboxItem } from "./outbox";
import type { PadBinding, PadLease } from "./pad-store";
import type { ClipSyncRequest, ClipTraySnapshot, PiTurnPayload, PiTurnStatus } from "./clips";

export const INK_LAN_PROTOCOL="mathscape-ink-lan-2";
export class PadTransportError extends Error { constructor(readonly code:string,message:string,readonly details:Record<string,unknown>={}){super(message);} }
/** N1 note metadata; older desktops omit it and the document title is used. */
export interface PadNote { document_id:string;title:string;title_mode:"auto"|"manual";title_revision:number;lifecycle:"active"|"trashed";lifecycle_revision:number }
export const TRASHED_REASON="document_trashed";
export interface PadStudyCard {
  link_id:string;
  asset_id:string;
  kind:"dialogue_excerpt"|"sketch"|"math_scene";
  title:string;
  summary:string;
  author_attribution:string;
  epistemic_role:string;
  markdown_copy?:string|null;
  reader_note:string;
  page_id:string;
  canvas_card:{ x:number; y:number; width:number; height?:number|null; collapsed:boolean };
}
export interface PadContext { type:"session_context";protocol_version:string;lease:PadLease;note?:PadNote;document:InkDocument;head_seq:number;limits:{operation_bytes:number;document_bytes:number;queue_bytes:number};problem_card?:PadProblemCard|null;study_cards?:PadStudyCard[];standby_token?:string;capabilities?:{pi_turn?:boolean;clip_heads?:boolean;clip_tray?:boolean;paper_clipboard?:boolean;layout?:boolean};pi_target_available?:boolean }
/** N3a: desktop push-switch offer. */
export interface PadSwitchOffer { type:"switch_offer";offer_id:string;document_id:string;title:string;pairing_token:string;expires_at:number;requires_takeover:boolean;message:string }
/** N3b: primary-link excerpt. Markdown is rendered locally with the shared math renderer. */
export type PadProblemCardStatus = "ok"|"stale"|"missing"|"unsupported"
export interface PadProblemCard {
  link_id:string;role:string;target_kind:string;target_id:string;target_label:string;
  body:string;body_truncated:boolean;status:PadProblemCardStatus;content_hash?:string|null
  body_format?:"markdown"|"text"
}
export interface PadProblemCardMessage { type:"problem_card";document_id:string;card:PadProblemCard }
export interface PadProblemCardClear { type:"problem_card_clear";document_id:string }
interface Pending {resolve:(value:Record<string,unknown>)=>void;reject:(error:Error)=>void;timer:ReturnType<typeof setTimeout>}
function tabClientId():string {
  // Survives refresh in this tab, so a half-open old socket can be replaced.
  // The device credential still scopes authorization; another tab has its own ID.
  try{const key="mathscape-inkpad-tab";const existing=sessionStorage.getItem(key);if(existing)return existing;const id=inkId();sessionStorage.setItem(key,id);return id;}catch{return inkId();}
}

// H1: a socket counts as alive only while the desktop keeps answering. Waking the
// page probes at once; the heartbeat probes with a longer grace for busy uploads.
const PROBE_MS=3000,HEARTBEAT_MS=20000,HEARTBEAT_GRACE_MS=10000;
// A visible page retries often enough to notice a restarted desktop within 5 s.
function retryDelay(attempt:number):number {return Math.min(document.visibilityState==="visible"?4000:15000,1000*2**Math.min(attempt,4));}
/** Any frame after the first unanswered ping proves the socket alive; a shorter probe tightens a running one. */
class Liveness {
  heard=0;
  private timer:ReturnType<typeof setTimeout>|undefined;
  private sent=0;
  private due=0;
  constructor(private readonly dead:(socket:WebSocket)=>void) {}
  probe(socket:WebSocket,ping:boolean,timeoutMs:number):void {
    const now=Date.now();
    if(this.timer){if(now+timeoutMs>=this.due)return;clearTimeout(this.timer);}
    else{this.sent=now;if(ping)socket.send(JSON.stringify({type:"ping"}));}
    this.due=now+timeoutMs;
    this.timer=setTimeout(()=>{this.timer=undefined;if(this.heard<this.sent)this.dead(socket);},timeoutMs);
  }
  stop():void {if(this.timer){clearTimeout(this.timer);this.timer=undefined;}}
}

export class InkPadTransport {
  private socket:WebSocket|undefined;
  private ready=false;
  private closed=false;
  private retry:ReturnType<typeof setTimeout>|undefined;
  private pending=new Map<string,Pending>();
  private attempts=0;
  private readonly clientId=tabClientId();
  private heartbeat:ReturnType<typeof setInterval>|undefined;
  // Late frames from a dropped socket are ignored because it is no longer current.
  private readonly liveness=new Liveness(socket=>{if(this.socket===socket){this.lost(socket);socket.close();this.attempts=0;this.connect();}});
  private lastPreview=0;
  constructor(
    private readonly binding:()=>PadBinding|undefined,
    private readonly context:(context:PadContext)=>Promise<void>,
    private readonly status:(state:"connecting"|"ready"|"offline"|"conflict",message:string,code?:string)=>void,
    private readonly onReady:()=>void,
    private readonly onNote:(note:PadNote)=>void=()=>{},
    private readonly onSwitchOffer:(offer:PadSwitchOffer)=>void=()=>{},
    private readonly onProblemCard:(card:PadProblemCard|null,documentId:string)=>void=()=>{},
    /** Slice 1b: later states of a submission (and answers to `queryPiTurn`). */
    private readonly onPiStatus:(status:PiTurnStatus)=>void=()=>{},
    /** Batch 4B: live push of pinned canvas reference stickers for the leased note. */
    private readonly onStudyCards:(cards:PadStudyCard[],documentId:string)=>void=()=>{},
  ) {}
  isReady():boolean{return this.ready;}
  connect():void {
    if(this.closed||!this.binding()||this.socket?.readyState===WebSocket.OPEN||this.socket?.readyState===WebSocket.CONNECTING)return;
    if(this.retry){clearTimeout(this.retry);this.retry=undefined;}
    const url=new URL("/api/ws?paper_clipboard=1&layout=1",location.href);url.protocol="wss:";
    this.status("connecting","正在连接电脑…");
    const socket=new WebSocket(url);this.socket=socket;
    socket.onopen=()=>socket.send(JSON.stringify({type:"hello",protocol_version:INK_LAN_PROTOCOL,credential:this.binding()!.credential,client_id:this.clientId}));
    socket.onmessage=event=>void this.receive(socket,event.data);
    socket.onerror=()=>{ /* close reports the failure and schedules one retry. */ };
    socket.onclose=()=>this.lost(socket);
  }
  private lost(socket:WebSocket):void {
    if(this.socket!==socket)return;
    this.socket=undefined;this.ready=false;if(this.heartbeat)clearInterval(this.heartbeat);this.liveness.stop();
    for(const task of this.pending.values()){clearTimeout(task.timer);task.reject(new PadTransportError("offline","电脑连接中断，操作仍保留在本机。"));}this.pending.clear();
    if(!this.closed){this.status("offline","电脑连接中断 · 本机可继续书写");this.retry=setTimeout(()=>this.connect(),retryDelay(this.attempts++));}
  }
  /** H1: reconnect now if offline; otherwise replace the socket unless the desktop answers within `timeoutMs`. */
  probe(timeoutMs=PROBE_MS):void {
    if(this.closed||!this.binding())return;
    const socket=this.socket;
    if(!socket){this.attempts=0;this.connect();return;}
    this.liveness.probe(socket,this.ready&&socket.readyState===WebSocket.OPEN,timeoutMs);
  }
  private async receive(socket:WebSocket,input:unknown):Promise<void> {
    if(this.closed||this.socket!==socket||typeof input!=="string")return;
    this.liveness.heard=Date.now();
    let message:Record<string,unknown>;
    try{message=JSON.parse(input);}catch{return;}
    if(message.type==="session_context") {
      try {
        const context=message as unknown as PadContext;
        if(context.protocol_version!==INK_LAN_PROTOCOL)throw new PadTransportError("protocol_mismatch","InkPad 版本已更新，请刷新页面后重新连接。");
        await this.context(context);
        if(this.socket!==socket||this.closed)return;
        this.ready=true;this.attempts=0;this.status("ready","电脑已连接 · 自动同步");this.onReady();
        if(this.heartbeat)clearInterval(this.heartbeat);
        this.heartbeat=setInterval(()=>this.probe(HEARTBEAT_GRACE_MS),HEARTBEAT_MS);
      }catch(error){
        if(this.socket!==socket||this.closed)return;
        const code=error instanceof PadTransportError?error.code:
          error instanceof DOMException&&error.name==="QuotaExceededError"?"quota":"local_storage_failed";
        this.fence(error instanceof Error?error.message:String(error),code);
      }
      return;
    }
    if(message.type==="operation_ack") {
      const receipt=message.receipt as InkOperationAck;
      const task=this.pending.get(receipt?.request_id);
      if(task){clearTimeout(task.timer);this.pending.delete(receipt.request_id);task.resolve(message);}return;
    }
    if(message.type==="note_metadata") {if(message.note&&typeof message.note==="object")this.onNote(message.note as PadNote);return;}
    if(message.type==="switch_offer") {this.onSwitchOffer(message as unknown as PadSwitchOffer);return;}
    if(message.type==="problem_card") {
      const payload=message as unknown as PadProblemCardMessage;
      if(payload.card&&typeof payload.card==="object")this.onProblemCard(payload.card,String(payload.document_id??""));
      return;
    }
    if(message.type==="problem_card_clear") {
      const payload=message as unknown as PadProblemCardClear;
      this.onProblemCard(null,String(payload.document_id??""));
      return;
    }
    if(message.type==="study_cards") {
      const cards=Array.isArray(message.cards)?(message.cards as PadStudyCard[]):[];
      this.onStudyCards(cards,String(message.document_id??""));
      return;
    }
    if(message.type==="study_card_receipt"||message.type==="study_card_rejected") {
      const id=message.request_id as string;
      const task=this.pending.get(id);
      if(!task)return;
      clearTimeout(task.timer);
      this.pending.delete(id);
      if(message.type==="study_card_receipt")task.resolve(message);
      else task.reject(new PadTransportError("study_card_rejected","study_card_rejected"));
      return;
    }
    if (message.type === "clip_receipt" || message.type === "clip_rejected") {
      const id = message.request_id as string;
      const task = this.pending.get(id);
      if (!task) return;
      clearTimeout(task.timer);
      this.pending.delete(id);
      if (message.type === "clip_receipt") task.resolve(message);
      else task.reject(new PadTransportError("clip_rejected", "clip_rejected"));
      return;
    }
    if(message.type==="snapshot_receipt"||message.type==="rename_receipt") {
      const id=message.request_id as string,task=this.pending.get(id);
      if(task){clearTimeout(task.timer);this.pending.delete(id);task.resolve(message);}return;
    }
    if(message.type==="pi_turn_status"||message.type==="pi_turn_rejected") {
      const id=message.request_id as string,task=this.pending.get(id);
      if(task){clearTimeout(task.timer);this.pending.delete(id);
        if(message.type==="pi_turn_rejected")task.reject(new PadTransportError(String(message.code),String(message.message??"电脑没有接收这次提交。"),message));
        else task.resolve(message);
      }else if(message.type==="pi_turn_status")this.onPiStatus(message as unknown as PiTurnStatus);
      return;
    }
    if(message.type==="operation_conflict") {
      const code=String(message.code),error=new PadTransportError(message.reason===TRASHED_REASON?TRASHED_REASON:code,String(message.message??"请求未完成。"),message);
      const id=message.request_id as string,task=this.pending.get(id);
      if(task){clearTimeout(task.timer);this.pending.delete(id);task.reject(error);}
      // Title codes are answers to a rename and never fence writing.
      if(message.reason===TRASHED_REASON){this.fence(error.message,TRASHED_REASON);return;}
      if(["writer_revoked","credential_expired","authentication_failed","device_busy","protocol_mismatch","idempotency_conflict","sequence_conflict","operation_limit"].includes(code))this.fence(error.message,code);
      return;
    }
    if(message.type==="session_closed") {
      if(message.code==="server_restart"||message.code==="reconnect_required")socket.close();
      else if(message.reason===TRASHED_REASON)this.fence(String(message.message??"这份手稿已在电脑上移到回收站。"),TRASHED_REASON);
      else this.fence("书写会话已关闭或写入权已转移；待同步内容保留在本机，可导出恢复草稿。","writer_revoked");
    }
  }
  private fence(message:string,code:string):void {this.closed=true;this.ready=false;this.status("conflict",message,code);this.socket?.close();if(this.retry)clearTimeout(this.retry);}
  private raw(message:unknown):void {if(this.ready&&this.socket?.readyState===WebSocket.OPEN&&this.socket.bufferedAmount<256*1024)this.socket.send(JSON.stringify(message));}
  preview(stroke:InkStroke|undefined):void {
    if(!stroke||performance.now()-this.lastPreview<33||!this.ready)return;
    this.lastPreview=performance.now();
    const step=Math.max(1,Math.ceil(stroke.points.length/2047));
    const points=stroke.points.filter((_,index)=>index%step===0);
    const last=stroke.points.at(-1);if(last&&points.at(-1)!==last)points.push(last);
    this.raw({type:"preview_stroke",stroke:{...stroke,points}});
  }
  report(pending_count:number,locally_durable:boolean,page_id:string):void {this.raw({type:"client_status",pending_count,locally_durable,secure_context:window.isSecureContext,page_id});}
  private request(id:string,message:unknown,timeoutMs=30000):Promise<Record<string,unknown>> {
    if(!this.ready||this.socket?.readyState!==WebSocket.OPEN)return Promise.reject(new PadTransportError("offline","电脑尚未连接，待同步内容已保留。"));
    const json=JSON.stringify(message);
    if(new TextEncoder().encode(json).byteLength>16*1024*1024)return Promise.reject(new PadTransportError("operation_limit","单次操作超过传输上限，请导出恢复草稿。"));
    return new Promise((resolve,reject)=>{
      const timer=setTimeout(()=>{this.pending.delete(id);reject(new PadTransportError("ack_timeout","尚未收到电脑的保存确认，将保留原请求后重试。"));this.socket?.close();},timeoutMs);
      this.pending.set(id,{resolve,reject,timer});this.socket!.send(json);
    });
  }
  async submit(item:InkOutboxItem,previous:string|null):Promise<InkOperationAck> {
    const message=await this.request(item.request_id,{type:"operation_submit",request:{protocol_version:INK_LAN_PROTOCOL,request_id:item.request_id,document_id:item.document_id,session_id:item.session_id,writer_epoch:item.writer_epoch,operation_id:item.operation.command_id,client_seq:item.operation.seq,previous_operation_id:previous,metadata:item.metadata,operation:item.operation}});
    const receipt=message.receipt as InkOperationAck;
    if(!receipt?.durable||receipt.request_id!==item.request_id||receipt.document_id!==item.document_id||receipt.command_id!==item.operation.command_id||receipt.seq!==item.operation.seq)throw new PadTransportError("invalid_ack","电脑确认与本次操作不匹配，恢复队列保持不变。");
    return receipt;
  }
  async rename(id:string,title:string,expected:number):Promise<PadNote> {
    const message=await this.request(id,{type:"rename_request",request_id:id,title,expected_title_revision:expected});
    return message.note as PadNote;
  }
  /** Resolves with the first server state; rejects with the server's code when refused. Starting the agent can take a while. */
  async syncClips(request: ClipSyncRequest): Promise<ClipTraySnapshot | null> {
    const reply = await this.request(request.request_id, { type: "clip_sync", ...request });
    return reply.tray as ClipTraySnapshot | null;
  }

  async submitPiTurn(payload:PiTurnPayload):Promise<PiTurnStatus> {return await this.request(payload.request_id,{type:"submit_pi_turn",...payload},120000) as unknown as PiTurnStatus;}
  /** The answer arrives on `onPiStatus`. */
  queryPiTurn(id:string):void {this.raw({type:"pi_turn_status",request_id:id});}
  async updateStudyCard(
    requestId:string,
    linkId:string,
    pageId:string,
    canvasCard:PadStudyCard["canvas_card"],
  ):Promise<PadStudyCard[]|null> {
    const reply=await this.request(requestId,{type:"update_study_card",request_id:requestId,link_id:linkId,page_id:pageId,canvas_card:canvasCard});
    return Array.isArray(reply.cards)?(reply.cards as PadStudyCard[]):null;
  }
  async snapshot(id:string,head:number):Promise<Record<string,unknown>> {return this.request(id,{type:"snapshot_request",request_id:id,expected_head:head});}
  close():void {this.closed=true;this.ready=false;if(this.retry)clearTimeout(this.retry);if(this.heartbeat)clearInterval(this.heartbeat);this.liveness.stop();for(const task of this.pending.values()){clearTimeout(task.timer);task.reject(new PadTransportError("offline","连接已关闭，原操作保留在本机。"));}this.pending.clear();this.socket?.close();}
}

export interface StandbyCredentials { standby_token?:string; credential?:string }

/** Read-only push-ready standby WebSocket for paired tablets without an active note lease. */
export class InkPadStandbyTransport {
  private socket:WebSocket|undefined;
  private ready=false;
  private closed=false;
  private connecting=false;
  private retry:ReturnType<typeof setTimeout>|undefined;
  private heartbeat:ReturnType<typeof setInterval>|undefined;
  private readonly liveness=new Liveness(socket=>{if(this.socket===socket){this.lost(socket);socket.close();this.attempts=0;this.connect();}});
  private attempts=0;
  private readonly clientId=tabClientId();
  constructor(
    private readonly auth:()=>Promise<StandbyCredentials|undefined>,
    private readonly onState:(state:"connecting"|"ready"|"offline"|"revoked",standbyToken?:string)=>void,
    private readonly onSwitchOffer:(offer:PadSwitchOffer)=>void,
  ) {}
  isReady():boolean{return this.ready;}
  connect():void {
    if(this.closed||this.connecting||this.socket?.readyState===WebSocket.OPEN||this.socket?.readyState===WebSocket.CONNECTING)return;
    if(this.retry){clearTimeout(this.retry);this.retry=undefined;}
    this.connecting=true;
    void this.openSocket();
  }
  private async openSocket():Promise<void> {
    try{
      const creds=await this.auth();
      if(this.closed||(!creds?.standby_token&&!creds?.credential)){this.connecting=false;return;}
      const url=new URL("/api/ws",location.href);url.protocol="wss:";
      this.onState("connecting");
      const socket=new WebSocket(url);this.socket=socket;this.connecting=false;
      socket.onopen=()=>socket.send(JSON.stringify({
        type:"hello_standby",
        protocol_version:INK_LAN_PROTOCOL,
        client_id:this.clientId,
        standby_token:creds.standby_token??null,
        credential:creds.credential??null,
      }));
      socket.onmessage=event=>this.receive(socket,event.data);
      socket.onerror=()=>{ /* close reports offline and schedules reconnect. */ };
      socket.onclose=()=>this.lost(socket);
    }catch{
      this.connecting=false;
    }
  }
  private lost(socket:WebSocket):void {
    if(this.socket!==socket)return;
    this.socket=undefined;this.ready=false;if(this.heartbeat){clearInterval(this.heartbeat);this.heartbeat=undefined;}
    this.liveness.stop();
    if(!this.closed){
      this.onState("offline");
      this.retry=setTimeout(()=>this.connect(),retryDelay(this.attempts++));
    }
  }
  /** H1: same liveness rule as the writer transport. */
  probe(timeoutMs=PROBE_MS):void {
    if(this.closed||this.connecting)return;
    const socket=this.socket;
    if(!socket){this.attempts=0;this.connect();return;}
    this.liveness.probe(socket,this.ready&&socket.readyState===WebSocket.OPEN,timeoutMs);
  }
  private receive(socket:WebSocket,input:unknown):void {
    if(this.closed||this.socket!==socket||typeof input!=="string")return;
    this.liveness.heard=Date.now();
    let message:Record<string,unknown>;
    try{message=JSON.parse(input);}catch{return;}
    if(message.type==="standby_ready"){
      if(message.protocol_version!==INK_LAN_PROTOCOL){this.stopRevoked();return;}
      this.ready=true;this.attempts=0;
      const token=typeof message.standby_token==="string"?message.standby_token:undefined;
      this.onState("ready",token);
      if(this.heartbeat)clearInterval(this.heartbeat);
      this.heartbeat=setInterval(()=>this.probe(HEARTBEAT_GRACE_MS),HEARTBEAT_MS);
      return;
    }
    if(message.type==="switch_offer"){this.onSwitchOffer(message as unknown as PadSwitchOffer);return;}
    if(message.type==="operation_conflict"){
      const code=String(message.code??"");
      if(["writer_revoked","authentication_failed","protocol_mismatch"].includes(code))this.stopRevoked();
      return;
    }
    if(message.type==="session_closed"){
      const code=String(message.code??"");
      if(code==="writer_revoked")this.stopRevoked();
      else if(code==="connection_replaced")this.close();
      else socket.close();
    }
  }
  private stopRevoked():void {
    this.closed=true;this.ready=false;
    if(this.retry){clearTimeout(this.retry);this.retry=undefined;}
    this.liveness.stop();
    if(this.heartbeat){clearInterval(this.heartbeat);this.heartbeat=undefined;}
    this.onState("revoked");
    this.socket?.close();
  }
  close():void {
    this.closed=true;this.ready=false;this.connecting=false;
    if(this.retry){clearTimeout(this.retry);this.retry=undefined;}
    this.liveness.stop();
    if(this.heartbeat){clearInterval(this.heartbeat);this.heartbeat=undefined;}
    this.socket?.close();this.socket=undefined;
  }
}
