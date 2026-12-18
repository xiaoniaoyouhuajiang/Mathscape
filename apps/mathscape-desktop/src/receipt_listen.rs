//! "讲给小π听": the user hands one of their demonstration receipts to the
//! listener (docs/proposals/inquiry-anchored-learning-map-v0.1.md §4).
//!
//! The round runs in the active dialogue thread with the `feynman_align`
//! posture: the listener restates the skeleton the user got right, points at
//! gaps and missing premises, and never decides whether the user understood.
//! Machine checks (`sage.probe` / `lean.check`) are optional and only
//! evidence. When the round completes, Desktop (not an agent tool) copies the
//! reply and the checks it ran into the receipt.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mathscape_agent::ContextNote;
use mathscape_sandbox::TranscriptRole;
use mathscape_store_sqlite::{
    InquiryMode, InquiryReceipt, ListenerFeedback, MachineCheck, ReceiptForm, ReceiptSource,
    SqliteArtifactStore,
};
use serde_json::{Value, json};

use crate::sandbox_dialogue::{DialogueUpdate, Sink};

pub(crate) const RECEIPT_CONTEXT_KEY: &str = "mathscape.receipt_listen";
const POSTURE: &str = "feynman_align";

const LISTENER_RULE: &str = "你是倾听者，不是认证者：先用用户的话和记号复述他讲对的骨架，再对照原文或地图指出偏差与缺失前提，能用提问让他自己看见就先提问；不要整段重讲盖过他的结构。不要宣布用户「已理解」或「没理解」，是否理解只由用户自评。这一轮只做倾听反馈，不要发起 propose_changes、scene.propose 或 sketch.propose，除非用户在消息里另外要求。";
const MACHINE_CHECK_RULE: &str = "机器检查是可选的：只有当回执里有可运行的 Sage / Lean 代码，或某个具体的代数、数值断言值得核验，且检查能让反馈更准确时，才调用 sage.probe 或 lean.check；理解层面的复述和概念解释不必检查。调用了就在回复里说明检查了什么、结果如何；检查通过只是证据，不等于理解。";

fn form_label(form: ReceiptForm) -> &'static str {
    match form {
        ReceiptForm::ExplainBack => "复述",
        ReceiptForm::Essay => "短文",
        ReceiptForm::Note => "笔记",
        ReceiptForm::WorkedExample => "自构例子",
        ReceiptForm::Exercise => "习题",
        ReceiptForm::Ink => "手稿",
        ReceiptForm::Sage => "Sage 代码",
        ReceiptForm::Lean => "Lean 代码",
    }
}

fn mode_focus(mode: InquiryMode) -> &'static str {
    match mode {
        InquiryMode::Mastery => {
            "系统掌握：看例子或解题是否完整、每一步是否独立给出理由，而不是只复述结论。"
        }
        InquiryMode::Unblock => {
            "卡壳解锁：看他能否接着原来的推导走下去，并说出所用定理的前提条件。"
        }
        InquiryMode::Perspective => {
            "视角拓展：看他能否讲清两种表示之间的对应，以及转换时丢失或需要附加的信息。"
        }
    }
}

/// What the round sends: the user bubble and one turn-context note.
pub(crate) struct ListenTurn {
    pub user_text: String,
    pub note: ContextNote,
    /// The receipt's question, sent as the round's inquiry focus.
    pub inquiry_id: String,
}

fn user_text(receipt: &InquiryReceipt) -> String {
    let label = form_label(receipt.form);
    match (&receipt.source, receipt.form) {
        (
            ReceiptSource::InkSnapshot {
                document_title,
                label: snapshot_label,
                ..
            },
            _,
        ) => {
            let mut name = document_title.trim().to_owned();
            if let Some(extra) = snapshot_label.as_deref().filter(|l| !l.trim().is_empty()) {
                name = if name.is_empty() {
                    extra.trim().to_owned()
                } else {
                    format!("{name} · {}", extra.trim())
                };
            }
            let head = format!("〔讲给小π听 · {label}〕「{name}」");
            if receipt.body.trim().is_empty() {
                head
            } else {
                format!("{head}\n\n{}", receipt.body)
            }
        }
        (_, ReceiptForm::Sage | ReceiptForm::Lean) => {
            let fence = if receipt.form == ReceiptForm::Sage {
                "python"
            } else {
                "lean"
            };
            format!(
                "〔讲给小π听 · {label}〕\n\n```{fence}\n{}\n```",
                receipt.body
            )
        }
        _ => format!("〔讲给小π听 · {label}〕\n\n{}", receipt.body),
    }
}

/// Builds the listening turn of `receipt_id` from the session store.
pub(crate) fn prepare(
    store: &SqliteArtifactStore,
    receipt_id: &str,
    skill_dir: Option<&Path>,
) -> Result<ListenTurn, String> {
    let receipt = store
        .get_inquiry_receipt(receipt_id)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("未找到回执 {receipt_id}"))?;
    if receipt.withdrawn_at.is_some() {
        return Err("这份回执已撤回".into());
    }
    let inquiry = store
        .get_inquiry(&receipt.inquiry_id)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("未找到问题 {}", receipt.inquiry_id))?;
    let posture_guide = match skill_dir {
        Some(dir) => dir
            .join("references/ink-alignment-postures.md")
            .display()
            .to_string(),
        None => "references/ink-alignment-postures.md".to_owned(),
    };
    let mut payload = serde_json::Map::new();
    payload.insert("posture".into(), json!(POSTURE));
    payload.insert(
        "posture_rule".into(),
        json!(crate::pi_turn::posture_rule(POSTURE)),
    );
    payload.insert("listener_rule".into(), json!(LISTENER_RULE));
    payload.insert("mode_focus".into(), json!(mode_focus(inquiry.mode)));
    payload.insert("machine_check_rule".into(), json!(MACHINE_CHECK_RULE));
    let parent = inquiry
        .parent_id
        .as_deref()
        .and_then(|pid| store.get_inquiry(pid).ok().flatten());
    let mut inquiry_json = json!({
        "inquiry_id": inquiry.inquiry_id,
        "text": inquiry.text,
        "refined_text": inquiry.refined_text,
        "mode": inquiry.mode,
        "status": inquiry.status,
    });
    if let Some(parent) = parent {
        inquiry_json["parent"] = json!({
            "inquiry_id": parent.inquiry_id,
            "text": parent.text,
            "refined_text": parent.refined_text,
        });
    }
    payload.insert("inquiry".into(), inquiry_json);
    let covered_ids: Vec<String> = receipt
        .covered_objects
        .iter()
        .map(|object| object.object_id.clone())
        .collect();
    let briefs = crate::inquiries::map_object_briefs(
        store,
        &covered_ids,
        mathscape_domain::DisplayLang::Zh,
    )?;
    let covers_objects: Vec<Value> = receipt
        .covered_objects
        .iter()
        .map(|object| {
            let brief = briefs.iter().find(|brief| brief.object_id == object.object_id);
            json!({
                "object_id": object.object_id,
                "label": brief.map(|brief| brief.label.as_str()),
                "revision_id": object.revision_id,
                "changed_since": brief.is_some_and(|brief| brief.current_revision != object.revision_id),
            })
        })
        .collect();
    let mut item = json!({
        "receipt_id": receipt.receipt_id,
        "form": receipt.form,
        "source": receipt.source,
        "covers_change_sets": receipt.covers,
        "covers_objects": covers_objects,
        "self_assessment": receipt.self_assessment,
        "earlier_listening_rounds": receipt.listener_feedback.len(),
        "body": "in the user message of this turn",
    });
    if let ReceiptSource::InkSnapshot { snapshot_id, .. } = &receipt.source {
        item["read_with"] = json!(format!(
            "ink.page_image node_id={snapshot_id} (immutable snapshot; page_index 0, then further pages as needed)"
        ));
    }
    payload.insert("receipt".into(), item);
    payload.insert("posture_guide".into(), json!(posture_guide));
    Ok(ListenTurn {
        inquiry_id: inquiry.inquiry_id.clone(),
        user_text: user_text(&receipt),
        note: ContextNote {
            key: RECEIPT_CONTEXT_KEY.into(),
            text: Value::Object(payload)
                .to_string()
                .replace('<', "\\u003c")
                .replace('>', "\\u003e"),
        },
    })
}

/// `sage.probe` / `lean.check` under any MCP naming scheme.
fn machine_tool(tool: &str) -> Option<&'static str> {
    let tool = tool.to_ascii_lowercase();
    if tool.ends_with("sage.probe") || tool.ends_with("sage_probe") {
        Some("sage.probe")
    } else if tool.ends_with("lean.check") || tool.ends_with("lean_check") {
        Some("lean.check")
    } else {
        None
    }
}

/// What one listening round produced so far.
#[derive(Default)]
struct Capture {
    /// Target receipt id (present immediately for `listen_receipt`, or bound
    /// right after `send_turn` for `PiInkTurn { save_as_receipt: true }`).
    receipt_id: Option<String>,
    /// `(round_id, thread_id)` once the round has started.
    round: Option<(String, String)>,
    /// Closing line of each round seen: `(text, outcome, is_agent)`.
    closings: BTreeMap<String, (String, String, bool)>,
    /// `(round_id, call_id)` -> check.
    checks: Vec<(String, String, MachineCheck)>,
    finished: Vec<String>,
    committed: bool,
}

/// Records the listener's reply once the round is known and finished.
pub(crate) struct ListenRecorder {
    workspace: PathBuf,
    state: Mutex<Capture>,
}

impl ListenRecorder {
    pub(crate) fn new(workspace: PathBuf, receipt_id: String) -> Arc<Self> {
        Arc::new(Self {
            workspace,
            state: Mutex::new(Capture {
                receipt_id: Some(receipt_id),
                ..Capture::default()
            }),
        })
    }

    pub(crate) fn new_deferred(workspace: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            workspace,
            state: Mutex::new(Capture::default()),
        })
    }

    fn capture(&self) -> std::sync::MutexGuard<'_, Capture> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The round started by this listening request.
    pub(crate) fn started(&self, round_id: &str, thread_id: &str) {
        self.capture().round = Some((round_id.to_owned(), thread_id.to_owned()));
        self.commit();
    }

    /// Binds a newly created receipt id and the started round atomically.
    pub(crate) fn bind_and_start(&self, receipt_id: String, round_id: &str, thread_id: &str) {
        {
            let mut capture = self.capture();
            capture.receipt_id = Some(receipt_id);
            capture.round = Some((round_id.to_owned(), thread_id.to_owned()));
        }
        self.commit();
    }

    fn observe(&self, update: &DialogueUpdate) {
        let mut capture = self.capture();
        match update {
            DialogueUpdate::Transcript { entry, .. } => {
                if let (Some(round), Some(outcome)) = (&entry.round_id, &entry.outcome) {
                    capture.closings.insert(
                        round.clone(),
                        (
                            entry.text.clone(),
                            outcome.clone(),
                            entry.role == TranscriptRole::Agent,
                        ),
                    );
                }
            }
            DialogueUpdate::AgentEvent { event, .. } => {
                let round = event["round_id"].as_str().unwrap_or_default().to_owned();
                let call = event["payload"]["call_id"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                match event["type"].as_str() {
                    Some("tool_call") => {
                        if let Some(tool) =
                            machine_tool(event["payload"]["tool"].as_str().unwrap_or_default())
                        {
                            capture.checks.push((
                                round,
                                call,
                                MachineCheck {
                                    tool: tool.to_owned(),
                                    args_summary: event["payload"]["args_summary"]
                                        .as_str()
                                        .unwrap_or_default()
                                        .chars()
                                        .take(300)
                                        .collect(),
                                    status: "running".into(),
                                },
                            ));
                        }
                    }
                    Some("tool_result") => {
                        let status = event["payload"]["status"].as_str().unwrap_or("ok");
                        if let Some((_, _, check)) = capture
                            .checks
                            .iter_mut()
                            .find(|(r, c, _)| *r == round && *c == call)
                        {
                            check.status = status.to_owned();
                        }
                    }
                    _ => {}
                }
            }
            DialogueUpdate::RoundFinished { round_id, .. } => {
                capture.finished.push(round_id.clone());
            }
            _ => {}
        }
    }

    /// Writes the feedback once: the round is ours, finished, and closed by
    /// a completed agent reply. Cancelled or failed rounds leave nothing.
    fn commit(&self) {
        let (receipt_id, feedback) = {
            let mut capture = self.capture();
            let Some(receipt_id) = capture.receipt_id.clone() else {
                return;
            };
            let Some((round, thread)) = capture.round.clone() else {
                return;
            };
            if capture.committed || !capture.finished.contains(&round) {
                return;
            }
            capture.committed = true;
            let Some((text, outcome, true)) = capture.closings.get(&round).cloned() else {
                return;
            };
            if outcome != "completed" {
                return;
            }
            (
                receipt_id,
                ListenerFeedback {
                    text,
                    round_id: round.clone(),
                    thread_id: Some(thread),
                    outcome,
                    machine_checks: capture
                        .checks
                        .iter()
                        .filter(|(r, _, _)| *r == round)
                        .map(|(_, _, check)| check.clone())
                        .collect(),
                    at: mathscape_sandbox::now_rfc3339(),
                },
            )
        };
        let written = SqliteArtifactStore::open(&self.workspace.join("mathscape.sqlite3"))
            .and_then(|mut store| store.append_receipt_feedback(&receipt_id, &feedback));
        if let Err(error) = written {
            eprintln!("mathscape: listener feedback not recorded: {error}");
        }
    }

    /// Wraps the dialogue sink: the reply is stored before the round's end
    /// reaches the view, so a reload shows it.
    pub(crate) fn sink(self: &Arc<Self>, inner: Sink) -> Sink {
        let recorder = Arc::clone(self);
        Arc::new(move |update: DialogueUpdate| {
            recorder.observe(&update);
            if matches!(update, DialogueUpdate::RoundFinished { .. }) {
                recorder.commit();
            }
            inner(update);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_tools_match_every_naming_scheme() {
        assert_eq!(machine_tool("sage.probe"), Some("sage.probe"));
        assert_eq!(
            machine_tool("mcp__mathscape__sage_probe"),
            Some("sage.probe")
        );
        assert_eq!(machine_tool("mathscape_lean_check"), Some("lean.check"));
        assert_eq!(machine_tool("graph.get"), None);
    }
}
