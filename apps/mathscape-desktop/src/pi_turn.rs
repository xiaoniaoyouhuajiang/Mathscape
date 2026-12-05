//! Slice 1b: one handwritten "send to 小π" submission, shared by the tablet
//! (WSS `submit_pi_turn`) and the desktop ink view (`submit_pi_ink_turn`).
//!
//! The client names a note, the saved head it captured at and stroke ids; it
//! never sends pixels, boxes or paths. The crop is rendered here from the
//! operation history at that head, frozen under
//! `<session>/pi_turns/<request_id>/` for the conversation's lifetime, and
//! sent to the model as an image of the user turn.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mathscape_agent::ContextNote;
use mathscape_domain::{InkLabStroke, InkSnapshotManifest};
use mathscape_ink_raster::{
    InkStrokeInput, RENDERER_ID, Rect, StrokeOptions, ink_bounds, outline_stroke, outline_touches,
    parse_hex_color, render_png_within,
};
use mathscape_sandbox::SandboxHome;
use mathscape_store_sqlite::SqliteArtifactStore;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::sandbox_dialogue::{DialogueUpdate, SandboxDialogueState, Sink};

pub(crate) const PI_POSTURES: [&str; 4] = [
    "feynman_align",
    "audit_gaps",
    "stuck_diagnose",
    "compare_routes",
];
pub(crate) const PI_CONTEXT_KEY: &str = "mathscape.ink_alignment";
const PI_TURNS_DIR: &str = "pi_turns";
const MANIFEST_FILE: &str = "manifest.json";
const RECEIPT_FILE: &str = "receipt.json";
const MAX_CLIPS: usize = 12;
const MAX_STROKES_PER_CLIP: usize = 5_000;
const MAX_NOTE_CHARS: usize = 2_000;
const MAX_ID_CHARS: usize = 200;
const CLIP_MARGIN: f64 = 24.0;
const FADED_OPACITY: f32 = 0.25;
const CLIP_MAX_EDGE_PX: u32 = 1024;
const CLIP_MAX_BYTES: usize = 524_288;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PiClipRef {
    pub page_id: String,
    pub stroke_ids: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PiTurnRequest {
    pub request_id: String,
    pub document_id: String,
    /// Saved head (operation count) the strokes were selected at.
    pub captured_head_seq: u64,
    pub posture: String,
    /// `continue` (active thread) or `new` (new thread in the same sandbox).
    pub thread_mode: String,
    pub clips: Vec<PiClipRef>,
    #[serde(default)]
    pub note: String,
    /// `pad` or `desktop`.
    pub source_device: String,
}

/// `state`: `running`, `completed`, `failed`, `cancelled`, `interrupted`.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PiTurnReceipt {
    pub request_id: String,
    pub document_id: String,
    pub state: String,
    /// Grows with every state change of this submission.
    pub seq: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub fingerprint: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PiTurnError {
    pub code: String,
    pub message: String,
}

impl PiTurnError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
    pub(crate) fn no_target() -> Self {
        Self::new(
            "pi_no_target",
            "电脑还在母工作区，没有可接收的对话。请先在电脑上进入目标沙箱，草稿已保留。",
        )
    }
    /// `send_turn` reports plain strings; `pi_<code>: message` carries a code.
    fn from_text(text: String) -> Self {
        match text.split_once(": ") {
            Some((code, message)) if code.starts_with("pi_") => Self::new(code, message),
            _ => Self::new("pi_rejected", text),
        }
    }
    fn text(&self) -> String {
        format!("{}: {}", self.code, self.message)
    }
}

/// Where a submission goes: the sandbox session the window is in.
#[derive(Clone)]
pub(crate) struct PiTarget {
    pub home: Arc<Mutex<SandboxHome>>,
    pub dialogue: SandboxDialogueState,
    pub sandbox_session_id: String,
    pub sink: Sink,
}

pub(crate) type PiNotify = Arc<dyn Fn(&PiTurnReceipt) + Send + Sync>;

/// What `send_turn` needs from a frozen submission.
pub(crate) struct FrozenPiTurn {
    pub images: Vec<PathBuf>,
    pub note: ContextNote,
    pub user_text: String,
    pub new_thread: bool,
}

fn valid_id(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
}

fn validate(request: &PiTurnRequest) -> Result<(), PiTurnError> {
    let bad = |message: &str| Err(PiTurnError::new("pi_invalid", message));
    if !valid_id(&request.request_id, 80) || request.request_id.contains(['.', ':']) {
        return bad("request_id 无效");
    }
    if request.document_id.is_empty() || request.document_id.len() > MAX_ID_CHARS {
        return bad("document_id 无效");
    }
    if !PI_POSTURES.contains(&request.posture.as_str()) {
        return bad("未知的对齐姿态");
    }
    if !matches!(request.thread_mode.as_str(), "continue" | "new") {
        return bad("thread_mode 只能是 continue 或 new");
    }
    if !matches!(request.source_device.as_str(), "pad" | "desktop") {
        return bad("source_device 只能是 pad 或 desktop");
    }
    if request.clips.is_empty() || request.clips.len() > MAX_CLIPS {
        return bad("每次提交需要 1 到 12 段手稿片段");
    }
    if request.note.chars().count() > MAX_NOTE_CHARS {
        return bad("补充说明过长");
    }
    for clip in &request.clips {
        if clip.page_id.is_empty()
            || clip.page_id.len() > MAX_ID_CHARS
            || clip.stroke_ids.is_empty()
            || clip.stroke_ids.len() > MAX_STROKES_PER_CLIP
            || clip
                .stroke_ids
                .iter()
                .any(|id| id.is_empty() || id.len() > MAX_ID_CHARS)
        {
            return bad("手稿片段无效");
        }
    }
    Ok(())
}

pub(crate) fn fingerprint(request: &PiTurnRequest) -> String {
    let bytes = serde_json::to_vec(request).unwrap_or_default();
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn turn_dir(session_dir: &Path, request_id: &str) -> PathBuf {
    session_dir.join(PI_TURNS_DIR).join(request_id)
}

fn read_receipt(session_dir: &Path, request_id: &str) -> Option<PiTurnReceipt> {
    let bytes = std::fs::read(turn_dir(session_dir, request_id).join(RECEIPT_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_receipt(session_dir: &Path, receipt: &PiTurnReceipt) {
    let dir = turn_dir(session_dir, &receipt.request_id);
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let tmp = dir.join(format!("{RECEIPT_FILE}.tmp"));
    if let Ok(bytes) = serde_json::to_vec_pretty(receipt)
        && std::fs::write(&tmp, bytes).is_ok()
    {
        let _ = std::fs::rename(&tmp, dir.join(RECEIPT_FILE));
    }
}

fn stroke_input(stroke: &InkLabStroke, opacity: f32) -> Option<InkStrokeInput> {
    Some(InkStrokeInput {
        points: stroke
            .points
            .iter()
            .map(|point| [point.x, point.y, point.pressure.unwrap_or(0.5)])
            .collect(),
        options: StrokeOptions {
            size: stroke.brush.width,
            thinning: stroke.brush.thinning,
            smoothing: stroke.brush.smoothing,
            streamline: stroke.brush.streamline,
        },
        color: parse_hex_color(&stroke.brush.color)?,
        opacity,
    })
}

fn posture_label(posture: &str) -> &'static str {
    match posture {
        "audit_gaps" => "帮审漏洞",
        "stuck_diagnose" => "卡壳点拨",
        "compare_routes" => "路线对比",
        _ => "演绎对齐",
    }
}

/// Validates the request against the saved history of `workspace`, renders
/// each clip at `captured_head_seq` and freezes PNGs plus a manifest under
/// the session directory. Nothing is written when validation fails.
pub(crate) fn freeze(
    workspace: &Path,
    session_dir: &Path,
    request: &PiTurnRequest,
) -> Result<FrozenPiTurn, String> {
    freeze_inner(workspace, session_dir, request).map_err(|error| error.text())
}

fn freeze_inner(
    workspace: &Path,
    session_dir: &Path,
    request: &PiTurnRequest,
) -> Result<FrozenPiTurn, PiTurnError> {
    validate(request)?;
    let conflict = |message: &str| PiTurnError::new("pi_clip_conflict", message);
    let store = SqliteArtifactStore::open(&workspace.join("mathscape.sqlite3"))
        .map_err(|error| PiTurnError::new("pi_unavailable", error.to_string()))?;
    let stored = store
        .open_ink_document(&request.document_id)
        .map_err(|error| PiTurnError::new("pi_unavailable", error.to_string()))?
        .ok_or_else(|| conflict("这份手稿不在当前对话的工作区里，请在电脑上打开它后重新圈选。"))?;
    if request.captured_head_seq > stored.head_seq {
        return Err(PiTurnError::new(
            "pi_head_not_saved",
            "电脑还没有保存到圈选时的笔迹，请等同步完成后重试。",
        ));
    }
    let manifest = InkSnapshotManifest::from_document(&stored.document, request.captured_head_seq)
        .map_err(|_| conflict("圈选时的手稿版本无法还原，请重新圈选。"))?;
    let visible = manifest
        .document
        .project_visible_strokes()
        .map_err(|_| conflict("圈选时的手稿版本无法还原，请重新圈选。"))?;

    let mut rendered = Vec::new();
    for (index, clip) in request.clips.iter().enumerate() {
        manifest
            .validate_selection(&clip.page_id, &clip.stroke_ids)
            .map_err(|_| conflict("有片段的笔迹在圈选之后变了，请重新圈选。"))?;
        let chosen: BTreeSet<&str> = clip.stroke_ids.iter().map(String::as_str).collect();
        let mut selected = Vec::new();
        let mut context = Vec::new();
        for stroke in visible.iter().filter(|s| s.page_id == clip.page_id) {
            let picked = chosen.contains(stroke.id.as_str());
            let input = stroke_input(stroke, if picked { 1.0 } else { FADED_OPACITY })
                .ok_or_else(|| conflict("手稿笔迹颜色无效，请重新圈选。"))?;
            let outline = outline_stroke(&input);
            if picked {
                selected.push(outline);
            } else {
                context.push(outline);
            }
        }
        let crop = ink_bounds(&selected)
            .map(|bounds| bounds.inflate(CLIP_MARGIN))
            .ok_or_else(|| conflict("片段里没有可见笔迹，请重新圈选。"))?;
        // Faded neighbours first, so the selection is drawn on top.
        let mut outlines: Vec<_> = context
            .into_iter()
            .filter(|outline| outline_touches(outline, &crop))
            .collect();
        outlines.extend(selected);
        let image = render_png_within(&outlines, &crop, CLIP_MAX_EDGE_PX, CLIP_MAX_BYTES)
            .map_err(|error| PiTurnError::new("pi_render_failed", error.to_string()))?
            .image
            .ok_or_else(|| PiTurnError::new("pi_render_failed", "片段太大，请圈选更小的范围。"))?;
        rendered.push((index, clip, crop, image));
    }

    let dir = turn_dir(session_dir, &request.request_id);
    let io = |error: std::io::Error| PiTurnError::new("pi_unavailable", error.to_string());
    std::fs::create_dir_all(&dir).map_err(io)?;
    let mut images = Vec::new();
    let mut clips = Vec::new();
    for (index, clip, crop, image) in &rendered {
        let file = format!("clip-{}.png", index + 1);
        std::fs::write(dir.join(&file), &image.png).map_err(io)?;
        images.push(dir.join(&file));
        clips.push(json!({
            "index": index + 1,
            "file": file,
            "page_id": clip.page_id,
            "stroke_ids": clip.stroke_ids,
            "crop": rect_json(crop),
            "width": image.width,
            "height": image.height,
            "sha256": Sha256::digest(&image.png).iter().map(|b| format!("{b:02x}")).collect::<String>(),
        }));
    }
    let frozen = json!({
        "version": "mathscape-pi-turn/1",
        "request": request,
        "fingerprint": fingerprint(request),
        "renderer": RENDERER_ID,
        "frozen_at": mathscape_sandbox::now_rfc3339(),
        "clips": clips,
    });
    std::fs::write(
        dir.join(MANIFEST_FILE),
        serde_json::to_vec_pretty(&frozen).unwrap_or_default(),
    )
    .map_err(io)?;

    let label = posture_label(&request.posture);
    let note_text = request.note.trim();
    let user_text = if note_text.is_empty() {
        format!("〔{label}〕手稿片段 ×{}", request.clips.len())
    } else {
        format!(
            "〔{label}〕{note_text}\n（手稿片段 ×{}）",
            request.clips.len()
        )
    };
    Ok(FrozenPiTurn {
        images,
        note: context_note(request),
        user_text,
        new_thread: request.thread_mode == "new",
    })
}

fn rect_json(rect: &Rect) -> Value {
    json!({"x": rect.x, "y": rect.y, "width": rect.width, "height": rect.height})
}

/// Compact JSON for `<mathscape_turn_context>`. Every value is an enum, an
/// id or a number; `<` is escaped so no id can close the context tag.
pub(crate) fn context_note(request: &PiTurnRequest) -> ContextNote {
    let clips: Vec<Value> = request
        .clips
        .iter()
        .enumerate()
        .map(|(index, clip)| {
            json!({
                "image": index + 1,
                "page_id": clip.page_id,
                "stroke_count": clip.stroke_ids.len(),
            })
        })
        .collect();
    let payload = json!({
        "posture": request.posture,
        "thread_mode": request.thread_mode,
        "source_device": request.source_device,
        "document_id": request.document_id,
        "captured_head_seq": request.captured_head_seq,
        "clips": clips,
        "images": "attached to this user turn in clip order; selected strokes are opaque, neighbouring strokes are faded",
        "posture_guide": "skills/mathscape-worknet/references/ink-alignment-postures.md",
    });
    ContextNote {
        key: PI_CONTEXT_KEY.into(),
        text: payload
            .to_string()
            .replace('<', "\\u003c")
            .replace('>', "\\u003e"),
    }
}

fn terminal(state: &str) -> bool {
    state != "running"
}

/// Current receipt of `request_id`, or `None` when it was never accepted.
/// A `running` receipt whose round is gone (app restart) reads `interrupted`
/// and is never re-run.
pub(crate) fn status(target: &PiTarget, request_id: &str) -> Option<PiTurnReceipt> {
    if !valid_id(request_id, 80) || request_id.contains(['.', ':']) {
        return None;
    }
    let session_dir = target
        .home
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .session_dir(&target.sandbox_session_id);
    let mut receipt = read_receipt(&session_dir, request_id)?;
    if receipt.state == "running"
        && !target
            .dialogue
            .round_is_active(&target.sandbox_session_id, receipt.round_id.as_deref())
    {
        receipt.state = "interrupted".into();
        receipt.seq += 1;
        receipt.message = Some("电脑端这一轮被中断了，没有自动重跑。".into());
        write_receipt(&session_dir, &receipt);
    }
    Some(receipt)
}

/// The one submission path for tablet and desktop. A repeated `request_id`
/// with the same payload returns its receipt; with another payload it is a
/// conflict. A busy session refuses; nothing is queued.
pub(crate) async fn submit(
    target: PiTarget,
    request: PiTurnRequest,
    notify: PiNotify,
) -> Result<PiTurnReceipt, PiTurnError> {
    validate(&request)?;
    let print = fingerprint(&request);
    if let Some(existing) = status(&target, &request.request_id) {
        return if existing.fingerprint == print {
            Ok(existing)
        } else {
            Err(PiTurnError::new(
                "pi_request_conflict",
                "同一提交编号包含不同内容，已忽略。",
            ))
        };
    }
    let session_dir = target
        .home
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .session_dir(&target.sandbox_session_id);
    let shared = Arc::new(Mutex::new(PiTurnReceipt {
        request_id: request.request_id.clone(),
        document_id: request.document_id.clone(),
        state: "running".into(),
        seq: 1,
        thread_id: None,
        round_id: None,
        message: None,
        fingerprint: print,
    }));
    // Follows the round to its end: the last transcript line of the round
    // carries the outcome, `RoundFinished` closes it.
    let sink: Sink = {
        let (inner, shared, notify, session_dir) = (
            target.sink.clone(),
            shared.clone(),
            notify.clone(),
            session_dir.clone(),
        );
        let outcome = Mutex::new(None::<String>);
        Arc::new(move |update: DialogueUpdate| {
            match &update {
                DialogueUpdate::Transcript { entry, .. } => {
                    let ours = shared.lock().unwrap().round_id.clone();
                    if entry.round_id.is_some() && entry.round_id == ours && entry.outcome.is_some()
                    {
                        *outcome.lock().unwrap() = entry.outcome.clone();
                    }
                }
                DialogueUpdate::RoundFinished { round_id, .. } => {
                    let mut receipt = shared.lock().unwrap();
                    if receipt.round_id.as_deref() == Some(round_id) && !terminal(&receipt.state) {
                        receipt.state = match outcome.lock().unwrap().as_deref() {
                            Some("completed") | None => "completed",
                            Some("cancelled") => "cancelled",
                            Some(_) => "failed",
                        }
                        .into();
                        receipt.seq += 1;
                        write_receipt(&session_dir, &receipt);
                        notify(&receipt);
                    }
                }
                _ => {}
            }
            inner(update);
        })
    };
    let started = target
        .dialogue
        .send_pi_ink_turn(
            target.home.clone(),
            target.sandbox_session_id.clone(),
            request.clone(),
            sink,
        )
        .await;
    match started {
        Ok(outcome) => {
            let mut receipt = shared.lock().unwrap();
            receipt.thread_id = Some(outcome.active_thread_id);
            receipt.round_id = Some(outcome.round_id);
            if !terminal(&receipt.state) {
                write_receipt(&session_dir, &receipt);
            }
            Ok(receipt.clone())
        }
        Err(text) => {
            let error = PiTurnError::from_text(text);
            // Frozen but not started: record it so the same id is not re-run.
            if turn_dir(&session_dir, &request.request_id)
                .join(MANIFEST_FILE)
                .is_file()
            {
                let mut receipt = shared.lock().unwrap();
                receipt.state = "failed".into();
                receipt.message = Some(error.message.clone());
                write_receipt(&session_dir, &receipt);
                return Ok(receipt.clone());
            }
            Err(error)
        }
    }
}
