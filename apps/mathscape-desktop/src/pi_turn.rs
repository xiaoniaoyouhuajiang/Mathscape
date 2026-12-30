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
    parse_hex_color, render_png_within_on_paper_with_underlays,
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
const MAX_CLIP_LABEL_CHARS: usize = 60;
const MAX_LINKED_TARGETS: usize = 6;
const MAX_TITLE_CHARS: usize = 120;
const CLIP_MARGIN: f64 = 24.0;
const FADED_OPACITY: f32 = 0.25;
const CLIP_MAX_EDGE_PX: u32 = 1024;
const CLIP_MAX_BYTES: usize = 524_288;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PiClipRef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captured_head_seq: Option<u64>,
    pub page_id: String,
    pub stroke_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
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
    /// When `true` and the active dialogue has a focused Inquiry, freeze an
    /// immutable InkSnapshot + `InquiryReceipt(form: Ink)` and attach Xiao-Pi's
    /// reply as `listener_feedback` (unifies tablet/desktop ink with receipts).
    #[serde(default)]
    pub save_as_receipt: bool,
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
            "电脑端小π对话尚未就绪，请稍后重试，草稿已保留。",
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
        let head = clip.captured_head_seq.unwrap_or(request.captured_head_seq);
        if head > request.captured_head_seq
            || (request.save_as_receipt && head != request.captured_head_seq)
        {
            return bad("片段版本无效，保存回执时请选择同一版本的片段");
        }
        if clip.page_id.is_empty()
            || clip.page_id.len() > MAX_ID_CHARS
            || clip.stroke_ids.is_empty()
            || clip.stroke_ids.len() > MAX_STROKES_PER_CLIP
            || clip
                .stroke_ids
                .iter()
                .any(|id| id.is_empty() || id.len() > MAX_ID_CHARS)
            || clip.label.as_deref().is_some_and(|label| {
                label.chars().count() > MAX_CLIP_LABEL_CHARS
                    || label.chars().any(|ch| ch.is_control())
            })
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

pub(crate) fn posture_label(posture: &str) -> &'static str {
    match posture {
        "audit_gaps" => "帮审漏洞",
        "stuck_diagnose" => "卡壳点拨",
        "compare_routes" => "路线对比",
        _ => "演绎对齐",
    }
}

pub(crate) fn posture_rule(posture: &str) -> &'static str {
    match posture {
        "audit_gaps" => {
            "像审稿人一样严格区分局部笔误与隐含边界债务，逐点指明步骤与缺漏条件，不代写全文证明。"
        }
        "stuck_diagnose" => {
            "纯数学推导卡壳时，先判断缺哪一步，只给最小提示。unblock 下问工程结构、代码或记号时可直接给带 shape 的简短代码，按需用 sage.probe / sketch.propose / scene.propose。只核对或想停就收住。有待检验的一步时沿原图只问一个问题，停在问句，别用收尾或工具卡透露答案。"
        }
        "compare_routes" => {
            "先按用户本意修正局部笔误，再对比各条路线（或对照标准路线）的前置条件、结构障碍与复杂度来源。"
        }
        _ => {
            "先用用户记号复述他讲对的骨架，再对照关联材料逐点指到图上偏差与缺漏前提，优先提问引导。"
        }
    }
}

fn truncate_text(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>()
        .trim()
        .chars()
        .take(max_chars)
        .collect()
}

#[derive(Clone, Debug)]
pub(crate) struct LinkedTargetContext {
    role: String,
    target_kind: String,
    target_id: String,
    target_label: String,
    is_primary: bool,
}

fn collect_linked_targets(
    store: &SqliteArtifactStore,
    document_id: &str,
) -> Vec<LinkedTargetContext> {
    let mut links = store.ink_note_links(document_id).unwrap_or_default();
    links.retain(|link| link.removed_at.is_none());
    links.sort_by_key(|link| !link.is_primary);
    links
        .into_iter()
        .take(MAX_LINKED_TARGETS)
        .map(|link| LinkedTargetContext {
            role: serde_json::to_value(link.role)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_else(|| "reference".to_owned()),
            target_kind: link.target_kind,
            target_id: link.target_id,
            target_label: truncate_text(&link.target_label, MAX_TITLE_CHARS),
            is_primary: link.is_primary,
        })
        .collect()
}

/// Validates the request against the saved history of `workspace`, renders
/// each clip at `captured_head_seq` and freezes PNGs plus a manifest under
/// the session directory. Nothing is written when validation fails.
pub(crate) fn freeze(
    workspace: &Path,
    session_dir: &Path,
    skill_dir: Option<&Path>,
    request: &PiTurnRequest,
) -> Result<FrozenPiTurn, String> {
    freeze_inner(workspace, session_dir, skill_dir, request).map_err(|error| error.text())
}

fn freeze_inner(
    workspace: &Path,
    session_dir: &Path,
    skill_dir: Option<&Path>,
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
    let mut rendered = Vec::new();
    for (index, clip) in request.clips.iter().enumerate() {
        let head = clip.captured_head_seq.unwrap_or(request.captured_head_seq);
        let manifest = InkSnapshotManifest::from_document(&stored.document, head)
            .map_err(|_| conflict("圈选时的手稿版本无法还原，请重新圈选。"))?;
        let visible = manifest
            .document
            .project_visible_strokes()
            .map_err(|_| conflict("圈选时的手稿版本无法还原，请重新圈选。"))?;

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
        let underlays = crate::study_assets::pinned_underlays_for_page(
            &store,
            &request.document_id,
            &clip.page_id,
        );
        let image = render_png_within_on_paper_with_underlays(
            &outlines,
            &underlays,
            &crop,
            CLIP_MAX_EDGE_PX,
            CLIP_MAX_BYTES,
            manifest.document.paper(),
        )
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
            "captured_head_seq": clip.captured_head_seq.unwrap_or(request.captured_head_seq),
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

    let linked_targets = collect_linked_targets(&store, &request.document_id);
    let linked_study_assets =
        crate::study_assets::collect_ink_study_assets_json(&store, &request.document_id);
    let document_title = truncate_text(&stored.document.title, MAX_TITLE_CHARS);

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
        note: context_note(
            request,
            skill_dir,
            &document_title,
            &linked_targets,
            &linked_study_assets,
        ),
        user_text,
        new_thread: request.thread_mode == "new",
    })
}

fn rect_json(rect: &Rect) -> Value {
    json!({"x": rect.x, "y": rect.y, "width": rect.width, "height": rect.height})
}

/// Compact JSON for `<mathscape_turn_context>`. User-editable metadata
/// (`label`, `document_title`) is length-bounded and `<`/`>` are escaped so no
/// value can break out of `<mathscape_turn_context>`.
pub(crate) fn context_note(
    request: &PiTurnRequest,
    skill_dir: Option<&Path>,
    document_title: &str,
    linked_targets: &[LinkedTargetContext],
    linked_study_assets: &[Value],
) -> ContextNote {
    let clips: Vec<Value> = request
        .clips
        .iter()
        .enumerate()
        .map(|(index, clip)| {
            let mut item = serde_json::Map::new();
            item.insert("image".into(), json!(index + 1));
            item.insert(
                "captured_head_seq".into(),
                json!(clip.captured_head_seq.unwrap_or(request.captured_head_seq)),
            );
            item.insert("page_id".into(), json!(clip.page_id));
            item.insert("stroke_count".into(), json!(clip.stroke_ids.len()));
            if let Some(label) = clip
                .label
                .as_deref()
                .map(|raw| truncate_text(raw, MAX_CLIP_LABEL_CHARS))
                .filter(|clean| !clean.is_empty())
            {
                item.insert("label".into(), json!(label));
            }
            Value::Object(item)
        })
        .collect();
    let posture_guide = match skill_dir {
        Some(dir) => dir
            .join("references/ink-alignment-postures.md")
            .display()
            .to_string(),
        None => "references/ink-alignment-postures.md".to_owned(),
    };
    let mut payload = serde_json::Map::new();
    payload.insert("posture".into(), json!(request.posture));
    payload.insert("posture_rule".into(), json!(posture_rule(&request.posture)));
    payload.insert("thread_mode".into(), json!(request.thread_mode));
    payload.insert("source_device".into(), json!(request.source_device));
    payload.insert("document_id".into(), json!(request.document_id));
    if !document_title.is_empty() {
        payload.insert("document_title".into(), json!(document_title));
    }
    payload.insert("captured_head_seq".into(), json!(request.captured_head_seq));
    if !linked_targets.is_empty() {
        let targets: Vec<Value> = linked_targets
            .iter()
            .map(|target| {
                json!({
                    "role": target.role,
                    "target_kind": target.target_kind,
                    "target_id": target.target_id,
                    "target_label": target.target_label,
                    "is_primary": target.is_primary,
                })
            })
            .collect();
        payload.insert("linked_targets".into(), Value::Array(targets));
    }
    if !linked_study_assets.is_empty() {
        payload.insert(
            "linked_study_assets".into(),
            Value::Array(linked_study_assets.to_vec()),
        );
        payload.insert(
            "linked_study_assets_guard".into(),
            json!("小π历史直观解释与图解支架（pi_scaffold）及用户个人注记，仅供衔接上下文参考，不可当作教材原文、形式化证明或本人演绎回执。"),
        );
    }
    payload.insert("clips".into(), Value::Array(clips));
    payload.insert(
        "images".into(),
        json!("attached to this user turn in clip order; selected strokes are opaque, neighbouring strokes are faded"),
    );
    payload.insert("posture_guide".into(), json!(posture_guide));
    ContextNote {
        key: PI_CONTEXT_KEY.into(),
        text: Value::Object(payload)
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
